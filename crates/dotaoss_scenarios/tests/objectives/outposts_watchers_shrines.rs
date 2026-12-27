//! End-to-end tests for Dota 7.42a map objectives: Outposts, Watchers, and Shrines of Wisdom.

use dotaoss_scenarios::Build as _;
use std::cell::RefCell;

use dotaoss_core::{
    DOTA_ID, DOTA_OUTPOSTS, DOTA_SHRINES, SIMULATED_OBJECTIVES, ability_def, map_of, rules,
    rules_for,
};
use dotaoss_proto::{
    AbilityId, Cheat, ControlKind, EffectId, EntityId, EventKind, HeroId, ItemId, ItemSlot,
    LotusTier, ObjectiveKind, ObjectiveSet, Order, RulePreset, RuneSet, StatusFlags, Target, Team,
    UnitKind, UnitView, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, SeatSpec, TestServer,
};

use dotaoss_scenarios::helpers::pt;

fn unit_view_at(s: &TestServer, viewer: SeatHandle, kind: UnitKind, at: Vec2) -> Option<UnitView> {
    s.view_of(viewer)
        .units
        .iter()
        .find(|u| u.kind == kind && u.pos == at)
        .cloned()
}

fn unit_at(s: &TestServer, viewer: SeatHandle, kind: UnitKind, at: Vec2) -> EntityId {
    unit_view_at(s, viewer, kind, at)
        .unwrap_or_else(|| {
            panic!(
                "expected {kind:?} at {at:?} in seat {} view",
                viewer.index()
            )
        })
        .id
}

fn full_unit_at(s: &TestServer, kind: UnitKind, at: Vec2) -> UnitView {
    s.full_view()
        .units
        .iter()
        .find(|u| u.kind == kind && u.pos == at)
        .unwrap_or_else(|| panic!("expected {kind:?} at {at:?} in spectator view"))
        .clone()
}

fn outpost_team(s: &TestServer, at: Vec2) -> Team {
    full_unit_at(s, UnitKind::Outpost, at).team
}

fn watcher_lit(s: &TestServer, at: Vec2) -> Option<Team> {
    full_unit_at(s, UnitKind::Watcher, at).lit_for
}

fn click_order(target: EntityId) -> Order {
    Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(target),
    }
}

fn captured_event(
    s: &TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
) -> Option<(EntityId, Team, Option<EntityId>)> {
    s.events_for(viewer)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Captured { unit, team, by } => Some((unit, team, by)),
            _ => None,
        })
}

fn wait_captured(s: &mut TestServer, viewer: SeatHandle, mark: Checkpoint, limit: f64, msg: &str) {
    s.wait_until(limit.s(), msg, |s| {
        captured_event(s, viewer, mark).is_some()
    });
}

fn wait_outpost_team(s: &mut TestServer, at: Vec2, want: Team, msg: &str) {
    s.wait_until(8.s(), msg, |s| outpost_team(s, at) == want);
}

fn shrine_event(
    s: &TestServer,
    viewer: SeatHandle,
    mark: Checkpoint,
) -> Option<(Team, i32, Option<EntityId>)> {
    s.events_for(viewer)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::ShrineActivated { team, xp, by, .. } => Some((team, xp, by)),
            _ => None,
        })
}

fn wait_shrine(s: &mut TestServer, viewer: SeatHandle, mark: Checkpoint, limit: f64, msg: &str) {
    s.wait_until(limit.s(), msg, |s| shrine_event(s, viewer, mark).is_some());
}

fn fog_replay_duel(seats: [SeatSpec; 2]) -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats(seats)
        .build()
}

fn fell_radiant_mid_t2(s: &mut TestServer, actor: SeatHandle) {
    let (_, _, t2_pos) = *map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(lane, tier, _)| *lane == rules::LANE_MID && *tier == 2)
        .unwrap();
    let prev = s.view(actor).pos;
    s.hero(actor).at(t2_pos + pt(0, -250));
    let t2_id = unit_at(s, actor, UnitKind::Tower, t2_pos);
    s.hero(actor).destroy(t2_id);
    s.wait_until(1.s(), "Radiant mid T2 destroyed", |s| {
        s.full_view()
            .units
            .iter()
            .all(|u| !(u.kind == UnitKind::Tower && u.pos == t2_pos && u.hp > 0))
    });
    s.hero(actor).at(prev);
}

fn setup_dire_at_radiant_outpost<const N: usize>(
    sides: [Team; N],
    opened: bool,
) -> (TestServer, [SeatHandle; N], Vec2) {
    let specs = sides.map(|team| match team {
        Team::Radiant => Seat::rad(HeroId::SHADOW_FIEND),
        Team::Dire => Seat::dire(HeroId::SHADOW_FIEND),
        other => panic!("unexpected team {other:?}"),
    });
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .rule(|r| r.runes = RuneSet::NONE)
        .seats(specs)
        .build();
    s.start_game();

    let outpost = map_of(DOTA_ID).outposts[0];
    assert_eq!(outpost.home, Team::Radiant);
    if opened {
        let dire = seats
            .into_iter()
            .find(|seat| seat.team() == Team::Dire)
            .unwrap();
        fell_radiant_mid_t2(&mut s, dire);
    }
    for (idx, seat) in seats.into_iter().enumerate() {
        if seat.team() == Team::Dire {
            s.hero(seat)
                .at(outpost.at + pt(100 + 40 * idx as i32, 100))
                .face_toward(outpost.at);
        }
    }
    s.clear_events();
    (s, seats, outpost.at)
}

fn light_watcher(s: &mut TestServer, seat: SeatHandle, watcher_pos: Vec2) -> bool {
    let wid = unit_at(s, seat, UnitKind::Watcher, watcher_pos);
    s.hero(seat).try_order(click_order(wid)).allow_rejected();
    let began = s.wait_until_opt(1.s(), |s| s.view(seat).has_status(StatusFlags::CHANNELLING));
    if began {
        s.wait_for_status_end(seat, StatusFlags::CHANNELLING, 2.s());
    }
    began
}

// ============================================================================
// Outposts
// ============================================================================

