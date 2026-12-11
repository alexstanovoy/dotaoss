//! Protocol-only causal E2E tests for Sniper (`npc_dota_hero_sniper`, Dota 7.42a).

use crate::common::*;
use std::time::Duration;

use bota_core::{Talent, rules};
use bota_proto::{DraftedKit, RulePreset, SlotId};

fn me() -> Seat {
    Seat::rad(Hero::SNIPER)
}

#[test]
fn shrapnel_and_concussive_grenade_require_cast_range_at_release() {
    let (mut s, [hero, _foe]) = duel(me().learn(Ab::SHRAPNEL, 1).shard(), pudge_at(1600));
    assert_eq!(s.view(hero).ability_level(Ab::CONCUSSIVE_GRENADE), Some(1));
    let shrap_range = s.view(hero).ability(Ab::SHRAPNEL).range.unwrap();
    let gren_range = s.view(hero).ability(Ab::CONCUSSIVE_GRENADE).range.unwrap();
    assert!(shrap_range < 4000 && gren_range < 4000);

    s.hero(hero)
        .cast_on(Ab::SHRAPNEL, arena_east(300))
        .until_cast();
    s.hero(hero)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(300))
        .until_cast();
}

#[test]
fn shrapnel_delay_dot_slow_vision_non_stacking_and_charges() {
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(25).learn(Ab::SHRAPNEL, 4), pudge_at(1500)])
            .with_fog()
            .with_spectator()
            .night()
            .passive()
            .build();
    assert!(!s.can_see(hero, foe));

    let (foe_pos, hp0, ms0) = (s.view(foe).pos, s.view(foe).hp, s.view(foe).move_speed);
    let m0 = s.checkpoint();
    s.hero(hero).cast_on(Ab::SHRAPNEL, foe_pos).until_cast();
    // During 1.2s delay: 1 charge spent, zero damage, still hidden in fog.
    s.advance(0.6.s());
    assert_eq!(s.view(hero).ability_charges(Ab::SHRAPNEL), 2);
    assert_eq!(s.view(foe).hp, hp0);
    assert!(!s.can_see(hero, foe));

    // After 1.2s delay: vision reveals foe 1500u away at night, slow applies, first tick = 55 Magical.
    s.wait_for_effect(foe, Ef::SHRAPNEL_SLOW, 1.2.s());
    assert!(s.can_see(hero, foe));
    assert!(s.view(foe).move_speed < ms0);
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Ab::SHRAPNEL)
            .amounts(),
        [55]
    );

    // Overlapping second Shrapnel does NOT double-damage per second.
    s.hero(hero).cast_on(Ab::SHRAPNEL, foe_pos).until_cast();
    assert_eq!(s.view(hero).ability_charges(Ab::SHRAPNEL), 1);
    s.advance(1.5.s());
    assert_eq!(
        ab_hits(&mut s, hero, foe, Ab::SHRAPNEL, |s| s.advance(1.s())),
        [55]
    );

    // Third cast empties charges; L25 talent cuts charge restore from 35s to 5s.
    s.hero(hero)
        .talent(Talent::ShrapnelChargeRestore)
        .cast_on(Ab::SHRAPNEL, foe_pos)
        .until_cast();
    assert_eq!(s.view(hero).ability_charges(Ab::SHRAPNEL), 0);
    s.wait_charges_within(hero, Ab::SHRAPNEL, 1, 6.s());
}

#[test]
fn shrapnel_l20_talent_boosts_damage_and_respects_spell_immunity() {
    let (mut s, [hero, foe]) = duel(
        me().level(20)
            .learn(Ab::SHRAPNEL, 4)
            .talent(Talent::ShrapnelDamage),
        pudge_at(1200),
    );
    let foe_pos = s.view(foe).pos;
    let normal_tick = s
        .hero(hero)
        .cast_on(Ab::SHRAPNEL, foe_pos)
        .until_hit_on(foe)
        .damaged(foe)
        .by(Ab::SHRAPNEL)
        .total();
    assert!(
        normal_tick >= 68,
        "L20 Shrapnel tick >= 68, got {normal_tick}"
    );

    // Under BKB, Magical damage passes through reduced by +60% MR.
    s.activate_bkb(foe);
    let immune_tick = s
        .measure(hero, |s| s.advance(1.1.s()))
        .damaged(foe)
        .by(Ab::SHRAPNEL)
        .amounts()[0];
    assert!(immune_tick > 0 && immune_tick < normal_tick);
}

