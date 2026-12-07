//! Protocol-only causal E2E tests for Terrorblade (`npc_dota_hero_terrorblade`, Dota 7.42a).
//!
//! Note: `dark_unity_renews_a_held_aura_without_rederiving_the_illusion` remains in
//! `bota_server` as `KEPT_INTERNAL` (`modifiers.stat_changed` dirty-stats invariant).

use crate::common::*;

use bota_proto::{Order, RejectReason, Target};

fn me() -> Seat {
    Seat::rad(Hero::TERRORBLADE)
}

fn conjure_one(s: &mut TestServer, tb: SeatHandle) -> UnitHandle {
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.wait_spawn(tb, "Conjure Image spawns", |u| {
        u.is_illusion && u.hero == Some(Hero::TERRORBLADE)
    })
}

#[test]
fn terrorblade_l1_stats_and_dark_unity_innate_distance_and_break() {
    let (mut s, [hero, _foe]) = duel(me(), pudge_at(500));
    let st = s.view(hero);
    assert_eq!((st.attack_damage_min, st.attack_damage_max), (49, 55));
    assert_eq!(st.move_speed, Fixed::from_int(315));
    assert_eq!(st.attack_range, Fixed::from_int(150));

    // Conjure Image right next to TB receives Dark Unity (+60% outgoing damage).
    s.hero(hero).level(7).learn(Ab::CONJURE_IMAGE, 4);
    let ill = conjure_one(&mut s, hero);
    s.wait_effect(ill, Ef::DARK_UNITY);
    let dmg_near = s.unit_view(ill).attack_damage_min;

    // Moving illusion > 1200u away loses Dark Unity after aura linger.
    let tb_pos = s.view(hero).pos;
    s.unit(ill).at(east(tb_pos, 1800));
    s.wait_for_effect_end(ill, Ef::DARK_UNITY, secs(1.5));
    let dmg_far = s.unit_view(ill).attack_damage_min;
    assert_eq!(dmg_near, dmg_far * 160 / 100);

    // Source Break disables Dark Unity even while nearby.
    s.unit(ill).at(east(tb_pos, 100));
    s.wait_effect(ill, Ef::DARK_UNITY);
    assert_eq!(s.unit_view(ill).attack_damage_min, dmg_near);
    s.break_passives(hero, secs(2.0));
    assert_eq!(s.unit_view(ill).attack_damage_min, dmg_far);
}

#[test]
fn reflection_spawns_invulnerable_illusion_slows_enemy_and_despawns_on_dispel() {
    let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::REFLECTION, 4), pudge_at(350));
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::REFLECTION, foe_pos)
        .until_effect(foe, Ef::REFLECTION_SLOW);
    // Pudge 280 MS, rank 4 move_slow 30% -> 196.
    assert_fixed_near(
        s.view(foe).move_speed,
        Fixed::from_int(196),
        Fixed { raw: 4 },
        "Reflection 30% slow",
    );
    let refls: Vec<_> = s.view(hero).allied_illusions_of(Hero::PUDGE).collect();
    assert_eq!(refls.len(), 1);
    assert!(refls[0].is_invulnerable() && refls[0].team == Team::Radiant);

    // Basic dispelling Reflection slow on victim despawns the Reflection illusion.
    s.dispel(foe, false, false);
    s.wait_until(secs(1.0), "Reflection illusion despawns", |s| {
        s.view(hero).allied_illusions_of(Hero::PUDGE).count() == 0
    });
}

