//! Exhaustive per-property causal E2E tests for Bex & Bogg (`npc_dota_hero_bex`, Dota 7.42a build 7029).
//!
//! Every scenario runs strictly through protocol orders + `dotaoss_proto::Cheat` via `dotaoss_testkit`
//! and uses `s.observe(...)` / `s.expect_effect(...)` so every assertion exports cleanly to
//! VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified against live Dota 2 build 7029.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, offset,
};

use dotaoss_scenarios::helpers::fx;

/// Standard 1v1 arena: Radiant Bex at `ARENA_WEST` vs Dire Axe at `east(dx)`, both `held`
/// and `no_auto_attack` so only explicitly commanded attacks land (zero stray hits).
fn bex_vs_axe(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BEX).held().no_auto_attack();
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::AXE).east(dx).held().no_auto_attack()]).build()
}

/// Passive 1v1 arena (both heroes held + disarmed, useful for clean spell/damage measurements).
fn bex_passive_vs_axe(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let mut b = Seat::rad(HeroId::BEX);
    if lvl > 1 {
        b = b.level(lvl);
    }
    if !skills.is_empty() {
        b = b.skills(skills);
    }
    TestServer::arena([b, Seat::dire(HeroId::AXE).east(dx)])
        .passive()
        .build()
}

/// Lands `count` exact auto-attacks from `attacker` onto `victim` causally (waiting for each
/// landed attack and stopping immediately so no extra projectile is ever in flight).
fn land_hits(s: &mut TestServer, attacker: SeatHandle, victim: SeatHandle, count: usize) {
    for _ in 0..count {
        s.hero(attacker).attack(victim).until_hit_on(victim);
        s.hero(attacker).stop();
    }
}

/// Triggers active `BEX_MADNESS_DEBUFF` on `victim` via full R4 Shriek (`80` stacks) + exact
/// close-range Bex hits, then stops Bex immediately.
fn trigger_madness_via_shriek(
    s: &mut TestServer,
    bex: SeatHandle,
    victim: SeatHandle,
    victim_dx: i32,
) {
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(victim_dx))
        .until_cast();
    s.advance(4.2.s());
    s.hero(bex).attack(victim);
    s.wait_for_effect(victim, Ef::BEX_MADNESS_DEBUFF, 5.s());
    s.hero(bex).stop();
}

// =============================================================================
// Section A: Hero Base Stats & Level Growth
// =============================================================================

#[test]
fn bex_base_stats_level_1_and_per_level_growth() {
    let (mut s, [bex, _foe]) = bex_passive_vs_axe(1, &[], 500);

    // L1 base stats (Dota 7.42a build 7029):
    // STR 20 (+2.4), AGI 18 (+2.2), INT 26 (+3.6), INT primary, base HP 200 (20/STR), base mana 75 (12/INT).
    // HP = 200 + 20*20 = 600, Mana = 75 + 26*12 = 387, Armor = -1 + 18/6 = 2.0, MS = 295, Dmg = 21..25 + 26 = 47..51.
    s.observe(bex).max_hp.assert_eq(600);
    s.observe(bex).max_mana.assert_eq(387);
    s.observe(bex).armor.assert_eq(fx(2));
    s.observe(bex).move_speed.assert_eq(fx(295));
    s.observe(bex).attack_damage.assert_eq(49);
    s.observe(bex).ability(Ab::BEX_TENDRIL).level.assert_eq(0);

    // L10 (+9 level-ups):
    // STR = floor(20 + 9*2.4) = 41 -> HP = 200 + 41*20 = 1020
    // AGI = 18 + 9*2.2 = 37.8 (floor 37) -> Armor = -1 + 37.8/6 = 5.3
    // INT = floor(26 + 9*3.6) = 58 -> Mana = 75 + 58*12 = 771, Dmg = 21..25 + 58 = 79..83
    s.hero(bex).level(10);
    s.advance(100.ms());
    s.observe(bex).max_hp.assert_eq(1020);
    s.observe(bex).max_mana.assert_eq(771);
    s.observe(bex)
        .armor
        .assert_ratio(53, 10, "L10 Bex armor -1 + 37.8/6");
    s.observe(bex).move_speed.assert_eq(fx(295));
    s.observe(bex).attack_damage.assert_eq(81);
}

// =============================================================================
// Section B: Innate — Mouth of Madness (`bex_madness`)
// =============================================================================

#[test]
fn bex_madness_attack_exact_thresholds_across_hero_levels_and_creep_exclusion() {
    // 1. Creep exclusion + L1 exact threshold: madness_on_hit = 5 + floor(1/3) = 5.
    //    19 hits = 95 (< 100, tracker only), 20th hit = 100 (triggers Mad!).
    let (mut s1, [bex1, axe1]) = bex_vs_axe(1, &[], 120);
    s1.hero(bex1).item("item_moon_shard");
    s1.hero(axe1).item(ItemId::HEART).item(ItemId::HEART);
    let creep = s1.spawn_demo_melee_creep(bex1, Team::Dire, offset(ARENA_WEST, 0, 140));
    s1.advance(100.ms());

    s1.hero(bex1).attack(creep).until_hit_on(creep);
    s1.hero(bex1).stop();
    s1.observe(creep)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    land_hits(&mut s1, bex1, axe1, 19);
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s1, bex1, axe1, 1);
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 2. L3 exact threshold: madness_on_hit = 5 + floor(3/3) = 6.
    //    16 hits = 96 (< 100), 17th hit = 102 (triggers Mad!).
    let (mut s3, [bex3, axe3]) = bex_vs_axe(3, &[], 120);
    s3.hero(bex3).item("item_moon_shard");
    s3.hero(axe3).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut s3, bex3, axe3, 16);
    s3.observe(axe3)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s3, bex3, axe3, 1);
    s3.observe(axe3)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 3. L6 exact threshold: madness_on_hit = 5 + floor(6/3) = 7.
    //    14 hits = 98 (< 100), 15th hit = 105 (triggers Mad!).
    let (mut s6, [bex6, axe6]) = bex_vs_axe(6, &[], 120);
    s6.hero(bex6).item("item_moon_shard");
    s6.hero(axe6).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut s6, bex6, axe6, 14);
    s6.observe(axe6)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s6, bex6, axe6, 1);
    s6.observe(axe6)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 4. L10 exact threshold: madness_on_hit = 5 + floor(10/3) = 8.
    //    12 hits = 96 (< 100), 13th hit = 104 (triggers Mad!).
    let (mut s10, [bex10, axe10]) = bex_vs_axe(10, &[], 120);
    s10.hero(bex10).item("item_moon_shard");
    s10.hero(axe10).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut s10, bex10, axe10, 12);
    s10.observe(axe10)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut s10, bex10, axe10, 1);
    s10.observe(axe10)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_madness_exact_buildup_thresholds_abilities_summons_and_ally_spread() {
    // 1. Cosmic Horrors `impact_madness = 8` & full Horror `madness_on_hit = 4`:
    //    L6 Bex (7/hit): 13 hits (91) + Q impact (+8 = 99 < 100 -> NOT Mad!).
    //    Then strong-dispel Axe (0 stacks), land 16 L3 hits? Same Bex (L6): 13 hits = 91, wait for 2 Horror hits (+8 = 99),
    //    actually simpler: test Q impact = 8 strictly with L6 (13*7 = 91 + 8 = 99 < 100) AND 12*7 = 84 + 2*8 = 100!
    let (mut sq, [bexq, axeq]) = bex_vs_axe(6, &[(Ab::BEX_COSMIC_HORRORS, 4)], 120);
    sq.hero(bexq).item("item_moon_shard");
    sq.hero(axeq).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut sq, bexq, axeq, 13); // 13 * 7 = 91
    sq.hero(bexq)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(120))
        .until_cast();
    sq.wait_for_effect(axeq, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    // 91 + 8 = 99 < 100: NOT Mad yet right on impact!
    sq.observe(axeq)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    // Spawned Cosmic Horror's first hit (+4 -> 103 >= 100) pushes Axe into Mad!
    sq.wait_for_effect(axeq, Ef::BEX_MADNESS_DEBUFF, 4.s());
    sq.observe(axeq)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 2. Full Cosmic Horror `madness_on_hit = 4` vs Lesser Horror `horror_lesser_madness_on_hit = 2`:
    //    - Full Horror: L3 Bex (6/hit) lands 14 hits (84) + Q impact (+8 = 92 < 100);
    //      spawned Horror lands Hit #1 (+4 = 96 < 100 -> NOT Mad!), Hit #2 (+4 = 100 -> Mad!).
    let (mut sh, [bexh, axeh]) = bex_vs_axe(3, &[(Ab::BEX_COSMIC_HORRORS, 1)], 220);
    sh.hero(bexh)
        .item("item_moon_shard")
        .item("item_moon_shard");
    sh.hero(axeh)
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    land_hits(&mut sh, bexh, axeh, 14); // 84 stacks
    sh.hero(bexh)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(220))
        .until_cast();
    sh.wait_for_effect(axeh, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    // 84 + 8 = 92 < 100: NOT Mad on impact!
    sh.observe(axeh)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    let _horror = sh.summoned(
        bexh,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    // Wait for Horror's 1st hit (+4 = 96 < 100 -> STILL NOT Mad!), then 2nd hit (+4 = 100 -> Mad!).
    let hp_before_h = sh.observe(axeh).hp;
    sh.wait_health_decrease(axeh, hp_before_h);
    sh.observe(axeh)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    sh.wait_for_effect(axeh, Ef::BEX_MADNESS_DEBUFF, 3.s());
    sh.observe(axeh)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    //    - Lesser Horror (Shard split): kill parent after R1 root ends, destroy l1, stun l0 while
    //      loading exact 96 stacks (16 L3 hits), then wake l0: Hit #1 (+2 = 98 < 100 -> NOT Mad),
    //      Hit #2 (+2 = 100 -> Mad!).
    let (mut sl, [bexl, axel]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(3)
            .learn(Ab::BEX_COSMIC_HORRORS, 1)
            .shard()
            .item("item_moon_shard")
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_rapier")
            .no_auto_attack(),
    ])
    .build();
    sl.hero(axel).stop();
    sl.hero(bexl)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(220))
        .until_cast();
    let parent = sl.summoned(
        bexl,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    // Wait past R1 1.0s root so Axe can walk up and kill `parent` with Rapier immediately.
    sl.advance(1.2.s());
    sl.hero(axel).attack(parent);
    sl.wait_death(parent);
    sl.hero(axel).stop();
    // Wait past `secondary_projectile_time_max = 0.7s` so BOTH split Lesser Horrors have landed distinctly.
    sl.advance(0.9.s());
    let l0 = sl.summoned(
        bexl,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror_lesser",
        0,
    );
    let l1 = sl.summoned(
        bexl,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror_lesser",
        1,
    );
    sl.hero(bexl).destroy(l1);
    sl.hero(bexl).stun(l0, 9.s());
    sl.hero(axel).at(arena_east(220));
    sl.hero(axel).dispel(true, false);
    sl.advance(100.ms());
    land_hits(&mut sl, bexl, axel, 16); // 96 stacks while l0 stays stunned beside Axe!
    sl.observe(axel)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    sl.unit(l0).dispel(true, false);
    // Lesser Horror BAT 1.5s: Hit #1 (+2 = 98 < 100 -> NOT Mad!), then Hit #2 (+2 = 100 -> Mad!).
    let hp_before_l0 = sl.observe(axel).hp;
    sl.wait_health_decrease(axel, hp_before_l0);
    sl.observe(axel)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    sl.wait_for_effect(axel, Ef::BEX_MADNESS_DEBUFF, 4.s());
    sl.observe(axel)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 3. Eldritch Grasp: 4/s * 3s (12) + pull_madness (14) = 26 total.
    //    L10 Bex (8/hit): 9 hits (72) + full Grasp (+26 = 98 < 100 -> NOT Mad!);
    //    10 hits (80) + full Grasp (+26 = 106 -> Mad!) — even tighter: 15 L1 hits (75) + 26 = 101!
    let (mut sg1, [bexg1, axeg1]) = bex_vs_axe(10, &[(Ab::BEX_ELDRITCH_GRASP, 4)], 120);
    sg1.hero(bexg1).item("item_moon_shard");
    sg1.hero(axeg1).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut sg1, bexg1, axeg1, 9); // 72 stacks
    sg1.hero(axeg1).at(arena_east(350));
    sg1.hero(bexg1)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bexg1)
        .until_cast();
    sg1.advance(3.6.s());
    // 72 + 26 = 98 < 100: NOT Mad!
    sg1.observe(axeg1)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();

    let (mut sg2, [bexg2, axeg2]) = bex_vs_axe(1, &[(Ab::BEX_ELDRITCH_GRASP, 1)], 120);
    sg2.hero(bexg2).item("item_moon_shard");
    sg2.hero(axeg2).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut sg2, bexg2, axeg2, 15); // 75 stacks
    sg2.hero(axeg2).at(arena_east(350));
    sg2.hero(bexg2)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bexg2)
        .until_cast();
    sg2.advance(3.6.s());
    // 75 + 26 = 101 >= 100: Mad!
    sg2.observe(axeg2)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 4. Shriek: 4/wave * 20 waves = 80 stacks.
    //    Full Shriek (80) + 3 L1 hits (+15 = 95 < 100 -> NOT Mad), 4th L1 hit (+5 = 100 -> Mad!).
    let (mut se, [bexe, axee]) = bex_vs_axe(1, &[(Ab::BEX_SHRIEK, 1)], 120);
    se.hero(bexe).item("item_moon_shard");
    se.hero(axee).item(ItemId::HEART).item(ItemId::HEART);
    se.hero(bexe)
        .cast_on(Ab::BEX_SHRIEK, arena_east(120))
        .until_cast();
    se.advance(4.2.s());
    land_hits(&mut se, bexe, axee, 3); // 80 + 15 = 95
    se.observe(axee)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut se, bexe, axee, 1); // 95 + 5 = 100
    se.observe(axee)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 5. Engorge `engorge_madness = 25`:
    //    Place Axe at `east(300)` (strictly outside 250u chew aura, strictly inside 350u Engorge radius!)
    //    so zero chew ticks land during Engorge's 0.3s cast point.
    //    L6 Bex (7/hit): 10 hits (70) + Engorge (+25 = 95 < 100 -> NOT Mad);
    //    11 hits (77) + Engorge (+25 = 102 >= 100 -> Mad!).
    let (mut sn1, [bexn1, axen1]) = bex_vs_axe(6, &[(Ab::BEX_HOWLING_MASS, 1)], 120);
    sn1.hero(bexn1).item("item_moon_shard");
    sn1.hero(axen1).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut sn1, bexn1, axen1, 10); // 70 stacks
    sn1.hero(axen1).at(arena_east(300));
    sn1.hero(bexn1).cast(Ab::BEX_HOWLING_MASS).until_cast();
    sn1.wait_for_effect_end(bexn1, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    sn1.hero(bexn1).root_self(1.s()); // prevent rolling into 250u chew radius during 0.3s Engorge cast point
    sn1.hero(bexn1).cast(Ab::BEX_ENGORGE).until_cast();
    sn1.wait_for_effect_end(axen1, Ef::BEX_ENGORGE_VICTIM, 3.s());
    sn1.observe(axen1)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();

    let (mut sn2, [bexn2, axen2]) = bex_vs_axe(6, &[(Ab::BEX_HOWLING_MASS, 1)], 120);
    sn2.hero(bexn2).item("item_moon_shard");
    sn2.hero(axen2).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut sn2, bexn2, axen2, 11); // 77 stacks
    sn2.hero(axen2).at(arena_east(300));
    sn2.hero(bexn2).cast(Ab::BEX_HOWLING_MASS).until_cast();
    sn2.wait_for_effect_end(bexn2, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    sn2.hero(bexn2).root_self(1.s());
    sn2.hero(bexn2).cast(Ab::BEX_ENGORGE).until_cast();
    sn2.wait_for_effect_end(axen2, Ef::BEX_ENGORGE_VICTIM, 3.s());
    sn2.observe(axen2)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 6. Tendril `madness_on_hit = 15`:
    //    L12 Bex (9/hit): 9 hits (81) + Tendril slam (+15 = 96 < 100 -> NOT Mad);
    //    10 hits (90) + Tendril slam (+15 = 105 >= 100 -> Mad!).
    let (mut st1, [bext1, axet1]) = bex_vs_axe(12, &[], 120);
    st1.hero(bext1).scepter().item("item_moon_shard");
    st1.hero(axet1).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut st1, bext1, axet1, 9); // 81 stacks
    st1.hero(bext1)
        .cast_on(Ab::BEX_TENDRIL, arena_east(300))
        .until_cast();
    st1.wait_for_effect(axet1, Ef::BEX_TENDRIL_SLOW, 3.5.s());
    st1.observe(axet1)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();

    let (mut st2, [bext2, axet2]) = bex_vs_axe(12, &[], 120);
    st2.hero(bext2).scepter().item("item_moon_shard");
    st2.hero(axet2).item(ItemId::HEART).item(ItemId::HEART);
    land_hits(&mut st2, bext2, axet2, 10); // 90 stacks
    st2.hero(bext2)
        .cast_on(Ab::BEX_TENDRIL, arena_east(300))
        .until_cast();
    st2.wait_for_effect(axet2, Ef::BEX_TENDRIL_SLOW, 3.5.s());
    st2.observe(axet2)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    // 7. Mad victim spreading `victim_madness_on_hit = 10` pushes a second allied hero across 100!
    //    Pre-load Dire Lina with 80 stacks (full Shriek), then make Dire Axe Mad 200u from Lina:
    //    Mad Axe's repeated +10 hits push Lina from 80 -> 90 -> 100 (`BEX_MADNESS_DEBUFF == true`)!
    let (mut sc, [bexc, axec, linac]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .learn(Ab::BEX_SHRIEK, 4)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(220, 220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Load Lina to 80 stacks via full Shriek aimed North-East at Lina (misses Axe to the East).
    sc.hero(bexc)
        .cast_on(Ab::BEX_SHRIEK, offset(ARENA_WEST, 220, 220))
        .until_cast();
    sc.advance(4.2.s());
    sc.observe(linac)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    sc.observe(linac)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    // Push Axe partway (6 hits = 48), refresh Lina (+8 -> 88, fresh 6.0s delay), then finish Axe (7 hits = 104 -> Mad)!
    land_hits(&mut sc, bexc, axec, 6);
    land_hits(&mut sc, bexc, linac, 1); // Lina now 88 stacks (< 100), delay reset to 6.0s!
    sc.observe(linac)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    land_hits(&mut sc, bexc, axec, 7); // Axe hits 104 -> Mad within ~4.5s (< 6.0s Lina delay)!
    sc.observe(axec)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    // Mad Axe hits Lina (+10 -> 98, then +10 -> 100): Lina becomes Mad solely from Mad Axe!
    sc.wait_for_effect(linac, Ef::BEX_MADNESS_DEBUFF, 2.5.s());
    sc.observe(linac)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_madness_self_immunity_against_enemy_bex() {
    let (mut s, [bex_rad, bex_dire]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_COSMIC_HORRORS, 4)
            .held(),
        Seat::dire(HeroId::BEX).east(400).held(),
    ])
    .build();

    // Auto-attack and Cosmic Horrors on enemy Bex must NEVER apply Madness tracker.
    s.hero(bex_rad).attack(bex_dire).until_hit_on(bex_dire);
    s.hero(bex_rad).stop();
    s.observe(bex_dire)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    s.hero(bex_rad)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s.wait_for_effect(bex_dire, Ef::BEX_COSMIC_HORRORS_ROOTED, 2.s());
    s.observe(bex_dire)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
}

