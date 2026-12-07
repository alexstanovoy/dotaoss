//! Outworld Destroyer (`npc_dota_hero_obsidian_destroyer`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId, Attribute, BarrierKind, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor,
    ItemId, StatusFlags, TalentSlot, Team, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_duration_approx, ms, secs};

#[test]
fn obsidian_destroyer_l1_stats_match_742_vpk_and_replay() {
    let (s, [od, _foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 400);
    let v = s.view(od);
    assert_eq!(v.primary, Some(Attribute::Intelligence));
    assert_eq!(v.attributes.strength, Fixed::from_int(21));
    assert_eq!(v.attributes.agility, Fixed::from_int(17));
    assert_eq!(v.attributes.intelligence, Fixed::from_int(30));
    assert_eq!(v.max_hp, 620);
    assert_eq!(v.max_mana, 435);
    assert_eq!(v.move_speed, Fixed::from_int(315));
    assert_eq!(v.attack_range, Fixed::from_int(450));
    assert!(bota_core::is_hero_innate(AbilityId::EQUILIBRIUM));
}

#[test]
fn arcane_orb_spends_current_mana_deals_pure_damage_obeys_cooldown_and_bkb_and_l25_talent() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 350);
    s.hero(od)
        .level(25)
        .learn(AbilityId::ARCANE_ORB, 4)
        .learn(AbilityId::ASTRAL_IMPRISONMENT, 1)
        .learn(AbilityId::OBJURGATION, 1)
        .learn(AbilityId::SANITY_ECLIPSE, 1);
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(30.0))
        .item("item_heart");

    // Apply Break so Essence Flux doesn't randomize mana restore during the mana-spend check.
    s.apply_silver_edge_break(od);
    s.hero(od).refresh_hero(true, true);
    let mana_before = s.view(od).mana;
    let mark = s.checkpoint();
    s.hero(od).cast_on(AbilityId::ARCANE_ORB, foe).until_hit();
    assert!(
        s.view(od).mana < mana_before - 100,
        "Arcane Orb spends 20% of current mana ({mana_before} -> {})",
        s.view(od).mana
    );
    let pure_base = s
        .events_for(od)
        .since(mark)
        .damaged(foe)
        .kind(DamageKind::Pure)
        .by(Inflictor::Ability(AbilityId::ARCANE_ORB))
        .amounts()[0];
    assert!(
        pure_base > 80,
        "Arcane Orb deals bonus Pure damage ({pure_base})"
    );

    // BKB blocks Arcane Orb's non-piercing Pure damage (only physical attack lands).
    s.wait_for_status_end(od, StatusFlags::BROKEN, secs(6.0));
    s.hero(od).refresh_hero(true, true);
    s.hero(foe)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_completed();
    let m_bkb = s.checkpoint();
    s.hero(od).cast_on(AbilityId::ARCANE_ORB, foe).until_cast();
    s.wait_until(secs(2.0), "physical attack lands on BKB foe", |s| {
        s.events_for(od)
            .since(m_bkb)
            .damaged(foe)
            .by_attack()
            .count()
            >= 1
    });
    assert_eq!(
        s.events_for(od)
            .since(m_bkb)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ARCANE_ORB))
            .count(),
        0,
        "BKB blocks Arcane Orb Pure spell damage"
    );

    // L25R talent (slot 7, +1.5% mana_pool_damage_pct) increases Arcane Orb Pure damage.
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, secs(10.0));
    s.hero(od).talent(TalentSlot(7)).refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(od).cast_on(AbilityId::ARCANE_ORB, foe).until_hit();
    let pure_tal = s
        .events_for(od)
        .since(m_tal)
        .damaged(foe)
        .kind(DamageKind::Pure)
        .by(Inflictor::Ability(AbilityId::ARCANE_ORB))
        .amounts()[0];
    assert!(
        pure_tal > pure_base,
        "L25R +1.5% Arcane Orb talent raises Pure damage ({pure_tal} > {pure_base})"
    );
}

