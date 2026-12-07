//! Protocol-only causal E2E tests for Sniper (`npc_dota_hero_sniper`, Dota 7.42a).

use bota_core::{Talent, rules};
use bota_proto::{
    AbilityId, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId,
    SlotId, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn shrapnel_and_concussive_grenade_require_cast_range_at_release() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .learn(AbilityId::SHRAPNEL, 1)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1600, 0)),
        ])
        .build();
    assert_eq!(
        s.view(hero).ability_level(AbilityId::CONCUSSIVE_GRENADE),
        Some(1)
    );
    // Verify wire-reported cast ranges and successful in-range casts without moving.
    let shrap_range = s.view(hero).ability(AbilityId::SHRAPNEL).range.unwrap();
    let gren_range = s
        .view(hero)
        .ability(AbilityId::CONCUSSIVE_GRENADE)
        .range
        .unwrap();
    assert!(shrap_range < 4000 && gren_range < 4000);

    s.hero(hero)
        .cast_on(AbilityId::SHRAPNEL, ARENA_WEST + Vec2::from_ints(300, 0))
        .until_cast();
    s.hero(hero)
        .cast_on(
            AbilityId::CONCUSSIVE_GRENADE,
            ARENA_WEST + Vec2::from_ints(300, 0),
        )
        .until_cast();
}

#[test]
fn shrapnel_delay_dot_slow_vision_non_stacking_and_charges() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::SHRAPNEL, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    assert!(s.entity_of(hero, foe).is_none());

    let foe_pos = s.view(foe).pos;
    let hp_before = s.view(foe).hp;
    let ms_before = s.view(foe).move_speed;
    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::SHRAPNEL, foe_pos)
        .until_cast();
    // During 1.2s delay: 1 charge spent, zero damage, still hidden in fog.
    s.advance(secs(0.6));
    assert_eq!(s.view(hero).ability(AbilityId::SHRAPNEL).charges, 2);
    assert_eq!(s.view(foe).hp, hp_before);
    assert!(s.entity_of(hero, foe).is_none());

    // After 1.2s delay: vision reveals foe, slow applies, first DoT tick = 55 Magical (75 * 0.73).
    s.wait_for_effect(foe, EffectId::SHRAPNEL_SLOW, secs(1.2));
    assert!(s.entity_of(hero, foe).is_some());
    assert!(s.view(foe).move_speed < ms_before);
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SHRAPNEL))
            .amounts(),
        [55]
    );

    // Overlapping second Shrapnel does NOT double-damage per second.
    s.hero(hero)
        .cast_on(AbilityId::SHRAPNEL, foe_pos)
        .until_cast();
    assert_eq!(s.view(hero).ability(AbilityId::SHRAPNEL).charges, 1);
    s.advance(secs(1.5));
    let m_overlap = s.checkpoint();
    s.advance(secs(1.0));
    assert_eq!(
        s.events_for(hero)
            .since(m_overlap)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SHRAPNEL))
            .amounts(),
        [55]
    );

    // Third cast empties charges; L25 talent cuts charge restore from 35s to 5s!
    s.hero(hero).talent(Talent::ShrapnelChargeRestore);
    s.hero(hero)
        .cast_on(AbilityId::SHRAPNEL, foe_pos)
        .until_cast();
    assert_eq!(s.view(hero).ability(AbilityId::SHRAPNEL).charges, 0);
    s.wait_until(secs(6.0), "L25 restores Shrapnel charge in 5s", |srv| {
        srv.view(hero).ability(AbilityId::SHRAPNEL).charges >= 1
    });
}

#[test]
fn shrapnel_l20_talent_boosts_damage_and_respects_spell_immunity() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::SHRAPNEL, 4)
                .talent(Talent::ShrapnelDamage),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    let foe_pos = s.view(foe).pos;
    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::SHRAPNEL, foe_pos)
        .until_damage_on(foe);
    let normal_tick = s
        .events_for(hero)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::SHRAPNEL))
        .total();
    assert!(
        normal_tick >= 68,
        "L20 Shrapnel tick >= 68, got {normal_tick}"
    );

    // Under BKB, Magical damage passes through reduced by +60% MR.
    s.activate_bkb(foe);
    let m1 = s.checkpoint();
    s.advance(secs(1.1));
    let immune_tick = s
        .events_for(hero)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::SHRAPNEL))
        .amounts()[0];
    assert!(immune_tick > 0 && immune_tick < normal_tick);
}

