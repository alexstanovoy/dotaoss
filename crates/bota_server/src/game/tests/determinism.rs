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
        (1500, 0xc04a_293f_24e1_c132),
        (3000, 0xe099_19e3_333f_3f62),
        (4500, 0xa77b_9fe5_be20_aa9c),
        (6000, 0x7070_54d5_0da0_29db),
    ],
    &[
        (1500, 0xff02_a1d5_82b3_9d6a),
        (3000, 0xefa8_7250_6a0f_69cd),
        (4500, 0x0108_9178_7773_9108),
        (6000, 0xec9c_809c_76b5_9fdf),
    ],
    &[
        (1500, 0x5458_3b64_e41b_2178),
        (3000, 0x9842_251e_7ef5_e3cd),
        (4500, 0x98f3_8523_7536_e18c),
        (6000, 0x17e8_7814_f3da_06a0),
    ],
    &[
        (1500, 0x7e9c_56d1_f98b_fc62),
        (3000, 0xde9a_f6a5_8ef2_917b),
        (4500, 0x2d3e_5766_341b_ae84),
        (6000, 0x002d_fa77_e954_d9d2),
    ],
    &[
        (1500, 0x83e0_ec13_7650_5cad),
        (3000, 0x5e83_051a_0a0a_695e),
        (4500, 0xab2c_051c_bee5_aa8c),
        (6000, 0x9b3d_989d_c556_6ccd),
    ],
    &[
        (1500, 0x85f8_221e_8c68_ada0),
        (3000, 0x655f_eb17_a117_ebb0),
        (4500, 0xec7a_c895_4fde_7030),
        (6000, 0x7827_9bc0_8ab6_0b76),
    ],
    &[
        (1500, 0xfa97_30e8_a9d2_0735),
        (3000, 0x0ff1_ea87_acd4_3bc2),
        (4500, 0x79db_5c0c_0e2c_0d9a),
        (6000, 0x1796_5caa_9733_c1e8),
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
            (1500, 0x2c5d_361b_78b3_e64e, 0x7a02_c49b_b2c3_d1fd),
            (3000, 0x7fc0_2f15_b065_ebd4, 0x8a78_5ecd_f5bd_60e0),
            (4500, 0x810f_39ec_e3b8_c759, 0xad1d_79ef_fce1_0986),
            (6000, 0xc183_8e95_efc2_8930, 0x2c48_19ce_2b29_9ac9),
            (7500, 0xa957_1c35_acb2_1348, 0xfd5f_1e7c_57ef_1b03),
            (9000, 0x288e_b91d_ab1a_97a8, 0x6bfe_8699_0437_7eb5),
            (10500, 0x065b_87a1_3108_04d7, 0x99ce_fc8f_c94b_0360),
            (12000, 0xb410_aefb_587a_1a51, 0x48b9_828d_eb1b_2c46),
            (13500, 0xcdc4_0705_781e_7d2a, 0xbb22_941d_f719_0927),
            (15000, 0x33e1_dc6a_f85c_8545, 0x571d_c6b7_ea69_95da),
            (16500, 0x331d_0e0e_9d43_3b3d, 0x5380_6051_5dc0_4880),
            (18000, 0xe683_480a_7f99_ce3c, 0x194a_5895_b0ce_1825),
        ],
        last: 0x66bd_2a1a_ef29_7955,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x7b83_7436_e0fb_1d46, 0xc91a_71cb_fcb7_9891),
            (3000, 0x9dac_c63c_6a48_fb9f, 0x3898_35c1_7327_a027),
            (4500, 0xcbad_44e9_4e20_27f8, 0xc2eb_6eea_2fb8_8bdb),
            (6000, 0x8399_1a36_9b2d_bb90, 0x7b25_9f83_4025_ec99),
            (7500, 0x9e29_66a0_d1a6_bcdc, 0x8a20_09c7_7ffa_dc1d),
            (9000, 0xb12c_765b_3d1c_5ef1, 0xe517_b642_e96f_fce3),
            (10500, 0xb7cb_ebe0_c36f_1523, 0xc187_2326_3c9c_403b),
            (12000, 0x6fdc_7c7f_4e69_4036, 0x967c_5e43_d4ec_d1ce),
            (13500, 0x9b08_7966_856e_4195, 0x6086_56e8_1725_4062),
            (15000, 0x55b1_27d6_6f70_e375, 0xeed9_dde9_1c3c_8d24),
            (16500, 0x5603_4ef0_39b2_fd16, 0x2072_5327_a828_3722),
            (18000, 0x0e55_35e5_7939_22f6, 0x65a7_6f52_54da_01bc),
        ],
        last: 0x8d72_9438_392f_8080,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0x7984_9483_fdfe_0a14, 0xaf6a_4e03_f4c4_0961),
            (3000, 0x7af0_3378_c309_d7dd, 0x3522_f113_25a9_fcd3),
            (4500, 0xc684_cfa8_c259_b718, 0x487d_b7a6_f7fd_6b07),
            (6000, 0x7d17_32bb_ab59_73b2, 0xa4e5_600c_ebf3_d03b),
            (7500, 0xa72d_df98_c9cf_5356, 0xc079_d980_7b0e_380e),
            (9000, 0x8ff0_c940_0f2c_f162, 0x799f_a6a4_9c49_3c0f),
            (10500, 0xb42b_173a_33a2_1dca, 0x71bb_ed88_5bd3_9919),
            (12000, 0x362f_8a60_f9f6_6bc0, 0xfff0_bdcf_c25f_8a42),
            (13500, 0x8fdf_3f77_d251_6ff0, 0x2e3f_e098_34fe_6cd8),
            (15000, 0x29a9_ba25_4f45_2562, 0x2ec7_ab2f_9946_31aa),
            (16500, 0xc941_d0b2_756d_9f8f, 0xe4d7_aef2_ed16_5c1d),
            (18000, 0x3992_267b_eb8a_8d7f, 0x84d1_e5f3_3bdf_3560),
        ],
        last: 0xfba7_52cb_1b2a_df01,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x9f0c_5ca8_6f7f_1db5, 0x36ae_a5f0_39d5_73ab),
            (3000, 0x81d9_c76a_aca4_5cff, 0x5dcb_80f5_82ca_7c19),
            (4500, 0x6249_d49b_2ed4_9155, 0xae05_70f7_0b3a_be3f),
            (6000, 0x1037_081c_201f_4476, 0x9227_2132_eba0_bef1),
            (7500, 0x38ab_0b10_27b4_d613, 0xbd4d_943f_26f8_e50c),
            (9000, 0x037d_04ee_317a_796d, 0xc4e8_b85e_55ef_6770),
            (10500, 0x30ba_2c3b_0cdd_90c8, 0x40e2_c9b6_bc3c_b6ea),
            (12000, 0xe0b8_dc13_45b2_0442, 0x3023_1b79_11ea_4bea),
            (13500, 0x8614_be4f_a737_db43, 0x6e7d_182a_f054_f5dc),
            (15000, 0xd861_e3d2_beb1_9e43, 0xe35d_46ab_5333_9e84),
            (16500, 0x490c_b382_4e8a_03da, 0x2d34_d088_8b1b_1d76),
            (18000, 0x1468_2dc7_4e9f_81e7, 0xbbf8_bef0_aacd_3555),
        ],
        last: 0x0029_f093_b267_ea53,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x24f2_2194_ac14_decc, 0x2ac7_e3cf_9a18_de81),
            (3000, 0xd6dd_86cf_b7e8_6a31, 0x3209_3f3c_c28a_2a3e),
            (4500, 0x91a2_a713_c557_1c49, 0x2592_88f8_9a92_52a1),
            (6000, 0xe16c_ed4e_9fe6_f188, 0x3d86_cb92_9249_1dac),
            (7500, 0x458e_9a97_976e_db2b, 0x1c83_3e65_a7b2_6d97),
            (9000, 0x4cee_043d_524e_f7b2, 0x61f5_d168_b1cd_2ddb),
        ],
        last: 0x2e93_d651_2c36_de16,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xf2e1_5ef9_9668_7203, 0x7eb3_cfb4_2caa_0c55),
            (3000, 0x8be8_44c4_7224_0ab1, 0x71ef_1304_4ab5_44ea),
            (4500, 0xebe0_c856_ee02_c809, 0x1602_8ecc_065b_55bd),
            (6000, 0x58a0_b856_01b6_a303, 0xe302_cd13_4de3_c7e6),
            (7500, 0x2b2f_2025_f22a_3f6d, 0x9a3e_6d1f_80d8_1feb),
            (9000, 0x2f28_9173_e524_921b, 0x0f0e_2e2d_f986_060e),
        ],
        last: 0xce40_4611_ba67_7095,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x5aa4_cbb8_74d9_d56e, 0xd8fe_9b86_7a8b_bfee),
            (3000, 0x1f06_8235_8020_d363, 0xf9da_1a50_9fdb_3a87),
            (4500, 0x131e_df63_1b78_7c3a, 0x24c9_fa86_fb7a_e64b),
            (6000, 0x5900_d2b7_c02f_5d9d, 0x0bb4_61b2_bec7_4cc1),
            (7500, 0xe507_3736_9d87_737f, 0xd704_5e3e_ed10_25ff),
            (9000, 0x5755_7ab3_7462_c196, 0x2465_8ad1_b058_f9d9),
            (10500, 0x4ba4_1cef_23c0_c3a8, 0xff50_abde_6f8b_9853),
            (12000, 0x87ba_df42_36be_a89f, 0x64ab_479e_3f7e_5a72),
        ],
        last: 0x9871_27eb_6f02_6e41,
    },
];
