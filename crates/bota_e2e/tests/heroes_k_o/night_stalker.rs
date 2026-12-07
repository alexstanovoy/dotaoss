//! Night Stalker (`npc_dota_hero_night_stalker`) Dota 7.42a end-to-end tests.

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId, Inflictor, ItemId,
    SlotId, StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, assert_fixed_near, ms, secs,
};

#[test]
fn night_stalker_l1_stats_and_hunter_in_the_night_day_vs_night_break_scepter_talent() {
    let (mut s, [ns, foe]) = TestServer::builder()
        .arena_defaults()
        .day()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ns, foe], secs(25.0));
    assert!(!s.is_night());

    let (day_ms, day_as) = {
        let day = s.view(ns);
        assert_eq!(day.attack_damage_min, 63);
        assert_eq!(day.attack_damage_max, 67);
        assert_eq!(day.move_speed, Fixed::from_int(295));
        assert_eq!(day.vision_radius, Some(Fixed::from_int(800)));
        assert_eq!(day.attack_range, Fixed::from_int(150));
        (day.move_speed, day.attack_speed)
    };

    // At Night, Hunter in the Night grants +24% MS (365.8), +40 AS at L1, and 1800 night vision.
    s.time_of_day(true);
    assert!(s.is_night());
    {
        let night = s.view(ns);
        assert_eq!(night.vision_radius, Some(Fixed::from_int(1800)));
        assert_fixed_near(
            night.move_speed,
            Fixed::from_ratio(3658, 10),
            Fixed::from_ratio(1, 50),
            "night MS = 295 * 1.24",
        );
        assert_eq!(night.attack_speed - day_as, 40);
    }

    // Break suppresses Hunter in the Night MS and AS bonuses (use pure Break without Silver Edge's 200 MS cap).
    s.apply_vendetta_break(ns);
    assert_eq!(s.view(ns).move_speed, day_ms);
    assert_eq!(s.view(ns).attack_speed, day_as);
    s.wait_for_status_end(ns, StatusFlags::BROKEN, secs(6.0));

    // Scepter increases night MS% (+15% -> 295 * 1.39 = 410.05) and AS (+70).
    let pre_as = s.view(ns).attack_speed;
    s.hero(ns).scepter();
    {
        let scep = s.view(ns);
        assert_fixed_near(
            scep.move_speed,
            Fixed::from_ratio(41005, 100),
            Fixed::from_ratio(1, 20),
            "Scepter night MS = 295 * 1.39",
        );
        // Aghanim's Blessing grants +70 Hunter in the Night AS without item attribute stats.
        assert_eq!(scep.attack_speed - pre_as, 70);
    }

    // L15L talent (slot 2) grants +20% night status resistance (observable on a 4.0s stun -> 3.2s!).
    s.hero(ns).level(15).talent(TalentSlot(2));
    s.hero(foe).control(ns, ControlKind::Stun, secs(4.0));
    assert_duration_approx(
        s.view(ns)
            .effect_duration(EffectId::STUNNED)
            .expect("stun duration"),
        ms(3200),
        ms(120),
        "L15L grants 20% night status resistance (4.0s -> 3.2s)",
    );
}