#[test]
fn an_outpost_is_captured_by_a_six_second_channel_once_a_tier_two_tower_has_fallen() {
    let (mut s, [_, dire], pos) = setup_dire_at_radiant_outpost([Team::Radiant, Team::Dire], false);
    assert_eq!(outpost_team(&s, pos), Team::Radiant);
    let oid = unit_at(&s, dire, UnitKind::Outpost, pos);
    s.hero(dire).try_order(click_order(oid)).allow_rejected();
    s.advance(7.s());
    assert_eq!(outpost_team(&s, pos), Team::Radiant);

    let (mut s, [rad, dire], pos) =
        setup_dire_at_radiant_outpost([Team::Radiant, Team::Dire], true);
    let oid = unit_at(&s, dire, UnitKind::Outpost, pos);
    s.hero(dire).order(click_order(oid));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, 1.s());
    assert!(
        s.view(dire)
            .abilities
            .iter()
            .all(|a| a.id != AbilityId::CAPTURE)
    );
    s.hero(dire).stop();
    s.wait_for_status_end(dire, StatusFlags::CHANNELLING, 0.5.s());

    let mark = s.checkpoint();
    s.hero(dire).order(click_order(oid));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, 1.s());
    let started = s.game_time();
    wait_captured(&mut s, dire, mark, 8.0, "Dire captures Radiant Outpost");
    assert!((5.9.s()..=6.15.s()).contains(&(s.game_time() - started)));
    assert_eq!(outpost_team(&s, pos), Team::Dire);
    s.expect_no_status(dire, StatusFlags::CHANNELLING);

    assert_eq!(
        captured_event(&s, dire, mark),
        Some((oid, Team::Dire, s.entity_of(dire, dire)))
    );
    let (_, rad_team, rad_by) = captured_event(&s, rad, mark).expect("Radiant told Outpost lost");
    assert_eq!((rad_team, rad_by), (Team::Dire, None));
}

#[test]
fn two_capturers_share_the_six_seconds() {
    let (mut s, [_, d1, d2], pos) =
        setup_dire_at_radiant_outpost([Team::Radiant, Team::Dire, Team::Dire], true);
    let (o1, o2) = (
        unit_at(&s, d1, UnitKind::Outpost, pos),
        unit_at(&s, d2, UnitKind::Outpost, pos),
    );
    let mark = s.checkpoint();
    s.hero(d1).order(click_order(o1));
    s.hero(d2).order(click_order(o2));
    s.wait_until(1.s(), "both Dire heroes channel", |s| {
        s.view(d1).has_status(StatusFlags::CHANNELLING)
            && s.view(d2).has_status(StatusFlags::CHANNELLING)
    });
    let started = s.game_time();
    wait_captured(&mut s, d1, mark, 5.0, "two capturers finish in ~3s");
    assert!((2.85.s()..=3.15.s()).contains(&(s.game_time() - started)));
}

#[test]
fn a_stun_or_a_move_breaks_the_capture_and_its_progress_is_lost() {
    let (mut s, [_, dire], pos) = setup_dire_at_radiant_outpost([Team::Radiant, Team::Dire], true);
    let oid = unit_at(&s, dire, UnitKind::Outpost, pos);

    s.hero(dire).order(click_order(oid));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, 1.s());
    s.advance(3.s());
    s.hero(dire).stun(dire, 0.4.s());
    s.wait_for_status_end(dire, StatusFlags::CHANNELLING, 0.5.s());
    s.wait_for_status_end(dire, StatusFlags::STUNNED, 1.s());

    s.hero(dire).order(click_order(oid));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, 1.s());
    s.advance(3.s());
    let away = s.view(dire).pos + pt(0, 200);
    s.hero(dire).move_to(away);
    s.wait_for_status_end(dire, StatusFlags::CHANNELLING, 0.5.s());
    assert_eq!(outpost_team(&s, pos), Team::Radiant);

    s.hero(dire).at(pos + pt(140, 100));
    let mark = s.checkpoint();
    s.hero(dire).order(click_order(oid));
    s.wait_for_status(dire, StatusFlags::CHANNELLING, 1.s());
    let started = s.game_time();
    wait_captured(&mut s, dire, mark, 8.0, "full recapture completes");
    assert!((5.9.s()..=6.15.s()).contains(&(s.game_time() - started)));
}

#[test]
fn the_home_side_retakes_its_outpost_with_no_tower_down() {
    let (mut s, [rad, dire], pos) =
        setup_dire_at_radiant_outpost([Team::Radiant, Team::Dire], true);
    let d_op = unit_at(&s, dire, UnitKind::Outpost, pos);
    s.hero(dire).order(click_order(d_op));
    wait_outpost_team(&mut s, pos, Team::Dire, "Dire captures Outpost");

    s.hero(rad).at(pos + pt(-150, -150));
    let r_op = unit_at(&s, rad, UnitKind::Outpost, pos);
    s.hero(rad).order(click_order(r_op));
    wait_outpost_team(&mut s, pos, Team::Radiant, "Radiant retakes Outpost");

    s.hero(rad).try_order(click_order(r_op)).allow_rejected();
    s.advance(0.2.s());
    s.expect_no_status(rad, StatusFlags::CHANNELLING);
}

#[test]
fn a_scroll_carries_to_an_outpost_its_side_holds() {
    let (mut s, [_, dire], pos) = setup_dire_at_radiant_outpost([Team::Radiant, Team::Dire], true);
    let dire_home = map_of(DOTA_ID).fountains[1];
    let tp_max = dotaoss_core::ITEMS[ItemId::TOWN_PORTAL_SCROLL.0 as usize]
        .scroll()
        .unwrap()
        .max_distance;
    let tp_to_outpost = |s: &mut TestServer| {
        s.hero(dire).order(Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(pos),
        });
        s.wait_for_status(dire, StatusFlags::CHANNELLING, 1.s());
        s.wait_for_status_end(dire, StatusFlags::CHANNELLING, 8.s());
    };

    s.hero(dire).at(dire_home + pt(-600, -600)).refresh();
    tp_to_outpost(&mut s);
    assert!(!s.view(dire).pos.within(pos, rules::units(tp_max)));

    s.hero(dire).at(pos + pt(150, 150));
    let oid = unit_at(&s, dire, UnitKind::Outpost, pos);
    s.hero(dire).order(click_order(oid));
    wait_outpost_team(&mut s, pos, Team::Dire, "Dire captures Outpost");

    s.hero(dire)
        .at(dire_home + pt(-600, -600))
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh();
    tp_to_outpost(&mut s);
    assert!(s.view(dire).pos.within(pos, rules::units(tp_max)));
}