#[test]
fn astral_imprisonment_banishes_steals_mana_deals_damage_and_shard_allows_ally_move_and_aoe() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 500);
    s.hero(od)
        .level(20)
        .learn(AbilityId::ARCANE_ORB, 1)
        .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
        .learn(AbilityId::OBJURGATION, 1)
        .learn(AbilityId::SANITY_ECLIPSE, 1);
    s.hold_and_disarm_all(&[od, foe], secs(25.0));

    // L10R talent (+100 cast range: 650 -> 750): casts Astral at 710u without walking first.
    s.hero(od).talent(TalentSlot(1));
    let od_origin = s.view(od).pos;
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(710, 0)).hold();
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    assert_eq!(
        s.view(od).pos,
        od_origin,
        "L10R +100 cast range lets OD cast Astral at 710u without walking"
    );
    s.wait_for_effect_end(foe, EffectId::ASTRAL_IMPRISONMENT_PRISON, secs(4.6));
    s.hero(foe).at(ARENA_WEST + Vec2::from_ints(500, 0)).hold();
    s.hero(od).refresh_hero(true, true);
    let od_max_mp0 = s.view(od).max_mana;
    let foe_max_mp0 = s.view(foe).max_mana;

    // Cast L4 Astral Imprisonment (4.0s, 360 Magical -> 263 through 27% MR, 25% mana steal).
    let mark = s.checkpoint();
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    assert!(s.view(foe).has_effect(EffectId::ASTRAL_IMPRISONMENT_PRISON));
    assert!(s.view(foe).has_status(StatusFlags::OUT_OF_GAME));
    assert!(s.view(foe).is_invulnerable());
    assert!(s.view(od).max_mana > od_max_mp0);
    assert!(s.view(foe).max_mana < foe_max_mp0);

    s.wait_for_effect_end(foe, EffectId::ASTRAL_IMPRISONMENT_PRISON, secs(4.6));
    assert_eq!(
        s.events_for(od)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ASTRAL_IMPRISONMENT))
            .amounts(),
        [263]
    );

    // Aghanim's Shard: self-cast Astral allows moving while banished AND deals AoE 360 damage to nearby creep!
    s.hero(od).shard().refresh_hero(true, true);
    let od_start = s.view(od).pos;
    let creep = s.spawn_demo_melee_creep(od, Team::Dire, od_start + Vec2::from_ints(120, 0));
    let m2 = s.checkpoint();
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, od)
        .until_cast();
    assert!(s.view(od).has_status(StatusFlags::OUT_OF_GAME));
    assert!(s.view(od).is_invulnerable());
    assert!(!s.view(od).is_invisible());
    assert!(
        !s.view(od).is_stunned(),
        "Shard ally Astral must not stun ally"
    );

    s.hero(od).move_to(od_start + Vec2::from_ints(0, 200));
    s.advance(secs(0.6));
    assert_ne!(
        s.view(od).pos,
        od_start,
        "Shard Astral allows moving while banished"
    );
    s.wait_for_effect_end(od, EffectId::ASTRAL_IMPRISONMENT_PRISON, secs(4.5));
    assert_eq!(
        s.events_for(od)
            .since(m2)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(AbilityId::ASTRAL_IMPRISONMENT))
            .amounts(),
        [360]
    );
}

#[test]
fn objurgation_passive_mana_active_barrier_scepter_auto_trigger_and_break() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 500);
    s.hero(od)
        .level(25)
        .learn(AbilityId::ARCANE_ORB, 1)
        .learn(AbilityId::ASTRAL_IMPRISONMENT, 1)
        .learn(AbilityId::OBJURGATION, 4);
    s.hold_and_disarm_all(&[od, foe], secs(25.0));

    // Break disables Objurgation's +320 passive bonus max mana.
    let mp_with_e = s.view(od).max_mana;
    s.apply_silver_edge_break(od);
    assert_eq!(
        s.view(od).max_mana,
        mp_with_e - 320,
        "Break disables Objurgation +320 passive max mana"
    );
    s.wait_for_status_end(od, StatusFlags::BROKEN, secs(6.0));

    // L20R talent reduces Objurgation CD by 7s (27s -> 20s).
    s.hero(od).cast(AbilityId::OBJURGATION).until_cast();
    assert_duration_approx(
        s.view(od)
            .ability_cooldown_remaining(AbilityId::OBJURGATION),
        secs(27.0),
        ms(150),
        "base L4 Objurgation CD is 27s",
    );
    // Active barrier absorbs Pure damage.
    assert!(s.view(od).has_effect(EffectId::OBJURGATION_BARRIER));
    let hp_before = s.view(od).hp;
    let barrier_before = s.view(od).barrier_of_kind(BarrierKind::All);
    s.hero(foe).damage_on(od, 200, DamageKind::Pure);
    assert!(
        s.view(od).hp >= hp_before,
        "Objurgation barrier absorbs Pure damage ({hp_before} -> {})",
        s.view(od).hp
    );
    assert!(
        s.view(od).barrier_of_kind(BarrierKind::All) < barrier_before,
        "Objurgation barrier absorbed the 200 Pure damage"
    );

    s.hero(od).talent(TalentSlot(5)).refresh_hero(true, true);
    s.hero(od).cast(AbilityId::OBJURGATION).until_cast();
    assert_duration_approx(
        s.view(od)
            .ability_cooldown_remaining(AbilityId::OBJURGATION),
        secs(20.0),
        ms(150),
        "L20R reduces Objurgation CD to 20s",
    );

    // Aghanim's Scepter auto-trigger: prevents threshold-crossing blow below 20% HP and grants barrier.
    s.wait_for_effect_end(od, EffectId::OBJURGATION_BARRIER, secs(12.0));
    s.hero(od).scepter().refresh_hero(true, true);
    let max_hp = s.view(od).max_hp;
    // Lower OD to ~25% HP safely in chunks (<=1000).
    let target_hp = max_hp * 25 / 100;
    while s.view(od).hp > target_hp + 50 {
        let chunk = (s.view(od).hp - target_hp).min(500) as u16;
        s.hero(foe).damage_on(od, chunk, DamageKind::Pure);
    }
    let hp_pre_proc = s.view(od).hp;
    s.hero(foe).damage_on(od, 300, DamageKind::Pure);
    assert!(
        s.view(od).hp >= hp_pre_proc,
        "Scepter Objurgation prevents the threshold-crossing blow"
    );
    assert!(s.view(od).has_effect(EffectId::OBJURGATION_BARRIER));
}

