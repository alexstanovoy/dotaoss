//! The determinism contract: whole matches driven by seeded order streams
//! replay to pinned world, view and event fingerprints.

use dotaoss_core::{Catalogue, DOTA_ID, SOLO_MID_TICK_CAP, map_of, rules, rules_for};
use dotaoss_proto::{
    AbilitySlot, Aim, HeroId, ItemId, ItemSlot, MapId, Order, Pick, RulePreset, ServerMsg, SlotId,
    TalentSlot, Target, Team, TickMode, UnitKind, UnitView, Vec2, WorldView, encode_frame_to_vec,
};

use crate::game::{Command, Fnv, MatchConfig, MatchSecrets, World};

/// Ticks between two pinned checkpoints.
const CHECKPOINT_TICKS: u32 = 1_500;
/// Ticks a match on a map without a cap is played for.
const UNCAPPED_TICKS: u32 = 18_000;
/// Ticks of the tests that fork a match or compare two plays of its start.
const FORK_TICKS: u32 = CHECKPOINT_TICKS;
/// Ticks between two decisions of a seat.
const DECISION_TICKS: u32 = 3;
/// Bag slots an order may name, stash included.
const ANY_SLOT: u64 = (crate::game::BAG_SLOTS + rules::STASH_SLOTS) as u64;

/// One pinned match: its map, rule preset, seed and heroes, and what it must replay to.
struct Pinned {
    /// The map it is played on.
    map: MapId,
    /// The rule preset layered onto the map.
    preset: RulePreset,
    /// The seed of the match and of its order streams.
    seed: u64,
    /// The hero of each seat, slot order, Radiant on even slots.
    heroes: &'static [u16],
    /// `(tick, world hash, stream digest)` at every checkpoint.
    checkpoints: &'static [(u32, u64, u64)],
    /// Digest of the final tick, world, serialized stream, winner and match statistics.
    last: u64,
}

/// One seat's order stream.
struct Driver {
    /// The xorshift state the stream draws from.
    state: u64,
}

impl Driver {
    /// The next draw of the stream.
    fn draw(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state
    }

    /// A draw below a bound, zero for an empty range.
    fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 { 0 } else { self.draw() % bound }
    }

    /// A spot within a square about a point.
    fn near(&mut self, at: Vec2, half: i32) -> Vec2 {
        let span = u64::from(half.unsigned_abs()) * 2 + 1;
        let dx = self.below(span) as i32 - half;
        let dy = self.below(span) as i32 - half;
        Vec2::from_ints(at.x.to_int() + dx, at.y.to_int() + dy)
    }

    /// A unit of the view picked at random, if it shows any.
    fn unit(&mut self, view: &WorldView) -> Option<Target> {
        let at = self.below(view.units.len() as u64) as usize;
        view.units.get(at).map(|unit| Target::Unit(unit.id))
    }

    /// What an aim is pointed at this time.
    fn aimed(&mut self, aim: Aim, me: &UnitView, view: &WorldView) -> Target {
        match aim {
            Aim::Own => Target::None,
            Aim::Unit => self.unit(view).unwrap_or(Target::None),
            Aim::Vector => Target::Vector {
                start: self.near(me.pos, 900),
                end: self.near(me.pos, 900),
            },
            Aim::Point | Aim::Tree | Aim::Building => Target::Pos(self.near(me.pos, 900)),
        }
    }

    /// The seat's next order for the unit it drives, from what it sees.
    fn order(&mut self, me: &UnitView, view: &WorldView, enemy_base: Vec2) -> Order {
        match self.below(16) {
            0..=3 => Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(self.near(enemy_base, 600)),
            },
            4..=6 => Order::Attack {
                target: match self.unit(view) {
                    Some(Target::Unit(id)) => dotaoss_proto::AttackTarget::Unit(id),
                    _ => dotaoss_proto::AttackTarget::None,
                },
            },
            7 => Order::Move {
                target: dotaoss_proto::NavTarget::Pos(self.near(me.pos, 1_200)),
            },
            8 | 9 => {
                let slot = self.below(me.abilities.len() as u64) as usize;
                let aim = me.abilities.get(slot).map_or(Aim::Own, |held| held.aim);
                Order::Cast {
                    slot: AbilitySlot::new(slot as u8).expect("projected ability slot fits"),
                    target: self.aimed(aim, me, view),
                }
            }
            10 => match self.below(3) {
                0 => Order::Learn {
                    slot: AbilitySlot::new(self.below(me.abilities.len() as u64) as u8)
                        .expect("projected ability slot fits"),
                },
                1 => Order::LearnTalent {
                    talent: TalentSlot::new(self.below(u64::from(TalentSlot::COUNT)) as u8)
                        .expect("talent slot fits"),
                },
                _ => Order::LearnAttributeBonus,
            },
            11 => Order::Buy {
                item: ItemId(self.below(u64::from(PINNED_CATALOGUE.items())) as u16),
            },
            12 => {
                let slot = self.below(me.items.len() as u64) as usize;
                let aim = me
                    .items
                    .get(slot)
                    .copied()
                    .flatten()
                    .and_then(|item| item.aim)
                    .unwrap_or(Aim::Own);
                Order::Use {
                    slot: ItemSlot::new(slot as u8).expect("item slot fits"),
                    target: self.aimed(aim, me, view),
                }
            }
            13 => match view.loot.get(self.below(view.loot.len() as u64) as usize) {
                Some(loot) => Order::Take {
                    target: dotaoss_proto::TakeTarget(loot.id),
                },
                None => Order::Sell {
                    slot: ItemSlot::new(self.below(ANY_SLOT) as u8).expect("item slot fits"),
                },
            },
            14 => Order::Swap {
                from: ItemSlot::new(self.below(ANY_SLOT) as u8).expect("item slot fits"),
                to: ItemSlot::new(self.below(ANY_SLOT) as u8).expect("item slot fits"),
            },
            _ => Order::Put {
                slot: ItemSlot::new(self.below(ANY_SLOT) as u8).expect("item slot fits"),
                target: dotaoss_proto::PutTarget::None,
            },
        }
    }
}

