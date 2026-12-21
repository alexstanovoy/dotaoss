//! Base stats, level growth, Curiosity innate (`rubick_curiosity`), and Arcane Supremacy
//! (`rubick_arcane_supremacy`) tests for Rubick (`npc_dota_hero_rubick`).

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn rubick_base_stats_l1_to_l30_l10l_hp_curiosity_scaling_and_l25r() {
    // Base stats (INT primary): STR 21 + 2.0, AGI 23 + 2.2, INT 24 + 3.7;
    // base dmg 25..31 (avg 28 + INT + Curiosity 1/level!), base armor 1 (+AGI/6), MS 290,
    // HP 200 (+20/STR), Mana 75 (+12/INT).
    // L1:  STR 21 -> HP 620,  INT 24  -> Mana 363, AGI 23 -> armor 29/6, avg dmg = 53, Curiosity lvl 1.
    // L10: STR 39 -> HP 980 (+200 L10L -> 1180), INT 57 -> Mana 759, avg dmg = 95.
    // L25: STR 69 -> HP 1580 (+200 L10L -> 1780), INT 112 -> Mana 1419, avg dmg = 165;
    //      L25R (TalentSlot::of::<7>(), 1.5x Curiosity): 25 * 1.5 = 37 -> avg dmg = 177!
    // L30 (with L10L+L25R): STR 79 -> HP 1980, INT 131 -> Mana 1647, avg dmg = 204!
    let (mut s, [r, foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK).level(1),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(400)
            .learn(Ab::DRAGON_SLAVE, 1),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(r).ability(Ab::CURIOSITY).level.assert_eq(1);
    s.observe(r).max_hp.assert_eq(620);
    s.observe(r).max_mana.assert_eq(363);
    s.observe(r)
        .armor
        .assert_ratio(29, 6, "L1 Rubick armor = 1 + 23/6");
    s.observe(r).move_speed.assert_eq(fx(290));
    s.observe(r).attack_damage.assert_eq(53);

    // Enemy casting spell within 1200u adds +2 Curiosity stacks (+2 attack dmg: 53 -> 55)!
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(100.ms());
    s.observe(r).attack_damage.assert_eq(55);

    // L10 + L10L (+200 HP -> 1180); after 20s cast stacks expire, base L10 Curiosity -> avg dmg 95.
    s.hero(r).level(10).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(r).max_hp.assert_eq(1180);
    s.observe(r).max_mana.assert_eq(759);
    s.advance(20.5.s());
    s.observe(r).attack_damage.assert_eq(95);

    // L25: 25 Curiosity stacks -> avg dmg 165; L25R (1.5x Curiosity) -> avg dmg 177!
    s.hero(r).level(25);
    s.advance(100.ms());
    s.observe(r).max_hp.assert_eq(1780);
    s.observe(r).max_mana.assert_eq(1419);
    s.observe(r).attack_damage.assert_eq(165);

    s.hero(r)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>());
    s.advance(100.ms());
    s.observe(r).attack_damage.assert_eq(177);

    // L30: INT 131, 30 * 1.5 = 45 Curiosity dmg -> 28 + 131 + 45 = 204!
    s.hero(r).level(30);
    s.advance(100.ms());
    s.observe(r).max_hp.assert_eq(1980);
    s.observe(r).max_mana.assert_eq(1647);
    s.observe(r).attack_damage.assert_eq(204);
}

