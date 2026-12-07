//! Migrated end-to-end tests for Dota 7.42a Twin Gates.

use std::cell::RefCell;

use bota_core::{DOTA_ID, DOTA_TWIN_GATES, WARP_MANA, facing_towards, map_of, rules};
use bota_proto::{
    AbilityId, ControlKind, EffectId, EntityId, EventKind, Fixed, HeroId, ItemId, ObjectiveKind,
    ObjectiveSet, Order, RejectReason, RulePreset, RuneKind, StatusFlags, Target, Team, UnitKind,
    Vec2,
};
use bota_testkit::{SeatHandle, SeatSpec, TestServer, secs};

fn gate_id(s: &TestServer, viewer: SeatHandle, index: usize) -> EntityId {
    let at = DOTA_TWIN_GATES[index].at;
    s.view_of(viewer)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos == at)
        .unwrap_or_else(|| panic!("Twin Gate {index} not visible to seat {}", viewer.index()))
        .id
}

fn full_gate(s: &TestServer, index: usize) -> bota_proto::UnitView {
    let at = DOTA_TWIN_GATES[index].at;
    s.full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos == at)
        .unwrap_or_else(|| panic!("Twin Gate {index} missing from spectator view"))
        .clone()
}

fn gate_glows_full(s: &TestServer, index: usize) -> bool {
    full_gate(s, index)
        .effects
        .iter()
        .any(|e| e.id == EffectId::TWIN_GATE_ACTIVE)
}

fn gate_glows_for(s: &TestServer, viewer: SeatHandle, index: usize) -> bool {
    let at = DOTA_TWIN_GATES[index].at;
    s.view_of(viewer)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos == at)
        .is_some_and(|u| u.effects.iter().any(|e| e.id == EffectId::TWIN_GATE_ACTIVE))
}

fn before_gate(index: usize) -> Vec2 {
    DOTA_TWIN_GATES[index].at + Vec2::from_ints(0, -170)
}

fn click(id: EntityId) -> Order {
    Order::Attack {
        target: Target::Unit(id),
    }
}

fn gates_match(specs: Vec<SeatSpec>) -> (TestServer, Vec<SeatHandle>) {
    let (mut s, seats) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .rule(|r| r.runes = bota_proto::RuneSet::NONE)
        .seats_vec(specs)
        .build();
    s.start_game();
    (s, seats)
}

#[test]
fn the_dota_map_stands_its_two_gates_by_default_and_the_mid_only_map_only_when_asked() {
    let (s, _) = gates_match(vec![SeatSpec::radiant(HeroId::SHADOW_FIEND)]);
    assert!(
        bota_core::default_rules(map_of(DOTA_ID))
            .objectives
            .has(ObjectiveKind::TwinGates)
    );
    for (index, def) in DOTA_TWIN_GATES.iter().enumerate() {
        let g = full_gate(&s, index);
        assert_eq!(g.team, Team::Neutral);
        assert_eq!(g.facing, def.facing);
    }

    let (skirmish, _) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .with_spectator()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
        .build();
    assert!(
        !skirmish
            .full_view()
            .units
            .iter()
            .any(|u| u.kind == UnitKind::TwinGate),
        "solo mid stands no Twin Gates unless asked"
    );

    let (asked, _) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::TwinGates))
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND)])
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
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    let before_mana = s.view(rad).mana;

    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    let began = s.game_time();
    assert!(
        s.view(rad).mana <= before_mana - WARP_MANA + 1,
        "30 mana spent when warp channel begins: {} -> {}",
        before_mana,
        s.view(rad).mana
    );
    assert!(
        gate_glows_full(&s, 1) && gate_glows_full(&s, 0),
        "both gates glow during warp"
    );

    s.wait_until(secs(5.5), "warp completes", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    let elapsed = s.game_time() - began;
    assert!(
        (secs(3.9)..=secs(4.15)).contains(&elapsed),
        "warp channels ~4.0s, got {elapsed:?}"
    );
    let exit = DOTA_TWIN_GATES[0].exit;
    assert_eq!(s.view(rad).pos, exit);
    assert_eq!(
        s.view(rad).facing,
        facing_towards(DOTA_TWIN_GATES[0].at, exit),
        "faces out of the exit gate"
    );
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
    assert!(
        s.view(rad).mana < before_mana - (WARP_MANA - 10),
        "30 mana stayed spent: {} of {before_mana}",
        s.view(rad).mana
    );
}

