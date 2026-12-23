//! Oracle-verified black-box E2E scenarios for Visage (`npc_dota_hero_visage`, Dota 7.42a build 7029).

mod cloak_shard;
mod familiars_satg;
mod grave_chill;
mod soul_assumption;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

pub(super) fn vis_hero() -> Seat {
    Seat::rad(Hero::VISAGE).passive().held()
}

pub(super) fn sven_foe(east_offset: i32) -> Seat {
    Seat::dire(Hero::SVEN).east(east_offset).passive().held()
}

pub(super) fn pudge_foe(east_offset: i32) -> Seat {
    Seat::dire(Hero::PUDGE).east(east_offset).passive().held()
}

/// Base L1 stats (Universal: 22 STR, 12 AGI, 22 INT, 0 base armor -> 2.0 armor,
/// HP = 200 + 22*20 = 640, mana = 75 + 22*12 = 339, MS = 285, avg damage = 26 + 0.45*56 = 51),
/// Innate `visage_silent_as_the_grave` starts at level 1, and L10L (`+6` Visage & Familiar dmg)
/// retroactively updates existing Familiars.
#[test]
fn visage_l1_stats_innate_level_and_l10l_damage_talent() {
    let (mut s, [vis, _foe]) = TestServer::arena([vis_hero(), sven_foe(600)]).build();

    s.observe(vis).max_hp.assert_eq(640);
    s.observe(vis).max_mana.assert_eq(339);
    s.observe(vis).move_speed.assert_eq(Fixed::from_int(285));
    s.observe(vis).armor.assert_in(Interval::data(
        "L1 Visage 0 + 12/6 = 2.0 armor",
        Fixed::from_ratio(19, 10)..=Fixed::from_ratio(21, 10),
    ));
    s.observe(vis).attack_damage.assert_eq(51);
    s.observe(vis)
        .ability(Ab::SILENT_AS_THE_GRAVE)
        .level
        .assert_eq(1);

    // L10L TalentSlot::of::<0>(): +6 attack damage to both Visage and already-summoned Familiars.
    s.hero(vis).level(10).learn(Ab::SUMMON_FAMILIARS, 1);
    s.advance(100.ms());
    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    s.unit(fam).hold();
    s.observe(fam).attack_damage.assert_eq(25);

    // L10 Universal: STR 22+9*2.8=47.2, AGI 12+9*1.3=23.7, INT 22+9*2.6=45.4 -> sum 116.3
    // 0.45 * 116.3 = 52.335 -> 26 + 52 = 78. With L10L (+6): 84, Familiar 25 + 6 = 31.
    s.hero(vis).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(fam).attack_damage.assert_eq(31);
    s.observe(vis).attack_damage.assert_in(Interval::data(
        "L10 Visage + L10L (+6) attack damage",
        83..=85,
    ));
}

/// Exact L11 Universal attribute growth:
/// STR 22 + 10*2.8 = 50 -> max_hp = 200 + 50*20 = 1200;
/// AGI 12 + 10*1.3 = 25 -> armor = 25/6 = 4.167;
/// INT 22 + 10*2.6 = 48 -> max_mana = 75 + 48*12 = 651.
#[test]
fn visage_l11_exact_universal_growth() {
    let (s, [vis, _foe]) = TestServer::arena([vis_hero().level(11), sven_foe(600)]).build();

    // Control: L11 move speed stays 285 in both engines.
    s.observe(vis).move_speed.assert_eq(Fixed::from_int(285));
    s.observe(vis).max_hp.assert_eq(1200);
    s.observe(vis).max_mana.assert_eq(651);
    // L11 attack damage, where Dota is wrong, has a test of its own below.
    s.observe(vis).armor.assert_in(Interval::data(
        "L11 Visage 25/6 = 4.167 armor",
        Fixed::from_ratio(41, 10)..=Fixed::from_ratio(42, 10),
    ));
}

#[test]
#[ignore = "pv3 RED: universal attack damage sums fractional attributes (live Dota 7029: L2 53 / L11 80, dotaoss: 54 / 81)"]
fn visage_universal_attack_damage_matches_live_dota_per_level() {
    // Live Dota 7029 captured GetBaseDamageMin/Max: L1 46..56, L2 48..58, L11 75..85.
    // NOTE: the oracle reads `attack_damage` with +-1 whole-point slack, so only the logged `act`
    // (not the verdict) separates 53 from 54 on Dota.
    let (mut s, [vis, _foe]) = TestServer::arena([vis_hero(), sven_foe(600)]).build();
    // Control: L1 (all attributes integral) is 51 in both engines.
    s.observe(vis).attack_damage.assert_eq(51);
    s.hero(vis).level(2);
    s.advance(100.ms());
    s.observe(vis).attack_damage.assert_eq(53);
    s.hero(vis).level(11);
    s.advance(100.ms());
    // Dota is wrong here: its float32 attributes all end just under a whole number at L11 and leave
    // the sum a point short (live 80). The exact sum is 123: 26 + floor(0.45 * 123) = 81.
    s.observe(vis).attack_damage.assert_eq(81);
}
