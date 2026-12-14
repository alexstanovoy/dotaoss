//! Protocol-only causal E2E tests for Slark (`npc_dota_hero_slark`, Dota 7.42a).

use crate::common::*;
use dotaoss_core::Talent;
use dotaoss_proto::Target;
use dotaoss_testkit::{arena_offset, dist, without_handles};

fn me() -> Seat {
    Seat::rad(Hero::SLARK)
}

#[test]
fn slark_dark_pact_delay_pulses_strong_dispel_and_non_lethal_self_damage() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::DARK_PACT, 4).pools(1, 100),
        pudge_at(260),
    );
    let mark = s.checkpoint();
    let foe_hp_before = s.view(foe).hp;

    s.hero(hero).cast(Ab::DARK_PACT).until_cast();
    // Stun during the 1.5s delay; Dark Pact still pulses and Strong Dispels it.
    s.hero(foe).control(hero, ControlKind::Stun, 4.s());
    s.expect_status(hero, Sf::STUNNED);

    s.advance(1.3.s());
    s.expect_status(hero, Sf::STUNNED);

    s.wait_status_end(hero, Sf::STUNNED);
    s.wait_effect_end(hero, Ef::DARK_PACT);
    assert!(
        s.is_alive(hero) && s.view(hero).hp >= 1,
        "self-damage is non-lethal"
    );
    // L4 deals 300 in ten pulses. Separate the hits from Pudge's passive regeneration.
    let pulse = (30 * (10000 - s.view(foe).magic_resist_bp()) + 9999) / 10000;
    assert_eq!(
        s.events_for(hero)
            .since(mark)
            .damaged(foe)
            .by(Ab::DARK_PACT)
            .amounts(),
        [pulse; 10]
    );
    assert!(s.view(foe).hp < foe_hp_before);
}

#[test]
fn slark_dark_pact_talents_reduce_cooldown_and_boost_damage() {
    let (mut s, [hero, foe]) = duel(me().level(15).learn(Ab::DARK_PACT, 4), pudge_at(200));

    s.hero(hero).cast(Ab::DARK_PACT).until_cast();
    let cd_base = s.view(hero).ability_cooldown_remaining(Ab::DARK_PACT);

    s.hero(foe).refresh();
    let foe_hp_before = s.view(foe).hp;
    s.hero(hero)
        .talent(Talent::DarkPactCooldown)
        .talent(Talent::DarkPactDamage)
        .refresh()
        .cast(Ab::DARK_PACT)
        .until_cast();
    let cd_tal = s.view(hero).ability_cooldown_remaining(Ab::DARK_PACT);
    assert!(
        cd_base > cd_tal && cd_base - cd_tal >= 700.ms() && cd_base - cd_tal <= 800.ms(),
        "L10R reduces Dark Pact CD by 0.75s ({cd_base:?} -> {cd_tal:?})"
    );

    s.wait_effect_end(hero, Ef::DARK_PACT);
    let foe_lost = foe_hp_before - s.view(foe).hp;
    assert!(
        foe_lost >= 250,
        "L15R boosts Dark Pact damage, got {foe_lost}"
    );
}

#[test]
fn slark_pounce_leaps_latches_leashes_clamps_movement_and_blocks_blink() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::POUNCE, 4),
        dire(Hero::PUDGE, 300).item(Item::BLINK_DAGGER),
    );

    s.hero(hero)
        .cast(Ab::POUNCE)
        .until_effect(foe, Ef::POUNCE_LEASH);
    s.expect_status(foe, Sf::LEASHED);
    assert_eq!(
        s.view(hero).effect_count(Ef::ESSENCE_SHIFT_BUFF),
        4,
        "L4 Pounce applies 4 Essence Shift stacks on latch"
    );

    // Leash blocks Blink Dagger.
    let anchor = s.view(foe).pos;
    let blink_try = s
        .hero(foe)
        .try_use_item_on(Item::BLINK_DAGGER, arena_east(1200));
    assert!(!blink_try.is_accepted() || s.view(foe).pos == anchor);
    assert_eq!(s.view(foe).pos, anchor, "Pounce leash blocks Blink Dagger");

    // Walking away from anchor is clamped to leash radius (400).
    s.hero(foe).move_to(anchor + Vec2::from_ints(1500, 0));
    s.advance(2.s());
    let after = s.view(foe).pos;
    assert!(
        after.within(anchor, Fixed::from_int(401)) && !after.within(anchor, Fixed::from_int(380)),
        "leashed foe stops at leash_radius 400 (anchor={anchor:?}, after={after:?})"
    );
}