/// The configuration of a pinned match.
fn config(pinned: &Pinned) -> MatchConfig {
    let mut master_key = [0; 32];
    master_key[..8].copy_from_slice(&pinned.seed.to_le_bytes());
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: pinned.seed,
        stream: pinned.seed,
        master_key,
        picks: pinned
            .heroes
            .iter()
            .enumerate()
            .map(|(slot, &hero)| Pick {
                slot: SlotId::new(slot as u8).expect("pinned slot fits"),
                team: if slot % 2 == 0 {
                    Team::Radiant
                } else {
                    Team::Dire
                },
                hero: HeroId(hero),
            })
            .collect(),
        map: pinned.map,
        rules: rules_for(pinned.map, pinned.preset),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 0,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        catalogue: PINNED_CATALOGUE,
    }
}

/// The items the pinned matches play with: the catalogue as it stood when
/// the pins were recorded. An item appended after them leaves every pin as
/// it is, as it leaves every older replay; moving this to cover new items
/// re-records the pins.
const PINNED_CATALOGUE: Catalogue = match Catalogue::first(55) {
    Some(catalogue) => catalogue,
    None => panic!("the pinned catalogue is a prefix of this build's"),
};

/// Folds one encoded message into a digest.
fn fold(digest: &mut Fnv, msg: &ServerMsg) {
    for byte in encode_frame_to_vec(msg).expect("every message fits a frame") {
        digest.u8(byte);
    }
}

/// What a seat's driver decides from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Eyes {
    /// Its side's view, through the fog.
    Side,
    /// The view of everything, whatever the fog shows: orders that depend
    /// on the simulation alone, never on what a side is told.
    All,
}

/// The orders every seat gives this tick, validated as a driver does, with
/// each refusal folded into the digest.
fn decide(world: &World, drivers: &mut [Driver], digest: &mut Fnv, eyes: Eyes) -> Vec<Command> {
    let mut commands = Vec::new();
    for (seat, driver) in world.seats.iter().zip(drivers.iter_mut()) {
        let view = match eyes {
            Eyes::Side => world.view(seat.team),
            Eyes::All => world.view_full(),
        };
        let owned: Vec<&UnitView> = view
            .units
            .iter()
            .filter(|unit| unit.owner == Some(seat.slot) && unit.kind != UnitKind::Hero)
            .collect();
        let hero = seat.unit.map(crate::game::wire_id);
        let named = if driver.below(8) == 0 && !owned.is_empty() {
            Some(owned[driver.below(owned.len() as u64) as usize].id)
        } else {
            hero
        };
        let Some(me) = view.units.iter().find(|unit| Some(unit.id) == named) else {
            continue;
        };
        let enemy = usize::from(seat.team == Team::Radiant);
        let order = driver.order(me, &view, world.map.fountains[enemy]);
        let unit = named.filter(|id| Some(*id) != hero);
        match world.validate_order(seat.slot, unit, &order) {
            Ok(()) => commands.push(Command::unit(
                seat.slot,
                unit,
                order,
                dotaoss_proto::QueueMode::Now,
                0,
            )),
            Err(reason) => fold(
                digest,
                &ServerMsg::OrderRejected {
                    seq: world.tick,
                    reason,
                },
            ),
        }
    }
    commands
}