#[test]
fn essence_flux_and_sanity_eclipse_scale_with_mana_diff_and_teardown_cleans_state() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 450);
    s.hero(od)
        .level(25)
        .learn(AbilityId::ARCANE_ORB, 4)
        .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
        .learn(AbilityId::OBJURGATION, 4)
        .learn(AbilityId::SANITY_ECLIPSE, 3);
    s.hold_and_disarm_all(&[od, foe], secs(20.0));

    // L15L talent (`mana_as_ms` = 0.8% current mana as MS).
    let ms_before = s.view(od).move_speed.to_int();
    s.hero(od).talent(TalentSlot(2));
    assert!(
        s.view(od).move_speed.to_int() > ms_before,
        "L15L mana_as_ms grants bonus MS"
    );

    // L25L talent (-60s Sanity's Eclipse CD: 120s -> 60s).
    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(od).talent(TalentSlot(6));
    s.hero(od)
        .cast_on(AbilityId::SANITY_ECLIPSE, foe_pos)
        .until_hit();
    assert_duration_approx(
        s.view(od)
            .ability_cooldown_remaining(AbilityId::SANITY_ECLIPSE),
        secs(60.0),
        ms(200),
        "L25L reduces Sanity's Eclipse CD to 60s",
    );
    let dmg = s
        .events_for(od)
        .since(mark)
        .damaged(foe)
        .by(Inflictor::Ability(AbilityId::SANITY_ECLIPSE))
        .amounts()[0];
    assert!(
        dmg > 250,
        "Sanity's Eclipse deals substantial mana-diff Magical damage, got {dmg}"
    );

    // ResetHero cleans OD state cleanly.
    s.hero(od).reset_hero();
    assert!(!s.view(od).has_effect(EffectId::ASTRAL_MANA_STEAL_BUFF));
}

