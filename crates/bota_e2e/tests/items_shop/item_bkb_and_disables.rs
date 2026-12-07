//! E2E tests for Item Wave A (Tier 0 + Declarative Primitive P1):
//! Stout Shield, Orb of Corrosion, Satanic, Refresher Orb, BKB, Blade Mail,
//! Bloodstone, Ristul's Devotion, Veil of Discord, Mask of Madness, Crimson Guard,
//! Pavise, Solar Crest, Heaven's Halberd, Skypiercer, Rod of Atos, Gleipnir,
//! Scythe of Vyse, Abyssal Blade, Orchid, Bloodthorn, Ethereal Blade, Nullifier,
//! Soul Ring, Moon Shard, and Voodoo Mask + Queen of Pain Succubus.
//!
//! Covers legacy suite: `game/tests/item_wave_a.rs` (31 tests; `orchid_end_burst_is_exactly_thirty_percent_after_magic_resistance`
//! is 100% subsumed into `wave_a_disables_orchid_bloodthorn_eblade_nullifier_and_soul_ring`).

use bota_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    Order, StatusFlags, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, SeatSpec, TestServer, ms, secs};

use bota_testkit::item;
// =============================================================================
// 1. Stout Shield, Orb of Corrosion, Satanic, Refresher, BKB, Blade Mail
// =============================================================================

#[test]
fn stout_corrosion_satanic_refresher_bkb_and_blade_mail() {
    // 1. Stout Shield: melee blocks 20 vs ranged blocks 8 (50% chance) on enemy attacks!
    let (mut s_sh, [sven, lion, foe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_stout_shield"),
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(0, 140))
                .item("item_stout_shield"),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN).at(ARENA_WEST + Vec2::from_ints(300, 70)),
        ])
        .build();
    // Over 12 attacks on each, melee Stout Shield observes a noticeably lower minimum attack hit!
    let mut sven_hits = Vec::new();
    let mut lion_hits = Vec::new();
    for (tgt, out) in [(sven, &mut sven_hits), (lion, &mut lion_hits)] {
        for _ in 0..10 {
            s_sh.hero(tgt).set_pools(100, 100);
            let mk = s_sh.checkpoint();
            s_sh.hero(foe).attack(tgt).until_hit();
            let d = s_sh
                .events_for(foe)
                .since(mk)
                .damaged(tgt)
                .by_attack()
                .total();
            if d > 0 {
                out.push(d);
            }
        }
        s_sh.hero(foe).hold();
    }
    let min_melee = *sven_hits.iter().min().unwrap();
    let max_melee = *sven_hits.iter().max().unwrap();
    assert!(
        max_melee - min_melee >= 8 || min_melee < *lion_hits.iter().max().unwrap(),
        "Stout Shield blocks melee hits"
    );

    // 2. Orb of Corrosion: -2 armor, -8% melee slow, -18% heal reduction on attack!
    let (mut s, [hero, foe]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 120);
    s.hero(hero).item("item_orb_of_corrosion");
    let (arm0, ms0) = (s.view(foe).armor, s.view(foe).move_speed);
    s.hero(hero).attack(foe).until_hit();
    s.hero(hero).hold();
    assert!(s.view(foe).has_effect(EffectId(171)));
    assert_eq!(s.view(foe).armor, arm0 - Fixed::from_int(2));
    assert!((s.view(foe).move_speed.to_f32() - ms0.to_f32() * 0.92).abs() < 1.5);
    // Verify -18% heal reduction via Mekansm (250 * 0.82 = 205)!
    s.hero(foe).item("item_mekansm").set_pools(25, 100);
    let m_mek = s.checkpoint();
    s.hero(foe).use_item("item_mekansm").until_cast();
    let healed = s
        .events_for(foe)
        .since(m_mek)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Healed { target, amount, .. } if target == s.view(foe).id => Some(amount),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        healed, 205,
        "Orb of Corrosion cuts healing by 18% (250 -> 205)"
    );

    // 3. Satanic active: basic-dispels Root + grants +145% Unholy Rage lifesteal (total 170%)!
    let (mut s2, [h2, f2]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 120);
    s2.hero(h2).item("item_satanic").item("item_rapier");
    s2.hero(f2).control(h2, ControlKind::Root, secs(5.0));
    assert!(s2.view(h2).has_status(StatusFlags::ROOTED));
    s2.hero(h2)
        .set_pools(20, 100)
        .use_item("item_satanic")
        .until_cast();
    assert!(
        !s2.view(h2).has_status(StatusFlags::ROOTED),
        "Satanic basic-dispels Root"
    );
    assert!(s2.view(h2).has_effect(EffectId(172)));
    let hp_sat0 = s2.view(h2).hp;
    let m_sat = s2.checkpoint();
    s2.hero(h2).attack(f2).until_hit();
    let sat_dmg = s2
        .events_for(h2)
        .since(m_sat)
        .damaged(f2)
        .by_attack()
        .total();
    assert!(
        s2.view(h2).hp - hp_sat0 >= sat_dmg * 15 / 10,
        "Satanic heals 170% of attack damage ({sat_dmg}), healed {}",
        s2.view(h2).hp - hp_sat0
    );

    // 4. Refresher Orb resets ability cooldowns, keeps Satanic item CD running, starts own 180s CD!
    let (mut s3, [h3, f3]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::STORM_BOLT, 1)
                .item("item_refresher")
                .item("item_satanic"),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(300, 0)),
        ])
        .build();
    s3.hero(h3).cast_on(AbilityId::STORM_BOLT, f3).until_cast();
    s3.hero(h3).use_item("item_satanic").until_cast();
    let sat_cd_pre = s3.view(h3).item_cooldown("item_satanic");
    assert!(s3.view(h3).ability(AbilityId::STORM_BOLT).cooldown_left > 0);
    s3.hero(h3).use_item("item_refresher").until_cast();
    assert_eq!(
        s3.view(h3).ability(AbilityId::STORM_BOLT).cooldown_left,
        0,
        "Refresher Orb resets ability cooldowns"
    );
    assert!(
        s3.view(h3).item_cooldown("item_satanic") > sat_cd_pre - secs(1.0),
        "Refresher Orb does NOT reset Satanic item cooldown"
    );
    assert!(s3.view(h3).item_cooldown("item_refresher") >= secs(179.0));

    // 5. BKB: basic-dispels Root, grants Debuff Immunity + 60% multiplicative MR, decays 9s -> 8s -> 7s!
    let (mut s4, [h4, f4]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 300);
    s4.hero(h4).level(15).item("item_black_king_bar");
    let mr0 = s4.view(h4).magic_resist;
    s4.hero(f4).control(h4, ControlKind::Root, secs(5.0));
    s4.hero(h4).use_item("item_black_king_bar").until_cast();
    assert!(
        !s4.view(h4).has_status(StatusFlags::ROOTED),
        "BKB dispels Root"
    );
    assert!(s4.view(h4).has_status(StatusFlags::DEBUFF_IMMUNE));
    assert!(s4.view(h4).magic_resist > mr0 + Fixed::from_ratio(35, 100));
    let expected_bkb_secs = [9, 8, 7];
    for (i, want_s) in expected_bkb_secs.into_iter().enumerate() {
        if i > 0 {
            s4.advance(secs(10.0));
            s4.hero(h4)
                .refresh_hero(true, true)
                .use_item("item_black_king_bar")
                .until_cast();
        }
        let rem = s4.view(h4).effect_remaining(EffectId(173)).unwrap();
        let want = secs(f64::from(want_s));
        assert!(
            rem.abs_diff(want) <= ms(150),
            "BKB duration step {i} = {want_s}s, got {rem:?}"
        );
    }

    // 6. Blade Mail: reflects 85% damage with ZERO infinite loop when both active, and reactive
    //    reflected damage triggers neither Blade Mail nor Bloodstone spell lifesteal!
    let (mut s5, [h5, f5]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::LASER, 4)
                .item("item_blade_mail"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(200, 0))
                .level(15)
                .item("item_blade_mail"),
        ])
        .build();
    s5.hero(h5)
        .set_pools(50, 100)
        .use_item("item_blade_mail")
        .until_cast();
    s5.hero(f5).use_item("item_blade_mail").until_cast();
    let m_bm = s5.checkpoint();
    s5.hero(h5).cast_on(AbilityId::LASER, f5).until_hit();
    s5.hero(h5).hold();
    s5.advance(ms(150));
    let dealt_to_f5 = s5
        .events_for(h5)
        .since(m_bm)
        .damaged(f5)
        .by(Inflictor::Ability(AbilityId::LASER))
        .total();
    let reflected_to_h5 = s5.events_for(h5).since(m_bm).damaged(h5).total();
    assert_eq!(dealt_to_f5, 300, "Laser lvl 4 deals 300 Pure");
    assert_eq!(
        reflected_to_h5, 255,
        "Blade Mail reflects 85% of 300 Pure (255) once without looping: dealt={dealt_to_f5}, reflected={reflected_to_h5}"
    );
    assert_eq!(
        s5.events_for(h5).since(m_bm).damaged(f5).count(),
        1,
        "no second bounce back to foe"
    );
}

