//! Gameplay witnesses for the build 6997 parity review.

mod common;

use std::io::Read;

use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, ability_def, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, FrameReader, HeroId, Inflictor,
    ItemSlot, Order, OutgoingOrder, RejectReason, ReplayRecord, ServerMsg, SlotId, StatusFlags,
    Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::UnpackedReplay, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};

const WEST: Vec2 = Vec2::from_ints(8000, 5000);
const EAST: Vec2 = Vec2::from_ints(8250, 5000);
const SECOND: u32 = rules::TICKS_PER_SECOND;

struct Match {
    game: LocalMatch,
    match_start: Option<ServerMsg>,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<EventKind>>,
    /// Every snapshot each seat was sent, oldest first, when the match is recorded.
    history: Vec<Vec<WorldView>>,
}

impl Match {
    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)], false)
    }

    fn new(picks: &[(Team, HeroId)], record: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.master_key = [7; 32];
        config.immortal_heroes = false;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, streams) = if record {
            LocalMatch::new_recorded(&config, &delays)
        } else {
            LocalMatch::new(&config, &delays)
        }
        .expect("local match starts");
        let match_start = record.then(|| {
            streams[0]
                .iter()
                .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
                .expect("match start message")
                .clone()
        });
        let mut game = Self {
            game,
            match_start,
            views: vec![None; picks.len()],
            events: vec![Vec::new(); picks.len()],
            history: vec![Vec::new(); picks.len()],
        };
        game.record(streams);
        game.cheat(0, Cheat::CreepSpawning { on: false });
        for (seat, &(team, _)) in picks.iter().enumerate() {
            game.place(seat, if team == Team::Radiant { WEST } else { EAST });
        }
        game.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        game
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => {
                        if self.match_start.is_some() {
                            self.history[seat].push(view.clone());
                        }
                        self.views[seat] = Some(view);
                    }
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    _ => {}
                }
            }
        }
    }

    fn issue(&mut self, seat: usize, unit: Option<EntityId>, order: Order) -> Vec<RejectReason> {
        let tick = self.game.tick();
        let outgoing = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("order advances match");
        let rejected = streams[seat]
            .iter()
            .filter_map(|msg| match msg {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            })
            .collect();
        self.record(streams);
        rejected
    }

    fn order(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let rejected = self.issue(seat, unit, order);
        assert!(
            rejected.is_empty(),
            "order {order:?} was rejected: {rejected:?}"
        );
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, None, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.order(
            seat,
            None,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn advance(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("idle tick advances match");
            self.record(streams);
        }
    }

    fn wait_for(&mut self, ticks: u32, ready: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..ticks {
            if ready(self) {
                return true;
            }
            self.advance(1);
        }
        ready(self)
    }

    fn view(&self, seat: usize) -> &WorldView {
        self.views[seat].as_ref().expect("seat received a snapshot")
    }

    fn handle(&self, viewer: usize, owner: usize) -> EntityId {
        let hero = self.game.hero_of(owner).expect("seat has a hero");
        self.game
            .handle_of(viewer, hero)
            .expect("hero is visible to viewer")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.view(seat)
            .unit(self.handle(seat, seat))
            .expect("own hero in snapshot")
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|slot| slot.id == ability)
            .unwrap_or_else(|| panic!("missing ability {ability:?} in seat {seat}"));
        AbilitySlot(index as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        self.cheat(
            seat,
            Cheat::LearnAbility {
                slot: self.slot(seat, ability).0,
            },
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.order(
            seat,
            None,
            Order::Cast {
                slot: self.slot(seat, ability),
                target,
            },
        );
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).expect("catalogued item");
        self.cheat(seat, Cheat::Item { item });
        let index = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|it| it.id == item))
            .unwrap_or_else(|| panic!("missing item {key} in seat {seat}"));
        ItemSlot(index as u8)
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, None, Order::Use { slot, target });
    }
}

fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
    unit.effects.iter().any(|entry| entry.id == effect)
}

