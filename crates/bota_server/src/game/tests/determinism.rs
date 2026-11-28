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
        (1500, 0x0d2a_52b7_e001_53d5),
        (3000, 0x0156_e6ab_eacf_7944),
        (4500, 0x0c20_0142_73a3_d9ca),
        (6000, 0x00d9_3467_0dcd_8783),
    ],
    &[
        (1500, 0xd3e8_baaf_ddb2_03e4),
        (3000, 0xfee1_cb27_5ed7_f9bd),
        (4500, 0xeb75_2d49_8a9c_938d),
        (6000, 0xf204_e9ce_9569_0095),
    ],
    &[
        (1500, 0x75ac_457e_238c_d910),
        (3000, 0x9e22_34af_732d_406f),
        (4500, 0x7d86_64de_1b76_cd13),
        (6000, 0xac5c_b146_095d_5738),
    ],
    &[
        (1500, 0x8f21_f26b_0394_2505),
        (3000, 0x74e1_5aa8_276f_3336),
        (4500, 0xd0b7_06df_92af_c325),
        (6000, 0xedc8_9ee1_f22b_188f),
    ],
    &[
        (1500, 0x249d_1ab8_4f2c_425f),
        (3000, 0x8aa1_cc3b_5e1d_24aa),
        (4500, 0x318d_d4f6_dabc_bad3),
        (6000, 0x5981_1c6b_2939_8950),
    ],
    &[
        (1500, 0x400d_2101_8252_3996),
        (3000, 0xde25_49ef_6a7a_c9a1),
        (4500, 0x50d5_119c_a1af_f05d),
        (6000, 0x6ce0_e3e3_ef23_a553),
    ],
    &[
        (1500, 0xa5fb_631b_ca4e_2978),
        (3000, 0xca93_e5d6_17d2_a1bc),
        (4500, 0xf91c_24bb_da7e_4108),
        (6000, 0x91cc_9875_978f_dc9b),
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
            (1500, 0x3314_37df_32d7_01b7, 0xce5b_13f9_b70d_721a),
            (3000, 0x280a_609b_0515_34dc, 0xd2ac_ae73_6543_552f),
            (4500, 0x7940_5f5b_540c_11f2, 0xda01_2593_90c2_fb6a),
            (6000, 0x8979_f1ec_054b_6d23, 0xf833_ec14_9423_edf8),
            (7500, 0x2cde_d5a5_87ab_8754, 0x5f36_aab4_c4e8_b72c),
            (9000, 0xe839_3a81_2f5d_760f, 0x099a_7f0c_4d6c_3ca5),
            (10500, 0xc5f9_a1cb_3093_5a2f, 0x4c91_2bbd_dee2_4d07),
            (12000, 0x4d9a_2a39_1da5_998d, 0x77f6_8940_2eed_7b8a),
            (13500, 0xbac8_ccda_4947_08dd, 0x2db8_72c5_a277_1091),
            (15000, 0x6f4c_f9b6_056b_1cd8, 0xb039_f8d4_f525_9d4c),
            (16500, 0x4da7_e025_97ee_4a38, 0x8ef8_4c41_947b_effa),
            (18000, 0x7fe4_297a_ae4a_35f4, 0x7fb8_e94d_6eeb_b778),
        ],
        last: 0xe5c7_b604_763e_7ad5,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x14e0_542a_5b8c_601c, 0x6531_a6b9_03ef_deba),
            (3000, 0x8277_2335_91ae_e03b, 0xfa14_f0ee_cbea_9e8d),
            (4500, 0x12f3_6bd4_7216_7a11, 0xdc62_fcfe_db98_2c9a),
            (6000, 0x758d_86bf_834d_148a, 0xfcd0_7095_ae2a_8382),
            (7500, 0xdb62_1102_b0cb_c3ff, 0xbb90_bca3_aaa1_3bfa),
            (9000, 0xc453_af9f_2571_423e, 0xeb61_762c_0e56_a3c8),
            (10500, 0xad95_927d_a81e_3dc9, 0x3763_ee31_ae8c_d7f9),
            (12000, 0xc386_aeee_9de5_b4e9, 0x9843_f077_c74d_a784),
            (13500, 0x3209_1181_1f79_2bf6, 0xcc52_d982_1e45_2dba),
            (15000, 0xb9d7_6ef3_888d_1d49, 0xc9b0_e077_7210_5062),
            (16500, 0x3da9_0a07_3c11_82d6, 0x4722_b7dc_6883_a83a),
            (18000, 0xa05a_15bb_0a85_6511, 0x6361_e8c1_7065_41fe),
        ],
        last: 0x5a97_0325_85f6_80aa,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0x531b_2a1e_989d_7b2d, 0xb82e_37d6_443f_1b8a),
            (3000, 0xac08_a3ce_268c_a274, 0x1ed1_f805_b8bb_b20a),
            (4500, 0x3423_cb98_1217_3959, 0x295f_398c_7432_12eb),
            (6000, 0x8833_99fe_cce8_3b49, 0x0177_c223_9aa0_8e49),
            (7500, 0x8876_5d56_36df_d880, 0x86ea_4886_5c11_9f7a),
            (9000, 0x3c87_f7f6_903f_811b, 0xc748_39fb_bb88_b9d5),
            (10500, 0x92a2_1b91_301a_bf6c, 0xfd8e_1523_b837_ed64),
            (12000, 0x0782_7f33_6305_da0d, 0x0b4c_e283_6023_ce00),
            (13500, 0xa2da_b52f_32db_89f1, 0xce25_26ba_5a42_4681),
            (15000, 0x16a8_a02f_6eb8_52f5, 0x61f8_43d6_5f44_c0c1),
            (16500, 0xe568_3ead_8d0d_ce07, 0x9c49_2df8_2f67_4ada),
            (18000, 0x5507_39a4_d18c_f61a, 0x74ca_9c20_e4d2_3beb),
        ],
        last: 0x1e5b_5eb4_b81c_30f5,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x3d76_9e9b_2223_443c, 0x0871_f32e_6f52_8e20),
            (3000, 0x0398_7b06_7b51_ef03, 0xb667_a53c_4eb4_b97a),
            (4500, 0xb1e3_f42c_7667_3c69, 0x277b_20f0_2b84_1692),
            (6000, 0xfa44_0664_c259_7e96, 0xe44f_8217_2149_0e4c),
            (7500, 0x60b3_63ad_7b17_23c5, 0x0ee0_8847_cf6e_d0d0),
            (9000, 0x1e44_4dfa_5138_423d, 0x8071_e8b2_f941_3ed2),
            (10500, 0x54a0_ffe1_ab38_c3bd, 0xdb77_0c28_e9ed_fc70),
            (12000, 0x9211_8493_b9e7_e897, 0x5ecc_a8b5_cb8d_c02f),
            (13500, 0x7636_ce40_b3d5_a119, 0x4057_1cfe_2a9d_5baf),
            (15000, 0x89c7_f797_58c5_0762, 0x3897_9705_f77e_3472),
            (16500, 0x0c6c_b927_1d28_0ee4, 0xb2dd_5d90_1532_052a),
            (18000, 0xedbf_8deb_2d6a_fbed, 0x28f6_58e1_561b_5801),
        ],
        last: 0x6810_ee16_ad7c_c536,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xb6ba_0d19_f936_4c0c, 0xc3aa_fb6a_fe0b_dfa3),
            (3000, 0x40c7_54dc_5c59_372a, 0xd0dc_2240_2adc_3800),
            (4500, 0xaebc_58d1_1d82_662b, 0xce5a_6ea8_d172_7890),
            (6000, 0x0774_9928_c57d_c2aa, 0x5965_3486_51c7_7229),
            (7500, 0x9bc0_1915_ada6_6e00, 0xbd21_6b54_3b33_7278),
            (9000, 0x362a_b6a5_f882_d7a2, 0xd141_76a1_10c5_3bd1),
        ],
        last: 0xdb73_dcbe_1d30_8807,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x0db8_caa6_220b_c9cd, 0xb29c_581b_7ee4_47a9),
            (3000, 0xb6be_67d7_720a_56cb, 0xbd26_da41_8365_d91d),
            (4500, 0x0ccc_7646_e06a_c7d9, 0x8280_24a5_5582_24eb),
            (6000, 0xb0d8_9813_0f84_9785, 0xbf9c_1d1f_239c_04f8),
            (7500, 0x5c65_fcae_023f_9ee5, 0x5265_edf3_988d_e748),
            (9000, 0x780f_2747_865a_5b85, 0x78c6_b695_f340_be34),
        ],
        last: 0xf8df_e623_7d91_a305,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xad35_87d2_223a_0b46, 0x0020_4b6c_45ff_05af),
            (3000, 0xfea9_b7cb_b80a_60b6, 0xe6a8_8fb5_9851_5c95),
            (4500, 0xe1ed_bb82_53c6_0ee9, 0xd0d2_4079_48f1_1963),
            (6000, 0xcdf4_0654_76e7_452b, 0x266c_38b9_6b71_7917),
            (7500, 0x2baa_d08b_f6fc_d675, 0x1cc6_2b32_c402_1a44),
            (9000, 0x939d_057b_2a6d_6896, 0xbaf3_1582_4334_410b),
        ],
        last: 0xd60b_12d7_36e4_d441,
    },
];