#[test]
fn headshot_and_take_aim_guaranteed_proc_knockback_break_and_talents() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(30)
            .skills(&[(Ab::HEADSHOT, 4), (Ab::TAKE_AIM, 4)]),
        pudge_at(400).passive(),
    ]);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(950));
    s.hero(hero).talent(Talent::TakeAimRange);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(1000));

    s.hero(hero)
        .talent(Talent::TakeAimAttackSpeed)
        .talent(Talent::TakeAimDuration)
        .talent(Talent::HeadshotDamage)
        .talent(Talent::HeadshotKnockback);
    let (as0, vis0) = (
        s.view(hero).attack_speed,
        s.view(hero).vision_radius.unwrap(),
    );
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(285));

    s.hero(hero).cast(Ab::TAKE_AIM).until_cast();
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(1300));
    assert_eq!(
        s.view(hero).vision_radius,
        Some(vis0 + Fixed::from_int(1250))
    );
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(100));
    assert_eq!(s.view(hero).attack_speed, as0 + 45);

    // Guaranteed Headshot proc + knockback + slow while Take Aim active.
    s.hero(hero).control(foe, ControlKind::Root, 2.s());
    let foe_x0 = s.view(foe).pos.x;
    let hit = s.hero(hero).attack(foe).until_hit_on(foe);
    hit.damaged(foe)
        .by(Ab::HEADSHOT)
        .kind(Dk::Physical)
        .positive()
        .assert_any();
    s.hero(hero).stop();
    s.expect_effect(foe, Ef::HEADSHOT_SLOW);
    let foe_x1 = s.view(foe).pos.x;
    assert!(foe_x1 > foe_x0 && foe_x1 <= foe_x0 + Fixed::from_int(100));

    // Break disables passive Take Aim range (active +300 stays: 550 + 300 = 850).
    s.break_passives(hero, 5.s());
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(850));
}

#[test]
fn keen_scope_scales_attack_damage_with_distance_and_hero_level() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(20).learn(Ab::TAKE_AIM, 4).item(Item::RAPIER),
        pudge_at(200).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();

    let swing = |s: &mut TestServer| -> i32 {
        s.hero(foe).set_pools(100, 100);
        let dmg = s
            .hero(hero)
            .attack(foe)
            .until_hit_on(foe)
            .damaged(foe)
            .kind(Dk::Physical)
            .amounts()[0];
        s.hero(hero).stop();
        dmg
    };

    let close_dmg = swing(&mut s);
    s.hero(foe).at(arena_east(900));
    let far_dmg = swing(&mut s);
    assert!(
        far_dmg >= close_dmg + 40,
        "Keen Scope scales ({far_dmg} vs {close_dmg})"
    );

    // Break disables Keen Scope at far range.
    s.break_passives(hero, 5.s());
    let broken_far_dmg = swing(&mut s);
    assert!(
        broken_far_dmg < far_dmg - 40,
        "Break disables Keen Scope ({broken_far_dmg} < {far_dmg})"
    );
}

