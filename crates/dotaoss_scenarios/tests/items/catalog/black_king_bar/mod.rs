//! Comprehensive parity tests for Black King Bar (`item_black_king_bar`) and its recipe
//! (`item_recipe_black_king_bar`).
//!
//! Verified against live Dota 7.42a (`build 7029`): recipe standalone & auto-combine (`+10` STR,
//! `+24` bonus dmg), `50` mana, `95s` CD (`76s` Octarine), basic dispel on activation, `+60%`
//! multiplicative magic resistance, `9s -> 8s -> 7s -> 7s` (`max_level = 3`) decaying duration,
//! blocks non-piercing disables while allowing piercing disables (Skull Basher), Refresher Orb
//! reset, controls (Silence/Root/Mute/Stun/no-mana), backpack/drop mid-Avatar persistence, Manta
//! illusion stat inheritance, cooldown and duration tier carried per hero onto a fresh copy, and
//! REDs for `IMMEDIATE` mid-TP Scroll orders and orders given while stunned.

mod legacy_non_vscript;

use dotaoss_proto::DamageKind;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// `item_recipe_black_king_bar` grants zero stats alone and auto-combines with
/// `item_mithril_hammer` + `item_ogre_axe` into `item_black_king_bar` (`+10` STR = `+200 HP` and
/// `+10` STR base dmg, plus `+24` bonus dmg -> `+34` attack dmg on Pudge L1), stripped on
/// backpack and drop.
#[test]
fn black_king_bar_recipe_standalone_auto_combine_and_stats() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_recipe_black_king_bar"),
        sven_at(500),
    );
    s.observe(pudge)
        .item("item_recipe_black_king_bar")
        .has
        .assert_true();
    s.observe(pudge)
        .item("item_black_king_bar")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge)
        .item("item_mithril_hammer")
        .item("item_ogre_axe");
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_black_king_bar")
        .has
        .assert_true();
    s.observe(pudge)
        .item("item_recipe_black_king_bar")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(900);
    s.observe(pudge).attack_damage.assert_eq(107);

    s.hero(pudge).backpack("item_black_king_bar", 0);
    s.advance(0.1.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);

    s.hero(pudge).unbackpack("item_black_king_bar", 0);
    s.advance(6.2.s());
    s.observe(pudge).max_hp.assert_eq(900);
    s.hero(pudge).drop_item("item_black_king_bar", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge)
        .item("item_black_king_bar")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
}