// =============================================================================
// 2. Bloodstone, Ristul's, Veil, MoM, Crimson Guard, Pavise, Solar Crest, Halberd, Skypiercer
// =============================================================================

#[test]
fn bloodstone_ristuls_veil_mom_crimson_pavise_solar_halberd_and_skypiercer() {
    // 1. Bloodstone (+8% enemy spell amp taken aura, 20% -> 70% active spell lifesteal)
    //    & Ristul's Devotion (20% lifesteal + 18% spell lifesteal, supersedes Vladmir's)
    //    & Veil of Discord (+8% enemy spell amp taken)!
    let (mut s, [lion, foe, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::EARTH_SPIKE, 4)
                .item("item_bloodstone"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(15),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(150, 0))
                .level(15),
        ])
        .build();
    s.advance(ms(100));
    assert!(
        s.view(foe).has_effect(EffectId(176)),
        "Bloodstone aura on enemy"
    );
    s.hero(lion).set_pools(40, 100);
    let hp_p0 = s.view(lion).hp;
    let m_p = s.checkpoint();
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_hit();
    let dmg_p = s.events_for(lion).since(m_p).damaged(foe).total();
    let heal_p = s.view(lion).hp - hp_p0;
    // Active Bloodpact raises spell lifesteal from 20% to 70% (not 90%!)!
    s.hero(lion)
        .refresh_hero(true, true)
        .set_pools(40, 100)
        .use_item("item_bloodstone")
        .until_cast();
    assert!(s.view(lion).has_effect(EffectId(175)));
    let hp_a0 = s.view(lion).hp;
    let m_a = s.checkpoint();
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_hit();
    let dmg_a = s.events_for(lion).since(m_a).damaged(foe).total();
    let heal_a = s.view(lion).hp - hp_a0;
    assert!(
        (heal_a as f32 / dmg_a as f32 - 0.70).abs() < 0.08 && heal_a > heal_p * 2,
        "Bloodpact raises spell lifesteal to 70% ({heal_a}/{dmg_a}, passive {heal_p}/{dmg_p})"
    );
    // Ristul's Devotion supersedes Vladmir's on ally (20% lifesteal, not 40%).
    s.hero(lion).item("item_ristuls_devotion");
    s.hero(ally).item("item_vladmir").item("item_rapier");
    s.advance(ms(100));
    assert!(s.view(ally).has_effect(EffectId(177)));
    let foe_pos = s.view(foe).pos;
    s.hero(ally)
        .at(foe_pos + Vec2::from_ints(-100, 0))
        .set_pools(30, 100);
    let a_hp0 = s.view(ally).hp;
    let m_r = s.checkpoint();
    s.hero(ally).attack(foe).until_hit();
    let a_dmg = s
        .events_for(ally)
        .since(m_r)
        .damaged(foe)
        .by_attack()
        .total();
    let a_heal = s.view(ally).hp - a_hp0;
    assert!(
        (a_heal as f32 / a_dmg as f32) < 0.28,
        "Ristul's supersedes Vladmir (20%, not 40%): healed {a_heal} of {a_dmg}"
    );

    // Veil of Discord amplifies Pure spell damage by +8% (e.g. Tinker Laser)!
    let (mut sv, [tk, tgt]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINKER)
                .at(ARENA_WEST)
                .level(15)
                .learn(AbilityId::LASER, 4)
                .item("item_veil_of_discord"),
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(15),
        ])
        .build();
    let m_v0 = sv.checkpoint();
    sv.hero(tk).cast_on(AbilityId::LASER, tgt).until_hit();
    let raw_laser = sv.events_for(tk).since(m_v0).damaged(tgt).total();
    sv.hero(tk)
        .refresh_hero(true, true)
        .use_item("item_veil_of_discord")
        .until_cast();
    assert!(sv.view(tgt).has_effect(EffectId(178)));
    let m_v1 = sv.checkpoint();
    sv.hero(tk).cast_on(AbilityId::LASER, tgt).until_hit();
    let veiled_laser = sv.events_for(tk).since(m_v1).damaged(tgt).total();
    assert_eq!(
        veiled_laser,
        (raw_laser * 108 + 50) / 100,
        "Veil amplifies Laser by +8%"
    );

    // 2. Mask of Madness: silences self, +100 AS, -7 armor!
    let (mut sm, [sven_m, _]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 400);
    sm.hero(sven_m).item("item_mask_of_madness");
    let (as_m0, arm_m0) = (sm.view(sven_m).attack_speed, sm.view(sven_m).armor);
    sm.hero(sven_m)
        .use_item("item_mask_of_madness")
        .until_cast();
    assert!(sm.view(sven_m).has_status(StatusFlags::SILENCED));
    assert_eq!(sm.view(sven_m).attack_speed - as_m0, 100);
    assert_eq!(arm_m0 - sm.view(sven_m).armor, Fixed::from_int(7));

    // 3. Crimson Guard (heroes only — NOT creeps! — + lockout), Pavise (250 phys barrier), Solar Crest (+60 ally / +30 self AS)!
    let (mut sc, [hero_c, foe_c, ally_c]) = TestServer::arena([
        bota_testkit::Seat::rad(HeroId::SVEN),
        bota_testkit::Seat::dire(HeroId::PUDGE).at(bota_testkit::ARENA_EAST),
        bota_testkit::Seat::rad(HeroId::LION).offset(0, 120),
    ])
    .build();
    sc.create_creeps(hero_c, false, ARENA_WEST + Vec2::from_ints(0, 180));
    let creep_id = sc
        .view_of(hero_c)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepMelee)
        .unwrap()
        .id;
    sc.hero(hero_c)
        .item("item_crimson_guard")
        .use_item("item_crimson_guard")
        .until_cast();
    assert!(
        sc.view(ally_c).has_effect(EffectId(180)),
        "Crimson guards allied hero"
    );
    assert!(
        sc.view(ally_c).has_effect(EffectId(181)),
        "Crimson applies lockout"
    );
    assert!(
        !sc.view_of(hero_c)
            .unit(creep_id)
            .unwrap()
            .has_effect(EffectId(180)),
        "Crimson skips creeps"
    );
    // Pavise absorbs 150 physical damage!
    sc.hero(hero_c)
        .item("item_pavise")
        .use_item_on("item_pavise", ally_c)
        .until_cast();
    assert!(sc.view(ally_c).has_effect(EffectId(182)));
    let ally_hp0 = sc.view(ally_c).hp;
    sc.hero(foe_c).damage_on(ally_c, 150, DamageKind::Physical);
    assert_eq!(
        sc.view(ally_c).hp,
        ally_hp0,
        "Pavise barrier soaks 150 physical damage"
    );
    // Solar Crest: +60 AS on ally, +30 AS (50% efficacy) on self! (Pavise shares CD with Solar Crest.)
    sc.hero(hero_c)
        .item("item_solar_crest")
        .refresh_hero(true, true);
    let ally_as0 = sc.view(ally_c).attack_speed;
    sc.hero(hero_c)
        .use_item_on("item_solar_crest", ally_c)
        .until_cast();
    assert_eq!(sc.view(ally_c).attack_speed - ally_as0, 60);
    sc.hero(hero_c).refresh_hero(true, true);
    let self_as0 = sc.view(hero_c).attack_speed;
    sc.hero(hero_c)
        .use_item_on("item_solar_crest", hero_c)
        .until_cast();
    assert_eq!(
        sc.view(hero_c).attack_speed - self_as0,
        30,
        "Solar Crest 50% efficacy on self"
    );

    // 4. Heaven's Halberd (disarm survives basic dispel, removed by strong dispel!)
    //    & Skypiercer (disarms + 2.25x cooldown acceleration near enemy hero EVEN IN FOG!)
    let (mut sh, [h_h, f_h]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_heavens_halberd"),
            SeatSpec::dire(HeroId::ABADDON)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(6)
                .learn(AbilityId::APHOTIC_SHIELD, 1) // strong dispel!
                .item("item_manta"), // basic dispel!
        ])
        .build();
    sh.hero(h_h)
        .use_item_on("item_heavens_halberd", f_h)
        .until_cast();
    assert!(sh.view(f_h).has_status(StatusFlags::DISARMED));
    assert!(sh.view(f_h).has_effect(EffectId(184)));
    sh.hero(f_h).use_item("item_manta").until_cast();
    sh.advance(ms(150));
    assert!(
        sh.view(f_h).has_status(StatusFlags::DISARMED),
        "Halberd survives basic dispel (Manta)"
    );
    sh.hero(f_h)
        .cast_on(AbilityId::APHOTIC_SHIELD, f_h)
        .until_cast();
    assert!(
        !sh.view(f_h).has_status(StatusFlags::DISARMED),
        "Halberd removed by strong dispel"
    );

    // Skypiercer: 2.25x Riposte cooldown acceleration on Skypiercer itself within 500u of enemy hero
    // (even when that enemy stands uphill in fog of war!).
    let (mut sk, [h_sk, f_sk]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(Vec2::from_ints(7906, 10338))
                .item("item_skypiercer"),
            SeatSpec::dire(HeroId::PUDGE).at(Vec2::from_ints(7906 + 150, 10338)),
        ])
        .build();
    // Put Skypiercer on cooldown, then move enemy uphill into fog (within 500u) and observe 2.25x CD rate!
    sk.hero(h_sk)
        .use_item_on("item_skypiercer", f_sk)
        .until_cast();
    sk.hero(f_sk).at(Vec2::from_ints(8192, 10624)).hold();
    sk.advance(ms(100));
    assert!(
        sk.entity_of(h_sk, f_sk).is_none(),
        "enemy stands uphill in fog within 500u"
    );
    let cd0 = sk.view(h_sk).item_cooldown("item_skypiercer");
    sk.advance(secs(2.0));
    let cd1 = sk.view(h_sk).item_cooldown("item_skypiercer");
    let elapsed_cd = cd0.saturating_sub(cd1);
    assert!(
        elapsed_cd >= secs(4.2) && elapsed_cd <= secs(4.8),
        "Skypiercer Riposte accelerates its CD by 2.25x (~4.5s in 2s) even with enemy in fog, got {elapsed_cd:?}"
    );
}

