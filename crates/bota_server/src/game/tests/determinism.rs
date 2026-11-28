//! The determinism contract: whole matches driven by seeded order streams
//! replay to pinned world, view and event fingerprints.

use bota_core::{Catalogue, map_of, rules};
use bota_proto::{
    AbilitySlot, Aim, HeroId, ItemId, ItemSlot, MapId, Order, Pick, ServerMsg, SlotId, TalentSlot,
    Target, Team, TickMode, UnitKind, UnitView, Vec2, WorldView, encode_frame_to_vec,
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

/// One pinned match: its map, seed and heroes, and what it must replay to.
struct Pinned {
    /// The map it is played on.
    map: MapId,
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
                target: Target::Pos(self.near(enemy_base, 600)),
            },
            4..=6 => Order::Attack {
                target: self.unit(view).unwrap_or(Target::None),
            },
            7 => Order::Move {
                target: Target::Pos(self.near(me.pos, 1_200)),
            },
            8 | 9 => {
                let slot = self.below(me.abilities.len() as u64) as usize;
                let aim = me.abilities.get(slot).map_or(Aim::Own, |held| held.aim);
                Order::Cast {
                    slot: AbilitySlot(slot as u8),
                    target: self.aimed(aim, me, view),
                }
            }
            10 => match self.below(3) {
                0 => Order::Learn {
                    slot: AbilitySlot(self.below(me.abilities.len() as u64) as u8),
                },
                1 => Order::LearnTalent {
                    talent: TalentSlot(self.below(u64::from(TalentSlot::COUNT)) as u8),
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
                    slot: ItemSlot(slot as u8),
                    target: self.aimed(aim, me, view),
                }
            }
            13 => match view.loot.get(self.below(view.loot.len() as u64) as usize) {
                Some(loot) => Order::Take {
                    target: Target::Unit(loot.id),
                },
                None => Order::Sell {
                    slot: ItemSlot(self.below(ANY_SLOT) as u8),
                },
            },
            14 => Order::Swap {
                from: ItemSlot(self.below(ANY_SLOT) as u8),
                to: ItemSlot(self.below(ANY_SLOT) as u8),
            },
            _ => Order::Put {
                slot: ItemSlot(self.below(ANY_SLOT) as u8),
                target: Target::None,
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
                slot: SlotId(slot as u8),
                team: if slot % 2 == 0 {
                    Team::Radiant
                } else {
                    Team::Dire
                },
                hero: HeroId(hero),
            })
            .collect(),
        map: pinned.map,
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 0,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        objectives: bota_core::map_of(pinned.map).default_objectives,
        runes: bota_core::map_of(pinned.map).default_runes,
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
            Ok(()) => commands.push(Command {
                slot: seat.slot,
                unit,
                order,
                queue: false,
                seq: 0,
            }),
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
    replay_with(pinned, horizon, Eyes::Side)
}

/// [`replay`] with drivers deciding from the given view.
fn replay_with(pinned: &Pinned, horizon: u32, eyes: Eyes) -> (Vec<(u32, u64, u64)>, Option<u64>) {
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
        for team in [Team::Radiant, Team::Dire] {
            fold(
                &mut digest,
                &ServerMsg::Snapshot {
                    view: world.view(team),
                },
            );
            fold(
                &mut digest,
                &ServerMsg::Events {
                    tick: world.tick,
                    events: crate::game_loop::visible_events(&events, Some(team)),
                },
            );
        }
        if world.tick.is_multiple_of(CHECKPOINT_TICKS) {
            checkpoints.push((world.tick, world.hash(), digest.done()));
        }
    }
    let whole = world.victor().is_some() || horizon >= match_ticks(pinned.map);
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

/// Ticks a whole match on a map runs for at most.
fn match_ticks(map: MapId) -> u32 {
    if map == bota_core::MAP2_ID {
        bota_core::MAP2_TICK_CAP
    } else {
        UNCAPPED_TICKS
    }
}

/// Replays the pinned matches on a map and checks them against their pins,
/// the whole match.
fn check(map: MapId) {
    for pinned in PINS.iter().filter(|pinned| pinned.map == map) {
        assert!(map_of(pinned.map).id == pinned.map, "the map is registered");
        let whole = match_ticks(pinned.map);
        let (checkpoints, last) = replay(pinned, whole);
        let expected: Vec<_> = pinned
            .checkpoints
            .iter()
            .copied()
            .filter(|&(tick, _, _)| tick <= whole)
            .collect();
        assert_eq!(
            checkpoints, expected,
            "map {} seed {}: checkpoints diverged",
            pinned.map.0, pinned.seed
        );
        if let Some(last) = last {
            assert_eq!(
                format!("{last:#018x}"),
                format!("{:#018x}", pinned.last),
                "map {} seed {}: the end diverged",
                pinned.map.0,
                pinned.seed
            );
        }
    }
}