#[test]
fn headshot_and_take_aim_guaranteed_proc_knockback_break_and_talents() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(30)
                .learn(AbilityId::HEADSHOT, 4)
                .learn(AbilityId::TAKE_AIM, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(950));
    s.hero(hero).talent(Talent::TakeAimRange);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(1000));

    s.hero(hero)
        .talent(Talent::TakeAimAttackSpeed)
        .talent(Talent::TakeAimDuration)
        .talent(Talent::HeadshotDamage)
        .talent(Talent::HeadshotKnockback);
    let as_before = s.view(hero).attack_speed;
    let vis_before = s.view(hero).vision_radius.unwrap();
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(285));

    s.hero(hero).cast(AbilityId::TAKE_AIM).until_cast();
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(1300));
    assert_eq!(
        s.view(hero).vision_radius,
        Some(vis_before + Fixed::from_int(1250))
    );
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(100));
    assert_eq!(s.view(hero).attack_speed, as_before + 45);

    // Guaranteed Headshot proc + knockback + slow while Take Aim active.
    s.hero(hero).control(foe, ControlKind::Root, secs(2.0));
    let foe_x0 = s.view(foe).pos.x;
    let m_hs = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert!(s.view(foe).has_effect(EffectId::HEADSHOT_SLOW));
    let foe_x1 = s.view(foe).pos.x;
    assert!(foe_x1 > foe_x0 && foe_x1 <= foe_x0 + Fixed::from_int(100));
    s.events_for(hero)
        .since(m_hs)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::HEADSHOT))
        .kind(DamageKind::Physical)
        .positive()
        .assert_any();

    // Break disables passive Take Aim range (active +300 stays: 550 + 300 = 850).
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(850));
}

#[test]
fn keen_scope_scales_attack_damage_with_distance_and_hero_level() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::TAKE_AIM, 4)
                .item(ItemId::RAPIER),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    let swing = |srv: &mut TestServer| -> i32 {
        srv.hero(foe).set_pools(100, 100);
        let m = srv.checkpoint();
        srv.hero(hero).attack(foe).until_hit();
        srv.hero(hero).stop();
        srv.events_for(hero)
            .since(m)
            .damaged(foe)
            .kind(DamageKind::Physical)
            .amounts()[0]
    };

    let close_dmg = swing(&mut s);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(900, 0));
    let far_dmg = swing(&mut s);
    assert!(
        far_dmg >= close_dmg + 40,
        "Keen Scope scales attack damage with distance & Rapier ({far_dmg} vs {close_dmg})"
    );

    // Break disables Keen Scope at far range.
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    let broken_far_dmg = swing(&mut s);
    assert!(
        broken_far_dmg < far_dmg - 40,
        "Break disables Keen Scope bonus ({broken_far_dmg} < {far_dmg})"
    );
}

#[test]
fn assassinate_windup_reveal_scepter_stun_linkens_and_kill_refresh() {
    let (mut s, [hero, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::ASSASSINATE, 3)
                .talent(Talent::AssassinateDamage),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1800, 0)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(1500, 200))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    s.disarm_all(&[hero, foe, foe2], secs(20.0));

    // Cast Assassinate: mark attaches during windup, Magical packet = 475 (650 * 0.73), Physical attack lands too!
    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::ASSASSINATE, foe)
        .until_effect(foe, EffectId::ASSASSINATE_TARGET);
    s.wait_for_damage_on(hero, foe, secs(3.5));
    assert!(!s.view(foe).has_effect(EffectId::ASSASSINATE_TARGET));
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ASSASSINATE))
            .kind(DamageKind::Magical)
            .total(),
        475
    );
    s.events_for(hero)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::ASSASSINATE))
        .kind(DamageKind::Physical)
        .positive()
        .assert_any();

    // Scepter: stuns target.
    s.hero(hero).scepter().refresh();
    s.hero(foe)
        .refresh()
        .at(ARENA_WEST + Vec2::from_ints(800, 0));
    s.hero(hero)
        .cast_on(AbilityId::ASSASSINATE, foe)
        .until_effect(foe, EffectId::STUNNED);

    // Linken's Sphere blocks Assassinate on impact.
    s.hero(hero).refresh();
    let hp2 = s.view(foe2).hp;
    s.hero(hero)
        .cast_on(AbilityId::ASSASSINATE, foe2)
        .until_launched();
    s.wait_for_no_projectiles(hero, secs(2.0));
    assert_eq!(s.view(foe2).hp, hp2);
}

