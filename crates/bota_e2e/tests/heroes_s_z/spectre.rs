//! Protocol-only causal E2E tests for Spectre (`npc_dota_hero_spectre`, Dota 7.42a).

use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, ModifierSpec,
    Order, RejectReason, RuneKind, TalentSlot, Target, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, ms, secs};

#[test]
fn spectre_spawn_stats_and_desolate_innate() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_facing(HeroId::SPECTRE, HeroId::PUDGE, 120);
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    let s1 = s.view(hero);
    assert_eq!(s1.attributes.strength, Fixed::from_int(22));
    assert_eq!(s1.attributes.agility, Fixed::from_int(29));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(16));
    assert_eq!(s1.move_speed, Fixed::from_int(295));

    // Isolated foe takes 25 Pure Desolate damage.
    let m0 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.events_for(hero)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DESOLATE))
            .total(),
        25
    );

    // L10L (+10 Desolate damage over L10 innate base).
    s.hero(hero).level(10);
    let m10 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    let l10_base = s
        .events_for(hero)
        .since(m10)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::DESOLATE))
        .amounts()[0];
    s.hero(hero).talent(TalentSlot(0));
    let m1 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    assert_eq!(
        s.events_for(hero)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DESOLATE))
            .amounts()[0],
        l10_base + 10
    );

    // With an enemy ally nearby (within 400u), Desolate does not proc.
    let _foe_ally = s.spawn_created_hero(
        hero,
        HeroId::SVEN,
        true,
        s.view(foe).pos + Vec2::from_ints(150, 0),
    );
    let m2 = s.checkpoint();
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).stop();
    s.events_for(hero)
        .since(m2)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::DESOLATE))
        .assert_none();
}

#[test]
fn spectral_dagger_path_haste_free_pathing_slow_and_bkb_ground_cast() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(20)
                .learn(AbilityId::SPECTRAL_DAGGER, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let ms_before = s.view(hero).move_speed;
    let foe_ms_before = s.view(foe).move_speed;
    let hp_before = s.view(foe).hp;

    s.hero(hero)
        .cast_on(AbilityId::SPECTRAL_DAGGER, foe)
        .until_effect(foe, EffectId::SPECTRAL_DAGGER_TRACK);
    assert!(s.view(foe).hp < hp_before);
    assert!(s.view(hero).has_effect(EffectId::SPECTRAL_DAGGER_HASTE));
    assert!(s.view(hero).is_phased());
    assert_eq!(s.view(hero).move_speed, ms_before.mul_ratio(120, 100));
    assert_eq!(s.view(foe).move_speed, foe_ms_before.mul_ratio(80, 100));

    // Ground-targeted dagger bypasses Linken's Sphere while Spectre has BKB.
    let (mut s2, [hero2, foe2]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::SPECTRAL_DAGGER, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(900, 0))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    s2.disarm_all(&[hero2, foe2], secs(10.0));
    s2.activate_bkb(hero2);
    let foe2_pos = s2.view(foe2).pos;
    s2.hero(hero2)
        .cast_on(AbilityId::SPECTRAL_DAGGER, foe2_pos)
        .until_effect(foe2, EffectId::SPECTRAL_DAGGER_TRACK);
    assert!(s2.view(hero2).has_effect(EffectId::SPECTRAL_DAGGER_HASTE));
    assert_eq!(
        s2.view(foe2).item_cooldown(ItemId::LINKENS_SPHERE),
        secs(0.0)
    );
}

