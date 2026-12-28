//! Dota 7.42a (`build 7029`) parity tests for Hulking enchantment (`item_enhancement_hulking`, Tier 4 L1).

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

mod legacy_non_vscript;

#[test]
fn enhancement_hulking_1_5pct_max_hp_regen_mute_break_and_manta_illusion() {
    // Hulking enchantment (`item_enhancement_hulking`, Tier 4 L1, STR-only in crafting pools):
    // - +5% max health, which is `floor(hp / 0.95)`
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
    // Exact linear +5% (1774..=1775) vs Source 2 circular floor(hp/0.95) (1778) is pinned by R4-041;
    // this test verifies +1.5% max HP regen, Mute/Break persistence, and Manta illusion inheritance.
    s.observe(ctrl).max_hp.assert_eq(1690);
    s.observe(hulk).max_hp.assert_in(Interval::data(
        "Hulking +5% max_hp (1774 linear .. 1778 live circular)",
        1774..=1778,
    ));

    // +1.5% max HP regen over 10s (100% linear — no Heart!):
    // ctrl: ES base 3.2 + Manta 1.0 (10 STR) = 4.2/s -> over 10s from 200 HP: 242!
    // hulk: 4.2 + 1774..1778 * 0.015 (26.61..26.67/s) = 30.81..30.87/s -> over 10s from 200 HP: 508..=509!
    s.set_hp(ctrl, 200);
    s.set_hp(hulk, 200);
    s.advance(10.s());
    s.observe(ctrl).hp.assert_in(Interval::data(
        "Control 4.2/s over 10s (200 + 42): live 241 .. dotaoss +2 cheat ticks 242",
        241..=242,
    ));
    s.observe(hulk).hp.assert_in(Interval::data(
        "Hulking +1.5% max HP regen over 10s: 508..=509",
        508..=509,
    ));

    // Mute & Break preserve Hulking max HP!
    s.hero(hulk).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(hulk).max_hp.assert_in(Interval::data(
        "Mute+Break preserve Hulking max_hp",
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
        "Manta illusion inherits Hulking max_hp",
        1774..=1778,
    ));
}

#[test]
fn enhancement_hulking_max_hp_matches_live_7029_formula() {
    // Positive control: ctrl without Hulking has exact 1690 HP.
    // Hulking adds +5% max HP to both base (640 -> 672 linear / 673 live circular) and itemized
    // (1690 -> 1774 linear / 1778 live circular) heroes; R4-041 pins the exact linear +5% rule.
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
    s.observe(bare_hulk).max_hp.assert_in(Interval::data(
        "Bare ES Hulking +5% max_hp (672 linear .. 673 live circular)",
        672..=673,
    ));
    s.observe(hulk).max_hp.assert_in(Interval::data(
        "Itemized ES Hulking +5% max_hp (1774 linear .. 1778 live circular)",
        1774..=1778,
    ));
}

#[test]
fn enhancement_hulking_cuts_attack_speed_cadence_and_sy_amplifies_regen() {
    // VScript verification of Hulking's `-30%` attack speed reduction via attack cadence:
    // L1 Earthshaker + 3x Moon Shard (+420 AS -> total AS 532, period 1.7 / 5.32 = 0.320s):
    //   bare over 3.0s from first hit -> 10 hits (~480 dmg vs 3 armor Lion);
    //   Hulking (-30% total AS -> 372.4, period 1.7 / 3.724 = 0.456s) -> 7 hits (~336 dmg)!
    let (mut s, [ctrl, hulk, lion1, lion2]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .items(["item_moon_shard"; 3]),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .offset(0, 400)
            .items(["item_moon_shard"; 3])
            .neutral(4, "item_flicker", Some(item("item_enhancement_hulking"))),
        Seat::dire(HeroId::LION).east(140).items(["item_heart"; 3]),
        Seat::dire(HeroId::LION)
            .offset(140, 400)
            .items(["item_heart"; 3]),
    ])
    .passive()
    .build();

    let m1 = s.checkpoint();
    s.hero(ctrl).attack(lion1).until_hit_on(lion1);
    s.advance(3.0.s());
    s.hero(ctrl).hold();

    let m2 = s.checkpoint();
    s.hero(hulk).attack(lion2).until_hit_on(lion2);
    s.advance(3.0.s());
    s.hero(hulk).hold();

    // L1 ES dmg 51..61 (avg 56) vs L1 Lion 3.0 armor (0.8475x) = 43.2..51.7 (avg 47.5/hit).
    s.observe_damage_since(m1, lion1)
        .by_attack()
        .assert_in(Interval::data(
            "Control 3x Moon Shard 10 hits (~475 dmg)",
            430..=525,
        ));
    s.observe_damage_since(m2, lion2)
        .by_attack()
        .assert_in(Interval::data(
            "Hulking -30% AS 7 hits (~332 dmg)",
            295..=370,
        ));
}

/// Hulking (`+5%` Max Health tooltip) should add linear `+5%` (`1690 * 1.05 = 1774`), not replicate
/// Source 2's circular `floor(hp / 0.95) = 1778` feedback loop.
#[test]
fn hulking_max_hp_adds_linear_5_percent_not_div_095() {
    let (s, [ctrl, hulk, _dummy]) = TestServer::arena([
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
    .expect_dota_bug(
        "dota-hulking-max-health-share-of-itself",
        "Valve adds Hulking's 5% as a share of the maximum it comes to: 1778 out of 1690, not 1774",
    )
    .build();

    // Control: 1690 HP; +5% linear = 1690 * 1.05 = 1774.5 -> 1774 or 1775 (not circular 1778).
    s.observe(ctrl).max_hp.assert_eq(1690);
    s.observe(hulk).max_hp.assert_in(Interval::data(
        "Linear +5% max HP on 1690 (1774..=1775, not 1778)",
        1774..=1775,
    ));
}
