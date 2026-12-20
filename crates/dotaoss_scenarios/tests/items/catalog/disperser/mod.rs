//! Comprehensive parity tests for Disperser (`item_disperser`) and its recipe
//! (`item_recipe_disperser`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe standalone & auto-combine (`+40` AGI,
//! `+10` INT), passive `40` mana burn (`1.0` phys dmg/burn, non-stacking with Diffusal Blade,
//! Manta illusion `apply_effectiveness` scaling, BKB blocked, Break/Mute persistent), active
//! (`600` range, `75` mana, `15s` CD): enemy `4s` decaying slow + basic-dispel of enemy buffs +
//! caster self-Suppress + Linken's + Lotus reflection interplay + non-hero creep behavior, ally
//! cast basic-dispelling BOTH ally and wearer + `4s` decaying `+100%` phased MS, cross-tier
//! Diffusal Blade cooldown check, Linken's block and BKB target, backpack/drop lifecycle, and a
//! RED for the active ordered mid-TP Scroll.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// `item_recipe_disperser` grants zero stats alone and auto-combines with `item_diffusal_blade` +
/// `item_eagle` into `item_disperser` (`+40` AGI = `+40/6` armor, `+10` INT = `+120` mana),
/// stripped cleanly on backpack and drop.
#[test]
fn disperser_recipe_standalone_auto_combine_and_stats() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_recipe_disperser"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_recipe_disperser")
        .has
        .assert_true();
    s.observe(pudge).item("item_disperser").has.assert_false();
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(13, 6));
    s.observe(pudge).max_mana.assert_eq(267);

    s.hero(pudge).item("item_diffusal_blade").item("item_eagle");
    s.advance(0.1.s());
    s.observe(pudge).item("item_disperser").has.assert_true();
    s.observe(pudge)
        .item("item_recipe_disperser")
        .has
        .assert_false();
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(53, 6));
    s.observe(pudge).max_mana.assert_eq(387);

    s.hero(pudge).backpack("item_disperser", 0);
    s.advance(0.1.s());
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(13, 6));
    s.observe(pudge).max_mana.assert_eq(267);

    s.hero(pudge).unbackpack("item_disperser", 0);
    s.advance(6.2.s());
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(53, 6));
    s.hero(pudge).drop_item("item_disperser", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_disperser").has.assert_false();
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(13, 6));
}

/// Passive `40` mana burn (`1.0` physical damage per mana burned, `0` bonus dmg at `0` mana),
/// non-stacking with `item_diffusal_blade`, blocked by BKB, persists under Break+Mute, and Manta
/// illusions burn `apply_effectiveness`-scaled mana (`40 * 0.35 = 14`).
#[test]
fn disperser_mana_burn_non_stacking_bkb_break_mute_and_illusion() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items(["item_disperser", "item_diffusal_blade", "item_manta"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(140)
            .items(["item_heart", "item_black_king_bar"])
            .passive(),
    ]);

    // 1. Disperser + Diffusal Blade do NOT stack: single hit burns 40 mana (NOT 80!),
    // dealing +40 physical bonus dmg even under Break+Mute.
    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.hero(lina).set_vitals(None, Some(300));
    let m0 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).mana.assert_in(Interval::data(
        "300 - 40 mana burn (non-stacking with Diffusal)",
        259..=262,
    ));
    s.observe_damage_since(m0, lina)
        .by_attack()
        .assert_in(Interval::data("(80..86 + 40 burn) * 100/121", 98..=106));

    // 2. At 0 mana: 0 bonus physical damage (80..86 * 100/121 = 66..=72).
    s.hero(lina).set_vitals(None, Some(0));
    let m_zero = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(m_zero, lina)
        .by_attack()
        .assert_in(Interval::data(
            "0 mana target: 80..86 * 100/121 only",
            65..=72,
        ));

    // 3. Against BKB'd enemy: 0 mana burned! (Lina casts BKB costing 50 mana: 300 -> 250, stays ~250..=253).
    s.advance(3.2.s());
    s.hero(lina).set_vitals(None, Some(300));
    s.hero(lina).use_item("item_black_king_bar").until_cast();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe(lina).mana.assert_in(Interval::data(
        "BKB blocks Disperser mana burn (250 + regen)",
        249..=255,
    ));

    // 4. Wait out BKB; Manta illusion burns 40 * 0.35 = 14 mana per hit.
    s.advance(9.2.s());
    s.hero(pudge).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill0 = s.illusion(pudge, 0);
    let ill1 = s.illusion(pudge, 1);
    s.unit(ill1).disarm_self(10.s());
    s.unit(ill0).stop();
    s.advance(0.1.s());
    s.hero(lina).set_vitals(None, Some(300));
    s.unit(ill0).attack(lina).until_hit_on(lina);
    s.unit(ill0).stop();
    s.observe(lina).mana.assert_in(Interval::data(
        "300 - 14 illusion mana burn (35% effectiveness)",
        285..=288,
    ));
}

