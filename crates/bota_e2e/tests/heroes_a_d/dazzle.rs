//! Black-box causal E2E tests for Dazzle (7.42a).

use bota_core::hero_def;
use bota_core::heroes::dazzle::data::DAZZLE_NOTHL_PROJECTION_V;
use bota_proto::{
    AbilityId as Ab, ControlKind, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor,
    ItemId, ModifierSpec, TalentSlot, Team, UnitKind,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, east, ms, offset, secs};

#[track_caller]
fn assert_fixed(actual: Fixed, expected: Fixed, what: &str) {
    assert!(
        (actual - expected).abs() <= Fixed::from_ratio(1, 1000),
        "{what}: {actual:?} != {expected:?}"
    );
}

#[test]
fn dazzle_l1_stats_and_innate_weave_match_742a_vpk_and_replay() {
    let (mut s, [dazzle, foe]) = TestServer::arena_duel_at(HeroId::DAZZLE, HeroId::PUDGE, 500);
    let st = s.view(dazzle);
    let def = hero_def(HeroId::DAZZLE).expect("dazzle def");

    assert_eq!(st.primary, None);
    assert_eq!(st.attributes.strength, Fixed::from_int(19));
    assert_eq!(st.attributes.agility, Fixed::from_int(20));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(st.max_hp, 580);
    assert_eq!(st.max_mana, 351);
    assert_eq!(st.attack_damage_min, 46);
    assert_eq!(st.attack_damage_max - st.attack_damage_min, 6);
    assert_eq!(st.move_speed, Fixed::from_int(305));
    assert_eq!(st.attack_range, Fixed::from_int(575));
    assert_eq!(def.unit.projectile_speed, Some(1200));
    assert_eq!(def.unit.attack_time, 1700);
    assert_eq!(st.attack_time, 1416);
    assert!(bota_core::is_hero_innate(Ab::INNATE_WEAVE));

    // At L1, Innate Weave changes enemy armor by -1.1 and survives a basic dispel (Lotus Orb).
    let foe_armor_before = s.view(foe).armor;
    s.hero(dazzle).learn(Ab::POISON_TOUCH, 1);
    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe);
    s.wait_for_effect(foe, Ef::INNATE_WEAVE_ARMOR, secs(2.0));
    assert_eq!(
        s.view(foe).armor,
        foe_armor_before - Fixed::from_ratio(11, 10),
        "L1 Innate Weave must reduce enemy armor by 1.1"
    );
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.advance(ms(150));
    assert!(
        s.view(foe).has_effect(Ef::INNATE_WEAVE_ARMOR),
        "Enemy Innate Weave debuff must survive a basic dispel"
    );
}

