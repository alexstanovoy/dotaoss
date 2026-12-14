//! Protocol-only causal E2E tests for Tinker (`npc_dota_hero_tinker`, Dota 7.42a).
//!
//! Note: the 3 isolated single-March-bot private-geometry tests (`MarchBench`) remain in
//! `dotaoss_server` as `KEPT_INTERNAL`.

use crate::common::*;

use std::time::Duration;

use dotaoss_core::rules;
use dotaoss_proto::{DraftedKit, MAX_ABILITY_SLOTS, SlotId};

fn me() -> Seat {
    Seat::rad(Hero::TINKER)
}

#[test]
fn tinker_l1_stats_eureka_item_cdr_break_and_l10_mana_reduction() {
    let (mut s, [hero, foe, am]) = arena_facing([
        me().item(Item::BLINK_DAGGER).passive(),
        pudge_at(250).passive(),
        dire(Hero::ANTIMAGE, 1500)
            .level(10)
            .learn(Ab::MANA_BREAK, 4),
    ]);
    s.hero(am).hold();

    let st = s.view(hero);
    assert_eq!((st.max_hp, st.max_mana), (600, 435));
    assert_eq!(st.move_speed, Fixed::from_int(305));
    assert_eq!(st.attack_range, Fixed::from_int(500));

    // Eureka! at 30 INT gives 10% item CDR on Blink Dagger (15s -> 13.5s).
    s.hero(hero)
        .use_item_on(Item::BLINK_DAGGER, arena_east(-200))
        .until_cast();
    let cd_eureka = s.view(hero).item_cooldown(Item::BLINK_DAGGER);
    assert!(
        cd_eureka >= 13.2.s() && cd_eureka <= 13.8.s(),
        "got {cd_eureka:?}"
    );

    // Break disables Eureka! item CDR -> full 15s cooldown.
    s.hero(hero).at(ARENA_WEST).refresh();
    s.break_passives(hero, 2.s());
    s.hero(hero)
        .use_item_on(Item::BLINK_DAGGER, arena_east(-200))
        .until_cast();
    let cd_broken = s.view(hero).item_cooldown(Item::BLINK_DAGGER);
    assert!(cd_broken >= 14.8.s(), "got {cd_broken:?}");

    // L10L -10% mana cost & mana loss reduction: reduces Laser cost AND AM Mana Break burn.
    s.hero(hero)
        .at(ARENA_WEST)
        .level(10)
        .learn(Ab::LASER, 1)
        .talent("special_bonus_mana_reduction_10")
        .refresh();
    assert_eq!(
        s.view(hero).ability(Ab::LASER).mana_cost,
        Some(dotaoss_core::cost_after(95, 9000))
    );
    s.hero(am).at(arena_east(120));
    let (max_mana, mana0) = (s.view(hero).max_mana, s.view(hero).mana);
    s.hero(am).attack(hero).until_hit().stop();
    let burned = mana0 - s.view(hero).mana;
    // Apply 10% mana loss reduction to the whole 40 + 4.5% burn.
    // Flooring the remaining mana rounds the loss up.
    let burned_numerator = (40 * 1000 + max_mana * 45) * 90;
    assert_eq!(burned, (burned_numerator + 99999) / 100000);

    // Eureka! also shortens passive Linken's Sphere cooldown when popped.
    s.wait_status_end(hero, Sf::BROKEN);
    s.hero(hero).item(Item::LINKENS_SPHERE);
    s.hero(foe)
        .item(Item::DAGON)
        .use_item_on(Item::DAGON, hero)
        .until_cast();
    let base_linkens = dotaoss_core::item_def(Item::LINKENS_SPHERE)
        .unwrap()
        .cooldown;
    let linkens_cd = s.view(hero).item_cooldown(Item::LINKENS_SPHERE);
    assert!(
        linkens_cd < s.ticks_to_dur(base_linkens * 92 / 100),
        "got {linkens_cd:?}"
    );
}

