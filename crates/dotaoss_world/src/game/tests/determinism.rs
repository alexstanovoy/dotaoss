//! The determinism contract: whole matches driven by seeded order streams
//! replay to pinned world, view and event fingerprints.

use dotaoss_core::{Catalogue, DOTA_ID, SOLO_MID_TICK_CAP, map_of, rules, rules_for};
use dotaoss_proto::{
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
        skip_fountain_linger: false,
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
            let view = world.view(team);
            let tick = view.tick;
            fold(
                &mut digest,
                &ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                    tick,
                    team,
                    view,
                    crate::game::perspective::visible_events(&events, Some(team)),
                    Vec::new(),
                ))),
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
                Err(dotaoss_proto::RejectReason::UnknownTarget),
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
/// Wire version 3 appends the viewer's illusion marker to each unit, moving the
/// encoded stream checkpoints and terminal digests for all seven seeds.
/// Wire version 4 appends the options a hero chose for its upgrades to the own seat's upgrades,
/// which moves the encoded stream checkpoints and terminal digests for all seven seeds again and
/// no world hash.
/// The cast start gate adds turning state to `Orders` (moving all world hashes) and starts turning
/// casts earlier (moving the encoded streams from tick 18000 in seed 1, tick 4500 in seed 2,
/// tick 1500 in seed 3, and tick 3000 in seed 4; solo-mid seeds 5, 6 and 7 keep identical streams).
/// Including ChaCha `stream_id` and `word_pos` in `Stream::state_hash` moves all world hashes and
/// final digests from tick 0 across all seven seeds while keeping all 62 encoded stream digests
/// bit-for-bit identical.
/// Redacting fogged Shrine readiness and sighted-only objective modifiers moves only the encoded
/// stream digests and final digests of `dota+default` seeds 1 and 2, leaving all 62 world hashes
/// and every `demo` and `solo_mid` digest bit-for-bit identical.
/// W4 gameplay parity updates (Buckler hero/player-unit reach, Meteor Hammer tree felling,
/// Shiva's caster-following vision, Manta formation shuffle, melee ward swing-range parity,
/// Mana Draught/Harpy EffectIds, and combat/restoration fixes) leave `dota+default` seeds 1–2
/// and `solo_mid` seed 6 bit-for-bit identical, move `demo` seed 3 from tick 10500 (world from
/// 15000) and seed 4 from tick 7500 (world transiently at 12000), and move only the terminal
/// digest of `solo_mid` seeds 5 and 7.
/// Dota 7.42a live-verified parity fixes (2s hero death vision linger, public auto-cast toggle
/// view projection, MKB/Javelin pierce excluding spell amplification, Orb of Venom lethal HP
/// removal, Hex base move speed preserving flat bonuses, and item debuff potency merge) re-pin
/// all seven seeds; `demo` seed 3 keeps every world checkpoint bit-for-bit identical and
/// `solo_mid` seeds 5–6 keep every mid-match checkpoint bit-for-bit identical.
/// Dota 7.42a live-verified status-flag alignment (Cyclone `STUNNED`, Fear `SILENCED|MUTED|DISARMED`,
/// Dismember `PHASED` while pulling) moves only the encoded stream digests of `demo` seed 3 from
/// tick 13500 onward; all 12 world hashes of seed 3 and all other six seeds remain bit-identical.
/// Each slow, haste and phase of ours that matched no Dota modifier of its own now wears Dota's
/// (the early lane creeps' `modifier_creep_slow` and `modifier_creep_haste`, Phase Boots'
/// `modifier_item_phase_boots_active`, the courier's and Roshan's `modifier_phased`): every seed's
/// encoded streams move from tick 1500, and the world hashes of `dota` seeds 1 and 2 move only at
/// the wave spawns (ticks 4500, 9000 and 13500), where the early lane creeps carry the new kind;
/// every other world checkpoint is bit-identical.
/// Unit states from one derivation (the fountain's respawn protection disarming and making attack
/// immune, every stun its modifier holds told as one, a grip's stun told) move encoded stream
/// digests and final digests of all seven seeds; every world hash stays bit-identical.
/// The movement speed fold moves the world and stream of both default `dota` seeds from tick
/// 4500 and the final digests of all five `dota` matches. With those paths, the duration policy
/// also moves 15 world hashes across seeds 1, 2 and 4 and the final digests of seeds 1 and 4.
/// All 62 stream digests still match the speed change alone.
/// Pudge Meat Hook parity (`HOOK_FOLLOWTHROUGH` applying `ROOTED|MUTED|DISARMED` instead of
/// `STUNNED|MUTED`, `latch_wait` starting the drag without a first-tick jump, and `PHASED` while
/// hooked) moves only the four matches containing Pudge (`HeroId(0)`): `dota+default` seed 1 from
/// tick 9000, seed 2 from tick 6000, `demo+default` seed 3 from tick 1500, and seed 4 stream from
/// tick 3000 (world from tick 13500); all three non-Pudge `solo_mid` seeds remain bit-identical.
/// Updating the `dota` map (`MapId(0)`) to Dota 7.42a build 7029 (2,405 trees) moves `MapId(0)`
/// world hashes and affected `dota` streams/end digests across seeds 1, 2, 5, 6 and 7 while both
/// `demo` (`MapId(1)`) seeds 3 and 4 remain bit-for-bit identical.
/// Adding hidden `courier_transfer_items_to_other_player` to courier ability books, making
/// `courier_autodeliver` a persistent toggleable mode (`Behavior::TOGGLE | AUTOCAST`), and
/// executing rune denies through real attack windups/projectiles moves world and stream
/// checkpoints across all seven seeds.
/// Deleting `RejectReason::CatalogueMismatch` (wire variant 26) shifts subsequent `RejectReason`
/// postcard discriminants in `ServerMsg::OrderRejected`, moving only the encoded stream digests
/// and final digests of `dota+default` (seed 1 from tick 3000, seed 2 from tick 4500) and
/// `demo+default` (seeds 3 and 4 from tick 1500); all 61 world state hashes across all seven
/// seeds and all three `solo_mid` seeds remain bit-for-bit identical.
/// W9 batched protocol break (atomic `ServerMsg::Tick`, folded `WorldView::scans` and
/// `PlayerView::neutral_offer`, retired derived wire fields while keeping `Kit::{max_hp, max_mana}`,
/// typed time, and unified Draft/Match) moves only the encoded stream digests and final digests
/// across all seven seeds; all 61 world state hashes across all seven seeds remain bit-for-bit
/// identical.
const PINS: [Pinned; 7] = [
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 1,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xb93c_a418_20b5_1a6d, 0x03e7_1cfd_e2df_38ec),
            (3000, 0x8a8f_4f6a_5bb5_4e97, 0x2e57_b08f_7759_70bf),
            (4500, 0x6c4c_d1c0_0e8d_4e32, 0x4d55_8e52_25d8_382c),
            (6000, 0x46e8_bcd3_23dc_bb8a, 0x608e_6574_bfa3_4298),
            (7500, 0xf0a6_b5e4_226e_c64c, 0xbdf6_e954_cab6_93e2),
            (9000, 0x87e9_ac1e_a702_3585, 0x4dac_956e_18a4_00e1),
            (10500, 0x0a91_37f3_14a8_7cd6, 0x53cc_276a_5260_ed8c),
            (12000, 0xd4ac_14b3_ae03_7f7c, 0xfcc0_7488_abfd_1a6a),
            (13500, 0x0d89_199b_2ab1_6194, 0x42c4_18c0_3291_bd14),
            (15000, 0x18b1_55de_6bda_2243, 0xacb5_7d0e_95db_af3c),
            (16500, 0x6bd9_4bbd_ac6c_7b88, 0x55bc_2520_975b_5dc1),
            (18000, 0xf9de_a5ca_f62b_6240, 0x55d5_cb41_8f6f_ed20),
        ],
        last: 0xe868_6612_8e8a_0382,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::Default,
        seed: 2,
        heroes: &[1, 0, 1, 1],
        checkpoints: &[
            (1500, 0xf8cd_c45c_da6e_4f32, 0x54c0_4ad7_3e20_f668),
            (3000, 0x83b5_df2e_9334_36d3, 0xb772_f632_f1ea_e819),
            (4500, 0x4698_0df7_25fb_8d1a, 0x5285_84e2_e866_2852),
            (6000, 0xfeaa_cd03_cf1d_0f4c, 0x50ab_8be2_1970_fd30),
            (7500, 0x20cf_5fec_4e70_e614, 0xd711_8d49_c494_c877),
            (9000, 0x7d86_f707_2555_e8ce, 0x8e89_ef2f_4c32_fc16),
            (10500, 0x2a8a_9ea3_fc8d_3811, 0xda16_4d8b_04a8_2101),
            (12000, 0x460f_733f_d3bf_6ec2, 0x33b4_b2fb_5041_b574),
            (13500, 0x6bf7_4ae4_48e4_1bf6, 0x893b_7108_58e8_a278),
            (15000, 0xc05f_733b_371c_8475, 0xa783_149b_6dbe_8eee),
            (16500, 0xa23a_4557_efc8_2298, 0xcae1_8c24_e593_a122),
            (18000, 0x6795_179a_3a3c_b2c1, 0x2680_d9fe_57ff_b57e),
        ],
        last: 0xe2aa_3a71_6196_0963,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 3,
        heroes: &[1, 0],
        checkpoints: &[
            (1500, 0xaf38_30be_3932_bad2, 0x0124_2ee4_1510_78cc),
            (3000, 0x40c9_47a1_f7b2_bc8e, 0x1b50_8eb3_0259_4bcb),
            (4500, 0xaf49_49f9_8f7b_2643, 0x30e6_e22c_3b96_7469),
            (6000, 0x0763_26d6_2710_3c83, 0x8c15_69eb_99d9_afe1),
            (7500, 0xe95e_f90c_102a_088f, 0x094c_eb05_5620_720b),
            (9000, 0xfb60_fb92_8e50_8c52, 0xd81f_7ac3_b9a0_ce4d),
            (10500, 0x859a_6a71_af73_d8da, 0x4214_e373_edde_af73),
            (12000, 0x2d44_d099_24f1_d1b9, 0x9849_6287_efef_bdc3),
            (13500, 0x5eab_b726_de6d_df49, 0x49e6_ce4c_dd58_41fd),
            (15000, 0x1e01_1605_cbbb_2be0, 0x7cff_3fec_2a27_204f),
            (16500, 0x7b1f_fa62_d17a_8193, 0x49af_af74_6dd1_67c5),
            (18000, 0x8ca0_7ea1_d357_b569, 0x72f8_4161_7a15_c830),
        ],
        last: 0x7b80_e09c_d7d8_610e,
    },
    Pinned {
        map: MapId(1),
        preset: RulePreset::Default,
        seed: 4,
        heroes: &[0, 1],
        checkpoints: &[
            (1500, 0x4a0d_b6ec_7b68_4e34, 0xe745_1596_c14a_5fbc),
            (3000, 0x3fcf_d0eb_0868_bc4c, 0x9c63_df48_bf20_a1ba),
            (4500, 0xde67_8171_f05f_62d4, 0xa636_7d2b_8185_b8f1),
            (6000, 0x8d22_9f48_12e6_d422, 0x2535_2686_f9a4_bf20),
            (7500, 0x357a_9c67_45bc_a354, 0xcccf_8731_3c54_e61e),
            (9000, 0xcb35_81ae_9f29_090b, 0x5434_39ed_9e72_e5b7),
            (10500, 0x3523_105b_6703_db9e, 0xdcf2_a9af_3369_1a56),
            (12000, 0x8c2d_6cd2_68f0_12fe, 0x76aa_0f8e_8c99_8206),
            (13500, 0xf5f5_8b05_39bd_2c98, 0x4593_8e56_143f_0240),
            (15000, 0xf8bc_293e_4fcb_babe, 0x4563_69bb_4ceb_2c20),
            (16500, 0xa18f_bf3a_a1c6_de5b, 0xa16a_98db_338f_65ba),
            (18000, 0x9764_9fd6_173a_912b, 0x500d_2fdc_1b6e_0af6),
        ],
        last: 0xff07_0fbf_f240_d77e,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 5,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0xed69_8ee8_c138_b02a, 0x06cb_b24e_a84d_bceb),
            (3000, 0x34f4_f02a_159c_a145, 0xd656_87a5_598a_0b85),
            (4500, 0xbc61_648a_ada9_37b1, 0x9599_eb30_14e4_8787),
        ],
        last: 0x4dd9_444a_55e2_dc44,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 6,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x6a33_9864_e9c7_083b, 0xb8f9_5eef_9eff_e722),
            (3000, 0x71a2_6971_287b_9ebe, 0x07c9_e8b4_cb59_e36b),
            (4500, 0x12ad_3efb_66d1_f587, 0xb687_3409_7471_52cf),
        ],
        last: 0xd784_6d5e_0641_364c,
    },
    Pinned {
        map: MapId(0),
        preset: RulePreset::SoloMid,
        seed: 7,
        heroes: &[1, 1],
        checkpoints: &[
            (1500, 0x4af1_18a4_18b5_591f, 0x2a6d_4dd5_266d_1621),
            (3000, 0xfc0b_9ffd_890c_0cad, 0xd207_85d1_4173_6df7),
            (4500, 0x7816_d958_9672_0055, 0x2fa7_c57b_6af9_0511),
            (6000, 0xd083_5653_86cd_6726, 0xd0c3_41fe_f460_c48e),
            (7500, 0x2faf_03e2_852d_d2a1, 0xe5fc_fb06_0fac_6bcc),
            (9000, 0xb381_9706_7235_82ba, 0xe0b1_b2e2_6073_0528),
            (10500, 0x0205_c8f3_a2a1_effc, 0x131d_a491_eaee_f5c3),
        ],
        last: 0x6b3c_7ef7_2349_175e,
    },
];
