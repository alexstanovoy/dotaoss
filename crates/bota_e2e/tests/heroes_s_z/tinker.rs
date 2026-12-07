//! Protocol-only causal E2E tests for Tinker (`npc_dota_hero_tinker`, Dota 7.42a).
//!
//! Note: the 3 isolated single-March-bot private-geometry tests (`MarchBench`) remain in
//! `bota_server` as `KEPT_INTERNAL`.

use bota_proto::{
    AbilityId, ControlKind, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    MAX_ABILITY_SLOTS, SlotId, TalentSlot, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn tinker_l1_stats_eureka_item_cdr_break_and_l10_mana_reduction() {
    let (mut s, [hero, foe, am]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::dire(HeroId::ANTIMAGE)
                .at(ARENA_WEST + Vec2::from_ints(1500, 0))
                .level(10)
                .learn(AbilityId::MANA_BREAK, 4),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));
    s.hero(am).hold();

    let st = s.view(hero);
    assert_eq!(st.max_hp, 600);
    assert_eq!(st.max_mana, 435);
    assert_eq!(st.move_speed, Fixed::from_int(305));
    assert_eq!(st.attack_range, Fixed::from_int(500));

    // Eureka! at 30 INT gives 10% item CDR on Blink Dagger (15s -> 13.5s).
    let base_cd_secs = 15.0;
    s.hero(hero)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(-200, 0))
        .until_cast();
    let cd_eureka = s.view(hero).item_cooldown(ItemId::BLINK_DAGGER);
    assert!(
        cd_eureka >= secs(base_cd_secs * 0.88) && cd_eureka <= secs(base_cd_secs * 0.92),
        "Eureka! must grant ~10% item CDR on Blink (got {cd_eureka:?})"
    );

    // Break disables Eureka! item CDR -> full 15s cooldown.
    s.hero(hero).at(ARENA_WEST).refresh();
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    // Wait out Blink Dagger's 3s damage-taken lockout while 4s Silver Edge Break is still active.
    s.advance(secs(3.1));
    assert!(
        s.view(hero).is_broken(),
        "Silver Edge Break must still be active"
    );
    s.hero(hero)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(-200, 0))
        .until_cast();
    let cd_broken = s.view(hero).item_cooldown(ItemId::BLINK_DAGGER);
    assert!(
        cd_broken >= secs(base_cd_secs - 0.2),
        "Break must disable Eureka! item CDR (got {cd_broken:?})"
    );

    // L10L -10% mana cost & mana loss reduction: reduces Laser mana cost AND Anti-Mage Mana Break burn!
    s.hero(hero)
        .at(ARENA_WEST)
        .level(10)
        .learn(AbilityId::LASER, 1)
        .talent("special_bonus_mana_reduction_10")
        .refresh();
    assert_eq!(
        s.view(hero).ability(AbilityId::LASER).mana_cost,
        Some(bota_core::cost_after(95, 9000))
    );

    s.hero(am).at(ARENA_WEST + Vec2::from_ints(120, 0));
    let max_mana = s.view(hero).max_mana;
    let mana_before = s.view(hero).mana;
    s.hero(am).attack(hero).until_hit();
    s.hero(am).stop();
    let burned = mana_before - s.view(hero).mana;
    let raw_burn = 40 + max_mana * 45 / 1000;
    let expected_burn = raw_burn * 90 / 100;
    assert!(
        (burned - expected_burn).abs() <= 2,
        "10% mana loss reduction must reduce Mana Break burn ({burned} vs {expected_burn})"
    );

    // Eureka! also shortens passive Linken's Sphere cooldown when popped.
    s.wait_until(secs(6.0), "break ends", |srv| !srv.view(hero).is_broken());
    s.hero(hero).item(ItemId::LINKENS_SPHERE);
    s.hero(foe).item(ItemId::DAGON);
    s.hero(foe).use_item_on(ItemId::DAGON, hero).until_cast();
    let linkens_cd = s.view(hero).item_cooldown(ItemId::LINKENS_SPHERE);
    let base_linkens = bota_core::item_def(ItemId::LINKENS_SPHERE)
        .unwrap()
        .cooldown;
    let base_linkens_secs = f64::from(base_linkens) / f64::from(bota_core::rules::TICKS_PER_SECOND);
    assert!(
        linkens_cd < secs(base_linkens_secs * 0.92),
        "Eureka! must reduce Linken's Sphere cooldown ({linkens_cd:?} < {base_linkens_secs}s)"
    );
}

