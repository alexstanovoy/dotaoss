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
/// Range-goal A* pathfinding for cliff-edge casts and attacks (with anchor-retargeted route
/// reuse on moving targets) moves world hashes, stream digests, and final digests across all
/// seven seeds whenever units approach targets across blocked terrain.
/// Emitting `EventKind::Landed` on Pudge Meat Hook's latch tick moves only the encoded stream
/// digests and final digests of `dota+default` seed 1 (from tick 12000) and `demo+default`
/// seed 3 (from tick 6000); all 62 world state hashes across all seven seeds and the other
/// five seeds remain bit-for-bit identical.
/// Combat hitting, strike, death-attribution, lane-creep passive book, and courier-bar fixes
/// move world hashes, stream digests, and final digests across all seven seeds.
/// Order admission, channel handling, spell casting, timed ground push, illusion inheritance,
/// and creep-control fixes move only `demo+default` seed 3 from tick 12000 onward; all
/// checkpoints of seeds 1, 2, 4, 5, 6, and 7 remain bit-for-bit identical.
/// Jungle AI, neutral ability bars, Petrify orb cast, shrine/bottle/fountain rules, post-walk
/// disable expiry hold, building facings, and horn rune timing move world hashes, stream digests,
/// and final digests across all seven seeds.
/// Withholding the fountain aura during post-respawn invulnerability moves the `dota+default`
/// seed 2 world hash at tick 18000 (the other 59 world hashes remain bit-for-bit identical);
/// item cast-reach projection moves the encoded stream digests.
/// View projection alignment (native ability bar layout, enemy cast windup redaction, look ranks,
/// creep-hero and summon classification, Mischief disguises, and delayed ground blast landings)
/// moves only the encoded stream digests and final digests; all 62 world state hashes across all
/// seven seeds remain bit-for-bit identical.
/// Pudge Meat Hook catch order clearing (`clear_displaced_orders` on latch in `hook_hit`, leaving
/// orders issued during the drag intact) and hook/dismember parity fixes move only `demo+default`
/// (`MapId(1)`) seeds 3 and 4 (both featuring Pudge and Shadow Fiend): seed 3 diverges from tick
/// 1500, and seed 4 keeps all 12 world hashes bit-identical with stream diverging from tick 16500.
/// Both `dota+default` seeds (1–2) and all three `solo_mid` seeds (5–7) remain bit-for-bit
/// identical.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x1b6e_404e_7813_853e, 0xb77b_0118_c3b4_59d3),
            (3000, 0x1157_95d6_3933_7cfa, 0x7b89_2a89_1d31_6c9a),
            (4500, 0x3ed9_8dae_b7ca_0ac2, 0x8d52_29e0_5162_351e),
            (6000, 0x7a56_abc5_4809_2e22, 0x3b92_9521_7fba_5295),
            (7500, 0x5906_4c34_5e7d_97b9, 0x1747_3fdf_7326_76ca),
            (9000, 0x066f_f98c_1774_ec74, 0x142c_448c_e1a8_fd0b),
            (10500, 0xfc1b_8766_13e9_bb0d, 0xda01_b23f_9712_f5c1),
            (12000, 0x4299_3943_3e43_cf9b, 0xf1fa_ea99_4b37_cd0b),
            (13500, 0xbb2e_663e_ef05_cae8, 0x8165_f046_8aae_2451),
            (15000, 0x6743_7c31_2d25_25e2, 0x8bd6_e724_5dcc_ee6c),
            (16500, 0xde79_76fc_ee96_e449, 0xf315_d727_2505_a9dd),
            (18000, 0xa910_d889_5f58_a28e, 0x4395_1343_252e_93c6),
        ],
        last: 0xa574_e8fa_0a06_8c70,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xd639_5692_0a64_fc16, 0x1853_63d3_683a_27f4),
            (3000, 0xcd29_b826_2479_f0ca, 0x0a4d_4388_ffe0_4f00),
            (4500, 0xb893_a354_d071_bd59, 0xa3f6_68be_602f_df26),
            (6000, 0x0caf_1a1a_c565_825a, 0xd35c_a6b2_6554_6b40),
            (7500, 0xf7f6_1635_c8a7_223a, 0x1b0c_5c31_e976_2ce3),
            (9000, 0xdadc_cad6_476a_cd6d, 0x1787_2e0e_160c_b7f8),
            (10500, 0x8c45_55de_4691_420b, 0x0d62_1c33_0874_0520),
            (12000, 0x1bde_0b8e_bc63_6f60, 0x2ab7_a3c2_db68_b348),
            (13500, 0xbb60_37dd_1191_a5ce, 0x7470_95ff_2bbc_392d),
            (15000, 0x74c2_72dd_7646_a815, 0x9d71_e02f_02c6_43b7),
            (16500, 0x4490_6e65_0e4a_c18c, 0xb1ec_e3a1_95d0_be32),
            (18000, 0xa5a3_3cde_bc5d_31c9, 0xd4a6_3bf8_5d58_b9f9),
        ],
        last: 0xb930_59ce_da0a_54f8,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0x942a_b655_5971_d663, 0xb394_af90_6c83_2966),
            (3000, 0xb6a1_91d5_720a_c5ca, 0x934a_35aa_c152_5e65),
            (4500, 0x7c62_2afb_2249_0945, 0x784a_7934_2b09_4173),
            (6000, 0x3d19_68c9_a686_712b, 0x1948_2d6e_d6b4_9863),
            (7500, 0x9a91_d0f2_0120_2828, 0x533f_113d_95ff_80ff),
            (9000, 0x18a1_e80c_1b16_e732, 0xc27c_6153_ef72_52fa),
            (10500, 0x4a20_5ce9_f6fb_a867, 0xb084_4191_18c8_1c56),
            (12000, 0x4276_80c4_14a0_3a19, 0xad46_680a_baa6_167c),
            (13500, 0xd1b9_7064_3f44_90e0, 0x0a16_0e9d_b0f8_408a),
            (15000, 0xccee_c607_6947_7d15, 0x54bb_dbb3_d116_ea99),
            (16500, 0x5082_0056_1e9d_0868, 0x64f7_2bf5_0199_91a8),
            (18000, 0xcd8b_23ac_7297_89b4, 0xa6cf_c69f_39e3_de83),
        ],
        last: 0x59b7_3cca_0f67_dcd3,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x4bd2_45dd_c733_bf48, 0x4a7f_f0f8_27cd_3b2e),
            (3000, 0xcefe_0575_beb8_b64c, 0x7c54_0646_287a_cda8),
            (4500, 0xd67e_97b4_40e8_8c6c, 0xa126_fb9f_dca6_e8c9),
            (6000, 0xa432_ede5_171c_36e1, 0x9443_88ff_6232_8dc8),
            (7500, 0x94b3_f3aa_cb00_5a29, 0x33bd_60e1_f853_7cd4),
            (9000, 0xc172_3886_9dd2_cb66, 0xd2db_a42a_2b6d_328d),
            (10500, 0x1500_a8e8_1b6c_0020, 0xdf60_d675_d154_d00c),
            (12000, 0x0a0b_a90e_5e31_aa26, 0x0639_8ac4_ba1f_29c9),
            (13500, 0xda54_1355_857f_3b8d, 0x2b86_2e93_ea61_8943),
            (15000, 0x32a4_3e03_d779_b2ab, 0x2c8d_aeb8_29a7_ce09),
            (16500, 0x7a7f_f5d8_8030_bef9, 0xec71_6c56_4511_6989),
            (18000, 0xbaf3_53a5_9f07_ce12, 0xf299_4a7f_f25b_a3b3),
        ],
        last: 0xb323_0572_8b3a_1c22,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x7730_26aa_1efa_38da, 0x17bf_2bae_7713_1eec),
            (3000, 0x521d_335d_4cd8_9800, 0x66e6_1b6f_ae3a_f64a),
            (4500, 0x5c6b_a284_10c9_5e6b, 0x36ea_7e40_4315_534d),
            (6000, 0x0cb7_3d7d_9cd4_4bbf, 0x9ad3_00d8_1a07_185a),
        ],
        last: 0xf285_43c4_a401_b00c,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xb830_f7ed_f686_3773, 0x5a4c_9458_95eb_eb45),
            (3000, 0x86c2_0abd_feb6_6cd8, 0x18d3_b096_3a28_0b94),
            (4500, 0x8748_5e03_cadc_d26c, 0xa219_8414_4218_a22a),
            (6000, 0x900e_eec3_8c76_df5b, 0xb23c_f599_aa69_56fb),
            (7500, 0xc9ce_4031_275f_8dca, 0xdeb0_d87f_1dd6_cd07),
        ],
        last: 0x4d49_2802_f770_5c5d,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x5bdd_7b6b_2a6e_20b1, 0x2a36_bfca_e904_73a0),
            (3000, 0xb76a_e3b2_8992_e3e7, 0x45e5_e3d6_af01_3964),
            (4500, 0xd550_cfd0_0e70_7add, 0x75c5_6eea_c6b7_860f),
            (6000, 0xfa5e_0914_9c90_e28c, 0x656d_449c_fcf1_80b2),
            (7500, 0x2ccb_35ac_8a05_76e6, 0x7f79_f660_c339_8cf5),
            (9000, 0x3ed7_70f6_7ba1_e1ef, 0x4dd6_2211_b1c5_725e),
        ],
        last: 0x6912_00da_4d1b_42a6,
    },
];