#[test]
fn poison_touch_hits_cone_refreshes_and_increases_slow_on_attack_and_respects_l25_undispellable() {
    let base = bota_proto::Vec2::from_ints(7000, 7000);
    let (mut s, [dazzle, foe]) = TestServer::arena_duel_at(HeroId::DAZZLE, HeroId::PUDGE, 400);
    s.hero(dazzle)
        .at(base)
        .level(7)
        .learn(Ab::POISON_TOUCH, 3)
        .learn(Ab::SHALLOW_GRAVE, 1)
        .learn(Ab::SHADOW_WAVE, 1)
        .control(dazzle, ControlKind::Disarm, secs(2.6))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.hero(foe).at(east(base, 400)).stop();

    let extra_creep = s.spawn_demo_lane_creep(
        dazzle,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        offset(base, 500, 80),
    );
    let foe_armor_before = s.view(foe).armor;

    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe);
    s.wait_for_effect(foe, Ef::POISON_TOUCH, secs(2.0));
    s.wait_until(secs(1.0), "Poison Touch cone hits secondary creep", |s| {
        s.unit_view(extra_creep).has_effect(Ef::POISON_TOUCH)
    });
    assert_eq!(
        s.view(foe).armor,
        foe_armor_before - Fixed::from_ratio(17, 10),
        "L7 Innate Weave must reduce enemy armor by 1.7 when Poison Touch lands"
    );
    assert_fixed(
        s.view(foe).move_speed,
        Fixed::from_ratio(280 * 81, 100),
        "L3 Poison Touch base slow (-19%)",
    );

    // Wait 2.0s for 2 periodic ticks: 40 Physical/s through 13/6 - 1.7 armor -> [39, 39].
    let mark = s.checkpoint();
    s.advance(secs(2.05));
    let ticks: Vec<i32> = s
        .events_for(dazzle)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::POISON_TOUCH))
        .amounts();
    assert_eq!(ticks, [39, 39]);

    let left_before_attack = s
        .view(foe)
        .effect(Ef::POISON_TOUCH)
        .expect("poison touch")
        .ticks_left;

    // Wait for short Disarm to expire and land exactly 2 attacks: -3.5% each -> exact -7% (-19% -> -26%) + refresh!
    s.wait_for_status_end(dazzle, bota_proto::StatusFlags::DISARMED, secs(2.5));
    s.hero(dazzle).apply_modifier(
        dazzle,
        ModifierSpec {
            attack_speed: 400,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    for hit_num in 1..=2 {
        let hit_mark = s.checkpoint();
        s.hero(dazzle).attack(foe);
        s.wait_until(secs(2.0), &format!("Dazzle attack #{hit_num} lands"), |s| {
            s.events_for(dazzle)
                .since(hit_mark)
                .damaged(foe)
                .by_attack()
                .count()
                >= 1
        });
        s.hero(dazzle).stop();
    }
    let pt = s
        .view(foe)
        .effect(Ef::POISON_TOUCH)
        .expect("refreshed poison touch");
    let left_after = pt.ticks_left.expect("ticks_left");
    let total_after = pt.ticks_total.expect("ticks_total");
    let left_before = left_before_attack.expect("left_before");
    assert!(
        left_after > left_before && left_after + 3 >= total_after,
        "Dazzle's attack must refresh Poison Touch to full duration (left={left_after}, total={total_after}, before={left_before})",
    );
    assert_fixed(
        s.view(foe).move_speed,
        Fixed::from_ratio(280 * 74, 100),
        "two attacks deepen the slow to -26%",
    );

    // Basic dispel removes Poison Touch before L25, NOT after L25 undispellable talent.
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe);
    s.wait_for_effect_end(foe, Ef::POISON_TOUCH, secs(1.0));

    s.hero(dazzle)
        .level(25)
        .learn(Ab::POISON_TOUCH, 1)
        .talent(TalentSlot(7))
        .refresh_hero(true, true)
        .control(dazzle, ControlKind::Disarm, secs(10.0));
    s.hero(foe).refresh_hero(true, true);
    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe);
    s.wait_for_effect(foe, Ef::POISON_TOUCH, secs(2.0));
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe);
    s.advance(ms(150));
    assert!(
        s.view(foe).has_effect(Ef::POISON_TOUCH),
        "L25 undispellable Poison Touch must survive a basic dispel"
    );
}

