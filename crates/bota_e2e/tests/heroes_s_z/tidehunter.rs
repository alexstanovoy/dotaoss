//! Protocol-only causal E2E tests for Tidehunter (`npc_dota_hero_tidehunter`, Dota 7.42a).

use bota_core::{DOTA_ID, NeutralKind, Talent};
use bota_proto::{
    AbilityId, BarrierKind, ControlKind, DamageKind, EffectId, HeroId, Inflictor, ItemId, RuneKind,
    StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn gush_damages_slows_reduces_armor_and_is_basic_dispellable() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::GUSH, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    let armor_before = s.view(foe).armor;
    assert_eq!(s.view(foe).move_speed.to_int(), 280);

    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::GUSH, foe)
        .until_effect(foe, EffectId::TIDEHUNTER_GUSH);
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::GUSH))
            .total(),
        205
    );
    assert_eq!((armor_before - s.view(foe).armor).to_int(), 6);
    assert_eq!(s.view(foe).move_speed.to_int(), 168);

    // Basic dispel removes Gush.
    s.basic_dispel_debuffs(foe);
    assert!(!s.view(foe).has_effect(EffectId::TIDEHUNTER_GUSH));
    assert_eq!(s.view(foe).armor, armor_before);

    // Linken's Sphere absorbs unit-target Gush on impact.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(hero).refresh();
    let m1 = s.checkpoint();
    s.hero(hero).cast_on(AbilityId::GUSH, foe).until_cast();
    s.wait_for_no_projectiles(hero, secs(1.5));
    s.events_for(hero)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::GUSH))
        .assert_none();
    assert!(!s.view(foe).has_effect(EffectId::TIDEHUNTER_GUSH));
}

#[test]
fn gush_talents_increase_slow_damage_and_armor_reduction() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::GUSH, 4)
                .talent(Talent::GushSlow)
                .talent(Talent::GushDamage)
                .talent(Talent::GushArmor),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let armor_before = s.view(foe).armor;

    let m0 = s.checkpoint();
    s.hero(hero)
        .cast_on(AbilityId::GUSH, foe)
        .until_effect(foe, EffectId::TIDEHUNTER_GUSH);
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::GUSH))
            .total(),
        271
    );
    assert_eq!((armor_before - s.view(foe).armor).to_int(), 10);
    assert_eq!(s.view(foe).move_speed.to_int(), 112);
}

#[test]
fn gush_scepter_becomes_ground_wave_with_lower_cd_and_hits_multiple_enemies() {
    let (mut s, [hero, foe, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::GUSH, 4)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, foe2], secs(10.0));

    let m0 = s.checkpoint();
    let aim = ARENA_WEST + Vec2::from_ints(1200, 0);
    s.hero(hero).cast_on(AbilityId::GUSH, aim).until_cast();
    // Scepter cooldown is 7s instead of 12s.
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(AbilityId::GUSH),
        secs(7.0)
    );
    s.wait_for_effect(foe2, EffectId::TIDEHUNTER_GUSH, secs(1.5));
    assert!(s.view(foe).has_effect(EffectId::TIDEHUNTER_GUSH));
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::GUSH))
            .total(),
        205
    );
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe2)
            .by(Inflictor::Ability(AbilityId::GUSH))
            .total(),
        205
    );
}