#[test]
fn flaming_lasso_keeps_its_kv_gap_while_batrider_walks() {
    let mut game = Match::duel(HeroId::BATRIDER, HeroId::AXE);
    game.cheat(0, Cheat::Levels { count: 6 });
    game.learn(0, AbilityId::FLAMING_LASSO);
    game.place(1, WEST + Vec2::from_ints(150, 0));
    game.cast(0, AbilityId::FLAMING_LASSO, Target::Unit(game.handle(0, 1)));
    assert!(game.wait_for(SECOND, |g| has_effect(g.hero(1), EffectId::FLAMING_LASSO)));
    game.order(
        0,
        None,
        Order::Move {
            target: Target::Pos(WEST - Vec2::from_ints(850, 0)),
        },
    );
    game.advance(32);

    // Build 6997 `drag_distance` is 300 at every rank. The path can turn,
    // so measure the gap independent of direction, with fixed-point epsilon.
    assert!(has_effect(game.hero(1), EffectId::FLAMING_LASSO));
    let distance = bota_core::isqrt64(game.hero(1).pos.distance_squared(game.hero(0).pos));
    let gap = bota_proto::Fixed {
        raw: distance as i32,
    };
    assert!(
        (gap - bota_proto::Fixed::from_int(300)).abs() <= bota_proto::Fixed::from_ratio(1, 256),
        "Flaming Lasso gap must be 300, got {gap:?}"
    );
}

#[test]
fn boulder_smash_damages_a_bkb_target_without_displacing_it() {
    let mut game = Match::duel(HeroId::EARTH_SPIRIT, HeroId::AXE);
    game.place(1, WEST + Vec2::from_ints(100, 0));
    game.learn(0, AbilityId::BOULDER_SMASH);
    let bkb = game.give(1, "item_black_king_bar");
    game.use_item(1, bkb, Target::None);
    let target = game.handle(0, 1);
    let before = game.hero(1).pos;
    let start = game.events[0].len();
    game.cast(0, AbilityId::BOULDER_SMASH, Target::Unit(target));
    assert!(game.wait_for(SECOND, |g| g.events[0][start..].iter().any(|event| {
        matches!(event, EventKind::Damaged { target: unit, inflictor: Some(Inflictor::Ability(AbilityId::BOULDER_SMASH)), amount, .. }
            if *unit == target && *amount > 0)
    })));
    // Build 6997 applies magical damage through BKB's resistance, while
    // Boulder Smash's non-piercing displacement cannot move the immune unit.
    for _ in 0..5 {
        assert_eq!(game.hero(1).pos, before);
        game.advance(1);
    }
}

/// The records of the match as a replay file keeps them, read back through the reader.
fn replay_records(game: &mut Match) -> Vec<ReplayRecord> {
    let mut writer = ReplayWriter::buffered(None, false).expect("open buffered replay");
    for record in game.game.take_records() {
        writer.record(&record);
    }
    let (stats, buffers) = writer.finish_buffered();
    assert!(!stats.truncated, "fixture recording should be complete");
    let buffers = buffers.expect("buffered replay bytes");
    let mut bytes = Vec::new();
    UnpackedReplay::new(std::io::Cursor::new(buffers.replay))
        .read_to_end(&mut bytes)
        .expect("read recorded replay");
    let mut reader = FrameReader::new();
    reader.push(&bytes);
    let mut records = Vec::new();
    while let Some(record) = reader
        .next_message::<ReplayRecord>()
        .expect("decode replay record")
    {
        records.push(record);
    }
    records
}

