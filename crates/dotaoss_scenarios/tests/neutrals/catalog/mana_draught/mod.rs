//! Comprehensive parity tests for Mana Draught (`item_mana_draught`, Tier 2 Neutral Artifact).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Tier 2 Neutral Artifact (unpurchasable, unsellable, 10 Madstone at 15:00+).
//! - Active (`60s` CD, `650` range, `0` mana, self OR allied hero target): restores
//!   `90 + 3% CASTER max_mana` over `6.0s` (Dormant Curio boosts `mana_restore_pct` `3% -> 3.9%`,
//!   pinned in `legacy_non_vscript.rs`).
//! - Cancelled early by enemy hero damage; allowed under Silence, blocked by Mute.
//! - Standing in river water accelerates cooldown by `water_acceleration = 30%` (`1.3x` tick rate)
//!   from the cast itself.
//! - Note: `dotaoss_core::effect` uses `"modifier_item_mana_draught_regeneration"` while live Dota
//!   7029 uses `"modifier_mana_draught_regeneration"`; tests assert mana regen timelines directly.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed, item};

const RIVER_WATER: Vec2 = Vec2::from_ints(8768, 9024);

/// Self-cast and ally-cast Mana Draught restore `90 + 3% CASTER max_mana` over `6.0s` (multi-beat
/// timeline at `t=2s`, `t=4s`, `t=6.3s`); scaling tracks CASTER max_mana (`+4x Energy Booster`);
/// enemy hero damage (Zeus Arc Lightning) cancels Mana Draught early; Silence allows it while Mute
/// blocks it.
#[test]
fn mana_draught_self_ally_caster_scaling_timeline_damage_break_and_mute() {
    // Anti-Mage L1 (INT 12 -> max_mana 219, base mana regen 0.6/s) paired with Tough T2 (0 max_mana,
    // 0 mana_regen so Tier 2 default Quickened's +130 max_mana does not shift the baseline):
    // - Bare AM self-cast: 90 + 0.03 * 219 = 96.57 mana + 6.3*0.6 = 3.78 base = 100.3 over 6.3s!
    //   t=2s: ~33.4, t=4s: ~66.8, t=6.3s: ~100.3.
    // - Caster AM with 4x Energy Booster (+1000 max_mana -> 1219) casting on ally AM (base 219):
    //   90 + 0.03 * 1219 = 126.57 + 6.3*0.6 = 3.78 base = 130.3 over 6.3s (30 mana MORE than bare!).
    let (mut s, [am_bare, am_rich, ally, zeus]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE).neutral(
            2,
            "item_mana_draught",
            Some(item("item_enhancement_tough")),
        ),
        Seat::rad(Hero::ANTIMAGE)
            .offset(0, 160)
            .items(["item_energy_booster"; 4])
            .neutral(2, "item_mana_draught", Some(item("item_enhancement_tough"))),
        Seat::rad(Hero::ANTIMAGE).offset(200, 160),
        Seat::dire(Hero::ZEUS)
            .east(400)
            .level(1)
            .learn(Ab::ARC_LIGHTNING, 1),
    ]);

    // 1. Self-cast (under Silence!) on am_bare, ally-cast on ally from rich caster!
    s.hero(zeus).control(am_bare, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(am_bare).set_vitals(None, Some(0));
    s.hero(am_bare).use_neutral().until_cast();
    s.hero(ally).set_vitals(None, Some(0));
    s.hero(am_rich).use_neutral_on(ally).until_cast();

    s.observe(am_bare)
        .item("item_mana_draught")
        .cooldown
        .assert_in(Interval::data(
            "Mana Draught 60s CD read 0..2 ticks after the cast (live 0.1s steps in float32, +-0.01)",
            59.89.s()..=60.01.s(),
        ));

    // Beat 1 (t=2s): ~1/3 restored!
    s.advance(2.s());
    s.observe(am_bare).mana.assert_in(Interval::data(
        "Bare Mana Draught at t=2s (~33.4 mana)",
        31..=37,
    ));

    // Beat 2 (t=4s): ~2/3 restored!
    s.advance(2.s());
    s.observe(am_bare).mana.assert_in(Interval::data(
        "Bare Mana Draught at t=4s (~66.8 mana)",
        64..=71,
    ));

    // Beat 3 (t=6.3s, past 6s expiry): exact totals for bare self (100) vs rich ally (130)!
    s.advance(2.3.s());
    s.observe(am_bare).mana.assert_in(Interval::data(
        "Bare self Mana Draught total (90 + 3%*219 + 3.8 base = 100)",
        97..=104,
    ));
    s.observe(ally).mana.assert_in(Interval::data(
        "Rich caster Mana Draught on ally (90 + 3%*1219 + 3.8 base = 130)",
        127..=134,
    ));

    // 2. Enemy hero spell damage (Zeus Arc Lightning) cancels Mana Draught early!
    s.hero(am_bare).refresh_hero(true, true);
    s.hero(am_bare).set_vitals(None, Some(0));
    s.hero(am_bare).use_neutral().until_cast();
    s.advance(1.s()); // ~16 mana restored
    s.hero(zeus)
        .cast_on(Ab::ARC_LIGHTNING, am_bare)
        .until_hit_on(am_bare);
    s.advance(5.s()); // if not broken, would reach ~100; broken stays ~19 (16 + 5*0.6 = 19)!
    s.observe(am_bare).mana.assert_in(Interval::data(
        "Zeus hero damage cancels Mana Draught early (~16 + 3 base = 19, not 100)",
        14..=28,
    ));

    // 3. Mute blocks Mana Draught.
    s.hero(am_bare).refresh_hero(true, true);
    s.hero(zeus).control(am_bare, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(am_bare)
        .try_use_item("item_mana_draught")
        .expect_any_rejected();
}

/// Standing in river water accelerates Mana Draught's `60s` cooldown by `30%` (`1.3x` rate: over
/// `10s`, river hero drops `13s` to `47s`, while dry-land control drops `10s` to `50s`).
#[test]
fn mana_draught_water_acceleration_thirty_percent_in_river() {
    let (mut s, [dry, wet, _foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE).neutral(2, "item_mana_draught", None),
        Seat::rad(Hero::ANTIMAGE)
            .at(RIVER_WATER)
            .neutral(2, "item_mana_draught", None),
        Seat::dire(Hero::LINA).east(600),
    ]);

    s.hero(dry).use_neutral().until_cast();
    s.hero(wet).use_neutral().until_cast();
    // 301 ticks (10.033s) lands just after live's 10.0s 10 Hz pulse (dry=50.00s, wet=47.12s).
    s.advance(10_033.ms());

    s.observe(dry)
        .item("item_mana_draught")
        .cooldown
        .assert_in_10hz(Interval::data(
            "Dry-land Mana Draught CD after 10.033s (dotaoss 49.933s; live 50.00s on 10 Hz clock)",
            49.93.s()..=50.0.s(),
        ));
    s.observe(wet)
        .item("item_mana_draught")
        .cooldown
        .assert_in_10hz(Interval::data(
            "River-water Mana Draught CD after 10.033s (dotaoss 46.957s; live 47.12s, the artifact \
             put on as it is cast losing the first 0.3s)",
            46.95.s()..=47.05.s(),
        ));
}