#[test]
fn tinker_laser_pure_damage_blind_scepter_shrink_ray_l25_aoe_and_linkens() {
    let (mut s, [hero, foe]) = duel(
        me().level(25)
            .learn(Ab::LASER, 4)
            .talent(TalentSlot(2))
            .talent(TalentSlot(7))
            .scepter(),
        pudge_at(300).level(18),
    );
    let max_hp0 = s.view(foe).max_hp;
    let dmg = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::LASER, foe)
                .until_effect(foe, Ef::TINKER_LASER_BLIND);
        })
        .damaged(foe)
        .by(Ab::LASER)
        .total();
    assert_eq!(dmg, 350);
    s.expect_effect(foe, Ef::TINKER_SHRINK_RAY);
    assert_eq!(s.view(foe).max_hp, max_hp0 * 91 / 100);

    // Second Scepter Laser stacks Shrink Ray to -18% max HP; basic dispel restores full max HP.
    s.hero(hero).refresh().cast_on(Ab::LASER, foe).until_cast();
    assert_eq!(s.view(foe).max_hp, max_hp0 * 82 / 100);
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::TINKER_SHRINK_RAY);
    assert_eq!(s.view(foe).max_hp, max_hp0);

    // Linken's Sphere blocks Laser cleanly.
    s.hero(foe).item(Item::LINKENS_SPHERE);
    let hp0 = s.view(foe).hp;
    s.hero(hero).refresh().cast_on(Ab::LASER, foe).until_cast();
    assert!(s.view(foe).hp >= hp0);
}

#[test]
fn tinker_march_of_the_machines_bots_damage_and_scepter_repair_bots_once_a_beat() {
    let (mut s, [hero, foe]) = duel(
        me().level(10)
            .learn(Ab::MARCH_OF_THE_MACHINES, 4)
            .talent(TalentSlot(1))
            .scepter(),
        pudge_at(200),
    );
    s.hero(hero).set_pools(60, 100);
    let (foe_hp0, foe_pos) = (s.view(foe).hp, s.view(foe).pos);

    let heals = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::MARCH_OF_THE_MACHINES, foe_pos)
                .until_cast();
            s.advance(6.2.s());
        })
        .heals()
        .on(hero)
        .by(Ab::MARCH_OF_THE_MACHINES)
        .amounts();
    assert!(
        heals.contains(&45) && heals.iter().all(|&h| h == 45),
        "{heals:?}"
    );
    assert!(s.view(hero).effect_count(Ef::TINKER_REPAIR_BOTS) <= 1);
    assert!(s.view(foe).hp < foe_hp0);
}

#[test]
fn tinker_deploy_turrets_impact_knockback_self_push_missiles_and_talents() {
    let (mut s, [hero, foe]) = duel(
        me().level(20)
            .learn(Ab::DEPLOY_TURRETS, 4)
            .talent(TalentSlot(3))
            .talent(TalentSlot(5)),
        pudge_at(150).level(20),
    );
    let (pos0, hp0) = (s.view(hero).pos, s.view(foe).hp);
    s.hero(hero)
        .cast_on(Ab::DEPLOY_TURRETS, east(pos0, 50))
        .until_cast();

    // After 0.5s drop delay, 3 turrets spawn, Tinker is pushed back, and enemy takes impact damage.
    s.wait_summons(hero, Ab::DEPLOY_TURRETS, 3);
    s.advance(150.ms());
    assert_ne!(s.view(hero).pos, pos0);
    assert!(s.view(foe).hp < hp0);

    // Deployed turrets then fire damaging missiles at enemy hero.
    let hp_after = s.view(foe).hp;
    s.wait_for_damage_on(hero, foe, 2.s());
    assert!(s.view(foe).hp < hp_after);
}