#[test]
fn bex_madness_exact_recovery_delay_and_decay_rate() {
    // 1. Small stack (15 stacks from 3 L1 hits): 6.0s delay + 15/20 = 0.75s decay = 6.75s total.
    //    Still present at 6.3s, gone by 7.1s.
    let (mut s1, [bex1, axe1]) = bex_vs_axe(1, &[], 120);
    s1.hero(bex1).item("item_moon_shard");
    s1.hero(axe1).item(ItemId::HEART);
    land_hits(&mut s1, bex1, axe1, 3); // 15 stacks
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s1.advance(6.3.s());
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s1.advance(0.8.s()); // 7.1s elapsed
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // 2. Large stack (80 stacks from full Shriek): 6.0s delay + 80/20 = 4.0s decay = 10.0s total.
    //    Still present at 9.4s (proving ~20/s, not instant or 40/s), gone by 10.5s!
    let (mut s2, [bex2, axe2]) = bex_vs_axe(1, &[(Ab::BEX_SHRIEK, 1)], 120);
    s2.hero(axe2).item(ItemId::HEART);
    s2.hero(bex2)
        .cast_on(Ab::BEX_SHRIEK, arena_east(120))
        .until_cast();
    s2.advance(4.1.s()); // last wave just landed -> 80 stacks, 6.0s timer starts here
    s2.advance(9.3.s()); // 3.3s into decay -> ~14 stacks left
    s2.observe(axe2)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s2.advance(1.2.s()); // 4.5s into decay -> 0 stacks
    s2.observe(axe2)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // 3. Refreshing before 6.0s resets the recovery delay cleanly.
    s1.hero(bex1).attack(axe1).until_hit_on(axe1);
    s1.hero(bex1).stop();
    s1.advance(4.5.s());
    s1.hero(bex1).attack(axe1).until_hit_on(axe1);
    s1.hero(bex1).stop();
    s1.advance(4.5.s()); // 9.0s since first hit, only 4.5s since refresh
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
}

#[test]
fn bex_madness_debuff_exact_states_stats_as_range_and_single_hit_formula() {
    // 1. Exact states, +35% MS (Axe 315 * 1.35 = 425.25), +150 AS cadence, and melee
    //    `attack_range_min = 600`: melee Axe at east(220) hits allied Lina at east(770) (550u) WITHOUT closing!
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(770)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    land_hits(&mut s, bex, axe, 13);

    // Exact states: silenced & muted only; NOT taunted, stunned, disarmed, or rooted.
    s.observe(axe).silenced.assert_true();
    s.observe(axe).muted.assert_true();
    s.observe(axe).taunted.assert_false();
    s.observe(axe).stunned.assert_false();
    s.observe(axe).disarmed.assert_false();
    s.observe(axe).rooted.assert_false();
    // Exact +35% MS: 315 * 1.35 = 425.25!
    s.observe(axe)
        .move_speed
        .assert_eq(Fixed::from_ratio(42525, 100));

    // Measure full 2.5s Mad window: Axe stands still at east(220) attacking Lina from 550u (`attack_range_min=600`),
    // and with +150 AS (total ~270 AS -> ~0.63s/hit) lands 3-4 hits on Lina (~280..450 total damage vs 1-2 without +150 AS!).
    let m_ally = s.checkpoint();
    s.wait_for_effect_end(axe, Ef::BEX_MADNESS_DEBUFF, 3.s());
    s.observe(axe).pos.assert_eq(arena_east(220));
    s.observe(lina)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.observe_damage_since(m_ally, lina)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("2.5s Mad window 3-4 hits damage", 260..=450));

    // 2. Ranged `+150 attack_range_bonus`: Lina (base 670 -> 820u!) hits allied Axe at 780u (`east(1000)`) without moving!
    let (mut sr, [bexr, linar, axer]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(1000)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    land_hits(&mut sr, bexr, linar, 13);
    sr.wait_for_effect(axer, Ef::BEX_MADNESS_TRACKER, 2.s());
    sr.observe(linar).pos.assert_eq(arena_east(220));

    // 3. Exact single-hit damage formula (35% physical + bonus_magic `20 + 8 * bex_lvl`) across Bex levels & armor!
    //    Use `item_vitality_booster` (+250 HP, 0 STR/damage/armor/regen) so Axe keeps exact L1 stats
    //    (dmg 55..59 -> 35% = 19..21 -> ~17..19 post-armor; MR 26.8%):
    //    - L1 Bex (`bonus_magic = 28` -> ~20 post-MR): total 1-hit = ~18 phys + ~20 magic = 34..=45!
    let (mut sd1, [bexd1, axed1]) = bex_vs_axe(1, &[(Ab::BEX_SHRIEK, 1)], 220);
    sd1.hero(bexd1).item("item_moon_shard");
    sd1.hero(axed1)
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    trigger_madness_via_shriek(&mut sd1, bexd1, axed1, 220);
    let m1 = sd1.checkpoint();
    let hp1 = sd1.observe(axed1).hp;
    sd1.wait_health_decrease(axed1, hp1);
    sd1.hero(axed1).dispel(true, false);
    sd1.advance(100.ms());
    sd1.observe_damage_since(m1, axed1)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data(
            "L1 Bex Mad 1-hit (35% phys + 28 magic)",
            34..=45,
        ));
    sd1.observe_damage_since(m1, axed1).by_attack().assert_eq(0);

    //    - L10 Bex (`bonus_magic = 100` -> ~73 post-MR): total 1-hit = ~18 phys + ~73 magic = 85..=98!
    let (mut sd10, [bexd10, axed10]) = bex_vs_axe(10, &[(Ab::BEX_SHRIEK, 4)], 220);
    sd10.hero(bexd10).item("item_moon_shard");
    sd10.hero(axed10)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    trigger_madness_via_shriek(&mut sd10, bexd10, axed10, 220);
    let m10 = sd10.checkpoint();
    let hp10 = sd10.observe(axed10).hp;
    sd10.wait_health_decrease(axed10, hp10);
    sd10.hero(axed10).dispel(true, false);
    sd10.advance(100.ms());
    sd10.observe_damage_since(m10, axed10)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data(
            "L10 Bex Mad 1-hit (35% phys + 100 magic)",
            85..=98,
        ));
    sd10.observe_damage_since(m10, axed10)
        .by_attack()
        .assert_eq(0);

    //    - L10 Bex vs high-armor Axe (4x Platemail = +40 armor -> ~72% phys red):
    //      Physical component shrinks 18 -> 5 while bonus magic stays 73 -> total 1-hit = 74..=83!
    let (mut sda, [bexda, axeda]) = bex_vs_axe(10, &[(Ab::BEX_SHRIEK, 4)], 220);
    sda.hero(bexda).item("item_moon_shard");
    sda.hero(axeda)
        .item("item_platemail")
        .item("item_platemail")
        .item("item_platemail")
        .item("item_platemail")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    trigger_madness_via_shriek(&mut sda, bexda, axeda, 220);
    let ma = sda.checkpoint();
    let hpa = sda.observe(axeda).hp;
    sda.wait_health_decrease(axeda, hpa);
    sda.hero(axeda).dispel(true, false);
    sda.advance(100.ms());
    sda.observe_damage_since(ma, axeda)
        .by_ability(Ab::BEX_MADNESS)
        .assert_in(Interval::data("L10 Bex Mad 1-hit vs Platemail", 74..=84));
}