#[test]
fn tinker_laser_pure_damage_blind_scepter_shrink_ray_l25_aoe_and_linkens() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::LASER, 4)
                .talent(TalentSlot(2))
                .talent(TalentSlot(7))
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(18),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let max_hp_before = s.view(foe).max_hp;
    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::LASER, foe)
        .until_effect(foe, EffectId::TINKER_LASER_BLIND);
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::LASER))
            .total(),
        350
    );
    assert!(s.view(foe).has_effect(EffectId::TINKER_SHRINK_RAY));
    assert_eq!(s.view(foe).max_hp, max_hp_before * 91 / 100);

    // Second Scepter Laser stacks Shrink Ray to -18% max HP; basic dispel restores full max HP.
    s.hero(hero).refresh();
    s.hero(hero).cast_on(AbilityId::LASER, foe).until_cast();
    assert_eq!(s.view(foe).max_hp, max_hp_before * 82 / 100);
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::TINKER_SHRINK_RAY));
    assert_eq!(s.view(foe).max_hp, max_hp_before);

    // Linken's Sphere blocks Laser cleanly.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(hero).refresh();
    let hp_before = s.view(foe).hp;
    s.hero(hero).cast_on(AbilityId::LASER, foe).until_cast();
    assert!(s.view(foe).hp >= hp_before);
}

#[test]
fn tinker_march_of_the_machines_bots_damage_and_scepter_repair_bots_once_a_beat() {
    // Covers both March damage + Scepter Repair Bots HoT (45/s once per beat regardless of bot count).
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::MARCH_OF_THE_MACHINES, 4)
                .talent(TalentSlot(1))
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    s.hero(hero).set_pools(60, 100);
    let enemy_hp_before = s.view(foe).hp;

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::MARCH_OF_THE_MACHINES, foe_pos)
        .until_cast();
    s.advance(secs(6.2));

    let hero_id = s.entity_of(hero, hero).unwrap();
    let heals: Vec<i32> = s
        .events_for(hero)
        .since(mark)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::MARCH_OF_THE_MACHINES)),
                ..
            } if target == hero_id => Some(amount),
            _ => None,
        })
        .collect();
    assert!(
        heals.contains(&45),
        "Repair Bots must heal 45 per beat: {heals:?}"
    );
    assert!(
        heals.iter().all(|&h| h == 45),
        "Multiple March bots must only grant one Repair Bots HoT beat (45/s), got {heals:?}"
    );
    let repair_effects = s
        .view(hero)
        .effects
        .iter()
        .filter(|e| e.id == EffectId::TINKER_REPAIR_BOTS)
        .count();
    assert!(repair_effects <= 1);
    assert!(s.view(foe).hp < enemy_hp_before);
}

#[test]
fn tinker_deploy_turrets_impact_knockback_self_push_missiles_and_talents() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::DEPLOY_TURRETS, 4)
                .talent(TalentSlot(3))
                .talent(TalentSlot(5)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(20),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let hero_pos_before = s.view(hero).pos;
    let foe_hp_before = s.view(foe).hp;
    let drop_pos = hero_pos_before + Vec2::from_ints(50, 0);
    s.hero(hero)
        .cast_on(AbilityId::DEPLOY_TURRETS, drop_pos)
        .until_cast();

    // After 0.5s drop delay, 3 turrets spawn, Tinker is pushed back, and enemy takes impact damage.
    s.wait_until(secs(1.5), "3 turrets spawn", |srv| {
        srv.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::DEPLOY_TURRETS))
            .count()
            == 3
    });
    s.advance(ms(150));
    assert_ne!(s.view(hero).pos, hero_pos_before);
    assert!(s.view(foe).hp < foe_hp_before);

    // Deployed turrets then fire damaging missiles at enemy hero.
    let hp_after_impact = s.view(foe).hp;
    s.advance(secs(1.8));
    assert!(s.view(foe).hp < hp_after_impact);
}

