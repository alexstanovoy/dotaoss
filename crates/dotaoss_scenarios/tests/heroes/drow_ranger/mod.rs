//! Exhaustive per-property causal E2E tests for Drow Ranger (`npc_dota_hero_drow_ranger`,
//! Dota 7.42a build 7029).
//!
//! Every scenario runs strictly through protocol orders + `dotaoss_proto::Cheat` via `dotaoss_testkit`
//! and uses `s.observe(...)` / `s.observe_damage_since(...)` so every assertion exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified against live Dota 2 build 7029.

mod dotaoss_only;
mod frost_arrows;
mod glacier_marksmanship;
mod gust;
mod multishot;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Drow Ranger at `ARENA_WEST` vs Dire Sven at `east(dx)`.
/// L1 Sven has 3.0 exact armor (0 + 18/6), 680 HP, 27% MR (16 INT), no armor-to-STR innate.
pub(super) fn drow_passive_vs_sven(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut d = Seat::rad(HeroId::DROW_RANGER);
    if lvl > 1 {
        d = d.level(lvl);
    }
    if !skills.is_empty() {
        d = d.skills(skills);
    }
    TestServer::arena([d, Seat::dire(HeroId::SVEN).east(dx)])
        .passive()
        .build()
}

// =============================================================================
// Section A: Base Stats, Level Growth, Precision Aura Innate, L15R +75 Range
// =============================================================================

#[test]
fn drow_ranger_base_stats_precision_aura_innate_ally_aura_break_and_l15r_range() {
    // L1 Drow Ranger (Dota 7.42a build 7029):
    // AGI primary: STR 16 (+1.9), AGI 24 (+2.8), INT 15 (+1.7), base armor 0, MS 310, range 625.
    // Attack damage base 27..34 (avg 30.5).
    // Precision Aura innate (`drow_ranger_trueshot`): 10 + hero_level % AGI -> 11% at L1.
    // L1 AGI = 24 + floor(24 * 0.11) = 26 -> HP = 520, Mana = 255, attack_damage = 30.5 + 26 = 56..57.
    let (mut s, [drow, ally_sniper, ally_sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER),
        Seat::rad(HeroId::SNIPER).east(500),
        Seat::rad(HeroId::SVEN).east(-300),
        Seat::dire(HeroId::PUDGE).east(1400),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    s.observe(drow).max_hp.assert_eq(520);
    s.observe(drow).max_mana.assert_eq(255);
    s.observe(drow).move_speed.assert_eq(fx(310));
    s.observe(drow).attack_damage.assert_in(Interval::data(
        "L1 Drow + Precision Aura (+2 AGI) avg dmg",
        56..=57,
    ));

    // Melee ally Sven L1 base attack damage = 65 (must stay unchanged by Precision Aura!).
    s.observe(ally_sven).attack_damage.assert_eq(65);

    // Butterfly (+35 AGI in 7.42a -> 59 base AGI -> +floor(59 * 0.11) = +6 -> 65 AGI, +25 bonus dmg -> 119..121)!
    s.hero(drow).item(ItemId::BUTTERFLY);
    s.advance(200.ms());
    s.observe(drow).attack_damage.assert_in(Interval::data(
        "L1 Drow + Butterfly (+35 AGI, +25 dmg) + Precision Aura",
        118..=121,
    ));

    // Level Drow to L15 (+14*2.8 = 63 base AGI + 35 Bfly = 98 AGI; Precision Aura 25% -> +24 self AGI = 122 AGI;
    // avg dmg = 30.5 + 122 + 25 = 176..178; ranged ally Sniper gets 50% = +12 AGI!).
    s.hero(drow).level(15);
    s.advance(300.ms());
    s.observe(drow).attack_damage.assert_in(Interval::data(
        "L15 Drow + Bfly + 25% Precision Aura dmg",
        176..=179,
    ));
    // L1 Sniper base avg dmg is 43; +11..12 Precision Aura AGI -> 54..55!
    s.observe(ally_sniper)
        .attack_damage
        .assert_in(Interval::data(
            "Ranged ally Sniper gets 50% of Drow Precision Aura (~54 dmg)",
            53..=55,
        ));
    // Melee ally Sven gets +0 AGI!
    s.observe(ally_sven).attack_damage.assert_eq(65);

    // Move ranged ally Sniper outside 1200u (east(1260) — clear of Pudge at east(1400)) -> loses Precision Aura!
    s.hero(ally_sniper).at(arena_east(1260));
    s.advance(700.ms());
    s.observe(ally_sniper).attack_damage.assert_eq(43);

    // Bring Sniper back inside 1200u -> regains Precision Aura; Break suppresses it for BOTH Drow and Sniper!
    s.hero(ally_sniper).at(arena_east(500));
    s.advance(300.ms());
    s.observe(ally_sniper)
        .attack_damage
        .assert_in(Interval::data(
            "Sniper back in 1200u regains Precision Aura (~54 dmg)",
            53..=55,
        ));
    s.hero(drow).break_passives(2.s());
    s.advance(700.ms());
    s.observe(drow).attack_damage.assert_in(Interval::data(
        "L15 Drow Broken drops +24 Precision Aura AGI (~153)",
        152..=155,
    ));
    s.observe(ally_sniper).attack_damage.assert_eq(43);

    // Wait for Break to end, then verify L15R TalentSlot::of::<3>() (+75 attack range: 625 -> 700) behaviorally:
    // Enemy at east(710) is outside 625 + 48 hull = 673 (Drow must walk east >25u) before L15R,
    // and inside 700 + 48 = 748 (Drow attacks from ARENA_WEST without moving) after L15R!
    s.advance(1.6.s());
    s.hero(foe).at(arena_east(710)).item(ItemId::HEART);
    s.advance(100.ms());
    s.hero(drow).attack(foe);
    s.advance(0.6.s());
    s.hero(drow).hold();
    s.observe(drow).pos.assert_outside(ARENA_WEST, fx(25));

    s.hero(drow).at(ARENA_WEST).talent(TalentSlot::of::<3>());
    s.advance(200.ms());
    let m_rng = s.checkpoint();
    s.hero(drow).attack(foe).until_hit_on(foe);
    s.hero(drow).hold();
    s.observe(drow).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m_rng, foe).assert_in(Interval::data(
        "L15R 700-range attack hits target at 710u",
        100..=260,
    ));
}

