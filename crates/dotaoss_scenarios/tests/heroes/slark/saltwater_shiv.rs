//! Section D: E — Saltwater Shiv (`slark_saltwater_shiv`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{fx, slark_passive_vs};

#[test]
fn saltwater_shiv_rank_sweep_mana_cd_ms_steal_stacking_dispel_blind_and_bkb() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 25 / 30 / 35 / 40, CD = 12 / 10.5 / 9 / 7.5s, duration = 12s,
    // ms_steal / regen_steal / health_rest_steal = 4 / 8 / 12 / 16.
    // Use toggle_auto + attack().until_hit_on() (attack-modifier orb!).
    for (rank, mana_cost, cd_ms, steal) in [
        (1u8, 25, 12_000u64, 4),
        (2, 30, 10_500, 8),
        (3, 35, 9_000, 12),
        (4, 40, 7_500, 16),
    ] {
        let (mut s, [slark, sven]) =
            slark_passive_vs(7, &[(Ab::SALTWATER_SHIV, rank)], HeroId::SVEN, 120);
        s.hero(slark).set_vitals(None, Some(200));
        s.advance(100.ms());

        s.hero(slark)
            .toggle_auto(Ab::SALTWATER_SHIV)
            .attack(sven)
            .until_hit_on(sven);
        s.hero(slark).hold();
        s.observe(slark).mana.assert_in(Interval::data(
            "Saltwater Shiv rank mana cost",
            (200 - mana_cost - 2)..=(200 - mana_cost + 3),
        ));
        s.observe(slark)
            .ability(Ab::SALTWATER_SHIV)
            .cooldown
            .assert_in(Interval::data(
                "Saltwater Shiv rank CD",
                Duration::from_millis(cd_ms - 500)..=Duration::from_millis(cd_ms + 100),
            ));
        s.observe(slark).move_speed.assert_eq(fx(300 + steal));
        s.observe(sven).move_speed.assert_eq(fx(325 - steal));
    }

    // 2. Manual + autocast stack independently (+16/-16 -> +32/-32), Basic dispel clears enemy debuff,
    //    missed attack under Tinker Laser blind does NOT apply debuff, BKB blocks Saltwater Shiv!
    let (mut s2, [slark2, sven2, tinker]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(7)
            .learn(Ab::SALTWATER_SHIV, 4),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::TINKER)
            .east(350)
            .level(7)
            .learn(Ab::LASER, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Manual cast (+16 / -16)!
    s2.hero(slark2).cast_on(Ab::SALTWATER_SHIV, sven2);
    s2.advance(0.6.s());
    s2.hero(slark2).hold();
    s2.observe(slark2).move_speed.assert_eq(fx(316));
    s2.observe(sven2).move_speed.assert_eq(fx(309));

    // After 7.5s CD, autocast attack stacks independently to +32 / -32!
    s2.advance(7.6.s());
    s2.hero(slark2)
        .toggle_auto(Ab::SALTWATER_SHIV)
        .attack(sven2)
        .until_hit_on(sven2);
    s2.hero(slark2).hold();
    s2.observe(slark2).move_speed.assert_eq(fx(332));
    s2.observe(sven2).move_speed.assert_eq(fx(293));

    // Basic dispel clears enemy debuff immediately -> Sven back to 325 MS!
    s2.hero(sven2).dispel(false, false);
    s2.advance(100.ms());
    s2.observe(sven2).move_speed.assert_eq(fx(325));

    // Missed attack under Tinker Laser 100% blind does NOT apply Saltwater Shiv debuff!
    s2.hero(slark2).refresh_hero(true, true);
    s2.hero(tinker).cast_on(Ab::LASER, slark2).until_cast();
    s2.advance(100.ms());
    s2.hero(slark2).attack(sven2);
    s2.advance(0.7.s());
    s2.hero(slark2).hold();
    s2.observe(sven2).move_speed.assert_eq(fx(325));
    s2.observe(sven2)
        .has_effect(Ef::SALTWATER_SHIV_DEBUFF)
        .assert_false();

    // Wait for blind to expire, activate BKB on Sven -> probe whether BKB blocks Saltwater Shiv debuff!
    s2.advance(4.6.s());
    s2.hero(slark2).refresh_hero(true, true);
    s2.hero(sven2).use_item("item_black_king_bar").until_cast();
    s2.advance(100.ms());
    s2.hero(slark2).attack(sven2).until_hit_on(sven2);
    s2.hero(slark2).hold();
    s2.observe(sven2).move_speed.assert_eq(fx(325));
}

/// Live Dota 7029: R4 Saltwater Shiv steals +16 flat HP/s regen and +16% health restoration per
/// hit, raising Slark's regen over 4 s while cutting the victim's Heart-boosted regen.
#[test]
fn saltwater_shiv_steals_hp_regen_and_health_restoration() {
    let (mut s, [slark, axe]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(10)
            .learn(Ab::SALTWATER_SHIV, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(10)
            .item(ItemId::HEART)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .passive()
    .build();

    // Measure 3 s of bare Slark regen first (visible to Gem -> no Barracuda).
    // L10 Slark + Heart: 1820 max HP -> ~45/s regen (~135 HP in 3 s).
    s.hero(slark).set_vitals(Some(400), None);
    let sl_bare0 = s.observe(slark).hp;
    s.advance(3.s());
    let sl_bare_gain = s.observe(slark).hp - sl_bare0;
    sl_bare_gain.assert_in(Interval::data(
        "Bare L10 Slark + Heart 3 s regen",
        125..=145,
    ));

    // Land 1 R4 Saltwater Shiv hit (+16 flat regen and +16% restoration amp -> (45 + 16) * 1.16 = ~70.8/s -> ~212 HP in 3 s).
    s.hero(slark).cast_on(Ab::SALTWATER_SHIV, axe);
    s.advance(0.6.s());
    s.hero(slark).hold();
    s.hero(slark).set_vitals(Some(400), None);
    s.hero(axe).set_vitals(Some(400), None);
    let sl_shiv0 = s.observe(slark).hp;
    let axe_shiv0 = s.observe(axe).hp;
    s.advance(3.s());
    (s.observe(slark).hp - sl_shiv0).assert_in(Interval::data(
        "1x R4 Saltwater Shiv boosts Slark 3 s regen (+16 flat, +16% amp -> ~212)",
        195..=230,
    ));
    // L10 Axe + Heart (~50/s bare) -> (50 - 16) * 0.84 = ~28.5/s -> ~85 HP in 3 s!
    (s.observe(axe).hp - axe_shiv0).assert_in(Interval::data(
        "1x R4 Saltwater Shiv cuts Axe 3 s regen (-16 flat, -16% amp -> ~85)",
        75..=105,
    ));
}
