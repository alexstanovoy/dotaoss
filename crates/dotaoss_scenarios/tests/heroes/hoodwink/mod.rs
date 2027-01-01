//! Black-box causal end-to-end tests for Hoodwink (`npc_dota_hero_hoodwink`, Dota 7.42a build 7029).
//!
//! Covers base stats & L1–L30 growth, all 8 talents, Mistwoods Wayfarer innate, Acorn Shot (Q),
//! Bushwhack (W), Scurry (E), Decoy (Scepter), Hunter's Boomerang (Shard), Sharpshooter / Release (R),
//! `unwired.txt` parameters (`DECOY_V.projectile_speed`, `SHARPSHOOTER_V.turn_rate`), and global
//! cross-mechanics (Kaya backpack swap, Refresher Orb, TP Scroll, Aegis, Linken's/Lotus, BKB).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, TalentSlot, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::dire;
use dotaoss_scenarios::helpers::{arena_passive, night_arena, warlock_golem_at};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn me() -> Seat {
    Seat::rad(Hero::HOODWINK)
}

fn pudge_at(dx: i32) -> Seat {
    Seat::dire(Hero::PUDGE).east(dx)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

fn duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([rad, dire]).passive().build()
}

fn land_one_attack(s: &mut TestServer, attacker: SeatHandle, victim: SeatHandle) {
    s.hero(attacker).attack(victim).until_damage_on(victim);
    s.hero(attacker).stop().hold();
}

// =============================================================================
// 1. Base Stats, L1–L30 Growth, Stat Talents (L10L, L15L) & Attack Range
// =============================================================================

/// Verifies Hoodwink L1 base stats (`STR 16+2.0`, `AGI 22+3.6`, `INT 21+2.9`, HP `520`,
/// mana `327`, armor `22/6`, dmg `47..54` avg `50`, MS `315`, attack range `575`),
/// per-level growth through L30, L10L (`+200` HP), L15L (`+15` AGI), and Dragon Lance (`+130`).
#[test]
fn hoodwink_base_stats_level_1_to_30_and_stat_talents() {
    let (mut s, [hw, foe]) = duel(me(), lina_at(650).items([Item::HEART; 2]));

    s.observe(hw).max_hp.assert_eq(520);
    s.observe(hw).max_mana.assert_eq(327);
    s.observe(hw)
        .armor
        .assert_ratio(11, 3, "L1 Hoodwink armor 0 + 22/6");
    s.observe(hw).attack_damage.assert_eq(50);
    s.observe(hw).move_speed.assert_eq(fx(315));
    s.observe(hw)
        .ability(Ab::HOODWINK_MISTWOODS_WAYFARER)
        .level
        .assert_eq(1);
    s.observe(hw)
        .ability(Ab::HOODWINK_ACORN_SHOT)
        .level
        .assert_eq(0);

    // Base attack range 575 (+48 hulls = 623): attacking Lina at 650u forces movement.
    land_one_attack(&mut s, hw, foe);
    s.observe(hw).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(hw).at(ARENA_WEST).hold();

    let checkpoints: &[(u8, i32, i32, Option<i32>, i32)] = &[
        (2, 560, 351, Some(53), 256),
        (5, 680, 459, Some(64), 364),
        (6, 720, 495, None, 400),
        (10, 880, 639, Some(82), 544),
        (11, 920, 675, None, 580),
        (15, 1080, 807, Some(100), 724),
        (20, 1280, 987, Some(118), 904),
        (21, 1320, 1023, None, 940),
        (25, 1480, 1155, Some(136), 1084),
        (30, 1680, 1335, Some(154), 1264),
    ];
    for &(lvl, hp, mana, dmg, agi_tenths) in checkpoints {
        s.hero(hw).level(lvl);
        s.observe(hw).max_hp.assert_eq(hp);
        s.observe(hw).max_mana.assert_eq(mana);
        if let Some(dmg) = dmg {
            s.observe(hw).attack_damage.assert_eq(dmg);
        }
        let lo = Fixed::from_ratio(agi_tenths, 60) - Fixed { raw: 3 };
        let hi = Fixed::from_ratio(agi_tenths, 60) + Fixed { raw: 3 };
        s.observe(hw).armor.assert_in(Interval::data(
            "Hoodwink AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }

    // L10L (+200 HP) and L15L (+15 AGI -> +15 dmg, +2.5 armor).
    s.hero(hw)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    s.observe(hw).max_hp.assert_eq(1880);
    s.observe(hw).attack_damage.assert_eq(169);
    let lo_t = Fixed::from_ratio(1264 + 150, 60) - Fixed { raw: 3 };
    let hi_t = Fixed::from_ratio(1264 + 150, 60) + Fixed { raw: 3 };
    s.observe(hw).armor.assert_in(Interval::data(
        "L30 Hoodwink +15 AGI L15L armor",
        lo_t..=hi_t,
    ));

    // Dragon Lance (+130 attack range -> 705): attacks Lina at 650u without moving.
    s.hero(hw).item(Item::DRAGON_LANCE);
    land_one_attack(&mut s, hw, foe);
    s.observe(hw).pos.assert_eq(ARENA_WEST);
}

// =============================================================================
// 2. Innate — Mistwoods Wayfarer
// =============================================================================

/// Mistwoods Wayfarer (`radius 275`, `10 + 1*lvl`% redirect chance, `breakable`):
/// - Uses ranged Lina (at `340u`, outside Sprout ring) so Sprout never blocks attacks.
/// - Redirects a random 40% of enemy attacks onto nearby Sprout trees at L30: over two
///   back-to-back Sprouts (`~17` attacks) at most `16` land (fails only with `<= 1` redirect,
///   `p < 0.2%`).
/// - Silver Edge Break (applied before Sprout) disables redirects.
/// - Acorn Shot trees also redirect on live Dota 7029:
///   `hoodwink_mistwoods_wayfarer_redirects_onto_acorn_trees`.
#[test]
fn hoodwink_mistwoods_wayfarer_redirects_and_break() {
    let (mut s, [hw, np, foe]) = TestServer::arena([
        me().level(30)
            .learn(Ab::HOODWINK_ACORN_SHOT, 1)
            .items([Item::HEART; 4])
            .passive(),
        Seat::rad(Hero::FURION)
            .east(-280)
            .level(7)
            .learn(Ab::SPROUT, 4)
            .passive(),
        lina_at(340)
            .level(18)
            .item(Item::RAPIER)
            .items(["item_hyperstone"; 3])
            .passive(),
    ])
    .build();

    // 1. Open ground (no trees): baseline ranged hits over 6s.
    let m0 = s.checkpoint();
    s.hero(foe).attack(hw);
    s.advance(6.0.s());
    s.hero(foe).stop().hold();
    s.observe_damage_since(m0, hw).assert_in(Interval::data(
        "Open ground, 6 s: 12..13 Rapier hits of (467..475) * 0.4417 armor = 206.3..209.8",
        2475..=2728,
    ));

    // 2. Two back-to-back 4 s Sprouts around Hoodwink (Lina outside at 340u): ~17 attacks while
    // trees stand, of which a random 40% are redirected.
    s.hero(hw).refresh_hero(true, true);
    s.hero(np).cast_on(Ab::SPROUT, ARENA_WEST).until_cast();
    s.advance(0.2.s());
    let m_sprout = s.checkpoint();
    s.hero(foe).attack(hw);
    s.advance(3.7.s());
    s.hero(np).refresh_hero(true, true);
    s.hero(np).cast_on(Ab::SPROUT, ARENA_WEST).until_cast();
    s.advance(4.1.s());
    s.hero(foe).stop().hold();
    s.observe_damage_since(m_sprout, hw)
        .assert_in(Interval::data(
            "Sprout trees redirect a random 40% of ~17 attacks: at most 16 hits of 206.3..209.8 land",
            0..=3357,
        ));

    // 3. Wait for Sprout to expire, apply Silver Edge Break FIRST, then re-Sprout -> full hits.
    s.advance(6.0.s());
    s.hero(hw).refresh_hero(true, true);
    s.hero(np).refresh_hero(true, true);
    s.hero(foe).item("item_silver_edge");
    s.hero(foe).use_item("item_silver_edge").until_cast();
    s.advance(0.4.s());
    s.hero(foe).attack(hw).until_damage_on(hw);
    s.hero(foe).stop().hold();
    s.observe(hw).broken.assert_true();
    s.hero(np).cast_on(Ab::SPROUT, ARENA_WEST).until_cast();
    s.advance(0.2.s());
    let m_broken = s.checkpoint();
    s.hero(foe).attack(hw);
    s.advance(4.0.s());
    s.hero(foe).stop().hold();
    s.observe_damage_since(m_broken, hw)
        .assert_in(Interval::data(
            "Broken, 4 s: 8..9 unredirected Rapier + Silver Edge hits of (537..545) * 0.4417 = 237.2..240.7",
            1897..=2167,
        ));
}

/// Live Dota 7029: Mistwoods Wayfarer also redirects attacks onto an Acorn Shot tree (`40%`
/// chance at L30, random): with an Acorn tree `140u` away, live Hoodwink took `24` of `~41` Lina
/// hits in `18s` (`1297`). At most `34` landing hits (`3.1` sigma above
/// the live mean) separates the two.
/// Control: on open ground `41..43` hits of `51.7..55.2` land in both engines.
#[test]
fn hoodwink_mistwoods_wayfarer_redirects_onto_acorn_trees() {
    let (mut s, [hw, foe]) = TestServer::arena([
        me().level(30)
            .learn(Ab::HOODWINK_ACORN_SHOT, 1)
            .items([Item::HEART; 4])
            .passive(),
        lina_at(340)
            .level(18)
            .items(["item_hyperstone"; 3])
            .passive(),
    ])
    .build();

    // Control: open ground, first hit plus 18 s of attacks all land.
    let m_open = s.checkpoint();
    s.hero(foe).attack(hw);
    s.wait_for_damage_on(foe, hw, 3.s());
    s.advance(18.0.s());
    s.hero(foe).stop().hold();
    s.observe_damage_since(m_open, hw).assert_in(Interval::data(
        "Open ground: 41..43 hits of (117..125) * 0.4417 armor = 51.7..55.2",
        2120..=2374,
    ));

    // An Acorn tree 140u away takes a random 40% of the hits on live.
    s.hero(hw).refresh_hero(true, true);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_east(-140))
        .until_cast();
    s.advance(0.4.s());
    let m_acorn = s.checkpoint();
    s.hero(foe).attack(hw);
    s.advance(18.0.s());
    s.hero(foe).stop().hold();
    s.observe_damage_since(m_acorn, hw)
        .assert_in(Interval::data(
            "Acorn tree redirects: at most 34 of ~41 hits land (live 24)",
            0..=1877,
        ));
}

// =============================================================================
// 3. Q — Acorn Shot
// =============================================================================

/// Acorn Shot rank sweep (`R1..R4`: mana `70/80/90/100`, CD `19/16/13/10s`,
/// `base_damage_pct = 80%`, `acorn_shot_damage = 45/90/135/180` added post-scale),
/// Desolator proc (`-6` armor), and silence/no-mana guards.
#[test]
fn hoodwink_acorn_shot_rank_sweep_formula_procs_and_guards() {
    let (mut s, [hw, foe]) = duel(
        me().level(15).item(Item::RAPIER),
        lina_at(320).item("item_orchid").items([Item::HEART; 2]),
    );

    let full_mp = 807;
    s.observe(hw).max_mana.assert_eq(full_mp);
    // L1 Lina armor = 3.5 -> phys mult = 1 - 0.21/1.21 = 0.8264.
    // L15 Hoodwink avg atk = 100 + 350 Rapier = 450 (446..453).
    // 0.8 * 450 + unscaled bonus (45/90/135/180) = 405/450/495/540 * 0.8264 = 335/372/409/446.
    let ranks: &[(i32, i32, i32, i32)] = &[
        (70, 19, 322, 345),
        (80, 16, 358, 382),
        (90, 13, 394, 420),
        (100, 10, 430, 456),
    ];
    for &(mana, cd, dmg_lo, dmg_hi) in ranks {
        s.hero(hw).learn(Ab::HOODWINK_ACORN_SHOT, 1);
        s.hero(hw).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(hw)
            .cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
            .until_cast();
        s.observe(hw).mana.assert_in(Interval::data(
            "Acorn Shot rank mana cost",
            (full_mp - mana - 2)..=(full_mp - mana + 4),
        ));
        s.observe(hw)
            .ability(Ab::HOODWINK_ACORN_SHOT)
            .cooldown
            .assert_in(Interval::data(
                "Acorn Shot rank CD",
                ((cd * 1000 - 400) as u64).ms()..=((cd * 1000 + 100) as u64).ms(),
            ));
        s.wait_for_damage_on(hw, foe, 2.s());
        s.advance(0.1.s());
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Acorn Shot 0.8*atk + unscaled bonus Physical dmg on Lina",
            dmg_lo..=dmg_hi,
        ));
    }

    // Desolator armor corruption procs on Acorn Shot hit (-6 armor on Lina: 3.5 -> -2.5).
    s.hero(hw).item(Item::DESOLATOR).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .until_damage_on(foe);
    s.observe(foe).armor.assert_ratio(
        -5,
        2,
        "Desolator -6 armor applied by Acorn Shot (3.5 -> -2.5)",
    );

    // Silence (Orchid) blocks Acorn Shot; 0 mana blocks Acorn Shot.
    s.hero(hw).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_orchid", hw).until_cast();
    s.observe(hw).silenced.assert_true();
    s.hero(hw)
        .try_cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .allow_rejected();
    s.advance(0.25.s());
    s.observe(hw)
        .ability(Ab::HOODWINK_ACORN_SHOT)
        .cooldown
        .assert_eq(0.s());
    s.dispel(hw, false, false);
    s.hero(hw).set_pools(100, 0);
    s.hero(hw)
        .try_cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .allow_rejected();
    s.advance(0.25.s());
    s.observe(hw)
        .ability(Ab::HOODWINK_ACORN_SHOT)
        .cooldown
        .assert_eq(0.s());
}

