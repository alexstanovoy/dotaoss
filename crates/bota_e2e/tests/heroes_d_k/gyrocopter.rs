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

#[test]
fn gyrocopter_homing_missile_crosshair_visible_only_to_own_team_live_and_replay() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitView;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 2. Homing Missile crosshair visible only to Gyrocopter's team (live + TeamProjector replay).
    let (mut sg, [gyro, axeg]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA)
                .learn(Ab::HOMING_MISSILE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(350)),
        ])
        .build();
    sg.hero(gyro).cast_on(Ab::HOMING_MISSILE, axeg).until_cast();
    sg.advance(ms(800));
    let crosshairs = |u: &UnitView| {
        u.effects
            .iter()
            .filter(|e| e.id == Ef::HOMING_MISSILE)
            .count()
    };
    assert_eq!(crosshairs(sg.seen_hero(gyro, axeg).as_view()), 1);
    assert_eq!(crosshairs(sg.view(axeg).as_view()), 0);
    let mark = sg.checkpoint();
    let rad_views = sg.project_replay_views(Team::Radiant);
    let dire_views = sg.project_replay_views(Team::Dire);
    for (team, views, expected) in [(Team::Radiant, &rad_views, 1), (Team::Dire, &dire_views, 0)] {
        let view = views
            .get(&mark.time())
            .expect("replay snapshot at crosshair time");
        let axe_u = view
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::AXE))
            .expect("Axe visible on crosshair tick");
        assert_eq!(crosshairs(axe_u), expected, "{team:?} replay crosshair");
    }
}

#[test]
fn rocket_barrage_rng_does_not_perturb_separate_fight_dagon_hit_order() {
    use bota_client_core::IssuedOrder;
    use bota_proto::AbilityId as Ab;
    use bota_proto::ControlKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::Order;
    use bota_proto::Target;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 4. Rocket Barrage RNG draws do not alter simultaneous Dagon hit order in a separate fight.
    let simultaneous_hits = |seed: u8, fire_rockets: bool| -> [usize; 2] {
        let other = arena_east(2300);
        let (mut sb, [gyro, lion, pugna, axe, sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::GYROCOPTER)
                    .at(ARENA)
                    .learn(Ab::ROCKET_BARRAGE, 1),
                SeatSpec::radiant(HeroId::LION).at(other).item("item_dagon"),
                SeatSpec::radiant(HeroId::PUGNA)
                    .at(other + Vec2::from_ints(-100, 0))
                    .item("item_dagon"),
                SeatSpec::dire(HeroId::AXE).at(arena_east(180)),
                SeatSpec::dire(HeroId::SVEN).at(other + Vec2::from_ints(150, 0)),
            ])
            .build();
        for seat in [gyro, lion, pugna, axe, sven] {
            sb.hero(seat).control(seat, ControlKind::Disarm, secs(15.0));
        }
        // Face Lion & Pugna toward Sven via a brief move step so simultaneous Dagons fire on same frame.
        sb.hero(lion).move_to(other + Vec2::from_ints(10, 0));
        sb.hero(pugna).move_to(other + Vec2::from_ints(-90, 0));
        sb.advance(ms(400));
        sb.hero(lion).at(other).stop();
        sb.hero(pugna).at(other + Vec2::from_ints(-100, 0)).stop();
        let m_rb = sb.checkpoint();
        let sync_time = sb.game_time() + secs(4.8);
        if fire_rockets {
            sb.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
        }
        let rem = sync_time.saturating_sub(sb.game_time());
        if !rem.is_zero() {
            sb.advance(rem);
        }
        if fire_rockets {
            assert!(
                sb.events_for(gyro)
                    .since(m_rb)
                    .damaged(axe)
                    .by(Inflictor::Ability(Ab::ROCKET_BARRAGE))
                    .any()
            );
        }
        let dagon = ItemId::DAGON;
        let l_slot = sb.view(lion).item_slot(dagon);
        let p_slot = sb.view(pugna).item_slot(dagon);
        let sven_for_l = sb.seen_hero(lion, sven).id;
        let sven_for_p = sb.seen_hero(pugna, sven).id;
        let left_id = sb.view(lion).id;
        let right_id = sb.seen_hero(lion, pugna).id;
        let m_d = sb.checkpoint();
        sb.step_seat_orders(&[
            (
                lion,
                IssuedOrder::hero(Order::Use {
                    slot: l_slot,
                    target: Target::Unit(sven_for_l),
                }),
            ),
            (
                pugna,
                IssuedOrder::hero(Order::Use {
                    slot: p_slot,
                    target: Target::Unit(sven_for_p),
                }),
            ),
        ]);
        assert!(sb.view(sven).hp > 0);
        let hits: Vec<usize> = sb
            .events_for(lion)
            .since(m_d)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: Some(Inflictor::Item(it)),
                    ..
                } if target == sven_for_l && it == dagon => {
                    [left_id, right_id].iter().position(|id| *id == src)
                }
                _ => None,
            })
            .collect();
        hits.try_into()
            .expect("both Dagon hits landed on same step")
    };
    for seed in 1..=8 {
        assert_eq!(
            simultaneous_hits(seed, false),
            simultaneous_hits(seed, true),
            "seed {seed}: Rocket Barrage RNG must not perturb separate fight hit order"
        );
    }
}

