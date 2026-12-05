//! Gameplay review witnesses for Dota 7.42a build 6997.

mod common;
mod pv3_w3;

use bota_core::{CellGrid, DOTA_ID, item_by_key, rules, tree_cells};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, FrameReader, HeroId, Inflictor,
    ItemSlot, Order, OutgoingOrder, RejectReason, ReplayRecord, ServerMsg, StatusFlags, Target,
    Team, UnitView, Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::UnpackedReplay, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};
use std::io::{Cursor, Read};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    match_start: ServerMsg,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<(u32, EventKind)>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, false)
    }

    fn start(picks: &[(Team, HeroId)], recorded: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.neutral_items = true;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let start = if recorded {
            LocalMatch::new_recorded
        } else {
            LocalMatch::new
        };
        let (game, opening) =
            start(&config, &vec![OrderDelay::NONE; picks.len()]).expect("match starts");
        let match_start = opening[0]
            .iter()
            .find(|message| matches!(message, ServerMsg::MatchStart { .. }))
            .expect("match start message")
            .clone();
        let mut scenario = Self {
            game,
            match_start,
            views: vec![None; picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        scenario.receive(opening);
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        for (seat, _) in picks.iter().enumerate() {
            scenario.place(seat, east(200 * seat as i32));
        }
        scenario.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        scenario
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn receive(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<RejectReason> {
        let mut rejected = Vec::new();
        for (seat, messages) in streams.into_iter().enumerate() {
            for message in messages {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                    ServerMsg::Events { tick, events } => {
                        self.events[seat].extend(events.into_iter().map(|event| (tick, event)));
                    }
                    ServerMsg::OrderRejected { reason, .. } => rejected.push(reason),
                    _ => {}
                }
            }
        }
        rejected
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
        let streams = self.game.step(&orders).expect("order tick");
        self.receive(streams)
    }

    fn order(&mut self, seat: usize, order: Order) {
        let rejected = self.issue(seat, None, order);
        assert!(rejected.is_empty(), "{order:?} rejected with {rejected:?}");
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn wait(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("idle tick");
            let rejected = self.receive(streams);
            assert!(rejected.is_empty(), "deferred rejections {rejected:?}");
        }
    }

    fn view(&self, viewer: usize) -> &WorldView {
        self.views[viewer].as_ref().expect("seat snapshot")
    }

    fn unit(&self, viewer: usize, id: EntityId) -> &UnitView {
        self.view(viewer)
            .unit(id)
            .expect("standing unit in seat view")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.unit(
            seat,
            self.view(seat).players[seat].unit.expect("own hero handle"),
        )
    }

    fn target(&self, viewer: usize, target: usize) -> Target {
        let hero = self.game.hero_of(target).expect("seat hero");
        Target::Unit(self.game.handle_of(viewer, hero).expect("visible hero"))
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|row| row.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}"));
        AbilitySlot(slot as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self.slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
    }

    fn give(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).expect("catalogued item");
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|entry| entry.is_some_and(|entry| entry.id == item))
            .unwrap_or_else(|| panic!("seat {seat} lacks {key}"));
        ItemSlot(slot as u8)
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) -> u32 {
        let since = self.game.tick();
        let caster = self.hero(seat).id;
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
        for _ in 0..60 {
            if let Some(&(tick, _)) = self.events[seat].iter().rev().find(|(tick, event)| {
                *tick >= since
                    && matches!(event, EventKind::AbilityCast { caster: unit, ability: id, .. }
                    if *unit == caster && *id == ability)
            }) {
                return tick;
            }
            self.wait(1);
        }
        panic!("{ability:?} did not resolve within 60 ticks");
    }
}

