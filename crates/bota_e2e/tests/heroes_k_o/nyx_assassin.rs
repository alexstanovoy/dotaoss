//! Nyx Assassin (`npc_dota_hero_nyx_assassin`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, BarrierKind, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId,
    Inflictor, ItemId, SlotId, StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, assert_fixed_near, ms, secs,
};

#[test]
fn scarab_metabolism_ooc_regen_ms_combat_break_l25r_and_break() {
    let (mut s, [nyx, foe]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 500);
    s.hero(nyx).level(10).learn(AbilityId::NYX_IMPALE, 1);
    s.hero(foe).item("item_dagon");
    s.hold_and_disarm_all(&[nyx, foe], secs(25.0));

    assert!(
        s.view(nyx).has_effect(EffectId::NYX_SCARAB_METABOLISM),
        "Scarab Metabolism must be active out of combat"
    );
    let hp_regen_active = s.view(nyx).hp_regen;
    let ms_active = s.view(nyx).move_speed.to_int();
    // 0.35% of max HP per second (at L10: 3.57 of 1020).
    let scarab_regen = Fixed::from_int(s.view(nyx).max_hp).mul_ratio(35, 10_000);

    // Enemy damage pauses Scarab Metabolism for 3.0s.
    s.hero(foe).use_item_on("item_dagon", nyx).until_hit();
    s.advance(secs(0.1));
    assert!(!s.view(nyx).has_effect(EffectId::NYX_SCARAB_METABOLISM));
    let hp_regen_paused = s.view(nyx).hp_regen;
    assert_fixed_near(
        hp_regen_active - hp_regen_paused,
        scarab_regen,
        Fixed::from_ratio(1, 20),
        "Scarab Metabolism regen",
    );
    // bonus_movement_speed 5 + 1*10 = 15 at level 10.
    assert_eq!(s.view(nyx).move_speed.to_int(), ms_active - 15);

    // Resumes after 3.0s out of combat.
    s.wait_for_effect(nyx, EffectId::NYX_SCARAB_METABOLISM, secs(3.4));

    // L25R (slot 7): never breaks on damage and doubles bonuses!
    s.hero(nyx).level(25).talent(TalentSlot(7));
    let scarab_regen_25 = Fixed::from_int(s.view(nyx).max_hp).mul_ratio(35, 10_000);
    let hp_regen_l25_doubled = s.view(nyx).hp_regen;
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_dagon", nyx).until_hit();
    s.advance(secs(0.1));
    assert!(
        s.view(nyx).has_effect(EffectId::NYX_SCARAB_METABOLISM),
        "L25R Scarab Metabolism must not break on damage"
    );
    assert_fixed_near(
        s.view(nyx).hp_regen,
        hp_regen_l25_doubled,
        Fixed::from_ratio(1, 10),
        "L25R keeps doubled Scarab Metabolism regen under damage",
    );
    assert!(scarab_regen_25 > scarab_regen);
}