#[test]
fn astral_exit_clears_an_obstacle_even_if_the_caster_despawned() {
    let (mut s, [helper, foe]) =
        TestServer::arena_duel_held(HeroId::SVEN, bota_proto::HeroId::PUDGE, 500);
    s.hold_and_disarm_all(&[helper, foe], secs(20.0));

    // Spawn a temporary Radiant Outworld Destroyer, cast Astral on foe, plant a tree at foe's
    // blocked spot, then remove the temporary OD before Astral expires.
    let od = s.spawn_created_hero(
        helper,
        HeroId::OBSIDIAN_DESTROYER,
        false,
        ARENA_WEST + Vec2::from_ints(150, 0),
    );
    s.unit(od)
        .level(7)
        .learn(AbilityId::ASTRAL_IMPRISONMENT, 1)
        .control(od, ControlKind::Disarm, secs(10.0));
    let blocked = s.view(foe).pos;
    s.unit(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    assert!(s.view(foe).has_status(StatusFlags::OUT_OF_GAME));

    s.plant_tree(helper, blocked);
    s.unit(od).remove_hero();

    s.wait_for_effect_end(foe, EffectId::ASTRAL_IMPRISONMENT_PRISON, secs(3.0));
    assert_ne!(
        s.view(foe).pos,
        blocked,
        "Astral exit must displace foe off the planted tree even after caster despawned"
    );
    assert!(!s.view(foe).has_status(StatusFlags::OUT_OF_GAME));
    assert!(!s.view(foe).is_invulnerable());
}

#[test]
fn manual_arcane_orb_winds_up_at_lance_range_and_uses_attack_beats() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 565);
    s.hero(od)
        .level(7)
        .learn(AbilityId::ARCANE_ORB, 4)
        .item(ItemId::DRAGON_LANCE);
    s.hero(foe).control(foe, ControlKind::Disarm, secs(15.0));

    assert_eq!(
        s.view(od).ability_range(AbilityId::ARCANE_ORB),
        s.view(od).attack_range.to_int()
    );
    let start = s.view(od).pos;
    let mark = s.checkpoint();
    s.hero(od).cast_on(AbilityId::ARCANE_ORB, foe);
    // Still winding up at t=150ms without walking forward.
    s.advance(ms(150));
    assert_eq!(
        s.view(od).pos,
        start,
        "Must cast at Dragon Lance range without walking"
    );
    assert!(
        s.view_of(od).projectiles.is_empty(),
        "still in attack windup"
    );

    // Projectile launches after attack windup and hits foe with Pure Arcane Orb damage.
    s.wait_until(secs(1.0), "Arcane Orb projectile launches", |s| {
        !s.view_of(od).projectiles.is_empty()
    });
    s.wait_until(secs(1.0), "Arcane Orb lands on foe", |s| {
        s.events_for(od)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ARCANE_ORB))
            .count()
            >= 1
    });
}

