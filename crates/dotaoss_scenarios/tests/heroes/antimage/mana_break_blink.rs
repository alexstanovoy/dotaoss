//! Mana Break (`antimage_mana_break`), Aghanim's Scepter Empowered Mana Break, and
//! Blink (`antimage_blink`) tests for Anti-Mage (`npc_dota_hero_antimage`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, StatusFlags, TalentSlot, Team,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{am_vs_sven, fx};

#[test]
fn mana_break_ranks_1_to_4_burn_total_damage_and_l10l_talent() {
    // Mana Break: mana_per_hit = 25/30/35/40, mana_per_hit_pct = 1.8/2.7/3.6/4.5%,
    // percent_damage_per_burn = 65% (+10% L10L TalentSlot::of::<0>() -> 75%).
    // Ranged target (L1 Lina: 28 INT -> 411 base mana + 425 Soul Booster = 836; 3.5 armor -> 0.82645
    // phys mult; 0 innate melee damage block).
    // L10 AM base attack dmg = 79..83 (avg 81) * 0.82645 = 65.3..68.6 (avg 66.9).
    // Live Dota 7029 folds Mana Break physical bonus into attack damage (* 0.65 * 0.82645 = 0.5372):
    //   R1 (burn 40.05 -> +21.5): total ~88.5 (85..=92)
    //   R2 (burn 52.57 -> +28.2): total ~95.2 (92..=99)
    //   R3 (burn 65.10 -> +35.0): total ~101.9 (98..=105)
    //   R4 (burn 77.62 -> +41.7): total ~108.6 (105..=112)
    //   R4 + L10L (75% -> +48.1): total ~115.0 (111..=119).
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 1)]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(120)
            .items(["item_soul_booster", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(foe).max_mana.assert_eq(836);

    let cases = [
        (1, 836 - 41..=836 - 39, 85..=92),
        (2, 836 - 54..=836 - 51, 92..=99),
        (3, 836 - 66..=836 - 64, 98..=105),
        (4, 836 - 79..=836 - 76, 105..=112),
    ];
    for (rank, exp_mana, exp_total_dmg) in cases {
        if rank > 1 {
            s.hero(am).learn(Ab::MANA_BREAK, 1);
        }
        s.hero(foe).refresh_hero(false, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(am).attack(foe).until_hit_on(foe);
        s.hero(am).stop();
        s.observe(foe)
            .mana
            .assert_in(Interval::data(&format!("R{rank} remaining mana"), exp_mana));
        s.observe_damage_since(mk, foe).assert_in(Interval::data(
            &format!("R{rank} attack + Mana Break total dmg"),
            exp_total_dmg,
        ));
    }

    // Learn L10L (+10% damage per burn -> 75%): +6.4 extra dmg over R4 -> ~115 total.
    s.hero(am).talent(TalentSlot::of::<0>());
    s.hero(foe).refresh_hero(false, true);
    s.advance(100.ms());
    let mk = s.checkpoint();
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "R4 + L10L (75%) attack + Mana Break total dmg ~115",
        111..=119,
    ));
}