#[test]
fn death_prophet_manta_illusion_summons_a_witchcraft_ghost_on_attack() {
    let mut game = Match::duel(HeroId::DEATH_PROPHET, HeroId::AXE);
    let manta = game.give(0, "item_manta");
    game.use_item(0, manta, Target::None);
    assert!(game.wait_for(SECOND, |g| {
        g.view(0)
            .units
            .iter()
            .any(|u| has_effect(u, EffectId::ILLUSION))
    }));
    let illusion = game
        .view(0)
        .units
        .iter()
        .find(|u| has_effect(u, EffectId::ILLUSION))
        .expect("Manta created a controllable illusion")
        .id;
    game.order(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    let victim = game.handle(0, 1);
    let start = game.events[0].len();
    game.order(
        0,
        Some(illusion),
        Order::Attack {
            target: Target::Unit(victim),
        },
    );
    game.advance(3 * SECOND);
    let events = &game.events[0][start..];
    let attacks = events.iter().filter(|event|
        matches!(event, EventKind::Damaged { source: Some(source), target, amount, inflictor: None, .. }
            if *source == illusion && *target == victim && *amount > 0)).count();
    assert!(
        attacks > 0,
        "the controlled illusion must land a normal attack first"
    );
    let ghosts = events
        .iter()
        .filter(|event| {
            matches!(event, EventKind::Damaged {
        target, amount, inflictor: Some(Inflictor::Ability(AbilityId::WITCHCRAFT)), ..
    } if *target == victim && *amount > 0)
        })
        .count();
    assert!(
        ghosts > 0,
        "expected a Witchcraft ghost hit after a Manta illusion attack, saw {ghosts} ghost hits and {attacks} normal hits"
    );
}

#[test]
fn scepter_spirit_siphon_reduces_lane_creep_attack_speed() {
    let mut game = Match::duel(HeroId::DEATH_PROPHET, HeroId::AXE);
    let siphon = AbilityId::SPIRIT_SIPHON;
    game.learn(0, siphon);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: EAST,
        },
    );
    let caster_pos = game.hero(0).pos;
    let creep = game
        .view(0)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::CreepMelee
                && u.pos.within(caster_pos, bota_core::rules::units(400))
        })
        .expect("the cheat spawns a Dire melee creep within cast range");
    let (creep, before) = (creep.id, creep.attack_speed);
    game.cast(0, siphon, Target::Unit(creep));
    assert!(
        game.wait_for(SECOND, |g| g
            .view(0)
            .unit(creep)
            .is_some_and(|u| has_effect(u, EffectId::SPIRIT_SIPHON_SLOW))),
        "Spirit Siphon should attach to the lane creep"
    );
    let after = game
        .view(0)
        .unit(creep)
        .expect("the siphoned creep survived")
        .attack_speed;
    // Scepter: steals 120 attack speed (KV `attack_slow` +120) through the usual floor on a
    // slow (-80 IAS, then the minimum attack speed); the 6997 server gives a lane creep 100 -> 20.
    let expected =
        (before + (-120).max(bota_core::rules::MIN_IAS)).max(bota_core::rules::MIN_ATTACK_SPEED);
    assert_eq!(
        after, expected,
        "expected Scepter Spirit Siphon to take 120 attack speed from the creep's {before}"
    );
}

#[test]
fn armageddon_winds_up_in_place_before_chaos_knight_charges() {
    let mut game = Match::duel(HeroId::CHAOS_KNIGHT, HeroId::AXE);
    game.learn(0, AbilityId::PHANTASM);
    game.cast(0, AbilityId::PHANTASM, Target::None);
    assert!(
        game.wait_for(SECOND, |g| g
            .view(0)
            .units
            .iter()
            .any(|u| has_effect(u, EffectId::ILLUSION))),
        "Phantasm should supply the illusion required by Armageddon"
    );

    let ability = AbilityId::ARMAGEDDON;
    let start = game.events[0].len();
    let origin = game.hero(0).pos;
    game.cast(0, ability, Target::Pos(origin + Vec2::from_ints(0, 700)));
    assert!(
        game.wait_for(SECOND, |g| g.events[0][start..].iter().any(|event| {
            matches!(event, EventKind::AbilityCast { ability: cast, .. } if *cast == ability)
        })),
        "Armageddon must complete its normal cast point"
    );
    game.advance(6);
    assert_eq!(
        game.hero(0).pos,
        origin,
        "expected Chaos Knight to remain at the cast position six ticks into his one-second Armageddon preparation"
    );
}

fn assert_published_flight(caster: HeroId, ability: AbilityId, arrived: impl Fn(&Match) -> bool) {
    let mut game = Match::new(&[(Team::Radiant, caster), (Team::Dire, HeroId::AXE)], true);
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(1, WEST + Vec2::from_ints(0, 700));
    game.learn(0, ability);
    let aim = game.hero(1).pos;
    game.cast(0, ability, Target::Pos(aim));
    let spell = ability_def(ability).expect("ability definition").key;
    let in_flight = |view: &WorldView| {
        view.projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(ability)))
    };
    let mut live = false;
    for _ in 0..2 * SECOND {
        if arrived(&game) {
            break;
        }
        live |= in_flight(game.view(0));
        game.advance(1);
    }
    assert!(
        arrived(&game),
        "{spell} must hit the enemy at the aim point"
    );
    let impact = game.view(0).tick;

    let mut projector = TeamProjector::new(Team::Radiant);
    let (mut replay, mut team_replay) = (false, false);
    for record in replay_records(&mut game) {
        let team_view = projector.project_record(&record);
        let ReplayRecord::Msg(ServerMsg::Snapshot { view }) = &record else {
            continue;
        };
        if view.tick >= impact {
            break;
        }
        replay |= in_flight(view);
        if let Some(ServerMsg::Snapshot { view }) = team_view {
            team_replay |= in_flight(&view);
        }
    }
    assert!(
        live && replay && team_replay,
        "expected {spell} in flight before impact in all three streams, got live={live}, fogless replay={replay}, Radiant replay={team_replay}"
    );
}