#[test]
fn slark_pounce_scepter_grants_two_charges_and_longer_distance() {
    let (mut s, [hero, _foe]) = arena_facing([
        me().level(12).learn(Ab::POUNCE, 4).scepter(),
        pudge_at(2000),
    ]);
    let start = s.view(hero).pos;
    s.hero(hero).cast(Ab::POUNCE).until_cast();
    s.wait_forced_move_end(hero);
    let after_first = s.view(hero).pos;
    assert_eq!(
        after_first,
        start + Vec2::from_ints(900, 0),
        "Scepter Pounce leaps 900u"
    );

    // 2nd charge is immediately ready.
    s.hero(hero).cast(Ab::POUNCE).until_cast();
    s.wait_forced_move_end(hero);
    assert_eq!(
        s.view(hero).pos,
        after_first + Vec2::from_ints(900, 0),
        "Scepter 2nd Pounce charge leaps 900u"
    );
}

#[test]
fn slark_pounce_latch_radius_includes_target_bound_radius() {
    // Perpendicular offset 140u (<= 120 + 24 = 144u) latches; 150u (> 144u) does not.
    for (offset_y, should_latch) in [(140, true), (150, false)] {
        let (mut s, [hero, foe]) = arena_facing([
            me().level(7).learn(Ab::POUNCE, 4).held(),
            pudge_at(300).item("item_invis_sword"),
        ]);
        s.hero(hero).disarm_self(3.s());
        // Hide foe via Shadow Blade so Slark cannot auto-face offset_y before Pounce.
        s.hero(foe).use_item("item_invis_sword").until_cast();
        s.wait_status(foe, Sf::INVISIBLE);
        s.hero(foe).at(arena_east(1500)).hold();
        s.hero(hero)
            .at(ARENA_WEST)
            .stop()
            .face_toward(arena_east(300));
        let rad = (f64::from(s.view(hero).facing.brads) * std::f64::consts::TAU) / 65_536.0;
        let (cos, sin) = (rad.cos(), rad.sin());
        let dx = (300.0 * cos - f64::from(offset_y) * sin).round() as i32;
        let dy = (300.0 * sin + f64::from(offset_y) * cos).round() as i32;
        s.hero(foe).at(arena_offset(dx, dy)).hold().root_self(3.s());
        s.hero(hero).face_toward(arena_east(300));

        let foe_start = s.view(foe).pos;
        s.hero(hero)
            .cast(Ab::POUNCE)
            .until_cast()
            .root_self(1.5.s());
        s.wait_forced_move_end(hero);
        assert_eq!(s.view(foe).pos, foe_start);
        assert_eq!(
            s.view(foe).has_effect(Ef::POUNCE_LEASH),
            should_latch,
            "Pounce latch at perpendicular offset {offset_y}u (expected {should_latch})"
        );
    }
}

#[test]
fn slark_saltwater_shiv_manual_autocast_stacking_and_basic_dispel() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(7).learn(Ab::SALTWATER_SHIV, 4),
        pudge_at(120).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    let slark_ms = s.view(hero).move_speed.to_int();
    let foe_ms = s.view(foe).move_speed.to_int();

    // 1. Manual cast steals +16 flat MS.
    s.hero(hero)
        .cast_on(Ab::SALTWATER_SHIV, foe)
        .until_effect(foe, Ef::SALTWATER_SHIV_DEBUFF)
        .stop();
    assert_eq!(s.view(hero).move_speed.to_int(), slark_ms + 16);
    assert_eq!(s.view(foe).move_speed.to_int(), foe_ms - 16);

    // 2. After cooldown (7.5s), autocast attack stacks independently to +32 / -32.
    s.wait_ready(hero, Ab::SALTWATER_SHIV);
    s.hero(hero)
        .toggle_auto(Ab::SALTWATER_SHIV)
        .attack(foe)
        .until_hit()
        .stop();
    assert_eq!(s.view(hero).move_speed.to_int(), slark_ms + 32);
    assert_eq!(s.view(foe).move_speed.to_int(), foe_ms - 32);

    // 3. Basic dispel removes enemy debuff.
    s.dispel(foe, false, false);
    assert_eq!(s.view(foe).move_speed.to_int(), foe_ms);
}