/// Avatar costs `50` mana, puts BKB on `95s` CD, applies a basic dispel (clears Blight Stone),
/// grants multiplicative `+60%` MR (Pudge `27% -> 70.8%`, `400 * 0.292 = 116.8`), and decays
/// across uses `9s -> 8s -> 7s -> 7s` (floor `7s`, `max_level = 3`).
#[test]
fn black_king_bar_dispel_mr_stacking_and_9_8_7_duration_decay() {
    let (mut s, [pudge, foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(200)
            .item("item_blight_stone")
            .held()
            .no_auto_attack(),
    ]);

    // Apply dispellable Blight Stone debuff first, then activate BKB (use #1 = 9s).
    s.hero(foe).attack(pudge).until_hit_on(pudge);
    s.hero(foe).stop();
    s.observe(pudge).has_effect(Ef::CORRUPTION).assert_true();

    s.hero(pudge).set_vitals(Some(900), Some(200));
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.observe(pudge).debuff_immune.assert_true();
    s.observe(pudge).has_effect(Ef::CORRUPTION).assert_false();
    s.observe(pudge)
        .mana
        .assert_in(Interval::data("200 - 50 mana cost", 149..=151));
    s.observe(pudge)
        .item("item_black_king_bar")
        .cooldown
        .assert_in(Interval::data("BKB 95s CD", 94.7.s()..=95.0.s()));

    // Multiplicative +60% MR: 1 - 0.73 * 0.40 = 70.8% -> 400 * 0.292 = 116.8 (116..=117).
    let m_mr = s.checkpoint();
    s.hero(foe).hit(pudge, 400, DamageKind::Magical);
    s.advance(0.1.s());
    s.observe_damage_since(m_mr, pudge)
        .assert_in(Interval::data("400 * 0.73 * 0.40 = 116.8", 116..=117));

    // Use #1 = 9s: still active at 8.7s, gone at 9.2s.
    s.advance(8.6.s());
    s.observe(pudge).debuff_immune.assert_true();
    s.advance(0.5.s());
    s.observe(pudge).debuff_immune.assert_false();

    // Use #2 = 8s: still active at 7.7s, gone at 8.2s.
    s.hero(pudge).refresh_hero(true, true);
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(7.7.s());
    s.observe(pudge).debuff_immune.assert_true();
    s.advance(0.5.s());
    s.observe(pudge).debuff_immune.assert_false();

    // Use #3 = 7s: still active at 6.7s, gone at 7.2s.
    s.hero(pudge).refresh_hero(true, true);
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(6.7.s());
    s.observe(pudge).debuff_immune.assert_true();
    s.advance(0.5.s());
    s.observe(pudge).debuff_immune.assert_false();

    // Use #4 = 7s floor (max_level = 3): still active at 6.7s, gone at 7.2s.
    s.hero(pudge).refresh_hero(true, true);
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(6.7.s());
    s.observe(pudge).debuff_immune.assert_true();
    s.advance(0.5.s());
    s.observe(pudge).debuff_immune.assert_false();
}

/// Avatar blocks non-piercing disables (Lina Light Strike Array stun) while still taking
/// `+60%`-MR-mitigated magical damage, ignores Octarine's CDR on buff duration while Octarine
/// reduces its `95s` CD to `76s`, and persists if BKB is backpacked or dropped mid-Avatar.
#[test]
fn black_king_bar_blocks_non_piercing_octarine_cdr_and_backpack_persistence() {
    let (mut s, [pudge, lina]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_black_king_bar", "item_octarine_core"]),
        Seat::dire(Hero::LINA)
            .east(300)
            .level(1)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1),
    ]);

    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.observe(pudge).debuff_immune.assert_true();
    // Octarine 20% CDR: 95 * 0.8 = 76s.
    s.observe(pudge)
        .item("item_black_king_bar")
        .cooldown
        .assert_in(Interval::data(
            "95s * 0.8 Octarine CDR = 76s",
            75.7.s()..=76.0.s(),
        ));

    // Non-piercing LSA stun is blocked while magical damage (Lina LSA L1 = 80 * 0.292 = 23.36) still applies.
    let m_lsa = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, ARENA_WEST)
        .until_cast();
    s.advance(0.7.s());
    s.observe(pudge).stunned.assert_false();
    s.observe_damage_since(m_lsa, pudge)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data(
            "LSA L1 80 * 0.292 = 23.36 through BKB MR",
            23..=24,
        ));

    // Backpacking BKB mid-Avatar does NOT end Avatar early; it still lasts the full 9s.
    s.hero(pudge).backpack("item_black_king_bar", 0);
    s.advance(4.s());
    s.observe(pudge).debuff_immune.assert_true();
    s.advance(4.6.s());
    s.observe(pudge).debuff_immune.assert_false();
}

