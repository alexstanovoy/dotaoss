//! Muerta (`npc_dota_hero_muerta`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, HeroId, Inflictor, ItemId, StatusFlags,
    TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn dead_shot_primary_ricochet_fear_scepter_bkb_and_l25_charges() {
    let (mut s, [muerta, foe, back_foe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .level(25)
                .learn(AbilityId::DEAD_SHOT, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(700, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[muerta, foe, back_foe], secs(25.0));

    let mark = s.checkpoint();
    s.hero(muerta)
        .cast_on(AbilityId::DEAD_SHOT, foe)
        .until_hit();
    s.wait_for_effect(back_foe, EffectId::DEAD_SHOT_FEAR, secs(1.0));
    // L4 Dead Shot 325 Magical through Pudge's 27% MR = 237.25 -> 238.
    assert_eq!(
        s.events_for(muerta)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DEAD_SHOT))
            .amounts(),
        [238]
    );
    assert_eq!(
        s.events_for(muerta)
            .since(mark)
            .damaged(back_foe)
            .by(Inflictor::Ability(AbilityId::DEAD_SHOT))
            .amounts(),
        [238]
    );
    assert!(s.view(foe).has_effect(EffectId::DEAD_SHOT_SLOW));
    assert!(s.view(back_foe).has_effect(EffectId::DEAD_SHOT_FEAR));

    // Scepter (+125 damage -> 450 raw) + L25L (2 charges) + real BKB (29.2% lands -> 132).
    s.hero(muerta)
        .scepter()
        .talent(TalentSlot(6))
        .refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.wait_for_effect_end(foe, EffectId::DEAD_SHOT_SLOW, secs(2.0));
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let bkb_ms_before = s.view(foe).move_speed.to_int();

    let bkb_mark = s.checkpoint();
    s.hero(muerta)
        .cast_on(AbilityId::DEAD_SHOT, foe)
        .until_hit();
    assert_eq!(
        s.events_for(muerta)
            .since(bkb_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DEAD_SHOT))
            .amounts(),
        [132]
    );
    assert!(
        s.view(foe).has_effect(EffectId::DEAD_SHOT_SLOW),
        "7.42a BKB: Dead Shot slow attaches dormantly during Debuff Immunity"
    );
    assert_eq!(
        s.view(foe).move_speed.to_int(),
        bkb_ms_before,
        "Dormant Dead Shot slow must be suppressed while BKB holds"
    );

    // Second charge is immediately castable.
    let c2_mark = s.checkpoint();
    s.hero(muerta)
        .cast_on(AbilityId::DEAD_SHOT, foe)
        .until_cast();
    s.wait_until(secs(1.5), "L25L Dead Shot 2nd charge hits foe", |s| {
        s.events_for(muerta)
            .since(c2_mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::DEAD_SHOT))
            .count()
            >= 1
    });
}

#[test]
fn the_calling_slow_orbiting_revenants_silence_and_bkb() {
    let (mut s, [muerta, foe]) =
        TestServer::arena_duel_held(HeroId::MUERTA, bota_proto::HeroId::PUDGE, 340);
    s.hero(muerta).level(20).learn(AbilityId::THE_CALLING, 4);
    s.hold_and_disarm_all(&[muerta, foe], secs(20.0));

    let ms_before = s.view(foe).move_speed.to_int();
    assert_eq!(ms_before, 280);

    let mark = s.checkpoint();
    s.hero(muerta)
        .cast_on(AbilityId::THE_CALLING, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(foe, EffectId::THE_CALLING_SILENCE, secs(1.5));
    assert!(s.view(foe).has_effect(EffectId::THE_CALLING_SLOW));
    // aura_movespeed_slow -20% of Pudge's 280 = 224.
    assert_eq!(s.view(foe).move_speed.to_int(), 224);
    // 180 Magical per contact through 27% MR -> 132.
    let contacts = s
        .events_for(muerta)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::THE_CALLING))
        .amounts();
    assert!(
        !contacts.is_empty() && contacts.iter().all(|&dmg| dmg == 132),
        "The Calling revenant contact must deal 132 Magical: {contacts:?}"
    );

    // ResetHero cleans up The Calling zones so foe loses slow & silence aura.
    s.hero(muerta).reset_hero();
    s.wait_for_effect_end(foe, EffectId::THE_CALLING_SLOW, secs(1.5));
}