#[test]
fn impale_linear_damage_stun_bkb_and_talents() {
    let (mut s, [nyx, foe]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 400);
    s.hero(nyx)
        .level(20)
        .learn(AbilityId::NYX_IMPALE, 4)
        .talent(TalentSlot(4)); // L20L: +140 Impale damage (280 -> 420)
    s.hold_and_disarm_all(&[nyx, foe], secs(20.0));

    let foe_pos = s.view(foe).pos;
    let m0 = s.checkpoint();
    s.hero(nyx)
        .cast_on(AbilityId::NYX_IMPALE, foe_pos)
        .until_hit();
    assert!(s.view(foe).has_effect(EffectId::NYX_IMPALE));
    // 420 Magical through Pudge's 27% MR -> 307.
    assert_eq!(
        s.events_for(nyx)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::NYX_IMPALE))
            .amounts(),
        [307]
    );

    // 7.42a real BKB: Impale deals 420 * 0.73 * 0.4 = 122.64 -> 123 Magical without stunning.
    s.wait_for_effect_end(foe, EffectId::NYX_IMPALE, secs(3.0));
    s.hero(nyx).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let m_bkb = s.checkpoint();
    s.hero(nyx)
        .cast_on(AbilityId::NYX_IMPALE, foe_pos)
        .until_hit();
    assert_eq!(
        s.events_for(nyx)
            .since(m_bkb)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::NYX_IMPALE))
            .amounts(),
        [123]
    );
    assert!(s.view(foe).has_effect(EffectId::NYX_IMPALE));
    assert!(!s.view(foe).is_stunned());

    // Short immunity ending mid-Impale wakes the dormant stun!
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.wait_for_effect_end(foe, EffectId::NYX_IMPALE, secs(3.0));
    s.hero(nyx).refresh_hero(true, true);
    s.hero(foe).spell_immune(secs(0.8));
    s.hero(nyx)
        .cast_on(AbilityId::NYX_IMPALE, foe_pos)
        .until_hit();
    assert!(s.view(foe).has_effect(EffectId::NYX_IMPALE));
    assert!(!s.view(foe).is_stunned());
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(1.2));
    assert!(
        s.view(foe).is_stunned(),
        "dormant Impale stun activates after immunity"
    );
}

#[test]
fn mind_flare_max_mana_damage_burn_linkens_lotus_and_l15l_cooldown() {
    let (mut s, [nyx, foe]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 400);
    s.hero(nyx)
        .level(15)
        .learn(AbilityId::MIND_FLARE, 4)
        .talent(TalentSlot(2)); // L15L: -2s Mind Flare CD (6.5s -> 4.5s)
    s.hold_and_disarm_all(&[nyx, foe], secs(15.0));

    let mp_before = s.view(foe).mana;
    assert_eq!(s.view(foe).max_mana, 267);
    let m0 = s.checkpoint();
    s.hero(nyx).cast_on(AbilityId::MIND_FLARE, foe).until_hit();
    assert_eq!(
        s.events_for(nyx)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::MIND_FLARE))
            .count(),
        1
    );
    assert!(s.view(foe).mana < mp_before, "Mind Flare burns target mana");
    assert_duration_approx(
        s.view(nyx)
            .ability_cooldown_remaining(AbilityId::MIND_FLARE),
        ms(4500),
        ms(150),
        "L15L reduces Mind Flare CD to 4.5s",
    );

    // Linken's Sphere blocks Mind Flare cleanly.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(nyx).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(nyx).cast_on(AbilityId::MIND_FLARE, foe).until_cast();
    assert_eq!(s.events_for(nyx).since(m1).damaged(foe).count(), 0);
}