#[test]
fn metamorphosis_transforms_tb_and_nearby_illusions_to_ranged_with_bonus_damage() {
    let (mut s, [hero, _foe]) = duel(
        me().level(7)
            .skills(&[(Ab::CONJURE_IMAGE, 4), (Ab::METAMORPHOSIS, 4)]),
        pudge_at(600),
    );
    let pre_dmg = s.view(hero).attack_damage_min;
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(150));

    let ill = conjure_one(&mut s, hero);
    assert_eq!(s.unit_view(ill).attack_range, Fixed::from_int(150));

    // Metamorphosis (0.35s transform) grants +450 range and +80 base damage to TB & nearby illusion.
    s.hero(hero)
        .cast(Ab::METAMORPHOSIS)
        .until_effect(hero, Ef::METAMORPHOSIS);
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(600));
    assert_eq!(s.view(hero).attack_damage_min, pre_dmg + 80);
    assert_eq!(s.unit_view(ill).attack_range, Fixed::from_int(600));
}

#[test]
fn demon_zeal_shard_costs_non_lethal_hp_and_buffs_tb_and_illusions() {
    let (mut s, [hero, _foe]) = duel(
        me().level(7).learn(Ab::CONJURE_IMAGE, 2).shard(),
        pudge_at(500),
    );
    let ill = conjure_one(&mut s, hero);
    let (hp0, ms0, as0) = (
        s.view(hero).hp,
        s.view(hero).move_speed,
        s.view(hero).attack_speed,
    );

    s.hero(hero)
        .cast(Ab::DEMON_ZEAL)
        .until_effect(hero, Ef::DEMON_ZEAL);
    assert!(s.view(hero).hp < hp0 && s.view(hero).hp >= 1);
    s.expect_effect(ill, Ef::DEMON_ZEAL);
    assert_eq!(s.view(hero).move_speed, ms0 + Fixed::from_int(60));
    assert_eq!(s.view(hero).attack_speed, as0 + 90);
}

#[test]
fn terror_wave_scepter_expands_ring_fears_damages_and_grants_metamorphosis() {
    let (mut s, [hero, foe]) = duel(
        me().level(7).learn(Ab::METAMORPHOSIS, 1).scepter(),
        pudge_at(450),
    );
    let hp0 = s.view(foe).hp;
    s.hero(hero)
        .cast(Ab::TERROR_WAVE)
        .until_effect(hero, Ef::METAMORPHOSIS);
    s.wait_for_effect(foe, Ef::TERROR_WAVE_FEAR, secs(2.0));
    assert!(s.view(foe).hp < hp0 && s.view(foe).is_feared());
}

#[test]
fn sunder_swaps_hp_with_floor_works_on_allies_and_respects_bkb() {
    let (mut s, [hero, foe, ally]) = arena_passive([
        me().level(18).learn(Ab::SUNDER, 3),
        pudge_at(300),
        Seat::rad(Hero::SVEN).east(-200),
    ]);

    // TB at 10%, foe at 100% -> TB rises to 100%, foe clamps to 25% floor.
    let (tb_max, foe_max) = (s.view(hero).max_hp, s.view(foe).max_hp);
    s.hero(hero)
        .set_pools(10, 100)
        .cast_on(Ab::SUNDER, foe)
        .until_cast();
    assert_eq!(s.view(hero).hp, tb_max);
    assert!((s.view(foe).hp - foe_max * 25 / 100).abs() <= 2);

    // Ally Sunder heals low-HP ally to TB's HP% without triggering spell block.
    s.hero(hero).refresh();
    s.hero(ally).set_pools(20, 100);
    let ally_max = s.view(ally).max_hp;
    s.hero(hero).cast_on(Ab::SUNDER, ally).until_cast();
    assert_eq!(s.view(ally).hp, ally_max);
}

