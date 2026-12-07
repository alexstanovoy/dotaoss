//! Protocol-only E2E + replay-parity tests for unit-level view contracts:
//! `activity`, `alternate_actions`, `barriers`, `buff_sources_and_courier_roles`,
//! `deny_eligibility`, `effective_controls`, and `toggles`.

use bota_client_core::courier::CourierCommand;
use bota_core::{
    DOTA_ID, ITEM_DEBUFF_IMMUNITY_EFFECT, UNHOLY_RAMP_TICKS, item_by_key, item_def, map_of, rules,
};
use bota_proto::{
    AbilityId, AbilitySlot, ActivityFlags, ActivityView, Aim, AlternateAction, BarrierKind, Cheat,
    ControlKind, CourierAbilityRole, DamageKind, DenyEligibility, EffectId, Fixed, HeroId,
    Inflictor, ItemId, MapRuleSource, ModifierSpec, ObjectiveKind, ObjectiveSet, Order, RulePreset,
    RuneKind, StatusFlags, Target, Team, UnitActionPhase, UnitKind, UnitView, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, master_key_for_neutral, ms, neutral_tier_of, secs,
};

fn effect_inflictor(unit: &UnitView, id: EffectId) -> Option<Inflictor> {
    unit.effects.iter().find(|e| e.id == id)?.inflictor
}

fn assert_each_barrier_has_its_effect(unit: &UnitView, ctx: &str) {
    for b in &unit.barriers {
        if let Some(ef) = b.effect {
            assert!(
                unit.effects.iter().any(|e| e.id == ef),
                "{ctx}: barrier {ef:?} told without its effect"
            );
        }
        assert!(b.remaining > 0 && b.maximum >= b.remaining, "{ctx}: {b:?}");
    }
}

#[test]
fn activity_move_speed_classes_flight_rates_and_fog_redaction_match_replay() {
    // 1) Crystal Maiden KV thresholds: base 280 (WALK), Boots 325 (run=0), Travel Boots 370 (RUN_FAST),
    //    Haste Rune (HASTE, rate > 19_000, low HP adds no invented INJURED bit) + replay parity.
    let travel_boots = item_by_key("item_travel_boots").expect("item_travel_boots");
    let (mut srv, [cm, foe]) = TestServer::builder()
        .map(DOTA_ID)
        .preset(RulePreset::SoloMid)
        .no_creeps()
        .all_vision(true)
        .day()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST)
                .level(18),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(1200, 0))
                .level(18),
        ])
        .build();

    let mark = srv.checkpoint();
    let base = srv.view(cm).activity;
    assert_eq!(base.modifiers.bits, ActivityFlags::WALK);
    assert_eq!(base.rate_bp, ActivityView::NOMINAL_RATE_BP);
    assert_eq!(srv.view_of(foe).seat_hero(cm).unwrap().activity, base);

    // Boots (+45 -> 325 >= 320): "run" tier (0 speed bits).
    srv.hero(cm).item(ItemId::BOOTS);
    let run_act = srv.view(cm).activity;
    assert_eq!(run_act.modifiers.bits, 0);
    assert_eq!(srv.view_of(foe).seat_hero(cm).unwrap().activity, run_act);

    // +Boots of Travel (+90 -> 370 >= 345): "run_fast" tier.
    srv.hero(cm).item(travel_boots);
    let fast_act = srv.view(cm).activity;
    assert_eq!(fast_act.modifiers.bits, ActivityFlags::RUN_FAST);
    assert_eq!(srv.view_of(foe).seat_hero(cm).unwrap().activity, fast_act);

    // Haste Rune sets HASTE (overrides RUN_FAST); dropping to 20% HP adds no INJURED bit.
    srv.hero(cm).demo_rune(RuneKind::Haste);
    let haste_rune = srv
        .view_of(cm)
        .rune_of_kind(RuneKind::Haste)
        .expect("spawned Haste rune")
        .id;
    srv.hero(cm).take(Target::Unit(haste_rune));
    srv.wait_until(secs(3.0), "CM picks up Haste rune", |s| {
        s.view(cm).activity.modifiers.bits & ActivityFlags::HASTE != 0
    });
    srv.hero(cm).set_pools(20, 100);
    let hasted = srv.view(cm).activity;
    assert_eq!(hasted.modifiers.bits, ActivityFlags::HASTE);
    assert!(hasted.rate_bp > 19_000, "{hasted:?}");
    assert_eq!(srv.view_of(foe).seat_hero(cm).unwrap().activity, hasted);
    srv.assert_all_replay_parity_since(mark);

    // 2) Hero without KV MovementSpeedActivityModifiers (Pudge) gets 0 speed bits, scaled rate_bp.
    //    Also verify attack animation rate (> 25_000 without old 1.85x cap) & CastPoint nominal rate.
    let (mut srv_p, [pudge, axe]) = TestServer::builder()
        .arena_defaults()
        .day()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(18),
        ])
        .build();
    srv_p.hero(pudge).apply_modifier(
        pudge,
        ModifierSpec {
            move_speed: 14_000,
            attack_speed: 150,
            ..ModifierSpec::NOMINAL
        },
        secs(30.0),
    );
    let p_act = srv_p.view(pudge).activity;
    assert_eq!(p_act.modifiers.bits, 0);
    assert!((13_900..=14_100).contains(&p_act.rate_bp), "{p_act:?}");

    srv_p.hero(pudge).attack(axe);
    srv_p.wait_until(secs(3.0), "Pudge enters attack animation phase", |s| {
        matches!(
            s.view(pudge).action_phase.map(|p| p.phase),
            Some(UnitActionPhase::AttackWindup | UnitActionPhase::AttackBackswing)
        )
    });
    let atk_view = srv_p.view(pudge);
    assert!(atk_view.attack_speed >= 250);
    assert!(
        atk_view.activity.rate_bp >= 25_000,
        "attack animation rate scales past old 1.85x cap: {:?}",
        atk_view.activity
    );
    assert_eq!(
        srv_p.view_of(axe).seat_hero(pudge).unwrap().activity,
        atk_view.activity
    );

    let aim = srv_p.view(axe).pos;
    srv_p.hero(pudge).cast_on(AbilityId::MEAT_HOOK, aim);
    srv_p.wait_until(secs(2.0), "Pudge enters CastPoint for Meat Hook", |s| {
        s.view(pudge).action_phase.map(|p| p.phase) == Some(UnitActionPhase::CastPoint)
    });
    assert_eq!(
        srv_p.view(pudge).activity.rate_bp,
        ActivityView::NOMINAL_RATE_BP
    );
    assert_eq!(
        srv_p
            .view_of(axe)
            .seat_hero(pudge)
            .unwrap()
            .activity
            .rate_bp,
        ActivityView::NOMINAL_RATE_BP
    );

    // 3) Visual flight (Batrider Firefly + flying courier) vs ground free-pathing (Spectre Dagger).
    let (mut srv_fl, [spec, bat, foe_fl]) = TestServer::builder()
        .arena_defaults()
        .day()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SPECTRAL_DAGGER, 1),
            SeatSpec::radiant(HeroId::BATRIDER)
                .at(ARENA_WEST + Vec2::from_ints(0, 200))
                .level(18)
                .learn(AbilityId::FIREFLY, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST).level(18),
        ])
        .build();
    let mark_fl = srv_fl.checkpoint();
    srv_fl
        .hero(spec)
        .cast_on(AbilityId::SPECTRAL_DAGGER, ARENA_EAST)
        .until_cast();
    srv_fl.wait_until(
        secs(2.0),
        "Spectre gains Spectral Dagger free pathing",
        |s| s.view(spec).statuses.bits & StatusFlags::FLYING_MOVEMENT != 0,
    );
    assert_eq!(
        srv_fl.view(spec).activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "ground unobstructed movement must NOT set ActivityFlags::FLYING"
    );

    srv_fl.hero(bat).cast(AbilityId::FIREFLY).until_cast();
    let bat_u = srv_fl.view(bat);
    assert_ne!(bat_u.statuses.bits & StatusFlags::FLYING_MOVEMENT, 0);
    assert_ne!(bat_u.activity.modifiers.bits & ActivityFlags::FLYING, 0);
    assert_eq!(
        srv_fl.view_of(foe_fl).seat_hero(bat).unwrap().activity,
        bat_u.activity
    );
    let cour = srv_fl.courier_unit(bat);
    assert_ne!(
        srv_fl.unit_view(cour).activity.modifiers.bits & ActivityFlags::FLYING,
        0,
        "level-18 flying courier sets ActivityFlags::FLYING"
    );
    srv_fl.assert_all_replay_parity_since(mark_fl);

    // 4) Fogged unit activity is withheld from opponent in live view and replay.
    let (mut srv_fog, [own_f, foe_f]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(Vec2::from_ints(4500, 4500)),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(12000, 12000)),
        ])
        .build();
    let mark_fog = srv_fog.checkpoint();
    srv_fog.hero(own_f).demo_rune(RuneKind::Haste);
    let hr = srv_fog
        .view_of(own_f)
        .rune_of_kind(RuneKind::Haste)
        .unwrap()
        .id;
    srv_fog.hero(own_f).take(Target::Unit(hr));
    srv_fog.wait_until(secs(3.0), "fogged Pudge picks up Haste", |s| {
        s.view(own_f).activity.modifiers.bits & ActivityFlags::HASTE != 0
    });
    assert!(srv_fog.view_of(foe_f).seat_hero(own_f).is_none());
    srv_fog.assert_all_replay_parity_since(mark_fog);
}

