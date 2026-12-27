//! Section B: Q — Crystal Nova (`crystal_maiden_crystal_nova`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{cm_passive_vs_sven, fx};

#[test]
fn crystal_nova_rank_sweep_mana_cd_damage_slow_and_duration() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 115 / 135 / 155 / 175, CD = 11 / 10 / 9 / 8s, cast_point = 0.3s, range = 700,
    // radius = 425, Magical dmg = 110 / 160 / 210 / 260, MS slow = -20/-30/-40/-50%,
    // AS slow = -30/-45/-60/-75, duration = 4.0s.
    // L1 Sven: base MS 325, 16 INT -> MR = 1 - 0.75*(1 - 0.016) = 26.2% (mult 0.738).
    for (rank, mana_cost, cd_s, raw_dmg, ms_slow_pct) in [
        (1u8, 115, 11u64, 110, 20),
        (2, 135, 10, 160, 30),
        (3, 155, 9, 210, 40),
        (4, 175, 8, 260, 50),
    ] {
        let (mut s, [cm, sven]) = cm_passive_vs_sven(7, &[(Ab::CRYSTAL_NOVA, rank)], 700);
        s.hero(cm).set_vitals(None, Some(300));
        s.hero(sven).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(cm)
            .cast_on(Ab::CRYSTAL_NOVA, arena_east(700))
            .until_cast();
        s.observe(cm).pos.assert_eq(ARENA_WEST);
        s.observe(cm).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.3s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(cm)
            .ability(Ab::CRYSTAL_NOVA)
            .cooldown
            .assert_in(Interval::data(
                "Crystal Nova CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        let exp_dmg = (raw_dmg * 73 + 50) / 100;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::CRYSTAL_NOVA)
            .assert_in(Interval::data(
                "Crystal Nova post-MR (27%) Magical",
                (exp_dmg - 1)..=(exp_dmg + 1),
            ));
        s.observe(sven).has_effect(Ef::CRYSTAL_NOVA).assert_true();
        s.observe(sven).move_speed.assert_ratio(
            325 * (100 - ms_slow_pct),
            100,
            "Sven slowed by Crystal Nova",
        );

        // Duration = 4.0s: active at 3.6s, gone at 4.3s!
        s.advance(3.6.s());
        s.observe(sven).has_effect(Ef::CRYSTAL_NOVA).assert_true();
        s.advance(0.7.s());
        s.observe(sven).has_effect(Ef::CRYSTAL_NOVA).assert_false();
        s.observe(sven).move_speed.assert_eq(fx(325));
    }
}

#[test]
fn crystal_nova_aoe_gleipnir_l15l_cd_l25l_damage_kaya_bkb_and_dispel() {
    // Bare radius 425 (+24 hero hull = 449): inside at 430, outside at 470.
    // Gleipnir (+60 AoE -> 485 + 24 = 509): now hits 470!
    // L15L TalentSlot::of::<2>(): -4.5s CD (8.0 -> 3.5s).
    // L25L TalentSlot::of::<6>(): +300 damage (260 -> 560).
    let (mut s, [cm, inside, outside]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(25)
            .learn(Ab::CRYSTAL_NOVA, 4),
        Seat::dire(HeroId::SVEN).east(430).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).offset(0, 470).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Bare AoE at ARENA_WEST: hits `inside` (430u), misses `outside` (470u north).
    let m1 = s.checkpoint();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.observe(inside).has_effect(Ef::CRYSTAL_NOVA).assert_true();
    s.observe_damage_since(m1, inside)
        .by_ability(Ab::CRYSTAL_NOVA)
        .assert_in(Interval::data(
            "R4 Nova on L1 Sven (27% MR) = 190",
            189..=191,
        ));
    s.observe(outside)
        .has_effect(Ef::CRYSTAL_NOVA)
        .assert_false();
    s.observe_damage_since(m1, outside)
        .by_ability(Ab::CRYSTAL_NOVA)
        .assert_eq(0);

    // Basic dispel removes Crystal Nova slow cleanly.
    s.hero(inside).dispel(false, false);
    s.advance(100.ms());
    s.observe(inside)
        .has_effect(Ef::CRYSTAL_NOVA)
        .assert_false();

    // Gleipnir (+60 AoE) + L15L (-4.5s CD -> 3.5s) + L25L (+300 -> 560 dmg) + Kaya (+6% -> 593.6):
    // Now hits `outside` (470u, L1 Pudge 27% MR: 593.6 * 0.73 = 433..434)!
    s.hero(cm)
        .item("item_gungir")
        .item("item_kaya")
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.observe(cm)
        .ability(Ab::CRYSTAL_NOVA)
        .cooldown
        .assert_in(Interval::data(
            "L15L Crystal Nova R4 CD = 3.5s",
            3.3.s()..=3.6.s(),
        ));
    s.observe(outside)
        .has_effect(Ef::CRYSTAL_NOVA)
        .assert_true();
    s.observe_damage_since(m2, outside)
        .by_ability(Ab::CRYSTAL_NOVA)
        .assert_in(Interval::data("560 * 1.06 * 0.73 = 434", 433..=435));

    // BKB on `inside`: takes 60%-MR-mitigated Magical damage (593.6 * 0.73 * 0.40 = 173..174), NOT slowed!
    s.hero(inside)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.hero(inside).use_item("item_black_king_bar").until_cast();
    s.hero(cm).refresh_hero(true, true);
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST)
        .until_cast();
    s.observe(inside).move_speed.assert_eq(fx(325));
    s.observe_damage_since(m3, inside)
        .by_ability(Ab::CRYSTAL_NOVA)
        .assert_in(Interval::data("560 * 1.06 * 0.73 * 0.40 = 174", 172..=176));
}
