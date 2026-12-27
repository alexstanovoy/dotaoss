//! Comprehensive parity tests for Mask of Madness (`item_mask_of_madness`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 1800g = Morbid Mask (900) + Quarterstaff (900), 0g implicit recipe, `DisassembleRule::Always`.
//! - Passive `+15` damage, `+10` AS, `22%` hero lifesteal (stacks additively with Morbid Mask to 40%).
//! - Active Berserk (`Ef::MASK_OF_MADNESS_BERSERK`, `25` mana, `16.0s` CD, `6.0s` dur, `IGNORE_CHANNEL`,
//!   basic dispellable): `+100` AS, `+12%` MS melee / `+6%` MS ranged, `-7` armor, `+30%` slow resist
//!   melee / `+15%` slow resist ranged, self-silences caster (blocks spells, allows items & TP Scroll).
//! - Does NOT cancel TP Scroll channel (`IGNORE_CHANNEL`); allowed under Silence, blocked by Mute
//!   and insufficient mana (`<25`); dispellable by enemy Nullifier.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Auto-combining Morbid Mask + Quarterstaff creates Mask of Madness; passive `+15` dmg and `22%`
/// lifesteal (stacks additively with Morbid Mask to `40%`); Berserk grants `-7` armor, melee
/// `+12%` vs ranged `+6%` MS, melee `+30%` vs ranged `+15%` slow resist, and self-silence for
/// `6.0s` (blocks spells, still allows items); expires cleanly after `6.0s`.
#[test]
fn mask_of_madness_combine_lifesteal_berserk_melee_vs_ranged_and_self_silence() {
    // Pudge L1 (melee, MS 280, armor 13/6 = 2.1667, dmg 70..76 -> +15 MoM = 85..91).
    //   Berserk MS: 280 * 1.12 = 313.6; armor 13/6 - 7 = -29/6 (-4.8333).
    //   With Orb of Frost (-6% melee slow) & 30% slow resist -> effective slow -4.2%:
    //   MS = 280 * (1 + 0.12 - 0.042) = 280 * 1.078 = 301.84!
    // Lina L1 (ranged, MS 290, armor 3.5, dmg 50..56 -> +15 MoM = 65..71).
    //   Berserk MS: 290 * 1.06 = 307.4; armor 3.5 - 7 = -3.5.
    //   With Orb of Frost (-13% ranged slow) & 15% slow resist -> effective slow -11.05%:
    //   MS = 290 * (1 + 0.06 - 0.1105) = 290 * 0.9495 = 275.355!
    let (mut s, [pudge, lina, foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .level(1)
            .learn(Ab::MEAT_HOOK, 1)
            .item("item_phase_boots")
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .offset(0, 180)
            .item("item_mask_of_madness")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(200)
            .item("item_orb_of_frost")
            .held()
            .no_auto_attack(),
    ]);

    // 1. Auto-combine Morbid Mask + Quarterstaff -> item_mask_of_madness (+15 dmg, +18 dmg from Phase = 103..109?
    //    Wait: drop Phase Boots check until later so base dmg & MS are super clean! Remove Phase from seat!).
    s.hero(pudge).drop_item("item_phase_boots", arena_east(-40));
    s.advance(300.ms());
    s.hero(pudge)
        .item("item_lifesteal")
        .item("item_quarterstaff");
    s.advance(100.ms());
    s.observe(pudge)
        .item("item_mask_of_madness")
        .has
        .assert_true();
    // Pudge L1 average 73 + Mask of Madness 15 = 88 (attack_damage is the average swing).
    s.observe(pudge).attack_damage.assert_eq(88);

    // 2. Passive 22% hero lifesteal (+18% Morbid Mask = 40% additive!).
    //    Pudge with Sacred Relic (+55 -> 140..146 dmg) hitting Lina (0.82645) deals ~118 phys ->
    //    22% lifesteal = ~26 HP; adding Morbid Mask (40% total) = ~47 HP!
    s.hero(pudge).item("item_relic");
    s.hero(pudge).set_vitals(Some(200), None);
    let hp0 = s.observe(pudge).hp;
    s.hero(pudge).attack(foe).until_hit_on(foe);
    s.hero(pudge).stop();
    s.advance(100.ms());
    (s.observe(pudge).hp - hp0).assert_in(Interval::data(
        "MoM 22% lifesteal on ~118 dmg (~25..28 HP + regen)",
        24..=31,
    ));

    s.hero(pudge).item("item_lifesteal");
    s.hero(foe).set_vitals(Some(620), None);
    s.hero(pudge).set_vitals(Some(200), None);
    let hp1 = s.observe(pudge).hp;
    s.hero(pudge).attack(foe).until_hit_on(foe);
    s.hero(pudge).stop();
    s.advance(100.ms());
    (s.observe(pudge).hp - hp1).assert_in(Interval::data(
        "MoM (22%) + Morbid Mask (18%) = 40% lifesteal (~46..50 HP + 4.75/s regen)",
        45..=56,
    ));

    // 3. Activate Berserk on melee Pudge and ranged Lina (25 mana, 16s CD, 6s duration).
    s.hero(pudge).set_vitals(None, Some(100));
    s.hero(pudge).use_item("item_mask_of_madness").until_cast();
    s.hero(lina).use_item("item_mask_of_madness").until_cast();
    s.advance(100.ms());

    s.observe(pudge)
        .has_effect(Ef::MASK_OF_MADNESS_BERSERK)
        .assert_true();
    s.observe(pudge).silenced.assert_true();
    s.observe(pudge).mana.assert_in(Interval::data(
        "MoM Berserk costs 25 mana (100 - 25 = 75)",
        74..=77,
    ));
    s.observe(pudge)
        .item("item_mask_of_madness")
        .cooldown
        .assert_in(Interval::data(
            "MoM 16s CD read 0..4 ticks after the cast (16 - 4/30 = 15.867; live 0.1s steps in float32, +-0.01)",
            15.79.s()..=16.01.s(),
        ));
    s.observe(pudge).armor.assert_in(Interval::data(
        "Pudge Berserk -7 armor (13/6 - 7 = -29/6 = -4.8333)",
        Fixed::from_ratio(-485, 100)..=Fixed::from_ratio(-482, 100),
    ));
    s.observe(pudge).move_speed.assert_in(Interval::data(
        "Melee Berserk +12% MS (280 * 1.12 = 313.6)",
        fixed!(312)..=fixed!(315),
    ));

    s.observe(lina)
        .has_effect(Ef::MASK_OF_MADNESS_BERSERK)
        .assert_true();
    s.observe(lina).silenced.assert_true();
    s.observe(lina).armor.assert_eq(Fixed::from_ratio(-7, 2));
    s.observe(lina).move_speed.assert_in(Interval::data(
        "Ranged Berserk +6% MS (290 * 1.06 = 307.4)",
        fixed!(306)..=fixed!(309),
    ));

    // Self-silence blocks Meat Hook spell cast.
    s.hero(pudge)
        .try_cast_on(Ab::MEAT_HOOK, arena_east(200))
        .expect_any_rejected();

    // 4. Melee slow resist +30% against Orb of Frost (-6% melee slow -> -4.2% net -> 301.84 MS).
    s.hero(foe).attack(pudge).until_hit_on(pudge);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(pudge).move_speed.assert_in(Interval::data(
        "Melee Berserk +30% slow resist vs -6% Frost (280 * 1.078 = 301.8)",
        fixed!(300)..=fixed!(304),
    ));

    // 5. After 6.0s Berserk expires: silence lifts and armor reverts.
    s.advance(6.0.s());
    s.observe(pudge)
        .has_effect(Ef::MASK_OF_MADNESS_BERSERK)
        .assert_false();
    s.observe(pudge).silenced.assert_false();
    s.observe(pudge).armor.assert_eq(Fixed::from_ratio(13, 6));
}