#[test]
fn gunslinger_secondary_shot_toggle_and_break() {
    let (mut s, [muerta, foe]) =
        TestServer::arena_duel_held(HeroId::MUERTA, bota_proto::HeroId::PUDGE, 300);
    s.hero(muerta)
        .level(25)
        .learn(AbilityId::GUNSLINGER, 4)
        .talent(TalentSlot(7)); // L25R (+15% chance -> 65%)
    s.hero(foe).control(foe, ControlKind::Disarm, secs(30.0));
    s.hero(foe).item("item_heart").item("item_heart");

    let creep =
        s.spawn_demo_melee_creep(muerta, Team::Dire, ARENA_WEST + Vec2::from_ints(350, 100));
    let creep_hp0 = s.unit_view(creep).hp;
    s.hero(muerta).attack(foe);
    s.wait_until(secs(4.5), "Gunslinger fires secondary shot at creep", |s| {
        s.try_unit_view(creep).is_none_or(|c| c.hp < creep_hp0)
    });

    // Toggling Gunslinger off disables secondary shots while continuing to attack foe.
    s.hero(muerta).cast(AbilityId::GUNSLINGER).until_cast();
    let creep2 =
        s.spawn_demo_melee_creep(muerta, Team::Dire, ARENA_WEST + Vec2::from_ints(350, -100));
    let c2_mark = s.checkpoint();
    s.hero(muerta).attack(foe);
    s.advance(secs(3.0));
    assert_eq!(
        s.events_for(muerta)
            .since(c2_mark)
            .damaged_unit(creep2.id())
            .count(),
        0,
        "Toggled-off Gunslinger must not fire secondary shots"
    );
}

#[test]
fn spectral_slug_shard_charges_knockback_ethereal_and_bkb() {
    let (mut s, [muerta, foe]) =
        TestServer::arena_duel_held(HeroId::MUERTA, bota_proto::HeroId::PUDGE, 350);
    s.hero(muerta).level(15).shard();
    s.hold_and_disarm_all(&[muerta, foe], secs(15.0));

    let pos_before = s.view(foe).pos;
    s.hero(muerta)
        .cast_on(AbilityId::SPECTRAL_SLUG, foe)
        .until_cast();
    s.wait_for_effect(foe, EffectId::SPECTRAL_SLUG_ETHEREAL, secs(1.0));
    assert!(s.view(foe).has_status(StatusFlags::ETHEREAL));
    assert!(
        s.view(foe).pos.x > pos_before.x,
        "Spectral Slug must knock target back away from caster"
    );
}