#[test]
#[ignore = "pv3 RED: Rubick Curiosity base attack damage persists through Break in live Dota 7029 (165 at L25), whereas dotaoss zeroes Curiosity stacks under Break (140)"]
fn curiosity_base_damage_persists_through_break() {
    // Live Dota 7029: under Break (Silver Edge), Arcane Supremacy IS suppressed (R4 Fade Bolt drops
    // from 281 to 232), yet Rubick's Curiosity innate attack damage (165 at L25 = 140 + 25) persists!
    // dotaoss (`rubick_curiosity.rs:124`) returns 0 Curiosity stacks when broken -> attack_damage = 140!
    let (mut s, [r, foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(25)
            .skills(&[(Ab::FADE_BOLT, 4), (Ab::ARCANE_SUPREMACY, 4)]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(400)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test controls passing in both engines: L25 baseline attack_damage = 165, and Break DOES
    // suppress Arcane Supremacy (+21% spell amp -> Fade Bolt drops from 281 to 232).
    s.observe(r).attack_damage.assert_eq(165);
    s.hero(foe).control(r, ControlKind::Break, 3.s());
    s.advance(100.ms());
    let mk_brk = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
    s.observe_damage_since(mk_brk, foe)
        .assert_in(Interval::data(
            "Control: Break strips Arcane Supremacy (233)",
            233..=233,
        ));
    // Live Dota 7029 keeps Curiosity attack_damage at 165 under Break; dotaoss drops it to 140!
    s.observe(r).attack_damage.assert_eq(165);
}

#[test]
fn curiosity_seen_cast_stacks_are_not_copied_to_manta_illusion() {
    // L1 Rubick + Manta (+10 INT): avg dmg 53 + 10 = 63. An enemy cast within 1200u adds +2
    // Curiosity stacks to the hero (65), but a Manta illusion made afterwards keeps 63 (live Dota
    // 7029 and dotaoss alike).
    let (mut s, [r, foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK).level(1).items(["item_manta"]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(400)
            .learn(Ab::DRAGON_SLAVE, 1),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(r)
        .attack_damage
        .assert_in(Interval::data("L1 Rubick + Manta: 53 + 10 INT", 63..=63));

    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(100.ms());
    s.observe(r).attack_damage.assert_in(Interval::data(
        "seen enemy cast: +2 Curiosity stacks",
        65..=65,
    ));

    s.hero(r).use_item("item_manta").until_cast();
    s.advance(300.ms());
    s.observe(s.illusion(r, 0))
        .attack_damage
        .assert_in(Interval::data(
            "Manta illusion lacks the seen-cast stacks",
            63..=63,
        ));
    s.observe(r)
        .attack_damage
        .assert_in(Interval::data("hero keeps the seen-cast stacks", 65..=65));
}

#[test]
#[ignore = "pv3 RED: Manta illusions of Rubick carry a single Curiosity stack in live Dota 7029 (L25 illusion 151 = 150 + 1 while the hero has 175), dotaoss copies all 25 level stacks onto the illusion (175)"]
fn curiosity_level_stacks_are_not_inherited_by_manta_illusion() {
    // L25 Rubick + Manta (+10 INT): avg dmg 165 + 10 = 175 with 25 Curiosity stacks (1/level).
    // Live Dota 7029 gives each Manta illusion one Curiosity stack for its whole life: 151 at L25
    // (also 96 at L10 next to a 105 hero), unchanged at +0.3s, +2s and +7s.
    let (mut s, [r, _foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK).level(25).items(["item_manta"]),
        Seat::dire(HeroId::LINA).level(1).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // In-test control passing in both engines: the hero has all 25 Curiosity stacks.
    s.observe(r).attack_damage.assert_in(Interval::data(
        "L25 Rubick + Manta: 140 + 10 INT + 25 Curiosity",
        175..=175,
    ));

    s.hero(r).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illusion = s.illusion(r, 0);
    s.observe(illusion).attack_damage.assert_in(Interval::data(
        "Manta illusion: 150 + a single Curiosity stack",
        151..=151,
    ));
    s.advance(7.s());
    s.observe(illusion).attack_damage.assert_in(Interval::data(
        "the illusion's single stack never grows",
        151..=151,
    ));
    // In-test control passing in both engines: the hero itself keeps its 25 stacks.
    s.observe(r).attack_damage.assert_in(Interval::data(
        "L25 Rubick keeps 25 Curiosity stacks",
        175..=175,
    ));
}

#[test]
fn arcane_supremacy_ranks_spell_amp_cast_range_kaya_stacking_and_break() {
    // Arcane Supremacy: +50/100/150/200 cast range, +9/13/17/21% spell amp, breakable.
    // Verified via R4 Fade Bolt (325 Magical, 800 base range) on L1 Lina (0.285 MR -> 0.715 mult):
    //   Rank 0: 232; Rank 1 (+9%): 253; Rank 2 (+13%): 263; Rank 3 (+17%): 272; Rank 4 (+21%): 281.
    //   Rank 4 + Kaya (+6% additive -> +27%): 295; under Break (+6% Kaya only): 246.
    let (mut s, [r, foe]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(10)
            .learn(Ab::FADE_BOLT, 4)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(600)
            .items(["item_vitality_booster", "item_vitality_booster"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let mk0 = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
    s.observe_damage_since(mk0, foe).assert_in(Interval::data(
        "R4 Fade Bolt without Arcane Supremacy (~232)",
        230..=235,
    ));

    for exp_dmg in [253, 263, 272, 281] {
        s.hero(r)
            .learn(Ab::ARCANE_SUPREMACY, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
        s.observe_damage_since(mk, foe).assert_in(Interval::data(
            "R4 Fade Bolt with Arcane Supremacy rank",
            (exp_dmg - 3)..=(exp_dmg + 3),
        ));
    }

    s.hero(foe)
        .at(arena_east(950))
        .hold()
        .refresh_hero(true, true);
    s.hero(r).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_rng = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
    s.observe_damage_since(mk_rng, foe)
        .assert_in(Interval::data(
            "R4 Arcane Supremacy reaches 950u (~281)",
            278..=284,
        ));
    s.observe(r).pos.assert_within(
        dotaoss_testkit::ARENA_WEST,
        Interval::data("Rubick did not need to walk to hit 950u", fx(0)..=fx(15)),
    );

    s.hero(r).item("item_kaya").refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(600))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let mk_kaya = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
    s.observe_damage_since(mk_kaya, foe)
        .assert_in(Interval::data(
            "Arcane Supremacy R4 + Kaya (+27% = 295)",
            292..=298,
        ));

    s.hero(foe).control(r, ControlKind::Break, 3.s());
    s.hero(r).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_brk = s.checkpoint();
    s.hero(r).cast_on(Ab::FADE_BOLT, foe).until_cast();
    s.observe_damage_since(mk_brk, foe)
        .assert_in(Interval::data(
            "Broken Rubick loses Arcane Supremacy (+6% Kaya only = 246)",
            243..=249,
        ));
}
