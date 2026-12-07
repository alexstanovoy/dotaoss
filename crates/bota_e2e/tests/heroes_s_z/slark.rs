//! Protocol-only causal E2E tests for Slark (`npc_dota_hero_slark`, Dota 7.42a).

use bota_core::Talent;
use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Target, Team,
    Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs, without_handles};

#[test]
fn slark_dark_pact_delay_pulses_strong_dispel_and_non_lethal_self_damage() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DARK_PACT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(260, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    s.hero(hero).set_pools(1, 100);
    let foe_hp_before = s.view(foe).hp;

    s.hero(hero).cast(AbilityId::DARK_PACT).until_cast();
    // Stun during the 1.5s delay; Dark Pact must still pulse and Strong Dispel it.
    s.hero(foe).control(hero, ControlKind::Stun, secs(4.0));
    assert!(s.view(hero).is_stunned());

    s.advance(secs(1.3));
    assert!(s.view(hero).is_stunned(), "stun remains during 1.5s delay");

    s.wait_until(secs(1.5), "Dark Pact pulses strong dispel stun", |srv| {
        !srv.view(hero).is_stunned()
    });
    s.advance(secs(1.1));
    assert!(
        s.is_alive(hero) && s.view(hero).hp >= 1,
        "Dark Pact self-damage is non-lethal"
    );
    let foe_lost = foe_hp_before - s.view(foe).hp;
    assert!(
        (200..=240).contains(&foe_lost),
        "expected ~225 net Dark Pact damage, got {foe_lost}"
    );
}

#[test]
fn slark_dark_pact_talents_reduce_cooldown_and_boost_damage() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::DARK_PACT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    s.hero(hero).cast(AbilityId::DARK_PACT).until_cast();
    let cd_base = s
        .view(hero)
        .ability_cooldown_remaining(AbilityId::DARK_PACT);

    s.hero(hero)
        .talent(Talent::DarkPactCooldown)
        .talent(Talent::DarkPactDamage)
        .refresh();
    s.hero(foe).refresh();
    let foe_hp_before = s.view(foe).hp;
    s.hero(hero).cast(AbilityId::DARK_PACT).until_cast();
    let cd_talented = s
        .view(hero)
        .ability_cooldown_remaining(AbilityId::DARK_PACT);
    assert!(
        cd_base > cd_talented
            && cd_base - cd_talented >= ms(700)
            && cd_base - cd_talented <= ms(800),
        "L10R talent reduces Dark Pact CD by 0.75s ({cd_base:?} -> {cd_talented:?})"
    );

    s.advance(secs(2.7));
    let foe_lost = foe_hp_before - s.view(foe).hp;
    assert!(
        foe_lost >= 250,
        "L15R talent boosts Dark Pact damage, got {foe_lost}"
    );
}

#[test]
fn slark_pounce_leaps_latches_leashes_clamps_movement_and_blocks_blink() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::POUNCE, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item(ItemId::BLINK_DAGGER),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));

    s.hero(hero)
        .cast(AbilityId::POUNCE)
        .until_effect(foe, EffectId::POUNCE_LEASH);
    assert!(s.view(foe).is_leashed());
    assert_eq!(
        s.view(hero)
            .effects
            .iter()
            .filter(|e| e.id == EffectId::ESSENCE_SHIFT_BUFF)
            .count(),
        4,
        "L4 Pounce applies 4 Essence Shift stacks on latch"
    );

    // Leash blocks Blink Dagger.
    let anchor = s.view(foe).pos;
    let blink_try = s
        .hero(foe)
        .try_use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(1200, 0));
    assert!(!blink_try.is_accepted() || s.view(foe).pos == anchor);
    assert_eq!(s.view(foe).pos, anchor, "Pounce leash blocks Blink Dagger");

    // Walking away from anchor is clamped to leash radius (400).
    s.hero(foe).move_to(anchor + Vec2::from_ints(1500, 0));
    s.advance(secs(2.0));
    let after = s.view(foe).pos;
    assert!(
        after.within(anchor, Fixed::from_int(401)) && !after.within(anchor, Fixed::from_int(380)),
        "leashed foe stops at leash_radius 400 from the anchor (anchor={anchor:?}, after={after:?})"
    );
}