#[test]
fn enemy_fog_withholds_ground_aimed_flights_live_and_in_the_replay() {
    for (hero, ability) in [
        (HeroId::BATRIDER, AbilityId::FLAMEBREAK),
        (HeroId::DEATH_PROPHET, AbilityId::SILENCE),
        (HeroId::DROW_RANGER, AbilityId::GUST),
        (HeroId::RATTLETRAP, AbilityId::HOOKSHOT),
    ] {
        let mut game = Match::new(&[(Team::Radiant, hero), (Team::Dire, HeroId::AXE)], true);
        game.place(1, WEST + Vec2::from_ints(0, 3500));
        game.learn(0, ability);
        game.cast(0, ability, Target::Pos(WEST + Vec2::from_ints(600, 0)));
        game.advance(15);
        let in_flight = |view: &WorldView| {
            view.projectiles
                .iter()
                .any(|view| view.inflictor == Some(Inflictor::Ability(ability)))
        };
        assert!(
            game.history[0].iter().any(in_flight),
            "{ability:?} must be published to its owner"
        );
        assert!(
            !game.history[1].iter().any(in_flight),
            "{ability:?} is in fog for Dire"
        );
        let mut projector = TeamProjector::new(Team::Dire);
        for record in replay_records(&mut game) {
            if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&record) {
                assert!(
                    !in_flight(&view),
                    "{ability:?} must also be withheld in the Dire replay"
                );
            }
        }
    }
}

fn was_damaged_by(game: &Match, ability: AbilityId) -> bool {
    game.events[1].iter().any(|event| {
        matches!(event, EventKind::Damaged {
        inflictor: Some(Inflictor::Ability(id)), amount, ..
    } if *id == ability && *amount > 0)
    })
}

#[test]
fn death_prophet_silence_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::DEATH_PROPHET, AbilityId::SILENCE, |game| {
        has_effect(game.hero(1), EffectId::DEATH_PROPHET_SILENCE)
    });
}

#[test]
fn flamebreak_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::BATRIDER, AbilityId::FLAMEBREAK, |game| {
        was_damaged_by(game, AbilityId::FLAMEBREAK)
    });
}

#[test]
fn gust_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::DROW_RANGER, AbilityId::GUST, |game| {
        has_effect(game.hero(1), EffectId::GUST_SILENCE)
    });
}

#[test]
fn hookshot_flight_is_visible_live_and_in_replay() {
    assert_published_flight(HeroId::RATTLETRAP, AbilityId::HOOKSHOT, |game| {
        was_damaged_by(game, AbilityId::HOOKSHOT)
    });
}