#[test]
fn an_outpost_can_be_captured_while_silenced() {
    let (mut s, [_, dire], pos) = setup_dire_at_radiant_outpost([Team::Radiant, Team::Dire], true);
    let oid = unit_at(&s, dire, UnitKind::Outpost, pos);
    s.hero(dire).control(dire, ControlKind::Silence, 12.s());
    s.expect_status(dire, StatusFlags::SILENCED);
    s.hero(dire).order(click_order(oid));
    wait_outpost_team(&mut s, pos, Team::Dire, "silenced Dire captures Outpost");
    s.expect_status(dire, StatusFlags::SILENCED);
}

// ============================================================================
// Watchers
// ============================================================================

fn setup_watcher_scene() -> (TestServer, SeatHandle, SeatHandle, Vec2) {
    let pos = map_of(DOTA_ID).watchers[4];
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .rule(|r| r.runes = RuneSet::NONE)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND).at(pos + pt(100, 0)),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.start_game();
    (s, rad, dire, pos)
}

#[test]
fn a_watcher_channel_takes_one_second_even_with_an_opponent_beside_it() {
    let (mut s, rad, dire, pos) = setup_watcher_scene();
    s.hero(dire).at(pos + pt(-100, 0));

    for (seat, before, after) in [
        (rad, None, Some(Team::Radiant)),
        (dire, Some(Team::Radiant), None),
    ] {
        let wid = unit_at(&s, seat, UnitKind::Watcher, pos);
        s.hero(seat).order(click_order(wid));
        s.wait_for_status(seat, StatusFlags::CHANNELLING, 1.s());
        let started = s.game_time();
        assert_eq!(watcher_lit(&s, pos), before);

        s.advance(0.85.s());
        s.expect_status(seat, StatusFlags::CHANNELLING);
        assert_eq!(watcher_lit(&s, pos), before);

        s.wait_for_status_end(seat, StatusFlags::CHANNELLING, 0.5.s());
        assert!((0.9.s()..=1.15.s()).contains(&(s.game_time() - started)));
        assert_eq!(watcher_lit(&s, pos), after);
    }
}

#[test]
fn a_lit_watcher_sees_for_its_side_by_day_and_night_for_seven_minutes() {
    let (mut s, rad, dire, pos) = setup_watcher_scene();
    assert!(light_watcher(&mut s, rad, pos));
    assert_eq!(watcher_lit(&s, pos), Some(Team::Radiant));

    let has_grant = |u: &UnitView| u.effects.iter().any(|e| e.id == EffectId::VISION_GRANT);
    assert!(has_grant(
        &unit_view_at(&s, rad, UnitKind::Watcher, pos).unwrap()
    ));
    assert!(unit_view_at(&s, dire, UnitKind::Watcher, pos).is_none_or(|w| !has_grant(&w)));
    assert!(has_grant(&full_unit_at(&s, UnitKind::Watcher, pos)));

    s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
    let ring = |r: i32| [(1, 0), (0, 1), (-1, 0), (0, -1)].map(|(dx, dy)| pos + pt(dx * r, dy * r));
    let count_visible = |s: &mut TestServer, reach: i32, outside: Option<i32>| -> usize {
        ring(reach)
            .into_iter()
            .filter(|&spot| {
                s.hero(dire)
                    .try_cheat(Cheat::Teleport { at: spot })
                    .is_accepted()
                    && {
                        s.advance(0.1.s());
                        outside.is_none_or(|m| !s.view(dire).pos.within(pos, rules::units(m)))
                            && s.entity_of(rad, dire).is_some()
                    }
            })
            .count()
    };

    assert!(count_visible(&mut s, 750, None) > 0);
    assert_eq!(count_visible(&mut s, 850, Some(810)), 0);
    assert!(count_visible(&mut s, 550, None) > 0);

    s.time_of_day(true);
    s.advance(0.1.s());
    assert_eq!(count_visible(&mut s, 550, Some(460)), 0);
    assert!(count_visible(&mut s, 400, None) > 0);

    let lit_spot = ring(400)
        .into_iter()
        .find(|&spot| {
            s.hero(dire)
                .try_cheat(Cheat::Teleport { at: spot })
                .is_accepted()
                && {
                    s.advance(0.1.s());
                    s.entity_of(rad, dire).is_some()
                }
        })
        .unwrap();
    s.hero(dire).at(lit_spot);
    assert!(s.entity_of(rad, dire).is_some());

    s.advance(420.s());
    assert_eq!(watcher_lit(&s, pos), None);
    assert!(s.entity_of(rad, dire).is_none());
}

#[test]
fn a_move_beside_the_shrine_watcher_routes_to_its_far_side_on_both_maps() {
    let w = map_of(DOTA_ID).watchers[9];
    for preset in [RulePreset::Default, RulePreset::SoloMid] {
        let (mut s, [rad]) = TestServer::builder()
            .preset(preset)
            .no_creeps()
            .rule(|r| r.objectives = SIMULATED_OBJECTIVES)
            .seats([Seat::rad(HeroId::SHADOW_FIEND).at(w + pt(-300, 0))])
            .build();
        s.start_game();
        s.hero(rad).move_to(w + pt(50, 0));
        s.wait_until(8.s(), "hero routes around Watcher", |s| {
            s.view(rad).pos.within(w + pt(50, 0), rules::units(24))
        });
    }
}

#[test]
fn a_hero_walks_onto_a_shrine_of_wisdom_and_stands_in_its_middle() {
    for preset in [RulePreset::Default, RulePreset::SoloMid] {
        for &shrine in map_of(DOTA_ID).shrines {
            let (mut s, [rad]) = TestServer::builder()
                .preset(preset)
                .no_creeps()
                .rule(|r| r.objectives = SIMULATED_OBJECTIVES)
                .seats([Seat::rad(HeroId::SHADOW_FIEND).at(shrine + pt(-300, 0))])
                .build();
            s.start_game();
            s.hero(rad).move_to(shrine);
            s.wait_until(8.s(), "hero walks onto Shrine", |s| {
                s.view(rad).pos.within(shrine, rules::units(24))
            });
        }
    }
}

