//! Section B: Q — Impale (`nyx_assassin_impale`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::nyx_passive_vs;

#[test]
fn impale_rank_sweep_mana_cd_damage_and_stun_duration() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 90 / 100 / 110 / 120, CD = 17 / 15 / 13 / 11s,
    // impale_damage = 100 / 160 / 220 / 280 Magical, stun = 1.25 / 1.5 / 1.75 / 2.0s.
    // L1 Sven MR = 27% -> keep 0.73 -> exact Magical damage = 73 / 117 / 161 / 204!
    for (rank, mana_cost, cd_s, raw_dmg, stun_ms) in [
        (1u8, 90, 17u64, 100, 1250u64),
        (2, 100, 15, 160, 1500),
        (3, 110, 13, 220, 1750),
        (4, 120, 11, 280, 2000),
    ] {
        let (mut s, [nyx, sven]) = nyx_passive_vs(7, &[(Ab::NYX_IMPALE, rank)], HeroId::SVEN, 400);
        s.hero(nyx).set_vitals(None, Some(250));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(nyx)
            .cast_on(Ab::NYX_IMPALE, arena_east(400))
            .until_cast();
        s.observe(nyx).mana.assert_in(Interval::data(
            "Impale rank mana cost",
            (250 - mana_cost - 2)..=(250 - mana_cost + 3),
        ));
        s.observe(nyx)
            .ability(Ab::NYX_IMPALE)
            .cooldown
            .assert_in(Interval::data(
                "Impale rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // Travel 400u / 1600 = 0.25s -> check stunned at 0.4s after cast!
        s.advance(0.4.s());
        s.observe(sven).stunned.assert_true();
        let exp = (raw_dmg * 73 + 50) / 100;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::NYX_IMPALE)
            .assert_in(Interval::data(
                "Impale rank Magical damage on L1 Sven",
                (exp - 2)..=(exp + 2),
            ));

        // Still stunned 0.2s before stun end (relative to 0.25s impact), cleared 0.35s after!
        s.advance(Duration::from_millis(stun_ms - 350));
        s.observe(sven).stunned.assert_true();
        s.advance(550.ms());
        s.observe(sven).stunned.assert_false();
    }
}