#[test]
fn mana_break_partial_mana_zero_mana_bkb_break_and_manta_illusion_burn() {
    // Ranged L1 Lina target (3.5 armor -> 0.82645 phys mult, 0 innate block, max_mana = 836):
    // L10 AM + Manta (105..109, avg 107) * 0.82645 = 86.8..90.1 (avg 88.4) pure attack dmg.
    // 1. Partial mana (20 mana left): burns 20 (+10.7 dmg) -> total ~99 (96..=103).
    // 2. Zero mana: pure attack dmg only (~88.4 -> 85..=92).
    // 3. BKB blocks Mana Break burn.
    // 4. Break suppresses Mana Break burn.
    // 5. Manta illusion burns 25% of R4 Mana Break (77.6 * 0.25 = 19.4 -> 836 - 19 = 817).
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 4)])
            .item("item_manta"),
        Seat::dire(HeroId::LINA).level(1).east(260).items([
            "item_soul_booster",
            "item_black_king_bar",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.hero(am).at(arena_east(160)).hold();
    s.advance(100.ms());

    // Partial mana (20): burns to 0, deals ~88.4 attack + 10.7 Mana Break = ~99.
    s.set_mana(foe, 20);
    let m1 = s.checkpoint();
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe)
        .mana
        .assert_in(Interval::data("drained to 0", 0..=2));
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "20 mana burned: attack (~88.4) + Mana Break (~10.7) = ~99",
        96..=103,
    ));

    // Zero mana: pure attack dmg only (~88.4).
    s.set_mana(foe, 0);
    let m2 = s.checkpoint();
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe_damage_since(m2, foe).assert_in(Interval::data(
        "0 mana: pure attack dmg only (~88.4)",
        85..=92,
    ));

    // BKB blocks Mana Break burn.
    s.hero(foe).refresh_hero(false, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe).mana.assert_in(Interval::data(
        "BKB prevents burn (836 - 50 BKB = 786)",
        784..=836,
    ));
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);

    // Break suppresses Mana Break burn.
    s.hero(foe).refresh_hero(false, true);
    s.hero(foe).control(am, ControlKind::Break, 3.s());
    s.advance(100.ms());
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe)
        .mana
        .assert_in(Interval::data("Break prevents burn", 834..=836));
    s.wait_status_end(am, StatusFlags::BROKEN);

    // Manta illusion burns 25% of R4 Mana Break (77.6 * 0.25 = 19.4 -> 817 remaining).
    s.hero(am).at(ARENA_WEST).hold();
    s.advance(100.ms());
    s.hero(am).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(am, 0);
    let ill1 = s.illusion(am, 1);
    s.unit(ill1).at(arena_offset(0, 240)).hold();
    s.unit(ill0).at(arena_east(160)).hold();
    s.advance(100.ms());
    s.hero(foe).refresh_hero(false, true);
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).at(arena_offset(0, -240)).hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "Manta illusion 25% Mana Break leaves 836 - 19.4 = 817",
        814..=819,
    ));
}

#[test]
fn mana_break_manta_illusion_damage_not_double_penalized() {
    // Ranged L1 Lina target (3.5 armor -> 0.82645 phys mult, 0 innate block) with 2x Soul Booster +
    // Heart: max_mana = 411 + 850 = 1261 -> R4 illusion burn = (40 + 56.75) * 0.25 = 24.19 mana.
    // L10 AM + Manta (105..109, avg 107) melee illusion 33% attack dmg on 3.5 armor = 29.2
    // (27..=32). Live Dota 7029 deals full 65% of burned mana as Physical dmg (+13.0) -> total
    // ~42.2 (39..=45).
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 4)])
            .item("item_manta"),
        Seat::dire(HeroId::LINA).level(1).east(350).items([
            "item_soul_booster",
            "item_soul_booster",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(foe).max_mana.assert_eq(1261);

    s.hero(am).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(am, 0);
    let ill1 = s.illusion(am, 1);
    s.unit(ill1).at(arena_offset(0, 240)).hold();
    s.unit(ill0).at(arena_east(180)).hold();
    s.advance(100.ms());

    // Control: 0-mana Lina hit by Manta illusion = ~29.2 attack dmg.
    s.set_mana(foe, 0);
    let m0 = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).at(arena_east(180)).hold();
    s.observe_damage_since(m0, foe).assert_in(Interval::data(
        "0-mana Manta illusion attack control (~29.2)",
        26..=32,
    ));

    // Full-mana Lina hit by Manta illusion: burns 24.2 mana -> 1237, deals ~29.2 + ~13.0 = ~42 total!
    s.hero(foe).refresh_hero(false, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).at(arena_east(180)).hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "Illusion burns 24.2 mana from 1261 -> 1237",
        1235..=1239,
    ));
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Full-mana Manta illusion hit: attack (~29.2) + full Mana Break (~13.0) = ~42",
        38..=46,
    ));
}