#[test]
fn midnight_feast_heals_for_less_when_night_stalker_attacks_a_creep() {
    fn attack_heal(game: &mut Match, victim: EntityId) -> i32 {
        let start = game.events[0].len();
        let inflictor = Some(Inflictor::Ability(AbilityId::MIDNIGHT_FEAST));
        game.order(
            0,
            None,
            Order::Attack {
                target: Target::Unit(victim),
            },
        );
        game.advance(SECOND);
        game.events[0][start..]
            .iter()
            .find_map(|event| match event {
                EventKind::Healed {
                    amount,
                    inflictor: cause,
                    ..
                } if *cause == inflictor => Some(*amount),
                _ => None,
            })
            .expect("Midnight Feast healed Night Stalker after the attack")
    }

    let mut game = Match::duel(HeroId::NIGHT_STALKER, HeroId::AXE);
    game.learn(0, AbilityId::MIDNIGHT_FEAST);
    game.cheat(0, Cheat::TimeOfDay { night: true });
    game.place(1, WEST + Vec2::from_ints(130, 0));
    game.cheat(
        0,
        Cheat::SetPools {
            health: 60,
            mana: 100,
        },
    );
    let victim = game.handle(0, 1);
    let hero_healing = attack_heal(&mut game, victim);

    game.place(0, WEST);
    game.place(1, EAST);
    game.cheat(
        0,
        Cheat::SetPools {
            health: 60,
            mana: 100,
        },
    );
    let nearby = WEST + Vec2::from_ints(130, 0);
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: nearby,
        },
    );
    let creep = game
        .view(0)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .min_by_key(|u| u.pos.distance_squared(game.hero(0).pos))
        .expect("Dire melee creep from CreateCreeps")
        .id;
    let creep_healing = attack_heal(&mut game, creep);
    // Rank-one KV attack_heal is 12 HP. Creeps give 60% of that, and the
    // simulator reports each heal rounded down.
    assert_eq!(hero_healing, 12);
    let expected = bota_proto::Fixed::from_int(12)
        .scale_pct(rules::LIFESTEAL_CREEP_PCT)
        .to_int();
    assert_eq!(creep_healing, expected);
}

#[test]
fn chaotic_offering_fells_a_planted_tree_in_its_impact_area() {
    let mut game = Match::duel(HeroId::WARLOCK, HeroId::AXE);
    let tree = Vec2::from_ints(8032, 5024);
    let branch = game.give(0, "item_branches");
    game.place(0, tree + Vec2::from_ints(-120, 68));
    game.use_item(0, branch, Target::Pos(tree));
    assert!(
        game.wait_for(SECOND, |g| g.view(0).planted_trees.contains(&tree)),
        "Iron Branch should plant the tree within the impact area"
    );
    let ability = AbilityId::CHAOTIC_OFFERING;
    game.learn(0, ability);
    game.cast(0, ability, Target::Pos(tree));
    assert!(
        game.wait_for(2 * SECOND, |g| g.view(0).units.iter().any(|u| {
            u.team == Team::Radiant
                && u.kind != UnitKind::Hero
                && u.pos.within(tree, rules::units(100))
        })),
        "Chaotic Offering's golem must have landed at the tree"
    );
    assert!(
        !game.view(0).planted_trees.contains(&tree),
        "expected Chaotic Offering to fell the tree at {tree:?}, planted trees still visible: {:?}",
        game.view(0).planted_trees
    );
}

#[test]
fn dominated_harpy_scout_is_disarmed_while_take_off_is_active() {
    let mut game = Match::duel(HeroId::AXE, HeroId::LINA);
    game.cheat(0, Cheat::AllVision { on: true });
    game.cheat(0, Cheat::StartGame);
    game.cheat(0, Cheat::SpawnNeutrals);
    let scout_kind = Some(NeutralKind::HarpyScout.id());
    let scout = game
        .game
        .world()
        .neutral
        .iter()
        .find_map(|(unit, kind)| (*kind == NeutralKind::HarpyScout).then_some(unit))
        .unwrap_or_else(|| {
            panic!(
                "the seeded camps include a Harpy Scout among {:?}",
                game.game
                    .world()
                    .neutral
                    .iter()
                    .map(|(_, kind)| *kind)
                    .collect::<Vec<_>>()
            )
        });
    let pos = game
        .game
        .world()
        .transform
        .get(scout)
        .expect("the camp has a spawn position")
        .pos;
    game.place(0, pos + Vec2::from_ints(0, 220));
    let handle = game
        .game
        .handle_of(0, scout)
        .expect("the camp is visible from its edge");
    let helm = game.give(0, "item_helm_of_the_dominator");
    game.use_item(0, helm, Target::Unit(handle));
    assert!(
        game.wait_for(SECOND, |g| g
            .view(0)
            .units
            .iter()
            .any(|u| u.neutral_creep == scout_kind && u.team == Team::Radiant)),
        "Helm of the Dominator must grant control of the Harpy Scout"
    );
    let scout = game
        .view(0)
        .units
        .iter()
        .find(|u| u.neutral_creep == scout_kind && u.team == Team::Radiant)
        .expect("dominated Harpy Scout in own view");
    let id = scout.id;
    let slot = scout
        .abilities
        .iter()
        .position(|a| a.id == NeutralAbility::TakeOff.id())
        .expect("dominated Harpy Scout can cast Take Off");
    game.order(
        0,
        Some(id),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::None,
        },
    );
    assert!(
        game.wait_for(SECOND, |g| g.view(0).unit(id).is_some_and(|u| u
            .statuses
            .bits
            & StatusFlags::FLYING_MOVEMENT
            != 0)),
        "Take Off must grant the Harpy Scout flying movement"
    );
    let scout_pos = game
        .view(0)
        .unit(id)
        .expect("the flying Scout remains visible")
        .pos;
    game.place(1, scout_pos + Vec2::from_ints(130, 0));
    let target = game.handle(0, 1);
    let start = game.events[0].len();
    game.issue(
        0,
        Some(id),
        Order::Attack {
            target: Target::Unit(target),
        },
    );
    game.advance(SECOND);
    let status = game
        .view(0)
        .unit(id)
        .expect("the Scout remains visible")
        .statuses;
    assert_ne!(
        status.bits & StatusFlags::FLYING_MOVEMENT,
        0,
        "Take Off must stay active while testing the attack"
    );
    let shots = game.events[0][start..].iter().filter(|event| matches!(
        event, EventKind::AttackLaunched { attacker, target: Some(on) } if *attacker == id && *on == target
    )).count();
    assert_eq!(
        shots, 0,
        "expected zero attacks from the flying Harpy Scout during Take Off, got {shots}"
    );
}

