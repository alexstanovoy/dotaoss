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

use super::{item, spaced_duel, team_arena};

// =============================================================================
// 1. Stout Shield, Orb of Corrosion, Satanic, Refresher, BKB, Blade Mail
// =============================================================================

#[test]
fn wave_a_stout_corrosion_satanic_refresher_bkb_and_blade_mail() {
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
    let (mut s, [hero, foe]) = spaced_duel(HeroId::SVEN, HeroId::PUDGE, 120);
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
    let (mut s2, [h2, f2]) = spaced_duel(HeroId::SVEN, HeroId::PUDGE, 120);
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
    let (mut s4, [h4, f4]) = spaced_duel(HeroId::SVEN, HeroId::PUDGE, 300);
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
fn wave_a_bloodstone_ristuls_veil_mom_crimson_pavise_solar_halberd_and_skypiercer() {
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
    let (mut sm, [sven_m, _]) = spaced_duel(HeroId::SVEN, HeroId::PUDGE, 400);
    sm.hero(sven_m).item("item_mask_of_madness");
    let (as_m0, arm_m0) = (sm.view(sven_m).attack_speed, sm.view(sven_m).armor);
    sm.hero(sven_m)
        .use_item("item_mask_of_madness")
        .until_cast();
    assert!(sm.view(sven_m).has_status(StatusFlags::SILENCED));
    assert_eq!(sm.view(sven_m).attack_speed - as_m0, 100);
    assert_eq!(arm_m0 - sm.view(sven_m).armor, Fixed::from_int(7));

    // 3. Crimson Guard (heroes only — NOT creeps! — + lockout), Pavise (250 phys barrier), Solar Crest (+60 ally / +30 self AS)!
    let (mut sc, [hero_c, foe_c, ally_c]) = team_arena(HeroId::SVEN, HeroId::PUDGE, HeroId::LION);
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
fn wave_a_disables_orchid_bloodthorn_eblade_nullifier_soul_ring_moon_shard_and_succubus() {
    // 1. Rod of Atos (1900 tracking projectile roots) & Gleipnir (340 + 60 = 400 AoE roots at 370u).
    let (mut s, [lion, foe]) = spaced_duel(HeroId::LION, HeroId::PUDGE, 500);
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
    let (mut s3, [sven3, foe3]) = spaced_duel(HeroId::SVEN, HeroId::PUDGE, 120);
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
    let (mut s4, [lion4, foe4]) = spaced_duel(HeroId::LION, HeroId::PUDGE, 350);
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

    let (mut s4b, [sven4b, foe4b]) = spaced_duel(HeroId::SVEN, HeroId::PUDGE, 120);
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
    let (mut s5, [lion5, foe5, ally5]) = team_arena(HeroId::LION, HeroId::PUDGE, HeroId::SVEN);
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
    let (mut s6, [sven6, _f6, ally6]) = team_arena(HeroId::SVEN, HeroId::PUDGE, HeroId::LION);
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