#[test]
fn scepter_empowered_mana_break_20pct_burn_mana_lock_strong_dispel_and_bkb_override() {
    // Aghanim's Scepter:
    // - Passive +1.5% max mana burn (R4: 4.5% -> 6.0%)
    // - Blink grants 5.0s Empowered Mana Break (+20% max mana burn -> 26% + 40 flat)
    // - Next hit consumes buff, deals 65% of burn as Physical dmg, and applies 6.0s undispellable
    //   Empowered Mana Break debuff locking ALL mana regen & mana gain (Arcane Boots).
    // - Strong Dispel (Aphotic Shield) does NOT remove mana lock, while BKB suppresses it.
    // Target: ranged L1 Lina (3.5 armor -> 0.82645 phys mult, 0 innate block) + 4 Soul Boosters (1700)
    // + Arcane Boots (150) + base 411 = 2261 max mana.
    // Burn = 40 + 2261 * 0.26 = 627.86 -> remaining mana = 2261 - 628 = 1633.
    // Physical dmg = ~66.9 attack + 627.86 * 0.65 * 0.82645 (337.3) = ~404 total.
    let (mut s, [am, foe, ab]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 4), (Ab::ANTIMAGE_BLINK, 4)])
            .scepter(),
        Seat::dire(HeroId::LINA).level(1).east(200).items([
            "item_soul_booster",
            "item_soul_booster",
            "item_soul_booster",
            "item_soul_booster",
            "item_arcane_boots",
            "item_black_king_bar",
        ]),
        Seat::dire(HeroId::ABADDON)
            .east(450)
            .learn(Ab::APHOTIC_SHIELD, 1),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(foe).max_mana.assert_eq(2261);

    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(120))
        .until_effect(am, Ef::EMPOWERED_MANA_BREAK);
    let mk = s.checkpoint();
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(am)
        .has_effect(Ef::EMPOWERED_MANA_BREAK)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::EMPOWERED_MANA_BREAK_DEBUFF)
        .assert_true();

    s.observe(foe).mana.assert_in(Interval::data(
        "Empowered Mana Break leaves 2261 - 628 = 1633 mana",
        1630..=1636,
    ));
    s.observe_damage_since(mk, foe).assert_in(Interval::data(
        "Empowered Mana Break total hit (~67 attack + ~337 burn = ~404)",
        398..=412,
    ));

    // Strong Dispel (Aphotic Shield) does NOT remove mana lock; Arcane Boots restores 0 mana.
    s.hero(ab).cast_on(Ab::APHOTIC_SHIELD, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::EMPOWERED_MANA_BREAK_DEBUFF)
        .assert_true();
    s.hero(foe).use_item("item_arcane_boots").until_cast();
    s.advance(1.0.s());
    s.observe(foe).mana.assert_in(Interval::data(
        "Mana locked at 1633 despite Arcane Boots and 1.0s elapsed",
        1630..=1636,
    ));

    // Activating BKB suppresses mana lock, allowing Arcane Boots (+150 mana - 50 BKB = +100 -> 1733).
    s.hero(foe).refresh_hero(true, false);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).use_item("item_arcane_boots").until_cast();
    s.advance(200.ms());
    s.observe(foe).mana.assert_in(Interval::data(
        "BKB lifts mana lock so Arcane Boots restores mana (1633 - 50 + 150 = 1733)",
        1725..=1745,
    ));
}

#[test]
fn scepter_empowered_mana_break_blocks_arcane_blink_and_does_not_consume_on_manaless_creep() {
    // 1. Attacking a mana-less melee creep does NOT consume Empowered Mana Break.
    // 2. Empowered Mana Break debuff blocks Arcane Blink mana restoration (L1 Lina + Arcane Blink = 711 max mana,
    //    empowered burn 40 + 711*0.26 = 225 -> remaining 486..487, unchanged after Arcane Blink!).
    let (mut s, [am, lina]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(18)
            .skills(&[(Ab::MANA_BREAK, 4), (Ab::ANTIMAGE_BLINK, 4)])
            .scepter(),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(260)
            .items(["item_arcane_blink", "item_heart"]),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(am, Team::Dire, arena_east(120));
    s.advance(100.ms());

    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(200))
        .until_effect(am, Ef::EMPOWERED_MANA_BREAK);
    s.hero(am).attack(creep).until_hit_on(creep);
    s.hero(am).stop();
    s.observe(am)
        .has_effect(Ef::EMPOWERED_MANA_BREAK)
        .assert_true();

    s.hero(am).attack(lina).until_hit_on(lina);
    s.hero(am).stop();
    s.observe(am)
        .has_effect(Ef::EMPOWERED_MANA_BREAK)
        .assert_false();
    s.observe(lina)
        .has_effect(Ef::EMPOWERED_MANA_BREAK_DEBUFF)
        .assert_true();
    s.observe(lina).mana.assert_in(Interval::data(
        "Lina mana after empowered burn ~487",
        484..=490,
    ));

    s.advance(3.1.s());
    s.hero(lina)
        .use_item_on("item_arcane_blink", arena_east(500))
        .until_cast();
    s.observe(lina).pos.assert_within(
        arena_east(500),
        Interval::data("Lina blinked with Arcane Blink", fx(0)..=fx(24)),
    );
    s.observe(lina).mana.assert_in(Interval::data(
        "Arcane Blink mana gain blocked (~487)",
        484..=490,
    ));
}