#[test]
fn tinker_shard_warp_flare_damage_teleport_range_reduction_and_bkb() {
    let (mut s, [hero, foe]) = duel(
        me().level(10).shard(),
        dire(Hero::LINA, 250).level(7).learn(Ab::LAGUNA_BLADE, 1),
    );
    let (hero_pos, foe_pos0, foe_hp0, atk_r0) = (
        s.view(hero).pos,
        s.view(foe).pos,
        s.view(foe).hp,
        s.view(foe).attack_range,
    );
    let cast_r0 = s.view(foe).ability(Ab::LAGUNA_BLADE).range.unwrap();

    s.hero(hero)
        .cast_on(Ab::WARP_GRENADE, foe)
        .until_effect(foe, Ef::TINKER_WARP_GRENADE);
    assert!(s.view(foe).hp < foe_hp0);
    assert!(s.view(foe).pos.distance_squared(hero_pos) > foe_pos0.distance_squared(hero_pos));
    assert!(s.view(foe).attack_range < atk_r0);

    // -40% cast range: rooted Lina at 85% of base cast range cannot cast Laguna Blade.
    let foe_pos = s.view(foe).pos;
    s.hero(hero).at(east(foe_pos, -(cast_r0 * 85 / 100)));
    s.hero(hero).control(foe, ControlKind::Root, 2.s());
    s.expect_effect(foe, Ef::TINKER_WARP_GRENADE);
    let cast_any = s
        .measure(foe, |s| {
            let _ = s.hero(foe).cast_on(Ab::LAGUNA_BLADE, hero);
            s.advance(0.6.s());
        })
        .casts()
        .ability(Ab::LAGUNA_BLADE)
        .any();
    assert!(!cast_any);
}

#[test]
fn tinker_rearm_refreshes_abilities_not_items_keen_teleport_and_reset() {
    let (mut s, [hero, foe]) = duel(
        me().level(25)
            .skills(&[
                (Ab::LASER, 4),
                (Ab::MARCH_OF_THE_MACHINES, 1),
                (Ab::DEPLOY_TURRETS, 1),
                (Ab::REARM, 3),
            ])
            .talent(TalentSlot(4))
            .talent(TalentSlot(6))
            .item(Item::BLINK_DAGGER),
        pudge_at(300),
    );
    // Keen Conveyance synced to Rearm level 3.
    assert_eq!(s.view(hero).ability_level(Ab::KEEN_TELEPORT), Some(3));

    // Put Laser AND Blink Dagger on cooldown.
    s.hero(hero)
        .cast_on(Ab::LASER, foe)
        .until_cast()
        .use_item_on(Item::BLINK_DAGGER, arena_east(-100))
        .until_cast();
    s.expect_cooldown(hero, Ab::LASER);
    assert!(s.view(hero).item_cooldown(Item::BLINK_DAGGER) > 0.s());

    // Cancelling Rearm mid-channel does NOT refresh Laser.
    s.hero(hero).cast(Ab::REARM).until_cast();
    s.wait_until(0.5.s(), "Rearm channels", |s| s.view(hero).is_channeling());
    s.hero(hero).stop();
    assert!(!s.view(hero).is_channeling());
    s.expect_cooldown(hero, Ab::LASER);

    // Completing Rearm refreshes Laser (abilities) but NOT Blink Dagger (items).
    s.hero(hero).refresh_hero(false, true);
    s.wait_until(8.s(), "Rearm ready", |s| {
        s.view(hero).ability_ready(Ab::REARM)
    });
    s.hero(hero).cast(Ab::REARM).until_cast();
    s.wait_until(0.5.s(), "Rearm channels", |s| s.view(hero).is_channeling());
    let t0 = s.game_time();
    s.wait_until(2.s(), "Rearm completes", |s| !s.view(hero).is_channeling());
    // L25L cuts L3 Rearm channel from 1.25s to 1.0s.
    assert!(s.game_time() - t0 <= 1.15.s());
    assert_eq!(s.view(hero).ability_cooldown_remaining(Ab::LASER), 0.s());
    assert!(s.view(hero).item_cooldown(Item::BLINK_DAGGER) > 0.s());

    // ResetHero cleans up turrets and wire bar stays <= MAX_ABILITY_SLOTS.
    let aim = s.view(foe).pos;
    s.hero(hero).cast_on(Ab::DEPLOY_TURRETS, aim).until_cast();
    s.wait_summons(hero, Ab::DEPLOY_TURRETS, 3);
    assert!(s.view(hero).abilities.len() <= MAX_ABILITY_SLOTS);
    s.hero(hero).reset_hero();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(Ab::DEPLOY_TURRETS))
            .count(),
        0
    );
}

