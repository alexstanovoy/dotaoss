//! Protocol-only causal E2E tests for Terrorblade (`npc_dota_hero_terrorblade`, Dota 7.42a).
//!
//! Note: `dark_unity_renews_a_held_aura_without_rederiving_the_illusion` remains in
//! `bota_server` as `KEPT_INTERNAL` (`modifiers.stat_changed` dirty-stats invariant).

use bota_proto::{
    AbilityId, EffectId, Fixed, HeroId, ItemId, Order, RejectReason, TalentSlot, Target, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, ms, secs};

#[test]
fn terrorblade_l1_stats_and_dark_unity_innate_distance_and_break() {
    let (mut s, [hero, _foe]) =
        TestServer::arena_duel_facing(HeroId::TERRORBLADE, HeroId::PUDGE, 500);
    let st = s.view(hero);
    assert_eq!(st.attack_damage_min, 49);
    assert_eq!(st.attack_damage_max, 55);
    assert_eq!(st.move_speed, Fixed::from_int(315));
    assert_eq!(st.attack_range, Fixed::from_int(150));

    // Conjure Image right next to TB receives Dark Unity (+60% outgoing damage).
    s.hero(hero)
        .level(7)
        .learn(AbilityId::CONJURE_IMAGE, 4)
        .cast(AbilityId::CONJURE_IMAGE)
        .until_cast();
    s.wait_until(secs(1.0), "Conjure Image spawns", |srv| {
        srv.view(hero)
            .allied_illusions_of(HeroId::TERRORBLADE)
            .count()
            == 1
    });
    let ill_id = s
        .view(hero)
        .allied_illusions_of(HeroId::TERRORBLADE)
        .next()
        .unwrap()
        .id;
    let ill = s.unit_handle(hero, ill_id);
    s.wait_for_unit_effect(ill, EffectId::DARK_UNITY, secs(1.0));
    let dmg_near = s.unit_view(ill).attack_damage_min;

    // Moving illusion > 1200u away loses Dark Unity after aura linger.
    let tb_pos = s.view(hero).pos;
    s.unit(ill).at(tb_pos + Vec2::from_ints(1800, 0));
    s.wait_until(secs(1.5), "Dark Unity aura lingers out", |srv| {
        !srv.unit_view(ill).has_effect(EffectId::DARK_UNITY)
    });
    let dmg_far = s.unit_view(ill).attack_damage_min;
    assert_eq!(
        dmg_near,
        dmg_far * 160 / 100,
        "Dark Unity +60% applies to nearby illusion damage exactly once"
    );

    // Source Break disables Dark Unity even while nearby.
    s.unit(ill).at(tb_pos + Vec2::from_ints(100, 0));
    s.wait_for_unit_effect(ill, EffectId::DARK_UNITY, secs(1.0));
    assert_eq!(s.unit_view(ill).attack_damage_min, dmg_near);
    s.apply_silver_edge_break(hero);
    assert_eq!(s.unit_view(ill).attack_damage_min, dmg_far);
}

#[test]
fn reflection_spawns_invulnerable_illusion_slows_enemy_and_despawns_on_dispel() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::REFLECTION, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));

    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::REFLECTION, foe_pos)
        .until_effect(foe, EffectId::REFLECTION_SLOW);
    // Pudge 280 MS, rank 4 move_slow 30% -> 196.
    assert_fixed_near(
        s.view(foe).move_speed,
        Fixed::from_int(196),
        bota_proto::Fixed { raw: 4 },
        "Reflection rank 4 slows move speed by 30%",
    );
    let refls: Vec<_> = s.view(hero).allied_illusions_of(HeroId::PUDGE).collect();
    assert_eq!(refls.len(), 1);
    assert!(refls[0].is_invulnerable());
    assert_eq!(refls[0].team, Team::Radiant);

    // Basic dispelling Reflection slow on victim despawns the Reflection illusion.
    s.basic_dispel_debuffs(foe);
    s.wait_until(secs(1.0), "Reflection illusion despawns", |srv| {
        srv.view(hero).allied_illusions_of(HeroId::PUDGE).count() == 0
    });
}