#[test]
fn scepter_empowered_mana_break_buff_is_undispellable() {
    // Live Dota 7029: Blinking with Scepter grants `modifier_antimage_empowered_mana_break`, which
    // survives Basic Dispel (`s.dispel(am, false, true)` -> still `true`).
    let (mut s, [am, _]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 4), (Ab::ANTIMAGE_BLINK, 4)])
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::SVEN).level(1).east(300),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // In-test control passing in both engines: Blink grants the buff.
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(120))
        .until_effect(am, Ef::EMPOWERED_MANA_BREAK);
    s.observe(am)
        .has_effect(Ef::EMPOWERED_MANA_BREAK)
        .assert_true();

    // Basic Dispel on AM: Empowered Mana Break stays (live Dota 7029).
    s.dispel(am, false, true);
    s.observe(am)
        .has_effect(Ef::EMPOWERED_MANA_BREAK)
        .assert_true();
}

#[test]
fn scepter_empowered_mana_break_backpack_scepter_mid_buff_reverts_to_normal_burn() {
    // Both live Dota 7029 and dotaoss: Blinking with Scepter grants Empowered Mana Break,
    // but backpacking Scepter before attacking disables the +20% burn and 6s mana lock
    // (reverts to normal R4 burn: 1117 - (40 + 1117*0.045) = 1027 remaining mana, no lock debuff).
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 4), (Ab::ANTIMAGE_BLINK, 4)])
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::SVEN).level(1).east(200).items([
            "item_soul_booster",
            "item_soul_booster",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(foe).max_mana.assert_eq(1117);

    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(120))
        .until_effect(am, Ef::EMPOWERED_MANA_BREAK);
    s.hero(am).backpack("item_ultimate_scepter", 0);
    s.advance(100.ms());
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(foe)
        .has_effect(Ef::EMPOWERED_MANA_BREAK_DEBUFF)
        .assert_false();
    s.observe(foe).mana.assert_in(Interval::data(
        "Backpacked Scepter reverts to normal R4 burn: 1117 - 90 = 1027",
        1024..=1030,
    ));
}

