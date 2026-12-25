//! Comprehensive parity tests for Crippling Crossbow (`item_crippling_crossbow`, Tier 2 neutral).
//!
//! Verified against live Dota 7.42a (`build 7029`): `30s` CD (`24s` Octarine), `50` mana, `700`
//! cast range, `1400` projectile speed, `25` magic damage (`by_item`), `4.0s` debuff
//! (`modifier_item_crippling_crossbow`) with `65%` decaying movement slow and constant `40%` heal
//! reduction (`apply_curio_bonus = 1`), basic dispel, projectile disjoint, BKB block, Linken's &
//! Lotus interaction, Mute/Stun/Silence/Root controls, enemy lane creep targets, Tier 2 Madstone
//! crafting, and the continuous fade of the decaying slow.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Casting Crippling Crossbow spends `50` mana, enters `30s` CD (`24s` with Octarine Core), flies
/// at `1400` speed (`560u` -> `0.4s`), deals `25` magic damage (`18..=19` on `27%` MR Pudge), and
/// applies `4.0s` `modifier_item_crippling_crossbow` whose `40%` heal reduction holds full
/// strength (`250 -> 150` Mekansm heal) until expiry (`+4.4s`). The decaying `65%` slow's values
/// are pinned by `crippling_crossbow_decaying_slow_fades_continuously_from_impact`.
#[test]
fn crippling_crossbow_projectile_damage_decaying_slow_and_heal_cut_timeline() {
    let (mut s, [caster, foe]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(2, "item_crippling_crossbow", None),
        Seat::dire(Hero::PUDGE)
            .east(560) // 560 / 1400 = 0.4s flight
            .item("item_mekansm"),
    ]);
    // Lina L1 (411) + Quickened L2 (+130) = 541 max mana; cast spends 50 -> 491.
    let m_hit = s.checkpoint();
    s.hero(caster)
        .use_item_on("item_crippling_crossbow", foe)
        .until_cast();
    s.observe(caster)
        .item("item_crippling_crossbow")
        .cooldown
        .assert_in(Interval::data(
            "Crippling Crossbow 30s CD",
            29.7.s()..=30.0.s(),
        ));
    s.observe(caster)
        .mana
        .assert_in(Interval::data("541 - 50 mana cost = 491", 490..=493));

    // Mid-flight at +0.2s (projectile 280u away): no debuff or damage yet!
    s.advance(0.2.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_false();
    s.observe_damage_since(m_hit, foe)
        .by_item("item_crippling_crossbow")
        .assert_eq(0);

    // Wait for impact (+0.3s more -> 0.5s total): debuff applied and 25 * 0.73 = 18.25 dmg dealt.
    s.advance(0.3.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.observe_damage_since(m_hit, foe)
        .by_item("item_crippling_crossbow")
        .assert_in(Interval::data("25 * 0.73 = 18.25", 18..=19));

    // Beat 2 (~2.1s after impact): 40% heal reduction STILL holds full strength (Mekansm
    // 250 * 0.60 = 150)!
    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.hero(foe).set_vitals(Some(200), None);
    s.hero(foe).use_item("item_mekansm").until_cast();
    s.observe(foe)
        .hp
        .assert_in(Interval::data("200 + 250 * 0.60 = 350", 349..=353));

    // Beat 3 (~3.4s after impact): debuff still present.
    s.advance(1.3.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();

    // Past 4.0s expiry (+1.0s more -> ~4.4s after impact): debuff gone, full 280 MS restored.
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(280));
}

/// Basic dispel clears `modifier_item_crippling_crossbow`, Blink disjoints the projectile
/// mid-flight, BKB blocks impact, Octarine Core cuts CD `30s -> 24s`, and Mute blocks while
/// Silence + Root allow casting.
#[test]
fn crippling_crossbow_dispel_disjoint_bkb_octarine_and_controls() {
    let (mut s, [caster, foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_octarine_core").neutral(
            2,
            "item_crippling_crossbow",
            None,
        ),
        Seat::dire(Hero::PUDGE).east(600).items([
            "item_disperser",
            "item_blink",
            "item_black_king_bar",
        ]),
    ]);

    // 1. Octarine Core cuts CD 30s -> 24s; basic dispel (Disperser self) clears debuff.
    s.hero(caster)
        .use_item_on("item_crippling_crossbow", foe)
        .until_cast();
    s.observe(caster)
        .item("item_crippling_crossbow")
        .cooldown
        .assert_in(Interval::data(
            "30s * 0.8 Octarine CDR = 24s",
            23.7.s()..=24.0.s(),
        ));
    s.advance(0.6.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.hero(foe).use_item_on("item_disperser", foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_false();

    // 2. Blink disjoints projectile mid-flight (0 dmg, no debuff).
    s.advance(4.2.s());
    s.hero(caster).refresh_hero(true, true);
    let m_disj = s.checkpoint();
    s.hero(caster)
        .use_item_on("item_crippling_crossbow", foe)
        .until_cast();
    s.advance(0.15.s());
    s.hero(foe)
        .use_item_on("item_blink", arena_east(950))
        .until_cast();
    s.advance(0.7.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_false();
    s.observe_damage_since(m_disj, foe)
        .by_item("item_crippling_crossbow")
        .assert_eq(0);

    // 3. BKB (7.33+ Debuff Immunity): Crossbow hits for BKB-reduced magic damage (25 * 0.73 * 0.40
    //    = 7.3 -> 7..=8) and applies modifier_item_crippling_crossbow dormant (MS stays 280).
    s.hero(foe).at(arena_east(500));
    s.hero(caster).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(caster)
        .use_item_on("item_crippling_crossbow", foe)
        .until_cast();
    s.advance(0.6.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(280));
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_crippling_crossbow")
        .assert_in(Interval::data(
            "BKB-reduced Crossbow dmg: 25 * 0.73 * 0.40 = 7.3",
            7..=8,
        ));

    // 4. Controls: Mute blocks; Root allows casting (wait past 9s first BKB).
    s.advance(9.0.s());
    s.hero(caster).refresh_hero(true, true).mute(2.s());
    s.advance(0.1.s());
    s.hero(caster)
        .try_use_item_on("item_crippling_crossbow", foe)
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(caster)
        .item("item_crippling_crossbow")
        .cooldown
        .assert_eq(0.s());
    s.advance(2.1.s());

    s.hero(caster).root_self(2.s());
    s.advance(0.1.s());
    s.hero(caster)
        .use_item_on("item_crippling_crossbow", foe)
        .until_cast();
    s.observe(caster)
        .item("item_crippling_crossbow")
        .cooldown
        .assert_in(Interval::data("cast under Root: 24s", 23.7.s()..=24.0.s()));

    // Check Silence on neutral active item (try_use_item_on to observe live Dota 7029 cleanly).
    s.advance(2.1.s());
    s.hero(caster).refresh_hero(true, true).control(
        caster,
        dotaoss_proto::ControlKind::Silence,
        2.s(),
    );
    s.advance(0.1.s());
    s.hero(caster)
        .try_use_item_on("item_crippling_crossbow", foe)
        .allow_rejected();
    s.advance(0.15.s());
    s.observe(caster)
        .item("item_crippling_crossbow")
        .cooldown
        .assert_in(Interval::data(
            "cast under Silence: 24s",
            23.5.s()..=24.0.s(),
        ));
}

/// Neutral active Crippling Crossbow bypasses Linken's Sphere (hits target without popping
/// `item_sphere` CD) and does NOT reflect off Lotus Orb (`caster` stays un-debuffed).
#[test]
fn crippling_crossbow_ignores_linkens_and_lotus() {
    let (mut s, [caster, link_foe, lotus_foe]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(2, "item_crippling_crossbow", None),
        Seat::dire(Hero::PUDGE).east(350).item("item_sphere"),
        Seat::dire(Hero::PUDGE).east(500).item("item_lotus_orb"),
    ]);

    // 1. Neutral Crossbow bypasses Linken's Sphere (debuffs target, leaves Linken's ready).
    let m_link = s.checkpoint();
    s.hero(caster)
        .use_item_on("item_crippling_crossbow", link_foe)
        .until_cast();
    s.advance(0.45.s());
    s.observe(link_foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.observe_damage_since(m_link, link_foe)
        .by_item("item_crippling_crossbow")
        .assert_in(Interval::data("25 * 0.73 = 18.25", 18..=19));
    s.observe(link_foe)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.s());

    // 2. Neutral Crossbow is NOT reflected by Lotus Orb (only lotus_foe is debuffed).
    s.hero(caster).refresh_hero(true, true);
    s.hero(lotus_foe)
        .use_item_on("item_lotus_orb", lotus_foe)
        .until_cast();
    s.hero(caster)
        .use_item_on("item_crippling_crossbow", lotus_foe)
        .until_cast();
    s.advance(0.9.s());
    s.observe(lotus_foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.observe(caster)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_false();
}

/// Crippling Crossbow (`HERO | BASIC` targets) can be fired at an enemy lane creep, which gets the
/// debuff. Promoted from `legacy_non_vscript.rs` (read off `unit_view`).
#[test]
fn crippling_crossbow_can_target_enemy_lane_creep() {
    let (mut s, [lina, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(2, "item_crippling_crossbow", None),
        Seat::dire(Hero::PUDGE).east(1500),
    ]);
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(300));
    s.advance(0.1.s());
    s.hero(lina)
        .use_neutral_on(creep)
        .until_effect(creep, Ef::CRIPPLING_CROSSBOW);
    s.observe(creep)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
}

/// Crippling Crossbow's `65%` slow fades linearly over its `4.0s` from the moment it lands. Live
/// Dota 7.42a (`build 7029`) lands it `0.33s` after the cast at `560u` (the bolt leaves the
/// caster's attack point) and fades continuously: `280 * (1 - 0.65 * (1 - t/4))` reads
/// `105.58` (`t = 5` ticks), `196.58` (`t = 65`) and `255.73` (`t = 104`) at `+0.5s`, `+2.5s` and
/// `+3.8s` after the cast. Brackets: `+/-1` tick of fade (`0.65 * 280 / 120 = 1.52` MS).
/// Control: the debuff is on Pudge at every beat and gone with `280` MS after expiry, in both.
#[test]
fn crippling_crossbow_decaying_slow_fades_continuously_from_impact() {
    let (mut s, [caster, foe]) = arena_passive([
        Seat::rad(Hero::LINA).neutral(2, "item_crippling_crossbow", None),
        Seat::dire(Hero::PUDGE).east(560),
    ]);
    s.hero(caster)
        .use_item_on("item_crippling_crossbow", foe)
        .until_cast();

    s.advance(0.5.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "280 * (1 - 0.65 * 115/120) = 105.58 +/- 1 tick of fade",
        fixed!(104.0)..=fixed!(107.1),
    ));

    s.advance(2.0.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "280 * (1 - 0.65 * 55/120) = 196.58 +/- 1 tick of fade",
        fixed!(195.0)..=fixed!(198.1),
    ));

    s.advance(1.3.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "280 * (1 - 0.65 * 16/120) = 255.73 +/- 1 tick of fade",
        fixed!(254.2)..=fixed!(257.3),
    ));

    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(280));
}

