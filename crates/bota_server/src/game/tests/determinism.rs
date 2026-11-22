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
            (1500, 0x2c5d_361b_78b3_e64e, 0x927f_fa4a_71eb_7d1a),
            (3000, 0x7fc0_2f15_b065_ebd4, 0xaf59_8cb8_7058_be28),
            (4500, 0x810f_39ec_e3b8_c759, 0xd90f_709c_cfa2_8f8b),
            (6000, 0xc183_8e95_efc2_8930, 0x5369_fdb9_10b2_acb9),
            (7500, 0xa957_1c35_acb2_1348, 0xcfb0_25c5_d044_2983),
            (9000, 0x288e_b91d_ab1a_97a8, 0x65cc_1733_1e4d_6d67),
            (10500, 0x065b_87a1_3108_04d7, 0x1d8b_33b6_5dbd_0a17),
            (12000, 0xb410_aefb_587a_1a51, 0x0ec5_ce5a_88a2_ad81),
            (13500, 0xcdc4_0705_781e_7d2a, 0x5eba_872b_ce26_5f8f),
            (15000, 0x33e1_dc6a_f85c_8545, 0x248b_e846_c61f_cab8),
            (16500, 0x331d_0e0e_9d43_3b3d, 0x1311_03eb_2335_b356),
            (18000, 0xe683_480a_7f99_ce3c, 0x4de2_a000_6d27_6e09),
        ],
        last: 0x230e_ff60_9249_4126,
    },
    Pinned {
        map: MapId(0),
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x7b83_7436_e0fb_1d46, 0xc328_358f_1e3d_06e0),
            (3000, 0x9dac_c63c_6a48_fb9f, 0x2180_505a_c240_0c87),
            (4500, 0xcbad_44e9_4e20_27f8, 0xc7fa_b11f_ee17_3a31),
            (6000, 0x8399_1a36_9b2d_bb90, 0x7891_0163_a00c_69ea),
            (7500, 0x9e29_66a0_d1a6_bcdc, 0x3865_1be7_7eb0_4ddc),
            (9000, 0xb12c_765b_3d1c_5ef1, 0xeded_5d06_bb82_07b8),
            (10500, 0xb7cb_ebe0_c36f_1523, 0x13d1_1063_4d73_770c),
            (12000, 0x6fdc_7c7f_4e69_4036, 0xf921_8786_0289_5f76),
            (13500, 0x9b08_7966_856e_4195, 0x65f2_5a49_78ea_aa3e),
            (15000, 0x55b1_27d6_6f70_e375, 0x676a_6eb2_8eae_ea72),
            (16500, 0x5603_4ef0_39b2_fd16, 0xebf9_514d_6e7d_fb6e),
            (18000, 0x0e55_35e5_7939_22f6, 0x810d_5b3c_0f34_e87d),
        ],
        last: 0x59bb_466b_72a8_3e7b,
    },
    Pinned {
        map: MapId(1),
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0x7984_9483_fdfe_0a14, 0x289c_e3cf_d313_b79a),
            (3000, 0x7af0_3378_c309_d7dd, 0xeb32_ba10_73d1_5ccc),
            (4500, 0xc684_cfa8_c259_b718, 0xc75b_cf16_2288_2467),
            (6000, 0x7d17_32bb_ab59_73b2, 0xa44c_b208_c1b2_f080),
            (7500, 0xa72d_df98_c9cf_5356, 0xe20c_e4c1_520c_7769),
            (9000, 0x8ff0_c940_0f2c_f162, 0xa844_4cef_ef7a_2316),
            (10500, 0xb42b_173a_33a2_1dca, 0x2458_a6b1_b1ca_29c2),
            (12000, 0x362f_8a60_f9f6_6bc0, 0x5db8_b09a_d7b0_4716),
            (13500, 0x8fdf_3f77_d251_6ff0, 0x08c2_a1e3_5aaa_2034),
            (15000, 0x29a9_ba25_4f45_2562, 0xe1d3_fd6b_75cf_f393),
            (16500, 0xc941_d0b2_756d_9f8f, 0x2da8_e219_15f8_4f4c),
            (18000, 0x3992_267b_eb8a_8d7f, 0xf2e9_a8f4_4a88_425b),
        ],
        last: 0xa245_5b13_070b_2b6d,
    },
    Pinned {
        map: MapId(1),
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x9f0c_5ca8_6f7f_1db5, 0x84dd_c7ca_baf8_aaca),
            (3000, 0x81d9_c76a_aca4_5cff, 0x675d_cd09_f3c7_e0e4),
            (4500, 0x6249_d49b_2ed4_9155, 0xbea2_8603_4408_4f1b),
            (6000, 0x1037_081c_201f_4476, 0xc24d_54fa_9383_aa18),
            (7500, 0x38ab_0b10_27b4_d613, 0x756f_580e_c04c_a760),
            (9000, 0x037d_04ee_317a_796d, 0xad9d_e611_f9a6_f550),
            (10500, 0x30ba_2c3b_0cdd_90c8, 0xc6f1_2d0b_c3c7_e1b4),
            (12000, 0xe0b8_dc13_45b2_0442, 0xe033_156d_7d83_7ab1),
            (13500, 0x8614_be4f_a737_db43, 0x5de6_50ba_5055_cd99),
            (15000, 0xd861_e3d2_beb1_9e43, 0x03a2_c0f9_3444_bacf),
            (16500, 0x490c_b382_4e8a_03da, 0x5c94_50a6_badc_c835),
            (18000, 0x1468_2dc7_4e9f_81e7, 0xb04d_eb9a_0043_b9da),
        ],
        last: 0x075a_1656_47c0_f139,
    },
    Pinned {
        map: MapId(2),
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x24f2_2194_ac14_decc, 0x8d34_fb2f_41b0_d5dc),
            (3000, 0xd6dd_86cf_b7e8_6a31, 0x1442_e0a1_5cce_0d25),
            (4500, 0x91a2_a713_c557_1c49, 0x7191_d644_9aa1_fff6),
            (6000, 0xe16c_ed4e_9fe6_f188, 0x75cb_3985_0d4e_673e),
            (7500, 0x458e_9a97_976e_db2b, 0x214f_c86a_1f40_3925),
            (9000, 0x4cee_043d_524e_f7b2, 0xd8d1_0844_3c6b_5e71),
        ],
        last: 0x9a1e_6e7f_d5ea_c939,
    },
    Pinned {
        map: MapId(2),
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xf2e1_5ef9_9668_7203, 0x44c8_64fa_55f5_7555),
            (3000, 0x8be8_44c4_7224_0ab1, 0x9013_1a2b_0e83_ad0c),
            (4500, 0xebe0_c856_ee02_c809, 0xba80_c360_9e11_3dd0),
            (6000, 0x58a0_b856_01b6_a303, 0x2e09_764a_9fee_1f3f),
            (7500, 0x2b2f_2025_f22a_3f6d, 0xeacf_7dfd_2930_54fc),
            (9000, 0x2f28_9173_e524_921b, 0x7968_6ad8_aaa9_19a3),
        ],
        last: 0xeeb4_f509_1feb_b5be,
    },
    Pinned {
        map: MapId(2),
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x5aa4_cbb8_74d9_d56e, 0x470e_3f8b_d661_db9d),
            (3000, 0x1f06_8235_8020_d363, 0xf562_da5f_006f_5622),
            (4500, 0x131e_df63_1b78_7c3a, 0x7823_f8b5_be04_f850),
            (6000, 0x5900_d2b7_c02f_5d9d, 0x596a_bc39_d813_886e),
            (7500, 0xe507_3736_9d87_737f, 0x2f20_cad8_44d4_e9f1),
            (9000, 0x5755_7ab3_7462_c196, 0x1b99_5628_49ad_0890),
            (10500, 0x4ba4_1cef_23c0_c3a8, 0x0f0a_279c_806f_c3bb),
            (12000, 0x87ba_df42_36be_a89f, 0x3dfd_7218_07fb_4628),
        ],
        last: 0xf1ea_226f_5970_57c8,
    },
];