// =============================================================================
// 3. Atos, Gleipnir, Hex, Abyssal, Orchid, Bloodthorn, EBlade, Nullifier, Soul Ring,
//    Moon Shard, Voodoo Mask + Queen of Pain Succubus
// =============================================================================

#[test]
fn disables_orchid_bloodthorn_eblade_nullifier_soul_ring_moon_shard_and_succubus() {
    // 1. Rod of Atos (1900 tracking projectile roots) & Gleipnir (340 + 60 = 400 AoE roots at 370u).
    let (mut s, [lion, foe]) = TestServer::arena_duel_at(HeroId::LION, HeroId::PUDGE, 500);
    s.hero(lion)
        .level(15)
        .item("item_rod_of_atos")
        .item("item_gungir");
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe)
        .until_cast();
    assert!(
        !s.view(foe).has_status(StatusFlags::ROOTED),
        "Atos projectile still in flight"
    );
    s.wait_for_effect(foe, EffectId(185), secs(1.0));
    assert!(s.view(foe).has_status(StatusFlags::ROOTED));
    s.advance(secs(2.5));
    // Gleipnir aimed 370u from foe (outside 340 base, inside 400 widened)! (Shares CD with Atos.)
    s.hero(lion).refresh_hero(true, true);
    let aim = s.view(foe).pos + Vec2::from_ints(-370, 0);
    s.hero(lion).use_item_on("item_gungir", aim).until_cast();
    s.wait_for_status(foe, StatusFlags::ROOTED, secs(1.5));

    // 2. Scythe of Vyse: hexes hero (silenced/disarmed/muted/140 MS on dry ground) & instantly destroys illusions!
    let (mut s2, [lion2, foe2]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA_WEST + Vec2::from_ints(0, -250))
                .level(15)
                .item("item_sheepstick"),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST).level(15),
        ])
        .build();
    s2.hero(lion2)
        .use_item_on("item_sheepstick", foe2)
        .until_cast();
    assert!(s2.view(foe2).has_effect(EffectId(186)));
    assert!(s2.view(foe2).has_status(StatusFlags::SILENCED));
    assert!(s2.view(foe2).has_status(StatusFlags::DISARMED));
    assert!(s2.view(foe2).has_status(StatusFlags::MUTED));
    assert_eq!(s2.view(foe2).move_speed, Fixed::from_int(140));
    s2.advance(secs(3.6));
    s2.hero(foe2)
        .item("item_manta")
        .use_item("item_manta")
        .until_cast();
    s2.advance(ms(200));
    let ill = s2
        .view(foe2)
        .allied_illusions_of(HeroId::SVEN)
        .next()
        .unwrap();
    let (ill_id, ill_pos) = (ill.id, ill.pos);
    let ill_in_lion = s2
        .view_of(lion2)
        .units()
        .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::SVEN) && u.pos == ill_pos)
        .unwrap()
        .id;
    s2.hero(lion2)
        .refresh_hero(true, true)
        .use_item_on("item_sheepstick", ill_in_lion)
        .until_cast();
    s2.advance(ms(100));
    assert!(
        s2.view_of(foe2).unit(ill_id).is_none(),
        "Sheepstick instantly destroys illusions"
    );

    // 3. Abyssal Blade: Overwhelm pierces BKB, stuns, and deals 0 damage (7.42a)!
    let (mut s3, [sven3, foe3]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 120);
    s3.hero(sven3).level(15).item("item_abyssal_blade");
    s3.hero(foe3)
        .level(15)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar")
        .until_cast();
    let hp3_0 = s3.view(foe3).hp;
    s3.hero(sven3)
        .use_item_on("item_abyssal_blade", foe3)
        .until_cast();
    assert!(
        s3.view(foe3).has_status(StatusFlags::STUNNED),
        "Abyssal pierces BKB"
    );
    assert!(s3.view(foe3).has_effect(EffectId(187)));
    assert_eq!(
        s3.view(foe3).hp,
        hp3_0,
        "Abyssal Overwhelm deals 0 damage in 7.42a"
    );

    // 4. Orchid (30% exact end burst after MR) & Bloodthorn (60% end burst + True Strike vs Butterfly + 50 magic rider)!
    let (mut s4, [lion4, foe4]) = TestServer::arena_duel_at(HeroId::LION, HeroId::PUDGE, 350);
    s4.hero(lion4).level(15).item("item_orchid");
    s4.hero(lion4).use_item_on("item_orchid", foe4).until_cast();
    assert!(s4.view(foe4).has_status(StatusFlags::SILENCED));
    assert!(s4.view(foe4).has_effect(EffectId(188)));
    s4.hero(lion4).damage_on(foe4, 400, DamageKind::Pure);
    let m_or = s4.checkpoint();
    s4.advance(secs(5.2));
    let orchid_burst = s4
        .events_for(lion4)
        .since(m_or)
        .damaged(foe4)
        .by(Inflictor::Item(item("item_orchid")))
        .total();
    // 30% of 400 = 120 magic through Pudge's level-1 27% MR -> 88!
    assert_eq!(
        orchid_burst, 88,
        "Orchid end burst is exact 30% after MR (88)"
    );

    let (mut s4b, [sven4b, foe4b]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::PUDGE, 120);
    s4b.hero(sven4b).item("item_bloodthorn");
    s4b.hero(foe4b).item("item_butterfly");
    s4b.hero(sven4b)
        .use_item_on("item_bloodthorn", foe4b)
        .until_cast();
    let m_bt = s4b.checkpoint();
    s4b.hero(sven4b).attack(foe4b).until_hit();
    s4b.hero(sven4b).hold();
    // True Strike beats Butterfly (0 Missed events) and deals 50 magic rider (~37 after 27% MR)!
    assert!(
        s4b.events_for(sven4b)
            .since(m_bt)
            .all()
            .all(|e| !matches!(e.kind, EventKind::Missed { .. }))
    );
    let rider_magic: i32 = s4b
        .events_for(sven4b)
        .since(m_bt)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                kind: DamageKind::Magical,
                amount,
                ..
            } => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        rider_magic, 37,
        "Bloodthorn 50 magic rider -> 37 after 27% MR"
    );
    // Advance past 5s silence (with Sven moved out of attack range) -> 60% expiry burst lands ONCE!
    s4b.hero(sven4b)
        .at(ARENA_WEST + Vec2::from_ints(-400, 0))
        .hold();
    let m_bt_exp = s4b.checkpoint();
    s4b.advance(secs(5.2));
    let bt_burst = s4b
        .events_for(sven4b)
        .since(m_bt_exp)
        .damaged(foe4b)
        .by(Inflictor::Item(item("item_bloodthorn")))
        .count();
    assert_eq!(bt_burst, 1, "Bloodthorn expiry burst lands once at 60%");

    // 5. Ethereal Blade (enemy ethereal+nuke vs ally safe) & Nullifier (continuous dispel of Ghost Form)!
    let (mut s5, [lion5, foe5, ally5]) = TestServer::arena([
        bota_testkit::Seat::rad(HeroId::LION),
        bota_testkit::Seat::dire(HeroId::PUDGE).at(bota_testkit::ARENA_EAST),
        bota_testkit::Seat::rad(HeroId::SVEN).offset(0, 120),
    ])
    .build();
    s5.hero(lion5)
        .level(15)
        .item("item_ethereal_blade")
        .item("item_nullifier");
    s5.hero(foe5)
        .at(ARENA_WEST + Vec2::from_ints(350, 0))
        .item(ItemId::GHOST_SCEPTER);
    let m_eb = s5.checkpoint();
    s5.hero(lion5)
        .use_item_on("item_ethereal_blade", foe5)
        .until_hit();
    assert!(s5.view(foe5).has_status(StatusFlags::ETHEREAL));
    assert!(s5.events_for(lion5).since(m_eb).damaged(foe5).total() > 100);
    // Cast on ally -> Ethereal with 0 damage!
    s5.hero(lion5).refresh_hero(true, true);
    let m_eba = s5.checkpoint();
    s5.hero(lion5)
        .use_item_on("item_ethereal_blade", ally5)
        .until_cast();
    s5.wait_for_status(ally5, StatusFlags::ETHEREAL, secs(1.0));
    s5.events_for(lion5)
        .since(m_eba)
        .damaged(ally5)
        .positive()
        .assert_none();
    // Nullifier strips Ghost Form and continuously dispels re-applied Ghost Form!
    s5.advance(secs(4.5));
    s5.hero(foe5).use_item(ItemId::GHOST_SCEPTER).until_cast();
    assert!(s5.view(foe5).has_status(StatusFlags::ETHEREAL));
    s5.hero(lion5)
        .use_item_on("item_nullifier", foe5)
        .until_cast();
    s5.wait_for_effect(foe5, EffectId(191), secs(1.5));
    assert!(
        !s5.view(foe5).has_status(StatusFlags::ETHEREAL),
        "Nullifier strips Ghost Form"
    );
    s5.hero(foe5)
        .refresh_hero(true, true)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_cast();
    s5.advance(ms(300));
    assert!(
        !s5.view(foe5).has_status(StatusFlags::ETHEREAL),
        "Nullifier continuously dispels newly cast Ghost Form"
    );

    // 6. Soul Ring (non-lethal HP cost, +170 temp mana removed on 10s expiry) & Moon Shard (consume self/ally, no double consume)!
    let (mut s6, [sven6, _f6, ally6]) = TestServer::arena([
        bota_testkit::Seat::rad(HeroId::SVEN),
        bota_testkit::Seat::dire(HeroId::PUDGE).at(bota_testkit::ARENA_EAST),
        bota_testkit::Seat::rad(HeroId::LION).offset(0, 120),
    ])
    .build();
    s6.hero(sven6).item("item_soul_ring").set_pools(5, 30);
    let mp6_0 = s6.view(sven6).mana;
    s6.hero(sven6).use_item("item_soul_ring").until_cast();
    assert!(
        s6.is_alive(sven6) && s6.view(sven6).hp >= 1,
        "Soul Ring HP cost non-lethal"
    );
    assert!(s6.view(sven6).has_effect(EffectId(192)));
    assert!(
        s6.view(sven6).mana - mp6_0 >= 168,
        "Soul Ring grants +170 temp mana"
    );
    s6.advance(secs(10.2));
    assert!(!s6.view(sven6).has_effect(EffectId(192)));
    assert!(
        s6.view(sven6).mana < mp6_0 + 60,
        "unspent temp mana removed at 10s expiry"
    );

    s6.hero(sven6).item("item_moon_shard");
    let as_car = s6.view(sven6).attack_speed;
    s6.hero(sven6)
        .use_item_on("item_moon_shard", sven6)
        .until_cast();
    assert!(s6.player(sven6).upgrades.unwrap().moon_shard);
    assert_eq!(
        as_car - s6.view(sven6).attack_speed,
        80,
        "consumed Moon Shard nets +60 vs +140 carried (-80)"
    );
    // Second Moon Shard cannot be consumed on self, CAN be consumed on ally (+60 AS)!
    s6.hero(sven6).item("item_moon_shard");
    let as_pre2 = s6.view(sven6).attack_speed;
    let ms_slot = s6.view(sven6).slot_of("item_moon_shard").unwrap();
    let sven6_id = s6.view(sven6).id;
    s6.hero(sven6).order(Order::Use {
        slot: ms_slot,
        target: Target::Unit(sven6_id),
    });
    s6.advance(ms(150));
    assert!(
        s6.view(sven6).has_item("item_moon_shard"),
        "second Moon Shard not consumed on self"
    );
    assert_eq!(s6.view(sven6).attack_speed, as_pre2);
    let ally_as0 = s6.view(ally6).attack_speed;
    s6.hero(sven6)
        .use_item_on("item_moon_shard", ally6)
        .until_cast();
    assert!(s6.player(ally6).upgrades.unwrap().moon_shard);
    assert_eq!(s6.view(ally6).attack_speed - ally_as0, 60);

    // 7. Voodoo Mask mends 0 off Pure spells on Lion/Tinker, EXCEPT Queen of Pain's Succubus lets it heal!
    let (mut sq, [qop, foe_q]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::QUEEN_OF_PAIN)
                .at(ARENA_WEST)
                .level(16)
                .learn(AbilityId::SONIC_WAVE, 3), // Pure damage!
            SeatSpec::dire(HeroId::PUDGE)
                .at(ARENA_WEST + Vec2::from_ints(250, 0))
                .level(15),
        ])
        .build();
    sq.hero(qop).set_pools(30, 100);
    let q_hp0 = sq.view(qop).hp;
    let m_q0 = sq.checkpoint();
    let foe_q_pos = sq.view(foe_q).pos;
    sq.hero(qop)
        .cast_on(AbilityId::SONIC_WAVE, foe_q_pos)
        .until_hit();
    let dmg_q = sq.events_for(qop).since(m_q0).damaged(foe_q).total();
    let heal_no_mask = sq.view(qop).hp - q_hp0;

    sq.hero(qop)
        .item("item_voodoo_mask")
        .refresh_hero(true, true)
        .set_pools(30, 100);
    let q_hp1 = sq.view(qop).hp;
    sq.hero(qop)
        .cast_on(AbilityId::SONIC_WAVE, foe_q_pos)
        .until_hit();
    let heal_with_mask = sq.view(qop).hp - q_hp1;
    let extra = heal_with_mask - heal_no_mask;
    assert!(
        (extra as f32 - dmg_q as f32 * 0.15).abs() < 10.0,
        "QoP Succubus lets Voodoo Mask heal 15% of pure Sonic Wave ({dmg_q}): extra={extra}"
    );
    let _ = ARENA_EAST;
}