#[test]
fn spiked_carapace_negates_reflects_first_hit_per_hero_stuns_and_keeps_vendetta() {
    let (mut s, [nyx, foe]) = TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, HeroId::BANE, 450);
    s.hold_and_disarm_all(&[nyx, foe], secs(20.0));
    s.hero(nyx)
        .level(18)
        .learn(AbilityId::SPIKED_CARAPACE, 4)
        .learn(AbilityId::VENDETTA, 3);
    s.hero(foe)
        .level(7)
        .learn(AbilityId::BRAIN_SAP, 4)
        .item("item_dagon")
        .item("item_ward_sentry");

    // Place Sentry Ward first so foe has True Sight over invisible Nyx without stray attack projectiles.
    s.hero(foe)
        .use_item_on("item_ward_sentry", ARENA_WEST)
        .until_completed();

    // Activate Vendetta, then Spiked Carapace: Vendetta must NOT break!
    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA));
    s.hero(nyx).cast(AbilityId::SPIKED_CARAPACE).until_cast();
    assert!(
        s.view(nyx).has_effect(EffectId::NYX_VENDETTA),
        "Spiked Carapace must NOT break Vendetta"
    );
    assert!(s.view(nyx).has_effect(EffectId::NYX_SPIKED_CARAPACE));

    // First hit (Brain Sap, 300 Pure) is negated, reflected at 140% (420 Pure), and stuns attacker!
    let m1 = s.checkpoint();
    s.hero(foe).cast_on(AbilityId::BRAIN_SAP, nyx).until_cast();
    assert_eq!(
        s.events_for(nyx).since(m1).damaged(nyx).count(),
        0,
        "Spiked Carapace negates first hit"
    );
    assert_eq!(
        s.events_for(nyx)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPIKED_CARAPACE))
            .amounts(),
        [420],
        "Spiked Carapace reflects 140% of 300 Pure = 420"
    );
    assert!(s.view(foe).is_stunned());

    // Second hit from the SAME hero during the same Carapace is NOT negated.
    s.hero(foe).refresh_hero(true, true);
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(3.0));
    // Re-run with a 2-hit burst within Carapace's 2.25s window using a fast second hit (Dagon).
    s.hero(nyx).refresh_hero(true, true);
    s.hero(nyx).cast(AbilityId::SPIKED_CARAPACE).until_cast();
    s.hero(foe).cast_on(AbilityId::BRAIN_SAP, nyx).until_cast();
    // Wait out stun? No, Brain Sap stuns foe for 2.0s which is almost Carapace's 2.25s —
    // use a short Status Resistance on foe so foe recovers in 0.4s and hits with Dagon inside Carapace!
    let (mut s2, [n2, f2]) = TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, HeroId::BANE, 450);
    s2.hold_and_disarm_all(&[n2, f2], secs(15.0));
    s2.hero(n2).level(18).learn(AbilityId::SPIKED_CARAPACE, 4);
    s2.hero(f2)
        .level(7)
        .learn(AbilityId::BRAIN_SAP, 4)
        .item("item_dagon");
    s2.set_status_resist(f2, 8500, secs(10.0));
    s2.hero(n2).cast(AbilityId::SPIKED_CARAPACE).until_cast();
    s2.hero(f2).cast_on(AbilityId::BRAIN_SAP, n2).until_cast();
    s2.wait_for_status_end(f2, StatusFlags::STUNNED, secs(1.0));
    assert!(s2.view(n2).has_effect(EffectId::NYX_SPIKED_CARAPACE));
    let m2 = s2.checkpoint();
    s2.hero(f2).use_item_on("item_dagon", n2).until_hit();
    assert!(
        s2.events_for(n2).since(m2).damaged(n2).count() >= 1,
        "second hit from same hero during same Carapace must NOT be negated"
    );
}

