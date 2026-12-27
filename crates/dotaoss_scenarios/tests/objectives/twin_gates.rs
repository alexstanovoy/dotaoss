//! End-to-end tests for Dota 7.42a Twin Gates.

use dotaoss_proto::UnitView;
use dotaoss_scenarios::Build as _;
use std::cell::RefCell;

use dotaoss_core::{DOTA_ID, DOTA_TWIN_GATES, WARP_MANA, facing_towards, map_of, rules};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId,
    ObjectiveKind, ObjectiveSet, Order, RejectReason, RulePreset, RuneSet, SlotId, StatusFlags,
    Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, SeatSpec, TestServer, item,
};

use dotaoss_scenarios::helpers::pt;

fn gate_id(s: &TestServer, viewer: SeatHandle, idx: usize) -> EntityId {
    let at = DOTA_TWIN_GATES[idx].at;
    s.view_of(viewer)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos == at)
        .unwrap_or_else(|| panic!("Twin Gate {idx} not visible"))
        .id
}

fn full_gate(s: &TestServer, idx: usize) -> dotaoss_proto::UnitView {
    let at = DOTA_TWIN_GATES[idx].at;
    s.full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos == at)
        .unwrap()
        .clone()
}

fn gate_glows_full(s: &TestServer, idx: usize) -> bool {
    full_gate(s, idx)
        .effects
        .iter()
        .any(|e| e.id == EffectId::TWIN_GATE_ACTIVE)
}

fn gate_glows_for(s: &TestServer, viewer: SeatHandle, idx: usize) -> bool {
    let at = DOTA_TWIN_GATES[idx].at;
    s.view_of(viewer)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos == at)
        .is_some_and(|u| u.effects.iter().any(|e| e.id == EffectId::TWIN_GATE_ACTIVE))
}

fn before_gate(idx: usize) -> Vec2 {
    DOTA_TWIN_GATES[idx].at + pt(0, -170)
}

fn click(id: EntityId) -> Order {
    Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(id),
    }
}

fn warped_unit(s: &TestServer, viewer: SeatHandle, mark: Checkpoint) -> Option<EntityId> {
    s.events_for(viewer)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::GateWarped { unit, .. } => unit,
            _ => None,
        })
}

fn has_warped(s: &TestServer, viewer: SeatHandle, mark: Checkpoint) -> bool {
    s.events_for(viewer)
        .since(mark)
        .all()
        .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
}

fn wait_warped(s: &mut TestServer, viewer: SeatHandle, mark: Checkpoint, limit: f64, msg: &str) {
    s.wait_until(limit.s(), msg, |s| has_warped(s, viewer, mark));
}

fn gates_match<const N: usize>(specs: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .rule(|r| r.runes = RuneSet::NONE)
        .seats(specs)
        .build();
    s.start_game();
    (s, seats)
}

fn sf_at_se() -> (TestServer, SeatHandle, EntityId) {
    let (s, [rad]) = gates_match([Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1))]);
    let se_id = gate_id(&s, rad, 1);
    (s, rad, se_id)
}

fn begin_warp(s: &mut TestServer, seat: SeatHandle, gate: EntityId) -> Checkpoint {
    let mark = s.checkpoint();
    s.hero(seat).order(click(gate));
    s.wait_for_status(seat, StatusFlags::CHANNELLING, 1.s());
    mark
}

#[test]
fn the_dota_map_stands_its_two_gates_by_default_and_the_mid_only_map_only_when_asked() {
    let (s, _) = gates_match([Seat::rad(HeroId::SHADOW_FIEND)]);
    assert!(
        dotaoss_core::default_rules(map_of(DOTA_ID))
            .objectives
            .has(ObjectiveKind::TwinGates)
    );
    for (i, def) in DOTA_TWIN_GATES.iter().enumerate() {
        let g = full_gate(&s, i);
        assert_eq!((g.team, g.facing), (Team::Neutral, def.facing));
    }

    let (skirmish, _) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .with_spectator()
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    assert!(
        !skirmish
            .full_view()
            .units
            .iter()
            .any(|u| u.kind == UnitKind::TwinGate)
    );

    let (asked, _) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::TwinGates))
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    assert_eq!(
        asked
            .full_view()
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::TwinGate)
            .count(),
        2
    );
}