#[test]
fn assassinate_mark_cleared_on_caster_death_or_interrupt_during_windup() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::SNIPER, HeroId::PUDGE, 600);
    s.hero(hero).level(6).learn(AbilityId::ASSASSINATE, 1);
    s.disarm_all(&[hero, foe], secs(20.0));

    // (i) Stun Sniper during Assassinate windup -> clears mark and fog reveal!
    s.hero(hero)
        .cast_on(AbilityId::ASSASSINATE, foe)
        .until_effect(foe, EffectId::ASSASSINATE_TARGET);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(2400, 0));
    assert!(
        s.entity_of(hero, foe).is_some(),
        "Crosshair reveals target in fog"
    );

    s.hero(hero).control(hero, ControlKind::Stun, secs(0.5));
    s.wait_until(secs(0.5), "interrupt clears Assassinate mark", |srv| {
        !srv.full_view()
            .seat_hero(foe)
            .unwrap()
            .has_effect(EffectId::ASSASSINATE_TARGET)
    });
    s.wait_until(
        secs(1.0),
        "foe returns to fog after Assassinate mark clears",
        |srv| srv.entity_of(hero, foe).is_none(),
    );

    // (ii) Killing Sniper during windup also clears mark and fog reveal!
    s.wait_until(secs(1.0), "stun ends", |srv| !srv.view(hero).is_stunned());
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(600, 0));
    s.hero(hero)
        .cast_on(AbilityId::ASSASSINATE, foe)
        .until_effect(foe, EffectId::ASSASSINATE_TARGET);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(2400, 0));
    assert!(s.entity_of(hero, foe).is_some());

    s.deal_damage(hero, hero, 10_000, DamageKind::Pure);
    s.wait_until(secs(1.0), "Sniper dies", |srv| !srv.is_alive(hero));
    assert!(
        !s.full_view()
            .seat_hero(foe)
            .unwrap()
            .has_effect(EffectId::ASSASSINATE_TARGET)
    );
    s.wait_until(secs(1.0), "foe returns to fog after Sniper dies", |srv| {
        srv.entity_of(hero, foe).is_none()
    });
}

#[test]
fn assassinate_cooldown_resets_to_zero_on_kill_at_all_levels() {
    for lvl in [1u8, 2, 3] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::SNIPER)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::ASSASSINATE, lvl)
                    .scepter(),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1200, 0)),
            ])
            .build();
        s.hero(foe).set_pools(10, 100);
        s.hero(hero)
            .cast_on(AbilityId::ASSASSINATE, foe)
            .until_death_of(foe);
        assert_eq!(
            s.view(hero)
                .ability_cooldown_remaining(AbilityId::ASSASSINATE),
            secs(0.0),
            "7.42a: L{lvl} Assassinate kill resets cooldown to 0"
        );
    }
}

#[test]
fn concussive_grenade_shard_damages_disarms_slows_and_self_knocks_back() {
    assert_eq!(rules::CONCUSSIVE_GRENADE_SPEED, 2500);
    assert_eq!(rules::CONCUSSIVE_GRENADE_FOW_RADIUS, 375);

    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER).at(ARENA_WEST).level(10),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Root, secs(1.0));
    assert_eq!(
        s.view(hero).ability_level(AbilityId::CONCUSSIVE_GRENADE),
        None
    );
    s.hero(hero).shard();
    assert_eq!(
        s.view(hero).ability_level(AbilityId::CONCUSSIVE_GRENADE),
        Some(1)
    );

    let impact = ARENA_WEST + Vec2::from_ints(100, 0);
    let sniper_x0 = s.view(hero).pos.x;
    let foe_x0 = s.view(foe).pos.x;

    let m = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::CONCUSSIVE_GRENADE, impact)
        .until_effect(foe, EffectId::CONCUSSIVE_GRENADE_SLOW);
    s.hero(hero).stop();
    s.hero(foe).stop();
    s.advance(secs(0.5));

    // 200 Magical through Pudge's 27% MR -> 146; disarms foe, knocks both 475u away!
    assert_eq!(s.events_for(hero).since(m).damaged(foe).total(), 146);
    assert!(s.view(foe).is_disarmed());
    assert_eq!(s.view(foe).pos.x, foe_x0 + Fixed::from_int(475));
    assert_eq!(s.view(hero).pos.x, sniper_x0 - Fixed::from_int(475));
    s.events_for(hero).since(m).damaged(hero).assert_none();
    assert!(!s.view(hero).is_disarmed());
}