#[test]
fn crippling_crossbow_with_sange_and_yasha_status_resist_and_additive_heal_cut() {
    // Live Dota 7029: Sange & Yasha (+20% HP regen / heal amp, 16% Status Resistance) +
    // Crippling Crossbow (-40% heal reduction, 4.0s):
    // 1. Debuff duration is shortened by 16% status resistance: 4.0 * 0.84 = 3.36s (gone by 3.6s!).
    // 2. Heal & regen reduction combines ADDITIVELY with S&Y (+20% - 40% = -20% -> 0.80x), NOT
    //    multiplicatively (1.20 * 0.60 = 0.72x): Mekansm 250 heal yields 200 (not 180)!
    let (mut s, [lina, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .neutral(2, "item_crippling_crossbow", None)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::PUDGE)
            .east(350)
            .item("item_sange_and_yasha")
            .item("item_mekansm")
            .held()
            .no_auto_attack(),
    ]);
    s.advance(100.ms());
    s.set_hp(foe, 300);

    s.hero(lina)
        .use_neutral_on(foe)
        .until_effect(foe, Ef::CRIPPLING_CROSSBOW);
    // Cast Mekansm (250 heal) while under Crippling Crossbow + Sange & Yasha!
    // Additive: 250 * (1 + 0.20 - 0.40) = 200 (+ ~1..2 HP regen) -> ~501 HP!
    // Multiplicative: 250 * 1.20 * 0.60 = 180 -> ~481 HP!
    s.set_hp(foe, 300);
    s.hero(foe).use_item("item_mekansm").until_cast();
    s.advance(150.ms());
    s.observe(foe).hp.assert_in(Interval::data(
        "Mekansm 250 * (1 + 0.20 S&Y - 0.40 Crossbow) = 200 from 300 -> 500..=505",
        498..=507,
    ));

    // At +3.55s from impact: 3.36s status-resisted debuff has already expired!
    s.advance(3.45.s());
    s.observe(foe)
        .has_effect(Ef::CRIPPLING_CROSSBOW)
        .assert_false();
}