#[test]
fn phantasm_of_each_same_hero_ally_keeps_its_own_owner_in_team_replay() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::CHAOS_KNIGHT),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(2, EAST + Vec2::from_ints(0, 200));
    game.place(3, EAST + Vec2::from_ints(0, 450));
    game.learn(1, AbilityId::PHANTASM);
    game.cheat(1, Cheat::ToggleUpgrade { scepter: true });
    game.cast(1, AbilityId::PHANTASM, Target::None);
    let counts = |view: &WorldView| {
        [SlotId(2), SlotId(3)].map(|slot| {
            view.units
                .iter()
                .filter(|u| {
                    u.team == Team::Dire && u.hero == Some(HeroId::AXE) && u.owner == Some(slot)
                })
                .count()
        })
    };
    assert!(
        game.wait_for(SECOND, |g| g
            .view(1)
            .units
            .iter()
            .filter(|u| u.hero == Some(HeroId::AXE) && has_effect(u, EffectId::ILLUSION))
            .count()
            == 2),
        "each of the two Axe seats must get a Phantasm"
    );
    let live = counts(game.view(0));
    let tick = game.view(0).tick;
    let mut projector = TeamProjector::new(Team::Radiant);
    let (raw_tick, replay) = replay_records(&mut game)
        .iter()
        .filter(|record| {
            matches!(
                record,
                ReplayRecord::SideFacts(_) | ReplayRecord::Msg(ServerMsg::Snapshot { .. })
            )
        })
        .filter_map(|record| match projector.project_record(record) {
            Some(ServerMsg::Snapshot { view }) => Some((view.tick, counts(&view))),
            _ => None,
        })
        .find(|(recorded, _)| *recorded == tick)
        .expect("recording covers the live comparison tick");
    assert_eq!(
        (live, replay),
        ([2, 2], [2, 2]),
        "expected each Axe seat to own two visible bodies at tick {raw_tick} in both views (live, replay)"
    );
}

/// What a view tells once no handle is read off it: live and replay each name units by handles
/// of their own, so the two are compared by what the units are and show.
fn without_handles(view: &WorldView) -> (Vec<String>, Vec<(SlotId, bool)>) {
    let nameless = EntityId {
        idx: 0,
        generation: 0,
    };
    let mut units: Vec<String> = view
        .units
        .iter()
        .map(|unit| {
            let mut unit = unit.clone();
            unit.id = nameless;
            for effect in &mut unit.effects {
                effect.caster = effect.caster.map(|_| nameless);
            }
            format!("{unit:?}")
        })
        .collect();
    units.sort_unstable();
    let seats = view
        .players
        .iter()
        .map(|player| (player.slot, player.unit.is_some()))
        .collect();
    (units, seats)
}