#[test]
fn a_warp_channels_four_seconds_and_lands_on_the_other_gates_exit_facing_out_of_it() {
    let (mut s, rad, se_id) = sf_at_se();
    let mana0 = s.view(rad).mana;
    let mark = begin_warp(&mut s, rad, se_id);
    let began = s.game_time();
    assert!(s.view(rad).mana <= mana0 - WARP_MANA + 1);
    assert!(gate_glows_full(&s, 1) && gate_glows_full(&s, 0));

    wait_warped(&mut s, rad, mark, 5.5, "warp completes");
    assert!((3.9.s()..=4.15.s()).contains(&(s.game_time() - began)));
    let exit = DOTA_TWIN_GATES[0].exit;
    assert_eq!(s.view(rad).pos, exit);
    assert_eq!(
        s.view(rad).facing,
        facing_towards(DOTA_TWIN_GATES[0].at, exit)
    );
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
    assert!(s.view(rad).mana < mana0 - (WARP_MANA - 10));
}

#[test]
fn the_exits_are_one_hundred_and_forty_south_of_the_install_spots() {
    assert_eq!(DOTA_TWIN_GATES.len(), 2);
    for gate in DOTA_TWIN_GATES {
        assert_eq!(
            (gate.exit.x, gate.at.y - gate.exit.y),
            (gate.at.x, Fixed::from_int(140))
        );
    }
}

#[test]
fn a_warp_from_the_north_west_lands_at_the_south_east_exit_for_the_other_side() {
    let (mut s, [_, dire]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(before_gate(0)),
    ]);
    let nw_id = gate_id(&s, dire, 0);
    let mark = s.checkpoint();
    s.hero(dire).order(click(nw_id));
    wait_warped(&mut s, dire, mark, 6.0, "Dire warps NW -> SE");
    assert_eq!(s.view(dire).pos, DOTA_TWIN_GATES[1].exit);
}

#[test]
fn there_is_no_cooldown_a_warp_back_follows_at_once() {
    let (mut s, rad, se_id) = sf_at_se();
    let m1 = s.checkpoint();
    s.hero(rad).order(click(se_id));
    wait_warped(&mut s, rad, m1, 6.0, "first warp lands");
    assert_eq!(s.view(rad).pos, DOTA_TWIN_GATES[0].exit);

    let nw_id = gate_id(&s, rad, 0);
    let m2 = begin_warp(&mut s, rad, nw_id);
    wait_warped(&mut s, rad, m2, 6.0, "return warp lands immediately");
    assert_eq!(s.view(rad).pos, DOTA_TWIN_GATES[1].exit);
}

#[test]
fn a_stun_breaks_the_warp_off_and_gives_its_mana_back() {
    let (mut s, rad, se_id) = sf_at_se();
    let (from, mana0) = (s.view(rad).pos, s.view(rad).mana);
    let mark = begin_warp(&mut s, rad, se_id);
    s.advance(2.s());
    s.hero(rad).stun(rad, 0.4.s());
    s.wait_for_status_end(rad, StatusFlags::CHANNELLING, 0.5.s());

    assert!(s.view(rad).mana >= mana0 && !gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
    s.advance(4.5.s());
    assert!(!has_warped(&s, rad, mark) && s.view(rad).pos == from);
}

#[test]
fn a_root_breaks_the_warp_off_and_a_rooted_unit_cannot_begin_one() {
    let (mut s, rad, se_id) = sf_at_se();
    let mana0 = s.view(rad).mana;
    begin_warp(&mut s, rad, se_id);
    s.hero(rad).control(rad, ControlKind::Root, 2.s());
    s.wait_for_status_end(rad, StatusFlags::CHANNELLING, 0.5.s());
    assert!(s.view(rad).mana >= mana0);

    s.hero(rad)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::Disabled);
    let left_mana = s.view(rad).mana;
    s.advance(1.s());
    s.expect_no_status(rad, StatusFlags::CHANNELLING);
    assert!(s.view(rad).mana >= left_mana);
}