#[test]
fn team_replay_learns_a_felled_rooted_tree_from_a_visible_covered_cell() {
    let mut game = Match::start(
        &[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)],
        true,
    );
    let at = Vec2::from_ints(1600, 5376);
    let index = game
        .game
        .world()
        .trees
        .spots()
        .iter()
        .position(|&pos| pos == at)
        .expect("setup: map tree on the edge of Radiant sight");
    let slot = game.give(1, "item_tango");
    game.place(1, at + Vec2::from_ints(104, 0));
    game.order(
        1,
        Order::Use {
            slot,
            target: Target::Pos(at),
        },
    );
    game.wait(16);
    let world = game.game.world();
    assert!(
        !world.trees.rooted_stands(index),
        "setup: Sven ate the selected tree"
    );
    assert!(
        !world.can_see_point(Team::Radiant, at),
        "setup: the tree center remains in fog"
    );
    assert!(
        tree_cells(at).any(|cell| world.can_see_point(Team::Radiant, CellGrid::cell_center(cell))),
        "setup: Radiant sees one cell covered by the tree"
    );
    let index = index as u32;
    let live = game.view(0).clone();

    let mut writer = ReplayWriter::buffered(None, false).expect("replay writer");
    writer.record(&ReplayRecord::Msg(game.match_start));
    for record in game.game.take_records() {
        writer.record(&record);
    }
    let (stats, buffers) = writer.finish_buffered();
    assert!(!stats.truncated, "setup: recorded the whole scenario");
    let bytes = buffers.expect("replay bytes").replay;
    let mut expanded = Vec::new();
    UnpackedReplay::new(Cursor::new(bytes))
        .read_to_end(&mut expanded)
        .expect("unpack replay");
    let mut reader = FrameReader::new();
    reader.push(&expanded);
    let mut projector = TeamProjector::new(Team::Radiant);
    let mut replay = None;
    while let Some(record) = reader
        .next_message::<ReplayRecord>()
        .expect("decode replay record")
    {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&record) {
            replay = Some(view);
        }
    }
    assert!(
        reader.is_empty(),
        "setup: the replay ended at a record boundary"
    );
    assert!(
        live.felled_trees.contains(&index),
        "live Radiant learns from the visible covered cell"
    );
    pv3_w3::assert_team_view(&live, &replay.expect("recorded snapshot"), |view| {
        view.felled_trees.contains(&index)
    });
}

fn east(distance: i32) -> Vec2 {
    ARENA + Vec2::from_ints(distance, 0)
}

#[test]
fn firesnap_cookie_leaves_the_ally_in_place_until_the_projectile_arrives() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::SNAPFIRE),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.place(1, east(480));
    game.place(2, east(-1600));
    game.learn(0, AbilityId::FIRESNAP_COOKIE);

    let start = game.hero(1).pos;
    let target = game.hero(1).id;
    let cast = game.cast(0, AbilityId::FIRESNAP_COOKIE, Target::Unit(target));
    let first_move = (0..30).find_map(|_| {
        if game.hero(1).pos != start {
            return Some(game.game.tick().saturating_sub(cast));
        }
        game.wait(1);
        None
    });
    // KV projectile_speed 1200. Tracking follows the target's center,
    // advancing 40 units on each tick after the cast. The hop starts on contact.
    let flight = 480 * 30 / 1200;
    assert_eq!(
        first_move,
        Some(flight),
        "expected Axe 480 units away to start the Firesnap Cookie hop on tick 12 after the cast, got {first_move:?}"
    );
}

#[test]
fn illusory_orb_pulses_around_its_current_position() {
    let damage_at = |distance| {
        let mut game = Match::new(&[(Team::Radiant, HeroId::PUCK), (Team::Dire, HeroId::SVEN)]);
        game.place(1, east(distance));
        game.cheat(0, Cheat::Levels { count: 9 });
        for _ in 0..4 {
            game.learn(0, AbilityId::ILLUSORY_ORB);
        }
        game.order(
            0,
            Order::LearnTalent {
                talent: bota_proto::TalentSlot(1),
            },
        );
        let Target::Unit(target) = game.target(0, 1) else {
            unreachable!()
        };
        game.cast(0, AbilityId::ILLUSORY_ORB, Target::Pos(east(700)));
        game.wait(65);
        game.events[0]
            .iter()
            .filter_map(|(_, event)| match event {
                EventKind::Damaged {
                    target: on,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::ILLUSORY_ORB)),
                    ..
                } if *on == target => Some(*amount),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // The 225-radius orb moves 25 units per tick. At the first 0.5 s pulse,
    // its center is 375 from the origin. Sven's 24-unit hull at 115 is out
    // of range, though the previous center (350) was in range.
    // Contact: (280 + 35 talent) × .73 reports 230. A valid 3% pulse reports 7.
    assert_eq!(damage_at(115), [230]);
    assert_eq!(damage_at(350), [230, 7]);
}

#[test]
fn starstorm_retargets_its_second_meteor_when_the_first_target_dies() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::MIRANA),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.place(1, east(100));
    game.place(2, east(240));
    game.learn(0, AbilityId::STARFALL);
    game.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );

    let Target::Unit(axe) = game.target(0, 1) else {
        unreachable!()
    };
    let Target::Unit(sven) = game.target(0, 2) else {
        unreachable!()
    };
    game.cast(0, AbilityId::STARFALL, Target::None);
    game.wait(65);
    assert!(
        game.events[0]
            .iter()
            .any(|(_, event)| { matches!(event, EventKind::Died { unit, .. } if *unit == axe) }),
        "setup: the primary meteor killed the closest target"
    );
    let ticks: Vec<_> = game.events[0]
        .iter()
        .filter_map(|(tick, event)| match event {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::STARFALL)),
                ..
            } if *target == sven => Some(*tick),
            _ => None,
        })
        .collect();
    assert_eq!(
        ticks.len(),
        2,
        "expected Sven to take his primary meteor and the retargeted second meteor, got hit ticks {ticks:?}"
    );
}

