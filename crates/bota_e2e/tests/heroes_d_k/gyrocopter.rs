//! Behavioral protocol tests for Gyrocopter (`npc_dota_hero_gyrocopter`, Dota 7.42a).

use bota_core::Talent;
use bota_proto::{
    AbilityId, DraftedKit, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, SlotId,
    StatusFlags, Target, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

#[test]
fn gyrocopter_stats_hp_talent_and_afterburner_stacking_break_expiry_and_l25_talent() {
    // ARENA_WEST (8000, 5000) is flat, dry, tower-free ground.
    let (mut s, [gyro, sd]) =
        TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::SHADOW_DEMON, 300);
    s.hero(sd)
        .level(6)
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .scepter()
        .root_self(secs(40.0))
        .disarm_self(secs(40.0))
        .at(arena_east(300));
    s.hero(gyro).root_self(secs(40.0)).at(ARENA_WEST);

    // L10L +175 HP talent (`Talent::Hp175`): level to 10 first, then measure pure talent delta.
    assert_eq!(s.view(gyro).move_speed, Fixed::from_int(315));
    s.hero(gyro).level(10);
    let hp0 = s.view(gyro).max_hp;
    s.hero(gyro).talent(Talent::Hp175);
    assert_eq!(s.view(gyro).max_hp, hp0 + 175);

    // Afterburner: hero hit grants +1 MS (316), creep hit grants +0.5 MS (316.5).
    s.hero(gyro).attack(sd).until_hit();
    s.hero(gyro).stop();
    s.advance(ms(50));
    assert_eq!(
        s.view(gyro).move_speed,
        Fixed::from_int(316),
        "hero hit must grant +1 MS"
    );
    let creep = s.spawn_demo_melee_creep(gyro, Team::Dire, arena_east(200));
    s.unit(creep).root_self(secs(40.0)).disarm_self(secs(40.0));
    s.hero(gyro).attack(creep).until_hit();
    s.hero(gyro).stop();
    s.advance(ms(50));
    assert_eq!(
        s.view(gyro).move_speed,
        Fixed::from_ratio(633, 2),
        "creep hit must grant +0.5 MS (316.5 total)"
    );

    // Break prevents new stacks while preserving existing stacks.
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, gyro)
        .until_cast();
    s.wait_for_status(gyro, StatusFlags::BROKEN, secs(2.0));
    // Wait out Demonic Purge slow? Actually check Afterburner didn't add +1: compare MS before vs after attack while broken!
    let ms_broken_before = s.view(gyro).move_speed;
    s.hero(gyro).attack(sd).until_hit();
    s.hero(gyro).stop();
    s.advance(ms(50));
    assert!(
        s.view(gyro).move_speed <= ms_broken_before,
        "Break must prevent new Afterburner stacks"
    );

    // Let Break and existing stacks expire (L1 duration = 5.0s).
    s.advance(secs(6.0));
    assert_eq!(
        s.view(gyro).move_speed,
        Fixed::from_int(315),
        "Afterburner stacks must expire back to 315 MS"
    );

    // L25L 2x Afterburner Move Speed talent: +2 MS hero hit + +1 MS creep hit = +3 MS (318).
    s.hero(gyro).level(25).talent(Talent::AfterburnerSpeed);
    s.hero(gyro).attack(sd).until_hit();
    s.hero(gyro).stop();
    s.hero(gyro).attack(creep).until_hit();
    s.hero(gyro).stop();
    s.advance(ms(50));
    assert_eq!(
        s.view(gyro).move_speed,
        Fixed::from_int(318),
        "2x Afterburner talent must grant +2 hero + +1 creep = +3 MS"
    );
}