#[test]
fn slark_essence_shift_innate_drains_pierces_bkb_breaks_and_steals_permanent_agi() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(30).talent(Talent::EssenceShiftAgility),
        pudge_at(120).level(30).passive(),
    ])
    .fixed_respawn(0.5.s())
    .facing_each_other()
    .build();
    let slark_agi = s.view(hero).attributes.agility.to_int();
    let foe_str = s.view(foe).attributes.strength.to_int();

    // Pierces BKB and stacks +4 AGI/hit with L25 talent.
    s.hero(foe).spell_immune(2.s());
    for _ in 0..2 {
        s.hero(hero).attack(foe).until_hit();
    }
    s.hero(hero).stop();
    let stacks_before_break = s.view(hero).effect_count(Ef::ESSENCE_SHIFT_BUFF);
    assert!(stacks_before_break >= 2);
    assert!(s.view(hero).attributes.agility.to_int() >= slark_agi + 8);
    assert!(s.view(foe).attributes.strength.to_int() <= foe_str - 2);

    // Break prevents gaining new Essence Shift stacks.
    s.break_passives(hero, 1.s());
    s.hero(hero).attack(foe).until_hit().stop();
    assert_eq!(
        s.view(hero).effect_count(Ef::ESSENCE_SHIFT_BUFF),
        stacks_before_break
    );

    // Killing Essence-Shifted foe within 300 radius grants +1 permanent Agility stack.
    s.wait_status_end(hero, Sf::BROKEN);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.kill_credited(hero, foe);
    s.wait_death(foe);
    assert_eq!(
        s.view(hero).effect_stacks(Ef::ESSENCE_SHIFT_PERMANENT),
        Some(1)
    );

    // Permanent Essence Shift survives Slark's death & respawn.
    s.wait_respawn(foe);
    s.deal_damage(foe, hero, 10_000, Dk::Pure);
    s.wait_death(hero);
    s.wait_respawn(hero);
    assert_eq!(
        s.view(hero).effect_stacks(Ef::ESSENCE_SHIFT_PERMANENT),
        Some(1)
    );
    assert_eq!(s.view(hero).attributes.agility.to_int(), slark_agi + 1);
    assert!(
        dotaoss_core::effect_def(Ef::ESSENCE_SHIFT_DEBUFF)
            .unwrap()
            .kept_through_death
    );
}

#[test]
fn slark_dark_pact_clears_on_caster_death_during_delay() {
    let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::DARK_PACT, 4), pudge_at(200));
    s.hero(hero)
        .cast(Ab::DARK_PACT)
        .until_effect(hero, Ef::DARK_PACT);

    assert_no_ab_dmg(&mut s, foe, foe, Ab::DARK_PACT, |s| {
        s.deal_damage(foe, hero, 10_000, Dk::Pure);
        s.wait_death(hero);
        s.advance(2.5.s());
    });
}

#[test]
fn slark_shadow_dance_active_barracuda_unseen_and_neutral_disable() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(20)
            .learn(Ab::SHADOW_DANCE, 3)
            .talent(Talent::ShadowDanceRegen)
            .talent(Talent::ShadowDanceAttackSpeed),
        pudge_at(200).item("item_gem"),
    ])
    .with_fog()
    .facing_each_other()
    .build();
    s.disarm_all(&[hero, foe], 15.s());

    // Seen by enemy -> Barracuda inactive.
    s.advance(0.7.s());
    s.expect_no_effect(hero, Ef::SHADOW_DANCE_PASSIVE_REGEN);

    // Active Shadow Dance: hidden even from Gem True Sight, +100 AS, Barracuda active.
    let as_before = s.view(hero).attack_speed;
    s.hero(hero)
        .cast(Ab::SHADOW_DANCE)
        .until_effect(hero, Ef::SHADOW_DANCE);
    assert!(
        !s.can_see(foe, hero),
        "Shadow Dance hides Slark even from Gem True Sight"
    );
    assert_eq!(s.view(hero).attack_speed, as_before + 100);
    s.wait_for_effect(hero, Ef::SHADOW_DANCE_PASSIVE_REGEN, 0.8.s());

    // Move foe 4000u away so Slark stays unseen after Shadow Dance expires.
    s.hero(foe).at(arena_east(4000));
    s.wait_effect_end(hero, Ef::SHADOW_DANCE);
    s.expect_effect(hero, Ef::SHADOW_DANCE_PASSIVE_REGEN);

    // Real neutral creep (Team::Neutral) damage disables Barracuda for 2.0s.
    s.spawn_neutrals();
    let camp_pos = dotaoss_core::map_of(dotaoss_core::DOTA_ID)
        .camps
        .iter()
        .find(|c| c.pos.x < Fixed::from_int(8000))
        .expect("Radiant neutral camp")
        .pos;
    s.hero(hero).at(camp_pos + Vec2::from_ints(-60, 0));
    s.wait_for_status_end(hero, Sf::DISARMED, 12.s());
    let neutral_id = s
        .view_of(hero)
        .units
        .iter()
        .filter(|u| u.team == Team::Neutral)
        .min_by_key(|u| u.pos.distance_squared(camp_pos))
        .expect("visible camp neutral")
        .id;
    let neutral = s.unit_handle(hero, neutral_id);
    let m_neut = s.checkpoint();
    s.hero(hero).attack(neutral).until_hit().disarm_self(4.s());
    s.wait_until(4.s(), "neutral camp creep damages Slark", |s| {
        s.events_for(hero).since(m_neut).damaged(hero).any()
    });
    s.wait_for_effect_end(hero, Ef::SHADOW_DANCE_PASSIVE_REGEN, 0.6.s());
}