/// Live Dota 7029: Acorn Shot does NOT have True Strike and misses against 100% evasion
/// (Windrun -> 0 dmg on live Dota 7029).
/// Control: without Windrun, Acorn Shot hits Windrunner for ~440 in both engines.
#[test]
fn hoodwink_acorn_shot_misses_windrun_evasion() {
    let (mut s, [hw, wr]) = duel(
        me().level(15)
            .learn(Ab::HOODWINK_ACORN_SHOT, 4)
            .item(Item::RAPIER),
        Seat::dire(Hero::WINDRUNNER)
            .east(350)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .items([Item::HEART; 2]),
    );

    // Control: without Windrun, Acorn Shot hits Windrunner cleanly in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, wr)
        .until_damage_on(wr);
    s.observe_damage_since(m_ctrl, wr).assert_in(Interval::data(
        "Control: R4 Acorn 180 + 80% * (447..453) through 5.43 armor (0.754x) = 405.4..409.0",
        405..=410,
    ));

    // With Windrun (100% evasion): Acorn Shot misses (0 dmg) on live Dota 7029!
    s.hero(hw).refresh_hero(true, true);
    s.hero(wr).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_evade = s.checkpoint();
    s.hero(hw).cast_on(Ab::HOODWINK_ACORN_SHOT, wr).until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_evade, wr).assert_eq(0);
}

/// Acorn Shot point-target tree planting, alt-cast unit-target tree planting, `-100%` slow (`0.3s`),
/// `bounce_range = 525` boundary, L20L (`+2` bounces), and L25L (`+2` charges).
#[test]
fn hoodwink_acorn_shot_point_alt_cast_bounces_slow_boundary_and_talents() {
    let (mut s, [hw, near_foe, far_foe]) = TestServer::arena([
        me().level(25)
            .skills(&[(Ab::HOODWINK_ACORN_SHOT, 4), (Ab::HOODWINK_BUSHWHACK, 1)])
            .item("item_mystic_staff")
            .passive(),
        pudge_at(450).items([Item::HEART; 2]).passive(),
        lina_at(1050).items([Item::HEART; 2]).passive(),
    ])
    .build();

    // 1. Point cast at east(250): plants tree, bounces to near_foe (200u <= 525), misses far_foe
    //    (600u > 525 from near_foe), and slows near_foe by -100% (min MS 100) for 0.3s.
    let m1 = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_east(250))
        .until_cast();
    s.wait_for_effect(near_foe, Ef::HOODWINK_ACORN_SHOT_SLOW, 2.s());
    s.observe(near_foe).move_speed.assert_eq(fx(100));
    s.advance(0.6.s());
    s.observe(near_foe)
        .has_effect(Ef::HOODWINK_ACORN_SHOT_SLOW)
        .assert_false();
    s.observe_damage_since(m1, near_foe)
        .assert_in(Interval::data(
            "Acorn Shot bounce hits Pudge inside 525u",
            200..=360,
        ));
    s.observe_damage_since(m1, far_foe).assert_eq(0);

    // Bushwhack at east(350) traps Pudge using the planted Acorn tree.
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(350))
        .until_effect(near_foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.observe(near_foe).stunned.assert_true();
    s.wait_for_effect_end(near_foe, Ef::HOODWINK_BUSHWHACK_TRAP, 3.s());

    // 2. Alt-cast (`toggle_auto`) unit-target on far_foe at east(650): plants a tree at east(650).
    s.hero(far_foe).at(arena_east(650)).hold();
    s.hero(hw).refresh_hero(true, true);
    s.hero(hw).toggle_auto(Ab::HOODWINK_ACORN_SHOT);
    s.advance(0.1.s());
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, far_foe)
        .until_cast();
    s.advance(0.6.s());
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(650))
        .until_effect(far_foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.observe(far_foe).stunned.assert_true();
    s.wait_for_effect_end(far_foe, Ef::HOODWINK_BUSHWHACK_TRAP, 3.s());
    s.hero(hw).toggle_auto(Ab::HOODWINK_ACORN_SHOT);
    s.advance(0.1.s());

    // 3. Bounce count scaling: base 5 bounces (3 hits on primary) vs L20L +2 bounces (4 hits).
    s.hero(near_foe)
        .at(arena_east(350))
        .hold()
        .refresh_hero(true, true);
    s.hero(far_foe)
        .at(arena_east(500))
        .hold()
        .refresh_hero(true, true);
    s.hero(hw).refresh_hero(true, true);
    let m_base = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, near_foe)
        .until_cast();
    s.advance(2.0.s());
    s.observe_damage_since(m_base, near_foe)
        .assert_in(Interval::data(
            "R4 Acorn Shot base 5 bounces -> 3 hits on primary target",
            680..=860,
        ));

    s.hero(hw)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>());
    s.hero(near_foe).refresh_hero(true, true);
    s.hero(far_foe).refresh_hero(true, true);
    s.hero(hw).refresh_hero(true, true);
    let m_l20 = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, near_foe)
        .until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_l20, near_foe)
        .assert_in(Interval::data(
            "L20L +2 bounces -> 4 hits on primary target",
            960..=1180,
        ));

    // 4. L25L (+2 Acorn Shot charges): wait 10.5s for natural full 2-charge recharge, cast twice!
    s.hero(hw).talent(TalentSlot::of::<6>());
    s.advance(10.5.s());
    s.observe(hw)
        .ability(Ab::HOODWINK_ACORN_SHOT)
        .charges
        .assert_eq(2);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, near_foe)
        .until_cast();
    s.observe(hw)
        .ability(Ab::HOODWINK_ACORN_SHOT)
        .charges
        .assert_eq(1);
    s.advance(0.25.s());
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, near_foe)
        .until_cast();
    s.observe(hw)
        .ability(Ab::HOODWINK_ACORN_SHOT)
        .charges
        .assert_eq(0);
}

/// Acorn Shot bounces and Bushwhack must not take a Shadow Blade invisible enemy, with `all_vision`
/// on either: it lifts the fog and reveals nothing invisible. Live Dota 7029 (`dota_all_vision 1`)
/// hits Pudge once (`238..241`) and never Lina (`0`, not stunned).
/// Controls: the first Acorn impact on Pudge and Bushwhack's stun on Pudge.
#[test]
fn hoodwink_invisibility_skips_acorn_and_bushwhack() {
    let (mut s, [hw, vis, inv]) = TestServer::arena([
        me().level(18)
            .skills(&[(Ab::HOODWINK_ACORN_SHOT, 4), (Ab::HOODWINK_BUSHWHACK, 4)])
            .passive(),
        pudge_at(350).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::LINA)
            .offset(350, -240)
            .item(Item::SHADOW_BLADE)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();
    s.hero(inv).use_item(Item::SHADOW_BLADE).until_cast();
    s.advance(0.5.s());
    s.observe(inv).invisible.assert_true();

    // 1. Acorn Shot bounce hits visible Pudge control, skips invisible Lina.
    let m1 = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_east(250))
        .until_cast();
    s.wait_for_damage_on(hw, vis, 2.s());
    s.observe_damage_since(m1, vis).assert_in(Interval::data(
        "Control: first R4 Acorn hit on Pudge, 180 + 80% * (108..114) through 2.17 armor = 235.8..240.0, with or without his block of 16",
        221..=241,
    ));
    s.advance(1.2.s());
    s.observe_damage_since(m1, vis).assert_in(Interval::data(
        "No visible bounce partner: Pudge keeps the single Acorn hit",
        221..=241,
    ));
    s.observe_damage_since(m1, inv).assert_eq(0);

    // 2. Bushwhack traps visible Pudge control, ignores invisible Lina.
    s.hero(hw).refresh_hero(true, true);
    s.plant_tree(hw, arena_east(480));
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(350))
        .until_effect(vis, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(0.4.s());
    s.observe(vis).stunned.assert_true();
    s.observe(inv).stunned.assert_false();
    s.observe(inv).invisible.assert_true();
}