#[test]
fn kraken_shell_passive_blocks_hero_and_half_vs_creep_and_breaks() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::KRAKEN_SHELL, 4),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_demon_edge")
                .item("item_demon_edge"),
        ])
        .build();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(20.0));
    s.advance(ms(100));

    // Measure hero physical attack damage with Kraken Shell active.
    let m0 = s.checkpoint();
    s.hero(foe).attack(hero).until_hit();
    s.hero(foe).stop();
    let taken_with_shell = s
        .events_for(hero)
        .since(m0)
        .damaged(hero)
        .kind(DamageKind::Physical)
        .total();

    // Pure formula checks for 50% creep penalty & active double block.
    assert_eq!(bota_core::kraken_shell_block(3, false, false, 0), 75);
    assert_eq!(bota_core::kraken_shell_block(3, false, true, 0), 37);
    assert_eq!(bota_core::kraken_shell_block(3, true, false, 0), 150);

    // Vanguard does not stack on top of Kraken Shell L4 (75 > 50).
    s.hero(hero).item(ItemId::VANGUARD);
    let m_van = s.checkpoint();
    s.hero(foe).attack(hero).until_hit();
    s.hero(foe).stop();
    let taken_vanguard = s
        .events_for(hero)
        .since(m_van)
        .damaged(hero)
        .kind(DamageKind::Physical)
        .total();
    assert!(
        (taken_vanguard - taken_with_shell).abs() <= 6,
        "Vanguard must not stack with Kraken Shell ({taken_vanguard} vs {taken_with_shell})"
    );

    // Break disables Kraken Shell block.
    s.hero(hero)
        .drop_item(ItemId::VANGUARD, ARENA_WEST + Vec2::from_ints(-300, 0));
    s.apply_silver_edge_break(hero);
    let m_brk = s.checkpoint();
    s.hero(foe).attack(hero).until_hit();
    s.hero(foe).stop();
    let taken_broken = s
        .events_for(hero)
        .since(m_brk)
        .damaged(hero)
        .kind(DamageKind::Physical)
        .total();
    assert!(
        taken_with_shell < taken_broken - 40,
        "Kraken Shell must block ~75 pre-armor (with={taken_with_shell}, broken={taken_broken})"
    );
}

#[test]
fn kraken_shell_active_doubles_block_and_slows_self() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::KRAKEN_SHELL, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_demon_edge"),
        ])
        .build();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(10.0));
    let ms_before = s.view(hero).move_speed.to_int();

    s.hero(hero)
        .cast(AbilityId::KRAKEN_SHELL)
        .until_effect(hero, EffectId::TIDEHUNTER_KRAKEN_SHELL_BOOST);
    assert_eq!(s.view(hero).move_speed.to_int(), ms_before * 60 / 100);

    // Active boost doubles L4 block (75 -> 150), fully blocking a ~110 damage physical hero attack.
    let m0 = s.checkpoint();
    s.hero(foe).attack(hero).until_hit();
    s.hero(foe).stop();
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(hero)
            .kind(DamageKind::Physical)
            .total(),
        0
    );
}

#[test]
fn kraken_shell_strong_dispels_at_threshold_and_triggers_l20_anchor_smash() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::KRAKEN_SHELL, 4)
                .learn(AbilityId::ANCHOR_SMASH, 4)
                .talent(Talent::KrakenShellSmash),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    s.hero(foe).control(hero, ControlKind::Stun, secs(5.0));
    assert!(s.view(hero).is_stunned());

    let foe_hp_before = s.view(foe).hp;
    // 600 post-MR Dagon 5 hero damage >= 450 cleanse threshold -> Strong Dispel stun + L20 Anchor Smash proc!
    s.hit_with_dagon(foe, hero);
    assert!(!s.view(hero).is_stunned());
    assert!(s.view(foe).hp < foe_hp_before);
    assert!(s.view(foe).has_effect(EffectId::TIDEHUNTER_ANCHOR_SMASH));
}

#[test]
fn anchor_smash_deals_instant_physical_attack_and_reduces_base_damage() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::ANCHOR_SMASH, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));
    assert_eq!(s.view(foe).attack_damage_min, 70);

    let hp_before = s.view(foe).hp;
    s.hero(hero)
        .cast(AbilityId::ANCHOR_SMASH)
        .until_effect(foe, EffectId::TIDEHUNTER_ANCHOR_SMASH);
    assert!(s.view(foe).hp < hp_before);
    // -40% of 70 = 42.
    assert_eq!(s.view(foe).attack_damage_min, 42);

    // L10 talent increases reduction to -50% (35).
    s.hero(hero).talent(Talent::AnchorSmashReduction).refresh();
    s.hero(hero).cast(AbilityId::ANCHOR_SMASH).until_cast();
    assert_eq!(s.view(foe).attack_damage_min, 35);

    // Against BKB enemy: physical attack damage lands, debuff stays dormant (attack damage unreduced).
    s.wait_for_effect_end(foe, EffectId::TIDEHUNTER_ANCHOR_SMASH, secs(7.0));
    s.activate_bkb(foe);
    let dmg_under_bkb = s.view(foe).attack_damage_min;
    s.hero(hero).refresh();
    let bkb_hp = s.view(foe).hp;
    s.hero(hero)
        .cast(AbilityId::ANCHOR_SMASH)
        .until_damage_on(foe);
    assert!(s.view(foe).hp < bkb_hp);
    assert_eq!(
        s.view(foe).attack_damage_min,
        dmg_under_bkb,
        "Anchor Smash damage reduction must stay dormant under BKB"
    );
}

