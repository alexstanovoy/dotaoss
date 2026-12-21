//! Section D: E — Flame Guard (`ember_spirit_flame_guard`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::ember_passive_vs_sven;

#[test]
fn flame_guard_rank_sweep_mana_cd_burn_dps_duration_and_barrier_absorption() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 65 / 80 / 95 / 110, CD = 32s, duration = 9 / 12 / 15 / 18s, radius = 500, tick = 0.2s.
    // DPS = 20 / 30 / 40 / 50 Magical, absorb_amount = 60 / 140 / 220 / 300 (70% of post-MR Magical dmg).
    for (rank, mana_cost, dps) in [(1u8, 65, 20), (2, 80, 30), (3, 95, 40), (4, 110, 50)] {
        let (mut s, [ember, sven]) = ember_passive_vs_sven(7, &[(Ab::FLAME_GUARD, rank)], 350);
        s.hero(ember).set_vitals(None, Some(200));
        s.hero(sven).item(ItemId::HEART);
        s.advance(100.ms());

        s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
        s.observe(ember).mana.assert_in(Interval::data(
            "Flame Guard mana cost + regen",
            (200 - mana_cost - 1)..=(200 - mana_cost + 2),
        ));
        s.observe(ember)
            .ability(Ab::FLAME_GUARD)
            .cooldown
            .assert_in(Interval::data("Flame Guard 32s CD", 30.s()..=32.s()));
        s.observe(ember).has_effect(Ef::FLAME_GUARD).assert_true();

        // Steady-state burn (Sven at 350u is outside 200u Immolation, inside 500u Flame Guard):
        // the window (1.1s, 2.1s] holds exactly 5 ticks of round(dps * 0.2 * 0.75) on L1 Sven in both
        // engines. The first tick's delay is pinned by `flame_guard_first_burn_tick_waits_for_aura_pickup`.
        s.advance(1.1.s());
        let m_steady = s.checkpoint();
        s.advance(1.s());
        s.observe_damage_since(m_steady, sven)
            .by_ability(Ab::FLAME_GUARD)
            .assert_eq(5 * ((dps * 15 + 50) / 100));
    }

    // 70% post-MR barrier absorption + barrier break on heavy Magical burst + Basic Dispel removes Flame Guard!
    // L7 Ember + Pipe (+30% MR -> ~50% total MR): Lina R4 Dragon Slave (245 raw) -> ~123 post-MR ->
    // 70% absorbed by barrier (~86) + 30% bleeds to HP (~37)!
    let (mut s2, [ember2, lina]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::FLAME_GUARD, 4)
            .item("item_pipe")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(7)
            .learn(Ab::DRAGON_SLAVE, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(ember2).cast(Ab::FLAME_GUARD).until_cast();
    s2.advance(100.ms());
    let m_hit = s2.checkpoint();
    s2.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(0))
        .until_cast();
    s2.advance(0.4.s());
    // 30% of ~123 post-MR = ~37 HP damage (without Flame Guard barrier would be ~123)!
    s2.observe_damage_since(m_hit, ember2)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Flame Guard absorbs 70% after Pipe MR (~37 bleeds)",
            28..=50,
        ));
    s2.observe(ember2).has_effect(Ef::FLAME_GUARD).assert_true();

    // Enemy basic dispel (purge = `dispel(false, true)`) removes Flame Guard buff immediately and stops burn!
    s2.hero(ember2).dispel(false, true);
    s2.advance(600.ms()); // > 0.5s linger_duration
    s2.observe(ember2)
        .has_effect(Ef::FLAME_GUARD)
        .assert_false();
    let m_post = s2.checkpoint();
    s2.advance(1.s());
    s2.observe_damage_since(m_post, lina)
        .by_ability(Ab::FLAME_GUARD)
        .assert_eq(0);
}

#[test]
fn flame_guard_talents_l10l_absorb_l15r_dps_bkb_and_gleipnir() {
    // L10L TalentSlot::of::<0>() (+165 absorb -> 465 at R4) + L15R TalentSlot::of::<3>() (+70% DPS -> 85 DPS at R4)!
    // Also verify Gleipnir (+60 AoE -> 560u) burns enemy at east(535), and BKB interaction!
    let (mut s, [ember, lina, far_sven]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(15)
            .learn(Ab::FLAME_GUARD, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(18)
            .learn(Ab::LAGUNA_BLADE, 3)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(535).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ember)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>());
    s.advance(100.ms());

    // Without Gleipnir: far_sven at 535u (> 500u) takes 0 Flame Guard burn; Lina at 350u takes 85 DPS!
    let m = s.checkpoint();
    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    s.advance(1.9.s());
    s.observe_damage_since(m, far_sven)
        .by_ability(Ab::FLAME_GUARD)
        .assert_eq(0);
    // L18 Lina MR = ~34% -> keep ~0.66; 85 DPS * 1.9s * 0.66 = ~88..112 Magical (9..10 ticks)!
    s.observe_damage_since(m, lina)
        .by_ability(Ab::FLAME_GUARD)
        .assert_in(Interval::data(
            "L15R +70% Flame Guard 85 DPS over 1.9s on L18 Lina (~95)",
            80..=118,
        ));

    // L10L +165 absorb -> 465 barrier absorbs 465 of Lina R3 Laguna Blade (~608 post-MR -> ~143 bleeds to HP;
    // without L10L only 300 absorbed -> ~308 bleeds to HP)!
    let m_lag = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, ember).until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_lag, ember)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "L10L 465 Flame Guard absorbs 465 of Laguna Blade (~143 bleeds)",
            135..=155,
        ));

    // With Gleipnir (+60 AoE -> 560u): far_sven at 535u IS burned by Flame Guard!
    s.hero(ember)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast(Ab::FLAME_GUARD)
        .until_cast();
    let m_gl = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_gl, far_sven)
        .by_ability(Ab::FLAME_GUARD)
        .assert_in(Interval::data(
            "Gleipnir +60 AoE Flame Guard burns Sven at 535u",
            70..=120,
        ));
}