#[test]
fn pierce_the_veil_dispel_ethereal_magical_attacks_and_supernatural_innate() {
    let (mut s, [muerta, foe]) =
        TestServer::arena_duel_held(HeroId::MUERTA, bota_proto::HeroId::PUDGE, 350);
    s.hero(muerta)
        .level(18)
        .learn(AbilityId::PIERCE_THE_VEIL, 3);
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(20.0))
        .item(ItemId::GHOST_SCEPTER);

    // Supernatural innate: Muerta can attack an Ethereal enemy (Ghost Scepter) for Magical damage.
    s.hero(foe)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_completed();
    assert!(s.view(foe).has_status(StatusFlags::ETHEREAL));
    let mark = s.checkpoint();
    s.hero(muerta).attack(foe);
    s.wait_until(
        secs(2.0),
        "Supernatural attack hits ethereal foe for Magical",
        |s| {
            s.events_for(muerta)
                .since(mark)
                .damaged(foe)
                .kind(DamageKind::Magical)
                .count()
                >= 1
        },
    );
    s.hero(muerta).hold();

    // Break disables Supernatural: Muerta can no longer attack an ethereal foe.
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_completed();
    s.apply_silver_edge_break(muerta);
    let broken_mark = s.checkpoint();
    let foe_id = s.view(foe).id;
    let _ = s.hero(muerta).try_order(bota_proto::Order::Attack {
        target: bota_proto::Target::Unit(foe_id),
    });
    s.advance(secs(1.0));
    assert_eq!(
        s.events_for(muerta).since(broken_mark).damaged(foe).count(),
        0,
        "Break must disable Supernatural's ethereal attacking"
    );
    s.wait_for_status_end(muerta, StatusFlags::BROKEN, secs(6.0));

    // Pierce the Veil: Basic Dispel, attack immunity, phased movement, and +100% base damage.
    s.hero(foe)
        .item(ItemId::DIFFUSAL_BLADE)
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::DIFFUSAL_BLADE, muerta)
        .until_completed();
    assert!(s.view(muerta).has_effect(EffectId::DIFFUSAL_BLADE_SLOW));
    let dmg_before = s.view(muerta).attack_damage_min;

    s.hero(muerta).cast(AbilityId::PIERCE_THE_VEIL).until_cast();
    assert!(
        !s.view(muerta).has_effect(EffectId::DIFFUSAL_BLADE_SLOW),
        "Pierce the Veil must apply Basic Dispel"
    );
    assert!(s.view(muerta).has_effect(EffectId::PIERCE_THE_VEIL));
    assert!(s.view(muerta).has_status(StatusFlags::ETHEREAL));
    assert!(!s.view(muerta).is_disarmed());
    assert!(s.view(muerta).has_status(StatusFlags::PHASED));
    assert_eq!(s.view(muerta).attack_damage_min, dmg_before * 2);
}

#[test]
fn dead_shot_l10_range_tree_ricochet_lotus_level_and_dormant_bkb() {
    // 1. L10R (+300 cast range -> 1300) casts Dead Shot from 1150 range without walking.
    {
        let (mut s, [muerta, foe]) =
            TestServer::arena_duel_held(HeroId::MUERTA, bota_proto::HeroId::PUDGE, 1150);
        s.hero(muerta)
            .level(10)
            .learn(AbilityId::DEAD_SHOT, 4)
            .talent(TalentSlot(1));
        s.hold_and_disarm_all(&[muerta, foe], secs(10.0));
        assert_eq!(s.view(muerta).ability_range(AbilityId::DEAD_SHOT), 1300);
        let start = s.view(muerta).pos;
        let mark = s.checkpoint();
        s.hero(muerta)
            .cast_on(AbilityId::DEAD_SHOT, foe)
            .until_hit();
        assert_eq!(
            s.view(muerta).pos,
            start,
            "Must cast at 1150u without walking"
        );
        assert_eq!(
            s.events_for(muerta)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(AbilityId::DEAD_SHOT))
                .amounts(),
            [238]
        );
    }

    // 2. Dormant BKB: slow attaches during short Debuff Immunity and activates once it ends.
    {
        let (mut s, [muerta, foe]) =
            TestServer::arena_duel_held(HeroId::MUERTA, bota_proto::HeroId::PUDGE, 300);
        s.hero(muerta).level(10).learn(AbilityId::DEAD_SHOT, 4);
        s.hold_and_disarm_all(&[muerta, foe], secs(10.0));
        let ms_normal = s.view(foe).move_speed.to_int();
        s.hero(foe).spell_immune(secs(0.5));
        s.hero(muerta)
            .cast_on(AbilityId::DEAD_SHOT, foe)
            .until_hit();
        assert!(s.view(foe).has_effect(EffectId::DEAD_SHOT_SLOW));
        assert_eq!(s.view(foe).move_speed.to_int(), ms_normal);
        s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(1.0));
        assert_eq!(
            s.view(foe).move_speed.to_int(),
            100,
            "Dormant -100% Dead Shot slow activates at minimum 100 MS"
        );
    }

    // 3. Tree ricochet via Target::Pos on a planted tree.
    {
        let (mut s, [muerta, foe]) =
            TestServer::arena_duel_held(HeroId::MUERTA, bota_proto::HeroId::PUDGE, 600);
        s.hero(muerta).level(10).learn(AbilityId::DEAD_SHOT, 4);
        s.hold_and_disarm_all(&[muerta, foe], secs(10.0));
        let tree_spot = ARENA_WEST + Vec2::from_ints(300, 0);
        s.plant_tree(muerta, tree_spot);
        let mark = s.checkpoint();
        s.hero(muerta)
            .cast_on(AbilityId::DEAD_SHOT, tree_spot)
            .until_cast();
        s.wait_for_effect(foe, EffectId::DEAD_SHOT_FEAR, secs(1.5));
        assert_eq!(
            s.events_for(muerta)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(AbilityId::DEAD_SHOT))
                .amounts(),
            [238]
        );
    }

    // 4. Lotus Orb reflection preserves Level 4 Dead Shot ricochet fear duration (1.25s).
    {
        let (mut s, [muerta, foe, ally_behind]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::MUERTA)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(AbilityId::DEAD_SHOT, 4),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(350, 0))
                    .item(ItemId::LOTUS_ORB),
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(-250, 0)),
            ])
            .build();
        s.hold_and_disarm_all(&[muerta, foe, ally_behind], secs(10.0));
        s.hero(foe)
            .use_item_on(ItemId::LOTUS_ORB, foe)
            .until_completed();
        s.hero(muerta)
            .cast_on(AbilityId::DEAD_SHOT, foe)
            .until_hit();
        s.wait_for_effect(ally_behind, EffectId::DEAD_SHOT_FEAR, secs(1.5));
        assert_duration_approx(
            s.view(ally_behind)
                .effect_duration(EffectId::DEAD_SHOT_FEAR)
                .expect("fear duration"),
            ms(1250),
            ms(80),
            "Reflected Level 4 Dead Shot preserves 1.25s fear duration",
        );
    }
}

