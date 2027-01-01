//! Section B: Q — Dark Pact (`slark_dark_pact`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{quiet, sturdy};
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::slark_passive_vs;

#[test]
fn dark_pact_rank_sweep_mana_cd_timeline_non_lethal_self_dmg_and_strong_dispel() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 65, CD = 9 / 8 / 7 / 6s, delay = 1.5s, 10 pulses over 1.0s (pulse_duration=1, interval=0.1s),
    // radius = 325, total_damage = 75 / 150 / 225 / 300 Magical, self_damage_pct = 30% (non-lethal!).
    // L1 Sven MR = 27% -> keep 0.73 -> exact total = 55 / 110 / 164 / 219!
    for (rank, cd_s, raw_total) in [(1u8, 9u64, 75), (2, 8, 150), (3, 7, 225), (4, 6, 300)] {
        let (mut s, [slark, sven]) =
            slark_passive_vs(7, &[(Ab::DARK_PACT, rank)], HeroId::SVEN, 250);
        s.hero(slark).set_vitals(Some(1), Some(200));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(slark).cast(Ab::DARK_PACT).until_cast();
        s.observe(slark)
            .mana
            .assert_in(Interval::data("Dark Pact 65 mana cost", 134..=137));
        s.observe(slark)
            .ability(Ab::DARK_PACT)
            .cooldown
            .assert_in(Interval::data(
                "Dark Pact rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Stun Slark during 1.5s delay: STILL stunned at 1.3s, zero damage yet!
        s.hero(sven).control(slark, ControlKind::Stun, 4.s());
        s.advance(1.25.s());
        s.observe(slark).stunned.assert_true();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::DARK_PACT)
            .assert_eq(0);

        // Mid-pulse at 2.0s (0.5s into 1.0s pulse_duration): Strong dispel cleared stun, partial damage dealt!
        s.advance(0.75.s());
        s.observe(slark).stunned.assert_false();
        let exp = (raw_total * 73 + 50) / 100;
        s.observe_damage_since(m, sven)
            .by_ability(Ab::DARK_PACT)
            .assert_in(Interval::data(
                "Dark Pact mid-pulse partial damage (~50%)",
                (exp * 25 / 100)..=(exp * 80 / 100),
            ));

        // After 2.8s total (> 1.5s + 1.0s): all 10 pulses finished, Slark STILL ALIVE despite starting at 1 HP!
        s.advance(0.8.s());
        s.observe(slark).alive.assert_true();
        s.observe_damage_since(m, sven)
            .by_ability(Ab::DARK_PACT)
            .assert_in(Interval::data(
                "Dark Pact 10-pulse total Magical damage on L1 Sven",
                (exp - 5)..=(exp + 10),
            ));
    }
}

#[test]
fn dark_pact_talents_kaya_bkb_gleipnir_death_cancel_and_mid_delay_amp_probe() {
    // 1. L10R TalentSlot::of::<1>() (-0.75s CD -> 5.25s at R4) + L15R TalentSlot::of::<3>() (+70 dmg -> 370)
    //    + Kaya (+6% -> 392.2 raw -> ~286 on Sven) + Gleipnir (+60 AoE -> 385u hits Sven at 360u)
    //    + BKB reduces damage by 60% (~114)!
    let (mut s, [slark, sven]) = TestServer::arena([
        Seat::rad(HeroId::SLARK)
            .level(15)
            .learn(Ab::DARK_PACT, 4)
            .item("item_kaya")
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(360) // outside base 325 radius, inside Gleipnir 385 radius!
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(slark)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>());
    s.advance(100.ms());

    // Without Gleipnir: 360u > 325u -> misses Sven! Check L10R CD = 5.25s!
    let m0 = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.observe(slark)
        .ability(Ab::DARK_PACT)
        .cooldown
        .assert_in(Interval::data(
            "L10R cuts R4 Dark Pact CD 6s -> 5.25s",
            4.9.s()..=5.35.s(),
        ));
    s.advance(2.7.s());
    s.observe_damage_since(m0, sven)
        .by_ability(Ab::DARK_PACT)
        .assert_eq(0);

    // With Gleipnir (+60 AoE -> 385u): hits Sven at 360u for 370*1.06*0.73 = ~286 Magical!
    s.hero(slark).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(m_gl, sven)
        .by_ability(Ab::DARK_PACT)
        .assert_in(Interval::data(
            "Gleipnir + L15R + Kaya Dark Pact hits Sven at 360u (~286)",
            275..=305,
        ));

    // Under BKB: takes 60%-reduced Magical damage (~114)!
    s.hero(slark).refresh_hero(true, true);
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(m_bkb, sven)
        .by_ability(Ab::DARK_PACT)
        .assert_in(Interval::data(
            "BKB reduces L15R+Kaya Dark Pact by 60% (~114)",
            120..=120,
        ));

    // 2. Caster dying during the 1.5s delay cancels Dark Pact completely (0 damage to enemy)!
    let (mut s2, [slark2, sven2]) = slark_passive_vs(7, &[(Ab::DARK_PACT, 4)], HeroId::SVEN, 200);
    let m_dead = s2.checkpoint();
    s2.hero(slark2).cast(Ab::DARK_PACT).until_cast();
    s2.advance(0.4.s());
    s2.deal_damage(sven2, slark2, 10_000, DamageKind::Pure);
    s2.wait_death(slark2);
    s2.advance(2.4.s());
    s2.observe_damage_since(m_dead, sven2)
        .by_ability(Ab::DARK_PACT)
        .assert_eq(0);
    let _ = Ef::DARK_PACT;
}

#[test]
fn dark_pact_mid_delay_kaya_spell_amp_is_dynamic() {
    // Live Dota 7.42a build 7029: Kaya picked up 0.3s into Dark Pact's 1.5s delay amplifies all
    // 10 pulses exactly like Kaya held from the cast (240 on L1 Sven, 220 without).
    let (mut s, [slark, sven]) = slark_passive_vs(7, &[(Ab::DARK_PACT, 4)], HeroId::SVEN, 200);
    // Control 1: R4 Dark Pact without Kaya: 10 pulses of 30 raw on L1 Sven = 220 in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(m_ctrl, sven)
        .by_ability(Ab::DARK_PACT)
        .assert_eq(220);
    // Kaya picked up 0.3s into the 1.5s delay: live Dota 7029 amplifies every pulse (240).
    s.hero(slark).refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    s.advance(100.ms());
    let m_mid = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(0.3.s());
    s.hero(slark).item("item_kaya");
    s.advance(2.5.s());
    s.observe_damage_since(m_mid, sven)
        .by_ability(Ab::DARK_PACT)
        .assert_eq(240);
    // Control 2: with Kaya already held at the cast both engines deal the same 240.
    s.hero(slark).refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    s.advance(100.ms());
    let m_held = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m_held, sven)
        .by_ability(Ab::DARK_PACT)
        .assert_eq(240);
}