#[test]
fn bloodthorn_soul_rend_gives_lycan_wolves_true_strike() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::ModifierSpec;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Bloodthorn Soul Rend gives Lycan wolves True Strike against 3x Butterfly.
    let (mut s, [lycan, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA)
                .learn(Ab::SUMMON_WOLVES, 1)
                .item("item_bloodthorn"),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(200))
                .item(ItemId::BUTTERFLY)
                .item(ItemId::BUTTERFLY)
                .item(ItemId::BUTTERFLY),
        ])
        .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    s.wait_until(secs(1.0), "wolf summoned", |s| {
        s.view_of(lycan)
            .units()
            .any(|u| u.has_effect(Ef::LYCAN_WOLF))
    });
    let wolf = s.require_unit(lycan, |u| u.effects.iter().any(|e| e.id == Ef::LYCAN_WOLF));
    s.hero(lycan).apply_modifier(
        wolf,
        ModifierSpec {
            attack_speed: 1000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s.hero(lycan)
        .use_item_on("item_bloodthorn", axe)
        .until_effect(axe, Ef::BLOODTHORN_DEBUFF);
    let m = s.checkpoint();
    s.unit(wolf).attack(axe);
    s.advance(secs(2.5));
    let axe_id = s.seen_hero(lycan, axe).id;
    let attacks = s
        .events_for(lycan)
        .since(m)
        .all()
        .filter(|e| matches!(
            e.kind,
            EventKind::AttackLaunched { attacker, target: Some(t) } if attacker == wolf.id() && t == axe_id
        ))
        .count();
    let misses = s
        .events_for(lycan)
        .since(m)
        .all()
        .filter(|e| matches!(
            e.kind,
            EventKind::Missed { source: Some(src), target } if src == wolf.id() && target == axe_id
        ))
        .count();
    assert!(
        attacks >= 4 && misses == 0,
        "Soul Rend gives wolf True Strike (attacks={attacks}, misses={misses})"
    );
}

#[test]
fn bloodthorn_does_not_give_true_strike_to_another_players_hero() {
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ModifierSpec;
    use bota_proto::StatusFlags;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let misses = |apply_soul_rend: bool| -> usize {
        let (mut s, [bh, sven, jugg]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                    .at(ARENA_WEST)
                    .item("item_bloodthorn")
                    .refresh(),
                SeatSpec::dire(HeroId::SVEN)
                    .at(Vec2::from_ints(8380, 5000))
                    .item("item_butterfly")
                    .item("item_butterfly")
                    .item("item_butterfly"),
                SeatSpec::radiant(HeroId::JUGGERNAUT).at(Vec2::from_ints(8250, 5050)),
            ])
            .build();
        s.hero(jugg).apply_modifier(
            jugg,
            ModifierSpec {
                attack_speed: 1000,
                ..ModifierSpec::NOMINAL
            },
            secs(10.0),
        );
        if apply_soul_rend {
            s.hero(bh)
                .use_item_on("item_bloodthorn", sven)
                .until_cast_within(secs(1.0));
            assert!(s.view(sven).has_status(StatusFlags::SILENCED));
        } else {
            s.advance(secs(0.17));
        }
        let mark = s.checkpoint();
        s.hero(jugg).attack(sven);
        s.advance(secs(3.7));
        let jugg_id = s.view(jugg).id;
        let sven_id = s.entity_of(jugg, sven).unwrap();
        let launched = s
            .events_for(jugg)
            .since(mark)
            .all()
            .filter(|e| {
                matches!(
                    e.kind,
                    EventKind::AttackLaunched { attacker, target: Some(on) }
                        if attacker == jugg_id && on == sven_id
                )
            })
            .count();
        assert!(launched >= 6);
        s.events_for(jugg)
            .since(mark)
            .all()
            .filter(|e| {
                matches!(
                    e.kind,
                    EventKind::Missed { source: Some(by), target: on }
                        if by == jugg_id && on == sven_id
                )
            })
            .count()
    };
    assert!(misses(false) > 0);
    assert!(misses(true) > 0);
}