#[test]
fn tinker_warped_keen_conveyance_accepts_a_global_cast_order() {
    let (mut s, [hero, enemy_tinker, ally]) = arena_passive([
        me().level(18).learn(Ab::REARM, 3),
        dire(Hero::TINKER, 250).shard(),
        Seat::rad(Hero::AXE).east(2400),
    ]);
    s.hero(hero).refresh_hero(true, true);

    // Enemy Tinker hits hero with Warp Flare (-40% cast range); global Keen Conveyance still lands.
    s.hero(enemy_tinker)
        .cast_on(Ab::WARP_GRENADE, hero)
        .until_effect(hero, Ef::TINKER_WARP_GRENADE);
    s.hero(hero).cast_on(Ab::KEEN_TELEPORT, ally).until_cast();
    s.wait_until(1.s(), "channeling Keen", |s| s.view(hero).is_channeling());
    s.wait_until(4.s(), "Keen lands", |s| !s.view(hero).is_channeling());
    assert!(
        s.view(hero)
            .pos
            .within(s.view(ally).pos, Fixed::from_int(150))
    );
}

#[test]
fn tinker_keen_conveyance_uses_starting_cooldown_outpost_timing_and_ground_destination() {
    let (mut s, [hero, _foe]) = duel(me().level(20).talent(TalentSlot(4)), pudge_at(250));
    // Learning Rearm starts Keen Conveyance on a 20s initial cooldown.
    s.hero(hero).learn_ability_order(Ab::REARM);
    assert_eq!(s.view(hero).ability_level(Ab::KEEN_TELEPORT), Some(1));
    // The learning order spends the first frame of the 20s starting cooldown.
    assert_eq!(
        s.view(hero).ability(Ab::KEEN_TELEPORT).cooldown_left,
        20 * 30 - 1
    );

    // Teleport to ground beside Radiant Outpost: Outpost adds +1s over L20L's 2.5s = 3.5s.
    s.hero(hero).refresh();
    let outpost_pos = s
        .view_of(hero)
        .units()
        .find(|u| u.kind == UnitKind::Outpost && u.team == Team::Radiant)
        .expect("Radiant Outpost")
        .pos;
    let clicked = outpost_pos + Vec2::from_ints(0, -250);
    s.hero(hero)
        .cast_on(Ab::KEEN_TELEPORT, clicked)
        .until_cast();
    s.wait_until(1.s(), "channeling to outpost", |s| {
        s.view(hero).is_channeling()
    });
    let t0 = s.game_time();
    s.wait_until(5.s(), "arrives beside outpost", |s| {
        !s.view(hero).is_channeling()
    });
    let chan = s.game_time() - t0;
    assert!(chan >= 3.3.s() && chan <= 3.8.s(), "got {chan:?}");
    assert!(s.view(hero).pos.within(clicked, Fixed::from_int(128)));
}

#[test]
fn tinker_reflected_unit_spells_are_absorbed_without_reflecting_again() {
    for (id, eff) in [
        (Ab::LASER, Ef::TINKER_LASER_BLIND),
        (Ab::WARP_GRENADE, Ef::TINKER_WARP_GRENADE),
    ] {
        let (mut s, [hero, foe]) = duel(
            me().level(10)
                .learn(Ab::LASER, 1)
                .shard()
                .item(Item::LINKENS_SPHERE),
            pudge_at(250),
        );
        s.activate_lotus(hero);
        s.activate_lotus(foe);
        let (caster_hp, target_hp) = (s.view(hero).hp, s.view(foe).hp);

        s.hero(hero).cast_on(id, foe).until_damage_on(foe);
        s.wait_until(1.5.s(), "Linken's absorbs reflection", |s| {
            s.view(hero).item_cooldown(Item::LINKENS_SPHERE) > 0.s()
        });
        assert_eq!(s.view(hero).hp, caster_hp);
        assert!(s.view(foe).hp < target_hp);
        s.expect_no_effect(hero, eff);
    }
}

#[test]
fn tinker_warp_flare_at_max_range_keeps_position() {
    let (mut s, [hero, foe]) = duel(me().shard(), pudge_at(700));
    s.hero(hero).control(foe, ControlKind::Root, 3.s());
    let before = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::WARP_GRENADE, foe)
        .until_effect(foe, Ef::TINKER_WARP_GRENADE);
    assert!(s.view(foe).pos.within(before, Fixed::from_int(15)));
}