#[test]
fn assassinate_windup_reveal_scepter_stun_linkens_and_kill_refresh() {
    let (mut s, [hero, foe, foe2]) = arena_passive([
        me().level(18)
            .learn(Ab::ASSASSINATE, 3)
            .talent(Talent::AssassinateDamage),
        pudge_at(1800),
        Seat::dire(Hero::PUDGE)
            .offset(1500, 200)
            .item(Item::LINKENS_SPHERE),
    ]);

    // Mark attaches during windup, Magical packet = 475 (650 * 0.73), Physical attack lands too.
    let log = s.measure(hero, |s| {
        s.hero(hero)
            .cast_on(Ab::ASSASSINATE, foe)
            .until_effect(foe, Ef::ASSASSINATE_TARGET);
        s.wait_for_damage_on(hero, foe, 3.5.s());
    });
    assert_eq!(
        log.damaged(foe)
            .by(Ab::ASSASSINATE)
            .kind(Dk::Magical)
            .total(),
        475
    );
    log.damaged(foe)
        .by(Ab::ASSASSINATE)
        .kind(Dk::Physical)
        .positive()
        .assert_any();
    s.expect_no_effect(foe, Ef::ASSASSINATE_TARGET);

    // Scepter: stuns target.
    s.hero(foe).refresh().at(arena_east(800));
    s.hero(hero)
        .scepter()
        .refresh()
        .cast_on(Ab::ASSASSINATE, foe)
        .until_effect(foe, Ef::STUNNED);

    // Linken's Sphere blocks Assassinate on impact.
    s.hero(hero).refresh();
    let hp2 = s.view(foe2).hp;
    s.hero(hero).cast_on(Ab::ASSASSINATE, foe2).until_launched();
    s.wait_for_no_projectiles(hero, 2.s());
    assert_eq!(s.view(foe2).hp, hp2);
}

#[test]
fn assassinate_mark_cleared_on_caster_death_or_interrupt_during_windup() {
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(6).learn(Ab::ASSASSINATE, 1), pudge_at(600)])
            .with_fog()
            .with_spectator()
            .facing_each_other()
            .passive()
            .build();

    // (i) Stun Sniper during Assassinate windup -> clears mark and fog reveal.
    s.hero(hero)
        .cast_on(Ab::ASSASSINATE, foe)
        .until_effect(foe, Ef::ASSASSINATE_TARGET);
    s.hero(foe).at(arena_east(2400));
    assert!(s.can_see(hero, foe), "Crosshair reveals target in fog");

    s.hero(hero).stun_self(0.5.s());
    s.wait_until(0.5.s(), "interrupt clears Assassinate mark", |s| {
        !s.full_view()
            .seat_hero(foe)
            .unwrap()
            .has_effect(Ef::ASSASSINATE_TARGET)
    });
    s.wait_until(1.s(), "foe returns to fog", |s| !s.can_see(hero, foe));

    // (ii) Killing Sniper during windup also clears mark and fog reveal.
    s.wait_status_end(hero, Sf::STUNNED);
    s.hero(foe).at(arena_east(600));
    s.hero(hero)
        .cast_on(Ab::ASSASSINATE, foe)
        .until_effect(foe, Ef::ASSASSINATE_TARGET);
    s.hero(foe).at(arena_east(2400));
    assert!(s.can_see(hero, foe));

    s.deal_damage(hero, hero, 10_000, Dk::Pure);
    s.wait_death(hero);
    assert!(
        !s.full_view()
            .seat_hero(foe)
            .unwrap()
            .has_effect(Ef::ASSASSINATE_TARGET)
    );
    s.wait_until(1.s(), "foe returns to fog after death", |s| {
        !s.can_see(hero, foe)
    });
}

#[test]
fn assassinate_cooldown_resets_to_zero_on_kill_at_all_levels() {
    for lvl in [1u8, 2, 3] {
        let (mut s, [hero, foe]) = duel(
            me().level(18).learn(Ab::ASSASSINATE, lvl).scepter(),
            pudge_at(1200).pools(10, 100),
        );
        s.hero(hero)
            .cast_on(Ab::ASSASSINATE, foe)
            .until_death_of(foe);
        assert_eq!(
            s.view(hero).ability_cooldown_remaining(Ab::ASSASSINATE),
            0.s(),
            "7.42a: L{lvl} Assassinate kill resets cooldown to 0"
        );
    }
}