#[test]
fn rocket_barrage_cadence_talent_dispel_invis_flight_disjoint_and_aoe_bonus() {
    // 1. Exact 30 rockets at 3-tick (100ms) cadence, non-zero flight time, exact 19 dmg on L15 Pudge,
    // and L20L +14 talent deals 28 dmg per rocket.
    let run_barrage = |with_talent: bool| {
        let (mut s, [gyro, foe]) =
            TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::PUDGE, 250);
        s.hero(gyro)
            .level(20)
            .skills(&[(AbilityId::ROCKET_BARRAGE, 4)])
            .root_self(secs(20.0))
            .disarm_self(secs(20.0))
            .at(ARENA_WEST);
        if with_talent {
            s.hero(gyro).talent(Talent::RocketBarrageDamage);
        }
        s.hero(foe)
            .level(15)
            .root_self(secs(20.0))
            .disarm_self(secs(20.0))
            .at(arena_east(250));
        let mark = s.checkpoint();
        let cast_t = s.game_time();
        s.hero(gyro).cast(AbilityId::ROCKET_BARRAGE).until_cast();
        // Zero rockets on cast tick (non-zero flight time).
        assert_eq!(
            s.events_for(gyro)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(AbilityId::ROCKET_BARRAGE))
                .count(),
            0
        );
        s.advance(secs(3.8));
        let hits: Vec<(std::time::Duration, i32)> = s
            .events_for(gyro)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::ROCKET_BARRAGE)),
                    ..
                } if Some(target) == s.entity_of(gyro, foe) => {
                    Some((e.time.saturating_sub(cast_t), amount))
                }
                _ => None,
            })
            .collect();
        hits
    };

    let base_hits = run_barrage(false);
    assert_eq!(
        base_hits.len(),
        30,
        "Rocket Barrage must land strictly 30 rockets"
    );
    assert!(
        base_hits[0].0 > ms(100),
        "rockets must have non-zero projectile flight time"
    );
    for w in base_hits.windows(2) {
        let dt = w[1].0.saturating_sub(w[0].0);
        assert!(
            (ms(95)..=ms(105)).contains(&dt),
            "stationary Rocket Barrage impacts must keep exact 3-tick (100ms) cadence (got {dt:?})"
        );
    }
    assert!(base_hits.iter().all(|&(_, a)| a == 19));

    let talent_hits = run_barrage(true);
    assert_eq!(talent_hits.len(), 30);
    assert!(talent_hits.iter().all(|&(_, a)| a == 28));

    // 2. Basic dispel (Nullifier / Eul's) removes Rocket Barrage; invisible enemies are not targeted.
    let (mut s2, [gyro2, nyx]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ROCKET_BARRAGE, 4),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(arena_east(250))
                .level(6)
                .learn(AbilityId::VENDETTA, 1),
        ])
        .build();
    s2.hero(gyro2).disarm_self(secs(20.0));
    s2.hero(nyx)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .item(ItemId::CYCLONE)
        .at(arena_east(250))
        .cast(AbilityId::VENDETTA)
        .until_cast();
    let nyx_hp0 = s2.view(nyx).hp;
    s2.hero(gyro2).cast(AbilityId::ROCKET_BARRAGE).until_cast();
    assert!(s2.view(gyro2).has_effect(EffectId::ROCKET_BARRAGE));
    s2.advance(secs(1.0));
    assert_eq!(
        s2.view(nyx).hp,
        nyx_hp0,
        "Rocket Barrage must not hit invisible enemies"
    );
    // Enemy Eul's Cyclone basic-dispels Rocket Barrage buff immediately.
    s2.hero(nyx)
        .use_item_on(ItemId::CYCLONE, gyro2)
        .until_cast();
    s2.advance(ms(50));
    assert!(!s2.view(gyro2).has_effect(EffectId::ROCKET_BARRAGE));

    // 3. In-flight rocket still lands when target moves beyond 400u; Blink Dagger disjoints in-flight rocket;
    // Chasm Stone (+40 aoe_bonus -> 440u) widens Rocket Barrage acquisition to hit enemy at 430u.
    let (mut s3, [gyro3, foe3]) = TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::PUDGE, 380);
    s3.hero(gyro3)
        .level(7)
        .skills(&[(AbilityId::ROCKET_BARRAGE, 4)])
        .root_self(secs(30.0))
        .disarm_self(secs(30.0))
        .at(ARENA_WEST);
    s3.hero(foe3)
        .item(ItemId::CYCLONE)
        .item("item_blink")
        .disarm_self(secs(30.0))
        .at(arena_east(380));
    let hp3_0 = s3.view(foe3).hp;
    s3.hero(gyro3).cast(AbilityId::ROCKET_BARRAGE).until_cast();
    s3.advance(ms(120)); // 1st rocket launched, still in flight
    assert_eq!(s3.view(foe3).hp, hp3_0);
    // Dispel buff via Cyclone, then teleport foe3 to 500u (>400u radius) -> in-flight rocket still lands.
    s3.hero(foe3)
        .use_item_on(ItemId::CYCLONE, gyro3)
        .until_cast();
    s3.hero(foe3).at(arena_east(500));
    s3.advance(secs(0.8));
    assert!(
        s3.view(foe3).hp < hp3_0,
        "in-flight Rocket Barrage projectile must still land beyond 400u"
    );

    // Disjoint with Blink Dagger (fresh duel so prior rocket damage cannot put Blink on damage CD).
    let (mut s3b, [gyro3b, foe3b]) =
        TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::PUDGE, 380);
    s3b.hero(gyro3b)
        .level(7)
        .skills(&[(AbilityId::ROCKET_BARRAGE, 4)])
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(ARENA_WEST);
    s3b.hero(foe3b)
        .item(ItemId::CYCLONE)
        .item("item_blink")
        .disarm_self(secs(20.0))
        .at(arena_east(380));
    let hp_disj = s3b.view(foe3b).hp;
    s3b.hero(gyro3b)
        .cast(AbilityId::ROCKET_BARRAGE)
        .until_cast();
    s3b.advance(ms(120));
    s3b.hero(foe3b)
        .use_item_on(ItemId::CYCLONE, gyro3b)
        .until_cast();
    s3b.hero(foe3b)
        .use_item_on("item_blink", arena_east(900))
        .until_cast();
    s3b.advance(secs(0.8));
    assert_eq!(
        s3b.view(foe3b).hp,
        hp_disj,
        "Blink disjoint must negate in-flight Rocket Barrage projectile"
    );

    // Chasm Stone widens Rocket Barrage acquisition radius from 400u to 440u.
    s3.wait_for_effect_end(gyro3, EffectId::CYCLONE, secs(3.0));
    s3.hero(foe3).root_self(secs(20.0)).at(arena_east(430));
    let hp_aoe = s3.view(foe3).hp;
    s3.hero(gyro3)
        .refresh()
        .cast(AbilityId::ROCKET_BARRAGE)
        .until_cast();
    s3.advance(secs(0.7));
    assert!(
        s3.view(foe3).hp >= hp_aoe,
        "base Rocket Barrage (400u) must not acquire enemy at 430u"
    );
    s3.hero(gyro3).item(ItemId::CHASM_STONE);
    s3.advance(secs(1.0));
    assert!(
        s3.view(foe3).hp < hp_aoe,
        "Chasm Stone (+40 aoe_bonus -> 440u) must widen Rocket Barrage to hit enemy at 430u"
    );
}