#[test]
fn slark_depth_shroud_shard_hides_slark_and_allies() {
    let (mut s, [hero, foe, ally]) = TestServer::arena([
        me().shard(),
        pudge_at(300).item("item_gem"),
        Seat::rad(Hero::SVEN).east(80),
    ])
    .with_fog()
    .with_spectator()
    .passive()
    .build();

    s.hero(hero)
        .cast_on(Ab::DEPTH_SHROUD, arena_east(40))
        .until_cast();
    s.wait_until(
        1.s(),
        "Depth Shroud hides Slark and ally from True Sight",
        |s| !s.can_see(foe, hero) && !s.can_see(foe, ally),
    );
}

#[test]
fn slark_fog_privacy_and_determinism() {
    let run = || {
        let (mut s, [hero, foe]) = TestServer::arena([
            me().level(12)
                .skills(&[(Ab::DARK_PACT, 4), (Ab::SHADOW_DANCE, 2)])
                .shard(),
            pudge_at(200),
        ])
        .with_fog()
        .with_spectator()
        .build();
        s.hero(hero).cast(Ab::DARK_PACT).until_cast();
        s.hero(hero).cast(Ab::SHADOW_DANCE).until_cast();
        s.advance(2.s());
        (
            without_handles(s.full_view().as_view()),
            s.can_see(foe, hero),
        )
    };
    let (v1, seen1) = run();
    let (v2, seen2) = run();
    assert_eq!(v1, v2, "Slark simulation is strictly deterministic");
    assert!(!seen1 && !seen2, "Shadow Dance respects fog privacy");
}

#[test]
fn slark_saltwater_shiv_direct_cast_routes_through_unit_target_pipeline_and_charges_stick() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(7).learn(Ab::SALTWATER_SHIV, 4),
        pudge_at(120).item(Item::MAGIC_STICK).passive(),
    ]);

    // Invulnerable target rejects direct-cast Saltwater Shiv.
    s.hero(foe).invulnerable(true);
    let foe_id = s.entity_of(hero, foe).unwrap();
    s.hero(hero)
        .try_cast_on(Ab::SALTWATER_SHIV, Target::Unit(foe_id))
        .expect_any_rejected();
    s.hero(foe).invulnerable(false);

    // Normal direct-cast via Order::Cast charges enemy Magic Stick and applies debuff.
    s.hero(hero)
        .cast_on(Ab::SALTWATER_SHIV, foe)
        .until_effect(foe, Ef::SALTWATER_SHIV_DEBUFF);
    assert_eq!(s.view(foe).item(Item::MAGIC_STICK).charges, Some(1));
}

#[test]
fn slark_saltwater_shiv_respects_attack_cooldown() {
    let (mut s, [slark, axe]) = arena_of([me().learn(Ab::SALTWATER_SHIV, 1), axe_at(120)]);
    let hp0 = s.view(axe).hp;
    s.hero(slark).attack(axe).until_hit();
    let hp1 = s.view(axe).hp;
    assert!(hp1 < hp0);
    assert_no_dmg(&mut s, slark, axe, |s| {
        s.hero(slark).cast_on(Ab::SALTWATER_SHIV, axe);
        s.advance(70.ms());
    });
    assert!(s.view(axe).hp >= hp1);
    s.expect_no_effect(axe, Ef::SALTWATER_SHIV_DEBUFF);
}