#[test]
fn tinker_shard_warp_flare_damage_teleport_range_reduction_and_bkb() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(10)
                .shard(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(7)
                .learn(AbilityId::LAGUNA_BLADE, 1),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    let hero_pos = s.view(hero).pos;
    let foe_pos_before = s.view(foe).pos;
    let foe_hp_before = s.view(foe).hp;
    let atk_range_before = s.view(foe).attack_range;
    let cast_range_before = s.view(foe).ability(AbilityId::LAGUNA_BLADE).range.unwrap();

    s.hero(hero)
        .cast_on(AbilityId::WARP_GRENADE, foe)
        .until_effect(foe, EffectId::TINKER_WARP_GRENADE);
    assert!(s.view(foe).hp < foe_hp_before);
    assert!(
        s.view(foe).pos.distance_squared(hero_pos) > foe_pos_before.distance_squared(hero_pos),
        "Warp Flare must teleport enemy away from Tinker"
    );
    assert!(s.view(foe).attack_range < atk_range_before);
    // Verify -40% cast range reduction behaviorally: rooted Lina at 85% of base cast range
    // (> 60% reduced + hull, < 100% base) cannot cast Laguna Blade while warped.
    let foe_pos = s.view(foe).pos;
    let test_dist = cast_range_before * 85 / 100;
    s.hero(hero).at(foe_pos + Vec2::from_ints(-test_dist, 0));
    s.hero(hero).control(foe, ControlKind::Root, secs(2.0));
    assert!(s.view(foe).has_effect(EffectId::TINKER_WARP_GRENADE));
    let m_warped = s.checkpoint();
    let _ = s.hero(foe).cast_on(AbilityId::LAGUNA_BLADE, hero);
    s.advance(secs(0.6));
    assert!(
        !s.events_for(foe)
            .since(m_warped)
            .casts()
            .ability(AbilityId::LAGUNA_BLADE)
            .any(),
        "Warp Flare -40% cast range must block Laguna Blade at {test_dist}u (base {cast_range_before})"
    );
}

