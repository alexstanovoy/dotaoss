//! Shadow Demon (`npc_dota_hero_shadow_demon`) Dota 7.42 behavioral E2E tests.

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    RejectReason, StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{ScenarioBuilder, SeatSpec, ms, secs};

const HOME: Vec2 = Vec2::from_ints(8000, 5200);

#[test]
fn shadow_demon_l1_stats_and_menace_innate_scaling_and_break() {
    let (mut s, [sd, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON).at(HOME),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(400, 0))
                .level(15),
        ])
        .build();
    let v = s.view(sd);
    assert_eq!(v.attributes.strength, Fixed::from_int(23));
    assert_eq!(v.attributes.agility, Fixed::from_int(18));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(22));
    assert_eq!(v.attack_damage, 53);
    assert_eq!(v.move_speed, Fixed::from_int(290));
    assert_eq!(v.attack_range, Fixed::from_int(500));

    s.hero(sd).item("item_dagon");
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    let m0 = s.checkpoint();
    s.hero(sd).use_item_on("item_dagon", foe).until_cast();
    let base_dagon = s.events_for(foe).since(m0).damaged(foe).total();

    let m_atk = s.checkpoint();
    s.hero(sd).attack(foe);
    s.wait_until(secs(4.0), "2 attacks apply Menace stacks", |s| {
        s.events_for(foe).since(m_atk).damaged(foe).count() >= 2
            && s.view(foe).has_effect(Ef::SHADOW_DEMON_MENACE)
    });
    s.hero(sd).stop();
    let stacks_before_break = s
        .view(foe)
        .effect_stacks(Ef::SHADOW_DEMON_MENACE)
        .unwrap_or(0);
    assert!(stacks_before_break >= 2);
    s.hero(sd).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(sd).use_item_on("item_dagon", foe).until_cast();
    let amped_dagon = s.events_for(foe).since(m1).damaged(foe).total();
    assert!(
        amped_dagon > base_dagon,
        "Menace amplifies incoming damage ({amped_dagon} > {base_dagon})"
    );

    // Break prevents new Menace stacks on attacks.
    s.apply_pure_break(sd);
    let m_brk = s.checkpoint();
    s.hero(sd).attack(foe);
    s.wait_until(secs(2.5), "broken SD lands attack", |s| {
        s.events_for(foe).since(m_brk).damaged(foe).count() >= 1
    });
    s.hero(sd).stop();
    let stacks_after_break = s
        .view(foe)
        .effect_stacks(Ef::SHADOW_DEMON_MENACE)
        .unwrap_or(0);
    assert_eq!(
        stacks_after_break, stacks_before_break,
        "Break prevents further Menace stacks"
    );
}

#[test]
fn disruption_banishes_hides_and_spawns_two_scaled_illusions_across_ranks() {
    for (level, bonus) in [(1, 15), (2, 30), (3, 45), (4, 60)] {
        let (mut s, [sd, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(false)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_DEMON)
                    .at(HOME)
                    .level(7)
                    .learn(Ab::DISRUPTION, level),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(HOME + Vec2::from_ints(400, 0))
                    .level(1),
            ])
            .build();
        s.hero(sd).control(sd, ControlKind::Disarm, secs(10.0));
        s.hero(foe).control(foe, ControlKind::Disarm, secs(10.0));
        let foe_dmg = s.view(foe).attack_damage;

        s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
        assert!(s.view(foe).has_effect(Ef::SHADOW_DEMON_DISRUPTION));
        assert!(s.view(foe).has_status(StatusFlags::INVULNERABLE));
        assert!(
            s.view_of(sd).units().all(|u| u.hero != Some(HeroId::PUDGE)),
            "Disruption hides banished enemy from Radiant view"
        );

        s.wait_until(secs(3.5), "Disruption ends and spawns 2 illusions", |s| {
            !s.view(foe).has_effect(Ef::SHADOW_DEMON_DISRUPTION)
                && s.view_of(sd)
                    .units()
                    .filter(|u| u.team == Team::Radiant && u.is_illusion)
                    .count()
                    == 2
        });
        let ills: Vec<_> = s
            .view_of(sd)
            .units()
            .filter(|u| u.team == Team::Radiant && u.is_illusion)
            .collect();
        assert_eq!(ills.len(), 2);
        for ill in ills {
            assert!(
                !ill.has_effect(Ef::SHADOW_DEMON_DISRUPTION),
                "Disruption illusion does not wear SHADOW_DEMON_DISRUPTION"
            );
            assert_eq!(
                ill.attack_damage,
                foe_dmg + bonus,
                "Disruption rank {level} illusion bonus damage +{bonus}"
            );
        }
    }
}