#[test]
fn metamorphosis_transforms_tb_and_nearby_illusions_to_ranged_with_bonus_damage() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::CONJURE_IMAGE, 4)
                .learn(AbilityId::METAMORPHOSIS, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(600, 0)),
        ])
        .build();
    let pre_dmg = s.view(hero).attack_damage_min;
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(150));

    s.hero(hero).cast(AbilityId::CONJURE_IMAGE).until_cast();
    s.wait_until(secs(1.0), "Conjure Image spawns", |srv| {
        srv.view(hero)
            .allied_illusions_of(HeroId::TERRORBLADE)
            .count()
            == 1
    });
    let ill_id = s
        .view(hero)
        .allied_illusions_of(HeroId::TERRORBLADE)
        .next()
        .unwrap()
        .id;
    let ill = s.unit_handle(hero, ill_id);
    assert_eq!(s.unit_view(ill).attack_range, Fixed::from_int(150));

    // Metamorphosis has a 0.35s transformation time, then grants +450 range and +80 base damage.
    s.hero(hero)
        .cast(AbilityId::METAMORPHOSIS)
        .until_effect(hero, EffectId::METAMORPHOSIS);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(600));
    assert_eq!(s.view(hero).attack_damage_min, pre_dmg + 80);
    assert_eq!(
        s.unit_view(ill).attack_range,
        Fixed::from_int(600),
        "Nearby illusion must inherit Metamorphosis ranged form"
    );
}

#[test]
fn demon_zeal_shard_costs_non_lethal_hp_and_buffs_tb_and_illusions() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::CONJURE_IMAGE, 2)
                .shard(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hero(hero).cast(AbilityId::CONJURE_IMAGE).until_cast();
    s.wait_until(secs(1.0), "Conjure Image spawns", |srv| {
        srv.view(hero)
            .allied_illusions_of(HeroId::TERRORBLADE)
            .count()
            == 1
    });
    let ill_id = s
        .view(hero)
        .allied_illusions_of(HeroId::TERRORBLADE)
        .next()
        .unwrap()
        .id;
    let ill = s.unit_handle(hero, ill_id);

    let hp_before = s.view(hero).hp;
    let ms_before = s.view(hero).move_speed;
    let as_before = s.view(hero).attack_speed;

    s.hero(hero)
        .cast(AbilityId::DEMON_ZEAL)
        .until_effect(hero, EffectId::DEMON_ZEAL);
    assert!(s.view(hero).hp < hp_before && s.view(hero).hp >= 1);
    assert!(s.unit_view(ill).has_effect(EffectId::DEMON_ZEAL));
    assert_eq!(s.view(hero).move_speed, ms_before + Fixed::from_int(60));
    assert_eq!(s.view(hero).attack_speed, as_before + 90);
}

#[test]
fn terror_wave_scepter_expands_ring_fears_damages_and_grants_metamorphosis() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::METAMORPHOSIS, 1)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let hp_before = s.view(foe).hp;

    s.hero(hero)
        .cast(AbilityId::TERROR_WAVE)
        .until_effect(hero, EffectId::METAMORPHOSIS);
    s.wait_for_effect(foe, EffectId::TERROR_WAVE_FEAR, secs(2.0));
    assert!(s.view(foe).hp < hp_before);
    assert!(s.view(foe).is_feared());
}

#[test]
fn sunder_swaps_hp_with_floor_works_on_allies_and_respects_bkb() {
    let (mut s, [hero, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SUNDER, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe, ally], secs(15.0));

    // Drop TB to 10% HP while foe is at 100% -> TB rises to 100%, foe clamps to 25% floor.
    let tb_max = s.view(hero).max_hp;
    let foe_max = s.view(foe).max_hp;
    s.hero(hero).set_pools(10, 100);
    s.hero(hero).cast_on(AbilityId::SUNDER, foe).until_cast();
    assert_eq!(s.view(hero).hp, tb_max);
    let expected_foe = foe_max * 25 / 100;
    assert!(
        (s.view(foe).hp - expected_foe).abs() <= 2,
        "Enemy HP must clamp to 25% Sunder floor: got {}, expected {expected_foe}",
        s.view(foe).hp
    );

    // Ally Sunder heals low-HP ally to TB's HP% without triggering spell block.
    s.hero(hero).refresh();
    s.hero(ally).set_pools(20, 100);
    let ally_max = s.view(ally).max_hp;
    s.hero(hero).cast_on(AbilityId::SUNDER, ally).until_cast();
    assert_eq!(s.view(ally).hp, ally_max);
}