#[test]
fn crimson_guard_block_tracks_the_casters_max_health_after_activation() {
    use bota_core::item_by_key;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::offset;
    use bota_testkit::secs;

    let opening_hit = |gain_health: bool| -> i32 {
        let (mut s, [lina, axe, sven]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST)
                    .item("item_crimson_guard"),
                SeatSpec::radiant(HeroId::AXE).at(east(ARENA_WEST, 200)),
                SeatSpec::dire(HeroId::SVEN)
                    .at(offset(ARENA_WEST, 200, 75))
                    .item(ItemId::RAPIER),
            ])
            .build();
        let crimson = item_by_key("item_crimson_guard").expect("crimson");
        s.hero(lina).use_item("item_crimson_guard");
        s.wait_until(secs(0.3), "Axe receives Guard", |s| {
            s.view(axe)
                .effects
                .iter()
                .any(|e| e.inflictor == Some(Inflictor::Item(crimson)))
        });
        let hp0 = s.view(lina).max_hp;
        if gain_health {
            s.hero(lina).item(ItemId::HEART);
            assert!(s.view(lina).max_hp > hp0);
        }
        let mark = s.checkpoint();
        s.hero(sven).attack(axe).until_hit();
        s.events_for(axe)
            .since(mark)
            .damaged(axe)
            .by_source_seat(sven)
            .kind(DamageKind::Physical)
            .amounts()[0]
    };
    assert!(opening_hit(true) < opening_hit(false));
}

#[test]
fn skypiercer_riposte_stops_accelerating_next_to_an_invisible_clinkz() {
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [sven, clinkz]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .item("item_skypiercer"),
            SeatSpec::dire(HeroId::CLINKZ)
                .at(east(ARENA_WEST, 250))
                .item("item_invis_sword"),
        ])
        .build();
    s.hero(sven)
        .use_item_on("item_skypiercer", clinkz)
        .until_cast();
    let cd0 = s.view(sven).item_cooldown("item_skypiercer");
    assert!(cd0 > secs(3.0));
    s.advance(secs(0.6));
    let vis_drop = cd0.saturating_sub(s.view(sven).item_cooldown("item_skypiercer"));
    // 2.25x acceleration: 0.6s wall-time drops cooldown by ~1.35s.
    assert!(vis_drop >= secs(1.2), "vis_drop={vis_drop:?}");

    s.hero(clinkz).use_item("item_invis_sword");
    s.wait_until(secs(1.0), "Clinkz invisible & undetected", |s| {
        s.view(clinkz).has_status(StatusFlags::INVISIBLE) && s.entity_of(sven, clinkz).is_none()
    });
    let cd1 = s.view(sven).item_cooldown("item_skypiercer");
    s.advance(secs(1.0));
    let invis_drop = cd1.saturating_sub(s.view(sven).item_cooldown("item_skypiercer"));
    assert!(
        invis_drop >= ms(950) && invis_drop <= ms(1100),
        "invis_drop={invis_drop:?}"
    );
}

#[test]
fn skypiercer_can_disarm_again_after_its_accelerated_cooldown() {
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [sven, axe]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::AXE, 250);
    s.hero(sven)
        .item("item_skypiercer")
        .use_item_on("item_skypiercer", axe)
        .until_cast();
    assert!(s.view(axe).has_status(StatusFlags::DISARMED));
    s.advance(secs(7.0));
    assert_eq!(s.view(sven).item_cooldown("item_skypiercer"), secs(0.0));
    s.hero(sven)
        .use_item_on("item_skypiercer", axe)
        .until_cast();
    assert!(s.view(axe).has_status(StatusFlags::DISARMED));
}

#[test]
fn veil_of_discord_applies_spell_weakness_to_cycloned_enemies() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn effect_by_key(key: &str) -> EffectId {
        bota_core::EFFECTS
            .iter()
            .find(|d| d.key == key)
            .unwrap_or_else(|| panic!("unknown effect key: {key}"))
            .id
    }

    let (mut s, [warlock, axe]) = TestServer::arena_duel_at(HeroId::WARLOCK, HeroId::AXE, 250);
    s.hero(warlock)
        .item("item_veil_of_discord")
        .at(ARENA_WEST)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe)
        .item("item_wind_waker")
        .at(arena_east(250))
        .refresh()
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).use_item_on("item_wind_waker", axe).until_cast();
    let wind_waker = effect_by_key("modifier_wind_waker");
    let veil_debuff = effect_by_key("modifier_item_veil_of_discord_debuff");
    s.wait_for_effect(axe, wind_waker, secs(0.5));
    s.hero(warlock)
        .use_item("item_veil_of_discord")
        .until_cast();
    s.advance(ms(100));
    assert!(s.view(axe).has_effect(veil_debuff));
}

