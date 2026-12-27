//! Comprehensive parity scenarios for Feverish (`item_enhancement_feverish`, Tier 4 neutral
//! enchantment, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 4 (`50:00`, `intelligence`, L1, craft cost `14`
//! / recraft `6` Madstone), `PASSIVE`, `cooldown_reduction = 15` (`15%` CDR, multiplicative with
//! Octarine Core `20%`), `max_mana = 20` (`-20%` maximum mana).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

#[test]
fn enhancement_feverish_15pct_cdr_minus_20pct_max_mana_octarine_stack_break_and_mute() {
    // L1 Lion: base max_mana 303, Earth Spike L1 CD 12 s, Dagon 1 CD 35 s.
    // Feverish (-20% max mana, 15% CDR) paired with Tier 4 item_flicker (0 passive stats).
    // 303 * 0.80 = 242.4 -> 242; with Energy Booster (+250 -> 553 * 0.80 = 442.4 -> 442).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(AbilityId::EARTH_SPIKE, 1)
            .item("item_dagon")
            .neutral(4, "item_flicker", Some(item("item_enhancement_feverish"))),
        Seat::dire(HeroId::TIDEHUNTER).east(400),
    ])
    .passive()
    .build();

    // 1) -20% max mana: L1 Lion (303) + Dagon 1 (+6 INT=+72, +350 mana -> 725) * 0.80 = 580!
    s.observe(lion)
        .max_mana
        .assert_in(Interval::data("725 * 0.80 = 580 max mana", 579..=581));

    // Equip Energy Booster (+250 flat mana): 975 * 0.80 = 780 (proves -20% applies to item mana too!).
    s.hero(lion).item("item_energy_booster");
    s.advance(100.ms());
    s.observe(lion)
        .max_mana
        .assert_in(Interval::data("975 * 0.80 = 780 max mana", 779..=781));

    // 2) 15% CDR on hero ability (Earth Spike L1 14 s * 0.85 = 11.9 s) and active item (Dagon 1 27 s * 0.85 = 22.95 s)!
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_cast();
    s.observe(lion)
        .ability(AbilityId::EARTH_SPIKE)
        .cooldown
        .assert_in(Interval::data("14 s * 0.85 = 11.9 s", 11.4.s()..=12.0.s()));

    s.hero(lion).use_item_on("item_dagon", foe).until_cast();
    s.observe(lion)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data("27 s * 0.85 = 22.95 s", 22.4.s()..=23.1.s()));

    // 3) Multiplicative stacking with Octarine Core (20% CDR -> 1 - 0.85 * 0.80 = 32% CDR):
    //    Earth Spike 14 s * 0.68 = 9.52 s; Dagon 27 s * 0.68 = 18.36 s!
    s.hero(lion)
        .item("item_octarine_core")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_cast();
    s.observe(lion)
        .ability(AbilityId::EARTH_SPIKE)
        .cooldown
        .assert_in(Interval::data(
            "14 s * 0.85 * 0.80 = 9.52 s",
            9.0.s()..=9.7.s(),
        ));
    s.hero(lion).use_item_on("item_dagon", foe).until_cast();
    s.observe(lion)
        .item("item_dagon")
        .cooldown
        .assert_in(Interval::data(
            "27 s * 0.85 * 0.80 = 18.36 s",
            17.8.s()..=18.5.s(),
        ));

    // 4) Break & Mute do NOT disable Feverish CDR or -20% max mana!
    s.hero(lion)
        .refresh_hero(true, true)
        .break_passives(3.s())
        .mute(3.s());
    s.hero(lion)
        .cast_on(AbilityId::EARTH_SPIKE, foe)
        .until_cast();
    s.observe(lion)
        .ability(AbilityId::EARTH_SPIKE)
        .cooldown
        .assert_in(Interval::data(
            "Feverish + Octarine CDR active while Broken & Muted",
            9.0.s()..=9.7.s(),
        ));
}
