//! Night Stalker (`npc_dota_hero_night_stalker`) Dota 7.42a end-to-end tests.

use std::time::Duration;

use dotaoss_core::{NeutralKind, rules};
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, DraftedKit, EffectId as Ef, Fixed, HeroId, Inflictor,
    ItemId, SlotId, StatusFlags as Sf, TalentSlot, Team, UnitKind,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::{cast_dmg, pudge_kit, rad};

fn ns_p(night: bool, lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let b = TestServer::arena([
        rad(HeroId::NIGHT_STALKER, lvl, skills),
        Seat::dire(HeroId::PUDGE).east(dx),
    ])
    .facing_each_other()
    .passive();
    if night {
        b.night().build()
    } else {
        b.day().build()
    }
}

#[test]
fn night_stalker_l1_stats_and_hunter_in_the_night_day_vs_night_break_scepter_talent() {
    let (mut s, [ns, foe]) = ns_p(false, 1, &[], 200);
    assert!(!s.is_night());

    let (day_ms, day_as) = {
        let day = s.view(ns);
        assert_eq!((day.attack_damage_min, day.attack_damage_max), (63, 67));
        assert_eq!(
            (day.move_speed, day.vision_radius, day.attack_range),
            (
                Fixed::from_int(295),
                Some(Fixed::from_int(800)),
                Fixed::from_int(150)
            )
        );
        (day.move_speed, day.attack_speed)
    };

    // At Night: +24% MS (365.8), +40 AS at L1, and 1800 night vision.
    s.time_of_day(true);
    assert!(s.is_night());
    {
        let night = s.view(ns);
        assert_eq!(
            (night.vision_radius, night.attack_speed - day_as),
            (Some(Fixed::from_int(1800)), 40)
        );
        // Fixed-point arithmetic gives the value exactly.
        assert_eq!(
            night.move_speed,
            Fixed::from_ratio(3658, 10),
            "night MS = 295 * 1.24"
        );
    }

    s.break_passives(ns, 4.s());
    assert_eq!(
        (s.view(ns).move_speed, s.view(ns).attack_speed),
        (day_ms, day_as)
    );
    s.wait_status_end(ns, Sf::BROKEN);

    // Scepter: +15% night MS (295 * 1.39 = 410.05) and +70 AS.
    let pre_as = s.view(ns).attack_speed;
    s.hero(ns).scepter();
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(ns).move_speed,
        Fixed::from_ratio(41005, 100),
        "Scepter night MS = 295 * 1.39"
    );
    assert_eq!(s.view(ns).attack_speed - pre_as, 70);

    // L15L talent: +20% night status resistance (4.0s stun -> 3.2s).
    s.hero(ns).level(15).talent(TalentSlot(2));
    s.hero(foe).control(ns, ControlKind::Stun, 4.s());
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(ns).effect_duration(Ef::STUNNED).expect("stun"),
        3200.ms(),
        "L15L grants 20% night status resistance (4.0s -> 3.2s)"
    );
}

#[test]
fn void_day_vs_night_ministun_slow_bkb_linkens_shard_aoe_and_talent() {
    let (mut s, [ns, foe]) = ns_p(false, 10, &[(Ab::VOID, 4)], 300);

    // Daytime: 320 Magical through 27% MR -> 234, slow, NO ministun.
    assert_eq!(cast_dmg(&mut s, ns, Ab::VOID, foe, foe), [234]);
    s.expect_effect(foe, Ef::NIGHT_STALKER_VOID);
    s.expect_no_effect(foe, Ef::STUNNED);

    // Linken's Sphere blocks single-target Void.
    s.wait_effect_end(foe, Ef::NIGHT_STALKER_VOID);
    s.hero(ns).refresh_hero(true, true);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.measure(ns, |s| {
        s.hero(ns).cast_on(Ab::VOID, foe).until_cast();
    })
    .damaged(foe)
    .assert_none();
    s.expect_no_effect(foe, Ef::NIGHT_STALKER_VOID);

    // Nighttime: applies 0.1s ministun + slow.
    s.time_of_day(true);
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(500));
    s.hero(ns)
        .refresh_hero(true, true)
        .cast_on(Ab::VOID, foe)
        .until_hit();
    s.expect_effect(foe, Ef::NIGHT_STALKER_VOID);
    s.expect_effect(foe, Ef::STUNNED);

    // L10R talent: -1s Void CD (8s -> 7s).
    s.hero(ns)
        .talent(TalentSlot(1))
        .refresh_hero(true, true)
        .cast_on(Ab::VOID, foe)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(ns).ability_cooldown_remaining(Ab::VOID),
        7.s(),
        "L10R reduces Void CD to 7s"
    );

    // Shard AoE Void: hits BKB'd enemy for reduced Magical damage (no slow/stun) and does NOT trigger Lotus.
    s.wait_effect_end(foe, Ef::NIGHT_STALKER_VOID);
    s.hero(ns).shard().refresh_hero(true, true);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.activate_bkb(foe);
    let (bkb_ms, bkb_as) = (s.view(foe).move_speed, s.view(foe).attack_speed);
    // Linken's (+17 INT) + BKB 60% MR: 320 * 0.70875 * 0.4 = 90.7 -> 91.
    assert_eq!(cast_dmg(&mut s, ns, Ab::VOID, foe, foe), [91]);
    assert_eq!(
        (s.view(foe).move_speed, s.view(foe).attack_speed),
        (bkb_ms, bkb_as)
    );
    s.expect_no_status(foe, Sf::STUNNED);

    s.hero(ns).refresh_hero(true, true);
    s.activate_lotus(foe);
    s.measure(ns, |s| {
        s.hero(ns).cast_on(Ab::VOID, foe).until_cast();
        s.advance(0.15.s());
    })
    .damaged(ns)
    .assert_none();
    s.expect_no_effect(ns, Ef::NIGHT_STALKER_VOID);
}