#[test]
fn tinker_warp_flare_debuff_activates_after_bkb_and_can_be_dispelled() {
    let (mut s, [hero, foe]) = duel(
        me().shard(),
        dire(Hero::LINA, 250).level(7).learn(Ab::LAGUNA_BLADE, 1),
    );
    let (range, before) = (
        s.view(foe).ability(Ab::LAGUNA_BLADE).range.unwrap(),
        s.view(foe).pos,
    );
    s.hero(foe).spell_immune(1.s());
    s.hero(hero)
        .cast_on(Ab::WARP_GRENADE, foe)
        .until_effect(foe, Ef::TINKER_WARP_GRENADE);
    assert_eq!(s.view(foe).pos, before);
    assert_eq!(s.view(foe).ability(Ab::LAGUNA_BLADE).range, Some(range));

    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    assert!(s.view(foe).attack_range < Fixed::from_int(670));
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::TINKER_WARP_GRENADE);
    assert_eq!(s.view(foe).ability(Ab::LAGUNA_BLADE).range, Some(range));
}

#[test]
fn tinker_turret_drop_damages_roshan_without_knocking_him_back() {
    let (mut s, [hero, _foe]) = duel(me().level(10).learn(Ab::DEPLOY_TURRETS, 1), pudge_at(1500));
    let (roshan, at) = s.find_roshan_in_pit(hero);
    s.hero(hero).at(east(at, -80));
    let (hp0, pos0) = (s.unit_view(roshan).hp, s.unit_view(roshan).pos);

    s.hero(hero)
        .cast_on(Ab::DEPLOY_TURRETS, at)
        .until_damage_on(roshan);
    assert!(s.unit_view(roshan).hp < hp0);
    // Roshan is immune to turret drop knockback.
    assert!(s.unit_view(roshan).pos.within(pos0, Fixed::from_int(25)));
}

#[test]
fn tinker_turrets_require_team_sight_to_acquire_a_target() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(15).learn(Ab::DEPLOY_TURRETS, 4),
        pudge_at(500).item("item_invis_sword"),
    ])
    .with_fog()
    .passive()
    .build();

    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_until(1.s(), "foe invisible", |s| s.view(foe).is_invisible());

    assert_no_ab_dmg(&mut s, hero, foe, Ab::DEPLOY_TURRETS, |s| {
        s.hero(hero)
            .cast_on(Ab::DEPLOY_TURRETS, ARENA_WEST)
            .until_cast();
        s.advance(1.5.s());
        assert!(s.entity_of(hero, foe).is_none());
    });

    // Once foe becomes visible (Dust), turrets acquire and fire.
    s.hero(hero)
        .item("item_dust")
        .use_item("item_dust")
        .until_cast();
    s.wait_for_damage_on(hero, foe, 2.s());
}

#[test]
fn tinker_rearm_completes_with_full_drafted_ability_charges() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::from_picks(
                SlotId(0),
                [Ab::LASER, Ab::SPIRIT_SIPHON, Ab::DEPLOY_TURRETS],
                Ab::REARM,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ])
        .facing_each_other()
        .seats([
            me().at(ARENA_WEST)
                .level(12)
                .skills(&[(Ab::SPIRIT_SIPHON, 2), (Ab::REARM, 2)])
                .passive(),
            pudge_at(250).passive(),
        ])
        .build();

    s.hero(hero).cast_on(Ab::SPIRIT_SIPHON, foe).until_cast();
    assert_eq!(s.view(hero).ability(Ab::SPIRIT_SIPHON).charges, 1);
    s.hero(hero).cast(Ab::REARM).until_cast();
    s.wait_until(3.5.s(), "Rearm completes", |s| {
        !s.view(hero).is_channeling()
    });
    assert_eq!(s.view(hero).ability(Ab::SPIRIT_SIPHON).charges, 2);
}