#[test]
fn sunder_swaps_health_in_both_directions_under_ice_blast() {
    for caster_gains_hp in [false, true] {
        let (mut s, [hero, foe, aa]) = arena_passive([
            me().level(6).learn(Ab::SUNDER, 1),
            pudge_at(200),
            Seat::dire(Hero::ANCIENT_APPARITION)
                .offset(0, 600)
                .level(6)
                .learn(Ab::ICE_BLAST, 1),
        ]);

        // Hit hero with real Ice Blast frostbite (prevents normal healing, but NOT Sunder HP set).
        let hero_pos = s.view(hero).pos;
        s.hero(aa).cast_on(Ab::ICE_BLAST, hero_pos).until_cast();
        s.advance(secs(0.4));
        s.hero(aa)
            .cast(Ab::ICE_BLAST_RELEASE)
            .until_effect(hero, Ef::ICE_BLAST);

        let (low, high) = if caster_gains_hp {
            (hero, foe)
        } else {
            (foe, hero)
        };
        s.hero(low).set_pools(30, 100);
        s.hero(high).set_pools(100, 100);
        let (low0, high0) = (s.view(low).hp, s.view(high).hp);

        s.hero(hero).cast_on(Ab::SUNDER, foe).until_cast();
        s.expect_effect(hero, Ef::ICE_BLAST);
        assert!(s.view(low).hp > low0 + 100 && s.view(high).hp < high0);
    }
}

#[test]
fn sunder_refuses_debuff_immune_targets_before_windup() {
    for ally_target in [false, true] {
        let (mut s, [hero, foe, ally]) = arena_passive([
            me().level(6).learn(Ab::SUNDER, 1),
            pudge_at(250),
            Seat::rad(Hero::SVEN).east(-200),
        ]);
        let mark = if ally_target { ally } else { foe };
        s.activate_bkb(mark);
        s.hero(hero).set_pools(20, 100);

        let (mana, own_hp, mark_hp) = (s.view(hero).mana, s.view(hero).hp, s.view(mark).hp);
        let mark_id = s.entity_of(hero, mark).unwrap();
        s.hero(hero)
            .try_cast_on(Ab::SUNDER, Target::Unit(mark_id))
            .expect_rejected(RejectReason::WrongTargetKind);
        assert!(!s.view(hero).is_casting());
        assert_eq!(
            s.view(hero).ability_cooldown_remaining(Ab::SUNDER),
            secs(0.0)
        );
        assert_eq!(
            (s.view(hero).mana, s.view(hero).hp, s.view(mark).hp),
            (mana, own_hp, mark_hp)
        );
    }
}

#[test]
fn terrorblade_talents_illusion_cap_and_reset_teardown() {
    let (mut s, [hero, foe]) = duel(
        me().level(25)
            .skills(&[
                (Ab::REFLECTION, 4),
                (Ab::CONJURE_IMAGE, 4),
                (Ab::METAMORPHOSIS, 4),
                (Ab::SUNDER, 3),
            ])
            .scepter(),
        pudge_at(400),
    );

    // L10L (-2s Conjure Image CD: 16s -> 14s) and L25R (-30s Sunder CD: 40s -> 10s).
    s.hero(hero).cast(Ab::CONJURE_IMAGE).until_cast();
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::CONJURE_IMAGE),
        secs(16.0)
    );
    s.hero(hero)
        .talent(TalentSlot(0))
        .refresh()
        .cast(Ab::CONJURE_IMAGE)
        .until_cast();
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::CONJURE_IMAGE),
        secs(14.0)
    );

    s.hero(hero).cast_on(Ab::SUNDER, foe).until_cast();
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::SUNDER),
        secs(40.0)
    );
    s.hero(hero)
        .talent(TalentSlot(7))
        .refresh()
        .cast_on(Ab::SUNDER, foe)
        .until_cast();
    assert_eq!(
        s.view(hero).ability_cooldown_remaining(Ab::SUNDER),
        secs(10.0)
    );

    // Conjure Image bounded cap (10): 11th cast evicts the oldest illusion.
    s.hero(hero)
        .reset_hero()
        .at(ARENA_WEST)
        .level(25)
        .skills(&[(Ab::CONJURE_IMAGE, 4), (Ab::REFLECTION, 4)])
        .scepter();
    let mut first_id = None;
    for i in 0..11 {
        s.hero(hero).refresh().cast(Ab::CONJURE_IMAGE).until_cast();
        s.advance(ms(100));
        let ids: Vec<_> = s
            .view(hero)
            .allied_illusions_of(Hero::TERRORBLADE)
            .map(|u| u.id)
            .collect();
        if i == 0 {
            first_id = Some(ids[0]);
        }
        assert_eq!(ids.len(), (i + 1).min(10));
    }
    assert!(
        s.view(hero)
            .allied_illusions_of(Hero::TERRORBLADE)
            .all(|u| u.id != first_id.unwrap())
    );

    // ResetHero cleans up all illusions and active waves cleanly.
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .refresh()
        .cast_on(Ab::REFLECTION, foe_pos)
        .until_cast()
        .cast(Ab::TERROR_WAVE)
        .until_cast()
        .reset_hero();
    assert_eq!(
        s.view(hero).allied_illusions_of(Hero::TERRORBLADE).count(),
        0
    );
    assert_eq!(s.view(hero).allied_illusions_of(Hero::PUDGE).count(), 0);
}