/// Acorn Shot vs Linken's Sphere, Lotus Orb, and BKB (point-cast bounce deals Physical damage
/// without slow; unit-target pops Linken's and reflects via Lotus).
#[test]
fn hoodwink_acorn_shot_linkens_lotus_and_bkb() {
    let (mut s, [hw, foe]) = duel(
        me().level(12)
            .learn(Ab::HOODWINK_ACORN_SHOT, 4)
            .items([Item::HEART; 2]),
        pudge_at(350)
            .item("item_sphere")
            .item(Item::LOTUS_ORB)
            .item("item_black_king_bar")
            .items([Item::HEART; 2]),
    );

    // 1. Linken's Sphere blocks unit-target Acorn Shot.
    let m_linken = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_linken, foe).assert_eq(0);
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered by Acorn Shot",
            10.s()..=15.s(),
        ));

    // 2. Lotus Orb reflects unit-target Acorn Shot back onto Hoodwink.
    s.hero(hw).refresh_hero(true, true);
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    let m_lotus = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .until_cast();
    s.wait_for_damage_on(hw, hw, 2.s());
    s.observe_damage_since(m_lotus, hw)
        .assert_in(Interval::data(
            "Lotus Orb reflects Acorn Shot back onto Hoodwink",
            100..=300,
        ));

    // 3. Point-cast bounce onto BKB enemy: deals Physical damage (~125..126), no slow debuff.
    s.advance(6.5.s());
    s.hero(hw).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_east(250))
        .until_cast();
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::HOODWINK_ACORN_SHOT_SLOW)
        .assert_false();
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Acorn Shot point-bounce Physical dmg vs BKB (~125..126)",
        112..=145,
    ));
}

/// Acorn Shot R4 cast range is fixed at `750` (does NOT scale with Dragon Lance `+130`, verified
/// on live Dota 7.42a build 7029: Hoodwink walks `73.5u` at `840u` both before and after Lance).
#[test]
fn hoodwink_acorn_shot_cast_range_does_not_scale_with_dragon_lance() {
    let (mut s, [hw, foe]) = duel(
        me().level(7).learn(Ab::HOODWINK_ACORN_SHOT, 4),
        pudge_at(840).items([Item::HEART; 2]),
    );

    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .until_cast();
    s.observe(hw).pos.assert_outside(ARENA_WEST, fx(50));

    s.hero(hw)
        .at(ARENA_WEST)
        .hold()
        .item(Item::DRAGON_LANCE)
        .refresh_hero(true, true);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .until_cast();
    s.observe(hw).pos.assert_outside(ARENA_WEST, fx(50));
}

// =============================================================================
// 4. W — Bushwhack
// =============================================================================

/// Bushwhack rank sweep (`R1..R4`: mana `90/100/110/120`, CD `15/14/13/12s`,
/// duration `1.4/1.6/1.8/2.0s`, total damage `90/180/270/360`), `phased` flag while trapped,
/// Basic vs Strong dispel, and immediate release on bound tree fell via Light Strike Array.
#[test]
fn hoodwink_bushwhack_rank_sweep_tree_fell_and_dispel() {
    let (mut s, [hw, lina, foe]) = TestServer::arena([
        me().level(12).item("item_mystic_staff").passive(),
        Seat::rad(Hero::LINA)
            .offset(0, 180)
            .level(7)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .passive(),
        pudge_at(350).items([Item::HEART; 2]).passive(),
    ])
    .build();

    let tree_spot = arena_east(480);
    s.plant_tree(hw, tree_spot);
    let full_mp = 999;
    s.observe(hw).max_mana.assert_eq(full_mp);

    let ranks: &[(i32, i32, i32, i32)] = &[
        (90, 15, 62, 70),
        (100, 14, 128, 138),
        (110, 13, 193, 205),
        (120, 12, 259, 273),
    ];
    for &(mana, cd, dmg_lo, dmg_hi) in ranks {
        s.hero(hw).learn(Ab::HOODWINK_BUSHWHACK, 1);
        s.hero(hw).refresh_hero(true, true);
        s.hero(foe)
            .at(arena_east(350))
            .hold()
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(hw)
            .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(350))
            .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
        s.observe(hw).mana.assert_in(Interval::data(
            "Bushwhack rank mana cost",
            (full_mp - mana - 2)..=(full_mp - mana + 5),
        ));
        s.observe(hw)
            .ability(Ab::HOODWINK_BUSHWHACK)
            .cooldown
            .assert_in(Interval::data(
                "Bushwhack rank CD",
                ((cd * 1000 - 600) as u64).ms()..=((cd * 1000 + 100) as u64).ms(),
            ));
        s.observe(foe).stunned.assert_true();
        s.observe(foe).phased.assert_true();
        s.wait_for_effect_end(foe, Ef::HOODWINK_BUSHWHACK_TRAP, 3.s());
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Bushwhack rank total Magical damage on L1 Pudge",
            dmg_lo..=dmg_hi,
        ));
    }

    // Basic dispel does NOT remove Bushwhack; Strong dispel DOES remove it.
    s.hero(hw).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(350))
        .hold()
        .refresh_hero(true, true);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(350))
        .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(0.2.s());
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_true();
    s.dispel(foe, true, false);
    s.observe(foe)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_false();
    s.observe(foe).stunned.assert_false();

    // Felling the bound tree via Lina Light Strike Array releases Bushwhack immediately.
    s.hero(hw).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(350))
        .hold()
        .refresh_hero(true, true);
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(350))
        .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, tree_spot)
        .until_cast();
    s.advance(0.8.s());
    s.observe(foe)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_false();
}

/// Bushwhack tethers each enemy inside `trap_radius` to its own nearest tree. Axe and Sven start
/// `100u` from their trees, inside the `124u` they come to hang at (live Dota 7029 pushes them out
/// that far from the next tick on); the standoff itself is pinned by
/// `hoodwink_bushwhack_pull_stops_124u_short_of_the_tree`.
#[test]
fn hoodwink_bushwhack_pulls_each_enemy_to_nearest_tree() {
    let (mut s, [hw, axe, sven]) = TestServer::arena([
        me().level(7).learn(Ab::HOODWINK_BUSHWHACK, 4).passive(),
        Seat::dire(Hero::AXE).at(arena_offset(155, -220)).passive(),
        Seat::dire(Hero::SVEN).at(arena_offset(425, 180)).passive(),
    ])
    .build();
    s.plant_tree(hw, arena_offset(155, 0));
    s.plant_tree(hw, arena_offset(425, 0));
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_offset(250, 0))
        .until_effect(axe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.observe(sven)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_true();
    // Each to the tree beside them, 124 units short of it.
    s.advance(300.ms());
    s.observe(axe).pos.assert_within(
        arena_offset(155, -124),
        Interval::data("Axe pulled to west tree", fx(0)..=fx(1)),
    );
    s.observe(sven).pos.assert_within(
        arena_offset(425, 124),
        Interval::data("Sven pulled to east tree", fx(0)..=fx(1)),
    );
}

/// Live Dota 7029: Bushwhack drags a trapped enemy toward its tree at `800u/s` (`26.67u` per
/// tick) and stops `124u` short of the tree on the near side: Pudge from `east(300)` ends at
/// `east(426)` (tree at `east(550)`).
/// Control: Pudge is trapped in both engines.
#[test]
fn hoodwink_bushwhack_pull_stops_124u_short_of_the_tree() {
    let (mut s, [hw, foe]) = duel(
        me().level(10).learn(Ab::HOODWINK_BUSHWHACK, 4),
        pudge_at(300).items([Item::HEART; 2]),
    );
    s.plant_tree(hw, arena_east(550));
    s.advance(0.1.s());
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(420))
        .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.observe(foe)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_true();
    // On the trap tick Pudge is at most 1 tick into the drag.
    s.observe(foe).pos.assert_within(
        arena_east(300),
        Interval::data(
            "Pudge 0..1 tick (26.67u) into the drag on the trap tick",
            fx(0)..=fx(27),
        ),
    );
    // 3 ticks later it is mid-drag at east(380).
    s.advance(0.1.s());
    s.observe(foe).pos.assert_within(
        arena_east(380),
        Interval::data("3 ticks of 26.67u: east(380) (+-1 tick)", fx(0)..=fx(27)),
    );
    // The drag ends 124u short of the tree.
    s.advance(0.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(426),
        Interval::data(
            "Drag ends 124u short of the tree at east(550)",
            fx(0)..=fx(1),
        ),
    );
}

/// Bushwhack DoT timeline (>= 3 reads), L10R (`+50` total damage -> `410`), and Status Resistance
/// (Sange & Yasha `20%` SR shortens both duration `2.0s -> 1.6s` and total damage).
#[test]
fn hoodwink_bushwhack_timeline_l10r_and_status_resist() {
    let (mut s, [hw, foe]) = duel(
        me().level(10).learn(Ab::HOODWINK_BUSHWHACK, 4),
        pudge_at(1100).items([Item::HEART; 2]),
    );
    s.plant_tree(hw, arena_east(490));

    // Timeline on Dire melee creep (0% MR -> exact 360 raw over 2.0s; 410 with L10R).
    let creep = s.spawn_demo_melee_creep(hw, Team::Dire, arena_east(360));
    s.unit(creep).disarm_self(60.s()).root_self(60.s());

    let m = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(360))
        .until_effect(creep, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(0.45.s());
    s.observe_damage_since(m, creep)
        .assert_in(Interval::data("Bushwhack R4 early beat ~0.45s", 45..=125));
    s.advance(0.65.s());
    s.observe_damage_since(m, creep)
        .assert_in(Interval::data("Bushwhack R4 mid beats ~1.1s", 140..=240));
    s.wait_for_effect_end(creep, Ef::HOODWINK_BUSHWHACK_TRAP, 2.s());
    s.observe_damage_since(m, creep).assert_in(Interval::data(
        "Bushwhack R4 full 360 dmg on 0% MR creep",
        355..=365,
    ));

    // Destroy creep #1 cleanly before spawning creep #2 at a distinct spot so zero overlap!
    s.hero(hw).destroy(creep);
    let creep2 = s.spawn_demo_melee_creep(hw, Team::Dire, arena_offset(360, 80));
    s.unit(creep2).disarm_self(60.s()).root_self(60.s());
    s.hero(hw)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(360))
        .until_effect(creep2, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.wait_for_effect_end(creep2, Ef::HOODWINK_BUSHWHACK_TRAP, 3.s());
    s.observe_damage_since(m2, creep2).assert_in(Interval::data(
        "Bushwhack R4 + L10R 410 dmg on creep",
        405..=415,
    ));
    s.hero(hw).destroy(creep2);

    // Sange & Yasha (20% SR): R4 2.0s trap shortens to 1.6s and deals scaled damage (~242).
    s.hero(foe)
        .at(arena_east(360))
        .hold()
        .item(Item::SANGE_AND_YASHA)
        .refresh_hero(true, true);
    s.hero(hw).refresh_hero(true, true);
    let m_sr = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(360))
        .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(1.3.s());
    s.observe(foe)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_true();
    s.advance(0.45.s());
    s.observe(foe)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_false();
    s.observe_damage_since(m_sr, foe).assert_in(Interval::data(
        "Bushwhack with 20% SR scales damage proportionally (~242)",
        235..=255,
    ));
}

