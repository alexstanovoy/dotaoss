//! Dota 7.42a (`build 7029`) parity tests for Stormcrafter (`item_stormcrafter`, T3 artifact).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::dire;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, item};

mod legacy_non_vscript;

#[test]
fn stormcrafter_periodic_timeline_max_targets_radius_aoe_octarine_and_banish() {
    // Stormcrafter (T3 artifact, passive, `cd = 6s`):
    // - Periodically zaps up to `max_targets = 2` visible enemies within `range = 700`
    //   (`affected_by_aoe_increase: 1` -> 740 w/ Chasm Stone) for `90` Magical damage
    //   (`by_item("item_stormcrafter")`) and `-40%` MS slow for `0.4s` (`modifier_item_stormcrafter_slow`).
    // - Does NOT fire or consume CD when no valid target is in range.
    // - Octarine Core cuts 6s CD by 20% -> 4.8s.
    // - Skips banished (OD Astral Imprisonment) enemies; BKB zapping verified in dedicated test below.
    let (mut s, [carrier, foe1, foe2, foe3, od]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral(
            3,
            "item_stormcrafter",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100) // Start out of 700u range!
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1250)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1400)
            .item(ItemId::HEART),
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(1)
            .east(200)
            .skills(&[(Ab::ASTRAL_IMPRISONMENT, 1)]),
    ])
    .passive()
    .build();

    // 1. Out of range for 2.0s -> 0 damage, CD stays ready!
    let m_idle = s.checkpoint();
    s.advance(2.s());
    s.observe_damage_since(m_idle, foe1)
        .by_item("item_stormcrafter")
        .assert_eq(0);

    // 2. Stage foe1 (east 900) & foe2 (east 1020) while carrier is at east(0) (> 700u away),
    //    then teleport carrier to east(400) so BOTH enter 700u on the exact same tick!
    //    Lion L1 MR = 26.425% -> 90 * 0.73575 = 66.22 (66..=67) per hit!
    s.hero(foe1).at(arena_east(900));
    s.hero(foe2).at(arena_east(1020));
    let m1 = s.checkpoint();
    s.hero(carrier).at(arena_east(400));
    s.advance(150.ms()); // Read 1: mid-beat inside 0.4s slow!
    s.observe_damage_since(m1, foe1)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Stormcrafter zap 1 on foe1 (90 * 0.73575 = 66.22)",
            65..=67,
        ));
    s.observe_damage_since(m1, foe2)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Stormcrafter zap 1 on foe2 (90 * 0.73575 = 66.22)",
            65..=67,
        ));
    s.observe(foe1)
        .has_effect(Ef::STORMCRAFTER_SLOW)
        .assert_true();
    // Lion 290 MS * (1 - 0.40) = 174 MS!
    s.observe(foe1).move_speed.assert_eq(Fixed::from_int(174));

    // Read 2 (+500ms, past 0.4s slow expiry): slow is gone, MS restored to 290!
    s.advance(500.ms());
    s.observe(foe1)
        .has_effect(Ef::STORMCRAFTER_SLOW)
        .assert_false();
    s.observe(foe1).move_speed.assert_eq(Fixed::from_int(290));

    // Read 3 (+3.0s, mid-CD): STILL only 1 zap so far (66..67)!
    s.advance(3.s());
    s.observe_damage_since(m1, foe1)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Stormcrafter mid-CD at +3.65s has not zapped a second time",
            65..=67,
        ));

    // Read 4 (+2.8s -> +6.45s total, past 6.0s CD): 2nd zap lands -> 2 * 66.22 = 132.4!
    s.advance(2800.ms());
    s.observe_damage_since(m1, foe1)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Stormcrafter 2nd zap at +6.45s totals 2 * 66.22 = 132.4",
            131..=134,
        ));

    // 3. Radius boundary 700u vs 725u: foe3 at 725u takes 0 without AoE bonus!
    s.hero(carrier).at(arena_east(0));
    s.hero(foe1).at(arena_east(1100));
    s.hero(foe2).at(arena_east(1250));
    s.hero(foe3).at(arena_east(725));
    let m_edge = s.checkpoint();
    s.advance(6500.ms());
    s.observe_damage_since(m_edge, foe3)
        .by_item("item_stormcrafter")
        .assert_eq(0);

    // 4. Octarine Core (-20% CD -> 4.8s): equip Octarine, zap foe3 at 500u, then wait 5.1s -> zaps again!
    s.hero(foe3).at(arena_east(1400));
    s.hero(carrier).item("item_octarine_core");
    s.advance(100.ms());
    s.hero(foe3).at(arena_east(500));
    s.advance(200.ms()); // First zap with Octarine Core starts 4.8s CD!
    let m_oct = s.checkpoint();
    s.advance(5100.ms());
    s.observe_damage_since(m_oct, foe3)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Octarine Core cuts Stormcrafter CD 6.0s -> 4.8s (zaps within 5.1s)",
            65..=67,
        ));

    // 5. Banish (OD Astral Imprisonment) on foe2 is skipped!
    s.hero(foe3).at(arena_east(1400));
    s.hero(foe2).at(arena_east(800));
    s.advance(5200.ms()); // Stormcrafter CD ready!
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe2)
        .until_cast();
    s.hero(carrier).at(arena_east(600)); // Move carrier within 200u of banished foe2!
    let m_ban = s.checkpoint();
    s.advance(600.ms());
    s.observe_damage_since(m_ban, foe2)
        .by_item("item_stormcrafter")
        .assert_eq(0);
}

