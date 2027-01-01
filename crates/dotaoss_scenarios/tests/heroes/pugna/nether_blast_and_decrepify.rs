//! Nether Blast (Q) and Decrepify (W) tests for Pugna.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn pugna_nether_blast_rank_sweep_delay_gleipnir_kaya_decrepify_bkb_l10r_l25r_and_owner_death() {
    // Nether Blast (Q): mana 100/115/130/145, CD 5s (-1s L10R `TalentSlot::of::<1>()` = 4s),
    // cast point 0.2s, delay 0.8s, radius 400 (+60 Gleipnir = 460),
    // Magical dmg 95/170/245/320 (+200 L25R `TalentSlot::of::<7>()` = 520).
    // On L1 Sven (0.73x):
    //   R1: 69.35 | R2: 124.1 | R3: 178.85 | R4: 233.6
    //   R4 + L25R (520) + Kaya (0.7738x): 402.4
    //   R4 + L25R + Kaya + R4 Decrepify (-40% MR -> 1.40x): 563.3!
    //   R4 + L25R + Kaya vs BKB (0.30952x): 161.0!
    // Also detonates even if Pugna dies during the 0.8s delay!
    let (mut s, [pugna, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(25)
            .skills(&[(Ab::NETHER_BLAST, 1), (Ab::DECREPIFY, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(780)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Rank sweep R1..R4: mana 100/115/130/145, CD 5s, 0.8s delay timeline, exact dmg 69/124/179/234!
    for (rank, mana_cost, exp_dmg) in [(1u8, 100, 69), (2, 115, 124), (3, 130, 179), (4, 145, 234)]
    {
        if rank > 1 {
            s.hero(pugna).learn(Ab::NETHER_BLAST, 1);
        }
        s.hero(pugna).refresh_hero(true, true);
        s.set_mana(pugna, 400);
        let m = s.checkpoint();
        s.hero(pugna)
            .cast_on(Ab::NETHER_BLAST, arena_east(350))
            .until_cast();
        s.observe(pugna).mana.assert_in(Interval::data(
            "Nether Blast mana 100/115/130/145",
            (400 - mana_cost - 2)..=(400 - mana_cost + 8),
        ));
        s.observe(pugna)
            .ability(Ab::NETHER_BLAST)
            .cooldown
            .assert_in(Interval::data(
                "Nether Blast CD = 5s",
                4750.ms()..=5050.ms(),
            ));
        if rank == 1 {
            // 0.8s delay timeline: 0 dmg at +0.5s, detonates by +1.0s!
            s.advance(500.ms());
            s.observe_damage_since(m, foe)
                .by_ability(Ab::NETHER_BLAST)
                .assert_eq(0);
            s.advance(500.ms());
        } else {
            s.advance(1.0.s());
        }
        s.observe_damage_since(m, foe)
            .by_ability(Ab::NETHER_BLAST)
            .assert_in(Interval::data(
                "Nether Blast R1..R4 dmg on L1 Sven",
                (exp_dmg - 2)..=(exp_dmg + 2),
            ));
        if rank == 4 {
            // edge_foe at east(780) is 430u from center east(350) -> outside 400u base radius!
            s.observe_damage_since(m, edge_foe)
                .by_ability(Ab::NETHER_BLAST)
                .assert_eq(0);
        }
    }

    // L10R (-1s -> 4s CD) + L25R (+200 -> 520 dmg) + Kaya (+6% -> 402 dmg) + Gleipnir (+60 AoE -> 460u hits edge_foe at 430u!)
    // + R4 Decrepify (-40% MR on foe -> 563 dmg on foe, 402 on edge_foe)!
    s.hero(pugna)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<7>())
        .item("item_kaya")
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(pugna).cast_on(Ab::DECREPIFY, foe).until_cast();
    let m_combo = s.checkpoint();
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.observe(pugna)
        .ability(Ab::NETHER_BLAST)
        .cooldown
        .assert_in(Interval::data("L10R -1s CD = 4s", 3750.ms()..=4050.ms()));
    s.advance(1.0.s());
    s.observe_damage_since(m_combo, foe)
        .by_ability(Ab::NETHER_BLAST)
        .assert_in(Interval::data(
            "R4 + L25R + Kaya + R4 Decrepify = 563.3",
            558..=569,
        ));
    s.observe_damage_since(m_combo, edge_foe)
        .by_ability(Ab::NETHER_BLAST)
        .assert_in(Interval::data(
            "Gleipnir +60 AoE (460u) hits edge_foe at 430u (402 dmg)",
            398..=406,
        ));

    // BKB enemy: takes reduced Magical damage (520 * 0.30952 = 161)!
    // AND owner death during 0.8s delay still detonates Nether Blast!
    s.advance(3.6.s());
    s.hero(pugna).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb_death = s.checkpoint();
    s.hero(pugna)
        .cast_on(Ab::NETHER_BLAST, arena_east(350))
        .until_cast();
    s.advance(200.ms());
    s.kill_credited(foe, pugna);
    s.wait_death(pugna);
    s.advance(800.ms());
    s.observe_damage_since(m_bkb_death, foe)
        .by_ability(Ab::NETHER_BLAST)
        .assert_in(Interval::data(
            "Nether Blast detonates after Pugna dies & hits BKB (520 * 0.30952 = 161)",
            158..=165,
        ));
    let _ = ARENA_WEST;
}

#[test]
fn pugna_decrepify_rank_sweep_enemy_ally_heal_amp_dispel_sr_linkens_lotus_bkb_l15r_and_l20l() {
    // Decrepify (W): mana 50/60/70/80, CD 16/13/10/7s, range 550/600/650/700,
    // duration 3.5s (+1.5s L20L `TalentSlot::of::<4>()` = 5.0s; S&Y 16% SR -> 2.94s),
    // Enemy: ethereal + disarmed, slow -45/-50/-55/-60% (L1 Sven 325 -> 178.75/162.5/146.25/130),
    //   MR cut -16/-24/-32/-40%, Basic-dispellable (Lotus), Linken's block, Lotus reflect.
    // Ally: ethereal, NO MR penalty, +10/15/20/25% heal amp (R4 Purification 300 * 1.25 = 375),
    //   +30% MS with L15R `TalentSlot::of::<3>()` (L1 Sven 325 -> 422.5), BKB overrides ethereal/disarm!
    let (mut s, [pugna, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(20)
            .skills(&[(Ab::DECREPIFY, 1), (Ab::NETHER_BLAST, 4)]),
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(7)
            .offset(0, -240)
            .skills(&[(Ab::PURIFICATION, 4)])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Decrepify!
    s.hero(pugna).cast_on(Ab::DECREPIFY, foe).until_cast();
    s.observe(foe).ethereal.assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("14s, just begun", 13.8.s()..=14.s()));
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(450));
    s.advance(100.ms());

    // 2. Rank sweep R1..R4 on enemy: mana 50/60/70/80, CD 16/13/10/7s, slow -45/-50/-55/-60%!
    for (rank, mana_cost, cd_ms, exp_ms_cents) in [
        (1u8, 50, 16_000u64, 17_875),
        (2, 60, 13_000, 16_250),
        (3, 70, 10_000, 14_625),
        (4, 80, 7_000, 13_000),
    ] {
        if rank > 1 {
            s.hero(pugna).learn(Ab::DECREPIFY, 1);
        }
        s.hero(pugna).refresh_hero(true, true);
        s.set_mana(pugna, 300);
        s.hero(pugna).cast_on(Ab::DECREPIFY, foe).until_cast();
        s.observe(pugna).mana.assert_in(Interval::data(
            "Decrepify mana 50/60/70/80",
            (300 - mana_cost - 2)..=(300 - mana_cost + 6),
        ));
        s.observe(pugna)
            .ability(Ab::DECREPIFY)
            .cooldown
            .assert_in(Interval::data(
                "Decrepify CD 16/13/10/7s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        s.observe(foe).ethereal.assert_true();
        s.observe(foe).disarmed.assert_true();
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Decrepify enemy slow -45/-50/-55/-60% on L1 Sven (325 MS)",
            Fixed::from_ratio(exp_ms_cents - 100, 100)..=Fixed::from_ratio(exp_ms_cents + 100, 100),
        ));
        if rank == 1 {
            // R1 duration 3.5s: active at +3.1s, gone at +3.8s!
            s.advance(3.1.s());
            s.observe(foe).ethereal.assert_true();
            s.advance(700.ms());
            s.observe(foe).ethereal.assert_false();
        } else if rank == 4 {
            // Basic dispel (Lotus self-cast) removes Decrepify immediately!
            s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
            s.observe(foe).ethereal.assert_false();
        } else {
            s.advance(3.8.s());
        }
    }

    // 3. Lotus Orb reflects Decrepify back onto Pugna!
    s.hero(pugna).refresh_hero(true, true);
    s.hero(pugna).cast_on(Ab::DECREPIFY, foe).until_cast();
    s.observe(foe).ethereal.assert_true();
    s.observe(pugna).ethereal.assert_true();
    s.advance(3.8.s());

    // 4. Status Resistance (S&Y 16% -> 3.5 * 0.84 = 2.94s): active at +2.6s, gone at +3.2s!
    s.hero(foe).item("item_sange_and_yasha");
    s.hero(pugna).refresh_hero(true, true);
    s.hero(pugna).cast_on(Ab::DECREPIFY, foe).until_cast();
    s.advance(2.6.s());
    s.observe(foe).ethereal.assert_true();
    s.advance(600.ms());
    s.observe(foe).ethereal.assert_false();

    // 5. Ally Decrepify: L15R (`TalentSlot::of::<3>()` +30% MS on Omni 310 -> 403), L20L (`TalentSlot::of::<4>()` +1.5s -> 5.0s),
    //    AND +25% heal amp (Omni R4 Purification 300 * 1.25 = 375)!
    s.hero(pugna)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.set_hp(ally, 400);
    s.hero(pugna).cast_on(Ab::DECREPIFY, ally).until_cast();
    s.observe(ally).ethereal.assert_true();
    s.observe(ally).move_speed.assert_in(Interval::data(
        "L15R +30% ally Decrepify MS on Omni (310 -> 403)",
        fx(400)..=fx(406),
    ));
    s.hero(ally).cast_on(Ab::PURIFICATION, ally).until_cast();
    s.observe(ally).hp.assert_in(Interval::data(
        "R4 Ally Decrepify +25% outgoing * +25% incoming heal amp on self Purification (300 * 1.5625 = 469 -> 871)",
        865..=878,
    ));
    // L20L 5.0s duration: still active at +4.4s (> 3.5s base!), gone at +5.3s!
    s.advance(4.2.s());
    s.observe(ally).ethereal.assert_true();
    s.advance(1.1.s());
    s.observe(ally).ethereal.assert_false();

    // 6. BKB ally is NOT made ethereal or disarmed by Decrepify!
    s.hero(pugna).refresh_hero(true, true);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(pugna).cast_on(Ab::DECREPIFY, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally).ethereal.assert_false();
    s.observe(ally).disarmed.assert_false();
    let _ = Ef::PUGNA_DECREPIFY;
}

#[test]
#[ignore = "pv3 RED: a dispel of debuffs takes Decrepify off an ally"]
fn decrepify_on_an_ally_is_a_buff_to_dispels() {
    let (mut s, [pugna, ally]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA).level(18).learn(Ab::DECREPIFY, 4),
        Seat::rad(HeroId::SVEN).east(300).level(20),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(pugna).cast_on(Ab::DECREPIFY, ally).until_cast();
    s.advance(300.ms());
    s.hero(ally).dispel(false, false);
    s.advance(100.ms());
    s.observe(ally).ethereal.assert_true();
    s.hero(ally).dispel(false, true);
    s.advance(100.ms());
    s.observe(ally).ethereal.assert_false();
}