#[test]
fn the_exits_are_one_hundred_and_forty_south_of_the_install_spots() {
    assert_eq!(DOTA_TWIN_GATES.len(), 2);
    for gate in DOTA_TWIN_GATES {
        assert_eq!(gate.exit.x, gate.at.x, "{gate:?}");
        assert_eq!(gate.at.y - gate.exit.y, Fixed::from_int(140), "{gate:?}");
    }
}

#[test]
fn a_warp_from_the_north_west_lands_at_the_south_east_exit_for_the_other_side() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND),
        SeatSpec::dire(HeroId::SHADOW_FIEND).at(before_gate(0)),
    ]);
    let dire = seats[1];
    let nw_id = gate_id(&s, dire, 0);
    let mark = s.checkpoint();
    s.hero(dire).order(click(nw_id));
    s.wait_until(secs(6.0), "Dire warps NW -> SE", |s| {
        s.events_for(dire)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    assert_eq!(s.view(dire).pos, DOTA_TWIN_GATES[1].exit);
}

#[test]
fn there_is_no_cooldown_a_warp_back_follows_at_once() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    let mark1 = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_until(secs(6.0), "first warp lands", |s| {
        s.events_for(rad)
            .since(mark1)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    assert_eq!(s.view(rad).pos, DOTA_TWIN_GATES[0].exit);

    let nw_id = gate_id(&s, rad, 0);
    let mark2 = s.checkpoint();
    s.hero(rad).order(click(nw_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    s.wait_until(secs(6.0), "return warp lands immediately", |s| {
        s.events_for(rad)
            .since(mark2)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    assert_eq!(s.view(rad).pos, DOTA_TWIN_GATES[1].exit);
}

#[test]
fn a_stun_breaks_the_warp_off_and_gives_its_mana_back() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let from = s.view(rad).pos;
    let before_mana = s.view(rad).mana;
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    s.advance(secs(2.0));
    s.hero(rad).stun(rad, secs(0.4));
    s.wait_for_status_end(rad, StatusFlags::CHANNELLING, secs(0.5));

    assert!(
        s.view(rad).mana >= before_mana,
        "30 mana refunded on stun interrupt: {} vs {before_mana}",
        s.view(rad).mana
    );
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
    s.advance(secs(4.5));
    assert!(
        !s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    );
    assert_eq!(s.view(rad).pos, from);
}

#[test]
fn a_root_breaks_the_warp_off_and_a_rooted_unit_cannot_begin_one() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let before_mana = s.view(rad).mana;
    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    s.hero(rad).control(rad, ControlKind::Root, secs(2.0));
    s.wait_for_status_end(rad, StatusFlags::CHANNELLING, secs(0.5));
    assert!(
        s.view(rad).mana >= before_mana,
        "mana refunded when root interrupts Twin Gate warp"
    );

    s.hero(rad)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::Disabled);
    let left_mana = s.view(rad).mana;
    s.advance(secs(1.0));
    assert!(!s.view(rad).has_status(StatusFlags::CHANNELLING));
    assert!(s.view(rad).mana >= left_mana);
}

#[test]
fn damage_does_not_break_the_warp() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));

    let full_hp = s.view(rad).hp;
    s.hero(rad).damage(150, bota_proto::DamageKind::Physical);
    s.advance(secs(1.0));
    assert!(s.view(rad).hp < full_hp, "damage landed");
    assert!(
        s.view(rad).has_status(StatusFlags::CHANNELLING),
        "channel unbroken"
    );

    s.wait_until(secs(4.5), "warp completes despite taking damage", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    assert_eq!(s.view(rad).pos, DOTA_TWIN_GATES[0].exit);
}

#[test]
fn a_courier_warps_for_nothing() {
    let (mut s, seats) = gates_match(vec![SeatSpec::radiant(HeroId::SHADOW_FIEND)]);
    let rad = seats[0];
    let courier = s.courier(rad).expect("Radiant courier");
    s.unit(courier).at(before_gate(1));
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.unit(courier).order(click(se_id));
    s.wait_until(secs(1.0), "courier begins warp channel", |s| {
        s.unit_view(courier).has_status(StatusFlags::CHANNELLING)
    });
    s.wait_until(secs(5.5), "courier lands at far gate", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    assert_eq!(s.unit_view(courier).pos, DOTA_TWIN_GATES[0].exit);
}

#[test]
fn queued_orders_run_on_after_the_warp() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    let onward = DOTA_TWIN_GATES[0].exit + Vec2::from_ints(400, 0);
    s.hero(rad).order(click(se_id));
    s.hero(rad).order_queued(Order::Move {
        target: Target::Pos(onward),
    });
    s.wait_until(secs(10.0), "hero warps and walks queued move", |s| {
        s.view(rad).pos.within(onward, rules::units(50))
    });
}

#[test]
fn the_glow_shows_only_to_a_side_that_sees_the_gate_and_the_landing_only_to_who_sees_it() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SHADOW_FIEND),
    ]);
    let (rad, dire) = (seats[0], seats[1]);
    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    s.advance(secs(0.1));

    assert!(gate_glows_full(&s, 0) && gate_glows_full(&s, 1));
    assert!(gate_glows_for(&s, rad, 1), "caster sees own gate glow");
    assert!(
        !gate_glows_for(&s, rad, 0),
        "caster does not see far gate glow"
    );
    assert!(
        !gate_glows_for(&s, dire, 0) && !gate_glows_for(&s, dire, 1),
        "fogged Dire sees neither gate glow"
    );

    // Dire moves beside the north-west gate -> sees its glow.
    s.hero(dire)
        .at(DOTA_TWIN_GATES[0].at + Vec2::from_ints(300, -300));
    s.advance(secs(0.1));
    assert!(gate_glows_for(&s, dire, 0), "Dire sees exit gate glow");
    assert!(!gate_glows_for(&s, dire, 1));

    let mark = s.checkpoint();
    s.wait_until(secs(5.5), "warp lands beside Dire", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    let rad_unit = s
        .events_for(rad)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::GateWarped { unit, .. } => unit,
            _ => None,
        });
    let dire_unit = s
        .events_for(dire)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::GateWarped { unit, .. } => unit,
            _ => None,
        });
    assert_eq!(rad_unit, s.entity_of(rad, rad));
    assert_eq!(dire_unit, s.entity_of(dire, rad));
}