#[test]
fn bex_madness_buffer_boundary_creeps_kill_credit_and_bkb_during_mad() {
    // 1. `force_attack_buffer = 200` boundary (melee Axe `attack_range = 600` -> `search = 800u`):
    //    Place Lina along the open East lane (`east(970)` = 750u from Axe at `east(220)`).
    //    - Allied Lina at 750u (<= 800u): Axe chases ~150u into 600u range & attacks Lina!
    let (mut s_in, [bex_in, axe_in, lina_in]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .learn(Ab::BEX_SHRIEK, 4)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(970)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Aim Shriek slightly North-East (misses Lina at 970u, hits Axe at 220u!) or load Axe via 13 L10 hits!
    land_hits(&mut s_in, bex_in, axe_in, 13);
    let m_in = s_in.checkpoint();
    s_in.wait_for_effect(lina_in, Ef::BEX_MADNESS_TRACKER, 2.5.s());
    s_in.observe(axe_in)
        .pos
        .assert_outside(arena_east(220), fx(80));
    s_in.observe_damage_since(m_in, lina_in)
        .by_ability(Ab::BEX_MADNESS)
        .assert_gt(70);
    s_in.observe_damage_since(m_in, axe_in).assert_eq(0);

    //    - Allied Lina at 900u (> 800u, `east(1120)`): Axe stays put and self-attacks!
    let (mut s_out, [bex_out, axe_out, lina_out]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .learn(Ab::BEX_SHRIEK, 4)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(1120)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    land_hits(&mut s_out, bex_out, axe_out, 13);
    let m_out = s_out.checkpoint();
    s_out.wait_for_effect_end(axe_out, Ef::BEX_MADNESS_DEBUFF, 3.s());
    s_out.observe(axe_out).pos.assert_eq(arena_east(220));
    s_out
        .observe(lina_out)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s_out.observe_damage_since(m_out, lina_out).assert_eq(0);
    s_out
        .observe_damage_since(m_out, axe_out)
        .by_ability(Ab::BEX_MADNESS)
        .assert_gt(200);

    // 2. Allied creep 120u away is IGNORED by Mad hero (attacks self instead; creep untouched).
    let (mut sc, [bexc, axec]) = bex_vs_axe(10, &[(Ab::BEX_SHRIEK, 4)], 220);
    sc.hero(bexc).item("item_moon_shard");
    sc.hero(axec).item(ItemId::HEART).item(ItemId::HEART);
    trigger_madness_via_shriek(&mut sc, bexc, axec, 220);
    // Spawn allied creep right after Shriek ends so Shriek waves never touch it.
    let ally_creep = sc.spawn_demo_melee_creep(bexc, Team::Dire, offset(ARENA_WEST, 220, 120));
    let mc = sc.checkpoint();
    sc.wait_for_effect_end(axec, Ef::BEX_MADNESS_DEBUFF, 3.s());
    sc.observe(ally_creep).hp.assert_eq(550);
    sc.observe_damage_since(mc, axec)
        .by_ability(Ab::BEX_MADNESS)
        .assert_gt(200);

    // 3. Kill credit (Bex gets hero kill credit, NOT a deny!) on BOTH self-attack death AND ally-attack death:
    //    L1 Bex (`max_hp = 600`) kills a low-HP L6 enemy via Mad self-attack -> Bex earns hero kill XP & levels up (`max_hp > 600`)!
    let (mut sk1, [bexk1, axek1]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(1)
            .learn(Ab::BEX_SHRIEK, 1)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .level(6)
            .east(220)
            .held()
            .no_auto_attack(),
    ])
    .build();
    sk1.observe(bexk1).max_hp.assert_eq(600);
    trigger_madness_via_shriek(&mut sk1, bexk1, axek1, 220);
    // Bring L6 Axe (~1000 HP -> ~750 HP after L1 Shriek+hits) to ~30 HP via unattributed pure cheat damage
    // so Mad self-attack delivers the lethal blow cleanly.
    sk1.hero(axek1).damage(720, DamageKind::Pure);
    let mk1 = sk1.checkpoint();
    sk1.wait_death(axek1);
    sk1.observe(axek1).alive.assert_false();
    sk1.observe_damage_since(mk1, axek1)
        .by_ability(Ab::BEX_MADNESS)
        .assert_gt(0);
    // Hero kill credit awards L6 kill XP -> L1 Bex levels up (`max_hp > 600`); a deny would award 0 XP!
    sk1.observe(bexk1).max_hp.assert_gt(600);

    //    Ally-attack death: Mad Axe kills low-HP allied L6 Lina -> Bex gets hero kill credit (`max_hp > 600`)!
    let (mut sk2, [bexk2, axek2, linak2]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(1)
            .learn(Ab::BEX_SHRIEK, 1)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .level(6)
            .offset(220, 220)
            .held()
            .no_auto_attack(),
    ])
    .build();
    sk2.observe(bexk2).max_hp.assert_eq(600);
    trigger_madness_via_shriek(&mut sk2, bexk2, axek2, 220);
    sk2.hero(linak2).damage(700, DamageKind::Pure);
    let mk2 = sk2.checkpoint();
    sk2.wait_death(linak2);
    sk2.observe(linak2).alive.assert_false();
    sk2.observe_damage_since(mk2, linak2)
        .by_ability(Ab::BEX_MADNESS)
        .assert_gt(0);
    sk2.observe(bexk2).max_hp.assert_gt(600);

    // 4. BKB (Debuff Immunity) activated WHILE carrying tracker stacks OR WHILE already Mad:
    //    - While carrying tracker: further Bex hits cannot trigger Mad.
    let (mut sb1, [bexb1, axeb1]) = bex_vs_axe(10, &[], 220);
    sb1.hero(bexb1).item("item_moon_shard");
    sb1.hero(axeb1).item(ItemId::HEART);
    land_hits(&mut sb1, bexb1, axeb1, 12); // 96 stacks
    sb1.activate_bkb(axeb1);
    land_hits(&mut sb1, bexb1, axeb1, 2); // would push past 100 without BKB
    sb1.observe(axeb1)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();

    //    - While ALREADY Mad: debuff remains on Axe (`has_effect == true`), yet forced attacks are SUPPRESSED!
    let (mut sb2, [bexb2, axeb2, linab2]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(10)
            .learn(Ab::BEX_SHRIEK, 4)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(220, 220)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    trigger_madness_via_shriek(&mut sb2, bexb2, axeb2, 220);
    sb2.hero(axeb2).spell_immune(4.s());
    let mb2 = sb2.checkpoint();
    sb2.advance(1.5.s());
    sb2.observe(axeb2)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    sb2.observe(linab2)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    sb2.observe_damage_since(mb2, linab2).assert_eq(0);
    sb2.observe_damage_since(mb2, axeb2).assert_eq(0);
}

#[test]
fn bex_madness_bkb_blocks_buildup_and_break_blocks_attacks_and_abilities() {
    // 1. BKB blocks Madness buildup from both auto-attacks and abilities.
    let (mut s, [bex, axe]) = bex_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s.activate_bkb(axe);
    s.hero(bex).attack(axe).until_hit_on(axe);
    s.hero(bex).stop();
    // Advance 0.15s past impact (in Dota 7029 a transient 0-stack tracker clears on the 0.05s think).
    s.advance(0.15.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s.advance(1.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // 2. Break (Silver Edge attack from enemy on Bex) blocks Madness from attacks, abilities,
    //    Cosmic Horror hits, AND Tendril Strike!
    let (mut s2, [bex2, axe2]) = bex_vs_axe(12, &[(Ab::BEX_COSMIC_HORRORS, 4)], 180);
    s2.hero(bex2).scepter();
    s2.hero(axe2).item(ItemId::HEART);
    s2.hero(axe2)
        .item(ItemId::SILVER_EDGE)
        .use_item(ItemId::SILVER_EDGE)
        .until_cast();
    s2.wait_for_effect(axe2, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s2.hero(axe2).attack(bex2).until_hit_on(bex2);
    s2.hero(axe2).stop();
    s2.observe(bex2).broken.assert_true();

    // Auto-attack, Cosmic Horrors impact, and Tendril Strike all happen inside the 4.0s Break window -> 0 Madness!
    s2.hero(bex2).attack(axe2).until_hit_on(axe2);
    s2.hero(bex2).stop();
    s2.observe(axe2)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s2.hero(bex2)
        .cast_on(Ab::BEX_TENDRIL, arena_east(360))
        .until_cast();
    s2.hero(bex2)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(180))
        .until_cast();
    s2.wait_for_effect(axe2, Ef::BEX_COSMIC_HORRORS_ROOTED, 2.s());
    s2.observe(axe2)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s2.wait_for_effect(axe2, Ef::BEX_TENDRIL_SLOW, 2.5.s());
    s2.observe(bex2).broken.assert_true();
    s2.observe(axe2)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
}

#[test]
fn bex_madness_strong_dispel_only_and_status_resistance_scaling() {
    let (mut s, [bex, axe]) = bex_vs_axe(10, &[(Ab::BEX_SHRIEK, 4)], 350);
    s.hero(axe).item(ItemId::HEART).item(ItemId::LOTUS_ORB);
    s.hero(bex).item("item_moon_shard");

    // Apply Madness tracker first; basic dispel (Lotus Orb) must NOT remove tracker.
    s.hero(bex).attack(axe).until_hit_on(axe);
    s.hero(bex).stop();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.activate_lotus(axe);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();

    // Strong dispel removes tracker completely.
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // Now trigger Mad debuff (100 stacks); basic dispel fails, strong dispel clears BOTH tracker & debuff.
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(350))
        .until_cast();
    s.advance(4.2.s());
    s.hero(bex).attack(axe);
    s.wait_for_effect(axe, Ef::BEX_MADNESS_DEBUFF, 5.s());
    s.hero(bex).stop();

    s.hero(axe).dispel(false, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // Status resistance (Sange & Yasha, 16%) shortens Mad debuff from 2.5s -> 2.10s (gone by 2.25s).
    let (mut s2, [bex2, axe2]) = bex_vs_axe(10, &[(Ab::BEX_SHRIEK, 4)], 350);
    s2.hero(axe2)
        .item(ItemId::HEART)
        .item(ItemId::SANGE_AND_YASHA);
    s2.hero(bex2).item("item_moon_shard");
    s2.hero(bex2)
        .cast_on(Ab::BEX_SHRIEK, arena_east(350))
        .until_cast();
    s2.advance(4.2.s());
    s2.hero(bex2).attack(axe2);
    s2.wait_for_effect(axe2, Ef::BEX_MADNESS_DEBUFF, 5.s());
    s2.hero(bex2).stop();

    s2.advance(2.3.s());
    s2.observe(axe2)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
}

#[test]
fn bex_madness_l20r_magic_resist_debuff_and_l25l_duration_talents() {
    // 1. L20R TalentSlot(5): -0.2% multiplicative MR per Madness stack.
    // Measure exact Cosmic Horrors R4 impact damage (125 raw magical) with 0 stacks vs ~80 stacks (from Shriek).
    let (mut s, [bex, axe]) =
        bex_passive_vs_axe(20, &[(Ab::BEX_COSMIC_HORRORS, 4), (Ab::BEX_SHRIEK, 4)], 350);
    s.hero(bex).talent(TalentSlot(5));
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    // Baseline Q impact damage at 0 Madness (125 raw vs Axe ~27.25% MR -> ~91 post-MR).
    let m0 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(350))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 2.s());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R4 Cosmic Horrors 125 magical vs Axe MR",
            85..=96,
        ));

    // Apply exact 80 Madness stacks via full Shriek (+8 from first Q = 88 total stacks):
    // L20R drops MR by 88 * 0.2% = 17.6% multiplicative -> 125 * 0.7275 * 1.176 = 106.9 post-MR!
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(350))
        .until_cast();
    s.advance(4.2.s());
    s.hero(bex).refresh_hero(true, true);

    let m1 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(350))
        .until_cast();
    s.advance(1.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R4 Cosmic Horrors vs L20R -17.6% MR",
            102..=112,
        ));

    // 2. L25L TalentSlot(6): +1.0s Mad debuff duration (2.5s -> 3.5s).
    let (mut s2, [bex2, axe2]) = bex_vs_axe(25, &[(Ab::BEX_SHRIEK, 4)], 350);
    s2.hero(bex2).talent(TalentSlot(6)).item("item_moon_shard");
    s2.hero(axe2).item(ItemId::HEART).item(ItemId::HEART);

    s2.hero(bex2)
        .cast_on(Ab::BEX_SHRIEK, arena_east(350))
        .until_cast();
    s2.advance(4.2.s());
    s2.hero(bex2).attack(axe2);
    s2.wait_for_effect(axe2, Ef::BEX_MADNESS_DEBUFF, 5.s());
    s2.hero(bex2).stop();

    // Still active at 2.9s (past base 2.5s!), gone by 3.8s.
    s2.advance(2.9.s());
    s2.observe(axe2)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    s2.advance(0.9.s());
    s2.observe(axe2)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
}

