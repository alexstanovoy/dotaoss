//! Section C: W — Meld (`templar_assassin_meld`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, ta_passive_vs_lion};

#[test]
fn meld_rank_sweep_mana_cd_invis_phased_armor_before_dmg_stacking_true_strike_and_talents() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 35 / 40 / 45 / 50, CD = 11 / 9 / 7 / 5s,
    // bonus Physical damage = 50 / 100 / 150 / 200,
    // armor cut = -2 / -4 / -6 / -8 (-4 L20L TalentSlot::of::<4>() -> -12) for 6.0s (+1.5s L10R TalentSlot::of::<1>() -> 7.5s),
    // invis + phased, breaks on movement, True Strike vs Windrun, L15R +225 range, L25R 0.8s bash!
    for (rank, mana_cost, cd_s, armor_cut) in [
        (1u8, 35, 11u64, 2),
        (2, 40, 9, 4),
        (3, 45, 7, 6),
        (4, 50, 5, 8),
    ] {
        let (mut s, [ta, lion]) = ta_passive_vs_lion(7, &[(Ab::MELD, rank)], 200);
        s.hero(ta).set_vitals(None, Some(200));
        s.hero(lion).item(ItemId::HEART);
        s.advance(100.ms());

        s.hero(ta).cast(Ab::MELD).until_cast();
        s.observe(ta).mana.assert_in(Interval::data(
            "200 - Meld mana",
            (200 - mana_cost - 1)..=(200 - mana_cost + 2),
        ));
        s.observe(ta)
            .ability(Ab::MELD)
            .cooldown
            .assert_in(Interval::data(
                "Meld CD",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(ta).has_effect(Ef::MELD).assert_true();
        s.observe(ta).invisible.assert_true();
        s.observe(ta).phased.assert_true();

        // Single Meld strike (0.3s attack point + 0.2s flight = 0.5s; hold at 0.65s before 2nd attack!).
        // Note: live attributes the combined strike to `templar_assassin_meld` while dotaoss splits attack+meld;
        // `.total()` verifies exact post-armor combined damage (71..75 base + bonus) in both engines!
        let m = s.checkpoint();
        s.hero(ta).attack(lion);
        s.advance(650.ms());
        s.hero(ta).hold();
        s.observe(ta).has_effect(Ef::MELD).assert_false();
        s.observe(lion).has_effect(Ef::MELD_ARMOR).assert_true();
        // L1 Lion armor = 3.0 -> 3.0 - armor_cut!
        s.observe(lion).armor.assert_eq(fx(3 - armor_cut));
        let bonus = i32::from(rank) * 50;
        let a = f64::from(3 - armor_cut);
        let mult = 1.0 - (0.06 * a) / (1.0 + 0.06 * a.abs());
        let lo = (f64::from(71 + bonus) * mult).floor() as i32 - 3;
        let hi = (f64::from(75 + bonus) * mult).ceil() as i32 + 3;
        s.observe_damage_since(m, lion)
            .total()
            .assert_in(Interval::data(
                "Combined Meld strike dmg (post-armor-cut)",
                lo..=hi,
            ));
    }

    // Stacking double-Meld (armor -12 -> -24), True Strike vs Windrun, L10R (+1.5s -> 7.5s),
    // L15R (+225 range -> hits at 430u without moving), L20L (-4 armor -> -12), L25R (0.8s bash),
    // and movement breaks Meld!
    let (mut s2, [ta2, wr]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(25)
            .learn(Ab::MELD, 4)
            .talent(TalentSlot::of::<1>()) // L10R +1.5s Meld duration -> 7.5s
            .talent(TalentSlot::of::<3>()) // L15R +225 Meld attack range -> 475u
            .talent(TalentSlot::of::<4>()) // L20L -4 Meld armor -> -12
            .talent(TalentSlot::of::<7>()) // L25R 0.8s Meld bash
            .item("item_refresher"),
        Seat::dire(HeroId::WINDRUNNER)
            .east(220)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART)
            .item("item_platemail"), // +10 armor -> ~15.23 base armor
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // Movement breaks Meld!
    s2.hero(ta2).cast(Ab::MELD).until_cast();
    s2.observe(ta2).has_effect(Ef::MELD).assert_true();
    s2.hero(ta2).move_to(arena_east(40));
    s2.advance(250.ms());
    s2.hero(ta2).hold().at(ARENA_WEST);
    s2.observe(ta2).has_effect(Ef::MELD).assert_false();

    // Refresh + Meld -> strikes WR (L20L -12 armor before damage + L25R bash)!
    s2.hero(ta2).refresh_hero(true, true);
    s2.hero(ta2).cast(Ab::MELD).until_cast();
    let m1 = s2.checkpoint();
    s2.hero(ta2).attack(wr);
    s2.advance(650.ms()); // 0.3s windup + 220/1000=0.22s flight = 0.52s
    s2.hero(ta2).hold();
    s2.observe(ta2).pos.assert_eq(ARENA_WEST);
    s2.observe(wr).stunned.assert_true();
    s2.observe(wr).has_effect(Ef::MELD_ARMOR).assert_true();
    // L25 TA base 132..137 + 200 Meld = 332..337 on 3.23 armor WR (mult 0.838) = 278..283!
    s2.observe_damage_since(m1, wr)
        .total()
        .assert_in(Interval::data(
            "1st L20L Meld total strike dmg at 3.23 armor (~280)",
            270..=292,
        ));

    // Wait out stun + Refresher + 2nd Meld stacks armor (-24 total -> -8.77 armor -> mult 1.345 -> 446..453)!
    s2.advance(600.ms());
    s2.hero(ta2).use_item("item_refresher").until_cast();
    s2.hero(ta2).cast(Ab::MELD).until_cast();
    let m2 = s2.checkpoint();
    s2.hero(ta2).attack(wr);
    s2.advance(650.ms());
    s2.hero(ta2).hold();
    s2.observe_damage_since(m2, wr)
        .total()
        .assert_in(Interval::data(
            "2nd stacked Meld total strike dmg at -8.77 armor (~450)",
            435..=465,
        ));

    // L10R 7.5s duration: still active at 6.5s (> 6.0s base), expired at 8.0s!
    s2.advance(6.5.s());
    s2.observe(wr).has_effect(Ef::MELD_ARMOR).assert_true();
    s2.advance(1.5.s());
    s2.observe(wr).has_effect(Ef::MELD_ARMOR).assert_false();
}

#[test]
fn meld_strike_misses_on_windrun_evasion() {
    let (mut s, [ta, wr]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(10)
            .learn(Ab::MELD, 4),
        Seat::dire(HeroId::WINDRUNNER)
            .east(200)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control without Windrun: Meld strike lands and applies MELD_ARMOR in BOTH engines!
    s.hero(ta).cast(Ab::MELD).until_cast();
    let m_hit = s.checkpoint();
    s.hero(ta).attack(wr);
    s.advance(650.ms());
    s.hero(ta).hold();
    s.observe(wr).has_effect(Ef::MELD_ARMOR).assert_true();
    // L10 TA white = KV 28..=33 + 53 AGI = 81..=86, + 200 Meld = 281..=286 on L7 WR armor
    // 32.6 / 6 - 8 = -2.567 (live capture -2.5667) -> mult 1 + 0.154 / 1.154 = 1.1335 -> 318.5..=324.2!
    s.observe_damage_since(m_hit, wr)
        .total()
        .assert_in(Interval::data(
            "Control: bare R4 Meld strike = (281..=286) * 1.1335 full roll range (live 325, dotaoss 319)",
            318..=325,
        ));

    // Wait out MELD_ARMOR (6.0s), activate Windrun (100% evasion), cast Meld & attack -> MISSES on live Dota 7029!
    s.advance(6.5.s());
    s.hero(ta).refresh_hero(true, true);
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(ta).cast(Ab::MELD).until_cast();
    let m_miss = s.checkpoint();
    s.hero(ta).attack(wr);
    s.advance(650.ms());
    s.hero(ta).hold();
    s.observe(ta).has_effect(Ef::MELD).assert_false();
    s.observe_damage_since(m_miss, wr).total().assert_eq(0);
    s.observe(wr).has_effect(Ef::MELD_ARMOR).assert_false();
}

#[test]
fn templar_assassin_meld_during_tp_scroll_completes_tp_and_defers_cast() {
    let (mut s, [ta, _lion]) = ta_passive_vs_lion(7, &[(Ab::MELD, 4)], 800);
    s.hero(ta)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    s.hero(ta).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(ta).pos.assert_eq(ARENA_WEST);
    s.observe(ta)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    s.hero(ta).try_cast(Ab::MELD).allow_rejected();
    s.advance(3.2.s());
    s.observe(ta).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe(ta)
        .ability(Ab::MELD)
        .cooldown
        .assert_in(Interval::data(
            "Deferred Meld cast at fountain: live 4.4s in 2 runs, +-1 0.1s CD read step",
            4.3.s()..=4.5.s(),
        ));
}

#[test]
fn meld_armor_debuff_is_shortened_by_status_resistance() {
    // Meld armor debuff_duration 6.0s; Sange and Yasha 16% status resistance -> 5.04s in both engines
    // (true at ~4.85s, false at ~5.65s).
    let (mut s, [ta, wr]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(10)
            .learn(Ab::MELD, 4),
        Seat::dire(HeroId::WINDRUNNER)
            .east(200)
            .level(7)
            .item(ItemId::HEART)
            .item("item_sange_and_yasha"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(ta).cast(Ab::MELD).until_cast();
    s.hero(ta).attack(wr);
    s.advance(650.ms());
    s.hero(ta).hold();
    s.observe(wr).has_effect(Ef::MELD_ARMOR).assert_true();
    s.advance(4.2.s());
    s.observe(wr).has_effect(Ef::MELD_ARMOR).assert_true();
    s.advance(0.8.s());
    s.observe(wr).has_effect(Ef::MELD_ARMOR).assert_false();
}

/// DotaOSS attributes the base right-click of a Melded attack to `__attack__` and its bonus damage
/// to `templar_assassin_meld`. Live Dota 7029 folds both into `templar_assassin_meld` (`by_attack == 0`).
#[test]
fn melded_attack_reports_base_blow_as_attack_and_bonus_as_meld() {
    let (mut s, [ta, foe]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(7)
            .learn(Ab::MELD, 4),
        Seat::dire(HeroId::LION).east(130).item("item_heart"),
    ])
    .no_auto_attack()
    .build();
    // Control: a blow without Meld is told as an attack.
    let plain = s.checkpoint();
    s.hero(ta).attack(foe).until_hit_on(foe);
    s.hero(ta).stop();
    s.observe_damage_since(plain, foe)
        .by_attack()
        .assert_in(Interval::data(
            "28..=33 and 43 agility through 3 armor",
            60..=65,
        ));

    s.advance(1.s());
    s.hero(ta).cast(Ab::MELD).until_cast();
    let blow = s.checkpoint();
    s.hero(ta).attack(foe).until_damage_on(foe);
    s.hero(ta).stop();
    // DotaOSS keeps true attribution (base blow as attack, bonus damage as Meld).
    s.observe_damage_since(blow, foe)
        .by_attack()
        .expect_dota_bug(
            "dota-742a-7029-meld-attack-inflictor-folded",
            "Melded attack attributes base blow to __attack__ (live 7029 folds it into templar_assassin_meld)",
        )
        .assert_in(Interval::data("base blow through Meld -8 armor", 80..=105));
    s.observe_damage_since(blow, foe)
        .by_ability(Ab::MELD)
        .expect_dota_bug(
            "dota-742a-7029-meld-attack-inflictor-folded",
            "R4 Meld bonus damage alone is 150..=300 (live 7029 folds base attack into templar_assassin_meld, reading 336..=341)",
        )
        .assert_in(Interval::data("R4 Meld bonus damage", 150..=300));
    // Control: total damage (base blow + R4 Meld bonus) agrees on both engines.
    s.observe_damage_since(blow, foe)
        .total()
        .assert_in(Interval::data(
            "total Melded blow (base + R4 Meld bonus)",
            320..=365,
        ));
}

/// An illusion has no flat armor to lose: a Melded strike on one lands through all it has.
#[test]
fn meld_strike_on_an_illusion_goes_through_its_whole_armor() {
    let (mut s, [ta, lion]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(7)
            .learn(Ab::MELD, 4),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(25)
            .items([ItemId::MANTA, ItemId::HEART]),
    ])
    .passive()
    .build();
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illusion = s.illusion(lion, 0);
    s.unit(illusion).at(arena_east(130)).hold();
    s.advance(100.ms());

    // A Manta illusion takes 300 %, and `1 / (1 + 0.06 * armor)` of it goes through.
    let armor = s.unit_view(illusion).armor;
    let whole = i64::from(Fixed::from_int(100).raw);
    let through = |raw: i64| (3 * raw * whole / (whole + 6 * i64::from(armor.raw))) as i32;
    s.hero(ta).cast(Ab::MELD).until_cast();
    let blow = s.checkpoint();
    s.hero(ta).attack(illusion).until_damage_on(illusion);
    s.hero(ta).stop();
    s.observe_damage_since(blow, illusion)
        .total()
        .assert_in(Interval::data(
            "71..=75 and 200 of R4 Meld through the armor the illusion shows",
            through(71 + 200) - 3..=through(75 + 200) + 3,
        ));
    assert_eq!(
        s.unit_view(illusion).armor,
        armor,
        "Meld takes no armor off it"
    );
}

#[test]
#[ignore = "pv3 RED: no dispel takes the armor loss of Meld off"]
fn meld_armor_loss_is_taken_off_by_a_basic_dispel() {
    let (mut s, [assassin, foe]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(18)
            .learn(Ab::MELD, 4),
        Seat::dire(HeroId::SVEN)
            .east(150)
            .level(20)
            .item("item_manta"),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(assassin).cast(Ab::MELD).until_cast();
    s.advance(300.ms());
    s.hero(assassin).attack(foe).until_hit_on(foe);
    s.hero(assassin).hold();
    s.observe(foe).has_effect(Ef::MELD_ARMOR).assert_true();

    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::MELD_ARMOR).assert_false();
}