#[test]
fn the_other_side_puts_a_lit_watcher_out_for_two_minutes() {
    let (mut s, rad, dire, pos) = setup_watcher_scene();
    assert!(light_watcher(&mut s, rad, pos));
    s.hero(dire).at(pos + pt(-100, 0));
    assert!(light_watcher(&mut s, dire, pos));
    assert_eq!(watcher_lit(&s, pos), None);
    assert!(!light_watcher(&mut s, rad, pos));
    assert_eq!(watcher_lit(&s, pos), None);

    s.advance(120.s());
    assert!(light_watcher(&mut s, dire, pos));
    assert_eq!(watcher_lit(&s, pos), Some(Team::Dire));
}

#[test]
fn a_watchers_vision_grant_is_told_only_to_its_recipient_and_full_view() {
    let (mut s, rad, dire, pos) = setup_watcher_scene();
    assert!(light_watcher(&mut s, rad, pos));
    let grant = Some((Team::Radiant, rules::units(800)));
    assert_eq!(
        unit_view_at(&s, rad, UnitKind::Watcher, pos)
            .unwrap()
            .vision_grant,
        grant
    );
    assert_eq!(full_unit_at(&s, UnitKind::Watcher, pos).vision_grant, grant);

    s.hero(dire).at(pos + pt(-100, 0));
    assert_eq!(
        unit_view_at(&s, dire, UnitKind::Watcher, pos)
            .unwrap()
            .vision_grant,
        None
    );
}

#[test]
fn watcher_capture_is_hidden_until_the_observer_has_vision() {
    let (mut s, rad, dire, pos) = setup_watcher_scene();
    assert_eq!(watcher_lit(&s, pos), None);
    assert!(light_watcher(&mut s, rad, pos));
    assert_eq!(
        unit_view_at(&s, dire, UnitKind::Watcher, pos).and_then(|w| w.lit_for),
        None
    );

    s.hero(dire).at(pos + pt(-100, 0));
    let check_all = |s: &TestServer, want| {
        assert_eq!(watcher_lit(s, pos), want);
        assert_eq!(
            unit_view_at(s, rad, UnitKind::Watcher, pos)
                .unwrap()
                .lit_for,
            want
        );
        assert_eq!(
            unit_view_at(s, dire, UnitKind::Watcher, pos)
                .unwrap()
                .lit_for,
            want
        );
    };
    check_all(&s, Some(Team::Radiant));
    assert!(light_watcher(&mut s, dire, pos));
    check_all(&s, None);
}

#[test]
fn disabling_a_watcher_removes_the_vision_grant_from_every_view() {
    let (mut s, rad, dire, pos) = setup_watcher_scene();
    assert!(light_watcher(&mut s, rad, pos));
    s.hero(dire).at(pos + pt(-100, 0));
    assert!(light_watcher(&mut s, dire, pos));
    assert_eq!(full_unit_at(&s, UnitKind::Watcher, pos).vision_grant, None);
    assert_eq!(
        unit_view_at(&s, rad, UnitKind::Watcher, pos)
            .unwrap()
            .vision_grant,
        None
    );
    assert_eq!(
        unit_view_at(&s, dire, UnitKind::Watcher, pos)
            .unwrap()
            .vision_grant,
        None
    );
}

#[test]
fn a_silenced_hero_can_light_a_watcher() {
    let (mut s, rad, _, pos) = setup_watcher_scene();
    s.hero(rad).control(rad, ControlKind::Silence, 3.s());
    s.expect_status(rad, StatusFlags::SILENCED);
    assert!(light_watcher(&mut s, rad, pos));
    assert_eq!(watcher_lit(&s, pos), Some(Team::Radiant));
}

// ============================================================================
// Shrines of Wisdom
// ============================================================================

fn setup_shrine_scene<const N: usize>(
    activation_secs: u32,
    arm: bool,
    specs: [SeatSpec; N],
    seed: u64,
) -> (TestServer, [SeatHandle; N], Vec2) {
    let shrine_pos = map_of(DOTA_ID).shrines[0];
    let start_secs = if arm {
        activation_secs.saturating_sub(1)
    } else {
        activation_secs
    };
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .seed(seed)
        .rule(|r| r.runes = RuneSet::NONE)
        .at_game_time(start_secs)
        .seats(specs)
        .build();
    if arm {
        s.wait_for_game_clock(activation_secs as i32, 2.s());
        s.advance(0.1.s());
    }
    (s, seats, shrine_pos)
}

fn shrine_duel(secs_at: u32, arm: bool) -> (TestServer, [SeatHandle; 2], Vec2) {
    setup_shrine_scene(
        secs_at,
        arm,
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    )
}

#[test]
fn shrine_gathering_is_hidden_until_the_observer_has_vision() {
    let (mut s, [rad, dire], pos) = shrine_duel(7 * 60, true);
    assert_eq!(full_unit_at(&s, UnitKind::Shrine, pos).gathering, None);

    s.hero(rad).at(pos + pt(200, 0));
    s.advance(1.s());
    let told = full_unit_at(&s, UnitKind::Shrine, pos)
        .gathering
        .expect("countdown");
    assert_eq!(told.side, Team::Radiant);
    assert!(!told.progress.is_zero() && told.progress < told.ticks);
    assert_eq!(
        unit_view_at(&s, dire, UnitKind::Shrine, pos).and_then(|u| u.gathering),
        None
    );

    s.hero(dire).at(pos + pt(400, 0));
    let rad_g = unit_view_at(&s, rad, UnitKind::Shrine, pos)
        .unwrap()
        .gathering
        .unwrap();
    let dire_g = unit_view_at(&s, dire, UnitKind::Shrine, pos)
        .unwrap()
        .gathering
        .unwrap();
    assert_eq!(rad_g, dire_g);
}

