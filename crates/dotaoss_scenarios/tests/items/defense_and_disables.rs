//! E2E tests for Stout Shield, Orb of Corrosion, Satanic, Refresher Orb, BKB, Blade Mail,
//! Bloodstone, Ristul's Devotion, Veil of Discord, Mask of Madness, Crimson Guard, Pavise,
//! Solar Crest, Heaven's Halberd, Skypiercer, Rod of Atos, Gleipnir, Scythe of Vyse,
//! Abyssal Blade, Orchid, Bloodthorn, Ethereal Blade, Nullifier, Soul Ring, Moon Shard,
//! and Voodoo Mask + Queen of Pain Succubus.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::{EFFECTS, item_by_key, rules};
use dotaoss_proto::{
    AbilityId, ControlKind, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, ModifierSpec,
    Order, RulePreset, StatusFlags, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset, dist_units,
    east, item, offset,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

fn effect_by_key(key: &str) -> EffectId {
    EFFECTS
        .iter()
        .find(|d| d.key == key)
        .unwrap_or_else(|| panic!("unknown effect key: {key}"))
        .id
}

// =============================================================================
// 1. Stout Shield, Orb of Corrosion, Satanic, Refresher, BKB, Blade Mail
// =============================================================================

#[test]
fn stout_shield_melee_block_and_orb_of_corrosion_debuffs() {
    let (mut s, [sven, lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_stout_shield"),
        Seat::rad(HeroId::LION)
            .offset(0, 140)
            .item("item_stout_shield"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).offset(300, 70),
    ])
    .build();
    let (mut sven_hits, mut lion_hits) = (Vec::new(), Vec::new());
    for (tgt, out) in [(sven, &mut sven_hits), (lion, &mut lion_hits)] {
        for _ in 0..10 {
            s.hero(tgt).set_pools(100, 100);
            let d = s
                .measure(foe, |s| {
                    s.hero(foe).attack(tgt).until_hit();
                })
                .damaged(tgt)
                .by_attack()
                .total();
            if d > 0 {
                out.push(d);
            }
        }
        s.hero(foe).hold();
    }
    let (&min_m, &max_m) = (
        sven_hits.iter().min().unwrap(),
        sven_hits.iter().max().unwrap(),
    );
    assert!(max_m - min_m >= 8 || min_m < *lion_hits.iter().max().unwrap());

    // Orb of Corrosion: -2 armor, -8% melee slow, -18% heal reduction (Mek 250 -> 205).
    let (mut sc, [hero, target]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_orb_of_corrosion"),
        Seat::dire(HeroId::PUDGE).east(120).item("item_mekansm"),
    ])
    .build();
    let (arm0, ms0) = (sc.view(target).armor, sc.view(target).move_speed);
    sc.hero(hero).attack(target).until_hit();
    sc.hero(hero).hold();
    sc.expect_effect(target, EffectId::ORB_OF_CORROSION_DEBUFF);
    assert_eq!(sc.view(target).armor, arm0 - Fixed::from_int(2));
    assert_eq!(sc.view(target).move_speed, ms0.scale_pct(92));
    sc.hero(target).set_pools(25, 100);
    let healed = sc
        .measure(target, |s| {
            s.hero(target).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(target)
        .total();
    assert_eq!(healed, 205);
}

#[test]
fn satanic_dispels_root_and_grants_170_pct_lifesteal() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).items(["item_satanic", "item_rapier"]),
        Seat::dire(HeroId::PUDGE).east(120),
    ])
    .build();
    s.hero(foe).control(hero, ControlKind::Root, 5.s());
    s.expect_status(hero, StatusFlags::ROOTED);
    s.hero(hero)
        .set_pools(20, 100)
        .use_item("item_satanic")
        .until_cast();
    s.expect_no_status(hero, StatusFlags::ROOTED);
    s.expect_effect(hero, EffectId(172));
    let hp0 = s.view(hero).hp;
    let dmg = s
        .measure(hero, |s| {
            s.hero(hero).attack(foe).until_hit();
        })
        .damaged(foe)
        .by_attack()
        .total();
    assert!(s.view(hero).hp - hp0 >= dmg * 15 / 10);
}

#[test]
fn refresher_orb_resets_abilities_and_skips_satanic_cooldown() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .learn(AbilityId::STORM_BOLT, 1)
            .items(["item_refresher", "item_satanic"]),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .build();
    s.hero(hero)
        .cast_on(AbilityId::STORM_BOLT, foe)
        .until_cast();
    s.hero(hero).use_item("item_satanic").until_cast();
    let sat_cd0 = s.view(hero).item_cooldown("item_satanic");
    s.expect_cooldown(hero, AbilityId::STORM_BOLT);
    s.hero(hero).use_item("item_refresher").until_cast();
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(AbilityId::STORM_BOLT),
        Duration::ZERO
    );
    assert!(s.view(hero).item_cooldown("item_satanic") > sat_cd0 - 1.s());
    assert!(s.view(hero).item_cooldown("item_refresher") >= 179.s());
}

#[test]
fn black_king_bar_dispels_root_adds_mr_and_decays_9_8_7() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::PUDGE).east(300),
    ])
    .build();
    let mr0 = s.view(hero).magic_resist;
    s.hero(foe).control(hero, ControlKind::Root, 5.s());
    s.hero(hero).use_item("item_black_king_bar").until_cast();
    s.expect_no_status(hero, StatusFlags::ROOTED);
    s.expect_status(hero, StatusFlags::DEBUFF_IMMUNE);
    assert!(s.view(hero).magic_resist > mr0 + Fixed::from_ratio(35, 100));
    for (i, want_s) in [9, 8, 7].into_iter().enumerate() {
        if i > 0 {
            s.advance(10.s());
            s.hero(hero)
                .refresh_hero(true, true)
                .use_item("item_black_king_bar")
                .until_cast();
        }
        let rem = s.view(hero).effect_remaining(EffectId(173)).unwrap();
        dotaoss_testkit::Interval::ticks(
            &s,
            f64::from(want_s).s(),
            dotaoss_testkit::Rounding::Ceil,
        )
        .assert_contains(rem, &format!("BKB use {i}"));
    }
}