#[test]
fn disruption_waits_for_bkb_ignores_status_resist_and_disrupted_enemy_takes_poison_and_purge() {
    let (mut s, [sd, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME)
                .level(6)
                .learn(Ab::DISRUPTION, 1),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(10)
                .item("item_black_king_bar")
                .item("item_sange"),
        ])
        .build();
    s.hero(sd).control(sd, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(secs(8.3));
    assert!(s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE));

    s.hero(sd).cast_on(Ab::DISRUPTION, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::SHADOW_DEMON_DISRUPTION));
    assert!(
        !s.view(foe).has_status(StatusFlags::INVULNERABLE),
        "not banished while BKB still active"
    );
    s.wait_until(secs(1.2), "banishes once BKB expires", |s| {
        !s.view(foe).has_status(StatusFlags::DEBUFF_IMMUNE)
            && s.view(foe).has_status(StatusFlags::INVULNERABLE)
    });
    s.advance(secs(1.7));
    assert!(
        s.view(foe).has_status(StatusFlags::INVULNERABLE),
        "Disruption banish ignores Status Resistance"
    );
    s.wait_until(secs(1.0), "Disruption ends and spawns 2 illusions", |s| {
        !s.view(foe).has_status(StatusFlags::INVULNERABLE)
            && s.view_of(sd)
                .units()
                .filter(|u| u.team == Team::Radiant && u.is_illusion)
                .count()
                == 2
    });

    // 2. Disrupted enemy still takes Shadow Poison + Release and can be Demonic Purged even in fog mode!
    let (mut sf, [sdf, foef]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME)
                .level(18)
                .learn(Ab::DISRUPTION, 4)
                .learn(Ab::DISSEMINATE, 4)
                .learn(Ab::SHADOW_POISON, 4)
                .learn(Ab::DEMONIC_PURGE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(15),
        ])
        .build();
    sf.hero(sdf).control(sdf, ControlKind::Disarm, secs(10.0));
    sf.hero(foef).control(foef, ControlKind::Disarm, secs(10.0));
    let foe_pos = sf.view(foef).pos;
    let foe_id_for_sd = sf
        .view_of(sdf)
        .units()
        .find(|u| u.hero == Some(HeroId::PUDGE))
        .expect("SD sees Pudge")
        .id;
    let hp0 = sf.view(foef).hp;

    sf.hero(sdf)
        .cast_on(Ab::DISRUPTION, foe_id_for_sd)
        .until_cast();
    assert!(sf.view(foef).has_status(StatusFlags::INVULNERABLE));
    sf.hero(sdf)
        .cast_on(Ab::SHADOW_POISON, foe_pos)
        .until_cast();
    sf.wait_until(secs(1.0), "Shadow Poison hits disrupted foe", |s| {
        s.view(foef).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON) && s.view(foef).hp < hp0
    });
    sf.hero(sdf).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    sf.advance(ms(100));
    assert!(!sf.view(foef).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON));
    assert!(sf.view(foef).hp < hp0 - 65);
    assert!(sf.view(foef).has_status(StatusFlags::INVULNERABLE));
    sf.hero(sdf)
        .cast_on(Ab::DEMONIC_PURGE, foe_id_for_sd)
        .until_cast();
    assert!(sf.view(foef).has_effect(Ef::SHADOW_DEMON_PURGE_SLOW));
}