/// Plays a pinned match to its end or horizon, and answers every
/// checkpoint and, for a whole match, the digest of its end.
fn replay(pinned: &Pinned, horizon: u32) -> (Vec<(u32, u64, u64)>, Option<u64>) {
    replay_with(pinned, horizon, Eyes::Side, true)
}

/// The same command stream, with optional side projections between simulation steps.
fn replay_with(
    pinned: &Pinned,
    horizon: u32,
    eyes: Eyes,
    project_sides: bool,
) -> (Vec<(u32, u64, u64)>, Option<u64>) {
    let cfg = config(pinned);
    let mut world = World::for_match(&cfg, cfg.rng());
    let mut drivers: Vec<Driver> = (0..cfg.picks.len() as u64)
        .map(|slot| Driver {
            state: ((pinned.seed << 8) | (slot + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
        })
        .collect();
    let mut digest = Fnv::new();
    let mut checkpoints = Vec::new();
    while world.tick < horizon && world.victor().is_none() {
        let commands = if world.tick.is_multiple_of(DECISION_TICKS) {
            decide(&world, &mut drivers, &mut digest, eyes)
        } else {
            Vec::new()
        };
        let events = world.advance_trusted(&commands);
        for team in [Team::Radiant, Team::Dire]
            .into_iter()
            .filter(|_| project_sides)
        {
            let view = world.view(team);
            let tick = view.tick;
            fold(
                &mut digest,
                &ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                    tick,
                    team,
                    view,
                    crate::game::perspective::visible_events(&events, Some(team)),
                    Vec::new(),
                ))),
            );
        }
        if world.tick.is_multiple_of(CHECKPOINT_TICKS) {
            checkpoints.push((world.tick, world.hash(), digest.done()));
        }
    }
    let whole = world.victor().is_some() || horizon >= match_ticks(pinned.preset);
    let last = whole.then(|| {
        let mut end = Fnv::new();
        end.u32(world.tick);
        end.u64(digest.done());
        end.u64(world.hash());
        fold(
            &mut end,
            &ServerMsg::MatchOver {
                winner: world.victor().unwrap_or(Team::Neutral),
                stats: world.match_stats(),
            },
        );
        end.done()
    });
    (checkpoints, last)
}

/// Ticks a whole match under a rule preset runs for at most.
fn match_ticks(preset: RulePreset) -> u32 {
    if preset == RulePreset::SoloMid {
        SOLO_MID_TICK_CAP
    } else {
        UNCAPPED_TICKS
    }
}

fn worker_cap() -> usize {
    std::env::var("RUST_TEST_THREADS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
        })
}

/// Runs `f` across `items` using at most `worker_cap()` threads (calling thread as worker 0),
/// preserving canonical index order and propagating the lowest-index panic on failure.
fn run_bounded<T: Sync, R: Send, F: Fn(&T) -> R + Sync>(items: &[T], f: F) -> Vec<R> {
    let workers = items.len().min(worker_cap());
    if workers <= 1 {
        return items.iter().map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<std::thread::Result<R>>>> = (0..items.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    let drain = || loop {
        let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(item) = items.get(idx) else {
            break;
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(item)));
        *results[idx].lock().expect("result slot lock") = Some(outcome);
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = (1..workers).map(|_| scope.spawn(drain)).collect();
        drain();
        for handle in handles {
            if let Err(payload) = handle.join() {
                std::panic::resume_unwind(payload);
            }
        }
    });
    results
        .into_iter()
        .map(|slot| {
            match slot
                .into_inner()
                .expect("result slot lock")
                .expect("every item ran")
            {
                Ok(value) => value,
                Err(payload) => std::panic::resume_unwind(payload),
            }
        })
        .collect()
}

/// Replays the pinned matches on a map and rule preset and checks them against their pins,
/// the whole match.
fn check(map: MapId, preset: RulePreset) {
    let matching: Vec<&Pinned> = PINS
        .iter()
        .filter(|pinned| pinned.map == map && pinned.preset == preset)
        .collect();
    run_bounded(&matching, |&pinned| {
        assert!(map_of(pinned.map).id == pinned.map, "the map is registered");
        let whole = match_ticks(pinned.preset);
        let (checkpoints, last) = replay(pinned, whole);
        let expected: Vec<_> = pinned
            .checkpoints
            .iter()
            .copied()
            .filter(|&(tick, _, _)| tick <= whole)
            .collect();
        assert_eq!(
            checkpoints, expected,
            "map {} preset {} seed {}: checkpoints diverged",
            pinned.map.0, pinned.preset, pinned.seed
        );
        if let Some(last) = last {
            assert_eq!(
                format!("{last:#018x}"),
                format!("{:#018x}", pinned.last),
                "map {} preset {} seed {}: the end diverged",
                pinned.map.0,
                pinned.preset,
                pinned.seed
            );
        }
    });
}