#[test]
fn a_side_that_sees_neither_gate_nor_the_unit_is_not_told_of_the_warp() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SHADOW_FIEND),
    ]);
    let (rad, dire) = (seats[0], seats[1]);
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_until(secs(6.0), "warp lands", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    assert!(
        !s.events_for(dire)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. })),
        "fogged Dire hears no GateWarped"
    );
    assert!(
        !s.events_for(dire).since(mark).all().any(|e| matches!(
            e.kind,
            EventKind::AbilityCast { ability, .. } if ability == AbilityId::TWIN_GATE_WARP
        )),
        "fogged Dire hears no TWIN_GATE_WARP AbilityCast"
    );
}

#[test]
fn a_side_by_the_exit_sees_its_gate_glow_through_the_whole_channel_but_not_who_channels() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SHADOW_FIEND)
            .at(DOTA_TWIN_GATES[0].exit + Vec2::from_ints(250, -150)),
    ]);
    let (rad, dire) = (seats[0], seats[1]);
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));

    let checked_steps = RefCell::new(0usize);
    s.wait_until(secs(5.5), "warp lands at exit", |s| {
        let landed = s
            .events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }));
        if !landed {
            assert!(gate_glows_for(s, dire, 0), "exit gate glows during channel");
            assert!(!gate_glows_for(s, dire, 1), "far entry gate is unseen");
            assert!(
                s.entity_of(dire, rad).is_none(),
                "channeling hero stays unseen while at far gate"
            );
            *checked_steps.borrow_mut() += 1;
        }
        landed
    });
    assert!(*checked_steps.borrow() > 0);
    assert!(!gate_glows_for(&s, dire, 0), "dark once landed");
    assert!(s.entity_of(dire, rad).is_some(), "caster seen emerging");
    let told = s
        .events_for(dire)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::GateWarped { unit, .. } => unit,
            _ => None,
        });
    assert_eq!(told, s.entity_of(dire, rad));
}