#[test]
fn disseminate_shares_damage_respects_bkb_ignores_reflection_and_hp_removal() {
    let (mut s, [sd, foe, ally]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME)
                .level(7)
                .learn(Ab::DISSEMINATE, 4)
                .item("item_dagon"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(400, 0))
                .level(15)
                .item("item_black_king_bar")
                .item("item_blade_mail"),
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(320, 0))
                .level(15)
                .item("item_armlet")
                .item("item_dagon"),
        ])
        .build();
    for seat in [sd, foe, ally] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(15.0));
    }
    let creep = s.spawn_demo_neutral_at(
        sd,
        NeutralKind::CentaurKhan,
        HOME + Vec2::from_ints(480, 160),
    );
    s.hero(sd).stun(creep, secs(15.0));

    // 1. Disseminate on enemy shares 40% pre-mitigation damage to nearby enemy without looping.
    s.hero(sd)
        .cast_on(Ab::DISSEMINATE, foe)
        .until_effect(foe, Ef::SHADOW_DEMON_DISSEMINATE);
    let m0 = s.checkpoint();
    s.hero(sd).use_item_on("item_dagon", foe).until_cast();
    s.advance(ms(100));
    let shared_creep = s
        .events_for(sd)
        .since(m0)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(Ab::DISSEMINATE))
        .total();
    assert_eq!(shared_creep, 160, "L4 Disseminate shares 40% of 400 = 160");

    // 2. Disseminate on ally ignores HP removal (Armlet) and reflected damage (Blade Mail),
    //    shares ordinary damage to nearby creep, and is blocked on BKB'd enemy hero.
    s.hero(sd).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).use_item("item_blade_mail").until_cast();
    s.hero(sd)
        .cast_on(Ab::DISSEMINATE, ally)
        .until_effect(ally, Ef::SHADOW_DEMON_DISSEMINATE);
    let m_ign = s.checkpoint();
    s.hero(ally).use_item("item_armlet").until_cast();
    s.hero(ally).use_item_on("item_dagon", foe).until_cast();
    s.advance(ms(400));
    assert_eq!(
        s.events_for(sd)
            .since(m_ign)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(Ab::DISSEMINATE))
            .count(),
        0,
        "Disseminate ignores HP removal (Armlet) and reflected damage (Blade Mail)"
    );
    let m_ord = s.checkpoint();
    s.hero(ally).damage(100, DamageKind::Pure);
    s.advance(ms(100));
    let shared_ord = s
        .events_for(sd)
        .since(m_ord)
        .damaged_unit(creep.id())
        .by(Inflictor::Ability(Ab::DISSEMINATE))
        .total();
    assert_eq!(shared_ord, 40, "ordinary damage shares 40% to creep");
    assert_eq!(
        s.events_for(foe)
            .since(m_ord)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::DISSEMINATE))
            .count(),
        0,
        "Disseminate shared damage does not pierce BKB"
    );
}