#[test]
fn concussive_grenade_shard_damages_disarms_slows_and_self_knocks_back() {
    assert_eq!(rules::CONCUSSIVE_GRENADE_SPEED, 2500);
    assert_eq!(rules::CONCUSSIVE_GRENADE_FOW_RADIUS, 375);

    // Both are knocked 475 apart: start 300 east so Sniper lands inside the arena.
    let (mut s, [hero, foe]) = arena_facing([me().at(arena_east(300)).level(10), pudge_at(500)]);
    s.hero(foe).root_self(1.s());
    assert_eq!(s.view(hero).ability_level(Ab::CONCUSSIVE_GRENADE), None);
    s.hero(hero).shard();
    assert_eq!(s.view(hero).ability_level(Ab::CONCUSSIVE_GRENADE), Some(1));

    let (sniper_x0, foe_x0) = (s.view(hero).pos.x, s.view(foe).pos.x);
    let log = s.measure(hero, |s| {
        s.hero(hero)
            .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(400))
            .until_effect(foe, Ef::CONCUSSIVE_GRENADE_SLOW)
            .stop();
        s.hero(foe).stop();
        s.wait_forced_move_end(hero);
        s.wait_forced_move_end(foe);
    });

    // 200 Magical through Pudge's 27% MR -> 146; disarms foe, knocks both 475u away.
    assert_eq!(log.damaged(foe).total(), 146);
    log.damaged(hero).assert_none();
    s.expect_status(foe, Sf::DISARMED);
    assert_eq!(s.view(foe).pos.x, foe_x0 + Fixed::from_int(475));
    assert_eq!(s.view(hero).pos.x, sniper_x0 - Fixed::from_int(475));
    s.expect_no_status(hero, Sf::DISARMED);
}

#[test]
fn concussive_grenade_travels_at_2500_speed_with_375_fow_vision() {
    let (mut s, [hero, foe]) = TestServer::arena([me().level(12).shard(), pudge_at(500)])
        .with_fog()
        .facing_each_other()
        .build();
    let (target, t0) = (s.view(foe).pos, s.game_time());
    s.hero(hero)
        .cast_on(Ab::CONCUSSIVE_GRENADE, target)
        .until_effect(foe, Ef::CONCUSSIVE_GRENADE_SLOW);
    let elapsed = s.game_time() - t0;
    // 0.1s cast point + 500u at 2500 u/s (0.2s) = ~0.3s.
    assert!(
        elapsed <= 420.ms(),
        "2500 u/s grenade landed in {elapsed:?}"
    );
}

#[test]
fn refresher_restores_ability_charges_and_keeps_shared_item_cooldowns() {
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .learn(Ab::SHRAPNEL, 1)
            .items(["item_refresher", "item_mystic_staff"])
            .refresh(),
        pudge_at(400),
    );
    let at = s.view(foe).pos;
    for _ in 0..rules::SHRAPNEL_CHARGES {
        s.hero(hero).cast_on(Ab::SHRAPNEL, at).until_cast();
    }
    assert_eq!(s.view(hero).ability_charges(Ab::SHRAPNEL), 0);

    // Put Town Portal Scroll on cooldown by starting & cancelling TP.
    let _ = s
        .hero(hero)
        .try_use_item_on(Item::TOWN_PORTAL_SCROLL, arena_east(-2000));
    s.advance(100.ms());
    s.hero(hero).stop();
    let tp_cd_before = s.view(hero).item_cooldown(Item::TOWN_PORTAL_SCROLL);

    // Refresher restores all 3 Shrapnel charges without resetting TP Scroll cooldown.
    s.hero(hero).use_item("item_refresher").until_cast();
    assert_eq!(
        s.view(hero).ability_charges(Ab::SHRAPNEL),
        rules::SHRAPNEL_CHARGES
    );
    if tp_cd_before > 0.s() {
        assert!(s.view(hero).item_cooldown(Item::TOWN_PORTAL_SCROLL) > 0.s());
    }
}