#[test]
fn crippling_fear_aura_silence_bkb_magical_dps_and_talents() {
    let (mut s, [ns, foe]) = ns_p(true, 20, &[(Ab::CRIPPLING_FEAR, 4)], 200);

    // 1.0s = 10 pulses of 4 Magical through 27% MR -> 3 each.
    let hits0 = s
        .measure(ns, |s| {
            s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
            s.expect_effect(ns, Ef::CRIPPLING_FEAR_AURA);
            s.expect_effect(foe, Ef::CRIPPLING_FEAR);
            s.expect_status(foe, Sf::SILENCED);
            s.advance(1.s());
        })
        .damaged(foe)
        .by_ability(Ab::CRIPPLING_FEAR)
        .amounts();
    assert!(hits0.len() >= 9 && hits0.iter().all(|&d| d == 3));

    // BKB blocks silence while reduced magical DPS (2 per pulse) still lands.
    s.activate_bkb(foe);
    let hits1 = s
        .measure(ns, |s| s.advance(1.s()))
        .damaged(foe)
        .by_ability(Ab::CRIPPLING_FEAR)
        .amounts();
    s.expect_no_status(foe, Sf::SILENCED);
    assert!(hits1.len() >= 9 && hits1.iter().all(|&d| d == 2));

    // L10L (+15 DPS -> 55 DPS) & L20R (+75 radius -> 425u): foe at 400u takes >= 4 per pulse.
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.hero(ns)
        .talent(TalentSlot(0))
        .talent(TalentSlot(5))
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold();
    let hits2 = s
        .measure(ns, |s| {
            s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
            s.advance(0.5.s());
        })
        .damaged(foe)
        .by_ability(Ab::CRIPPLING_FEAR)
        .amounts();
    s.expect_status(foe, Sf::SILENCED);
    assert!(hits2.iter().any(|&d| d >= 4));
}

#[test]
fn crippling_fear_silence_lingers_dormant_under_avatar_and_resumes_outside_the_aura() {
    let (mut s, [ns, foe]) = ns_p(true, 1, &[(Ab::CRIPPLING_FEAR, 1)], 200);
    s.hero(foe).spell_immune(0.5.s());
    s.hero(ns).cast(Ab::CRIPPLING_FEAR).until_cast();
    s.expect_effect(foe, Ef::CRIPPLING_FEAR);
    s.expect_no_status(foe, Sf::SILENCED);

    s.advance(0.4.s());
    s.hero(foe).at(arena_east(1200)).hold();
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.expect_status(foe, Sf::SILENCED);
    s.wait_status_end(foe, Sf::SILENCED);
}