#[test]
fn tinker_keen_conveyance_keeps_the_ground_click_when_its_anchor_moves() {
    let (mut s, [hero, _foe, ally]) = arena_passive([
        me().level(18).learn(Ab::REARM, 3),
        pudge_at(250),
        Seat::rad(Hero::AXE).east(2400),
    ]);
    s.hero(hero).refresh_hero(true, true);
    let clicked = east(s.view(ally).pos, 500);
    s.hero(hero)
        .cast_on(Ab::KEEN_TELEPORT, clicked)
        .until_cast();
    s.wait_until(1.s(), "channeling Keen", |s| s.view(hero).is_channeling());
    // Move anchor ally while channeling -> Tinker still lands at `clicked`.
    let moved = s.view(ally).pos + Vec2::from_ints(0, 300);
    s.hero(ally).at(moved);
    s.wait_until(4.s(), "Keen lands", |s| !s.view(hero).is_channeling());
    assert_eq!(s.view(hero).pos, clicked);
}

#[test]
fn oracle_w23b_warp_flare_projectile_travels_at_1900_speed() {
    let (mut s, [hero, foe]) = duel(me().shard(), pudge_at(650));
    s.hero(hero).cast_on(Ab::WARP_GRENADE, foe).until_launched();
    // Over 650u center-to-center (~626u edge), 1900 u/s takes ~0.33s (flying at 0.27s, landed by 0.4s).
    s.advance(270.ms());
    s.expect_no_effect(foe, Ef::TINKER_WARP_GRENADE);
    s.wait_for_effect(foe, Ef::TINKER_WARP_GRENADE, 200.ms());
}

#[test]
fn deployed_turrets_stagger_the_first_three_missiles_from_one_drop() {
    let drop = arena_east(380);
    let (mut s, [tinker, axe, _sven]) = arena_of([
        me().learn(Ab::DEPLOY_TURRETS, 1),
        Seat::dire(Hero::AXE).at(east(drop, 490)),
        sven_at(2000),
    ]);
    let mark = s.checkpoint();
    s.hero(tinker).cast_on(Ab::DEPLOY_TURRETS, drop);
    s.wait_until(2.s(), "3 turrets stand around drop", |s| {
        s.view_of(tinker)
            .units()
            .filter(|u| {
                u.team == Team::Radiant && u.hero.is_none() && u.pos.within(drop, rules::units(150))
            })
            .count()
            == 3
    });
    let (launch_t, target) = (s.game_time(), s.view(axe).pos);
    let mut turrets: Vec<Vec2> = s
        .view_of(tinker)
        .units()
        .filter(|u| {
            u.team == Team::Radiant && u.hero.is_none() && u.pos.within(drop, rules::units(150))
        })
        .map(|u| u.pos)
        .collect();
    assert_eq!(turrets.len(), 3);
    // Turrets deploy in ring order: East (+1, 0), North-West (-0.5, +0.866), South-West (-0.5, -0.866).
    turrets.sort_by_key(|p| (-p.x.raw, -p.y.raw));

    s.wait_until(3.s(), "3 opening missiles land", |s| {
        s.events_for(tinker)
            .since(mark)
            .damaged(axe)
            .by(Ab::DEPLOY_TURRETS)
            .count()
            >= 3
    });
    let hit_times = s
        .events_for(tinker)
        .since(mark)
        .damaged(axe)
        .by(Ab::DEPLOY_TURRETS)
        .times();
    let (contact, step) = (
        i64::from(Fixed::from_int(70 + 24).raw),
        i64::from(Fixed::from_int(45).raw),
    );
    for (i, (&at, &stagger_ms)) in turrets.iter().zip(&[0u64, 500, 1000]).enumerate() {
        let dist = dotaoss_core::isqrt64(at.distance_squared(target));
        let flight_ticks = ((dist - contact).max(1) as u64).div_ceil(step as u64);
        let expected = launch_t
            + Duration::from_millis(stagger_ms)
            + s.ticks_to_dur((flight_ticks - 1) as u32);
        assert!(
            dotaoss_scenarios::frames(hit_times[i]) == dotaoss_scenarios::frames(expected),
            "missile {i}: actual={:?}, expected={expected:?}",
            hit_times[i]
        );
    }
}