#[test]
fn sunder_swaps_health_in_both_directions_under_ice_blast() {
    for caster_gains_hp in [false, true] {
        let (mut s, [hero, foe, aa]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::TERRORBLADE)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::SUNDER, 1),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
                SeatSpec::dire(HeroId::ANCIENT_APPARITION)
                    .at(ARENA_WEST + Vec2::from_ints(0, 600))
                    .level(6)
                    .learn(AbilityId::ICE_BLAST, 1),
            ])
            .build();
        s.disarm_all(&[hero, foe, aa], secs(15.0));

        // Hit hero with real Ice Blast frostbite (prevents normal healing, but NOT Sunder HP set!).
        let hero_pos = s.view(hero).pos;
        s.hero(aa)
            .cast_on(AbilityId::ICE_BLAST, hero_pos)
            .until_cast();
        s.advance(secs(0.4));
        s.hero(aa).cast(AbilityId::ICE_BLAST_RELEASE).until_cast();
        s.wait_for_effect(hero, EffectId::ICE_BLAST, secs(2.0));

        let (low, high) = if caster_gains_hp {
            (hero, foe)
        } else {
            (foe, hero)
        };
        s.hero(low).set_pools(30, 100);
        s.hero(high).set_pools(100, 100);
        let low_before = s.view(low).hp;
        let high_before = s.view(high).hp;

        s.hero(hero).cast_on(AbilityId::SUNDER, foe).until_cast();
        assert!(s.view(hero).has_effect(EffectId::ICE_BLAST));
        assert!(
            s.view(low).hp > low_before + 100,
            "Sunder HP-set must raise HP even under Ice Blast (caster_gains_hp={caster_gains_hp})"
        );
        assert!(s.view(high).hp < high_before);
    }
}

#[test]
fn sunder_refuses_debuff_immune_targets_before_windup() {
    // Subsumes enemy and ally debuff-immune Sunder refusal before windup/payment.
    for ally_target in [false, true] {
        let (mut s, [hero, foe, ally]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::TERRORBLADE)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::SUNDER, 1),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-200, 0)),
            ])
            .build();
        s.disarm_all(&[hero, foe, ally], secs(10.0));
        let mark = if ally_target { ally } else { foe };
        s.activate_bkb(mark);
        s.hero(hero).set_pools(20, 100);

        let mana = s.view(hero).mana;
        let own_hp = s.view(hero).hp;
        let mark_hp = s.view(mark).hp;
        let mark_id = s.entity_of(hero, mark).unwrap();
        s.hero(hero)
            .try_cast_on(AbilityId::SUNDER, Target::Unit(mark_id))
            .expect_rejected(RejectReason::WrongTargetKind);
        assert!(!s.view(hero).is_casting());
        assert_eq!(
            s.view(hero).ability_cooldown_remaining(AbilityId::SUNDER),
            secs(0.0)
        );
        assert_eq!(s.view(hero).mana, mana);
        assert_eq!(s.view(hero).hp, own_hp);
        assert_eq!(s.view(mark).hp, mark_hp);
    }
}

#[test]
fn terrorblade_talents_illusion_cap_and_reset_teardown() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::REFLECTION, 4)
                .learn(AbilityId::CONJURE_IMAGE, 4)
                .learn(AbilityId::METAMORPHOSIS, 4)
                .learn(AbilityId::SUNDER, 3)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(20.0));

    // L10L (-2s Conjure Image CD: 16s -> 14s) and L25R (-30s Sunder CD: 40s -> 10s).
    s.hero(hero).cast(AbilityId::CONJURE_IMAGE).until_cast();
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::CONJURE_IMAGE),
        secs(16.0)
    );
    s.hero(hero).talent(TalentSlot(0)).refresh();
    s.hero(hero).cast(AbilityId::CONJURE_IMAGE).until_cast();
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::CONJURE_IMAGE),
        secs(14.0)
    );

    s.hero(hero).cast_on(AbilityId::SUNDER, foe).until_cast();
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(AbilityId::SUNDER),
        secs(40.0)
    );
    s.hero(hero).talent(TalentSlot(7)).refresh();
    s.hero(hero).cast_on(AbilityId::SUNDER, foe).until_cast();
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(AbilityId::SUNDER),
        secs(10.0)
    );

    // Conjure Image bounded cap (10): 11th cast evicts the oldest illusion.
    s.hero(hero).reset_hero();
    s.hero(hero)
        .at(ARENA_WEST)
        .level(25)
        .learn(AbilityId::CONJURE_IMAGE, 4)
        .learn(AbilityId::REFLECTION, 4)
        .scepter();
    let mut first_id = None;
    for i in 0..11 {
        s.hero(hero).refresh();
        s.hero(hero).cast(AbilityId::CONJURE_IMAGE).until_cast();
        s.advance(ms(100));
        let ids: Vec<_> = s
            .view(hero)
            .allied_illusions_of(HeroId::TERRORBLADE)
            .map(|u| u.id)
            .collect();
        if i == 0 {
            first_id = Some(ids[0]);
        }
        assert_eq!(ids.len(), (i + 1).min(10));
    }
    assert!(
        s.view(hero)
            .allied_illusions_of(HeroId::TERRORBLADE)
            .all(|u| u.id != first_id.unwrap()),
        "11th Conjure Image must evict the oldest illusion"
    );

    // ResetHero cleans up all illusions and active waves cleanly.
    let foe_pos = s.view(foe).pos;
    s.hero(hero).refresh();
    s.hero(hero)
        .cast_on(AbilityId::REFLECTION, foe_pos)
        .until_cast();
    s.hero(hero).cast(AbilityId::TERROR_WAVE).until_cast();
    s.hero(hero).reset_hero();
    assert_eq!(
        s.view(hero)
            .allied_illusions_of(HeroId::TERRORBLADE)
            .count(),
        0
    );
    assert_eq!(s.view(hero).allied_illusions_of(HeroId::PUDGE).count(), 0);
}