/// Live Dota 7029: Bushwhack deals `0` damage (and does not trap) against a BKB enemy
/// because Bushwhack's damage comes strictly from the trap debuff.
/// Control: without BKB, Bushwhack traps and deals ~263 dmg in both engines.
#[test]
fn hoodwink_bushwhack_deals_zero_damage_to_bkb_enemy() {
    let (mut s, [hw, foe]) = duel(
        me().level(10).learn(Ab::HOODWINK_BUSHWHACK, 4),
        pudge_at(360)
            .item("item_black_king_bar")
            .items([Item::HEART; 2]),
    );
    s.plant_tree(hw, arena_east(490));

    // Control without BKB: traps and deals ~263 dmg in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(360))
        .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.wait_for_effect_end(foe, Ef::HOODWINK_BUSHWHACK_TRAP, 3.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control Bushwhack R4 without BKB (~263)",
            255..=273,
        ));

    // With BKB active: live Dota 7029 deals 0 damage and no trap.
    s.hero(foe)
        .at(arena_east(360))
        .hold()
        .refresh_hero(true, true);
    s.hero(hw).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(360))
        .until_cast();
    s.advance(1.2.s());
    s.observe(foe)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_false();
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe).assert_eq(0);
}

/// Bushwhack negative controls & AoE boundary:
/// - No tree in `275u` radius (open arena at `east(-100)`) -> no trap, 0 damage.
/// - Plant tree at `east(20)` -> enemy at `east(-100)` trapped; enemy at `east(240)` (`340u > 275`) untouched.
#[test]
fn hoodwink_bushwhack_no_tree_and_aoe_boundary() {
    let (mut s, [hw, inside, outside]) = TestServer::arena([
        me().at(arena_east(-300))
            .level(7)
            .learn(Ab::HOODWINK_BUSHWHACK, 4)
            .passive(),
        pudge_at(-100).passive(),
        lina_at(240).passive(),
    ])
    .build();

    // 1. No natural tree within 275u of east(-100): 0 damage, no stun.
    let m_no_tree = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(-100))
        .until_cast();
    s.advance(0.8.s());
    s.observe(inside).stunned.assert_false();
    s.observe_damage_since(m_no_tree, inside).assert_eq(0);

    // 2. Plant tree at east(20), cast Bushwhack at east(-100):
    //    inside (0u <= 275) trapped; outside (340u > 275) untouched!
    s.plant_tree(hw, arena_east(20));
    s.hero(hw).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(-100))
        .until_effect(inside, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(0.5.s());
    s.observe(inside).stunned.assert_true();
    s.observe(outside).stunned.assert_false();
    s.observe_damage_since(m2, outside).assert_eq(0);
}

// =============================================================================
// 5. E — Scurry
// =============================================================================

/// Scurry rank sweep (`R1..R4`: mana `35`, MS `+20/24/28/32%`, dur `3.5/4.0/4.5/5.0s`, `phased`,
/// `2` charges, R4 restore `12s`), immediate recast preserves 2nd charge, Basic dispel,
/// and L15R (`+1` charge -> `3`).
#[test]
fn hoodwink_scurry_rank_sweep_charges_ms_phased_recast_dispel_and_l15r() {
    let (mut s, [hw, _foe]) = duel(me().level(15), pudge_at(1000));

    let ranks: &[(i32, u64, u64)] = &[
        (378, 3500, 0),     // R1: 315 * 1.20
        (391, 4000, 24500), // R2: 315 * 1.24
        (403, 4500, 18500), // R3: 315 * 1.28
        (416, 5000, 25000), // R4: 315 * 1.32
    ];
    for &(exp_ms, dur_ms, post_wait_ms) in ranks {
        s.hero(hw).learn(Ab::HOODWINK_SCURRY, 1);
        s.hero(hw).cast(Ab::HOODWINK_SCURRY).until_cast();
        s.observe(hw)
            .has_effect(Ef::HOODWINK_SCURRY_ACTIVE)
            .assert_true();
        s.observe(hw).phased.assert_true();
        s.observe(hw).move_speed.assert_in(Interval::data(
            "Scurry rank MS bonus",
            fx(exp_ms - 1)..=fx(exp_ms + 1),
        ));
        s.advance((dur_ms - 300).ms());
        s.observe(hw)
            .has_effect(Ef::HOODWINK_SCURRY_ACTIVE)
            .assert_true();
        s.advance(600.ms());
        s.observe(hw)
            .has_effect(Ef::HOODWINK_SCURRY_ACTIVE)
            .assert_false();
        s.observe(hw).phased.assert_false();
        if post_wait_ms > 0 {
            s.advance(post_wait_ms.ms());
        }
    }

    // Immediate repeat cast while Scurry is active preserves the 2nd charge.
    s.observe(hw)
        .ability(Ab::HOODWINK_SCURRY)
        .charges
        .assert_eq(2);
    s.hero(hw).cast(Ab::HOODWINK_SCURRY).until_cast();
    s.advance(0.1.s());
    s.hero(hw).try_cast(Ab::HOODWINK_SCURRY).allow_rejected();
    s.advance(0.1.s());
    s.observe(hw)
        .ability(Ab::HOODWINK_SCURRY)
        .charges
        .assert_eq(1);

    // Basic enemy dispel removes Scurry active buff.
    s.dispel(hw, false, true);
    s.observe(hw)
        .has_effect(Ef::HOODWINK_SCURRY_ACTIVE)
        .assert_false();

    // L15R (+1 Scurry charge -> 3 max charges after 25s restore).
    s.hero(hw)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>());
    s.advance(25.0.s());
    s.observe(hw)
        .ability(Ab::HOODWINK_SCURRY)
        .charges
        .assert_eq(3);
}

// =============================================================================
// 6. Scepter — Decoy
// =============================================================================

/// Decoy invisibility (`mana 60`, `CD 30s`, `duration 6s`, `+15%` MS) and break on attack.
#[test]
fn hoodwink_decoy_invis_ms_and_break_on_attack() {
    let (mut s, [hw, foe]) = duel(
        me().level(12).scepter(),
        pudge_at(380).items([Item::HEART; 2]),
    );

    s.observe(hw).ability(Ab::HOODWINK_DECOY).level.assert_eq(1);
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    s.observe(hw)
        .has_effect(Ef::HOODWINK_DECOY_INVIS)
        .assert_true();
    s.observe(hw).invisible.assert_true();
    s.observe(hw).move_speed.assert_in(Interval::data(
        "Decoy +15% MS (315 * 1.15 = 362.25)",
        fx(361)..=fx(364),
    ));
    s.observe(hw)
        .ability(Ab::HOODWINK_DECOY)
        .cooldown
        .assert_in(Interval::data("Decoy 30s CD", 29.4.s()..=30.1.s()));

    // Attacking breaks Decoy invisibility.
    land_one_attack(&mut s, hw, foe);
    s.observe(hw)
        .has_effect(Ef::HOODWINK_DECOY_INVIS)
        .assert_false();
    s.observe(hw).invisible.assert_false();
}

/// Live Dota 7029: Decoy invisibility survives enemy Basic dispel (Scurry active buff serves
/// as the positive control, dispelled in both engines).
#[test]
fn hoodwink_decoy_invisibility_survives_basic_dispel() {
    let (mut s, [hw, _foe]) = duel(
        me().level(12).learn(Ab::HOODWINK_SCURRY, 4).scepter(),
        pudge_at(800),
    );

    // Control: Scurry IS removed by enemy Basic dispel in both engines.
    s.hero(hw).cast(Ab::HOODWINK_SCURRY).until_cast();
    s.observe(hw)
        .has_effect(Ef::HOODWINK_SCURRY_ACTIVE)
        .assert_true();
    s.dispel(hw, false, true);
    s.observe(hw)
        .has_effect(Ef::HOODWINK_SCURRY_ACTIVE)
        .assert_false();

    // Decoy invisibility survives enemy Basic dispel on live Dota 7029!
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    s.observe(hw)
        .has_effect(Ef::HOODWINK_DECOY_INVIS)
        .assert_true();
    s.dispel(hw, false, true);
    s.observe(hw)
        .has_effect(Ef::HOODWINK_DECOY_INVIS)
        .assert_true();
    s.observe(hw).invisible.assert_true();
}

/// Decoy auto-aimed Sharpshooter bolt: `60%` damage, scales with Hoodwink's Kaya & Sange,
/// and survives Decoy destruction while in flight.
#[test]
fn hoodwink_decoy_bolt_60pct_spell_amp_and_despawn_persistence() {
    let (mut s, [hw, foe]) = duel(
        me().level(18).learn(Ab::HOODWINK_SHARPSHOOTER, 3).scepter(),
        pudge_at(950).items([Item::HEART; 2]),
    );
    let m1 = s.checkpoint();
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    s.wait_for_damage_on(hw, foe, 7.s());
    // 1200 * 0.6 * 0.73 = 526.
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Decoy R3 Sharpshooter 60% dmg on L1 Pudge (~526)",
        515..=545,
    ));

    // Wait 1.5s so 1st decoy expires (6s lifetime) before casting 2nd decoy!
    s.advance(1.5.s());
    s.hero(foe)
        .at(arena_east(1200))
        .hold()
        .refresh_hero(true, true);
    s.hero(hw)
        .item(Item::KAYA_AND_SANGE)
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    let decoy = s.illusion(hw, 0);
    s.wait_for_effect(decoy, Ef::HOODWINK_SHARPSHOOTER_WINDUP, 2.s());
    s.wait_for_effect_end(decoy, Ef::HOODWINK_SHARPSHOOTER_WINDUP, 6.s());
    s.hero(hw).destroy(decoy);
    s.advance(1.0.s());
    // Kaya & Sange (+10% spell amp): 720 * 1.10 * 0.73 = 578!
    s.observe_damage_since(m2, foe).assert_in(Interval::data(
        "Decoy bolt survives despawn and uses Kaya & Sange spell amp (~578)",
        565..=615,
    ));
}

