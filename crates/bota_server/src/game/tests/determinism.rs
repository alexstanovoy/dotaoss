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
            (1500, 0x3144_ee22_5e96_1aba, 0x4119_a519_650e_a2d4),
            (3000, 0xd78b_1918_d8ec_4596, 0xbf5c_28f2_f571_9ed5),
            (4500, 0x1213_9f98_0649_1f10, 0xa3bd_a5aa_0af5_6616),
            (6000, 0x4df9_0656_06af_ca2d, 0x1d81_0c3b_052b_3dce),
            (7500, 0x0bca_159b_f03c_be93, 0x753d_63c8_a7fd_7f66),
            (9000, 0x7773_1208_38e6_1a04, 0x8d0f_8064_01d2_25ef),
            (10500, 0xd58e_715d_2c72_905a, 0x1a44_5a90_f9ed_690b),
            (12000, 0x6f57_75f2_d1af_4aa5, 0x1517_1ebe_bde8_e1a4),
            (13500, 0xe06d_71bd_025a_ecc9, 0x0be7_7bde_589e_1aef),
            (15000, 0xa3a3_b70f_55a1_3b3b, 0x2df6_21a8_58fe_fd83),
            (16500, 0xf279_c2cc_aa65_3ecc, 0xc20c_3c38_f463_a56f),
            (18000, 0x970b_c408_f4de_8243, 0x90b3_4e52_d080_10b0),
        ],
        last: 0x22d0_e0bd_1d03_db04,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xf20c_1215_dda4_b9f0, 0xebb6_dc68_a9d6_538b),
            (3000, 0x7921_85f1_11c8_f0b0, 0xb54b_a1a3_4704_791e),
            (4500, 0xa613_f7a2_a907_ad49, 0x2b8b_cedd_dc65_29bc),
            (6000, 0xcc18_4b0c_26af_e967, 0x7d67_2ebc_4fd9_ab96),
            (7500, 0xc301_3e04_0b22_1c51, 0xee40_3e6f_cae6_89ea),
            (9000, 0x92fd_aa97_5e48_3e23, 0xf365_ad0a_11fc_8f2a),
            (10500, 0x185a_2bf5_45b7_0966, 0x5843_ede9_2170_ca2c),
            (12000, 0x16fd_4fe3_8ae3_dec4, 0x5b87_194e_edca_a4f6),
            (13500, 0x0df6_a008_a216_a0ee, 0xe786_1fc0_130e_7cee),
            (15000, 0x1e25_cb0a_2817_96cb, 0x544b_10e9_828e_c90f),
            (16500, 0x1541_193a_75f3_4cde, 0x6e2f_4ba1_8136_dbc4),
            (18000, 0x726a_4554_58c4_0451, 0xc567_09f7_b81b_2fb9),
        ],
        last: 0x2737_53ba_491c_a917,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0xe68e_ad51_2b08_2092, 0xd26c_96ec_58c3_43b1),
            (3000, 0x5c40_41de_aa33_0fd1, 0xa605_0cf3_f338_3fdf),
            (4500, 0x3655_468a_ab02_f460, 0x86b7_333d_53a0_fe1e),
            (6000, 0xfcc0_791b_b226_d8a0, 0x3049_a010_6946_332b),
            (7500, 0x7ae9_87f1_0146_0ce6, 0xc042_4e57_f9f9_f890),
            (9000, 0x2c97_2454_4abc_6c76, 0xfa5f_9435_b392_bdf1),
            (10500, 0xb58e_7f9b_c930_4e44, 0xb560_15c7_5043_3386),
            (12000, 0x2775_8ce1_4887_cc80, 0xc57b_958a_aca0_56ce),
            (13500, 0x8d4e_5ed6_c7be_06f0, 0x3f7a_3601_5906_5f3b),
            (15000, 0xc266_fe80_f698_355a, 0x0877_71a1_bedc_0f02),
            (16500, 0x6449_502b_3928_6536, 0xdad9_f2f1_df12_7525),
            (18000, 0xc691_1fbd_7ece_dee0, 0x4d47_414a_c009_950a),
        ],
        last: 0xbaf0_565e_8405_4bac,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0xe51e_bcd6_31e1_eedc, 0x1d66_8d97_dbbb_558e),
            (3000, 0x1537_ee27_3ec3_ceba, 0x2be9_fa44_ae6e_72cf),
            (4500, 0xc942_de23_9c97_a261, 0x6bbf_4548_410e_c336),
            (6000, 0xb694_a208_7841_e293, 0x5e00_0e31_3262_1383),
            (7500, 0xb3cb_47e2_e57a_97b6, 0xeeaa_df90_a4bd_67c1),
            (9000, 0xffa2_27e1_83e1_f097, 0x75af_8dbd_efce_63b1),
            (10500, 0x6561_d308_ac67_3c09, 0xb6a7_48e6_2089_8615),
            (12000, 0xeec5_c749_88c3_2986, 0x1798_0595_20ca_ad7a),
            (13500, 0xd9fb_3081_1a99_d6ce, 0xe5aa_3d4d_5464_0dae),
            (15000, 0x97bd_983d_0149_af4a, 0xb453_5cf9_54d2_c831),
            (16500, 0x9607_5aa1_5e7b_443d, 0xe305_e1ad_2511_300c),
            (18000, 0x42bd_7a4c_64eb_f5f1, 0x9353_6294_6ace_1104),
        ],
        last: 0x1247_3800_b726_ca34,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x6a5f_f4b4_7162_e699, 0xac60_8461_c464_8ffe),
            (3000, 0x4cae_edc5_0882_248b, 0x8f08_ae4a_fb2c_c429),
            (4500, 0x1581_5596_ef76_3b99, 0x5209_7d33_c417_d9a6),
            (6000, 0x333f_b0cc_9ace_31af, 0xf4d6_e66b_8e98_3054),
            (7500, 0xed69_77c0_27fe_451c, 0xff43_f0fb_c671_ac30),
            (9000, 0xdf7e_d489_64b8_d771, 0x96ec_eb9a_ca3a_8331),
        ],
        last: 0xe805_9ec4_5386_6986,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x4c4e_057e_4610_f5de, 0x6ae4_da4c_60ab_a4a7),
            (3000, 0xf349_ff04_04b9_e18d, 0xbd07_2fb7_16bb_0412),
            (4500, 0xcdd6_8b3e_eb6b_e734, 0x2c93_a417_dd79_0a14),
            (6000, 0x0477_a888_b81f_ae5f, 0x531d_0bd1_e7b4_80cc),
            (7500, 0x9947_5a09_18ae_a274, 0xb97a_354e_65e2_8693),
        ],
        last: 0x3f8e_ce61_9aa1_775b,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xc857_7ca6_6905_d44b, 0xf388_0feb_3156_df47),
            (3000, 0xb98d_dfaa_5da2_cc1b, 0x4bde_3357_8676_1e3a),
            (4500, 0x954a_ce7b_ea33_d26c, 0xd13e_b3fa_a721_187e),
            (6000, 0xb785_bf00_c2f3_3c6d, 0x6253_673b_6560_ddb1),
            (7500, 0x214e_13f5_230b_f617, 0x44c8_402b_7b57_a64a),
            (9000, 0xd10d_c938_d891_b1cf, 0x385a_b261_0b13_bc23),
            (10500, 0xa7a4_0e3e_055f_229d, 0x5b53_93ce_6c0e_cab0),
        ],
        last: 0x9075_f7b8_f2ad_fae6,
    },
];