#[test]
fn damage_does_not_break_the_warp() {
    let (mut s, rad, se_id) = sf_at_se();
    let mark = begin_warp(&mut s, rad, se_id);
    let hp0 = s.view(rad).hp;
    s.hero(rad).damage(150, DamageKind::Physical);
    s.advance(1.s());
    assert!(s.view(rad).hp < hp0);
    s.expect_status(rad, StatusFlags::CHANNELLING);

    wait_warped(&mut s, rad, mark, 4.5, "warp completes despite damage");
    assert_eq!(s.view(rad).pos, DOTA_TWIN_GATES[0].exit);
}

#[test]
fn a_courier_warps_for_nothing() {
    let (mut s, [rad]) = gates_match([Seat::rad(HeroId::SHADOW_FIEND)]);
    let courier = s.courier(rad).unwrap();
    s.unit(courier).at(before_gate(1));
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.unit(courier).order(click(se_id));
    s.wait_status(courier, StatusFlags::CHANNELLING);
    wait_warped(&mut s, rad, mark, 5.5, "courier lands at far gate");
    assert_eq!(s.unit_view(courier).pos, DOTA_TWIN_GATES[0].exit);
}

#[test]
fn queued_orders_run_on_after_the_warp() {
    let (mut s, rad, se_id) = sf_at_se();
    let onward = DOTA_TWIN_GATES[0].exit + pt(400, 0);
    s.hero(rad).order(click(se_id)).order_queued(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(onward),
    });
    s.wait_until(10.s(), "hero warps and walks queued move", |s| {
        s.view(rad).pos.within(onward, rules::units(50))
    });
}

#[test]
fn the_glow_shows_only_to_a_side_that_sees_the_gate_and_the_landing_only_to_who_sees_it() {
    let (mut s, [rad, dire]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    let se_id = gate_id(&s, rad, 1);
    begin_warp(&mut s, rad, se_id);
    s.advance(0.1.s());

    assert!(gate_glows_full(&s, 0) && gate_glows_full(&s, 1));
    assert!(gate_glows_for(&s, rad, 1) && !gate_glows_for(&s, rad, 0));
    assert!(!gate_glows_for(&s, dire, 0) && !gate_glows_for(&s, dire, 1));

    s.hero(dire).at(DOTA_TWIN_GATES[0].at + pt(300, -300));
    s.advance(0.1.s());
    assert!(gate_glows_for(&s, dire, 0) && !gate_glows_for(&s, dire, 1));

    let mark = s.checkpoint();
    wait_warped(&mut s, rad, mark, 5.5, "warp lands beside Dire");
    assert_eq!(warped_unit(&s, rad, mark), s.entity_of(rad, rad));
    assert_eq!(warped_unit(&s, dire, mark), s.entity_of(dire, rad));
}

#[test]
fn a_side_that_sees_neither_gate_nor_the_unit_is_not_told_of_the_warp() {
    let (mut s, [rad, dire]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    wait_warped(&mut s, rad, mark, 6.0, "warp lands");
    assert!(!has_warped(&s, dire, mark));
    s.events_for(dire)
        .since(mark)
        .casts()
        .ability(AbilityId::TWIN_GATE_WARP)
        .assert_none();
}

#[test]
fn a_side_by_the_exit_sees_its_gate_glow_through_the_whole_channel_but_not_who_channels() {
    let (mut s, [rad, dire]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[0].exit + pt(250, -150)),
    ]);
    let se_id = gate_id(&s, rad, 1);
    let mark = begin_warp(&mut s, rad, se_id);

    let checked = RefCell::new(0usize);
    s.wait_until(5.5.s(), "warp lands at exit", |s| {
        let landed = has_warped(s, rad, mark);
        if !landed {
            assert!(gate_glows_for(s, dire, 0) && !gate_glows_for(s, dire, 1));
            assert!(s.entity_of(dire, rad).is_none());
            *checked.borrow_mut() += 1;
        }
        landed
    });
    assert!(
        *checked.borrow() > 0 && !gate_glows_for(&s, dire, 0) && s.entity_of(dire, rad).is_some()
    );
    assert_eq!(warped_unit(&s, dire, mark), s.entity_of(dire, rad));
}