#[test]
fn shadow_step_haunt_reality_swap_and_scepter_fear() {
    let (mut s, [hero, foe, second]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SHADOW_STEP, 4)
                .learn(AbilityId::HAUNT, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(800, 0)),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(1600, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, second], secs(20.0));
    assert_eq!(s.view(hero).ability_level(AbilityId::REALITY), Some(1));

    // Shadow Step creates 1 illusion; Reality onto it swaps without applying Haunt Fear.
    s.hero(hero)
        .cast_on(AbilityId::SHADOW_STEP, foe)
        .until_cast();
    s.wait_until(secs(1.0), "Shadow Step illusion spawns", |srv| {
        srv.view(hero).allied_illusions_of(HeroId::SPECTRE).count() == 1
    });
    let shadow_pos = s
        .view(hero)
        .allied_illusions_of(HeroId::SPECTRE)
        .next()
        .unwrap()
        .pos;
    s.hero(hero)
        .cast_on(AbilityId::REALITY, shadow_pos)
        .until_cast();
    s.advance(ms(200));
    assert_eq!(s.view(hero).allied_illusions_of(HeroId::SPECTRE).count(), 0);
    assert!(!s.view(foe).has_effect(EffectId::HAUNT_FEAR));

    // Haunt spawns 2 illusions (one per enemy hero); Scepter Reality fears ONLY the first Haunt swap!
    s.hero(hero).refresh_hero(true, true);
    s.hero(hero).cast(AbilityId::HAUNT).until_cast();
    s.wait_until(secs(2.5), "Haunt spawns 2 illusions", |srv| {
        srv.view(hero).allied_illusions_of(HeroId::SPECTRE).count() == 2
    });
    assert!(!s.view(foe).has_effect(EffectId::HAUNT_FEAR));
    assert!(!s.view(second).has_effect(EffectId::HAUNT_FEAR));

    let foe_pos = s.view(foe).pos;
    let near_foe_pos = s
        .view(hero)
        .allied_illusions_of(HeroId::SPECTRE)
        .min_by_key(|u| u.pos.distance_squared(foe_pos))
        .unwrap()
        .pos;
    s.hero(hero)
        .cast_on(AbilityId::REALITY, near_foe_pos)
        .until_cast();
    s.wait_for_effect(foe, EffectId::HAUNT_FEAR, secs(1.0));
    assert!(!s.view(second).has_effect(EffectId::HAUNT_FEAR));

    // Second Reality during same Haunt does NOT trigger a second Scepter Fear.
    s.wait_until(secs(3.0), "Reality ready again", |srv| {
        srv.view(hero).ability_ready(AbilityId::REALITY)
    });
    let other_pos = s
        .view(hero)
        .allied_illusions_of(HeroId::SPECTRE)
        .next()
        .map(|u| u.pos);
    if let Some(other_pos) = other_pos {
        s.hero(hero)
            .cast_on(AbilityId::REALITY, other_pos)
            .until_cast();
        s.advance(ms(250));
        assert!(!s.view(second).has_effect(EffectId::HAUNT_FEAR));
    }
}

#[test]
fn dispersion_pre_mitigation_reduction_aoe_reflection_shard_and_no_bounce() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::DISPERSION, 4),
            SeatSpec::dire(HeroId::SPECTRE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(25)
                .learn(AbilityId::DISPERSION, 4),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    // 500 Pure damage -> L4 Dispersion (18%) reduces to 410 and reflects 90 Pure (no infinite bounce).
    let m0 = s.checkpoint();
    s.hero(foe).damage_on(hero, 500, DamageKind::Pure);
    assert_eq!(s.events_for(hero).since(m0).damaged(hero).total(), 410);
    assert_eq!(s.events_for(hero).since(m0).damaged(foe).total(), 90);

    // Aghanim's Shard active boosts Dispersion by +50% (18% -> 27%): 500 Pure -> 365 taken, 135 reflected.
    s.hero(hero).shard();
    s.hero(hero)
        .cast(AbilityId::DISPERSION)
        .until_effect(hero, EffectId::DISPERSION_BOOST);
    let m1 = s.checkpoint();
    s.hero(foe).damage_on(hero, 500, DamageKind::Pure);
    assert_eq!(s.events_for(hero).since(m1).damaged(hero).total(), 365);
    assert_eq!(s.events_for(hero).since(m1).damaged(foe).total(), 135);

    // Break disables Dispersion completely.
    s.hero(foe).clear_modifiers(foe);
    s.apply_silver_edge_break(hero);
    let m2 = s.checkpoint();
    s.hero(foe).damage_on(hero, 200, DamageKind::Pure);
    assert_eq!(s.events_for(hero).since(m2).damaged(hero).total(), 200);
    assert_eq!(s.events_for(hero).since(m2).damaged(foe).total(), 0);
}