#[test]
fn a_shrine_gathered_in_three_seconds_gives_two_hundred_then_four_hundred() {
    let (mut s, [rad, dire], pos) = shrine_duel(7 * 60 - 4, false);
    s.hero(rad).at(pos + pt(200, 0));
    s.advance(3.5.s());
    assert_eq!(full_unit_at(&s, UnitKind::Shrine, pos).gathering, None);

    let (mark, xp_gap0) = (s.checkpoint(), s.player(rad).xp() - s.player(dire).xp());
    s.wait_until(2.s(), "Shrine starts at 7:00", |s| {
        full_unit_at(s, UnitKind::Shrine, pos).gathering.is_some()
    });
    let started = s.game_time();
    wait_shrine(&mut s, rad, mark, 4.5, "Shrine activates after 3s");
    assert!((2.85.s()..=3.15.s()).contains(&(s.game_time() - started)));
    assert_eq!(
        shrine_event(&s, rad, mark),
        Some((Team::Radiant, 200, s.entity_of(rad, rad)))
    );
    assert_eq!((s.player(rad).xp() - s.player(dire).xp()) - xp_gap0, 200);
    assert!(shrine_event(&s, dire, mark).is_none());

    let (mut s, [rad, dire], pos) = shrine_duel(14 * 60, true);
    s.hero(rad).at(pos + pt(200, 0));
    s.hero(dire).at(pos + pt(400, 0));
    let mark = s.checkpoint();
    wait_shrine(&mut s, rad, mark, 5.0, "14:00 Shrine activates");
    assert_eq!(
        shrine_event(&s, dire, mark),
        Some((Team::Radiant, 400, None))
    );
}