#[test]
fn tinker_rearm_refreshes_abilities_not_items_keen_teleport_and_reset() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::LASER, 4)
                .learn(AbilityId::MARCH_OF_THE_MACHINES, 1)
                .learn(AbilityId::DEPLOY_TURRETS, 1)
                .learn(AbilityId::REARM, 3)
                .talent(TalentSlot(4))
                .talent(TalentSlot(6))
                .item(ItemId::BLINK_DAGGER),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));

    // Keen Conveyance synced to Rearm level 3!
    assert_eq!(
        s.view(hero).ability_level(AbilityId::KEEN_TELEPORT),
        Some(3)
    );

    // Put Laser AND Blink Dagger on cooldown.
    s.hero(hero).cast_on(AbilityId::LASER, foe).until_cast();
    s.hero(hero)
        .use_item_on(ItemId::BLINK_DAGGER, ARENA_WEST + Vec2::from_ints(-100, 0))
        .until_cast();
    assert!(s.view(hero).ability_cooldown_remaining(AbilityId::LASER) > secs(0.0));
    assert!(s.view(hero).item_cooldown(ItemId::BLINK_DAGGER) > secs(0.0));

    // Cancelling Rearm mid-channel does NOT refresh Laser.
    s.hero(hero).cast(AbilityId::REARM).until_cast();
    s.wait_until(secs(0.5), "Tinker channels Rearm", |srv| {
        srv.view(hero).is_channeling()
    });
    s.hero(hero).stop();
    assert!(!s.view(hero).is_channeling());
    assert!(s.view(hero).ability_cooldown_remaining(AbilityId::LASER) > secs(0.0));

    // Completing Rearm refreshes Laser (abilities) but NOT Blink Dagger (items)!
    s.hero(hero).refresh_hero(false, true);
    s.wait_until(secs(8.0), "Rearm ready", |srv| {
        srv.view(hero).ability_ready(AbilityId::REARM)
    });
    s.hero(hero).cast(AbilityId::REARM).until_cast();
    s.wait_until(secs(0.5), "Rearm channels", |srv| {
        srv.view(hero).is_channeling()
    });
    let t_start = s.game_time();
    s.wait_until(secs(2.0), "Rearm completes", |srv| {
        !srv.view(hero).is_channeling()
    });
    // L25L cuts L3 Rearm channel from 1.25s to 1.0s.
    assert!(s.game_time() - t_start <= secs(1.15));
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(AbilityId::LASER),
        secs(0.0)
    );
    assert!(s.view(hero).item_cooldown(ItemId::BLINK_DAGGER) > secs(0.0));

    // ResetHero cleans up turrets and wire bar stays <= MAX_ABILITY_SLOTS.
    let aim = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::DEPLOY_TURRETS, aim)
        .until_cast();
    s.advance(secs(0.6));
    assert!(s.view(hero).abilities.len() <= MAX_ABILITY_SLOTS);
    s.hero(hero).reset_hero();
    assert_eq!(
        s.view(hero)
            .allied_summons_by(Inflictor::Ability(AbilityId::DEPLOY_TURRETS))
            .count(),
        0
    );
}

#[test]
fn tinker_warped_keen_conveyance_accepts_a_global_cast_order() {
    let (mut s, [hero, enemy_tinker, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::REARM, 3),
            SeatSpec::dire(HeroId::TINKER)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .shard(),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, enemy_tinker, ally], secs(15.0));
    s.hero(hero).refresh_hero(true, true);

    // Enemy Tinker hits hero with Warp Flare (-40% cast range).
    s.hero(enemy_tinker)
        .cast_on(AbilityId::WARP_GRENADE, hero)
        .until_effect(hero, EffectId::TINKER_WARP_GRENADE);
    // Global Keen Conveyance onto distant ally still succeeds!
    s.hero(hero)
        .cast_on(AbilityId::KEEN_TELEPORT, ally)
        .until_cast();
    s.wait_until(secs(1.0), "channeling Keen Conveyance", |srv| {
        srv.view(hero).is_channeling()
    });
    s.wait_until(secs(4.0), "Keen Conveyance lands", |srv| {
        !srv.view(hero).is_channeling()
    });
    assert!(
        s.view(hero)
            .pos
            .within(s.view(ally).pos, Fixed::from_int(150))
    );
}

