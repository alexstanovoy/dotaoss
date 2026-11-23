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
        (1500, 0x8774_fbc8_ed48_a219),
        (3000, 0xfb61_bd6f_12f7_9e5d),
        (4500, 0x8e9f_2cb4_7d8c_b97c),
        (6000, 0x0867_2692_ae7e_53ff),
    ],
    &[
        (1500, 0xbdbe_c586_c669_ab76),
        (3000, 0x2843_f860_cafe_6f67),
        (4500, 0x2dba_75f6_7d95_ba4b),
        (6000, 0x3923_2c90_196c_8518),
    ],
    &[
        (1500, 0x1a84_ed58_3eab_64d6),
        (3000, 0x27bd_3995_b175_5aff),
        (4500, 0x18ce_5278_110e_b4ed),
        (6000, 0x1304_d938_5843_1b79),
    ],
    &[
        (1500, 0x96d6_7a98_95ca_0e4c),
        (3000, 0x75fb_59dc_975e_f66e),
        (4500, 0x0db5_4a22_c7a9_227b),
        (6000, 0xd325_2eed_ce95_2aef),
    ],
    &[
        (1500, 0xf6cf_e755_8061_a840),
        (3000, 0x05e3_1106_a5eb_2c25),
        (4500, 0x8ec5_eb28_b23c_c96d),
        (6000, 0x3ac1_d81b_d1b0_2d07),
    ],
    &[
        (1500, 0x8b14_cc1d_0e1a_56f3),
        (3000, 0x50d8_7150_2404_da6c),
        (4500, 0x7ecc_8650_77f2_7a04),
        (6000, 0xbc7d_1788_2b09_1092),
    ],
    &[
        (1500, 0xb559_33db_a5db_f7ca),
        (3000, 0xe1a9_8e8d_6121_319f),
        (4500, 0x2f1c_55fa_b35a_23d1),
        (6000, 0x6a7d_a6fd_c72f_edc5),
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
            (1500, 0xacb8_63e2_d452_04a4, 0x56b6_e475_d756_3781),
            (3000, 0x7ffa_0aa4_3523_5b48, 0xa059_82fc_bf2e_45be),
            (4500, 0x0345_8a43_295a_471b, 0xbb27_e16e_5216_08d9),
            (6000, 0x40e8_d2a9_6ac9_9d64, 0xa6e0_a4e7_e6a0_caf3),
            (7500, 0x076d_72a4_c178_1474, 0xf841_f637_c40e_2d64),
            (9000, 0x9b2a_b69b_1fbf_09ce, 0xd4cb_ce57_b508_7c53),
            (10500, 0xf095_90a7_9b14_e3f5, 0xf3eb_1fef_2a81_2d6f),
            (12000, 0xc4ba_db3e_ce9c_e018, 0xef39_8dfa_c676_fa3c),
            (13500, 0x0312_6267_e1a9_7789, 0xeb88_f138_527a_53cb),
            (15000, 0x0e0a_9370_fe5a_27c3, 0x4132_f660_ae31_99a7),
            (16500, 0x2895_9fbc_4124_98b8, 0xbbdc_10fa_a81d_e30f),
            (18000, 0x2d45_4948_66d8_0199, 0x9498_e848_b849_6080),
        ],
        last: 0xa4b7_b32e_042c_2835,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xe6ed_0d07_5009_35eb, 0xd57d_98e0_5130_c2c8),
            (3000, 0xd313_bb0f_4f83_b002, 0xca4c_d129_c97d_c393),
            (4500, 0xd073_0597_9186_349a, 0xa1fb_bbd4_16b9_2257),
            (6000, 0x0b7d_e2ba_24c4_298a, 0x17fc_bed2_b91f_1ce3),
            (7500, 0xc1b8_42e6_5ebb_9efa, 0x7dc3_5593_d836_a396),
            (9000, 0xd5d9_a2b2_4de7_1a0e, 0x3b4a_a485_37d3_ea3b),
            (10500, 0x7184_0e58_a1dc_85da, 0x4c62_4606_f9ba_f664),
            (12000, 0xbf0e_52c6_d289_a191, 0x9605_6ca2_8166_4039),
            (13500, 0x16a5_1191_b13a_b0bd, 0x41f9_e87a_0056_d457),
            (15000, 0xdea2_183b_1811_e005, 0x3ac3_d041_5503_0f20),
            (16500, 0x6326_33d2_c243_632c, 0xf2b1_64b7_fc91_dcf7),
            (18000, 0xc238_dfd5_d8eb_166c, 0x8490_78ec_5dec_0bb5),
        ],
        last: 0x8775_5102_0019_dc32,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0xae32_1566_d7e7_7743, 0x49e2_3720_a090_ddf1),
            (3000, 0xa8fa_3032_bd56_221b, 0x5a1d_16ed_6e14_d14e),
            (4500, 0x48bc_c6c9_e79c_36a0, 0xfa26_73f9_4a9f_2972),
            (6000, 0xdc6c_07e2_c67b_3abf, 0x4971_c9bd_a676_4735),
            (7500, 0xde1d_e962_e22f_06cd, 0xb80f_ab2a_f30f_1b40),
            (9000, 0xc653_7c69_96f4_4fd3, 0x8cef_b3d4_7d7d_4464),
            (10500, 0x081a_256b_1df9_e10c, 0x741b_4335_7995_0784),
            (12000, 0x0aba_283d_d628_7937, 0x3665_4a98_f9df_a09e),
            (13500, 0x0f31_7f9d_ea9a_8ba5, 0xf27a_de5c_9dd0_78a7),
            (15000, 0x0917_5f54_13b8_78e2, 0xbfce_1f0a_6247_7a4c),
            (16500, 0xbd72_4ad2_2ecc_8e0e, 0xaabc_95b4_e6df_3e72),
            (18000, 0x890e_5868_1b3e_0c31, 0x72dd_f264_bac3_d97d),
        ],
        last: 0x5672_300c_d1f0_9449,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x9ebf_da5a_e8bc_b203, 0x5272_e7ab_981c_dc4d),
            (3000, 0x1dfa_f587_e492_9f86, 0x24d0_c4c0_a44c_0ae9),
            (4500, 0x6281_dfe8_7551_a615, 0x4281_81ef_f0a1_2223),
            (6000, 0x6e5d_db6f_a441_8471, 0x72a6_e7d2_a7ac_0bd4),
            (7500, 0x5576_df78_81ac_da17, 0x67f4_ba3d_c3b8_1823),
            (9000, 0x9893_7145_afcc_4841, 0x3e3c_c5cb_ab09_8ef7),
            (10500, 0x043c_3384_14e1_808a, 0x38ec_1e58_b958_15df),
            (12000, 0x9747_b3a0_7cab_80c8, 0x0bb5_ea58_0c87_6780),
            (13500, 0x5867_3a92_f11f_7876, 0x7bba_8651_8432_8c21),
            (15000, 0xd1d7_60fe_8cc8_d8d5, 0xf512_e975_1518_88e6),
            (16500, 0x70f0_e6c8_3c8b_edf9, 0x9b96_8043_508c_1da1),
            (18000, 0x3f18_cf5b_e4fd_bc4f, 0xf745_4e50_9b1e_6439),
        ],
        last: 0x8d18_e5bc_1cdf_0641,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x0cf0_bd00_7182_ae1e, 0x5a9a_a029_380d_1d71),
            (3000, 0xcf5d_02f9_4721_2854, 0x9110_176f_983e_3513),
            (4500, 0xdb18_ead7_82ca_6362, 0x41f7_56a1_73e5_dacd),
            (6000, 0xd35b_a971_75c2_312b, 0xe0f2_7eb8_6213_1f47),
            (7500, 0xd48a_0477_e93f_1c82, 0xd707_d38e_5e33_5e8e),
            (9000, 0x6bc1_a1c6_95d7_358d, 0xc60f_76ed_4f81_cb61),
            (10500, 0xcabf_251c_5abd_8770, 0x54b0_e874_752a_3628),
            (12000, 0x650b_d2b3_5020_48b2, 0x0cc7_6cf5_edf1_ba3d),
            (13500, 0xeca4_d9c3_d38e_c11f, 0x6ba5_83b4_c6aa_752c),
        ],
        last: 0x4c22_d3bd_06b2_cd42,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xdda9_fb95_f6bd_95c3, 0xff38_f3bd_e6f3_d9c3),
            (3000, 0x4698_7aa8_5e6f_1b22, 0xad85_8ac0_dbcb_f304),
            (4500, 0x9fcb_f0ab_e784_7cf2, 0xa72c_7f97_58fb_629d),
            (6000, 0xf12a_1e4b_e1e9_b93c, 0xe270_2fe5_4b44_9a65),
            (7500, 0x7c9d_82e3_756c_dd20, 0x88c2_9729_22b1_5de1),
        ],
        last: 0xae2b_9a88_381b_85ed,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xeea6_d443_0189_0738, 0xd92f_79ad_192e_e27a),
            (3000, 0x8560_f2b8_3e89_1608, 0x22e1_5dc6_85fc_cb3c),
            (4500, 0x7d4a_1063_b5f1_de64, 0x988f_b92e_4e85_ed1d),
            (6000, 0xbb4e_caa9_1bd7_f3f1, 0x8d29_9bb8_7ced_db08),
        ],
        last: 0x5205_5f4a_9aaf_8c5b,
    },
];