#[test]
fn blade_mail_reflects_85_pct_pure_damage_without_looping() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(15)
            .learn(AbilityId::LASER, 4)
            .item("item_blade_mail")
            .pools(50, 100),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(15)
            .item("item_blade_mail"),
    ])
    .build();
    s.hero(hero).use_item("item_blade_mail").until_cast();
    s.hero(foe).use_item("item_blade_mail").until_cast();
    let log = s.measure(hero, |s| {
        s.hero(hero).cast_on(AbilityId::LASER, foe).until_hit();
        s.hero(hero).hold();
        s.advance(150.ms());
    });
    assert_eq!(log.damaged(foe).by_ability(AbilityId::LASER).total(), 300);
    assert_eq!(log.damaged(hero).total(), 255);
    assert_eq!(log.damaged(foe).count(), 1);
}

// =============================================================================
// 2. Bloodstone, Ristul's, Veil, MoM, Crimson Guard, Pavise, Solar Crest, Halberd, Skypiercer
// =============================================================================

#[test]
fn bloodstone_spell_lifesteal_ristuls_supersedes_vladmir_and_veil_amp() {
    let (mut s, [lion, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(15)
            .learn(AbilityId::EARTH_SPIKE, 4)
            .item("item_bloodstone")
            .pools(40, 100),
        Seat::dire(HeroId::PUDGE).east(350).level(15),
        Seat::rad(HeroId::SVEN).east(150).level(15),
    ])
    .build();
    s.advance(100.ms());
    s.expect_effect(foe, EffectId(176));

    let hp_p0 = s.view(lion).hp;
    let _dmg_p = s
        .measure(lion, |s| {
            s.hero(lion)
                .cast_on(AbilityId::EARTH_SPIKE, foe)
                .until_hit();
        })
        .damaged(foe)
        .total();
    let heal_p = s.view(lion).hp - hp_p0;

    // Active Bloodpact raises spell lifesteal from 20% to 70% (not 90%).
    s.hero(lion)
        .refresh_hero(true, true)
        .set_pools(40, 100)
        .use_item("item_bloodstone")
        .until_cast();
    s.expect_effect(lion, EffectId(175));
    let hp_a0 = s.view(lion).hp;
    let start = s.game_time();
    let dmg_a = s
        .measure(lion, |s| {
            s.hero(lion)
                .cast_on(AbilityId::EARTH_SPIKE, foe)
                .until_hit();
        })
        .damaged(foe)
        .total();
    let heal_a = s.view(lion).hp - hp_a0;
    dotaoss_scenarios::assert_lifesteal(
        heal_a,
        dmg_a,
        70,
        s.view(lion).hp_regen.raw,
        s.game_time() - start,
    );
    assert!(heal_a > heal_p * 2);

    // Ristul's Devotion supersedes Vladmir's on ally (20%, not 40%).
    s.hero(lion).item("item_ristuls_devotion");
    s.hero(ally).item("item_vladmir").item("item_rapier");
    s.advance(100.ms());
    s.expect_effect(ally, EffectId(177));
    let fpos = s.view(foe).pos;
    s.hero(ally).at(offset(fpos, -100, 0)).set_pools(30, 100);
    let a_hp0 = s.view(ally).hp;
    let a_dmg = s
        .measure(ally, |s| {
            s.hero(ally).attack(foe).until_hit();
        })
        .damaged(foe)
        .by_attack()
        .total();
    assert!(((s.view(ally).hp - a_hp0) as f32 / a_dmg as f32) < 0.28);

    // Veil of Discord amplifies Pure Laser by +8%.
    let (mut sv, [tk, tgt]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(15)
            .learn(AbilityId::LASER, 4)
            .item("item_veil_of_discord"),
        Seat::dire(HeroId::PUDGE).east(300).level(15),
    ])
    .build();
    let raw = sv
        .measure(tk, |s| {
            s.hero(tk).cast_on(AbilityId::LASER, tgt).until_hit();
        })
        .damaged(tgt)
        .total();
    sv.hero(tk)
        .refresh_hero(true, true)
        .use_item("item_veil_of_discord")
        .until_cast();
    sv.expect_effect(tgt, EffectId(178));
    let veiled = sv
        .measure(tk, |s| {
            s.hero(tk).cast_on(AbilityId::LASER, tgt).until_hit();
        })
        .damaged(tgt)
        .total();
    assert_eq!(veiled, (raw * 108 + 50) / 100);
}

#[test]
fn mask_of_madness_silences_self_adds_as_and_reduces_armor() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_mask_of_madness"),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .build();
    let (as0, arm0) = (s.view(sven).attack_speed, s.view(sven).armor);
    s.hero(sven).use_item("item_mask_of_madness").until_cast();
    s.expect_status(sven, StatusFlags::SILENCED);
    assert_eq!(s.view(sven).attack_speed - as0, Fixed::from_int(100));
    assert_eq!(arm0 - s.view(sven).armor, Fixed::from_int(7));
}

#[test]
fn crimson_guard_skips_creeps_pavise_soaks_phys_and_solar_crest_self_halving() {
    let (mut s, [hero, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_crimson_guard"),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
        Seat::rad(HeroId::LION).offset(0, 120),
    ])
    .build();
    s.create_creeps(hero, false, offset(ARENA_WEST, 0, 180));
    let creep = s.require_unit(hero, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::CreepMelee
    });
    s.hero(hero).use_item("item_crimson_guard").until_cast();
    s.expect_effect(ally, EffectId(180));
    s.expect_effect(ally, EffectId(181));
    s.expect_no_effect(creep, EffectId(180));

    // Pavise absorbs 150 physical damage.
    s.hero(hero)
        .item("item_pavise")
        .use_item_on("item_pavise", ally)
        .until_cast();
    s.expect_effect(ally, EffectId(182));
    let hp0 = s.view(ally).hp;
    s.hero(foe).damage_on(ally, 150, DamageKind::Physical);
    assert_eq!(s.view(ally).hp, hp0);

    // Solar Crest: +60 AS on ally, +30 AS (50% efficacy) on self.
    s.hero(hero)
        .item("item_solar_crest")
        .refresh_hero(true, true);
    let ally_as0 = s.view(ally).attack_speed;
    s.hero(hero)
        .use_item_on("item_solar_crest", ally)
        .until_cast();
    assert_eq!(s.view(ally).attack_speed - ally_as0, Fixed::from_int(60));
    s.hero(hero).refresh_hero(true, true);
    let self_as0 = s.view(hero).attack_speed;
    s.hero(hero)
        .use_item_on("item_solar_crest", hero)
        .until_cast();
    assert_eq!(s.view(hero).attack_speed - self_as0, Fixed::from_int(30));
}