#[test]
fn map0_matches_replay_their_pinned_fingerprints() {
    check(MapId(0), RulePreset::Default);
}

#[test]
fn map1_matches_replay_their_pinned_fingerprints() {
    check(MapId(1), RulePreset::Default);
}

#[test]
fn solo_mid_matches_replay_their_pinned_fingerprints() {
    check(DOTA_ID, RulePreset::SoloMid);
}

#[test]
fn the_published_match_id_gives_away_neither_the_seed_nor_the_key() {
    const SEED: u64 = 9_000_001;
    let first = MatchSecrets::seeded(SEED);
    let next = MatchSecrets::seeded(SEED + 1);
    assert_eq!(
        MatchSecrets::seeded(SEED),
        first,
        "a seed plays its match again"
    );
    for (seed, secrets) in [(SEED, first), (SEED + 1, next)] {
        let label = secrets.match_id.to_le_bytes();
        assert_ne!(secrets.match_id, seed);
        // What a client could rebuild from the label: the old scheme's key
        // (the seed's bytes repeated) and the key of the label as a seed.
        let repeated: [u8; 32] = std::array::from_fn(|i| label[i % label.len()]);
        assert_ne!(secrets.master_key, repeated);
        assert_ne!(
            secrets.master_key,
            MatchSecrets::seeded(secrets.match_id).master_key
        );
    }
    let played = |secrets: MatchSecrets| {
        let pinned = PINS
            .iter()
            .find(|pinned| pinned.preset == RulePreset::SoloMid);
        let mut cfg = config(pinned.expect("a pinned solo-mid match"));
        cfg.master_key = secrets.master_key;
        cfg.stream = secrets.stream;
        cfg.match_id = secrets.match_id;
        let mut world = World::for_match(&cfg, cfg.rng());
        while world.tick < CHECKPOINT_TICKS {
            world.advance_trusted(&[]);
        }
        world.hash()
    };
    assert_ne!(played(first), played(next), "neighbouring seeds play apart");
}

