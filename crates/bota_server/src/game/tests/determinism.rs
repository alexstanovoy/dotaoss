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
        (1500, 0x7481_58cd_59c7_2f46),
        (3000, 0xc58e_74c3_bf42_ac72),
        (4500, 0x5ab5_d65a_fb69_574a),
        (6000, 0x16f9_6cba_25f7_7571),
    ],
    &[
        (1500, 0x46b5_271b_df91_7eef),
        (3000, 0xad60_c679_2483_b43e),
        (4500, 0xf2fa_b9ab_483d_4b30),
        (6000, 0xeb4e_cd65_fd5c_bb2c),
    ],
    &[
        (1500, 0xbd80_d651_b1d9_03f5),
        (3000, 0x7e0d_c5f9_a09e_030e),
        (4500, 0x51f7_bd27_3109_455c),
        (6000, 0xadae_a669_037d_8b70),
    ],
    &[
        (1500, 0x5986_dc5a_99d9_af1a),
        (3000, 0x19a1_eefe_6f31_6726),
        (4500, 0xdf84_fb85_e42f_d70b),
        (6000, 0xbe33_087e_b321_a3e9),
    ],
    &[
        (1500, 0x5903_1af9_633d_0fb8),
        (3000, 0x76da_4db6_8a95_9455),
        (4500, 0xc905_bb9e_3113_c825),
        (6000, 0xbc07_266c_7aef_6e86),
    ],
    &[
        (1500, 0x823d_a2fa_618f_e7d9),
        (3000, 0xbdf3_5589_4963_c5cc),
        (4500, 0xc810_c720_6e53_54f0),
        (6000, 0x53f3_af39_7c0d_c26d),
    ],
    &[
        (1500, 0x66cf_16f4_81f9_3284),
        (3000, 0xe5ee_9810_7b50_533e),
        (4500, 0xd35b_0322_079f_3cd3),
        (6000, 0xd326_7cd3_c59b_41a2),
    ],
];