#[test]
fn void_day_vs_night_ministun_slow_bkb_linkens_shard_aoe_and_talent() {
    let (mut s, [ns, foe]) = TestServer::builder()
        .arena_defaults()
        .day()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA_WEST)
                .level(10)
                .learn(AbilityId::VOID, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ns, foe], secs(25.0));

    // Daytime: 320 Magical through 27% MR -> 234, applies slow, NO ministun.
    let m0 = s.checkpoint();
    s.hero(ns).cast_on(AbilityId::VOID, foe).until_hit();
    assert_eq!(
        s.events_for(ns)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::VOID))
            .amounts(),
        [234]
    );
    assert!(s.view(foe).has_effect(EffectId::NIGHT_STALKER_VOID));
    assert!(!s.view(foe).has_effect(EffectId::STUNNED));

    // Linken's Sphere blocks single-target Void.
    s.wait_for_effect_end(foe, EffectId::NIGHT_STALKER_VOID, secs(2.0));
    s.hero(ns).refresh_hero(true, true);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let m_link = s.checkpoint();
    s.hero(ns).cast_on(AbilityId::VOID, foe).until_cast();
    assert_eq!(s.events_for(ns).since(m_link).damaged(foe).count(), 0);
    assert!(!s.view(foe).has_effect(EffectId::NIGHT_STALKER_VOID));

    // Nighttime: applies 0.1s ministun + slow.
    s.time_of_day(true);
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, ARENA_WEST + Vec2::from_ints(500, 0));
    s.hero(ns).refresh_hero(true, true);
    s.hero(ns).cast_on(AbilityId::VOID, foe).until_hit();
    assert!(s.view(foe).has_effect(EffectId::NIGHT_STALKER_VOID));
    assert!(
        s.view(foe).has_effect(EffectId::STUNNED),
        "Night Void ministuns"
    );

    // L10R talent (slot 1): -1s Void CD (8s -> 7s).
    s.hero(ns).talent(TalentSlot(1)).refresh_hero(true, true);
    s.hero(ns).cast_on(AbilityId::VOID, foe).until_cast();
    assert_duration_approx(
        s.view(ns).ability_cooldown_remaining(AbilityId::VOID),
        secs(7.0),
        ms(150),
        "L10R reduces Void CD to 7s",
    );

    // Shard AoE Void: hits BKB'd enemy for reduced Magical damage (no slow/stun) and does NOT trigger Lotus Orb.
    s.wait_for_effect_end(foe, EffectId::NIGHT_STALKER_VOID, secs(5.0));
    s.hero(ns).shard().refresh_hero(true, true);
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_black_king_bar")
        .item(ItemId::LOTUS_ORB)
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let bkb_ms = s.view(foe).move_speed;
    let bkb_as = s.view(foe).attack_speed;
    let m_bkb = s.checkpoint();
    s.hero(ns).cast_on(AbilityId::VOID, foe).until_hit();
    // Linken's (+17 INT) + BKB 60% MR: 320 * 0.70875 * 0.4 = 90.7 -> 91.
    assert_eq!(
        s.events_for(ns)
            .since(m_bkb)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::VOID))
            .amounts(),
        [91]
    );
    assert_eq!(s.view(foe).move_speed, bkb_ms);
    assert_eq!(s.view(foe).attack_speed, bkb_as);
    assert!(!s.view(foe).is_stunned());

    s.hero(ns).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed();
    let m_lotus = s.checkpoint();
    s.hero(ns).cast_on(AbilityId::VOID, foe).until_cast();
    s.advance(secs(0.15));
    assert_eq!(
        s.events_for(ns).since(m_lotus).damaged(ns).count(),
        0,
        "Shard AoE Void must NOT trigger Lotus Orb reflection"
    );
    assert!(!s.view(ns).has_effect(EffectId::NIGHT_STALKER_VOID));
}

#[test]
fn crippling_fear_aura_silence_bkb_magical_dps_and_talents() {
    let (mut s, [ns, foe]) = TestServer::builder()
        .arena_defaults()
        .night()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::CRIPPLING_FEAR, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .item("item_black_king_bar"),
        ])
        .build();
    s.hold_and_disarm_all(&[ns, foe], secs(20.0));

    let m0 = s.checkpoint();
    s.hero(ns).cast(AbilityId::CRIPPLING_FEAR).until_cast();
    assert!(s.view(ns).has_effect(EffectId::CRIPPLING_FEAR_AURA));
    assert!(s.view(foe).has_effect(EffectId::CRIPPLING_FEAR));
    assert!(s.view(foe).is_silenced());

    // 1.0s = 10 pulses of 4 Magical through 27% MR -> 3 each.
    s.advance(secs(1.0));
    let hits0 = s
        .events_for(ns)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::CRIPPLING_FEAR))
        .amounts();
    assert!(
        hits0.len() >= 9 && hits0.iter().all(|&d| d == 3),
        "{hits0:?}"
    );

    // 7.42a BKB: blocks silence while reduced magical DPS (2 per pulse) still lands!
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let m1 = s.checkpoint();
    s.advance(secs(1.0));
    assert!(
        !s.view(foe).is_silenced(),
        "BKB suppresses Crippling Fear silence"
    );
    let hits1 = s
        .events_for(ns)
        .since(m1)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::CRIPPLING_FEAR))
        .amounts();
    assert!(
        hits1.len() >= 9 && hits1.iter().all(|&d| d == 2),
        "{hits1:?}"
    );

    // L10L (+15 DPS -> 55 DPS) & L20R (+75 radius -> 425u): verify foe at 400u takes ~4 per pulse!
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.hero(ns)
        .talent(TalentSlot(0))
        .talent(TalentSlot(5))
        .refresh_hero(true, true);
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(400, 0)).hold();
    let m2 = s.checkpoint();
    s.hero(ns).cast(AbilityId::CRIPPLING_FEAR).until_cast();
    s.advance(secs(0.5));
    assert!(
        s.view(foe).is_silenced(),
        "L20R widens radius to 425u, reaching 400u"
    );
    let hits2 = s
        .events_for(ns)
        .since(m2)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::CRIPPLING_FEAR))
        .amounts();
    assert!(
        hits2.iter().any(|&d| d >= 4),
        "L10L raises DPS to 55 ({hits2:?})"
    );
}