#[test]
fn shadow_poison_exponential_burst_spell_amp_wave_vision_and_multi_caster_isolation() {
    let (mut s, [sd, foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME)
                .level(18)
                .learn(Ab::SHADOW_POISON, 4)
                .learn(Ab::DEMONIC_PURGE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(15),
        ])
        .build();
    s.hero(sd).control(sd, ControlKind::Disarm, secs(15.0));
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
    let foe_pos = s.view(foe).pos;
    for _ in 0..3 {
        s.hero(sd).refresh_hero(true, true);
        s.hero(sd).cast_on(Ab::SHADOW_POISON, foe_pos).until_cast();
        s.advance(ms(500));
    }
    assert!(s.view(foe).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON));
    let m_rel = s.checkpoint();
    s.hero(sd).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    s.advance(ms(100));
    assert!(!s.view(foe).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON));
    let burst3 = s
        .events_for(foe)
        .since(m_rel)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SHADOW_POISON))
        .total();
    assert!(
        (165..=185).contains(&burst3),
        "3-stack L4 Poison burst ~175 after MR, got {burst3}"
    );

    // Compare 1-stack release with vs without Kaya to verify spell amplification.
    s.hero(sd).refresh_hero(true, true);
    s.hero(sd).cast_on(Ab::SHADOW_POISON, foe_pos).until_cast();
    s.advance(ms(500));
    let m_no_kaya = s.checkpoint();
    s.hero(sd).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    s.advance(ms(100));
    let dmg_no_kaya = s
        .events_for(foe)
        .since(m_no_kaya)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SHADOW_POISON))
        .total();
    s.hero(sd).item("item_kaya").refresh_hero(true, true);
    s.hero(sd).cast_on(Ab::SHADOW_POISON, foe_pos).until_cast();
    s.advance(ms(500));
    let m_kaya = s.checkpoint();
    s.hero(sd).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    s.advance(ms(100));
    let dmg_kaya = s
        .events_for(foe)
        .since(m_kaya)
        .damaged(foe)
        .by(Inflictor::Ability(Ab::SHADOW_POISON))
        .total();
    assert!(
        dmg_kaya > dmg_no_kaya,
        "Kaya amplifies Shadow Poison Release ({dmg_kaya} > {dmg_no_kaya})"
    );

    // 2. Shadow Poison wave grants moving vision ONLY to caster's team (real Team::Neutral camp creep).
    let (mut sv, [sdv, foev]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .night()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME)
                .level(6)
                .learn(Ab::SHADOW_POISON, 1),
            SeatSpec::dire(HeroId::PUDGE).at(HOME + Vec2::from_ints(-1350, 0)),
        ])
        .build();
    let (_witness, witness_pos) = sv.spawn_camp_neutral(sdv, NeutralKind::Kobold);
    // Pick an open casting spot ~1100u away from the Kobold camp (beyond 800u night vision, within 1500u wave travel).
    let cast_from = [
        Vec2::from_ints(-1100, 0),
        Vec2::from_ints(1100, 0),
        Vec2::from_ints(0, -1100),
        Vec2::from_ints(0, 1100),
        Vec2::from_ints(-950, -500),
        Vec2::from_ints(950, 500),
    ]
    .into_iter()
    .find_map(|off| {
        let cand = witness_pos + off;
        let ord = sv.issue(
            sdv,
            bota_client_core::IssuedOrder::hero(bota_proto::Order::Cheat {
                cheat: bota_proto::Cheat::Teleport { at: cand },
            }),
        );
        let rej = sv.step_orders_raw(&[&[ord], &[]]);
        (rej[0].is_empty() && sv.view(sdv).pos.within(cand, Fixed::from_int(80)))
            .then_some(sv.view(sdv).pos)
    })
    .expect("open night-fog cast position ~1100u from Kobold camp");
    sv.hero(sdv).stop();
    sv.hero(foev).at(HOME).stop();
    sv.advance(ms(200));
    let sees_witness = |s: &bota_testkit::TestServer, seat| {
        s.view_of(seat).units().any(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(witness_pos, Fixed::from_int(300))
        })
    };
    assert!(
        !sees_witness(&sv, sdv),
        "witness hidden in fog before Shadow Poison wave (from={cast_from:?}, witness={witness_pos:?})"
    );
    sv.hero(sdv)
        .cast_on(Ab::SHADOW_POISON, witness_pos)
        .until_cast();
    sv.wait_until(
        secs(2.0),
        "Shadow Poison wave reveals witness to Radiant",
        |s| sees_witness(s, sdv),
    );
    assert!(
        !sees_witness(&sv, foev),
        "Dire does not share Radiant Shadow Poison vision"
    );
    sv.advance(secs(1.5));
    assert!(!sees_witness(&sv, sdv), "vision fades after wave passes");

    // 3. Multi-caster Shadow Poison isolation: SD1 release keeps SD2's stacks; ResetHero clears SD2's stacks.
    let (mut sm, [sd1, sd2, foem]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME)
                .level(7)
                .learn(Ab::SHADOW_POISON, 4),
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME + Vec2::from_ints(0, 130))
                .level(7)
                .learn(Ab::SHADOW_POISON, 4),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(400, 0))
                .level(15),
        ])
        .build();
    for seat in [sd1, sd2, foem] {
        sm.hero(seat).control(seat, ControlKind::Disarm, secs(10.0));
    }
    let fpos = sm.view(foem).pos;
    sm.hero(sd1).cast_on(Ab::SHADOW_POISON, fpos).until_cast();
    sm.hero(sd2).cast_on(Ab::SHADOW_POISON, fpos).until_cast();
    sm.advance(ms(500));
    assert!(sm.view(foem).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON));
    sm.hero(sd1).cast(Ab::SHADOW_POISON_RELEASE).until_cast();
    sm.advance(ms(100));
    assert!(
        sm.view(foem).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON),
        "SD2's Shadow Poison stack remains after SD1 releases"
    );
    sm.hero(sd2).reset_hero();
    sm.advance(ms(100));
    assert!(
        !sm.view(foem).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON),
        "SD2 teardown clears SD2's Shadow Poison stacks"
    );
}