/// Active enemy cast: `75` mana, `15s` CD, Linken's block, Lotus Orb reflection interplay
/// (reflected Suppress hits caster first, then primary Disperser basic-dispels foe's Ghost
/// Scepter / reflected Suppress AND self-dispels caster to `550` phased MS), `4s` decaying slow
/// timeline, and basic-dispel removal.
#[test]
fn disperser_active_enemy_slow_dispel_linkens_and_lotus() {
    let (mut s, [caster, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_disperser"),
        Seat::dire(Hero::PUDGE)
            .east(300)
            .items(["item_sphere", "item_lotus_orb", "item_ghost"]),
    ]);

    // 1. Linken's Sphere blocks Disperser active, still spends 75 mana & starts 15s CD.
    s.hero(caster).set_vitals(None, Some(200));
    s.hero(caster)
        .use_item_on("item_disperser", foe)
        .until_cast();
    s.observe(foe)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's popped (14s CD)",
            13.5.s()..=14.1.s(),
        ));
    s.observe(caster)
        .mana
        .assert_in(Interval::data("200 - 75 mana cost", 124..=126));
    s.observe(caster)
        .item("item_disperser")
        .cooldown
        .assert_in(Interval::data("Disperser 15s CD", 14.7.s()..=15.0.s()));

    // 2. Lotus Orb + Ghost Scepter on foe: reflected Disperser resolves first, then primary
    // Disperser basic-dispels foe's Ghost Scepter + reflected Suppress (foe slowed to 100 MS)
    // AND self-dispels caster's reflected slow while granting caster 550 phased MS!
    s.hero(caster).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(foe).use_item("item_ghost").until_cast();
    s.observe(foe).ethereal.assert_true();
    s.hero(caster)
        .use_item_on("item_disperser", foe)
        .until_cast();
    s.advance(0.1.s());
    s.observe(foe).ethereal.assert_false();
    s.observe(foe)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.observe(caster)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.observe(caster).phased.assert_true();
    s.observe(caster).move_speed.assert_eq(fixed!(550));

    // Decaying 4s slow timeline on foe (purge_rate = 5 discrete 0.8s steps: -100/-80/-60/-40/-20%):
    // t=0.1s: 100 MS floor -> t=2.0s (-60% = 112) -> t=3.0s (-40% = 168) -> t=4.3s: 280 MS.
    s.observe(foe).move_speed.assert_eq(fixed!(100));
    s.advance(2.s());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "step 3 (-60% slow: 280 * 0.40 = 112)",
        fixed!(110)..=fixed!(115),
    ));
    s.advance(1.s());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "step 4 (-40% slow: 280 * 0.60 = 168)",
        fixed!(166)..=fixed!(171),
    ));
    s.advance(1.3.s());
    s.observe(foe)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(280));

    // 3. Basic dispel clears Disperser slow.
    s.hero(caster).refresh_hero(true, true);
    s.hero(caster)
        .use_item_on("item_disperser", foe)
        .until_cast();
    s.observe(foe)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.hero(foe).dispel(false, false);
    s.advance(0.1.s());
    s.observe(foe)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
}

/// Shared `"diffusal"` cooldown across Disperser and Diffusal Blade: casting `item_disperser`
/// blocks an immediate follow-up cast of `item_diffusal_blade` on a 2nd enemy.
#[test]
fn disperser_shares_cooldown_with_diffusal_blade() {
    let (mut s, [caster, foe1, foe2]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_disperser", "item_diffusal_blade"]),
        Seat::dire(Hero::PUDGE).east(250),
        Seat::dire(Hero::PUDGE).east(400),
    ]);

    s.hero(caster)
        .use_item_on("item_disperser", foe1)
        .until_cast();
    s.observe(foe1)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.hero(caster)
        .try_use_item_on("item_diffusal_blade", foe2)
        .allow_rejected();
    s.advance(0.15.s());
    s.observe(foe2)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
}

/// Active ally cast basic-dispels BOTH the target ally AND the wearer, and grants both
/// `phased = true` + decaying `+100%` MS (`550` cap) for `4.0s`.
#[test]
fn disperser_active_ally_dispel_both_phased_haste_timeline() {
    let (mut s, [caster, ally, foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_disperser")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::PUDGE).east(-200).held().no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(140)
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
    ]);

    // Put dispellable Blight Stone on BOTH caster and ally first.
    s.hero(foe).attack(caster).until_hit_on(caster);
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.observe(caster).has_effect(Ef::CORRUPTION).assert_true();
    s.observe(ally).has_effect(Ef::CORRUPTION).assert_true();

    // Cast Disperser on ally -> BOTH ally and caster are basic-dispelled, phased, and hasted!
    s.hero(caster)
        .use_item_on("item_disperser", ally)
        .until_cast();
    s.observe(caster).has_effect(Ef::CORRUPTION).assert_false();
    s.observe(ally).has_effect(Ef::CORRUPTION).assert_false();
    s.observe(caster).phased.assert_true();
    s.observe(ally).phased.assert_true();
    s.observe(ally).move_speed.assert_eq(fixed!(550));

    // Mid-decay at 2s (haste still active, MS > 280); expired at 4.3s (back to 280, not phased).
    s.advance(2.s());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "mid-decay Disperser ally haste at 2s",
        fixed!(350)..=fixed!(500),
    ));
    s.advance(2.3.s());
    s.observe(ally).phased.assert_false();
    s.observe(ally).move_speed.assert_eq(fixed!(280));
}

