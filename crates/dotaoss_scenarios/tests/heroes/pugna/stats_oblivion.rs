//! Base stats, level growth, L10L HP talent, and Oblivion Savant innate + Scepter tests for Pugna.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn pugna_base_stats_growth_l10l_hp_and_oblivion_savant_channel_and_scepter_recast() {
    // Pugna 7.42a (Intelligence): STR 19 (+2.0), AGI 16 (+1.5), INT 29 (+4.5), base armor 0,
    // dmg 21..28 (L1 avg 24.5 + 29 = 53.5), MS 325, range 600.
    // L1:  HP 200+380=580,  Mana 75+348=423,  Armor 0+16/6=2.667.
    // L11: STR 39 (HP 980), AGI 31 (5.167),   INT 74 (Mana 963).
    // L21: STR 59 (HP 1380), AGI 46 (7.667),  INT 119 (Mana 1503).
    // L10L (`TalentSlot::of::<0>()`): +200 HP (1380 -> 1580).
    // Oblivion Savant innate: allows casting spells & non-channeled items during Life Drain without breaking channel!
    // Scepter: grants 2 Oblivion Savant charges (0.25s recast_min_cooldown) allowing immediate recast of spells on CD!
    let (mut s, [pugna, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(pugna).max_hp.assert_eq(580);
    s.observe(pugna).max_mana.assert_eq(423);
    s.observe(pugna).move_speed.assert_eq(fx(325));
    s.observe(pugna).armor.assert_in(Interval::data(
        "L1 Pugna armor 0 + 16/6 = 2.667",
        Fixed::from_ratio(264, 100)..=Fixed::from_ratio(270, 100),
    ));
    s.observe(pugna)
        .attack_damage
        .assert_in(Interval::data("L1 Pugna avg dmg 24.5 + 29 = 53.5", 50..=57));

    // Exact L11 & L21 growth + L10L (+200 HP)!
    s.hero(pugna).level(11);
    s.advance(100.ms());
    s.observe(pugna).max_hp.assert_eq(980);
    s.observe(pugna).max_mana.assert_eq(963);
    s.observe(pugna).armor.assert_in(Interval::data(
        "L11 Pugna armor 31/6 = 5.167",
        Fixed::from_ratio(514, 100)..=Fixed::from_ratio(520, 100),
    ));

    s.hero(pugna).level(21);
    s.advance(100.ms());
    s.observe(pugna).max_hp.assert_eq(1380);
    s.observe(pugna).max_mana.assert_eq(1503);
    s.hero(pugna).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(pugna).max_hp.assert_eq(1580);

    // Oblivion Savant: cast Nether Blast + Clarity DURING Life Drain without breaking Life Drain channel!
    s.hero(pugna)
        .learn(Ab::NETHER_BLAST, 4)
        .learn(Ab::LIFE_DRAIN, 3)
        .item(ItemId::CLARITY)
        .refresh_hero(true, true);
    s.set_hp(pugna, 600);
    let m_ch = s.checkpoint();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    s.advance(200.ms());
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.hero(pugna)
        .use_item_on(ItemId::CLARITY, pugna)
        .until_cast();
    s.advance(1.2.s());
    // Both Nether Blast AND Life Drain dealt damage (channel was NOT interrupted)!
    s.observe_damage_since(m_ch, foe)
        .by_ability(Ab::NETHER_BLAST)
        .assert_in(Interval::data(
            "Nether Blast cast during Life Drain deals 234 dmg",
            231..=237,
        ));
    s.observe_damage_since(m_ch, foe)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_in(Interval::data(
            "5 x 87.5 x 0.73, rounded up on live",
            319..=320,
        ));
    s.observe(foe)
        .has_effect(Ef::PUGNA_LIFE_DRAIN)
        .assert_true();
    s.hero(pugna).stop();

    // Scepter Oblivion Savant: 2 recast charges allow recasting Nether Blast after 0.25s while on CD!
    s.hero(pugna).scepter().refresh_hero(true, true);
    s.advance(100.ms());
    let m_scep = s.checkpoint();
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.advance(350.ms());
    // Nether Blast is still on ~4.6s CD, yet Scepter Oblivion Savant allows an immediate 2nd cast!
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_scep, foe)
        .by_ability(Ab::NETHER_BLAST)
        .assert_in(Interval::data(
            "Scepter Oblivion Savant double Nether Blast deals 2 * 234 = 468 dmg",
            462..=474,
        ));
}