#[test]
fn blink_ranks_1_to_4_range_clamp_min_range_cd_mana_talents_and_aether_lens() {
    // Blink: cast point 0.4s, range 875/950/1025/1100 (+125 L20R -> 1225; +200 Aether Lens -> 1425),
    // min_blink_range 200, CD 10.5/9/7.5/6s (-1s L25R -> 5s), mana 60/55/50/45.
    let (mut s, [am, _]) = am_vs_sven(25, &[(Ab::ANTIMAGE_BLINK, 1)], 1500);
    s.advance(100.ms());
    s.observe(am).max_mana.assert_eq(735);

    // 1. Short cast (50u east) jumps min_blink_range = 200u east!
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(50))
        .until_cast();
    s.observe(am).pos.assert_within(
        arena_east(200),
        Interval::data("min_blink_range = 200u", fx(0)..=fx(8)),
    );
    s.observe(am)
        .mana
        .assert_in(Interval::data("R1 Blink mana 735 - 60 = 675", 674..=678));
    s.observe(am)
        .ability(Ab::ANTIMAGE_BLINK)
        .cooldown
        .assert_in(Interval::data("R1 Blink CD 10.5s", 10.1.s()..=10.6.s()));

    // 2. Overshoot clamp at R1..R4 (cast at east(2500) from ARENA_WEST -> lands at exact 875/950/1025/1100).
    let ranks = [
        (1, 875, 10.1.s()..=10.6.s()),
        (2, 950, 8.6.s()..=9.1.s()),
        (3, 1025, 7.1.s()..=7.6.s()),
        (4, 1100, 5.6.s()..=6.1.s()),
    ];
    for (rank, max_r, cd_range) in ranks {
        if rank > 1 {
            s.hero(am).learn(Ab::ANTIMAGE_BLINK, 1);
        }
        s.hero(am).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(am)
            .cast_on(Ab::ANTIMAGE_BLINK, arena_east(2500))
            .until_cast();
        s.observe(am).pos.assert_within(
            arena_east(max_r),
            Interval::data(
                &format!("R{rank} Blink overshoot clamp {max_r}u"),
                fx(0)..=fx(8),
            ),
        );
        s.observe(am)
            .ability(Ab::ANTIMAGE_BLINK)
            .cooldown
            .assert_in(Interval::data(&format!("R{rank} Blink CD"), cd_range));
    }

    // 3. L20R (+125 range -> 1225u) + L25R (-1s CD -> 5.0s).
    s.hero(am)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(2500))
        .until_cast();
    s.observe(am).pos.assert_within(
        arena_east(1225),
        Interval::data("R4 + L20R Blink max range 1225u", fx(0)..=fx(8)),
    );
    s.observe(am)
        .ability(Ab::ANTIMAGE_BLINK)
        .cooldown
        .assert_in(Interval::data("R4 + L25R Blink CD 5.0s", 4.6.s()..=5.1.s()));

    // 4. Aether Lens (+200 cast range in 7.42a -> 1225 + 200 = 1425u).
    s.hero(am)
        .at(ARENA_WEST)
        .hold()
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(2500))
        .until_cast();
    s.observe(am).pos.assert_within(
        arena_east(1425),
        Interval::data("R4 + L20R + Aether Lens Blink range 1425u", fx(0)..=fx(8)),
    );
}

#[test]
fn blink_disjoints_projectile_and_is_blocked_by_root() {
    // 1. Root disables Blink (`ROOT_DISABLES`).
    // 2. Blink disjoints Sven's Storm Bolt mid-flight (0 damage, not stunned).
    let (mut s, [am, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::ANTIMAGE_BLINK, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(6)
            .east(600)
            .skills(&[(Ab::STORM_BOLT, 1)]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(sven).control(am, ControlKind::Root, 2.s());
    s.advance(100.ms());
    s.observe(am).rooted.assert_true();
    s.hero(am)
        .try_cast_on(Ab::ANTIMAGE_BLINK, arena_east(400))
        .expect_any_rejected();
    s.observe(am)
        .ability(Ab::ANTIMAGE_BLINK)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.wait_status_end(am, StatusFlags::ROOTED);

    let mk = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, am).until_cast();
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(1100))
        .until_cast();
    s.advance(1.5.s());
    s.observe(am).stunned.assert_false();
    s.observe_damage_since(mk, am)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);
}

#[test]
fn blink_cast_point_cancelled_by_hex_and_silence_blocks_blink() {
    // 1. Hexing Anti-Mage during Blink's 0.4s cast point cancels cast with 0 cooldown and no movement.
    // 2. Silencing Anti-Mage blocks Blink outright with 0 cooldown.
    let (mut s, [am, lion]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::ANTIMAGE_BLINK, 4)]),
        Seat::dire(HeroId::LION)
            .level(6)
            .east(300)
            .skills(&[(Ab::HEX, 1)]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(am).cast_on(Ab::ANTIMAGE_BLINK, arena_east(900));
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::HEX, am).until_cast();
    s.advance(500.ms());
    s.observe(am)
        .ability(Ab::ANTIMAGE_BLINK)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(am).pos.assert_within(
        ARENA_WEST,
        Interval::data("Hexed during 0.4s cast point cancels Blink", fx(0)..=fx(24)),
    );
    s.wait_status_end(am, StatusFlags::HEXED);

    s.hero(lion).control(am, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(am).silenced.assert_true();
    s.hero(am)
        .try_cast_on(Ab::ANTIMAGE_BLINK, arena_east(600))
        .allow_rejected();
    s.advance(500.ms());
    s.observe(am)
        .ability(Ab::ANTIMAGE_BLINK)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(am).pos.assert_within(
        ARENA_WEST,
        Interval::data("Silenced AM stays at ARENA_WEST", fx(0)..=fx(24)),
    );
}