#[test]
fn spectre_linked_sub_ability_and_reset_teardown() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(12)
                .learn(AbilityId::SPECTRAL_DAGGER, 4)
                .learn(AbilityId::SHADOW_STEP, 4)
                .learn(AbilityId::HAUNT, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    // Linked Reality is not independently learnable.
    assert_eq!(
        s.view(hero).ability(AbilityId::REALITY).learnable,
        Some(false)
    );

    s.hero(hero)
        .cast_on(AbilityId::SPECTRAL_DAGGER, foe)
        .until_cast();
    s.hero(hero).cast(AbilityId::HAUNT).until_cast();
    s.wait_until(secs(2.0), "Haunt illusion spawns", |srv| {
        srv.view(hero).allied_illusions_of(HeroId::SPECTRE).count() >= 1
    });

    s.hero(hero).reset_hero();
    assert_eq!(s.view(hero).allied_illusions_of(HeroId::SPECTRE).count(), 0);
}

#[test]
fn haunt_orders_are_scripted_and_fog_uses_illusion_sight() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::SPECTRE, HeroId::PUDGE, 3000);
    s.hero(hero).level(18).learn(AbilityId::HAUNT, 3);
    // Pick a spot 600u north of foe: outside Haunt illusion's 400u sight radius and outside all Radiant sight.
    let distant_pos = s.view(foe).pos + Vec2::from_ints(0, 600);
    s.hero(foe).cheat(bota_proto::Cheat::CreateCreeps {
        enemy: false,
        at: distant_pos,
    });
    assert!(
        s.view_of(foe).units.iter().any(|u| {
            u.team == Team::Dire
                && u.pos.within(distant_pos, Fixed::from_int(400))
                && u.kind == bota_proto::UnitKind::CreepMelee
        }),
        "Dire must have spawned distant lane creeps"
    );
    assert!(s.entity_of(hero, foe).is_none());
    assert!(
        s.view_of(hero)
            .units
            .iter()
            .all(|u| u.kind != bota_proto::UnitKind::CreepMelee),
        "distant creeps must start hidden in fog before Haunt"
    );

    s.hero(hero).cast(AbilityId::HAUNT).until_cast();
    s.wait_until(secs(2.5), "Haunt illusion reveals foe", |srv| {
        srv.entity_of(hero, foe).is_some()
    });
    assert!(
        s.view_of(hero)
            .units
            .iter()
            .all(|u| u.kind != bota_proto::UnitKind::CreepMelee),
        "distant creeps 600u away stay hidden outside Haunt illusion's 400u vision"
    );

    // Haunt illusion cannot be manually commanded (RejectReason::NotYourUnit).
    let ill_id = s
        .view(hero)
        .allied_illusions_of(HeroId::SPECTRE)
        .next()
        .unwrap()
        .id;
    let ill = s.unit_handle(hero, ill_id);
    s.unit(ill)
        .try_order(Order::Move {
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotYourUnit);
    assert!(
        s.entity_of(foe, hero).is_none(),
        "Dire still cannot see real Spectre in fog"
    );
}

#[test]
fn illusion_damage_talent_changes_existing_manta_illusions() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(25)
                .item(ItemId::MANTA),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(15.0));

    s.hero(hero).use_item(ItemId::MANTA).until_cast();
    s.wait_until(secs(1.0), "Manta illusions spawn", |srv| {
        srv.view(hero).allied_illusions_of(HeroId::SPECTRE).count() == 2
    });
    let ill_id = s
        .view(hero)
        .allied_illusions_of(HeroId::SPECTRE)
        .next()
        .unwrap()
        .id;
    let ill = s.unit_handle(hero, ill_id);

    // Measure illusion physical hit before and after L25R (+12% illusion damage) talent.
    s.hero(hero).item("item_butterfly").item("item_skadi");
    s.hero(foe).item("item_heart").item("item_heart");
    let hit5 = |srv: &mut TestServer| -> i32 {
        let mut sum = 0;
        for _ in 0..5 {
            let m = srv.checkpoint();
            srv.unit(ill).attack(foe).until_hit();
            srv.unit(ill).stop();
            sum += srv
                .events_for(hero)
                .since(m)
                .damaged(foe)
                .kind(DamageKind::Physical)
                .amounts()[0];
        }
        sum
    };
    let dmg_before = hit5(&mut s);

    s.hero(hero).talent(TalentSlot(7));
    s.advance(ms(50));
    let dmg_after = hit5(&mut s);
    assert!(
        dmg_after > dmg_before,
        "L25R illusion damage talent must immediately amplify existing Manta illusions ({dmg_before} -> {dmg_after})"
    );
}