#[test]
fn demonic_purge_bkb_scepter_break_cleanse_holy_locket_talents_and_allied_linkens_lotus() {
    let (mut s, [sd, foe, ally]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME)
                .level(25)
                .learn(Ab::DISRUPTION, 4)
                .learn(Ab::DISSEMINATE, 4)
                .learn(Ab::SHADOW_POISON, 4)
                .learn(Ab::DEMONIC_PURGE, 3)
                .scepter()
                .shard()
                .talent("special_bonus_unique_shadow_demon_9")
                .talent("special_bonus_unique_shadow_demon_purge_poison")
                .item("item_holy_locket"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(HOME + Vec2::from_ints(350, 0))
                .level(20)
                .item("item_black_king_bar"),
            SeatSpec::radiant(HeroId::AXE)
                .at(HOME + Vec2::from_ints(150, 0))
                .level(10)
                .item("item_sphere")
                .item("item_lotus_orb"),
        ])
        .build();
    for seat in [sd, foe, ally] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(20.0));
    }

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let hp0 = s.view(foe).hp;
    let m_purge = s.checkpoint();
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
    assert!(s.view(foe).has_effect(Ef::SHADOW_DEMON_PURGE_SLOW));
    assert!(
        s.view(foe).has_status(StatusFlags::BROKEN),
        "Scepter Demonic Purge breaks through BKB"
    );
    assert_eq!(s.view(sd).ability(Ab::DEMONIC_PURGE).charges, 1);
    s.advance(secs(1.2));
    assert!(
        s.view(foe).has_effect(Ef::SHADOW_DEMON_SHADOW_POISON),
        "L25R Purge Poison talent applies Shadow Poison stacks during Purge"
    );
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, foe).until_cast();
    assert_eq!(s.view(sd).ability(Ab::DEMONIC_PURGE).charges, 0);
    s.hero(sd)
        .try_cast_on(Ab::DEMONIC_PURGE, foe)
        .expect_rejected(RejectReason::OnCooldown);
    s.advance(secs(5.5));
    assert!(
        s.view(foe).hp < hp0,
        "Demonic Purge deals end magical burst"
    );
    assert!(
        s.events_for(foe)
            .since(m_purge)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::DEMONIC_PURGE))
            .any()
    );

    // 2. Demonic Cleanse (Shard) rejects enemies, uses standalone cooldown, basic-dispels ally,
    //    and heals 425 * 1.10 = 467 with caster's Holy Locket!
    s.hero(sd)
        .try_cast_on(Ab::DEMONIC_CLEANSE, foe)
        .expect_rejected(RejectReason::WrongTargetKind);
    s.hero(ally).set_pools(15, 100);
    s.hero(ally)
        .use_item_on("item_lotus_orb", ally)
        .until_cast();
    let m_cleanse = s.checkpoint();
    s.hero(sd).cast_on(Ab::DEMONIC_CLEANSE, ally).until_cast();
    assert!(s.view(ally).has_effect(Ef::SHADOW_DEMON_DEMONIC_CLEANSE));
    s.hero(sd).cast_on(Ab::DISSEMINATE, ally).until_cast();
    assert!(s.view(ally).has_effect(Ef::SHADOW_DEMON_DISSEMINATE));
    assert!(!s.view(sd).has_effect(Ef::SHADOW_DEMON_DISSEMINATE));
    s.hero(sd).cast_on(Ab::DISRUPTION, ally).until_cast();
    assert!(s.view(ally).has_status(StatusFlags::INVULNERABLE));
    assert!(!s.view(sd).has_status(StatusFlags::INVULNERABLE));
    assert!(
        s.view(ally).item_ready("item_sphere"),
        "allied casts do not spend ally Linken's Sphere"
    );
    s.advance(secs(5.5));
    let cleanse_heal: Option<i32> = s.events_for(ally).since(m_cleanse).all().find_map(|ev| {
        if let EventKind::Healed {
            amount,
            inflictor: Some(Inflictor::Ability(Ab::DEMONIC_CLEANSE)),
            ..
        } = ev.kind
        {
            Some(amount)
        } else {
            None
        }
    });
    assert_eq!(
        cleanse_heal,
        Some(467),
        "Demonic Cleanse heals 425 * 1.10 = 467 with Holy Locket"
    );

    // Without Holy Locket, Demonic Cleanse heals base 425 HP.
    let drop_at = s.view(sd).pos;
    s.hero(sd)
        .drop_item("item_holy_locket", drop_at)
        .refresh_hero(true, true);
    s.hero(ally).set_pools(15, 100);
    let m_base = s.checkpoint();
    s.hero(sd).cast_on(Ab::DEMONIC_CLEANSE, ally).until_cast();
    s.advance(secs(7.7));
    assert_eq!(
        s.healed_on_by(sd, ally, Inflictor::Ability(Ab::DEMONIC_CLEANSE), m_base),
        425,
        "Demonic Cleanse heals base 425 without Holy Locket"
    );
}