#[test]
fn scepter_blink_grants_empowered_mana_break_even_without_mana_break_learned() {
    // Live Dota 7029: Blinking with Aghanim's Scepter grants `modifier_antimage_empowered_mana_break`
    // even when Mana Break is level 0.
    let (mut s, [am, _]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::ANTIMAGE_BLINK, 4)
            .scepter(),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(am).ability(Ab::MANA_BREAK).level.assert_eq(0);
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(300))
        .until_cast();
    s.observe(am)
        .has_effect(Ef::EMPOWERED_MANA_BREAK)
        .assert_true();
}

#[test]
fn scepter_empowered_mana_break_hit_on_bkb_consumes_buff_and_applies_dormant_debuff() {
    // Live Dota 7029: attacking a Debuff Immune (BKB) hero while wearing Empowered Mana Break
    // still consumes `modifier_antimage_empowered_mana_break` on Anti-Mage and applies
    // `modifier_antimage_empowered_mana_break_debuff` dormant on the target.
    // Control (same trigger): hitting a non-BKB hero consumes the buff and applies the debuff.
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .skills(&[(Ab::MANA_BREAK, 4), (Ab::ANTIMAGE_BLINK, 4)])
            .scepter(),
        Seat::dire(HeroId::SVEN).level(1).east(220).items([
            "item_soul_booster",
            "item_black_king_bar",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: hitting without BKB consumes the buff and applies the debuff in both engines.
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(120))
        .until_effect(am, Ef::EMPOWERED_MANA_BREAK);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(am)
        .has_effect(Ef::EMPOWERED_MANA_BREAK)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::EMPOWERED_MANA_BREAK_DEBUFF)
        .assert_true();

    // Wait for the 6s debuff to expire, activate BKB, Blink again, and strike the BKB target.
    s.advance(6.5.s());
    s.observe(foe)
        .has_effect(Ef::EMPOWERED_MANA_BREAK_DEBUFF)
        .assert_false();
    s.hero(am).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(120))
        .until_effect(am, Ef::EMPOWERED_MANA_BREAK);
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    s.observe(am)
        .has_effect(Ef::EMPOWERED_MANA_BREAK)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::EMPOWERED_MANA_BREAK_DEBUFF)
        .assert_true();
}

#[test]
fn mana_break_bonus_damage_is_folded_into_attack_hit_without_ability_inflictor() {
    // Live Dota 7029: Mana Break's bonus physical damage is folded directly into the attack hit
    // (`damage_taken.antimage_mana_break == 0`, `damage_taken.__attack__ == ~119`).
    // Control: total damage dealt to full-mana L1 Lina + 2x Soul Booster matches ~119 in both engines.
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::MANA_BREAK, 4),
        Seat::dire(HeroId::LINA).level(1).east(120).items([
            "item_soul_booster",
            "item_soul_booster",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    // Control: total damage is ~119 (67 base + 52 Mana Break bonus) in both engines.
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Control: full-mana R4 hit total (~119)",
        112..=126,
    ));
    // Subject: live folds Mana Break into the attack (0 ability-attributed damage; dotaoss emits 52).
    s.observe_damage_since(m, foe)
        .by_ability(Ab::MANA_BREAK)
        .assert_eq(0);
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Full attack including Mana Break (~119)",
            112..=126,
        ));
}