#[test]
fn a_click_on_a_gate_is_refused_to_a_hexed_or_rooted_hero_and_never_warps_it_later() {
    for disable in [ControlKind::Hex, ControlKind::Root] {
        let (mut s, rad, se_id) = sf_at_se();
        s.hero(rad).control(rad, disable, 0.5.s());
        let mark = s.checkpoint();
        s.hero(rad)
            .try_order(click(se_id))
            .expect_rejected(RejectReason::Disabled);
        s.advance(5.s());
        assert!(!has_warped(&s, rad, mark), "{disable:?}");
        s.expect_no_status(rad, StatusFlags::CHANNELLING);
    }
}

/// Dota 7.42a: the order waits for the stun to end, as any other does.
#[test]
fn a_click_on_a_gate_made_in_a_stun_begins_the_warp_once_it_ends() {
    let (mut s, rad, se_id) = sf_at_se();
    s.hero(rad).stun(rad, 0.5.s());
    let mark = begin_warp(&mut s, rad, se_id);
    s.expect_no_status(rad, StatusFlags::STUNNED);
    wait_warped(&mut s, rad, mark, 5.0, "warp ordered in a stun");
}

/// Dota 7.42a: the order waits for the stun to end, as any other does.
#[test]
fn a_click_on_a_watcher_made_in_a_stun_begins_the_channel_once_it_ends() {
    let watcher_pos = map_of(DOTA_ID).watchers[4];
    let (mut s, [rad]) =
        gates_match([Seat::rad(HeroId::SHADOW_FIEND).at(watcher_pos + pt(100, 0))]);
    let wid = s
        .view_of(rad)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .unwrap()
        .id;
    s.hero(rad).stun(rad, 0.5.s());
    s.hero(rad).order(click(wid));
    s.expect_no_status(rad, StatusFlags::CHANNELLING);
    s.wait_for_status(rad, StatusFlags::CHANNELLING, 1.s());
    s.expect_no_status(rad, StatusFlags::STUNNED);
}

#[test]
fn a_click_on_a_watcher_is_refused_to_a_hexed_hero() {
    let watcher_pos = map_of(DOTA_ID).watchers[4];
    let (mut s, [rad]) =
        gates_match([Seat::rad(HeroId::SHADOW_FIEND).at(watcher_pos + pt(100, 0))]);
    let wid = s
        .view_of(rad)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .unwrap()
        .id;
    s.hero(rad).control(rad, ControlKind::Hex, 0.5.s());
    s.hero(rad)
        .try_order(click(wid))
        .expect_rejected(RejectReason::Disabled);
}

#[test]
fn a_hero_short_of_mana_is_refused_at_the_click() {
    let (mut s, rad, se_id) = sf_at_se();
    s.hero(rad).set_pools(100, 1);
    assert!(s.view(rad).mana < WARP_MANA);
    s.hero(rad)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::NotEnoughMana);
}

#[test]
fn an_illusion_ordered_to_a_gate_is_refused_and_never_warps() {
    let (mut s, rad, se_id) = sf_at_se();
    let illusion = s.spawn_rune_illusions(rad)[0];
    s.unit(illusion).at(before_gate(1));
    s.unit(illusion)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::NotCastable);
}