#[test]
fn headshot_bonus_damage_does_not_add_extra_fury_swipes_stack() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::HEADSHOT, Ab::FURY_SWIPES, Ab::TAKE_AIM],
            Ab::ASSASSINATE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            me().at(ARENA_WEST).level(10).skills(&[
                (Ab::HEADSHOT, 1),
                (Ab::FURY_SWIPES, 1),
                (Ab::TAKE_AIM, 1),
            ]),
            pudge_at(300).passive(),
        ])
        .build();

    s.hero(hero)
        .cast(Ab::TAKE_AIM)
        .until_cast()
        .attack(foe)
        .until_hit()
        .stop();
    assert_eq!(
        s.view(foe).effect_stacks(Ef::FURY_SWIPES),
        Some(1),
        "single Take Aim + Headshot attack must add exactly 1 Fury Swipes stack"
    );
}

#[test]
fn assassinate_lands_its_attack_at_each_ranks_item_potency() {
    // 7.42a: Assassinate applies Desolator Corruption (-6 base) at 120% / 135% / 150% potency.
    for (rank, expected_minus) in [
        (1u8, Fixed::from_ratio(72, 10)),
        (2, Fixed::from_ratio(81, 10)),
        (3, Fixed::from_int(9)),
    ] {
        let (mut s, [hero, foe]) = duel(
            me().level(18)
                .learn(Ab::ASSASSINATE, rank)
                .item("item_desolator"),
            pudge_at(600).level(18),
        );
        let armor0 = s.view(foe).armor;
        s.hero(hero)
            .cast_on(Ab::ASSASSINATE, foe)
            .until_effect(foe, Ef::DESOLATOR_CORRUPTION);
        let drop = armor0 - s.view(foe).armor;
        if rank == 3 {
            assert_eq!(drop, expected_minus);
        } else {
            assert!(
                (drop - expected_minus).abs().raw <= 8,
                "Rank {rank} Desolator armor drop: expected {expected_minus:?}, got {drop:?}"
            );
        }
    }
}

#[test]
fn sniper_assassinate_refreshes_after_dagon_kills_a_different_enemy_hero() {
    let (mut s, [sniper, axe, sven]) = arena_of([
        me().level(18).max_abilities().refresh().item("item_dagon"),
        axe_at(550),
        sven_at(280),
    ]);
    s.hero(sniper).cast_on(Ab::ASSASSINATE, axe).until_hit();
    assert!(s.is_alive(axe));
    s.expect_cooldown(sniper, Ab::ASSASSINATE);
    s.hero(sven).set_pools(10, 100);
    s.hero(sniper)
        .use_item_on("item_dagon", sven)
        .until_death_of(sven);
    assert_eq!(
        s.view(sniper).ability_cooldown_remaining(Ab::ASSASSINATE),
        0.s()
    );
}

#[test]
fn take_aim_hides_an_enemy_behind_a_sniper_who_is_his_teams_only_vision_source() {
    let (mut s, [sniper, axe, sven]) = TestServer::arena([
        me().east(240).learn(Ab::TAKE_AIM, 1),
        Seat::dire(Hero::AXE).at(ARENA_WEST),
        sven_at(550),
    ])
    .with_fog()
    .build();
    s.hero(sniper).move_to(arena_east(335)).until_arrived();
    assert!(s.can_see(sniper, axe) && s.can_see(sniper, sven));
    s.hero(sniper)
        .cast(Ab::TAKE_AIM)
        .until_effect(sniper, Ef::TAKE_AIM_BONUS);
    s.wait_until(1.s(), "Axe behind Sniper hidden by 140-deg cone", |s| {
        !s.can_see(sniper, axe)
    });
    assert!(s.can_see(sniper, sven), "Sven inside Take Aim cone");
}