#[test]
fn drow_ranger_precision_aura_innate_level_is_1() {
    // Control: L1 Drow has Precision Aura +2 AGI active in both engines (avg damage 56..=57).
    // Live Dota 7029 reports innate `drow_ranger_trueshot` level == 1; dotaoss reports 0.
    let (mut s, [drow, _sven]) = drow_passive_vs_sven(1, &[], 500);
    s.advance(200.ms());
    s.observe(drow).attack_damage.assert_in(Interval::data(
        "L1 Drow Precision Aura active control",
        56..=57,
    ));
    s.observe(drow)
        .ability(Ab::PRECISION_AURA)
        .level
        .assert_eq(1);
}

#[test]
fn drow_ranger_precision_aura_not_widened_by_gleipnir() {
    // Both engines reach ranged ally Sniper at 1215u (1200 + hull) and miss him at 1235u, which pins
    // the base radius. With Gleipnir (+60 AoE) live Dota 7029 still misses at 1235u despite KV
    // `affected_by_aoe_increase = 1`: the aura keeps the radius it came on with.
    // L17 Drow: the ally share keeps Sniper's damage at 51..52 in both engines (see the control).
    let (mut s, [drow, ally_sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(17)
            .at(arena_east(-350)),
        Seat::rad(HeroId::SNIPER).at(arena_east(865)), // 1215u east of Drow
        Seat::dire(HeroId::PUDGE).at(arena_east(1400)),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    // Control: inside the aura at 1215u Sniper gets 50% of Drow's 26..27% share of 68.8 AGI
    // (8.9..9.3 AGI: live Dota 51, dotaoss 52; the fractional share is pinned by
    // `precision_aura_ally_share_uses_fractional_drow_agility`), outside at 1235u 43 in both.
    s.observe(ally_sniper)
        .attack_damage
        .assert_in(Interval::data(
            "Sniper in the L17 aura: 13..19 base + 27 + 8.9..9.3 AGI",
            51..=52,
        ));
    s.hero(ally_sniper).at(arena_east(885));
    s.advance(700.ms());
    s.observe(ally_sniper).attack_damage.assert_eq(43);
    s.hero(drow).item("item_gungir");
    s.advance(1.s());
    s.observe(ally_sniper).attack_damage.assert_eq(43);
}

#[test]
fn precision_aura_ally_share_uses_fractional_drow_agility() {
    // L18 Drow AGI accumulates to 24 + 17 * 2.8 = 71.6; the ally share is 50% * (10 + 18)% * 71.6
    // = 10.024 AGI on live Dota 7029 (captured Sniper armor 6.1707 = (27 + 10.024) / 6, damage 50..56).
    // dotaoss hands Sniper only +9 AGI (52 dmg, armor 36/6).
    let (mut s, [_drow, ally_sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(18),
        Seat::rad(HeroId::SNIPER).east(500),
        Seat::dire(HeroId::PUDGE).east(1500),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    // Control: away from Drow, L1 Sniper is 27 AGI -> armor 27/6 and 13..19 + 27 = 43 dmg in both engines.
    s.hero(ally_sniper).at(arena_east(1300));
    s.advance(700.ms());
    s.observe(ally_sniper)
        .armor
        .assert_ratio(27, 6, "L1 Sniper armor 0 + 27/6");
    s.observe(ally_sniper).attack_damage.assert_eq(43);
    // Inside the aura: armor (27 + 10.024) / 6 = 37024 / 6000.
    s.hero(ally_sniper).at(arena_east(500));
    s.advance(700.ms());
    s.observe(ally_sniper).armor.assert_ratio(
        37_024,
        6_000,
        "Sniper (27 + 50% * 28% * 71.6) AGI / 6",
    );
}

/// Precision Aura at level one gives Drow (10 + 1)% of her 24 agility: 26.64. Dota 7.42a reports
/// 26.64 (GetAgility); DotaOSS truncates the bonus to whole points (26).
#[test]
fn drow_rangers_precision_aura_gives_her_the_agility_the_data_says() {
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (s, [drow]) = TestServer::builder()
        .arena_defaults()
        .day()
        .seats([Seat::rad(HeroId::DROW_RANGER)])
        .build();
    // Dota shows it in her armor too: 26.64 agility / 6 = 4.44 (DotaOSS: 26 / 6 = 4.333).
    s.observe(drow)
        .armor
        .assert_ratio(2664, 600, "26.64 agility / 6");
}

#[test]
#[ignore = "pv3 RED: Precision Aura skips melee heroes transformed into ranged form (live: Elder Dragon Form DK receives bonus agility; dotaoss: static projectile_speed check skips DK)"]
fn precision_aura_grants_agility_to_transformed_ranged_allies() {
    let (mut s, [_drow, dk, lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).level(18),
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .east(200)
            .level(18)
            .skills(&[(Ab::ELDER_DRAGON_FORM, 3)]),
        Seat::rad(HeroId::LINA).offset(200, 200).level(10),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.advance(300.ms());

    // Control: naturally ranged Lina gets Precision Aura, melee DK does not (armor = 19.0).
    s.observe(lina).armor.assert_in(Interval::data(
        "L10 Lina armor with L18 Drow Precision Aura",
        fx(9)..=fx(11),
    ));
    s.observe(dk).armor.assert_in(Interval::data(
        "L18 melee DK armor without Precision Aura (19.0)",
        Fixed::from_ratio(188, 10)..=Fixed::from_ratio(192, 10),
    ));

    // Transforming DK into Elder Dragon Form makes him ranged -> +5.5 EDF armor + 1.67 Precision Aura = 26.17.
    s.hero(dk).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.advance(600.ms());
    s.observe(dk).armor.assert_in(Interval::data(
        "L18 Elder Dragon Form DK armor with Precision Aura (19.0 + 5.5 + 1.67 = 26.17)",
        Fixed::from_ratio(258, 10)..=Fixed::from_ratio(266, 10),
    ));
}

#[test]
#[ignore = "pv3 RED: Precision Aura drops after 2 ticks (0.067s) instead of lingering 0.5s when an ally leaves 1200u (live: Sniper attack_damage stays 81 at +0.25s; dotaoss: drops to 71)"]
fn precision_aura_lingers_for_half_a_second_after_leaving_radius() {
    let (mut s, [_drow, sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .at(arena_east(-600))
            .level(18),
        Seat::rad(HeroId::SNIPER).at(arena_east(-300)).level(10),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.advance(300.ms());

    // Control: inside 1200u L10 Sniper has 81 attack damage from L18 Drow Precision Aura.
    s.observe(sniper).attack_damage.assert_in(Interval::data(
        "L10 Sniper attack damage inside L18 Drow Precision Aura (81)",
        79..=83,
    ));

    // Move Sniper to 1350u away: at +0.25s the 0.5s aura linger is still active (81 dmg).
    s.hero(sniper).at(arena_east(750)).hold();
    s.advance(250.ms());
    s.observe(sniper).attack_damage.assert_in(Interval::data(
        "Sniper still keeps Precision Aura 0.25s after leaving 1200u (81)",
        79..=83,
    ));

    // Control: at +0.85s (past 0.5s linger) Precision Aura is gone (71 dmg).
    s.advance(600.ms());
    s.observe(sniper).attack_damage.assert_in(Interval::data(
        "Sniper loses Precision Aura after 0.5s linger ends (71)",
        69..=73,
    ));
}

#[test]
fn precision_aura_buffs_allied_ranged_illusions() {
    let (mut s, [drow, sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .at(arena_east(-600))
            .level(18),
        Seat::rad(HeroId::SNIPER)
            .at(arena_east(-300))
            .level(18)
            .item("item_manta"),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.advance(300.ms());

    s.hero(sniper).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(sniper, 0);
    s.observe(ill).armor.assert_in(Interval::data(
        "Sniper Manta illusion armor with L18 Drow Precision Aura (~19.57)",
        Fixed::from_ratio(193, 10)..=Fixed::from_ratio(199, 10),
    ));
    s.hero(drow).at(arena_east(1050)).hold();
    s.advance(800.ms());
    // Illusion loses Precision Aura agility (~1.67 armor) once Drow leaves 1200u -> ~17.90.
    s.observe(ill).armor.assert_in(Interval::data(
        "Sniper Manta illusion armor drops once Drow leaves 1200u (~17.90)",
        Fixed::from_ratio(176, 10)..=Fixed::from_ratio(182, 10),
    ));
}
