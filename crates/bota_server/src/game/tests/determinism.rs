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
    replay_with(pinned, horizon, Eyes::Side, true)
}

/// The same command stream, with optional side projections between simulation steps.
fn replay_with(
    pinned: &Pinned,
    horizon: u32,
    eyes: Eyes,
    project_sides: bool,
) -> (Vec<(u32, u64, u64)>, Option<u64>) {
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
        for team in [Team::Radiant, Team::Dire]
            .into_iter()
            .filter(|_| project_sides)
        {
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
fn blind_hashes(project_sides: bool) -> Vec<Vec<(u32, u64)>> {
    PINS.iter()
        .map(|pinned| {
            replay_with(pinned, BLIND_TICKS, Eyes::All, project_sides)
                .0
                .into_iter()
                .map(|(tick, world, _)| (tick, world))
                .collect()
        })
        .collect()
}

/// Prints fog-blind checkpoints to diagnose the projection invariant.
#[test]
#[ignore = "records pins"]
fn print_blind_pins() {
    for hashes in blind_hashes(true) {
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

/// Side projection must not affect identically commanded simulations. 75b65963's
/// fixed-facing rules and 99ca841a's sourced forest changed historical hashes for
/// legitimate rule reasons. Compare executions directly; the forest regression
/// separately catches 99ca841a's viewer-local ID contamination without re-pinning.
#[test]
fn what_the_sides_are_shown_never_changes_the_simulation() {
    assert_eq!(blind_hashes(true), blind_hashes(false));
}

/// Pinned fingerprints across `dota+default`, `demo+default`, and `dota+solo_mid`.
/// Re-recorded for Dota 7.42a parity (build 6997, unified mechanics and retired IDs).
/// Wire version 2 updates the encoded stream and final digests. The world checkpoints
/// change where the innate melee block rolls a flat chance. Wave 3B also changes
/// the streams for damage mute and attributed restoration. The projectile view's `homing` flag
/// changes the encoded streams and final digests, not the world checkpoints.
/// Hook followthrough also changes the demo stream digests when its owner sees the marker.
/// A unit that keeps a target its side no longer sees stops walking to where the target really
/// stands, which moves the checkpoints of default seed 2 on `dota` and seeds 3 and 4 on `demo`.
/// A hooked unit is no longer eased apart from the bodies it is dragged through on the ticks the
/// hook moves it, which moves default seed 4 on `demo` from tick 12000 on (the push, slide and
/// Roshan changes of the same wave move none of the pinned matches).
/// Fractional Agility armor changes all seven encoded streams by tick 1500. Exact physical
/// losses first move the world at tick 1500 in seeds 3, 4 and 6, then at tick 3000 in seeds
/// 1, 2, 5 and 7. Hook still changes the combined `demo` seed 4 from tick 12000 on. The aggro view's
/// `engaged` flag changes the encoded streams and final digests, not the world checkpoints. So does the
/// aggro view telling an enemy hero's target to the side it swings at, from its first swing on (as Dota's
/// `GetAttackTarget` does): every stream differs from the checkpoint at 1500 ticks, but for default seed 2 on
/// `dota`, which differs from 3000.
/// Hurricane's vector aim changes the terminal view in solo-mid seeds 5 and 7 when the
/// Wildkins become visible.
/// Iron Branch provenance moves the world hash while its tree stands in seed 2 at
/// tick 15000 and seed 4 at tick 9000.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xdb94_0d45_aaa6_aee3, 0x3e44_e65b_7206_146e),
            (3000, 0x2088_a4ba_4cbe_2acb, 0x10be_9507_9423_d066),
            (4500, 0x3f67_01f8_aa5d_ca44, 0xbc2b_13f9_bfeb_ea91),
            (6000, 0x32c4_e295_c390_24b0, 0x5f20_5615_17b6_d9b1),
            (7500, 0x0248_9fdf_b32e_888f, 0x89f5_ed91_351b_b216),
            (9000, 0x57f2_32b2_74e2_9e31, 0x4ba6_2641_8a39_e55f),
            (10500, 0x5a92_736e_bccc_56e6, 0x1364_8883_2f1f_1138),
            (12000, 0x0561_6081_f734_db66, 0x4123_b642_19c0_ea5c),
            (13500, 0x72c1_e948_0dcc_4c97, 0xb87b_8f52_61d4_12f6),
            (15000, 0x0456_7f79_992e_e1ac, 0x7972_cf28_4726_446e),
            (16500, 0x0cde_246a_1196_944e, 0x6421_9ee9_d5d5_d35e),
            (18000, 0xb5ea_2bbf_082e_d555, 0xe500_bb55_fdfb_b642),
        ],
        last: 0x49dd_a20a_4cff_70bf,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0x6517_313f_4f67_dc81, 0x4f0a_418c_e6c4_152b),
            (3000, 0x532e_20ff_3698_29e0, 0xa577_e09f_9355_94d0),
            (4500, 0x2e7a_414b_6825_a6b9, 0xf591_e490_4bcc_2046),
            (6000, 0x7f57_eec8_9c1b_1c70, 0xac63_9af4_49f8_4761),
            (7500, 0xda4b_933c_29a2_96e2, 0x943b_9d3d_de49_6439),
            (9000, 0xa167_8056_11ae_6961, 0x1cd2_7193_18f1_ba0a),
            (10500, 0x2bed_a3ba_06de_3722, 0x293d_8e09_1c97_4fbe),
            (12000, 0xf781_678d_d092_8d09, 0xbde8_e91f_c22b_ad37),
            (13500, 0x914d_1810_4a64_5b9f, 0x8bbc_d38e_406b_a5d8),
            (15000, 0x052d_5c70_87d7_82e4, 0x4477_be2a_2649_8c80),
            (16500, 0x230b_a352_8363_fff6, 0x7f95_8483_a778_f760),
            (18000, 0x0d30_4de3_8faa_51aa, 0xec31_1fc6_248b_fc1a),
        ],
        last: 0xfc09_7ce5_441a_5021,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0x87b2_beba_8696_6ea5, 0x4af4_22ad_3914_b212),
            (3000, 0xcebb_73d3_b686_0f47, 0x63f1_a366_6dab_5715),
            (4500, 0x5174_1e8e_c2d3_4d19, 0x29cd_2173_b8dc_e78e),
            (6000, 0x7f7f_2e6b_90e0_be69, 0xcb9f_f7f7_414a_1ba0),
            (7500, 0xfc42_9821_8e57_6d1e, 0x2926_78d6_1fe9_7c7f),
            (9000, 0x1297_8621_2124_3f29, 0xadfb_c5a8_d0ca_00db),
            (10500, 0x0d30_1131_ca8c_24ac, 0x58d8_c102_c1d0_61ce),
            (12000, 0x7661_d366_af86_40d3, 0x9b7b_e938_efd0_340f),
            (13500, 0x9c2b_f9a0_c206_ac45, 0xa73d_3aa9_4e1e_8345),
            (15000, 0x70d3_473b_4e69_c32d, 0x90e6_2982_f98f_e708),
            (16500, 0xa7a8_0910_b33e_c787, 0x98f4_c782_fe03_4c22),
            (18000, 0x4116_0528_4ecc_bba6, 0xb037_7cdf_16cf_a79c),
        ],
        last: 0x2e0e_56bf_0140_ba17,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x2bed_3bfe_8506_297d, 0xa700_5c89_02d8_b267),
            (3000, 0xa396_a602_5ac2_38c4, 0x66d8_b922_daf6_5e2e),
            (4500, 0xabcc_ecd9_f421_cd9c, 0xb900_3754_2231_94fc),
            (6000, 0x7174_f4ee_6c49_69f2, 0x14a4_2fd3_0156_74d8),
            (7500, 0xd9f9_c5a0_1d74_0db1, 0xc79c_6c04_4d73_27a3),
            (9000, 0x4f61_321a_eff5_da12, 0xf404_3ef1_ddb8_523b),
            (10500, 0x39c6_3553_d8c7_cf6f, 0x0ad5_48b6_fb24_aef3),
            (12000, 0xbe34_ba2e_40c9_914d, 0x5a16_f170_46dd_ebf7),
            (13500, 0xb540_e397_98e2_c28c, 0x5b98_8579_e404_cee3),
            (15000, 0xcdca_9aeb_da38_40bc, 0x5067_1e31_cef9_f1bd),
            (16500, 0x7050_1fa0_b867_d335, 0x9f86_327f_35cd_6d9a),
            (18000, 0xf10b_ab8a_0af7_5576, 0x48fa_7909_7662_1559),
        ],
        last: 0xda5a_4876_dd1d_bef1,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x7931_b7f3_cb1b_8df7, 0xdf85_dae6_26a3_990c),
            (3000, 0x0e99_bbba_3739_f2cd, 0x52e9_bc79_3609_076f),
            (4500, 0xd6be_1466_9382_886a, 0xe5f8_4516_6874_f521),
            (6000, 0xaff5_4cf9_eb88_9f07, 0x44dd_c84b_fc89_2aa5),
            (7500, 0x8af7_3ad9_5b9a_a77c, 0x55c2_c236_1f91_bfe2),
            (9000, 0x357e_7c49_624c_e58c, 0x9a3b_4581_dcab_cf2d),
            (10500, 0xbdc5_6d09_4374_eaea, 0x0b3f_7179_b066_1d18),
            (12000, 0x44ac_4b7e_4ccd_cbdb, 0xcb60_08c8_de34_4ea3),
            (13500, 0xb6f7_5a9d_cb34_2eed, 0x8647_16c1_0c47_4bca),
            (15000, 0xec8d_4370_d6f6_c6eb, 0xf208_f9b4_2b9c_f091),
            (16500, 0x7150_ee6f_0fd6_0583, 0xb6f5_a607_e127_6106),
        ],
        last: 0x2c36_1976_22a4_1778,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x478e_667c_1842_5925, 0xf9d8_24d8_238f_634b),
            (3000, 0x0ed8_f0d1_135b_f3ee, 0x1cde_5c71_5ec3_040b),
            (4500, 0x3252_f631_fbbd_5b5a, 0xf5d0_f93b_bd08_3bd0),
            (6000, 0xb229_1e7a_79bb_1062, 0xee42_95cb_19ab_0aca),
            (7500, 0x32ec_e511_1fda_9e37, 0x921d_1bbb_df21_b72c),
        ],
        last: 0x1e45_acd8_7c6b_213a,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x584e_ba3b_3ebb_fc82, 0x8d4c_917c_5071_9fb9),
            (3000, 0x7f06_b756_968e_fdba, 0x2bc2_d19b_c1b0_89db),
            (4500, 0x9496_6825_4f0c_02ee, 0x41b3_841f_7cd6_ae5c),
            (6000, 0x5958_44d2_e58d_acbc, 0xac49_1657_b6b2_550f),
            (7500, 0x22c6_2501_4342_92ab, 0xc123_cf90_2147_2f68),
            (9000, 0x7430_ebb0_309c_bb0b, 0x045e_009d_95d8_0c01),
            (10500, 0x3bef_0026_09c1_58ca, 0xd325_fd70_ffdd_c880),
        ],
        last: 0x7ca4_06cf_0457_3610,
    },
];