#[test]
fn a_shrine_rewards_a_gatherer_and_the_least_experienced_ally() {
    let (mut s, [r0, r1, d0], pos) = setup_shrine_scene(
        7 * 60,
        true,
        [
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    s.hero(r0).experience(100);
    let before = [s.player(r0).xp(), s.player(r1).xp(), s.player(d0).xp()];
    let mark = s.checkpoint();
    s.hero(r0).at(pos + pt(200, 0));
    wait_shrine(&mut s, r0, mark, 5.0, "Shrine activates");
    let passive = s.player(d0).xp() - before[2];
    assert_eq!(
        [
            s.player(r0).xp() - before[0] - passive,
            s.player(r1).xp() - before[1] - passive
        ],
        [200, 200]
    );
}

#[test]
fn an_enemy_in_the_shrine_runs_its_countdown_back() {
    let (mut s, [rad, dire], pos) = shrine_duel(7 * 60, true);
    s.hero(rad).at(pos + pt(200, 0));
    s.advance(1.5.s());
    let half = full_unit_at(&s, UnitKind::Shrine, pos).gathering.unwrap();
    assert_eq!(half.side, Team::Radiant);

    s.hero(dire).at(pos + pt(0, 200));
    s.advance(0.35.s());
    let contested = full_unit_at(&s, UnitKind::Shrine, pos).gathering.unwrap();
    assert!(contested.progress.count() < half.progress.count() - 10);

    let (mark, start) = (s.checkpoint(), s.game_time());
    s.hero(rad).at(map_of(DOTA_ID).fountains[0]);
    s.wait_until(4.s(), "Dire finishes Shrine gathering", |s| {
        matches!(shrine_event(s, dire, mark), Some((Team::Dire, ..)))
    });
    assert!(s.game_time() - start < 2.7.s());
    assert_eq!(s.player(dire).xp() - s.player(rad).xp(), 200);
}

#[test]
fn a_banished_hero_alone_in_the_shrine_gathers_nothing_until_it_returns() {
    let (mut s, [od, _], pos) = setup_shrine_scene(
        7 * 60,
        true,
        [
            Seat::rad(HeroId::OBSIDIAN_DESTROYER)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    s.hero(od).at(pos + pt(85, 0));
    let mark = s.checkpoint();
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
        .until_cast_within(1.s());
    s.advance(3.5.s());
    assert_eq!(full_unit_at(&s, UnitKind::Shrine, pos).gathering, None);
    assert!(shrine_event(&s, od, mark).is_none());

    s.wait_until(5.s(), "OD gathers Shrine after banish", |s| {
        matches!(shrine_event(s, od, mark), Some((Team::Radiant, 200, _)))
    });
}

#[test]
fn a_cycloned_hero_alone_in_the_shrine_still_gathers_it() {
    let (mut s, [rad, _], pos) = setup_shrine_scene(
        7 * 60,
        true,
        [
            Seat::rad(HeroId::SHADOW_FIEND).item("item_cyclone"),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    s.hero(rad).at(pos + pt(85, 0));
    s.advance(1.s());
    let mark = s.checkpoint();
    s.hero(rad)
        .use_item_on("item_cyclone", rad)
        .until_cast_within(1.s());
    s.expect_status(rad, StatusFlags::INVULNERABLE);

    let activated_cycloned = RefCell::new(false);
    s.wait_until(3.s(), "cycloned hero gathers Shrine", |s| {
        let done = matches!(shrine_event(s, rad, mark), Some((Team::Radiant, 200, _)));
        if done {
            *activated_cycloned.borrow_mut() = s.view(rad).has_status(StatusFlags::INVULNERABLE);
        }
        done
    });
    assert!(*activated_cycloned.borrow());
}

#[test]
fn a_banished_enemy_in_the_shrine_does_not_run_its_countdown_back() {
    let (mut s, [od, dire], pos) = setup_shrine_scene(
        7 * 60,
        true,
        [
            Seat::rad(HeroId::OBSIDIAN_DESTROYER)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
            Seat::dire(HeroId::SHADOW_FIEND),
        ],
        1,
    );
    s.hero(od).at(pos + pt(85, 0));
    s.hero(dire).at(pos + pt(0, 85));
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, dire)
        .until_cast_within(1.s());
    let (mark, started) = (s.checkpoint(), s.game_time());
    s.wait_until(
        4.5.s(),
        "OD gathers uncontested while enemy banished",
        |s| matches!(shrine_event(s, od, mark), Some((Team::Radiant, 200, _))),
    );
    assert!((2.8.s()..=3.25.s()).contains(&(s.game_time() - started)));
}

#[test]
fn a_banished_ally_in_the_shrine_is_never_drawn_as_its_gatherer() {
    for seed in 0..8u64 {
        let (mut s, [od, ally], pos) = setup_shrine_scene(
            7 * 60,
            true,
            [
                Seat::rad(HeroId::OBSIDIAN_DESTROYER)
                    .level(7)
                    .max_abilities(),
                Seat::rad(HeroId::SHADOW_FIEND),
            ],
            seed,
        );
        s.hero(od).at(pos + pt(85, 0));
        s.hero(ally).at(pos + pt(0, 85));
        s.hero(od)
            .cast_on(AbilityId::ASTRAL_IMPRISONMENT, ally)
            .until_cast_within(1.s());
        let mark = s.checkpoint();
        wait_shrine(&mut s, od, mark, 4.5, "Shrine activates with ally banished");
        assert_eq!(
            shrine_event(&s, od, mark).and_then(|(_, _, by)| by),
            s.entity_of(od, od),
            "seed {seed}"
        );
    }
}

// ============================================================================
// Map rules & Glyph interaction
// ============================================================================

#[test]
fn the_mid_only_map_stands_no_objective_and_its_heroes_hold_no_hidden_slot() {
    for (preset, objectives) in [
        (
            RulePreset::SoloMid,
            dotaoss_core::solo_mid_rules(map_of(DOTA_ID)).objectives,
        ),
        (RulePreset::Default, ObjectiveSet::NONE),
    ] {
        let (s, [rad, _]) = TestServer::builder()
            .preset(preset)
            .with_spectator()
            .rule(move |r| r.objectives = objectives)
            .seats([
                Seat::rad(HeroId::SHADOW_FIEND),
                Seat::dire(HeroId::SHADOW_FIEND),
            ])
            .build();
        assert!(s.full_view().units.iter().all(|u| !matches!(
            u.kind,
            UnitKind::Outpost | UnitKind::Watcher | UnitKind::Shrine
        )));
        assert_eq!(s.view(rad).abilities.len(), 6);
    }

    let (s, [rad, _]) = TestServer::builder()
        .with_spectator()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    let count = |k| s.full_view().units.iter().filter(|u| u.kind == k).count();
    assert_eq!(
        [
            count(UnitKind::Outpost),
            count(UnitKind::Watcher),
            count(UnitKind::Shrine)
        ],
        [2, 10, 2]
    );
    assert!(
        dotaoss_core::default_rules(map_of(DOTA_ID))
            .objectives
            .has(ObjectiveKind::Outposts)
    );
    let holders: Vec<Team> = map_of(DOTA_ID)
        .outposts
        .iter()
        .map(|o| outpost_team(&s, o.at))
        .collect();
    assert_eq!(holders, [Team::Radiant, Team::Dire]);
    assert_eq!(s.view(rad).abilities.len(), 6);
}

#[test]
fn a_glyph_fortifies_the_buildings_and_leaves_a_held_outpost_bare() {
    let (mut s, [rad, _]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::ZERO)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();
    s.wait_until(190.s(), "Radiant receives first Glyph charge", |s| {
        s.view_of(rad)
            .glyphs
            .iter()
            .any(|g| g.team == Team::Radiant && g.charges.is_some_and(|c| c >= 1))
    });

    s.hero(rad).glyph();
    let map = map_of(DOTA_ID);
    let fort = |k, at| {
        full_unit_at(&s, k, at)
            .effects
            .iter()
            .any(|e| e.id == EffectId::FORTIFIED)
    };
    assert!(fort(UnitKind::Tower, map.radiant_towers[0].2));
    assert!(fort(UnitKind::Filler, map.fillers[0][0]));
    assert!(fort(UnitKind::Fountain, map.fountains[0]));
    assert!(!fort(UnitKind::Outpost, map.outposts[0].at));
    assert!(!fort(UnitKind::Watcher, map.watchers[4]));
    assert!(!fort(UnitKind::Shrine, map.shrines[0]));
}

#[test]
fn objective_rules_roshan_decay_lotus_schedule_fountain_and_silenced_channels() {
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(5), [300, 420]);
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(7), [300, 300]);

    let sched = rules::Schedule::of(
        rules_for(DOTA_ID, RulePreset::Default)
            .pregame_ticks
            .count(),
    );
    assert_eq!(
        dotaoss_core::grown_at(sched.at_minute(36), sched),
        LotusTier::Healing
    );
    assert_eq!(
        dotaoss_core::grown_at(sched.at_minute(49), sched),
        LotusTier::Healing
    );
    assert_eq!(
        dotaoss_core::grown_at(sched.at_minute(50), sched),
        LotusTier::Greater
    );

    assert_eq!(
        (
            dotaoss_core::FOUNTAIN.damage,
            dotaoss_core::FOUNTAIN.damage_spread
        ),
        (290, 20)
    );
    assert!(
        ability_def(AbilityId::LAMP_USE)
            .unwrap()
            .cast_while_silenced()
    );
    assert!(
        ability_def(AbilityId::TWIN_GATE_WARP)
            .unwrap()
            .cast_while_silenced()
    );
}

#[test]
fn contested_shrine_regresses_at_2x_and_shares_countdown() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.start_game();
    s.set_game_time(418);
    let shrine = s.find_unit(axe, |u| u.kind == UnitKind::Shrine).unwrap();
    let shrine_pos = s.unit_view(shrine).pos;
    s.hero(axe).at(shrine_pos + pt(500, 0));
    s.wait_until(4.s(), "Shrine ready at 7:00", |s| {
        s.unit_view(shrine).has_effect(EffectId::XP_FOUNTAIN_AURA)
    });
    s.hero(axe).at(shrine_pos + pt(50, 0));
    s.advance(2.s());
    let after_rad = s.unit_view(shrine).gathering.unwrap().progress.count();
    assert!(after_rad >= 55);

    s.hero(sven).at(shrine_pos + pt(-50, 0));
    s.advance(333.ms());
    let after_contested = s
        .unit_view(shrine)
        .gathering
        .map_or(0, |g| g.progress.count());
    let drop = after_rad.saturating_sub(after_contested);
    s.hero(axe).at(ARENA_WEST);
    s.advance(333.ms());
    let after_dire = s
        .unit_view(shrine)
        .gathering
        .map_or(0, |g| g.progress.count());
    assert!(
        drop >= 18 && after_dire > after_contested,
        "drop={drop}, {after_contested}->{after_dire}"
    );
}

#[test]
fn spirit_bear_and_summons_channel_map_objectives() {
    let (mut s, [ld, lycan, _]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            Seat::rad(HeroId::LONE_DRUID)
                .at(ARENA_WEST)
                .level(7)
                .max_abilities(),
            Seat::rad(HeroId::LYCAN).east(-180).level(7).max_abilities(),
            Seat::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    s.start_game();
    let mid = pt(8192, 8192);
    let mut dire_towers = s.find_units(ld, |u| u.kind == UnitKind::Tower && u.team == Team::Dire);
    dire_towers.sort_by_key(|&t| s.unit_view(t).pos.distance_squared(mid));
    for t in dire_towers.into_iter().take(2) {
        s.hero(ld).destroy(t);
    }
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR);
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES);
    let bear = s.wait_spawn(ld, "Spirit Bear", |u| u.kind == UnitKind::CreepHero);
    let wolf = s.wait_spawn(lycan, "Lycan Wolf", |u| u.kind == UnitKind::Summon);

    let dire_op = s
        .find_unit(ld, |u| u.kind == UnitKind::Outpost && u.team == Team::Dire)
        .unwrap();
    let op_pos = s.unit_view(dire_op).pos;
    s.unit(bear).at(op_pos + pt(-120, 0)).attack(dire_op);
    s.wait_until(1.5.s(), "Spirit Bear channels Outpost", |s| {
        s.unit_view(bear).action.is_some_and(|c| {
            c.phase == dotaoss_proto::ActionPhase::Channel
                && c.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::CAPTURE))
        })
    });

    let watcher = s.find_unit(ld, |u| u.kind == UnitKind::Watcher).unwrap();
    let w_pos = s.unit_view(watcher).pos;
    s.unit(bear).at(w_pos + pt(-90, 0)).attack(watcher);
    s.wait_until(1.5.s(), "Spirit Bear channels Watcher", |s| {
        s.unit_view(bear).action.is_some_and(|c| {
            c.phase == dotaoss_proto::ActionPhase::Channel
                && c.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::LAMP_USE))
        })
    });

    let gate_ld = s.find_unit(ld, |u| u.kind == UnitKind::TwinGate).unwrap();
    let g_pos = s.unit_view(gate_ld).pos;
    let gate_ly = s
        .find_unit(lycan, |u| u.kind == UnitKind::TwinGate && u.pos == g_pos)
        .unwrap();
    s.unit(bear).at(g_pos + pt(0, -140)).attack(gate_ld);
    s.unit(wolf).at(g_pos + pt(140, 0)).attack(gate_ly);
    s.wait_until(1.5.s(), "Bear & Wolf channel Twin Gate", |s| {
        s.unit_view(bear).action.is_some_and(|c| {
            c.phase == dotaoss_proto::ActionPhase::Channel
                && c.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::TWIN_GATE_WARP))
        }) && s.unit_view(wolf).action.is_some_and(|c| {
            c.phase == dotaoss_proto::ActionPhase::Channel
                && c.inflictor == Some(dotaoss_proto::Inflictor::Ability(AbilityId::TWIN_GATE_WARP))
        })
    });
}