#[test]
fn a_click_on_a_gate_is_refused_to_a_stunned_or_rooted_hero_and_never_warps_it_later() {
    for disable in [ControlKind::Stun, ControlKind::Root] {
        let (mut s, seats) = gates_match(vec![
            SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        ]);
        let rad = seats[0];
        let se_id = gate_id(&s, rad, 1);
        s.hero(rad).control(rad, disable, secs(0.5));
        let mark = s.checkpoint();
        s.hero(rad)
            .try_order(click(se_id))
            .expect_rejected(RejectReason::Disabled);
        s.advance(secs(5.0));
        assert!(
            !s.events_for(rad)
                .since(mark)
                .all()
                .any(|e| matches!(e.kind, EventKind::GateWarped { .. })),
            "{disable:?}: refused click never warps once disable lifts"
        );
        assert!(!s.view(rad).has_status(StatusFlags::CHANNELLING));
    }
}

#[test]
fn a_click_on_a_watcher_is_refused_to_a_stunned_hero() {
    let watcher_pos = map_of(DOTA_ID).watchers[4];
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(watcher_pos + Vec2::from_ints(100, 0)),
    ]);
    let rad = seats[0];
    let wid = s
        .view_of(rad)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .expect("Watcher")
        .id;
    s.hero(rad).stun(rad, secs(0.5));
    s.hero(rad)
        .try_order(click(wid))
        .expect_rejected(RejectReason::Disabled);
}

#[test]
fn a_hero_short_of_mana_is_refused_at_the_click() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).set_pools(100, 1);
    assert!(s.view(rad).mana < WARP_MANA);
    s.hero(rad)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::NotEnoughMana);
}

#[test]
fn an_illusion_ordered_to_a_gate_is_refused_and_never_warps() {
    let (mut s, [rad]) = TestServer::builder()
        .no_creeps()
        .with_spectator()
        .day()
        .seats([SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1))])
        .build();
    s.start_game();
    s.spawn_rune(RuneKind::Illusion, before_gate(1));
    let rune_pos = s
        .full_view()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Illusion)
        .expect("Illusion rune spawned")
        .pos;
    s.hero(rad).at(rune_pos + Vec2::from_ints(40, 0));
    let rad_rune = s
        .view_of(rad)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Illusion && r.pos == rune_pos)
        .expect("Illusion rune visible")
        .id;
    s.hero(rad).take(rad_rune);
    s.wait_until(secs(2.0), "Illusion rune spawns illusions", |s| {
        s.find_units(rad, |u| u.kind == UnitKind::Hero && u.id != s.view(rad).id)
            .len()
            >= 2
    });
    let illusion = s.find_units(rad, |u| u.kind == UnitKind::Hero && u.id != s.view(rad).id)[0];
    s.unit(illusion).at(before_gate(1));
    let se_id = gate_id(&s, rad, 1);
    s.unit(illusion)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::NotCastable);
}

#[test]
fn a_warp_begins_only_within_reach_of_a_standing_gate_for_a_living_caster() {
    let far = DOTA_TWIN_GATES[1].exit + Vec2::from_ints(-400, 400);
    let (mut s, seats) = gates_match(vec![SeatSpec::radiant(HeroId::SHADOW_FIEND).at(far)]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).order(click(se_id));
    s.advance(secs(0.3));
    assert!(
        !s.view(rad).has_status(StatusFlags::CHANNELLING),
        "out of reach: must walk in first before channeling"
    );
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(4.0));
}

#[test]
fn a_caster_dying_mid_channel_puts_the_gates_out_and_lands_nowhere() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SHADOW_FIEND),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    s.hero(rad).destroy(Target::None);
    s.wait_for_death(rad, secs(1.0));
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
    s.advance(secs(4.5));
    assert!(
        !s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    );
}

