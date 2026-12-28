//! Protocol-only E2E + replay-parity tests for unit-level view contracts:
//! `activity`, `alternate_actions`, `barriers`, `buff_sources_and_courier_roles`,
//! `deny_eligibility`, `effective_controls`, and `toggles`.

use dotaoss_client_sdk::courier::CourierCommand;
use dotaoss_core::{
    AlternateAction as Aa, CourierAbilityRole as Car, DOTA_ID, ITEM_DEBUFF_IMMUNITY_EFFECT,
    UNHOLY_RAMP_TICKS, item_def, map_of, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, ActionPhase, ActivityFlags as Af, ActivityView, Aim,
    BarrierKind as Bk, ControlKind as Ck, DamageKind, DenyEligibility as De, EffectId as Ef, Fixed,
    HeroId, Inflictor, ItemId, MapRuleSource as Mrs, ModifierSpec, ObjectiveKind, ObjectiveSet,
    Order, RulePreset, RuneKind, StatusFlags as Sf, Target, Team, UnitKind as Uk, UnitView, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, SeatedBuilder, TestServer, UnitHandle,
    arena_east, item, neutral_tier_of, offset,
};

fn replay_arena<const N: usize>(seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::arena(seats).with_replay_parity()
}

fn assert_inflictor(unit: &UnitView, id: Ef, want: Inflictor) {
    let got = unit
        .effects
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.inflictor);
    assert_eq!(got, Some(want), "{id:?}");
}

fn assert_hero_inf(s: &TestServer, seat: SeatHandle, id: Ef, want: Inflictor) {
    assert_inflictor(s.view(seat).as_view(), id, want);
}

fn assert_unit_inf(s: &TestServer, u: UnitHandle, id: Ef, want: Inflictor) {
    assert_inflictor(s.unit_view(u).as_view(), id, want);
}

fn assert_own_deny(s: &TestServer, dire: SeatHandle, u: UnitHandle, want: Option<De>) {
    assert_eq!(
        (
            s.unit_view(u).deny().cloned(),
            s.try_unit_view_for(dire, u).unwrap().deny().cloned()
        ),
        (want, None)
    );
}

fn assert_both_stun(s: &TestServer, own: SeatHandle, foe: SeatHandle, ctrl: u32, stunned: bool) {
    for viewer in [own, foe] {
        let u = s.seen_hero(viewer, foe);
        assert_eq!(
            (
                u.effect(Ef::STUNNED).unwrap().effective_controls,
                u.is_stunned()
            ),
            (ctrl, stunned)
        );
    }
}

fn assert_each_barrier_has_its_effect(unit: &UnitView, ctx: &str) {
    for b in &unit.barriers {
        if let Some(ef) = b.effect {
            assert!(
                unit.effects.iter().any(|e| e.id == ef),
                "{ctx}: barrier {ef:?} without effect"
            );
        }
        assert!(b.remaining > 0 && b.maximum >= b.remaining, "{ctx}: {b:?}");
    }
}

#[test]
fn activity_move_speed_classes_and_haste_match_replay() {
    let (mut s, [cm, foe]) = replay_arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).level(18),
        Seat::dire(HeroId::AXE).east(1200).level(18),
    ])
    .preset(RulePreset::SoloMid)
    .day()
    .build();

    let mark = s.checkpoint();
    let base = s.view(cm).activity;
    assert_eq!(
        (base.modifiers.bits, base.rate_bp),
        (Af::WALK, ActivityView::NOMINAL_RATE_BP)
    );
    assert_eq!(s.seen_hero(foe, cm).activity, base);

    // Boots (+45 -> 325 >= 320): "run" tier; +BoT (+90 -> 370 >= 345): "run_fast" tier.
    s.hero(cm).item(ItemId::BOOTS);
    let run_act = s.view(cm).activity;
    assert_eq!(
        (run_act.modifiers.bits, s.seen_hero(foe, cm).activity),
        (0, run_act)
    );

    s.hero(cm).item("item_travel_boots");
    let fast_act = s.view(cm).activity;
    assert_eq!(
        (fast_act.modifiers.bits, s.seen_hero(foe, cm).activity),
        (Af::RUN_FAST, fast_act)
    );

    // Haste Rune sets HASTE (overrides RUN_FAST); dropping to 20% HP adds no INJURED bit.
    s.grant_rune(cm, RuneKind::Haste);
    s.hero(cm).set_pools(20, 100);
    let hasted = s.view(cm).activity;
    assert!(hasted.modifiers.bits == Af::HASTE && hasted.rate_bp > 19_000);
    assert_eq!(s.seen_hero(foe, cm).activity, hasted);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn activity_rates_scale_attack_speed_and_hold_nominal_during_cast_point() {
    let (mut s, [pudge, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(18).learn(Ab::MEAT_HOOK, 1),
        Seat::dire(HeroId::AXE).east(300).level(18),
    ])
    .day()
    .build();
    let spec = ModifierSpec {
        move_speed: 14_000,
        attack_speed: 150,
        ..ModifierSpec::NOMINAL
    };
    s.hero(pudge).apply_modifier(pudge, spec, 30.s());
    let p_act = s.view(pudge).activity;
    // +40% movement speed (14000 bp of the base) runs the activity at 140%: 14000 bp.
    assert!(p_act.modifiers.bits == 0 && p_act.rate_bp == 14_000);

    s.hero(pudge).attack(axe);
    s.wait_until(3.s(), "Pudge enters attack phase", |s| {
        matches!(
            s.view(pudge).action.map(|p| p.phase),
            Some(ActionPhase::AttackWindup | ActionPhase::AttackBackswing)
        )
    });
    let atk_view = s.view(pudge);
    assert!(atk_view.attack_speed >= Fixed::from_int(250) && atk_view.activity.rate_bp >= 25_000);
    assert_eq!(s.seen_hero(axe, pudge).activity, atk_view.activity);

    let aim = s.view(axe).pos;
    s.hero(pudge).cast_on(Ab::MEAT_HOOK, aim);
    s.wait_until(2.s(), "Pudge enters CastPoint", |s| {
        s.view(pudge).action.map(|p| p.phase) == Some(ActionPhase::CastPoint)
    });
    assert_eq!(
        (
            s.view(pudge).activity.rate_bp,
            s.seen_hero(axe, pudge).activity.rate_bp
        ),
        (ActivityView::NOMINAL_RATE_BP, ActivityView::NOMINAL_RATE_BP)
    );
}