/// Ranged Berserk grants `berserk_slow_resist = 15%` (NOT melee `30%`): against Orb of Frost's
/// `-13%` ranged slow, Lina (`290` base MS, `+6%` ranged Berserk MS) moves at
/// `290 * (1 + 0.06 - 0.13 * 0.85) = 275.355` MS on live Dota 7029.
/// The melee `30%` would give `281.01`.
#[test]
fn mask_of_madness_ranged_berserk_slow_resist_is_fifteen_percent() {
    let (mut s, [lina, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .item("item_mask_of_madness")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(200)
            .item("item_orb_of_frost")
            .held()
            .no_auto_attack(),
    ]);

    s.hero(lina).use_item("item_mask_of_madness").until_cast();
    s.hero(foe).attack(lina).until_hit_on(lina);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(lina).move_speed.assert_in(Interval::data(
        "Ranged Berserk +15% slow resist vs -13% Frost (290 * 0.9495 = 275.4)",
        fixed!(273)..=fixed!(277),
    ));
}

/// Mask of Madness has `IGNORE_CHANNEL` (activating mid-TP Scroll activates Berserk AND completes
/// TP!), is dispelled by enemy Nullifier, is allowed under Silence, and is blocked by Mute and
/// insufficient mana (`<25`).
#[test]
fn mask_of_madness_ignore_channel_tp_enemy_dispel_silence_mute_and_mana_gate() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_mask_of_madness", "item_tpscroll"]),
        Seat::dire(Hero::LINA).east(400).item("item_nullifier"),
    ]);

    // 1. Insufficient mana (<25) rejects Berserk.
    s.hero(pudge).set_vitals(None, Some(10));
    s.hero(pudge)
        .try_use_item("item_mask_of_madness")
        .expect_any_rejected();

    // 2. Silence allows Berserk; enemy Nullifier basic-dispels Berserk early!
    s.hero(pudge).set_vitals(None, Some(200));
    s.hero(foe).control(pudge, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(pudge).use_item("item_mask_of_madness").until_cast();
    s.observe(pudge)
        .has_effect(Ef::MASK_OF_MADNESS_BERSERK)
        .assert_true();

    s.hero(foe)
        .use_item_on("item_nullifier", pudge)
        .until_effect(pudge, Ef::NULLIFIER_MUTE);
    s.advance(100.ms());
    s.observe(pudge)
        .has_effect(Ef::MASK_OF_MADNESS_BERSERK)
        .assert_false();

    // 3. Mute blocks Berserk (after Nullifier expires and CD refreshed).
    s.advance(4.2.s());
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).control(pudge, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(pudge)
        .try_use_item("item_mask_of_madness")
        .expect_any_rejected();
    s.advance(2.1.s());

    // 4. IGNORE_CHANNEL: activating Mask of Madness mid-TP Scroll activates Berserk WITHOUT
    //    interrupting the TP channel (Pudge arrives near Radiant fountain!).
    s.hero(pudge).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(pudge).use_item("item_mask_of_madness").until_cast();
    s.observe(pudge)
        .has_effect(Ef::MASK_OF_MADNESS_BERSERK)
        .assert_true();
    s.advance(2.5.s());
    s.observe(pudge).pos.assert_within(
        home,
        Interval::data(
            "MoM IGNORE_CHANNEL keeps TP Scroll alive to Radiant fountain",
            fixed!(0)..=fixed!(1200),
        ),
    );
}

#[test]
fn mask_of_madness_berserk_persists_when_item_dropped() {
    // Live Dota 7.42a build 7029: dropping Mask of Madness on the ground after activating Berserk
    // leaves the 6s Berserk buff and self-silence intact.
    let (mut s, [sven, _foe]) = TestServer::arena([
        Seat::rad(Hero::SVEN)
            .level(1)
            .at(ARENA_WEST)
            .item("item_mask_of_madness"),
        Seat::dire(Hero::LION).east(800),
    ])
    .passive()
    .build();
    s.hero(sven).use_item("item_mask_of_madness").until_cast();
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::MASK_OF_MADNESS_BERSERK)
        .assert_true();

    s.hero(sven).drop_item("item_mask_of_madness", ARENA_WEST);
    s.advance(400.ms());
    s.observe(sven)
        .item("item_mask_of_madness")
        .has
        .assert_false();
    s.observe(sven)
        .has_effect(Ef::MASK_OF_MADNESS_BERSERK)
        .assert_true();
    s.observe(sven).silenced.assert_true();
}