#[test]
fn flame_guard_recast_refreshes_barrier_and_mid_buff_level_up_scales_dps() {
    // 1. Recasting Flame Guard after partial barrier depletion restores full barrier (300 at R4)!
    //    Use Lina R4 Dragon Slave (~175 post-MR -> depletes 122 of 300 barrier, leaving 178)
    //    then R3 Laguna Blade (850 raw -> ~608 post-MR; 70% = 425 > 300):
    //    - Full refreshed 300 barrier absorbs 300 -> ~308 bleeds to HP!
    //    - Unrefreshed 178 barrier would only absorb 178 -> ~430 would bleed to HP!
    let (mut s, [ember, lina]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::FLAME_GUARD, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(350)
            .level(18)
            .skills(&[(Ab::DRAGON_SLAVE, 4), (Ab::LAGUNA_BLADE, 3)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    s.advance(100.ms());
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(0.6.s());
    s.observe(ember).has_effect(Ef::FLAME_GUARD).assert_true();

    // Refresh + recast Flame Guard -> barrier restored back to full 300!
    s.hero(ember)
        .refresh_hero(true, true)
        .cast(Ab::FLAME_GUARD)
        .until_cast();
    s.advance(100.ms());
    let m_recast = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, ember).until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_recast, ember)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "Recast R4 Flame Guard restores full 300 barrier vs 690 R3 Laguna Blade (~508 - 300 = ~208 bleeds; unrefreshed would be ~330)",
            200..=218,
        ));

    // 2. Mid-buff level-up dynamically scales Flame Guard burn DPS from R1 (20 DPS) to R4 (50 DPS)!
    //    Advance 1.9s (between 0.2s tick boundaries -> 10 ticks: ~72 in Dota, 80 in dotaoss; R1 would be ~29)!
    let (mut s2, [ember2, sven2]) = ember_passive_vs_sven(7, &[(Ab::FLAME_GUARD, 1)], 300);
    s2.hero(ember2).cast(Ab::FLAME_GUARD).until_cast();
    s2.hero(ember2)
        .learn_ability_order(Ab::FLAME_GUARD)
        .learn_ability_order(Ab::FLAME_GUARD)
        .learn_ability_order(Ab::FLAME_GUARD);
    let m_lvl = s2.checkpoint();
    s2.advance(1.9.s());
    s2.observe_damage_since(m_lvl, sven2)
        .by_ability(Ab::FLAME_GUARD)
        .assert_in(Interval::data(
            "Mid-buff Flame Guard R1->R4 dynamically scales to R4 50 DPS (~72..80 over 1.9s vs R1 ~29)",
            62..=82,
        ));
}

#[test]
#[ignore = "pv3 RED: Flame Guard burns from the cast instead of after Dota's ~0.4s aura pickup (live Dota 7029: 0 at 0.3s, 8 at 0.5s, 728 total; dotaoss: 16, 24, 736)"]
fn flame_guard_first_burn_tick_waits_for_aura_pickup() {
    // Live Dota 7029 applies the burn through an aura (KV `linger_duration` 0.5): the first 0.2s tick
    // on a target already inside lands ~0.4s after the cast, so an 18s R4 Flame Guard plus the 0.5s
    // linger delivers 91 ticks * 8 = 728 on L1 Sven. dotaoss ticks from the cast (92 ticks = 736).
    let (mut s, [ember, sven]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::FLAME_GUARD, 4),
        Seat::dire(HeroId::SVEN).east(150).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ember).cast(Ab::FLAME_GUARD).until_cast();
    let m = s.checkpoint();
    s.observe(ember).has_effect(Ef::FLAME_GUARD).assert_true();
    s.advance(0.3.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::FLAME_GUARD)
        .assert_eq(0);
    s.advance(0.2.s());
    let m_rate = s.checkpoint();
    s.observe_damage_since(m, sven)
        .by_ability(Ab::FLAME_GUARD)
        .assert_eq(8);
    // Control: once burning, both engines tick round(50 * 0.2 * 0.75) = 8 every 0.2s (4 ticks by 1.3s).
    s.advance(0.8.s());
    s.observe_damage_since(m_rate, sven)
        .by_ability(Ab::FLAME_GUARD)
        .assert_eq(32);
    s.advance(17.7.s());
    s.observe_damage_since(m, sven)
        .by_ability(Ab::FLAME_GUARD)
        .assert_eq(728);
}