#[test]
fn reflection_has_no_player_authority_or_shared_vision_and_shows_only_its_own_sheet() {
    let (mut s, [hero, foe]) =
        TestServer::arena([me().level(7).learn(Ab::REFLECTION, 4), pudge_at(350)])
            .with_fog()
            .with_spectator()
            .passive()
            .build();
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::REFLECTION, foe_pos)
        .until_effect(foe, Ef::REFLECTION_SLOW);
    let refl = s.wait_spawn(hero, "Reflection illusion", |u| {
        u.is_illusion && u.hero == Some(Hero::PUDGE)
    });
    s.wait_effect(refl, Ef::DARK_UNITY);

    // Neither player can manually command the Reflection illusion.
    s.unit(refl)
        .try_order(Order::Move {
            target: Target::None,
        })
        .expect_rejected(RejectReason::NotYourUnit);

    // Move TB far away: Reflection grants zero vision to Radiant and exposes only its own sheet to Dire.
    s.hero(hero).at(arena_east(-3500));
    assert!(s.entity_of(foe, hero).is_none() && s.entity_of(hero, foe).is_none());
    let dire_view = s.view_of(foe);
    let copy = dire_view
        .units
        .iter()
        .find(|u| u.is_illusion && u.hero == Some(Hero::PUDGE))
        .expect("Dire sees Reflection copy");
    assert_eq!(
        (copy.owner, copy.level, copy.vision_radius),
        (None, 1, None)
    );
    assert!(copy.effects.iter().any(|e| e.id == Ef::ILLUSION));
    let full = s.full_view();
    let full_copy = full
        .units
        .iter()
        .find(|u| u.is_illusion && u.hero == Some(Hero::PUDGE))
        .unwrap();
    assert_eq!(full_copy.vision_radius, Some(Fixed::ZERO));
}

#[test]
fn reflection_activates_if_bkb_expires_before_its_own_slow() {
    let (mut s, [hero, foe]) = duel(me().level(7).learn(Ab::REFLECTION, 4), pudge_at(350));
    let speed = s.view(foe).move_speed;
    s.hero(foe).spell_immune(secs(1.0));
    let foe_pos = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::REFLECTION, foe_pos)
        .until_effect(foe, Ef::REFLECTION_SLOW);
    assert_eq!(s.view(hero).allied_illusions_of(Hero::PUDGE).count(), 0);
    assert_eq!(s.view(foe).move_speed, speed);

    // Once debuff immunity ends, Reflection spawns its illusion and activates the 30% slow.
    s.wait_until(secs(1.5), "BKB ends and Reflection activates", |s| {
        !s.view(foe).is_debuff_immune()
            && s.view(hero).allied_illusions_of(Hero::PUDGE).count() == 1
    });
    assert_fixed_near(
        s.view(foe).move_speed,
        speed.mul_ratio(70, 100),
        Fixed { raw: 4 },
        "Reflection slow activates after BKB",
    );

    s.dispel(foe, false, false);
    s.wait_until(secs(1.0), "Reflection cleared on dispel", |s| {
        s.view(hero).allied_illusions_of(Hero::PUDGE).count() == 0
    });
}