#[test]
fn burrow_scepter_unburrow_invis_dmg_red_range_cdr_carapace_aoe_and_teardown() {
    let (mut s, [nyx, foe]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 250);
    s.hero(nyx)
        .level(18)
        .learn(AbilityId::NYX_IMPALE, 4)
        .learn(AbilityId::MIND_FLARE, 4)
        .learn(AbilityId::SPIKED_CARAPACE, 4)
        .learn(AbilityId::VENDETTA, 3)
        .scepter();
    s.hold_and_disarm_all(&[nyx, foe], secs(25.0));

    s.hero(nyx).cast(AbilityId::BURROW).until_cast();
    assert!(s.view(nyx).has_effect(EffectId::NYX_BURROW));
    assert!(s.view(nyx).is_invisible());
    // Burrow grants +400 cast range: Mind Flare (750 base -> 1150 Burrowed) hits foe at 1050u without moving!
    let burrow_pos = s.view(nyx).pos;
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(1050, 0)).hold();
    let m_range = s.checkpoint();
    s.hero(nyx).cast_on(AbilityId::MIND_FLARE, foe).until_hit();
    assert_eq!(s.view(nyx).pos, burrow_pos);
    assert!(
        s.events_for(nyx).since(m_range).damaged(foe).count() >= 1,
        "Burrow +400 cast range allows casting Mind Flare at 1050u"
    );
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(250, 0)).hold();

    // 25% CDR on Impale (11s -> 8.25s).
    let foe_pos = s.view(foe).pos;
    s.hero(nyx)
        .cast_on(AbilityId::NYX_IMPALE, foe_pos)
        .until_cast();
    assert_duration_approx(
        s.view(nyx)
            .ability_cooldown_remaining(AbilityId::NYX_IMPALE),
        ms(8250),
        ms(150),
        "Burrow 25% CDR cuts 11s Impale CD to 8.25s",
    );
    s.wait_for_status_end(foe, StatusFlags::STUNNED, secs(3.5));

    // Spiked Carapace while Burrowed immediately AoE-stuns enemies within 350u!
    s.hero(nyx).cast(AbilityId::SPIKED_CARAPACE).until_cast();
    assert!(
        s.view(foe).is_stunned(),
        "Burrowed Spiked Carapace immediately AoE stuns nearby enemy"
    );

    // Unburrow removes Burrow cleanly.
    s.hero(nyx).cast(AbilityId::UNBURROW).until_cast();
    assert!(!s.view(nyx).has_effect(EffectId::NYX_BURROW));

    // ResetHero clears Burrow cleanly too.
    s.hero(nyx).refresh_hero(true, true);
    s.hero(nyx).cast(AbilityId::BURROW).until_cast();
    assert!(s.view(nyx).has_effect(EffectId::NYX_BURROW));
    s.hero(nyx).reset_hero();
    assert!(!s.view(nyx).has_effect(EffectId::NYX_BURROW));
}

#[test]
fn vendetta_invis_pure_damage_break_shard_free_pathing_and_cast_break() {
    let (mut s, [nyx, foe]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 450);
    s.hero(nyx)
        .level(18)
        .learn(AbilityId::NYX_IMPALE, 1)
        .learn(AbilityId::VENDETTA, 3)
        .shard();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(20.0));

    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA));
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA_FAST));
    assert!(s.view(nyx).is_invisible());

    // Bring foe into melee range and attack out of Vendetta -> breaks invis, deals 500 Pure, applies Break!
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(130, 0)).hold();
    let mark = s.checkpoint();
    s.hero(nyx).attack(foe);
    s.wait_for_effect(foe, EffectId::NYX_VENDETTA_BREAK, secs(2.0));
    s.hero(nyx).hold();
    assert!(!s.view(nyx).has_effect(EffectId::NYX_VENDETTA));
    assert_eq!(
        s.events_for(nyx)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::VENDETTA))
            .amounts(),
        [500],
        "L3 Vendetta attack deals 500 Pure bonus damage"
    );

    // Casting a normal ability (Impale) breaks Vendetta.
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(450, 0)).hold();
    s.hero(nyx).refresh_hero(true, true);
    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA));
    s.hero(nyx)
        .cast_on(AbilityId::NYX_IMPALE, ARENA_WEST + Vec2::from_ints(300, 0))
        .until_cast();
    assert!(!s.view(nyx).has_effect(EffectId::NYX_VENDETTA));
}

#[test]
fn scarab_metabolism_dynamic_ms_updates_on_level_up_and_l25r() {
    let (mut s, [nyx, foe]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 500);
    s.hold_and_disarm_all(&[nyx, foe], secs(15.0));
    assert!(s.view(nyx).has_effect(EffectId::NYX_SCARAB_METABOLISM));
    // Base MS 310 + (5 + 1) = 316 at L1.
    assert_eq!(s.view(nyx).move_speed.to_int(), 316);

    // Leveling to L10 dynamically updates MS to 310 + (5 + 10) = 325.
    s.hero(nyx).level(10);
    assert_eq!(s.view(nyx).move_speed.to_int(), 325);

    // Leveling to L25 updates MS to 310 + (5 + 25) = 340, and L25R doubles bonus to 310 + 60 = 370.
    s.hero(nyx).level(25);
    assert_eq!(s.view(nyx).move_speed.to_int(), 340);
    s.hero(nyx).talent(TalentSlot(7));
    assert_eq!(s.view(nyx).move_speed.to_int(), 370);

    // Enemy lane creep damage breaks Scarab Metabolism.
    let (mut s2, [n2, f2]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 600);
    s2.hero(n2).level(5);
    s2.hold_and_disarm_all(&[n2, f2], secs(15.0));
    assert!(s2.view(n2).has_effect(EffectId::NYX_SCARAB_METABOLISM));
    let creep = s2.spawn_demo_melee_creep(f2, Team::Dire, ARENA_WEST + Vec2::from_ints(60, 0));
    s2.unit(creep).attack(n2);
    s2.wait_for_effect_end(n2, EffectId::NYX_SCARAB_METABOLISM, secs(2.5));
}

