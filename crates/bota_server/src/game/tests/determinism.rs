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
        (1500, 0xfbf5_8235_b441_65ed),
        (3000, 0xdc5f_eb29_1fc1_d99f),
        (4500, 0x12b0_21da_aff0_dc73),
        (6000, 0x61e6_9657_28d2_449f),
    ],
    &[
        (1500, 0xa606_57fc_bacb_44d9),
        (3000, 0xbe5c_2c12_25b5_41ca),
        (4500, 0xa944_8235_d06a_1207),
        (6000, 0x6019_b450_5bed_cae3),
    ],
    &[
        (1500, 0x7ebd_8318_9f33_ee5d),
        (3000, 0xc451_de2e_521c_ddb0),
        (4500, 0xf37e_d8e1_2e5e_486a),
        (6000, 0xb833_018d_f0ad_f9df),
    ],
    &[
        (1500, 0x9ef1_b009_1545_ecfb),
        (3000, 0x6dca_4b1e_08b5_f79a),
        (4500, 0xbc9c_a1f8_f30a_c159),
        (6000, 0x289a_a355_d5fc_ff88),
    ],
    &[
        (1500, 0xe342_d03f_1b86_dac1),
        (3000, 0x5bbf_1e5d_24ad_a1fc),
        (4500, 0xb07d_9601_bf22_36ae),
        (6000, 0x9f21_eccd_19b1_60d9),
    ],
    &[
        (1500, 0xb700_a6f8_8618_c992),
        (3000, 0x6b68_7847_e3fc_9388),
        (4500, 0x9cee_8fbc_9778_f185),
        (6000, 0x1661_b535_44a8_ac3b),
    ],
    &[
        (1500, 0xd1bb_9752_1056_df0f),
        (3000, 0x4647_b1d0_594a_48c1),
        (4500, 0x7eef_2554_0487_255c),
        (6000, 0xcf79_74ea_3b08_6234),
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
            (1500, 0xb0a1_59be_013a_3939, 0xcd9c_4d19_dd5a_db9b),
            (3000, 0x0a9b_cae8_dc64_c44a, 0xcc86_c108_0fa0_65ee),
            (4500, 0x39a4_76ad_c949_5c02, 0xa8d5_863b_3d9d_0fa3),
            (6000, 0xdaab_06b9_2e52_1655, 0xdbc1_0e57_1f11_28bd),
            (7500, 0xbee4_b057_a54f_dfb1, 0x2fb7_84ee_2ca7_e980),
            (9000, 0xa61c_f7f3_0400_401f, 0x9ff8_ed4b_8c4b_9cd1),
            (10500, 0x2867_fe87_c8d5_af5f, 0x9773_a89e_bd7f_1290),
            (12000, 0x37ee_3a85_f058_087c, 0x092c_fe21_c9a9_5ac2),
            (13500, 0xf983_2ef0_4368_5c1f, 0x61b0_e261_f41e_2b76),
            (15000, 0x0676_a6eb_888d_ff4b, 0x67b1_ec14_c318_ac6e),
            (16500, 0x7614_5576_89f9_e27f, 0x504d_5bcb_ba26_54fa),
            (18000, 0x632d_463b_dc7b_d38b, 0x977b_e14a_ab0d_d1fc),
        ],
        last: 0xb9c7_9606_e4f8_900f,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xa91a_ad23_5db1_fd50, 0xd1ff_3926_2ca3_eacc),
            (3000, 0x9134_cf3b_40de_35c3, 0xbf9e_e9d4_6fa9_43d7),
            (4500, 0x2cea_6fc4_f812_bf0d, 0x2fb4_f8ca_75e4_c9e5),
            (6000, 0xf7e2_6fda_834b_1be2, 0x83f8_df34_8488_0348),
            (7500, 0x0e77_1e44_2791_de0d, 0xfce3_f40b_35c7_991e),
            (9000, 0x5006_95bf_416e_efdc, 0x39d7_d085_684e_05ae),
            (10500, 0xd415_fffa_1e20_1af8, 0x2df5_0280_4abe_7d93),
            (12000, 0x79ca_1ee4_dfc1_ddc4, 0xad45_7cb2_7a57_9f3c),
            (13500, 0x6f6d_b7a6_1e54_ff2d, 0xf848_55df_c440_0104),
            (15000, 0x69d4_44ae_1871_6567, 0x12f7_1580_23dd_ace0),
            (16500, 0xb85d_b984_2856_831e, 0x9214_3424_72a3_5319),
            (18000, 0x597c_316c_6a2b_f935, 0xe026_9a7c_47b7_933f),
        ],
        last: 0x3db0_5268_51da_22bb,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0x8004_6bcf_ae5e_fe6b, 0x5b96_8588_6ac1_bb5a),
            (3000, 0xe22c_149b_38bf_1730, 0x2dce_d6ea_01a6_d0f2),
            (4500, 0x250d_6264_1ed2_2528, 0x7b4c_60f2_1ce9_9f0b),
            (6000, 0xd008_d429_ba57_dd21, 0x8a6d_a1f6_7d06_f81e),
            (7500, 0x404c_8d43_45e9_0050, 0x269b_9cbb_f3a0_8abd),
            (9000, 0xdede_568e_29f3_a6eb, 0xb371_fbb8_aed4_772a),
            (10500, 0xa672_821d_b323_87a9, 0x6490_64e0_7c3d_f4e5),
            (12000, 0x8045_064c_743f_c02a, 0x2228_09bf_2f66_af16),
            (13500, 0x4416_bf25_2ac4_ed96, 0x8602_605c_4241_cbbc),
            (15000, 0x48a8_f55e_eebe_0d89, 0x97d1_ac98_a655_4dcf),
            (16500, 0xacd3_8e54_ef1e_072f, 0xf6e7_3dca_016e_e9ce),
            (18000, 0x4c42_ef87_a2a0_53ae, 0x6abd_bff4_2385_a029),
        ],
        last: 0x0bb0_ce39_988a_24ce,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0xedf4_1b87_ef08_0700, 0x4657_a372_e179_8d6f),
            (3000, 0xbfc2_0207_dcd9_92ef, 0xffb5_e64c_c401_a03c),
            (4500, 0x08f1_fe80_0693_fa81, 0xbd91_56fd_15c3_15af),
            (6000, 0xae5c_4a05_cd0c_7853, 0x878f_3458_f22f_511c),
            (7500, 0xde99_f2cb_842e_7194, 0x87eb_f37c_5def_6802),
            (9000, 0x3ce2_7418_3573_53ee, 0xb959_8c5f_f320_eb86),
            (10500, 0x338f_4ebf_2252_b84e, 0xa0ad_7e85_4a52_8bef),
            (12000, 0x072a_c008_173f_fdd8, 0xdac6_13db_8a2c_c013),
            (13500, 0x5e7c_7873_cf14_2d50, 0x3945_c00d_b547_292d),
            (15000, 0x3d3e_df84_b45c_a757, 0xbc75_ea01_4905_f10a),
            (16500, 0x0354_aeb6_896f_15aa, 0x6653_cc16_d917_6f06),
            (18000, 0x2377_4d38_d017_7235, 0xffa3_3346_832c_d6d0),
        ],
        last: 0x2aea_90dd_6c57_6daa,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x0ba6_326f_b0d8_878b, 0x9c6b_dae4_ab5d_b3e9),
            (3000, 0xd55d_f8b7_9435_1c0b, 0xac16_e650_2a45_706f),
            (4500, 0x4991_a2eb_eee7_af78, 0x3365_872d_b868_a9ff),
            (6000, 0xc1d8_3b5a_c5c6_4b12, 0xc508_2adf_bea5_8ef4),
            (7500, 0xa349_eff6_5acc_c41b, 0xe115_460a_5315_daf3),
            (9000, 0x5bc6_a4fb_0e9d_b1f4, 0xb9ef_bee1_b716_c3bc),
        ],
        last: 0x3df3_a82e_1006_f11f,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x905c_8ef5_731b_9a24, 0x7567_af13_1461_b67d),
            (3000, 0xb438_f547_e497_c62a, 0xc339_ebd3_64ae_facd),
            (4500, 0xbc99_31f6_d71e_0357, 0x3bb5_b6bc_76e2_9c80),
            (6000, 0xa29f_2092_c246_e05c, 0x58a7_ea29_9738_cfbc),
            (7500, 0x4f2c_8544_acb1_2d2d, 0xffb9_9f24_563e_109a),
            (9000, 0xfb83_1f7a_c990_f518, 0x6e31_d536_7667_d67f),
        ],
        last: 0x5199_c6c7_cef5_ae6a,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xd3f3_8bbe_958e_aeaa, 0x18ba_e122_1821_c4a9),
            (3000, 0xfbef_b019_2d35_b483, 0x0d95_333c_0c66_4718),
            (4500, 0xdf63_8438_22f7_e0c3, 0x37ab_9ae4_60d4_93b4),
            (6000, 0x6312_cb37_e013_1a16, 0x2d3c_572b_84b5_cefe),
            (7500, 0xd166_eb13_6388_0efb, 0x324d_dd34_fc5c_a7ad),
            (9000, 0x1e99_8afd_04de_28d7, 0x4834_a938_09ff_19b1),
            (10500, 0xb2f3_71ec_1ffc_ae6a, 0xd1ae_a52e_490a_3d4b),
        ],
        last: 0xaf32_eb99_7ec1_6b1d,
    },
];