#[test]
fn heavens_halberd_survives_basic_dispel_and_cleared_by_strong_dispel() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_heavens_halberd"),
        Seat::dire(HeroId::ABADDON)
            .east(250)
            .level(6)
            .learn(AbilityId::APHOTIC_SHIELD, 1)
            .item(ItemId::MANTA),
    ])
    .build();
    s.hero(hero)
        .use_item_on("item_heavens_halberd", foe)
        .until_cast();
    s.expect_status(foe, StatusFlags::DISARMED);
    s.expect_effect(foe, EffectId(184));
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.expect_status(foe, StatusFlags::DISARMED);
    s.hero(foe)
        .cast_on(AbilityId::APHOTIC_SHIELD, foe)
        .until_cast();
    s.expect_no_status(foe, StatusFlags::DISARMED);
}

#[test]
fn skypiercer_riposte_accelerates_cooldown_near_uphill_fogged_enemy() {
    let (mut s, [hero, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(Vec2::from_ints(7906, 10338))
            .item("item_skypiercer"),
        Seat::dire(HeroId::PUDGE).at(Vec2::from_ints(8056, 10338)),
    ])
    .with_fog()
    .build();
    s.hero(hero)
        .use_item_on("item_skypiercer", foe)
        .until_cast();
    s.hero(foe).at(Vec2::from_ints(8192, 10624)).hold();
    s.advance(100.ms());
    assert!(!s.can_see(hero, foe));
    let cd0 = s.view(hero).item_cooldown("item_skypiercer");
    s.advance(2.s());
    let elapsed = cd0.saturating_sub(s.view(hero).item_cooldown("item_skypiercer"));
    assert!((4.2.s()..=4.8.s()).contains(&elapsed), "{elapsed:?}");
}

// =============================================================================
// 3. Atos, Gleipnir, Hex, Abyssal, Orchid, Bloodthorn, EBlade, Nullifier, Soul Ring, Moon Shard, Succubus
// =============================================================================

#[test]
fn rod_of_atos_and_gleipnir_root_ranges() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(15)
            .items(["item_rod_of_atos", "item_gungir"]),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .build();
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe)
        .until_cast();
    s.expect_no_status(foe, StatusFlags::ROOTED);
    s.wait_for_effect(foe, EffectId(185), 1.s());
    s.expect_status(foe, StatusFlags::ROOTED);

    s.advance(2.5.s());
    s.hero(lion).refresh_hero(true, true);
    let aim = offset(s.view(foe).pos, -370, 0);
    s.hero(lion).use_item_on("item_gungir", aim).until_cast();
    s.wait_for_status(foe, StatusFlags::ROOTED, 1.5.s());
}

#[test]
fn scythe_of_vyse_hexes_hero_and_instantly_destroys_illusion() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .offset(0, -250)
            .level(15)
            .item("item_sheepstick"),
        Seat::dire(HeroId::SVEN).at(ARENA_WEST).level(15),
    ])
    .build();
    s.hero(lion)
        .use_item_on("item_sheepstick", foe)
        .until_cast();
    s.expect_effect(foe, EffectId(186));
    for flag in [
        StatusFlags::SILENCED,
        StatusFlags::DISARMED,
        StatusFlags::MUTED,
    ] {
        s.expect_status(foe, flag);
    }
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(140));
    s.wait_effect_end(foe, EffectId(186));

    s.hero(foe).item(ItemId::MANTA);
    let ill = s.spawn_manta_illusions(foe)[0];
    let ill_pos = s.unit_view(ill).pos;
    let ill_in_lion = s
        .view_of(lion)
        .units()
        .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::SVEN) && u.pos == ill_pos)
        .unwrap()
        .id;
    s.hero(lion)
        .refresh_hero(true, true)
        .use_item_on("item_sheepstick", ill_in_lion)
        .until_cast();
    s.wait_for_unit_gone(ill, 0.5.s());
}

#[test]
fn abyssal_blade_overwhelm_pierces_bkb_and_deals_zero_damage() {
    // Non-BKB target takes 0 Overwhelm damage.
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(11)
            .max_abilities()
            .item("item_abyssal_blade"),
        Seat::dire(HeroId::SVEN).east(250).level(11).max_abilities(),
    ])
    .passive()
    .build();
    s.measure(sven, |s| {
        s.hero(axe)
            .use_item_on("item_abyssal_blade", sven)
            .until_cast();
        s.wait_status(sven, StatusFlags::STUNNED);
    })
    .damaged(sven)
    .by_item("item_abyssal_blade")
    .assert_none();

    // BKB target is still stunned (pierces Debuff Immunity) and takes 0 damage.
    let (mut sb, [sven_b, foe_b]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).level(15).item("item_abyssal_blade"),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(15)
            .item("item_black_king_bar"),
    ])
    .build();
    sb.hero(foe_b).use_item("item_black_king_bar").until_cast();
    let hp0 = sb.view(foe_b).hp;
    sb.measure(foe_b, |s| {
        s.hero(sven_b)
            .use_item_on("item_abyssal_blade", foe_b)
            .until_cast();
    })
    .damaged(foe_b)
    .by_item("item_abyssal_blade")
    .assert_none();
    sb.expect_status(foe_b, StatusFlags::STUNNED);
    sb.expect_effect(foe_b, EffectId::BASHED);
    assert_eq!(sb.view(foe_b).hp, hp0);
}