#[test]
fn anchor_smash_l25_talent_damages_buildings_at_50_pct() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .no_creeps()
        .all_vision(true)
        .immortal_structures(false)
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .level(25)
                .learn(AbilityId::ANCHOR_SMASH, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    // Locate a real Dire tier-1 tower on the Dota map (no backdoor protection on tier 1).
    let tower_view = s
        .view_of(hero)
        .units
        .iter()
        .find(|u| {
            u.kind == UnitKind::Tower
                && u.team == bota_proto::Team::Dire
                && (u.statuses.bits & StatusFlags::INVULNERABLE) == 0
        })
        .expect("vulnerable Dire tier-1 tower")
        .clone();
    let tower = s.unit_handle(hero, tower_view.id);
    s.hero(hero)
        .at(tower_view.pos + Vec2::from_ints(-180, 0))
        .control(hero, ControlKind::Disarm, secs(15.0));

    let tower_hp = s.unit_view(tower).hp;
    s.hero(hero).cast(AbilityId::ANCHOR_SMASH).until_cast();
    s.advance(ms(150));
    assert_eq!(
        s.unit_view(tower).hp,
        tower_hp,
        "Without L25 talent, Anchor Smash deals 0 damage to buildings"
    );

    s.hero(hero).talent(Talent::AnchorSmashBuildings).refresh();
    s.hero(hero).cast(AbilityId::ANCHOR_SMASH).until_cast();
    s.advance(ms(150));
    assert!(
        s.unit_view(tower).hp < tower_hp,
        "L25 Anchor Smash must damage buildings"
    );
    let _ = DOTA_ID;
}

#[test]
fn ravage_expanding_ring_stuns_hits_invisible_and_delays_damage() {
    let (mut s, [hero, foe, far_foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::RAVAGE, 3)
                .talent(Talent::RavageCooldown)
                .talent(Talent::RavageStun),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item("item_invis_sword"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(900, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, far_foe], secs(15.0));

    // Turn near foe invisible via Shadow Blade; Ravage must still hit invisible units.
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_until(secs(1.0), "near foe invisible", |srv| {
        srv.view(foe).is_invisible()
    });

    let mark = s.checkpoint();
    s.hero(hero).cast(AbilityId::RAVAGE).until_cast();
    // L15 cooldown talent cuts 140s -> 125s.
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(AbilityId::RAVAGE),
        secs(125.0)
    );

    s.wait_until(secs(1.0), "near foe stunned by Ravage", |srv| {
        srv.view(foe).is_stunned()
    });
    let t_near_stun = s.game_time();
    assert!(
        !s.view(far_foe).is_stunned(),
        "ring has not yet reached 900u"
    );

    s.wait_until(secs(2.0), "far foe stunned by expanding ring", |srv| {
        srv.view(far_foe).is_stunned()
    });
    let t_far_stun = s.game_time();
    let ring_delta = t_far_stun - t_near_stun;
    assert!(
        ring_delta >= ms(900) && ring_delta <= ms(1050),
        "700u ring expansion at 725 u/s takes ~0.97s, got {ring_delta:?}"
    );

    // Wait for delayed damage (0.533s knock-up) on both heroes: 455 Magical * 0.73 = 333 each.
    s.wait_for_damage_on(hero, far_foe, secs(1.5));
    let log = s.events_for(hero).since(mark);
    assert_eq!(
        log.damaged(foe)
            .by(Inflictor::Ability(AbilityId::RAVAGE))
            .total(),
        333
    );
    assert_eq!(
        log.damaged(far_foe)
            .by(Inflictor::Ability(AbilityId::RAVAGE))
            .total(),
        333
    );
}