#[test]
fn a_warp_begins_only_within_reach_of_a_standing_gate_for_a_living_caster() {
    let (mut s, [rad]) =
        gates_match([Seat::rad(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[1].exit + pt(-400, 400))]);
    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).order(click(se_id));
    s.advance(0.3.s());
    s.expect_no_status(rad, StatusFlags::CHANNELLING);
    s.wait_for_status(rad, StatusFlags::CHANNELLING, 4.s());
}

#[test]
fn a_caster_dying_mid_channel_puts_the_gates_out_and_lands_nowhere() {
    let (mut s, [rad, _]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    let se_id = gate_id(&s, rad, 1);
    let mark = begin_warp(&mut s, rad, se_id);
    s.hero(rad).destroy(Target::None);
    s.wait_for_death(rad, 1.s());
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
    s.advance(4.5.s());
    assert!(!has_warped(&s, rad, mark));
}

#[test]
fn two_warps_through_one_gate_keep_it_lit_until_both_end() {
    let (mut s, [rad, dire]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[1].at + pt(150, -120)),
    ]);
    let (rad_se, dire_se) = (gate_id(&s, rad, 1), gate_id(&s, dire, 1));
    s.hero(rad).order(click(rad_se));
    s.hero(dire).order(click(dire_se));
    s.wait_until(1.5.s(), "both heroes channel warp", |s| {
        s.view(rad).has_status(StatusFlags::CHANNELLING)
            && s.view(dire).has_status(StatusFlags::CHANNELLING)
    });

    s.hero(rad).stun(rad, 0.4.s());
    s.wait_for_status_end(rad, StatusFlags::CHANNELLING, 0.5.s());
    assert!(gate_glows_full(&s, 1));

    let mark = s.checkpoint();
    wait_warped(&mut s, dire, mark, 5.5, "second hero finishes warp");
    assert_eq!(warped_unit(&s, dire, mark), s.entity_of(dire, dire));
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
}

#[test]
fn a_caster_dead_before_its_warp_begins_never_begins_it() {
    let (mut s, [rad]) =
        gates_match([Seat::rad(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[1].at + pt(0, -600))]);
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.advance(0.1.s());
    s.hero(rad).destroy(Target::None);
    s.wait_for_death(rad, 1.s());
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
    s.advance(5.s());
    assert!(!has_warped(&s, rad, mark));
}

#[test]
fn a_caster_dead_before_its_lamp_begins_never_lights_the_watcher() {
    let watcher_pos = map_of(DOTA_ID).watchers[4];
    let (mut s, [rad]) =
        gates_match([Seat::rad(HeroId::SHADOW_FIEND).at(watcher_pos + pt(600, 0))]);
    let wid = s
        .view_of(rad)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .unwrap()
        .id;
    let ev = s.measure(rad, |s| {
        s.hero(rad).order(click(wid));
        s.advance(0.1.s());
        s.hero(rad).destroy(Target::None);
        s.wait_for_death(rad, 1.s());
        s.advance(2.s());
    });
    ev.casts().ability(AbilityId::LAMP_USE).assert_none();
}

#[test]
fn a_refused_click_is_told_back_and_leaves_nothing_pending() {
    let (mut s, rad, se_id) = sf_at_se();
    s.hero(rad).control(rad, ControlKind::Root, 0.5.s());
    s.hero(rad)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::Disabled);
    s.advance(1.s());
    s.expect_no_status(rad, StatusFlags::CHANNELLING);
}

#[test]
fn a_second_click_on_the_gate_leaves_the_warp_running() {
    let (mut s, rad, se_id) = sf_at_se();
    let mark = begin_warp(&mut s, rad, se_id);
    let began = s.game_time();
    s.advance(2.s());
    s.hero(rad).order(click(se_id));
    s.expect_status(rad, StatusFlags::CHANNELLING);
    wait_warped(&mut s, rad, mark, 3.0, "warp finishes on original timer");
    assert!(s.game_time() - began <= 4.2.s());
}