#[test]
fn crippling_fear_silence_lingers_dormant_under_avatar_and_resumes_outside_the_aura() {
    let (mut s, [ns, foe]) = TestServer::builder()
        .arena_defaults()
        .night()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA_WEST)
                .learn(AbilityId::CRIPPLING_FEAR, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ns, foe], secs(15.0));

    s.hero(foe).spell_immune(secs(0.5));
    s.hero(ns).cast(AbilityId::CRIPPLING_FEAR).until_cast();
    assert!(s.view(foe).has_effect(EffectId::CRIPPLING_FEAR));
    assert!(!s.view(foe).is_silenced());

    // Leave aura right before Debuff Immunity expires: lingering silence takes hold outside radius!
    s.advance(secs(0.4));
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1200, 0)).hold();
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(0.3));
    assert!(
        s.view(foe).is_silenced(),
        "lingering Crippling Fear silence resumes outside aura once immunity ends"
    );
    s.wait_for_status_end(foe, StatusFlags::SILENCED, secs(0.8));
}

#[test]
fn midnight_feast_devours_creep_heals_on_attack_and_respects_break() {
    let (mut s, [ns, foe]) = TestServer::builder()
        .arena_defaults()
        .day()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::MIDNIGHT_FEAST, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(140, 0))
                .item("item_heart"),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));

    // Hurt Night Stalker so attack heal is observable.
    s.hero(foe).damage_on(ns, 900, DamageKind::Pure);
    let hp_before = s.view(ns).hp;
    let m0 = s.checkpoint();
    s.hero(ns).attack(foe);
    s.wait_until(secs(2.0), "NS lands attack for Midnight Feast heal", |s| {
        s.events_for(ns).since(m0).damaged(foe).by_attack().count() >= 1
    });
    s.hero(ns).hold();
    assert!(
        s.view(ns).hp > hp_before + 10,
        "Midnight Feast passive heals on attack ({hp_before} -> {})",
        s.view(ns).hp
    );

    // Break suppresses passive attack heal.
    s.hero(ns).disarm_self(secs(1.2));
    s.wait_for_status_end(ns, StatusFlags::DISARMED, secs(1.5));
    s.apply_silver_edge_break(ns);
    let hp_broken = s.view(ns).hp;
    let m1 = s.checkpoint();
    s.hero(ns).attack(foe);
    s.wait_until(secs(2.0), "Broken NS lands attack", |s| {
        s.events_for(ns).since(m1).damaged(foe).by_attack().count() >= 1
    });
    s.hero(ns).hold();
    assert!(
        s.view(ns).hp <= hp_broken + 6,
        "Break suppresses Midnight Feast passive heal ({hp_broken} -> {})",
        s.view(ns).hp
    );
    s.wait_for_status_end(ns, StatusFlags::BROKEN, secs(6.0));

    // Active devour: blocked during Daytime, rejects Ancient creeps, succeeds at Night restoring HP & Mana!
    let creep = s.spawn_demo_melee_creep(ns, Team::Dire, ARENA_WEST + Vec2::from_ints(0, 120));
    let ancient = s.spawn_demo_neutral_at(
        ns,
        NeutralKind::BlackDragon,
        ARENA_WEST + Vec2::from_ints(0, -120),
    );
    s.hero(ns).control(ns, ControlKind::Disarm, secs(10.0));
    let _ = s.hero(ns).try_cast_on(AbilityId::MIDNIGHT_FEAST, creep);
    s.advance(secs(0.15));
    assert!(
        s.try_unit_view(creep).is_some(),
        "Midnight Feast devour must not work during Daytime"
    );

    s.time_of_day(true);
    let _ = s.hero(ns).try_cast_on(AbilityId::MIDNIGHT_FEAST, ancient);
    s.advance(secs(0.15));
    assert!(
        s.try_unit_view(ancient).is_some(),
        "Midnight Feast must reject Ancient creeps"
    );

    // Spend some mana so mana restore is observable too.
    s.hero(ns).learn(AbilityId::VOID, 4);
    s.hero(ns).cast_on(AbilityId::VOID, foe).until_cast();
    let hp_pre = s.view(ns).hp;
    let mp_pre = s.view(ns).mana;
    s.hero(ns)
        .cast_on(AbilityId::MIDNIGHT_FEAST, creep)
        .until_cast();
    s.wait_for_unit_gone(creep, secs(0.5));
    assert!(s.view(ns).hp > hp_pre + 50, "Midnight Feast restores HP");
    assert!(
        s.view(ns).mana > mp_pre + 20,
        "Midnight Feast restores Mana"
    );
}