#[test]
fn phantasms_of_two_same_hero_allies_read_the_same_live_and_in_both_team_replays_on_every_tick() {
    let mut game = Match::new(
        &[
            (Team::Radiant, HeroId::LINA),
            (Team::Dire, HeroId::CHAOS_KNIGHT),
            (Team::Dire, HeroId::AXE),
            (Team::Dire, HeroId::AXE),
        ],
        true,
    );
    game.place(2, EAST + Vec2::from_ints(0, 200));
    game.place(3, EAST + Vec2::from_ints(0, 450));
    game.learn(1, AbilityId::PHANTASM);
    game.cheat(1, Cheat::ToggleUpgrade { scepter: true });
    let from = game.history[0].len();
    game.cast(1, AbilityId::PHANTASM, Target::None);
    game.advance(SECOND);
    let images = game
        .view(1)
        .units
        .iter()
        .filter(|u| u.hero == Some(HeroId::AXE) && has_effect(u, EffectId::ILLUSION))
        .count();
    assert_eq!(images, 2, "setup: one Phantasm of each Axe stands");
    let records = replay_records(&mut game);
    for (seat, team) in [(0, Team::Radiant), (1, Team::Dire)] {
        let mut projector = TeamProjector::new(team);
        let match_start = game.match_start.clone().expect("recorded match");
        let _ = projector.project_record(&ReplayRecord::Msg(match_start));
        let replay: std::collections::BTreeMap<u32, WorldView> = records
            .iter()
            .filter_map(|record| match projector.project_record(record) {
                Some(ServerMsg::Snapshot { view }) => Some((view.tick, view)),
                _ => None,
            })
            .collect();
        let live = &game.history[seat][from..];
        assert!(live.len() > 30, "setup: the images stand for many ticks");
        for view in live {
            let replayed = replay.get(&view.tick).expect("recorded snapshot");
            assert_eq!(
                without_handles(replayed),
                without_handles(view),
                "{team:?} view at tick {}",
                view.tick
            );
        }
    }
}

#[test]
fn shard_split_earth_marks_the_pending_echo_for_both_teams() {
    let mut game = Match::duel(HeroId::LESHRAC, HeroId::AXE);
    let ability = AbilityId::SPLIT_EARTH;
    game.learn(0, ability);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let center = game.hero(1).pos;
    game.cast(0, ability, Target::Pos(center));
    let hits = |g: &Match| {
        g.events[1]
            .iter()
            .filter(|event| {
                matches!(event, EventKind::Damaged {
            inflictor: Some(Inflictor::Ability(AbilityId::SPLIT_EARTH)), amount, ..
        } if *amount > 0)
            })
            .count()
    };
    assert!(
        game.wait_for(2 * SECOND, |g| hits(g) == 1),
        "the initial Split Earth should hit Axe"
    );
    game.advance(SECOND);
    let marked = [0, 1].map(|seat| {
        game.view(seat)
            .ground_zones
            .iter()
            .any(|zone| zone.ability == ability && zone.center == center)
    });
    assert!(
        game.wait_for(5 * SECOND, |g| hits(g) == 2),
        "the pending Shard echo should also hit Axe"
    );
    assert_eq!(
        marked,
        [true, true],
        "expected the pending Split Earth echo at {center:?} to be marked for both teams (Radiant, Dire)"
    );
}

