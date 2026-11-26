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
    for pinned in &PINS {
        let (checkpoints, last) = replay(pinned, match_ticks(pinned.map));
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
        (1500, 0x370f_a228_58a6_4994),
        (3000, 0x2212_6d5f_8d08_ee01),
        (4500, 0xd6c8_4741_8280_88fe),
        (6000, 0xc0f5_7fc5_e6b7_4a54),
    ],
    &[
        (1500, 0xeb00_eee1_fa99_9a05),
        (3000, 0x7817_6f0e_d62d_583c),
        (4500, 0xdd93_5029_b754_4b7c),
        (6000, 0x1d31_0d20_0c4a_b265),
    ],
    &[
        (1500, 0x1722_ee4d_7e84_a21b),
        (3000, 0x13e6_0a9b_38c5_fce5),
        (4500, 0xfa9e_eb5f_1408_a3eb),
        (6000, 0x8166_9cb0_8777_13ab),
    ],
    &[
        (1500, 0x4b6e_a3d4_c174_b998),
        (3000, 0x15c5_3209_4028_1030),
        (4500, 0x9cce_ebed_7243_e038),
        (6000, 0xfe83_2dc3_b2eb_b115),
    ],
    &[
        (1500, 0xeeda_14c0_d70f_f4d4),
        (3000, 0x7654_6d87_3d03_e227),
        (4500, 0xbb72_42a1_e618_7a96),
        (6000, 0x0472_5890_10da_fa4d),
    ],
    &[
        (1500, 0xc369_99ce_8ca1_86f3),
        (3000, 0x9ff0_62a9_7038_f77f),
        (4500, 0x5e88_b492_bfde_d766),
        (6000, 0xb683_727f_6fdf_882a),
    ],
    &[
        (1500, 0xe655_b422_a2fb_b914),
        (3000, 0x3ddd_a472_0f40_da66),
        (4500, 0x808e_3318_213b_8122),
        (6000, 0xcd75_c2d7_50b6_4168),
    ],
];