/// A Mana Draught worn in the river for a second runs its cooldown at `1.3x` from the cast itself:
/// live Dota 7029 reads `56.1s` three seconds after it, `60 - 3 * 1.3`. Only an artifact put on in
/// the same instant as the cast loses the first `0.3s` of it, to how the harness equips one.
#[test]
fn mana_draught_river_acceleration_starts_with_the_cast() {
    let (mut s, [dry, wet, _foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE).neutral(2, "item_mana_draught", None),
        Seat::rad(Hero::ANTIMAGE)
            .at(RIVER_WATER)
            .neutral(2, "item_mana_draught", None),
        Seat::dire(Hero::LINA).east(600),
    ]);
    s.advance(1.s());
    s.hero(dry).use_neutral().until_cast();
    s.hero(wet).use_neutral().until_cast();
    s.advance(3_033.ms());

    // Control (equal in both engines): the dry-land copy runs down second by second.
    s.observe(dry)
        .item("item_mana_draught")
        .cooldown
        .assert_in_10hz(Interval::data(
            "Dry-land Mana Draught CD 3.033s after the cast (60 - 3.0 on live's 10 Hz clock)",
            56.93.s()..=57.0.s(),
        ));
    s.observe(wet)
        .item("item_mana_draught")
        .cooldown
        .assert_in_10hz(Interval::data(
            "River Mana Draught CD 3.033s after the cast (60 - 3.0 * 1.3 on live's 10 Hz clock; \
             56.19 had the first 0.3s run at 1.0x)",
            56.05.s()..=56.11.s(),
        ));
}

