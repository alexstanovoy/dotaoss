//! The determinism contract: whole matches driven by seeded order streams
//! replay to pinned world, view and event fingerprints.

use dotaoss_core::{Catalogue, DOTA_ID, SOLO_MID_TICK_CAP, map_of, rules, rules_for};
use dotaoss_proto::{
    AbilitySlot, Aim, HeroId, ItemId, ItemSlot, MapId, Order, Pick, RulePreset, ServerMsg, SlotId,
    TalentSlot, Target, Team, TickMode, UnitKind, UnitView, Vec2, WorldView, encode_frame_to_vec,
};

use crate::game::{Command, Fnv, MatchConfig, MatchSecrets, TrustedCommand, World};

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
fn decide(
    world: &World,
    drivers: &mut [Driver],
    digest: &mut Fnv,
    eyes: Eyes,
) -> Vec<TrustedCommand> {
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
            Ok(()) => commands.push(
                Command::unit(seat.slot, unit, order, dotaoss_proto::QueueMode::Now, 0).into(),
            ),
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
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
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
        let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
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
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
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
        let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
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
/// A body that goes on with its turn after a stop, and an item that remembers which heroes have held
/// it, move every world hash and stream digest of all seven seeds from tick 1500. The turn alone
/// gives the matches another course: seed 5 ends before tick 9000.
/// Rot that burns on for the half second it lingers on who has walked out of its cloud (live Dota
/// 7.42a, build 7029) moves three of the four matches with Pudge. The first difference in the world
/// is such a burn in each: `dota` seed 1 at tick 7478, seed 2 at tick 4916, `demo` seed 3 at tick
/// 3073. Seeds 4 to 7 keep every hash and digest.
/// Protocol v2 wire freeze (`Beat` animation timing, `own`-grouped fog redaction, unified action
/// and payment records, compact `WorldView` and `MatchInfo`) moves only the encoded stream digests
/// and final digests across all seven seeds; all 61 world state hashes across all seven seeds
/// remain bit-for-bit identical.
/// Protocol v2.1 view projection updates (`LaterFact::ChannelTotal` and `AoeBonus`, authoritative
/// `OwnAbilityView::range` via `reach_of`, dynamic `WorldView::sights`, attached `UnitView::host`,
/// `UnitView::look`, unreduced white base attack damage on `StatPanelView`, and visible enemy
/// learned talents) move only the encoded stream digests and final digests across all seven seeds;
/// all 63 world state hashes across all seven seeds remain bit-for-bit identical.
/// Bar-swap projection, `StatusFlags::NO_HEALTH_BAR`, ability `EventKind::Proc` (Anti-Mage
/// Mana Break), and folded `Count::Rows` stable keys move only the encoded stream digests and
/// final digests across all seven seeds; all 63 world state hashes across all seven seeds
/// remain bit-for-bit identical.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xc35a_78f6_a612_48b2, 0xc1ea_aaca_25b6_d304),
            (3000, 0x0595_f888_461a_d65f, 0xd7b8_76c1_cee6_064b),
            (4500, 0xef5d_7201_a321_e8df, 0xaf38_36f0_8144_1776),
            (6000, 0x4e42_1a2f_2a53_1eed, 0xa2e1_c125_565a_6f44),
            (7500, 0xac59_6213_7e61_a6fb, 0xc062_a6c4_167a_e8ae),
            (9000, 0xb254_75d6_1441_06fb, 0x2b26_cf36_b939_86a6),
            (10500, 0x2a2f_98dd_5e87_d1ef, 0xd947_5c82_a27c_9e7d),
            (12000, 0x3ebc_4c33_4f4d_cb9c, 0x0a0e_83e7_339e_0c5b),
            (13500, 0xc9a3_cf73_cc92_02f9, 0x5db8_fc74_4efa_a7c3),
            (15000, 0x0e73_9535_a66a_d87f, 0xd28e_0131_4105_132f),
            (16500, 0x6cdc_35a2_edb4_19a8, 0x3443_03f4_6ddd_8167),
            (18000, 0x46ea_bc10_c7c8_a452, 0xa47e_12f1_3c00_0e72),
        ],
        last: 0x821f_58a6_a082_a226,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xf168_abee_71ad_29e9, 0x911f_59c0_4fa6_95be),
            (3000, 0x9a6c_2491_7393_3f35, 0x05df_b8ed_12e2_e7a6),
            (4500, 0x1a19_75a1_efee_33e4, 0x71da_05ec_c679_4708),
            (6000, 0xdb8d_33d9_2c8f_1d4c, 0x9775_688f_277b_0739),
            (7500, 0x1e47_a8b5_5265_9faa, 0xa7e7_f63e_cf06_bca4),
            (9000, 0x0564_fa1c_6fe4_3d22, 0xaf07_cab7_f009_4700),
            (10500, 0x8b5c_2269_99f0_60d7, 0x8f94_7539_b2f8_5458),
            (12000, 0x62ee_b007_f241_ab52, 0xec41_cc32_ea3c_782c),
            (13500, 0xbe35_777e_f036_b41d, 0x48dd_ab86_4172_09c2),
            (15000, 0x74d9_6be8_d3aa_6101, 0x8d81_fd2f_3430_67f5),
            (16500, 0xa89b_033d_fe21_c8fd, 0xa399_254c_ca5c_6212),
            (18000, 0x2675_5afc_5794_001f, 0xd5a2_61f4_6aa7_6845),
        ],
        last: 0x4f94_1087_45f6_a57c,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0xc328_a0cc_c9ef_2eff, 0xebd6_75e7_321c_ddf7),
            (3000, 0xb826_2261_bc79_f24d, 0x7cef_4d76_2ecd_500d),
            (4500, 0xd350_c2ef_932a_76b8, 0x7aa0_9719_5a53_b5b7),
            (6000, 0x4443_40bc_84de_2a0c, 0x79e3_bc9e_4d94_9088),
            (7500, 0x4ab9_a3b3_bbb1_0e24, 0x67c2_335a_37f4_6bd4),
            (9000, 0x819e_ef66_036d_daa2, 0x89e5_2f23_e249_836b),
            (10500, 0xdacb_63bc_95e0_64f8, 0x15c6_59d8_6e4c_c424),
            (12000, 0x4ca3_84b4_f098_30f5, 0xf2ec_3161_ffd4_3d31),
            (13500, 0xc9c7_535c_824c_2a89, 0x30d5_4346_1745_2824),
            (15000, 0xafea_e499_c7a2_6944, 0xcbfc_9eb7_a18b_6e4d),
            (16500, 0xc948_88ac_151f_b3e5, 0x7693_349b_b5d9_d2b9),
            (18000, 0x2bd1_b6e5_8695_f6c2, 0x7d02_ad94_91d2_053d),
        ],
        last: 0xe3c7_4847_6cb9_8a5d,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x02f5_a920_73f6_c246, 0x5d5d_4c35_af2d_95a8),
            (3000, 0x217a_6798_7136_d369, 0x5a6a_65f2_c034_80a4),
            (4500, 0x8b82_594b_4f83_fc40, 0x843b_fcfe_9378_d537),
            (6000, 0x6bbe_174d_40ba_ec05, 0xf40a_0f2b_1b6c_8e4f),
            (7500, 0x9ff5_0477_2e79_edd2, 0x28a7_2fe7_e865_05cd),
            (9000, 0xb6a8_08b0_8e70_1bcb, 0x863e_8b7b_7eb4_f44a),
            (10500, 0xfe75_502d_7d06_d293, 0x90ea_2063_66cc_5fff),
            (12000, 0x09b1_893e_dad8_39e1, 0x4691_3e4f_0675_580d),
            (13500, 0xde45_e812_d4ec_3445, 0x7068_3f09_b363_2eb7),
            (15000, 0x05a2_251e_2a1f_1ff0, 0xb491_1c27_21de_9174),
            (16500, 0x1b1a_27fc_5cee_a270, 0x840a_fe01_c49f_5105),
            (18000, 0xfbb6_9eb5_5793_e8db, 0x281b_9174_736f_bc3d),
        ],
        last: 0x8544_c565_7ed7_6ddf,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xe966_6217_c8eb_d7b1, 0x6276_9af4_5b65_d019),
            (3000, 0x74a9_bcb1_c3ed_dc72, 0x611f_2743_e8bd_b1e1),
            (4500, 0x8aa3_36b7_a5a5_82dc, 0x5f89_7f2f_21dd_0d36),
            (6000, 0x13a3_b493_24f8_1063, 0xd570_1b31_7124_1a70),
            (7500, 0x38b5_1c99_a089_ae6f, 0x2a65_0f6f_b38b_9bc0),
        ],
        last: 0xbd01_31bb_25fb_abed,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x7085_b56f_183b_7795, 0x9187_8b77_1787_a050),
            (3000, 0x1471_9cf6_cc4f_2b75, 0x20ce_9af7_15fe_ee48),
            (4500, 0x8b84_2c14_1f1e_a10e, 0xaaa4_c543_fa48_4523),
            (6000, 0xaae3_7a11_924d_edb6, 0x1a2a_f109_a0a5_3f2f),
            (7500, 0x691d_6ead_593b_94d3, 0x09b9_7b8a_d4b6_7d19),
        ],
        last: 0x0c35_68b9_6bf2_da17,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x6c1a_c785_82bb_7778, 0xfdfe_e4cc_e1fd_f9ec),
            (3000, 0x6f55_4895_e17c_1a80, 0x300f_3bd0_0379_430e),
            (4500, 0x52ef_2f6e_d603_b104, 0x6a2f_44e9_d302_c1ca),
            (6000, 0x65df_fe73_997f_f45a, 0x1180_bcf3_b99d_997b),
            (7500, 0x0fe7_7b69_6376_4f59, 0x109a_8588_3370_2aa6),
        ],
        last: 0x6628_f161_72cf_8dda,
    },
];