#[test]
fn slark_pounce_scepter_grants_two_charges_and_longer_distance() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::POUNCE, 4)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    let start = s.view(hero).pos;
    s.hero(hero).cast(AbilityId::POUNCE).until_cast();
    s.advance(secs(0.8));
    let after_first = s.view(hero).pos;
    assert_eq!(
        after_first,
        start + Vec2::from_ints(900, 0),
        "Scepter Pounce leaps 900 units"
    );

    // 2nd charge is immediately ready.
    s.hero(hero).cast(AbilityId::POUNCE).until_cast();
    s.advance(secs(0.8));
    assert_eq!(
        s.view(hero).pos,
        after_first + Vec2::from_ints(900, 0),
        "Scepter 2nd Pounce charge leaps 900 units"
    );
}

#[test]
fn slark_pounce_latch_radius_includes_target_bound_radius() {
    // Perpendicular offset 140u (<= 120 + 24 = 144u) latches; 150u (> 144u) does not.
    for (offset_y, should_latch) in [(140, true), (150, false)] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::SLARK)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::POUNCE, 4),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(300, 0))
                    .item("item_invis_sword"),
            ])
            .build();
        s.hero(hero).hold();
        s.hero(hero).control(hero, ControlKind::Disarm, secs(3.0));
        // Hide foe via Shadow Blade so Slark cannot auto-face toward offset_y before Pounce;
        // Pounce latches invisible enemy heroes within POUNCE_RADIUS (120) + bound (24) = 144u.
        s.hero(foe).use_item("item_invis_sword").until_cast();
        s.wait_until(secs(1.0), "foe invisible", |srv| {
            srv.view(foe).is_invisible()
        });
        s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1500, 0)).hold();
        s.hero(hero)
            .at(ARENA_WEST)
            .stop()
            .face_toward(ARENA_WEST + Vec2::from_ints(300, 0));
        let rad = (f64::from(s.view(hero).facing.brads) * std::f64::consts::TAU) / 65_536.0;
        let (cos, sin) = (rad.cos(), rad.sin());
        let dx = (300.0 * cos - f64::from(offset_y) * sin).round() as i32;
        let dy = (300.0 * sin + f64::from(offset_y) * cos).round() as i32;
        s.hero(foe).at(ARENA_WEST + Vec2::from_ints(dx, dy)).hold();
        s.hero(foe).control(foe, ControlKind::Root, secs(3.0));
        s.hero(hero)
            .face_toward(ARENA_WEST + Vec2::from_ints(300, 0));

        let foe_start = s.view(foe).pos;
        s.hero(hero).cast(AbilityId::POUNCE).until_cast();
        s.hero(hero).control(hero, ControlKind::Root, secs(1.5));
        s.advance(secs(0.85));
        assert_eq!(s.view(foe).pos, foe_start);
        assert_eq!(
            s.view(foe).has_effect(EffectId::POUNCE_LEASH),
            should_latch,
            "Pounce latch at perpendicular offset {offset_y}u (expected {should_latch})"
        );
    }
}

#[test]
fn slark_saltwater_shiv_manual_autocast_stacking_and_basic_dispel() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SALTWATER_SHIV, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    let slark_ms_base = s.view(hero).move_speed.to_int();
    let foe_ms_base = s.view(foe).move_speed.to_int();

    // 1. Manual cast steals +16 flat MS.
    s.hero(hero)
        .cast_on(AbilityId::SALTWATER_SHIV, foe)
        .until_effect(foe, EffectId::SALTWATER_SHIV_DEBUFF);
    s.hero(hero).stop();
    assert_eq!(s.view(hero).move_speed.to_int(), slark_ms_base + 16);
    assert_eq!(s.view(foe).move_speed.to_int(), foe_ms_base - 16);

    // 2. After cooldown (7.5s), autocast attack stacks independently to +32 / -32.
    s.wait_until(secs(8.5), "Saltwater Shiv ready", |srv| {
        srv.view(hero).ability_ready(AbilityId::SALTWATER_SHIV)
    });
    s.hero(hero).toggle_auto(AbilityId::SALTWATER_SHIV);
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(s.view(hero).move_speed.to_int(), slark_ms_base + 32);
    assert_eq!(s.view(foe).move_speed.to_int(), foe_ms_base - 32);

    // 3. Basic dispel removes enemy debuff.
    s.basic_dispel_debuffs(foe);
    assert_eq!(s.view(foe).move_speed.to_int(), foe_ms_base);
}