/// Live Dota 7029: even when Hoodwink has NOT learned Sharpshooter (level 5, R=0),
/// Decoy still fires a Level-1 Sharpshooter bolt (60% of 550 = 330 raw -> ~241 on L1 Pudge).
/// Control: once R1 is learned at L6, Decoy deals ~241 in both.
#[test]
fn hoodwink_decoy_fires_level_1_bolt_when_sharpshooter_unlearned() {
    let (mut s, [hw, foe]) = duel(
        me().level(5).scepter(),
        pudge_at(450).items([Item::HEART; 2]),
    );
    s.observe(hw)
        .ability(Ab::HOODWINK_SHARPSHOOTER)
        .level
        .assert_eq(0);
    let m_unlearned = s.checkpoint();
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    s.advance(6.2.s());
    s.observe_damage_since(m_unlearned, foe)
        .assert_in(Interval::data(
            "Decoy fires L1 Sharpshooter (60% of 550 -> ~241) even with R=0",
            241..=241,
        ));

    // In-test control: at L6 with R1 Sharpshooter learned, Decoy deals ~241 in both engines.
    s.hero(hw)
        .level(6)
        .learn(Ab::HOODWINK_SHARPSHOOTER, 1)
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_ctrl = s.checkpoint();
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    s.advance(6.2.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control: L6 R1 Decoy Sharpshooter deals ~241 on L1 Pudge",
            241..=241,
        ));
}

/// Decoy counter-Bushwhack trigger:
/// - Shiva's Guard AoE damages Decoy WITHOUT triggering counter-Bushwhack.
/// - Direct melee attack on Decoy destroys Decoy and Bushwhacks attacker for `1.6s`.
#[test]
fn hoodwink_decoy_counter_trigger_melee_and_shivas_aoe_exclusion() {
    let (mut s, [hw, pudge, lina]) = TestServer::arena([
        me().level(18)
            .skills(&[(Ab::HOODWINK_BUSHWHACK, 4), (Ab::HOODWINK_SHARPSHOOTER, 3)])
            .scepter()
            .passive(),
        pudge_at(140).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::LINA)
            .offset(0, 260)
            .item("item_shivas_guard")
            .passive(),
    ])
    .build();

    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    let decoy = s.illusion(hw, 0);
    s.observe(decoy).alive.assert_true();

    // 1. Shiva's Guard AoE damages Decoy without detonating it.
    s.hero(lina).use_item("item_shivas_guard").until_cast();
    s.advance(0.8.s());
    s.observe(decoy).alive.assert_true();
    s.observe(lina)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_false();

    // 2. Direct melee attack on Decoy triggers Bushwhack trap and despawns Decoy.
    s.hero(pudge).attack(ARENA_WEST);
    s.wait_for_effect(pudge, Ef::HOODWINK_BUSHWHACK_TRAP, 3.s());
    s.observe(pudge).stunned.assert_true();
    s.observe(decoy).alive.assert_false();
}

/// Live Dota 7029:
/// - Control: melee attacker at `140u` (inside `250u`) triggers Decoy and gets trapped in both engines.
/// - Ranged attacker at `450u` (`> 250u`) attacking Decoy is trapped via the `1200`-speed
///   projectile in live Dota 7029.
#[test]
fn hoodwink_decoy_ranged_attacker_trapped_via_projectile() {
    let (mut s, [hw, melee, ranged]) = TestServer::arena([
        me().level(18)
            .skills(&[(Ab::HOODWINK_BUSHWHACK, 4), (Ab::HOODWINK_SHARPSHOOTER, 3)])
            .scepter()
            .passive(),
        pudge_at(140).items([Item::HEART; 2]).passive(),
        lina_at(450).items([Item::HEART; 2]).passive(),
    ])
    .build();

    // Control: close melee attacker at 140u gets trapped in both engines.
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    let decoy1 = s.illusion(hw, 0);
    s.hero(melee).attack(ARENA_WEST);
    s.wait_for_effect(melee, Ef::HOODWINK_BUSHWHACK_TRAP, 3.s());
    s.hero(melee).stop().hold();
    s.observe(melee).stunned.assert_true();
    s.observe(decoy1).alive.assert_false();

    // Move melee away, cast fresh Decoy, let ranged Lina at 450u (> 250u) attack Decoy!
    s.hero(melee).at(arena_east(1200)).hold();
    s.hero(hw).refresh_hero(true, true);
    s.hero(hw).cast(Ab::HOODWINK_DECOY).until_cast();
    let decoy2 = s.illusion(hw, 0);
    s.hero(ranged).attack(ARENA_WEST);
    s.wait_for_death(decoy2, 3.s());
    s.advance(0.8.s());
    s.observe(ranged)
        .has_effect(Ef::HOODWINK_BUSHWHACK_TRAP)
        .assert_true();
    s.observe(ranged).stunned.assert_true();
}

// =============================================================================
// 7. Shard — Hunter's Boomerang
// =============================================================================

/// Hunter's Boomerang (`mana 125`, `CD 20s`, `damage 200` Magical, `-25%` slow, `+15%` incoming
/// spell amp, `6s` mark, Basic dispellable):
/// - Rejects self as unit target (`cooldown == 0`).
/// - Slows `-25%` (`280 -> 210`), amplifies Dagon 1 by `+15%` (`292 -> 336`), Basic dispellable,
///   and deals mitigated Magical damage through BKB without slowing.
/// - Probes exact Boomerang hit damage (`146` pre-mark vs `168` self-amped in `dotaoss`!).
#[test]
fn hoodwink_hunters_boomerang_shard_damage_mark_dispel_bkb_and_self_reject() {
    let (mut s, [hw, foe]) = duel(
        me().level(15).shard().item(Item::DAGON),
        pudge_at(380)
            .item("item_black_king_bar")
            .items([Item::HEART; 2]),
    );

    // 1. Self-cast unit target is rejected (CD stays 0).
    s.hero(hw)
        .try_cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, hw)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(hw)
        .ability(Ab::HOODWINK_HUNTERS_BOOMERANG)
        .cooldown
        .assert_eq(0.s());

    // 2. Baseline Dagon 1 (400 Magical) on L1 Pudge (27% MR) -> 292.
    let m_d0 = s.checkpoint();
    s.hero(hw).use_item_on(Item::DAGON, foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_d0, foe).assert_in(Interval::data(
        "Baseline Dagon 1 on L1 Pudge (~292)",
        286..=298,
    ));

    // 3. Hunter's Boomerang outbound + return flight: hits once, applies -25% slow (280 -> 210)
    //    and +15% incoming spell amp (Dagon 1 -> 292*1.15 = 336).
    s.hero(foe).refresh_hero(true, true);
    let m_b = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, arena_east(380))
        .until_cast();
    s.advance(0.8.s());
    s.observe(hw)
        .ability(Ab::HOODWINK_HUNTERS_BOOMERANG)
        .cooldown
        .assert_in(Interval::data("Boomerang 20s CD", 18.5.s()..=20.1.s()));
    s.observe(foe).move_speed.assert_eq(fx(210));
    s.advance(1.0.s());
    // Live Dota 7029 & dotaoss both apply the +15% amp mark to Boomerang's own 200 Magical hit
    // (200 * 1.15 * 0.73 = 168 on L1 Pudge).
    s.observe_damage_since(m_b, foe).assert_in(Interval::data(
        "Boomerang hits once for 200*1.15 Magical (~168 on L1 Pudge)",
        162..=174,
    ));

    s.hero(hw).refresh_hero(true, true);
    let m_d1 = s.checkpoint();
    s.hero(hw).use_item_on(Item::DAGON, foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_d1, foe).assert_in(Interval::data(
        "Dagon amplified +15% by Boomerang Mark (~336)",
        328..=345,
    ));

    // Basic dispel removes Boomerang mark (MS returns to 280).
    s.dispel(foe, false, false);
    s.observe(foe).move_speed.assert_eq(fx(280));

    // BKB: Boomerang deals mitigated Magical damage (~58) without slow.
    s.hero(hw).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, arena_east(380))
        .until_cast();
    s.advance(1.8.s());
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Boomerang mitigated Magical dmg through BKB (~58)",
        59..=59,
    ));
}

// =============================================================================
// 8. R — Sharpshooter & Sharpshooter Release
// =============================================================================

/// Sharpshooter rank sweep (`R1..R3`: mana `150/200/250`, CD `45s`, `max_damage = 550/875/1200`,
/// slow `-30/-40/-50%`, `5.0s` debuff + Break), L25R (`+350` -> `1550`), early release vs
/// 5.0s auto-misfire, creep pierce for half damage, and `350u` recoil.
#[test]
fn hoodwink_sharpshooter_rank_sweep_misfire_creep_pierce_l25r_and_recoil() {
    let (mut s, [hw, foe]) = duel(
        me().level(25).item("item_mystic_staff"),
        pudge_at(550).items([Item::HEART; 3]),
    );

    // 1. Rank sweep R1..R3 full charge (3.1s -> release); dispel between ranks so slow applies fresh!
    //    550*0.73 = 402 (-30% -> 196), 875*0.73 = 639 (-40% -> 168), 1200*0.73 = 876 (-50% -> 140).
    let ranks: &[(i32, i32)] = &[(402, 196), (639, 168), (876, 140)];
    for &(exp_dmg, exp_ms) in ranks {
        s.hero(hw).learn(Ab::HOODWINK_SHARPSHOOTER, 1);
        s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.dispel(foe, false, false);
        s.hero(foe).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(hw)
            .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
            .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
        s.advance(3.1.s());
        s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
        s.wait_for_damage_on(hw, foe, 2.s());
        s.observe(hw)
            .ability(Ab::HOODWINK_SHARPSHOOTER)
            .cooldown
            .assert_in(Interval::data("Sharpshooter 45s CD", 40.5.s()..=45.1.s()));
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Sharpshooter rank full-charge dmg on L1 Pudge",
            (exp_dmg - 10)..=(exp_dmg + 10),
        ));
        s.observe(foe)
            .has_effect(Ef::HOODWINK_SHARPSHOOTER_DEBUFF)
            .assert_true();
        s.observe(foe).broken.assert_true();
        s.observe(foe).move_speed.assert_eq(fx(exp_ms));
    }

    // 2. Early release (~0.3s) vs 5.0s auto-misfire (full 100% power = 876).
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.dispel(foe, false, false);
    s.hero(foe).refresh_hero(true, true);
    let m_early = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(300.ms());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe_damage_since(m_early, foe)
        .assert_in(Interval::data(
            "Sharpshooter early ~0.3s release",
            200..=300,
        ));

    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.dispel(foe, false, false);
    s.hero(foe).refresh_hero(true, true);
    let m_mis = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(5.6.s());
    s.observe_damage_since(m_mis, foe).assert_in(Interval::data(
        "Sharpshooter 5.0s misfire full damage",
        866..=890,
    ));

    // 3. L25R (+350 -> 1550 raw -> ~1132 on Pudge) + pierces creep for half (775 -> lethal) + recoil.
    s.hero(hw)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>());
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(hw, Team::Dire, arena_east(260));
    s.unit(creep).disarm_self(20.s()).root_self(20.s());
    let m_l25 = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.advance(0.5.s());
    s.observe(creep).alive.assert_false();
    s.observe_damage_since(m_l25, foe).assert_in(Interval::data(
        "L25R R3 Sharpshooter 1550 raw -> ~1132 on L1 Pudge after piercing creep",
        1120..=1150,
    ));
    s.observe(hw).pos.assert_within(
        arena_east(-350),
        Interval::data("Sharpshooter 350u recoil", fx(0)..=fx(35)),
    );
}