#[test]
fn watcher_state_change_cancels_competing_enemy_channel() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.start_game();
    let w_rad = s.find_unit(axe, |u| u.kind == UnitKind::Watcher).unwrap();
    let w_pos = s.unit_view(w_rad).pos;
    let w_dire = s
        .find_unit(sven, |u| u.kind == UnitKind::Watcher && u.pos == w_pos)
        .unwrap();
    s.hero(axe).at(w_pos + pt(-90, 0));
    s.hero(sven).at(w_pos + pt(90, 0));
    s.hero(axe).attack(w_rad);
    s.advance(350.ms());
    s.hero(sven).attack(w_dire);
    s.wait_until(2.s(), "Radiant lights Watcher first", |s| {
        s.unit_view(w_rad).lit_for == Some(Team::Radiant)
    });
    s.advance(1.s());
    assert_eq!(s.unit_view(w_rad).lit_for, Some(Team::Radiant));
}

#[test]
fn opposing_team_replay_hides_the_actor_of_a_public_capture_or_shrine() {
    let op_pos = DOTA_OUTPOSTS
        .iter()
        .find(|o| o.home == Team::Radiant)
        .unwrap()
        .at;
    let (_, _, t2_pos) = *map_of(DOTA_ID)
        .radiant_towers
        .iter()
        .find(|(_, tier, _)| *tier == 2)
        .unwrap();
    let (mut s, [axe, sven]) = fog_replay_duel([
        Seat::rad(HeroId::AXE).at(op_pos + pt(180, 0)),
        Seat::dire(HeroId::SVEN).at(op_pos + pt(0, 160)),
    ]);
    s.start_game();
    let t2 = s.require_unit(axe, |u| u.kind == UnitKind::Tower && u.pos == t2_pos);
    s.hero(axe).destroy(t2);
    s.disarm_all(&[axe, sven], 15.s());
    let outpost = s.require_unit(sven, |u| u.kind == UnitKind::Outpost && u.pos == op_pos);
    let m_out = s.checkpoint();
    s.hero(sven).attack(outpost);
    s.wait_until(8.s(), "Radiant receives Dire Outpost capture", |srv| {
        matches!(captured_event(srv, axe, m_out), Some((_, Team::Dire, _)))
    });
    assert!(s.entity_of(axe, sven).is_some());
    assert_eq!(
        captured_event(&s, axe, m_out).map(|(_, _, by)| by),
        Some(None)
    );
    let replay_out = s
        .project_replay_events(Team::Radiant)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::Captured {
                by,
                team: Team::Dire,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(replay_out, Some(None));

    let shrine = DOTA_SHRINES[0];
    let (mut s2, [axe2, sven2]) = fog_replay_duel([
        Seat::rad(HeroId::AXE).at(shrine + pt(180, 0)),
        Seat::dire(HeroId::SVEN).at(shrine + pt(450, 0)),
    ]);
    s2.disarm_all(&[axe2, sven2], 10.s());
    s2.set_game_time(419);
    let m_shr = s2.checkpoint();
    s2.wait_until(5.s(), "Dire sees Radiant shrine activation", |srv| {
        matches!(
            shrine_event(srv, sven2, m_shr),
            Some((Team::Radiant, 200, _))
        )
    });
    assert!(s2.entity_of(sven2, axe2).is_some());
    assert_eq!(
        shrine_event(&s2, sven2, m_shr).map(|(_, _, by)| by),
        Some(None)
    );
    let replay_shr = s2
        .project_replay_events(Team::Dire)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::ShrineActivated {
                by,
                team: Team::Radiant,
                xp: 200,
                ..
            } => Some(by),
            _ => None,
        });
    assert_eq!(replay_shr, Some(None));
}