#[test]
fn midnight_feast_devours_creep_heals_on_attack_and_respects_break() {
    let (mut s, [ns, foe]) = TestServer::arena([
        rad(HeroId::NIGHT_STALKER, 25, &[(Ab::MIDNIGHT_FEAST, 4)]),
        Seat::dire(HeroId::PUDGE).east(140).item(ItemId::HEART),
    ])
    .day()
    .facing_each_other()
    .build();
    s.hero(foe).disarm_self(30.s());

    s.hero(foe).damage_on(ns, 900, DamageKind::Pure);
    let hp_before = s.view(ns).hp;
    s.hero(ns).attack(foe).until_hit().hold();
    assert!(s.view(ns).hp > hp_before + 10);

    // Break suppresses passive attack heal.
    s.hero(ns).disarm_self(1.2.s());
    s.wait_status_end(ns, Sf::DISARMED);
    s.break_passives(ns, 4.s());
    let hp_broken = s.view(ns).hp;
    s.hero(ns).attack(foe).until_hit().hold();
    assert!(s.view(ns).hp <= hp_broken + 6);
    s.wait_status_end(ns, Sf::BROKEN);

    // Active devour: blocked during Daytime, rejects Ancient creeps, succeeds at Night restoring HP & Mana.
    let creep = s.spawn_demo_melee_creep(ns, Team::Dire, arena_offset(0, 120));
    let ancient = s.spawn_demo_neutral_at(ns, NeutralKind::BlackDragon, arena_offset(0, -120));
    s.hero(ns).disarm_self(10.s());
    s.hero(ns)
        .try_cast_on(Ab::MIDNIGHT_FEAST, creep)
        .allow_rejected();
    s.advance(0.15.s());
    assert!(s.try_unit_view(creep).is_some());

    s.time_of_day(true);
    s.hero(ns)
        .try_cast_on(Ab::MIDNIGHT_FEAST, ancient)
        .allow_rejected();
    s.advance(0.15.s());
    assert!(s.try_unit_view(ancient).is_some());

    s.hero(ns)
        .learn(Ab::VOID, 4)
        .cast_on(Ab::VOID, foe)
        .until_cast();
    let (hp_pre, mp_pre) = (s.view(ns).hp, s.view(ns).mana);
    s.hero(ns).cast_on(Ab::MIDNIGHT_FEAST, creep).until_cast();
    s.wait_gone(creep);
    assert!(s.view(ns).hp > hp_pre + 50 && s.view(ns).mana > mp_pre + 20);
}

#[test]
fn dark_ascension_forces_night_flying_bonus_damage_scepter_refresh_and_reset_teardown() {
    let (mut s, [ns, foe]) = ns_p(
        false,
        25,
        &[
            (Ab::VOID, 4),
            (Ab::CRIPPLING_FEAR, 4),
            (Ab::MIDNIGHT_FEAST, 4),
            (Ab::DARK_ASCENSION, 3),
        ],
        250,
    );
    s.hero(ns).scepter().item(ItemId::DAGON_5);
    assert!(!s.is_night());

    let dmg_before = s.view(ns).attack_damage_min;
    s.hero(ns)
        .cast_on(Ab::VOID, foe)
        .until_cast()
        .cast(Ab::CRIPPLING_FEAR)
        .until_cast()
        .cast(Ab::DARK_ASCENSION)
        .until_cast();
    assert!(s.is_night());
    s.expect_effect(ns, Ef::DARK_ASCENSION);
    assert_eq!(s.view(ns).attack_damage_min, dmg_before + 150);
    s.expect_status(ns, Sf::FLYING_MOVEMENT);

    // Scepter resets basic cooldowns on hero kill, NOT on Dark Ascension cast.
    assert!(
        s.view(ns).ability_cooldown_remaining(Ab::VOID) > 4.s()
            && s.view(ns).ability_cooldown_remaining(Ab::CRIPPLING_FEAR) > 5.s()
    );

    s.hero(ns).use_item_on(ItemId::DAGON_5, foe).until_hit();
    s.wait_death(foe);
    assert_eq!(
        (
            s.view(ns).ability_cooldown_remaining(Ab::VOID),
            s.view(ns).ability_cooldown_remaining(Ab::CRIPPLING_FEAR)
        ),
        (Duration::ZERO, Duration::ZERO)
    );
    assert!(s.view(ns).ability_cooldown_remaining(Ab::DARK_ASCENSION) > 100.s());

    // L25L talent: -35s Dark Ascension CD (130s -> 95s).
    s.hero(ns)
        .talent(TalentSlot(6))
        .refresh_hero(true, true)
        .cast(Ab::DARK_ASCENSION)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(ns).ability_cooldown_remaining(Ab::DARK_ASCENSION),
        95.s(),
        "L25L reduces Dark Ascension CD to 95s"
    );

    s.hero(ns).reset_hero();
    assert!(!s.is_night());
}