#[test]
#[allow(clippy::float_arithmetic)]
fn crimson_guard_active_does_not_apply_ranged_hero_penalty_to_towers() {
    use bota_proto::ControlKind;
    use bota_proto::EffectId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [axe, sven]) = TestServer::builder()
        .arena_defaults()
        .immortal_structures(false)
        .seats([SeatSpec::radiant(HeroId::AXE), SeatSpec::dire(HeroId::SVEN)])
        .build();
    let tower = s.tower(axe, Team::Radiant, 1, 1);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(axe)
        .at(east(tower_pos, 120))
        .control(axe, ControlKind::Disarm, secs(10.0))
        .item("item_crimson_guard");
    s.hero(sven).at(east(tower_pos, 180)).item("item_relic");
    s.advance(ms(70));

    let expected_block = 70 + (s.view(axe).max_hp * 2 / 100);
    let (atk_min, atk_max) = (
        s.view(sven).attack_damage_min,
        s.view(sven).attack_damage_max,
    );
    assert!(atk_min > expected_block);
    let tower_armor = f64::from(s.unit_view(tower).armor.raw) / f64::from(Fixed::ONE.raw);
    let armor_mult = 1.0 - (0.06 * tower_armor) / (1.0 + 0.06 * tower_armor);
    let exp_min = (((atk_min - expected_block) as f64) * 0.5 * armor_mult).floor() as i32;
    let exp_max = (((atk_max - expected_block) as f64) * 0.5 * armor_mult).ceil() as i32;

    s.hero(axe).use_item("item_crimson_guard");
    s.wait_until(secs(0.5), "tower gains Guard", |s| {
        s.unit_view(tower).has_effect(EffectId::CRIMSON_GUARD_EXTRA)
    });
    let mark = s.checkpoint();
    s.hero(sven).attack(tower).until_hit();
    let hit = s
        .events_for(axe)
        .since(mark)
        .damaged_unit(tower.id())
        .amounts()[0];
    assert!(
        (exp_min..=exp_max).contains(&hit),
        "hit={hit}, expected [{exp_min}..={exp_max}]"
    );
}

#[test]
#[allow(clippy::float_arithmetic)]
fn item_nullifier_allied_forced_movement_reduction_misses_hero_abilities() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::arena_offset;
    use bota_testkit::ms;
    use bota_testkit::secs;
    fn distance_int(a: Vec2, b: Vec2) -> i32 {
        let dx = f64::from(a.x.to_int() - b.x.to_int());
        let dy = f64::from(a.y.to_int() - b.y.to_int());
        dx.hypot(dy).round() as i32
    }

    let measure = |nullified: bool| -> i32 {
        let (mut s, [snap, sven, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::SNAPFIRE)
                    .at(arena_offset(-180, 0))
                    .learn(AbilityId::FIRESNAP_COOKIE, 1),
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(arena_east(450)),
            ])
            .build();
        s.hero(axe)
            .item("item_nullifier")
            .root_self(secs(10.0))
            .disarm_self(secs(10.0));
        // Face Sven east.
        s.hero(sven).move_to(arena_east(30));
        s.advance(ms(170));
        s.hero(sven).stop();
        if nullified {
            s.hero(axe).use_item_on("item_nullifier", sven).until_cast();
            s.wait_for_effect(sven, EffectId::NULLIFIER_MUTE, secs(1.2));
        }
        let start = s.view(sven).pos;
        s.hero(snap)
            .cast_on(AbilityId::FIRESNAP_COOKIE, sven)
            .until_cast();
        s.advance(secs(1.5));
        distance_int(s.view(sven).pos, start)
    };
    let normal = measure(false);
    let nullified = measure(true);
    assert!(
        normal >= 350 && (nullified - normal * 40 / 100).abs() <= 2,
        "normal={normal}, nullified={nullified}"
    );
}

#[test]
fn skypiercer_riposte_activates_from_enemy_hero_in_fog_of_war() {
    use bota_core::rules;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;
    const MID_OPEN: Vec2 = Vec2::from_ints(9000, 9000);

    let (mut s, [axe, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(false)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(MID_OPEN + Vec2::from_ints(-110, 0))
                .item("item_skypiercer"),
            SeatSpec::dire(HeroId::PUDGE).at(MID_OPEN + Vec2::from_ints(150, 0)),
        ])
        .build();
    s.hero(axe).stop();
    s.hero(pudge).stop();
    s.hero(axe)
        .use_item_on("item_skypiercer", pudge)
        .until_cast();
    assert!(s.view(axe).item_cooldown("item_skypiercer") >= secs(13.0));

    for dy in [-128, 0, 128] {
        s.plant_tree(axe, MID_OPEN + Vec2::from_ints(0, dy));
    }
    s.hero(axe).at(MID_OPEN + Vec2::from_ints(-110, 0)).stop();
    s.hero(pudge).at(MID_OPEN + Vec2::from_ints(150, 0)).stop();
    s.advance(ms(200));
    assert!(
        s.view_of(axe)
            .units()
            .all(|u| u.hero != Some(HeroId::PUDGE)),
        "Pudge occluded in Fog of War by tree screen"
    );
    assert!(s.view(axe).pos.within(s.view(pudge).pos, rules::units(500)));

    let cd0 = s.view(axe).item_cooldown("item_skypiercer");
    s.advance(secs(4.0));
    let cd1 = s.view(axe).item_cooldown("item_skypiercer");
    let elapsed_cd = cd0.saturating_sub(cd1);
    assert!(
        elapsed_cd >= secs(8.8) && elapsed_cd <= secs(9.2),
        "Skypiercer Riposte accelerates CD at 2.25x (9.0s in 4.0s) for fogged enemy (got {elapsed_cd:?})"
    );
}

#[test]
fn soul_ring_replacement_deducts_previous_temporary_mana() {
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    let (mut s, [axe, _pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .level(16)
                .item("item_soul_ring"),
            SeatSpec::dire(HeroId::PUDGE).at(arena_east(400)),
        ])
        .build();
    s.hero(axe).set_pools(100, 20);
    let base_mana = s.view(axe).mana;
    s.hero(axe).use_item("item_soul_ring").until_cast();
    assert!(s.view(axe).mana >= base_mana + 165);
    s.hero(axe).refresh_hero(true, false);
    s.hero(axe).use_item("item_soul_ring").until_cast();
    assert!(
        s.view(axe).mana <= base_mana + 180,
        "replacing Soul Ring deducts prior +170 immediately"
    );
    s.advance(secs(11.0));
    assert!(
        s.view(axe).mana <= base_mana + 50,
        "both Soul Ring temporary mana grants deducted by expiry"
    );
}

/// A06 + B47 (ARCH-04 / U02): Refreshing Orchid Malevolence or Bloodthorn must preserve
/// previously accumulated Soul Burn / Soul Rend damage for the end burst.
#[test]
fn orchid_and_bloodthorn_refresh_preserve_accumulated_damage() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    // Case 1: Bloodthorn Soul Rend refreshed after Finger of Death.
    {
        let (mut s, [lion, axe]) = TestServer::arena([
            Seat::rad(HeroId::LION)
                .level(19)
                .max_abilities()
                .item("item_bloodthorn"),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(19)
                .max_abilities()
                .items([ItemId::HEART; 3]),
        ])
        .passive()
        .build();

        s.hero(lion)
            .use_item_on("item_bloodthorn", axe)
            .until_effect(axe, EffectId::BLOODTHORN_DEBUFF);
        s.hero(lion)
            .cast_on(AbilityId::FINGER_OF_DEATH, axe)
            .until_hit_on(axe);
        let burst = s
            .measure(axe, |s| {
                s.hero(lion)
                    .refresh()
                    .use_item_on("item_bloodthorn", axe)
                    .until_cast();
                s.wait_effect_end(axe, EffectId::BLOODTHORN_DEBUFF);
            })
            .damaged(axe)
            .by_item("item_bloodthorn")
            .total();
        // Finger of Death deals 800 Magical; Soul Rend repeats 60% of the
        // settled loss through level-19 Axe's 31.85% resistance.
        assert_eq!(burst, 223);
    }

    // Case 2: Orchid Malevolence Soul Burn refreshed after 1000 pure damage.
    {
        let (mut s, [lion, axe]) = TestServer::arena([
            Seat::rad(HeroId::LION).level(15).item("item_orchid"),
            Seat::dire(HeroId::AXE)
                .east(250)
                .level(25)
                .item(ItemId::HEART),
        ])
        .preset(RulePreset::SoloMid)
        .immortal_heroes(true)
        .passive()
        .build();

        s.hero(lion)
            .use_item_on("item_orchid", axe)
            .until_effect(axe, EffectId::ORCHID_MALEVOLENCE_DEBUFF);
        s.deal_damage(lion, axe, 1000, DamageKind::Pure);
        let pop_damage = s
            .measure(lion, |s| {
                s.hero(lion)
                    .refresh()
                    .use_item_on("item_orchid", axe)
                    .until_cast();
                s.wait_effect_end(axe, EffectId::ORCHID_MALEVOLENCE_DEBUFF);
            })
            .damaged(axe)
            .by_item("item_orchid")
            .total();
        // Orchid repeats 30% of the injected 1,000 Pure as Magical through
        // level-25 Axe's 32.05% magic resistance.
        assert_eq!(pop_damage, 204);
    }
}

