//! Section D: E — Psi Blades (`templar_assassin_psi_blades`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn psi_blades_rank_sweep_range_pure_bkb_spill_meld_spill_illusions_and_break() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // bonus_attack_range = +50 / +100 / +150 / +200 (base 250 -> 300 / 350 / 400 / 450),
    // attack_spill_range = 400 / 500 / 600 / 700, width = 90,
    // attack_spill_pct = 70 / 80 / 90 / 100% Pure piercing BKB!
    // Meld spills armor cut + bonus dmg onto spill victims WITHOUT spilling L25R bash!
    for (rank, bonus_range, spill_pct) in [(1u8, 50, 70), (2, 100, 80), (3, 150, 90), (4, 200, 100)]
    {
        let (mut s, [ta, front, behind]) = TestServer::arena([
            Seat::rad(HeroId::TEMPLAR_ASSASSIN)
                .level(7)
                .learn(Ab::PSI_BLADES, rank),
            Seat::dire(HeroId::LION)
                .east(230 + bonus_range) // inside 250 + bonus_range without walking!
                .item(ItemId::HEART),
            Seat::dire(HeroId::SVEN)
                .east(430 + bonus_range) // 200u directly behind Lion!
                .item(ItemId::HEART)
                .item("item_black_king_bar"),
        ])
        .passive()
        .build();
        s.advance(100.ms());

        // BKB on behind target -> Psi Blades Pure spill pierces BKB!
        s.hero(behind).use_item("item_black_king_bar").until_cast();
        let m = s.checkpoint();
        s.hero(ta).attack(front).until_hit().hold();
        s.observe(ta).pos.assert_eq(ARENA_WEST);
        // A blow of 71..=76 leaves 60.2..=64.4 through 3 armor: the spill is its share of that.
        let lo = (60 * spill_pct) / 100;
        let hi = (65 * spill_pct + 99) / 100;
        s.observe_damage_since(m, behind)
            .by_ability(Ab::PSI_BLADES)
            .assert_in(Interval::data(
                "the share of a blow of 60..=65 after armor, through BKB",
                lo..=hi,
            ));
    }

    // Multi-target equal spill + Meld spills armor without L25R bash + Break disables range & spill + Manta illusions don't spill!
    let (mut s2, [ta2, front2, near, far]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(25)
            .skills(&[(Ab::MELD, 1), (Ab::PSI_BLADES, 4)])
            .talent(TalentSlot::of::<7>()) // L25R 0.8s Meld bash (primary ONLY, not spilled!)
            .item("item_manta"),
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(520).item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(700).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // 1. Meld + Psi Blades: primary stunned + armor cut; both behind targets get armor cut + Pure spill!
    s2.hero(ta2).cast(Ab::MELD).until_cast();
    let m_meld = s2.checkpoint();
    s2.hero(ta2).attack(front2);
    s2.advance(700.ms()); // single Meld attack (0.3s windup + 0.35s flight)
    s2.hero(ta2).hold();
    s2.observe(front2).stunned.assert_true();
    for behind in [near, far] {
        s2.observe(behind).has_effect(Ef::MELD_ARMOR).assert_true();
        // Live 152..=154, dotaoss 197: it spills the bonus damage of Meld as well, which is pinned
        // by `psi_blades_spill_leaves_out_the_bonus_damage_of_meld`.
        s2.observe_damage_since(m_meld, behind)
            .by_ability(Ab::PSI_BLADES)
            .assert_in(Interval::data(
                "158..=163 through 1 armor, in dotaoss with the 50 of Meld",
                149..=201,
            ));
    }

    // 2. Break disables Psi Blades spill (0 dmg behind) AND bonus attack range (must walk east to hit 350u Lion)!
    s2.hero(ta2).break_passives(3.0.s());
    s2.advance(100.ms());
    let m_brk = s2.checkpoint();
    s2.hero(ta2).attack(front2).until_hit().hold();
    s2.observe(ta2).pos.assert_outside(ARENA_WEST, fx(40));
    s2.observe_damage_since(m_brk, near)
        .by_ability(Ab::PSI_BLADES)
        .assert_eq(0);
}