#[test]
fn solar_guardian_recalls_celestial_hammer_before_takeoff() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::DAWNBREAKER),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.place(1, east(500));
    game.place(2, east(-1600));
    game.learn(0, AbilityId::CELESTIAL_HAMMER);
    game.learn(0, AbilityId::SOLAR_GUARDIAN);
    let converge = game.slot(0, AbilityId::CONVERGE);
    game.cast(0, AbilityId::CELESTIAL_HAMMER, Target::Pos(east(650)));

    let guardian = game.slot(0, AbilityId::SOLAR_GUARDIAN);
    game.order(
        0,
        Order::Cast {
            slot: guardian,
            target: Target::Pos(game.hero(1).pos),
        },
    );
    game.wait(26);
    assert!(
        game.hero(0)
            .channel
            .is_some_and(|channel| channel.ability == AbilityId::SOLAR_GUARDIAN),
        "setup: Solar Guardian is channeling before takeoff"
    );
    game.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    assert!(
        game.hero(0).channel.is_none(),
        "setup: Stop ended the channel before takeoff"
    );
    let before = game.hero(0).pos;
    let rejected = game.issue(
        0,
        None,
        Order::Cast {
            slot: converge,
            target: Target::None,
        },
    );
    game.wait(30);
    assert_eq!(
        game.hero(0).pos,
        before,
        "expected Converge to leave Dawnbreaker at {before:?} after Solar Guardian recalled the hammer, rejections {rejected:?}"
    );
}

#[test]
fn block_of_cheese_regenerates_one_hundred_barrier_per_second() {
    let (mut game, mut before) = damage_savory_shield();
    // Start measuring on the first recovery tick regardless of when the idle delay ends.
    for _ in 0..=6 * rules::TICKS_PER_SECOND {
        game.wait(1);
        let now = savory_shield(&game);
        if now > before {
            before = now;
            break;
        }
    }
    assert!(
        before < 400,
        "setup: the barrier has at least 100 capacity to replenish, got {before}"
    );
    game.wait(rules::TICKS_PER_SECOND);
    assert_eq!(
        savory_shield(&game) - before,
        100,
        "expected Savory Shield to regain 100 capacity over 30 idle ticks from capacity {before}"
    );
}

#[test]
fn block_of_cheese_waits_to_recharge_after_an_absorbed_enemy_hit() {
    let (mut game, before) = damage_savory_shield();
    game.wait(rules::TICKS_PER_SECOND);
    assert_eq!(
        savory_shield(&game),
        before,
        "expected Savory Shield to hold at {before} one second after absorbing Sven's Dagon because the idle delay is five seconds"
    );
}

fn savory_shield(game: &Match) -> u32 {
    game.hero(0)
        .effects
        .iter()
        .find(|effect| effect.id == EffectId::ROYALE_WITH_CHEESE_SHIELD)
        .and_then(|effect| effect.stacks)
        .expect("Savory Shield capacity in view")
}