/// Live Dota 7029: Dark Pact truncates per-pulse damage on 0% MR lane creeps across ranks 1..3
/// (`floor(75/10)*10 = 70`, `150`, `floor(225/10)*10 = 220`).
#[test]
fn dark_pact_rank_one_two_and_three_exact_damage_on_zero_mr_creep() {
    use dotaoss_proto::Team;
    use dotaoss_testkit::{arena_east, arena_offset};

    let (mut s, [slark, _sven]) = slark_passive_vs(7, &[(Ab::DARK_PACT, 1)], HeroId::SVEN, 1200);
    let c1 = s.spawn_demo_melee_creep(slark, Team::Dire, arena_east(120));
    s.unit(c1).hold();
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m1, c1)
        .by_ability(Ab::DARK_PACT)
        .assert_in(Interval::data(
            "R1 Dark Pact 10 * floor(7.5) = 70 on 0% MR creep",
            69..=71,
        ));

    let c2 = s.spawn_demo_melee_creep(slark, Team::Dire, arena_east(-120));
    s.unit(c2).hold();
    s.hero(slark)
        .learn(Ab::DARK_PACT, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m2, c2)
        .by_ability(Ab::DARK_PACT)
        .assert_in(Interval::data(
            "R2 Dark Pact 10 * 15 = 150 on 0% MR creep",
            149..=151,
        ));

    let c3 = s.spawn_demo_melee_creep(slark, Team::Dire, arena_offset(0, 140));
    s.unit(c3).hold();
    s.hero(slark)
        .learn(Ab::DARK_PACT, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m3, c3)
        .by_ability(Ab::DARK_PACT)
        .assert_in(Interval::data(
            "R3 Dark Pact 10 * floor(22.5) = 220 on 0% MR creep",
            219..=226,
        ));
}

#[test]
#[ignore = "pv3 RED: a second Dark Pact runs beside the first (live 20 pulses, 420; dotaoss 210)"]
fn dark_pact_cast_again_within_its_delay_runs_beside_the_first() {
    // Live: a Refresher cast half a second after the first; 20 pulses of 21 on level 20 Axe.
    let (mut s, [slark, axe]) = TestServer::arena([
        quiet(
            Seat::rad(HeroId::SLARK)
                .level(20)
                .learn(Ab::DARK_PACT, 4)
                .item(ItemId::HEART),
        ),
        sturdy(HeroId::AXE, 200),
    ])
    .build();
    // Control: one cast is ten pulses.
    let single = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(3.s());
    s.observe_damage_since(single, axe).total().assert_eq(210);

    s.hero(slark).refresh_hero(true, true);
    let double = s.checkpoint();
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(500.ms());
    s.hero(slark).refresh_hero(true, true);
    s.hero(slark).cast(Ab::DARK_PACT).until_cast();
    s.advance(3.s());
    s.observe_damage_since(double, axe).total().assert_eq(420);
}

#[test]
#[ignore = "pv3 RED: Dark Pact deals all the damage its rank lists (75 and 225; live 70 and 220, a Dota bug; dotaoss 70 and 220)"]
fn dark_pact_deals_all_of_the_damage_its_rank_lists() {
    // Live Dota is wrong here as well: it cuts a pulse of 7.5 to 7, and rank 1 does 70 of the 75
    // that the script and the tooltip give it. Rank 3 does 220 of its 225.
    for (rank, listed) in [(1, 75), (3, 225)] {
        let (mut s, [slark, _]) = TestServer::arena([
            quiet(
                Seat::rad(HeroId::SLARK)
                    .level(20)
                    .learn(Ab::DARK_PACT, rank),
            ),
            sturdy(HeroId::AXE, 1500),
        ])
        .build();
        // A lane creep has no magic resistance.
        let creep = s.spawn_demo_melee_creep(slark, Team::Dire, arena_east(200));
        let cast = s.checkpoint();
        s.hero(slark).cast(Ab::DARK_PACT).until_cast();
        s.advance(3.s());
        s.observe_damage_since(cast, creep)
            .by(Ab::DARK_PACT)
            .assert_eq(listed);
    }
}