#[test]
fn homing_missile_arming_invis_tracking_talents_destructible_linkens_and_shard() {
    // 1. Arming (2.5s), tracks invisible enemy, impact damage (315 with L10R +25% on L15 Pudge),
    // stuns, and leaves 4s lingering vision in fog.
    let (mut s, [gyro, nyx, bystander]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::HOMING_MISSILE, 4)
                .talent(Talent::HomingMissileDamage)
                .talent(Talent::HomingMissileStun),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(600)).level(15),
            SeatSpec::dire(HeroId::LION).at(arena_east(800)),
        ])
        .build();
    for u in [gyro, nyx, bystander] {
        s.hero(u).root_self(secs(25.0)).disarm_self(secs(25.0));
    }
    s.hero(nyx).item(ItemId::SHADOW_BLADE);
    let mark = s.checkpoint();
    s.hero(gyro)
        .cast_on(AbilityId::HOMING_MISSILE, nyx)
        .until_cast();
    // EffectId::HOMING_MISSILE has CasterSide audience (visible to Radiant, hidden from Dire).
    let nyx_in_rad = s.entity_of(gyro, nyx).expect("Radiant sees nyx");
    assert!(
        s.view_of(gyro)
            .unit(nyx_in_rad)
            .unwrap()
            .has_effect(EffectId::HOMING_MISSILE)
    );
    // Turn target invisible mid-arming -> missile still tracks and hits!
    s.hero(nyx).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(secs(2.0));
    // Query Dire's own view since nyx is invisible to Radiant in fog.
    assert_eq!(
        s.ability_damage_since(nyx, mark, AbilityId::HOMING_MISSILE, nyx),
        0,
        "missile still arming at 2.0s"
    );
    s.wait_until(secs(3.0), "Homing Missile impacts", |s| {
        s.ability_damage_since(nyx, mark, AbilityId::HOMING_MISSILE, nyx) > 0
    });
    assert_eq!(
        s.ability_damage_since(nyx, mark, AbilityId::HOMING_MISSILE, nyx),
        315
    );
    assert!(s.view(nyx).has_status(StatusFlags::STUNNED));
    // Move Gyro far away -> 4s lingering 400u impact vision still reveals bystander 200u from impact.
    s.hero(gyro).at(arena_offset(-2200, 0));
    s.advance(ms(150));
    assert!(
        s.entity_of(gyro, bystander).is_some(),
        "Homing Missile impact must grant lingering vision"
    );

    // 2. Destructible: 3 hero attacks kill the Homing Missile ward before impact.
    let (mut s2, [gyro2, foe2]) = TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::PUDGE, 250);
    s2.hero(gyro2)
        .level(7)
        .skills(&[(AbilityId::HOMING_MISSILE, 4)])
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    s2.hero(foe2)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone");
    s2.hero(gyro2)
        .cast_on(AbilityId::HOMING_MISSILE, foe2)
        .until_cast();
    s2.wait_until(secs(1.0), "Dire sees Homing Missile ward", |s| {
        s.view_of(foe2)
            .units
            .iter()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
    });
    let missile_id = s2
        .view_of(foe2)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .expect("Dire sees Homing Missile ward")
        .id;
    let mut hits = 0;
    let mark2 = s2.checkpoint();
    s2.hero(foe2).order(bota_proto::Order::Attack {
        target: Target::Unit(missile_id),
    });
    s2.wait_until(secs(2.5), "missile destroyed by hero attacks", |s| {
        !s.view_of(foe2).units.iter().any(|u| u.id == missile_id)
    });
    hits += s2
        .events_for(foe2)
        .since(mark2)
        .damaged_unit(missile_id)
        .by_attack()
        .count();
    assert_eq!(hits, 3, "3 hero attacks must destroy Homing Missile");
    assert!(!s2.view(foe2).has_status(StatusFlags::STUNNED));

    // 3. Linken's Sphere blocks Homing Missile on impact.
    let (mut s3, [gyro3, foe3]) = TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::PUDGE, 700);
    s3.hero(gyro3)
        .level(7)
        .skills(&[(AbilityId::HOMING_MISSILE, 4)])
        .root_self(secs(20.0))
        .disarm_self(secs(20.0));
    s3.hero(foe3)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(700))
        .item(ItemId::LINKENS_SPHERE);
    let hp_linkens = s3.view(foe3).hp;
    s3.hero(gyro3)
        .cast_on(AbilityId::HOMING_MISSILE, foe3)
        .until_cast();
    s3.advance(secs(4.5));
    assert!(!s3.view(foe3).has_status(StatusFlags::STUNNED));
    assert_eq!(s3.view(foe3).hp, hp_linkens);
    assert!(s3.view(foe3).item(ItemId::LINKENS_SPHERE).cooldown_left > 0);

    // 4. Aghanim's Shard: fires Rocket Barrage after 1.0s delay while arming and does NOT trigger Afterburner!
    let (mut s4, [gyro4, foe4]) = TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::PUDGE, 450);
    s4.hero(gyro4)
        .level(7)
        .skills(&[
            (AbilityId::ROCKET_BARRAGE, 4),
            (AbilityId::HOMING_MISSILE, 4),
        ])
        .shard()
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(ARENA_WEST);
    s4.hero(foe4)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .at(arena_east(450));
    let hp_shard0 = s4.view(foe4).hp;
    let ms0 = s4.view(gyro4).move_speed;
    s4.hero(gyro4)
        .cast_on(AbilityId::HOMING_MISSILE, foe4)
        .until_cast();
    s4.advance(secs(2.2));
    assert!(
        s4.view(foe4).hp < hp_shard0 - 100,
        "Shard Homing Missile must fire Rocket Barrage after 1.0s delay"
    );
    assert_eq!(
        s4.view(gyro4).move_speed,
        ms0,
        "Shard Homing Missile Rocket Barrage must NOT trigger Afterburner"
    );
}