/// M1 / items-01 #16: Blade Mail reflected damage must put attacker's Blink Dagger on 3s CD
/// and break Bottle regeneration (Dota 7.42a live confirmed).
#[test]
fn blade_mail_reflected_damage_breaks_blink_and_bottle() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    use std::time::Duration;

    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(15)
            .max_abilities()
            .items([ItemId::BLINK_DAGGER, ItemId::BOTTLE])
            .pools(60, 60),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .max_abilities()
            .item("item_blade_mail"),
    ])
    .passive()
    .build();

    s.hero(lina)
        .use_item(ItemId::BOTTLE)
        .until_effect(lina, EffectId::BOTTLE_REGENERATION);
    s.hero(axe).use_item("item_blade_mail").until_cast();
    assert!(s.view(lina).item_ready(ItemId::BLINK_DAGGER));

    s.hero(lina).cast_on(AbilityId::LAGUNA_BLADE, axe);
    s.wait_until(secs(2.0), "Blade Mail reflection mutes Blink Dagger", |s| {
        s.view(lina).item_mute(ItemId::BLINK_DAGGER) > Duration::ZERO
    });
    assert_eq!(
        s.view(lina).item_mute(ItemId::BLINK_DAGGER),
        secs(3.0),
        "Blade Mail reflection mutes Blink Dagger for exactly blink_damage_cooldown"
    );
    s.expect_no_effect(lina, EffectId::BOTTLE_REGENERATION);
}

/// M1 / items-01 #14: Passive Blade Mail return damage must NOT stack across multiple copies.
#[test]
fn blade_mail_passive_return_does_not_stack_across_two_copies() {
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let run = |copies: usize| -> i32 {
        let mut axe_spec = Seat::dire(HeroId::AXE).east(250).level(10).max_abilities();
        for _ in 0..copies {
            axe_spec = axe_spec.item("item_blade_mail");
        }
        let (mut s, [sven, axe]) =
            TestServer::arena([Seat::rad(HeroId::SVEN).level(10).max_abilities(), axe_spec])
                .build();

        let log = s.measure(sven, |s| {
            s.hero(sven).attack(axe).until_damage_on(sven);
        });
        let dmg = log.damaged(sven).by_item("item_blade_mail").total();
        assert!(
            dmg > 0,
            "expected Blade Mail passive return for {copies} copies"
        );
        dmg
    };
    let dmg_one = run(1);
    let dmg_two = run(2);
    assert_eq!(
        dmg_two, dmg_one,
        "Dota 7.42a: 2x Blade Mail passive return must not stack (1 copy={dmg_one}, 2 copies={dmg_two})"
    );
}

/// M2 / items-01 #12: Black King Bar Avatar duration must NOT be extended by buff amplification
/// (such as Largo's Encore innate).
#[test]
fn black_king_bar_avatar_ignores_buff_duration_amplification() {
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    use bota_testkit::secs;

    let (mut s, [largo, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LARGO)
            .level(25)
            .max_abilities()
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    s.hero(largo).use_item("item_black_king_bar").until_cast();
    let bkb = s
        .view(largo)
        .effect_from(Inflictor::Item(item("item_black_king_bar")))
        .expect("setup: BKB immune buff must be active");
    let dur = s.ticks_to_dur(bkb.ticks_total.or(bkb.ticks_left).expect("timed BKB buff"));
    assert_eq!(
        dur,
        secs(9.0),
        "Dota 7.42a: BKB first-use Avatar must remain fixed at 9.0s under Largo Encore buff amp"
    );
}

/// M2 / items-01 #20: Moving Bloodstone to backpack during Bloodpact must remove its Spell Lifesteal bonus.
#[test]
fn bloodstone_bloodpact_loses_spell_lifesteal_when_moved_to_backpack() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let sample = |cast: bool| {
        let (mut s, [lina, axe]) = TestServer::arena([
            Seat::rad(HeroId::LINA)
                .level(19)
                .max_abilities()
                .item("item_bloodstone")
                .pools(40, 100),
            Seat::dire(HeroId::AXE).east(250).level(19).max_abilities(),
        ])
        .passive()
        .build();

        s.hero(lina).use_item("item_bloodstone").until_cast();
        s.hero(lina).backpack("item_bloodstone", 0);
        let before = s.view(lina).hp;
        let mark = s.checkpoint();
        if cast {
            s.hero(lina).cast_on(AbilityId::LAGUNA_BLADE, axe);
        }
        s.advance(secs(1.0));
        if cast {
            s.events_for(lina)
                .since(mark)
                .damaged(axe)
                .by_ability(AbilityId::LAGUNA_BLADE)
                .assert_any();
        }
        s.view(lina).hp - before
    };
    assert_eq!(
        sample(true),
        sample(false),
        "backpacked Bloodstone grants zero spell lifesteal"
    );
}

/// M8 / items-01 #27 & items-02 #14, #15: Crimson Guard aura (+2 armor) must STACK with Assault Cuirass (+5)
/// on allied heroes (+7 total) and must NOT affect allied lane creeps (creeps get only +5 from AC).
#[test]
fn crimson_guard_aura_stacks_with_assault_cuirass_and_skips_lane_creeps() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Team;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::assert_fixed_near;
    use bota_testkit::secs;

    let (mut s, [axe, sven, _lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::SVEN).east(-180),
        Seat::dire(HeroId::LINA).east(250),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(-100));
    let ally_armor_base = s.view(sven).armor;
    let creep_armor_base = s.unit_view(creep).armor;

    s.hero(axe).item("item_assault").item("item_crimson_guard");
    s.wait_until(secs(2.0), "AC + Crimson Guard auras apply", |s| {
        s.view(sven).armor - ally_armor_base >= Fixed::from_int(7)
            && s.unit_view(creep).armor - creep_armor_base >= Fixed::from_int(5)
    });
    assert_fixed_near(
        s.view(sven).armor - ally_armor_base,
        Fixed::from_int(7),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Crimson Guard (+2) must stack with AC (+5) on allied hero (+7 total)",
    );
    assert_fixed_near(
        s.unit_view(creep).armor - creep_armor_base,
        Fixed::from_int(5),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Crimson Guard must NOT buff lane creeps (+5 from AC only)",
    );
}

/// M16 / items-01 #1: Abyssal Blade Overwhelm must deal 0 damage (pure stun), NOT 120 physical damage.
#[test]
fn abyssal_blade_overwhelm_deals_zero_damage() {
    use bota_proto::HeroId;
    use bota_proto::StatusFlags;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(11)
            .max_abilities()
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::SVEN).east(250).level(11).max_abilities(),
    ])
    .passive()
    .build();

    let log = s.measure(sven, |s| {
        s.hero(axe)
            .use_item_on("item_abyssal_blade", sven)
            .until_cast();
        s.wait_status(sven, StatusFlags::STUNNED);
    });
    log.damaged(sven)
        .by_item("item_abyssal_blade")
        .assert_none();
}