fn damage_savory_shield() -> (Match, u32) {
    let mut game = Match::duel(HeroId::AXE, HeroId::SVEN);
    let dagon = game.give(1, "item_dagon");
    let slot = game.give(0, "item_royale_with_cheese");
    game.order(
        0,
        Order::Use {
            slot,
            target: Target::None,
        },
    );
    assert_eq!(
        savory_shield(&game),
        500,
        "setup: Block of Cheese equipped its full barrier"
    );
    let health = game.hero(0).hp;
    let target = game.target(1, 0);
    game.order(
        1,
        Order::Use {
            slot: dagon,
            target,
        },
    );
    for _ in 0..30 {
        let capacity = savory_shield(&game);
        if capacity < 500 {
            assert_eq!(
                game.hero(0).hp,
                health,
                "setup: the barrier absorbed the entire Dagon hit"
            );
            return (game, capacity);
        }
        game.wait(1);
    }
    panic!("setup: Sven's Dagon did not hit Axe's barrier");
}

#[test]
fn spirit_bear_return_stops_when_rod_of_atos_roots_the_bear() {
    let mut game = Match::duel(HeroId::LONE_DRUID, HeroId::AXE);
    let atos = game.give(1, "item_rod_of_atos");
    // Cast within Atos range and outside the bear's acquisition range, so
    // normal pursuit after the root expires cannot move the bear.
    game.place(1, east(950));
    game.cheat(0, Cheat::AllVision { on: true });
    game.cast(0, AbilityId::SPIRIT_BEAR, Target::None);
    let find_bear = |viewer| {
        game.view(viewer)
            .units
            .iter()
            .find(|unit| {
                unit.abilities
                    .iter()
                    .any(|ability| ability.id == AbilityId::SPIRIT_BEAR_RETURN)
            })
            .expect("viewer sees the summoned bear")
            .id
    };
    let bear_id = find_bear(0);
    let enemy_bear = find_bear(1);
    let start = game.unit(0, bear_id).pos;
    let slot = game
        .unit(0, bear_id)
        .abilities
        .iter()
        .position(|ability| ability.id == AbilityId::SPIRIT_BEAR_RETURN)
        .expect("Return slot");
    game.place(0, east(1100));
    let rejected = game.issue(
        0,
        Some(bear_id),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::None,
        },
    );
    assert!(
        rejected.is_empty(),
        "setup: Return order rejected with {rejected:?}"
    );
    game.wait(3);
    assert!(
        game.unit(0, bear_id)
            .channel
            .is_some_and(|channel| channel.ability == AbilityId::SPIRIT_BEAR_RETURN),
        "setup: the bear began channeling Return"
    );

    game.order(
        1,
        Order::Use {
            slot: atos,
            target: Target::Unit(enemy_bear),
        },
    );
    for _ in 0..24 {
        if game.unit(0, bear_id).statuses.bits & StatusFlags::ROOTED != 0 {
            break;
        }
        game.wait(1);
    }
    assert_ne!(
        game.unit(0, bear_id).statuses.bits & StatusFlags::ROOTED,
        0,
        "setup: Atos rooted the living bear"
    );
    assert!(
        game.unit(0, bear_id).channel.is_none(),
        "root ends Return on impact"
    );
    game.wait(95);
    let actual = game.unit(0, bear_id).pos;
    assert_eq!(
        actual, start,
        "expected the rooted bear to stay at its Return origin {start:?}, got {actual:?}"
    );
}

