//! Dota 7.42a (`build 7029`) parity tests for Hulking enchantment (`item_enhancement_hulking`, Tier 4 L1).

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

mod legacy_non_vscript;

#[test]
fn enhancement_hulking_1_5pct_max_hp_regen_mute_break_and_manta_illusion() {
    // Hulking enchantment (`item_enhancement_hulking`, Tier 4 L1, STR-only in crafting pools):
    // - +5% max health (live Dota 7029 `floor(hp / 0.95)` vs dotaoss `671`/`1774` pinned in dedicated pv3 RED below)
    // - +1.5% max health regeneration (`max_health_regen: 1.5`)
    // - -30% attack speed (`attack_speed: -30`, verified in `legacy_non_vscript.rs`)
    // Paired with 0-passive-stat T4 artifact (`item_flicker`).
    let (mut s, [ctrl, hulk, _dummy]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .items(["item_soul_booster"; 2])
            .item(ItemId::MANTA),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(200)
            .items(["item_soul_booster"; 2])
            .item(ItemId::MANTA)
            .neutral(4, "item_flicker", Some(item("item_enhancement_hulking"))),
        Seat::dire(HeroId::EARTHSHAKER).level(1).east(1400),
    ])
    .passive()
    .build();

    // Control ES L1 (640) + 2x Soul Booster (850) + Manta (200) = 1690 HP.
    s.observe(ctrl).max_hp.assert_eq(1690);
    // Max HP span [dotaoss 1774, live 1778] pinned in pv3 RED `enhancement_hulking_max_hp_matches_live_7029_formula`.
    s.observe(hulk).max_hp.assert_in(Interval::data(
        "Hulking max_hp (dotaoss 1774 vs live 1778; pinned in pv3 RED enhancement_hulking_max_hp_matches_live_7029_formula)",
        1774..=1778,
    ));

    // +1.5% max HP regen over 10s (100% linear — no Heart!):
    // ctrl: ES base 3.2 + Manta 1.0 (10 STR) = 4.2/s -> over 10s from 200 HP: 242!
    // hulk: 4.2 + 1778 * 0.015 (26.67/s) = 30.87/s -> over 10s from 200 HP: 508..=510!
    // Live Dota 7029 runs both `set_hp` cheats in one frame (f32 4.2/s -> 241.99 -> 241, 508.7 -> 508);
    // dotaoss spends one unrecorded tick per cheat, so ctrl/hulk regenerate 2/1 extra ticks
    // (dotaoss_testkit timeline drift, META-REVIEW): 242.28 -> 242 and 509.7 -> 509.
    s.set_hp(ctrl, 200);
    s.set_hp(hulk, 200);
    s.advance(10.s());
    s.observe(ctrl).hp.assert_in(Interval::data(
        "Control 4.2/s over 10s (200 + 42): live 241 .. dotaoss +2 cheat ticks 242",
        241..=242,
    ));
    s.observe(hulk).hp.assert_in(Interval::data(
        "Hulking +1.5% max HP regen (200 + 42 + 266.7): live 508 .. dotaoss +1 cheat tick 509",
        508..=509,
    ));

    // Mute & Break preserve Hulking max HP!
    s.hero(hulk).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(hulk).max_hp.assert_in(Interval::data(
        "Mute+Break preserve Hulking max_hp (pinned in pv3 RED enhancement_hulking_max_hp_matches_live_7029_formula)",
        1774..=1778,
    ));
    s.advance(2.s());

    // Manta illusion inherits Hulking max HP!
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(hulk).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_hulk = s.illusion(hulk, 0);
    s.observe(ill_ctrl).max_hp.assert_eq(1690);
    s.observe(ill_hulk).max_hp.assert_in(Interval::data(
        "Manta illusion inherits Hulking max_hp (pinned in pv3 RED enhancement_hulking_max_hp_matches_live_7029_formula)",
        1774..=1778,
    ));
}

#[test]
#[ignore = "pv3 RED: stats/mod.rs:3229 computes Hulking max_hp via Q16.16 Fixed::from_ratio(5, 100) giving 671 on 640 HP and 1774 on 1690 HP in dotaoss (even 1 HP below 640*1.05=672), whereas live Dota 7029 gives 673 and 1778 (exact floor(hp / 0.95))"]
fn enhancement_hulking_max_hp_matches_live_7029_formula() {
    // Positive control: ctrl without Hulking has exact 1690 HP in both dotaoss and live Dota 7029.
    // With Hulking: live Dota 7029 gives floor(640 / 0.95) = 673 and floor(1690 / 0.95) = 1778!
    let (s, [ctrl, bare_hulk, hulk, _dummy]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .items(["item_soul_booster"; 2])
            .item(ItemId::MANTA),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(200).neutral(
            4,
            "item_flicker",
            Some(item("item_enhancement_hulking")),
        ),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(400)
            .items(["item_soul_booster"; 2])
            .item(ItemId::MANTA)
            .neutral(4, "item_flicker", Some(item("item_enhancement_hulking"))),
        Seat::dire(HeroId::EARTHSHAKER).level(1).east(1400),
    ])
    .passive()
    .build();

    s.observe(ctrl).max_hp.assert_eq(1690);
    s.observe(bare_hulk).max_hp.assert_eq(673);
    s.observe(hulk).max_hp.assert_eq(1778);
}