#[test]
fn two_warps_through_one_gate_keep_it_lit_until_both_end() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SHADOW_FIEND).at(DOTA_TWIN_GATES[1].at + Vec2::from_ints(150, -120)),
    ]);
    let (rad, dire) = (seats[0], seats[1]);
    let rad_se = gate_id(&s, rad, 1);
    let dire_se = gate_id(&s, dire, 1);
    s.hero(rad).order(click(rad_se));
    s.hero(dire).order(click(dire_se));
    s.wait_until(secs(1.5), "both heroes channel warp", |s| {
        s.view(rad).has_status(StatusFlags::CHANNELLING)
            && s.view(dire).has_status(StatusFlags::CHANNELLING)
    });

    // Interrupt first hero: gate stays lit while second continues.
    s.hero(rad).stun(rad, secs(0.4));
    s.wait_for_status_end(rad, StatusFlags::CHANNELLING, secs(0.5));
    assert!(gate_glows_full(&s, 1), "second warp keeps gate lit");

    let mark = s.checkpoint();
    s.wait_until(secs(5.5), "second hero finishes warp", |s| {
        s.events_for(dire)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    let warped_unit = s
        .events_for(dire)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::GateWarped { unit, .. } => unit,
            _ => None,
        });
    assert_eq!(warped_unit, s.entity_of(dire, dire));
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
}

#[test]
fn a_caster_dead_before_its_warp_begins_never_begins_it() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(DOTA_TWIN_GATES[1].at + Vec2::from_ints(0, -600)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.advance(secs(0.1));
    s.hero(rad).destroy(Target::None);
    s.wait_for_death(rad, secs(1.0));
    assert!(!gate_glows_full(&s, 0) && !gate_glows_full(&s, 1));
    s.advance(secs(5.0));
    assert!(
        !s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    );
}

#[test]
fn a_caster_dead_before_its_lamp_begins_never_lights_the_watcher() {
    let watcher_pos = map_of(DOTA_ID).watchers[4];
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(watcher_pos + Vec2::from_ints(600, 0)),
    ]);
    let rad = seats[0];
    let wid = s
        .view_of(rad)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Watcher && u.pos == watcher_pos)
        .expect("Watcher")
        .id;
    let mark = s.checkpoint();
    s.hero(rad).order(click(wid));
    s.advance(secs(0.1));
    s.hero(rad).destroy(Target::None);
    s.wait_for_death(rad, secs(1.0));
    s.advance(secs(2.0));
    assert!(
        !s.events_for(rad).since(mark).all().any(|e| matches!(
            e.kind,
            EventKind::AbilityCast { ability, .. } if ability == AbilityId::LAMP_USE
        )),
        "dead hero casts no lamp interaction"
    );
}

#[test]
fn a_refused_click_is_told_back_and_leaves_nothing_pending() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).stun(rad, secs(0.5));
    s.hero(rad)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::Disabled);
    s.advance(secs(1.0));
    assert!(
        !s.view(rad).has_status(StatusFlags::CHANNELLING),
        "nothing starts once stun lifts"
    );
}

#[test]
fn a_second_click_on_the_gate_leaves_the_warp_running() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    let began = s.game_time();
    s.advance(secs(2.0));

    // Clicking the gate again mid-channel must not restart or cancel it.
    s.hero(rad).order(click(se_id));
    assert!(s.view(rad).has_status(StatusFlags::CHANNELLING));
    s.wait_until(secs(3.0), "warp finishes on original timer", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    let total = s.game_time() - began;
    assert!(
        total <= secs(4.2),
        "second click did not reset channel duration: {total:?}"
    );
}

#[test]
fn objective_channels_charge_no_enemy_magic_stick() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SHADOW_FIEND)
            .at(DOTA_TWIN_GATES[1].at + Vec2::from_ints(400, -300))
            .item(ItemId::MAGIC_STICK),
    ]);
    let (rad, dire) = (seats[0], seats[1]);
    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    s.advance(secs(0.2));
    let charges = s
        .view(dire)
        .items
        .iter()
        .flatten()
        .find(|i| i.id == ItemId::MAGIC_STICK)
        .expect("Magic Stick")
        .charges;
    assert_eq!(
        charges,
        Some(0),
        "Twin Gate channel grants no Magic Stick charge"
    );
}

#[test]
fn a_click_taken_before_a_stun_waits_for_it_to_lift() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(DOTA_TWIN_GATES[1].exit + Vec2::from_ints(-400, 400)),
    ]);
    let rad = seats[0];
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.hero(rad).stun(rad, secs(0.7));
    s.wait_for_status_end(rad, StatusFlags::STUNNED, secs(1.2));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(4.0));
    s.wait_until(secs(5.5), "warp lands after walking in post-stun", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
}