#[test]
fn slark_essence_shift_innate_drains_pierces_bkb_breaks_and_steals_permanent_agi() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(30)
                .talent(Talent::EssenceShiftAgility),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(30),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    let slark_agi_base = s.view(hero).attributes.agility.to_int();
    let foe_str_base = s.view(foe).attributes.strength.to_int();

    // Pierces BKB and stacks +4 AGI/hit with L25 talent.
    s.hero(foe).spell_immune(secs(5.0));
    for _ in 0..2 {
        s.hero(hero).attack(foe).until_hit();
    }
    s.hero(hero).stop();
    let stacks_before_break = s
        .view(hero)
        .effects
        .iter()
        .filter(|e| e.id == EffectId::ESSENCE_SHIFT_BUFF)
        .count();
    assert!(stacks_before_break >= 2);
    assert!(s.view(hero).attributes.agility.to_int() >= slark_agi_base + 8);
    assert!(s.view(foe).attributes.strength.to_int() <= foe_str_base - 2);

    // Break prevents gaining new Essence Shift stacks.
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.view(hero)
            .effects
            .iter()
            .filter(|e| e.id == EffectId::ESSENCE_SHIFT_BUFF)
            .count(),
        stacks_before_break
    );

    // Killing Essence-Shifted foe within 300 radius grants +1 permanent Agility stack.
    s.wait_until(secs(6.0), "break ends", |srv| !srv.view(hero).is_broken());
    s.kill_attributed(hero, foe);
    s.wait_until(secs(1.0), "foe dies", |srv| !srv.is_alive(foe));
    assert_eq!(
        s.view(hero)
            .effect_stacks(EffectId::ESSENCE_SHIFT_PERMANENT),
        Some(1)
    );

    // Permanent Essence Shift survives Slark's death & respawn.
    s.wait_for_respawn(foe, secs(2.0));
    s.deal_damage(foe, hero, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "Slark dies", |srv| !srv.is_alive(hero));
    s.wait_for_respawn(hero, secs(2.0));
    assert_eq!(
        s.view(hero)
            .effect_stacks(EffectId::ESSENCE_SHIFT_PERMANENT),
        Some(1)
    );
    assert_eq!(s.view(hero).attributes.agility.to_int(), slark_agi_base + 1);
    assert!(
        bota_core::effect_def(EffectId::ESSENCE_SHIFT_DEBUFF)
            .expect("def")
            .kept_through_death
    );
}

#[test]
fn slark_dark_pact_clears_on_caster_death_during_delay() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DARK_PACT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    s.hero(hero).cast(AbilityId::DARK_PACT).until_cast();
    s.advance(secs(0.3));
    assert!(s.view(hero).has_effect(EffectId::DARK_PACT));

    let m = s.checkpoint();
    s.deal_damage(foe, hero, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "Slark dies", |srv| !srv.is_alive(hero));
    s.advance(secs(2.5));
    s.events_for(foe)
        .since(m)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::DARK_PACT))
        .assert_none();
}

#[test]
fn slark_shadow_dance_active_barracuda_unseen_and_neutral_disable() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::SLARK, HeroId::PUDGE, 200);
    s.hero(hero)
        .level(20)
        .learn(AbilityId::SHADOW_DANCE, 3)
        .talent(Talent::ShadowDanceRegen)
        .talent(Talent::ShadowDanceAttackSpeed);
    s.disarm_all(&[hero, foe], secs(15.0));

    // Seen by enemy -> Barracuda inactive.
    s.advance(secs(0.7));
    assert!(
        !s.view(hero)
            .has_effect(EffectId::SHADOW_DANCE_PASSIVE_REGEN)
    );

    // Active Shadow Dance: hidden even from Gem True Sight, +100 AS, Barracuda active!
    s.hero(foe).item("item_gem");
    let as_before = s.view(hero).attack_speed;
    s.hero(hero)
        .cast(AbilityId::SHADOW_DANCE)
        .until_effect(hero, EffectId::SHADOW_DANCE);
    assert!(
        s.entity_of(foe, hero).is_none(),
        "Shadow Dance hides Slark even from Gem True Sight"
    );
    assert_eq!(s.view(hero).attack_speed, as_before + 100);
    s.wait_for_effect(hero, EffectId::SHADOW_DANCE_PASSIVE_REGEN, secs(0.8));

    // Move foe 4000u away so Slark stays unseen after Shadow Dance expires.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(4000, 0));
    s.wait_for_effect_end(hero, EffectId::SHADOW_DANCE, secs(6.0));
    assert!(
        s.view(hero)
            .has_effect(EffectId::SHADOW_DANCE_PASSIVE_REGEN),
        "Barracuda stays active when unseen by enemy team"
    );

    // Real neutral creep (Team::Neutral) damage disables Barracuda for 2.0s.
    s.spawn_neutrals();
    let camp_pos = bota_core::map_of(bota_core::DOTA_ID)
        .camps
        .iter()
        .find(|c| c.pos.x < Fixed::from_int(8000))
        .expect("Radiant neutral camp")
        .pos;
    s.hero(hero).at(camp_pos + Vec2::from_ints(-60, 0));
    // Wait out earlier disarm so Slark can aggro the neutral camp creep.
    s.wait_until(secs(12.0), "Slark disarm expires", |srv| {
        !srv.view(hero).is_disarmed()
    });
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
    s.hero(hero).attack(neutral).until_hit();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(4.0));
    s.wait_until(secs(4.0), "neutral camp creep damages Slark", |srv| {
        srv.events_for(hero).since(m_neut).damaged(hero).any()
    });
    s.wait_until(secs(0.6), "Neutral damage disables Barracuda", |srv| {
        !srv.view(hero)
            .has_effect(EffectId::SHADOW_DANCE_PASSIVE_REGEN)
    });
}