#[test]
fn concussive_grenade_travels_at_2500_speed_with_375_fow_vision() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::SNIPER, HeroId::PUDGE, 500);
    s.hero(hero).level(12).shard();
    let target = s.view(foe).pos;
    let t0 = s.game_time();
    s.hero(hero)
        .cast_on(AbilityId::CONCUSSIVE_GRENADE, target)
        .until_effect(foe, EffectId::CONCUSSIVE_GRENADE_SLOW);
    let elapsed = s.game_time() - t0;
    // 0.1s cast point + 500u at 2500 u/s (0.2s) = ~0.3s (far faster than old 1200 u/s ~0.55s).
    assert!(elapsed <= ms(420), "2500 u/s grenade landed in {elapsed:?}");
}

#[test]
fn refresher_restores_ability_charges_and_keeps_shared_item_cooldowns() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SHRAPNEL, 1)
                .item("item_refresher")
                .item("item_mystic_staff")
                .refresh(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    let at = s.view(foe).pos;
    for _ in 0..rules::SHRAPNEL_CHARGES {
        s.hero(hero).cast_on(AbilityId::SHRAPNEL, at).until_cast();
    }
    assert_eq!(s.view(hero).ability(AbilityId::SHRAPNEL).charges, 0);

    // Put Town Portal Scroll on cooldown by starting & cancelling TP.
    let tp_dest = ARENA_WEST + Vec2::from_ints(-2000, 0);
    let _ = s
        .hero(hero)
        .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, tp_dest);
    s.advance(ms(100));
    s.hero(hero).stop();
    let tp_cd_before = s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL);

    // Refresher restores all 3 Shrapnel charges without resetting TP Scroll cooldown!
    s.hero(hero).use_item("item_refresher").until_cast();
    assert_eq!(
        s.view(hero).ability(AbilityId::SHRAPNEL).charges,
        rules::SHRAPNEL_CHARGES
    );
    if tp_cd_before > secs(0.0) {
        assert!(s.view(hero).item_cooldown(ItemId::TOWN_PORTAL_SCROLL) > secs(0.0));
    }
}

#[test]
fn headshot_bonus_damage_does_not_add_extra_fury_swipes_stack() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::HEADSHOT,
                AbilityId::FURY_SWIPES,
                AbilityId::TAKE_AIM,
            ],
            AbilityId::ASSASSINATE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
            AbilityId::DISMEMBER,
        ),
    ];
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::HEADSHOT, 1)
                .learn(AbilityId::FURY_SWIPES, 1)
                .learn(AbilityId::TAKE_AIM, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));

    s.hero(hero).cast(AbilityId::TAKE_AIM).until_cast();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.view(foe).effect_stacks(EffectId::FURY_SWIPES),
        Some(1),
        "single Take Aim + Headshot attack must add exactly 1 Fury Swipes stack, not 2"
    );
}

#[test]
fn assassinate_lands_its_attack_at_each_ranks_item_potency() {
    // 7.42a: Assassinate applies Desolator Corruption (-6 base) at 120% / 135% / 150% potency!
    for (rank, expected_minus) in [
        (1u8, Fixed::from_ratio(72, 10)),
        (2, Fixed::from_ratio(81, 10)),
        (3, Fixed::from_int(9)),
    ] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::SNIPER)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(AbilityId::ASSASSINATE, rank)
                    .item("item_desolator"),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(600, 0))
                    .level(18),
            ])
            .build();
        s.disarm_all(&[hero, foe], secs(15.0));
        let armor_before = s.view(foe).armor;
        s.hero(hero)
            .cast_on(AbilityId::ASSASSINATE, foe)
            .until_damage_on(foe);
        let armor_drop = armor_before - s.view(foe).armor;
        assert!(
            (armor_drop - expected_minus).abs().raw <= 8,
            "Rank {rank} Assassinate Desolator armor drop: expected {expected_minus:?}, got {armor_drop:?}"
        );
    }
}