#[test]
fn sunder_lotus_reflection_uses_the_original_talent_floor_through_linkens() {
    let (mut s, [hero, foe]) = duel(
        me().level(18).learn(Ab::SUNDER, 3).talent(TalentSlot(2)),
        pudge_at(300).item(Item::LINKENS_SPHERE),
    );
    s.activate_lotus(foe);
    let (hero_max, foe_max) = (s.view(hero).max_hp, s.view(foe).max_hp);
    s.hero(foe).set_pools(10, 100);
    s.hero(hero).cast_on(Ab::SUNDER, foe).until_cast();

    // Linken's blocked TB's cast while Lotus reflected Sunder with TB's talent floor (~10%).
    assert_eq!(s.view(foe).hp, foe_max);
    assert!((hero_max * 10 / 100..=hero_max * 15 / 100).contains(&s.view(hero).hp));
    assert!(s.view(foe).item_cooldown(Item::LINKENS_SPHERE) > secs(0.0));
}

#[test]
fn metamorphosis_removes_zeal_and_terror_wave_preserves_remaining_form() {
    let (mut s, [hero, _foe]) = duel(
        me().level(7).learn(Ab::METAMORPHOSIS, 4).shard().scepter(),
        pudge_at(650),
    );
    s.hero(hero)
        .cast(Ab::DEMON_ZEAL)
        .until_effect(hero, Ef::DEMON_ZEAL);
    s.hero(hero)
        .cast(Ab::METAMORPHOSIS)
        .until_effect(hero, Ef::METAMORPHOSIS);
    s.expect_no_effect(hero, Ef::DEMON_ZEAL);

    // Demon Zeal is disabled during Metamorphosis.
    s.hero(hero).refresh_hero(true, true);
    s.hero(hero)
        .try_cast(Ab::DEMON_ZEAL)
        .expect_rejected(RejectReason::Disabled);

    // Terror Wave during Metamorphosis preserves the longer remaining Metamorphosis duration.
    s.hero(hero).cast(Ab::TERROR_WAVE).until_cast();
    assert!(s.view(hero).effect_remaining(Ef::METAMORPHOSIS).unwrap() > secs(45.0));
    assert_eq!(s.view(hero).attack_range, Fixed::from_int(600));
}

#[test]
fn terror_wave_damages_a_creep_without_fearing_it() {
    let (mut s, [hero, foe]) = duel(me().scepter(), pudge_at(550));
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(375));
    let hp0 = s.unit_view(creep).hp;
    s.hero(hero).cast(Ab::TERROR_WAVE).until_damage_on(creep);
    assert_eq!(hp0 - s.unit_view(creep).hp, 250);
    s.expect_no_effect(creep, Ef::TERROR_WAVE_FEAR);
}

#[test]
fn conjure_image_is_identified_as_an_illusion_in_enemy_snapshots() {
    let (mut s, [hero, foe]) = duel(me().learn(Ab::CONJURE_IMAGE, 1), pudge_at(400));
    s.hero(hero).cast(Ab::CONJURE_IMAGE).until_cast();
    s.wait_until(secs(1.0), "Conjure Image visible to Dire", |s| {
        s.view_of(foe)
            .units()
            .any(|u| u.is_illusion && u.has_effect(Ef::ILLUSION))
    });
}