#[test]
fn flak_cannon_split_attacks_charges_immunity_undispellable_talents_and_no_secondary_lifesteal() {
    let (mut s, [gyro, foe1, foe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::FLAK_CANNON, 4)
                .talent(Talent::FlakCannonAttacks)
                .talent(Talent::FlakCannonCooldown),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(700)),
        ])
        .build();
    for u in [gyro, foe1, foe2] {
        s.hero(u).root_self(secs(25.0));
    }
    s.hero(foe1)
        .disarm_self(secs(25.0))
        .item(ItemId::CYCLONE)
        .at(arena_east(300));
    s.hero(foe2)
        .disarm_self(secs(25.0))
        .item("item_black_king_bar")
        .at(arena_east(700));
    s.hero(foe2).use_item("item_black_king_bar").until_cast();

    s.hero(gyro).cast(AbilityId::FLAK_CANNON).until_cast();
    // L25R -6s CD (24s -> 18s = 540 ticks).
    let cd = s.view(gyro).ability(AbilityId::FLAK_CANNON).cooldown_left;
    assert!((530..=542).contains(&cd), "expected ~540t CD, got {cd}");
    // Undispellable (survives enemy Cyclone dispel).
    s.hero(foe1).use_item_on(ItemId::CYCLONE, gyro).until_cast();
    s.wait_for_effect_end(gyro, EffectId::CYCLONE, secs(3.0));
    assert!(
        s.view(gyro).has_effect(EffectId::FLAK_CANNON),
        "Flak Cannon must be undispellable"
    );

    // Attacking primary foe1 hits debuff-immune foe2 at 700u, and L4 (7) + L20R (+3) = 10 total Flak attacks!
    s.hero(gyro)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone");
    let hp2_0 = s.view(foe2).hp;
    let mut flak_attacks = 0;
    for _ in 0..10 {
        assert!(s.view(gyro).has_effect(EffectId::FLAK_CANNON));
        s.hero(foe1).set_pools(100, 100);
        s.hero(foe2).set_pools(100, 100);
        s.hero(gyro).attack(foe1).until_hit();
        s.hero(gyro).stop();
        flak_attacks += 1;
    }
    assert_eq!(flak_attacks, 10);
    s.advance(secs(0.8));
    assert!(
        !s.view(gyro).has_effect(EffectId::FLAK_CANNON),
        "Flak Cannon must consume all 10 (7 + 3 talent) charges"
    );
    let _ = hp2_0;
    assert!(
        s.events_for(gyro).damaged(foe2).count() >= 10,
        "Flak Cannon must hit debuff-immune secondary enemy for all 10 charges within 1050 radius"
    );

    // Secondary Flak shots must NOT trigger lifesteal (compare HP healed with vs without Flak).
    let run_lifesteal = |with_flak: bool| {
        let (mut sl, [g, f1, f2]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::GYROCOPTER)
                    .at(ARENA_WEST)
                    .level(12)
                    .learn(AbilityId::FLAK_CANNON, 4),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(700)),
            ])
            .build();
        sl.hero(g).item(ItemId::MORBID_MASK).set_pools(30, 100);
        sl.hero(f1)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(300));
        sl.hero(f2)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(700));
        if with_flak {
            sl.hero(g).cast(AbilityId::FLAK_CANNON).until_cast();
        }
        let f2_hp0 = sl.view(f2).hp;
        sl.hero(g).attack(f1).until_hit();
        sl.hero(g).stop();
        sl.advance(secs(0.8));
        if with_flak {
            assert!(sl.view(f2).hp < f2_hp0);
        }
        sl.view(g).hp
    };
    assert_eq!(
        run_lifesteal(true),
        run_lifesteal(false),
        "Flak Cannon secondary targets must not trigger attack lifesteal"
    );
}