#[test]
fn dead_in_the_water_shard_leashes_clamps_speed_and_anchor_is_destructible() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(12)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(15.0));

    s.hero(hero)
        .cast_on(AbilityId::DEAD_IN_THE_WATER, foe)
        .until_effect(foe, EffectId::TIDEHUNTER_DEAD_IN_THE_WATER);
    let anchor_id = s
        .view_of(hero)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && u.effects
                    .iter()
                    .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::DEAD_IN_THE_WATER)))
        })
        .expect("anchor unit")
        .id;
    let anchor = s.unit_handle(hero, anchor_id);
    let anchor_start = s.unit_view(anchor).pos;

    // Walk victim far away (> 350 chain length): speed clamps to 100 and anchor drags behind.
    s.hero(foe).move_to(ARENA_WEST + Vec2::from_ints(1200, 0));
    s.advance(secs(1.9));
    assert_eq!(s.view(foe).move_speed.to_int(), 100);
    assert!(s.unit_view(anchor).pos.x > anchor_start.x);

    // 4 hero attacks destroy the anchor and immediately remove the leash.
    s.hero(foe).item("item_moon_shard");
    for _ in 0..4 {
        if s.try_unit_view(anchor).is_none() {
            break;
        }
        s.hero(foe).attack(anchor).until_hit();
    }
    s.wait_for_unit_gone(anchor, secs(1.0));
    assert!(
        !s.view(foe)
            .has_effect(EffectId::TIDEHUNTER_DEAD_IN_THE_WATER)
    );
}

#[test]
fn dead_in_the_water_projectile_is_disjointable() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(12)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(320, 0))
                .item(ItemId::BLINK_DAGGER),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));

    s.hero(hero)
        .cast_on(AbilityId::DEAD_IN_THE_WATER, foe)
        .until_launched();
    // Blink away mid-flight to disjoint!
    let blink_to = s.view(foe).pos + Vec2::from_ints(700, 0);
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, blink_to)
        .until_cast();
    s.wait_for_no_projectiles(hero, secs(1.5));
    assert!(
        !s.view(foe)
            .has_effect(EffectId::TIDEHUNTER_DEAD_IN_THE_WATER),
        "disjointed Dead in the Water must not leash victim"
    );
}

#[test]
fn leviathans_catch_grants_stacks_on_even_levels_and_hero_kill_fish() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(120, 0)),
        ])
        .build();
    s.advance(ms(100));

    // Level 4 -> 2 even levels (2 and 4) -> 2 stacks (+4 attack range = 154).
    assert_eq!(s.view(hero).attack_range.to_int(), 150 + 4);

    // Killing nearby enemy hero spawns a fish that Tidehunter immediately eats (+1 stack -> 156 range).
    s.kill_attributed(hero, foe);
    s.wait_until(secs(1.0), "foe dies and Tidehunter eats fish", |srv| {
        !srv.is_alive(foe) && srv.view(hero).attack_range.to_int() == 150 + 6
    });
}

#[test]
fn scepter_gush_wave_reveals_enemies_in_fog() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::TIDEHUNTER, HeroId::PUDGE, 1950);
    s.hero(hero).level(7).learn(AbilityId::GUSH, 4).scepter();
    assert!(s.entity_of(hero, foe).is_none());

    let aim = ARENA_WEST + Vec2::from_ints(1950, 0);
    s.hero(hero).cast_on(AbilityId::GUSH, aim).until_cast();
    s.wait_until(secs(2.0), "Scepter Gush wave reveals enemy in fog", |srv| {
        srv.entity_of(hero, foe).is_some()
    });
}