#[test]
fn dispersion_splits_amplified_damage_before_a_barrier() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DISPERSION, 4),
            SeatSpec::dire(HeroId::BANE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(7)
                .learn(AbilityId::BRAIN_SAP, 4),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));

    // Give Spectre a Shield Rune (50% max HP all-damage barrier) and amplify foe's Pure damage by +40%.
    s.hero(hero).demo_rune(RuneKind::Shield);
    let rune_id = s
        .view_of(hero)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Shield)
        .expect("Shield Rune spawned")
        .id;
    s.hero(hero).take(rune_id);
    s.wait_until(secs(2.0), "Shield Rune picked up", |srv| {
        srv.view(hero).barrier_of_kind(bota_proto::BarrierKind::All) > 0
    });
    let barrier_before = s.view(hero).barrier_of_kind(bota_proto::BarrierKind::All);

    s.hero(foe).apply_modifier(
        foe,
        ModifierSpec {
            pure_damage: 14_000,
            ..ModifierSpec::NOMINAL
        },
        secs(5.0),
    );
    let m0 = s.checkpoint();
    // L4 Brain Sap = 300 Pure * 1.4 = 420 Pure -> 18% Dispersion reflects 76 Pure (vs 54 unamplified)!
    s.hero(foe)
        .cast_on(AbilityId::BRAIN_SAP, hero)
        .until_cast_within(secs(1.5));
    let reflected = s
        .events_for(hero)
        .since(m0)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::DISPERSION))
        .total();
    assert!(
        (74..=77).contains(&reflected),
        "Dispersion must reflect 18% of +40%-amplified 300 Pure Brain Sap (~76), got {reflected}"
    );
    let barrier_after = s.view(hero).barrier_of_kind(bota_proto::BarrierKind::All);
    assert!(
        barrier_after < barrier_before,
        "Remaining damage after Dispersion must hit the Shield Rune barrier ({barrier_before} -> {barrier_after})"
    );
}

#[test]
fn reality_with_shard_leaves_no_spectral_dagger_trail() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SPECTRAL_DAGGER, 4)
                .learn(AbilityId::SHADOW_STEP, 4)
                .learn(AbilityId::DISPERSION, 4)
                .learn(AbilityId::HAUNT, 3)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));

    s.hero(hero)
        .cast_on(AbilityId::SHADOW_STEP, foe)
        .until_cast();
    s.wait_until(secs(1.0), "Shadow Step illusion spawns", |srv| {
        srv.view(hero).allied_illusions_of(HeroId::SPECTRE).count() == 1
    });
    let ill_pos = s
        .view(hero)
        .allied_illusions_of(HeroId::SPECTRE)
        .next()
        .unwrap()
        .pos;
    s.hero(hero)
        .cast_on(AbilityId::REALITY, ill_pos)
        .until_cast();
    s.advance(ms(300));
    assert_eq!(s.view(hero).allied_illusions_of(HeroId::SPECTRE).count(), 0);
    assert!(!s.view(foe).has_effect(EffectId::SPECTRAL_DAGGER_TRACK));
}

#[test]
fn dispersion_is_disabled_by_viper_strike_break() {
    let (mut s, [hero, foe, viper]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SPECTRE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DISPERSION, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::dire(HeroId::VIPER)
                .at(ARENA_WEST + Vec2::from_ints(0, 300))
                .level(6)
                .learn(AbilityId::VIPER_STRIKE, 1),
        ])
        .build();
    s.disarm_all(&[hero, foe, viper], secs(10.0));

    s.hero(viper)
        .cast_on(AbilityId::VIPER_STRIKE, hero)
        .until_effect(hero, EffectId::VIPER_STRIKE_SLOW);
    assert!(s.view(hero).is_broken());
    let m0 = s.checkpoint();
    s.hero(foe).damage_on(hero, 200, DamageKind::Pure);
    let direct_dmg: i32 = s
        .events_for(hero)
        .since(m0)
        .damaged(hero)
        .kind(DamageKind::Pure)
        .total();
    assert_eq!(direct_dmg, 200);
}