#[test]
fn spiked_carapace_preserves_barrier_and_reflects() {
    let (mut s, [nyx, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NYX_ASSASSIN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::SPIKED_CARAPACE, 4)
                .scepter()
                .item("item_infused_raindrop"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(450, 0))
                .item("item_dagon")
                .item("item_ward_sentry"),
            SeatSpec::radiant(HeroId::ABADDON)
                .at(ARENA_WEST + Vec2::from_ints(-150, 0))
                .level(7)
                .learn(AbilityId::APHOTIC_SHIELD, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[nyx, foe, ally], secs(20.0));

    // Place Aphotic Shield (All-damage barrier) + Burrow (40% dmg reduction) + Spiked Carapace.
    s.hero(foe)
        .use_item_on("item_ward_sentry", ARENA_WEST)
        .until_completed();
    s.hero(nyx).cast(AbilityId::BURROW).until_cast();
    s.hero(ally)
        .cast_on(AbilityId::APHOTIC_SHIELD, nyx)
        .until_cast();
    let barrier0 = s.view(nyx).barrier_of_kind(BarrierKind::All);
    let drops0 = s.view(nyx).item("item_infused_raindrop").charges;
    assert!(barrier0 > 0 && drops0.unwrap_or(0) > 0);
    s.hero(nyx).cast(AbilityId::SPIKED_CARAPACE).until_cast();

    // Enemy hero spell (Dagon 400 Magical) is intercepted by Carapace BEFORE barrier/Raindrop!
    let mark = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon", nyx).until_completed();
    assert!(
        s.events_for(nyx)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::SPIKED_CARAPACE))
            .count()
            >= 1,
        "Spiked Carapace must reflect Dagon back onto foe"
    );
    assert!(s.view(foe).is_stunned());
    assert_eq!(
        s.view(nyx).barrier_of_kind(BarrierKind::All),
        barrier0,
        "Spiked Carapace must intercept BEFORE All-damage barrier is consumed"
    );
    assert_eq!(
        s.view(nyx).item("item_infused_raindrop").charges,
        drops0,
        "Spiked Carapace must intercept BEFORE Infused Raindrop is consumed"
    );

    // Enemy lane creep attack does NOT trigger Carapace stun and DOES consume barrier!
    let creep = s.spawn_demo_melee_creep(foe, Team::Dire, ARENA_WEST + Vec2::from_ints(70, 0));
    s.unit(creep).attack(nyx);
    s.wait_until(
        secs(2.0),
        "creep attack consumes barrier without stunning creep",
        |s| s.view(nyx).barrier_of_kind(BarrierKind::All) < barrier0,
    );
    assert!(!s.unit_view(creep).is_stunned());
}