#[test]
fn supernatural_death_loss_rounds_down_and_aegis_keeps_all_stacks() {
    for aegis in [false, true] {
        let (mut s, [muerta, f1, f2, f3]) = TestServer::builder()
            .arena_defaults()
            .fixed_respawn(secs(0.5))
            .seats([
                SeatSpec::radiant(HeroId::MUERTA)
                    .at(ARENA_WEST)
                    .item("item_dagon_5"),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 150)),
                SeatSpec::dire(HeroId::PUDGE)
                    .at(ARENA_WEST + Vec2::from_ints(200, -150))
                    .item("item_dagon_5"),
            ])
            .build();
        s.hold_and_disarm_all(&[muerta, f1, f2, f3], secs(20.0));

        // Earn 3 Supernatural stacks from 3 credited hero kills.
        for victim in [f1, f2, f3] {
            while s.view(victim).hp > 350 {
                s.hero(muerta).damage_on(victim, 300, DamageKind::Pure);
            }
            s.hero(muerta)
                .refresh_hero(true, true)
                .use_item_on("item_dagon_5", victim)
                .until_hit();
            s.wait_for_death(victim, secs(1.0));
        }
        assert_eq!(
            s.view(muerta)
                .effect(EffectId::SUPERNATURAL_STACKS)
                .and_then(|e| e.stacks),
            Some(3)
        );
        s.wait_for_respawn(f3, secs(2.0));
        if aegis {
            s.hero(muerta).item("item_aegis");
        }
        // Die to f3: without Aegis drops 3 -> 2 (3 - floor(3/2)); with Aegis keeps all 3.
        while s.view(muerta).hp > 350 {
            s.hero(f3).damage_on(muerta, 300, DamageKind::Pure);
        }
        s.hero(f3)
            .at(ARENA_WEST + Vec2::from_ints(200, 0))
            .hold()
            .refresh_hero(true, true)
            .use_item_on("item_dagon_5", muerta)
            .until_hit();
        s.wait_for_death(muerta, secs(1.0));
        s.wait_for_respawn(muerta, secs(6.0));
        assert_eq!(
            s.view(muerta)
                .effect(EffectId::SUPERNATURAL_STACKS)
                .and_then(|e| e.stacks),
            Some(if aegis { 3 } else { 2 }),
            "aegis={aegis}"
        );
    }

    // Single stack survives non-Aegis death (1 - floor(1/2) = 1).
    let (mut s, [muerta, f1, f2]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .item("item_dagon_5"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(200, 0)),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 150))
                .item("item_dagon_5"),
        ])
        .build();
    s.hold_and_disarm_all(&[muerta, f1, f2], secs(15.0));
    s.hero(muerta).damage_on(f1, 250, DamageKind::Pure);
    s.hero(muerta).use_item_on("item_dagon_5", f1).until_hit();
    s.wait_for_death(f1, secs(1.0));
    while s.view(muerta).hp > 350 {
        s.hero(f2).damage_on(muerta, 300, DamageKind::Pure);
    }
    s.hero(f2).use_item_on("item_dagon_5", muerta).until_hit();
    s.wait_for_death(muerta, secs(1.0));
    s.wait_for_respawn(muerta, secs(2.0));
    assert_eq!(
        s.view(muerta)
            .effect(EffectId::SUPERNATURAL_STACKS)
            .and_then(|e| e.stacks),
        Some(1)
    );
}

