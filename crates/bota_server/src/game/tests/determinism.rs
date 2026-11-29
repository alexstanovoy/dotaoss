//! The determinism contract: whole matches driven by seeded order streams
//! replay to pinned world, view and event fingerprints.

use bota_core::{Catalogue, DOTA_ID, SOLO_MID_TICK_CAP, map_of, rules, rules_for};
use bota_proto::{
    AbilitySlot, Aim, HeroId, ItemId, ItemSlot, MapId, Order, Pick, RulePreset, ServerMsg, SlotId,
    TalentSlot, Target, Team, TickMode, UnitKind, UnitView, Vec2, WorldView, encode_frame_to_vec,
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

/// One pinned match: its map, rule preset, seed and heroes, and what it must replay to.
struct Pinned {
    /// The map it is played on.
    map: MapId,
    /// The rule preset layered onto the map.
    preset: RulePreset,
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
        rules: rules_for(pinned.map, pinned.preset),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 0,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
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
                    events: crate::game::perspective::visible_events(&events, Some(team)),
                },
            );
        }
        if world.tick.is_multiple_of(CHECKPOINT_TICKS) {
            checkpoints.push((world.tick, world.hash(), digest.done()));
        }
    }
    let whole = world.victor().is_some() || horizon >= match_ticks(pinned.preset);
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

/// Ticks a whole match under a rule preset runs for at most.
fn match_ticks(preset: RulePreset) -> u32 {
    if preset == RulePreset::SoloMid {
        SOLO_MID_TICK_CAP
    } else {
        UNCAPPED_TICKS
    }
}

/// Replays the pinned matches on a map and rule preset and checks them against their pins,
/// the whole match.
fn check(map: MapId, preset: RulePreset) {
    for pinned in PINS
        .iter()
        .filter(|pinned| pinned.map == map && pinned.preset == preset)
    {
        assert!(map_of(pinned.map).id == pinned.map, "the map is registered");
        let whole = match_ticks(pinned.preset);
        let (checkpoints, last) = replay(pinned, whole);
        let expected: Vec<_> = pinned
            .checkpoints
            .iter()
            .copied()
            .filter(|&(tick, _, _)| tick <= whole)
            .collect();
        assert_eq!(
            checkpoints, expected,
            "map {} preset {} seed {}: checkpoints diverged",
            pinned.map.0, pinned.preset, pinned.seed
        );
        if let Some(last) = last {
            assert_eq!(
                format!("{last:#018x}"),
                format!("{:#018x}", pinned.last),
                "map {} preset {} seed {}: the end diverged",
                pinned.map.0,
                pinned.preset,
                pinned.seed
            );
        }
    }
}

#[test]
fn map0_matches_replay_their_pinned_fingerprints() {
    check(MapId(0), RulePreset::Default);
}

#[test]
fn map1_matches_replay_their_pinned_fingerprints() {
    check(MapId(1), RulePreset::Default);
}

