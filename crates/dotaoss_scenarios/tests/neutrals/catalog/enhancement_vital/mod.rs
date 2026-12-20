//! Comprehensive parity tests for Vital Enchantment (`item_enhancement_vital`, T1/T2 global).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 1 (`L1`): `+2.25` HP/s regen, `0` mana/s regen.
//! - Tier 2 (`L2`): `+3.0` HP/s regen, `+0.8` mana/s regen.
//! - Ignores Break & Mute; global enchantment pool (available to all hero attributes).

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, item};

/// Verifies both Vital tiers (`L1: +2.25 HP/s, 0 mana/s`; `L2: +3.0 HP/s, +0.8 mana/s`) across
/// multi-beat regen timelines (`5s` and `10s`) alongside a bare control, plus persistence under
/// Break & Mute.
#[test]
fn enhancement_vital_both_tiers_hp_and_mana_regen_timelines_and_break_mute() {
    // Anti-Mage L1: base HP regen 1.4 + 21 STR * 0.1 = 3.5/s; INT 12 -> base mana regen 0.6/s.
    // - Bare:     HP 3.50/s (+17.5 at 5s, +35.0 at 10s), mana 0.60/s (+6.0 at 10s).
    // - Vital T1: HP 5.75/s (+28.75 at 5s, +57.5 at 10s), mana 0.60/s (+6.0 at 10s).
    // - Vital T2: HP 6.50/s (+32.5 at 5s, +65.0 at 10s), mana 1.40/s (+14.0 at 10s).
    let (mut s, [bare, v1, v2, foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE),
        Seat::rad(Hero::ANTIMAGE).offset(0, 150).neutral(
            1,
            "item_chipped_vest",
            Some(item("item_enhancement_vital")),
        ),
        Seat::rad(Hero::ANTIMAGE).offset(0, -150).neutral(
            2,
            "item_imp_claw",
            Some(item("item_enhancement_vital")),
        ),
        Seat::dire(Hero::LINA).east(600),
    ]);

    // Apply Break + Mute to v2 for full 10s to verify Vital ignores Break & Mute!
    s.hero(foe).control(v2, ControlKind::Break, 11.s());
    s.hero(foe).control(v2, ControlKind::Mute, 11.s());
    for u in [bare, v1, v2] {
        s.hero(u).set_vitals(Some(100), Some(0));
    }

    // Mid-beat (t=5s):
    s.advance(5.s());
    s.observe(bare).hp.assert_in(Interval::data(
        "Bare AM HP at 5s (100 + 17.5 = 117.5)",
        116..=120,
    ));
    s.observe(v1).hp.assert_in(Interval::data(
        "Vital T1 HP at 5s (100 + 28.75 = 128.8)",
        127..=131,
    ));
    s.observe(v2).hp.assert_in(Interval::data(
        "Vital T2 HP at 5s under Break+Mute (100 + 32.5 = 132.5)",
        131..=135,
    ));

    // Full 10s beat:
    s.advance(5.s());
    s.observe(bare).hp.assert_in(Interval::data(
        "Bare AM HP at 10s (100 + 35.0 = 135)",
        134..=138,
    ));
    s.observe(bare)
        .mana
        .assert_in(Interval::data("Bare AM mana at 10s (6.0)", 5..=7));

    s.observe(v1).hp.assert_in(Interval::data(
        "Vital T1 HP at 10s (100 + 57.5 = 157.5)",
        155..=160,
    ));
    s.observe(v1).mana.assert_in(Interval::data(
        "Vital T1 mana at 10s (0 bonus -> 6.0)",
        5..=7,
    ));

    s.observe(v2).hp.assert_in(Interval::data(
        "Vital T2 HP at 10s under Break+Mute (100 + 65.0 = 165)",
        163..=168,
    ));
    s.observe(v2).mana.assert_in(Interval::data(
        "Vital T2 mana at 10s (+0.8/s -> 14.0)",
        13..=15,
    ));
}