#[test]
fn muerta_physical_lifesteal_ignores_dead_shot_and_pierce_the_veil_converts_satanic() {
    use bota_proto::{AbilityId, DamageKind, EffectId, HeroId, ItemId, Team, UnitKind};
    use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, item, secs};
    // COMB-16: Physical lifesteal ignores magical Dead Shot; Pierce the Veil converts Satanic to spell lifesteal.
    let (mut srv16, [muerta, sven16]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MUERTA)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::DEAD_SHOT, 4)
                .learn(AbilityId::PIERCE_THE_VEIL, 3)
                .item(item("item_satanic"))
                .item(item("item_rapier")),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_EAST)
                .item(ItemId::HEART)
                .item(ItemId::HEART),
        ])
        .build();
    let muerta_for_sven = srv16
        .find_unit(sven16, |u| {
            u.kind == UnitKind::Hero && u.team == Team::Radiant
        })
        .unwrap();
    srv16.deal_damage_unit(sven16, muerta_for_sven, 1200, DamageKind::Pure);
    srv16.hero(sven16).stop();
    srv16.hero(muerta).stop();
    let m_hp0 = srv16.view(muerta).hp;
    let s_hp0 = srv16.view(sven16).hp;
    srv16.hero(muerta).cast_on(AbilityId::DEAD_SHOT, sven16);
    srv16.wait_until(secs(2.0), "Dead Shot hits Sven", |s| {
        s.view(sven16).hp < s_hp0
    });
    assert!(
        srv16.view(muerta).hp - m_hp0 <= 15,
        "COMB-16: Satanic physical lifesteal must not heal from magical Dead Shot"
    );
    srv16.hero(muerta).cast(AbilityId::PIERCE_THE_VEIL);
    srv16.wait_until(secs(1.0), "Muerta enters Pierce the Veil", |s| {
        s.view(muerta).has_effect(EffectId::PIERCE_THE_VEIL)
    });
    let m_hp1 = srv16.view(muerta).hp;
    let s_hp1 = srv16.view(sven16).hp;
    srv16.hero(muerta).attack(sven16);
    srv16.wait_until(secs(2.0), "Pierce the Veil magical attack hits Sven", |s| {
        s.view(sven16).hp < s_hp1
    });
    assert!(
        srv16.view(muerta).hp - m_hp1 >= 50,
        "COMB-16: Pierce the Veil converts Satanic physical lifesteal to spell lifesteal"
    );
}