#[test]
fn tinker_keen_conveyance_uses_starting_cooldown_outpost_timing_and_ground_destination() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(20)
                .talent(TalentSlot(4)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    // Learning Rearm starts Keen Conveyance on a 20s initial cooldown!
    s.hero(hero).learn_ability_order(AbilityId::REARM);
    assert_eq!(
        s.view(hero).ability_level(AbilityId::KEEN_TELEPORT),
        Some(1)
    );
    let keen_cd = s
        .view(hero)
        .ability_cooldown_remaining(AbilityId::KEEN_TELEPORT);
    assert!(
        keen_cd >= secs(19.9) && keen_cd <= secs(20.0),
        "Learning Rearm starts Keen Conveyance on 20s initial cooldown (got {keen_cd:?})"
    );

    // Find a Radiant Outpost on the real Dota map and teleport to ground 500u beside it.
    s.hero(hero).refresh();
    let outpost_pos = s
        .view_of(hero)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Outpost && u.team == bota_proto::Team::Radiant)
        .expect("Radiant Outpost")
        .pos;
    let clicked = outpost_pos + Vec2::from_ints(0, -250);
    s.hero(hero)
        .cast_on(AbilityId::KEEN_TELEPORT, clicked)
        .until_cast();
    s.wait_until(secs(1.0), "channeling to outpost", |srv| {
        srv.view(hero).is_channeling()
    });
    let t_start = s.game_time();
    s.wait_until(
        secs(5.0),
        "arrives at clicked ground beside outpost",
        |srv| !srv.view(hero).is_channeling(),
    );
    let chan = s.game_time() - t_start;
    // Outpost adds +1s over L20L's 2.5s = 3.5s.
    assert!(chan >= secs(3.3) && chan <= secs(3.8), "got {chan:?}");
    assert!(
        s.view(hero).pos.within(clicked, Fixed::from_int(128)),
        "Keen Conveyance must land near clicked ground {clicked:?}, landed at {:?} (outpost {outpost_pos:?})",
        s.view(hero).pos
    );
}

#[test]
fn tinker_reflected_unit_spells_are_absorbed_without_reflecting_again() {
    for id in [AbilityId::LASER, AbilityId::WARP_GRENADE] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::TINKER)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::LASER, 1)
                    .shard()
                    .item(ItemId::LINKENS_SPHERE),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            ])
            .build();
        s.disarm_all(&[hero, foe], secs(15.0));
        s.activate_lotus(hero);
        s.activate_lotus(foe);
        let caster_hp = s.view(hero).hp;
        let target_hp = s.view(foe).hp;

        s.hero(hero).cast_on(id, foe).until_damage_on(foe);
        s.wait_for_no_projectiles(hero, secs(1.5));
        assert_eq!(
            s.view(hero).hp,
            caster_hp,
            "{id:?} return must be absorbed by Linken's"
        );
        assert!(s.view(foe).hp < target_hp);
        assert!(s.view(hero).item_cooldown(ItemId::LINKENS_SPHERE) > secs(0.0));
        let main_effect = if id == AbilityId::LASER {
            EffectId::TINKER_LASER_BLIND
        } else {
            EffectId::TINKER_WARP_GRENADE
        };
        assert!(!s.view(hero).has_effect(main_effect));
    }
}

#[test]
fn tinker_warp_flare_at_max_range_keeps_position() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(700, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    s.hero(hero).control(foe, ControlKind::Root, secs(3.0));
    let before = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::WARP_GRENADE, foe)
        .until_effect(foe, EffectId::TINKER_WARP_GRENADE);
    assert!(
        s.view(foe).pos.within(before, Fixed::from_int(15)),
        "Warp Flare at max range keeps target near position ({before:?} vs {:?})",
        s.view(foe).pos
    );
}

#[test]
fn tinker_warp_flare_debuff_activates_after_bkb_and_can_be_dispelled() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(7)
                .learn(AbilityId::LAGUNA_BLADE, 1),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    let range = s.view(foe).ability(AbilityId::LAGUNA_BLADE).range.unwrap();
    s.hero(foe).spell_immune(secs(1.0));
    let before = s.view(foe).pos;

    s.hero(hero)
        .cast_on(AbilityId::WARP_GRENADE, foe)
        .until_effect(foe, EffectId::TINKER_WARP_GRENADE);
    assert_eq!(s.view(foe).pos, before);
    assert_eq!(
        s.view(foe).ability(AbilityId::LAGUNA_BLADE).range,
        Some(range)
    );

    s.wait_until(secs(1.5), "BKB expires", |srv| {
        !srv.view(foe).is_debuff_immune()
    });
    assert!(
        s.view(foe).attack_range < Fixed::from_int(670),
        "Warp Flare debuff activates after BKB expires, cutting attack range"
    );
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::TINKER_WARP_GRENADE));
    assert_eq!(
        s.view(foe).ability(AbilityId::LAGUNA_BLADE).range,
        Some(range)
    );
}