#[test]
fn impale_talents_kaya_bkb_dormant_wakeup_dispel_sr_gleipnir_line_and_invis() {
    // 1. L10L TalentSlot::of::<0>() (+0.2s -> 2.2s stun) + L20L TalentSlot::of::<4>() (+140 -> 420 dmg) + Kaya (+6% -> 445.2 raw -> ~325 on Sven)
    //    + hits multiple targets in a line (including invisible enemy Nyx!)
    //    + BKB reduces Magical damage by 60% without stunning, and short immunity ending mid-Impale wakes dormant stun!
    let (mut s, [nyx, sven, invis_nyx]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(20)
            .learn(Ab::NYX_IMPALE, 4)
            .item("item_kaya"),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(600)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(nyx)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<4>());
    s.hero(invis_nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(150.ms());

    // Line hit: damages & stuns BOTH visible Sven (300u) and invisible Nyx (600u); L10L extends stun past 2.0s to 2.2s!
    let m1 = s.checkpoint();
    s.hero(nyx)
        .cast_on(Ab::NYX_IMPALE, arena_east(600))
        .until_cast();
    s.advance(0.45.s());
    s.observe(sven).stunned.assert_true();
    s.observe(invis_nyx).stunned.assert_true();
    s.observe_damage_since(m1, sven)
        .by_ability(Ab::NYX_IMPALE)
        .assert_in(Interval::data(
            "L20L + Kaya Impale on Sven (420*1.06*0.73 = ~325)",
            320..=332,
        ));
    s.observe_damage_since(m1, invis_nyx)
        .by_ability(Ab::NYX_IMPALE)
        .assert_in(Interval::data(
            "Impale hits invisible enemy in line (~300..335)",
            295..=340,
        ));
    // At ~2.05s after impact (2.15s after cast): STILL stunned due to L10L (+0.2s -> 2.2s), cleared by 2.65s!
    s.advance(1.70.s()); // 2.15s after cast (~2.05s after impact on 300u Sven)
    s.observe(sven).stunned.assert_true();
    s.advance(0.55.s()); // 2.70s after cast -> cleared!
    s.observe(sven).stunned.assert_false();

    // Real BKB: 420 * 1.06 * 0.73 * 0.4 = ~130 Magical without stunning!
    s.hero(nyx).refresh_hero(true, true);
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(nyx)
        .cast_on(Ab::NYX_IMPALE, arena_east(300))
        .until_cast();
    s.advance(0.4.s());
    s.observe(sven).stunned.assert_false();
    s.observe_damage_since(m_bkb, sven)
        .by_ability(Ab::NYX_IMPALE)
        .assert_in(Interval::data(
            "BKB reduces L20L+Kaya Impale to ~130 Magical",
            124..=136,
        ));

    // Short immunity (0.8s) ending mid-Impale wakes dormant stun!
    s.advance(9.5.s());
    s.hero(nyx).refresh_hero(true, true);
    s.hero(sven).spell_immune(0.8.s());
    s.hero(nyx)
        .cast_on(Ab::NYX_IMPALE, arena_east(300))
        .until_cast();
    s.advance(0.4.s());
    s.observe(sven).stunned.assert_false();
    s.advance(0.6.s()); // BKB expired at 0.8s -> dormant Impale stun wakes up!
    s.observe(sven).stunned.assert_true();

    // 2. Basic dispel does NOT clear Impale, Strong dispel DOES; SnY 16% SR shortens 2.0s -> 1.68s!
    let (mut s2, [nyx2, sven2]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(7)
            .learn(Ab::NYX_IMPALE, 4),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(nyx2)
        .cast_on(Ab::NYX_IMPALE, arena_east(400))
        .until_cast();
    s2.advance(0.45.s());
    s2.observe(sven2).stunned.assert_true();
    // Basic dispel does NOT remove Impale stun!
    s2.hero(sven2).dispel(false, false);
    s2.advance(100.ms());
    s2.observe(sven2).stunned.assert_true();
    // Wait to 1.85s after impact (> 1.68s SnY-shortened, < 2.0s base) -> stun already ended!
    s2.advance(1.55.s());
    s2.observe(sven2).stunned.assert_false();

    // Strong dispel clears Impale immediately!
    s2.hero(nyx2)
        .refresh_hero(true, true)
        .cast_on(Ab::NYX_IMPALE, arena_east(400))
        .until_cast();
    s2.advance(0.45.s());
    s2.observe(sven2).stunned.assert_true();
    s2.hero(sven2).dispel(true, false);
    s2.advance(100.ms());
    s2.observe(sven2).stunned.assert_false();
    let _ = Ef::NYX_IMPALE;
}

#[test]
fn impale_width_not_widened_by_gleipnir() {
    // Live Dota 7.42a build 7029: Impale's 140 width is NOT widened by Gleipnir (+60 AoE) despite KV
    // `affected_by_aoe_increase = 1`: an enemy at perpendicular offset y=-175 still misses even with Gleipnir.
    let (mut s, [nyx, sven]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(7)
            .learn(Ab::NYX_IMPALE, 4)
            .item("item_gungir"),
        Seat::dire(HeroId::SVEN)
            .at(offset(ARENA_WEST, 350, -160))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // In-test control: at perpendicular offset y=-160 (inside 140 width + 24 hull; both engines also
    // miss at y=-170 without Gleipnir), Impale hits Sven in BOTH engines -- this pins the base width.
    s.hero(nyx)
        .cast_on(Ab::NYX_IMPALE, arena_east(400))
        .until_cast();
    s.advance(0.45.s());
    s.observe(sven).stunned.assert_true();

    // Move Sven to perpendicular offset y=-175 (> 140 base + 24 hull, < 200 widened + 24 hull):
    // even with Gleipnir equipped, live Dota 7029 misses (stunned == false).
    s.advance(2.3.s());
    s.hero(sven).at(offset(ARENA_WEST, 350, -175)).hold();
    s.hero(nyx)
        .refresh_hero(true, true)
        .cast_on(Ab::NYX_IMPALE, arena_east(400))
        .until_cast();
    s.advance(0.45.s());
    s.observe(sven).stunned.assert_false();
}

/// The spikes leave Nyx forward, so an enemy close behind him stands.
#[test]
#[ignore = "pv3 RED: Impale spares an enemy 130 behind Nyx (dotaoss stuns him)"]
fn impale_spares_an_enemy_behind_nyx() {
    let (mut s, [nyx, ahead, behind]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(10)
            .learn(Ab::NYX_IMPALE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
        Seat::dire(HeroId::AXE).east(-130).passive(),
    ])
    .build();
    s.hero(nyx)
        .cast_on(Ab::NYX_IMPALE, arena_east(300))
        .until_cast();
    s.advance(600.ms());
    s.observe(ahead).stunned.assert_true();
    s.observe(behind).stunned.assert_false();
}