#[test]
fn objective_channels_charge_no_enemy_magic_stick() {
    let (mut s, [rad, dire]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(DOTA_TWIN_GATES[1].at + pt(400, -300))
            .item(ItemId::MAGIC_STICK),
    ]);
    let se_id = gate_id(&s, rad, 1);
    begin_warp(&mut s, rad, se_id);
    s.advance(0.2.s());
    assert_eq!(s.view(dire).item(ItemId::MAGIC_STICK).charges, Some(0));
}

#[test]
fn a_click_taken_before_a_stun_waits_for_it_to_lift() {
    let (mut s, [rad]) =
        gates_match([Seat::rad(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[1].exit + pt(-400, 400))]);
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id)).stun(rad, 0.7.s());
    s.wait_for_status_end(rad, StatusFlags::STUNNED, 1.2.s());
    s.wait_for_status(rad, StatusFlags::CHANNELLING, 4.s());
    wait_warped(&mut s, rad, mark, 5.5, "warp lands after post-stun walk-in");
}

#[test]
fn the_warp_channelled_is_told_with_the_unit() {
    let (mut s, [rad, _]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    assert!(!s.view(rad).is_channeling());
    let se_id = gate_id(&s, rad, 1);
    let mark = begin_warp(&mut s, rad, se_id);
    assert_eq!(
        s.view(rad)
            .action
            .filter(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
            .and_then(|a| a.inflictor),
        Some(dotaoss_proto::Inflictor::Ability(AbilityId::TWIN_GATE_WARP))
    );
    let spec_ch = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .unwrap()
        .action
        .filter(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
        .and_then(|a| a.inflictor);
    assert_eq!(
        spec_ch,
        Some(dotaoss_proto::Inflictor::Ability(AbilityId::TWIN_GATE_WARP))
    );
    wait_warped(&mut s, rad, mark, 5.5, "warp finishes");
    assert!(!s.view(rad).is_channeling());
}

#[test]
fn an_illusion_in_sight_tells_the_other_side_nothing_of_its_heros_warp() {
    let (mut s, [rad, dire]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]);
    let illusion = s.spawn_manta_illusions(rad)[0];
    let beside = s.view(dire).pos + pt(-200, 0);
    s.unit(illusion).at(beside);

    let se_id = gate_id(&s, rad, 1);
    begin_warp(&mut s, rad, se_id);
    s.advance(0.1.s());

    let dire_view = s.view_of(dire);
    let seen: Vec<_> = dire_view
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .collect();
    assert_eq!(seen.len(), 1);
    assert!(
        !seen[0]
            .action
            .is_some_and(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
    );
}

#[test]
fn manta_and_mirror_image_illusions_cannot_channel_twin_gate() {
    let (mut s, [sf, naga]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::rad(HeroId::NAGA_SIREN)
            .at(before_gate(1) + pt(80, 0))
            .level(7)
            .max_abilities(),
    ]);
    let manta_ill = s.spawn_manta_illusions(sf)[0];
    s.unit(manta_ill).at(before_gate(1));
    let sf_se = gate_id(&s, sf, 1);
    s.unit(manta_ill)
        .try_order(click(sf_se))
        .expect_rejected(RejectReason::NotCastable);
    s.expect_no_status(manta_ill, StatusFlags::CHANNELLING);

    s.hero(naga)
        .cast(AbilityId::MIRROR_IMAGE)
        .until_cast_within(1.s());
    let find_mirror = |s: &TestServer| {
        s.find_units(naga, |u| {
            u.kind == UnitKind::Hero
                && u.id != s.view(naga).id
                && u.owner == Some(SlotId::of::<1>())
        })
    };
    s.wait_until(1.5.s(), "Mirror Image illusions appear", |s| {
        !find_mirror(s).is_empty()
    });
    let mirror_ill = find_mirror(&s)[0];
    s.unit(mirror_ill).at(before_gate(1));
    let naga_se = gate_id(&s, naga, 1);
    s.unit(mirror_ill)
        .try_order(click(naga_se))
        .expect_rejected(RejectReason::NotCastable);
    s.expect_no_status(mirror_ill, StatusFlags::CHANNELLING);
}

#[test]
fn silence_allows_a_gate_channel_and_leash_interrupts_it() {
    let (mut s, [rad, slark]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SLARK)
            .at(before_gate(1) + pt(200, 0))
            .level(7)
            .max_abilities(),
    ]);
    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).control(rad, ControlKind::Silence, 6.s());
    s.expect_status(rad, StatusFlags::SILENCED);
    begin_warp(&mut s, rad, se_id);

    s.hero(slark)
        .face_toward(rad)
        .cast(AbilityId::POUNCE)
        .until_cast_within(1.s());
    s.wait_for_effect(rad, EffectId::POUNCE_LEASH, 1.5.s());
    s.expect_no_status(rad, StatusFlags::CHANNELLING);
    s.hero(rad)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::Disabled);
}