/// Live Dota 7029: Sharpshooter charge power ramps as `min(1.0, 0.2 + elapsed / 3.0)` and is
/// full from `2.4s`: `0.70 * 1200 * 0.73 = 614` on L1 Pudge at `1.5s`, `876` at `2.7s`.
/// Control: full charge (`3.1s`) deals `876` in both engines.
#[test]
fn hoodwink_sharpshooter_partial_charge_linear_ramp_rate() {
    let (mut s, [hw, foe]) = duel(
        me().level(18).learn(Ab::HOODWINK_SHARPSHOOTER, 3),
        pudge_at(550).items([Item::HEART; 3]),
    );

    // Control: full 3.1s charge deals 876 in both engines.
    let m_full = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe_damage_since(m_full, foe)
        .assert_in(Interval::data(
            "Control: full-charge R3 Sharpshooter, 1200 * 0.73 = 876",
            875..=877,
        ));

    // Mid-charge 1.5s: live Dota 7029 = 0.70 * 876 = 614.
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_mid = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(1.5.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe_damage_since(m_mid, foe).assert_in(Interval::data(
        "1.5 s (+-1 frame) charge = 0.689..0.711 power * 1200 * 0.73 = 603.5..623.0",
        603..=624,
    ));

    // 2.7 s: past the 2.4 s full-power point.
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_late = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(2.7.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe_damage_since(m_late, foe)
        .assert_in(Interval::data(
            "2.7 s charge is already full power: 876",
            875..=877,
        ));
}

/// Sharpshooter windup/recoil status flags, rooted recoil suppression, and L20R talent wiring:
/// - Windup: `disarmed = true`, `phased = true`, `rooted = false`.
/// - Recoil: `disarmed = false`, `phased = true` during `0.4s` recoil, then `phased = false`.
/// - Rooted Hoodwink does NOT recoil (`pos == ARENA_WEST`).
#[test]
fn hoodwink_sharpshooter_flags_recoil_and_rooted_no_recoil() {
    let (mut s, [hw, _foe]) = duel(
        me().level(20).learn(Ab::HOODWINK_SHARPSHOOTER, 3),
        pudge_at(600),
    );
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(600))
        .until_cast();
    s.observe(hw).disarmed.assert_true();
    s.observe(hw).phased.assert_true();
    s.observe(hw).rooted.assert_false();

    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.advance(166.ms());
    s.observe(hw).disarmed.assert_false();
    s.observe(hw).phased.assert_true();
    s.advance(450.ms());
    s.observe(hw).phased.assert_false();
    s.observe(hw).pos.assert_within(
        arena_east(-350),
        Interval::data("Sharpshooter 350u recoil", fx(0)..=fx(35)),
    );

    // Rooted Hoodwink with L20R learned does NOT recoil.
    s.hero(hw)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(hw).root_self(5.s());
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(600))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(0.3.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.advance(0.6.s());
    s.observe(hw).pos.assert_eq(ARENA_WEST);
}

/// Sharpshooter stops on Lone Druid's Spirit Bear (creep-hero) for full damage, sparing Lone Druid.
#[test]
fn hoodwink_sharpshooter_stops_on_spirit_bear_for_full_damage() {
    let (mut s, [hw, ld]) = duel(
        me().level(6).learn(Ab::HOODWINK_SHARPSHOOTER, 1),
        Seat::dire(Hero::LONE_DRUID).east(640).level(6),
    );
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(280)).hold();
    s.advance(0.15.s());

    let m = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(640))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.advance(0.8.s());
    s.observe_damage_since(m, bear).assert_in(Interval::data(
        "Sharpshooter R1 deals full hero damage to Spirit Bear",
        411..=412,
    ));
    s.observe_damage_since(m, ld).assert_eq(0);
}

/// Sharpshooter Scepter (`+20%` slow -> `-70%`), Basic dispel, and BKB (mitigated Magical damage,
/// slow/Break suppressed while BKB active).
#[test]
fn hoodwink_sharpshooter_scepter_bkb_and_dispel() {
    let (mut s, [hw, foe]) = duel(
        me().level(18).learn(Ab::HOODWINK_SHARPSHOOTER, 3).scepter(),
        pudge_at(550)
            .item("item_black_king_bar")
            .items([Item::HEART; 3]),
    );
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_effect(foe, Ef::HOODWINK_SHARPSHOOTER_DEBUFF, 2.s());
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.observe(foe).broken.assert_true();

    // Basic dispel removes Sharpshooter debuff + Break.
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::HOODWINK_SHARPSHOOTER_DEBUFF)
        .assert_false();
    s.observe(foe).broken.assert_false();

    // BKB: takes mitigated Magical damage (~350), Break & slow suppressed while BKB active.
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe(foe).broken.assert_false();
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Sharpshooter R3 mitigated Magical damage through BKB (~350)",
        340..=368,
    ));
}

/// Live Dota 7029: Stun during Sharpshooter windup does NOT interrupt or early-fire the bolt —
/// Sharpshooter keeps charging through the stun (`0` dmg during stun) and fires at full power on
/// misfire/release!
/// Control: manual Release at 3.1s fires and deals ~876 in both engines.
#[test]
fn hoodwink_sharpshooter_continues_charging_through_stun() {
    let (mut s, [hw, foe]) = duel(
        me().level(18).learn(Ab::HOODWINK_SHARPSHOOTER, 3),
        pudge_at(550).items([Item::HEART; 3]),
    );

    // Control: normal full charge + manual release hits for ~876 in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control Sharpshooter R3 full charge (~876)",
            866..=890,
        ));

    // Stun for 1.0s at t=1.5s of charge: in live Dota 7029 bolt does NOT fire during stun!
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_stun = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(1.5.s());
    s.hero(hw).stun_self(1.s());
    s.advance(1.2.s());
    s.observe_damage_since(m_stun, foe).assert_eq(0);
    s.observe(hw)
        .has_effect(Ef::HOODWINK_SHARPSHOOTER_WINDUP)
        .assert_true();

    // After misfire (total ~5.6s), the full-charge bolt lands for ~876!
    s.advance(3.0.s());
    s.observe_damage_since(m_stun, foe)
        .assert_in(Interval::data(
            "Sharpshooter finishes charging after stun (~876)",
            866..=890,
        ));
}

/// Live Dota 7029:
/// - Control: aiming straight East without turning hits East target (~876).
/// - Aiming East then issuing MoveTo South rotates Hoodwink at 60 deg/s and hits South
///   target (`1200 * 0.715 = 858` on Lina) while missing East target.
///   The rotated shot charges `3.1s` so it is full power in both engines' ramps.
#[test]
fn hoodwink_sharpshooter_turn_rate_rotates_aim_while_charging() {
    let (mut s, [hw, east_foe, south_foe]) = TestServer::arena([
        me().level(18).learn(Ab::HOODWINK_SHARPSHOOTER, 3).passive(),
        pudge_at(550).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::LINA)
            .offset(0, -260)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // Control: aiming straight East without turning hits east_foe (~876) and misses south_foe.
    let m_ctrl = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, east_foe, 2.s());
    s.observe_damage_since(m_ctrl, east_foe)
        .assert_in(Interval::data(
            "Control: unrotated full-charge Sharpshooter hits East Pudge, 1200 * 0.73 = 876",
            875..=877,
        ));
    s.observe_damage_since(m_ctrl, south_foe).assert_eq(0);

    // Rotate 90 deg South while charging (60 deg/s -> 1.5s; 2.5s completes turn).
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(east_foe).refresh_hero(true, true);
    s.hero(south_foe).refresh_hero(true, true);
    let m_rot = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(550))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(0.1.s());
    s.hero(hw).move_to(arena_offset(0, -260));
    s.advance(3.0.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.advance(1.0.s());
    s.observe_damage_since(m_rot, south_foe)
        .assert_in(Interval::data(
            "Rotated full-charge Sharpshooter hits South Lina, 1200 * 0.715 = 858",
            857..=859,
        ));
    s.observe_damage_since(m_rot, east_foe).assert_eq(0);
}

// =============================================================================
// 9. Cross-Mechanics: Kaya Backpack Swap, Refresher Orb, TP Scroll, Aegis
// =============================================================================

/// Cross-mechanics in one scenario:
/// - Kaya & Sange backpack swap mid-flight of Sharpshooter (impact-time spell amp).
/// - Refresher Orb resets Sharpshooter cooldown.
/// - Aegis death while Sharpshooter bolt is in flight: bolt still hits and Hoodwink reincarnates.
/// - Bushwhack cancels enemy TP Scroll channel.
#[test]
fn hoodwink_cross_mechanics_kaya_backpack_refresher_tp_and_aegis() {
    let (mut s, [hw, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::HOODWINK_BUSHWHACK, 4), (Ab::HOODWINK_SHARPSHOOTER, 3)])
            .item(Item::KAYA_AND_SANGE)
            .item("item_refresher")
            .item(Item::AEGIS),
        pudge_at(1250).item("item_tpscroll").items([Item::HEART; 3]),
    );

    // 1. Control with Kaya & Sange equipped (+10% spell amp -> ~964).
    let m_kaya = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(1250))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe_damage_since(m_kaya, foe)
        .assert_in(Interval::data(
            "Control Sharpshooter R3 with Kaya & Sange (~964)",
            955..=980,
        ));

    // 2. Refresher resets Sharpshooter CD.
    s.hero(hw)
        .at(ARENA_WEST)
        .hold()
        .use_item("item_refresher")
        .until_cast();
    s.observe(hw)
        .ability(Ab::HOODWINK_SHARPSHOOTER)
        .cooldown
        .assert_eq(0.s());

    // 3. Backpack-swap Kaya mid-flight -> impact-time spell amp (~876).
    s.hero(foe).refresh_hero(true, true);
    let m_bp = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(1250))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.hero(hw).backpack("item_kaya_and_sange", 0);
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Sharpshooter with Kaya backpacked mid-flight (~876 impact-time)",
        866..=890,
    ));

    // 4. Aegis death mid-flight: bolt still lands (~876) and Hoodwink reincarnates after 5s.
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_aegis = s.checkpoint();
    s.hero(hw)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(1250))
        .until_effect(hw, Ef::HOODWINK_SHARPSHOOTER_WINDUP);
    s.advance(3.1.s());
    s.hero(hw).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.hero(hw).suicide();
    s.wait_for_damage_on(hw, foe, 2.s());
    s.observe_damage_since(m_aegis, foe)
        .assert_in(Interval::data(
            "Sharpshooter bolt still lands after caster dies with Aegis",
            866..=890,
        ));
    s.advance(5.5.s());
    s.observe(hw).alive.assert_true();

    // 5. Bushwhack cancels enemy TP Scroll channel (Pudge stays near east(420), NOT east(1300)).
    s.hero(hw).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(350))
        .hold()
        .refresh_hero(true, true);
    s.plant_tree(hw, arena_east(480));
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1300));
    s.advance(0.4.s());
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(350))
        .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(3.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(420),
        Interval::data("TP cancelled by Bushwhack", fx(0)..=fx(180)),
    );
}