#[test]
fn dark_ascension_forces_night_flying_bonus_damage_scepter_refresh_and_reset_teardown() {
    let (mut s, [ns, foe]) = TestServer::builder()
        .arena_defaults()
        .day()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::VOID, 4)
                .learn(AbilityId::CRIPPLING_FEAR, 4)
                .learn(AbilityId::MIDNIGHT_FEAST, 4)
                .learn(AbilityId::DARK_ASCENSION, 3)
                .scepter()
                .item("item_dagon_5"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[ns, foe], secs(20.0));
    assert!(!s.is_night());

    let dmg_before = s.view(ns).attack_damage_min;
    s.hero(ns).cast_on(AbilityId::VOID, foe).until_cast();
    s.hero(ns).cast(AbilityId::CRIPPLING_FEAR).until_cast();

    s.hero(ns).cast(AbilityId::DARK_ASCENSION).until_cast();
    assert!(s.is_night(), "Dark Ascension forces artificial Night");
    assert!(s.view(ns).has_effect(EffectId::DARK_ASCENSION));
    assert_eq!(s.view(ns).attack_damage_min, dmg_before + 150);
    assert!(s.view(ns).has_status(StatusFlags::FLYING_MOVEMENT));

    // Dota 7.42a: Scepter resets basic cooldowns on hero kill, NOT on Dark Ascension cast.
    assert!(s.view(ns).ability_cooldown_remaining(AbilityId::VOID) > secs(4.0));
    assert!(
        s.view(ns)
            .ability_cooldown_remaining(AbilityId::CRIPPLING_FEAR)
            > secs(5.0)
    );

    // Credited hero kill resets Void & Crippling Fear, NOT Dark Ascension!
    s.hero(ns).use_item_on("item_dagon_5", foe).until_hit();
    s.wait_for_death(foe, secs(1.0));
    assert_eq!(
        s.view(ns).ability_cooldown_remaining(AbilityId::VOID),
        secs(0.0)
    );
    assert_eq!(
        s.view(ns)
            .ability_cooldown_remaining(AbilityId::CRIPPLING_FEAR),
        secs(0.0)
    );
    assert!(
        s.view(ns)
            .ability_cooldown_remaining(AbilityId::DARK_ASCENSION)
            > secs(100.0),
        "Scepter kill must NOT reset Dark Ascension ultimate CD"
    );

    // L25L talent (slot 6): -35s Dark Ascension CD (130s -> 95s).
    s.hero(ns).talent(TalentSlot(6)).refresh_hero(true, true);
    s.hero(ns).cast(AbilityId::DARK_ASCENSION).until_cast();
    assert_duration_approx(
        s.view(ns)
            .ability_cooldown_remaining(AbilityId::DARK_ASCENSION),
        secs(95.0),
        ms(300),
        "L25L reduces Dark Ascension CD to 95s",
    );

    // ResetHero tears down Dark Ascension and reverts forced Night back to Daytime.
    s.hero(ns).reset_hero();
    assert!(
        !s.is_night(),
        "ResetHero clears Dark Ascension forced Night"
    );
}

#[test]
fn night_stalker_abilities_work_in_ability_draft_on_another_hero() {
    let kits = vec![
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::VOID,
                AbilityId::HUNTER_IN_THE_NIGHT,
                AbilityId::CRIPPLING_FEAR,
                AbilityId::DARK_ASCENSION,
            ],
        ),
        DraftedKit::new(
            SlotId(1),
            vec![
                AbilityId::ROT,
                AbilityId::FLESH_HEAP,
                AbilityId::MEAT_HOOK,
                AbilityId::DISMEMBER,
            ],
        ),
    ];
    let (mut s, [axe, foe]) = TestServer::builder()
        .arena_defaults()
        .day()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::VOID, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, foe], secs(15.0));

    assert_eq!(s.view(axe).move_speed, Fixed::from_int(315));
    s.time_of_day(true);
    // At level 7, Hunter in the Night adds 24% + 2*2% = 28% MS (315 * 1.28 = 403.2).
    assert_fixed_near(
        s.view(axe).move_speed,
        Fixed::from_ratio(4032, 10),
        Fixed::from_ratio(1, 50),
        "Hunter in the Night works on Axe in Ability Draft (315 * 1.28 = 403.2)",
    );

    let mark = s.checkpoint();
    s.hero(axe).cast_on(AbilityId::VOID, foe).until_hit();
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::VOID))
            .amounts(),
        [234]
    );
    assert!(s.view(foe).has_effect(EffectId::STUNNED));
}