#[test]
fn activity_flying_flag_for_firefly_and_courier_but_not_spectral_dagger() {
    let (mut s, [spec, bat, foe]) = replay_arena([
        Seat::rad(HeroId::SPECTRE)
            .level(18)
            .learn(Ab::SPECTRAL_DAGGER, 1),
        Seat::rad(HeroId::BATRIDER)
            .offset(0, 200)
            .level(18)
            .learn(Ab::FIREFLY, 1),
        Seat::dire(HeroId::AXE).at(ARENA_EAST).level(18),
    ])
    .day()
    .build();
    let mark = s.checkpoint();
    s.hero(spec)
        .cast_on(Ab::SPECTRAL_DAGGER, ARENA_EAST)
        .until_cast();
    s.wait_status(spec, Sf::FLYING_MOVEMENT);
    assert_eq!(s.view(spec).activity.modifiers.bits & Af::FLYING, 0);

    s.hero(bat).cast(Ab::FIREFLY).until_cast();
    let bat_u = s.view(bat);
    assert_ne!(bat_u.statuses.bits & Sf::FLYING_MOVEMENT, 0);
    assert_ne!(bat_u.activity.modifiers.bits & Af::FLYING, 0);
    assert_eq!(s.seen_hero(foe, bat).activity, bat_u.activity);
    let cour = s.courier_unit(bat);
    assert_ne!(s.unit_view(cour).activity.modifiers.bits & Af::FLYING, 0);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn activity_fog_redaction_matches_replay() {
    let (mut s, [own, foe]) = replay_arena([
        Seat::rad(HeroId::PUDGE).at(Vec2::from_ints(4500, 4500)),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(12000, 12000)),
    ])
    .with_fog()
    .build();
    let mark = s.checkpoint();
    s.grant_rune(own, RuneKind::Haste);
    assert_ne!(s.view(own).activity.modifiers.bits & Af::HASTE, 0);
    assert!(!s.can_see(foe, own));
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn alternate_actions_unstable_concoction_visibility_public_enabled_private() {
    let (mut s, [alch, foe]) = replay_arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(18)
            .learn(Ab::UNSTABLE_CONCOCTION, 1),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .build();
    let mark = s.checkpoint();
    let (brew, throw) = (Ab::UNSTABLE_CONCOCTION, Ab::UNSTABLE_CONCOCTION_THROW);
    let (own_u, foe_u) = (s.view(alch), s.seen_hero(foe, alch));
    let own_b = own_u.ability(brew);
    assert_eq!(
        (
            own_u.ability_visible(own_b),
            own_b.enabled(),
            own_u.try_ability(throw).is_some(),
        ),
        (true, Some(true), false)
    );
    let foe_b = foe_u.ability(brew);
    assert_eq!(
        (
            foe_u.ability_visible(foe_b),
            foe_b.enabled(),
            foe_u.try_ability(throw).is_some(),
        ),
        (true, None, false)
    );

    s.hero(alch).cast(brew).until_cast();
    let (own_u, foe_u) = (s.view(alch), s.seen_hero(foe, alch));
    let own_t = own_u.ability(throw);
    assert_eq!(
        (
            own_u.try_ability(brew).is_some(),
            own_u.ability_visible(own_t),
            own_t.enabled(),
            own_u.visible_abilities().count(),
        ),
        (false, true, Some(true), 4)
    );
    let foe_b = foe_u.ability(brew);
    assert_eq!(
        (
            foe_u.ability_visible(foe_b),
            foe_b.enabled(),
            foe_u.try_ability(throw).is_some(),
            foe_u.visible_abilities().count(),
        ),
        (true, None, false, 4)
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn alternate_actions_named_abilities_redacted_for_enemies_and_replay() {
    for (hero, ab, expected) in [
        (HeroId::ABYSSAL_UNDERLORD, Ab::DARK_PORTAL, Aa::Fountain),
        (HeroId::STORM_SPIRIT, Ab::STATIC_REMNANT, Aa::NoneTarget),
        (HeroId::WRAITH_KING, Ab::REINCARNATION, Aa::SelfUnit),
        (HeroId::VISAGE, Ab::STONE_FORM_SELF_CAST, Aa::ToggleAuto),
    ] {
        let mut spec = Seat::rad(hero).level(18);
        if hero != HeroId::VISAGE {
            spec = spec.learn(ab, 1);
        }
        let (mut s, [own, en]) = replay_arena([spec, Seat::dire(HeroId::AXE)]).build();
        let m = s.checkpoint();
        s.advance(50.ms());
        let own_view = s.view_of(own);
        let own_unit = s.view(own);
        let own_ab = own_unit.ability(ab);
        assert_eq!(
            (
                dotaoss_core::unit_ability_alternate_action(
                    own_view.as_view(),
                    own_unit.as_view(),
                    own_ab
                ),
                own_unit.ability_visible(own_ab)
            ),
            (Some(expected), true)
        );
        let en_ab = s.seen_hero(en, own).ability(ab);
        assert_eq!(en_ab.enabled(), None);
        s.assert_all_replay_parity_since(m);
    }
}

#[test]
fn alternate_actions_item_overrides_and_aim_redacted_for_enemies() {
    let (mut s, [clock, axe]) = replay_arena([
        Seat::rad(HeroId::RATTLETRAP).items([
            ItemId::CHAINMAIL,
            ItemId::WARD_DISPENSER,
            ItemId::BLINK_DAGGER,
            ItemId::GLIMMER_CAPE,
            ItemId::DAGON,
        ]),
        Seat::dire(HeroId::AXE).item(ItemId::CHAINMAIL),
    ])
    .build();
    let mark = s.checkpoint();
    s.advance(50.ms());
    let own_c = s.view(clock);
    assert_eq!(
        (
            own_c.item(ItemId::CHAINMAIL).aim,
            dotaoss_core::item_view_alternate_action(own_c.item(ItemId::CHAINMAIL))
        ),
        (Some(Aim::Unit), Some(Aa::SelfUnit))
    );
    for (it, want) in [
        (ItemId::WARD_DISPENSER, Some(Aa::SwitchMode)),
        (ItemId::BLINK_DAGGER, Some(Aa::Fountain)),
        (ItemId::GLIMMER_CAPE, Some(Aa::SelfUnit)),
        (ItemId::DAGON, None),
    ] {
        assert_eq!(
            dotaoss_core::item_view_alternate_action(own_c.item(it)),
            want,
            "{it:?}"
        );
    }
    assert_eq!(
        dotaoss_core::item_view_alternate_action(&own_c.town_portal.unwrap()),
        Some(Aa::Fountain)
    );
    let axe_cm = s.view(axe).item(ItemId::CHAINMAIL);
    assert_eq!(
        (axe_cm.aim, dotaoss_core::item_view_alternate_action(axe_cm)),
        (None, None)
    );
    let foe_c = s.seen_hero(axe, clock);
    assert_eq!(foe_c.item(ItemId::CHAINMAIL).aim, None);
    assert_eq!(
        dotaoss_core::item_view_alternate_action(foe_c.item(ItemId::CHAINMAIL)),
        None
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn alternate_actions_puck_ethereal_jaunt_tracks_orb_flight_privately() {
    let (mut s, [puck, en]) =
        replay_arena([Seat::rad(HeroId::PUCK).level(6), Seat::dire(HeroId::AXE)]).build();
    let enab = |s: &TestServer| {
        (
            s.view(puck).ability(Ab::ILLUSORY_ORB).enabled(),
            s.view(puck).ability(Ab::ETHEREAL_JAUNT).enabled(),
        )
    };
    assert_eq!(enab(&s), (Some(false), Some(false)));
    s.hero(puck).learn(Ab::ILLUSORY_ORB, 1);
    assert_eq!(enab(&s), (Some(true), Some(false)));
    let mark = s.checkpoint();
    s.hero(puck)
        .cast_on(Ab::ILLUSORY_ORB, arena_east(1200))
        .until_cast();
    s.wait_until(2.s(), "Ethereal Jaunt enables", |s| {
        s.view(puck).ability(Ab::ETHEREAL_JAUNT).enabled() == Some(true)
    });
    assert_eq!(
        s.seen_hero(en, puck).ability(Ab::ETHEREAL_JAUNT).enabled(),
        None
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn barriers_typed_consumption_and_replay_parity() {
    let (pipe, pavise) = (item("item_pipe"), item("item_pavise"));
    let pipe_size = item_def(pipe).unwrap().value_int("barrier_block") as u32;
    let (mut s, [own, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(18),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(18)
            .items([pavise, pipe]),
    ])
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.hero(foe).use_item_on(pavise, foe).until_cast();
    s.hero(foe).use_item(pipe).until_cast();
    s.grant_rune(foe, RuneKind::Shield);
    assert_eq!(s.view(foe).barriers.len(), 3);

    for viewer in [own, foe] {
        let u = s.seen_hero(viewer, foe);
        assert_eq!(u.barriers.len(), 3);
        assert!(
            u.barriers
                .iter()
                .any(|b| b.kind == Bk::Physical && b.inflictor == Some(Inflictor::Item(pavise)))
        );
        assert!(u.barriers.iter().any(|b| {
            b.kind == Bk::Magical
                && b.remaining == pipe_size
                && b.maximum == pipe_size
                && b.inflictor == Some(Inflictor::Item(pipe))
        }));
        assert!(
            u.barriers
                .iter()
                .any(|b| b.kind == Bk::All && b.effect == Some(Ef::RUNE_SHIELD))
        );
        assert_each_barrier_has_its_effect(u.as_view(), "trio");
        assert!(s.seen_hero(viewer, own).barriers.is_empty());
    }

    let (all0, phys0) = (
        s.view(foe).barrier_of_kind(Bk::All),
        s.view(foe).barrier_of_kind(Bk::Physical),
    );
    s.hero(own).damage_on(foe, 100, DamageKind::Pure);
    assert_eq!(
        (
            s.view(foe).barrier_of_kind(Bk::All),
            s.view(foe).barrier_of_kind(Bk::Physical),
            s.view(foe).barrier_of_kind(Bk::Magical)
        ),
        (all0 - 100, phys0, pipe_size)
    );
    s.hero(own).damage_on(foe, 120, DamageKind::Magical);
    assert!(
        s.view(foe).barrier_of_kind(Bk::Magical) < pipe_size
            && s.view(foe).barrier_of_kind(Bk::All) == all0 - 100
    );
    s.hero(own).damage_on(foe, 700, DamageKind::Physical);
    assert!(
        s.view(foe).barrier_of_kind(Bk::Physical) == 0
            && s.view(foe).barrier_of_kind(Bk::All) < all0 - 100
            && s.view(foe).barrier_of_kind(Bk::Magical) > 0
    );
    assert_each_barrier_has_its_effect(s.view(foe).as_view(), "worn");
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn barriers_safety_bubble_is_own_side_only_in_live_and_replay() {
    let bubble = item("item_safety_bubble");
    let tier = neutral_tier_of(bubble).expect("Safety Bubble tier");
    let (mut s, [own, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE),
        Seat::dire(HeroId::AXE)
            .east(120)
            .neutral(tier, bubble, None),
    ])
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.wait_until(6.s(), "Safety Bubble charges full", |s| {
        s.view(foe)
            .barriers
            .iter()
            .any(|b| b.inflictor == Some(Inflictor::Item(bubble)) && b.remaining == b.maximum)
    });
    let sb = s.view(foe).barriers.clone();
    assert_eq!((sb.len(), sb[0].kind, sb[0].effect), (1, Bk::All, None));
    assert!(s.seen_hero(own, foe).barriers.is_empty());

    s.hero(own).damage_on(foe, 40, DamageKind::Pure);
    assert!(
        s.view(foe).barrier_total() < sb[0].maximum && s.seen_hero(own, foe).barriers.is_empty()
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn map_rule_buff_sources_item_forced_motion_inflictors_and_courier_roles_match_replay() {
    let (mut s, [rad, dire]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .with_replay_parity()
        .with_spectator()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Outposts))
        .seats([Seat::rad(HeroId::AXE), Seat::dire(HeroId::CRYSTAL_MAIDEN)])
        .build();

    let mark = s.checkpoint();
    s.wait_effect(rad, Ef::FOUNTAIN);
    let t1 = s.tower(rad, Team::Radiant, rules::RADIANT_TOWERS[0].0, 1);
    let t2 = s.tower(rad, Team::Radiant, rules::RADIANT_TOWERS[1].0, 2);
    let op_pos = map_of(DOTA_ID)
        .outposts
        .iter()
        .find(|o| o.home == Team::Radiant)
        .unwrap()
        .at;
    let op = s.require_unit(rad, |u| {
        u.kind == Uk::Outpost && u.pos.within(op_pos, Fixed::from_int(64))
    });

    assert_hero_inf(&s, rad, Ef::FOUNTAIN, Inflictor::MapRule(Mrs::FountainAura));
    assert_unit_inf(
        &s,
        t2,
        Ef::BACKDOOR_PROTECTION,
        Inflictor::MapRule(Mrs::BackdoorProtection),
    );
    assert_unit_inf(
        &s,
        op,
        Ef::CAPTURE_GUARD,
        Inflictor::MapRule(Mrs::OutpostGuard),
    );

    let t1_pos = s.unit_view(t1).pos;
    s.hero(rad).at(offset(t1_pos, 120, 0));
    s.hero(dire).at(offset(t1_pos, 500, 0));
    s.wait_effect(rad, Ef::GUARDED);
    assert_hero_inf(&s, rad, Ef::GUARDED, Inflictor::MapRule(Mrs::TowerGuard));
    s.hero(rad).refresh().glyph();
    assert_unit_inf(&s, t1, Ef::FORTIFIED, Inflictor::MapRule(Mrs::Fortified));

    let (bkb, force, euls) = (
        item("item_black_king_bar"),
        item("item_force_staff"),
        item("item_cyclone"),
    );
    s.hero(rad)
        .at(ARENA_WEST)
        .items(&[bkb, force, euls])
        .refresh();
    s.hero(dire).at(arena_east(300));
    s.hero(rad).use_item(bkb).until_cast();
    assert_hero_inf(&s, rad, ITEM_DEBUFF_IMMUNITY_EFFECT, Inflictor::Item(bkb));
    s.hero(rad).use_item_on(force, rad).until_cast();
    assert_eq!(
        s.view(rad).forced.unwrap().inflictor,
        Some(Inflictor::Item(force))
    );
    s.wait_forced_move_end(rad);
    s.hero(rad).use_item_on(euls, rad).until_cast();
    assert_hero_inf(&s, rad, Ef::CYCLONE, Inflictor::Item(euls));
    assert_eq!(
        s.view(rad).forced.unwrap().inflictor,
        Some(Inflictor::Item(euls))
    );

    assert!(
        s.view(rad)
            .abilities
            .iter()
            .all(|a| dotaoss_core::courier_ability_role(a.id).is_none())
    );
    let cour = s.courier_unit(rad);
    s.unit(cour).at(arena_east(200));
    let roles_of = |u: &UnitView| -> Vec<Car> {
        u.abilities
            .iter()
            .filter_map(|a| dotaoss_core::courier_ability_role(a.id))
            .collect()
    };
    let rad_roles = roles_of(s.unit_view(cour).as_view());
    for role in [
        Car::ReturnToBase,
        Car::TakeStash,
        Car::Deliver,
        Car::SpeedBurst,
        Car::Shield,
    ] {
        assert!(rad_roles.contains(&role));
    }
    let dire_cour = s
        .view_of(dire)
        .units()
        .find(|u| u.kind == Uk::Courier && u.team == Team::Radiant)
        .expect("Dire courier");
    assert_eq!(roles_of(dire_cour.as_view()), rad_roles);
    let deliver = CourierCommand::Deliver.order(s.session(rad)).unwrap();
    let slot = s
        .unit_view(cour)
        .abilities
        .iter()
        .position(|a| dotaoss_core::courier_ability_role(a.id) == Some(Car::Deliver))
        .unwrap() as u8;
    assert_eq!(
        (
            deliver.unit_selector(),
            deliver.unit_order().cloned().expect("unit order")
        ),
        (
            Some(s.unit_view(cour).id),
            Order::Cast {
                slot: AbilitySlot::new(slot).expect("slot"),
                target: Target::None
            }
        )
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn deny_eligibility_creeps_wards_and_towers_own_side_only() {
    let (mut s, [axe, dire]) = replay_arena([
        Seat::rad(HeroId::AXE).item(ItemId::OBSERVER_WARD),
        Seat::dire(HeroId::CRYSTAL_MAIDEN),
    ])
    .immortal_structures(false)
    .build();

    let mark = s.checkpoint();
    let creep = s.spawn_wave_creep_at(axe, false, arena_east(120));
    let c_max = s.unit_view(creep).max_hp;
    assert_eq!(s.unit_view(creep).deny(), None);
    s.hero(axe)
        .damage_on(creep, (c_max * 6 / 10) as u16, DamageKind::Pure);
    assert_own_deny(&s, dire, creep, Some(De::AnyAlly));

    s.hero(axe)
        .use_item_on(ItemId::OBSERVER_WARD, offset(ARENA_WEST, 150, 150))
        .until_cast();
    let ward = s.require_unit(axe, |u| u.kind == Uk::Ward && u.team == Team::Radiant);
    // All-vision lifts the fog, not invisibility: Dire sees no ward, let alone its deny state.
    assert_eq!(s.unit_view(ward).deny(), Some(&De::AnyAlly));
    assert!(s.try_unit_view_for(dire, ward).is_none());

    let tower = s.tower(axe, Team::Radiant, rules::RADIANT_TOWERS[0].0, 1);
    let t_max = s.unit_view(tower).max_hp;
    s.deal_damage_unit(axe, tower, t_max * 85 / 100, DamageKind::Pure);
    assert_eq!(s.unit_view(tower).deny(), None, "15% tower not deniable");
    s.deal_damage_unit(axe, tower, t_max * 7 / 100, DamageKind::Pure);
    assert_own_deny(&s, dire, tower, Some(De::AnyAlly));
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn deny_eligibility_muerta_pierce_the_veil_ethereal_creep_and_tower_exclusion() {
    let (mut s, [muerta, cm, pugna, dire]) = replay_arena([
        Seat::rad(HeroId::MUERTA).level(18),
        Seat::rad(HeroId::CRYSTAL_MAIDEN).east(150).level(18),
        Seat::rad(HeroId::PUGNA)
            .offset(0, 150)
            .level(18)
            .learn(Ab::DECREPIFY, 4),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .immortal_structures(false)
    .build();
    let mark = s.checkpoint();
    let creep = s.spawn_wave_creep_at(muerta, false, arena_east(200));
    let cm_max = s.unit_view(creep).max_hp;
    s.hero(muerta)
        .damage_on(creep, (cm_max * 6 / 10) as u16, DamageKind::Pure);
    s.hero(pugna).cast_on(Ab::DECREPIFY, creep).until_cast();
    assert_eq!(s.unit_view(creep).deny(), None);

    s.hero(muerta).learn(Ab::PIERCE_THE_VEIL, 1);
    let (m_id, cm_id, p_id) = (
        s.view(muerta).id,
        s.seen_hero(muerta, cm).id,
        s.seen_hero(muerta, pugna).id,
    );
    assert_own_deny(&s, dire, creep, Some(De::Only(vec![m_id])));

    let t1 = s.tower(muerta, Team::Radiant, rules::RADIANT_TOWERS[0].0, 1);
    let t1_max = s.unit_view(t1).max_hp;
    s.deal_damage_unit(muerta, t1, t1_max * 92 / 100, DamageKind::Pure);
    assert_eq!(s.unit_view(t1).deny(), Some(&De::AnyAlly));
    s.hero(muerta).cast(Ab::PIERCE_THE_VEIL).until_cast();
    let td = s.unit_view(t1).deny().cloned().expect("tower deniable");
    assert!(td.permits(cm_id) && td.permits(p_id) && !td.permits(m_id));
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn deny_eligibility_hero_dots_bkb_and_piercing_doom() {
    let (mut s, [victim, qop, doom]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(18)
            .item("item_black_king_bar")
            .pools(20, 100),
        Seat::dire(HeroId::QUEEN_OF_PAIN)
            .east(250)
            .level(18)
            .learn(Ab::SHADOW_STRIKE, 1),
        Seat::dire(HeroId::DOOM_BRINGER)
            .offset(0, 250)
            .level(18)
            .learn(Ab::DOOM, 1),
    ])
    .build();
    assert_eq!(s.view(victim).deny(), None);

    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, victim).until_hit();
    s.hero(victim).set_pools(20, 100);
    assert_eq!(
        (
            s.view(victim).deny().cloned(),
            s.seen_hero(qop, victim).deny().cloned()
        ),
        (Some(De::AnyAlly), None)
    );

    s.hero(victim)
        .use_item("item_black_king_bar")
        .until_cast()
        .set_pools(20, 100);
    assert_eq!(
        s.view(victim).deny(),
        None,
        "BKB suppresses Shadow Strike deny"
    );

    // Doom pierces the immunity, but lets nobody deny: on live Dota 7.42a (build 7029) an ally's
    // attack on a Doomed hero below a quarter of its health does not go through.
    s.hero(doom)
        .cast_on(Ab::DOOM, victim)
        .until_effect(victim, Ef::DOOM);
    s.hero(victim).set_pools(20, 100);
    assert_eq!(
        (
            s.view(victim).deny().cloned(),
            s.seen_hero(doom, victim).deny().cloned()
        ),
        (None, None)
    );
}

#[test]
fn effective_controls_basic_disables_and_dormant_stun_under_immunity() {
    let (mut s, [own, foe]) = replay_arena([
        Seat::rad(HeroId::PUDGE).level(18),
        Seat::dire(HeroId::AXE).east(120).level(18),
    ])
    .build();
    let mark = s.checkpoint();
    for (ctrl, flag) in [
        (Ck::Silence, Sf::SILENCED),
        (Ck::Root, Sf::ROOTED),
        (Ck::Disarm, Sf::DISARMED),
    ] {
        s.hero(own).control(foe, ctrl, 2.s());
        for viewer in [own, foe] {
            let u = s.seen_hero(viewer, foe);
            assert!(
                u.effects.iter().any(|e| e.effective_controls == flag)
                    && (u.statuses.bits & flag) == flag
            );
        }
        s.wait_status_end(foe, flag);
    }

    s.hero(foe).spell_immune(0.3.s());
    s.hero(own).stun(foe, 3.s());
    assert_both_stun(&s, own, foe, 0, false);
    s.wait_status(foe, Sf::STUNNED);
    assert_both_stun(&s, own, foe, Sf::STUNNED, true);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn effective_controls_piercing_abyssal_stun_holds_under_immunity() {
    let (mut s, [caster, target]) = replay_arena([
        Seat::rad(HeroId::PUDGE)
            .level(18)
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::AXE).east(120).level(18),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(target).spell_immune(5.s());
    s.hero(caster)
        .stun(target, 4.s())
        .use_item_on("item_abyssal_blade", target)
        .until_cast();
    let t_u = s.view(target);
    assert_eq!(t_u.effect(Ef::STUNNED).unwrap().effective_controls, 0);
    assert!(
        t_u.effects
            .iter()
            .any(|e| e.id != Ef::STUNNED && (e.effective_controls & Sf::STUNNED) != 0)
    );
    s.expect_status(target, Sf::STUNNED);
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn effective_controls_lion_hex_and_euls_cyclone() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .learn(Ab::HEX, 4)
            .item(ItemId::CYCLONE),
        Seat::dire(HeroId::AXE).east(200).level(18),
    ])
    .build();
    s.hero(lion).cast_on(Ab::HEX, foe).until_cast();
    let must = Sf::HEXED | Sf::SILENCED | Sf::DISARMED | Sf::MUTED;
    for viewer in [lion, foe] {
        let u = s.seen_hero(viewer, foe);
        let hex = u.effect(Ef::LION_VOODOO).expect("Lion Voodoo");
        assert_eq!(
            (hex.effective_controls & must, hex.effective_controls),
            (must, u.statuses.bits & Sf::CONTROLS)
        );
    }
    s.wait_effect_end(foe, Ef::LION_VOODOO);
    s.hero(lion).use_item_on(ItemId::CYCLONE, foe).until_cast();
    for viewer in [lion, foe] {
        let u = s.seen_hero(viewer, foe);
        assert_eq!(
            u.effect(Ef::CYCLONE).unwrap().effective_controls,
            Sf::STUNNED
        );
        assert_eq!(u.statuses.bits & Sf::CONTROLS, Sf::STUNNED);
    }
}

#[test]
fn effective_controls_pudge_hook_followthrough_wearer_only_and_spectator() {
    let (mut s, [pudge, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(6).learn(Ab::MEAT_HOOK, 1),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .with_replay_parity()
    .with_spectator()
    .build();
    let mark = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, offset(ARENA_WEST, 0, 600))
        .until_cast();
    // Dota 7.42a build 6997: Meat Hook followthrough roots, mutes, and disarms Pudge (not stun),
    // and its hidden modifier is omitted from own, enemy, and spectator effect lists.
    s.wait_status(pudge, Sf::ROOTED);
    s.expect_no_effect(pudge, Ef::HOOK_FOLLOWTHROUGH);
    assert!(
        !s.full_view()
            .seat_hero(pudge)
            .unwrap()
            .has_effect(Ef::HOOK_FOLLOWTHROUGH)
    );
    s.expect_status(pudge, Sf::ROOTED | Sf::MUTED | Sf::DISARMED);
    assert!(!s.view(pudge).is_stunned());
    assert!(!s.seen_hero(axe, pudge).is_stunned());
    assert!(
        s.seen_hero(axe, pudge)
            .has_status(Sf::ROOTED | Sf::MUTED | Sf::DISARMED)
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn effective_controls_fogged_unit_hidden_in_live_and_replay() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).at(Vec2::from_ints(4500, 4500)),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(10500, 10500)),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    let mark = s.checkpoint();
    s.hero(dire).stun(dire, 3.s());
    assert!(!s.can_see(rad, dire));
    assert_eq!(
        s.view(dire).effect(Ef::STUNNED).unwrap().effective_controls,
        Sf::STUNNED
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn unholy_strength_ramp_stacks_and_borrowed_max_hp_match_through_armlet_and_sabatons_toggles() {
    for it in [ItemId::ARMLET, ItemId::BERSERKERS_SABATONS] {
        let (mut s, [sven, _]) = TestServer::builder()
            .no_creeps()
            .seats([Seat::rad(HeroId::SVEN).item(it), Seat::dire(HeroId::PUCK)])
            .build();
        s.start_game();
        let base_max_hp = s.view(sven).max_hp;
        s.expect_no_effect(sven, Ef::UNHOLY_STRENGTH);

        s.hero(sven).use_item(it).until_cast();
        s.wait_stacks(sven, Ef::UNHOLY_STRENGTH, u32::from(UNHOLY_RAMP_TICKS));
        assert_eq!(
            s.view(sven).max_hp - base_max_hp,
            dotaoss_core::unholy_borrowed_hp(it, UNHOLY_RAMP_TICKS).to_int()
        );

        s.hero(sven).use_item(it).until_cast();
        s.expect_no_effect(sven, Ef::UNHOLY_STRENGTH);
        assert_eq!(s.view(sven).max_hp, base_max_hp);
    }
}

#[test]
#[ignore = "pv3 RED: seven effects go by names that no Dota modifier has; retire old EffectIds and append live keys (live: modifier_item_ring_of_basilius_effect, modifier_item_assault_positive, modifier_pugna_decrepify, modifier_elder_titan_echo_stomp_magic_immune, modifier_brewmaster_liquid_courage_passive, modifier_shredder_reactive_armor, modifier_silence)"]
fn effects_go_by_the_names_dota_gives_them() {
    // Read off `FindAllModifiers` on Dota 7.42a build 7029. Do NOT rename existing EffectId numbers
    // in place: retire the seven invented IDs and append/emit the live modifier keys.
    let live_key_registered = |key: &str| {
        dotaoss_core::EFFECTS
            .iter()
            .any(|def| !def.retired && def.key == key)
    };
    // Control: `modifier_pugna_decrepify` is already registered live.
    assert!(live_key_registered("modifier_pugna_decrepify"));

    // All 7 live Dota modifier keys must be registered (non-retired) in `EFFECTS`.
    let missing: Vec<&str> = [
        "modifier_item_ring_of_basilius_effect",
        "modifier_item_assault_positive",
        "modifier_pugna_decrepify",
        "modifier_elder_titan_echo_stomp_magic_immune",
        "modifier_brewmaster_liquid_courage_passive",
        "modifier_shredder_reactive_armor",
        "modifier_silence",
    ]
    .into_iter()
    .filter(|&key| !live_key_registered(key))
    .collect();
    assert_eq!(
        missing,
        Vec::<&str>::new(),
        "live Dota modifier keys must be registered (retire old EffectIds and append)"
    );

    // None of the 7 invented non-Dota EffectIds (including `modifier_pugna_decrepify_ally`)
    // may remain unretired under their invented names.
    let still_unretired_invented: Vec<(Ef, &str)> = [
        (
            Ef::RING_OF_BASILIUS_AURA,
            "modifier_item_ring_of_basilius_aura",
        ),
        (
            Ef::ASSAULT_POSITIVE_ARMOR,
            "modifier_item_assault_positive_armor",
        ),
        (Ef::PUGNA_DECREPIFY_ALLY, "modifier_pugna_decrepify_ally"),
        (
            Ef::ANCESTRAL_SPIRIT_IMMUNITY,
            "modifier_elder_titan_ancestral_spirit_immunity",
        ),
        (Ef::LIQUID_COURAGE, "modifier_brewmaster_liquid_courage"),
        (
            Ef::REACTIVE_ARMOR_STACK,
            "modifier_shredder_reactive_armor_stack",
        ),
        (
            Ef::RESONANT_PULSE_SILENCE,
            "modifier_void_spirit_resonant_pulse_silence",
        ),
    ]
    .into_iter()
    .filter(|&(id, invented)| {
        dotaoss_core::effect_def(id).is_some_and(|def| !def.retired && def.key == invented)
    })
    .collect();
    assert_eq!(
        still_unretired_invented,
        Vec::<(Ef, &str)>::new(),
        "all 7 invented EffectIds must be retired and replaced by live Dota modifier keys"
    );

    // Verify gameplay emits the live keys (not the retired invented names) on Ring of Basilius,
    // Assault Cuirass, and ally-cast Pugna Decrepify.
    let (mut s, [sven, pugna, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_ring_of_basilius")
            .item("item_assault"),
        Seat::rad(HeroId::PUGNA)
            .east(200)
            .level(7)
            .learn(Ab::DECREPIFY, 4),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(pugna).cast_on(Ab::DECREPIFY, sven).until_cast();
    s.advance(600.ms());
    let active_keys: Vec<&str> = s
        .view(sven)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id).map(|d| d.key))
        .collect();
    assert!(
        active_keys.contains(&"modifier_item_ring_of_basilius_effect"),
        "expected Basilius aura to emit modifier_item_ring_of_basilius_effect, got {active_keys:?}"
    );
    assert!(
        active_keys.contains(&"modifier_item_assault_positive"),
        "expected Assault Cuirass aura to emit modifier_item_assault_positive, got {active_keys:?}"
    );
    assert!(
        active_keys.contains(&"modifier_pugna_decrepify")
            && !active_keys.contains(&"modifier_pugna_decrepify_ally"),
        "expected ally Decrepify to emit modifier_pugna_decrepify (not modifier_pugna_decrepify_ally), got {active_keys:?}"
    );
}

#[test]
fn effect_instance_key_remains_stable_when_earlier_stack_expires() {
    let (mut s, [bb, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(20)
            .skills(&[(Ab::QUILL_SPRAY, 1)]),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    for _ in 0..3 {
        s.hero(bb).refresh_hero(true, true);
        s.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
        s.advance(3.s());
    }
    let quill_rows = |s: &TestServer| {
        s.view(foe)
            .effects
            .iter()
            .filter(|e| e.id == Ef::BRISTLEBACK_QUILL_SPRAY)
            .map(|e| (e.key, e.stacks))
            .collect::<Vec<_>>()
    };
    let initial = quill_rows(&s);
    assert_eq!(
        initial.len(),
        1,
        "expected 1 consolidated Quill Spray row: {initial:?}"
    );
    let stable_key = initial[0].0;
    assert_eq!(
        initial[0].1,
        Some(3),
        "expected 3 Quill Spray stacks: {initial:?}"
    );

    let mut seen_counts = vec![3u32];
    for _ in 0..420 {
        s.advance(34.ms());
        let now = quill_rows(&s);
        if now.is_empty() {
            break;
        }
        assert_eq!(
            now.len(),
            1,
            "consolidated Quill Spray must remain one row: {now:?}"
        );
        assert_eq!(
            now[0].0, stable_key,
            "consolidated Quill Spray key changed from {stable_key} to {} at stacks {:?}",
            now[0].0, now[0].1
        );
        let count = now[0].1.expect("consolidated stack count");
        if seen_counts.last().copied() != Some(count) {
            seen_counts.push(count);
        }
    }
    assert_eq!(
        seen_counts,
        vec![3, 2, 1],
        "expected Quill Spray stacks to step down 3 -> 2 -> 1 with stable key"
    );
}

#[test]
fn independent_multi_row_effect_keys_remain_stable_when_earlier_stack_expires() {
    let (mut s, [oracle, foe]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(20)
            .skills(&[(Ab::PURIFYING_FLAMES, 1)]),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    for _ in 0..3 {
        s.hero(oracle).refresh_hero(true, true);
        s.hero(oracle)
            .cast_on(Ab::PURIFYING_FLAMES, foe)
            .until_cast();
        s.advance(2.s());
    }
    let rows = |s: &TestServer| {
        let tick = s.view_of(foe).as_view().tick.index();
        s.view(foe)
            .effects
            .iter()
            .filter_map(|e| e.time.map(|t| (e.id, e.key, tick + t.left.count())))
            .collect::<Vec<_>>()
    };
    let mut last = rows(&s);
    assert!(
        last.len() >= 3,
        "expected 3 independent Purifying Flames stacks, got {last:?}"
    );
    let mut saw_expiry = false;
    for _ in 0..420 {
        s.advance(34.ms());
        let now = rows(&s);
        if now.len() < last.len() {
            saw_expiry = true;
        }
        for (id, key, ends) in &now {
            if let Some((_, old_key, _)) = last.iter().find(|(i, _, e)| i == id && e == ends) {
                assert_eq!(
                    old_key, key,
                    "standing effect {id:?} ending at tick {ends} changed key from {old_key} to {key}"
                );
            }
        }
        last = now;
    }
    assert!(
        saw_expiry,
        "expected earliest Purifying Flames stack to expire during observation"
    );
}

#[test]
fn ground_zone_id_remains_stable_across_new_zones_and_expiry() {
    let (mut s, [snp, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(20)
            .skills(&[(Ab::SHRAPNEL, 4)]),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let shrapnel_rows = |s: &TestServer| {
        s.view_of(snp)
            .as_view()
            .ground_zones
            .iter()
            .filter(|z| z.inflictor == Inflictor::Ability(Ab::SHRAPNEL))
            .map(|z| (z.id, z.at))
            .collect::<Vec<_>>()
    };
    s.hero(snp)
        .cast_on(Ab::SHRAPNEL, arena_east(300))
        .until_cast();
    s.advance(5.s());
    s.hero(snp)
        .cast_on(Ab::SHRAPNEL, arena_east(900))
        .until_cast();
    s.advance(300.ms());
    let two = shrapnel_rows(&s);
    assert_eq!(two.len(), 2);

    s.hero(snp).refresh_hero(true, true);
    s.hero(snp)
        .cast_on(Ab::SHRAPNEL, arena_east(600))
        .until_cast();
    s.advance(300.ms());
    let three = shrapnel_rows(&s);
    assert_eq!(three.len(), 3);
    for row in &two {
        assert!(
            three.contains(row),
            "existing Shrapnel zone {row:?} changed id when third zone spawned: {three:?}"
        );
    }

    // Wait for the oldest Shrapnel (first cast at arena_east(300)) to expire; the remaining two
    // must keep their exact ids.
    let oldest_pos = arena_east(300);
    let newest_two: Vec<_> = three
        .iter()
        .copied()
        .filter(|(_, at)| *at != oldest_pos)
        .collect();
    assert_eq!(newest_two.len(), 2);
    s.advance(6.s());
    let after_expiry = shrapnel_rows(&s);
    assert_eq!(after_expiry.len(), 2);
    for row in &newest_two {
        assert!(
            after_expiry.contains(row),
            "surviving Shrapnel zone {row:?} changed id after oldest expired: {after_expiry:?}"
        );
    }
}

#[test]
fn courier_view_tracks_auto_deliver_and_secret_shop_and_waiting_phases() {
    use dotaoss_proto::CourierPhase;

    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .seats([Seat::rad(HeroId::AXE).level(10)])
        .build();
    let courier = s.courier_unit(axe);
    s.advance(300.ms());

    let before = s.unit_view(courier);
    let courier_before = before.courier().expect("courier view");
    assert_eq!(courier_before.phase, CourierPhase::AtBase);
    assert!(!courier_before.auto_deliver);

    // Toggling auto-deliver reflects the ability toggle state immediately.
    s.unit(courier).cast(Ab::COURIER_AUTODELIVER);
    s.advance(300.ms());
    let toggled = s.unit_view(courier);
    let ability_on = toggled
        .abilities
        .iter()
        .find(|a| a.id == Ab::COURIER_AUTODELIVER)
        .map(|a| a.on);
    assert_eq!(ability_on, Some(true));
    assert_eq!(
        toggled.courier().map(|c| c.auto_deliver),
        Some(true),
        "CourierView.auto_deliver must mirror COURIER_AUTODELIVER toggle"
    );

    // Ordering the courier to the secret shop reports ToSecretShop while in flight.
    s.unit(courier).cast(Ab::COURIER_GO_TO_SECRET_SHOP);
    s.advance(1.s());
    let flying = s.unit_view(courier);
    assert_eq!(
        flying.courier().map(|c| c.phase),
        Some(CourierPhase::ToSecretShop),
        "courier flying toward secret shop must report CourierPhase::ToSecretShop"
    );

    // Moving the courier to an open spot on the map away from base and secret shop reports Waiting.
    s.unit(courier).move_to(Vec2::from_ints(7500, 7500));
    s.advance(2.s());
    let waiting = s.unit_view(courier);
    assert_eq!(
        waiting.courier().map(|c| c.phase),
        Some(CourierPhase::Waiting),
        "courier moving/standing away from base and secret shop must report CourierPhase::Waiting"
    );
}

#[test]
fn neutral_offers_project_every_unlocked_tier() {
    let (mut s, [axe]) = TestServer::builder()
        .no_creeps()
        .neutral_items(true)
        .at_game_time(61 * 60)
        .seats([Seat::rad(HeroId::AXE).level(10)])
        .build();
    s.advance(1.s());
    let own = s.view_of(axe).as_view().players[0]
        .own
        .as_ref()
        .expect("own seat");
    assert_eq!(
        own.neutral_offers.len(),
        4,
        "all four unlocked neutral tiers must be projected at 61:00"
    );
    let tiers: Vec<u8> = own.neutral_offers.iter().map(|o| o.tier).collect();
    assert_eq!(tiers, vec![1, 2, 3, 4]);
}

#[test]
fn cast_ticks_left_at_matches_simulator_cast_ticks_across_all_overrides() {
    use dotaoss_core::{NeutralAbility, NeutralKind, cast_ticks_left_at};
    use dotaoss_proto::{TalentSlot, TickRate};

    fn assert_cast_countdown_exact(
        s: &mut TestServer,
        viewer: SeatHandle,
        caster_unit: impl Fn(&TestServer) -> UnitView,
        ability: Ab,
        label: &str,
    ) -> u32 {
        let mut entered = false;
        let mut start_tick = None;
        let mut samples: Vec<(u32, u32)> = Vec::new();
        for _ in 0..180 {
            s.advance(1.ms());
            let now = s.view_of(viewer).as_view().tick;
            let view = caster_unit(s);
            let in_cast = view.action.is_some_and(|a| {
                a.phase == ActionPhase::CastPoint
                    && a.inflictor == Some(Inflictor::Ability(ability))
            });
            if in_cast {
                entered = true;
                start_tick.get_or_insert(now.index());
                let predicted = cast_ticks_left_at(&view, now, TickRate::DOTA)
                    .unwrap_or_else(|| panic!("{label}: cast_ticks_left_at returned None"));
                samples.push((now.index(), predicted.count()));
            } else if entered {
                let fire_tick = now.index();
                let total_ticks = fire_tick - start_tick.expect("start tick");
                for &(sample_tick, predicted) in &samples {
                    let actual_left = fire_tick - sample_tick;
                    assert_eq!(
                        predicted, actual_left,
                        "{label}: cast_ticks_left_at={predicted} disagreed with simulator remaining={actual_left} at tick {sample_tick} (fire={fire_tick})"
                    );
                }
                return total_ticks;
            }
        }
        panic!("{label}: cast did not enter and finish CastPoint within 180 ticks");
    }

    // 1 & 2. Shadow Fiend Raze without Feast vs during Feast with L25 cast-speed talent.
    {
        let (mut s, [sf, _foe]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_FIEND)
                .level(25)
                .learn(Ab::RAZE_NEAR, 4)
                .learn(Ab::FEAST_OF_SOULS, 4)
                .talent(TalentSlot::of::<7>()),
            Seat::dire(HeroId::AXE).east(400).level(18),
        ])
        .passive()
        .immortal_heroes(true)
        .facing_each_other()
        .build();
        s.hero(sf).cast(Ab::RAZE_NEAR);
        let no_feast = assert_cast_countdown_exact(
            &mut s,
            sf,
            |s| s.view(sf).as_view().clone(),
            Ab::RAZE_NEAR,
            "SF Raze without Feast",
        );

        s.hero(sf).refresh_hero(true, true);
        s.hero(sf).cast(Ab::FEAST_OF_SOULS).until_cast();
        s.hero(sf).cast(Ab::RAZE_NEAR);
        let with_feast = assert_cast_countdown_exact(
            &mut s,
            sf,
            |s| s.view(sf).as_view().clone(),
            Ab::RAZE_NEAR,
            "SF Raze during Feast w/ L25 talent",
        );
        assert!(
            with_feast < no_feast,
            "Feast + L25 talent must shorten SF Raze cast point ({with_feast} < {no_feast})"
        );
    }

    // 3. Ogre Magi Fireblast with Aghanim's Scepter bonus cast speed.
    {
        let (mut s, [ogre, foe]) = TestServer::arena([
            Seat::rad(HeroId::OGRE_MAGI)
                .level(25)
                .learn(Ab::FIREBLAST, 4)
                .learn(Ab::MULTICAST, 3),
            Seat::dire(HeroId::AXE).east(300).level(18),
        ])
        .passive()
        .immortal_heroes(true)
        .facing_each_other()
        .build();
        s.hero(ogre).cast_on(Ab::FIREBLAST, foe);
        let base_ticks = assert_cast_countdown_exact(
            &mut s,
            ogre,
            |s| s.view(ogre).as_view().clone(),
            Ab::FIREBLAST,
            "Ogre Magi Fireblast base",
        );

        s.hero(ogre).scepter().refresh_hero(true, true);
        s.hero(ogre).cast_on(Ab::FIREBLAST, foe);
        let scepter_ticks = assert_cast_countdown_exact(
            &mut s,
            ogre,
            |s| s.view(ogre).as_view().clone(),
            Ab::FIREBLAST,
            "Ogre Magi Fireblast w/ Scepter",
        );
        assert!(
            scepter_ticks < base_ticks,
            "Scepter must shorten Fireblast cast point ({scepter_ticks} < {base_ticks})"
        );
    }

    // 4. Meepo Poof with L25 cast-point talent.
    {
        let (mut s, [meepo, _foe]) = TestServer::arena([
            Seat::rad(HeroId::MEEPO)
                .level(25)
                .learn(Ab::POOF, 4)
                .talent(TalentSlot::of::<6>()),
            Seat::dire(HeroId::AXE).east(400).level(18),
        ])
        .passive()
        .immortal_heroes(true)
        .build();
        s.hero(meepo).cast_on(Ab::POOF, meepo);
        let poof_ticks = assert_cast_countdown_exact(
            &mut s,
            meepo,
            |s| s.view(meepo).as_view().clone(),
            Ab::POOF,
            "Meepo Poof w/ L25 talent",
        );
        assert!(
            poof_ticks < 30,
            "Meepo Poof w/ talent should cast in ~0.75s (~23 ticks), got {poof_ticks}"
        );
    }

    // 5 & 6. Yasha and Kaya, Manic neutral enchantment, and both combined.
    {
        let manic = ItemId::from_key("item_enhancement_manic").expect("manic");
        let (mut s, [lion, foe]) = TestServer::arena([
            Seat::rad(HeroId::LION).level(18).learn(Ab::EARTH_SPIKE, 4),
            Seat::dire(HeroId::AXE).east(300).level(18),
        ])
        .passive()
        .immortal_heroes(true)
        .facing_each_other()
        .build();
        s.hero(lion)
            .equip_neutral(4, "item_kobold_cup", Some(manic), false);
        s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe);
        let manic_ticks = assert_cast_countdown_exact(
            &mut s,
            lion,
            |s| s.view(lion).as_view().clone(),
            Ab::EARTH_SPIKE,
            "Lion Earth Spike w/ Manic",
        );

        let (mut s, [lion, foe]) = TestServer::arena([
            Seat::rad(HeroId::LION)
                .level(18)
                .learn(Ab::EARTH_SPIKE, 4)
                .item(ItemId::YASHA_AND_KAYA),
            Seat::dire(HeroId::AXE).east(300).level(18),
        ])
        .passive()
        .immortal_heroes(true)
        .facing_each_other()
        .build();
        s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe);
        let ynk_ticks = assert_cast_countdown_exact(
            &mut s,
            lion,
            |s| s.view(lion).as_view().clone(),
            Ab::EARTH_SPIKE,
            "Lion Earth Spike w/ Yasha and Kaya",
        );

        s.hero(lion)
            .equip_neutral(4, "item_kobold_cup", Some(manic), false)
            .refresh_hero(true, true);
        s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe);
        let both_ticks = assert_cast_countdown_exact(
            &mut s,
            lion,
            |s| s.view(lion).as_view().clone(),
            Ab::EARTH_SPIKE,
            "Lion Earth Spike w/ Yasha and Kaya + Manic",
        );
        assert!(
            both_ticks < ynk_ticks && both_ticks < manic_ticks,
            "Manic + Yasha and Kaya must shorten cast ticks ({both_ticks} < {ynk_ticks}, {manic_ticks})"
        );
    }

    // 7. Rubick stolen spell (Shadow Fiend Raze: 550 ms nominal -> 150 ms stolen).
    {
        let (mut s, [rubick, sf]) = TestServer::arena([
            Seat::rad(HeroId::RUBICK)
                .level(18)
                .learn(Ab::SPELL_STEAL, 3),
            Seat::dire(HeroId::SHADOW_FIEND)
                .east(350)
                .level(18)
                .learn(Ab::RAZE_NEAR, 4),
        ])
        .passive()
        .immortal_heroes(true)
        .facing_each_other()
        .build();
        s.hero(sf).cast(Ab::RAZE_NEAR).until_cast();
        s.hero(rubick).cast_on(Ab::SPELL_STEAL, sf).until_cast();
        s.advance(1.s());
        s.hero(rubick).cast(Ab::RAZE_NEAR);
        let stolen_ticks = assert_cast_countdown_exact(
            &mut s,
            rubick,
            |s| s.view(rubick).as_view().clone(),
            Ab::RAZE_NEAR,
            "Rubick stolen Shadowraze",
        );
        assert!(
            stolen_ticks <= 6,
            "Rubick stolen Shadowraze should take ~150 ms (5 ticks), got {stolen_ticks}"
        );
    }

    // 8. Controlled neutral (Ogre Mauler dominated via Helm of the Dominator: 2.8s -> 1.4s).
    {
        let (mut s, [rad, _dire]) = TestServer::arena([
            Seat::rad(HeroId::AXE)
                .level(18)
                .item(ItemId::HELM_OF_THE_DOMINATOR),
            Seat::dire(HeroId::SVEN).east(600).level(18),
        ])
        .passive()
        .immortal_heroes(true)
        .build();
        let ogre = s.spawn_demo_neutral_at(rad, NeutralKind::OgreMauler, arena_east(160));
        s.unit(ogre).hold();
        s.advance(100.ms());
        s.hero(rad)
            .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, ogre)
            .until_cast();
        s.unit(ogre).hold();
        s.advance(100.ms());

        let smash = NeutralAbility::OgreSmash.id();
        s.unit(ogre).cast_on(smash, arena_east(360));
        let neutral_ticks = assert_cast_countdown_exact(
            &mut s,
            rad,
            |s| s.unit_view(ogre).as_view().clone(),
            smash,
            "Controlled Ogre Mauler Ogre Smash",
        );
        assert!(
            (40..=45).contains(&neutral_ticks),
            "Controlled Ogre Smash should take ~1.4s (42 ticks), got {neutral_ticks}"
        );
    }
}

#[test]
fn damage_range_splits_enfeebled_hero_bare_and_with_divine_rapier() {
    use dotaoss_client_sdk::{DamageRange, damage_range};

    for (rapier, before_bonus, after_bonus) in [(false, 0, -74), (true, 350, 276)] {
        let mut pudge_seat = Seat::dire(HeroId::PUDGE).east(400).level(12);
        if rapier {
            pudge_seat = pudge_seat.item("item_rapier");
        }
        let (mut s, [bane, pudge]) = replay_arena([
            Seat::rad(HeroId::BANE).level(7).learn(Ab::ENFEEBLE, 4),
            pudge_seat,
        ])
        .passive()
        .build();
        let mark = s.checkpoint();
        s.advance(100.ms());

        assert_eq!(
            damage_range(s.seen_hero(bane, pudge).as_view()),
            DamageRange {
                min: 103,
                max: 109,
                bonus: before_bonus,
            }
        );

        s.hero(bane).cast_on(Ab::ENFEEBLE, pudge).until_cast();
        let seen = s.seen_hero(bane, pudge);
        assert!(seen.has_effect(Ef::BANE_ENFEEBLE));
        assert_eq!(
            damage_range(seen.as_view()),
            DamageRange {
                min: 103,
                max: 109,
                bonus: after_bonus,
            }
        );
        assert_eq!(
            damage_range(s.view(pudge).as_view()),
            damage_range(seen.as_view())
        );
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn reach_is_one_number() {
    // Projected OwnAbilityView.range must equal effective cast reach across Aether Lens,
    // Bane Enfeeble, Aghanim's Scepter, and cast-range talents (individually and combined).

    // 1. Crystal Maiden Frostbite: base 600 -> talent (+100 = 700) -> + Aether Lens (+200 = 900)
    //    -> under Bane Enfeeble (-30% = 630). Verify cast walks when target is outside projected
    //    range and casts from place when target stands within projected range.
    {
        let (mut s, [cm, bane]) = TestServer::arena([
            Seat::rad(HeroId::CRYSTAL_MAIDEN)
                .level(20)
                .learn(Ab::FROSTBITE, 4),
            Seat::dire(HeroId::BANE)
                .east(850)
                .level(7)
                .learn(Ab::ENFEEBLE, 4),
        ])
        .passive()
        .build();
        s.advance(100.ms());
        assert_eq!(s.view(cm).ability(Ab::FROSTBITE).range(), Some(600));

        s.hero(cm)
            .talent("special_bonus_unique_crystal_maiden_frostbite_castrange");
        s.advance(100.ms());
        assert_eq!(s.view(cm).ability(Ab::FROSTBITE).range(), Some(700));

        s.hero(cm).item(ItemId::AETHER_LENS);
        s.advance(100.ms());
        assert_eq!(s.view(cm).ability(Ab::FROSTBITE).range(), Some(900));

        // Bane stands 850u away (< 900u): Frostbite casts from ARENA_WEST without walking.
        s.hero(cm).cast_on(Ab::FROSTBITE, bane).until_cast();
        assert_eq!(s.view(cm).pos, ARENA_WEST);

        // Apply Enfeeble (-30% cast range: 900 * 70 / 100 = 630).
        s.hero(cm).refresh_hero(true, true);
        s.hero(bane).cast_on(Ab::ENFEEBLE, cm).until_cast();
        s.advance(100.ms());
        assert_eq!(s.view(cm).ability(Ab::FROSTBITE).range(), Some(630));

        // Now 850u exceeds projected 630u: Frostbite must walk east to enter range.
        s.hero(cm).cast_on(Ab::FROSTBITE, bane).until_cast();
        assert!(
            s.view(cm).pos.x > ARENA_WEST.x + Fixed::from_int(100),
            "Enfeebled Crystal Maiden must walk when target exceeds projected 630u reach: {:?}",
            s.view(cm).pos
        );
    }

    // 2. Shadow Shaman Shackles: base 450 -> Scepter (+150 = 600) -> + Aether Lens (+200 = 800).
    {
        let (mut s, [shaman, _foe]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_SHAMAN)
                .level(18)
                .learn(Ab::SHACKLES, 4),
            Seat::dire(HeroId::AXE).east(600),
        ])
        .passive()
        .build();
        s.advance(100.ms());
        assert_eq!(s.view(shaman).ability(Ab::SHACKLES).range(), Some(450));

        s.hero(shaman).item(item("item_ultimate_scepter"));
        s.advance(100.ms());
        assert_eq!(s.view(shaman).ability(Ab::SHACKLES).range(), Some(600));

        s.hero(shaman).item(ItemId::AETHER_LENS);
        s.advance(100.ms());
        assert_eq!(s.view(shaman).ability(Ab::SHACKLES).range(), Some(800));
    }

    // 3. Attack modifiers (Behavior::ATTACK) follow max(cast_range, attack_range) and ignore
    //    cast-range bonuses (Aether Lens) and cuts (Bane Enfeeble), matching cast reach without walking.
    {
        // Outworld Destroyer Arcane Orb (450 base / 450 attack range): stays 450 with Aether Lens,
        // grows to 580 with Dragon Lance, stays 580 under Enfeeble, and casts at 560u without walking.
        let (mut s, [od, bane]) = TestServer::arena([
            Seat::rad(HeroId::OBSIDIAN_DESTROYER)
                .level(18)
                .learn(Ab::ARCANE_ORB, 4),
            Seat::dire(HeroId::BANE)
                .east(560)
                .level(7)
                .learn(Ab::ENFEEBLE, 4),
        ])
        .passive()
        .build();
        s.advance(100.ms());
        assert_eq!(s.view(od).ability(Ab::ARCANE_ORB).range(), Some(450));

        s.hero(od).item(ItemId::AETHER_LENS);
        s.advance(100.ms());
        assert_eq!(s.view(od).ability(Ab::ARCANE_ORB).range(), Some(450));

        s.hero(od).item(item("item_dragon_lance"));
        s.advance(100.ms());
        assert_eq!(s.view(od).ability(Ab::ARCANE_ORB).range(), Some(580));

        s.hero(bane).cast_on(Ab::ENFEEBLE, od).until_cast();
        s.advance(100.ms());
        assert_eq!(s.view(od).ability(Ab::ARCANE_ORB).range(), Some(580));

        s.hero(od).cast_on(Ab::ARCANE_ORB, bane).until_cast();
        assert_eq!(s.view(od).pos, ARENA_WEST);
    }
    {
        // Drow Ranger Frost Arrows (625 base / 625 attack range): ignores Aether Lens and Enfeeble.
        let (mut s, [drow, bane]) = TestServer::arena([
            Seat::rad(HeroId::DROW_RANGER)
                .level(18)
                .learn(Ab::FROST_ARROWS, 4),
            Seat::dire(HeroId::BANE)
                .east(600)
                .level(7)
                .learn(Ab::ENFEEBLE, 4),
        ])
        .passive()
        .build();
        s.advance(100.ms());
        assert_eq!(s.view(drow).ability(Ab::FROST_ARROWS).range(), Some(625));

        s.hero(drow).item(ItemId::AETHER_LENS);
        s.hero(bane).cast_on(Ab::ENFEEBLE, drow).until_cast();
        s.advance(100.ms());
        assert_eq!(s.view(drow).ability(Ab::FROST_ARROWS).range(), Some(625));

        s.hero(drow).cast_on(Ab::FROST_ARROWS, bane).until_cast();
        assert_eq!(s.view(drow).pos, ARENA_WEST);
    }
    {
        // Doom Infernal Blade (200 base / 150 melee attack range): ignores Aether Lens and Enfeeble.
        let (mut s, [doom, bane]) = TestServer::arena([
            Seat::rad(HeroId::DOOM_BRINGER)
                .level(18)
                .learn(Ab::INFERNAL_BLADE, 4),
            Seat::dire(HeroId::BANE)
                .east(190)
                .level(7)
                .learn(Ab::ENFEEBLE, 4),
        ])
        .passive()
        .build();
        s.advance(100.ms());
        assert_eq!(s.view(doom).ability(Ab::INFERNAL_BLADE).range(), Some(200));

        s.hero(doom).item(ItemId::AETHER_LENS);
        s.hero(bane).cast_on(Ab::ENFEEBLE, doom).until_cast();
        s.advance(100.ms());
        assert_eq!(s.view(doom).ability(Ab::INFERNAL_BLADE).range(), Some(200));

        s.hero(doom).cast_on(Ab::INFERNAL_BLADE, bane).until_cast();
        assert_eq!(s.view(doom).pos, ARENA_WEST);
    }

    // 4. Ability Draft Meepo Poof reports its drafted 2000u reach override.
    {
        let (mut s, [drafter, _foe]) = dotaoss_scenarios::helpers::ad_duel(
            vec![Ab::POOF, Ab::EARTHBIND, Ab::RANSACK, Ab::DIVIDED_WE_STAND],
            Seat::rad(HeroId::AXE).level(18).learn(Ab::POOF, 4),
            800,
            true,
        );
        s.advance(100.ms());
        assert_eq!(
            s.view(drafter).ability(Ab::POOF).range(),
            Some(dotaoss_core::AD_POOF_RANGE)
        );
    }
}

#[test]
fn tricks_of_the_trade_scepter_channel_total_distinguishes_ground_and_ally() {
    use dotaoss_proto::{LaterFact, Ticks};

    let (mut s, [riki, ally, _foe]) = replay_arena([
        Seat::rad(HeroId::RIKI)
            .level(18)
            .learn(Ab::TRICKS_OF_THE_TRADE, 4)
            .scepter(),
        Seat::rad(HeroId::SVEN).east(250).level(12),
        Seat::dire(HeroId::AXE).east(400).level(18),
    ])
    .day()
    .with_fog()
    .passive()
    .build();
    let mark = s.checkpoint();
    let riki_id = s.view(riki).id;

    // 1. Scepter Tricks of the Trade cast at ground: ChannelTotal == 60 ticks and lasts 60 ticks.
    s.hero(riki).cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST);
    s.wait_until(2.s(), "Riki channels ground Tricks of the Trade", |s| {
        s.view(riki).action.map(|a| a.phase) == Some(ActionPhase::Channel)
    });
    let ground_start = s.view_of(riki).as_view().tick.index();
    let ground_total = s
        .view_of(riki)
        .as_view()
        .later
        .iter()
        .find_map(|fact| match *fact {
            LaterFact::ChannelTotal {
                unit,
                total,
                resisted_by: None,
            } if unit == riki_id => Some(total),
            _ => None,
        });
    assert_eq!(ground_total, Some(Ticks::new(60)));
    s.wait_until(4.s(), "ground Tricks channel ends", |s| {
        s.view(riki).action.map(|a| a.phase) != Some(ActionPhase::Channel)
    });
    let ground_elapsed = s.view_of(riki).as_view().tick.index() - ground_start;
    assert_eq!(ground_elapsed, 60);

    // 2. Scepter Tricks of the Trade cast on ally: ChannelTotal == 90 ticks and lasts 90 ticks.
    s.hero(riki).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(riki).cast_on(Ab::TRICKS_OF_THE_TRADE, ally);
    s.wait_until(2.s(), "Riki channels ally Tricks of the Trade", |s| {
        s.view(riki).action.map(|a| a.phase) == Some(ActionPhase::Channel)
    });
    let ally_start = s.view_of(riki).as_view().tick.index();
    let ally_total = s
        .view_of(riki)
        .as_view()
        .later
        .iter()
        .find_map(|fact| match *fact {
            LaterFact::ChannelTotal {
                unit,
                total,
                resisted_by: None,
            } if unit == riki_id => Some(total),
            _ => None,
        });
    assert_eq!(ally_total, Some(Ticks::new(90)));
    s.wait_until(5.s(), "ally Tricks channel ends", |s| {
        s.view(riki).action.map(|a| a.phase) != Some(ActionPhase::Channel)
    });
    let ally_elapsed = s.view_of(riki).as_view().tick.index() - ally_start;
    assert_eq!(ally_elapsed, 90);

    s.assert_all_replay_parity_since(mark);
}

#[test]
fn unit_host_projects_weaver_swarm_and_grimstroke_phantom_for_both_sides() {
    // 1. Weaver The Swarm beetle latches onto enemy hero: both sides see beetle.host == victim id.
    {
        let (mut s, [weaver, victim]) = replay_arena([
            Seat::rad(HeroId::WEAVER).level(7).learn(Ab::THE_SWARM, 4),
            Seat::dire(HeroId::AXE).east(350).level(18),
        ])
        .day()
        .with_fog()
        .passive()
        .build();
        let mark = s.checkpoint();
        s.hero(weaver)
            .cast_on(Ab::THE_SWARM, arena_east(350))
            .until_cast();
        s.wait_until(2.s(), "Swarm beetle latches onto Axe", |s| {
            s.view_of(weaver)
                .as_view()
                .units
                .iter()
                .any(|u| u.summoned_by == Some(Inflictor::Ability(Ab::THE_SWARM)))
        });
        let rad_victim_id = s.seen_hero(weaver, victim).id;
        let dire_victim_id = s.view(victim).id;
        let rad_beetle = s
            .view_of(weaver)
            .as_view()
            .units
            .iter()
            .find(|u| u.summoned_by == Some(Inflictor::Ability(Ab::THE_SWARM)))
            .expect("Radiant sees latched Swarm beetle");
        let dire_beetle = s
            .view_of(victim)
            .as_view()
            .units
            .iter()
            .find(|u| u.summoned_by == Some(Inflictor::Ability(Ab::THE_SWARM)))
            .expect("Dire sees latched Swarm beetle");
        assert_eq!(rad_beetle.host, Some(rad_victim_id));
        assert_eq!(dire_beetle.host, Some(dire_victim_id));
        s.advance(200.ms());
        s.assert_all_replay_parity_since(mark);
    }

    // 2. Grimstroke Phantom's Embrace latches onto enemy hero: both sides see phantom.host == victim id.
    {
        let (mut s, [grim, victim]) = replay_arena([
            Seat::rad(HeroId::GRIMSTROKE)
                .level(7)
                .learn(Ab::PHANTOMS_EMBRACE, 4),
            Seat::dire(HeroId::AXE).east(300).level(18),
        ])
        .day()
        .with_fog()
        .passive()
        .build();
        let mark = s.checkpoint();
        s.hero(grim)
            .cast_on(Ab::PHANTOMS_EMBRACE, victim)
            .until_cast();
        s.wait_until(2.s(), "Grimstroke Phantom latches onto Axe", |s| {
            s.view_of(grim).as_view().units.iter().any(|u| {
                u.summoned_by == Some(Inflictor::Ability(Ab::PHANTOMS_EMBRACE)) && u.host.is_some()
            })
        });
        let rad_victim_id = s.seen_hero(grim, victim).id;
        let dire_victim_id = s.view(victim).id;
        let rad_phantom = s
            .view_of(grim)
            .as_view()
            .units
            .iter()
            .find(|u| u.summoned_by == Some(Inflictor::Ability(Ab::PHANTOMS_EMBRACE)))
            .expect("Radiant sees latched Phantom");
        let dire_phantom = s
            .view_of(victim)
            .as_view()
            .units
            .iter()
            .find(|u| u.summoned_by == Some(Inflictor::Ability(Ab::PHANTOMS_EMBRACE)))
            .expect("Dire sees latched Phantom");
        assert_eq!(rad_phantom.host, Some(rad_victim_id));
        assert_eq!(dire_phantom.host, Some(dire_victim_id));
        s.advance(200.ms());
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn unit_look_projects_tiny_grow_and_elder_dragon_form() {
    // 1. Tiny Grow: look tracks Grow rank 0 -> 1 -> 2 -> 3 for both sides.
    {
        let (mut s, [tiny, foe]) = replay_arena([
            Seat::rad(HeroId::TINY).level(18),
            Seat::dire(HeroId::AXE).east(350).level(18),
        ])
        .day()
        .with_fog()
        .passive()
        .build();
        let mark = s.checkpoint();
        assert_eq!(s.view(tiny).look, 0);
        assert_eq!(s.seen_hero(foe, tiny).look, 0);
        for rank in 1u8..=3 {
            s.hero(tiny).learn(Ab::TINY_GROW, 1);
            s.advance(100.ms());
            assert_eq!(s.view(tiny).look, rank);
            assert_eq!(s.seen_hero(foe, tiny).look, rank);
        }
        s.assert_all_replay_parity_since(mark);
    }

    // 2. Dragon Knight Elder Dragon Form: 0 when knight, 1/2/3 by rank, 4 with Scepter Black Dragon.
    for (rank, scepter, expected_look) in [
        (1u8, false, 1u8),
        (2, false, 2),
        (3, false, 3),
        (3, true, 4),
    ] {
        let mut seat = Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .learn(Ab::ELDER_DRAGON_FORM, rank);
        if scepter {
            seat = seat.scepter();
        }
        let (mut s, [dk, foe]) = replay_arena([seat, Seat::dire(HeroId::AXE).east(350).level(18)])
            .day()
            .with_fog()
            .passive()
            .build();
        let mark = s.checkpoint();
        assert_eq!(s.view(dk).look, 0);
        assert_eq!(s.seen_hero(foe, dk).look, 0);
        s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
        s.advance(200.ms());
        assert_eq!(s.view(dk).look, expected_look);
        assert_eq!(s.seen_hero(foe, dk).look, expected_look);
        s.assert_all_replay_parity_since(mark);
    }
}

#[test]
fn enfeeble_panel_keeps_white_base_damage_and_places_loss_in_signed_bonus() {
    // L12 Pudge has pure white base damage 103..=109 (midpoint 106, no bonus-damage innate).
    // Under R4 Enfeeble (-70%):
    //   bare:       white 103..=109 (mid 106), bonus = -74 (shown 32), dealt 30..=32
    //   w/ Rapier:  white 103..=109 (mid 106), bonus = +276 (shown 382), dealt 135..=137
    let (mut s, [bane, bare_pudge, rapier_pudge]) = replay_arena([
        Seat::rad(HeroId::BANE).level(7).learn(Ab::ENFEEBLE, 4),
        Seat::dire(HeroId::PUDGE).east(300).level(12),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .level(12)
            .item(ItemId::RAPIER),
    ])
    .day()
    .passive()
    .build();
    let mark = s.checkpoint();
    s.advance(100.ms());

    let bare_before = s.view(bare_pudge).panel().copied().expect("own stat panel");
    assert_eq!(
        (
            bare_before.base_damage_min,
            bare_before.base_damage_max,
            bare_before.bonus_damage,
        ),
        (103, 109, 0)
    );
    let rapier_before = s
        .view(rapier_pudge)
        .panel()
        .copied()
        .expect("own stat panel");
    assert_eq!(
        (
            rapier_before.base_damage_min,
            rapier_before.base_damage_max,
            rapier_before.bonus_damage,
        ),
        (103, 109, 350)
    );

    s.hero(bane).cast_on(Ab::ENFEEBLE, bare_pudge).until_cast();
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane)
        .cast_on(Ab::ENFEEBLE, rapier_pudge)
        .until_cast();
    s.advance(100.ms());

    let bare_after = s.view(bare_pudge);
    let bare_panel = bare_after.panel().copied().expect("own stat panel");
    assert_eq!(bare_panel.base_damage_min, 103);
    assert_eq!(bare_panel.base_damage_max, 109);
    assert_eq!(bare_panel.bonus_damage, -74);
    assert_eq!(bare_after.attack_damage, 32);
    assert_eq!(
        (bare_after.attack_damage_min, bare_after.attack_damage_max),
        (30, 32)
    );

    let rapier_after = s.view(rapier_pudge);
    let rapier_panel = rapier_after.panel().copied().expect("own stat panel");
    assert_eq!(rapier_panel.base_damage_min, 103);
    assert_eq!(rapier_panel.base_damage_max, 109);
    assert_eq!(rapier_panel.bonus_damage, 276);
    assert_eq!(rapier_after.attack_damage, 382);
    assert_eq!(
        (
            rapier_after.attack_damage_min,
            rapier_after.attack_damage_max,
        ),
        (135, 137)
    );
    s.assert_all_replay_parity_since(mark);
}