#[test]
fn slark_depth_shroud_shard_hides_slark_and_allies() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SLARK).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item("item_gem"),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(80, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, ally], secs(10.0));

    s.hero(hero)
        .cast_on(AbilityId::DEPTH_SHROUD, ARENA_WEST + Vec2::from_ints(40, 0))
        .until_cast();
    s.advance(ms(200));
    assert!(
        s.entity_of(foe, hero).is_none(),
        "Depth Shroud hides Slark even from True Sight"
    );
    assert!(
        s.entity_of(foe, ally).is_none(),
        "Depth Shroud hides allied hero inside cloud even from True Sight"
    );
}

#[test]
fn slark_fog_privacy_and_determinism() {
    let run = || {
        let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::SLARK, HeroId::PUDGE, 200);
        s.hero(hero)
            .level(12)
            .learn(AbilityId::DARK_PACT, 4)
            .learn(AbilityId::SHADOW_DANCE, 2)
            .shard();
        s.hero(hero).cast(AbilityId::DARK_PACT).until_cast();
        s.hero(hero).cast(AbilityId::SHADOW_DANCE).until_cast();
        s.advance(secs(2.0));
        let seen = s.entity_of(foe, hero).is_some();
        (without_handles(s.full_view().as_view()), seen)
    };
    let (v1, seen1) = run();
    let (v2, seen2) = run();
    assert_eq!(v1, v2, "Slark simulation is strictly deterministic");
    assert!(!seen1 && !seen2, "Shadow Dance respects fog privacy");
}

#[test]
fn slark_saltwater_shiv_direct_cast_routes_through_unit_target_pipeline_and_charges_stick() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SLARK)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SALTWATER_SHIV, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item(ItemId::MAGIC_STICK),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    // Invulnerable target rejects direct-cast Saltwater Shiv.
    s.hero(foe).invulnerable(true);
    let foe_id = s.entity_of(hero, foe).unwrap();
    let rej = s
        .hero(hero)
        .try_cast_on(AbilityId::SALTWATER_SHIV, Target::Unit(foe_id));
    assert!(
        !rej.is_accepted(),
        "Saltwater Shiv must reject invulnerable target"
    );
    s.hero(foe).invulnerable(false);

    // Normal direct-cast via Order::Cast charges enemy Magic Stick and applies debuff.
    s.hero(hero)
        .cast_on(AbilityId::SALTWATER_SHIV, foe)
        .until_effect(foe, EffectId::SALTWATER_SHIV_DEBUFF);
    assert_eq!(
        s.view(foe).item(ItemId::MAGIC_STICK).charges,
        Some(1),
        "direct-cast Saltwater Shiv must grant a Magic Stick charge"
    );
}

#[test]
fn slark_saltwater_shiv_respects_attack_cooldown() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let (mut s, [slark, axe]) = TestServer::arena_duel_at(HeroId::SLARK, HeroId::AXE, 120);
    s.hero(slark).learn(AbilityId::SALTWATER_SHIV, 1);
    let hp0 = s.view(axe).hp;
    s.hero(slark).attack(axe).until_hit();
    let hp1 = s.view(axe).hp;
    assert!(hp1 < hp0);
    let mark = s.checkpoint();
    s.hero(slark).cast_on(AbilityId::SALTWATER_SHIV, axe);
    s.advance(ms(70));
    s.events_for(slark).since(mark).damaged(axe).assert_none();
    assert!(s.view(axe).hp >= hp1);
    assert!(!s.view(axe).has_effect(EffectId::SALTWATER_SHIV_DEBUFF));
}