#[test]
fn mana_break_bonus_physical_damage_triggers_morbid_mask_lifesteal() {
    // Live Dota 7029: because Mana Break's bonus physical damage is folded into the attack hit,
    // Morbid Mask (18% lifesteal) heals off the full ~119 attack damage (~22..26 HP including regen),
    // not just the ~67 base hit (~13..16 HP).
    // Control (same trigger): 0-mana hit heals only off base damage (~12..15 HP).
    let (mut s, [am, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::MANA_BREAK, 4)
            .item("item_lifesteal"),
        Seat::dire(HeroId::LINA).level(1).east(120).items([
            "item_soul_booster",
            "item_soul_booster",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: 0-mana hit heals ~12..15 HP (18% of ~67 + ~2 regen).
    s.set_hp(am, 300);
    s.set_mana(foe, 0);
    let hp0 = s.observe(am).hp;
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    (s.observe(am).hp - hp0).assert_in(Interval::data(
        "Control: 0-mana Morbid Mask lifesteal (~13)",
        9..=17,
    ));

    // Subject: full-mana R4 hit heals ~23..28 HP (18% of ~119 + ~2..4 regen); dotaoss heals ~16.
    s.hero(foe).refresh_hero(false, true);
    s.set_hp(am, 300);
    let hp1 = s.observe(am).hp;
    s.hero(am).attack(foe).until_hit_on(foe);
    s.hero(am).stop();
    (s.observe(am).hp - hp1).assert_in(Interval::data(
        "Full-mana R4 hit lifesteals off Mana Break bonus (~24..28 vs ~16 without)",
        22..=30,
    ));
}

#[test]
fn blink_is_blocked_by_slark_pounce_leash() {
    // Leash (`StatusFlags::LEASHED`) disables Anti-Mage Blink just like Root.
    // Control: once Pounce leash expires, Blink succeeds cleanly.
    let (mut s, [am, slark]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(10)
            .learn(Ab::ANTIMAGE_BLINK, 4),
        Seat::dire(HeroId::SLARK)
            .level(7)
            .east(-250)
            .facing(ARENA_WEST)
            .learn(Ab::POUNCE, 1),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(450.ms());
    s.observe(am).has_effect(Ef::POUNCE_LEASH).assert_true();
    s.hero(am)
        .try_cast_on(Ab::ANTIMAGE_BLINK, arena_east(600))
        .allow_rejected();
    s.advance(500.ms());
    s.observe(am)
        .ability(Ab::ANTIMAGE_BLINK)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(am).pos.assert_within(
        ARENA_WEST,
        Interval::data("Leashed AM cannot Blink", fx(0)..=fx(24)),
    );

    // Control: after Pounce leash ends, Blink succeeds.
    s.advance(2.5.s());
    s.hero(am)
        .cast_on(Ab::ANTIMAGE_BLINK, arena_east(600))
        .until_cast();
    s.observe(am).pos.assert_within(
        arena_east(600),
        Interval::data("Control: AM Blinks after leash ends", fx(0)..=fx(24)),
    );
}

#[test]
fn morphling_stops_burning_mana_after_leaving_antimage_form() {
    let (mut s, [morph, am, lina]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(18).learn(Ab::MORPH, 3),
        Seat::dire(HeroId::ANTIMAGE)
            .east(400)
            .level(7)
            .learn(Ab::MANA_BREAK, 4),
        Seat::dire(HeroId::LINA)
            .east(150)
            .level(7)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(morph)
        .cast_on(Ab::MORPH, am)
        .until_effect(morph, Ef::MORPH);
    let mana_in_am = s.view(lina).mana;
    s.hero(morph).attack(lina).until_hit_on(lina);
    s.hero(morph).stop();
    assert!(
        s.view(lina).mana < mana_in_am - 40,
        "control: Morphling in Anti-Mage form must burn mana (before={mana_in_am}, after={})",
        s.view(lina).mana
    );

    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(200.ms());
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    let mana_in_own = s.view(lina).mana;
    s.hero(morph).attack(lina).until_hit_on(lina);
    s.hero(morph).stop();
    assert!(
        s.view(lina).mana >= mana_in_own,
        "Morphling back in own form must not burn mana (before={mana_in_own}, after={})",
        s.view(lina).mana
    );
}