#[test]
fn shallow_grave_rejects_enemies_prevents_death_at_1hp_amplifies_healing_and_dies_to_culling_blade()
{
    let (mut s, [dazzle, foe, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 500)),
            SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, -100)),
        ])
        .build();
    s.hero(dazzle)
        .level(7)
        .learn(Ab::POISON_TOUCH, 1)
        .learn(Ab::SHALLOW_GRAVE, 4)
        .learn(Ab::SHADOW_WAVE, 1);
    s.hero(axe).level(6).learn(Ab::CULLING_BLADE, 1).stop();
    s.hero(foe).stop();

    // Friendly-only check: casting Shallow Grave on an enemy hero must be refused.
    s.hero(dazzle)
        .try_cast_on(Ab::SHALLOW_GRAVE, foe)
        .expect_any_rejected();

    let base_armor = s.view(dazzle).armor;
    s.hero(dazzle).cast_on(Ab::SHALLOW_GRAVE, dazzle);
    s.wait_for_effect(dazzle, Ef::SHALLOW_GRAVE, secs(1.0));
    assert_eq!(
        s.view(dazzle).armor,
        base_armor + Fixed::from_ratio(17, 10),
        "Innate Weave must raise allied armor by 1.7 on Shallow Grave cast"
    );

    // 5000 Pure damage spares Dazzle at 1 HP with amplified healing (+81% at 99% missing HP).
    s.deal_damage(foe, dazzle, 5000, DamageKind::Pure);
    s.advance(ms(60));
    assert!(
        s.view(dazzle).hp > 0,
        "Shallow Grave must prevent lethal damage"
    );
    assert!(s.view(dazzle).hp <= 5, "Dazzle survives near 1 HP");

    // Verify +81% heal amplification via Shadow Wave L1 (base heal 85 -> ~154 HP + amplified regen!).
    let hp_before_wave = s.view(dazzle).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    let healed = s.view(dazzle).hp - hp_before_wave;
    assert!(
        (152..=158).contains(&healed),
        "L4 Shallow Grave at 1 HP must amplify 85 heal by +81% (~154 + regen): got {healed}"
    );

    // Bring back to 1 HP under Shallow Grave and verify Axe Culling Blade executes through it!
    s.deal_damage(foe, dazzle, 5000, DamageKind::Pure);
    s.advance(ms(50));
    assert!(s.view(dazzle).has_effect(Ef::SHALLOW_GRAVE));
    s.hero(axe).cast_on(Ab::CULLING_BLADE, dazzle);
    s.wait_until(
        secs(1.5),
        "Culling Blade executes through Shallow Grave",
        |s| s.try_view(dazzle).is_none_or(|u| u.hp == 0),
    );
}

#[test]
fn shadow_wave_heals_allies_deals_overlapping_physical_damage_and_scepter_bounces_with_cd_increase()
{
    let (mut s, [dazzle, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 150)),
            SeatSpec::radiant(HeroId::SVEN).at(offset(ARENA_WEST, 0, 50)),
        ])
        .build();
    s.hero(dazzle)
        .level(7)
        .learn(Ab::POISON_TOUCH, 1)
        .learn(Ab::SHALLOW_GRAVE, 1)
        .learn(Ab::SHADOW_WAVE, 4)
        .control(dazzle, ControlKind::Disarm, secs(1.0))
        .control(ally, ControlKind::Disarm, secs(20.0))
        .control(foe, ControlKind::Disarm, secs(20.0));
    s.set_hp(dazzle, 200);
    s.set_hp(ally, 200);
    s.hero(foe).spell_immune(secs(15.0));

    // Without Scepter, casting Shadow Wave directly on an enemy is refused.
    s.hero(dazzle)
        .try_cast_on(Ab::SHADOW_WAVE, foe)
        .expect_any_rejected();

    let daz_hp0 = s.view(dazzle).hp;
    let ally_hp0 = s.view(ally).hp;
    let mark = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, ally).until_cast();
    let cd_no_scepter = s.view(dazzle).ability(Ab::SHADOW_WAVE).cooldown_left;
    let daz_heal = s.view(dazzle).hp - daz_hp0;
    let ally_heal = s.view(ally).hp - ally_hp0;
    assert!(
        (daz_heal - 145).abs() <= 3,
        "Dazzle healed ~145, got {daz_heal}"
    );
    assert!(
        (ally_heal - 145).abs() <= 3,
        "Ally healed ~145, got {ally_heal}"
    );
    let hits = s
        .events_for(dazzle)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SHADOW_WAVE))
        .amounts();
    assert_eq!(hits, [129, 129]);

    // 7.42a Scepter: CD unchanged (7s), targets enemies directly, single heal on Dazzle, 3 bounces + instant attack.
    s.wait_for_status_end(dazzle, bota_proto::StatusFlags::DISARMED, secs(2.0));
    s.hero(foe).set_pools(100, 100);
    s.hero(dazzle)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true)
        .hold();
    s.set_hp(dazzle, 100);
    let daz_hp1 = s.view(dazzle).hp;
    let foe_hp_before = s.view(foe).hp;
    let scepter_mark = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    let cd_scepter = s.view(dazzle).ability(Ab::SHADOW_WAVE).cooldown_left;
    s.hero(dazzle).hold();
    assert_eq!(
        cd_scepter, cd_no_scepter,
        "7.42a: Scepter must NOT increase Shadow Wave cooldown"
    );
    let scepter_daz_heal = s.view(dazzle).hp - daz_hp1;
    assert!(
        (scepter_daz_heal - 145).abs() <= 3,
        "Scepter Shadow Wave must not double-heal Dazzle: got {scepter_daz_heal}"
    );
    s.wait_until(secs(1.0), "Scepter Shadow Wave instant attack lands", |s| {
        s.events_for(dazzle)
            .since(scepter_mark)
            .damaged(foe)
            .by_attack()
            .count()
            >= 1
    });
    let scepter_hits = s
        .events_for(dazzle)
        .since(scepter_mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SHADOW_WAVE))
        .amounts();
    assert_eq!(scepter_hits, [129, 129, 129]);
    assert!(
        s.view(foe).hp < foe_hp_before - 129 * 3,
        "Scepter Shadow Wave also performs an instant attack"
    );
}