#[test]
fn slark_saltwater_shiv_does_not_apply_debuff_on_missed_attack() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [slark, tinker]) = TestServer::arena_duel_at(HeroId::SLARK, HeroId::TINKER, 120);
    s.hero(slark).learn(AbilityId::SALTWATER_SHIV, 1);
    s.hero(tinker)
        .learn(AbilityId::LASER, 1)
        .cast_on(AbilityId::LASER, slark)
        .until_effect(slark, EffectId::TINKER_LASER_BLIND);
    let hp0 = s.view(tinker).hp;
    let mark = s.checkpoint();
    s.hero(slark).cast_on(AbilityId::SALTWATER_SHIV, tinker);
    s.advance(secs(0.7));
    s.events_for(tinker)
        .since(mark)
        .damaged(tinker)
        .positive()
        .assert_none();
    assert!(s.view(tinker).hp >= hp0);
    assert!(!s.view(tinker).has_effect(EffectId::SALTWATER_SHIV_DEBUFF));
}

#[test]
fn slark_essence_shift_permanent_steal_reduces_slain_enemy_agility() {
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [slark, axe]) = TestServer::arena_duel_at(HeroId::SLARK, HeroId::AXE, 120);
    let base_agi = s.view(axe).attributes.agility;
    s.set_hp(axe, 90);
    s.hero(axe).hold();
    s.hero(slark).attack(axe).until_death_of(axe);
    s.advance(ms(70));
    assert!(s.view(slark).has_effect(EffectId::ESSENCE_SHIFT_PERMANENT));
    s.hero(axe).respawn();
    s.hero(axe).hold();
    // Wait for temporary Essence Shift debuff (20s at L1) to expire so only permanent -1 AGI remains.
    s.advance(secs(21.0));
    assert_eq!(s.view(axe).attributes.agility, base_agi - Fixed::ONE);
}

#[test]
fn slark_pounce_leash_does_not_hold_debuff_immune_target() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [slark, axe]) = TestServer::arena_duel_at(HeroId::SLARK, HeroId::AXE, 180);
    s.hero(slark).learn(AbilityId::POUNCE, 1).face_toward(axe);
    s.hero(axe)
        .item("item_black_king_bar")
        .item("item_travel_boots");
    s.hero(slark)
        .cast(AbilityId::POUNCE)
        .until_effect(axe, EffectId::POUNCE_LEASH);
    let anchor = s.view(axe).pos;
    s.hero(axe).use_item("item_black_king_bar");
    s.hero(axe).move_to(east(anchor, 900));
    s.advance(secs(1.5));
    assert!(s.view(axe).has_status(StatusFlags::DEBUFF_IMMUNE));
    assert!(s.view(axe).has_effect(EffectId::POUNCE_LEASH));
    assert!(dist_units(anchor, s.view(axe).pos) > 450);
}

/// Dota 7.36a+/7.42a: Force Staff cannot push or break Slark's Pounce Leash on a non-Debuff-Immune
/// target, while activating BKB suppresses Pounce Leash and allows Force Staff to push 600u.
#[test]
#[allow(clippy::float_arithmetic)]
fn force_staff_breaks_slark_pounce_leash() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::dist;
    use bota_testkit::secs;

    let (mut s, [axe, slark]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .east(180)
            .item(ItemId::FORCE_STAFF)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SLARK)
            .east(0)
            .level(7)
            .learn(AbilityId::POUNCE, 4)
            .facing(arena_east(180)),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(slark)
        .cast(AbilityId::POUNCE)
        .until_effect(axe, EffectId::POUNCE_LEASH);

    let pos0 = s.view(axe).pos;
    let _ = s.hero(axe).try_use_item_on(ItemId::FORCE_STAFF, axe);
    s.advance(secs(0.1));
    s.expect_effect(axe, EffectId::POUNCE_LEASH);
    assert!(
        dist(s.view(axe).pos, pos0) < 1e-3,
        "Force Staff must NOT displace a non-BKB leashed hero"
    );

    // Activate BKB to suppress non-piercing Pounce Leash, then Force Staff pushes full 600u.
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.hero(axe)
        .use_item_on(ItemId::FORCE_STAFF, axe)
        .until_cast();
    s.wait_forced_move_end(axe);
    s.expect_no_effect(axe, EffectId::POUNCE_LEASH);
    let moved = dist(s.view(axe).pos, pos0);
    // item_force_staff push_length 600.
    assert!(
        (moved - 600.0).abs() < 1e-3,
        "Force Staff push under BKB must cover full 600u, got {moved}"
    );
}