/// Ordering Mana Draught (`IMMEDIATE | NO_TARGET`, no `IGNORE_CHANNEL`) while channeling a Town
/// Portal Scroll: live Dota 7029 keeps the TP channel and defers the order until the TP lands (Mana
/// Draught stays off cooldown at `+0.1s`, the hero lands beside the Radiant fountain, then Mana
/// Draught is cast right after landing).
#[test]
fn mana_draught_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [axe, _foe]) = duel(
        Seat::rad(Hero::AXE).item("item_tpscroll").neutral(
            2,
            "item_mana_draught",
            Some(item("item_enhancement_tough")),
        ),
        Seat::dire(Hero::LINA).east(800),
    );
    // Control (equal in both engines): ordered outside a channel it starts its 60s cooldown.
    s.hero(axe).use_neutral().until_cast();
    s.observe(axe)
        .item("item_mana_draught")
        .cooldown
        .assert_in(Interval::data(
            "Mana Draught 60s CD read on the cast tick (live 0.1s steps in float32, +-0.01)",
            59.89.s()..=60.01.s(),
        ));

    s.advance(100.ms());
    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_neutral();
    s.advance(100.ms());
    s.observe(axe)
        .item("item_mana_draught")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Radiant fountain (not at the arena 11806u away)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    s.observe(axe)
        .item("item_mana_draught")
        .cooldown
        .assert_in(Interval::data(
            "Deferred Mana Draught cast right after the TP lands, 3.1-3.2s after the TP order: 60s CD read at +2.6s \
             (live 59.5 or 59.6 in 0.1s float32 steps, +-0.01)",
            59.49.s()..=59.61.s(),
        ));
}

/// Mana Draught survives enemy hero damage fully absorbed by a barrier (Aphotic Shield) and is
/// dispelled by a Basic enemy dispel (Nullifier).
#[test]
fn mana_draught_survives_barrier_absorbed_hit_and_is_dispelled_by_nullifier() {
    let (mut s, [am, abaddon, foe]) = arena_passive([
        Seat::rad(Hero::ANTIMAGE).neutral(
            2,
            "item_mana_draught",
            Some(item("item_enhancement_tough")),
        ),
        Seat::rad(Hero::ABADDON)
            .offset(0, 150)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
        Seat::dire(Hero::ZEUS)
            .east(350)
            .level(1)
            .learn(Ab::ARC_LIGHTNING, 1)
            .item("item_nullifier"),
    ]);

    // 1. Aphotic Shield absorbs R1 Arc Lightning (85 magic < 200 barrier): Mana Draught continues!
    s.hero(am).set_vitals(None, Some(0));
    s.hero(abaddon).cast_on(Ab::APHOTIC_SHIELD, am).until_cast();
    s.hero(am).use_neutral().until_cast();
    s.advance(1.s());
    s.hero(foe).cast_on(Ab::ARC_LIGHTNING, am).until_cast();
    s.advance(5.3.s());
    s.observe(am).mana.assert_in(Interval::data(
        "Barrier-absorbed Arc Lightning preserves full Mana Draught (~100)",
        95..=105,
    ));

    // 2. Enemy Nullifier applies Basic dispel and removes Mana Draught early!
    s.hero(am)
        .refresh_hero(true, true)
        .set_vitals(None, Some(0));
    s.advance(100.ms());
    s.hero(am).use_neutral().until_cast();
    s.advance(1.s());
    s.hero(foe)
        .use_item_on("item_nullifier", am)
        .until_effect(am, Ef::NULLIFIER_MUTE);
    s.advance(5.2.s());
    s.observe(am).mana.assert_in(Interval::data(
        "Nullifier dispels Mana Draught after ~1s (~18..28 mana, not 100)",
        14..=32,
    ));
}