/// A world cloned mid-match plays on exactly as the original does: a fork for what-if play
/// sees the same match.
#[test]
fn a_cloned_world_plays_on_as_the_original() {
    let pinned = PINS
        .iter()
        .find(|pinned| pinned.preset == RulePreset::SoloMid)
        .expect("a solo-mid match is pinned");
    let cfg = config(pinned);
    let mut world = World::for_match(&cfg, cfg.rng());
    let mut drivers: Vec<Driver> = (0..cfg.picks.len() as u64)
        .map(|slot| Driver {
            state: ((pinned.seed << 8) | (slot + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
        })
        .collect();
    let mut digest = Fnv::new();
    let mut fork = None;
    while world.tick < FORK_TICKS && world.victor().is_none() {
        if world.tick == FORK_TICKS / 2 {
            fork = Some(world.clone());
        }
        let commands = if world.tick.is_multiple_of(DECISION_TICKS) {
            decide(&world, &mut drivers, &mut digest, Eyes::Side)
        } else {
            Vec::new()
        };
        let events = world.advance_trusted(&commands);
        if let Some(fork) = &mut fork {
            let kinds = |events: &[crate::game::Event]| {
                events.iter().map(|event| event.kind()).collect::<Vec<_>>()
            };
            assert_eq!(
                kinds(&fork.advance_trusted(&commands)),
                kinds(&events),
                "tick {}",
                world.tick
            );
            assert_eq!(fork.hash(), world.hash(), "tick {}", world.tick);
        }
    }
    assert!(fork.is_some(), "the match ran past the fork");
}

/// Ticks the fog-blind replays run: four checkpoints.
const BLIND_TICKS: u32 = 4 * CHECKPOINT_TICKS;

/// The world hashes of every pinned match played sequentially on the calling thread by drivers
/// that see everything, at each checkpoint within [`BLIND_TICKS`].
fn blind_hashes(project_sides: bool) -> Vec<Vec<(u32, u64)>> {
    PINS.iter()
        .map(|pinned| {
            replay_with(pinned, BLIND_TICKS, Eyes::All, project_sides)
                .0
                .into_iter()
                .map(|(tick, world, _)| (tick, world))
                .collect()
        })
        .collect()
}

/// Prints fog-blind checkpoints to diagnose the projection invariant.
#[test]
#[ignore = "records pins"]
fn print_blind_pins() {
    for hashes in blind_hashes(true) {
        println!("blind {hashes:#018x?}");
    }
}

/// Whatever a side's view of a tick shows, an order given on that view may
/// name: no unit or item on the ground it was shown is refused as unknown,
/// over the first checkpoints of every pinned match.
#[test]
fn whatever_a_view_shows_an_order_on_it_may_name() {
    run_bounded(&PINS, |pinned| {
        let cfg = config(pinned);
        let mut world = World::for_match(&cfg, cfg.rng());
        let mut drivers: Vec<Driver> = (0..cfg.picks.len() as u64)
            .map(|slot| Driver {
                state: ((pinned.seed << 8) | (slot + 1)).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
            })
            .collect();
        let mut digest = Fnv::new();
        while world.tick < BLIND_TICKS && world.victor().is_none() {
            let commands = if world.tick.is_multiple_of(DECISION_TICKS) {
                each_shown_is_nameable(&world);
                decide(&world, &mut drivers, &mut digest, Eyes::Side)
            } else {
                Vec::new()
            };
            world.advance_trusted(&commands);
        }
    });
}

/// Asserts that every seat with a hero standing may name in an order every
/// unit and item on the ground its side's view shows.
fn each_shown_is_nameable(world: &World) {
    for seat in world.seats.iter().filter(|seat| seat.unit.is_some()) {
        let view = world.view(seat.team);
        let named = view.units.iter().map(|unit| Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(unit.id),
        });
        let taken = view.loot.iter().map(|loot| Order::Take {
            target: dotaoss_proto::TakeTarget(loot.id),
        });
        for order in named.chain(taken) {
            assert_ne!(
                world.validate_order(seat.slot, None, &order),
                Err(dotaoss_proto::RejectReason::UnknownTarget),
                "tick {}: seat {} was shown what {order:?} names",
                world.tick,
                seat.slot.index()
            );
        }
    }
}

/// Prints the fingerprints of every pinned match, to record pins afresh.
#[test]
#[ignore = "records pins"]
fn print_pins() {
    let records = run_bounded(&PINS, |pinned| replay(pinned, match_ticks(pinned.preset)));
    for (pinned, (checkpoints, last)) in PINS.iter().zip(records) {
        println!(
            "map {} preset {} seed {} last {:#018x}",
            pinned.map.0,
            pinned.preset,
            pinned.seed,
            last.unwrap_or(0)
        );
        for (tick, world, stream) in checkpoints {
            println!("({tick}, {world:#018x}, {stream:#018x}),");
        }
    }
}

/// Side projection must not affect identically commanded simulations. 75b65963's
/// fixed-facing rules and 99ca841a's sourced forest changed historical hashes for
/// legitimate rule reasons. Compare executions directly; the forest regression
/// separately catches 99ca841a's viewer-local ID contamination without re-pinning.
#[test]
fn what_the_sides_are_shown_never_changes_the_simulation() {
    assert_eq!(blind_hashes(true), blind_hashes(false));
}

/// Pinned fingerprints across `dota+default`, `demo+default`, and `dota+solo_mid`.
/// Re-recorded for Dota 7.42a parity (build 6997, unified mechanics and retired IDs).
/// Wire version 2 updates the encoded stream and final digests. The world checkpoints
/// change where the innate melee block rolls a flat chance. Wave 3B also changes
/// the streams for damage mute and attributed restoration. The projectile view's `homing` flag
/// changes the encoded streams and final digests, not the world checkpoints.
/// Hook followthrough also changes the demo stream digests when its owner sees the marker.
/// A unit that keeps a target its side no longer sees stops walking to where the target really
/// stands, which moves the checkpoints of default seed 2 on `dota` and seeds 3 and 4 on `demo`.
/// A hooked unit is no longer eased apart from the bodies it is dragged through on the ticks the
/// hook moves it, which moves default seed 4 on `demo` from tick 12000 on (the push, slide and
/// Roshan changes of the same wave move none of the pinned matches).
/// Fractional Agility armor changes all seven encoded streams by tick 1500. Exact physical
/// losses first move the world at tick 1500 in seeds 3, 4 and 6, then at tick 3000 in seeds
/// 1, 2, 5 and 7. Hook still changes the combined `demo` seed 4 from tick 12000 on. The aggro view's
/// `engaged` flag changes the encoded streams and final digests, not the world checkpoints. So does the
/// aggro view telling an enemy hero's target to the side it swings at, from its first swing on (as Dota's
/// `GetAttackTarget` does): every stream differs from the checkpoint at 1500 ticks, but for default seed 2 on
/// `dota`, which differs from 3000.
/// Hurricane's vector aim changes the terminal view in solo-mid seeds 5 and 7 when the
/// Wildkins become visible.
/// Iron Branch provenance moves the world hash while its tree stands in seed 2 at
/// tick 15000 and seed 4 at tick 9000.
/// Wire version 3 appends the viewer's illusion marker to each unit, moving the
/// encoded stream checkpoints and terminal digests for all seven seeds.
/// Wire version 4 appends the options a hero chose for its upgrades to the own seat's upgrades,
/// which moves the encoded stream checkpoints and terminal digests for all seven seeds again and
/// no world hash.
/// The cast start gate adds turning state to `Orders` (moving all world hashes) and starts turning
/// casts earlier (moving the encoded streams from tick 18000 in seed 1, tick 4500 in seed 2,
/// tick 1500 in seed 3, and tick 3000 in seed 4; solo-mid seeds 5, 6 and 7 keep identical streams).
/// Including ChaCha `stream_id` and `word_pos` in `Stream::state_hash` moves all world hashes and
/// final digests from tick 0 across all seven seeds while keeping all 62 encoded stream digests
/// bit-for-bit identical.
/// Redacting fogged Shrine readiness and sighted-only objective modifiers moves only the encoded
/// stream digests and final digests of `dota+default` seeds 1 and 2, leaving all 62 world hashes
/// and every `demo` and `solo_mid` digest bit-for-bit identical.
/// W4 gameplay parity updates (Buckler hero/player-unit reach, Meteor Hammer tree felling,
/// Shiva's caster-following vision, Manta formation shuffle, melee ward swing-range parity,
/// Mana Draught/Harpy EffectIds, and combat/restoration fixes) leave `dota+default` seeds 1–2
/// and `solo_mid` seed 6 bit-for-bit identical, move `demo` seed 3 from tick 10500 (world from
/// 15000) and seed 4 from tick 7500 (world transiently at 12000), and move only the terminal
/// digest of `solo_mid` seeds 5 and 7.
/// Dota 7.42a live-verified parity fixes (2s hero death vision linger, public auto-cast toggle
/// view projection, MKB/Javelin pierce excluding spell amplification, Orb of Venom lethal HP
/// removal, Hex base move speed preserving flat bonuses, and item debuff potency merge) re-pin
/// all seven seeds; `demo` seed 3 keeps every world checkpoint bit-for-bit identical and
/// `solo_mid` seeds 5–6 keep every mid-match checkpoint bit-for-bit identical.
/// Dota 7.42a live-verified status-flag alignment (Cyclone `STUNNED`, Fear `SILENCED|MUTED|DISARMED`,
/// Dismember `PHASED` while pulling) moves only the encoded stream digests of `demo` seed 3 from
/// tick 13500 onward; all 12 world hashes of seed 3 and all other six seeds remain bit-identical.
/// Each slow, haste and phase of ours that matched no Dota modifier of its own now wears Dota's
/// (the early lane creeps' `modifier_creep_slow` and `modifier_creep_haste`, Phase Boots'
/// `modifier_item_phase_boots_active`, the courier's and Roshan's `modifier_phased`): every seed's
/// encoded streams move from tick 1500, and the world hashes of `dota` seeds 1 and 2 move only at
/// the wave spawns (ticks 4500, 9000 and 13500), where the early lane creeps carry the new kind;
/// every other world checkpoint is bit-identical.
/// Unit states from one derivation (the fountain's respawn protection disarming and making attack
/// immune, every stun its modifier holds told as one, a grip's stun told) move encoded stream
/// digests and final digests of all seven seeds; every world hash stays bit-identical.
/// The movement speed fold moves the world and stream of both default `dota` seeds from tick
/// 4500 and the final digests of all five `dota` matches. With those paths, the duration policy
/// also moves 15 world hashes across seeds 1, 2 and 4 and the final digests of seeds 1 and 4.
/// All 62 stream digests still match the speed change alone.
/// Pudge Meat Hook parity (`HOOK_FOLLOWTHROUGH` applying `ROOTED|MUTED|DISARMED` instead of
/// `STUNNED|MUTED`, `latch_wait` starting the drag without a first-tick jump, and `PHASED` while
/// hooked) moves only the four matches containing Pudge (`HeroId(0)`): `dota+default` seed 1 from
/// tick 9000, seed 2 from tick 6000, `demo+default` seed 3 from tick 1500, and seed 4 stream from
/// tick 3000 (world from tick 13500); all three non-Pudge `solo_mid` seeds remain bit-identical.
/// Updating the `dota` map (`MapId(0)`) to Dota 7.42a build 7029 (2,405 trees) moves `MapId(0)`
/// world hashes and affected `dota` streams/end digests across seeds 1, 2, 5, 6 and 7 while both
/// `demo` (`MapId(1)`) seeds 3 and 4 remain bit-for-bit identical.
/// Adding hidden `courier_transfer_items_to_other_player` to courier ability books, making
/// `courier_autodeliver` a persistent toggleable mode (`Behavior::TOGGLE | AUTOCAST`), and
/// executing rune denies through real attack windups/projectiles moves world and stream
/// checkpoints across all seven seeds.
/// Deleting `RejectReason::CatalogueMismatch` (wire variant 26) shifts subsequent `RejectReason`
/// postcard discriminants in `ServerMsg::OrderRejected`, moving only the encoded stream digests
/// and final digests of `dota+default` (seed 1 from tick 3000, seed 2 from tick 4500) and
/// `demo+default` (seeds 3 and 4 from tick 1500); all 61 world state hashes across all seven
/// seeds and all three `solo_mid` seeds remain bit-for-bit identical.
/// W9 batched protocol break (atomic `ServerMsg::Tick`, folded `WorldView::scans` and
/// `PlayerView::neutral_offer`, retired derived wire fields while keeping `Kit::{max_hp, max_mana}`,
/// typed time, and unified Draft/Match) moves only the encoded stream digests and final digests
/// across all seven seeds; all 61 world state hashes across all seven seeds remain bit-for-bit
/// identical.
/// Wave R3 data-driven importer migration (removing the 13 legacy `DEMO_CELLS` pins from
/// `demo_map.bin`, moving hand `UnitDef`s/engine constants/AD tables into `dotaoss_core`
/// generated sources, and attaching runtime `Hull { collision: 0, bound: 8 }` to spawned wards
/// via `def.collision > 0 || def.bound > 0`) keeps all 13 `solo_mid` world hashes (seeds 5–7) and
/// all pre-ward checkpoints of `MapId(0)` (seed 1 ticks 1500..7500, seed 2 ticks 1500..9000)
/// bit-for-bit identical; `MapId(0)` seeds 1–2 diverge only after a seat plants a ward (real
/// `Hull` enters `StateHash`, wire projection, melee reach, and True Sight), and `MapId(1)`
/// (`demo`) seeds 3–4 also reflect the regenerated `demo_map.bin`.
/// Appending `UnitView::hidden_abilities` (field 64, empty on every unit) moves only the encoded
/// stream digests and final digests across all seven seeds; all 61 world state hashes across all
/// seven seeds remain bit-for-bit identical.
/// Attributes grown by the exact decimals of the scripts, magic resistance finer than a basis point,
/// one formula for the restoration amplifications, and attack damage whose percentages scale each
/// roll of the base move every world hash and stream digest of all seven seeds from tick 1500: every
/// hero's regeneration, armor and hits differ in their last places from its first levels on. With
/// them, missiles that fly from their launch to the edge of their target, attackers that walk in to
/// their range and landings on the clear spot that Dota finds give the matches another course, and
/// the solo-mid ones another length.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x6ff4_128f_2789_28b2, 0x0410_b23c_1b42_9f4a),
            (3000, 0x5e0b_a121_2122_f51a, 0xe0c9_f1fa_c63e_0ccc),
            (4500, 0x94f0_5b94_04c5_7601, 0x48ed_5152_f138_9949),
            (6000, 0x247b_fba9_086a_df46, 0xcbd7_ec36_904a_fdcf),
            (7500, 0x0499_5b25_d8a7_8dc4, 0x4e72_3f66_a2a9_c14b),
            (9000, 0x922c_261b_4bf4_c337, 0xe5fb_8074_a868_74d2),
            (10500, 0x469a_a8e8_ef47_f9ad, 0xb303_0e9f_2428_718f),
            (12000, 0x8ab1_e7b8_2f26_da66, 0x64ec_0c25_45ab_4c8c),
            (13500, 0xc620_8d99_2e06_2feb, 0x277d_02e5_be54_297d),
            (15000, 0xa04c_c8cc_bba0_d452, 0x26be_d4b9_dd2f_8314),
            (16500, 0x0f76_d218_d3e9_9d6f, 0x2ace_54ea_b112_e8c7),
            (18000, 0xe6d1_8ab4_1e06_95fc, 0x5f15_5b07_bcf3_8316),
        ],
        last: 0x12a6_89aa_8469_8812,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x2226_d889_9f3d_0c08, 0xf0c9_5b00_6df1_9456),
            (3000, 0x60f9_1370_4a5c_674c, 0x5ca1_c388_3da4_f6ca),
            (4500, 0xc08e_4478_183a_bd5e, 0x04ba_8918_aff5_4554),
            (6000, 0xef28_dfaf_9ce4_e124, 0x70ee_845f_f97e_3ba2),
            (7500, 0x6038_ddc8_5aec_1199, 0x92ba_3d16_1015_5a5d),
            (9000, 0x5664_8ba1_4fed_d9e1, 0x3b27_7e18_7187_98fc),
            (10500, 0x06e8_453d_2195_34f9, 0x418d_ee1a_9c78_8d4d),
            (12000, 0x934c_4686_7d07_64c6, 0xe7f3_d0cb_68ea_b6fd),
            (13500, 0x7a61_8147_06b8_4446, 0x54ba_48c0_1d41_124b),
            (15000, 0x4d5c_e953_b42d_4cac, 0x716e_16ef_6dec_8400),
            (16500, 0x54ba_abf1_0929_9ac0, 0xe9e9_7825_31b2_d674),
            (18000, 0x1114_9138_d003_36d5, 0x6019_4c26_3c57_e7f2),
        ],
        last: 0xc9e3_b286_8ce9_7183,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0xce3b_dd69_db38_b918, 0x9ad8_cf8c_3f76_3b75),
            (3000, 0x0458_e3c2_619f_bf2f, 0xa542_edf2_e9eb_fe15),
            (4500, 0xe350_f01b_2fb3_b91b, 0x3a16_38a3_aa82_74c0),
            (6000, 0x5422_5a6c_5915_0835, 0x8d8e_6f15_e74f_7332),
            (7500, 0x5ed7_9c25_5a8d_2a19, 0x897c_f3aa_778a_672d),
            (9000, 0x0950_327c_fb2c_e444, 0x044e_f935_30c6_a4eb),
            (10500, 0x9626_78e5_23e7_60d7, 0xd088_2cdf_d3c3_5107),
            (12000, 0xf973_04dd_edf8_4d90, 0x0c7a_656c_9a72_e260),
            (13500, 0x8b86_e6e3_39b4_c4ce, 0xf529_8c12_9cd3_8e39),
            (15000, 0xe568_2658_e4ce_79a4, 0xbf42_3d89_c9ff_3734),
            (16500, 0xce2a_7eff_5e50_e13f, 0x9118_ab09_f4e3_8e69),
            (18000, 0x1bc9_ba0d_9e7d_64b3, 0x3f98_68d4_03a9_1669),
        ],
        last: 0xa389_e9ad_52d3_d685,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x3818_dc91_145f_a3c7, 0xfa69_8414_fd0d_d7dd),
            (3000, 0xd091_dcc1_1f26_ff74, 0xae23_86ae_ef99_95e9),
            (4500, 0x99d7_f979_bb1d_853a, 0x96e3_7405_f446_c2ab),
            (6000, 0xc085_2cda_55be_9195, 0x5472_60af_fdb4_37a8),
            (7500, 0x3ec6_3a66_62a1_3ea0, 0xd1b2_2919_96ee_288a),
            (9000, 0x3af4_5230_5d8d_10fc, 0x1e12_e4b7_9801_5d27),
            (10500, 0x1702_468e_23d8_968e, 0xdd50_c308_7bca_1d30),
            (12000, 0x6566_dd75_0e2a_5079, 0xfa8b_958c_f6e1_259f),
            (13500, 0xcd10_3245_ec6b_069a, 0xb861_69b9_2bae_d509),
            (15000, 0x2d5b_0130_d151_18d5, 0x410a_a7f7_c59c_7bbe),
            (16500, 0x8740_46de_4f74_0b9c, 0x77b5_a0a4_8955_3db4),
            (18000, 0xdeb5_7579_e675_cc23, 0x444b_3c59_9e9f_a06a),
        ],
        last: 0xa717_4691_98e8_023c,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xfc85_0c35_670f_11a6, 0x6477_892f_7a94_a040),
            (3000, 0xf88e_1f2e_6eeb_5781, 0x2ee6_28be_d7ad_8dbb),
            (4500, 0x007d_5b35_9fe4_0fbc, 0x9719_b8c8_dc2b_a2ad),
            (6000, 0x04c1_fb93_3dc6_fa64, 0x5751_b575_e8dd_4429),
            (7500, 0x122b_c7aa_e72c_3316, 0x0174_643c_a3e2_0aff),
            (9000, 0xab20_6326_c785_1421, 0x3b87_3b98_de1d_76da),
        ],
        last: 0x70c2_c69c_be21_a147,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x765d_4dfd_6ffb_9b3f, 0x9857_5beb_efbb_ccac),
            (3000, 0xa3f4_d511_e97c_4233, 0x7187_20bc_16b6_afd9),
            (4500, 0x6f20_04b2_3f2c_7f93, 0xde9d_84ff_6d32_c37f),
            (6000, 0xe745_d187_c8d2_6512, 0x700a_31f0_d42b_abad),
            (7500, 0xd123_4c4a_31f8_b28e, 0xe60f_c3bf_b99e_542f),
        ],
        last: 0x1de4_49c3_005b_73a0,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x89a5_8977_9a87_5e90, 0x51ad_c270_a804_d686),
            (3000, 0x0576_d509_4f2a_3afa, 0xc9fd_2b30_a471_58b4),
            (4500, 0xc152_f7a8_ded2_b087, 0x2a6a_2eb2_bd70_e118),
            (6000, 0x34ac_f169_1c05_822e, 0x87e2_6c85_f093_041d),
            (7500, 0x6d59_b323_635a_b807, 0xba90_8653_fcc1_221b),
        ],
        last: 0xb909_2dc4_ce20_20c5,
    },
];