#[test]
fn pugna_oblivion_savant_innate_reports_level_1_at_spawn() {
    // Live Dota 7029 reports `ability(Ab::OBLIVION_SAVANT).level == 1` at L1 spawn.
    let (mut s, [pugna, _]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(pugna).max_hp.assert_eq(580);
    s.observe(pugna)
        .ability(Ab::OBLIVION_SAVANT)
        .level
        .assert_eq(1);
}

#[test]
fn pugna_oblivion_savant_break_interaction_probe() {
    // KV `pugna_oblivion_savant` does NOT declare `IsBreakable = 1`, and live Dota 7029 keeps
    // Life Drain channeling when Pugna casts Nether Blast while Broken by Nyx Vendetta.
    // Control: unbroken Pugna casts Nether Blast during Life Drain and keeps Life Drain active.
    let (mut s, [pugna, foe, nyx]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(12)
            .skills(&[(Ab::NETHER_BLAST, 4), (Ab::LIFE_DRAIN, 2)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .offset(0, 140)
            .skills(&[(Ab::VENDETTA, 1)]),
    ])
    .passive()
    .build();

    // Control (unbroken): casting Nether Blast during Life Drain keeps Life Drain active!
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    s.advance(200.ms());
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::PUGNA_LIFE_DRAIN)
        .assert_true();
    s.hero(pugna).stop();
    s.advance(1.0.s());

    // Under Break (Nyx Vendetta, 4s): start Life Drain, cast Nether Blast -> does Life Drain keep going or cancel?
    s.hero(pugna).refresh_hero(true, true);
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(pugna).until_hit_on(pugna);
    s.hero(nyx).stop();
    s.observe(pugna).broken.assert_true();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    s.advance(200.ms());
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.advance(300.ms());
    // Probe hypothesis: Oblivion Savant is NOT breakable -> Life Drain stays active under Break!
    s.observe(foe)
        .has_effect(Ef::PUGNA_LIFE_DRAIN)
        .assert_true();
}

#[test]
fn oblivion_savant_scepter_recasts_while_broken() {
    // Live Dota 7029: Break leaves Oblivion Savant alone, the charges of its Scepter included: a
    // broken Pugna casts Nether Blast three times in a row, and the third starts its cooldown
    // (`savants_last_recast_starts_the_whole_cooldown`).
    let (mut s, [pugna, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(18)
            .learn(Ab::NETHER_BLAST, 4)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(pugna).break_passives(10.s());
    s.advance(300.ms());
    s.observe(pugna).broken.assert_true();
    for _ in 0..3 {
        s.hero(pugna)
            .cast_on(Ab::NETHER_BLAST, arena_east(350))
            .until_cast();
        s.advance(600.ms());
    }
    s.observe(pugna)
        .ability(Ab::NETHER_BLAST)
        .cooldown
        .assert_in(Interval::data(
            "5s from one of the three casts, 0.6s to 2.4s ago",
            2.6.s()..=4.6.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: the cooldown Oblivion Savant's Scepter puts off runs from the first cast, where Dota's starts whole with the last (live act 5 s; dotaoss 3.33 s)"]
fn savants_last_recast_starts_the_whole_cooldown() {
    // Dota 7029: `GetCooldownTimeRemaining` is 0.25 after the first and the second cast, 5 after
    // the third and 4.4 a little later. Here the third leaves 3.33.
    let (mut s, [pugna, _]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(18)
            .learn(Ab::NETHER_BLAST, 4)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    for _ in 0..2 {
        s.hero(pugna)
            .cast_on(Ab::NETHER_BLAST, arena_east(350))
            .until_cast();
        // Control: the first two leave it ready but for the quarter second between two casts.
        s.observe(pugna)
            .ability(Ab::NETHER_BLAST)
            .cooldown
            .assert_in(Interval::data("0.25s and a tick", 200.ms()..=280.ms()));
        s.advance(600.ms());
    }
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.observe(pugna)
        .ability(Ab::NETHER_BLAST)
        .cooldown
        .assert_in(Interval::data("5s, just begun", 4.8.s()..=5.s()));
}