#[test]
fn alternate_actions_ability_visibility_enabled_and_item_overrides_redact_privately_in_replay() {
    // 1) Alchemist Unstable Concoction flips visibility publicly while enabled/alternate stay private.
    let (mut srv, [alch, foe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::UNSTABLE_CONCOCTION, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let mark = srv.checkpoint();
    assert!(
        srv.view(alch)
            .ability(AbilityId::UNSTABLE_CONCOCTION)
            .visible
    );
    assert_eq!(
        srv.view(alch)
            .ability(AbilityId::UNSTABLE_CONCOCTION)
            .enabled,
        Some(true)
    );
    assert!(
        !srv.view(alch)
            .ability(AbilityId::UNSTABLE_CONCOCTION_THROW)
            .visible
    );
    assert_eq!(
        srv.view(alch)
            .ability(AbilityId::UNSTABLE_CONCOCTION_THROW)
            .enabled,
        Some(false)
    );
    let foe_alch = srv.view_of(foe).seat_hero(alch).unwrap();
    assert!(foe_alch.ability(AbilityId::UNSTABLE_CONCOCTION).visible);
    assert_eq!(
        foe_alch.ability(AbilityId::UNSTABLE_CONCOCTION).enabled,
        None
    );

    srv.hero(alch)
        .cast(AbilityId::UNSTABLE_CONCOCTION)
        .until_cast();
    assert!(
        !srv.view(alch)
            .ability(AbilityId::UNSTABLE_CONCOCTION)
            .visible
    );
    assert!(
        srv.view(alch)
            .ability(AbilityId::UNSTABLE_CONCOCTION_THROW)
            .visible
    );
    assert_eq!(
        srv.view(alch)
            .ability(AbilityId::UNSTABLE_CONCOCTION_THROW)
            .enabled,
        Some(true)
    );
    let foe_alch2 = srv.view_of(foe).seat_hero(alch).unwrap();
    assert!(!foe_alch2.ability(AbilityId::UNSTABLE_CONCOCTION).visible);
    assert!(
        foe_alch2
            .ability(AbilityId::UNSTABLE_CONCOCTION_THROW)
            .visible
    );
    assert_eq!(
        foe_alch2
            .ability(AbilityId::UNSTABLE_CONCOCTION_THROW)
            .enabled,
        None
    );
    assert_eq!(
        foe_alch2
            .ability(AbilityId::UNSTABLE_CONCOCTION_THROW)
            .alternate_action,
        None
    );
    srv.assert_all_replay_parity_since(mark);

    // 2) Four named ability alternate actions redacted for enemies and replays.
    for (hero, ability, expected) in [
        (
            HeroId::ABYSSAL_UNDERLORD,
            AbilityId::DARK_PORTAL,
            AlternateAction::Fountain,
        ),
        (
            HeroId::STORM_SPIRIT,
            AbilityId::STATIC_REMNANT,
            AlternateAction::NoneTarget,
        ),
        (
            HeroId::WRAITH_KING,
            AbilityId::REINCARNATION,
            AlternateAction::SelfUnit,
        ),
        (
            HeroId::VISAGE,
            AbilityId::STONE_FORM_SELF_CAST,
            AlternateAction::ToggleAuto,
        ),
    ] {
        let mut spec = SeatSpec::radiant(hero).at(ARENA_WEST).level(18);
        if hero != HeroId::VISAGE {
            spec = spec.learn(ability, 1);
        }
        let (mut s, [own, en]) = TestServer::builder()
            .arena_defaults()
            .with_replay_parity()
            .seats([spec, SeatSpec::dire(HeroId::AXE).at(ARENA_EAST)])
            .build();
        let m = s.checkpoint();
        s.advance(ms(50));
        assert_eq!(
            s.view(own).ability(ability).alternate_action,
            Some(expected)
        );
        assert!(s.view(own).ability(ability).visible);
        let en_ab = s.view_of(en).seat_hero(own).unwrap().ability(ability);
        assert_eq!(en_ab.alternate_action, None);
        assert_eq!(en_ab.enabled, None);
        s.assert_all_replay_parity_since(m);
    }

    // 3) Clockwerk consumable Chainmail vs Axe Chainmail, Ward Dispenser, Blink, TP, Glimmer, Dagon.
    let (mut srv_i, [clock, axe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::RATTLETRAP)
                .at(ARENA_WEST)
                .item(ItemId::CHAINMAIL)
                .item(ItemId::WARD_DISPENSER)
                .item(ItemId::BLINK_DAGGER)
                .item(ItemId::GLIMMER_CAPE)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .item(ItemId::CHAINMAIL),
        ])
        .build();
    let mark_i = srv_i.checkpoint();
    srv_i.advance(ms(50));
    let own_c = srv_i.view(clock);
    assert_eq!(own_c.item(ItemId::CHAINMAIL).aim, Some(Aim::Unit));
    assert_eq!(
        own_c.item(ItemId::CHAINMAIL).alternate_action,
        Some(AlternateAction::SelfUnit)
    );
    assert_eq!(
        own_c.item(ItemId::WARD_DISPENSER).alternate_action,
        Some(AlternateAction::SwitchMode)
    );
    assert_eq!(
        own_c.item(ItemId::BLINK_DAGGER).alternate_action,
        Some(AlternateAction::Fountain)
    );
    assert_eq!(
        own_c.town_portal.unwrap().alternate_action,
        Some(AlternateAction::Fountain)
    );
    assert_eq!(
        own_c.item(ItemId::GLIMMER_CAPE).alternate_action,
        Some(AlternateAction::SelfUnit)
    );
    assert_eq!(own_c.item(ItemId::DAGON).alternate_action, None);
    assert_eq!(srv_i.view(axe).item(ItemId::CHAINMAIL).aim, None);
    assert_eq!(
        srv_i.view(axe).item(ItemId::CHAINMAIL).alternate_action,
        None
    );
    let foe_c = srv_i.view_of(axe).seat_hero(clock).unwrap();
    assert_eq!(foe_c.item(ItemId::CHAINMAIL).aim, None);
    assert!(
        foe_c
            .items
            .iter()
            .flatten()
            .chain(foe_c.town_portal.iter())
            .all(|it| it.alternate_action.is_none())
    );
    srv_i.assert_all_replay_parity_since(mark_i);

    // 4) Puck Ethereal Jaunt enabled tracks live Illusory Orb flight privately.
    let (mut srv_pk, [puck, en_pk]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUCK).at(ARENA_WEST).level(6),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    assert_eq!(
        srv_pk.view(puck).ability(AbilityId::ILLUSORY_ORB).enabled,
        Some(false)
    );
    assert_eq!(
        srv_pk.view(puck).ability(AbilityId::ETHEREAL_JAUNT).enabled,
        Some(false)
    );
    srv_pk.hero(puck).learn(AbilityId::ILLUSORY_ORB, 1);
    assert_eq!(
        srv_pk.view(puck).ability(AbilityId::ILLUSORY_ORB).enabled,
        Some(true)
    );
    assert_eq!(
        srv_pk.view(puck).ability(AbilityId::ETHEREAL_JAUNT).enabled,
        Some(false)
    );
    let mark_pk = srv_pk.checkpoint();
    srv_pk
        .hero(puck)
        .cast_on(
            AbilityId::ILLUSORY_ORB,
            ARENA_WEST + Vec2::from_ints(1200, 0),
        )
        .until_cast();
    srv_pk.wait_until(secs(2.0), "Ethereal Jaunt enables while orb flies", |s| {
        s.view(puck).ability(AbilityId::ETHEREAL_JAUNT).enabled == Some(true)
    });
    assert_eq!(
        srv_pk
            .view_of(en_pk)
            .seat_hero(puck)
            .unwrap()
            .ability(AbilityId::ETHEREAL_JAUNT)
            .enabled,
        None
    );
    srv_pk.assert_all_replay_parity_since(mark_pk);
}

#[test]
fn barriers_typed_consumption_pipe_safety_bubble_privacy_and_replay_parity() {
    let pipe = item_by_key("item_pipe").expect("item_pipe");
    let pavise = item_by_key("item_pavise").expect("item_pavise");
    let pipe_size = u32::try_from(item_def(pipe).unwrap().value_int("barrier_block")).unwrap();

    // 1) Typed trio (Pavise=Physical, Pipe=Magical, Shield Rune=All): both sides see exact figures,
    //    Pure wears All alone, Magical wears Magical first, big Physical spends Physical & spills into All!
    let (mut srv, [own, foe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST).level(18),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18)
                .item(pavise)
                .item(pipe),
        ])
        .build();
    let mark = srv.checkpoint();
    srv.hero(foe).use_item_on(pavise, foe).until_cast();
    srv.hero(foe).use_item(pipe).until_cast();
    srv.hero(foe).demo_rune(RuneKind::Shield);
    let shield_rune = srv.view_of(foe).rune_of_kind(RuneKind::Shield).unwrap().id;
    srv.hero(foe).take(Target::Unit(shield_rune));
    srv.wait_until(secs(3.0), "Axe wears all 3 barrier kinds", |s| {
        s.view(foe).barriers.len() == 3
    });

    for viewer in [own, foe] {
        let u = srv.view_of(viewer).seat_hero(foe).unwrap();
        assert_eq!(u.barriers.len(), 3);
        assert!(u.barriers.iter().any(
            |b| b.kind == BarrierKind::Physical && b.inflictor == Some(Inflictor::Item(pavise))
        ));
        assert!(u.barriers.iter().any(|b| b.kind == BarrierKind::Magical
            && b.remaining == pipe_size
            && b.maximum == pipe_size
            && b.inflictor == Some(Inflictor::Item(pipe))));
        assert!(
            u.barriers
                .iter()
                .any(|b| b.kind == BarrierKind::All && b.effect == Some(EffectId::RUNE_SHIELD))
        );
        assert_each_barrier_has_its_effect(u.as_view(), "trio");
        assert!(
            srv.view_of(viewer)
                .seat_hero(own)
                .unwrap()
                .barriers
                .is_empty()
        );
    }

    let all_before = srv
        .view(foe)
        .barriers
        .iter()
        .find(|b| b.kind == BarrierKind::All)
        .unwrap()
        .remaining;
    let phys_before = srv
        .view(foe)
        .barriers
        .iter()
        .find(|b| b.kind == BarrierKind::Physical)
        .unwrap()
        .remaining;

    // Pure damage wears ONLY All barrier.
    srv.hero(own).damage_on(foe, 100, DamageKind::Pure);
    let b1 = srv.view(foe).barriers.clone();
    assert_eq!(
        b1.iter()
            .find(|b| b.kind == BarrierKind::All)
            .unwrap()
            .remaining,
        all_before - 100
    );
    assert_eq!(
        b1.iter()
            .find(|b| b.kind == BarrierKind::Physical)
            .unwrap()
            .remaining,
        phys_before
    );
    assert_eq!(
        b1.iter()
            .find(|b| b.kind == BarrierKind::Magical)
            .unwrap()
            .remaining,
        pipe_size
    );

    // Magical damage wears Magical barrier first (All untouched).
    srv.hero(own).damage_on(foe, 120, DamageKind::Magical);
    let b2 = srv.view(foe).barriers.clone();
    assert!(
        b2.iter()
            .find(|b| b.kind == BarrierKind::Magical)
            .unwrap()
            .remaining
            < pipe_size
    );
    assert_eq!(
        b2.iter()
            .find(|b| b.kind == BarrierKind::All)
            .unwrap()
            .remaining,
        all_before - 100
    );

    // Large Physical damage spends Physical barrier completely and spills into All (Magical intact).
    srv.hero(own).damage_on(foe, 700, DamageKind::Physical);
    let b3 = srv.view(foe).barriers.clone();
    assert!(
        b3.iter().all(|b| b.kind != BarrierKind::Physical),
        "physical barrier spent: {b3:?}"
    );
    assert!(
        b3.iter()
            .find(|b| b.kind == BarrierKind::All)
            .unwrap()
            .remaining
            < all_before - 100
    );
    assert!(b3.iter().any(|b| b.kind == BarrierKind::Magical));
    assert_each_barrier_has_its_effect(srv.view(foe).as_view(), "worn");
    srv.assert_all_replay_parity_since(mark);

    // 2) Safety Bubble neutral artifact is an own-side-only barrier (hidden from enemy live & replay).
    let bubble = item_by_key("item_safety_bubble").expect("item_safety_bubble");
    let tier = neutral_tier_of(bubble).expect("Safety Bubble tier");
    let key = master_key_for_neutral(1, HeroId::AXE, 7, tier, bubble, None, false);
    let (mut srv_sb, [own_sb, foe_sb]) = TestServer::builder()
        .arena_defaults()
        .neutral_items(true)
        .seed(7)
        .master_key(key)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    srv_sb
        .hero(foe_sb)
        .craft_neutral_item(tier, bubble, None, false);
    let mark_sb = srv_sb.checkpoint();
    srv_sb.wait_until(secs(6.0), "Safety Bubble charges full", |s| {
        s.view(foe_sb)
            .barriers
            .iter()
            .any(|b| b.inflictor == Some(Inflictor::Item(bubble)) && b.remaining == b.maximum)
    });
    let sb = srv_sb.view(foe_sb).barriers.clone();
    assert_eq!(sb.len(), 1);
    assert_eq!(sb[0].kind, BarrierKind::All);
    assert_eq!(sb[0].effect, None);
    assert!(
        srv_sb
            .view_of(own_sb)
            .seat_hero(foe_sb)
            .unwrap()
            .barriers
            .is_empty()
    );

    srv_sb.hero(own_sb).damage_on(foe_sb, 40, DamageKind::Pure);
    let worn = srv_sb.view(foe_sb).barriers.clone();
    assert_eq!(worn.len(), 1);
    assert!(worn[0].remaining < sb[0].maximum);
    assert!(
        srv_sb
            .view_of(own_sb)
            .seat_hero(foe_sb)
            .unwrap()
            .barriers
            .is_empty()
    );
    srv_sb.assert_all_replay_parity_since(mark_sb);
}