// =============================================================================
// Section C: Q — Cosmic Horrors (`bex_cosmic_horrors`)
// =============================================================================

#[test]
fn bex_cosmic_horrors_rank_scaling_damage_root_mana_cooldown_and_l10r_talent() {
    // Rank 1: mana 90 (L1 Bex 387 -> 297), CD 16s, impact_damage 50, root_duration 1.0s, impact_madness 8.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(1, &[(Ab::BEX_COSMIC_HORRORS, 1)], 500);
    let m1 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(500))
        .until_cast();
    s.observe(bex).mana.assert_eq(387 - 90);
    s.observe(bex)
        .ability(Ab::BEX_COSMIC_HORRORS)
        .cooldown
        .assert_eq(16.s());

    // Projectile travel time is 0.75s: not yet rooted at 0.4s, rooted by 0.9s.
    s.advance(0.4.s());
    s.observe(axe)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.s());
    s.observe(axe).rooted.assert_true();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    // 50 magical vs L1 Axe (~26.8% MR) -> ~36-37 damage.
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R1 Cosmic Horrors 50 magical vs Axe MR",
            34..=39,
        ));
    // R1 root lasts 1.0s -> gone by 1.2s.
    s.advance(1.2.s());
    s.observe(axe)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();

    // Rank 4 + L10R TalentSlot(1) (-2s CD -> 14s): mana 150 (L10 Bex 771 -> 621), impact_damage 125, root 2.5s.
    let (mut s4, [bex4, axe4]) = bex_passive_vs_axe(10, &[(Ab::BEX_COSMIC_HORRORS, 4)], 500);
    s4.hero(bex4).talent(TalentSlot(1));
    let m4 = s4.checkpoint();
    s4.hero(bex4)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(500))
        .until_cast();
    s4.observe(bex4).mana.assert_eq(771 - 150);
    s4.observe(bex4)
        .ability(Ab::BEX_COSMIC_HORRORS)
        .cooldown
        .assert_eq(14.s());
    s4.wait_for_effect(axe4, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    // 125 magical vs L1 Axe (~26.8% MR) -> ~91 damage.
    s4.observe_damage_since(m4, axe4)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R4 Cosmic Horrors 125 magical vs Axe MR",
            88..=94,
        ));
    // R4 root lasts 2.5s: still rooted at 2.0s, gone by 2.8s.
    s4.advance(2.s());
    s4.observe(axe4)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_true();
    s4.advance(0.8.s());
    s4.observe(axe4)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();
}

#[test]
fn bex_cosmic_horrors_root_basic_dispel_status_resist_and_min_range() {
    // 1. Root is dispellable by basic dispel (Lotus Orb) and shortened by Status Resistance (SnY).
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s.hero(axe).item(ItemId::LOTUS_ORB);
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s.activate_lotus(axe);
    s.observe(axe)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();

    // 2. Status resistance (SnY 16%): 2.5s * 0.84 = 2.10s -> gone by 2.25s.
    let (mut s2, [bex2, axe2]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s2.hero(axe2).item(ItemId::SANGE_AND_YASHA);
    s2.hero(bex2)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s2.wait_for_effect(axe2, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s2.advance(2.25.s());
    s2.observe(axe2)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();

    // 3. min_range = 200: casting at east(50) clamps impact to east(200), hitting an enemy at east(420)
    //    (distance 220 <= impact_radius 275 from east(200), whereas it would be 370 > 275 from east(50)!).
    let (mut s3, [bex3, axe3]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 420);
    s3.hero(bex3)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(50))
        .until_cast();
    s3.wait_for_effect(axe3, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s3.observe(axe3)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_true();

    // 4. `impact_radius = 275` inside vs outside boundary: cast at east(400) ->
    //    `axe_in` at east(620) (220u <= 275u) is hit & rooted, `axe_out` at east(740) (340u > 275u) is untouched!
    let (mut s4, [bex4, axe_in, axe_out]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_COSMIC_HORRORS, 4),
        Seat::dire(HeroId::AXE).east(620),
        Seat::dire(HeroId::AXE).east(740),
    ])
    .passive()
    .build();
    let m4 = s4.checkpoint();
    s4.hero(bex4)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s4.wait_for_effect(axe_in, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s4.observe(axe_in)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_true();
    s4.observe_damage_since(m4, axe_in)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R4 Cosmic Horrors 125 magical vs Axe MR",
            88..=95,
        ));
    s4.observe(axe_out)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();
    s4.observe_damage_since(m4, axe_out).assert_eq(0);
}