#[test]
fn purge_lotus_reflection_and_refresher_refresh_wtf_charge_pools() {
    let (mut s, [sd, reflector, decoy]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(HOME)
                .level(18)
                .learn(Ab::DEMONIC_PURGE, 3)
                .scepter()
                .shard(),
            SeatSpec::dire(HeroId::SHADOW_DEMON)
                .at(HOME + Vec2::from_ints(330, 120))
                .level(18)
                .learn(Ab::DEMONIC_PURGE, 3)
                .scepter()
                .shard()
                .item("item_sphere")
                .item("item_lotus_orb"),
            SeatSpec::radiant(HeroId::SVEN)
                .at(HOME + Vec2::from_ints(200, 0))
                .level(15),
        ])
        .build();
    for seat in [sd, reflector, decoy] {
        s.hero(seat).control(seat, ControlKind::Disarm, secs(15.0));
    }
    s.hero(reflector)
        .cast_on(Ab::DEMONIC_PURGE, decoy)
        .until_cast();
    s.hero(reflector)
        .cast_on(Ab::DEMONIC_PURGE, decoy)
        .until_cast();
    assert_eq!(s.view(reflector).ability(Ab::DEMONIC_PURGE).charges, 0);
    s.hero(reflector)
        .use_item_on("item_lotus_orb", reflector)
        .until_cast();
    s.hero(sd)
        .cast_on(Ab::DEMONIC_PURGE, reflector)
        .until_cast();
    assert!(
        s.view(sd).has_effect(Ef::SHADOW_DEMON_PURGE_SLOW),
        "Lotus reflects Purge"
    );
    assert!(
        !s.view(reflector).has_effect(Ef::SHADOW_DEMON_PURGE_SLOW),
        "Linken's blocks original Purge"
    );
    assert_eq!(s.view(sd).ability(Ab::DEMONIC_PURGE).charges, 1);
    assert_eq!(s.view(reflector).ability(Ab::DEMONIC_PURGE).charges, 0);
    assert_eq!(
        s.view(reflector)
            .ability_cooldown_remaining(Ab::DEMONIC_CLEANSE),
        ms(0),
        "Demonic Cleanse keeps standalone cooldown"
    );

    // 2. Refresher Orb, Cheat::Refresh, and Cheat::Wtf restore/preserve charge pools.
    for mode in [0u8, 1, 2] {
        let (mut sr, [sdr, foer]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::SHADOW_DEMON)
                    .at(HOME)
                    .level(25)
                    .learn(Ab::DISRUPTION, 4)
                    .learn(Ab::DEMONIC_PURGE, 3)
                    .talent("special_bonus_unique_shadow_demon_7")
                    .scepter()
                    .shard()
                    .item("item_refresher"),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(HOME + Vec2::from_ints(350, 0))
                    .level(20),
            ])
            .build();
        sr.hero(sdr).control(sdr, ControlKind::Disarm, secs(20.0));
        sr.hero(foer).control(foer, ControlKind::Disarm, secs(20.0));
        if mode == 2 {
            sr.wtf(true);
            for _ in 0..3 {
                sr.hero(sdr).cast_on(Ab::DEMONIC_PURGE, foer).until_cast();
                sr.hero(sdr).cast_on(Ab::DISRUPTION, foer).until_cast();
                sr.hero(sdr).cast_on(Ab::DEMONIC_CLEANSE, sdr).until_cast();
                sr.advance(secs(3.0));
            }
            assert_eq!(sr.view(sdr).ability(Ab::DISRUPTION).charges, 2);
            assert_eq!(sr.view(sdr).ability(Ab::DEMONIC_PURGE).charges, 2);
        } else {
            sr.hero(sdr).cast_on(Ab::DEMONIC_PURGE, foer).until_cast();
            sr.hero(sdr).cast_on(Ab::DISRUPTION, foer).until_cast();
            sr.advance(secs(3.0));
            sr.hero(sdr).cast_on(Ab::DEMONIC_PURGE, foer).until_cast();
            sr.hero(sdr).cast_on(Ab::DISRUPTION, foer).until_cast();
            assert_eq!(sr.view(sdr).ability(Ab::DISRUPTION).charges, 0);
            assert_eq!(sr.view(sdr).ability(Ab::DEMONIC_PURGE).charges, 0);
            if mode == 0 {
                sr.hero(sdr).use_item("item_refresher").until_cast();
            } else {
                sr.hero(sdr).refresh();
            }
            sr.advance(ms(100));
            assert_eq!(sr.view(sdr).ability(Ab::DISRUPTION).charges, 2);
            assert_eq!(sr.view(sdr).ability(Ab::DEMONIC_PURGE).charges, 2);
            assert_eq!(
                sr.view(sdr).ability_cooldown_remaining(Ab::DEMONIC_CLEANSE),
                ms(0)
            );
        }
    }
}