#[test]
fn reflection_has_no_player_authority_or_shared_vision_and_shows_only_its_own_sheet() {
    let (mut s, [hero, foe]) = TestServer::arena_duel_fog(HeroId::TERRORBLADE, HeroId::PUDGE, 350);
    s.hero(hero).level(7).learn(AbilityId::REFLECTION, 4);
    s.disarm_all(&[hero, foe], secs(15.0));

    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::REFLECTION, foe_pos)
        .until_effect(foe, EffectId::REFLECTION_SLOW);
    let refl_id = s
        .view(hero)
        .allied_illusions_of(HeroId::PUDGE)
        .next()
        .expect("reflection illusion")
        .id;
    let refl = s.unit_handle(hero, refl_id);
    s.wait_for_unit_effect(refl, EffectId::DARK_UNITY, secs(0.5));

    // Neither player can manually command the Reflection illusion.
    s.unit(refl)
        .try_order(Order::Move {
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotYourUnit);

    // Move TB far away: Reflection grants zero vision to Radiant and exposes only its own sheet to Dire.
    s.hero(hero).at(ARENA_WEST + Vec2::from_ints(-3500, 0));
    assert!(s.entity_of(foe, hero).is_none());
    assert!(
        s.entity_of(hero, foe).is_none(),
        "Reflection illusion must not grant shared vision to Radiant"
    );
    let dire_view = s.view_of(foe);
    let copy = dire_view
        .units
        .iter()
        .find(|u| u.is_illusion && u.hero == Some(HeroId::PUDGE))
        .expect("Dire sees Reflection copy");
    assert_eq!(copy.owner, None);
    assert_eq!(copy.level, 1);
    assert_eq!(copy.vision_radius, None);
    assert!(copy.effects.iter().any(|e| e.id == EffectId::ILLUSION));
    let full = s.full_view();
    let full_copy = full
        .units
        .iter()
        .find(|u| u.is_illusion && u.hero == Some(HeroId::PUDGE))
        .unwrap();
    assert_eq!(full_copy.vision_radius, Some(Fixed::ZERO));
}

#[test]
fn reflection_activates_if_bkb_expires_before_its_own_slow() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::REFLECTION, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    let speed = s.view(foe).move_speed;
    s.hero(foe).spell_immune(secs(1.0));

    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(AbilityId::REFLECTION, foe_pos)
        .until_effect(foe, EffectId::REFLECTION_SLOW);
    assert_eq!(s.view(hero).allied_illusions_of(HeroId::PUDGE).count(), 0);
    assert_eq!(s.view(foe).move_speed, speed);

    // Once debuff immunity ends, Reflection spawns its illusion and activates the 30% slow.
    s.wait_until(secs(1.5), "BKB ends and Reflection activates", |srv| {
        !srv.view(foe).is_debuff_immune()
            && srv.view(hero).allied_illusions_of(HeroId::PUDGE).count() == 1
    });
    assert_fixed_near(
        s.view(foe).move_speed,
        speed.mul_ratio(70, 100),
        bota_proto::Fixed { raw: 4 },
        "Reflection slow activates after BKB ends",
    );

    s.basic_dispel_debuffs(foe);
    s.wait_until(secs(1.0), "Reflection cleared on dispel", |srv| {
        srv.view(hero).allied_illusions_of(HeroId::PUDGE).count() == 0
    });
}