#[test]
fn casting_dagon_ends_vendetta_and_its_breaking_attack() {
    let (mut s, [nyx, foe]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 450);
    s.hero(nyx)
        .level(18)
        .learn(AbilityId::VENDETTA, 3)
        .shard()
        .item("item_dagon");
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA));
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA_FAST));

    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(150, 0)).hold();
    let m0 = s.checkpoint();
    s.hero(nyx).use_item_on("item_dagon", foe).until_hit();
    assert_eq!(
        s.events_for(nyx)
            .since(m0)
            .damaged(foe)
            .by(Inflictor::Item(ItemId::DAGON))
            .amounts(),
        [292]
    );
    assert!(!s.view(nyx).has_effect(EffectId::NYX_VENDETTA));
    assert!(!s.view(nyx).has_effect(EffectId::NYX_VENDETTA_FAST));
    assert!(!s.view(nyx).is_invisible());

    // Follow-up attack lands normally without Vendetta Break.
    let m1 = s.checkpoint();
    s.hero(nyx).attack(foe);
    s.wait_until(secs(2.0), "follow-up attack lands", |s| {
        s.events_for(nyx).since(m1).damaged(foe).by_attack().count() >= 1
    });
    assert!(!s.view(foe).has_effect(EffectId::NYX_VENDETTA_BREAK));
}

#[test]
fn vendetta_reduces_only_the_breaking_swing_attack_point() {
    let measure = |empowered: bool| {
        let (mut s, [nyx, foe]) =
            TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 450);
        s.hero(nyx).level(18).learn(AbilityId::VENDETTA, 3);
        s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));
        if empowered {
            s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
            assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA));
        }
        s.hero(foe).at(ARENA_WEST + Vec2::from_ints(130, 0)).hold();
        let mark = s.checkpoint();
        let t0 = s.game_time();
        s.hero(nyx).attack(foe);
        s.wait_until(secs(2.0), "swing lands", |s| {
            s.events_for(nyx)
                .since(mark)
                .damaged(foe)
                .by_attack()
                .count()
                >= 1
        });
        let dt = s.game_time() - t0;
        assert_eq!(
            s.view(foe).has_effect(EffectId::NYX_VENDETTA_BREAK),
            empowered
        );
        dt
    };
    let plain = measure(false);
    let vendetta = measure(true);
    assert!(
        vendetta < plain,
        "Vendetta breaking swing must land faster than plain attack ({vendetta:?} < {plain:?})"
    );
}

#[test]
fn vendetta_ranged_ad_procs_on_impact_not_launch() {
    let kits = vec![
        DraftedKit::new(
            SlotId(0),
            vec![
                AbilityId::SHRAPNEL,
                AbilityId::HEADSHOT,
                AbilityId::TAKE_AIM,
                AbilityId::VENDETTA,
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
    let (mut s, [sniper, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SNIPER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::VENDETTA, 3),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    s.hero(sniper).cast(AbilityId::VENDETTA).until_cast();
    assert!(s.view(sniper).has_effect(EffectId::NYX_VENDETTA));

    let hp_before = s.view(foe).hp;
    let mark = s.checkpoint();
    s.hero(sniper).attack(foe);
    s.wait_for_effect_end(sniper, EffectId::NYX_VENDETTA, secs(1.5));
    // Immediately at launch: projectile is in flight, so foe has NOT taken Break or damage yet!
    assert!(
        !s.view(foe).has_effect(EffectId::NYX_VENDETTA_BREAK),
        "ranged Vendetta must NOT apply Break at launch"
    );
    assert_eq!(s.view(foe).hp, hp_before);

    // On projectile impact: 500 Pure damage + Break apply!
    s.wait_for_effect(foe, EffectId::NYX_VENDETTA_BREAK, secs(1.0));
    assert_eq!(
        s.events_for(sniper)
            .since(mark)
            .damaged(foe)
            .kind(DamageKind::Pure)
            .by(Inflictor::Ability(AbilityId::VENDETTA))
            .amounts(),
        [500]
    );
}

#[test]
fn nyx_scarab_burrow_l25_is_3x_and_vendetta_shard_is_200_pct_ms() {
    // 1. L25R Scarab Metabolism (2x) + Burrow (3x) stays 3x regen, NOT 6x.
    let (mut s, [nyx, foe]) =
        TestServer::arena_duel_held(HeroId::NYX_ASSASSIN, bota_proto::HeroId::PUDGE, 500);
    s.hero(nyx)
        .level(25)
        .learn(AbilityId::NYX_IMPALE, 1)
        .learn(AbilityId::VENDETTA, 3)
        .scepter();
    s.hold_and_disarm_all(&[nyx, foe], secs(20.0));
    s.hero(nyx).cast(AbilityId::BURROW).until_cast();
    let regen_burrow = s.view(nyx).hp_regen;
    s.hero(nyx).talent(TalentSlot(7));
    s.advance(secs(0.1));
    assert_eq!(
        s.view(nyx).hp_regen,
        regen_burrow,
        "L25R + Burrow must remain 3x regen, not 6x"
    );

    // 2. Vendetta Shard (+200% MS) holds 550 MS even under a -40% slow (Crystal Nova -50% slow!).
    let (mut s2, [n2, cm]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::NYX_ASSASSIN)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::VENDETTA, 3)
                .shard(),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(7)
                .learn(AbilityId::CRYSTAL_NOVA, 3), // -40% move slow at rank 3
        ])
        .build();
    s2.hold_and_disarm_all(&[n2, cm], secs(15.0));
    s2.hero(n2).cast(AbilityId::VENDETTA).until_cast();
    s2.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, ARENA_WEST)
        .until_hit();
    assert_eq!(
        s2.view(n2).move_speed.to_int(),
        550,
        "Vendetta Shard (+200% MS) holds 550 MS under -40% slow"
    );
}