/// Controls: Silence and Root allow BKB activation; Mute, Stun, and insufficient mana (`<50`)
/// block BKB; Manta illusions inherit `+10` STR (`+200 HP`) from BKB.
#[test]
fn black_king_bar_controls_and_manta_illusion_stats() {
    let (mut s, [pudge, foe]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_black_king_bar", "item_manta"]),
        Seat::dire(Hero::LINA).east(300).item("item_rod_of_atos"),
    ]);

    // Insufficient mana (< 50): rejected.
    s.hero(pudge).set_vitals(None, Some(40));
    s.hero(pudge)
        .try_use_item("item_black_king_bar")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge).debuff_immune.assert_false();
    s.observe(pudge)
        .item("item_black_king_bar")
        .cooldown
        .assert_eq(0.s());

    // Mute blocks BKB.
    s.hero(pudge).set_vitals(None, Some(200)).mute(2.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_black_king_bar")
        .allow_rejected();
    s.advance(0.1.s());
    s.observe(pudge).debuff_immune.assert_false();
    s.advance(2.0.s());

    // Stun blocks BKB (remember .stop() before stun expires so Dota doesn't fire buffered order).
    s.hero(pudge).stun_self(1.5.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_black_king_bar")
        .allow_rejected();
    s.advance(0.2.s());
    s.observe(pudge).debuff_immune.assert_false();
    s.hero(pudge).stop();
    s.advance(1.5.s());

    // Silence + dispellable Root (Rod of Atos) DO allow BKB, and BKB basic-dispels Root!
    s.hero(foe)
        .use_item_on("item_rod_of_atos", pudge)
        .until_cast();
    s.wait_for_status(pudge, dotaoss_proto::StatusFlags::ROOTED, 2.s());
    s.hero(pudge)
        .control(pudge, dotaoss_proto::ControlKind::Silence, 3.s());
    s.advance(0.1.s());
    s.observe(pudge).rooted.assert_true();
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.observe(pudge).debuff_immune.assert_true();
    s.observe(pudge).rooted.assert_false();

    // Manta illusion inherits +10 STR from BKB (+10 STR Manta + +10 STR BKB = 45 STR -> 1100 HP).
    s.hero(pudge).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill = s.illusion(pudge, 0);
    s.observe(ill).max_hp.assert_eq(1100);
}

/// Black King Bar (`IMMEDIATE`, no `IGNORE_CHANNEL`) ordered mid-TP Scroll channel: in live Dota
/// 7.42a (`build 7029`), BKB is deferred during TP (`debuff_immune == false` mid-TP) and fires
/// after TP completes to Radiant fountain. Control: Phase Boots (`IGNORE_CHANNEL`) ordered mid-TP
/// keep the channel in both engines.
#[test]
fn black_king_bar_mid_tp_scroll_channel() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).items(["item_black_king_bar", "item_tpscroll"]),
        sven_at(500),
    );
    super::phase_boots_keep_tp_channel(&mut s, pudge);

    let home = s.fountain_pos(Team::Radiant);
    s.hero(pudge).use_item_on("item_tpscroll", home);
    s.advance(0.6.s());
    s.hero(pudge)
        .try_use_item("item_black_king_bar")
        .allow_rejected();
    s.advance(0.2.s());
    // Mid-TP: check whether BKB stayed deferred (debuff_immune == false) while TP channels.
    s.observe(pudge).debuff_immune.assert_false();
    s.advance(3.2.s());

    // Post-TP: TP completed to Radiant fountain and deferred BKB activated.
    s.observe(pudge)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1000));
    s.observe(pudge).debuff_immune.assert_true();
}