#[test]
fn orchid_and_bloodthorn_end_bursts_true_strike_and_magic_rider() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(15).item("item_orchid"),
        Seat::dire(HeroId::PUDGE).east(350),
    ])
    .build();
    s.hero(lion).use_item_on("item_orchid", foe).until_cast();
    s.expect_status(foe, StatusFlags::SILENCED);
    s.expect_effect(foe, EffectId(188));
    s.hero(lion).damage_on(foe, 400, DamageKind::Pure);
    let burst = s
        .measure(lion, |s| s.advance(5.2.s()))
        .damaged(foe)
        .by_item("item_orchid")
        .total();
    assert_eq!(burst, 88);

    // Bloodthorn: True Strike vs Butterfly, 50 magic rider (37 after 27% MR), 60% expiry burst once.
    let (mut sb, [sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_bloodthorn"),
        Seat::dire(HeroId::PUDGE).east(120).item(ItemId::BUTTERFLY),
    ])
    .build();
    sb.hero(sven)
        .use_item_on("item_bloodthorn", pudge)
        .until_cast();
    let log = sb.measure(sven, |s| {
        s.hero(sven).attack(pudge).until_hit();
        s.hero(sven).hold();
    });
    log.misses().assert_none();
    assert_eq!(log.damaged(pudge).kind(DamageKind::Magical).total(), 37);

    sb.hero(sven).at(arena_east(-400)).hold();
    let burst_cnt = sb
        .measure(sven, |s| s.advance(5.2.s()))
        .damaged(pudge)
        .by_item("item_bloodthorn")
        .count();
    assert_eq!(burst_cnt, 1);
}

#[test]
fn ethereal_blade_enemy_vs_ally_and_nullifier_continuous_ghost_dispel() {
    let (mut s, [lion, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(15)
            .items(["item_ethereal_blade", "item_nullifier"]),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::GHOST_SCEPTER),
        Seat::rad(HeroId::SVEN).offset(0, 120),
    ])
    .build();
    let eb_dmg = s
        .measure(lion, |s| {
            s.hero(lion)
                .use_item_on("item_ethereal_blade", foe)
                .until_hit();
        })
        .damaged(foe)
        .total();
    s.expect_status(foe, StatusFlags::ETHEREAL);
    assert!(eb_dmg > 100);

    s.hero(lion).refresh_hero(true, true);
    s.measure(lion, |s| {
        s.hero(lion)
            .use_item_on("item_ethereal_blade", ally)
            .until_cast();
        s.wait_for_status(ally, StatusFlags::ETHEREAL, 1.s());
    })
    .damaged(ally)
    .positive()
    .assert_none();

    // Nullifier strips Ghost Form and continuously dispels re-applied Ghost Form.
    s.advance(4.5.s());
    s.hero(foe).use_item(ItemId::GHOST_SCEPTER).until_cast();
    s.expect_status(foe, StatusFlags::ETHEREAL);
    s.hero(lion).use_item_on("item_nullifier", foe).until_cast();
    s.wait_for_effect(foe, EffectId::NULLIFIER_MUTE, 1.5.s());
    s.expect_no_status(foe, StatusFlags::ETHEREAL);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item(ItemId::GHOST_SCEPTER)
        .until_cast();
    s.advance(300.ms());
    s.expect_no_status(foe, StatusFlags::ETHEREAL);
}

#[test]
fn soul_ring_temp_mana_and_moon_shard_consume_self_vs_ally() {
    let (mut s, [sven, _, ally]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_soul_ring").pools(5, 30),
        Seat::dire(HeroId::PUDGE).at(ARENA_EAST),
        Seat::rad(HeroId::LION).offset(0, 120),
    ])
    .build();
    let mp0 = s.view(sven).mana;
    s.hero(sven).use_item("item_soul_ring").until_cast();
    assert!(s.is_alive(sven) && s.view(sven).hp >= 1);
    s.expect_effect(sven, EffectId(192));
    assert!(s.view(sven).mana - mp0 >= 168);
    s.advance(10.2.s());
    s.expect_no_effect(sven, EffectId(192));
    assert!(s.view(sven).mana < mp0 + 60);

    s.hero(sven).item("item_moon_shard");
    let as_car = s.view(sven).attack_speed;
    s.hero(sven)
        .use_item_on("item_moon_shard", sven)
        .until_cast();
    assert!(s.player(sven).upgrades().unwrap().moon_shard);
    assert_eq!(as_car - s.view(sven).attack_speed, Fixed::from_int(80));

    // Second Moon Shard cannot be consumed on self, can be consumed on ally (+60 AS).
    s.hero(sven).item("item_moon_shard");
    let as_pre2 = s.view(sven).attack_speed;
    let ms_slot = s.view(sven).slot_of("item_moon_shard").unwrap();
    let sven_id = s.view(sven).id;
    s.hero(sven).order(Order::Use {
        slot: ms_slot,
        target: Target::Unit(sven_id),
    });
    s.advance(150.ms());
    assert!(s.view(sven).has_item("item_moon_shard"));
    assert_eq!(s.view(sven).attack_speed, as_pre2);

    let ally_as0 = s.view(ally).attack_speed;
    s.hero(sven)
        .use_item_on("item_moon_shard", ally)
        .until_cast();
    assert!(s.player(ally).upgrades().unwrap().moon_shard);
    assert_eq!(s.view(ally).attack_speed - ally_as0, Fixed::from_int(60));
}

#[test]
fn voodoo_mask_heals_pure_sonic_wave_via_qop_succubus() {
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(16)
            .learn(AbilityId::SONIC_WAVE, 3)
            .pools(30, 100),
        Seat::dire(HeroId::PUDGE).east(250).level(15),
    ])
    .build();
    // The first wave keeps dealing damage after impact. Use separate fights
    // with identical spacing so Succubus, regeneration and the first pulse cancel.
    let bite = |s: &mut TestServer, qop, foe| {
        let hp = s.view(qop).hp;
        let pos = s.view(foe).pos;
        let damage = s
            .hero(qop)
            .cast_on(AbilityId::SONIC_WAVE, pos)
            .until_hit_on(foe)
            .damage_on(foe);
        (damage, s.view(qop).hp - hp)
    };
    let (plain, heal) = bite(&mut s, qop, foe);
    let (mut s, [qop, foe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(16)
            .learn(AbilityId::SONIC_WAVE, 3)
            .pools(30, 100)
            .item("item_voodoo_mask"),
        Seat::dire(HeroId::PUDGE).east(250).level(15),
    ])
    .build();
    let (damage, with_mask) = bite(&mut s, qop, foe);
    assert_eq!(damage, plain);
    // Voodoo Mask adds 15% to the 45 pure pulse. Whole HP subtraction floors or ceils.
    assert!(
        (damage * 15 / 100..=(damage * 15 + 99) / 100).contains(&(with_mask - heal)),
        "{damage} {with_mask} {heal}"
    );
}