/// TP Scroll destination far from `arena_east(1500)`, so its landing never counts toward the
/// multi-TP channel penalty (`1600u`) of a teleport aimed east.
const FAR_TP: Vec2 = arena_offset(-6000, -4000);

/// Live Dota 7029: casting the `IMMEDIATE` (no `IGNORE_CHANNEL`) Scurry while channeling a TP
/// Scroll is dropped on live (no Scurry buff) and the teleport completes (`1741u`).
/// Control: a bare TP Scroll to another destination completes in both engines.
#[test]
fn hoodwink_scurry_mid_tp_scroll_is_dropped_and_tp_completes() {
    let (mut s, [hw, _foe]) = duel(
        me().level(10)
            .learn(Ab::HOODWINK_SCURRY, 4)
            .item("item_tpscroll"),
        lina_at(1600),
    );
    s.hero(hw).refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(hw).use_item_on("item_tpscroll", FAR_TP);
    s.advance(3.8.s());
    s.observe(hw).pos.assert_outside(ARENA_WEST, fx(500));

    // The first TP Scroll is consumed on live Dota 7029; grant a fresh one.
    s.hero(hw)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(hw).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.5.s());
    s.hero(hw).try_cast(Ab::HOODWINK_SCURRY).allow_rejected();
    s.advance(0.3.s());
    s.observe(hw)
        .has_effect(Ef::HOODWINK_SCURRY_ACTIVE)
        .assert_false();
    s.advance(3.0.s());
    s.observe(hw).pos.assert_outside(ARENA_WEST, fx(500));
}

mod dotaoss_only;
mod legacy_non_vscript;

#[test]
fn hoodwink_acorn_shot_deals_its_damage_as_its_own() {
    // 180 + 80% of an attack of 86..=93 at L12, past the 3.5 armor of L1 Lina (0.8264). She is
    // ranged, so that no chance of a melee hero's damage block is in it.
    let one_acorn = || Interval::data("(180 + 0.8 * (86..=93)) * 0.8264", 205..=211);
    let (mut s, [hood, lina]) = duel(
        me().level(12).learn(Ab::HOODWINK_ACORN_SHOT, 4),
        lina_at(400).item(Item::HEART),
    );
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, lina)
        .until_cast();
    s.advance(1.5.s());
    // Control: the acorn itself.
    s.observe_damage_since(mark, lina).assert_in(one_acorn());
    s.observe_damage_since(mark, lina)
        .by_ability(Ab::HOODWINK_ACORN_SHOT)
        .assert_in(one_acorn());
}

#[test]
fn hoodwink_bushwhack_deals_its_damage_in_equal_beats() {
    // R4: 360 Magical over 2 s, a beat every 0.3 s: 6 of 60, 43.8 on L1 Pudge (27% MR), 44 whole HP.
    let (mut s, [hood, pudge]) = duel(
        me().level(12).learn(Ab::HOODWINK_BUSHWHACK, 4),
        pudge_at(400).item(Item::HEART),
    );
    s.plant_tree(hood, arena_east(480));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(hood)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(400))
        .until_cast();
    s.wait_for_status(pudge, dotaoss_proto::StatusFlags::STUNNED, 1.s());
    s.advance(0.75.s());
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::HOODWINK_BUSHWHACK)
        .assert_in(Interval::data("two beats of 60 * 0.73", 88..=88));
    s.advance(1.5.s());
    // Control: all of it.
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::HOODWINK_BUSHWHACK)
        .assert_in(Interval::data(
            "360 * 0.73, each beat in whole HP",
            263..=267,
        ));
}

#[test]
fn hoodwink_hunters_boomerang_unit_target_triggers_linkens_and_lotus() {
    let (mut s, [hood, lina]) = duel(
        me().level(12).shard(),
        lina_at(500).items(["item_sphere", "item_lotus_orb", "item_heart"]),
    );
    s.advance(100.ms());

    // 1. Unit-targeted Hunter's Boomerang on enemy with Linken's Sphere triggers Linken's!
    let m_lk = s.checkpoint();
    s.hero(hood)
        .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, lina)
        .until_cast();
    s.advance(1.5.s());
    s.observe(lina)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere triggered by Boomerang",
            8.s()..=14.s(),
        ));
    s.observe_damage_since(m_lk, lina)
        .by_ability(Ab::HOODWINK_HUNTERS_BOOMERANG)
        .assert_eq(0);

    // 2. Unit-targeted Hunter's Boomerang on enemy with Lotus Orb reflects back onto Hoodwink!
    s.hero(hood).refresh_hero(true, true);
    s.hero(lina)
        .use_item_on("item_lotus_orb", lina)
        .until_cast();
    let m_lot = s.checkpoint();
    s.hero(hood)
        .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, lina)
        .until_cast();
    s.advance(2.0.s());
    s.observe_damage_since(m_lot, hood)
        .by_ability(Ab::HOODWINK_HUNTERS_BOOMERANG)
        .assert_in(Interval::data(
            "Lotus-reflected Boomerang hits Hoodwink (~145)",
            135..=170,
        ));
}

/// Live Dota 7029 (1x): under Windrun (100% evasion), Acorn Shot's attack misses (0 damage)
/// while its slow debuff (`modifier_hoodwink_acorn_shot_slow`) still applies.
#[test]
fn hoodwink_acorn_shot_evaded_by_windrun_still_applies_slow() {
    let (mut s, [hood, wr]) = duel(
        me().level(12).learn(Ab::HOODWINK_ACORN_SHOT, 4),
        Seat::dire(Hero::WINDRUNNER)
            .east(400)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(Item::HEART),
    );
    s.advance(100.ms());

    // Positive control: un-evaded Acorn Shot slows Windranger.
    s.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, wr)
        .until_effect(wr, Ef::HOODWINK_ACORN_SHOT_SLOW);
    s.observe(wr)
        .has_effect(Ef::HOODWINK_ACORN_SHOT_SLOW)
        .assert_true();

    // Wait for slow to expire, pop Windrun (100% evasion), cast Acorn Shot again:
    // Windrun evades the attack damage (0) while Acorn Shot slow still lands (0.35s duration).
    s.advance(1.0.s());
    s.hero(hood).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m = s.checkpoint();
    s.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, wr)
        .until_cast();
    s.advance(250.ms());
    s.observe_damage_since(m, wr).assert_eq(0);
    s.observe(wr)
        .has_effect(Ef::HOODWINK_ACORN_SHOT_SLOW)
        .assert_true();
}

#[test]
fn hoodwink_mistwoods_wayfarer_vs_bloodthorn_true_strike() {
    // Control: Hoodwink next to an Acorn tree redirects ~40% of normal attacks from Lina.
    // Test: with Bloodthorn Soul Rend (100% True Strike) on Hoodwink, does Mistwoods Wayfarer
    // still redirect attacks or does True Strike bypass it?
    let (mut s, [hood, attacker]) = duel(
        me().level(30).learn(Ab::HOODWINK_ACORN_SHOT, 4).items([
            Item::HEART,
            Item::HEART,
            Item::HEART,
            Item::HEART,
        ]),
        Seat::dire(Hero::SNIPER).east(350).level(1).items([
            "item_bloodthorn",
            "item_moon_shard",
            "item_moon_shard",
            "item_moon_shard",
        ]),
    );
    s.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_east(-80))
        .until_cast();
    s.advance(400.ms());

    // Apply Bloodthorn Soul Rend (5s True Strike) and attack for 4.5s (~18 attacks).
    s.hero(attacker)
        .use_item_on("item_bloodthorn", hood)
        .until_cast();
    let m = s.checkpoint();
    s.hero(attacker).attack(hood);
    s.advance(4.2.s());
    s.hero(attacker).hold();
    s.observe_damage_since(m, hood)
        .by_attack()
        .assert_in(Interval::data(
            "Bloodthorn True Strike attacks vs Mistwoods Wayfarer",
            100..=3000,
        ));
}

#[test]
fn hoodwink_sharpshooter_recoil_blocked_by_leash() {
    let (mut s, [hood, _slark]) = duel(
        me().level(18).learn(Ab::HOODWINK_SHARPSHOOTER, 3),
        Seat::dire(Hero::SLARK)
            .offset(120, 400)
            .level(7)
            .learn(Ab::POUNCE, 4)
            .item(Item::HEART),
    );
    s.advance(100.ms());

    // Control: unleashed Sharpshooter recoils 350u west of ARENA_WEST.
    s.hero(hood)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(600))
        .until_cast();
    s.advance(200.ms());
    s.hero(hood).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.advance(600.ms());
    s.observe(hood).pos.assert_within(
        arena_east(-350),
        Interval::data(
            "Control: unleashed Sharpshooter recoils 350u west",
            fx(0)..=fx(40),
        ),
    );

    // Test: under Slark Pounce Leash (fresh arena with Slark spawned facing Hoodwink),
    // firing Sharpshooter does not recoil out of ARENA_WEST.
    let (mut s2, [hood2, slark2]) = TestServer::arena([
        me().level(18)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 3)
            .facing(arena_east(600)),
        Seat::dire(Hero::SLARK)
            .east(250)
            .facing(ARENA_WEST)
            .level(7)
            .learn(Ab::POUNCE, 4)
            .item(Item::HEART),
    ])
    .passive()
    .build();
    s2.advance(100.ms());
    s2.hero(slark2)
        .cast(Ab::POUNCE)
        .until_effect(hood2, Ef::POUNCE_LEASH);
    s2.hero(hood2)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(600))
        .until_cast();
    s2.advance(200.ms());
    s2.hero(hood2).cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s2.advance(600.ms());
    s2.observe(hood2).pos.assert_within(
        ARENA_WEST,
        Interval::data("Leashed Sharpshooter does not recoil", fx(0)..=fx(80)),
    );
}