/// Active Disperser cast on an enemy non-hero lane creep slows it without rooting in Dota 7.42a
/// (`build 7029`), despite legacy `purge_root_duration` in KV.
#[test]
fn disperser_active_slows_without_rooting_enemy_lane_creep() {
    let (mut s, [caster, _foe]) =
        arena_passive([Seat::rad(Hero::PUDGE).item("item_disperser"), sven_at(800)]);
    let creep = s.spawn_demo_lane_creep(
        caster,
        Team::Dire,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(250),
    );
    s.unit(creep).hold().disarm_self(10.s());
    s.advance(0.1.s());

    s.hero(caster)
        .use_item_on("item_disperser", creep)
        .until_cast();
    s.observe(creep).rooted.assert_false();
    s.observe(creep)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
}

/// Disperser (`UNIT_TARGET`, not `IMMEDIATE`) ordered on an enemy mid-TP Scroll channel: live Dota
/// 7.42a (`build 7029`) drops the order (`item_cd == 0` mid-TP and after landing) and the TP lands,
/// whereas `dotaoss` casts it and cancels the TP. Control: Phase Boots (`IGNORE_CHANNEL`) ordered
/// mid-TP keep the channel in both engines.
#[test]
#[ignore = "pv3 RED: ordering Disperser on an enemy mid-TP Scroll casts it and cancels the TP in dotaoss (mid-TP item_cd=14.8s, outside ARENA_WEST=false, post item_cd=11.6s) vs the order dropped while the TP channels in Dota 7029 (act item_cd=0, landed act=true, post-TP item_cd act=0); Phase Boots control keeps the TP in both"]
fn disperser_mid_tp_scroll_order_is_dropped_and_tp_completes() {
    let (mut s, [pudge, foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_disperser", "item_tpscroll"]),
        sven_at(400),
    );
    super::phase_boots_keep_tp_channel(&mut s, pudge);

    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(pudge)
        .try_use_item_on("item_disperser", foe)
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(pudge)
        .item("item_disperser")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.2.s());
    s.observe(pudge)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
    s.observe(pudge)
        .item("item_disperser")
        .cooldown
        .assert_eq(0.s());
}

/// Disperser on a Linken's Sphere enemy is blocked whole: no Suppress slow on the target (`325`
/// MS Sven), no self Suppress on the caster (`phased == false`), and the `15s` cooldown is spent
/// (`14.7s` at `+0.3s`). On a BKB enemy the cast goes through: the cooldown is spent and the
/// caster still gets Suppress (`phased`), while the debuff-immune target is not slowed (`290`
/// MS Lina). Live Dota 7029 and `dotaoss` agree.
#[test]
fn disperser_blocked_by_linkens_and_spends_on_bkb_target() {
    let (mut s, [caster, sphere, bkb]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_disperser"),
        Seat::dire(Hero::SVEN).east(300).item("item_sphere"),
        Seat::dire(Hero::LINA)
            .east(-300)
            .item("item_black_king_bar"),
    ]);
    s.advance(0.2.s());
    s.hero(caster)
        .use_item_on("item_disperser", sphere)
        .until_cast();
    s.advance(0.3.s());
    s.observe(sphere).move_speed.assert_eq(fixed!(325));
    s.observe(caster).phased.assert_false();
    s.observe(caster)
        .item("item_disperser")
        .cooldown
        .assert_in(Interval::data(
            "15s CD read 0.3s after the blocked cast: 14.7s",
            14.65.s()..=14.75.s(),
        ));

    s.hero(caster).refresh_hero(true, true);
    s.hero(bkb).use_item("item_black_king_bar").until_cast();
    s.advance(0.2.s());
    s.hero(caster).face_toward(bkb);
    s.hero(caster)
        .try_use_item_on("item_disperser", bkb)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(caster).phased.assert_true();
    s.observe(bkb).move_speed.assert_eq(fixed!(290));
    s.observe(caster)
        .item("item_disperser")
        .cooldown
        .assert_in(Interval::data(
            "15s CD read 0.4s after the cast: 14.6s",
            14.55.s()..=14.65.s(),
        ));
}