#[test]
fn call_down_cast_range_three_line_strikes_slow_dispel_and_cooldown_talent() {
    // 1. Cast range enforced: casting at 4000u walks toward target (doesn't cast in place) while 300u casts in place.
    let (mut sr, [gyro_r, _foe_r]) =
        TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::PUDGE, 1600);
    sr.hero(gyro_r)
        .level(6)
        .skills(&[(AbilityId::CALL_DOWN, 1)])
        .root_self(secs(10.0))
        .at(ARENA_WEST);
    let mana0 = sr.view(gyro_r).mana;
    sr.hero(gyro_r)
        .cast_on(AbilityId::CALL_DOWN, arena_east(4000));
    sr.advance(secs(0.6));
    assert_eq!(
        sr.view(gyro_r).mana,
        mana0,
        "out-of-range Call Down must not fire while rooted"
    );
    assert!(sr.view(gyro_r).ability_ready(AbilityId::CALL_DOWN));
    sr.hero(gyro_r)
        .cast_on(AbilityId::CALL_DOWN, arena_east(300))
        .until_cast();
    assert!(!sr.view(gyro_r).ability_ready(AbilityId::CALL_DOWN));

    // 2. Three sequential line strikes (+400 at 2.0s, +900 at 3.0s, +1400 at 4.0s), exact 365 dmg each,
    // basic-dispellable slow, and L15L -10s CD (55s -> 45s = 1350 ticks).
    let (mut s, [gyro, foe1, foe2, foe3]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::CALL_DOWN, 3)
                .talent(Talent::CallDownCooldown),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(400)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(900)),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(1400)),
        ])
        .build();
    for u in [gyro, foe1, foe2, foe3] {
        s.hero(u).root_self(secs(20.0)).disarm_self(secs(20.0));
    }
    s.hero(foe1).at(arena_east(400));
    s.hero(foe2).at(arena_east(900));
    s.hero(foe3).at(arena_east(1400));

    let mark = s.checkpoint();
    s.hero(gyro)
        .cast_on(AbilityId::CALL_DOWN, arena_east(400))
        .until_cast();
    let cd = s.view(gyro).ability(AbilityId::CALL_DOWN).cooldown_left;
    assert!(
        (1340..=1352).contains(&cd),
        "L15L -10s Call Down CD at L3 must be 45s (~1350 ticks, got {cd})"
    );

    // Strike 1 at +2.0s hits foe1 (365, pure L1 Pudge 27% MR), foe2 & foe3 untouched.
    s.advance(secs(2.1));
    assert_eq!(
        s.ability_damage_since(gyro, mark, AbilityId::CALL_DOWN, foe1),
        365
    );
    assert!(s.view(foe1).has_effect(EffectId::CALL_DOWN_SLOW));
    assert_eq!(
        s.ability_damage_since(gyro, mark, AbilityId::CALL_DOWN, foe2),
        0
    );

    // Basic dispel (Manta) removes Call Down slow.
    s.hero(foe1)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    assert!(!s.view(foe1).has_effect(EffectId::CALL_DOWN_SLOW));

    // Strike 2 at +3.0s hits foe2 (365), foe3 untouched.
    s.advance(secs(1.0));
    assert_eq!(
        s.ability_damage_since(gyro, mark, AbilityId::CALL_DOWN, foe2),
        365
    );
    assert_eq!(
        s.ability_damage_since(gyro, mark, AbilityId::CALL_DOWN, foe3),
        0
    );

    // Strike 3 at +4.0s hits foe3 (365).
    s.advance(secs(1.0));
    assert_eq!(
        s.ability_damage_since(gyro, mark, AbilityId::CALL_DOWN, foe3),
        365
    );
}