#[test]
fn a_public_split_earth_echo_matches_live_and_replay_through_fog() {
    let mut game = Match::new(
        &[(Team::Radiant, HeroId::LESHRAC), (Team::Dire, HeroId::RIKI)],
        true,
    );
    game.place(1, Vec2::from_ints(15528, 15304));
    game.learn(1, AbilityId::SMOKE_SCREEN);
    let smoke_at = game.hero(1).pos;
    game.cast(1, AbilityId::SMOKE_SCREEN, Target::Pos(smoke_at));

    let ability = AbilityId::SPLIT_EARTH;
    game.learn(0, ability);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let center = game.hero(0).pos + Vec2::from_ints(225, 0);
    game.cast(0, ability, Target::Pos(center));
    let marker = |view: &WorldView| {
        view.ground_zones
            .iter()
            .find(|zone| zone.ability == ability && zone.center == center)
            .copied()
    };
    assert!(game.wait_for(2 * SECOND, |game| marker(game.view(1)).is_some()));
    let dire = game.view(1);
    let echo = marker(dire).expect("Dire receives the echo");
    assert_eq!(echo.remaining_ticks, 0);
    assert!(
        !game
            .game
            .world()
            .can_see_circle(Team::Dire, center, echo.radius)
    );
    assert!(
        dire.ground_zones
            .iter()
            .any(|zone| zone.ability == AbilityId::SMOKE_SCREEN)
    );
    assert!(
        dire.units
            .iter()
            .all(|unit| unit.hero != Some(HeroId::LESHRAC))
    );
    assert!(
        game.view(0)
            .ground_zones
            .iter()
            .all(|zone| zone.ability != AbilityId::SMOKE_SCREEN)
    );

    // Build 6997 gives the Shard two echoes, each five seconds apart.
    game.advance(11 * SECOND);
    assert!(marker(game.view(0)).is_none());
    assert!(marker(game.view(1)).is_none());
    let records = replay_records(&mut game);
    for (seat, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
        let mut replay = TeamProjector::new(team);
        let mut saw_marker = false;
        let mut saw_expire = false;
        for record in &records {
            let Some(ServerMsg::Snapshot { view }) = replay.project_record(record) else {
                continue;
            };
            let Some(live) = game.history[seat]
                .iter()
                .find(|live| live.tick == view.tick)
            else {
                continue;
            };
            let expected = marker(live);
            assert_eq!(marker(&view), expected, "{team:?} at tick {}", view.tick);
            if expected.is_some() {
                if team == Team::Dire {
                    assert!(
                        view.units
                            .iter()
                            .all(|unit| unit.hero != Some(HeroId::LESHRAC))
                    );
                } else {
                    assert!(
                        view.ground_zones
                            .iter()
                            .all(|zone| zone.ability != AbilityId::SMOKE_SCREEN)
                    );
                }
            }
            saw_expire |= saw_marker && expected.is_none();
            saw_marker |= expected.is_some();
        }
        assert!(
            saw_marker && saw_expire,
            "{team:?} replay covers the echo's lifetime"
        );
    }
}

#[test]
fn killing_a_warlock_imp_with_laguna_blade_does_not_detonate_it() {
    let mut game = Match::duel(HeroId::WARLOCK, HeroId::LINA);
    game.cheat(0, Cheat::AllVision { on: true });
    game.place(1, WEST + Vec2::from_ints(0, 330));
    game.learn(0, AbilityId::UPHEAVAL);
    game.learn(1, AbilityId::LAGUNA_BLADE);
    game.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let center = game.hero(0).pos;
    game.cast(0, AbilityId::UPHEAVAL, Target::Pos(center));
    let imp = |g: &Match| {
        g.game
            .world()
            .timed_summons
            .0
            .iter()
            .find(|s| s.ability == AbilityId::ELDRITCH_SUMMONING)
            .map(|s| s.entity)
    };
    assert!(
        game.wait_for(4 * SECOND, |g| imp(g).is_some()),
        "Shard Upheaval must produce a Minor Imp"
    );
    let imp = imp(&game).expect("the summoned Minor Imp");
    let allied = game
        .game
        .handle_of(0, imp)
        .expect("Warlock sees the Minor Imp");
    game.cheat(
        0,
        Cheat::Stun {
            target: Target::Unit(allied),
            ticks: 3 * SECOND,
        },
    );
    game.order(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    let victim = game
        .game
        .handle_of(1, imp)
        .expect("Lina sees the Minor Imp");
    let start = game.events[1].len();
    let lina = game.handle(1, 1);
    game.cast(1, AbilityId::LAGUNA_BLADE, Target::Unit(victim));
    assert!(game.wait_for(SECOND, |g| g.events[1][start..].iter().any(|event|
        matches!(event, EventKind::Died { unit, killer: Some(by), .. } if *unit == victim && *by == lina))),
        "Laguna Blade should kill the Minor Imp before it makes contact");
    game.advance(4);
    let detonations = game.events[1][start..].iter().filter(|event| matches!(event,
        EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::ELDRITCH_SUMMONING)), .. }
        if *target == lina)).count();
    assert_eq!(
        detonations, 0,
        "expected no Minor Imp blast on Lina after her Laguna Blade killed it"
    );
}