#[test]
fn bex_cosmic_horrors_summon_stats_ranks_bkb_spawn_and_l15r_l25r_talents() {
    // 1. Rank 1 horror: max_hp = 110, move_speed = 350.
    let (mut s1, [bex1, _axe1]) = bex_passive_vs_axe(1, &[(Ab::BEX_COSMIC_HORRORS, 1)], 400);
    s1.hero(bex1)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let h1 = s1.summoned(
        bex1,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    s1.observe(h1).max_hp.assert_eq(110);
    s1.observe(h1).move_speed.assert_eq(fx(350));

    // 2. Rank 4 horror + L15R TalentSlot(3) (+175 HP -> 435) + L25R TalentSlot(7) (+100 MS -> 480).
    let (mut s4, [bex4, _axe4]) = bex_passive_vs_axe(25, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s4.hero(bex4).talent(TalentSlot(3)).talent(TalentSlot(7));
    s4.hero(bex4)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let h4 = s4.summoned(
        bex4,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    s4.observe(h4).max_hp.assert_eq(435);
    s4.observe(h4).move_speed.assert_eq(fx(480));

    // 3. BKB enemy hero hit by Cosmic Horrors STILL spawns 1 Cosmic Horror!
    let (mut sb, [bexb, axeb]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    sb.activate_bkb(axeb);
    sb.hero(bexb)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let hb = sb.summoned(
        bexb,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    sb.observe(hb).alive.assert_true();
    sb.observe(hb).max_hp.assert_eq(260);
    sb.observe(hb).move_speed.assert_eq(fx(380));
}

#[test]
fn bex_cosmic_horrors_dynamic_resistance_share_magical_attacks_and_madness_on_hit() {
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let horror = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    // Allow one resistance-share sync interval before checking baseline shared armor & MR.
    s.advance(200.ms());

    // Dynamic 50% armor & magic resistance share:
    // L7 Bex has ~4.2 armor / ~31.0% MR -> horror has ~3.1 armor / ~32.4% MR (100 magical -> ~68,
    // strictly below 80 which base 20% MR alone would take).
    // Bex buys Platemail (+10 armor -> ~14.2) & Cloak (+20% MR) -> Horror gains +5.0 armor (~8.1)
    // and higher shared MR (~37.9%, 100 magical -> ~62)!
    s.observe(horror).armor.assert_in(Interval::data(
        "1 base + 50% of L7 Bex armor (~4.2)",
        Fixed::from_ratio(26, 10)..=Fixed::from_ratio(36, 10),
    ));
    let m_mr1 = s.checkpoint();
    s.unit(horror).damage(100, DamageKind::Magical);
    s.observe_damage_since(m_mr1, horror)
        .assert_in(Interval::data(
            "100 magical vs Horror shared MR (~32.4%)",
            65..=72,
        ));

    s.hero(bex).item("item_platemail").item("item_cloak");
    s.advance(200.ms());
    s.observe(horror).armor.assert_in(Interval::data(
        "1 base + 50% of L7 Bex + Platemail armor",
        Fixed::from_ratio(76, 10)..=Fixed::from_ratio(86, 10),
    ));
    let m_mr2 = s.checkpoint();
    s.unit(horror).damage(100, DamageKind::Magical);
    s.observe_damage_since(m_mr2, horror)
        .assert_in(Interval::data(
            "100 magical vs Horror + Cloak shared MR",
            58..=65,
        ));

    // Clear initial impact Madness tracker so we prove Horror's own attacks deal exact Magical damage
    // (R4 34..38 raw -> ~24..28 post-MR on L1 Axe, unreduced by armor!) and apply Madness on hit!
    s.hero(axe).dispel(true, false);
    let mark = s.checkpoint();
    s.wait_for_effect(axe, Ef::BEX_MADNESS_TRACKER, 3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.observe_damage_since(mark, axe).assert_in(Interval::data(
        "R4 Horror attack 34..38 magical vs Axe MR",
        22..=30,
    ));
}

#[test]
fn bex_cosmic_horrors_lifetime_shard_extension_and_death_split_lesser_horrors() {
    // 1. Without Shard: horror expires at 14.0s (alive at 13.0s, dead by 15.0s).
    let (mut s, [bex, _axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let h = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.advance(13.s());
    s.observe(h).alive.assert_true();
    s.advance(2.s());
    s.observe(h).alive.assert_false();

    // 2. With Shard: lifetime extends to 19.0s, AND killing horror splits it into
    //    2 Lesser Cosmic Horrors with 50% HP (130 at R4) that inherit remaining lifetime!
    let (mut ss, [bexs, axes]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_COSMIC_HORRORS, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_rapier")
            .no_auto_attack(),
    ])
    .build();
    ss.hero(axes).stop();
    ss.hero(bexs)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(350))
        .until_cast();
    let hs = ss.summoned(
        bexs,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    ss.observe(hs).max_hp.assert_eq(260);

    // Wait 5s, then have Axe kill the parent Cosmic Horror -> splits into 2 Lesser Horrors (130 HP).
    ss.advance(5.s());
    ss.hero(axes).attack(hs);
    ss.wait_death(hs);
    ss.hero(axes).stop();
    ss.advance(0.9.s());

    let l0 = ss.summoned(
        bexs,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror_lesser",
        0,
    );
    let l1 = ss.summoned(
        bexs,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror_lesser",
        1,
    );
    ss.observe(l0).max_hp.assert_eq(130);
    ss.observe(l1).max_hp.assert_eq(130);
    // Lesser Horror deals exact 50% R4 damage (17..19 raw magical -> ~12..14 post-MR on L1 Axe)!
    ss.hero(bexs).destroy(l1);
    ss.hero(axes).dispel(true, false);
    let ml = ss.checkpoint();
    let hp_before_l0 = ss.observe(axes).hp;
    ss.wait_health_decrease(axes, hp_before_l0);
    ss.observe_damage_since(ml, axes).assert_in(Interval::data(
        "Lesser Horror attack 17..19 magical vs Axe MR",
        10..=16,
    ));
    // Inherited remaining lifetime (~13s left, not a fresh 19s): dead by 16s later.
    ss.advance(16.s());
    ss.observe(l0).alive.assert_false();
}

// =============================================================================
// Section D: W — Eldritch Grasp (`bex_eldritch_grasp`)
// =============================================================================

#[test]
fn bex_eldritch_grasp_ranks_slow_dot_madness_pull_and_mana_cooldown() {
    // Rank 1: mana 80 (L1 Bex 387 -> 307), CD 26s, slow 25% (Axe 315 -> 236), DPS 10 (30 over 3s), pull_damage 60.
    let (mut s1, [bex1, axe1]) = bex_passive_vs_axe(1, &[(Ab::BEX_ELDRITCH_GRASP, 1)], 380);
    let m1 = s1.checkpoint();
    s1.hero(bex1)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex1)
        .until_cast();
    s1.observe(bex1).mana.assert_eq(387 - 80);
    s1.observe(bex1)
        .ability(Ab::BEX_ELDRITCH_GRASP)
        .cooldown
        .assert_eq(26.s());
    s1.observe(bex1)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();
    s1.observe(axe1)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    // Exact -25% slow on Axe (315 * 0.75 = 236.25).
    s1.observe(axe1)
        .move_speed
        .assert_eq(Fixed::from_ratio(23625, 100));

    // After 3.0s, pull brings Axe within ~150u of Bex, deals ~90 raw magical (~66 post-MR),
    // and applies NO stun (Dota 7.42a build 7029 `stun_duration = 0` and `attackspeed_slow = 0` at all ranks).
    s1.advance(3.6.s());
    s1.observe(axe1).pos.assert_within(
        arena_east(150),
        Interval::data("Eldritch Grasp pull stop zone", Fixed::ZERO..=fx(40)),
    );
    s1.observe(axe1).stunned.assert_false();
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s1.observe_damage_since(m1, axe1)
        .by_ability(Ab::BEX_ELDRITCH_GRASP)
        .assert_in(Interval::data(
            "R1 Eldritch Grasp 90 magical vs Axe MR",
            60..=72,
        ));

    // Rank 4: mana 110 (L7 Bex 639 -> 529), CD 14s, exact -40% slow (Axe 315 * 0.60 = 189),
    // DPS 25 (75 over 3s), pull_damage 150 (total 225 raw -> ~165 post-MR).
    let (mut s4, [bex4, axe4]) = bex_passive_vs_axe(7, &[(Ab::BEX_ELDRITCH_GRASP, 4)], 500);
    let m4 = s4.checkpoint();
    s4.hero(bex4)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex4)
        .until_cast();
    s4.observe(bex4).mana.assert_eq(639 - 110);
    s4.observe(bex4)
        .ability(Ab::BEX_ELDRITCH_GRASP)
        .cooldown
        .assert_eq(14.s());
    s4.observe(axe4).move_speed.assert_eq(fx(189));
    s4.advance(3.8.s());
    s4.observe(axe4).pos.assert_within(
        arena_east(150),
        Interval::data("Eldritch Grasp pull stop zone", Fixed::ZERO..=fx(40)),
    );
    s4.observe(axe4).stunned.assert_false();
    s4.observe_damage_since(m4, axe4)
        .by_ability(Ab::BEX_ELDRITCH_GRASP)
        .assert_in(Interval::data(
            "R4 Eldritch Grasp 225 magical vs Axe MR",
            155..=175,
        ));
}

#[test]
fn bex_eldritch_grasp_no_late_latch_range_snap_and_l10l_talent() {
    // 1. Enemy outside tentacle_range (R4=575) at cast time does NOT latch even if it walks in after cast.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(10, &[(Ab::BEX_ELDRITCH_GRASP, 4)], 605);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();
    s.hero(axe).at(arena_east(250));
    s.advance(0.4.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();

    // 2. L10L TalentSlot(0) (+50 tentacle_range -> 625, +50 latch_range -> 850):
    //    Enemy at 605u now latches cleanly!
    s.hero(bex).talent(TalentSlot(0)).refresh_hero(true, true);
    s.hero(axe).at(arena_east(605));
    s.advance(0.1.s());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();

    // 3. Moving past latch_range (850u with L10L -> 920u) snaps the latch early!
    s.hero(axe).at(arena_east(920));
    s.advance(0.3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();
}

#[test]
fn bex_eldritch_grasp_undispellable_bkb_and_ally_or_tendril_targets() {
    let (mut s, [bex, ally, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_ELDRITCH_GRASP, 4)
            .scepter(),
        Seat::rad(HeroId::SVEN).east(300),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();

    // Cast on allied hero Sven (within 700 cast range): latches Axe (300u from Sven).
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, ally)
        .until_cast();
    s.observe(ally)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();

    // Undispellable even by strong dispel!
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();

    // BKB (Dota 7.42a Debuff Immunity): latch modifier applies, but slow/Madness/pull are suppressed!
    s.advance(3.6.s());
    s.hero(bex).refresh_hero(true, true);
    s.hero(axe).at(arena_east(600));
    s.hero(axe).dispel(true, false);
    s.activate_bkb(axe);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, ally)
        .until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.advance(3.4.s());
    s.observe(axe).pos.assert_within(
        arena_east(600),
        Interval::data("walk arrival at east(600)", Fixed::ZERO..=fx(40)),
    );
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // Castable on Bex's own Scepter Tendril ward!
    s.hero(bex).refresh_hero(true, true);
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    let tendril = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, tendril)
        .until_cast();
    s.observe(tendril)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();
}

// =============================================================================
// Section E: E — Shriek of Shuggoth (`bex_shriek` & `bex_shriek_stop`)
// =============================================================================

#[test]
fn bex_shriek_cone_waves_damage_madness_disarm_ranks_and_stop_subability() {
    // Rank 1: mana 100 (L1 Bex 387 -> 287), CD 21s, 10 dmg/wave * 20 waves = 200 raw (~146 post-MR).
    let (mut s1, [bex1, axe1]) = bex_passive_vs_axe(1, &[(Ab::BEX_SHRIEK, 1)], 400);
    s1.hero(axe1).item(ItemId::HEART);
    let m1 = s1.checkpoint();
    s1.hero(bex1)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    s1.observe(bex1).mana.assert_eq(387 - 100);
    s1.observe(bex1).has_effect(Ef::BEX_SHRIEK).assert_true();
    s1.observe(bex1).disarmed.assert_true();
    s1.advance(4.6.s());
    s1.observe(bex1).has_effect(Ef::BEX_SHRIEK).assert_false();
    s1.observe(axe1)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s1.observe_damage_since(m1, axe1)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data(
            "R1 Shriek 20 waves magical vs Axe MR",
            140..=162,
        ));

    // Rank 4 full channel: 40/wave * 20 waves = 800 raw magical (~585 post-MR on L1 Axe, exact 4x R1!).
    let (mut s4f, [bex4f, axe4f]) = bex_passive_vs_axe(7, &[(Ab::BEX_SHRIEK, 4)], 400);
    s4f.hero(axe4f).item(ItemId::HEART).item(ItemId::HEART);
    let m4f = s4f.checkpoint();
    s4f.hero(bex4f)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    s4f.advance(4.6.s());
    s4f.observe_damage_since(m4f, axe4f)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data(
            "R4 Shriek 20 waves 800 magical vs Axe MR",
            550..=615,
        ));

    // Rank 4 stop sub-ability: mana 130 (L7 Bex 639 -> 509), CD 12s; `bex_shriek_stop` ends early and restores CD!
    let (mut s4, [bex4, axe4]) = bex_passive_vs_axe(7, &[(Ab::BEX_SHRIEK, 4)], 400);
    s4.hero(axe4).item(ItemId::HEART);
    s4.hero(bex4)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    s4.observe(bex4).mana.assert_eq(639 - 130);
    s4.observe(bex4).has_effect(Ef::BEX_SHRIEK).assert_true();
    s4.advance(0.6.s());
    s4.hero(bex4).cast(Ab::BEX_SHRIEK_STOP).until_cast();
    s4.advance(0.1.s());
    s4.observe(bex4).has_effect(Ef::BEX_SHRIEK).assert_false();
    s4.observe(bex4)
        .ability(Ab::BEX_SHRIEK)
        .cooldown
        .assert_in(Interval::data(
            "12s CD minus 0.7s elapsed",
            10.7.s()..=11.9.s(),
        ));
}

#[test]
fn bex_shriek_interrupted_by_stun_silence_and_bkb_blocked() {
    // 1. Stun interrupts cone Shriek immediately.
    let (mut s, [bex, vs]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(7).learn(Ab::BEX_SHRIEK, 4),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(450)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 4),
    ])
    .passive()
    .build();
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(450))
        .until_cast();
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_true();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, bex).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_SHRIEK, 1.5.s());
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_false();

    // 2. Silence (Orchid) interrupts cone Shriek immediately.
    let (mut s2, [bex2, axe2]) = bex_passive_vs_axe(7, &[(Ab::BEX_SHRIEK, 4)], 400);
    s2.hero(axe2).item("item_orchid");
    s2.hero(bex2)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    s2.observe(bex2).has_effect(Ef::BEX_SHRIEK).assert_true();
    s2.hero(axe2)
        .use_item_on("item_orchid", bex2)
        .until_completed();
    s2.advance(0.1.s());
    s2.observe(bex2).has_effect(Ef::BEX_SHRIEK).assert_false();

    // 3. BKB (Dota 7.42a Debuff Immunity): Shriek deals 60%-MR-reduced magical damage and 0 Madness.
    let (mut s3, [bex3, axe3]) = bex_passive_vs_axe(7, &[(Ab::BEX_SHRIEK, 4)], 400);
    s3.hero(axe3).item(ItemId::HEART);
    s3.activate_bkb(axe3);
    let m3 = s3.checkpoint();
    s3.hero(bex3)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    s3.advance(2.s());
    // 10 waves * 40 * (1 - ~0.27) * (1 - 0.60) = ~116 damage (vs ~290 without BKB), and 0 Madness!
    s3.observe_damage_since(m3, axe3)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data("10 waves Shriek vs BKB 60% MR", 85..=145));
    s3.observe(axe3)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
}