#[test]
fn nothl_projection_spawns_attackable_physical_body_with_shared_hp_and_supports_end_and_through_the_realm()
 {
    let (mut s, [dazzle, foe]) = TestServer::arena_duel_at(HeroId::DAZZLE, HeroId::PUDGE, 600);
    s.hero(dazzle)
        .level(18)
        .learn(Ab::POISON_TOUCH, 4)
        .learn(Ab::SHALLOW_GRAVE, 4)
        .learn(Ab::SHADOW_WAVE, 4)
        .learn(Ab::NOTHL_PROJECTION, 3)
        .shard()
        .control(dazzle, ControlKind::Disarm, secs(30.0))
        .control(foe, ControlKind::Disarm, secs(30.0))
        .stop();
    s.hero(foe).item(ItemId::HEART).stop();

    let start_pos = s.view(dazzle).pos;
    let soul_id = s.view(dazzle).id;
    let proj_target = east(start_pos, 200);
    s.hero(dazzle).cast_on(Ab::NOTHL_PROJECTION, proj_target);
    s.wait_until(secs(1.5), "soul reaches projected target", |s| {
        let u = s.view(dazzle);
        u.is_invulnerable() && u.is_phased() && u.pos == proj_target
    });
    assert_eq!(
        s.view(dazzle).ability_level(Ab::NOTHL_PROJECTION_END),
        Some(3)
    );
    assert_eq!(s.view(dazzle).ability_level(Ab::THROUGH_THE_REALM), Some(3));

    // Find physical body at start_pos via wire view.
    let body_id = s
        .view_of(dazzle)
        .units()
        .find(|u| u.hero == Some(HeroId::DAZZLE) && u.id != soul_id)
        .expect("physical body visible at start_pos")
        .id;
    let body = s.unit_handle(dazzle, body_id);
    assert_eq!(s.unit_view(body).pos, start_pos);

    // Damaging the physical body damages Dazzle via shared HP link.
    let hp_before = s.view(dazzle).hp;
    s.hero(foe).damage_on(body, 200, DamageKind::Pure);
    s.advance(ms(50));
    assert!(
        (hp_before - s.view(dazzle).hp - 200).abs() <= 2,
        "Damage to physical body must damage Dazzle (before={hp_before}, after={})",
        s.view(dazzle).hp
    );

    // End Projection refused during first 1.0s min_duration (execution-time refusal leaves projection active).
    s.hero(dazzle).cast(Ab::NOTHL_PROJECTION_END);
    s.advance(ms(150));
    assert!(
        s.view(dazzle).is_invulnerable(),
        "End Projection must not terminate projection during first 1.0s min_duration"
    );

    // 1. Poison Touch during Nothl Projection hexes the target.
    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe);
    s.wait_for_effect(foe, Ef::POISON_TOUCH_HEX, secs(2.0));
    assert!(s.view(foe).is_hexed());

    // 2. Shadow Wave during Nothl Projection has 50% CD (L3 Nothl Projection -> 3.5s vs 7.0s).
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    let sw_cd = s.ticks_to_dur(s.view(dazzle).ability(Ab::SHADOW_WAVE).cooldown_left);
    assert!(
        sw_cd >= secs(3.3) && sw_cd <= secs(3.6),
        "Nothl Projection L3 must cut Shadow Wave 7s CD in half (~3.5s): got {sw_cd:?}"
    );

    // 3. Shallow Grave cast during Nothl Projection heals 375 on expiry.
    s.hero(dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, dazzle)
        .until_cast();

    // 4. End Projection after 1.0s min_duration glides soul back to start_pos and despawns body.
    s.advance(secs(0.6));
    s.hero(dazzle).cast(Ab::NOTHL_PROJECTION_END);
    s.wait_until(secs(2.0), "soul returns to start_pos", |s| {
        let u = s.view(dazzle);
        !u.is_invulnerable() && u.pos == start_pos
    });
    assert!(
        s.try_unit_view(body).is_none(),
        "physical body despawns when projection ends"
    );

    s.hero(dazzle).set_pools(10, 100);
    let hp_before_grave_end = s.view(dazzle).hp;
    s.wait_for_effect_end(dazzle, Ef::SHALLOW_GRAVE, secs(7.0));
    assert!(
        s.view(dazzle).hp >= hp_before_grave_end + 375,
        "Shallow Grave cast during Nothl Projection must heal 375 on expiration"
    );

    // 5. Through the Realm (Shard) is castable while stunned and pulls body to spirit position.
    s.hero(dazzle).refresh_hero(true, true);
    s.hero(dazzle).cast_on(Ab::NOTHL_PROJECTION, proj_target);
    s.wait_until(secs(1.5), "soul reaches proj_target", |s| {
        s.view(dazzle).is_invulnerable() && s.view(dazzle).pos == proj_target
    });
    let spirit_pos = s.view(dazzle).pos;
    s.hero(foe).stun(dazzle, secs(2.0));
    s.hero(dazzle).cast(Ab::THROUGH_THE_REALM);
    s.wait_until(
        secs(2.0),
        "Through the Realm ends projection at spirit_pos",
        |s| !s.view(dazzle).is_invulnerable(),
    );
    assert_eq!(
        s.view(dazzle).pos,
        spirit_pos,
        "Through the Realm must pull Dazzle's body to his spirit position"
    );

    // 6. Killing the physical body kills Dazzle!
    s.wait_for_status_end(dazzle, bota_proto::StatusFlags::STUNNED, secs(2.5));
    s.hero(dazzle).refresh_hero(true, true);
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, east(spirit_pos, 300));
    s.wait_until(secs(1.0), "second projection active", |s| {
        s.view(dazzle).is_invulnerable()
    });
    let body2_id = s
        .view_of(dazzle)
        .units()
        .find(|u| u.hero == Some(HeroId::DAZZLE) && u.id != soul_id)
        .expect("second physical body visible")
        .id;
    let body2 = s.unit_handle(dazzle, body2_id);
    while s.try_view(dazzle).is_some_and(|u| u.hp > 0) && s.try_unit_view(body2).is_some() {
        let hp = s.unit_view(body2).hp;
        let chunk = hp.clamp(1, 1000) as u16;
        s.hero(foe).damage_on(body2, chunk, DamageKind::Pure);
    }
    s.wait_until(secs(1.0), "killing physical body kills Dazzle", |s| {
        s.try_view(dazzle).is_none_or(|u| u.hp == 0)
    });
}