#[test]
fn midnight_feast_heals_for_less_when_night_stalker_attacks_a_creep() {
    use bota_core::rules;
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ns, axe]) = TestServer::builder()
        .arena_defaults()
        .night()
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA_WEST)
                .learn(AbilityId::MIDNIGHT_FEAST, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(130, 0)),
        ])
        .build();
    let inflictor = Some(Inflictor::Ability(AbilityId::MIDNIGHT_FEAST));
    s.hero(ns).set_pools(60, 100);
    let m1 = s.checkpoint();
    s.hero(ns).attack(axe).until_hit_within(secs(2.0));
    s.hero(ns).stop();
    let hero_heal = s
        .events_for(ns)
        .since(m1)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed {
                amount,
                inflictor: c,
                ..
            } if c == inflictor => Some(amount),
            _ => None,
        })
        .expect("Midnight Feast healed on hero hit");

    s.hero(ns).at(ARENA_WEST).set_pools(60, 100);
    s.hero(axe).at(ARENA_EAST);
    s.create_creeps(ns, true, ARENA_WEST + Vec2::from_ints(130, 0));
    let ns_pos = s.view(ns).pos;
    let creep = s
        .find_units(ns, |u| {
            u.team == Team::Dire && u.kind == UnitKind::CreepMelee
        })
        .into_iter()
        .min_by_key(|&u| s.unit_view(u).pos.distance_squared(ns_pos))
        .expect("Dire melee creep");
    let m2 = s.checkpoint();
    s.hero(ns).attack(creep).until_hit_within(secs(2.0));
    let creep_heal = s
        .events_for(ns)
        .since(m2)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed {
                amount,
                inflictor: c,
                ..
            } if c == inflictor => Some(amount),
            _ => None,
        })
        .expect("Midnight Feast healed on creep hit");
    assert_eq!(hero_heal, 12);
    assert_eq!(
        creep_heal,
        Fixed::from_int(12)
            .scale_pct(rules::LIFESTEAL_CREEP_PCT)
            .to_int()
    );
}

#[test]
fn night_stalker_midnight_feast_cannot_target_creep_hero_spirit_bear() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [ns, ld]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::NIGHT_STALKER)
                .at(ARENA)
                .level(7)
                .learn(Ab::MIDNIGHT_FEAST, 1),
            SeatSpec::dire(HeroId::LONE_DRUID).at(arena_east(200)),
        ])
        .build();
    s.time_of_day(true);
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear_dire = s.require_unit(ld, |u| u.kind == UnitKind::CreepHero);
    let bear_for_ns = s
        .view_of(ns)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepHero)
        .expect("NS sees Spirit Bear")
        .id;
    s.hero(ns)
        .try_cast_on(Ab::MIDNIGHT_FEAST, bear_for_ns)
        .expect_any_rejected();
    s.advance(ms(800));
    assert!(s.unit_view(bear_dire).hp > 0);
}

/// H2-184: Night Stalker Dark Ascension's artificial night must survive Night Stalker's death.
#[test]
fn night_stalker_dark_ascension_night_survives_caster_death() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [ns, _axe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(12)
            .learn(AbilityId::DARK_ASCENSION, 2),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .day()
    .build();

    assert!(!s.is_night(), "Match should start in daytime");
    s.hero(ns).cast(AbilityId::DARK_ASCENSION).until_cast();
    s.wait_until(secs(1.0), "Dark Ascension turns day into night", |s| {
        s.is_night()
    });

    // Night Stalker dies mid-Dark Ascension; artificial night must persist.
    s.hero(ns).suicide();
    s.wait_death(ns);
    s.advance(secs(0.2));
    assert!(
        s.is_night(),
        "Dark Ascension artificial night ended immediately on Night Stalker's death (H2-184)"
    );
}
