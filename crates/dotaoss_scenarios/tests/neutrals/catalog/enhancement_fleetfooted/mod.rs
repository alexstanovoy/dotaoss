//! Comprehensive parity scenarios for Fleetfooted (`item_enhancement_fleetfooted`, Tier 4
//! neutral enchantment, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 4 (`50:00`, `global`, L1, craft cost `14` /
//! recraft `6` Madstone), `PASSIVE`, `movespeed = 115`. Does NOT stack with movement speed
//! bonuses from Boots, DOES stack with Wind Lace (`+20`) and `%` MS bonuses (e.g. Yasha `+6%`).

mod legacy_non_vscript;

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn enhancement_fleetfooted_115_ms_no_boots_stack_wind_lace_yasha_break_mute_and_manta() {
    // L1 Lion: base MS 290. With Fleetfooted (+115) + Tier 4 item_flicker (0 MS): 405 MS!
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(
            4,
            "item_flicker",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::TIDEHUNTER).east(1500),
    ])
    .passive()
    .build();

    // 1) Base 290 + 115 = 405 MS.
    s.observe(lion).move_speed.assert_eq(fx(405));

    // 2) Does NOT stack with Boots of Speed (+45) or Arcane Boots (+50): stays 405 MS!
    s.hero(lion).item("item_boots");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(405));

    s.hero(lion).item("item_arcane_boots");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(405));

    // 3) DOES stack with Wind Lace (+15 -> 420) and Yasha (+6% -> 420 * 1.06 = 445.2)!
    s.hero(lion).item("item_wind_lace");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(420));

    s.hero(lion).item("item_yasha");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_in(Interval::data(
        "(290 + 115 + 15) * 1.06 = 445.2",
        fx(444)..=fx(447),
    ));

    // 4) Break & Mute do NOT disable Fleetfooted MS!
    s.hero(lion).break_passives(3.s()).mute(3.s());
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_in(Interval::data(
        "Fleetfooted MS unchanged while Broken & Muted",
        fx(444)..=fx(447),
    ));

    // 5) Manta illusion inherits Fleetfooted +115 MS (+ Wind Lace +15 + Manta +6% = 445.2)!
    s.advance(3.1.s());
    s.hero(lion)
        .drop_item("item_yasha", dotaoss_testkit::arena_east(-40))
        .item("item_manta");
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(lion, 0);
    s.unit(illu0).stop();
    s.advance(100.ms());
    s.observe(illu0).move_speed.assert_in(Interval::data(
        "Manta illusion inherits Fleetfooted MS (445.2)",
        fx(444)..=fx(447),
    ));
}