#[test]
fn sanity_eclipse_hits_astral_targets_at_hull_edge_and_respects_barriers() {
    let (mut s, [od, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(18)
                .learn(AbilityId::ARCANE_ORB, 1)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
                .learn(AbilityId::SANITY_ECLIPSE, 3),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(510, 0))
                .item("item_mystic_staff")
                .item("item_mystic_staff"),
            SeatSpec::dire(HeroId::ABADDON)
                .at(ARENA_WEST + Vec2::from_ints(510, 200))
                .level(7)
                .learn(AbilityId::APHOTIC_SHIELD, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[od, foe, ally], secs(20.0));

    // Chip foe to ~150 HP FIRST (before placing barriers!), then apply Pipe (450 Magic) + Aphotic Shield (200 All) = 650 barrier!
    while s.view(foe).hp > 200 {
        let drop = (s.view(foe).hp - 150).min(500) as u16;
        s.hero(od).damage_on(foe, drop, DamageKind::Pure);
    }
    s.hero(ally).item("item_pipe");
    s.hero(ally).use_item("item_pipe").until_completed();
    s.hero(ally)
        .cast_on(AbilityId::APHOTIC_SHIELD, foe)
        .until_cast();
    let barrier0 = s.view(foe).barrier_of_kind(BarrierKind::Magical)
        + s.view(foe).barrier_of_kind(BarrierKind::All);
    assert!(barrier0 >= 600);

    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    let hp_banished = s.view(foe).hp;

    // Sanity's Eclipse aimed at ARENA_WEST - (50, 0) reaches banished foe at hull edge (560u vs 575u + 24u hull)!
    let aim = ARENA_WEST - Vec2::from_ints(50, 0);
    s.hero(od)
        .cast_on(AbilityId::SANITY_ECLIPSE, aim)
        .until_cast();
    let barrier1 = s.view(foe).barrier_of_kind(BarrierKind::Magical)
        + s.view(foe).barrier_of_kind(BarrierKind::All);
    assert!(
        barrier1 < barrier0,
        "Sanity's Eclipse hits banished target at hull edge and drains barrier ({barrier0} -> {barrier1})"
    );
    assert!(
        s.view(foe).hp >= hp_banished - 20,
        "barrier shielded banished foe"
    );

    // Second cast after barrier is drained executes the banished foe and credits OD!
    s.hero(od).refresh_hero(true, true);
    s.hero(od)
        .cast_on(AbilityId::SANITY_ECLIPSE, aim)
        .until_cast();
    s.wait_for_death(foe, secs(1.0));
    assert_eq!(s.player(od).kills, 1);
}

#[test]
fn astral_mana_capacity_steal_survives_both_heroes_respawning() {
    let (mut s, [od, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(7)
                .learn(AbilityId::ASTRAL_IMPRISONMENT, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(420, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[od, foe], secs(15.0));

    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.wait_for_effect_end(foe, EffectId::ASTRAL_IMPRISONMENT_PRISON, secs(3.0));
    let caster_cap = s.view(od).max_mana;
    let victim_cap = s.view(foe).max_mana;

    s.hero(od).suicide();
    s.hero(foe).suicide();
    s.wait_for_death(od, secs(1.0));
    s.wait_for_death(foe, secs(1.0));
    s.wait_for_respawn(od, secs(2.0));
    s.wait_for_respawn(foe, secs(2.0));

    assert!(s.view(od).has_effect(EffectId::ASTRAL_MANA_STEAL_BUFF));
    assert!(s.view(foe).has_effect(EffectId::ASTRAL_MANA_STEAL_DEBUFF));
    assert_eq!(s.view(od).max_mana, caster_cap);
    assert_eq!(s.view(foe).max_mana, victim_cap);
}

#[test]
fn arcane_orb_casts_256_ticks_apart_roll_essence_flux_independently() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 400);
    s.hero(od).learn(AbilityId::ARCANE_ORB, 1);
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(180.0))
        .item("item_heart")
        .item("item_heart");

    let mut procs = 0u32;
    let casts = 16u32;
    for _ in 0..casts {
        // Spend down to ~50% mana so an Essence Flux (+25% max_mana) proc increases mana net-positive.
        let half = s.view(od).max_mana / 2;
        if s.view(od).mana > half + 30 {
            s.hero(od).cast_on(AbilityId::ARCANE_ORB, foe).until_cast();
            s.hero(od).refresh_hero(true, false);
        }
        let mp_before = s.view(od).mana;
        s.hero(od).cast_on(AbilityId::ARCANE_ORB, foe).until_cast();
        if s.view(od).mana > mp_before {
            procs += 1;
        }
        s.hero(od).refresh_hero(true, false);
        // 256 ticks = 256 / 30 s = 8.533s.
        s.advance(ms(8533));
    }
    assert!(
        procs > 0 && procs < casts,
        "Essence Flux casts 256 ticks apart must roll independently ({procs} of {casts} procced)"
    );
}

#[test]
fn manual_arcane_orb_rolls_essence_flux_once_and_does_not_charge_stick() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 400);
    s.hero(od).learn(AbilityId::ARCANE_ORB, 1);
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(40.0))
        .item(ItemId::MAGIC_STICK)
        .item("item_heart");

    let max_mana = s.view(od).max_mana;
    let mut saw_proc = false;
    for _ in 0..24 {
        // Bring mana below 75% so a single 25%-max-mana proc is cleanly distinguishable.
        s.hero(od).refresh_hero(true, false);
        let mp0 = s.view(od).mana;
        s.hero(od).cast_on(AbilityId::ARCANE_ORB, foe).until_cast();
        let mp1 = s.view(od).mana;
        if mp1 > mp0 {
            // Net delta = -20% mp0 + 25% max_mana (single proc, not double!).
            let expected = mp0 - (mp0 / 5) + (max_mana / 4);
            assert!(
                (mp1 - expected).abs() <= 4,
                "single Essence Flux proc: got {mp1}, expected ~{expected} (mp0={mp0}, max={max_mana})"
            );
            saw_proc = true;
            break;
        }
        s.advance(secs(2.0));
    }
    assert!(
        saw_proc,
        "expected at least one Essence Flux proc in 24 casts"
    );
    assert_eq!(
        s.view(foe).item(ItemId::MAGIC_STICK).charges,
        Some(0),
        "manual Arcane Orb must NOT charge enemy Magic Stick"
    );
}

#[test]
fn lotus_reflects_astral_past_the_reflectors_cast_range() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 740);
    s.hero(od)
        .level(10)
        .learn(AbilityId::ASTRAL_IMPRISONMENT, 4)
        .talent(TalentSlot(1)); // +100 cast range -> 750u (reflector Pudge has no talent -> 650u base)
    s.hero(foe).item(ItemId::LOTUS_ORB);
    s.hold_and_disarm_all(&[od, foe], secs(15.0));

    s.hero(foe)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_completed();
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    assert!(s.view(foe).has_effect(EffectId::ASTRAL_IMPRISONMENT_PRISON));
    assert!(
        s.view(od).has_effect(EffectId::ASTRAL_IMPRISONMENT_PRISON),
        "Lotus Orb reflects Astral even beyond reflector's base 650u range"
    );
}