#[test]
fn gyrocopter_flak_cannon_scales_diffusal_mana_burn_on_secondary_attacks() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [gyro, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_diffusal_blade")
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(175, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(250, 100)),
        ])
        .build();
    s.hero(gyro)
        .cast(AbilityId::FLAK_CANNON)
        .until_cast_within(secs(0.5));
    s.hero(axe).refresh();
    s.hero(sven).refresh();
    let before = [s.view(axe).mana, s.view(sven).mana];
    let mark = s.checkpoint();
    s.hero(gyro).attack(axe);
    let (mut hit0, mut hit1) = (false, false);
    let (mut loss0, mut loss1) = (0, 0);
    for _ in 0..35 {
        if !hit0 && s.events_for(gyro).since(mark).damaged(axe).any() {
            hit0 = true;
            loss0 = before[0] - s.view(axe).mana;
        }
        if !hit1 && s.events_for(gyro).since(mark).damaged(sven).any() {
            hit1 = true;
            loss1 = before[1] - s.view(sven).mana;
        }
        if hit0 && hit1 {
            break;
        }
        s.advance(ms(34));
    }
    assert_eq!((hit0, hit1), (true, true));
    assert_eq!(loss0, 40);
    assert_eq!(loss1, 20);
}

#[test]
fn gyrocopter_flak_cannon_secondary_attacks_cannot_crit_with_daedalus() {
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ModifierSpec;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [gyro, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_greater_crit")
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(175, 0))
                .level(18),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(250, 100))
                .level(18),
        ])
        .build();
    for foe in [axe, sven] {
        s.hero(foe)
            .level(30)
            .item("item_heart")
            .item("item_heart")
            .item("item_heart")
            .apply_modifier(
                foe,
                ModifierSpec {
                    max_hp: 40_000,
                    ..ModifierSpec::NOMINAL
                },
                secs(20.0),
            )
            .refresh();
    }
    let mark = s.checkpoint();
    for _ in 0..3 {
        s.hero(axe).set_pools(100, 100);
        s.hero(sven).set_pools(100, 100);
        s.hero(gyro).cast(AbilityId::FLAK_CANNON);
        s.hero(gyro).attack(axe);
        s.advance(secs(4.0));
    }
    let gyro_id = s.view(gyro).id;
    let axe_id = s.entity_of(gyro, axe).unwrap();
    let sven_id = s.entity_of(gyro, sven).unwrap();
    let (mut p_crits, mut s_crits, mut s_hits) = (0, 0, 0);
    for e in s.events_for(gyro).since(mark).all() {
        if let EventKind::Damaged {
            source: Some(src),
            target,
            inflictor: None | Some(Inflictor::Ability(AbilityId::FLAK_CANNON)),
            critical,
            ..
        } = e.kind
            && src == gyro_id
        {
            if target == axe_id {
                p_crits += usize::from(critical);
            }
            if target == sven_id {
                s_hits += 1;
                s_crits += usize::from(critical);
            }
        }
    }
    assert!(p_crits > 0 && s_hits >= 8 && s_crits == 0);
}

#[test]
fn gyrocopter_flak_cannon_attributes_secondary_damage_to_the_ability() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [gyro, axe, sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(175, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(250, 100)),
        ])
        .build();
    s.hero(gyro).cast(AbilityId::FLAK_CANNON);
    let mark = s.checkpoint();
    s.hero(gyro).attack(axe).until_hit_within(secs(1.5));
    s.wait_until(secs(1.0), "Flak secondary hit Sven", |srv| {
        srv.events_for(gyro)
            .since(mark)
            .damaged(sven)
            .kind(DamageKind::Physical)
            .any()
    });
    let gyro_id = s.view(gyro).id;
    let sven_id = s.entity_of(gyro, sven).unwrap();
    let infl = s
        .events_for(gyro)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                kind: DamageKind::Physical,
                inflictor,
                ..
            } if src == gyro_id && target == sven_id => Some(inflictor),
            _ => None,
        });
    assert_eq!(infl, Some(Some(Inflictor::Ability(AbilityId::FLAK_CANNON))));
}

/// M5 / heroes-01 H01-238: Gyrocopter's Flak Cannon split attacks must proc attack modifiers
/// (e.g. Desolator armor corruption) on secondary targets (Dota 7.42a live confirmed).
#[test]
fn gyrocopter_flak_cannon_split_attacks_proc_desolator_on_secondary_targets() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(13)
            .max_abilities()
            .item(ItemId::DESOLATOR),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
        Seat::dire(HeroId::SVEN).east(400).level(13).max_abilities(),
    ])
    .build();

    let sven_armor_before = s.view(sven).armor;
    s.hero(gyro).cast(AbilityId::FLAK_CANNON).until_cast();
    s.hero(gyro).attack(axe).until_damage_on(sven);
    assert_eq!(
        sven_armor_before - s.view(sven).armor,
        Fixed::from_int(3),
        "Flak Cannon's 50% item potency halves Desolator's armor reduction"
    );
}