#[test]
fn solo_mid_matches_replay_their_pinned_fingerprints() {
    check(DOTA_ID, RulePreset::SoloMid);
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
        let pinned = PINS
            .iter()
            .find(|pinned| pinned.preset == RulePreset::SoloMid);
        let mut cfg = config(pinned.expect("a pinned solo-mid match"));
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
        .find(|pinned| pinned.preset == RulePreset::SoloMid)
        .expect("a solo-mid match is pinned");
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
            .map(|pinned| scope.spawn(move || replay(pinned, match_ticks(pinned.preset))))
            .collect();
        for (pinned, record) in PINS.iter().zip(records) {
            let (checkpoints, last) = record.join().expect("pinned replay");
            println!(
                "map {} preset {} seed {} last {:#018x}",
                pinned.map.0,
                pinned.preset,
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
        (1500, 0x9a25_24c5_9e17_bd6d),
        (3000, 0xe7b8_f5d1_2b17_7053),
        (4500, 0x28c4_504c_7a07_e71e),
        (6000, 0x4043_2266_55b6_5218),
    ],
    &[
        (1500, 0xb1d8_2ed9_5269_0c38),
        (3000, 0xfef7_1312_bee6_090a),
        (4500, 0xadf9_23dc_d88e_1e6d),
        (6000, 0x348f_d1e8_02e6_2992),
    ],
    &[
        (1500, 0x42c1_1e12_d348_97c1),
        (3000, 0x287d_f0ac_692b_0f03),
        (4500, 0x60f9_338b_97ac_d78c),
        (6000, 0x2d47_354d_6ca7_0f1f),
    ],
    &[
        (1500, 0x9337_2fb6_3c78_e9f0),
        (3000, 0xa78f_5e64_bd07_212a),
        (4500, 0xbc37_6545_3255_52a7),
        (6000, 0x61db_a639_1dac_8858),
    ],
    &[
        (1500, 0xb617_3a40_38dd_11dd),
        (3000, 0x1fb8_e1af_7860_e791),
        (4500, 0xd4b3_4263_792d_7bf8),
        (6000, 0xfc5d_bb7c_da5b_4f86),
    ],
    &[
        (1500, 0xb82b_f713_6d41_0638),
        (3000, 0xd0e4_0d6d_ecb4_ecc4),
        (4500, 0x6253_603f_cb01_8895),
        (6000, 0x2814_23e5_74d5_7d1c),
    ],
    &[
        (1500, 0x10da_0d0b_d783_4eea),
        (3000, 0xc237_2439_d940_38ed),
        (4500, 0x8cc3_9b3d_aa1c_7b62),
        (6000, 0x6772_300a_ad19_d4e5),
    ],
];

/// Pinned fingerprints across `dota+default`, `demo+default`, and `dota+solo_mid`.
/// World hashes include `MatchRules`; stream digests remain bit-identical to pre-rules pins.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x3558_cb64_69f8_773f, 0x151c_b5b0_3729_b0c6),
            (3000, 0x5623_5980_340f_1209, 0xcb24_4a9d_c331_790e),
            (4500, 0xb44c_c636_4b9d_72bc, 0x4a31_15f9_56d3_9dcf),
            (6000, 0xc49e_3169_6c8e_b3f8, 0xfa6c_d282_4a49_7c37),
            (7500, 0xb812_250b_6dea_e3fd, 0x2bb5_ef96_6020_e2d9),
            (9000, 0xb7b8_43d1_bae5_339c, 0x2efe_9cc6_e2b4_5040),
            (10500, 0xcf78_0976_caf6_adca, 0x76dc_dd1c_67ee_bb38),
            (12000, 0x9358_69f1_4a04_f70e, 0x9f2a_2273_4999_6417),
            (13500, 0xda17_8740_328b_af73, 0x868e_10a3_61e1_4e73),
            (15000, 0x8683_7a14_feb1_355c, 0x2508_3262_0a67_563d),
            (16500, 0x7251_a080_30bc_fdf0, 0x63d1_24f3_9a98_f1ce),
            (18000, 0x2064_b82a_69c8_8ebd, 0x85ad_d454_8f0f_272d),
        ],
        last: 0x6287_c8ce_0c54_8413,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x747a_6c4c_f70e_45b8, 0x5517_835e_e1e4_906e),
            (3000, 0xab45_ab8a_dfb4_e5b8, 0xc555_8045_45fb_73e7),
            (4500, 0xff5c_f879_6554_dccb, 0x04f3_464d_cfd3_bd3f),
            (6000, 0xaaf1_9e61_2471_6307, 0x8ee4_93f4_0022_b28a),
            (7500, 0x5266_488b_f7d3_b527, 0x32ed_bd47_57ab_c421),
            (9000, 0x49cc_e3e0_91cd_bf03, 0x874a_9abb_fa74_9752),
            (10500, 0xcc41_27c3_a4c5_77cf, 0x535f_0f5b_eaa9_c144),
            (12000, 0x72a5_b70c_673a_2d7c, 0x0cf9_b5a0_a5bb_99d3),
            (13500, 0xabdc_d724_ccac_4962, 0xf1e2_b340_734f_371d),
            (15000, 0x7bc1_6b5a_9188_2fab, 0xbe72_f29c_d6a8_d114),
            (16500, 0xb085_26f7_4a46_86c3, 0xd36f_f4f2_829b_9e35),
            (18000, 0x4d56_2a40_8ca6_9fd5, 0xb02a_5bd7_f0e7_e0e0),
        ],
        last: 0x71c5_653f_7c85_8977,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0x79b3_9282_1191_551e, 0xaaa6_fc4a_9ed1_945a),
            (3000, 0x898b_2466_b431_a1e0, 0x5290_f7fb_0ac0_4c7d),
            (4500, 0xdd1c_23c4_0efd_329c, 0x1d05_4b00_8236_2d82),
            (6000, 0x02fb_0db8_eb8a_ad56, 0x4d1c_17d8_e09b_ce1c),
            (7500, 0x4082_fa42_dcbd_6983, 0x8a2c_f16e_a26e_5681),
            (9000, 0xd54d_e637_319d_1ec0, 0x5bfc_3b58_c84c_2e39),
            (10500, 0x8fdf_525b_646d_2a2e, 0x4003_0658_514b_b9fe),
            (12000, 0x886d_ed5f_d3f7_3141, 0x7a2e_838b_aa9e_18bc),
            (13500, 0xe243_05d5_6416_3049, 0xd83b_1c60_cbd9_5510),
            (15000, 0xe7b6_c087_c348_063b, 0x4316_e9fb_65e1_87eb),
            (16500, 0x3670_0bec_3e51_bfc4, 0x5a60_ca0d_e250_ebb9),
            (18000, 0xfcf1_12b3_8927_a5c2, 0x1710_4724_65cb_3cfa),
        ],
        last: 0x094a_eafb_1de0_9cca,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0xad40_45ff_c56f_21f1, 0x5168_e2d3_df68_d8fc),
            (3000, 0xda08_5aa7_d33a_7fee, 0x9daa_499e_23c9_f7a6),
            (4500, 0x7713_1cdc_4496_7418, 0xe3f8_c36e_1dea_f6cd),
            (6000, 0x0f84_0170_cbbb_a1f4, 0xf4bd_5b00_d169_31fa),
            (7500, 0xc247_6978_be64_49e4, 0xb602_25ce_92c8_c16a),
            (9000, 0x58ad_322a_e418_5fec, 0x6260_51d4_3fe0_84c7),
            (10500, 0xdb29_1921_dae3_e743, 0x33bf_6a8a_c0ce_851e),
            (12000, 0xe0aa_a42f_4c35_9e72, 0x7791_ae21_f8d2_07dd),
            (13500, 0x4ec2_b2b3_3036_a8ab, 0xf162_0e99_4f8b_cc98),
            (15000, 0x2ad6_08d4_8864_7574, 0x49d1_7dfb_5ca4_5a10),
            (16500, 0x09a5_61bb_00dc_3538, 0xdd00_44ac_ace3_b38e),
            (18000, 0xfdda_98df_ac6d_a045, 0xa3e2_7528_071f_7991),
        ],
        last: 0x3c87_b5f0_39f0_9a33,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x74cd_a5d6_4cee_b9ca, 0x317b_53e9_60f4_4b23),
            (3000, 0x9177_ded6_0d85_0273, 0x6bea_c751_7571_a108),
            (4500, 0x71e2_484d_3725_9365, 0x8ca7_8d10_b3f6_82b0),
            (6000, 0x396f_f8e0_f3d5_bde5, 0xdcae_23c2_7cb9_c4cd),
            (7500, 0x584b_c215_6fc3_8a85, 0xba72_f936_aba9_5ced),
            (9000, 0x9e59_d4d8_e3ae_d976, 0x9840_5df6_68e2_4fea),
        ],
        last: 0xca0c_4ee5_1f0d_6863,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x2442_37ed_64f3_f1fb, 0x111b_fdb3_c47e_1bee),
            (3000, 0x642a_ad51_7bd7_2907, 0x2a46_b8eb_a525_6b18),
            (4500, 0x3960_b145_0243_f7cd, 0xf15e_665b_33c8_e72d),
            (6000, 0x3448_f0f9_93b3_0187, 0xc985_572a_3f6c_cd6f),
            (7500, 0x6da1_5e12_f5bc_6fb1, 0x4f39_7c12_c210_374b),
            (9000, 0x9eab_874e_15e3_71fc, 0xddd5_f9cc_3de0_f35f),
        ],
        last: 0xd611_2b6e_1f66_ee23,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xe6f0_e26e_309f_9de0, 0x6f8c_9399_5ec7_680f),
            (3000, 0x6908_2458_60b0_568f, 0x9c25_53d9_ddf2_369e),
            (4500, 0x26d3_79a2_7c60_8baf, 0xc076_105e_3341_e4d2),
            (6000, 0x269d_0405_3846_3684, 0x5227_25b5_56b8_b520),
            (7500, 0x0bfc_0558_3281_69a7, 0x6e08_f7f1_6179_5d44),
            (9000, 0x54bb_d5d6_e9ae_1a67, 0x5e0a_d3c8_8aee_0144),
        ],
        last: 0x0d3f_7ea7_c290_bd0a,
    },
];