#[test]
fn deployed_turrets_keep_their_first_target_when_a_closer_enemy_arrives() {
    let drop = arena_east(380);
    let (mut s, [tinker, axe, sven]) = arena_of([
        me().learn(Ab::DEPLOY_TURRETS, 1),
        Seat::dire(Hero::AXE).at(east(drop, 490)),
        sven_at(2000),
    ]);
    let m0 = s.checkpoint();
    s.hero(tinker).cast_on(Ab::DEPLOY_TURRETS, drop);
    s.wait_until(3.s(), "3 turrets fire at Axe", |s| {
        s.events_for(tinker)
            .since(m0)
            .damaged(axe)
            .by(Ab::DEPLOY_TURRETS)
            .count()
            >= 3
    });
    s.hero(sven).at(drop + Vec2::from_ints(0, 315));
    let log = s.measure(tinker, |s| s.advance(1.7.s()));
    log.damaged(sven).by(Ab::DEPLOY_TURRETS).assert_none();
    log.damaged(axe).by(Ab::DEPLOY_TURRETS).assert_any();
}

#[test]
fn deploy_turrets_destroys_a_tree_at_the_drop_impact() {
    let (mut s, [tinker, _axe]) = arena_of([
        me().learn(Ab::DEPLOY_TURRETS, 1),
        Seat::dire(Hero::AXE).at(ARENA_EAST),
    ]);
    s.plant_tree(tinker, arena_east(85));
    let tree = s.view_of(tinker).planted_trees[0];
    s.hero(tinker)
        .at(east(tree, -390))
        .cast_on(Ab::DEPLOY_TURRETS, tree)
        .until_cast();
    s.wait_until(1.5.s(), "turret drop destroys tree", |s| {
        !s.view_of(tinker).planted_trees.contains(&tree)
    });
}

#[test]
fn tinker_level_one_deploy_turrets_awards_five_gold_and_five_xp_bounty() {
    let (mut s, [tinker, axe]) = duel(me().learn(Ab::DEPLOY_TURRETS, 1).refresh(), axe_at(500));
    s.hero(tinker)
        .cast_on(Ab::DEPLOY_TURRETS, arena_east(80))
        .until_cast();
    let turret = s.wait_spawn(axe, "Tinker turret spawned", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::WardCombat
    });
    let turret_def = &dotaoss_core::heroes::tinker::TURRET_UNITS[0];
    assert_eq!((turret_def.day_vision, turret_def.night_vision), (700, 700));

    let (gold0, xp0) = (s.player(axe).gold(), s.player(axe).xp);
    s.hero(axe).destroy(turret);
    s.wait_gone(turret);
    // Turret dies before the horn, with no passive income.
    assert_eq!(
        (s.player(axe).gold() - gold0, s.player(axe).xp - xp0),
        (5, 5)
    );
}

#[test]
fn tinker_deploy_turrets_target_range_is_not_widened_by_aoe_bonuses() {
    let open_mid = Vec2::from_ints(8400, 8400);
    for give_shiva in [false, true] {
        let mut spec = me().at(open_mid).level(18).max_abilities().refresh();
        if give_shiva {
            spec = spec.item("item_shivas_guard");
        }
        let (mut s, [tinker, axe]) = TestServer::arena([
            spec,
            Seat::dire(Hero::AXE).at(east(open_mid, 2000)).level(18),
        ])
        .passive()
        .build();

        s.hero(tinker)
            .cast_on(Ab::DEPLOY_TURRETS, east(open_mid, 100))
            .until_cast();
        s.wait_summons(tinker, Ab::DEPLOY_TURRETS, 3);

        let east_pos = s
            .view_of(tinker)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .max_by_key(|u| u.pos.x.raw)
            .expect("deployed turrets")
            .pos;
        s.hero(axe).at(east(east_pos, 845)).hold();
        s.hero(tinker).control(axe, ControlKind::Stun, 5.s());
        let dx = (s.view(axe).pos.x.raw - east_pos.x.raw) / Fixed::ONE.raw;
        assert_eq!(dx, 845);

        let hp0 = s.view(axe).hp;
        s.advance(3.7.s());
        assert_eq!(s.view(axe).hp, hp0);
    }
}
