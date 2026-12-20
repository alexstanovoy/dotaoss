//! Dota 7.42a (`build 7029`) parity tests for Stormcrafter (`item_stormcrafter`, T3 artifact).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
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