#[test]
fn map_rule_buff_sources_item_forced_motion_inflictors_and_courier_roles_match_replay() {
    // 1) Map-rule buff sources: FountainAura, BackdoorProtection, OutpostGuard, TowerGuard, Fortified.
    let (mut srv, [rad, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .keep_fountain_linger()
        .with_replay_parity()
        .with_spectator()
        .rule(|r| {
            r.objectives = ObjectiveSet::of(ObjectiveKind::Outposts);
        })
        .seats([
            SeatSpec::radiant(HeroId::AXE),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN),
        ])
        .build();

    let mark = srv.checkpoint();
    srv.advance(ms(100));
    let t1_pos = rules::RADIANT_TOWERS[0].2;
    let t2_pos = rules::RADIANT_TOWERS[1].2;
    let outpost_pos = map_of(DOTA_ID)
        .outposts
        .iter()
        .find(|o| o.home == Team::Radiant)
        .unwrap()
        .at;
    let t1 = srv
        .find_unit(rad, |u| {
            u.kind == UnitKind::Tower && u.pos.within(t1_pos, Fixed::from_int(64))
        })
        .expect("Radiant T1");
    let t2 = srv
        .find_unit(rad, |u| {
            u.kind == UnitKind::Tower && u.pos.within(t2_pos, Fixed::from_int(64))
        })
        .expect("Radiant T2");
    let outpost = srv
        .find_unit(rad, |u| {
            u.kind == UnitKind::Outpost && u.pos.within(outpost_pos, Fixed::from_int(64))
        })
        .expect("Radiant Outpost");

    assert_eq!(
        effect_inflictor(srv.view(rad).as_view(), EffectId::FOUNTAIN),
        Some(Inflictor::MapRule(MapRuleSource::FountainAura))
    );
    assert_eq!(
        effect_inflictor(srv.unit_view(t2).as_view(), EffectId::BACKDOOR_PROTECTION),
        Some(Inflictor::MapRule(MapRuleSource::BackdoorProtection))
    );
    assert_eq!(
        effect_inflictor(srv.unit_view(outpost).as_view(), EffectId::CAPTURE_GUARD),
        Some(Inflictor::MapRule(MapRuleSource::OutpostGuard))
    );

    // Move beside T1 for TowerGuard, refresh + activate Glyph for Fortified.
    srv.hero(rad).at(t1_pos + Vec2::from_ints(120, 0));
    srv.hero(dire).at(t1_pos + Vec2::from_ints(500, 0));
    srv.wait_until(secs(2.0), "Axe receives TowerGuard aura", |s| {
        s.view(rad).has_effect(EffectId::GUARDED)
    });
    assert_eq!(
        effect_inflictor(srv.view(rad).as_view(), EffectId::GUARDED),
        Some(Inflictor::MapRule(MapRuleSource::TowerGuard))
    );
    srv.hero(rad).refresh().glyph();
    assert_eq!(
        effect_inflictor(srv.unit_view(t1).as_view(), EffectId::FORTIFIED),
        Some(Inflictor::MapRule(MapRuleSource::Fortified))
    );

    // 2) Item actives + item forced motion inflictors: BKB, Force Staff, Eul's Cyclone.
    let bkb = item_by_key("item_black_king_bar").unwrap();
    let force = item_by_key("item_force_staff").unwrap();
    let euls = item_by_key("item_cyclone").unwrap();
    srv.hero(rad)
        .at(ARENA_WEST)
        .item(bkb)
        .item(force)
        .item(euls)
        .refresh();
    srv.hero(dire).at(ARENA_WEST + Vec2::from_ints(300, 0));

    srv.hero(rad).use_item(bkb).until_cast();
    assert_eq!(
        effect_inflictor(srv.view(rad).as_view(), ITEM_DEBUFF_IMMUNITY_EFFECT),
        Some(Inflictor::Item(bkb))
    );
    srv.hero(rad).use_item_on(force, rad).until_cast();
    assert_eq!(
        srv.view(rad).forced.expect("Force Staff push").inflictor,
        Some(Inflictor::Item(force))
    );
    srv.wait_until(secs(2.0), "Force Staff push finishes", |s| {
        s.view(rad).forced.is_none()
    });
    srv.hero(rad).use_item_on(euls, rad).until_cast();
    assert_eq!(
        effect_inflictor(srv.view(rad).as_view(), EffectId::CYCLONE),
        Some(Inflictor::Item(euls))
    );
    assert_eq!(
        srv.view(rad).forced.expect("Eul's cyclone").inflictor,
        Some(Inflictor::Item(euls))
    );

    // 3) Courier ability roles public across own, enemy, spectator, replay, and CourierCommand::Deliver.
    assert!(
        srv.view(rad)
            .abilities
            .iter()
            .all(|a| a.courier_role.is_none())
    );
    let cour = srv.courier_unit(rad);
    srv.unit(cour).at(ARENA_WEST + Vec2::from_ints(200, 0));
    let roles_of = |u: &UnitView| -> Vec<CourierAbilityRole> {
        u.abilities.iter().filter_map(|a| a.courier_role).collect()
    };
    let rad_roles = roles_of(srv.unit_view(cour).as_view());
    assert!(rad_roles.contains(&CourierAbilityRole::ReturnToBase));
    assert!(rad_roles.contains(&CourierAbilityRole::TakeStash));
    assert!(rad_roles.contains(&CourierAbilityRole::Deliver));
    assert!(rad_roles.contains(&CourierAbilityRole::SpeedBurst));
    assert!(rad_roles.contains(&CourierAbilityRole::Shield));
    let dire_cour = srv
        .view_of(dire)
        .units()
        .find(|u| u.kind == UnitKind::Courier && u.team == Team::Radiant)
        .expect("Dire sees courier");
    assert_eq!(roles_of(dire_cour.as_view()), rad_roles);
    let deliver = CourierCommand::Deliver
        .order(srv.session(rad))
        .expect("Deliver command");
    let deliver_slot = u8::try_from(
        srv.unit_view(cour)
            .abilities
            .iter()
            .position(|a| a.courier_role == Some(CourierAbilityRole::Deliver))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(deliver.unit, Some(srv.unit_view(cour).id));
    assert_eq!(
        deliver.order,
        Order::Cast {
            slot: AbilitySlot(deliver_slot),
            target: Target::None,
        }
    );
    srv.assert_all_replay_parity_since(mark);
}

#[test]
fn deny_eligibility_creeps_wards_towers_muerta_ethereal_and_hero_dots_match_replay() {
    // 1) Creep (<50%), Observer Ward (full HP), and T1 Tower (<10%) are own-side-only AnyAlly.
    let (mut srv, [axe, dire]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .item(ItemId::OBSERVER_WARD),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN).at(ARENA_EAST),
        ])
        .build();

    let mark = srv.checkpoint();
    srv.hero(axe).cheat(Cheat::CreateCreeps {
        enemy: false,
        at: ARENA_WEST + Vec2::from_ints(120, 0),
    });
    let creep = srv
        .find_unit(axe, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .expect("Radiant melee creep");
    let c_max = srv.unit_view(creep).max_hp;
    assert_eq!(
        srv.unit_view(creep).deny,
        None,
        "full HP creep not deniable"
    );
    srv.hero(axe).damage_on(
        creep,
        u16::try_from(c_max * 6 / 10).unwrap(),
        DamageKind::Pure,
    );
    assert_eq!(srv.unit_view(creep).deny, Some(DenyEligibility::AnyAlly));
    assert!(
        srv.view_of(dire)
            .units()
            .filter(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Radiant)
            .all(|u| u.deny.is_none())
    );

    // Planted Observer Ward is immediately AnyAlly to own side, None to enemy.
    srv.hero(axe)
        .use_item_on(
            ItemId::OBSERVER_WARD,
            ARENA_WEST + Vec2::from_ints(150, 150),
        )
        .until_cast();
    let ward = srv
        .find_unit(axe, |u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
        .expect("planted ward");
    assert_eq!(srv.unit_view(ward).deny, Some(DenyEligibility::AnyAlly));
    assert_eq!(
        srv.view_of(dire)
            .units()
            .find(|u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
            .unwrap()
            .deny,
        None
    );

    // T1 tower: 15% HP -> None; 8% HP -> AnyAlly own side, None enemy.
    let t1_pos = rules::RADIANT_TOWERS[0].2;
    let tower = srv
        .find_unit(axe, |u| {
            u.kind == UnitKind::Tower && u.pos.within(t1_pos, Fixed::from_int(64))
        })
        .expect("Radiant T1");
    let t_max = srv.unit_view(tower).max_hp;
    srv.deal_damage_unit(axe, tower, t_max * 85 / 100, DamageKind::Pure);
    assert_eq!(srv.unit_view(tower).deny, None, "15% tower not deniable");
    srv.deal_damage_unit(axe, tower, t_max * 7 / 100, DamageKind::Pure);
    assert_eq!(srv.unit_view(tower).deny, Some(DenyEligibility::AnyAlly));
    assert_eq!(
        srv.view_of(dire)
            .units()
            .find(|u| u.kind == UnitKind::Tower && u.pos.within(t1_pos, Fixed::from_int(64)))
            .unwrap()
            .deny,
        None
    );
    srv.assert_all_replay_parity_since(mark);

    // 2) Muerta Pierce the Veil excludes Muerta from allied tower deny (`Only([cm])`), AND
    //    ethereal <50% allied creep permits ONLY Muerta after learning Pierce the Veil!
    let (mut srv_m, [muerta, cm, pugna, dire_m]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA).at(ARENA_WEST).level(18),
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(18),
            SeatSpec::radiant(HeroId::PUGNA)
                .at(ARENA_WEST + Vec2::from_ints(0, 150))
                .level(18)
                .learn(AbilityId::DECREPIFY, 4),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let mark_m = srv_m.checkpoint();
    srv_m.hero(muerta).cheat(Cheat::CreateCreeps {
        enemy: false,
        at: ARENA_WEST + Vec2::from_ints(200, 0),
    });
    let creep_m = srv_m
        .find_unit(muerta, |u| {
            u.kind == UnitKind::CreepMelee && u.team == Team::Radiant
        })
        .unwrap();
    let cm_max = srv_m.unit_view(creep_m).max_hp;
    srv_m.hero(muerta).damage_on(
        creep_m,
        u16::try_from(cm_max * 6 / 10).unwrap(),
        DamageKind::Pure,
    );
    srv_m
        .hero(pugna)
        .cast_on(AbilityId::DECREPIFY, creep_m)
        .until_cast();
    // Before Muerta learns Pierce the Veil, nobody can deny the ethereal creep.
    assert_eq!(srv_m.unit_view(creep_m).deny, None);

    srv_m.hero(muerta).learn(AbilityId::PIERCE_THE_VEIL, 1);
    let muerta_id = srv_m.view(muerta).id;
    let cm_id = srv_m.view_of(muerta).seat_hero(cm).unwrap().id;
    let pugna_id = srv_m.view_of(muerta).seat_hero(pugna).unwrap().id;
    assert_eq!(
        srv_m.unit_view(creep_m).deny,
        Some(DenyEligibility::Only(vec![muerta_id])),
        "only Muerta with Pierce the Veil may deny an ethereal creep"
    );
    assert_eq!(
        srv_m
            .view_of(dire_m)
            .units()
            .find(|u| u.kind == UnitKind::CreepMelee && u.team == Team::Radiant)
            .unwrap()
            .deny,
        None
    );

    // Bring Radiant T1 to 8% HP, activate Pierce the Veil -> excludes Muerta (`Only([cm, pugna])`).
    let t1_m = srv_m
        .find_unit(muerta, |u| {
            u.kind == UnitKind::Tower && u.pos.within(t1_pos, Fixed::from_int(64))
        })
        .unwrap();
    let t1_max = srv_m.unit_view(t1_m).max_hp;
    srv_m.deal_damage_unit(muerta, t1_m, t1_max * 92 / 100, DamageKind::Pure);
    assert_eq!(srv_m.unit_view(t1_m).deny, Some(DenyEligibility::AnyAlly));
    srv_m
        .hero(muerta)
        .cast(AbilityId::PIERCE_THE_VEIL)
        .until_cast();
    let tower_deny = srv_m.unit_view(t1_m).deny.clone().expect("tower deniable");
    assert!(tower_deny.permits(cm_id) && tower_deny.permits(pugna_id));
    assert!(
        !tower_deny.permits(muerta_id),
        "Pierce the Veil blocks attacking structures"
    );
    srv_m.assert_all_replay_parity_since(mark_m);

    // 3) Hero deny: plain 20% None -> QoP Shadow Strike AnyAlly -> BKB suppresses -> Doom pierces!
    let bkb = item_by_key("item_black_king_bar").unwrap();
    let (mut srv_h, [victim, qop, doom]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(18)
                .item(bkb),
            SeatSpec::dire(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(18)
                .learn(AbilityId::SHADOW_STRIKE, 1),
            SeatSpec::dire(HeroId::DOOM_BRINGER)
                .at(ARENA_WEST + Vec2::from_ints(0, 250))
                .level(18)
                .learn(AbilityId::DOOM, 1),
        ])
        .build();
    srv_h.hero(victim).set_pools(20, 100);
    assert_eq!(srv_h.view(victim).deny, None);

    srv_h
        .hero(qop)
        .cast_on(AbilityId::SHADOW_STRIKE, victim)
        .until_hit();
    srv_h.hero(victim).set_pools(20, 100);
    assert_eq!(srv_h.view(victim).deny, Some(DenyEligibility::AnyAlly));
    assert_eq!(srv_h.view_of(qop).seat_hero(victim).unwrap().deny, None);

    srv_h.hero(victim).use_item(bkb).until_cast();
    srv_h.hero(victim).set_pools(20, 100);
    assert_eq!(
        srv_h.view(victim).deny,
        None,
        "BKB suppresses Shadow Strike deny"
    );

    srv_h
        .hero(doom)
        .cast_on(AbilityId::DOOM, victim)
        .until_cast();
    srv_h.hero(victim).set_pools(20, 100);
    assert_eq!(
        srv_h.view(victim).deny,
        Some(DenyEligibility::AnyAlly),
        "piercing Doom permits deny even under BKB"
    );
    assert_eq!(srv_h.view_of(doom).seat_hero(victim).unwrap().deny, None);
}

#[test]
fn effective_controls_immunity_piercing_overlap_hex_cyclone_hook_and_fog_match_replay() {
    // 1) Stun, Silence, Root, Disarm via Cheat::Stun / Cheat::Control, plus non-controlling effect.
    let (mut srv, [own, foe]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(ARENA_WEST).level(18),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18),
        ])
        .build();
    let mark = srv.checkpoint();
    for (ctrl, flag) in [
        (ControlKind::Silence, StatusFlags::SILENCED),
        (ControlKind::Root, StatusFlags::ROOTED),
        (ControlKind::Disarm, StatusFlags::DISARMED),
    ] {
        srv.hero(own).control(foe, ctrl, secs(2.0));
        for viewer in [own, foe] {
            let u = srv.view_of(viewer).seat_hero(foe).unwrap();
            assert!(
                u.effects.iter().any(|e| e.effective_controls == flag),
                "{ctrl:?} must publish effective_controls={flag}"
            );
            assert_eq!(u.statuses.bits & flag, flag);
        }
        srv.advance(secs(2.2));
    }

    // 2) Hostile stun dormant under Debuff Immunity, then resumes when immunity ends.
    srv.hero(foe).spell_immune(secs(0.3));
    srv.hero(own).stun(foe, secs(3.0));
    for viewer in [own, foe] {
        let u = srv.view_of(viewer).seat_hero(foe).unwrap();
        let stun = u.effect(EffectId::STUNNED).expect("dormant stun visible");
        assert_eq!(stun.effective_controls, 0, "dormant under immunity");
        assert_eq!(u.statuses.bits & StatusFlags::STUNNED, 0);
    }
    srv.advance(secs(0.5));
    for viewer in [own, foe] {
        let u = srv.view_of(viewer).seat_hero(foe).unwrap();
        let stun = u.effect(EffectId::STUNNED).expect("stun resumed");
        assert_eq!(stun.effective_controls, StatusFlags::STUNNED);
        assert_eq!(u.statuses.bits & StatusFlags::STUNNED, StatusFlags::STUNNED);
    }
    srv.assert_all_replay_parity_since(mark);

    // 3) Piercing stun (Abyssal Blade) holds while target is Debuff Immune; overlapping stuns each
    //    report STUNNED for their own independent timers.
    let abyssal = item_by_key("item_abyssal_blade").unwrap();
    let (mut srv_p, [caster, target]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .level(18)
                .item(abyssal),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(18),
        ])
        .build();
    let mark_p = srv_p.checkpoint();
    srv_p.hero(target).spell_immune(secs(5.0));
    srv_p.hero(caster).stun(target, secs(4.0)); // non-piercing -> dormant
    srv_p.hero(caster).use_item_on(abyssal, target).until_cast(); // piercing -> holds!
    let t_u = srv_p.view(target);
    assert_eq!(t_u.effect(EffectId::STUNNED).unwrap().effective_controls, 0);
    assert!(
        t_u.effects.iter().any(
            |e| e.id != EffectId::STUNNED && (e.effective_controls & StatusFlags::STUNNED) != 0
        ),
        "piercing Abyssal stun holds during spell immunity: {:?}",
        t_u.effects
    );
    assert!(t_u.is_stunned());
    srv_p.assert_all_replay_parity_since(mark_p);

    // 4) Lion Hex tells HEXED | SILENCED | DISARMED | MUTED; Eul's Cyclone holds STUNNED | MUTED
    //    on effect while unit.statuses & CONTROLS == MUTED.
    let (mut srv_hx, [lion, foe_hx]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::HEX, 4)
                .item(ItemId::CYCLONE),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(18),
        ])
        .build();
    srv_hx
        .hero(lion)
        .cast_on(AbilityId::HEX, foe_hx)
        .until_cast();
    let must =
        StatusFlags::HEXED | StatusFlags::SILENCED | StatusFlags::DISARMED | StatusFlags::MUTED;
    for viewer in [lion, foe_hx] {
        let u = srv_hx.view_of(viewer).seat_hero(foe_hx).unwrap();
        let hex = u.effect(EffectId::LION_VOODOO).expect("Lion Voodoo");
        assert_eq!(hex.effective_controls & must, must);
        assert_eq!(
            hex.effective_controls,
            u.statuses.bits & StatusFlags::CONTROLS
        );
    }
    srv_hx.wait_for_effect_end(foe_hx, EffectId::LION_VOODOO, secs(6.0));
    srv_hx
        .hero(lion)
        .use_item_on(ItemId::CYCLONE, foe_hx)
        .until_cast();
    for viewer in [lion, foe_hx] {
        let u = srv_hx.view_of(viewer).seat_hero(foe_hx).unwrap();
        let lift = u.effect(EffectId::CYCLONE).expect("Cyclone");
        assert_eq!(
            lift.effective_controls,
            StatusFlags::STUNNED | StatusFlags::MUTED
        );
        assert_eq!(u.statuses.bits & StatusFlags::CONTROLS, StatusFlags::MUTED);
    }

    // 5) Pudge Meat Hook self followthrough (`HookFollowthrough`): wearer-only STUNNED without an
    //    effect row in live views, spectator sees HOOK_FOLLOWTHROUGH, enemy sees neither.
    let (mut srv_hk, [pudge_hk, axe_hk]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let mark_hk = srv_hk.checkpoint();
    srv_hk
        .hero(pudge_hk)
        .cast_on(AbilityId::MEAT_HOOK, ARENA_WEST + Vec2::from_ints(0, 600))
        .until_cast();
    srv_hk.wait_until(secs(1.0), "Pudge enters HookFollowthrough", |s| {
        s.full_view()
            .seat_hero(pudge_hk)
            .is_some_and(|u| u.has_effect(EffectId::HOOK_FOLLOWTHROUGH))
    });
    assert!(
        !srv_hk
            .view(pudge_hk)
            .has_effect(EffectId::HOOK_FOLLOWTHROUGH),
        "own view hides HOOK_FOLLOWTHROUGH effect row"
    );
    assert!(
        srv_hk.view(pudge_hk).is_stunned(),
        "wearer side knows Pudge is stunned"
    );
    assert!(
        !srv_hk
            .view_of(axe_hk)
            .seat_hero(pudge_hk)
            .unwrap()
            .is_stunned(),
        "opponent does not see wearer-only HookFollowthrough stun"
    );
    assert_eq!(
        srv_hk
            .full_view()
            .seat_hero(pudge_hk)
            .unwrap()
            .effect(EffectId::HOOK_FOLLOWTHROUGH)
            .unwrap()
            .effective_controls,
        StatusFlags::STUNNED | StatusFlags::MUTED
    );
    srv_hk.assert_all_replay_parity_since(mark_hk);

    // 6) Fogged unit hides controls from opponent in live view and replay.
    let (mut srv_fg, [r_fg, d_fg]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE).at(Vec2::from_ints(4500, 4500)),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(10500, 10500)),
        ])
        .build();
    let mark_fg = srv_fg.checkpoint();
    srv_fg.hero(d_fg).stun(d_fg, secs(3.0));
    assert!(srv_fg.view_of(r_fg).seat_hero(d_fg).is_none());
    assert_eq!(
        srv_fg
            .view(d_fg)
            .effect(EffectId::STUNNED)
            .unwrap()
            .effective_controls,
        StatusFlags::STUNNED
    );
    srv_fg.assert_all_replay_parity_since(mark_fg);
}