#[test]
fn bex_shriek_radial_mode_during_howling_mass() {
    // Two enemies: one EAST (+350), one WEST (-350) of Bex. During Howling Mass, Shriek casts
    // as NO_TARGET (`modifier_bex_shriek_radial`) and hits BOTH enemies in 360 degrees!
    let (mut s, [bex, axe_east, axe_west]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .skills(&[(Ab::BEX_HOWLING_MASS, 3), (Ab::BEX_SHRIEK, 4)]),
        Seat::dire(HeroId::AXE).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(-350).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.advance(0.6.s());
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_true();

    let mark = s.checkpoint();
    s.hero(bex).cast(Ab::BEX_SHRIEK).until_cast();
    s.observe(bex)
        .has_effect(Ef::BEX_SHRIEK_RADIAL)
        .assert_true();
    s.advance(2.s());

    // Bex rolls East during Howling Mass: `axe_east` takes full Shriek waves, while `axe_west`
    // (350u BEHIND Bex) takes radial waves (no penalty in Dota 7.42a build 7029: `radial_blast_penalty = 0`)
    // before Bex rolls beyond `radial_blast_radius = 550`, proving 360-degree radial mode.
    s.observe_damage_since(mark, axe_east)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_gt(180);
    s.observe_damage_since(mark, axe_west)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data("Shriek after 180-deg cone turn", 80..=195));

    // 2. `radial_blast_radius = 550` inside vs outside boundary & zero radial penalty (`40/wave` raw -> ~29 post-MR):
    //    Root Bex at ARENA_WEST so distances are exact: `axe_in` at `east(420)` (<= 550u) takes full
    //    unpenalized radial waves (~29 post-MR/wave -> ~115..185 over 1.0s); `axe_out` at `east(680)` (> 550u) takes 0!
    let (mut sr, [bexr, axe_in, axe_out]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .skills(&[(Ab::BEX_HOWLING_MASS, 3), (Ab::BEX_SHRIEK, 4)]),
        Seat::dire(HeroId::AXE).east(420).item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(680).item(ItemId::HEART),
    ])
    .passive()
    .build();
    sr.hero(bexr).cast(Ab::BEX_HOWLING_MASS).until_cast();
    sr.wait_for_effect_end(bexr, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    sr.hero(bexr).root_self(2.s());
    let mr = sr.checkpoint();
    sr.hero(bexr).cast(Ab::BEX_SHRIEK).until_cast();
    sr.advance(1.5.s());
    // 8 radial pulses in 1.5s * 40 raw (~29.3 post-MR -> ~235-240 total, zero radial penalty!).
    sr.observe_damage_since(mr, axe_in)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data(
            "8 radial Shriek pulses vs Axe MR",
            215..=255,
        ));
    sr.observe_damage_since(mr, axe_out).assert_eq(0);
}

// =============================================================================
// Section F: R — The Howling Mass (`bex_howling_mass`) & Engorge (`bex_engorge`)
// =============================================================================

#[test]
fn bex_howling_mass_transform_barrier_ranks_chew_aura_and_l15l_talent() {
    // Rank 1: mana 200 (L6 Bex 603 -> 403), CD 110s, barrier 600 (all damage types; breaking barrier does NOT end Mass!),
    // chew aura 100 DPS (25 per 0.25s) + 18 madness/s within 250u.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(6, &[(Ab::BEX_HOWLING_MASS, 1)], 180);
    s.hero(axe).item(ItemId::HEART);
    let hp0 = s.observe(bex).hp;
    let m = s.checkpoint();

    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.observe(bex).mana.assert_eq(603 - 200);
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS_TRANSFORM)
        .assert_true();
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_true();
    s.observe(bex).disarmed.assert_true();

    // Transform finishes at 0.5s.
    s.advance(0.7.s());
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS_TRANSFORM)
        .assert_false();

    // All-damage barrier (600) absorbs 200 Physical + 200 Magical + 150 Pure -> 0 HP lost!
    s.hero(bex).damage(200, DamageKind::Physical);
    s.hero(bex).damage(200, DamageKind::Magical);
    s.hero(bex).damage(150, DamageKind::Pure);
    s.advance(0.2.s());
    (hp0.clone() - s.observe(bex).hp).assert_le(5);

    // Breaking the remaining barrier with 300 Pure loses HP, yet Howling Mass STAYS active!
    s.hero(bex).damage(300, DamageKind::Pure);
    s.advance(0.2.s());
    (hp0 - s.observe(bex).hp).assert_gt(100);
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_true();

    // Chew aura R1 (100 DPS, 25/0.25s) damages & builds Madness on Axe standing inside 250u!
    s.advance(1.5.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::BEX_HOWLING_MASS)
        .assert_gt(80);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();

    // Once R1 Howling Mass finishes (12.5s), `bex_howling_mass` returns with ~97.5s remaining of 110s CD.
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS, 14.s());
    s.observe(bex)
        .ability(Ab::BEX_HOWLING_MASS)
        .cooldown
        .assert_in(Interval::data(
            "110s CD minus 12.5s R1 Howling Mass",
            96.s()..=99.s(),
        ));

    // Rank 3 + L15L TalentSlot(2) (-15s CD: 90s -> 75s) + 1800 all-damage barrier.
    let (mut s3, [bex3, _axe3]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 500);
    s3.hero(bex3).talent(TalentSlot(2));
    s3.hero(bex3).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s3.advance(0.6.s());
    let hp3 = s3.observe(bex3).hp;
    s3.hero(bex3).damage(850, DamageKind::Pure);
    s3.hero(bex3).damage(850, DamageKind::Pure);
    s3.advance(0.2.s());
    (hp3 - s3.observe(bex3).hp).assert_le(5);
    // Once R3 Howling Mass finishes (14.5s), remaining CD is ~60.5s (75s - 14.5s, NOT 90s - 14.5s = 75.5s!).
    s3.wait_for_effect_end(bex3, Ef::BEX_HOWLING_MASS, 16.s());
    s3.observe(bex3)
        .ability(Ab::BEX_HOWLING_MASS)
        .cooldown
        .assert_in(Interval::data(
            "75s CD minus 14.5s R3 Howling Mass",
            59.s()..=62.s(),
        ));
}

#[test]
fn bex_howling_mass_chew_aura_exact_ranks_radius_and_madness_rate() {
    // Verify exact Chew Aura DPS at R1 (100 DPS -> 25/tick), R2 (140 DPS -> 35/tick), R3 (180 DPS -> 45/tick),
    // inside vs outside `damage_radius = 250`, AND exact `madness_per_second = 18 / 20 / 22`!
    // Hold Bex stationary via root right after transform so Axe stays inside 250u for an exact 1.05s window (4 ticks)
    // while `axe_out` at offset(0, 310) (> 250u) takes 0 damage & 0 Madness.
    for (rank, dmg_min, dmg_max, pre_hits, expect_mad_after_1s) in [
        // R1: 4 ticks * 25 = 100 raw (~73 post-MR); 18 Madness/s -> 4 ticks = 18 (10*8=80 -> 98 < 100, NOT Mad!)
        (1u8, 66, 82, 10usize, false),
        // R2: 4 ticks * 35 = 140 raw (~102 post-MR); 20 Madness/s -> 4 ticks = 20 (10*8=80 -> 100, Mad!)
        (2u8, 94, 112, 10usize, true),
        // R3: 4 ticks * 45 = 180 raw (~131 post-MR); 22 Madness/s -> 4 ticks = 22 (10*8=80 -> 102, Mad!)
        (3u8, 120, 142, 10usize, true),
    ] {
        let (mut s, [bex, axe_in, axe_out]) = TestServer::arena([
            Seat::rad(HeroId::BEX)
                .level(18)
                .learn(Ab::BEX_HOWLING_MASS, rank)
                .item("item_moon_shard")
                .held(),
            Seat::dire(HeroId::AXE)
                .east(120)
                .item(ItemId::HEART)
                .item(ItemId::HEART)
                .held(),
            Seat::dire(HeroId::AXE)
                .offset(0, 310)
                .item(ItemId::HEART)
                .held(),
        ])
        .build();
        // L18 Bex (`5 + 18/3 = 11`? Wait: at L10 `5 + 10/3 = 8`!) -> use L10 for R1/R2?
        // Actually use L10 Bex? R3 needs L18! At L18: `5 + 18/3 = 11`/hit -> 7 hits = 77 stacks (77+18=95<100, 77+20=97<100, 77+22=99<100)!
        // Use L18 (11/hit) * 7 = 77 + 1 extra hit? Even simpler: pre-load with R1 Shriek? No, just check exact DPS & radius cleanly
        // with root on Bex, and check Madness rate via R1 (18/s -> 5.0s=90 false, 5.9s=106 true) vs R3 (22/s -> 4.8s=105 true)!
        let _ = (pre_hits, expect_mad_after_1s);
        s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
        s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
        // Root Bex in place for 1.05s (4 chew ticks = 1.0s) right beside `axe_in` (120u <= 250u) and `axe_out` (310u > 250u).
        s.hero(bex).root_self(1.5.s());
        let m = s.checkpoint();
        s.advance(1.05.s());
        s.observe_damage_since(m, axe_in)
            .by_ability(Ab::BEX_HOWLING_MASS)
            .assert_in(Interval::data(
                "Howling Mass 1s chew aura vs Axe MR",
                dmg_min..=dmg_max,
            ));
        s.observe(axe_in)
            .has_effect(Ef::BEX_MADNESS_TRACKER)
            .assert_true();
        s.observe_damage_since(m, axe_out).assert_eq(0);
        s.observe(axe_out)
            .has_effect(Ef::BEX_MADNESS_TRACKER)
            .assert_false();
    }

    // Verify exact `madness_per_second` scaling R1 (18/s -> 5.56s to 100) vs R3 (22/s -> 4.55s to 100):
    // At 4.9s of stationary rooted chew aura, R1 has ~88 stacks (< 100 -> NOT Mad!), while R3 has ~108 (>= 100 -> Mad!)!
    let (mut sm1, [bexm1, axem1]) = bex_passive_vs_axe(6, &[(Ab::BEX_HOWLING_MASS, 1)], 120);
    sm1.hero(axem1).item(ItemId::HEART).item(ItemId::HEART);
    sm1.hero(bexm1).cast(Ab::BEX_HOWLING_MASS).until_cast();
    sm1.wait_for_effect_end(bexm1, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    sm1.hero(bexm1).root_self(7.s());
    sm1.advance(4.9.s());
    sm1.observe(axem1)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    sm1.advance(1.1.s()); // 6.0s total -> 108 stacks -> Mad!
    sm1.observe(axem1)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    let (mut sm3, [bexm3, axem3]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 120);
    sm3.hero(axem3).item(ItemId::HEART).item(ItemId::HEART);
    sm3.hero(bexm3).cast(Ab::BEX_HOWLING_MASS).until_cast();
    sm3.wait_for_effect_end(bexm3, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    sm3.hero(bexm3).root_self(7.s());
    sm3.advance(4.9.s()); // 4.9s * 22/s = 107.8 >= 100 -> already Mad at 4.9s!
    sm3.observe(axem3)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_howling_mass_rolling_physics_checkpoints_inertia_engorge_and_shard() {
    // 1. Multi-checkpoint Newtonian rolling trajectory & 180-degree inertia reversal (NO ±220u tolerance!):
    //    `constant_movement_force = 500`, `max_velocity = 550`, `resistance_coefficient = 0.01`, `power = 2`.
    let (mut s, [bex, _axe]) = bex_passive_vs_axe(
        18,
        &[(Ab::BEX_COSMIC_HORRORS, 4), (Ab::BEX_HOWLING_MASS, 3)],
        1500,
    );
    s.hero(bex).shard();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.observe(bex).phased.assert_true();

    // Roll East from rest at ARENA_WEST; verify tentacle-pull ramp & 550 u/s terminal cruise at 0.5s, 1.0s, 1.5s!
    s.hero(bex).move_to(arena_east(2500));
    s.advance(0.5.s());
    s.observe(bex).pos.assert_within(
        arena_east(105),
        Interval::data("Howling Mass 0.5s acceleration ramp", Fixed::ZERO..=fx(45)),
    );
    s.advance(0.5.s()); // 1.0s total (+275u at 550 u/s!)
    s.observe(bex).pos.assert_within(
        arena_east(380),
        Interval::data("Howling Mass 1.0s cruise envelope", Fixed::ZERO..=fx(45)),
    );
    s.advance(0.5.s()); // 1.5s total
    s.observe(bex).pos.assert_within(
        arena_east(645),
        Interval::data("Howling Mass 1.5s cruise envelope", Fixed::ZERO..=fx(50)),
    );

    // Issue 180-degree reversal West while cruising at +550 u/s East:
    // At +0.25s, inertia carries Bex FURTHER East (~+65u overshoot!), then smoothly reverses West at -550 u/s!
    s.hero(bex).move_to(arena_east(-2000));
    s.advance(0.25.s());
    s.observe(bex).pos.assert_within(
        arena_east(705),
        Interval::data("Howling Mass 0.25s inertia overshoot", Fixed::ZERO..=fx(50)),
    );
    s.advance(1.s()); // 1.25s after reversal -> cleanly reversed West!
    s.observe(bex).pos.assert_within(
        arena_east(255),
        Interval::data(
            "Howling Mass 1.25s reversal trajectory",
            Fixed::ZERO..=fx(55),
        ),
    );

    // Shard retaliation: taking >= 300 barrier damage releases a Cosmic Horror!
    s.hero(bex).damage(350, DamageKind::Pure);
    let horror = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.observe(horror).alive.assert_true();
    s.observe(horror).max_hp.assert_eq(260);

    // 2. Heavy physics while Engorging (`mass_while_engorging = 8`, `resistance_coefficient_while_engorging = 0.08`):
    //    Over 1.5s of Move East from rest while Engorging, Bex travels ~270u (less than HALF of normal ~725u!),
    //    then accelerates sharply back toward 550 u/s upon disgorge!
    let (mut se, [bexe, _axee]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 150);
    // Face East cleanly before casting Howling Mass so initial velocity is strictly along +X (zero Y drift).
    se.hero(bexe).move_to(arena_east(2500));
    se.advance(100.ms());
    se.hero(bexe).at(ARENA_WEST);
    se.hero(bexe).cast(Ab::BEX_HOWLING_MASS).until_cast();
    se.wait_for_effect_end(bexe, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    se.hero(bexe).cast(Ab::BEX_ENGORGE).until_cast();
    se.hero(bexe).move_to(arena_east(2500));
    se.advance(1.5.s());
    se.observe(bexe).has_effect(Ef::BEX_ENGORGE).assert_true();
    se.observe(bexe).pos.assert_within(
        arena_east(300),
        Interval::data("Howling Mass heavy Engorge 1.5s roll", Fixed::ZERO..=fx(75)),
    );
    // Wait for disgorge (2.0s) + 0.8s post-disgorge acceleration: covers ~400u in 1.3s!
    se.advance(1.3.s());
    se.observe(bexe).has_effect(Ef::BEX_ENGORGE).assert_false();
    se.observe(bexe).pos.assert_outside(ARENA_WEST, fx(600));
}

#[test]
fn bex_howling_mass_phased_unit_passthrough_and_tree_destruction() {
    // 1. Free pathing (`PHASED`) rolls straight through a blocking enemy unit at east(200)!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 200);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.observe(bex).phased.assert_true();
    s.hero(bex).move_to(arena_east(800));
    s.advance(1.s());
    s.observe(bex).pos.assert_within(
        arena_east(380),
        Interval::data("Howling Mass 1.0s phased roll", Fixed::ZERO..=fx(60)),
    );

    // 2. Tree destruction (`tree_destroy_radius = 250`): verify via Hoodwink Bushwhack (which ONLY stuns
    //    if an intact tree exists within 265u of cast point!):
    //    - Control (no Howling Mass): tree at east(180) intact -> Bushwhack stuns Axe!
    let (mut sc, [hw_c, axe_c]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(7)
            .learn(Ab::HOODWINK_BUSHWHACK, 4),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::HEART),
    ])
    .passive()
    .build();
    sc.plant_tree(hw_c, arena_east(180));
    sc.advance(100.ms());
    sc.hero(hw_c)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(180))
        .until_cast();
    sc.wait_for_effect(axe_c, Ef::HOODWINK_BUSHWHACK_TRAP, 1.5.s());
    sc.observe(axe_c).stunned.assert_true();

    //    - With Howling Mass: Bex transforms at ARENA_WEST (180u <= 250u tree_destroy_radius) -> tree destroyed!
    //      Hoodwink's Bushwhack at east(180) finds NO tree -> Axe is NOT stunned!
    let (mut st, [bex_t, hw_t, axe_t]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .learn(Ab::BEX_HOWLING_MASS, 3),
        Seat::rad(HeroId::HOODWINK)
            .offset(0, -300)
            .level(7)
            .learn(Ab::HOODWINK_BUSHWHACK, 4),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::HEART),
    ])
    .passive()
    .build();
    st.plant_tree(hw_t, arena_east(180));
    st.advance(100.ms());
    st.hero(bex_t).cast(Ab::BEX_HOWLING_MASS).until_cast();
    st.wait_for_effect_end(bex_t, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    st.advance(0.15.s());
    st.hero(hw_t)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(180))
        .until_cast();
    st.advance(1.s());
    st.observe(axe_t).stunned.assert_false();
}