#[test]
fn shadow_demon_disruption_illusion_applies_menace_on_attack() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 3. Shadow Demon Disruption illusion applies Menace stack on its attack.
    let (mut sd, [demon, bane_d]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA)
                .learn(Ab::DISRUPTION, 1),
            SeatSpec::dire(HeroId::BANE).at(arena_east(2000)),
        ])
        .build();
    let caster_id = sd.view(demon).id;
    sd.hero(demon).cast_on(Ab::DISRUPTION, demon).until_cast();
    sd.wait_until(secs(4.0), "Disruption spawns 2 illusions", |s| {
        s.view_of(demon)
            .units()
            .filter(|u| u.hero == Some(HeroId::SHADOW_DEMON) && u.id != caster_id)
            .count()
            == 2
    });
    let ills = sd.find_units(demon, |u| {
        u.hero == Some(HeroId::SHADOW_DEMON) && u.id != caster_id
    });
    sd.hero(demon)
        .stun(demon, secs(3.0))
        .stun(ills[1], secs(3.0));
    sd.hero(bane_d).at(arena_east(240)).stop();
    let md = sd.checkpoint();
    sd.unit(ills[0]).attack(bane_d);
    let victim_id = sd.seen_hero(demon, bane_d).id;
    sd.wait_until(secs(3.0), "Disruption illusion damages Bane", |s| {
        s.events_for(demon).since(md).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), target, amount, .. }
                    if src == ills[0].id() && target == victim_id && amount > 0
            )
        })
    });
    assert_eq!(
        sd.view(bane_d).effect_stacks(Ef::SHADOW_DEMON_MENACE),
        Some(1)
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn shadow_demon_demonic_purge_end_damage_hits_disrupted_target() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sd, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DISRUPTION, 1)
                .learn(AbilityId::DEMONIC_PURGE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s.disarm_all(&[sd], secs(10.0));
    let mark = s.checkpoint();
    s.hero(sd).cast_on(AbilityId::DEMONIC_PURGE, axe);
    s.advance(secs(110.0 / 30.0));
    s.hero(sd).cast_on(AbilityId::DISRUPTION, axe);
    s.advance(secs(40.0 / 30.0));
    assert!(!s.view(axe).has_world_body());
    assert!(s.entity_of(sd, axe).is_none());
    s.advance(secs(70.0 / 30.0));
    assert_eq!(
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_ability(AbilityId::DEMONIC_PURGE)
            .amounts(),
        vec![219]
    );
    s.events_for(sd)
        .since(mark)
        .damaged_any()
        .by_ability(AbilityId::DEMONIC_PURGE)
        .assert_none();
}

#[test]
fn shadow_demon_disseminate_reflects_pre_mitigation_damage() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sd, axe, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::DISSEMINATE, 4),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .item("item_cloak")
                .item("item_pipe")
                .item("item_glimmer_cape")
                .item("item_mage_slayer"),
            SeatSpec::dire(HeroId::LINA).at(ARENA_WEST + Vec2::from_ints(350, 0)),
        ])
        .build();
    s.hero(sd)
        .cast_on(AbilityId::DISSEMINATE, axe)
        .until_cast_within(secs(1.0));
    let lina_hp0 = s.view(lina).hp;
    s.hero(sd).damage_on(axe, 1000, DamageKind::Magical);
    s.advance(secs(0.17));
    assert!(lina_hp0 - s.view(lina).hp >= 220);
}