/// Every pinned match, recorded from the simulation as it stood when the
/// contract was laid.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x2cb5_9def_43a2_bc94, 0x4119_a519_650e_a2d4),
            (3000, 0xd15a_d907_f5f1_c868, 0xc8b6_c5dd_92ba_2123),
            (4500, 0x62c5_8778_1bad_311f, 0xca4b_d028_fcec_2528),
            (6000, 0x7d47_7124_c75f_a092, 0x39b0_952f_1b0e_d34f),
            (7500, 0x748c_1c45_a14a_e325, 0x8353_6fdf_bae5_1a9d),
            (9000, 0xecc6_77ea_6b3d_1310, 0x2bfe_261a_aabb_7530),
            (10500, 0xe698_7447_39e0_436f, 0x0561_b1e4_9809_b455),
            (12000, 0x656b_023a_e611_d82d, 0x06b0_2c8b_13df_5557),
            (13500, 0x92f3_39d8_2c51_46e1, 0xd7ce_44f0_0514_426c),
            (15000, 0x5931_5ce7_4f77_fd95, 0x2a46_8ed8_ed43_5476),
            (16500, 0xdb63_397a_601b_2623, 0x6dc0_7811_dcae_d75b),
            (18000, 0x077e_2b46_3fec_316e, 0x4848_9cb6_e184_2d03),
        ],
        last: 0x3fd6_5c3c_c60b_2ceb,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x436d_bb8f_354f_e2ae, 0xa66d_d6ed_ce51_4694),
            (3000, 0xae6c_4423_5e16_8790, 0x2cab_4bee_ab28_9f19),
            (4500, 0x690b_cc17_33c4_9671, 0x548b_2995_8d29_3574),
            (6000, 0x4b95_a463_a69c_7d15, 0x4bf1_75d8_9e2a_33fa),
            (7500, 0x8da3_0cbb_ed70_a2b2, 0xc74b_22ea_f912_ab79),
            (9000, 0x8866_6a16_c0cc_2cd5, 0x1bfb_0683_8fe8_43eb),
            (10500, 0xbc80_fbf7_ad14_6b52, 0xab52_749f_9c40_fe90),
            (12000, 0xba50_7295_a96f_9eb2, 0x9408_348e_651d_a638),
            (13500, 0x6e17_b932_9913_b429, 0xc2d3_251e_91d4_897d),
            (15000, 0x4e24_c79f_de65_66ca, 0xa29f_24d1_7bd6_af8e),
            (16500, 0x5dc3_c907_2df8_dbdc, 0x4885_0a84_4945_6cbb),
            (18000, 0x468c_82cd_b479_8530, 0xb25e_2437_8d1e_232b),
        ],
        last: 0xb9ba_baaa_cacb_28ee,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0xd55b_b525_5b9f_0c7c, 0xc806_ccf6_579f_f92b),
            (3000, 0x25df_29f8_edf7_5a99, 0xc845_3cf4_679e_b625),
            (4500, 0x1cec_e281_dc25_2d45, 0x41af_9fbf_506c_9bc1),
            (6000, 0xae01_b76b_85f4_6c04, 0x74d2_1b51_ff65_1c6d),
            (7500, 0x080b_40c3_ce7a_c275, 0x89c0_49ef_902f_d973),
            (9000, 0xd63d_eaf4_36d4_7c3f, 0x8fe8_b135_e44a_fb66),
            (10500, 0xb90a_9762_4cc0_4afd, 0xb65b_4f2a_8601_ab11),
            (12000, 0x7ede_5be7_20ee_948f, 0xc757_6bb6_4529_b8fb),
            (13500, 0x16aa_24af_c67b_c72d, 0xd85e_fbb1_d6c6_076b),
            (15000, 0xf037_83b3_1003_7a73, 0x6f36_7d73_bead_1bd9),
            (16500, 0x5ee9_5713_bf95_0e2a, 0xc8ad_5d9e_3676_a3be),
            (18000, 0x20fd_b1fd_7a60_60f3, 0xdcab_d089_fff7_ff37),
        ],
        last: 0xc6b4_2f49_cb31_651e,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x8556_f8ae_8cee_e845, 0x33ac_1fb1_b933_6f6f),
            (3000, 0x7e8a_736b_7b1b_c480, 0x3428_e08a_ae06_eb9b),
            (4500, 0x840a_bfc5_7378_d767, 0x9ebb_889d_ea02_ee83),
            (6000, 0x21f1_ea42_bd6f_8351, 0x323f_9e7b_978b_471f),
            (7500, 0xf939_6419_95cd_13e2, 0xa819_35fe_2601_39d9),
            (9000, 0x2442_9359_1667_4a17, 0x376d_935e_d111_82d0),
            (10500, 0x581f_a6d5_a104_c133, 0x7da0_5aba_e50a_1901),
            (12000, 0x5719_b2df_9333_d622, 0x7912_0a13_162b_f633),
            (13500, 0xb183_bfc0_9c50_aaaa, 0x1037_8e32_626c_415a),
            (15000, 0x3fd1_4239_ab84_0c31, 0x4a33_b6dc_e96e_540c),
            (16500, 0x15c6_7664_478f_5ba0, 0x8828_da3a_3923_fa10),
            (18000, 0xce0b_718e_5631_96e0, 0xace5_4185_09b8_776b),
        ],
        last: 0x3102_2acc_58dd_f35e,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x3ab1_55a1_02eb_562d, 0xc459_8025_2c50_eea4),
            (3000, 0x864a_0ca9_c101_65b5, 0xc2c7_8647_250d_53d1),
            (4500, 0x18b1_ca6e_166a_0dc2, 0xd7b6_6e12_6303_320c),
            (6000, 0x93cb_4d39_f127_7d9c, 0xeb4e_d736_8594_7282),
            (7500, 0xc6a5_8de7_3915_51f6, 0x994a_685c_4ec0_5872),
            (9000, 0xc526_4f07_2c55_57b9, 0x6186_2681_a578_741b),
        ],
        last: 0x4d33_4b44_8847_5910,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xf83b_2c5a_a56c_0b41, 0xa0d0_248a_7747_2245),
            (3000, 0xb10a_aaf3_6c91_5f61, 0xa9d6_5d0c_98b5_31a0),
            (4500, 0xd62a_1a68_f1fb_7a60, 0x2e99_371f_37f0_8f80),
            (6000, 0x39d5_8619_d0a8_447e, 0xf405_10d8_15dc_ae82),
            (7500, 0x6c7e_34f7_40c0_f556, 0xf63c_3ac6_f2a4_ff85),
        ],
        last: 0x9cae_abfd_3164_d16a,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xb0bf_28ff_ed19_e3db, 0x2abd_acfe_c5de_5706),
            (3000, 0xfca0_0be3_f9ab_0e26, 0xea00_b39e_fcb7_f891),
            (4500, 0xa851_a670_1b09_7aa4, 0x7090_5cac_274e_049a),
            (6000, 0x6dd5_4ea8_5113_b6da, 0x997b_ca8b_52af_a76f),
            (7500, 0x132f_3f19_9852_c22c, 0xf10e_c411_a051_dabb),
            (9000, 0xbeb5_d85f_f51f_afe4, 0x7334_10be_de6d_42f6),
        ],
        last: 0xcf25_1d46_0cf8_ab50,
    },
];