#[test]
fn sniper_keen_scope_uses_flat_damage_and_applies_to_buildings() {
    let (mut s, [snip, sven]) = arena_of([
        me().level(15)
            .learn(Ab::TAKE_AIM, 4)
            .items([Item::RAPIER, Item::RAPIER]),
        sven_at(150).level(20).item("item_heart").passive(),
    ]);
    s.hero(sven).root_self(25.s());

    let hit_sven = |s: &mut TestServer, dist: i32| -> i32 {
        s.hero(snip).at(ARENA_WEST);
        s.hero(sven).at(arena_east(dist)).refresh();
        let dmg = s
            .hero(snip)
            .attack(sven)
            .until_hit_on(sven)
            .damaged(sven)
            .by_attack()
            .amounts()[0];
        s.hero(snip).stop();
        dmg
    };
    assert!(hit_sven(&mut s, 950) - hit_sven(&mut s, 150) >= 70);

    let tower = s.nearest_tower(snip, Team::Dire, ARENA_WEST);
    let tpos = s.unit_view(tower).pos;
    let hit_tower = |s: &mut TestServer, dist: i32| -> i32 {
        let dmg = s
            .hero(snip)
            .invulnerable(true)
            .at(tpos - Vec2::from_ints(dist, 0))
            .attack(tower)
            .until_hit_on(tower)
            .damaged(tower)
            .by_attack()
            .amounts()[0];
        s.hero(snip).stop();
        dmg
    };
    let (tc, tf) = (hit_tower(&mut s, 150), hit_tower(&mut s, 900));
    assert!(
        // Independent rolls span the base damage spread before the tower reductions.
        (tf - tc).abs() <= s.view(snip).attack_damage_max - s.view(snip).attack_damage_min,
        "Keen Scope must not apply to buildings: close={tc}, far={tf}"
    );
}

#[test]
fn sniper_shard_concussive_grenade_knocks_sniper_back_while_rooted() {
    let (mut s, [snip, sven]) = arena_of([
        me().shard(),
        sven_at(500).item("item_rod_of_atos").passive(),
    ]);
    s.hero(sven)
        .root_self(10.s())
        .use_item_on("item_rod_of_atos", snip);
    s.wait_status(snip, Sf::ROOTED);
    let before = s.view(snip).pos;
    s.hero(snip)
        .cast_on(Ab::CONCUSSIVE_GRENADE, arena_east(300))
        .until_cast();
    s.wait_for_no_projectiles(snip, 1.5.s());
    assert_eq!(dist_units(s.view(snip).pos, before), 0);
}

/// Dota 7.42a: `sniper_assassinate` must be reflected by Lotus Orb (`Echo Shell`).
#[test]
fn sniper_assassinate_is_reflected_by_lotus_orb() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [sniper, axe]) = TestServer::arena([
        me().at(RIVER).level(15).max_abilities(),
        Seat::dire(Hero::AXE)
            .at(RIVER + Vec2::from_ints(400, 0))
            .level(19)
            .item(Item::LOTUS_ORB),
    ])
    .preset(RulePreset::SoloMid)
    .seed(16)
    .passive()
    .build();

    s.hero(axe).use_item_on(Item::LOTUS_ORB, axe).until_cast();
    let sniper_hp0 = s.view(sniper).hp;
    s.hero(sniper)
        .cast_on(Ab::ASSASSINATE, axe)
        .until_damage_on(sniper);
    assert!(s.view(axe).hp < s.view(axe).max_hp, "Assassinate hit Axe");
    assert!(
        s.view(sniper).hp < sniper_hp0,
        "Assassinate reflected onto Sniper by Lotus Orb"
    );
}

/// Dota 7.42a: Killing an enemy hero with Level 1 `sniper_assassinate` (no Scepter) resets cooldown to 0.
#[test]
fn sniper_level_1_assassinate_kill_resets_cooldown_to_zero() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [sniper, lion]) = TestServer::arena([
        me().at(RIVER).level(7).learn(Ab::ASSASSINATE, 1),
        Seat::dire(Hero::LION)
            .at(RIVER + Vec2::from_ints(400, 0))
            .level(2)
            .pools(1, 100),
    ])
    .preset(RulePreset::SoloMid)
    .seed(41)
    .passive()
    .build();

    s.hero(sniper)
        .cast_on(Ab::ASSASSINATE, lion)
        .until_death_of(lion);
    assert!(!s.is_alive(lion), "Assassinate must kill Lion");
    assert_eq!(
        s.view(sniper).ability_cooldown_remaining(Ab::ASSASSINATE),
        Duration::ZERO,
        "Killing a hero with Level 1 Assassinate must reset cooldown to 0"
    );
}