#[test]
fn the_warp_channelled_is_told_with_the_unit() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SHADOW_FIEND),
    ]);
    let rad = seats[0];
    assert_eq!(s.view(rad).channel, None);
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    assert_eq!(
        s.view(rad).channel.map(|c| c.ability),
        Some(AbilityId::TWIN_GATE_WARP)
    );
    let spec_channel = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .expect("Radiant hero in spectator view")
        .channel
        .map(|c| c.ability);
    assert_eq!(spec_channel, Some(AbilityId::TWIN_GATE_WARP));
    s.wait_until(secs(5.5), "warp finishes", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    assert_eq!(s.view(rad).channel, None);
}

#[test]
fn an_illusion_in_sight_tells_the_other_side_nothing_of_its_heros_warp() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(before_gate(1))
            .item(ItemId::MANTA),
        SeatSpec::dire(HeroId::SHADOW_FIEND),
    ]);
    let (rad, dire) = (seats[0], seats[1]);
    s.hero(rad)
        .use_item(ItemId::MANTA)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        s.find_units(rad, |u| u.kind == UnitKind::Hero && u.id != s.view(rad).id)
            .len()
            >= 2
    });
    let illusion = s.find_units(rad, |u| u.kind == UnitKind::Hero && u.id != s.view(rad).id)[0];
    // Teleport one illusion beside Dire at Dire's fountain; keep real hero warping in fog.
    let beside_dire = s.view(dire).pos + Vec2::from_ints(-200, 0);
    s.unit(illusion).at(beside_dire);

    let se_id = gate_id(&s, rad, 1);
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    s.advance(secs(0.1));

    let dire_view = s.view_of(dire);
    let rad_in_dire_view: Vec<_> = dire_view
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .collect();
    assert_eq!(rad_in_dire_view.len(), 1, "Dire sees only the illusion");
    assert_eq!(
        rad_in_dire_view[0].channel, None,
        "illusion never leaks real hero's fogged Twin Gate channel"
    );
}

#[test]
fn manta_and_mirror_image_illusions_cannot_channel_twin_gate() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND)
            .at(before_gate(1))
            .item(ItemId::MANTA),
        SeatSpec::radiant(HeroId::NAGA_SIREN)
            .at(before_gate(1) + Vec2::from_ints(80, 0))
            .level(7)
            .max_abilities(),
    ]);
    let (sf, naga) = (seats[0], seats[1]);

    s.hero(sf)
        .use_item(ItemId::MANTA)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Manta illusions appear", |s| {
        !s.find_units(sf, |u| {
            u.kind == UnitKind::Hero
                && u.id != s.view(sf).id
                && u.owner == Some(bota_proto::SlotId(0))
        })
        .is_empty()
    });
    let manta_ill = s.find_units(sf, |u| {
        u.kind == UnitKind::Hero && u.id != s.view(sf).id && u.owner == Some(bota_proto::SlotId(0))
    })[0];
    s.unit(manta_ill).at(before_gate(1));
    let sf_se = gate_id(&s, sf, 1);
    s.unit(manta_ill)
        .try_order(click(sf_se))
        .expect_rejected(RejectReason::NotCastable);
    assert!(!s.unit_view(manta_ill).has_status(StatusFlags::CHANNELLING));

    s.hero(naga)
        .cast(AbilityId::MIRROR_IMAGE)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.5), "Mirror Image illusions appear", |s| {
        !s.find_units(naga, |u| {
            u.kind == UnitKind::Hero
                && u.id != s.view(naga).id
                && u.owner == Some(bota_proto::SlotId(1))
        })
        .is_empty()
    });
    let mirror_ill = s.find_units(naga, |u| {
        u.kind == UnitKind::Hero
            && u.id != s.view(naga).id
            && u.owner == Some(bota_proto::SlotId(1))
    })[0];
    s.unit(mirror_ill).at(before_gate(1));
    let naga_se = gate_id(&s, naga, 1);
    s.unit(mirror_ill)
        .try_order(click(naga_se))
        .expect_rejected(RejectReason::NotCastable);
    assert!(!s.unit_view(mirror_ill).has_status(StatusFlags::CHANNELLING));
}