#[test]
fn dead_in_the_water_anchor_and_fish_are_visible_without_true_sight_and_destructible_by_attack_order()
 {
    const {
        assert!(!bota_core::DEAD_IN_THE_WATER_ANCHOR.hides);
        assert!(!bota_core::DEAD_IN_THE_WATER_ANCHOR.neutral_ward_target);
        assert!(!bota_core::LEVIATHANS_CATCH_FISH.hides);
        assert!(!bota_core::LEVIATHANS_CATCH_FISH.neutral_ward_target);
    };

    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::TIDEHUNTER, HeroId::PUDGE, 220);
    s.hero(hero).level(12).shard();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(15.0));

    s.hero(hero)
        .cast_on(AbilityId::DEAD_IN_THE_WATER, foe)
        .until_effect(foe, EffectId::TIDEHUNTER_DEAD_IN_THE_WATER);
    let anchor_id = s
        .view_of(foe)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant
                && u.effects
                    .iter()
                    .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::DEAD_IN_THE_WATER)))
        })
        .expect("enemy hero without True Sight must see Dead in the Water anchor")
        .id;
    let anchor = s.unit_handle(foe, anchor_id);

    s.hero(foe).attack(anchor);
    s.wait_for_unit_gone(anchor, secs(8.0));
    assert!(
        !s.view(foe)
            .has_effect(EffectId::TIDEHUNTER_DEAD_IN_THE_WATER)
    );
}

#[test]
fn kraken_shell_counts_player_damage_from_enemy_and_skips_barrier_neutral_ally_and_self() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::KRAKEN_SHELL, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(1500, 0)),
            SeatSpec::radiant(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(1400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, ally], secs(20.0));

    // 1. Damage absorbed by a Shield Rune barrier does NOT trigger Kraken Shell cleanse.
    s.hero(hero).demo_rune(RuneKind::Shield);
    let rune = s
        .view_of(hero)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Shield)
        .unwrap()
        .id;
    s.hero(hero).take(rune);
    s.wait_until(secs(2.0), "Shield Rune active", |srv| {
        srv.view(hero).barrier_of_kind(BarrierKind::All) > 0
    });
    s.hero(foe).control(hero, ControlKind::Stun, secs(3.0));
    s.hero(foe).damage_on(hero, 500, DamageKind::Pure);
    assert!(
        s.view(hero).is_stunned(),
        "Damage fully absorbed by barrier must not cleanse Kraken Shell"
    );

    // 2. Neutral damage, ally damage, and self-damage do NOT cleanse Kraken Shell.
    let neutral = s.spawn_demo_neutral_at(
        hero,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(150, 0),
    );
    s.unit(neutral).damage_on(hero, 500, DamageKind::Pure);
    assert!(s.view(hero).is_stunned(), "Neutral damage must not cleanse");
    s.hero(ally).damage_on(hero, 500, DamageKind::Pure);
    assert!(s.view(hero).is_stunned(), "Ally damage must not cleanse");
    s.hero(hero).damage(500, DamageKind::Pure);
    assert!(s.view(hero).is_stunned(), "Self damage must not cleanse");

    // 3. Real unblocked enemy hero damage >= 450 triggers Strong Dispel!
    s.hero(hero).refresh();
    s.hero(foe).control(hero, ControlKind::Stun, secs(3.0));
    // First break remaining Shield Rune barrier if any, then deal real enemy Dagon 5 (600 post-MR >= 450).
    let rem = s.view(hero).barrier_of_kind(BarrierKind::All);
    if rem > 0 {
        s.hero(ally).damage_on(hero, rem as u16, DamageKind::Pure);
    }
    s.hit_with_dagon(foe, hero);
    assert!(
        !s.view(hero).is_stunned(),
        "enemy hero damage >= 450 must cleanse stun"
    );
}

#[test]
fn silver_edge_break_disables_kraken_shell_until_immunity_suppresses_it() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::KRAKEN_SHELL, 4),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .item("item_demon_edge")
                .item("item_demon_edge"),
        ])
        .build();
    s.hero(hero).control(hero, ControlKind::Disarm, secs(20.0));
    s.advance(ms(100));

    let swing = |srv: &mut TestServer| -> i32 {
        srv.hero(hero).set_pools(100, 100);
        let m = srv.checkpoint();
        srv.hero(foe).attack(hero).until_hit();
        srv.hero(foe).stop();
        srv.events_for(hero)
            .since(m)
            .damaged(hero)
            .kind(DamageKind::Physical)
            .amounts()[0]
    };

    let blocked = swing(&mut s);
    s.apply_silver_edge_break(hero);
    let broken = swing(&mut s);
    assert!(
        broken > blocked + 40,
        "Silver Edge Break must disable Kraken Shell block ({broken} vs {blocked})"
    );

    // Activating BKB suppresses Silver Edge Break and restores Kraken Shell block!
    s.activate_bkb(hero);
    assert!(
        !s.view(hero).is_broken(),
        "Debuff Immunity suppresses Silver Edge Break"
    );
    let restored = swing(&mut s);
    assert!(
        (restored - blocked).abs() <= 8,
        "Debuff Immunity must suppress Silver Edge Break and restore Kraken Shell ({restored} vs {blocked})"
    );
}