#[test]
fn patch_742a_shadow_wave_talent_and_projection_shard_ranges() {
    let (mut s, [dazzle, foe]) = TestServer::arena_duel_at(HeroId::DAZZLE, HeroId::PUDGE, 850);
    s.hero(dazzle)
        .level(10)
        .learn(Ab::SHADOW_WAVE, 1)
        .learn(Ab::NOTHL_PROJECTION, 1)
        .item("item_ultimate_scepter")
        .hold();
    s.hero(foe).hold();
    // L10L Shadow Wave +100 cast range (800 -> 900) verified causally from 850u.
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    assert!(
        s.view(dazzle).pos.x > ARENA_WEST.x,
        "without L10L talent, Dazzle walks closer from 850u"
    );
    s.hero(dazzle).stop();
    s.advance(ms(50));
    s.hero(dazzle)
        .at(ARENA_WEST)
        .talent(TalentSlot(0))
        .refresh_hero(true, true)
        .hold();
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    assert!(
        bota_testkit::dist_units(s.view(dazzle).pos, ARENA_WEST) <= 5,
        "with L10L +100 range (900u), Dazzle casts Shadow Wave from 850u without moving: {:?}",
        s.view(dazzle).pos
    );

    // Shard grants +200 Nothl Projection cast range (450 -> 650), verified causally from 600u!
    let base = bota_proto::Vec2::from_ints(7000, 7000);
    s.hero(dazzle).stop().refresh_hero(true, true);
    s.advance(ms(50));
    s.hero(dazzle).at(base).hold();
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, east(base, 600))
        .until_cast();
    let body_no_shard = s
        .view_of(dazzle)
        .units()
        .find(|u| u.hero == Some(HeroId::DAZZLE) && u.id != s.view(dazzle).id)
        .expect("physical body spawned");
    assert!(
        body_no_shard.pos.x > base.x + Fixed::from_int(50),
        "without Shard (450u range), Dazzle walks closer before projecting to 600u"
    );
    s.hero(dazzle).reset_hero();
    s.hero(dazzle)
        .level(10)
        .learn(Ab::NOTHL_PROJECTION, 1)
        .shard()
        .at(base)
        .hold();
    s.hero(dazzle)
        .cast_on(Ab::NOTHL_PROJECTION, east(base, 600))
        .until_cast();
    let body_with_shard = s
        .view_of(dazzle)
        .units()
        .find(|u| u.hero == Some(HeroId::DAZZLE) && u.id != s.view(dazzle).id)
        .expect("physical body spawned with Shard");
    assert!(
        bota_testkit::dist_units(body_with_shard.pos, base) <= 5,
        "with Shard (+200 -> 650u range), Dazzle casts Nothl Projection to 600u without moving: {:?}",
        body_with_shard.pos
    );
    let base_leash = DAZZLE_NOTHL_PROJECTION_V.leash_start.value.at(1);
    let shard_bonus = match DAZZLE_NOTHL_PROJECTION_V.leash_start.value.bonuses[0].1 {
        bota_core::Bonus::Add(vals) => vals[0],
        other => panic!("unexpected leash_start bonus: {other:?}"),
    };
    assert_eq!(base_leash.0 + shard_bonus.0, 2_050_000);
}