#[test]
fn map0_matches_replay_their_pinned_fingerprints() {
    check(MapId(0));
}

#[test]
fn map1_matches_replay_their_pinned_fingerprints() {
    check(MapId(1));
}

#[test]
fn map2_matches_replay_their_pinned_fingerprints() {
    check(MapId(2));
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
        let pinned = PINS.iter().find(|pinned| pinned.map == bota_core::MAP2_ID);
        let mut cfg = config(pinned.expect("a pinned map 2 match"));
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
        .find(|pinned| pinned.map == bota_core::MAP2_ID)
        .expect("a Map2 match is pinned");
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

/// The world hashes of every pinned match played by drivers that see
/// everything, at each checkpoint within [`BLIND_TICKS`].
fn blind_hashes() -> Vec<Vec<(u32, u64)>> {
    PINS.iter()
        .map(|pinned| {
            replay_with(pinned, BLIND_TICKS, Eyes::All)
                .0
                .into_iter()
                .map(|(tick, world, _)| (tick, world))
                .collect()
        })
        .collect()
}

/// Prints the world hashes of the fog-blind replays, to record
/// [`BLIND_PINS`] afresh.
#[test]
#[ignore = "records pins"]
fn print_blind_pins() {
    for hashes in blind_hashes() {
        println!("blind {hashes:#018x?}");
    }
}

/// Whatever a side's view of a tick shows, an order given on that view may
/// name: no unit or item on the ground it was shown is refused as unknown,
/// over the first checkpoints of every pinned match.
#[test]
fn whatever_a_view_shows_an_order_on_it_may_name() {
    for pinned in &PINS {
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
    }
}

/// Asserts that every seat with a hero standing may name in an order every
/// unit and item on the ground its side's view shows.
fn each_shown_is_nameable(world: &World) {
    for seat in world.seats.iter().filter(|seat| seat.unit.is_some()) {
        let view = world.view(seat.team);
        let named = view.units.iter().map(|unit| Order::Attack {
            target: Target::Unit(unit.id),
        });
        let taken = view.loot.iter().map(|loot| Order::Take {
            target: Target::Unit(loot.id),
        });
        for order in named.chain(taken) {
            assert_ne!(
                world.validate_order(seat.slot, None, &order),
                Err(bota_proto::RejectReason::UnknownTarget),
                "tick {}: seat {} was shown what {order:?} names",
                world.tick,
                seat.slot.0
            );
        }
    }
}

/// Prints the fingerprints of every pinned match, to record pins afresh.
#[test]
#[ignore = "records pins"]
fn print_pins() {
    std::thread::scope(|scope| {
        let records: Vec<_> = PINS
            .iter()
            .map(|pinned| scope.spawn(move || replay(pinned, match_ticks(pinned.map))))
            .collect();
        for (pinned, record) in PINS.iter().zip(records) {
            let (checkpoints, last) = record.join().expect("pinned replay");
            println!(
                "map {} seed {} last {:#018x}",
                pinned.map.0,
                pinned.seed,
                last.unwrap_or(0)
            );
            for (tick, world, stream) in checkpoints {
                println!("({tick}, {world:#018x}, {stream:#018x}),");
            }
        }
    });
}

/// What a side is told must never change what the simulation does: driven
/// by orders that do not depend on the fog, the pinned matches replay to
/// these world hashes (four checkpoints, one in debug) however the views
/// are worked out. A change to the rules moves them; a change to what the
/// sides are shown does not.
#[test]
fn what_the_sides_are_shown_never_changes_the_simulation() {
    for (hashes, pinned) in blind_hashes().iter().zip(BLIND_PINS) {
        let expected: Vec<_> = pinned
            .iter()
            .copied()
            .filter(|&(tick, _)| tick <= BLIND_TICKS)
            .collect();
        assert_eq!(hashes, &expected);
    }
}

/// The world hashes [`what_the_sides_are_shown_never_changes_the_simulation`]
/// holds the fog-blind replays to, one list per pinned match.
const BLIND_PINS: [&[(u32, u64)]; 7] = [
    &[
        (1500, 0x63c9_bfb6_fd82_09ed),
        (3000, 0x431b_919f_b705_306d),
        (4500, 0x59e0_59b6_e1bd_c49b),
        (6000, 0x4365_e13a_6961_933a),
    ],
    &[
        (1500, 0xbf6e_ce68_4210_68a0),
        (3000, 0xe5d3_c44b_d467_b20e),
        (4500, 0x10fd_4884_087e_0901),
        (6000, 0x3d4c_b0a7_079b_f484),
    ],
    &[
        (1500, 0x1466_ed15_2c64_31f2),
        (3000, 0xa3e8_1e77_4e69_e136),
        (4500, 0xe3ca_9b56_930e_0168),
        (6000, 0x839c_817c_f88d_3430),
    ],
    &[
        (1500, 0x0268_a82a_ef0a_9ff1),
        (3000, 0x2af4_b55b_89c1_7e83),
        (4500, 0xe24b_3b77_d508_3c28),
        (6000, 0xde40_e7d7_f809_c147),
    ],
    &[
        (1500, 0xc909_a50d_e050_2e6b),
        (3000, 0xd4f6_515d_a024_6e83),
        (4500, 0x043e_788b_a7f4_add0),
        (6000, 0x0e31_6fc1_2f06_a286),
    ],
    &[
        (1500, 0x07a7_5a53_cab6_8ac4),
        (3000, 0x481a_48dc_a1ac_17ee),
        (4500, 0x041e_5484_fd4f_d68b),
        (6000, 0x313e_7a80_524f_5cba),
    ],
    &[
        (1500, 0x9ee3_4140_c09d_da34),
        (3000, 0xb677_d02f_b4a4_cfb6),
        (4500, 0xa967_fefc_5c25_7b9f),
        (6000, 0x8d8d_e2eb_d64e_d8bd),
    ],
];

/// M7B and M0 fingerprints include D1 observations, sealed teardown, saved death
/// attribution, and give-time learning refusals.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xaa61_9688_83e7_fdbf, 0xce5b_13f9_b70d_721a),
            (3000, 0x1efb_f3db_3017_eedd, 0xf0d1_6c26_8294_77b7),
            (4500, 0xf5f2_602c_3fd7_ea0e, 0x62da_1829_3186_a870),
            (6000, 0x08fd_078a_82fb_5b32, 0x861e_0858_3222_4264),
            (7500, 0xb62f_f59b_12a5_3f3e, 0x029d_397c_4cbb_31ac),
            (9000, 0xdac4_a706_cc0c_8cd7, 0xe597_8bb9_75e4_1aca),
            (10500, 0x77bd_d1b3_a447_ccc1, 0x9ee8_567d_79f4_810c),
            (12000, 0xc14f_234b_5522_b478, 0x4a23_d6cd_5b03_ca1e),
            (13500, 0x84e8_3c10_a179_8ee4, 0xfee3_d19e_e1b7_c358),
            (15000, 0xd703_ece4_94cc_40ef, 0x4038_2a1e_c481_0535),
            (16500, 0xb63f_4afa_8f6e_6d8b, 0x6b20_83db_938b_da63),
            (18000, 0x8b7d_6a3a_526a_0dcb, 0x66d8_91b7_bcca_e22c),
        ],
        last: 0xaa21_b2c9_c6c4_2764,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x5a2e_91c9_4189_353e, 0x6531_a6b9_03ef_deba),
            (3000, 0x8f6e_a72f_1d1c_a1da, 0xc976_ec3a_18a3_ee2f),
            (4500, 0x7e65_f06d_08b9_8a4b, 0x149e_27cb_5aee_cfd3),
            (6000, 0x6130_8cfe_5381_0715, 0x4fa3_7d93_be95_3e92),
            (7500, 0xa0fe_168a_ee84_abc9, 0x2ef4_06b5_552e_2539),
            (9000, 0xb98c_e5ef_b5be_e40a, 0xc33f_8a61_e0c3_9c94),
            (10500, 0x60c3_23f2_a19a_c1e1, 0x647e_75f4_3a55_cb03),
            (12000, 0x0bed_77c7_0a42_e909, 0xba88_d1e2_9b20_1c0e),
            (13500, 0xdd31_bd77_7959_e4d1, 0x955f_06e9_a078_8266),
            (15000, 0xacf3_bbb4_5799_76c4, 0xb398_579f_a8f4_ccc4),
            (16500, 0xa9e7_4e71_8f9c_902b, 0x1bf2_a407_6441_3c7f),
            (18000, 0x85a0_610e_677e_1319, 0xe55b_f622_775a_bccf),
        ],
        last: 0x8e29_313e_e719_9941,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0xdd77_51be_4462_98c7, 0x2c37_e56d_2727_c632),
            (3000, 0x3fb9_9bf3_8fd7_20ff, 0x9e82_8902_b095_0a8a),
            (4500, 0x602e_8f77_b59f_9a94, 0x2a79_ff88_fe96_463f),
            (6000, 0x5994_4d2e_df08_9921, 0x01fa_41bc_d0bd_b01f),
            (7500, 0x916c_f739_f010_450b, 0x5e49_28dd_554c_7587),
            (9000, 0xfb01_6ab9_9c2a_cb55, 0x33c9_5f33_7467_3577),
            (10500, 0xa233_6f60_2910_0794, 0xf235_d66e_39eb_d1c3),
            (12000, 0xfdc8_90ec_8d9c_915b, 0xfe15_687d_d121_d4fd),
            (13500, 0xb344_dff8_e4d7_d682, 0x248d_b2d2_787b_6abc),
            (15000, 0x8886_690e_5f1f_43f4, 0xaf6e_8e74_5daf_69a2),
            (16500, 0x4c8b_27a3_fd9c_62c0, 0x87e0_8530_87f9_fb9e),
            (18000, 0x0c92_2ff3_d5ad_dde1, 0xc677_2f90_4e03_9c05),
        ],
        last: 0x59d5_41b6_ad0a_8daf,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x7dc9_8861_0d01_dd96, 0xab23_f44a_264c_806a),
            (3000, 0xad92_e243_4ba2_84fc, 0x28db_608c_2bb7_0553),
            (4500, 0xe487_3efd_87c4_dafc, 0x794f_2908_466b_4ab1),
            (6000, 0x2e48_1e7d_fd5a_e45d, 0xe0d9_5192_7b81_95de),
            (7500, 0x5b10_8873_6aa1_2b24, 0x8074_e5ff_e654_903a),
            (9000, 0x6016_24da_1788_c691, 0xa628_788e_9aee_b84f),
            (10500, 0xb471_259b_1909_1955, 0x7cc9_66f6_fc9c_51eb),
            (12000, 0x2f35_2c7e_cb01_f5bb, 0x0cad_7324_42dd_1259),
            (13500, 0xb8ed_c92b_ef96_43e5, 0x2d2f_f3c7_6f71_3174),
            (15000, 0x09de_412b_90ee_d5f2, 0x1ed5_3413_2a6d_5f8c),
            (16500, 0xf8ca_8bd0_2ca2_9b03, 0x30eb_bc88_9c96_4126),
            (18000, 0xa290_a895_e4d1_dfbd, 0xbda0_86d7_b9a0_fecc),
        ],
        last: 0xfc57_d485_7e33_3bc9,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x086a_23bc_7406_7ce0, 0xafdf_a20b_466b_4b07),
            (3000, 0xef65_178c_efe8_705b, 0x5faf_b866_0ae5_774a),
            (4500, 0x1956_1e1b_e419_45a8, 0xb5ed_1685_03d7_b0dc),
            (6000, 0xf9b6_3f04_43b8_3406, 0xa511_dd3c_637d_863a),
            (7500, 0xee4d_d0e7_371e_81dd, 0xf97b_c4bb_967a_d943),
            (9000, 0xefda_9e93_77f3_4234, 0xcbe5_6348_4eee_2c15),
        ],
        last: 0x3943_629f_fbf1_c66a,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x6f2f_b17f_5f15_ee5d, 0xd0d7_33b7_9192_526a),
            (3000, 0xfe1f_99ba_5f91_1a3e, 0xf651_79cb_17a7_3bb8),
            (4500, 0xc64b_fb68_1c5a_c29a, 0xafec_109c_a9e0_d10d),
            (6000, 0x95de_84a3_471b_3ce9, 0x2ec4_bc78_a64d_e661),
            (7500, 0x174a_2c27_3352_3188, 0xda9d_582f_8b44_e1a4),
        ],
        last: 0x7155_08c1_d73b_10e9,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xfe58_0939_da9e_1312, 0x8110_c66b_a87f_0344),
            (3000, 0xa492_1710_5cdb_525d, 0x20b9_e415_8873_db71),
            (4500, 0xc095_b65b_711d_838a, 0x9606_cfaf_81e6_067b),
            (6000, 0x85e3_c756_f8e8_3363, 0x4660_e3f4_e59f_ed30),
            (7500, 0x08fa_7585_cfb8_56f2, 0x8411_3f76_06ee_6929),
            (9000, 0xd8c3_9959_7f7d_86e4, 0xcced_6cc0_c478_d495),
        ],
        last: 0xc67f_ce6e_2539_b783,
    },
];