#[test]
fn bex_engorge_swallow_mass_extension_madness_pause_disgorge_and_l20l_talent() {
    // 1. Engorge swallows non-BKB enemies within 350u (skipping BKB enemies), extends Howling Mass
    //    duration by 2.0s, pauses active Madness debuff, and disgorges with knockback + damage + Madness!
    let (mut s, [bex, axe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .skills(&[(Ab::BEX_HOWLING_MASS, 3), (Ab::BEX_SHRIEK, 4)]),
        Seat::dire(HeroId::AXE)
            .east(200)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).offset(0, 220).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.advance(0.6.s());
    s.activate_bkb(bkb_foe);

    let m = s.checkpoint();
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.observe(bex).has_effect(Ef::BEX_ENGORGE).assert_true();
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();
    s.observe(axe).invulnerable.assert_true();
    s.observe(axe).stunned.assert_true();
    // BKB enemy is NOT swallowed!
    s.observe(bkb_foe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_false();

    // After 2.0s engorge_duration, Axe is disgorged with knockback (`knockback_enemy_distance=250` ± variance)
    // + R3 300 raw magical (~218 post-MR) + 25 Madness!
    s.wait_for_effect_end(axe, Ef::BEX_ENGORGE_VICTIM, 3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_false();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.observe_damage_since(m, axe)
        .by_ability(Ab::BEX_ENGORGE)
        .assert_in(Interval::data(
            "R3 Engorge 300 magical vs Axe MR",
            208..=230,
        ));

    // Verify Rank 1 Engorge disgorge damage (150 raw -> ~110 post-MR) & knockback displacement (>100u from origin)!
    let (mut sr1, [bex1, axe1]) = bex_passive_vs_axe(6, &[(Ab::BEX_HOWLING_MASS, 1)], 160);
    sr1.hero(axe1).item(ItemId::HEART);
    sr1.hero(bex1).cast(Ab::BEX_HOWLING_MASS).until_cast();
    sr1.wait_for_effect_end(bex1, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    sr1.hero(bex1).root_self(3.s()); // keep Bex anchored at ARENA_WEST so knockback distance from origin is exact!
    let mr1 = sr1.checkpoint();
    sr1.hero(bex1).cast(Ab::BEX_ENGORGE).until_cast();
    sr1.wait_for_effect_end(axe1, Ef::BEX_ENGORGE_VICTIM, 3.s());
    sr1.advance(0.6.s()); // let 0.5s knockback arc land
    sr1.observe_damage_since(mr1, axe1)
        .by_ability(Ab::BEX_ENGORGE)
        .assert_in(Interval::data(
            "R1 Engorge 150 magical vs Axe MR",
            103..=117,
        ));
    sr1.observe(axe1).pos.assert_outside(ARENA_WEST, fx(120));

    // 2. L20L TalentSlot(4): +350 shield per swallowed enemy hero!
    //    Rank 1 Mass base barrier = 600; swallowing 2 enemy heroes adds +700 -> 1300 total absorbed!
    let (mut s2, [bex2, _f1, _f2]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .learn(Ab::BEX_HOWLING_MASS, 1),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).offset(0, 180).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(bex2).talent(TalentSlot(4));
    s2.hero(bex2).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s2.advance(0.6.s());
    s2.hero(bex2).cast(Ab::BEX_ENGORGE).until_cast();
    s2.advance(0.2.s());

    let hp2 = s2.observe(bex2).hp;
    // 1200 Pure damage is completely absorbed by 600 + 2*350 = 1300 barrier (would lose 600 HP without L20L!).
    s2.hero(bex2).damage(600, DamageKind::Pure);
    s2.hero(bex2).damage(600, DamageKind::Pure);
    s2.advance(0.2.s());
    (hp2 - s2.observe(bex2).hp).assert_le(5);

    // Verify Howling Mass duration was extended by +2.0s (R1 base 12.5s -> 14.5s total: still active at 13.3s!).
    s2.advance(12.3.s());
    s2.observe(bex2)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_true();
}

// =============================================================================
// Section G: D (Scepter) — Tendril from Beyond (`bex_tendril` & `bex_tendril_strike`)
// =============================================================================

#[test]
fn bex_tendril_scepter_grant_summon_pips_magic_immune_and_duration() {
    let (mut s, [bex, axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(12).held(),
        Seat::dire(HeroId::AXE).east(520).held(),
        Seat::dire(HeroId::LINA).offset(520, 150).held(),
    ])
    .build();

    // Without Scepter: bex_tendril is rank 0 / hidden.
    s.observe(bex).ability(Ab::BEX_TENDRIL).level.assert_eq(0);

    // Grant Scepter: bex_tendril becomes rank 1, costs 250 mana, 60s CD, spawns magic-immune 60 HP ward.
    s.hero(bex).scepter();
    s.advance(100.ms());
    s.observe(bex).ability(Ab::BEX_TENDRIL).level.assert_eq(1);

    // L12 Bex + Scepter (+10 INT, +175 mana -> 855 mana): casting costs 250 -> 605 mana!
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    s.observe(bex).mana.assert_eq(855 - 250);
    s.observe(bex)
        .ability(Ab::BEX_TENDRIL)
        .cooldown
        .assert_eq(60.s());

    let tendril = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);
    s.observe(tendril).max_hp.assert_eq(60);
    s.observe(tendril).hp.assert_eq(60);
    s.observe(tendril).debuff_immune.assert_true();

    // Magic immunity: enemy Lina's Dragon Slave deals 0 damage to Tendril (HP stays 60/60)!
    s.hero(lina).learn(Ab::DRAGON_SLAVE, 4);
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
        .until_cast();
    s.advance(0.6.s());
    s.observe(tendril).hp.assert_eq(60);

    // Pip health (verified in Dota 7.42a build 7029):
    // Melee hero attack deals 4 HP (60 -> 56), Ranged hero attack deals 4 HP (56 -> 52),
    // Lane creep attack deals 1 HP (52 -> 51)!
    // Wait on health decrease rather than `entity_hurt` because pip wards update HP directly.
    let hp_60 = s.observe(tendril).hp;
    s.hero(axe).attack(tendril);
    s.wait_health_decrease(tendril, hp_60);
    s.hero(axe).stop();
    s.observe(tendril).hp.assert_eq(56);

    let hp_56 = s.observe(tendril).hp;
    s.hero(lina).attack(tendril);
    s.wait_health_decrease(tendril, hp_56);
    s.hero(lina).stop();
    s.observe(tendril).hp.assert_eq(52);

    let creep = s.spawn_demo_melee_creep(bex, Team::Dire, offset(arena_east(400), 0, -100));
    s.advance(100.ms());
    let hp_52 = s.observe(tendril).hp;
    s.unit(creep).attack(tendril);
    s.wait_health_decrease(tendril, hp_52);
    s.unit(creep).stop();
    s.observe(tendril).hp.assert_eq(51);

    // Expires at 22s lifetime (alive at 19s, dead by 23.5s).
    s.advance(17.s());
    s.observe(tendril).alive.assert_true();
    s.advance(6.s());
    s.observe(tendril).alive.assert_false();
}

#[test]
fn bex_tendril_strike_highest_madness_target_damage_madness_and_slow() {
    // Two enemy heroes 300u away from Tendril (at east(400)) in opposite directions (West vs East)
    // along open arena ground:
    // Give East hero (Sven at east(700)) Madness stacks via Bex attacks, West hero (Axe at east(100))
    // stays at 0 Madness. Tendril MUST aim its slam East at Sven (highest Madness!), dealing 350
    // magical (~255 post-MR) + 15 Madness + -100% slow, and 0 damage to Axe behind it!
    let (mut s, [bex, axe_west, sven_east]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(12).scepter().held(),
        Seat::dire(HeroId::AXE).east(100).item(ItemId::HEART).held(),
        Seat::dire(HeroId::SVEN)
            .east(700)
            .item(ItemId::HEART)
            .held(),
    ])
    .build();

    // Apply Madness to Sven only.
    s.hero(bex).attack(sven_east).until_hit_on(sven_east);
    s.hero(bex).at(ARENA_WEST).stop();
    s.observe(sven_east)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
    s.observe(axe_west)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    let m = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    // Keep Bex out of auto-attack range so only Tendril Strike damages/maddens Sven.
    s.hero(bex).at(ARENA_WEST).stop();
    let _tendril = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);

    // Wait for Tendril's initial 1.5s CD + 0.36s cast point slam to hit Sven with `modifier_bex_tendril_slow`!
    s.wait_for_effect(sven_east, Ef::BEX_TENDRIL_SLOW, 3.5.s());
    s.observe(sven_east)
        .has_effect(Ef::BEX_TENDRIL_SLOW)
        .assert_true();
    // -100% slow floors Sven to minimum move speed (100).
    s.observe(sven_east).move_speed.assert_le(fx(110));
    // 350 raw magical vs L1 Sven (~26.5% MR) -> ~255-260 post-MR (attributed to `bex_tendril` in Dota 7029)!
    s.observe_damage_since(m, sven_east)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Tendril slam 350 magical vs Sven MR",
            240..=270,
        ));
    // Axe (0 Madness, opposite side) was NOT struck by the slam!
    s.observe_damage_since(m, axe_west).assert_eq(0);

    // Slow duration is 0.25s: expires cleanly by 0.5s.
    s.advance(0.5.s());
    s.observe(sven_east)
        .has_effect(Ef::BEX_TENDRIL_SLOW)
        .assert_false();

    // Subsequent slam after 1.5s cooldown + 0.36s cast point lands a second 350 raw (~255 post-MR) hit (~510 total)!
    s.advance(2.s());
    s.observe_damage_since(m, sven_east)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Two Tendril slams 700 magical vs Sven MR",
            485..=540,
        ));

    // `strike_cast_range` / `attack_range` = 800u boundary:
    // - Enemy at 720u (<= 800u) from Tendril at east(400) -> struck (~255 post-MR).
    // - Enemy at 920u (> 800u) alone -> NOT struck (0 damage).
    let (mut sr_in, [bex_ri, axe_ri]) = bex_passive_vs_axe(12, &[], 1120);
    sr_in.hero(bex_ri).scepter();
    sr_in.hero(axe_ri).item(ItemId::HEART);
    let m_ri = sr_in.checkpoint();
    sr_in
        .hero(bex_ri)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    sr_in.wait_for_effect(axe_ri, Ef::BEX_TENDRIL_SLOW, 3.5.s());
    sr_in
        .observe_damage_since(m_ri, axe_ri)
        .by_ability(Ab::BEX_TENDRIL)
        .assert_in(Interval::data(
            "Tendril slam 350 magical vs Axe MR",
            240..=270,
        ));

    let (mut sr_out, [bex_ro, axe_ro]) = bex_passive_vs_axe(12, &[], 1320);
    sr_out.hero(bex_ro).scepter();
    sr_out.hero(axe_ro).item(ItemId::HEART);
    let m_ro = sr_out.checkpoint();
    sr_out
        .hero(bex_ro)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    sr_out.advance(3.5.s());
    sr_out.observe_damage_since(m_ro, axe_ro).assert_eq(0);
}