#[test]
fn silence_allows_a_gate_channel_and_leash_interrupts_it() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SLARK)
            .at(before_gate(1) + Vec2::from_ints(200, 0))
            .level(7)
            .max_abilities(),
    ]);
    let (rad, slark) = (seats[0], seats[1]);
    let se_id = gate_id(&s, rad, 1);

    // Silence permits starting a Twin Gate channel.
    s.hero(rad).control(rad, ControlKind::Silence, secs(6.0));
    assert!(s.view(rad).has_status(StatusFlags::SILENCED));
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));

    // Slark Pounce leashes Radiant -> interrupts channel and prevents re-clicking while leashed.
    s.hero(slark).face_toward(rad);
    s.hero(slark)
        .cast(AbilityId::POUNCE)
        .until_cast_within(secs(1.0));
    s.wait_for_effect(rad, EffectId::POUNCE_LEASH, secs(1.5));
    assert!(
        !s.view(rad).has_status(StatusFlags::CHANNELLING),
        "leash interrupts Twin Gate warp"
    );
    s.hero(rad)
        .try_order(click(se_id))
        .expect_rejected(RejectReason::Disabled);
}

#[test]
fn twin_gate_preserves_incoming_projectiles_across_warp() {
    let (mut s, seats) = gates_match(vec![
        SeatSpec::radiant(HeroId::SHADOW_FIEND).at(before_gate(1)),
        SeatSpec::dire(HeroId::SVEN)
            .at(before_gate(1) + Vec2::from_ints(-450, 0))
            .level(7)
            .max_abilities(),
    ]);
    s.all_vision(true);
    let (rad, sven) = (seats[0], seats[1]);
    let se_id = gate_id(&s, rad, 1);
    let mark = s.checkpoint();
    s.hero(rad).order(click(se_id));
    s.wait_for_status(rad, StatusFlags::CHANNELLING, secs(1.0));
    // Launch Sven's Storm Bolt ~0.6s before warp completes so the tracking projectile is in flight
    // at the instant the hero lands at the north-west gate.
    s.advance(secs(3.4));
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, rad)
        .until_launched_within(secs(0.5));
    s.wait_until(secs(1.0), "warp lands while Storm Bolt is in flight", |s| {
        s.events_for(rad)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::GateWarped { .. }))
    });
    assert!(
        s.view(rad)
            .pos
            .within(DOTA_TWIN_GATES[0].at, Fixed::from_int(500)),
        "hero warped to north-west gate"
    );
    let rad_full_id = s
        .full_view()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Hero && u.team == Team::Radiant)
        .expect("Radiant hero in spectator view")
        .id;
    assert!(
        s.full_view()
            .projectiles
            .iter()
            .any(|p| p.target == Some(rad_full_id)),
        "Twin Gate warp must not disjoint incoming tracking projectiles"
    );
}

#[test]
fn twin_gate_channel_cancels_when_displaced_beyond_500u() {
    use bota_proto::{Fixed, HeroId, UnitKind, Vec2};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, ms, secs};
    // OBJ-08: Twin Gate channel cancels when Force Staff displaces unit > 500u from gate.
    let (mut srv8, [axe8, cm8, _]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(-180, 0))
                .item(item("item_force_staff")),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_EAST),
        ])
        .build();
    srv8.start_game();
    let gate = srv8
        .find_unit(axe8, |u| u.kind == UnitKind::TwinGate)
        .unwrap();
    let gate_pos = srv8.unit_view(gate).pos;
    srv8.hero(axe8).at(gate_pos + Vec2::from_ints(0, -160));
    srv8.hero(cm8).at(gate_pos + Vec2::from_ints(0, -260));
    srv8.hero(axe8)
        .face_toward(gate_pos + Vec2::from_ints(0, -600));
    srv8.hero(axe8).attack(gate);
    srv8.wait_until(secs(1.0), "Axe channels Twin Gate", |s| {
        s.view(axe8).channel.is_some()
    });
    // Force Staff pushes Axe south (away from gate) > 500u stop_distance.
    srv8.hero(axe8)
        .face_toward(gate_pos + Vec2::from_ints(0, -1000));
    srv8.hero(cm8).use_item_on(item("item_force_staff"), axe8);
    srv8.wait_until(secs(1.5), "Axe pushed > 500u from Twin Gate", |s| {
        !s.view(axe8).pos.within(gate_pos, Fixed::from_int(500))
    });
    srv8.advance(ms(100));
    assert!(
        srv8.view(axe8).channel.is_none(),
        "OBJ-08: Twin Gate channel must cancel once displaced > 500u"
    );
}