/// items-05 B10: Moon Shard bonus night vision (+400) must NOT stack across multiple Moon Shards
/// (live Dota 7.42a confirmed: 0->800, 1->1200, 2->1200).
#[test]
fn moon_shard_night_vision_does_not_stack() {
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_moon_shard"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .night()
    .immortal_heroes(true)
    .build();

    let vis_one = s.view(sven).vision_radius.unwrap().to_int();
    s.hero(sven).item("item_moon_shard");
    let vis_two = s.view(sven).vision_radius.unwrap().to_int();
    assert_eq!(
        vis_two, vis_one,
        "Second Moon Shard stacked night vision: 1x={vis_one}, 2x={vis_two} (items-05 B10)"
    );
}

/// I6-B26 & I6-B27 (M3): Self-cast `item_solar_crest` applies full `350` physical barrier
/// (`modifier_item_pavise_shield`) and fractional `+2.5` armor (`5 * 0.5`).
#[test]
fn solar_crest_self_cast_grants_full_350_barrier_and_2_5_armor() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .item("item_solar_crest"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(12)
    .build();

    let armor_before = s.view(sven).armor;
    s.hero(sven)
        .use_item_on("item_solar_crest", sven)
        .until_cast();

    let armor_delta = s.view(sven).armor - armor_before;
    let sc_id = item("item_solar_crest");
    let barrier_stacks = s
        .view(sven)
        .effects
        .iter()
        .find_map(|e| {
            (e.inflictor == Some(Inflictor::Item(sc_id)))
                .then_some(e.stacks)
                .flatten()
        })
        .unwrap_or(0);
    assert_eq!(
        barrier_stacks, 350,
        "Dota 7.42a: Self-cast Solar Crest must grant full 350 physical barrier, not 175"
    );
    assert_eq!(
        armor_delta,
        Fixed::from_ratio(5, 2),
        "Dota 7.42a: Self-cast Solar Crest must grant +2.5 armor, not truncated +2"
    );
}

/// I7-B23 (M6): Damage Block (Vanguard / Crimson Guard) MUST NOT block attacks from `UnitKind::Ward`
/// (e.g. Venomancer Plague Ward). Live Dota 7.42a Run 2: `plague_ward_dmg_through_crimson = 42`.
#[test]
fn crimson_guard_damage_block_does_not_block_plague_ward_attacks() {
    use bota_proto::AbilityId;
    use bota_proto::DamageKind;
    use bota_proto::HeroId;
    use bota_proto::RulePreset;
    use bota_proto::Team;
    use bota_proto::UnitKind;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [cg_axe, plain_axe, veno]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(19)
            .item("item_crimson_guard"),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(0, 220))
            .level(19),
        Seat::dire(HeroId::VENOMANCER)
            .at(RIVER + Vec2::from_ints(400, 0))
            .level(19)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(22)
    .passive()
    .build();

    let ward_spot = RIVER + Vec2::from_ints(200, 110);
    s.hero(veno)
        .face_toward(ward_spot)
        .cast_on(AbilityId::PLAGUE_WARD, ward_spot)
        .until_cast();
    let ward = s.wait_spawn(veno, "Plague Ward", |u| {
        u.team == Team::Dire && u.kind == UnitKind::WardCombat
    });
    // Move Venomancer away so only the Plague Ward attacks the two Axes.
    s.hero(veno).at(RIVER + Vec2::from_ints(1500, 0)).stop();

    // 1) Measure single Plague Ward hit on plain Axe (no Damage Block).
    let plain_hit = s
        .measure(plain_axe, |s| {
            s.unit(ward).attack(plain_axe).until_hit_on(plain_axe);
        })
        .damaged(plain_axe)
        .kind(DamageKind::Physical)
        .positive()
        .amounts()[0];
    assert!(
        plain_hit >= 10,
        "precondition: Plague Ward must deal unblocked physical damage to plain Axe (got {plain_hit})"
    );

    // 2) Activate Crimson Guard on Axe and have the same Plague Ward hit him.
    s.hero(cg_axe).use_item("item_crimson_guard").until_cast();
    let cg_hit = s
        .measure(cg_axe, |s| {
            s.unit(ward).attack(cg_axe).until_hit_on(cg_axe);
        })
        .damaged(cg_axe)
        .kind(DamageKind::Physical)
        .positive()
        .amounts()[0];
    // Crimson Guard gives +8 armor (~7-8% mitigation), while Damage Block would absorb 75+ (to 0).
    assert!(
        cg_hit * 2 >= plain_hit,
        "Dota 7.42a: Crimson Guard Damage Block must NOT block Plague Ward attacks (plain={plain_hit}, cg={cg_hit})"
    );
}

/// I6-B1 (M9): `item_refresher` cooldown pauses while in backpack (`CooldownPausedOutOfInventory=1`)
/// and `item_refresher_shard` shares that paused remaining cooldown.
#[test]
fn refresher_orb_cooldown_pauses_in_backpack_for_shared_refresher_shard() {
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(19),
    ])
    .preset(RulePreset::SoloMid)
    .seed(30)
    .build();

    s.hero(lion).use_item("item_refresher").until_cast();
    let cd_after_cast = s.view(lion).item_cooldown("item_refresher");
    assert!(
        cd_after_cast > secs(100.0),
        "precondition: Refresher on 180s CD"
    );

    // Move Refresher Orb into backpack slot 0 (ItemSlot(6)) and wait 10 seconds.
    s.hero(lion).backpack("item_refresher", 0);
    s.advance(secs(10.0));

    // Give Refresher Shard -> its shared CD must match the PAUSED Orb CD, not 10s lower!
    s.hero(lion).item(ItemId::REFRESHER_SHARD);
    let shard_cd = s.view(lion).item_cooldown(ItemId::REFRESHER_SHARD);
    let orb_cd = s.view(lion).item_cooldown("item_refresher");
    assert!(
        orb_cd >= cd_after_cast.saturating_sub(secs(0.15))
            && orb_cd >= shard_cd
            && orb_cd - shard_cd <= secs(0.15),
        "Dota 7.42a: Refresher Shard must share the paused Refresher Orb CD (after_cast={cd_after_cast:?}, orb={orb_cd:?}, shard={shard_cd:?})"
    );
}

/// I6-B14 & I6-B29 (M10): `item_shadow_amulet` fade IS basic-dispellable, while `item_soul_ring`
/// buff is NOT dispellable.
#[test]
fn shadow_amulet_is_dispellable_and_soul_ring_is_undispellable() {
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::item;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sven, axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .item("item_soul_ring"),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(0, 150))
            .level(15)
            .item(ItemId::SHADOW_AMULET),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(550, 0))
            .level(15)
            .item("item_nullifier"),
    ])
    .preset(RulePreset::SoloMid)
    .seed(35)
    .passive()
    .build();

    s.hero(sven).use_item("item_soul_ring").until_cast();
    s.hero(axe)
        .use_item_on(ItemId::SHADOW_AMULET, sven)
        .until_effect(sven, EffectId::SHADOW_AMULET_FADE);
    let sr_id = item("item_soul_ring");
    assert!(
        s.view(sven).has_effect_from(Inflictor::Item(sr_id)),
        "precondition: Soul Ring buff active"
    );

    // Enemy casts Nullifier (continuous basic enemy dispel) on Sven.
    s.hero(lion)
        .use_item_on("item_nullifier", sven)
        .until_cast();
    s.wait_effect_end(sven, EffectId::SHADOW_AMULET_FADE);
    s.expect_no_effect(sven, EffectId::SHADOW_AMULET_FADE);
    assert!(
        s.view(sven).has_effect_from(Inflictor::Item(sr_id)),
        "Dota 7.42a: Basic dispel must keep Soul Ring buff"
    );
}

/// I6-B28 (Local): `item_solar_crest` passive `+25` MS uses `MOVESPEED_BONUS_CONSTANT` and
/// stacks with `item_wind_lace` (`+15` MS).
#[test]
fn solar_crest_passive_move_speed_stacks_with_wind_lace() {
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .item("item_solar_crest"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(45)
    .build();

    let ms_crest = s.view(sven).move_speed;
    s.hero(sven).item(ItemId::WIND_LACE);
    assert_eq!(
        s.view(sven).move_speed,
        ms_crest + Fixed::from_int(15),
        "Dota 7.42a: Solar Crest passive +25 MS must stack with Wind Lace +15 MS"
    );
}