#[test]
fn poison_touch_impact_deals_no_instant_damage() {
    let (mut s, [dazzle, foe]) = TestServer::arena_duel_at(HeroId::DAZZLE, HeroId::PUDGE, 400);
    s.hero(dazzle)
        .level(7)
        .learn(Ab::POISON_TOUCH, 4)
        .control(dazzle, ControlKind::Disarm, secs(2.6))
        .control(foe, ControlKind::Disarm, secs(20.0));

    let hp_before = s.view(foe).hp;
    let mark = s.checkpoint();
    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe);
    s.wait_for_effect(foe, Ef::POISON_TOUCH, secs(2.0));
    s.advance(ms(70));
    assert_eq!(
        s.view(foe).hp,
        hp_before,
        "no damage on Poison Touch impact"
    );
    assert!(
        s.events_for(dazzle)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::POISON_TOUCH))
            .amounts()
            .is_empty()
    );

    let tick_mark = s.checkpoint();
    s.advance(secs(1.05));
    let first_tick = s
        .events_for(dazzle)
        .since(tick_mark)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::POISON_TOUCH))
        .amounts();
    assert_eq!(first_tick, [51]);
}

#[test]
fn disarmed_dazzle_deals_spell_damage_without_a_scepter_shadow_wave_attack() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dazzle, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(dazzle)
        .control(dazzle, ControlKind::Disarm, secs(4.0));
    let mark = s.checkpoint();
    s.hero(dazzle)
        .cast_on(AbilityId::SHADOW_WAVE, dazzle)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    assert!(s.view(dazzle).has_status(StatusFlags::DISARMED));
    s.events_for(dazzle)
        .since(mark)
        .damaged(axe)
        .by_ability(AbilityId::SHADOW_WAVE)
        .assert_any();
    let auto_hits = s
        .events_for(dazzle)
        .since(mark)
        .all()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), target, inflictor: None, .. }
                    if src == s.view(dazzle).id && target == s.entity_of(dazzle, axe).unwrap()
            )
        })
        .count();
    assert_eq!(auto_hits, 0);
}