#[test]
fn reflection_keeps_other_casters_link_when_one_slow_is_removed() {
    let (mut s, [hero, foe, other]) = arena_passive([
        me().level(7).learn(Ab::REFLECTION, 4),
        pudge_at(350),
        me().offset(0, 300).level(7).learn(Ab::REFLECTION, 4),
    ]);
    let pos = s.view(foe).pos;
    // Cast hero's Reflection first, wait 1s, then cast other's so hero's expires first.
    s.hero(hero)
        .cast_on(Ab::REFLECTION, pos)
        .until_effect(foe, Ef::REFLECTION_SLOW);
    s.advance(secs(1.0));
    s.hero(other).cast_on(Ab::REFLECTION, pos).until_cast();
    s.wait_until(secs(1.0), "2 Reflection illusions", |s| {
        s.view(hero).allied_illusions_of(Hero::PUDGE).count() == 2
    });

    // When first caster's 5s Reflection expires, second caster's Reflection illusion stays alive.
    s.advance(secs(4.2));
    assert_eq!(s.view(hero).allied_illusions_of(Hero::PUDGE).count(), 1);
    s.expect_effect(foe, Ef::REFLECTION_SLOW);
}

#[test]
fn demon_zeal_reaches_a_conjure_image_made_after_the_cast() {
    let (mut s, [tb, _axe]) =
        TestServer::arena([me().level(30).max_abilities().gold(2000), axe_at(3000)])
            .wtf(true)
            .at_game_time(905)
            .build();
    s.hero(tb).buy("item_aghanims_shard");
    s.wait_until(secs(1.0), "Shard grants Demon Zeal", |s| {
        s.view(tb).try_ability(Ab::DEMON_ZEAL).is_some()
    });
    s.hero(tb)
        .cast(Ab::DEMON_ZEAL)
        .until_effect(tb, Ef::DEMON_ZEAL);
    let img = conjure_one(&mut s, tb);
    s.wait_effect(img, Ef::DEMON_ZEAL);
}

#[test]
fn enemy_terrorblade_seat_hero_handle_with_a_conjure_image_matches_live_and_team_replay() {
    let (mut s, [axe, tb]) = TestServer::arena([
        Seat::rad(Hero::AXE),
        dire(Hero::TERRORBLADE, 400).level(12).max_abilities(),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    s.hero(tb)
        .face_toward(axe)
        .cast(Ab::CONJURE_IMAGE)
        .until_cast();
    s.wait_until(secs(1.0), "Axe sees 2 Terrorblades", |s| {
        s.view_of(axe).units_of_hero(Hero::TERRORBLADE).count() == 2
    });
    assert!(s.view_of(axe).seat_player(tb).unwrap().unit.is_none());
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.seat_player(tb).unwrap().unit.is_some()
    });
}

#[test]
fn terrorblade_dark_unity_break_and_spirit_bear_reflection_sunder() {
    // 1. Dark Unity disabled while Terrorblade is Broken by PA Fan of Knives.
    let (mut s, [tb, pa]) = arena_of([
        me().learn(Ab::CONJURE_IMAGE, 1),
        dire(Hero::PHANTOM_ASSASSIN, 250).scepter(),
    ]);
    let ill = conjure_one(&mut s, tb);
    s.wait_effect(ill, Ef::DARK_UNITY);
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.wait_status(tb, Sf::BROKEN);
    s.wait_for_effect_end(ill, Ef::DARK_UNITY, secs(1.5));

    // 2. Reflection and Sunder affect Lone Druid's Spirit Bear as a hero.
    let (mut s2, [tb2, ld]) = arena_of([
        me().level(6)
            .skills(&[(Ab::REFLECTION, 1), (Ab::SUNDER, 1)]),
        dire(Hero::LONE_DRUID, 150).level(2),
    ]);
    s2.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s2.wait_spawn(tb2, "Spirit Bear visible to TB", |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    let bpos = s2.unit_view(bear).pos;
    s2.hero(ld).at(arena_east(1500)).stop();
    s2.hero(tb2)
        .cast_on(Ab::REFLECTION, bpos)
        .until_effect(bear, Ef::REFLECTION_SLOW);

    s2.hero(tb2)
        .set_pools(20, 100)
        .cast_on(Ab::SUNDER, bear)
        .until_cast();
    s2.wait_until(secs(0.5), "Sunder swaps HP with Spirit Bear", |s| {
        s.view(tb2).hp * 100 / s.view(tb2).max_hp > 50
    });
}