#[test]
fn falcon_rush_echo_scales_with_bonus_attack_damage() {
    let mut game = Match::duel(HeroId::KEZ, HeroId::SKYWRATH_MAGE);
    game.place(1, east(120));
    game.learn(0, AbilityId::ECHO_SLASH);
    for _ in 0..4 {
        game.give(0, "item_demon_edge");
    }
    game.cast(0, AbilityId::SWITCH_DISCIPLINE, Target::None);
    game.cast(0, AbilityId::FALCON_RUSH, Target::None);
    let target = game.target(0, 1);
    let Target::Unit(skywrath) = target else {
        unreachable!()
    };
    let kez = game.hero(0).id;
    game.order(0, Order::Attack { target });
    game.wait(35);
    let (tick, echo) = game.events[0]
        .iter()
        .find_map(|(tick, event)| match event {
            EventKind::Damaged {
                source: Some(source),
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::FALCON_RUSH)),
                ..
            } if *source == kez && *target == skywrath => Some((*tick, *amount)),
            _ => None,
        })
        .expect("setup: Falcon Rush echoed an attack on Skywrath Mage");
    let attack = game.events[0]
        .iter()
        .rev()
        .find_map(|(at, event)| match event {
            EventKind::Damaged {
                source: Some(source),
                target,
                amount,
                inflictor: None,
                ..
            } if *at <= tick && *source == kez && *target == skywrath => Some(*amount),
            _ => None,
        })
        .expect("setup: Kez's attack that the echo repeats hit Skywrath Mage");
    // At level one, Kez rolls 22–28 weapon damage and adds 27 agility and
    // 4 × 40 from Demon Edge. Skywrath Mage has −2 base armor and 13
    // agility, or 1/6 armor total. A ranged target avoids melee damage block.
    // Positive armor lets through 1 / (1 + 0.06 × 1/6) = 100 / 101.
    // Compare with the possible weapon rolls so a rounded attack report never
    // becomes the echo's input.
    let min_raw = 22 + 27 + 4 * 40;
    let max_raw = 28 + 27 + 4 * 40;
    assert_eq!(game.hero(0).attack_damage_min, min_raw);
    assert_eq!(game.hero(0).attack_damage_max, max_raw);
    let armor = bota_proto::Fixed::from_ratio(1, 6);
    assert!((game.hero(1).armor - armor).abs() <= bota_proto::Fixed::from_ratio(1, 1000));
    let landed_report = |raw_tenths: i32| (raw_tenths * 100 + 1009) / 1010;
    let possible_echoes: Vec<_> = (min_raw..=max_raw)
        .filter(|&rolled| landed_report(rolled * 10) == attack)
        // Rank-one Falcon Rush is 30% of the original roll, before armor.
        .map(|rolled| landed_report(rolled * 3))
        .collect();
    let Some(&expected) = possible_echoes.first() else {
        panic!("no KV weapon roll explains the {attack}-point attack report");
    };
    assert!(possible_echoes.iter().all(|&each| each == expected));
    assert_eq!(echo, expected, "Falcon Rush's rounded-up physical echo");
}

#[test]
fn spit_out_burn_scales_with_mortimer_kisses_rank() {
    let burn_damage = |rank| {
        let mut game = Match::new(&[
            (Team::Radiant, HeroId::SNAPFIRE),
            (Team::Radiant, HeroId::AXE),
            (Team::Dire, HeroId::SVEN),
        ]);
        game.place(1, east(80));
        game.place(2, east(560));
        game.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        for _ in 0..rank {
            game.learn(0, AbilityId::MORTIMER_KISSES);
        }
        let ally = game.target(0, 1);
        let Target::Unit(sven) = game.target(0, 2) else {
            unreachable!()
        };
        let speed_before = game.hero(2).move_speed;
        game.cast(0, AbilityId::GOBBLE_UP, ally);
        game.cast(0, AbilityId::SPIT_CREEP, Target::Pos(game.hero(2).pos));
        game.wait(70);
        // Spit Out's own KV applies a 25% slow at every Kisses rank.
        assert_eq!(
            game.hero(2).move_speed,
            speed_before * bota_proto::Fixed::from_ratio(3, 4),
        );
        // The pool may be credited to Spit Out or to the Mortimer Kisses payload it reuses.
        game.events[0]
            .iter()
            .filter_map(|(_, event)| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor:
                        Some(Inflictor::Ability(AbilityId::SPIT_CREEP | AbilityId::MORTIMER_KISSES)),
                    ..
                } if *target == sven => Some(*amount),
                _ => None,
            })
            .nth(1)
    };
    // KV Mortimer Kisses burn_damage 60/80/100 per second at burn_interval 0.5 s: 30 and 50
    // per pulse at ranks one and three, after Sven's magic resistance. A damage event reports
    // the exact damage rounded up, as the 7.42a server does (it reported 22 and 37 here).
    let resist = Match::new(&[
        (Team::Radiant, HeroId::SNAPFIRE),
        (Team::Dire, HeroId::SVEN),
    ])
    .hero(1)
    .magic_resist
    .to_f32();
    let expected = |raw: f32| (raw * (1.0 - resist)).ceil() as i32;
    assert_eq!(
        (burn_damage(1), burn_damage(3)),
        (Some(expected(30.0)), Some(expected(50.0))),
        "expected Spit Out's first burn pulse to follow the Mortimer Kisses rank"
    );
}