// =============================================================================
// 4. Targeted Regressions (Bloodthorn, Crimson, Skypiercer, Veil, Nullifier, Soul Ring, BKB, etc.)
// =============================================================================

#[test]
fn bloodthorn_soul_rend_gives_lycan_wolves_true_strike() {
    let (mut s, [lycan, axe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .at(arena_offset(0, 0))
            .learn(AbilityId::SUMMON_WOLVES, 1)
            .item("item_bloodthorn"),
        Seat::dire(HeroId::AXE)
            .east(200)
            .items([ItemId::BUTTERFLY; 3]),
    ])
    .build();
    s.hero(lycan).cast(AbilityId::SUMMON_WOLVES).until_cast();
    let wolf = s.wait_spawn(lycan, "wolf summoned", |u| {
        u.effects.iter().any(|e| e.id == EffectId::LYCAN_WOLF)
    });
    s.hero(lycan).apply_modifier(
        wolf,
        ModifierSpec {
            attack_speed: 1000,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    s.hero(lycan)
        .use_item_on("item_bloodthorn", axe)
        .until_effect(axe, EffectId::BLOODTHORN_DEBUFF);
    let log = s.measure(lycan, |s| {
        s.unit(wolf).attack(axe);
        s.advance(2.5.s());
    });
    assert!(log.attack_launched().by(wolf).on(axe).count() >= 4);
    log.misses().by(wolf).on(axe).assert_none();
}

#[test]
fn bloodthorn_does_not_give_true_strike_to_another_players_hero() {
    let misses = |apply_soul_rend: bool| -> usize {
        let (mut s, [bh, sven, jugg]) = TestServer::arena([
            Seat::rad(HeroId::BOUNTY_HUNTER)
                .item("item_bloodthorn")
                .refresh(),
            Seat::dire(HeroId::SVEN)
                .at(arena_offset(380, 0))
                .items([ItemId::BUTTERFLY; 3]),
            Seat::rad(HeroId::JUGGERNAUT).at(arena_offset(250, 50)),
        ])
        .build();
        s.hero(jugg).apply_modifier(
            jugg,
            ModifierSpec {
                attack_speed: 1000,
                ..ModifierSpec::NOMINAL
            },
            10.s(),
        );
        if apply_soul_rend {
            s.hero(bh)
                .use_item_on("item_bloodthorn", sven)
                .until_cast_within(1.s());
            s.expect_status(sven, StatusFlags::SILENCED);
        } else {
            s.advance(0.17.s());
        }
        let log = s.measure(jugg, |s| {
            s.hero(jugg).attack(sven);
            s.advance(3.7.s());
        });
        assert!(log.attack_launched().by(jugg).on(sven).count() >= 6);
        log.misses().by(jugg).on(sven).count()
    };
    assert!(misses(false) > 0 && misses(true) > 0);
}

#[test]
fn crimson_guard_block_tracks_the_casters_max_health_after_activation() {
    let opening_hit = |gain_health: bool| -> i32 {
        let (mut s, [lina, axe, sven]) = TestServer::arena([
            Seat::rad(HeroId::LINA).item("item_crimson_guard"),
            Seat::rad(HeroId::AXE).east(200),
            Seat::dire(HeroId::SVEN)
                .offset(200, 75)
                .item(ItemId::RAPIER),
        ])
        .build();
        let crimson = item_by_key("item_crimson_guard").unwrap();
        s.hero(lina).use_item("item_crimson_guard");
        s.wait_for_effect_from(axe, Inflictor::Item(crimson), 0.3.s());
        let hp0 = s.view(lina).max_hp;
        if gain_health {
            s.hero(lina).item(ItemId::HEART);
            assert!(s.view(lina).max_hp > hp0);
        }
        s.measure(axe, |s| {
            s.hero(sven).attack(axe).until_hit();
        })
        .damaged(axe)
        .by_source_seat(sven)
        .kind(DamageKind::Physical)
        .amounts()[0]
    };
    assert!(opening_hit(true) < opening_hit(false));
}

#[test]
fn skypiercer_riposte_stops_accelerating_next_to_an_invisible_clinkz() {
    let (mut s, [sven, clinkz]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_skypiercer"),
        Seat::dire(HeroId::CLINKZ)
            .east(250)
            .item(ItemId::SHADOW_BLADE),
    ])
    .with_fog()
    .build();
    s.hero(sven)
        .use_item_on("item_skypiercer", clinkz)
        .until_cast();
    let cd0 = s.view(sven).item_cooldown("item_skypiercer");
    assert!(cd0 > 3.s());
    s.advance(0.6.s());
    assert!(cd0.saturating_sub(s.view(sven).item_cooldown("item_skypiercer")) >= 1.2.s());

    s.hero(clinkz).use_item(ItemId::SHADOW_BLADE);
    s.wait_until(1.s(), "Clinkz invisible & undetected", |s| {
        s.view(clinkz).has_status(StatusFlags::INVISIBLE) && !s.can_see(sven, clinkz)
    });
    let cd1 = s.view(sven).item_cooldown("item_skypiercer");
    s.advance(1.s());
    let drop = cd1.saturating_sub(s.view(sven).item_cooldown("item_skypiercer"));
    assert!((950.ms()..=1100.ms()).contains(&drop), "{drop:?}");
}

#[test]
fn skypiercer_can_disarm_again_after_its_accelerated_cooldown() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_skypiercer"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    s.hero(sven)
        .use_item_on("item_skypiercer", axe)
        .until_cast();
    s.expect_status(axe, StatusFlags::DISARMED);
    s.advance(7.s());
    assert_eq!(
        s.view(sven).item_cooldown("item_skypiercer"),
        Duration::ZERO
    );
    s.hero(sven)
        .use_item_on("item_skypiercer", axe)
        .until_cast();
    s.expect_status(axe, StatusFlags::DISARMED);
}

#[test]
fn veil_of_discord_applies_spell_weakness_to_cycloned_enemies() {
    let (mut s, [warlock, axe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK).item("item_veil_of_discord"),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item("item_wind_waker")
            .refresh(),
    ])
    .passive()
    .build();
    let wind_waker = effect_by_key("modifier_wind_waker");
    let veil_debuff = effect_by_key("modifier_item_veil_of_discord_debuff");
    s.hero(axe)
        .use_item_on("item_wind_waker", axe)
        .until_effect(axe, wind_waker);
    s.hero(warlock)
        .use_item("item_veil_of_discord")
        .until_cast();
    s.advance(100.ms());
    s.expect_effect(axe, veil_debuff);
}