#[test]
fn scepter_shadow_wave_accepts_an_enemy_hero_as_its_primary_target() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dazzle, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hero(dazzle)
        .cast_on(AbilityId::SHADOW_WAVE, axe)
        .until_cast_within(secs(1.0));
}

#[test]
fn through_the_realm_cannot_pull_dazzles_rooted_body() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dazzle, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .shard()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9000, 5000)),
        ])
        .build();
    s.hero(dazzle)
        .cast_on(AbilityId::NOTHL_PROJECTION, Vec2::from_ints(8400, 5000))
        .until_cast_within(secs(1.0));
    s.wait_until(secs(1.0), "Nothl body exists", |srv| {
        srv.find_unit(dazzle, |u| {
            u.effects
                .iter()
                .any(|e| e.id == EffectId::NOTHL_PROJECTION_BODY)
        })
        .is_some()
    });
    let body = s.require_unit(dazzle, |u| {
        u.effects
            .iter()
            .any(|e| e.id == EffectId::NOTHL_PROJECTION_BODY)
    });
    let start = s.unit_view(body).pos;
    s.wait_until(secs(2.0), "Nothl spirit separates from body", |srv| {
        !srv.view(dazzle).pos.within(start, Fixed::from_int(200))
    });
    s.hero(dazzle).control(body, ControlKind::Root, secs(4.0));
    assert!(s.unit_view(body).has_status(StatusFlags::ROOTED));
    assert!(!s.view(dazzle).pos.within(start, Fixed::from_int(200)));

    let _ = s.hero(dazzle).try_cast(AbilityId::THROUGH_THE_REALM);
    s.advance(secs(0.4));
    assert!(
        s.unit_view(body)
            .pos
            .within(start, Fixed::from_ratio(1, 100))
    );
}

/// S09-01: Dazzle Nothl Projection preserves active physical-body stuns when projection ends.
#[test]
fn dazzle_nothl_projection_end_preserves_body_stun() {
    use bota_proto::AbilityId;
    use bota_proto::ControlKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dazzle, lion]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::NOTHL_PROJECTION, 1),
            SeatSpec::dire(HeroId::LION).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[dazzle, lion], secs(15.0));

    s.hero(dazzle)
        .cast_on(
            AbilityId::NOTHL_PROJECTION,
            ARENA_WEST + Vec2::from_ints(-450, 0),
        )
        .until_cast();
    s.wait_for_effect(dazzle, EffectId::NOTHL_PROJECTION_SOUL, secs(1.0));

    // Past the 1.0s minimum projection duration, stun the physical body for 6.0s.
    s.advance(secs(1.1));
    let body_id = s
        .view_of(lion)
        .units()
        .find(|u| u.team == Team::Radiant && u.has_effect(EffectId::NOTHL_PROJECTION_BODY))
        .expect("Dazzle physical body visible to Dire")
        .id;
    let body = s.unit_handle(lion, body_id);
    s.hero(lion).control(body, ControlKind::Stun, secs(6.0));
    assert!(s.unit_view(body).is_stunned());

    s.hero(dazzle)
        .cast(AbilityId::NOTHL_PROJECTION_END)
        .until_cast();
    s.wait_for_effect_end(dazzle, EffectId::NOTHL_PROJECTION_SOUL, secs(2.0));
    assert!(
        s.view(dazzle).is_stunned(),
        "Dazzle must inherit the physical body's remaining stun when Nothl Projection ends"
    );
}