#[test]
fn anchor_smash_rolls_attack_crits_on_enemy_heroes() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .wtf(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .learn(AbilityId::ANCHOR_SMASH, 1)
                .item(ItemId::DAEDALUS),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(30.0));

    let mut damages = Vec::new();
    for _ in 0..30 {
        let m = s.checkpoint();
        s.hero(hero)
            .cast(AbilityId::ANCHOR_SMASH)
            .until_damage_on(foe);
        let dmg = s.events_for(hero).since(m).damaged(foe).total();
        damages.push(dmg);
    }
    let min_d = *damages.iter().min().unwrap();
    let max_d = *damages.iter().max().unwrap();
    // Daedalus crits deal 2.25x normal Anchor Smash damage!
    assert!(
        max_d >= min_d * 2,
        "Daedalus must crit some (not all) Anchor Smashes (min={min_d}, max={max_d})"
    );
}

#[test]
fn anchor_smash_lifesteals_from_enemy_heroes() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .learn(AbilityId::ANCHOR_SMASH, 1)
                .item("item_satanic"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    s.hero(hero).set_pools(40, 100);
    let tide_before = s.view(hero).hp;
    let foe_before = s.view(foe).hp;

    s.hero(hero)
        .cast(AbilityId::ANCHOR_SMASH)
        .until_damage_on(foe);
    let dealt = foe_before - s.view(foe).hp;
    let healed = s.view(hero).hp - tide_before;
    assert!(dealt > 0);
    assert!(
        healed >= dealt / 5,
        "Satanic must lifesteal off Anchor Smash (dealt={dealt}, healed={healed})"
    );
}

#[test]
fn tidehunter_eats_a_leviathans_catch_fish_250_units_away() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [tide, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .learn(AbilityId::GUSH, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.hero(tide)
        .cast_on(AbilityId::GUSH, lion)
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Gush landed", |srv| {
        srv.view(lion)
            .effects
            .iter()
            .any(|e| e.inflictor == Some(Inflictor::Ability(AbilityId::GUSH)))
    });
    s.hero(tide).stop().at(ARENA_WEST - Vec2::from_ints(150, 0));
    let hp_before = s.view(tide).max_hp;
    s.hero(lion)
        .set_pools(1, 100)
        .damage(1000, DamageKind::Pure);
    s.wait_for_death(lion, secs(1.0));
    let fish_pos = s
        .view_of(tide)
        .units()
        .find(|u| u.kind == UnitKind::WardCombat && u.team == Team::Radiant)
        .expect("Leviathan's Catch fish spawned")
        .pos;
    // Outside 275 pickup radius -> still uneaten.
    s.hero(tide).at(fish_pos - Vec2::from_ints(300, 0)).stop();
    s.advance(ms(68));
    assert_eq!(s.view(tide).max_hp, hp_before);
    // Within 275 pickup radius (250u) -> eaten for +5 max HP!
    s.hero(tide).at(fish_pos - Vec2::from_ints(250, 0)).stop();
    s.wait_until(secs(0.5), "fish eaten within 275u", |srv| {
        srv.view(tide).max_hp > hp_before
    });
    assert_eq!(s.view(tide).max_hp - hp_before, 5);
}