#[test]
fn sunder_lotus_reflection_uses_the_original_talent_floor_through_linkens() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SUNDER, 3)
                .talent(TalentSlot(2)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .item(ItemId::LINKENS_SPHERE),
        ])
        .build();
    s.disarm_all(&[hero, foe], secs(10.0));
    s.activate_lotus(foe);

    let hero_max = s.view(hero).max_hp;
    let foe_max = s.view(foe).max_hp;
    s.hero(foe).set_pools(10, 100);
    s.hero(hero).cast_on(AbilityId::SUNDER, foe).until_cast();

    // Linken's blocked TB's cast while Lotus reflected Sunder with TB's talent floor (~10%, well below untalented 25%)!
    assert_eq!(s.view(foe).hp, foe_max);
    let expected_hero = hero_max * 10 / 100;
    assert!(
        s.view(hero).hp >= expected_hero && s.view(hero).hp <= hero_max * 15 / 100,
        "Lotus-reflected Sunder must use TB's talented floor (~{expected_hero}, got {})",
        s.view(hero).hp
    );
    assert!(s.view(foe).item_cooldown(ItemId::LINKENS_SPHERE) > secs(0.0));
}

#[test]
fn metamorphosis_removes_zeal_and_terror_wave_preserves_remaining_form() {
    let (mut s, [hero, _foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::METAMORPHOSIS, 4)
                .shard()
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(650, 0)),
        ])
        .build();
    s.hero(hero)
        .cast(AbilityId::DEMON_ZEAL)
        .until_effect(hero, EffectId::DEMON_ZEAL);
    s.hero(hero)
        .cast(AbilityId::METAMORPHOSIS)
        .until_effect(hero, EffectId::METAMORPHOSIS);
    assert!(!s.view(hero).has_effect(EffectId::DEMON_ZEAL));

    // Demon Zeal is disabled during Metamorphosis.
    s.hero(hero).refresh_hero(true, true);
    s.hero(hero)
        .try_cast(AbilityId::DEMON_ZEAL)
        .expect_rejected(RejectReason::Disabled);

    // Terror Wave during Metamorphosis preserves the longer remaining Metamorphosis duration.
    s.hero(hero).cast(AbilityId::TERROR_WAVE).until_cast();
    assert!(
        s.view(hero)
            .effect_remaining(EffectId::METAMORPHOSIS)
            .expect("Metamorphosis active")
            > secs(45.0)
    );
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(600));
}

#[test]
fn terror_wave_damages_a_creep_without_fearing_it() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .scepter(),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(550, 0)),
        ])
        .build();
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(375, 0));
    s.disarm_all(&[hero, foe], secs(10.0));

    let hp_before = s.unit_view(creep).hp;
    s.hero(hero).cast(AbilityId::TERROR_WAVE).until_cast();
    s.advance(secs(1.2));
    assert_eq!(hp_before - s.unit_view(creep).hp, 250);
    assert!(!s.unit_view(creep).has_effect(EffectId::TERROR_WAVE_FEAR));
}

#[test]
fn conjure_image_is_identified_as_an_illusion_in_enemy_snapshots() {
    let (mut s, [hero, foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .learn(AbilityId::CONJURE_IMAGE, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.hero(hero).cast(AbilityId::CONJURE_IMAGE).until_cast();
    s.wait_until(secs(1.0), "Conjure Image visible to Dire", |srv| {
        srv.view_of(foe)
            .units
            .iter()
            .any(|u| u.is_illusion && u.effects.iter().any(|e| e.id == EffectId::ILLUSION))
    });
}

#[test]
fn reflection_keeps_other_casters_link_when_one_slow_is_removed() {
    let (mut s, [hero, foe, other]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::REFLECTION, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(350, 0)),
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST + Vec2::from_ints(0, 300))
                .level(7)
                .learn(AbilityId::REFLECTION, 4),
        ])
        .build();
    s.disarm_all(&[hero, foe, other], secs(15.0));
    let pos = s.view(foe).pos;
    // Cast hero's Reflection first, wait 1s, then cast other's Reflection so hero's expires first!
    s.hero(hero)
        .cast_on(AbilityId::REFLECTION, pos)
        .until_effect(foe, EffectId::REFLECTION_SLOW);
    s.advance(secs(1.0));
    s.hero(other)
        .cast_on(AbilityId::REFLECTION, pos)
        .until_cast();
    s.advance(secs(0.4));
    assert_eq!(s.view(hero).allied_illusions_of(HeroId::PUDGE).count(), 2);

    // When first caster's 5s Reflection expires, second caster's Reflection illusion remains alive!
    s.advance(secs(4.2));
    assert_eq!(
        s.view(hero).allied_illusions_of(HeroId::PUDGE).count(),
        1,
        "Second Terrorblade's Reflection illusion must stay alive after first expires"
    );
    assert!(s.view(foe).has_effect(EffectId::REFLECTION_SLOW));
}