#[test]
fn tinker_turret_drop_damages_roshan_without_knocking_him_back() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .level(10)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
        ])
        .build();
    let (roshan, at) = s.find_roshan_in_pit(hero);
    s.hero(hero).at(at + Vec2::from_ints(-80, 0));
    let hp_before = s.unit_view(roshan).hp;
    let pos_before = s.unit_view(roshan).pos;

    s.hero(hero)
        .cast_on(AbilityId::DEPLOY_TURRETS, at)
        .until_cast();
    s.advance(secs(0.65));
    assert!(s.unit_view(roshan).hp < hp_before);
    // Roshan is immune to turret drop knockback (may aggro-step a few units toward Tinker, never pushed away).
    assert!(
        s.unit_view(roshan)
            .pos
            .within(pos_before, Fixed::from_int(25)),
        "Turret drop must not knock Roshan back (was {pos_before:?}, now {:?})",
        s.unit_view(roshan).pos
    );
}

#[test]
fn tinker_turrets_require_team_sight_to_acquire_a_target() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::TINKER, HeroId::PUDGE, 500);
    s.hero(hero).level(15).learn(AbilityId::DEPLOY_TURRETS, 4);
    s.disarm_all(&[hero, foe], secs(15.0));

    s.hero(foe).item("item_invis_sword");
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_until(secs(1.0), "foe invisible", |srv| {
        srv.view(foe).is_invisible()
    });

    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::DEPLOY_TURRETS, ARENA_WEST)
        .until_cast();
    s.advance(secs(1.5));
    assert!(s.entity_of(hero, foe).is_none());
    s.events_for(hero)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::DEPLOY_TURRETS))
        .assert_none();

    // Once foe becomes visible (Dust of Appearance), turrets acquire and fire!
    s.hero(hero).item("item_dust");
    s.hero(hero).use_item("item_dust").until_cast();
    s.wait_for_damage_on(hero, foe, secs(2.0));
}

#[test]
fn tinker_rearm_completes_with_full_drafted_ability_charges() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [
                AbilityId::LASER,
                AbilityId::SPIRIT_SIPHON,
                AbilityId::DEPLOY_TURRETS,
            ],
            AbilityId::REARM,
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
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::SPIRIT_SIPHON, 2)
                .learn(AbilityId::REARM, 2),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    s.hero(hero)
        .cast_on(AbilityId::SPIRIT_SIPHON, foe)
        .until_cast();
    assert_eq!(s.view(hero).ability(AbilityId::SPIRIT_SIPHON).charges, 1);

    s.hero(hero).cast(AbilityId::REARM).until_cast();
    s.wait_until(secs(3.5), "Rearm completes", |srv| {
        !srv.view(hero).is_channeling()
    });
    assert_eq!(s.view(hero).ability(AbilityId::SPIRIT_SIPHON).charges, 2);
}

#[test]
fn tinker_keen_conveyance_keeps_the_ground_click_when_its_anchor_moves() {
    let (mut s, [hero, _foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::REARM, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, ally], secs(15.0));
    s.hero(hero).refresh_hero(true, true);
    let clicked = s.view(ally).pos + Vec2::from_ints(500, 0);
    s.hero(hero)
        .cast_on(AbilityId::KEEN_TELEPORT, clicked)
        .until_cast();
    s.wait_until(secs(1.0), "channeling Keen Conveyance", |srv| {
        srv.view(hero).is_channeling()
    });
    // Move anchor ally while channeling -> Tinker still lands at `clicked`!
    let moved = s.view(ally).pos + Vec2::from_ints(0, 300);
    s.hero(ally).at(moved);
    s.wait_until(secs(4.0), "Keen Conveyance lands", |srv| {
        !srv.view(hero).is_channeling()
    });
    assert_eq!(s.view(hero).pos, clicked);
}