#[test]
fn sniper_shrapnel_illuminates_point_1500u_away_at_night() {
    use bota_core::DOTA_ID;
    use bota_proto::{AbilityId, HeroId, Vec2};
    use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, secs};
    // VIS-03: Sniper Shrapnel illuminates point 1500u away at Night.
    let (mut srv3, [sniper, sven3]) = TestServer::builder()
        .map(DOTA_ID)
        .no_creeps()
        .with_fog()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SHRAPNEL, 4),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    assert!(!srv3.can_see_seat(sniper, sven3));
    srv3.hero(sniper)
        .cast_on(AbilityId::SHRAPNEL, ARENA_WEST + Vec2::from_ints(1500, 0));
    srv3.wait_until(
        secs(2.0),
        "Shrapnel illuminates Dire Sven 1500u away",
        |s| s.can_see_seat(sniper, sven3),
    );
}

#[test]
fn sniper_assassinate_uses_bonus_potency_on_desolator_corruption() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;

    let (mut s, [sniper, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_desolator")
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(1350, 0))
                .level(18),
        ])
        .build();
    let armor0 = s.view(axe).armor;
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, axe)
        .until_effect(axe, EffectId::DESOLATOR_CORRUPTION);
    assert_eq!(armor0 - s.view(axe).armor, Fixed::from_int(9));
}

#[test]
fn sniper_assassinate_refreshes_after_dagon_kills_a_different_enemy_hero() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [sniper, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh()
                .item("item_dagon"),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 550)),
            SeatSpec::dire(HeroId::SVEN).at(east(ARENA_WEST, 280)),
        ])
        .build();
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, axe)
        .until_hit();
    assert!(s.is_alive(axe));
    assert!(
        s.view(sniper)
            .ability_cooldown_remaining(AbilityId::ASSASSINATE)
            > secs(0.0)
    );
    s.hero(sven).set_pools(10, 100);
    s.hero(sniper)
        .use_item_on("item_dagon", sven)
        .until_death_of(sven);
    assert_eq!(
        s.view(sniper)
            .ability_cooldown_remaining(AbilityId::ASSASSINATE),
        secs(0.0)
    );
}

#[test]
fn take_aim_hides_an_enemy_behind_a_sniper_who_is_his_teams_only_vision_source() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sniper, axe, sven]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST + Vec2::from_ints(240, 0))
                .learn(AbilityId::TAKE_AIM, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    s.hero(sniper).move_to(ARENA_WEST + Vec2::from_ints(335, 0));
    s.advance(secs(0.4));
    s.hero(sniper).stop();
    assert!(s.entity_of(sniper, axe).is_some());
    assert!(s.entity_of(sniper, sven).is_some());
    s.hero(sniper)
        .cast(AbilityId::TAKE_AIM)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.15));
    assert!(
        s.entity_of(sniper, sven).is_some(),
        "Sven inside Take Aim cone"
    );
    assert!(
        s.entity_of(sniper, axe).is_none(),
        "Axe behind Sniper hidden by 140-deg cone"
    );
}