#[test]
#[allow(clippy::float_arithmetic)]
fn crimson_guard_active_does_not_apply_ranged_hero_penalty_to_towers() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_crimson_guard")
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).item("item_relic"),
    ])
    .immortal_structures(false)
    .build();
    let tower = s.tower(axe, Team::Radiant, 1, 1);
    let tpos = s.unit_view(tower).pos;
    s.hero(axe).at(east(tpos, 120));
    s.hero(sven).at(east(tpos, 180));
    s.advance(70.ms());

    let expected_block = 70 + (s.view(axe).max_hp * 2 / 100);
    let (atk_min, atk_max) = (
        s.view(sven).attack_damage_min,
        s.view(sven).attack_damage_max,
    );
    assert!(atk_min > expected_block);
    let armor = f64::from(s.unit_view(tower).armor.raw) / f64::from(Fixed::ONE.raw);
    let mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor);
    let exp_min = (((atk_min - expected_block) as f64) * 0.5 * mult).floor() as i32;
    let exp_max = (((atk_max - expected_block) as f64) * 0.5 * mult).ceil() as i32;

    s.hero(axe)
        .use_item("item_crimson_guard")
        .until_effect(tower, EffectId::CRIMSON_GUARD_EXTRA);
    let hit = s
        .measure(axe, |s| {
            s.hero(sven).attack(tower).until_hit();
        })
        .damaged_unit(tower.id())
        .amounts()[0];
    assert!(
        (exp_min..=exp_max).contains(&hit),
        "hit={hit} not in [{exp_min}..={exp_max}]"
    );
}

#[test]
fn item_nullifier_allied_forced_movement_reduction_misses_hero_abilities() {
    let measure = |nullified: bool| -> i64 {
        let (mut s, [snap, sven, axe]) = TestServer::arena([
            Seat::rad(HeroId::SNAPFIRE)
                .at(arena_offset(-180, 0))
                .learn(AbilityId::FIRESNAP_COOKIE, 1),
            Seat::rad(HeroId::SVEN).at(ARENA_WEST),
            // Off the line of the hop, which would end on Axe's own body.
            Seat::dire(HeroId::AXE)
                .at(arena_offset(450, 300))
                .item("item_nullifier")
                .no_auto_attack(),
        ])
        .build();
        s.hero(axe).root_self(10.s());
        s.hero(sven).move_to(arena_east(30));
        s.advance(170.ms());
        s.hero(sven).stop();
        if nullified {
            s.hero(axe)
                .use_item_on("item_nullifier", sven)
                .until_effect(sven, EffectId::NULLIFIER_MUTE);
        }
        let start = s.view(sven).pos;
        s.hero(snap)
            .cast_on(AbilityId::FIRESNAP_COOKIE, sven)
            .until_cast();
        s.advance(1.5.s());
        dist_units(s.view(sven).pos, start)
    };
    let (normal, nullified) = (measure(false), measure(true));
    // Nullifier's `knockback_reduction` 60 leaves 40% of the hop; distances count whole units
    // (truncated), so 40% of the truncated hop or one more.
    assert!(normal >= 350 && (normal * 40 / 100..=normal * 40 / 100 + 1).contains(&nullified));
}

#[test]
fn skypiercer_riposte_activates_from_enemy_hero_in_fog_of_war() {
    let mid_open = Vec2::from_ints(9000, 9000);
    let (mut s, [axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(offset(mid_open, -110, 0))
            .item("item_skypiercer"),
        Seat::dire(HeroId::PUDGE).at(offset(mid_open, 150, 0)),
    ])
    .with_fog()
    .build();
    s.hero(axe).stop();
    s.hero(pudge).stop();
    s.hero(axe)
        .use_item_on("item_skypiercer", pudge)
        .until_cast();
    assert!(s.view(axe).item_cooldown("item_skypiercer") >= 13.s());

    for dy in [-128, 0, 128] {
        s.plant_tree(axe, offset(mid_open, 0, dy));
    }
    s.hero(axe).at(offset(mid_open, -110, 0)).stop();
    s.hero(pudge).at(offset(mid_open, 150, 0)).stop();
    s.advance(200.ms());
    assert!(!s.can_see(axe, pudge));
    assert!(s.view(axe).pos.within(s.view(pudge).pos, rules::units(500)));

    let cd0 = s.view(axe).item_cooldown("item_skypiercer");
    s.advance(4.s());
    let elapsed = cd0.saturating_sub(s.view(axe).item_cooldown("item_skypiercer"));
    assert!((8.8.s()..=9.2.s()).contains(&elapsed), "{elapsed:?}");
}

#[test]
fn soul_ring_used_again_adds_temporary_mana_and_all_of_it_is_taken_back() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(arena_offset(0, 0))
            .level(16)
            .item("item_soul_ring")
            .pools(100, 20),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .build();
    let base = s.view(axe).mana;
    s.hero(axe).use_item("item_soul_ring").until_cast();
    assert!(s.view(axe).mana >= base + 165);
    s.hero(axe)
        .refresh_hero(true, false)
        .use_item("item_soul_ring")
        .until_cast();
    assert!((base + 335..=base + 350).contains(&s.view(axe).mana));
    s.advance(11.s());
    assert!(s.view(axe).mana <= base + 50);
}