#[test]
fn twin_gate_preserves_incoming_projectiles_across_warp() {
    let (mut s, [rad, sven]) = gates_match([
        Seat::rad(HeroId::SHADOW_FIEND).at(before_gate(1)),
        Seat::dire(HeroId::SVEN)
            .at(before_gate(1) + pt(-450, 0))
            .level(7)
            .max_abilities(),
    ]);
    s.all_vision(true);
    let se_id = gate_id(&s, rad, 1);
    let mark = begin_warp(&mut s, rad, se_id);
    s.advance(3.4.s());
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, rad)
        .until_launched_within(0.5.s());
    wait_warped(
        &mut s,
        rad,
        mark,
        1.0,
        "warp lands while Storm Bolt in flight",
    );
    assert!(
        s.view(rad)
            .pos
            .within(DOTA_TWIN_GATES[0].at, Fixed::from_int(500))
    );
    let rad_full_id = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .unwrap()
        .id;
    assert!(
        s.full_view()
            .projectiles
            .iter()
            .any(|p| p.target == Some(rad_full_id))
    );
}

#[test]
fn twin_gate_channel_cancels_when_displaced_beyond_500u() {
    let (mut s, [axe, cm, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).at(ARENA_WEST),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .east(-180)
            .item(item("item_force_staff")),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.start_game();
    let gate = s.find_unit(axe, |u| u.kind == UnitKind::TwinGate).unwrap();
    let gate_pos = s.unit_view(gate).pos;
    s.hero(axe)
        .at(gate_pos + pt(0, -160))
        .face_toward(gate_pos + pt(0, -600));
    s.hero(cm).at(gate_pos + pt(0, -260));
    s.hero(axe).attack(gate);
    s.wait_until(1.s(), "Axe channels Twin Gate", |s| {
        s.view(axe).is_channeling()
    });
    s.hero(axe).face_toward(gate_pos + pt(0, -1000));
    s.hero(cm).use_item_on(item("item_force_staff"), axe);
    s.wait_until(1.5.s(), "Axe pushed > 500u from Twin Gate", |s| {
        !s.view(axe).pos.within(gate_pos, Fixed::from_int(500))
    });
    s.advance(100.ms());
    assert!(!s.view(axe).is_channeling());
}

fn dota_immortal<const N: usize>(seats: [SeatSpec; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::builder()
        .no_creeps()
        .immortal_heroes(true)
        .seats(seats)
        .build()
}

fn twin_gate_index(unit: &UnitView) -> Option<usize> {
    (unit.kind == UnitKind::TwinGate)
        .then(|| DOTA_TWIN_GATES.iter().position(|g| g.at == unit.pos))
        .flatten()
}

fn gate_glows(unit: &UnitView) -> bool {
    unit.effects
        .iter()
        .any(|e| e.id == EffectId::TWIN_GATE_ACTIVE)
}

fn gate_id_at(s: &TestServer, seat: SeatHandle, idx: usize) -> EntityId {
    s.view_of(seat)
        .units
        .iter()
        .find(|u| twin_gate_index(u) == Some(idx))
        .unwrap()
        .id
}

fn gate_warped_count(s: &TestServer, seat: SeatHandle, mark: Checkpoint) -> usize {
    s.events_for(seat)
        .since(mark)
        .all()
        .filter(|e| matches!(e.kind, EventKind::GateWarped { .. }))
        .count()
}

#[test]
fn a_hero_warps_from_the_south_east_gate_to_the_north_west_exit_in_four_seconds() {
    use dotaoss_core::DOTA_TWIN_GATES;
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Order;
    use dotaoss_proto::StatusFlags;
    use dotaoss_scenarios::helpers::pt;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use std::cell::RefCell;

    let (mut s, [rad]) =
        dota_immortal([Seat::rad(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[1].at + pt(0, -170))]);
    let gate_id = gate_id_at(&s, rad, 1);

    let mark = s.checkpoint();
    s.hero(rad).order(Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(gate_id),
    });
    s.wait_for_status(rad, StatusFlags::CHANNELLING, 2.s());
    let began_at = s.game_time();

    let (glowed, channels) = (RefCell::new([false; 2]), RefCell::new(Vec::new()));
    s.wait_until(5.5.s(), "Twin Gate warp completes", |s| {
        let hero = s.view(rad);
        if hero.has_status(StatusFlags::CHANNELLING) {
            channels.borrow_mut().push(
                hero.action
                    .filter(|a| a.phase == dotaoss_proto::ActionPhase::Channel)
                    .and_then(|a| a.inflictor)
                    .and_then(|inf| match inf {
                        dotaoss_proto::Inflictor::Ability(ab) => Some(ab),
                        _ => None,
                    }),
            );
            for u in &s.view_of(rad).units {
                if let Some(idx) = twin_gate_index(u) {
                    glowed.borrow_mut()[idx] |= gate_glows(u);
                }
            }
            false
        } else {
            true
        }
    });
    assert!((3.9.s()..=4.15.s()).contains(&(s.game_time() - began_at)));
    assert_eq!(s.view(rad).pos, DOTA_TWIN_GATES[0].exit);
    assert_eq!(glowed.into_inner(), [false, true]);
    let channels = channels.into_inner();
    assert!(
        !channels.is_empty()
            && channels
                .iter()
                .all(|ab| *ab == Some(AbilityId::TWIN_GATE_WARP))
    );
    assert_eq!(gate_warped_count(&s, rad, mark), 1);
}

#[test]
fn a_dire_hero_warps_north_west_to_south_east_and_radiant_at_its_fountain_learns_nothing() {
    use dotaoss_core::DOTA_TWIN_GATES;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Order;
    use dotaoss_proto::StatusFlags;
    use dotaoss_proto::UnitKind;
    use dotaoss_scenarios::helpers::pt;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use std::cell::RefCell;

    let (mut s, [rad, dire]) = dota_immortal([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[0].at + pt(0, -170)),
    ]);
    let gate_id = gate_id_at(&s, dire, 0);
    let mark = s.checkpoint();
    s.hero(dire).order(Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(gate_id),
    });
    s.wait_for_status(dire, StatusFlags::CHANNELLING, 2.s());

    let rad_saw_glow = RefCell::new(false);
    s.wait_until(5.5.s(), "Dire finishes Twin Gate warp", |s| {
        if s.view_of(rad)
            .units
            .iter()
            .any(|u| u.kind == UnitKind::TwinGate && gate_glows(u))
        {
            *rad_saw_glow.borrow_mut() = true;
        }
        !s.view(dire).has_status(StatusFlags::CHANNELLING)
    });
    assert_eq!(s.view(dire).pos, DOTA_TWIN_GATES[1].exit);
    assert!(!*rad_saw_glow.borrow());
    assert_eq!(gate_warped_count(&s, rad, mark), 0);
}