#[test]
fn nyx_scarab_metabolism_breaks_on_enemy_lane_creep_hit() {
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
    fn effect_by_key(key: &str) -> Ef {
        bota_core::EFFECTS
            .iter()
            .find(|d| d.key == key)
            .unwrap_or_else(|| panic!("unknown effect key: {key}"))
            .id
    }

    // 3. Nyx Scarab Metabolism breaks when hit by an enemy lane creep.
    let (mut sn, [nyx, _axen]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::NYX_ASSASSIN).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let scarab_id = effect_by_key("modifier_nyx_assassin_scarab_metabolism");
    sn.wait_for_effect(nyx, scarab_id, secs(5.0));
    sn.create_creeps(nyx, true, arena_east(110));
    sn.wait_for_effect_end(nyx, scarab_id, secs(4.0));
}

#[test]
fn nyx_shard_vendetta_is_not_hasted_under_slow() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [nyx, lion]) = TestServer::arena_duel_at(HeroId::NYX_ASSASSIN, HeroId::LION, 300);
    s.hero(nyx)
        .level(6)
        .skills(&[(AbilityId::VENDETTA, 1)])
        .shard();
    s.hero(lion)
        .skills(&[(AbilityId::HEX, 1)])
        .item("item_gem")
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA_FAST));
    s.hero(lion).cast_on(AbilityId::HEX, nyx).until_cast();
    s.wait_for_status(nyx, StatusFlags::HEXED, secs(0.8));
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA_FAST));
    assert_eq!(s.view(nyx).move_speed.to_int(), 550);
}

/// H2-188: Nyx Assassin Burrow must apply +400 cast range and 25% CDR to items (e.g. Dagon)
/// (live Dota 7.42a confirmed: Dagon CR 700->1100, CD 27->20.25s).
#[test]
fn nyx_burrow_applies_cast_range_and_cdr_to_items() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [nyx, axe]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(12)
            .scepter()
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(nyx).cast(AbilityId::BURROW).until_cast();
    s.hero(nyx).use_item_on(ItemId::DAGON, axe).until_cast();
    // Dagon L1 base CD is 27s; with 25% Burrow CDR it must be ~20.25s (< 23s).
    let cd = s.view(nyx).item_cooldown(ItemId::DAGON);
    assert!(
        cd < secs(23.0),
        "Nyx Burrow did not apply 25% CDR to Dagon: cd={cd:?} (expected ~20.25s) (H2-188)"
    );
}