#[test]
fn unholy_strength_ramp_stacks_and_borrowed_max_hp_match_through_armlet_and_sabatons_toggles() {
    for item in [ItemId::ARMLET, ItemId::BERSERKERS_SABATONS] {
        let (mut srv, [sven, _puck]) = TestServer::builder()
            .map(DOTA_ID)
            .no_creeps()
            .seats([
                SeatSpec::radiant(HeroId::SVEN).item(item),
                SeatSpec::dire(HeroId::PUCK),
            ])
            .build();
        srv.start_game();
        let base_max_hp = srv.view(sven).max_hp;
        assert_eq!(srv.view(sven).effect(EffectId::UNHOLY_STRENGTH), None);

        // Toggle ON: Unholy Strength stacks ramp smoothly to UNHOLY_RAMP_TICKS and max_hp rises
        // by exact borrowed health (`bota_core::unholy_borrowed_hp(item, ramp)`).
        srv.hero(sven).use_item(item).until_cast();
        srv.wait_until(secs(2.0), "Unholy Strength reaches full ramp", |s| {
            s.view(sven).effect_stacks(EffectId::UNHOLY_STRENGTH)
                == Some(u32::from(UNHOLY_RAMP_TICKS))
        });
        let full_borrowed = bota_core::unholy_borrowed_hp(item, UNHOLY_RAMP_TICKS).to_int();
        assert_eq!(
            srv.view(sven).max_hp - base_max_hp,
            full_borrowed,
            "{item:?} full-ramp max_hp delta must match unholy_borrowed_hp"
        );

        // Toggle OFF: Unholy Strength disappears and max_hp returns to base.
        srv.hero(sven).use_item(item).until_cast();
        assert_eq!(srv.view(sven).effect(EffectId::UNHOLY_STRENGTH), None);
        assert_eq!(
            srv.view(sven).max_hp,
            base_max_hp,
            "{item:?} off restores max_hp"
        );
    }
}
