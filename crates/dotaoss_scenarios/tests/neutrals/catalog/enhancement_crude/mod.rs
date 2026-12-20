//! Dota 7.42a (`build 7029`) parity tests for Crude enchantment (`item_enhancement_crude`, T2 L1 / T3 L2).

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

mod legacy_non_vscript;

#[test]
fn enhancement_crude_t2_and_t3_int_penalty_restoration_amp_and_bat_reduction() {
    // Crude enchantment (`item_enhancement_crude`, STR-only in crafting pools):
    // - L1 (Tier 2): +10% health restoration amp, -7% BAT, -9% intelligence!
    // - L2 (Tier 3): +15% health restoration amp, -12% BAT, -9% intelligence!
    // Paired with 0-passive-stat carrier artifacts (`item_brick` for T2, `item_idol_of_screeauk` for T3).
    let (mut s, [ctrl, crude_t2, crude_t3]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_mystic_staff") // 19 base + 25 = 44 INT (max_mana = 603)
            .item("item_ring_of_tarrasque") // +12 flat HP regen
            .item("item_pipe"), // +14 flat HP regen
        Seat::rad(HeroId::LION)
            .level(1)
            .east(150)
            .item("item_mystic_staff")
            .item("item_ring_of_tarrasque")
            .item("item_pipe")
            .neutral(2, "item_brick", Some(item("item_enhancement_crude"))),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_mystic_staff")
            .item("item_ring_of_tarrasque")
            .item("item_pipe")
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_crude")),
            ),
    ])
    .passive()
    .build();

    // 1. -9% intelligence penalty (same -9% at both T2 L1 and T3 L2!):
    //    Lion L1 (19 INT) + Mystic Staff (25 INT) = 44 INT -> -9% = floor(44 * 0.91) = 40 INT (-4 INT):
    //    max_mana drops by 4 * 12 = 48 (603 -> 555), INT hero attack_damage drops by 4 (76 -> 72)!
    s.observe(ctrl).max_mana.assert_eq(603);
    s.observe(ctrl).attack_damage.assert_eq(76);
    s.observe(crude_t2).max_mana.assert_eq(555);
    s.observe(crude_t2).attack_damage.assert_eq(72);
    s.observe(crude_t3).max_mana.assert_eq(555);
    s.observe(crude_t3).attack_damage.assert_eq(72);

    // 2. Health restoration amp (+10% T2, +15% T3) on linear flat HP regen over 10s:
    //    Lion L1 base 2.3 + Ring of Tarrasque 12.0 + Pipe 14.0 = 28.3/s (max_hp = 560)!
    //    Over 10s from 100 HP:
    //      ctrl:     100 + 283.0 = 383
    //      crude_t2: 100 + 283.0 * 1.10 = 411.3 -> 411..=412
    //      crude_t3: 100 + 283.0 * 1.15 = 425.45 -> 425..=426!
    //    Live Dota 7029 runs the three `set_hp` cheats in one frame and reads exact f32 regen
    //    (28.3 -> 382.99 -> 382, 411.29 -> 411, 425.45 -> 425). dotaoss spends one tick per cheat that
    //    the export does not record, so the 1st/2nd/3rd hero set regenerates 3/2/1 extra ticks
    //    (dotaoss_testkit timeline drift, META-REVIEW): +2.83 -> 385, +2.08 -> 413, +1.08 -> 426.
    s.set_hp(ctrl, 100);
    s.set_hp(crude_t2, 100);
    s.set_hp(crude_t3, 100);
    s.advance(10.s());
    s.observe(ctrl).hp.assert_in(Interval::data(
        "Control 28.3/s over 10s: live 382 .. dotaoss +3 cheat ticks 385",
        382..=385,
    ));
    s.observe(crude_t2).hp.assert_in(Interval::data(
        "Crude L1 (T2) +10% amp (100 + 311.3): live 411 .. dotaoss +2 cheat ticks 413",
        411..=413,
    ));
    s.observe(crude_t3).hp.assert_in(Interval::data(
        "Crude L2 (T3) +15% amp (100 + 325.45): live 425 .. dotaoss +1 cheat tick 426",
        425..=426,
    ));

    // 3. Mute & Break preserve Crude's -9% INT penalty!
    s.hero(crude_t3).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(crude_t3).max_mana.assert_eq(555);
}

#[test]
fn enhancement_crude_t2_and_t3_bat_reduction_speeds_attack_cadence() {
    // Lion L1: BAT = 1.70s, base AS = 115, AGI = 18.
    // With Diffusal Blade (+15 AGI, burns exact 40 mana per attack hit) -> total AS = 148:
    //   ctrl     (BAT 1.700s): 1.1486s/hit -> 12.30s after 1st hit = 11 hits (-440 mana -> ~572)
    //   crude_t2 (BAT 1.581s): 1.0682s/hit -> 12.30s after 1st hit = 12 hits (-480 mana -> ~532)
    //   crude_t3 (BAT 1.496s): 1.0108s/hit -> 12.30s after 1st hit = 13 hits (-520 mana -> ~492)!
    // Every boundary is >= 5 ticks clear under both continuous time and 30 Hz quantization.
    let (mut s, [ctrl, crude_t2, crude_t3, target]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::DIFFUSAL_BLADE),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(150)
            .item(ItemId::DIFFUSAL_BLADE)
            .neutral(2, "item_brick", Some(item("item_enhancement_crude"))),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(300)
            .item(ItemId::DIFFUSAL_BLADE)
            .neutral(
                3,
                "item_idol_of_screeauk",
                Some(item("item_enhancement_crude")),
            ),
        Seat::dire(HeroId::LION).level(1).east(500).items([
            ItemId::HEART,
            ItemId::HEART,
            ItemId::HEART,
            ItemId::SOUL_BOOSTER,
            ItemId::SOUL_BOOSTER,
        ]),
    ])
    .passive()
    .build();

    // Control (BAT 1.700s): 11 hits in 12.30s after 1st hit -> 1000 - 440 + ~12.2 regen = ~572.
    s.set_hp(target, 3000);
    s.set_mana(target, 1000);
    s.hero(ctrl).attack(target).until_hit();
    s.advance(12_300.ms());
    s.observe(target).mana.assert_in(Interval::data(
        "Control Lion BAT 1.70s at 148 AS lands 11 Diffusal hits (-440 mana + ~12.2 regen)",
        570..=575,
    ));
    s.hero(ctrl).stop().hold();
    s.advance(800.ms());

    // Crude L1 (T2, -7% BAT -> 1.581s): 12 hits in 12.30s -> 1000 - 480 + ~12.2 = ~532.
    s.set_hp(target, 3000);
    s.set_mana(target, 1000);
    s.hero(crude_t2).attack(target).until_hit();
    s.advance(12_300.ms());
    s.observe(target).mana.assert_in(Interval::data(
        "Crude L1 (T2) -7% BAT at 148 AS lands 12 Diffusal hits (-480 mana + ~12.2 regen)",
        530..=535,
    ));
    s.hero(crude_t2).stop().hold();
    s.advance(800.ms());

    // Crude L2 (T3, -12% BAT -> 1.496s): 13 hits in 12.30s -> 1000 - 520 + ~12.2 = ~492.
    s.set_hp(target, 3000);
    s.set_mana(target, 1000);
    s.hero(crude_t3).attack(target).until_hit();
    s.advance(12_300.ms());
    s.observe(target).mana.assert_in(Interval::data(
        "Crude L2 (T3) -12% BAT at 148 AS lands 13 Diffusal hits (-520 mana + ~12.2 regen)",
        490..=495,
    ));
    s.hero(crude_t3).stop().hold();
}
