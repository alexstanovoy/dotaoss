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
        (3000, 0x4965_0a44_5c55_54cd),
        (4500, 0x5b62_a272_81d4_d488),
        (6000, 0x3930_7647_355a_678f),
    ],
    &[
        (1500, 0xbdbe_c586_c669_ab76),
        (3000, 0x9a17_8e81_5eef_291d),
        (4500, 0xce01_7d7d_7a23_67e7),
        (6000, 0xc675_0af4_09d3_8b9e),
    ],
    &[
        (1500, 0x4471_0f4d_a438_401a),
        (3000, 0x7e0e_1ab6_7c6a_0439),
        (4500, 0x156c_1eb2_046f_33b5),
        (6000, 0xce11_7ee7_6f1e_2a67),
    ],
    &[
        (1500, 0x36c3_c1ca_3d16_f506),
        (3000, 0x36b3_d6fd_1de3_ac64),
        (4500, 0x5a22_f3c0_9a8f_91ab),
        (6000, 0x43c3_d35b_137a_338d),
    ],
    &[
        (1500, 0xce50_5738_6275_0c7c),
        (3000, 0xac60_a4c8_005c_8d57),
        (4500, 0xf3fb_05f1_8fb8_1a23),
        (6000, 0xcf99_3ae6_9dcd_83cf),
    ],
    &[
        (1500, 0x6acb_0d7a_08c8_023d),
        (3000, 0x9a3c_79c5_9a1a_550a),
        (4500, 0x5ba1_8283_e6ef_4c5a),
        (6000, 0x7b80_e069_eeb1_afc4),
    ],
    &[
        (1500, 0xdcde_2dbd_ddc3_7cd4),
        (3000, 0x687c_4854_1160_0545),
        (4500, 0x6e52_d9b3_a476_833f),
        (6000, 0xf5bf_29be_b624_423d),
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
            (1500, 0xacb8_63e2_d452_04a4, 0x3716_ac64_e158_5f51),
            (3000, 0x87a7_413b_50d8_1a5e, 0x20e2_aa31_ac21_9f4b),
            (4500, 0xa519_a5fc_6e31_0ce5, 0xfcb8_9aa3_f57a_c0cb),
            (6000, 0x3e0c_1de5_66a3_8e78, 0xb1f3_909a_c106_c1cf),
            (7500, 0xec46_2a82_8aed_208a, 0x9000_6d7a_91ce_04fe),
            (9000, 0xe694_337d_9acf_7204, 0xa2f2_14b5_a62a_5a5d),
            (10500, 0x9600_5a1b_c4e8_a9fd, 0x8148_fb03_1252_e542),
            (12000, 0x3f0c_f577_2c1b_7472, 0xda03_330f_f681_33f8),
            (13500, 0xe1f9_ba85_99f8_ccad, 0x06b4_2721_2452_12cb),
            (15000, 0x20cd_5fe7_dc99_b8e9, 0x442a_268e_03eb_4f77),
            (16500, 0xf2ac_d1d0_322b_8d8a, 0x93a8_6c82_c938_74ae),
            (18000, 0xe25d_e2d9_179a_3f49, 0x54b7_988a_31df_8faa),
        ],
        last: 0x1363_f7b2_dfb5_90ea,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xe6ed_0d07_5009_35eb, 0x748b_cdb2_510d_ad5d),
            (3000, 0xcd80_d0ca_24cf_e5a4, 0x4fb6_b924_2ff0_bd93),
            (4500, 0x3019_4666_f688_2bdc, 0x9abc_10b7_5c6b_8e74),
            (6000, 0xa0e1_ea25_a02f_ef7a, 0x057c_bd4a_dc89_7c20),
            (7500, 0xa50c_219d_c3a1_6aae, 0x86cc_91e0_3034_3b93),
            (9000, 0x5e47_4a5f_2607_09f8, 0x51ce_e5bc_7cfb_5714),
            (10500, 0x543d_1c56_ceb8_0fc0, 0x31d7_d3fc_253e_6329),
            (12000, 0x291c_b694_f8ce_27a9, 0x4486_e59b_aa0d_3b01),
            (13500, 0xdfe7_1fd1_4b06_b16f, 0xa7d3_2a84_2ed5_841e),
            (15000, 0x8f42_537a_da97_f467, 0x19a7_478c_e7b8_6b64),
            (16500, 0x8ae2_3bbd_c609_0492, 0x1e5f_b8b7_6b52_035e),
            (18000, 0x0a20_d508_e4ae_0ed6, 0xa242_8e5a_fbd0_7d57),
        ],
        last: 0x95b4_2218_6bb9_5b68,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0x7dc7_e24e_74dc_1007, 0xf79a_f597_064e_7046),
            (3000, 0xe93c_f450_da6a_3d1f, 0x8f6b_c43e_7407_edfb),
            (4500, 0xa240_8d7d_6190_4b7c, 0xbb37_57f1_8d19_ef6f),
            (6000, 0x6a13_17a1_aa5f_adc5, 0xcb52_bcba_f3e2_66b2),
            (7500, 0x8fed_937e_e365_cd6f, 0xd2e4_7711_a352_1d0f),
            (9000, 0xf2cf_2faf_77ff_6317, 0x651d_f58a_9946_edf6),
            (10500, 0xe1e8_1625_655b_7c66, 0x02fd_91f9_81b4_8efe),
            (12000, 0xb275_2129_dce5_596b, 0xb9e6_c5d4_221e_c7d2),
            (13500, 0x4f72_463d_b4d3_8f73, 0xd89e_27d2_ad71_1fa5),
            (15000, 0xd937_608d_b9bb_579e, 0xe9ad_cfec_71e3_ffcf),
            (16500, 0x1e6c_e405_de36_0692, 0x8b8c_ecf2_b46c_c149),
            (18000, 0xb9f3_a661_c676_f30d, 0xbd40_ecd4_1f6f_de5b),
        ],
        last: 0x6a9d_cd92_813f_276f,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x5718_f89c_8172_0e25, 0x8f3b_7555_a17c_49db),
            (3000, 0xccee_d867_53dc_7c60, 0xd9f4_4aca_2344_5152),
            (4500, 0x2415_d2c9_bcaf_0e05, 0xb151_ba1c_b06f_4470),
            (6000, 0x503f_c5d2_ca4f_f819, 0x7257_c6e0_0d0d_9f0d),
            (7500, 0xf330_0979_c424_b9c5, 0x225b_afad_9f85_28f1),
            (9000, 0xef8c_c855_88b3_fe75, 0x8ce1_d81c_6ddd_b0ee),
            (10500, 0x20a2_2a6e_0882_4d04, 0xa9a2_6b0a_f237_0f13),
            (12000, 0xeb68_5416_09e7_15c8, 0x596e_d126_2581_241a),
            (13500, 0x14fc_9acd_1ced_8c1a, 0xf2d6_a415_9345_3255),
            (15000, 0x241b_23bb_576d_61eb, 0x312d_79e6_da11_37d1),
            (16500, 0x2938_146f_7917_c4ef, 0x369c_67f7_7f31_61a9),
            (18000, 0x69ae_acf0_cb2e_cc39, 0xf2a9_d92e_c34b_89c4),
        ],
        last: 0x6ab8_c750_fe58_110e,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x503d_e5cd_6ac9_fb12, 0xc956_a955_ecf0_692d),
            (3000, 0xeb2d_9d5e_9ed8_d322, 0xdfab_2a61_73ee_784b),
            (4500, 0x66f2_3af3_b3e8_862e, 0xe380_45e4_8c96_529e),
            (6000, 0x2be7_4d68_6252_7c07, 0x02ec_8049_9458_5638),
            (7500, 0xbfb0_8352_38e5_ec8c, 0x3db7_3137_0a2b_7d81),
            (9000, 0x5524_626a_9417_2e35, 0xf208_dd6c_b43c_9da1),
            (10500, 0x74b9_4ac3_3f81_e550, 0x31d3_97eb_47eb_6a6f),
            (12000, 0x9877_a9e8_bffd_f906, 0x6b0c_a031_40cd_91f2),
            (13500, 0x7126_c5d2_3b70_8f21, 0xd8b8_757f_28a1_f5b2),
        ],
        last: 0x621c_439e_6a32_468f,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xeea5_bf6a_dfbd_8c1b, 0xb74d_bd9c_0a8a_00fd),
            (3000, 0xb3fa_ac42_a9ce_1d54, 0xf406_b4e0_df04_b797),
            (4500, 0x9e49_c2dc_7109_bd7c, 0x1b24_c7c7_262c_b96c),
            (6000, 0x77d2_cadb_afb0_3c5a, 0x82e4_413e_46f3_002b),
            (7500, 0xd865_cd65_07e7_3b94, 0x9739_7df3_0af6_f12e),
        ],
        last: 0x1125_8f53_ff58_2fea,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x9991_f1dc_c47d_53a2, 0x6b63_56ae_7c48_f2d6),
            (3000, 0xdc38_4326_afe4_6768, 0x31d7_e5f3_a5de_213c),
            (4500, 0xb000_5c13_45fc_3e60, 0x94f0_c51c_ff6e_9ff8),
            (6000, 0x65cf_68ed_49fe_ed11, 0x957c_6204_e064_4a7d),
        ],
        last: 0x1817_1121_7752_e6bd,
    },
];