/// D5 re-pin for Q32.16 mitigation, fractional class scaling on structure hits, and
/// a single ceiling after mitigation. Typed barriers, Aeon Disk's proc floor,
/// reactive hits, validated relocations, and the 349/7200 gold clock also change
/// the simulation. Same-tick Ancient falls resolve as a draw.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x3144_ee22_5e96_1aba, 0xc5e8_f6b0_1315_377f),
            (3000, 0xd78b_1918_d8ec_4596, 0x91f3_39c7_49cb_ba65),
            (4500, 0x1213_9f98_0649_1f10, 0x88df_c625_2713_fee7),
            (6000, 0x4df9_0656_06af_ca2d, 0x2f32_afea_bc1f_fd25),
            (7500, 0x0bca_159b_f03c_be93, 0xfbdd_7cd6_deb8_28c5),
            (9000, 0x7773_1208_38e6_1a04, 0xcdbe_cef0_f407_9d13),
            (10500, 0xd58e_715d_2c72_905a, 0x798d_53de_2056_a5a4),
            (12000, 0x6f57_75f2_d1af_4aa5, 0x6d10_fc4b_89b1_78d7),
            (13500, 0xe06d_71bd_025a_ecc9, 0x779e_74ff_fb60_02e1),
            (15000, 0xa3a3_b70f_55a1_3b3b, 0x9c59_edb7_ba3e_2bf4),
            (16500, 0xf279_c2cc_aa65_3ecc, 0xdfe5_11c3_c023_9ebd),
            (18000, 0x970b_c408_f4de_8243, 0x071a_0111_8267_d6a4),
        ],
        last: 0xcbca_13d3_5018_4c6d,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xf20c_1215_dda4_b9f0, 0xd9e1_1249_1891_68fb),
            (3000, 0x7921_85f1_11c8_f0b0, 0xbe32_680f_fb5c_a4a9),
            (4500, 0xa613_f7a2_a907_ad49, 0x9a75_0060_0bc2_5617),
            (6000, 0xcc18_4b0c_26af_e967, 0x469f_3dbf_61bf_932a),
            (7500, 0xc301_3e04_0b22_1c51, 0x3b19_3c69_53aa_d423),
            (9000, 0x92fd_aa97_5e48_3e23, 0x248a_e8cf_d083_f180),
            (10500, 0x185a_2bf5_45b7_0966, 0x45ea_7384_4aa9_2fac),
            (12000, 0x16fd_4fe3_8ae3_dec4, 0xea82_40a8_dd53_6b92),
            (13500, 0x0df6_a008_a216_a0ee, 0x1589_7ad4_0382_776a),
            (15000, 0x1e25_cb0a_2817_96cb, 0x0cb1_cd48_9d3f_83da),
            (16500, 0x1541_193a_75f3_4cde, 0xfcf7_e2aa_ee66_33f6),
            (18000, 0x726a_4554_58c4_0451, 0x49ad_7c97_bb89_426d),
        ],
        last: 0x498a_4bf8_80d2_4ef6,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0xe68e_ad51_2b08_2092, 0xdfbf_10d3_e8e7_ed39),
            (3000, 0x5c40_41de_aa33_0fd1, 0xa039_cafe_f875_b57b),
            (4500, 0x3655_468a_ab02_f460, 0xb2ae_19a8_3d8a_1870),
            (6000, 0xfcc0_791b_b226_d8a0, 0xdcbe_4d30_436b_5ba8),
            (7500, 0x7ae9_87f1_0146_0ce6, 0x140f_c9f4_38df_1f9e),
            (9000, 0x2c97_2454_4abc_6c76, 0xe37a_9996_c89b_71af),
            (10500, 0xb58e_7f9b_c930_4e44, 0xbd52_5327_5490_75b7),
            (12000, 0x2775_8ce1_4887_cc80, 0xe06b_824f_f89d_87f5),
            (13500, 0x8d4e_5ed6_c7be_06f0, 0x2785_bced_52f0_2acd),
            (15000, 0xc266_fe80_f698_355a, 0x7b60_93df_7588_339a),
            (16500, 0x6449_502b_3928_6536, 0x6ba5_316f_57b9_5508),
            (18000, 0xc691_1fbd_7ece_dee0, 0x1a13_afb7_f696_541d),
        ],
        last: 0x3a1f_271d_da9a_58a1,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0xe51e_bcd6_31e1_eedc, 0x82ac_38cb_3886_bb28),
            (3000, 0x1537_ee27_3ec3_ceba, 0xf383_3031_939f_4209),
            (4500, 0xc942_de23_9c97_a261, 0xbc57_0d7e_bbaf_ab57),
            (6000, 0xb694_a208_7841_e293, 0x4997_3b4c_d3e8_fb89),
            (7500, 0xb3cb_47e2_e57a_97b6, 0x542c_4e6c_cf8a_9652),
            (9000, 0xffa2_27e1_83e1_f097, 0x919f_832e_78c6_7c2b),
            (10500, 0x6561_d308_ac67_3c09, 0x0851_931d_cd61_eb4d),
            (12000, 0xeec5_c749_88c3_2986, 0xa442_b9d9_20ed_e94d),
            (13500, 0xd9fb_3081_1a99_d6ce, 0xbad3_ed5f_124c_7708),
            (15000, 0x97bd_983d_0149_af4a, 0x893d_fb96_3687_9ca9),
            (16500, 0x9607_5aa1_5e7b_443d, 0xcd90_45b7_bfd5_94bd),
            (18000, 0x42bd_7a4c_64eb_f5f1, 0xd244_0a91_c961_c57a),
        ],
        last: 0xd49e_2915_27ca_f617,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x6a5f_f4b4_7162_e699, 0x67ad_dd83_f547_556b),
            (3000, 0x4cae_edc5_0882_248b, 0x576c_15d1_b4a6_db78),
            (4500, 0x1581_5596_ef76_3b99, 0x2a71_c897_f189_6799),
            (6000, 0x333f_b0cc_9ace_31af, 0x456b_9d82_6a6c_8626),
            (7500, 0xed69_77c0_27fe_451c, 0xf6a6_80d3_6d3c_242c),
            (9000, 0xdf7e_d489_64b8_d771, 0x8984_5c94_2633_4d3c),
        ],
        last: 0xea3c_54dd_f9da_0f2f,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x4c4e_057e_4610_f5de, 0x20a9_49d0_41d6_e54b),
            (3000, 0xf349_ff04_04b9_e18d, 0x0943_acef_04fc_93b5),
            (4500, 0xcdd6_8b3e_eb6b_e734, 0x0567_ab66_bf63_7dfd),
            (6000, 0x0477_a888_b81f_ae5f, 0x7611_5de1_cfda_c08b),
            (7500, 0x9947_5a09_18ae_a274, 0x827a_8679_e7ca_f999),
        ],
        last: 0xe540_0f20_5991_cb33,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xc857_7ca6_6905_d44b, 0xcda6_afdb_73b6_9918),
            (3000, 0xb98d_dfaa_5da2_cc1b, 0x6489_9ada_00af_636a),
            (4500, 0x954a_ce7b_ea33_d26c, 0x2a18_424e_a396_e60c),
            (6000, 0xb785_bf00_c2f3_3c6d, 0x144c_d39d_4a14_97f4),
            (7500, 0x214e_13f5_230b_f617, 0x016e_fcf9_16aa_b494),
            (9000, 0xd10d_c938_d891_b1cf, 0x514a_6997_1db5_ce72),
            (10500, 0xa7a4_0e3e_055f_229d, 0x0799_4f8b_6794_b178),
        ],
        last: 0x614a_cc8b_27d9_d983,
    },
];