#[test]
fn fogged_wisdom_shrine_leaks_objective_ready_through_fog() {
    let (mut s, [sven, axe]) = fog_replay_duel([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE)]);
    s.set_game_time(419);
    s.advance(2.s());
    let shrine_pos = s
        .view_of(sven)
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Shrine)
        .min_by_key(|u| u.pos.x)
        .unwrap()
        .pos;
    let dire_before = unit_view_at(&s, axe, UnitKind::Shrine, shrine_pos)
        .unwrap()
        .objective_ready;
    s.hero(sven).at(shrine_pos);
    let mark = s.checkpoint();
    s.advance(4.s());
    assert!(shrine_event(&s, sven, mark).is_some());
    assert!(s.entity_of(axe, sven).is_none() && shrine_event(&s, axe, mark).is_none());
    let dire_after = unit_view_at(&s, axe, UnitKind::Shrine, shrine_pos)
        .unwrap()
        .objective_ready;
    assert!(dire_before.is_none() && dire_after.is_none());

    assert!(s.project_replay_views(Team::Dire).values().all(|v| {
        v.units
            .iter()
            .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
            .and_then(|u| u.objective_ready)
            .is_none()
    }));
    assert!(
        !s.project_replay_events(Team::Dire)
            .iter()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    );
}

#[test]
fn shrine_empty_rewinds_at_1x_while_contested_rewinds_at_2x_and_swap_continues_matching_dota_742a()
{
    // Live Dota 7.42a build 7029 verified:
    // - empty shrine rewinds at 1x
    // - contested shrine (both teams inside) rewinds at 2x
    // - opposing team standing alone after existing progress continues the countdown
    let (mut s, [rad, dire], pos) = shrine_duel(7 * 60, true);
    let away_rad = ARENA_WEST;
    let away_dire = ARENA_EAST;

    // 1. Build 2.0s progress (60 ticks of 90).
    s.hero(rad).at(pos + pt(150, 0));
    s.advance(2.s());
    let after_2s = full_unit_at(&s, UnitKind::Shrine, pos).gathering.unwrap();
    assert_eq!(after_2s.side, Team::Radiant);

    // 2. Empty for 0.5s (15 ticks) -> rewinds at 1x (-15 ticks).
    s.hero(rad).at(away_rad);
    let before_empty = full_unit_at(&s, UnitKind::Shrine, pos).gathering.unwrap();
    s.advance(500.ms());
    let after_empty = full_unit_at(&s, UnitKind::Shrine, pos).gathering.unwrap();
    assert_eq!(
        before_empty.progress.count() - after_empty.progress.count(),
        15
    );

    // 3. Rebuild back up, then contest for 0.5s (15 ticks) -> rewinds at 2x (-30 ticks).
    s.hero(rad).at(pos + pt(150, 0));
    s.advance(1.s());
    s.hero(dire).at(pos + pt(-150, 0));
    let before_contest = full_unit_at(&s, UnitKind::Shrine, pos).gathering.unwrap();
    s.advance(500.ms());
    let after_contest = full_unit_at(&s, UnitKind::Shrine, pos).gathering.unwrap();
    assert_eq!(
        before_contest.progress.count() - after_contest.progress.count(),
        30
    );

    // 4. Radiant leaves and Dire stands alone -> Dire continues from remaining progress and takes it.
    s.hero(dire).at(away_dire);
    s.hero(rad).at(pos + pt(150, 0));
    s.advance(1.s());
    let mark = s.checkpoint();
    let swap_t = s.game_time();
    s.hero(rad).at(away_rad);
    s.hero(dire).at(pos + pt(-150, 0));
    s.wait_until(2.5.s(), "Dire continues Shrine progress", |s| {
        matches!(shrine_event(s, dire, mark), Some((Team::Dire, ..)))
    });
    assert!(s.game_time() - swap_t < 1.5.s());
}

#[test]
#[ignore = "pv3 RED: Meepo clone capturing a Shrine of Wisdom grants Meepo 0 Shrine XP; live 7029 meepo_dxp=205 (200 shrine + 5 passive), dotaoss got 2 passive only"]
fn meepo_clone_capturing_shrine_of_wisdom_grants_xp_to_meepo() {
    // Live Dota 7.42a (build 7029): a Meepo clone standing alone inside a ready 7:00 Shrine of
    // Wisdom (with main Meepo and lower-XP ally Sven back at fountain) captures the Shrine and
    // grants Meepo +200 XP (live: meepo_dxp=205 over 6 s = 200 shrine + 5 passive).
    let (mut s, [meepo, sven, _dire], shrine_pos) = setup_shrine_scene(
        7 * 60,
        true,
        [
            Seat::rad(HeroId::MEEPO)
                .level(6)
                .learn(AbilityId::DIVIDED_WE_STAND, 1),
            Seat::rad(HeroId::SVEN).level(1),
            Seat::dire(HeroId::AXE),
        ],
        1,
    );

    let clone = s
        .find_unit(meepo, |u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::Hero
                && u.id != s.view(meepo).id
                && u.id != s.view(sven).id
        })
        .expect("Meepo clone spawned at Divided We Stand rank 1");
    let meepo_xp0 = s.player(meepo).xp();
    let sven_xp0 = s.player(sven).xp();
    let mark = s.checkpoint();
    s.unit(clone).at(shrine_pos + pt(80, 0));
    s.wait_until(4.5.s(), "Meepo clone captures Shrine of Wisdom", |s| {
        shrine_event(s, meepo, mark).is_some()
    });
    // Controls: the Shrine activation event fires for Radiant (200 XP) and lowest-XP ally Sven
    // receives the +200 XP partner share.
    assert_eq!(
        shrine_event(&s, meepo, mark).map(|(team, xp, _)| (team, xp)),
        Some((Team::Radiant, 200))
    );
    let sven_dxp = s.player(sven).xp() - sven_xp0;
    assert!(
        (200..=205).contains(&sven_dxp),
        "control: expected lowest-XP ally Sven to gain ~200 Shrine XP, got {sven_dxp}"
    );
    // Meepo must also receive the +200 Shrine XP as the capturer (allowing up to 5 passive XP).
    let meepo_dxp = s.player(meepo).xp() - meepo_xp0;
    assert!(
        (200..=205).contains(&meepo_dxp),
        "expected Meepo to gain ~200 Shrine XP via clone capture, got {meepo_dxp}"
    );
}