#[test]
fn oracle_w23b_warp_flare_projectile_travels_at_1900_speed() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TINKER).at(ARENA_WEST).shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    s.hero(hero)
        .cast_on(AbilityId::WARP_GRENADE, foe)
        .until_launched();
    // Over 650u center-to-center (~626u edge), 1900 u/s takes ~0.33s (still flying at 0.27s, landed by 0.4s).
    s.advance(ms(270));
    assert!(!s.view(foe).has_effect(EffectId::TINKER_WARP_GRENADE));
    s.wait_for_effect(foe, EffectId::TINKER_WARP_GRENADE, ms(200));
}

#[test]
fn deployed_turrets_stagger_the_first_three_missiles_from_one_drop() {
    use bota_core::rules;
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;
    use std::time::Duration;

    let drop = ARENA_WEST + Vec2::from_ints(380, 0);
    let (mut s, [tinker, axe, _sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::AXE).at(drop + Vec2::from_ints(490, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    let mark = s.checkpoint();
    s.hero(tinker).cast_on(AbilityId::DEPLOY_TURRETS, drop);
    s.wait_until(secs(2.0), "turrets stand around drop", |srv| {
        srv.view_of(tinker)
            .units()
            .filter(|u| {
                u.team == Team::Radiant && u.hero.is_none() && u.pos.within(drop, rules::units(150))
            })
            .count()
            == 3
    });
    let launch_t = s.game_time();
    let target = s.view(axe).pos;
    let mut turrets: Vec<_> = s
        .view_of(tinker)
        .units()
        .filter(|u| {
            u.team == Team::Radiant && u.hero.is_none() && u.pos.within(drop, rules::units(150))
        })
        .map(|u| (u.id, u.pos))
        .collect();
    turrets.sort_by_key(|&(id, _)| id);
    s.wait_until(secs(3.0), "three opening missiles land", |srv| {
        srv.events_for(tinker)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::DEPLOY_TURRETS)
            .count()
            >= 3
    });
    let hit_times = s
        .events_for(tinker)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::DEPLOY_TURRETS)
        .times();
    let contact = i64::from(Fixed::from_int(70 + 24).raw);
    let step = i64::from(Fixed::from_int(45).raw);
    for (i, (&(_, at), &stagger_ms)) in turrets.iter().zip(&[0u64, 500, 1000]).enumerate() {
        let dist = bota_core::isqrt64(at.distance_squared(target));
        let flight_ticks = ((dist - contact).max(1) as u64).div_ceil(step as u64);
        let expected = launch_t
            + Duration::from_millis(stagger_ms)
            + Duration::from_nanos((flight_ticks - 1) * 1_000_000_000 / 30);
        let diff = hit_times[i].abs_diff(expected);
        assert!(
            diff <= ms(35),
            "missile {i}: actual={:?}, expected={expected:?}",
            hit_times[i]
        );
    }
}

#[test]
fn deployed_turrets_keep_their_first_target_when_a_closer_enemy_arrives() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let drop = ARENA_WEST + Vec2::from_ints(380, 0);
    let (mut s, [tinker, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::AXE).at(drop + Vec2::from_ints(490, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    let m0 = s.checkpoint();
    s.hero(tinker).cast_on(AbilityId::DEPLOY_TURRETS, drop);
    s.wait_until(secs(3.0), "all 3 turrets fire at Axe", |srv| {
        srv.events_for(tinker)
            .since(m0)
            .damaged(axe)
            .by_ability(AbilityId::DEPLOY_TURRETS)
            .count()
            >= 3
    });
    s.hero(sven).at(drop + Vec2::from_ints(0, 315));
    let m1 = s.checkpoint();
    s.advance(secs(1.7));
    s.events_for(tinker)
        .since(m1)
        .damaged(sven)
        .by_ability(AbilityId::DEPLOY_TURRETS)
        .assert_none();
    s.events_for(tinker)
        .since(m1)
        .damaged(axe)
        .by_ability(AbilityId::DEPLOY_TURRETS)
        .assert_any();
}

#[test]
fn deploy_turrets_destroys_a_tree_at_the_drop_impact() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [tinker, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    let plant_at = ARENA_WEST + Vec2::from_ints(85, 0);
    s.plant_tree(tinker, plant_at);
    let tree = s.view_of(tinker).planted_trees[0];
    s.hero(tinker).at(tree - Vec2::from_ints(390, 0));
    s.hero(tinker)
        .cast_on(AbilityId::DEPLOY_TURRETS, tree)
        .until_cast_within(secs(1.0));
    s.advance(secs(1.0));
    assert!(!s.view_of(tinker).planted_trees.contains(&tree));
}

#[test]
fn tinker_level_one_deploy_turrets_awards_five_gold_and_five_xp_bounty() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [tinker, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .learn(AbilityId::DEPLOY_TURRETS, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[tinker, axe], secs(15.0));
    s.hero(tinker).refresh();

    s.hero(tinker)
        .cast_on(
            AbilityId::DEPLOY_TURRETS,
            ARENA_WEST + Vec2::from_ints(80, 0),
        )
        .until_cast();
    s.advance(secs(1.0));
    let turret = s.unit_handle(
        axe,
        s.view_of(axe)
            .units()
            .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .expect("Tinker Turret spawned")
            .id,
    );
    let turret_def = &bota_core::heroes::tinker::TURRET_UNITS[0];
    assert_eq!((turret_def.day_vision, turret_def.night_vision), (700, 700));

    let gold_before = s.player(axe).gold();
    let xp_before = s.player(axe).xp;
    s.hero(axe).destroy(turret);
    s.advance(ms(50));
    let gold_gained = s.player(axe).gold() - gold_before;
    let xp_gained = s.player(axe).xp - xp_before;
    assert!((5..=6).contains(&gold_gained) && xp_gained == 5);
}

#[test]
fn tinker_deploy_turrets_target_range_is_not_widened_by_aoe_bonuses() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let run_with_shiva = |give_shiva: bool| -> (i32, i32) {
        let open_mid = Vec2::from_ints(8400, 8400);
        let mut tinker_spec = SeatSpec::radiant(HeroId::TINKER)
            .at(open_mid)
            .level(18)
            .max_abilities();
        if give_shiva {
            tinker_spec = tinker_spec.item("item_shivas_guard");
        }
        let (mut s, [tinker, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                tinker_spec,
                SeatSpec::dire(HeroId::AXE)
                    .at(open_mid + Vec2::from_ints(2000, 0))
                    .level(18),
            ])
            .build();
        s.hold_and_disarm_all(&[tinker, axe], secs(15.0));
        s.hero(tinker).refresh();

        s.hero(tinker)
            .cast_on(
                AbilityId::DEPLOY_TURRETS,
                open_mid + Vec2::from_ints(100, 0),
            )
            .until_cast();
        s.advance(ms(740));

        let east_turret_pos = s
            .view_of(tinker)
            .units()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .max_by_key(|u| u.pos.x.raw)
            .expect("deployed turrets spawned")
            .pos;
        s.hero(axe)
            .at(east_turret_pos + Vec2::from_ints(845, 0))
            .hold();
        s.hero(tinker).control(axe, ControlKind::Stun, secs(5.0));
        let actual_dx = (s.view(axe).pos.x.raw - east_turret_pos.x.raw) / Fixed::ONE.raw;
        assert!((840..=850).contains(&actual_dx));

        let hp_before = s.view(axe).hp;
        s.advance(secs(3.7));
        (hp_before, s.view(axe).hp)
    };

    let (b0, b1) = run_with_shiva(false);
    assert_eq!(b1, b0);
    let (s0, s1) = run_with_shiva(true);
    assert_eq!(s1, s0);
}