#[test]
fn slark_saltwater_shiv_does_not_apply_debuff_on_missed_attack() {
    let (mut s, [slark, tinker]) = arena_of([
        me().learn(Ab::SALTWATER_SHIV, 1),
        dire(Hero::TINKER, 120).learn(Ab::LASER, 1),
    ]);
    s.hero(tinker)
        .cast_on(Ab::LASER, slark)
        .until_effect(slark, Ef::TINKER_LASER_BLIND);
    let hp0 = s.view(tinker).hp;
    let log = s.measure(tinker, |s| {
        s.hero(slark).cast_on(Ab::SALTWATER_SHIV, tinker);
        s.advance(0.7.s());
    });
    log.damaged(tinker).positive().assert_none();
    assert!(s.view(tinker).hp >= hp0);
    s.expect_no_effect(tinker, Ef::SALTWATER_SHIV_DEBUFF);
}

#[test]
fn slark_essence_shift_permanent_steal_reduces_slain_enemy_agility() {
    let (mut s, [slark, axe]) = arena_of([me(), axe_at(120).held()]);
    let base_agi = s.view(axe).attributes.agility;
    s.set_hp(axe, 90);
    s.hero(slark).attack(axe).until_death_of(axe);
    s.wait_effect(slark, Ef::ESSENCE_SHIFT_PERMANENT);
    s.hero(axe).respawn().hold();
    // Wait for temporary Essence Shift debuff (20s at L1) to expire so only permanent -1 AGI remains.
    s.wait_until(22.s(), "temporary Essence Shift debuff expires", |s| {
        s.view(axe)
            .effect_remainings(Ef::ESSENCE_SHIFT_DEBUFF)
            .is_empty()
    });
    assert_eq!(s.view(axe).attributes.agility, base_agi - Fixed::ONE);
}

#[test]
fn slark_pounce_leash_does_not_hold_debuff_immune_target() {
    let (mut s, [slark, axe]) = arena_of([
        me().learn(Ab::POUNCE, 1).facing(arena_east(180)),
        axe_at(180).items(["item_black_king_bar", "item_travel_boots"]),
    ]);
    s.hero(slark)
        .cast(Ab::POUNCE)
        .until_effect(axe, Ef::POUNCE_LEASH);
    let anchor = s.view(axe).pos;
    s.hero(axe)
        .use_item("item_black_king_bar")
        .until_cast()
        .move_to(east(anchor, 900));
    s.wait_until(2.s(), "BKB target walks past Pounce leash radius", |s| {
        dist_units(anchor, s.view(axe).pos) > 450
    });
    s.expect_status(axe, Sf::DEBUFF_IMMUNE);
    s.expect_effect(axe, Ef::POUNCE_LEASH);
}

/// Dota 7.36a+/7.42a: Force Staff cannot push or break Slark's Pounce Leash on a non-Debuff-Immune
/// target, while activating BKB suppresses Pounce Leash and allows Force Staff to push 600u.
#[test]
#[allow(clippy::float_arithmetic)]
fn force_staff_breaks_slark_pounce_leash() {
    let (mut s, [axe, slark]) = TestServer::arena([
        Seat::rad(Hero::AXE)
            .east(180)
            .items(["item_force_staff", "item_black_king_bar"]),
        dire(Hero::SLARK, 0)
            .level(7)
            .learn(Ab::POUNCE, 4)
            .facing(arena_east(180)),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(slark)
        .cast(Ab::POUNCE)
        .until_effect(axe, Ef::POUNCE_LEASH);

    let pos0 = s.view(axe).pos;
    s.hero(axe)
        .try_use_item_on(Item::FORCE_STAFF, axe)
        .allow_rejected();
    s.advance(0.1.s());
    s.expect_effect(axe, Ef::POUNCE_LEASH);
    assert!(
        dist(s.view(axe).pos, pos0) < 1e-3,
        "Force Staff must NOT displace leashed hero"
    );

    // Activate BKB to suppress non-piercing Pounce Leash, then Force Staff pushes full 600u.
    s.hero(axe)
        .use_item("item_black_king_bar")
        .until_cast()
        .use_item_on(Item::FORCE_STAFF, axe)
        .until_cast();
    s.wait_forced_move_end(axe);
    s.expect_no_effect(axe, Ef::POUNCE_LEASH);
    // Force Staff displaces 600 units. Round the f64 distance to the wire’s Q16.16 grid.
    assert_eq!(
        (dist(s.view(axe).pos, pos0) * 65536.0).round() as i64,
        600 * 65536
    );
}