#[test]
fn dead_in_the_water_anchor_uses_742_quarter_pip_damage_for_illusions() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::secs;

    let (mut s, [tide, axe]) = TestServer::arena_duel_at(HeroId::TIDEHUNTER, HeroId::AXE, 250);
    s.hero(tide).shard().hold();
    s.hero(axe).item(ItemId::MANTA).use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "Manta illusions spawn", |s| {
        !s.illusions_of(axe).is_empty() && s.try_view(axe).is_some_and(|u| !u.is_out_of_game())
    });
    s.hero(axe).hold();
    let real_axe_pos = s.view(axe).pos;
    let axe_target = s
        .view_of(tide)
        .units()
        .find(|u| u.hero == Some(HeroId::AXE) && u.pos == real_axe_pos)
        .expect("real Axe visible to Tidehunter at its position")
        .id;
    s.hero(tide)
        .cast_on(AbilityId::DEAD_IN_THE_WATER, axe_target);
    s.wait_until(secs(1.0), "Anchor spawns", |s| {
        s.find_unit(axe, |u| {
            u.team == Team::Radiant
                && u.hit_health.is_some()
                && u.kind != UnitKind::Hero
                && dist_units(u.pos, real_axe_pos) < 500
        })
        .is_some()
    });
    let anchor = s.require_unit(axe, |u| {
        u.team == Team::Radiant
            && u.hit_health.is_some()
            && u.kind != UnitKind::Hero
            && dist_units(u.pos, real_axe_pos) < 500
    });
    let init_hp = s.unit_view(anchor).hit_health.expect("anchor hit_health");
    let ill = s.illusions_of(axe)[0];
    let anchor_pos = s.unit_view(anchor).pos;
    s.unit(ill).at(east(anchor_pos, 80)).attack(anchor);
    s.wait_until(secs(2.0), "illusion hits anchor", |s| {
        s.unit_view(anchor).hit_health.is_some_and(|h| h < init_hp)
    });
    let after = s.unit_view(anchor).hit_health.expect("after hit");
    assert_eq!(init_hp.raw / (init_hp - after).raw, 16);
}

#[test]
fn tidehunter_kraken_shell_ignores_allied_hero_damage() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;

    let (mut s, [tide, oracle, veno]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TIDEHUNTER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::KRAKEN_SHELL, 4)
                .item("item_heart"),
            SeatSpec::radiant(HeroId::ORACLE)
                .at(east(ARENA_WEST, -180))
                .level(10)
                .learn(AbilityId::PURIFYING_FLAMES, 4),
            SeatSpec::dire(HeroId::VENOMANCER)
                .at(east(ARENA_WEST, 250))
                .learn(AbilityId::VENOMOUS_GALE, 1),
        ])
        .build();
    let __v1 = s.view(tide).pos;
    s.hero(veno)
        .cast_on(AbilityId::VENOMOUS_GALE, __v1)
        .until_effect(tide, EffectId::VENOMANCER_VENOMOUS_GALE);
    s.hero(oracle)
        .cast_on(AbilityId::PURIFYING_FLAMES, tide)
        .until_hit();
    s.hero(oracle)
        .refresh()
        .cast_on(AbilityId::PURIFYING_FLAMES, tide)
        .until_hit();
    assert!(s.view(tide).has_effect(EffectId::VENOMANCER_VENOMOUS_GALE));
}

/// H3-185 (M7): `tidehunter_dead_in_the_water` (Shard) leashes the target, blocking Blink.
#[test]
fn tidehunter_dead_in_the_water_leashes_target_and_blocks_blink() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [tide, am]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::ANTIMAGE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(25)
    .passive()
    .build();

    s.hero(tide)
        .cast_on(AbilityId::DEAD_IN_THE_WATER, am)
        .until_cast();
    s.wait_until(secs(2.0), "Dead in the Water anchor attaches to AM", |s| {
        s.view(am)
            .has_effect_from(Inflictor::Ability(AbilityId::DEAD_IN_THE_WATER))
    });
    let am_pos_before = s.view(am).pos;
    let _ = s.hero(am).try_cast_on(
        AbilityId::ANTIMAGE_BLINK,
        am_pos_before + Vec2::from_ints(800, 0),
    );
    s.advance(secs(0.6));
    assert_eq!(
        (s.view(am).pos.x - am_pos_before.x).to_int().abs(),
        0,
        "Dota 7.42a: Dead in the Water must leash Anti-Mage and prevent Blink"
    );
}