/// Live 7029: unit-targeted Acorn Shot pops Linken's Sphere on projectile IMPACT, not on cast
/// (`hoodwink.rs:312` calls `resolve_unit_spell_target` synchronously on cast).
#[test]
fn hoodwink_acorn_shot_triggers_linkens_on_impact_not_cast() {
    let (mut s, [hood, foe]) = TestServer::arena([
        me().level(7).learn(Ab::HOODWINK_ACORN_SHOT, 4),
        Seat::dire(Hero::AXE)
            .east(600)
            .item(Item::LINKENS_SPHERE)
            .item(Item::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .until_cast();
    // 600u flight (~270ms+): 1 tick after cast, Linken's must NOT have popped yet!
    s.advance(34.ms());
    s.observe(foe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    // After projectile arrives, Linken's pops.
    s.advance(550.ms());
    s.observe(foe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_gt(10.s());
}

/// The acorn is a missile like any other: Pudge, who blinks away while it flies at him, is not
/// struck, and the acorn bounces on from where it came down, to Lion beside that spot.
#[test]
#[ignore = "pv3 RED: Acorn Shot follows a target that blinked away from it"]
fn acorn_shot_is_dodged_by_a_blink_and_bounces_from_where_it_lands() {
    let (mut s, [hoodwink, pudge, lion]) = arena_passive([
        Seat::rad(Hero::HOODWINK)
            .level(10)
            .learn(Ab::HOODWINK_ACORN_SHOT, 4),
        dire(Hero::PUDGE, 700).items(["item_heart", "item_blink"]),
        Seat::dire(Hero::LION).offset(700, 250).item(Item::HEART),
    ]);
    let cast = s.checkpoint();
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, pudge)
        .until_cast();
    s.hero(pudge)
        .use_item_on("item_blink", arena_east(1700))
        .until_cast();
    s.advance(2.s());
    s.observe_damage_since(cast, pudge).assert_eq(0);
    s.observe_damage_since(cast, lion).assert_gt(0);
}

/// A bounce of the acorn is dodged like its first flight.
#[test]
#[ignore = "pv3 RED: a bounce of Acorn Shot follows a target that blinked away from it"]
fn a_bounce_of_acorn_shot_is_dodged_by_a_blink() {
    let (mut s, [hoodwink, pudge, lion]) = arena_passive([
        Seat::rad(Hero::HOODWINK)
            .level(10)
            .learn(Ab::HOODWINK_ACORN_SHOT, 1),
        dire(Hero::PUDGE, 300).item(Item::HEART),
        Seat::dire(Hero::LION)
            .offset(300, 480)
            .items(["item_heart", "item_blink"]),
    ]);
    let cast = s.checkpoint();
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, pudge)
        .until_damage_on(pudge);
    // The next flight starts 0.1 s after the hit and takes 0.2 s over the 480 units.
    s.advance(150.ms());
    s.hero(lion)
        .use_item_on("item_blink", arena_offset(300, 1600))
        .until_cast();
    s.advance(1.s());
    s.observe_damage_since(cast, lion).assert_eq(0);
}

/// Decoy's invisibility ends as Hoodwink casts a spell, as any that does not say otherwise does.
#[test]
#[ignore = "pv3 RED: Hoodwink stays invisible under Decoy through her own casts"]
fn decoy_invisibility_ends_as_hoodwink_casts_a_spell() {
    let (mut s, [hoodwink, foe]) = duel(
        Seat::rad(Hero::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_ACORN_SHOT, 4)
            .scepter(),
        dire(Hero::PUDGE, 500).item(Item::HEART),
    );
    s.hero(hoodwink).cast(Ab::HOODWINK_DECOY).until_cast();
    s.advance(500.ms());
    s.observe(hoodwink).invisible.assert_true();
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(hoodwink).invisible.assert_false();
}

/// An item aimed at the Decoy sets it off like a spell or an attack does: the Decoy is gone, and its
/// net catches whoever aimed it.
#[test]
#[ignore = "pv3 RED: an item aimed at a Decoy does not set it off"]
fn decoy_is_set_off_by_an_item_aimed_at_it() {
    let (mut s, [hoodwink, foe]) = duel(
        Seat::rad(Hero::HOODWINK).level(18).scepter(),
        dire(Hero::LION, 400).items(["item_heart", "item_orchid"]),
    );
    s.hero(hoodwink).cast(Ab::HOODWINK_DECOY).until_cast();
    let decoy = s.illusion(hoodwink, 0);
    s.advance(200.ms());
    s.hero(hoodwink).at(arena_east(-300)).hold();
    s.hero(foe).use_item_on("item_orchid", decoy).until_cast();
    s.advance(900.ms());
    s.observe(decoy).alive.assert_false();
    s.observe(foe).stunned.assert_true();
}

/// The net a Decoy throws is the lesser one: it holds for 1.6 s and deals no damage, whatever the
/// rank of Hoodwink's own Bushwhack.
#[test]
#[ignore = "pv3 RED: the net of a Decoy deals the damage of Hoodwink's Bushwhack"]
fn the_net_of_a_decoy_deals_no_damage() {
    let (mut s, [hoodwink, foe]) = duel(
        Seat::rad(Hero::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_BUSHWHACK, 4)
            .scepter(),
        dire(Hero::PUDGE, 140).item(Item::HEART),
    );
    s.hero(hoodwink).cast(Ab::HOODWINK_DECOY).until_cast();
    let decoy = s.illusion(hoodwink, 0);
    s.advance(100.ms());
    s.hero(hoodwink).at(arena_east(-300)).hold();
    let set_off = s.checkpoint();
    s.hero(foe)
        .attack(decoy)
        .until_effect(foe, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.observe(foe).stunned.assert_true();
    s.advance(2.s());
    s.observe_damage_since(set_off, foe).assert_eq(0);
}

/// Mistwoods Wayfarer turns no attack into a tree Acorn Shot grew: with only that tree in reach,
/// every blow lands on Hoodwink.
#[test]
#[ignore = "pv3 RED: Mistwoods Wayfarer spends the tree of Acorn Shot on an attack"]
fn mistwoods_wayfarer_leaves_the_tree_of_acorn_shot_alone() {
    let (mut s, [hoodwink, foe]) = duel(
        Seat::rad(Hero::HOODWINK)
            .level(30)
            .learn(Ab::HOODWINK_ACORN_SHOT, 1)
            .items([Item::HEART; 4]),
        dire(Hero::LINA, 340)
            .level(18)
            .items(["item_hyperstone"; 3]),
    );
    let tree = arena_east(-140);
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, tree)
        .until_cast();
    s.advance(400.ms());
    let first = s.checkpoint();
    s.hero(foe).attack(hoodwink);
    s.advance(18.s());
    s.observe_damage_since(first, hoodwink)
        .assert_in(Interval::data("41..43 blows of 51.7..55.2", 2120..=2374));
}

fn golem_keeper(east: i32) -> Seat {
    dire(Hero::WARLOCK, east)
        .level(18)
        .learn(Ab::CHAOTIC_OFFERING, 1)
        .item(Item::HEART)
}

/// Sharpshooter takes a creep-hero for a creep: the bolt goes through a Warlock Golem for half its
/// damage and strikes the hero behind it in full.
#[test]
#[ignore = "pv3 RED: the bolt of Sharpshooter stops at a creep-hero"]
fn sharpshooter_flies_through_a_creep_hero() {
    let (mut s, [hoodwink, warlock]) = duel(
        Seat::rad(Hero::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 1),
        golem_keeper(800),
    );
    let golem = warlock_golem_at(&mut s, warlock, arena_east(400));

    let aimed = s.checkpoint();
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(800))
        .until_cast();
    s.advance(1500.ms());
    s.hero(hoodwink)
        .cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE)
        .until_cast();
    s.advance(1.s());
    // Control: the golem stood in the way.
    s.observe_damage_since(aimed, golem)
        .by_ability(Ab::HOODWINK_SHARPSHOOTER)
        .assert_gt(0);
    s.observe_damage_since(aimed, warlock)
        .by_ability(Ab::HOODWINK_SHARPSHOOTER)
        .assert_gt(0);
}

/// Bushwhack shows its team the spot the net comes down on.
#[test]
#[ignore = "pv3 RED: Bushwhack gives no sight of the spot its net comes down on"]
fn bushwhack_shows_the_spot_it_lands_on() {
    let (mut s, [hoodwink, foe]) = night_arena([
        Seat::rad(Hero::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_BUSHWHACK, 1),
        dire(Hero::LION, 1000).level(18),
    ]);
    s.observe_visible(hoodwink, foe).assert_false();
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(900))
        .until_cast();
    s.advance(1200.ms());
    s.observe_visible(hoodwink, foe).assert_true();
}

/// The bolt of Sharpshooter leaves sight of whom it struck, seconds after it flew by.
#[test]
#[ignore = "pv3 RED: a hero Sharpshooter struck is out of sight at once"]
fn sharpshooter_keeps_whom_it_struck_in_sight() {
    let (mut s, [hoodwink, foe]) = night_arena([
        Seat::rad(Hero::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_SHARPSHOOTER, 1),
        dire(Hero::LION, 1150).level(18).item(Item::HEART),
    ]);
    s.observe_visible(hoodwink, foe).assert_false();
    let whole = s.observe(foe).hp;
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(800))
        .until_cast();
    s.advance(1.s());
    s.hero(hoodwink)
        .cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE)
        .until_cast();
    s.advance(2.s());
    // Control: the bolt struck him.
    (whole - s.observe(foe).hp).assert_gt(50);
    s.observe_visible(hoodwink, foe).assert_true();
}

/// The tree Acorn Shot grows keeps the ground around it in sight, so it hides nobody close behind it.
#[test]
#[ignore = "pv3 RED: the tree of Acorn Shot gives no sight"]
fn the_tree_of_acorn_shot_shows_the_ground_around_it() {
    let (mut s, [hoodwink, foe]) = night_arena([
        Seat::rad(Hero::HOODWINK)
            .level(18)
            .learn(Ab::HOODWINK_ACORN_SHOT, 1),
        dire(Hero::LION, 700),
    ]);
    s.observe_visible(hoodwink, foe).assert_true();
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, arena_east(560))
        .until_cast();
    s.advance(2.s());
    s.observe_visible(hoodwink, foe).assert_true();
}

/// A Lion Hoodwink sees at the edge of her night sight, and a Sven behind him whom she does not.
fn lit_and_dark(hoodwink: Seat, dark: i32) -> (TestServer, [SeatHandle; 3]) {
    let (s, seats) = night_arena([
        hoodwink.level(18),
        dire(Hero::LION, 790).level(18).item(Item::HEART),
        dire(Hero::SVEN, dark).level(18),
    ]);
    s.observe_visible(seats[0], seats[2]).assert_false();
    (s, seats)
}

/// The acorn of Acorn Shot shows the ground it flies over, and so who stands behind its target.
#[test]
#[ignore = "pv3 RED: the acorn of Acorn Shot gives no sight in flight"]
fn acorn_shot_shows_the_ground_it_flies_over() {
    let (mut s, [hoodwink, near, far]) = lit_and_dark(
        Seat::rad(Hero::HOODWINK).learn(Ab::HOODWINK_ACORN_SHOT, 4),
        910,
    );
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, near)
        .until_damage_on(near);
    s.observe_visible(hoodwink, far).assert_true();
}

/// Hunter's Boomerang shows the ground it flies over as well.
#[test]
#[ignore = "pv3 RED: Hunter's Boomerang gives no sight in flight"]
fn hunters_boomerang_shows_the_ground_it_flies_over() {
    let (mut s, [hoodwink, near, far]) = lit_and_dark(Seat::rad(Hero::HOODWINK).shard(), 940);
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, near)
        .until_damage_on(near);
    s.observe_visible(hoodwink, far).assert_true();
}