#[test]
fn spectral_dagger_unit_impact_consumes_linkens_without_lotus_reflection() {
    for (unit_target, linkens, lotus) in [
        (true, true, false),
        (true, false, true),
        (true, true, true),
        (false, true, true),
    ] {
        let (mut s, [hero, foe]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::SPECTRE)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::SPECTRAL_DAGGER, 4),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
            ])
            .build();
        s.disarm_all(&[hero, foe], secs(10.0));
        if linkens {
            s.hero(foe).item(ItemId::LINKENS_SPHERE);
        }

        let mark = s.checkpoint();
        if unit_target {
            s.hero(hero)
                .cast_on(AbilityId::SPECTRAL_DAGGER, foe)
                .until_cast();
        } else {
            let pos = s.view(foe).pos;
            s.hero(hero)
                .cast_on(AbilityId::SPECTRAL_DAGGER, pos)
                .until_cast();
        }
        // Linken's triggers on impact, not on cast.
        if linkens {
            assert_eq!(s.view(foe).item_cooldown(ItemId::LINKENS_SPHERE), secs(0.0));
        }
        if lotus {
            s.activate_lotus(foe);
        }
        s.advance(secs(1.5));

        let blocked = unit_target && linkens;
        if linkens {
            assert_eq!(
                s.view(foe).item_cooldown(ItemId::LINKENS_SPHERE) > secs(0.0),
                blocked
            );
        }
        assert_eq!(
            s.view(foe).has_effect(EffectId::SPECTRAL_DAGGER_TRACK),
            !blocked
        );
        let hits = s
            .events_for(hero)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPECTRAL_DAGGER))
            .count();
        assert_eq!(hits, usize::from(!blocked));
        // Even with Lotus active, Spectral Dagger does NOT reflect onto Spectre.
        assert!(!s.view(hero).has_effect(EffectId::SPECTRAL_DAGGER_TRACK));
    }
}

#[test]
fn spectre_spectral_dagger_path_benefits_spectre_illusions() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [spec, _axe]) = TestServer::arena_duel_at(HeroId::SPECTRE, HeroId::AXE, 1000);
    s.hero(spec)
        .learn(AbilityId::SPECTRAL_DAGGER, 4)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA);
    s.wait_until(secs(1.0), "Spectre illusions spawn", |s| {
        !s.illusions_of(spec).is_empty()
    });
    let ill = s.illusions_of(spec)[0];
    let (ill_pos, ms0) = {
        let u = s.unit_view(ill);
        (u.pos, u.move_speed)
    };
    s.hero(spec).cast_on(AbilityId::SPECTRAL_DAGGER, ill_pos);
    s.wait_until(secs(1.0), "illusion gains Spectral Dagger haste", |s| {
        s.unit_view(ill).has_effect(EffectId::SPECTRAL_DAGGER_HASTE)
    });
    assert!(s.unit_view(ill).move_speed > ms0);
}

#[test]
fn spectre_reality_has_invulnerable_travel_time() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::dist_units;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [spec, axe]) = TestServer::arena_duel_at(HeroId::SPECTRE, HeroId::AXE, 600);
    let far = east(ARENA_WEST, 600);
    s.hero(spec).level(6).learn(AbilityId::SHADOW_STEP, 1);
    s.hero(spec).cast_on(AbilityId::SHADOW_STEP, axe);
    s.wait_until(secs(1.0), "Shadow Step illusion spawns", |s| {
        !s.illusions_of(spec).is_empty()
    });
    s.hero(spec).cast_on(AbilityId::REALITY, far);
    s.advance(ms(35));
    let mid = s.view(spec);
    assert!(mid.has_status(StatusFlags::INVULNERABLE) && dist_units(mid.pos, far) > 200);
    s.advance(secs(0.25));
    let end = s.view(spec);
    assert!(!end.has_status(StatusFlags::INVULNERABLE) && dist_units(end.pos, far) <= 200);
}