#[test]
fn side_gunner_scepter_targets_furthest_while_stunned_and_is_breakable() {
    let (mut s, [gyro, near_sd, far_foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::ROCKET_BARRAGE, 4)
                .scepter(),
            SeatSpec::dire(HeroId::SHADOW_DEMON)
                .at(arena_east(250))
                .level(6)
                .learn(AbilityId::DEMONIC_PURGE, 1)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(650)),
        ])
        .build();
    s.hero(gyro)
        .root_self(secs(25.0))
        .stun_self(secs(3.0))
        .at(ARENA_WEST);
    s.hero(near_sd)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(250));
    s.hero(far_foe)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(650));

    let near_hp0 = s.view(near_sd).hp;
    let far_hp0 = s.view(far_foe).hp;
    s.advance(secs(1.4));
    assert!(
        s.view(far_foe).hp < far_hp0,
        "Side Gunner must attack furthest enemy within 700 while stunned"
    );
    assert_eq!(
        s.view(near_sd).hp,
        near_hp0,
        "Side Gunner must prioritize furthest enemy over nearer enemy"
    );

    // Break (Scepter Demonic Purge) suspends Side Gunner.
    s.hero(near_sd)
        .cast_on(AbilityId::DEMONIC_PURGE, gyro)
        .until_cast();
    s.wait_for_status(gyro, StatusFlags::BROKEN, secs(2.0));
    s.advance(secs(0.5)); // let any in-flight projectile land
    let far_hp_broken = s.view(far_foe).hp;
    s.advance(secs(2.0));
    assert!(
        s.view(far_foe).hp >= far_hp_broken,
        "Break must suspend Side Gunner"
    );
}