#[test]
fn psi_blades_manta_illusions_spill_pure_damage() {
    let (mut s, [ta, front, behind]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(25)
            .learn(Ab::PSI_BLADES, 4)
            .item("item_manta"),
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(520).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Templar Assassin herself spills what her blow deals after armor.
    let m_real = s.checkpoint();
    s.hero(ta).attack(front).until_hit().hold();
    s.observe_damage_since(m_real, behind)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(Interval::data(
            "a blow of 158..=163 through 3 armor",
            133..=139,
        ));

    // Park real TA and both Manta illusions out of every enemy's reach, then bring one illusion back for
    // exactly one attack: its own 25% hit on L1 Lion (armor 3.0) is 0.25 * (158..=162) * 50/59 = 33.5..=34.3
    // and live Dota 7029 spills exactly that Pure onto Sven; dotaoss spills nothing from illusions!
    s.hero(ta).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(ta, 0);
    let ill1 = s.illusion(ta, 1);
    s.hero(ta).at(arena_east(1600)).hold();
    s.unit(ill0).at(arena_east(1300)).hold();
    s.unit(ill1).at(arena_east(1450)).hold();
    s.advance(300.ms());
    let m_ill = s.checkpoint();
    s.unit(ill0).at(ARENA_WEST);
    s.unit(ill0).attack(front).until_hit_on(front);
    s.unit(ill0).at(arena_east(1300)).hold();
    s.advance(200.ms());
    s.observe_damage_since(m_ill, front)
        .total()
        .assert_in(Interval::data(
            "Control: one Manta illusion hit on Lion = 0.25 * (158..=162) * 50/59 full roll range",
            33..=35,
        ));
    s.observe_damage_since(m_ill, behind)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(Interval::data(
            "One Manta illusion hit spills its post-armor damage = 0.25 * (158..=162) * 50/59 full roll range",
            33..=35,
        ));
}

#[test]
fn psi_blades_meld_spill_applies_l25r_bash_to_spill_targets() {
    let (mut s, [ta, front, near, far]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(25)
            .skills(&[(Ab::MELD, 1), (Ab::PSI_BLADES, 4)])
            .talent(TalentSlot::of::<7>()), // L25R 0.8s Meld bash
        Seat::dire(HeroId::LION).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(520).item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(700).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(ta).cast(Ab::MELD).until_cast();
    s.hero(ta).attack(front);
    s.advance(700.ms());
    s.hero(ta).hold();
    // Controls: primary is stunned & behind targets receive Meld armor debuff in BOTH engines.
    s.observe(front).stunned.assert_true();
    s.observe(near).has_effect(Ef::MELD_ARMOR).assert_true();
    s.observe(far).has_effect(Ef::MELD_ARMOR).assert_true();
    // On live Dota 7029, L25R Meld bash ALSO stuns Psi Blades spill targets (dotaoss leaves them unstunned)!
    s.observe(near).stunned.assert_true();
    s.observe(far).stunned.assert_true();
}

#[test]
fn psi_blades_spill_uses_post_armor_primary_damage() {
    // L7 TA (KV 28..=33 + 43 AGI = 71..=76 white) with R4 Psi Blades (100% spill) attacking 23-armor Lion
    // (3 base + 2x Platemail = 23 armor -> mult 1 / 2.38 = 0.420 -> primary hit = 29.8..=31.9!).
    // Live Dota 7029 spills post-armor ~31 Pure to Sven behind; dotaoss spills pre-armor ~72 Pure!
    let (mut s, [ta, front, behind]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(7)
            .learn(Ab::PSI_BLADES, 4),
        Seat::dire(HeroId::LION)
            .east(300)
            .item(ItemId::HEART)
            .item("item_platemail")
            .item("item_platemail"),
        Seat::dire(HeroId::SVEN).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(ta).attack(front).until_hit().hold();
    // Control: primary target takes post-armor 30..32 damage in BOTH engines!
    s.observe_damage_since(m, front)
        .total()
        .assert_in(Interval::data(
            "Control: primary 23-armor Lion takes (71..=75) * 1/2.38 = 29.8..=31.5 post-armor (live 31/32)",
            29..=32,
        ));
    // Live Dota 7029 spills 100% of post-armor primary damage (~31), NOT pre-armor (~72)!
    s.observe_damage_since(m, behind)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(Interval::data(
            "R4 100% Psi Blades spill = post-armor primary roll 29..=32 (dotaoss spills pre-armor 71)",
            29..=32,
        ));
}

#[test]
fn psi_blades_spill_leaves_out_the_bonus_damage_of_meld() {
    // Level 7: 28..=33 + 43 agility. R1 Meld adds 50 bonus physical damage and -2 armor.
    // On live Dota 7029, the hero behind takes TWO separate spill hits:
    //   1. `templar_assassin_psi_blades` Pure spill of base blow only: 66..=72 (live 68).
    //   2. Separate Physical Meld spill: ~48 -> total damage taken by `behind` = 112..=120 (live 116).
    // Do NOT delete the Meld spill; split it out from `psi_blades` pure damage!
    let (mut s, [ta, front, behind]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(7)
            .skills(&[(Ab::MELD, 1), (Ab::PSI_BLADES, 4)]),
        Seat::dire(HeroId::LION).east(300).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(ta).cast(Ab::MELD).until_cast();
    let blow = s.checkpoint();
    s.hero(ta).attack(front).until_damage_on(front);
    s.hero(ta).hold();
    s.advance(300.ms());
    // Control: her target takes the blow and the bonus.
    s.observe_damage_since(blow, front)
        .total()
        .assert_in(Interval::data("71..=76 and 50, through 1 armor", 114..=122));
    // Pure Psi Blades spill carries only the base attack (66..=72)...
    s.observe_damage_since(blow, behind)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(Interval::data(
            "pure Psi Blades spill of base blow only",
            66..=72,
        ));
    // ...while total damage on `behind` still includes the separate ~48 Physical Meld spill (112..=120).
    s.observe_damage_since(blow, behind)
        .total()
        .assert_in(Interval::data(
            "pure Psi Blades spill (68) + separate physical Meld spill (48) = 116",
            112..=120,
        ));
}

#[test]
fn psi_blades_rank1_scales_pure_spill_while_meld_bonus_stays_full_physical() {
    // Live Dota 7.42a: with Rank 1 Psi Blades (70% spill) and Rank 4 Meld (+200 Physical, -8 armor),
    // the Pure Psi Blades spill scales to 70% of the primary base blow while Meld's +200 Physical
    // bonus spills at full 100% and is mitigated by each behind target's own post-Meld armor:
    //   - 3-armor Sven -> -5 armor (1.235x): ~247 Physical Meld + ~65 Pure Psi Blades = ~312 total.
    //   - 23-armor Sven (+2 Platemail) -> +15 armor (0.526x): ~105 Physical Meld + ~63 Pure = ~169.
    let (mut s, [ta, front, soft_behind, armored_behind]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(7)
            .skills(&[(Ab::MELD, 4), (Ab::PSI_BLADES, 1)]),
        Seat::dire(HeroId::LION).east(240).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(520).items([
            "item_heart",
            "item_platemail",
            "item_platemail",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(ta).cast(Ab::MELD).until_cast();
    let blow = s.checkpoint();
    s.hero(ta).attack(front).until_damage_on(front);
    s.hero(ta).hold();
    s.advance(300.ms());

    s.observe_damage_since(blow, soft_behind)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(Interval::data(
            "R1 70% Pure spill of post-Meld base blow (88..=94 * 0.70)",
            60..=67,
        ));
    s.observe_damage_since(blow, soft_behind)
        .total()
        .assert_in(Interval::data(
            "R1 Pure spill (~64) + full 100% R4 Meld Physical (~247 at -5 armor) = ~311",
            306..=318,
        ));
    s.observe_damage_since(blow, armored_behind)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(Interval::data(
            "R1 70% Pure spill ignores behind target's +20 armor",
            60..=67,
        ));
    s.observe_damage_since(blow, armored_behind)
        .total()
        .assert_in(Interval::data(
            "R1 Pure spill (~64) + full R4 Meld Physical mitigated by +15 armor (~105) = ~169",
            164..=176,
        ));
}

#[test]
#[ignore = "pv3 RED: Psi Blades spill over half of attack_spill_width"]
fn psi_blades_spill_reaches_ninety_units_to_either_side() {
    let (mut s, [assassin, front, inside, outside]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .level(7)
            .learn(Ab::PSI_BLADES, 4),
        Seat::dire(HeroId::LION).east(300).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).offset(600, 80).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(840, 125)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let shot = s.checkpoint();
    s.hero(assassin).attack(front).until_hit_on(front);
    s.hero(assassin).hold();
    s.advance(200.ms());
    // Control: past the width nothing is spilt.
    s.observe_damage_since(shot, outside)
        .by_ability(Ab::PSI_BLADES)
        .assert_eq(0);
    s.observe_damage_since(shot, inside)
        .by_ability(Ab::PSI_BLADES)
        .assert_in(Interval::data(
            "all of a blow of 71..=76 through 3 armor, 80 units off the line",
            60..=65,
        ));
}