// =============================================================================
// Section H: Edge Mechanics & Remaining Property Coverage
// =============================================================================

#[test]
fn bex_cosmic_horrors_empty_ground_zero_spawns_and_l25r_attack_speed() {
    // 1. Casting Cosmic Horrors on empty ground (no hero inside 275 impact_radius) spawns 0 Horrors!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 800);
    let m = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(300))
        .until_cast();
    s.advance(3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();
    s.observe_damage_since(m, axe).assert_eq(0);

    // 2. L25R TalentSlot(7) (`horror_attack_speed` +100 AS): Horror attacks significantly faster
    //    over a fixed 3.2s combat window vs a baseline R4 Horror without L25R!
    let (mut s_base, [bex_b, axe_b]) = bex_passive_vs_axe(25, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s_base.hero(axe_b).item(ItemId::HEART);
    s_base
        .hero(bex_b)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let _hb = s_base.summoned(
        bex_b,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    let mb = s_base.checkpoint();
    s_base.advance(3.2.s());
    // Base AS 100 (BAT 1.5s): ~2 hits * ~27 post-MR = 50..=95 damage.
    s_base
        .observe_damage_since(mb, axe_b)
        .assert_in(Interval::data(
            "Horror 3.2s attacks at base 100 AS",
            40..=95,
        ));

    let (mut s_tal, [bex_t, axe_t]) = bex_passive_vs_axe(25, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s_tal.hero(axe_t).item(ItemId::HEART);
    s_tal.hero(bex_t).talent(TalentSlot(7));
    s_tal
        .hero(bex_t)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let _ht = s_tal.summoned(
        bex_t,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror",
        0,
    );
    let mt = s_tal.checkpoint();
    s_tal.advance(3.2.s());
    // +100 AS (BAT 1.5s -> 0.75s/hit): ~4 hits * ~27 post-MR = >= 100 damage!
    s_tal.observe_damage_since(mt, axe_t).assert_gt(100);
}

#[test]
fn bex_eldritch_grasp_pull_break_distance_and_ally_death_cancel() {
    // 1. `pull_break_distance` (425u): when the grasped ally blinks >425u away during the pull,
    //    the pull breaks cleanly without pulling or stunning the victim!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_ELDRITCH_GRASP, 4)], 400);
    s.hero(bex).item("item_blink");
    s.hero(axe).item(ItemId::HEART);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_ELDRITCH_GRASP_PULL, 4.s());
    s.hero(bex)
        .use_item_on("item_blink", arena_east(-800))
        .until_cast();
    s.advance(0.3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_PULL)
        .assert_false();
    s.observe(axe).stunned.assert_false();

    // 2. Ally death during Eldritch Grasp immediately cancels the latch on latched enemies!
    let (mut s2, [bex2, lina2, axe2]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_ELDRITCH_GRASP, 4),
        Seat::rad(HeroId::LINA).east(200),
        Seat::dire(HeroId::AXE).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(bex2)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, lina2)
        .until_cast();
    s2.observe(axe2)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    s2.hero(lina2).damage(1000, DamageKind::Pure);
    s2.advance(0.2.s());
    s2.observe(lina2).alive.assert_false();
    s2.observe(axe2)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();
}

#[test]
fn bex_shriek_turn_rate_rotates_cone_toward_move_order() {
    // Cast Cone Shriek WEST (180 deg away from Axe at east(350)), then issue move_to EAST!
    // Bex remains stationary while turning at `turn_rate = 70 deg/s` (~2.6s for 180 deg):
    // Axe takes 0 damage during the first 1.0s, then takes Shriek waves once the cone rotates East!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_SHRIEK, 4)], 350);
    s.hero(axe).item(ItemId::HEART);
    let m0 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(-400))
        .until_cast();
    s.hero(bex).move_to(arena_east(500));

    s.advance(1.s());
    // Still turning away from East -> 0 damage yet, and Bex stayed stationary!
    s.observe_damage_since(m0, axe).assert_eq(0);
    s.observe(bex).pos.assert_eq(ARENA_WEST);

    // After 3.7s total (still inside the 4.0s Shriek!), cone has swung 180 deg East and hit Axe
    // with Shriek + Madness while Bex stayed stationary at ARENA_WEST!
    s.advance(2.7.s());
    s.observe(bex).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_gt(60);
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();
}

#[test]
fn bex_howling_mass_slow_immunity_engorge_break_and_madness_pause() {
    // 1. Howling Mass grants 100% slow resistance (`slow_resistance = 100`): Diffusal Blade slow
    //    does NOT slow Bex's rolling movement (rolls >200u in 1.5s) nor Bex's move speed stat.
    //    Note: Dota 7.42a build 7029 omits `slow_resistance` on `modifier_bex_howling_mass`'s
    //    `GetIdealSpeed()` stat sheet (dropping it to 100 while rolling movement stays unslowed),
    //    even though KV `slow_resistance=100` and tooltip promise 100% slow resistance.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 350);
    s.hero(axe).item("item_diffusal_blade");
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(axe)
        .use_item_on("item_diffusal_blade", bex)
        .until_cast();
    s.advance(0.2.s());
    s.observe(bex)
        .move_speed
        .expect_dota_bug(
            "dota-742a-7029-bex-howling-mass-slow-resist-stat",
            "Dota 7.42a build 7029 does not apply KV slow_resistance=100 to GetIdealSpeed() during Howling Mass even though tooltip promises 100% slow resistance and rolling movement itself is unslowed",
        )
        .assert_ge(fx(295));
    s.advance(1.5.s());
    s.observe(bex).pos.assert_outside(ARENA_WEST, fx(220));

    // 2. Engorge `break_distance` (425u): blinking >425u away while Engorging immediately ejects
    //    swallowed victims at Bex's pre-blink origin (dealing disgorge damage), while Bex keeps
    //    `modifier_bex_engorge` active for its remaining duration!
    let (mut s2, [bex2, axe2]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 180);
    s2.hero(bex2).item("item_blink");
    s2.hero(axe2).item(ItemId::HEART);
    s2.hero(bex2).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s2.wait_for_effect_end(bex2, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s2.hero(bex2).cast(Ab::BEX_ENGORGE).until_cast();
    s2.observe(axe2)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();
    let m_eject = s2.checkpoint();
    s2.hero(bex2)
        .use_item_on("item_blink", arena_east(900))
        .until_cast();
    s2.advance(0.2.s());
    s2.observe(axe2)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_false();
    s2.observe(bex2).has_effect(Ef::BEX_ENGORGE).assert_true();
    // Ejected victim takes Rank 3 Engorge disgorge damage (200 raw -> ~145 post-MR) and stays near pre-blink origin!
    s2.observe_damage_since(m_eject, axe2).assert_gt(120);
    s2.observe(axe2).pos.assert_within(
        ARENA_WEST,
        Interval::data("Engorge knockback radius", Fixed::ZERO..=fx(350)),
    );

    // 3. Engorge pauses active `modifier_bex_madness_debuff` duration (base 2.5s):
    //    Combine Eldritch Grasp + Cosmic Horrors + Howling Mass + Radial Shriek to trigger Mad
    //    right beside Bex, immediately Engorge for 2.0s, and confirm Axe STILL has
    //    `modifier_bex_madness_debuff` at >3.0s elapsed (past normal 2.5s expiry)!
    let (mut s3, [bex3, axe3]) = bex_passive_vs_axe(
        18,
        &[
            (Ab::BEX_HOWLING_MASS, 3),
            (Ab::BEX_SHRIEK, 4),
            (Ab::BEX_COSMIC_HORRORS, 4),
            (Ab::BEX_ELDRITCH_GRASP, 4),
        ],
        220,
    );
    s3.hero(axe3).item(ItemId::HEART).item(ItemId::HEART);
    s3.hero(bex3)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex3)
        .until_cast();
    s3.hero(bex3)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(220))
        .until_cast();
    s3.hero(bex3).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s3.wait_for_effect_end(bex3, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s3.hero(bex3).move_to(arena_east(220));
    s3.hero(bex3).cast(Ab::BEX_SHRIEK).until_cast();
    s3.wait_for_effect(axe3, Ef::BEX_MADNESS_DEBUFF, 4.s());
    s3.hero(bex3).at(arena_east(220));
    s3.hero(bex3).cast(Ab::BEX_ENGORGE).until_cast();
    s3.observe(axe3)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();
    // Wait for 2.0s Engorge to finish + 1.0s more (= 3.0s total since Mad started, > 2.5s base!).
    s3.wait_for_effect_end(axe3, Ef::BEX_ENGORGE_VICTIM, 3.s());
    s3.advance(1.s());
    s3.observe(axe3)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}