#[test]
fn afterburner_talent_doubles_rocket_barrage_speed_per_hit() {
    for talented in [false, true] {
        let (mut s, [gyro, foe]) =
            TestServer::arena_duel_at(HeroId::GYROCOPTER, HeroId::PUDGE, 250);
        s.hero(gyro)
            .level(25)
            .skills(&[(AbilityId::ROCKET_BARRAGE, 4)])
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(ARENA_WEST);
        if talented {
            s.hero(gyro).talent(Talent::AfterburnerSpeed);
        }
        s.hero(foe)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(250));
        let base = s.view(gyro).move_speed;
        s.hero(gyro).cast(AbilityId::ROCKET_BARRAGE).until_cast();
        s.wait_until(secs(1.0), "first Rocket Barrage hit boosts MS", |s| {
            s.view(gyro).move_speed > base
        });
        let bonus = Fixed::from_int(if talented { 2 } else { 1 });
        assert_eq!(s.view(gyro).move_speed, base + bonus);
    }
}

#[test]
fn melee_hero_with_drafted_flak_cannon_and_split_shot_fires_secondary_targets() {
    for ability in [AbilityId::FLAK_CANNON, AbilityId::SPLIT_SHOT] {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [ability, AbilityId::STORM_BOLT, AbilityId::WARCRY],
                AbilityId::GODS_STRENGTH,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [
                    AbilityId::EARTH_SPIKE,
                    AbilityId::HEX,
                    AbilityId::MANA_DRAIN,
                ],
                AbilityId::FINGER_OF_DEATH,
            ),
            DraftedKit::from_picks(
                SlotId(2),
                [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
                AbilityId::DISMEMBER,
            ),
        ];
        let (mut s, [sven, foe1, extra]) = ScenarioBuilder::new()
            .arena_defaults()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(ability, 4),
                SeatSpec::dire(HeroId::LION).at(arena_east(140)),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)),
            ])
            .build();
        s.hero(foe1)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(140));
        s.hero(extra)
            .root_self(secs(15.0))
            .disarm_self(secs(15.0))
            .at(arena_east(300));
        s.hero(sven).cast(ability).until_cast();
        let extra_hp0 = s.view(extra).hp;
        s.hero(sven).attack(foe1).until_hit();
        s.hero(sven).stop();
        s.advance(secs(0.6));
        assert!(
            s.view(extra).hp < extra_hp0,
            "melee hero carrying drafted {ability:?} must damage secondary enemy"
        );
    }
}