#[test]
fn stormcrafter_aoe_increase_with_chasm_stone_at_spawn() {
    // Test Chasm Stone (+40 AoE -> 740u) equipped at spawn hitting foe at 725u!
    let (mut s, [_carrier, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_chasm_stone")
            .neutral(
                3,
                "item_stormcrafter",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(foe).at(arena_east(725));
    s.advance(200.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Chasm Stone (+40 AoE) widens Stormcrafter 700 -> 740u hitting 725u foe",
            65..=67,
        ));
}

#[test]
fn stormcrafter_zaps_bkb_enemies_through_debuff_immunity() {
    // Verified on live Dota 7.42a (`build 7029`): Stormcrafter zaps BKB'd enemies within 700u,
    // dealing 90 * 0.73575 * 0.40 = 26.5 (26..=27) Magical damage through BKB's 60% MR!
    let (mut s, [_carrier, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral(
            3,
            "item_stormcrafter",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.hero(foe).use_item("item_black_king_bar");
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(foe).at(arena_east(500));
    s.advance(400.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Stormcrafter zaps BKB enemy through 60% MR (90 * 0.73575 * 0.40 = 26.5)",
            26..=27,
        ));
}

/// Live Dota 7029: Stormcrafter does NOT proc while its carrier is invisible (Shadow Blade), and
/// resumes zapping as soon as invisibility breaks.
#[test]
fn stormcrafter_does_not_zap_while_carrier_is_invisible() {
    let (mut s, [carrier, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(Ab::EARTH_SPIKE, 1)
            .item("item_invis_sword")
            .neutral(
                3,
                "item_stormcrafter",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Carrier turns invisible BEFORE foe enters 700u range -> 0 damage over 2.5s!
    // Observe total damage on foe (so hidden-source inflictor redaction cannot mask a zap).
    s.hero(carrier).use_item("item_invis_sword").until_cast();
    s.advance(450.ms());
    s.observe(carrier).invisible.assert_true();
    let m_invis = s.checkpoint();
    s.hero(foe).at(arena_east(400));
    s.advance(2.5.s());
    s.observe(carrier).invisible.assert_true();
    s.observe_damage_since(m_invis, foe).total().assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::STORMCRAFTER_SLOW)
        .assert_false();

    // Control: casting Earth Spike away from foe breaks invisibility, letting Stormcrafter zap!
    let m_vis = s.checkpoint();
    s.hero(carrier)
        .cast_on(Ab::EARTH_SPIKE, arena_east(-300))
        .until_cast();
    s.advance(400.ms());
    s.observe(carrier).invisible.assert_false();
    s.observe_damage_since(m_vis, foe)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Control: visible carrier Stormcrafter zaps for 66",
            65..=67,
        ));
}

/// Live Dota 7029: Stormcrafter continues zapping while its carrier is Broken, Muted, or
/// Cycloned (Eul's), and scales with Kaya's +6% spell amplification (`90 * 1.06 * 0.73575 = 70`).
#[test]
fn stormcrafter_persists_under_break_mute_cyclone_and_scales_with_kaya() {
    let (mut s, [carrier, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .items(["item_kaya", "item_cyclone"])
            .neutral(
                3,
                "item_stormcrafter",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Under Break + Mute + Kaya (+6% spell amp): zaps for 90 * 1.06 * 0.73575 = 70.2 (69..=71)!
    s.hero(carrier).break_passives(3.s()).mute(3.s());
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(foe).at(arena_east(400));
    s.advance(300.ms());
    s.observe_damage_since(m1, foe)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Broken+Muted Stormcrafter + Kaya zaps for 70",
            69..=71,
        ));

    // 2. While Cycloned (Eul's) after 6s CD expires: still zaps for 70!
    s.hero(foe).at(arena_east(1100));
    s.advance(6.2.s());
    s.hero(carrier)
        .use_item_on("item_cyclone", carrier)
        .until_cast();
    s.observe(carrier).invulnerable.assert_true();
    let m2 = s.checkpoint();
    s.hero(foe).at(arena_east(400));
    s.advance(400.ms());
    s.observe_damage_since(m2, foe)
        .by_item("item_stormcrafter")
        .assert_in(Interval::data(
            "Cycloned Stormcrafter + Kaya still zaps for 70",
            69..=71,
        ));
}

/// Stormcrafter picks the two enemies it zaps anew each time: of four in reach, none is spared for
/// a minute.
#[test]
#[ignore = "pv3 RED: Stormcrafter zaps the same two enemies every time"]
fn stormcrafter_zaps_enemies_at_random() {
    let (mut s, [_sven, lion, lina, pudge, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(18)
            .neutral(3, "item_stormcrafter", None),
        dire(HeroId::LION, 300).items([ItemId::HEART; 2]),
        dire(HeroId::LINA, 450).items([ItemId::HEART; 2]),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 200)
            .items([ItemId::HEART; 2]),
        Seat::dire(HeroId::AXE)
            .offset(450, 200)
            .items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    let start = s.checkpoint();
    s.advance(62.s());
    for foe in [lion, lina, pudge, axe] {
        s.observe_damage_since(start, foe)
            .by_item("item_stormcrafter")
            .assert_gt(0);
    }
}