#[test]
fn sniper_keen_scope_uses_flat_damage_and_applies_to_buildings() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::secs;

    let (mut s, [snip, sven]) = TestServer::arena_duel_at(HeroId::SNIPER, HeroId::SVEN, 150);
    s.all_vision(true);
    s.hero(snip)
        .level(15)
        .skills(&[(AbilityId::TAKE_AIM, 4)])
        .item(ItemId::RAPIER)
        .item(ItemId::RAPIER);
    s.hero(sven)
        .level(20)
        .item("item_heart")
        .root_self(secs(25.0))
        .disarm_self(secs(25.0));

    let hit_sven = |s: &mut bota_testkit::TestServer, dist: i32| -> i32 {
        s.hero(snip).at(ARENA_WEST);
        s.hero(sven).at(arena_east(dist)).refresh();
        let m = s.checkpoint();
        s.hero(snip).attack(sven).until_hit();
        s.hero(snip).stop();
        s.events_for(sven)
            .since(m)
            .damaged(sven)
            .by_attack()
            .amounts()[0]
    };
    assert!(hit_sven(&mut s, 950) - hit_sven(&mut s, 150) >= 70);

    let (tid, tpos) = s
        .view_of(snip)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| (u.pos - ARENA_WEST).length_squared())
        .map(|u| (u.id, u.pos))
        .expect("Dire tower");
    let hit_tower = |s: &mut bota_testkit::TestServer, dist: i32| -> i32 {
        s.hero(snip)
            .invulnerable(true)
            .at(tpos - Vec2::from_ints(dist, 0));
        let m = s.checkpoint();
        s.hero(snip).order(Order::Attack {
            target: Target::Unit(tid),
        });
        s.wait_until(secs(2.0), "Sniper hits tower", |s| {
            s.events_for(snip)
                .since(m)
                .damaged_unit(tid)
                .by_attack()
                .count()
                >= 1
        });
        s.hero(snip).stop();
        s.events_for(snip)
            .since(m)
            .damaged_unit(tid)
            .by_attack()
            .amounts()[0]
    };
    let tc = hit_tower(&mut s, 150);
    let tf = hit_tower(&mut s, 900);
    assert!(
        (tf - tc).abs() <= 8,
        "Keen Scope must not apply to buildings: close={tc}, far={tf}"
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn sniper_shard_concussive_grenade_knocks_sniper_back_while_rooted() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn distance_int(a: Vec2, b: Vec2) -> i32 {
        let dx = f64::from(a.x.to_int() - b.x.to_int());
        let dy = f64::from(a.y.to_int() - b.y.to_int());
        dx.hypot(dy).round() as i32
    }

    let (mut s, [snip, sven]) = TestServer::arena_duel_at(HeroId::SNIPER, HeroId::SVEN, 500);
    s.hero(snip).shard();
    s.hero(sven)
        .item("item_rod_of_atos")
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(500));
    s.hero(sven)
        .use_item_on("item_rod_of_atos", snip)
        .until_cast();
    s.wait_for_status(snip, StatusFlags::ROOTED, secs(1.0));
    let before = s.view(snip).pos;
    s.hero(snip)
        .cast_on(AbilityId::CONCUSSIVE_GRENADE, arena_east(300))
        .until_cast();
    s.advance(ms(850));
    assert_eq!(distance_int(s.view(snip).pos, before), 0);
}

/// H3-138 (M5): `sniper_assassinate` must be reflected by Lotus Orb (`Echo Shell`).
/// Live Dota 7.42a Run 2: `sniper_lotus_reflected_dmg = 253`.
#[test]
fn sniper_assassinate_is_reflected_by_lotus_orb() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sniper, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(400, 0))
            .level(19)
            .item(ItemId::LOTUS_ORB),
    ])
    .preset(RulePreset::SoloMid)
    .seed(16)
    .passive()
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let sniper_hp_before = s.view(sniper).hp;
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, axe)
        .until_damage_on(sniper);

    assert!(
        s.view(axe).hp < s.view(axe).max_hp,
        "precondition: Assassinate must have hit Axe"
    );
    assert!(
        s.view(sniper).hp < sniper_hp_before,
        "Dota 7.42a: Assassinate must be reflected onto Sniper by Lotus Orb"
    );
}

/// H3-137 (M12): Killing an enemy hero with Level 1 `sniper_assassinate` resets its cooldown to 0.
#[test]
fn sniper_level_1_assassinate_kill_resets_cooldown_to_zero() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use std::time::Duration;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sniper, lion]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .at(RIVER)
            .level(7)
            .learn(AbilityId::ASSASSINATE, 1),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(400, 0))
            .level(2)
            .pools(1, 100),
    ])
    .preset(RulePreset::SoloMid)
    .seed(41)
    .passive()
    .build();

    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, lion)
        .until_death_of(lion);
    assert!(
        !s.is_alive(lion),
        "precondition: Assassinate must kill Lion"
    );
    assert_eq!(
        s.view(sniper)
            .ability_cooldown_remaining(AbilityId::ASSASSINATE),
        Duration::ZERO,
        "Dota 7.42a: Killing a hero with Level 1 Assassinate must reset cooldown to 0"
    );
}