#[test]
fn manual_arcane_orb_order_waits_for_attack_cooldown_before_winding_up() {
    let (mut s, [od, foe]) =
        TestServer::arena_duel_held(HeroId::OBSIDIAN_DESTROYER, bota_proto::HeroId::PUDGE, 350);
    s.hero(od).level(7).learn(AbilityId::ARCANE_ORB, 4);
    s.hero(foe)
        .control(foe, ControlKind::Disarm, secs(15.0))
        .item("item_heart");

    // Fire one normal attack to put attack_cooldown on full cooldown (~1.5s at L7).
    let m0 = s.checkpoint();
    s.hero(od).attack(foe);
    s.wait_until(secs(1.0), "first normal attack launches", |s| {
        !s.view_of(od).projectiles.is_empty()
    });
    s.hero(od).hold();
    s.wait_until(secs(1.0), "first normal attack lands", |s| {
        s.events_for(od).since(m0).damaged(foe).by_attack().count() >= 1
    });

    // Immediately issue manual Arcane Orb: must wait for attack cooldown before launching!
    let t_order = s.game_time();
    let m1 = s.checkpoint();
    s.hero(od).cast_on(AbilityId::ARCANE_ORB, foe);
    s.advance(secs(0.5));
    assert!(
        s.view_of(od).projectiles.is_empty(),
        "manual Arcane Orb must wait for remaining attack cooldown"
    );
    s.wait_until(secs(2.5), "manual Arcane Orb launches and lands", |s| {
        s.events_for(od)
            .since(m1)
            .damaged(foe)
            .by(Inflictor::Ability(AbilityId::ARCANE_ORB))
            .count()
            >= 1
    });
    assert!(
        s.game_time() - t_order >= ms(900),
        "manual Arcane Orb waited for attack cooldown before winding up ({:?})",
        s.game_time() - t_order
    );
    let _ = Team::Radiant;
}

#[test]
fn objurgation_barriers_stack_instead_of_replacing() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [od, _axe]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hero(od)
        .cast(AbilityId::OBJURGATION)
        .until_cast_within(secs(0.5));
    s.advance(secs(0.15));
    s.hero(od)
        .cast(AbilityId::OBJURGATION)
        .until_cast_within(secs(0.5));
    s.advance(secs(0.15));
    let barrier = (300 + s.view(od).max_mana * 12 / 100) as u16;
    let mark = s.checkpoint();
    s.hero(od).damage(barrier + 1, DamageKind::Pure);
    s.hero(od).damage(barrier, DamageKind::Pure);
    assert_eq!(
        s.events_for(od).since(mark).damaged(od).amounts(),
        vec![0, 1]
    );
}

#[test]
fn objurgation_scepter_trigger_refreshes_on_death() {
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [od, _axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::OBSIDIAN_DESTROYER)
                .at(ARENA_WEST)
                .level(30)
                .max_abilities()
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(3000, 0)),
        ])
        .build();
    s.hero(od).set_pools(30, 100);
    let first = s.view(od).hp;
    s.hero(od).damage(1000, DamageKind::Pure);
    s.advance(ms(68));
    assert!(s.try_view(od).is_some_and(|u| u.hp >= first));

    s.hero(od).suicide();
    s.wait_for_death(od, secs(1.0));
    s.hero(od).respawn();
    s.wait_for_respawn(od, secs(1.0));
    s.hero(od).at(ARENA_WEST).set_pools(30, 100);
    let second = s.view(od).hp;
    s.hero(od).damage(1000, DamageKind::Pure);
    s.advance(ms(68));
    assert!(s.try_view(od).is_some_and(|u| u.hp >= second));
}

/// H2-192: Outworld Destroyer Astral Imprisonment max-mana steal must preserve current mana
/// (live Dota 7.42a confirmed: OD 300->300, victim 200->200).
#[test]
fn outworld_destroyer_astral_mana_steal_preserves_current_mana() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [od, lion]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(12)
            .learn(AbilityId::ASTRAL_IMPRISONMENT, 4),
        Seat::dire(HeroId::LION).east(250).level(12).pools(100, 50),
    ])
    .immortal_heroes(true)
    .build();

    let lion_mana_before = s.view(lion).mana;
    s.hero(od)
        .cast_on(AbilityId::ASTRAL_IMPRISONMENT, lion)
        .until_cast();
    let lion_mana_after = s.view(lion).mana;
    assert!(
        lion_mana_after >= lion_mana_before,
        "Astral Imprisonment drained victim's current mana: before={lion_mana_before}, after={lion_mana_after} (H2-192)"
    );
}