#[test]
fn orchid_and_bloodthorn_refresh_preserve_accumulated_damage() {
    // Bloodthorn Soul Rend refreshed after Finger of Death.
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
    assert_eq!(burst, 224);

    // Orchid Malevolence Soul Burn refreshed after 1000 pure damage.
    let (mut s2, [lion2, axe2]) = TestServer::arena([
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
    s2.hero(lion2)
        .use_item_on("item_orchid", axe2)
        .until_effect(axe2, EffectId::ORCHID_MALEVOLENCE_DEBUFF);
    s2.deal_damage(lion2, axe2, 1000, DamageKind::Pure);
    let pop = s2
        .measure(lion2, |s| {
            s.hero(lion2)
                .refresh()
                .use_item_on("item_orchid", axe2)
                .until_cast();
            s.wait_effect_end(axe2, EffectId::ORCHID_MALEVOLENCE_DEBUFF);
        })
        .damaged(axe2)
        .by_item("item_orchid")
        .total();
    assert_eq!(pop, 204);
}

#[test]
fn blade_mail_reflected_damage_breaks_blink_and_bottle() {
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
    s.wait_until(2.s(), "Blade Mail reflection sets Blink back", |s| {
        s.view(lina).item_cooldown(ItemId::BLINK_DAGGER) > Duration::ZERO
    });
    assert_eq!(s.view(lina).item_cooldown(ItemId::BLINK_DAGGER), 3.s());
    s.expect_no_effect(lina, EffectId::BOTTLE_REGENERATION);
}

#[test]
fn blade_mail_passive_return_does_not_stack_across_two_copies() {
    let run = |copies: usize| -> i32 {
        let mut axe_spec = Seat::dire(HeroId::AXE).east(250).level(10).max_abilities();
        for _ in 0..copies {
            axe_spec = axe_spec.item("item_blade_mail");
        }
        let (mut s, [sven, axe]) =
            TestServer::arena([Seat::rad(HeroId::SVEN).level(10).max_abilities(), axe_spec])
                .build();
        let dmg = s
            .measure(sven, |s| {
                s.hero(sven).attack(axe).until_damage_on(sven);
            })
            .damaged(sven)
            .by_item("item_blade_mail")
            .total();
        assert!(dmg > 0);
        dmg
    };
    assert_eq!(run(2), run(1));
}

#[test]
fn black_king_bar_avatar_ignores_buff_duration_amplification() {
    let (mut s, [largo, _]) = TestServer::arena([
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
        .unwrap();
    let dur = s.ticks_to_dur(bkb.time.map(|t| t.total).unwrap());
    assert_eq!(dur, 9.s());
}

#[test]
fn bloodstone_bloodpact_loses_spell_lifesteal_when_moved_to_backpack() {
    let sample = |cast: bool| -> i32 {
        let (mut s, [lina, axe]) = TestServer::arena([
            Seat::rad(HeroId::LINA)
                .level(19)
                .max_abilities()
                .item("item_bloodstone")
                .pools(40, 100),
            Seat::dire(HeroId::AXE).east(250).level(19).max_abilities(),
        ])
        .facing_each_other()
        .passive()
        .build();
        s.hero(lina)
            .use_item("item_bloodstone")
            .until_cast()
            .backpack("item_bloodstone", 0);
        let before = s.view(lina).hp;
        let log = s.measure(lina, |s| {
            if cast {
                s.hero(lina).cast_on(AbilityId::LAGUNA_BLADE, axe);
            }
            s.advance(1.s());
        });
        if cast {
            log.damaged(axe)
                .by_ability(AbilityId::LAGUNA_BLADE)
                .assert_any();
        }
        s.view(lina).hp - before
    };
    assert_eq!(sample(true), sample(false));
}

#[test]
fn crimson_guard_aura_stacks_with_assault_cuirass_and_skips_lane_creeps() {
    let (mut s, [axe, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::rad(HeroId::SVEN).east(-180),
        Seat::dire(HeroId::LINA).east(250),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(axe, Team::Radiant, arena_east(-100));
    let (ally_base, creep_base) = (s.view(sven).armor, s.unit_view(creep).armor);
    s.hero(axe).item("item_assault").item("item_crimson_guard");
    s.wait_until(2.s(), "AC + Crimson Guard auras apply", |s| {
        s.view(sven).armor - ally_base >= Fixed::from_int(7)
            && s.unit_view(creep).armor - creep_base >= Fixed::from_int(5)
    });
    assert_eq!(
        s.view(sven).armor - ally_base,
        Fixed::from_int(7),
        "Crimson Guard (+2) + AC (+5) on allied hero"
    );
    assert_eq!(
        s.unit_view(creep).armor - creep_base,
        Fixed::from_int(5),
        "Crimson Guard skips lane creeps (+5 AC only)"
    );
}

#[test]
fn moon_shard_night_vision_does_not_stack() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_moon_shard"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .night()
    .immortal_heroes(true)
    .build();
    let v1 = s.view(sven).vision_radius().unwrap().to_int();
    s.hero(sven).item("item_moon_shard");
    assert_eq!(s.view(sven).vision_radius().unwrap().to_int(), v1);
}

#[test]
fn solar_crest_self_cast_grants_full_350_barrier_and_2_5_armor() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .item("item_solar_crest"),
        Seat::dire(HeroId::AXE).at(offset(RIVER, 1200, 0)).level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(12)
    .build();
    let arm0 = s.view(sven).armor;
    s.hero(sven)
        .use_item_on("item_solar_crest", sven)
        .until_cast();
    let sc = item("item_solar_crest");
    let view = s.view(sven);
    let shield = view
        .effects
        .iter()
        .find(|e| e.id == EffectId::PAVISE_SHIELD && e.inflictor == Some(Inflictor::Item(sc)))
        .expect("Solar Crest barrier effect");
    assert_eq!(shield.stacks, None);
    assert_eq!(view.barrier_remaining(EffectId::PAVISE_SHIELD), 350);
    assert_eq!(view.armor - arm0, Fixed::from_ratio(5, 2));
}

#[test]
fn crimson_guard_damage_block_does_not_block_plague_ward_attacks() {
    let (mut s, [cg_axe, plain_axe, veno]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(19)
            .item("item_crimson_guard"),
        Seat::rad(HeroId::AXE).at(offset(RIVER, 0, 220)).level(19),
        Seat::dire(HeroId::VENOMANCER)
            .at(offset(RIVER, 400, 0))
            .level(19)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(22)
    .passive()
    .build();
    let spot = offset(RIVER, 200, 110);
    s.hero(veno)
        .face_toward(spot)
        .cast_on(AbilityId::PLAGUE_WARD, spot)
        .until_cast();
    let ward = s.wait_spawn(veno, "Plague Ward", |u| {
        u.team == Team::Dire && u.kind == UnitKind::WardCombat
    });
    s.hero(veno).at(offset(RIVER, 1500, 0)).stop();

    let plain_hit = s
        .measure(plain_axe, |s| {
            s.unit(ward).attack(plain_axe).until_hit_on(plain_axe);
        })
        .damaged(plain_axe)
        .kind(DamageKind::Physical)
        .positive()
        .amounts()[0];
    assert!(plain_hit >= 10);

    s.hero(cg_axe).use_item("item_crimson_guard").until_cast();
    let cg_hit = s
        .measure(cg_axe, |s| {
            s.unit(ward).attack(cg_axe).until_hit_on(cg_axe);
        })
        .damaged(cg_axe)
        .kind(DamageKind::Physical)
        .positive()
        .amounts()[0];
    assert!(cg_hit * 2 >= plain_hit, "plain={plain_hit}, cg={cg_hit}");
}

#[test]
fn refresher_orb_cooldown_pauses_in_backpack_for_shared_refresher_shard() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher"),
        Seat::dire(HeroId::AXE).at(offset(RIVER, 1200, 0)).level(19),
    ])
    .preset(RulePreset::SoloMid)
    .seed(30)
    .build();
    s.hero(lion).use_item("item_refresher").until_cast();
    let cd0 = s.view(lion).item_cooldown("item_refresher");
    assert!(cd0 > 100.s());
    s.hero(lion).backpack("item_refresher", 0);
    s.advance(10.s());
    s.hero(lion).item(ItemId::REFRESHER_SHARD);
    let (orb_cd, shard_cd) = (
        s.view(lion).item_cooldown("item_refresher"),
        s.view(lion).item_cooldown(ItemId::REFRESHER_SHARD),
    );
    assert!(
        orb_cd >= cd0.saturating_sub(0.15.s())
            && orb_cd >= shard_cd
            && orb_cd - shard_cd <= 0.15.s()
    );
}

#[test]
fn shadow_amulet_is_dispellable_and_soul_ring_is_undispellable() {
    let (mut s, [sven, axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .item("item_soul_ring"),
        Seat::rad(HeroId::AXE)
            .at(offset(RIVER, 0, 150))
            .level(15)
            .item(ItemId::SHADOW_AMULET),
        Seat::dire(HeroId::LION)
            .at(offset(RIVER, 550, 0))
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
    let sr = Inflictor::Item(item("item_soul_ring"));
    assert!(s.view(sven).has_effect_from(sr));

    s.hero(lion)
        .use_item_on("item_nullifier", sven)
        .until_cast();
    s.wait_effect_end(sven, EffectId::SHADOW_AMULET_FADE);
    s.expect_no_effect(sven, EffectId::SHADOW_AMULET_FADE);
    assert!(s.view(sven).has_effect_from(sr));
}

#[test]
fn solar_crest_passive_move_speed_stacks_with_wind_lace() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .item("item_solar_crest"),
        Seat::dire(HeroId::AXE).at(offset(RIVER, 1500, 0)).level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(45)
    .build();
    let ms0 = s.view(sven).move_speed;
    s.hero(sven).item(ItemId::WIND_LACE);
    assert_eq!(s.view(sven).move_speed, ms0 + Fixed::from_int(15));
}

/// Dota follows Abyssal Blade's Overwhelm with an attack against its target.
#[test]
fn dotaoss_bug_overwhelm_follows_with_an_attack() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_abyssal_blade").passive(),
        Seat::dire(HeroId::SVEN).east(120).passive(),
    ])
    .build();
    let before = s.observe(sven).hp;
    s.hero(axe)
        .use_item_on("item_abyssal_blade", sven)
        .until_cast();
    s.advance(1.2.s());
    (before - s.observe(sven).hp).assert_gt(0);
}