#[test]
fn shadow_demon_disseminate_hp_removal_does_not_mute_blink_dagger() {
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

    let (mut s, [sd, axe, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA_WEST)
                .learn(AbilityId::DISSEMINATE, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(250, 0)),
            SeatSpec::dire(HeroId::LINA)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .item("item_blink"),
        ])
        .build();
    s.hero(sd)
        .cast_on(AbilityId::DISSEMINATE, axe)
        .until_cast_within(secs(1.0));
    let mark = s.checkpoint();
    s.hero(sd).damage_on(axe, 400, DamageKind::Pure);
    s.advance(secs(0.1));
    let lina_id = s.view(lina).id;
    let removal = s
        .events_for(lina)
        .since(mark)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(AbilityId::DISSEMINATE)),
                amount,
                removal,
                ..
            } if target == lina_id && amount > 0 => Some(removal),
            _ => None,
        });
    let blink = s.view(lina).item("item_blink");
    assert_eq!(
        (removal, blink.cooldown_left, blink.mute_left),
        (Some(true), 0, 0)
    );
}

#[test]
fn shadow_demon_disseminate_duration_pauses_during_disruption() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sd, axe]) = TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::AXE, 300);
    s.hero(sd)
        .learn(AbilityId::DISRUPTION, 1)
        .learn(AbilityId::DISSEMINATE, 1)
        .cast_on(AbilityId::DISSEMINATE, axe)
        .until_effect(axe, EffectId::SHADOW_DEMON_DISSEMINATE);
    s.hero(sd).cast_on(AbilityId::DISRUPTION, axe);
    s.advance(secs(6.5));
    assert!(s.view(axe).has_effect(EffectId::SHADOW_DEMON_DISSEMINATE));
}

#[test]
fn shadow_demon_demonic_cleanse_does_not_share_scepter_charges_with_demonic_purge() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sd, _axe]) = TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::AXE, 400);
    s.hero(sd)
        .level(12)
        .learn(AbilityId::DEMONIC_PURGE, 2)
        .item("item_aghanims_shard")
        .item("item_ultimate_scepter");
    assert_eq!(s.view(sd).ability_charges(AbilityId::DEMONIC_PURGE), 2);
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_CLEANSE, sd)
        .until_cast();
    assert_eq!(s.view(sd).ability_charges(AbilityId::DEMONIC_PURGE), 2);
    assert_eq!(s.view(sd).ability_charges(AbilityId::DEMONIC_CLEANSE), 0);
    assert!(
        s.view(sd)
            .ability_cooldown_remaining(AbilityId::DEMONIC_CLEANSE)
            > secs(33.0)
    );
}

#[test]
fn shadow_demon_disruption_can_target_spirit_bear() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_testkit::TestServer;

    let (mut s, [sd, ld]) =
        TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::LONE_DRUID, 250);
    s.hero(sd).learn(AbilityId::DISRUPTION, 1);
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    let bear = s.require_unit(sd, |u| {
        u.team == Team::Dire && u.kind == UnitKind::CreepHero
    });
    s.hero(sd)
        .try_cast_on(AbilityId::DISRUPTION, bear)
        .expect_accepted();
}

#[test]
fn shadow_demon_disruption_illusions_do_not_pause_disseminate() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [sd, axe]) = TestServer::arena_duel_at(HeroId::SHADOW_DEMON, HeroId::AXE, 250);
    s.hero(sd)
        .learn(AbilityId::DISRUPTION, 1)
        .learn(AbilityId::DISSEMINATE, 1)
        .cast_on(AbilityId::DISRUPTION, axe);
    s.wait_until(secs(3.5), "Disruption illusions spawn", |s| {
        !s.illusions_of(sd).is_empty()
    });
    let ill = s.illusions_of(sd)[0];
    s.hero(sd).cast_on(AbilityId::DISSEMINATE, ill);
    s.wait_until(secs(0.6), "Disseminate on illusion", |s| {
        s.unit_view(ill)
            .has_effect(EffectId::SHADOW_DEMON_DISSEMINATE)
    });
    let before = s
        .unit_view(ill)
        .effect_remaining(EffectId::SHADOW_DEMON_DISSEMINATE)
        .expect("before");
    s.advance(secs(1.0));
    let after = s
        .unit_view(ill)
        .effect_remaining(EffectId::SHADOW_DEMON_DISSEMINATE)
        .expect("after");
    let drop = before.saturating_sub(after);
    assert!(drop >= ms(950) && drop <= ms(1050), "drop={drop:?}");
}