#[test]
fn night_stalker_abilities_work_in_ability_draft_on_another_hero() {
    let kits = vec![
        DraftedKit::new(
            SlotId(0),
            vec![
                Ab::VOID,
                Ab::HUNTER_IN_THE_NIGHT,
                Ab::CRIPPLING_FEAR,
                Ab::DARK_ASCENSION,
            ],
        ),
        pudge_kit(1),
    ];
    let (mut s, [axe, foe]) = TestServer::builder()
        .arena_defaults()
        .day()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            rad(HeroId::AXE, 7, &[(Ab::VOID, 4)]).at(ARENA_WEST),
            Seat::dire(HeroId::PUDGE).east(250),
        ])
        .passive()
        .build();

    assert_eq!(s.view(axe).move_speed, Fixed::from_int(315));
    s.time_of_day(true);
    // At level 7, Hunter in the Night adds 24% + 2*2% = 28% MS (315 * 1.28 = 403.2).
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(axe).move_speed,
        Fixed::from_ratio(4032, 10),
        "Hunter in the Night works on Axe in Ability Draft"
    );

    assert_eq!(cast_dmg(&mut s, axe, Ab::VOID, foe, foe), [234]);
    s.expect_effect(foe, Ef::STUNNED);
}

#[test]
fn midnight_feast_heals_for_less_when_night_stalker_attacks_a_creep() {
    let (mut s, [ns, axe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER).learn(Ab::MIDNIGHT_FEAST, 1),
        Seat::dire(HeroId::AXE).east(130),
    ])
    .night()
    .build();
    let inf = Inflictor::Ability(Ab::MIDNIGHT_FEAST);
    s.hero(ns).set_pools(60, 100);
    let hero_heal = s
        .measure(ns, |s| {
            s.hero(ns).attack(axe).until_hit_within(2.s());
            s.hero(ns).stop();
        })
        .heals()
        .by(inf)
        .amounts()[0];

    s.hero(ns).at(ARENA_WEST).set_pools(60, 100);
    s.hero(axe).at(ARENA_EAST);
    s.create_creeps(ns, true, arena_east(130));
    let ns_pos = s.view(ns).pos;
    let creep = s
        .find_units(ns, |u| {
            u.team == Team::Dire && u.kind == UnitKind::CreepMelee
        })
        .into_iter()
        .min_by_key(|&u| s.unit_view(u).pos.distance_squared(ns_pos))
        .expect("Dire melee creep");
    let creep_heal = s
        .measure(ns, |s| {
            s.hero(ns).attack(creep).until_hit_within(2.s());
        })
        .heals()
        .by(inf)
        .amounts()[0];
    assert_eq!(
        (hero_heal, creep_heal),
        (
            12,
            Fixed::from_int(12)
                .scale_pct(rules::LIFESTEAL_CREEP_PCT)
                .to_int()
        )
    );
}

#[test]
fn night_stalker_midnight_feast_cannot_target_creep_hero_spirit_bear() {
    let (mut s, [ns, ld]) = TestServer::arena([
        rad(HeroId::NIGHT_STALKER, 7, &[(Ab::MIDNIGHT_FEAST, 1)]),
        Seat::dire(HeroId::LONE_DRUID).east(200),
    ])
    .night()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear_dire = s.require_unit(ld, |u| u.kind == UnitKind::CreepHero);
    let bear_for_ns = s.require_unit(ns, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    s.hero(ns)
        .try_cast_on(Ab::MIDNIGHT_FEAST, bear_for_ns)
        .expect_any_rejected();
    s.advance(800.ms());
    assert!(s.unit_view(bear_dire).hp > 0);
}

#[test]
fn night_stalker_dark_ascension_night_survives_caster_death() {
    let (mut s, [ns, _]) = TestServer::arena([
        rad(HeroId::NIGHT_STALKER, 12, &[(Ab::DARK_ASCENSION, 2)]),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .day()
    .build();

    assert!(!s.is_night());
    s.hero(ns).cast(Ab::DARK_ASCENSION).until_cast();
    s.wait_until(1.s(), "Dark Ascension turns day into night", |s| {
        s.is_night()
    });
    s.hero(ns).suicide();
    s.wait_death(ns);
    s.advance(0.2.s());
    assert!(s.is_night());
}

#[test]
fn night_stalker_shard_void_requires_a_unit_at_the_area_center() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [ns, _]) = arena_all([
        Seat::rad(HeroId::NIGHT_STALKER)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .item("item_aghanims_shard_roshan")
            .refresh(),
        Seat::dire(HeroId::AXE).at(east(600)),
    ]);
    s.hero(ns)
        .use_item("item_aghanims_shard_roshan")
        .until_cast_within(1.s());
    assert!(s.player(ns).has_shard());
    s.hero(ns)
        .try_cast_on(AbilityId::VOID, east(180))
        .allow_rejected();
    s.advance(600.ms());
    assert!(s.view(ns).ability_ready(AbilityId::VOID));
}