/// A basic debuff dispel removes Ghost Form when an enemy inflicted it with Ethereal Blade.
#[test]
fn dotaoss_bug_enemy_ethereal_blade_is_a_dispellable_debuff() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [kunkka, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .item("item_ethereal_blade")
            .passive(),
        Seat::dire(HeroId::SVEN).east(180).passive(),
    ])
    .build();
    s.hero(kunkka)
        .use_item_on("item_ethereal_blade", sven)
        .until_hit_on(sven);
    s.advance(66.ms());
    s.observe(sven).ethereal.assert_true();
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven).ethereal.assert_false();
}

#[test]
fn skypiercer_disarm_publishes_its_own_modifier_identity_on_kez() {
    use dotaoss_core::effect_def;
    use dotaoss_core::item_by_key;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Inflictor;
    use dotaoss_proto::StatusFlags;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_EAST;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;

    let (mut s, [sven, kez]) = arena_all([
        Seat::rad(HeroId::SVEN).at(ARENA).item("item_skypiercer"),
        Seat::dire(HeroId::KEZ).at(ARENA_EAST),
    ]);
    s.hero(sven)
        .use_item_on("item_skypiercer", kez)
        .until_cast_within(1.5.s());
    s.wait_for_status(kez, StatusFlags::DISARMED, 1.s());
    let item = item_by_key("item_skypiercer").unwrap();
    let eff = s.view(kez).effect_from(Inflictor::Item(item)).unwrap();
    assert_eq!(
        effect_def(eff.id).unwrap().key,
        "modifier_skypiercer_debuff"
    );
}

#[test]
fn item_barriers_project_physical_and_magical_shields_on_unit_view() {
    use dotaoss_proto::BarrierKind;

    let (mut s, [sven, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_pavise")
            .item("item_glimmer_cape")
            .item("item_pipe"),
        Seat::rad(HeroId::LION).east(200),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    s.hero(sven).use_item_on("item_pavise", ally).until_cast();
    s.hero(sven)
        .use_item_on("item_glimmer_cape", ally)
        .until_cast();
    s.hero(sven).use_item("item_pipe").until_cast();
    s.advance(100.ms());

    let barriers = &s.view(ally).barriers;
    let phys: Vec<_> = barriers
        .iter()
        .filter(|b| b.kind == BarrierKind::Physical)
        .collect();
    let mag: Vec<_> = barriers
        .iter()
        .filter(|b| b.kind == BarrierKind::Magical)
        .collect();
    assert_eq!(
        phys.len(),
        1,
        "Pavise projects 1 physical barrier: {barriers:?}"
    );
    assert!(phys[0].remaining > 0 && phys[0].remaining == phys[0].maximum);
    assert_eq!(
        mag.len(),
        2,
        "Glimmer Cape and Pipe project 2 magical barriers: {barriers:?}"
    );
    assert!(
        mag.iter()
            .all(|b| b.remaining > 0 && b.remaining == b.maximum)
    );
}