/// S09-02: Non-Dazzle ally heals on Dazzle's Nothl Projection physical body persist on shared HP.
#[test]
fn dazzle_nothl_projection_body_preserves_ally_heal() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [dazzle, omni, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::NOTHL_PROJECTION, 1),
            SeatSpec::radiant(HeroId::OMNIKNIGHT)
                .at(ARENA_WEST + Vec2::from_ints(120, 0))
                .level(7)
                .learn(AbilityId::PURIFICATION, 4),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(2250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[dazzle, omni, axe], secs(15.0));

    s.hero(dazzle).set_pools(40, 100);
    let hp_before = s.view(dazzle).hp;

    s.hero(dazzle)
        .cast_on(
            AbilityId::NOTHL_PROJECTION,
            ARENA_WEST + Vec2::from_ints(-450, 0),
        )
        .until_cast();
    s.wait_for_effect(dazzle, EffectId::NOTHL_PROJECTION_SOUL, secs(1.0));

    let body_id = s
        .view_of(omni)
        .units()
        .find(|u| u.team == Team::Radiant && u.has_effect(EffectId::NOTHL_PROJECTION_BODY))
        .expect("physical body visible to ally Omniknight")
        .id;
    let body = s.unit_handle(omni, body_id);
    s.hero(omni)
        .cast_on(AbilityId::PURIFICATION, body)
        .until_cast();
    s.advance(secs(1.0));

    let expected_hp = (hp_before + 270).min(s.view(dazzle).max_hp);
    assert!(
        s.view(dazzle).hp >= expected_hp,
        "ally L4 Purification on physical body must persist onto Dazzle's shared HP: before={hp_before}, after={}, expected>={expected_hp}",
        s.view(dazzle).hp
    );
}

/// S09-03: Nothl Projection travels at 1700 u/s rather than instant-blinking 450u.
#[test]
fn dazzle_nothl_projection_travels_at_1700_speed_not_instant_blink() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const FAR_FOG: Vec2 = Vec2::from_ints(2000, 14000);
    fn fixed_dist(a: Vec2, b: Vec2) -> Fixed {
        Fixed {
            raw: bota_core::isqrt64(a.distance_squared(b)) as i32,
        }
    }

    let (mut s, [dazzle, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DAZZLE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::NOTHL_PROJECTION, 1),
            SeatSpec::dire(HeroId::AXE).at(FAR_FOG),
        ])
        .build();
    s.hold_and_disarm_all(&[dazzle, axe], secs(15.0));

    let start_pos = s.view(dazzle).pos;
    let dest = ARENA_WEST + Vec2::from_ints(450, 0);
    s.hero(dazzle)
        .cast_on(AbilityId::NOTHL_PROJECTION, dest)
        .until_cast();
    s.wait_for_effect(dazzle, EffectId::NOTHL_PROJECTION_SOUL, secs(1.0));

    let dist = fixed_dist(s.view(dazzle).pos, start_pos);
    assert!(
        dist > Fixed::ZERO && dist < Fixed::from_int(120),
        "Nothl Projection must travel at 1700 u/s (~57 u/tick), not instant-blink 450u; got dist={dist:?}"
    );
    s.advance(secs(0.35));
    assert_eq!(s.view(dazzle).pos, dest);
}