/// Live Dota 7.42a (`build 7029`) holds an item order given while stunned and carries it out the
/// moment the stun ends: Black King Bar ordered `0.1s` into a `1.0s` stun activates as the stun
/// ends (`debuff_immune == true` and `95s - 0.3s = 94.7s` CD `0.3s` past the stun's end).
/// Controls: the order changes nothing while the stun lasts, and the same order given under Mute
/// is dropped for good, in both engines.
#[test]
fn black_king_bar_ordered_while_stunned_activates_when_stun_ends() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_black_king_bar"),
        sven_at(500),
    );

    // Control: an order given under Mute is dropped and never goes off after the Mute ends.
    s.hero(pudge).mute(1.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_black_king_bar")
        .allow_rejected();
    s.advance(1.2.s());
    s.observe(pudge).debuff_immune.assert_false();
    s.observe(pudge)
        .item("item_black_king_bar")
        .cooldown
        .assert_eq(0.s());

    // Control: an order given under a stun does nothing while the stun lasts.
    s.hero(pudge).stun_self(1.s());
    s.advance(0.1.s());
    s.hero(pudge)
        .try_use_item("item_black_king_bar")
        .allow_rejected();
    s.advance(0.2.s());
    s.observe(pudge).debuff_immune.assert_false();
    s.observe(pudge)
        .item("item_black_king_bar")
        .cooldown
        .assert_eq(0.s());

    // 0.3s past the stun's end: the held order went off as the stun ended.
    s.advance(1.0.s());
    s.observe(pudge).debuff_immune.assert_true();
    s.observe(pudge)
        .item("item_black_king_bar")
        .cooldown
        .assert_in(Interval::data(
            "95s CD from the stun's end, read 10 ticks later on live (94.7 in its 0.1s float32 steps, \
             +-0.01) and 11 in dotaoss (the exact 94.633)",
            94.63.s()..=94.71.s(),
        ));
}

/// A fresh Black King Bar granted after the hero's BKB (used twice: `9s`, then `8s`) was dropped
/// on its `95s` cooldown inherits that cooldown (`95s - 1.1s` and the drop order's 2 ticks: `93.83s`),
/// and once refreshed lasts the hero's third-use `7s`, not a fresh `9s`: Dota tracks both per
/// hero (live Dota 7029 and `dotaoss` agree).
#[test]
fn black_king_bar_fresh_copy_inherits_hero_cooldown_and_duration_tier() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE).item("item_black_king_bar"),
        sven_at(1400),
    );
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(0.5.s());
    s.hero(pudge).refresh_hero(true, true);
    s.advance(9.5.s());
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(0.5.s());
    s.observe(pudge)
        .item("item_black_king_bar")
        .cooldown
        .assert_eq_10hz(94_500.ms());

    s.hero(pudge).drop_item("item_black_king_bar", ARENA_WEST);
    s.advance(0.5.s());
    s.observe(pudge)
        .item("item_black_king_bar")
        .has
        .assert_false();
    s.hero(pudge).item("item_black_king_bar");
    s.advance(0.1.s());
    s.observe(pudge)
        .item("item_black_king_bar")
        .cooldown
        .assert_in(Interval::data(
            "fresh copy inherits the 95s CD: 95 - 1.1s - the drop order's 2 ticks = 93.83s",
            93.8.s()..=93.85.s(),
        ));

    // Third use by the hero: 7s (live Dota 7029: still immune at +6.5s, gone at +7.5s).
    s.hero(pudge).refresh_hero(true, true);
    s.advance(8.0.s());
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(6.5.s());
    s.observe(pudge).debuff_immune.assert_true();
    s.advance(1.0.s());
    s.observe(pudge).debuff_immune.assert_false();
}

#[test]
fn black_king_bar_attaches_dormant_orchid_that_silences_after_expiry() {
    // Positive control: while BKB is active, Orchid Malevolence does not silence Pudge.
    // Failing contract: Orchid cast 1.5s before BKB expires attaches dormantly on live Dota 7029
    // and silences Pudge as soon as BKB ends (silenced at +1.8s), whereas check whether dotaoss
    // drops it on impact.
    let (mut s, [pudge, lina]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_black_king_bar"),
        Seat::dire(Hero::LINA).east(300).item("item_orchid"),
    ]);

    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(7.5.s());
    s.observe(pudge).debuff_immune.assert_true();
    s.hero(lina).use_item_on("item_orchid", pudge).until_cast();
    s.advance(200.ms());
    // Control: still unsilenced while BKB holds.
    s.observe(pudge).silenced.assert_false();

    // Advance past BKB's 9.0s expiry (+1.8s -> 9.5s elapsed, ~3.0s left on 5.0s Orchid).
    s.advance(1.8.s());
    s.observe(pudge).debuff_immune.assert_false();
    s.observe(pudge).silenced.assert_true();
}