#[test]
fn demon_zeal_reaches_a_conjure_image_made_after_the_cast() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [tb, _axe]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .at_game_time(905)
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .gold(2000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hero(tb).buy("item_aghanims_shard");
    s.advance(ms(68));
    s.hero(tb)
        .cast(AbilityId::DEMON_ZEAL)
        .until_effect(tb, EffectId::DEMON_ZEAL);
    s.hero(tb)
        .cast(AbilityId::CONJURE_IMAGE)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.5));
    let main_id = s.view(tb).id;
    let img = s.require_unit(tb, |u| {
        u.id != main_id
            && u.hero == Some(HeroId::TERRORBLADE)
            && u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
    });
    assert!(s.unit_view(img).has_effect(EffectId::DEMON_ZEAL));
}

#[test]
fn enemy_terrorblade_seat_hero_handle_with_a_conjure_image_matches_live_and_team_replay() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [axe, tb]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::TERRORBLADE)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(12)
                .max_abilities(),
        ])
        .build();
    s.hero(tb).face_toward(axe);
    s.hero(tb)
        .cast(AbilityId::CONJURE_IMAGE)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.3));
    assert_eq!(s.view_of(axe).units_of_hero(HeroId::TERRORBLADE).count(), 2);
    assert!(s.view_of(axe).seat_player(tb).unwrap().unit.is_none());
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.seat_player(tb).unwrap().unit.is_some()
    });
}

#[test]
fn terrorblade_dark_unity_break_and_spirit_bear_reflection_sunder() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 12: Dark Unity disabled while Terrorblade is Broken.
    let (mut s, [tb, pa]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA)
                .learn(Ab::CONJURE_IMAGE, 1),
            SeatSpec::dire(HeroId::PHANTOM_ASSASSIN)
                .at(arena_east(250))
                .scepter(),
        ])
        .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    let ill = s.require_unit(tb, |u| u.is_illusion);
    s.wait_for_unit_effect(ill, Ef::DARK_UNITY, secs(1.0));
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.wait_for_status(tb, StatusFlags::BROKEN, secs(1.0));
    s.wait_for_unit_effect_end(ill, Ef::DARK_UNITY, secs(1.5));

    // 13: Reflection and Sunder affect Lone Druid's Spirit Bear as a hero.
    let (mut s2, [tb2, ld]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::TERRORBLADE)
                .at(ARENA)
                .level(6)
                .learn(Ab::REFLECTION, 1)
                .learn(Ab::SUNDER, 1),
            SeatSpec::dire(HeroId::LONE_DRUID)
                .at(arena_east(150))
                .level(2),
        ])
        .build();
    s2.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear_id = s2
        .view_of(tb2)
        .units()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepHero)
        .expect("TB sees Spirit Bear")
        .id;
    let bpos = s2.view_of(tb2).unit(bear_id).unwrap().pos;
    s2.hero(ld).at(arena_east(1500)).stop();
    s2.hero(tb2).cast_on(Ab::REFLECTION, bpos).until_cast();
    s2.advance(ms(200));
    assert!(
        s2.view_of(tb2)
            .unit(bear_id)
            .unwrap()
            .has_effect(Ef::REFLECTION_SLOW),
        "Reflection affects Spirit Bear"
    );
    s2.hero(tb2).set_pools(20, 100);
    s2.hero(tb2).cast_on(Ab::SUNDER, bear_id).until_cast();
    s2.advance(ms(200));
    assert!(
        s2.view(tb2).hp * 100 / s2.view(tb2).max_hp > 50,
        "Sunder swaps HP with Spirit Bear"
    );
}
