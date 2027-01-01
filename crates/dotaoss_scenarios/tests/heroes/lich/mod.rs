//! Lich (`npc_dota_hero_lich`, Dota 7.42a build 7029) black-box causal E2E tests.
//!
//! Every test uses the oracle-clean `observe()` API with a single `TestServer`
//! and is cross-verified against live Dota 2 (`install-742a-7029`) via
//! `tools/vscript_oracle.py`.

mod dotaoss_only;

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn me() -> Seat {
    Seat::rad(Hero::LICH).at(ARENA_WEST)
}

fn pudge_at(dx: i32) -> Seat {
    Seat::dire(Hero::PUDGE).east(dx)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

fn duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([rad.passive(), dire.passive()]).build()
}

fn land_one_attack(s: &mut TestServer, attacker: SeatHandle, victim: SeatHandle) {
    s.hero(attacker).attack(victim);
    s.wait_for_damage_on(attacker, victim, 3.s());
    s.hero(attacker).hold();
    s.advance(0.1.s());
}

// =============================================================================
// 1. Base Stats (Levels 1..30), Attack Range & Innate (Sacrifice / Death Charge)
// =============================================================================

/// Lich base stats at L1 (`STR 20 + 2.1`, `AGI 17 + 1.7`, `INT 28 + 3.4`,
/// `max_hp = 600`, `max_mana = 411`, `armor = -1 + 17/6 = 11/6`, `dmg = 52..61` avg `56`,
/// `MS = 290`, `attack_range = 550`), exact growth across all levels 2..30, and
/// no passive mana-on-death from Sacrifice.
#[test]
fn lich_base_stats_every_level_1_to_30_and_attack_range() {
    let (mut s, [lich, foe]) = duel(me(), lina_at(630).items([Item::HEART; 2]));

    s.observe(lich).max_hp.assert_eq(600);
    s.observe(lich).max_mana.assert_eq(411);
    s.observe(lich)
        .armor
        .assert_ratio(11, 6, "L1 Lich armor -1 + 17/6");
    s.observe(lich).attack_damage.assert_eq(56);
    s.observe(lich).move_speed.assert_eq(fx(290));
    s.observe(lich).ability(Ab::DEATH_CHARGE).level.assert_eq(1);
    s.observe(lich)
        .ability(Ab::DEATH_CHARGE)
        .charges
        .assert_eq(0);
    s.observe(lich).ability(Ab::FROST_BLAST).level.assert_eq(0);

    // Base attack range 550 (+48 hulls = 598): at 630u Lich walks forward; at 580u stands still.
    land_one_attack(&mut s, lich, foe);
    s.observe(lich).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(lich).at(ARENA_WEST).hold();
    s.hero(foe).at(arena_east(580)).hold();
    land_one_attack(&mut s, lich, foe);
    s.observe(lich).pos.assert_eq(ARENA_WEST);

    // Build 7029 Sacrifice has no passive mana-on-death when an enemy creep dies nearby.
    s.hero(lich).set_pools(100, 10);
    let enemy_creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_east(250));
    s.advance(0.1.s());
    s.hero(lich).destroy(enemy_creep);
    s.advance(0.2.s());
    s.observe(lich).mana.assert_in(Interval::data(
        "L1 Lich mana after nearby creep death (no passive mana gain)",
        38..=46,
    ));

    // Exact stat growth across levels 2..=30.
    for lvl in 2..=30u8 {
        let d = i32::from(lvl - 1);
        let str_i = 20 + (21 * d) / 10;
        let int_i = 28 + (34 * d) / 10;
        let agi_tenths = 170 + 17 * d;
        s.hero(lich).level(lvl);
        s.observe(lich).max_hp.assert_eq(200 + 20 * str_i);
        s.observe(lich).max_mana.assert_eq(75 + 12 * int_i);
        if (34 * d) % 10 != 0 {
            s.observe(lich).attack_damage.assert_eq(28 + int_i);
        }
        let lo = Fixed::from_ratio(agi_tenths - 60, 60) - Fixed { raw: 3 };
        let hi = Fixed::from_ratio(agi_tenths - 60, 60) + Fixed { raw: 3 };
        s.observe(lich).armor.assert_in(Interval::data(
            "Lich -1 + AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }
}

/// Innate Sacrifice (`lich_death_charge`) at L1:
/// - Learned automatically at L1 (`ability_level == 1`) with `0` initial charges.
/// - Has no passive mana-on-death when nearby enemy creeps or enemy heroes die.
///
/// (Note: `dotaoss_testkit`'s VScript harness spawns heroes via `CreateUnitByName` after `0:00`
/// and `refresh_hero` invokes `EndCooldown()` without `RefreshCharges()`, so live Dota 7029 never
/// starts the `120s` charge restore timer on a spawned Lich — tracked as a testkit gap.)
#[test]
fn lich_sacrifice_innate_starts_empty_without_passive_mana_on_death() {
    let (mut s, [lich, foe]) = duel(me(), pudge_at(300));
    s.observe(lich).ability(Ab::DEATH_CHARGE).level.assert_eq(1);
    s.observe(lich)
        .ability(Ab::DEATH_CHARGE)
        .charges
        .assert_eq(0);

    // No passive mana restored when nearby enemy creep and enemy hero die.
    s.hero(lich).set_pools(100, 10);
    let enemy_creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_east(200));
    s.advance(0.1.s());
    s.hero(lich).destroy(enemy_creep);
    s.hero(foe).suicide();
    s.wait_for_death(foe, 1.s());
    s.advance(0.2.s());
    s.observe(lich).mana.assert_in(Interval::data(
        "L1 Lich mana after nearby enemy creep + hero death (no passive mana gain)",
        38..=46,
    ));
}

// =============================================================================
// 2. Q — Frost Blast (`lich_frost_nova`)
// =============================================================================

/// Frost Blast all 4 ranks (mana `105/120/135/150`, CD `7s`, primary `120/200/280/360`,
/// AoE `80/120/160/200`), `200u` AoE boundary, `-25%` MS slow for `4s` on both
/// primary and secondary targets, L10L (`+125` radius & AoE damage), L15L (`-3.5s` CD -> `3.5s`),
/// and silence/no-mana guards.
#[test]
fn lich_frost_blast_rank_sweep_aoe_boundary_slows_and_talents() {
    let (mut s, [lich, pri, near, far]) = TestServer::arena([
        me().level(15).passive(),
        lina_at(400).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::LINA)
            .offset(400, 170)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(400, 280)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // L1 Lina MR = 28.5% -> spell mult = 0.715.
    // Primary total: 120/200/280/360 -> 86/143/200/257; AoE: 80/120/160/200 -> 57/86/114/143.
    let full_mp = 975;
    s.observe(lich).max_mana.assert_eq(full_mp);
    let ranks: &[(i32, i32, i32)] = &[
        (105, 86, 57),
        (120, 143, 86),
        (135, 200, 114),
        (150, 257, 143),
    ];
    for &(mana_cost, pri_dmg, aoe_dmg) in ranks {
        s.hero(lich)
            .learn(Ab::FROST_BLAST, 1)
            .refresh_hero(true, true);
        s.hero(pri).refresh_hero(true, true);
        s.hero(near).refresh_hero(true, true);
        s.hero(far).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(lich).cast_on(Ab::FROST_BLAST, pri).until_cast();
        s.advance(0.1.s());
        s.observe(lich).mana.assert_in(Interval::data(
            "Frost Blast mana cost",
            (full_mp - mana_cost - 1)..=(full_mp - mana_cost + 2),
        ));
        s.observe(lich)
            .ability(Ab::FROST_BLAST)
            .cooldown
            .assert_in(Interval::data("Frost Blast 7s CD", 6.7.s()..=7.0.s()));
        s.observe_damage_since(m, pri).assert_in(Interval::data(
            "Frost Blast primary + AoE damage on L1 Lina (0.715 mult)",
            (pri_dmg - 2)..=(pri_dmg + 2),
        ));
        s.observe_damage_since(m, near).assert_in(Interval::data(
            "Frost Blast AoE damage on secondary Lina at 170u",
            (aoe_dmg - 2)..=(aoe_dmg + 2),
        ));
        s.observe_damage_since(m, far).assert_eq(0);
    }

    // Slows both primary and secondary (-25% MS: 290 -> 217.5) for 4.0s; far target untouched.
    s.observe(pri)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_true();
    s.observe(near)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_false();
    s.observe(pri).move_speed.assert_in(Interval::data(
        "Lina -25% MS slow (290 * 0.75 = 217.5)",
        fx(217)..=fx(218),
    ));
    s.observe(near).move_speed.assert_in(Interval::data(
        "Secondary Lina -25% MS slow",
        fx(217)..=fx(218),
    ));
    s.advance(3.6.s());
    s.observe(pri)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_true();
    s.advance(0.6.s());
    s.observe(pri)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_false();
    s.observe(pri).move_speed.assert_eq(fx(290));

    // L10L (+125 radius -> 325, +125 AoE dmg -> 325) + L15L (-3.5s CD -> 3.5s).
    s.hero(lich)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(pri).refresh_hero(true, true);
    s.hero(far).refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(lich).cast_on(Ab::FROST_BLAST, pri).until_cast();
    s.advance(0.1.s());
    s.observe(lich)
        .ability(Ab::FROST_BLAST)
        .cooldown
        .assert_in(Interval::data(
            "L15L Frost Blast 3.5s CD",
            3.2.s()..=3.5.s(),
        ));
    // Primary: (160 + 325) * 0.715 = 346.8; Far at 280u (< 325): 325 * 0.715 = 232.4.
    s.observe_damage_since(m_tal, pri).assert_in(Interval::data(
        "L10L Frost Blast primary damage (~347)",
        345..=350,
    ));
    s.observe_damage_since(m_tal, far).assert_in(Interval::data(
        "L10L Frost Blast hits outer target at 280u (~232)",
        230..=236,
    ));
    s.observe(far)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_true();

    // Silence (Orchid) & no-mana guards.
    s.hero(near).item("item_orchid");
    s.hero(lich).refresh_hero(true, true);
    s.hero(near).use_item_on("item_orchid", lich).until_cast();
    s.observe(lich).silenced.assert_true();
    s.hero(lich)
        .try_cast_on(Ab::FROST_BLAST, pri)
        .allow_rejected();
    s.advance(0.5.s());
    s.observe(lich)
        .ability(Ab::FROST_BLAST)
        .cooldown
        .assert_eq(0.s());
    s.dispel(lich, false, false);

    s.hero(lich).set_pools(100, 0);
    s.hero(lich)
        .try_cast_on(Ab::FROST_BLAST, pri)
        .allow_rejected();
    s.advance(0.5.s());
    s.observe(lich)
        .ability(Ab::FROST_BLAST)
        .cooldown
        .assert_eq(0.s());
}

/// Frost Blast Linken's block (blocks primary + AoE), Lotus reflection, BKB enemy in AoE
/// (mitigated Magical damage, dormant slow while MS stays 290), and Basic dispel.
#[test]
fn lich_frost_blast_dispel_bkb_linkens_and_lotus() {
    let (mut s, [lich, pri, adj]) = TestServer::arena([
        me().level(12)
            .learn(Ab::FROST_BLAST, 4)
            .items([Item::HEART; 2])
            .passive(),
        lina_at(380)
            .item("item_sphere")
            .item(Item::LOTUS_ORB)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(380, 140)
            .item("item_black_king_bar")
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Linken's blocks primary AND suppresses AoE splash on adjacent hero.
    let m_link = s.checkpoint();
    s.hero(lich).cast_on(Ab::FROST_BLAST, pri).until_cast();
    s.advance(0.2.s());
    s.observe_damage_since(m_link, pri).assert_eq(0);
    s.observe_damage_since(m_link, adj).assert_eq(0);
    s.observe(pri)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_false();

    // 2. Lotus Orb reflects Frost Blast onto Lich while primary & BKB adj take expected hits.
    s.hero(lich).refresh_hero(true, true);
    s.hero(pri).use_item_on(Item::LOTUS_ORB, pri).until_cast();
    s.hero(adj).use_item("item_black_king_bar").until_cast();
    let m_lotus = s.checkpoint();
    s.hero(lich).cast_on(Ab::FROST_BLAST, pri).until_cast();
    s.advance(0.2.s());
    // pri has Linken's (+16 INT) -> MR 30.62% -> 360 * 0.6938 = 249.8 -> 250.
    s.observe_damage_since(m_lotus, pri)
        .assert_in(Interval::data(
            "Frost Blast R4 primary hit on Lina+Linken's (~250)",
            248..=253,
        ));
    // L12 Lich MR = 33.18% -> 360 * 0.6682 = 240.5 -> 241.
    s.observe_damage_since(m_lotus, lich)
        .assert_in(Interval::data(
            "Lotus-reflected Frost Blast R4 on L12 Lich (~241)",
            239..=244,
        ));
    s.observe(lich)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_true();
    // BKB adjacent enemy: MR 71.4% -> 200 * 0.286 = 57.2 -> 57..58; slow dormant so MS stays 290.
    s.observe_damage_since(m_lotus, adj)
        .assert_in(Interval::data(
            "BKB enemy in Frost Blast AoE takes mitigated Magical dmg (~58)",
            56..=60,
        ));
    s.observe(adj)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_true();
    s.observe(adj).move_speed.assert_eq(fx(290));

    // 3. Basic dispel clears Frost Blast slow on primary.
    s.dispel(pri, false, false);
    s.observe(pri)
        .has_effect(Ef::LICH_FROSTNOVA_SLOW)
        .assert_false();
    s.observe(pri).move_speed.assert_eq(fx(290));
}

// =============================================================================
// 3. W — Frost Shield (`lich_frost_shield`)
// =============================================================================

/// Frost Shield rank sweep (R1 & R4: mana `100/130`, CD `30/15s`,
/// attack damage reduction `45/60%`, pulse damage `18/60`, slow `-21/-30%`),
/// exact pulse cadence (`0.1s, 1.1s, 2.1s, 3.1s`), `0.5s` pulse slow expiry between pulses,
/// `600u` radius boundary, non-attack spell damage unreduced, enemy cast rejected, and
/// L10R (`+10%` reduction -> `70%`), L20R (`2` charges), L25R (`+50` HP regen).
#[test]
fn lich_frost_shield_rank_sweep_reduction_pulses_cadence_and_talents() {
    let (mut s, [lich, near, far]) = TestServer::arena([
        me().level(25).items([Item::HEART; 2]).passive(),
        lina_at(350)
            .item("item_relic")
            .item(Item::DAGON)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(680, 0)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // Baseline unshielded attack from L1 Lina + Sacred Relic vs L25 Lich armor (8.63 -> 0.659 mult).
    let m_un = s.checkpoint();
    land_one_attack(&mut s, near, lich);
    s.observe_damage_since(m_un, lich).assert_in(Interval::data(
        "Unshielded L1 Lina + Sacred Relic hit on L25 Lich (~68..76)",
        65..=78,
    ));

    // R1 pulse timeline: first pulse at 0.1s, then 1.1s, 2.1s, 3.1s (4 pulses in 4s), slow -21% (290 -> 229).
    let full_mp = 1383;
    s.observe(lich).max_mana.assert_eq(full_mp);
    s.hero(lich)
        .learn(Ab::FROST_SHIELD, 1)
        .refresh_hero(true, true);
    let m_r1 = s.checkpoint();
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, lich)
        .until_effect(lich, Ef::LICH_FROST_SHIELD);
    s.observe(lich).mana.assert_in(Interval::data(
        "Frost Shield R1 mana cost 100",
        (full_mp - 101)..=(full_mp - 98),
    ));
    s.observe(lich)
        .ability(Ab::FROST_SHIELD)
        .cooldown
        .assert_in(Interval::data(
            "Frost Shield R1 30s CD",
            29.6.s()..=30.0.s(),
        ));

    // t = +0.25s: 1st pulse (18 * 0.715 = 12.87 -> 13), slowed -21% -> 229 MS; far at 680u untouched.
    s.advance(0.25.s());
    s.observe_damage_since(m_r1, near)
        .assert_in(Interval::data("Frost Shield R1 pulse 1 (~13)", 12..=14));
    s.observe_damage_since(m_r1, far).assert_eq(0);
    s.observe(near)
        .has_effect(Ef::LICH_FROST_SHIELD_SLOW)
        .assert_true();
    s.observe(near).move_speed.assert_in(Interval::data(
        "Frost Shield R1 -21% slow (290 * 0.79 = 229.1)",
        fx(228)..=fx(230),
    ));

    // t = +0.75s: 0.5s slow expired before next 1.1s pulse!
    s.advance(0.50.s());
    s.observe(near)
        .has_effect(Ef::LICH_FROST_SHIELD_SLOW)
        .assert_false();
    s.observe(near).move_speed.assert_eq(fx(290));

    // t = +1.25s: 2nd pulse (~25 total); t = +3.25s: 4th pulse (~51 total).
    s.advance(0.50.s());
    s.observe_damage_since(m_r1, near).assert_in(Interval::data(
        "Frost Shield R1 after 2 pulses (~25)",
        24..=28,
    ));
    s.advance(2.0.s());
    s.observe_damage_since(m_r1, near).assert_in(Interval::data(
        "Frost Shield R1 after 4 pulses (~51)",
        49..=55,
    ));
    s.advance(1.1.s());
    s.observe(lich)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_false();

    // Learn 3 more ranks (1 -> 4) + L10R (+10% dmg reduction -> 70%) + L20R (2 charges) + L25R (+50 HP regen).
    s.hero(lich)
        .learn(Ab::FROST_SHIELD, 3)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(near).refresh_hero(true, true);

    // Rejects enemy hero target.
    s.hero(lich)
        .try_cast_on(Ab::FROST_SHIELD, near)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(near)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_false();

    let m_r4 = s.checkpoint();
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, lich)
        .until_effect(lich, Ef::LICH_FROST_SHIELD);

    // Attack damage reduced by 70% (30% of 65..78 -> ~20..24).
    let m_sh = s.checkpoint();
    land_one_attack(&mut s, near, lich);
    s.observe_damage_since(m_sh, lich).assert_in(Interval::data(
        "70% Frost Shield R4+L10R attack reduction (30% of unshielded ~20..24)",
        19..=25,
    ));

    // Spell damage (Dagon 1 = 400 Magical) is NOT reduced by Frost Shield!
    let m_dag = s.checkpoint();
    s.hero(near).use_item_on(Item::DAGON, lich).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_dag, lich)
        .assert_in(Interval::data(
            "Frost Shield does NOT reduce Dagon Magical spell damage (~245..265)",
            240..=270,
        ));

    // R4 pulses (-30% MS slow: 290 * 0.7 = 203; 2 pulses during attack + Dagon = ~86 dmg).
    s.observe_damage_since(m_r4, near)
        .assert_in(Interval::data("Frost Shield R4 2 pulses (~86)", 82..=90));
    s.observe(near).move_speed.assert_in(Interval::data(
        "Frost Shield R4 -30% slow (290 * 0.7 = 203)",
        fx(202)..=fx(204),
    ));

    // L25R +50 HP regen verified via HP recovered over 2.0s.
    s.hero(lich).set_pools(50, 100);
    let hp0 = s.observe(lich).hp;
    s.advance(2.0.s());
    (s.observe(lich).hp - hp0).assert_in(Interval::data(
        "L25R Frost Shield +50 HP/s regen over 2s (with 2 Hearts)",
        260..=440,
    ));
}

/// Frost Shield L20R (`2` charges at setup), Basic dispel, BKB enemy takes mitigated Magical
/// pulse damage (dormant slow, MS stays 290), and Kaya & Sange backpacked mid-shield updates
/// pulse damage dynamically.
#[test]
fn lich_frost_shield_dispel_bkb_and_kaya_backpack() {
    let (mut s, [lich, ally, foe]) = TestServer::arena([
        me().level(20)
            .learn(Ab::FROST_SHIELD, 4)
            .talent(TalentSlot::of::<5>())
            .item(Item::KAYA_AND_SANGE)
            .passive(),
        Seat::rad(Hero::LINA).east(200).passive(),
        lina_at(380)
            .item("item_black_king_bar")
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Wait 31s so both engines reach full 2 charges from L20R (15s/charge restore);
    //    casting once leaves 1 charge remaining!
    s.advance(31.s());
    s.observe(lich)
        .ability(Ab::FROST_SHIELD)
        .charges
        .assert_eq(2);
    // Pulse 1 with Kaya & Sange (+10% amp): 60 * 1.10 * 0.715 = 47.2.
    let m1 = s.checkpoint();
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, ally)
        .until_effect(ally, Ef::LICH_FROST_SHIELD);
    s.observe(lich)
        .ability(Ab::FROST_SHIELD)
        .charges
        .assert_eq(1);
    s.advance(0.25.s());
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Frost Shield R4 pulse with Kaya & Sange (~47)",
        45..=49,
    ));

    // 2. Backpack Kaya & Sange mid-shield -> next pulse drops to 60 * 0.715 = 42.9!
    s.hero(lich).backpack("item_kaya_and_sange", 0);
    let m2 = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m2, foe).assert_in(Interval::data(
        "Frost Shield R4 pulse after Kaya backpacked (~43)",
        41..=45,
    ));

    // 3. BKB enemy takes mitigated Magical pulse damage (~17) with dormant slow (MS stays 290).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m3 = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m3, foe).assert_in(Interval::data(
        "BKB enemy Frost Shield R4 mitigated pulse (~17)",
        16..=19,
    ));
    s.observe(foe)
        .has_effect(Ef::LICH_FROST_SHIELD_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(290));

    // 4. Enemy Basic dispel removes Frost Shield from ally.
    s.dispel(ally, false, true);
    s.observe(ally)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_false();
    let m4 = s.checkpoint();
    s.advance(1.2.s());
    s.observe_damage_since(m4, foe).assert_eq(0);
}

/// Live Dota 7029 RED: Frost Shield cannot target an Eul's Cycloned (invulnerable) ally hero!
/// `dotaoss` applies Frost Shield onto a Cycloned ally (`true`); live Dota 7029 rejects (`false`).
/// Control: non-Cycloned ally receives Frost Shield normally in both engines.
#[test]
fn lich_frost_shield_cannot_target_cycloned_ally() {
    let (mut s, [lich, ally, _foe]) = TestServer::arena([
        me().level(12).learn(Ab::FROST_SHIELD, 4).passive(),
        Seat::rad(Hero::LINA)
            .east(200)
            .item("item_cyclone")
            .passive(),
        lina_at(1200).passive(),
    ])
    .build();

    // Control: normal ally accepts Frost Shield.
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, ally)
        .until_effect(ally, Ef::LICH_FROST_SHIELD);
    s.dispel(ally, false, true);
    s.observe(ally)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_false();

    // Cycloned (invulnerable) ally: live Dota 7029 rejects Frost Shield; dotaoss applies it!
    s.hero(lich).refresh_hero(true, true);
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.observe(ally).invulnerable.assert_true();
    s.hero(lich)
        .try_cast_on(Ab::FROST_SHIELD, ally)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(ally)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_false();
}

// =============================================================================
// 4. E — Sinister Gaze (`lich_sinister_gaze`)
// =============================================================================

/// Sinister Gaze R4 pull speed (`floor(dist * dest% / dur)` = `100` at 400u, `87` at 350u),
/// hypnotic status flags (`silenced, muted, disarmed, phased`, NOT `stunned`), timeline pull
/// progress, mana gain on Lich, and L15R (`+0.3s` duration -> `2.3s`).
#[test]
fn lich_sinister_gaze_pull_speed_flags_timeline_and_l15r() {
    let (mut s, [lich, foe]) = duel(
        me().level(15).learn(Ab::SINISTER_GAZE, 4),
        pudge_at(400).level(15).item("item_mystic_staff"),
    );

    s.hero(lich).set_pools(100, 10);
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.observe(lich)
        .ability(Ab::SINISTER_GAZE)
        .cooldown
        .assert_in(Interval::data(
            "Sinister Gaze R4 18s CD",
            17.6.s()..=18.0.s(),
        ));

    // Timeline checkpoint 1 (+0.4s): flags, MS=100, moved ~40u West.
    s.advance(0.4.s());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).silenced.assert_true();
    s.observe(foe).muted.assert_true();
    s.observe(foe).disarmed.assert_true();
    s.observe(foe).phased.assert_true();
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.observe(foe).pos.assert_within(
        arena_east(360),
        Interval::data("Sinister Gaze pull at 0.4s (~360u)", fx(0)..=fx(20)),
    );

    // Timeline checkpoint 2 (+1.2s total): moved ~120u West (to ~280u).
    s.advance(0.8.s());
    s.observe(foe).pos.assert_within(
        arena_east(280),
        Interval::data("Sinister Gaze pull at 1.2s (~280u)", fx(0)..=fx(25)),
    );

    // Timeline checkpoint 3 (+2.2s total): channel ended at 2.0s; victim at ~200u (50% of 400u).
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_false();
    s.observe(foe).pos.assert_within(
        arena_east(200),
        Interval::data("Sinister Gaze R4 final position (~200u)", fx(0)..=fx(25)),
    );
    s.observe(lich).mana.assert_in(Interval::data(
        "Lich gains mana from Sinister Gaze drain (from ~97 start)",
        250..=600,
    ));

    // 350u pull speed check: floor(350 * 50% / 2.0s) = 87 MS (without L15R).
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(350))
        .hold()
        .refresh_hero(true, true);
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.advance(0.3.s());
    s.observe(foe).move_speed.assert_eq(fx(87));
    s.hero(lich).hold();
    s.advance(0.2.s());

    // L15R (+0.3s channel duration -> 2.3s): still active at 2.15s, gone by 2.45s.
    s.hero(lich)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(400))
        .hold()
        .refresh_hero(true, true);
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.advance(2.15.s());
    s.observe(foe)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_true();
    s.advance(0.30.s());
    s.observe(foe)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_false();
}

/// Live Dota 7029 RED: Sinister Gaze drains `2.5%` of current mana in `0.1s` steps starting on
/// the cast tick: L15 Pudge + Mystic Staff (`867` mana) drops to `867 * 0.975 = 845.3` right after
/// the cast and to `528.3` once the Gaze ends (20 steps plus regen). `dotaoss`
/// (`systems/lich.rs`) drains continuously per `1/30s` tick starting after the cast tick: still
/// `867` right after the cast, `535` at the end.
/// Controls: `max_mana = 867` before the cast and the pull ends at `200u` in both engines.
#[test]
fn lich_sinister_gaze_mana_drain_includes_initial_tick() {
    let (mut s, [lich, foe]) = duel(
        me().level(15).learn(Ab::SINISTER_GAZE, 4),
        pudge_at(400).level(15).item("item_mystic_staff"),
    );
    s.hero(lich).set_pools(100, 10);
    s.hero(foe).refresh_hero(true, true);
    s.observe(foe).max_mana.assert_eq(867);

    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    // Right after the cast-tick drain step: 867 * 0.975 = 845.3 (dotaoss: 867).
    s.observe(foe).mana.assert_in(Interval::data(
        "Pudge mana right after the cast-tick Gaze drain: 867 * 0.975 = 845.3",
        845..=846,
    ));
    s.advance(2.2.s());
    s.observe(foe)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_false();
    s.observe(foe).pos.assert_within(
        arena_east(200),
        Interval::data("Control: pull distance matches (~200u)", fx(0)..=fx(20)),
    );
    s.observe(foe).mana.assert_in(Interval::data(
        "Pudge mana after the R4 Gaze: 867 * 0.975^20 = 522.5 plus ~6 regen = 528.3 (dotaoss: 535)",
        526..=531,
    ));
}

/// Live Dota 7029 RED: Lotus Orb reflects non-Scepter Sinister Gaze back onto Lich
/// (`modifier_lich_sinister_gaze = true`, `move_speed = 100`, `silenced/muted/disarmed/phased`).
/// `dotaoss` fails to apply reflected Sinister Gaze onto Lich (`false`).
/// Control: unreflected Gaze applies `modifier_lich_sinister_gaze` to foe in both engines.
#[test]
fn lich_sinister_gaze_lotus_reflection_hypnotizes_lich() {
    let (mut s, [lich, foe]) = duel(
        me().level(15).learn(Ab::SINISTER_GAZE, 4),
        pudge_at(400).item(Item::LOTUS_ORB),
    );

    // Control: normal Sinister Gaze applies to foe in both engines.
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.hero(lich).hold();
    s.advance(0.2.s());

    // Lotus reflection: reflects Sinister Gaze onto Lich!
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(400))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    s.hero(lich).cast_on(Ab::SINISTER_GAZE, foe).until_cast();
    s.advance(0.3.s());
    s.observe(lich)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_true();
    s.observe(lich).silenced.assert_true();
    s.observe(lich).move_speed.assert_eq(fx(100));
}

/// Sinister Gaze vs Linken's Sphere (no empty channel), BKB, Basic dispel, stun interruption,
/// and cancelling enemy TP Scroll channel.
#[test]
fn lich_sinister_gaze_linkens_bkb_dispel_interrupt_and_tp_cancel() {
    let (mut s, [lich, foe]) = duel(
        me().level(15).learn(Ab::SINISTER_GAZE, 4),
        pudge_at(400)
            .item("item_black_king_bar")
            .item("item_sphere")
            .item("item_tpscroll"),
    );

    // 1. Linken's blocks non-Scepter Gaze and Lich does NOT enter an empty channel (can walk).
    s.hero(lich).cast_on(Ab::SINISTER_GAZE, foe).until_cast();
    s.advance(0.1.s());
    s.observe(foe)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_false();
    s.hero(lich).move_to(arena_east(-150));
    s.advance(0.5.s());
    s.observe(lich).pos.assert_outside(ARENA_WEST, fx(80));
    s.hero(lich).at(ARENA_WEST).hold();

    // 2. BKB blocks non-Scepter Gaze pull (modifier attaches dormantly, pos stays at 400u).
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(lich).cast_on(Ab::SINISTER_GAZE, foe).until_cast();
    s.advance(0.5.s());
    s.observe(foe)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_true();
    s.observe(foe).pos.assert_eq(arena_east(400));
    s.advance(9.2.s());
    s.observe(foe).debuff_immune.assert_false();

    // 3. Basic dispel on victim ends Gaze; stunning Lich mid-channel ends Gaze.
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(400))
        .hold()
        .backpack("item_sphere", 0);
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.advance(0.3.s());
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_false();
    s.hero(lich).hold();
    s.advance(0.2.s());

    s.hero(lich).refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold();
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.advance(0.3.s());
    s.hero(lich).stun_self(0.5.s());
    s.advance(0.2.s());
    s.observe(foe)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_false();
    s.advance(0.5.s());

    // 4. Sinister Gaze cancels enemy TP Scroll channel!
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(400))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1400));
    s.advance(0.4.s());
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.advance(3.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(250),
        Interval::data("TP cancelled by Sinister Gaze", fx(0)..=fx(200)),
    );
}

/// Scepter Sinister Gaze: `400` AoE point-target pulls multiple enemies (hero + creep inside 400u,
/// misses hero at 480u) and allows casting Frost Blast & Frost Shield while continuing to channel!
#[test]
fn lich_sinister_gaze_scepter_aoe_and_cast_while_channeling() {
    let (mut s, [lich, near, far]) = TestServer::arena([
        me().level(15)
            .skills(&[
                (Ab::FROST_BLAST, 4),
                (Ab::FROST_SHIELD, 4),
                (Ab::SINISTER_GAZE, 4),
            ])
            .scepter()
            .passive(),
        lina_at(400).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::LINA)
            .offset(400, 480)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_offset(400, 150));
    s.advance(0.1.s());
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, arena_east(400))
        .until_effect(near, Ef::LICH_SINISTER_GAZE);
    s.observe(creep)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_false();

    // Cast Frost Blast AND Frost Shield while channeling Scepter Gaze: Gaze stays active!
    let m_fb = s.checkpoint();
    s.hero(lich).cast_on(Ab::FROST_BLAST, near).until_cast();
    s.hero(lich).cast_on(Ab::FROST_SHIELD, lich).until_cast();
    s.advance(0.2.s());
    s.observe_damage_since(m_fb, near).assert_in(Interval::data(
        "Frost Blast cast during Scepter Gaze deals full damage (~257)",
        254..=310,
    ));
    s.observe(lich)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_true();
    s.observe(near)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_true();
}

// =============================================================================
// 5. D (Shard) — Ice Spire (`lich_ice_spire`)
// =============================================================================

/// Shard Ice Spire: mana `150`, CD `25s`, `550u` aura boundary & `-25%` MS slow, `0.5s` aura
/// linger on leaving radius, `4` hero-attack pips, Frost Shield heals 1 pip (`3/4 -> 1`),
/// Chain Frost bounce costs 1 pip, and hero destruction casts Frost Blast!
#[test]
fn lich_ice_spire_shard_aura_boundary_linger_pips_and_destruction() {
    let (mut s, [lich, near, far]) = TestServer::arena([
        me().level(12)
            .skills(&[
                (Ab::FROST_BLAST, 4),
                (Ab::FROST_SHIELD, 1),
                (Ab::CHAIN_FROST, 2),
            ])
            .shard()
            .passive(),
        lina_at(220)
            .item("item_moon_shard")
            .items([Item::HEART; 2])
            .passive(),
        lina_at(700).items([Item::HEART; 2]).passive(),
    ])
    .build();

    let full_mp = 855;
    s.observe(lich).max_mana.assert_eq(full_mp);
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(60))
        .until_cast();
    let spire = s.summoned(lich, Ab::ICE_SPIRE, "npc_dota_lich_ice_spire", 0);
    s.observe(lich).mana.assert_in(Interval::data(
        "Ice Spire mana cost 150",
        (full_mp - 151)..=(full_mp - 148),
    ));
    s.observe(lich)
        .ability(Ab::ICE_SPIRE)
        .cooldown
        .assert_in(Interval::data("Ice Spire 25s CD", 24.6.s()..=25.0.s()));

    // Aura boundary: near (160u from spire) slowed -25% (290 -> 217.5); far (640u > 550u) unaffected.
    s.wait_for_effect(near, Ef::LICH_ICE_SPIRE_DEBUFF, 1.s());
    s.observe(near).move_speed.assert_in(Interval::data(
        "Ice Spire -25% MS slow (290 * 0.75 = 217.5)",
        fx(217)..=fx(218),
    ));
    s.observe(far)
        .has_effect(Ef::LICH_ICE_SPIRE_DEBUFF)
        .assert_false();

    // Aura linger (0.5s): teleport near outside 550u -> still slowed at 0.25s, cleared by 0.75s.
    s.hero(near).at(arena_offset(700, 140)).hold();
    s.advance(0.25.s());
    s.observe(near)
        .has_effect(Ef::LICH_ICE_SPIRE_DEBUFF)
        .assert_true();
    s.advance(0.50.s());
    s.observe(near)
        .has_effect(Ef::LICH_ICE_SPIRE_DEBUFF)
        .assert_false();
    s.hero(near).at(arena_east(220)).hold();
    s.wait_for_effect(near, Ef::LICH_ICE_SPIRE_DEBUFF, 1.s());

    // 1 hero attack removes 1/4 pip (health_fraction = 3/4); Frost Shield R1 heals 1 pip back to 1.
    s.observe(spire).health_fraction.assert_eq(Fixed::ONE);
    s.hero(near).attack(spire);
    s.advance(0.6.s());
    s.hero(near).hold();
    s.observe(spire)
        .health_fraction
        .assert_eq(Fixed::from_ratio(3, 4));
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, spire)
        .until_effect(spire, Ef::LICH_FROST_SHIELD);
    s.advance(1.3.s());
    s.observe(spire).health_fraction.assert_eq(Fixed::ONE);

    // Wait for Frost Shield R1 (4s duration) to expire naturally so Chain Frost pip loss stays.
    s.advance(3.0.s());
    s.observe(spire)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_false();

    // Casting Chain Frost on own Spire costs 1 pip and bounces to nearby Lina!
    let m_cf = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, spire).until_cast();
    s.wait_for_damage_on(lich, near, 2.s());
    s.observe_damage_since(m_cf, near).assert_in(Interval::data(
        "Chain Frost R2 bounced off Ice Spire onto Lina (~282)",
        270..=300,
    ));
    s.observe(spire).health_fraction.assert_in(Interval::data(
        "Ice Spire lost pip(s) from Chain Frost bounces",
        Fixed::from_ratio(1, 4)..=Fixed::from_ratio(3, 4),
    ));

    // Move Lina away while orb finishes lingering on Spire, then bring Lina back to destroy Spire!
    s.hero(near).at(arena_offset(700, 140)).hold();
    s.advance(3.5.s());
    s.hero(near).at(arena_east(220)).hold();
    s.advance(0.1.s());
    let m_kill = s.checkpoint();
    s.hero(near).attack(spire);
    s.advance(2.5.s());
    s.hero(near).hold();
    s.observe(spire).alive.assert_false();
    // Frost Blast R4 AoE = 200 * 0.715 = 143.
    s.observe_damage_since(m_kill, near)
        .assert_in(Interval::data(
            "Destroyed Ice Spire casts Frost Blast AoE (~143)",
            140..=146,
        ));
}

/// Ice Spire `unwired.txt` check (`LICH_ICE_SPIRE_V.max_creep_attacks = 16`):
/// 1 melee creep attack removes 1/16th (`15/16`) of Ice Spire health, NOT 1/4th (`3/4`).
#[test]
fn lich_ice_spire_creep_attack_removes_one_sixteenth_health() {
    let (mut s, [lich, _foe]) = duel(me().level(6).shard(), pudge_at(2000));
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(300))
        .until_cast();
    let spire = s.summoned(lich, Ab::ICE_SPIRE, "npc_dota_lich_ice_spire", 0);
    s.observe(spire).health_fraction.assert_eq(Fixed::ONE);
    let creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_east(420));
    s.advance(0.1.s());
    s.unit(creep).attack(spire);
    s.advance(1.0.s());
    s.unit(creep).hold();
    s.advance(0.1.s());
    s.observe(spire)
        .health_fraction
        .assert_eq(Fixed::from_ratio(15, 16));
}

// =============================================================================
// 6. R — Chain Frost (`lich_chain_frost`)
// =============================================================================

/// Chain Frost rank sweep (R1..R3: mana `180/300/420`, CD `100/80/60s`, base damage `250/375/500`),
/// `-65%` MS slow for `2.5s` (Basic dispellable), `0.2s` bounce delay, `+20` escalating bonus
/// damage per jump, `10`-jump (`11`-hit) cap, and `550u` jump range boundary.
#[test]
fn lich_chain_frost_rank_sweep_bounce_delay_escalation_cap_and_range() {
    let (mut s, [lich, a, b, far]) = TestServer::arena([
        me().level(18).passive(),
        Seat::dire(Hero::SVEN)
            .east(350)
            .items([Item::HEART; 4])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(350, 120)
            .items([Item::HEART; 4])
            .passive(),
        Seat::dire(Hero::LINA)
            .east(1050)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // Verify R1..R3 single-hit damage & mana/CD with b moved away first.
    s.hero(b).at(arena_east(1500)).hold();
    let full_mp = 1095;
    s.observe(lich).max_mana.assert_eq(full_mp);
    // L1 Sven MR = 26.4% -> 0.736 mult (250/375/500 -> 184/276/368).
    let ranks: &[(i32, u64, i32)] = &[(180, 100, 184), (300, 80, 276), (420, 60, 368)];
    for &(mana_cost, cd_s, dmg) in ranks {
        s.hero(lich)
            .learn(Ab::CHAIN_FROST, 1)
            .refresh_hero(true, true);
        s.hero(a).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
        s.observe(lich).mana.assert_in(Interval::data(
            "Chain Frost mana cost",
            (full_mp - mana_cost - 2)..=(full_mp - mana_cost + 2),
        ));
        s.observe(lich)
            .ability(Ab::CHAIN_FROST)
            .cooldown
            .assert_in(Interval::data("Chain Frost CD", (cd_s - 1).s()..=cd_s.s()));
        s.wait_for_damage_on(lich, a, 2.s());
        s.observe_damage_since(m, a).assert_in(Interval::data(
            "Chain Frost initial hit on L1 Sven",
            (dmg - 4)..=(dmg + 4),
        ));
        s.advance(2.3.s());
    }

    // -65% MS slow on Sven (325 * 0.35 = 113.75) and Basic dispel clears it.
    s.hero(lich).refresh_hero(true, true);
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.wait_for_damage_on(lich, a, 2.s());
    s.observe(a)
        .has_effect(Ef::LICH_CHAINFROST_SLOW)
        .assert_true();
    s.observe(a).move_speed.assert_in(Interval::data(
        "Chain Frost -65% MS slow on Sven (325 * 0.35 = 113.75)",
        fx(113)..=fx(115),
    ));
    s.dispel(a, false, false);
    s.observe(a)
        .has_effect(Ef::LICH_CHAINFROST_SLOW)
        .assert_false();
    s.observe(a).move_speed.assert_eq(fx(325));
    s.advance(2.3.s());

    // Bring Lina within 120u of Sven: verify 0.2s bounce delay, +20 bonus/jump, exact 11-hit cap,
    // and far target at 700u (> 550u jump range) untouched!
    s.hero(b).at(arena_offset(350, 120)).hold();
    s.hero(lich).refresh_hero(true, true);
    s.hero(a).refresh_hero(true, true);
    s.hero(b).refresh_hero(true, true);
    let m_bounce = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.wait_for_damage_on(lich, a, 2.s());
    // 200ms after first impact, bounce delay keeps Lina at 0 damage!
    s.advance(200.ms());
    s.observe_damage_since(m_bounce, b).assert_eq(0);

    // All 10 bounces (11 total hits): a = 3600 raw (~2646), b = 3000 raw (~2145).
    s.advance(6.0.s());
    s.observe_damage_since(m_bounce, a)
        .assert_in(Interval::data(
            "Chain Frost R3 6 hits on Sven (3600 * 0.735 = 2646)",
            2610..=2680,
        ));
    s.observe_damage_since(m_bounce, b)
        .assert_in(Interval::data(
            "Chain Frost R3 5 hits on Lina (3000 * 0.715 = 2145)",
            2120..=2170,
        ));
    s.observe_damage_since(m_bounce, far).assert_eq(0);
}

/// Chain Frost `2.0s` Frostbound linger:
/// 1. Bounces to a newcomer entering `550u` during the `2.0s` linger window.
/// 2. Expires after `2.0s` (no bounce when newcomer arrives at `2.4s`).
#[test]
fn lich_chain_frost_linger_newcomer_and_expiry() {
    let (mut s, [lich, foe, newcomer]) = TestServer::arena([
        me().level(18).learn(Ab::CHAIN_FROST, 3).passive(),
        pudge_at(350).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::SVEN)
            .east(2500)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Newcomer arrives at +0.7s during linger -> Chain Frost bounces to newcomer!
    let m1 = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.wait_for_damage_on(lich, foe, 2.s());
    s.advance(0.7.s());
    s.hero(newcomer).at(arena_east(500)).hold();
    s.wait_for_damage_on(lich, newcomer, 1.5.s());
    s.observe_damage_since(m1, newcomer)
        .assert_in(Interval::data(
            "Linger bounce to newcomer (520 * 0.735 = 382)",
            375..=395,
        ));

    // Move newcomer away and let orb expire.
    s.hero(newcomer).at(arena_east(2500)).hold();
    s.advance(3.0.s());

    // 2. Expiry check: newcomer arrives at +2.4s -> 0 damage.
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.wait_for_damage_on(lich, foe, 2.s());
    s.advance(2.4.s());
    s.hero(newcomer).at(arena_east(500)).hold();
    s.advance(0.6.s());
    s.observe_damage_since(m2, newcomer).assert_eq(0);
}

/// Live Dota 7029 RED: Chain Frost Frostbound linger ends when the victim dies on impact (`0` dmg
/// on a newcomer who steps onto the death spot); `dotaoss` keeps the linger anchored at the death
/// spot and bounces onto the newcomer (`~382` dmg).
/// Control: when the victim survives, a newcomer entering at `+0.7s` IS hit (`~380` dmg).
#[test]
fn lich_chain_frost_frostbound_ends_when_victim_dies() {
    let (mut s, [lich, foe, newcomer]) = TestServer::arena([
        me().level(18).learn(Ab::CHAIN_FROST, 3).passive(),
        pudge_at(350).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::SVEN)
            .east(2500)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // Control: living foe lingers Frostbound and bounces to newcomer entering at +0.7s.
    let m_ctrl = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.wait_for_damage_on(lich, foe, 2.s());
    s.advance(0.7.s());
    s.hero(newcomer).at(arena_east(500)).hold();
    s.wait_for_damage_on(lich, newcomer, 1.5.s());
    s.observe_damage_since(m_ctrl, newcomer)
        .assert_in(Interval::data(
            "Control: living victim bounces linger to newcomer (~380)",
            374..=395,
        ));
    s.hero(newcomer).at(arena_east(2500)).hold();
    s.advance(3.0.s());

    // Victim dies on impact -> newcomer stepping onto death spot takes 0 damage in live Dota 7029!
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe).set_pools(1, 100);
    let m_dead = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.wait_for_death(foe, 2.s());
    s.hero(newcomer).at(arena_east(480)).hold();
    s.advance(1.5.s());
    s.observe_damage_since(m_dead, newcomer).assert_eq(0);
}

/// Chain Frost L25L (`special_bonus_unique_lich_5`, unlimited bounces > 11 hits) and
/// L20L (`special_bonus_unique_lich_7`, Chain Frost on Lich's death even while on CD).
#[test]
fn lich_chain_frost_l25l_unlimited_bounces_and_l20l_death_trigger() {
    let (mut s, [lich, a, b]) = TestServer::arena([
        me().level(25)
            .learn(Ab::CHAIN_FROST, 3)
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>())
            .passive(),
        lina_at(350)
            .item(Item::DAGON_5)
            .items([Item::HEART; 5])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(350, 120)
            .items([Item::HEART; 5])
            .passive(),
    ])
    .build();

    // 1. L25L unlimited bounces: after 7.5s between two heroes 120u apart, both exceed 11-hit cap.
    // Lower bounds only: the hit count in 7.5 s differs by bounce cadence (live 0.3 s per bounce,
    // dotaoss ~0.37 s; pinned by lich_chain_frost_bounces_every_0_3s_between_adjacent_targets).
    let m_unlim = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.advance(7.5.s());
    s.observe_damage_since(m_unlim, a).assert_in(Interval::data(
        "L25L unlimited Chain Frost exceeds 6-hit cap on a (> 3400)",
        3400..=8000,
    ));
    s.observe_damage_since(m_unlim, b).assert_in(Interval::data(
        "L25L unlimited Chain Frost exceeds 5-hit cap on b (> 3200)",
        3200..=8000,
    ));

    // Move b away so orb expires, then test L20L Chain Frost on Lich's death while Chain Frost is on CD.
    s.hero(b).at(arena_east(2500)).hold();
    s.advance(3.5.s());
    s.hero(lich).set_pools(1, 100);
    s.hero(a).refresh_hero(true, true);
    let m_death = s.checkpoint();
    s.hero(a).use_item_on(Item::DAGON_5, lich).until_cast();
    s.wait_for_death(lich, 1.s());
    s.wait_for_damage_on(lich, a, 2.s());
    // Lina+Dagon5 levels up on killing L25 Lich -> MR ~33.2% -> 500 * 0.668 = 334.
    s.observe_damage_since(m_death, a).assert_in(Interval::data(
        "L20L Chain Frost on death hits killer Lina (~334)",
        328..=342,
    ));
}

/// Chain Frost bounces between two targets `120u` apart every `0.3s`, as on live Dota 7029: `a` is
/// hit at `+0.4/1.0/1.6/2.2s` after the cast (`1160` by `+1.7s`, `1604` by `+2.4s`).
/// Control: the first impact on `a` (`358`) and the first bounce onto `b` (`372`) land by
/// `+0.8s`.
#[test]
fn lich_chain_frost_bounces_every_0_3s_between_adjacent_targets() {
    let (mut s, [lich, a, b]) = TestServer::arena([
        me().level(25)
            .learn(Ab::CHAIN_FROST, 3)
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>())
            .passive(),
        lina_at(350).items([Item::HEART; 5]).passive(),
        Seat::dire(Hero::LINA)
            .offset(350, 120)
            .items([Item::HEART; 5])
            .passive(),
    ])
    .build();
    let m = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m, a).assert_in(Interval::data(
        "Control: first impact on a at +0.4 s (358)",
        357..=359,
    ));
    s.observe_damage_since(m, b).assert_in(Interval::data(
        "Control: first bounce onto b at +0.7 s (372)",
        371..=373,
    ));
    s.advance(0.9.s());
    s.observe_damage_since(m, a).assert_in(Interval::data(
        "+1.7 s: a hit at +0.4/1.0/1.6 s, 358 + 387 + 415 = 1160 (dotaoss: 2 hits = 745)",
        1159..=1161,
    ));
    s.advance(0.7.s());
    s.observe_damage_since(m, a).assert_in(Interval::data(
        "+2.4 s: 4th hit on a at +2.2 s, 1160 + 444 = 1604 (dotaoss: 3 hits = 1160)",
        1603..=1605,
    ));
}

/// Chain Frost L20L (`special_bonus_unique_lich_7`) does NOT fire on Aegis death,
/// and fires on real death after Aegis is consumed.
#[test]
fn lich_chain_frost_l20l_aegis_death_behavior() {
    // Place foe at 620u (> 550u Lich attack range, < 750u Chain Frost / 900u Dagon 5 range)
    // so Aegis reincarnation never triggers an auto-attack on foe.
    let (mut s, [lich, foe]) = duel(
        me().level(20)
            .learn(Ab::CHAIN_FROST, 3)
            .talent(TalentSlot::of::<4>())
            .item(Item::AEGIS),
        lina_at(620).item(Item::DAGON_5).items([Item::HEART; 2]),
    );

    // 1. Kill Lich with Aegis -> L20L does NOT fire (0 damage on killer).
    s.hero(lich).set_pools(1, 100);
    let m_aegis = s.checkpoint();
    s.hero(foe).use_item_on(Item::DAGON_5, lich).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_aegis, foe).assert_eq(0);

    // 2. Wait for Aegis reincarnation (5s total -> 3.6s after cp_0), immediately hold Lich
    //    so it never walks/auto-attacks, then kill Lich for real -> fires L20L Chain Frost!
    s.advance(3.6.s());
    s.hero(lich).hold();
    s.observe(lich).alive.assert_true();
    s.hero(foe).refresh_hero(true, true);
    s.hero(lich).set_pools(1, 100);
    let m_real = s.checkpoint();
    s.hero(foe).use_item_on(Item::DAGON_5, lich).until_cast();
    s.wait_for_death(lich, 1.s());
    s.advance(1.2.s());
    // Lina+Dagon5 levels up on killing L20 Lich -> MR ~32.25% -> 500 * 0.6775 = 339.
    s.observe_damage_since(m_real, foe)
        .assert_in(Interval::data(
            "Control: real death fires L20L Chain Frost (~339)",
            332..=346,
        ));
}

/// Chain Frost vs solo Linken's Sphere, Lotus Orb reflection, and non-disjointable Blink Dagger.
#[test]
fn lich_chain_frost_solo_linkens_lotus_and_no_blink_disjoint() {
    let (mut s, [lich, a]) = duel(
        me().level(18)
            .learn(Ab::CHAIN_FROST, 3)
            .items([Item::HEART; 2]),
        lina_at(600)
            .item("item_sphere")
            .item(Item::LOTUS_ORB)
            .item(Item::BLINK_DAGGER)
            .items([Item::HEART; 3]),
    );

    // 1. Solo target with Linken's Sphere: blocked with no other unit to bounce to (0 dmg).
    let m1 = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m1, a).assert_eq(0);

    // 2. Second cast onto a (Linken's on CD) + Lotus active: hits a AND reflects onto Lich!
    s.hero(lich).refresh_hero(true, true);
    s.hero(a).use_item_on(Item::LOTUS_ORB, a).until_cast();
    let m2 = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.wait_for_damage_on(lich, a, 2.s());
    s.advance(1.0.s());
    s.observe_damage_since(m2, a).assert_in(Interval::data(
        "Chain Frost R3 hits Lina+Linken's (~347)",
        343..=352,
    ));
    s.observe_damage_since(m2, lich).assert_in(Interval::data(
        "Lotus-reflected Chain Frost hits L18 Lich (~321)",
        315..=328,
    ));
    s.advance(2.5.s());

    // 3. Blink Dagger mid-flight does NOT disjoint Chain Frost.
    s.hero(lich).refresh_hero(true, true);
    s.hero(a)
        .refresh_hero(true, true)
        .backpack("item_sphere", 0);
    let m3 = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.advance(0.15.s());
    s.hero(a).use_item_on(Item::BLINK_DAGGER, arena_east(1200));
    s.wait_for_damage_on(lich, a, 2.5.s());
    s.observe_damage_since(m3, a).assert_in(Interval::data(
        "Blink Dagger does NOT disjoint Chain Frost (~358)",
        354..=362,
    ));
}

/// Live Dota 7029: Linken's Sphere on the primary Chain Frost target blocks ONLY the primary hit;
/// the orb still bounces to nearby enemies (`b`: `361` dmg) and back (`a`: `375` dmg).
/// Control: solo Linken's target takes `0` dmg in both engines.
#[test]
fn lich_chain_frost_linkens_blocks_primary_but_still_bounces() {
    let (mut s, [lich, a, b]) = TestServer::arena([
        me().level(18).learn(Ab::CHAIN_FROST, 3).passive(),
        lina_at(600)
            .item("item_sphere")
            .items([Item::HEART; 3])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(600, 150)
            .item("item_sphere")
            .items([Item::HEART; 3])
            .passive(),
    ])
    .build();

    // Control: solo Linken's target (b far away) takes 0 dmg.
    s.hero(b).at(arena_east(2500)).hold();
    let m_solo = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_solo, a).assert_eq(0);
    // The orb waits on a for somebody to jump to: let it go out first.
    s.advance(6.s());

    // With b standing 150u away and a's Linken's refreshed: Linken's blocks primary 500 hit,
    // the orb bounces to b (~361) and back to a (~375)! 17 ticks to a, then 10-11 a bounce: 1.4s is
    // past the bounce back onto a and short of the next onto b.
    s.hero(lich).refresh_hero(true, true);
    s.hero(a).refresh_hero(true, true);
    s.hero(b)
        .at(arena_offset(600, 150))
        .hold()
        .refresh_hero(true, true);
    let m_bounce = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.advance(1.4.s());
    s.observe_damage_since(m_bounce, b)
        .assert_in(Interval::data(
            "Chain Frost bounces to b after Linken's blocks primary",
            357..=365,
        ));
    s.observe_damage_since(m_bounce, a)
        .assert_in(Interval::data(
            "Chain Frost bounces back onto a after Linken's popped",
            371..=379,
        ));
}

/// Live Dota 7029: Kaya & Sange backpacked mid-flight removes `+10%` spell amp on Chain Frost
/// impact (`358`).
/// Control: Kaya equipped through impact deals `394` in both engines.
#[test]
fn lich_chain_frost_kaya_backpack_mid_flight() {
    let (mut s, [lich, foe]) = duel(
        me().level(18)
            .learn(Ab::CHAIN_FROST, 3)
            .item(Item::KAYA_AND_SANGE),
        lina_at(700).items([Item::HEART; 2]),
    );

    // Control: Kaya equipped through impact -> 500 * 1.10 * 0.715 = 393.25 -> 394.
    let m_ctrl = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.wait_for_damage_on(lich, foe, 2.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control Chain Frost R3 with Kaya & Sange (~394)",
            391..=397,
        ));
    s.advance(2.5.s());

    // Backpack Kaya mid-flight -> impact-time spell amp = 500 * 0.715 = 357.5 -> 358!
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_bp = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.hero(lich).backpack("item_kaya_and_sange", 0);
    s.wait_for_damage_on(lich, foe, 2.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Chain Frost R3 with Kaya backpacked mid-flight (~358 impact-time)",
        355..=361,
    ));
}

/// Live Dota 7029 RED: Chain Frost vs BKB:
/// - Control: non-BKB hit deals `358` in both engines.
/// - RED 1: Target pops BKB mid-flight -> live Dota 7029 deals mitigated Magical damage (`143`)
///   with dormant slow (`move_speed = 290`); `dotaoss` deals `0` damage.
/// - RED 2: Chain Frost bounces onto a nearby BKB enemy (`149` live); `dotaoss` skips BKB (`0`).
#[test]
fn lich_chain_frost_bkb_mid_flight_and_bounce() {
    let (mut s, [lich, a, b]) = TestServer::arena([
        me().level(18).learn(Ab::CHAIN_FROST, 3).passive(),
        lina_at(650)
            .item("item_black_king_bar")
            .items([Item::HEART; 3])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(650, 150)
            .item("item_black_king_bar")
            .items([Item::HEART; 3])
            .passive(),
    ])
    .build();

    // Control: normal hit on a (500 * 0.715 = 357.5 -> 358) with b out of range.
    s.hero(b).at(arena_east(2500)).hold();
    let m_ctrl = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.wait_for_damage_on(lich, a, 2.s());
    s.observe_damage_since(m_ctrl, a).assert_in(Interval::data(
        "Control Chain Frost R3 non-BKB hit (~358)",
        355..=361,
    ));
    s.advance(2.5.s());

    // 1. Target a pops BKB mid-flight -> mitigated Magical damage (500 * 0.286 = 143), MS stays 290!
    s.hero(lich).refresh_hero(true, true);
    s.hero(a).refresh_hero(true, true);
    let m_mid = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.advance(0.15.s());
    s.hero(a).use_item("item_black_king_bar").until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_mid, a).assert_in(Interval::data(
        "BKB popped mid-flight still takes mitigated Magical dmg (~143)",
        139..=147,
    ));
    s.observe(a).move_speed.assert_eq(fx(290));
    s.advance(9.2.s());

    // 2. Non-BKB a next to BKB b -> Chain Frost bounces onto BKB b (520 * 0.286 = 149)!
    s.hero(b).at(arena_offset(650, 150)).hold();
    s.hero(lich).refresh_hero(true, true);
    s.hero(a).refresh_hero(true, true);
    s.hero(b).refresh_hero(true, true);
    s.hero(b).use_item("item_black_king_bar").until_cast();
    let m_bkb_b = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, a).until_cast();
    s.wait_for_damage_on(lich, a, 2.s());
    // Long enough for the first bounce (10-11 ticks over 150u), too short for the next onto b.
    s.advance(0.6.s());
    s.observe_damage_since(m_bkb_b, b).assert_in(Interval::data(
        "Chain Frost bounce onto BKB enemy (~149)",
        144..=155,
    ));
}

/// Chain Frost must not bounce onto a Shadow Blade invisible enemy, with `all_vision` on either: it
/// lifts the fog and reveals nothing invisible. Live Dota 7029 (`dota_all_vision 1`) hits Pudge once
/// (`365`) and never Sven (`0`).
/// Control: the first impact on Pudge (`365`).
#[test]
fn lich_chain_frost_linger_skips_invisible_enemy() {
    let (mut s, [lich, foe, hidden]) = TestServer::arena([
        me().level(18).learn(Ab::CHAIN_FROST, 3).passive(),
        pudge_at(350).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::SVEN)
            .east(480)
            .item(Item::SHADOW_BLADE)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    s.hero(hidden).use_item(Item::SHADOW_BLADE).until_cast();
    s.advance(0.5.s());
    s.observe(hidden).invisible.assert_true();

    let m = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.wait_for_damage_on(lich, foe, 2.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Control: first Chain Frost impact on visible Pudge (365)",
        364..=366,
    ));
    s.advance(2.5.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "No bounce partner: Pudge keeps the single 365 impact",
        364..=366,
    ));
    s.observe_damage_since(m, hidden).assert_eq(0);
    s.observe(hidden).invisible.assert_true();
}

mod legacy_non_vscript;

#[test]
fn ice_spire_does_not_shove_the_hero_it_is_raised_on() {
    let (mut s, [lich, pudge]) = TestServer::arena([
        Seat::rad(Hero::LICH).level(10).shard(),
        Seat::dire(Hero::PUDGE).east(400).level(20),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(400))
        .until_cast();
    // Control: the spire is up.
    let _spire = s.summoned(lich, Ab::ICE_SPIRE, "npc_dota_lich_ice_spire", 0);
    s.advance(1.s());
    s.observe(pudge).pos.assert_eq(arena_east(400));
}

/// A bounce over 450 units takes live 21.3 to 21.7 ticks: what is left of a tick when it lands counts
/// towards the next one. dotaoss drops it and takes 21 for every one, so forty bounces on it is 12
/// ticks ahead or more; the reading falls half way between.
#[test]
fn chain_frost_keeps_the_rest_of_a_tick_at_every_bounce() {
    let (mut s, [lich, first, second]) = TestServer::arena([
        Seat::rad(Hero::LICH)
            .level(25)
            .learn(Ab::CHAIN_FROST, 1)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(Hero::PUDGE)
            .east(400)
            .level(25)
            .items([Item::HEART; 4]),
        Seat::dire(Hero::PUDGE)
            .at(arena_offset(400, 450))
            .level(25)
            .items([Item::HEART; 4]),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    let mark = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, first).until_cast();
    s.advance(1.s());
    // Control: one hit so far.
    s.observe_damage_since(mark, first)
        .by_ability(Ab::CHAIN_FROST)
        .assert_in(Interval::data("250 less Pudge's 32 %", 168..=170));
    for wait in [13.s(), 14533.ms()] {
        s.hero(first).set_pools(100, 100);
        s.hero(second).set_pools(100, 100);
        s.advance(wait);
    }
    s.observe_damage_since(mark, first)
        .by_ability(Ab::CHAIN_FROST)
        .assert_in(Interval::data(
            "20 hits of 250 and 40 more each time, less 32 %",
            8519..=8539,
        ));
}

/// Chain Frost does not bounce onto Undying's Tombstone Zombies (`abilities_english.txt`:
/// "Chain Frost doesn't bounce to Zombies"). Control: with a regular Dire melee creep at the
/// same distance from Lina, Chain Frost bounces to the creep and back onto Lina (`>= 2` hits).
#[test]
fn lich_chain_frost_skips_undying_tombstone_zombies() {
    let (mut s, [lich, foe, undying]) = TestServer::arena([
        me().level(18).learn(Ab::CHAIN_FROST, 3).passive(),
        lina_at(200).items([Item::HEART; 4]).passive(),
        Seat::dire(Hero::UNDYING)
            .east(300)
            .level(10)
            .learn(Ab::TOMBSTONE, 4)
            .passive(),
    ])
    .build();
    // Undying drops Tombstone at east(300) then moves out of jump range; Tombstone spawns a
    // Dire Zombie right beside Lich (200u from Lina, well inside 550u jump range).
    s.hero(undying)
        .cast_on(Ab::TOMBSTONE, arena_east(300))
        .until_cast();
    s.hero(undying).at(arena_east(2500)).hold();
    s.advance(0.5.s());

    // Without any regular creep nearby, Chain Frost hits Lina once (358) and skips the Zombie.
    let m_zombie = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_zombie, foe)
        .by_ability(Ab::CHAIN_FROST)
        .assert_in(Interval::data(
            "Chain Frost hits Lina once (358) and skips Tombstone Zombies",
            356..=360,
        ));

    // Control: a regular Dire melee creep at offset(200, 180) (180u from Lina) DOES bounce Chain Frost back.
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(lich, Team::Dire, arena_offset(200, 180));
    s.unit(creep).hold();
    let m_ctrl = s.checkpoint();
    s.hero(lich).cast_on(Ab::CHAIN_FROST, foe).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::CHAIN_FROST)
        .assert_in(Interval::data(
            "Control: Chain Frost bounces off a regular Dire melee creep back onto Lina",
            720..=1650,
        ));
}

/// L20L Chain Frost on death (`special_bonus_unique_lich_7`) is blocked by Linken's Sphere.
/// Control: an identical killer without Linken's Sphere takes the full death Chain Frost (~329..342).
#[test]
fn lich_l20l_death_chain_frost_is_blocked_by_linkens_sphere() {
    let (mut s, [lich_blk, lina_blk, lich_ctrl, lina_ctrl]) = TestServer::arena([
        me().level(20)
            .learn(Ab::CHAIN_FROST, 3)
            .talent(TalentSlot::of::<4>())
            .passive(),
        lina_at(500)
            .item(Item::DAGON_5)
            .item("item_sphere")
            .items([Item::HEART; 2])
            .passive(),
        Seat::rad(Hero::LICH)
            .offset(0, 800)
            .level(20)
            .learn(Ab::CHAIN_FROST, 3)
            .talent(TalentSlot::of::<4>())
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(500, 800)
            .item(Item::DAGON_5)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Linken's Sphere ready: blocks L20L Death Chain Frost (0 damage) and enters 14 s CD.
    s.hero(lich_blk).set_pools(1, 100);
    let m_blk = s.checkpoint();
    s.hero(lina_blk)
        .use_item_on(Item::DAGON_5, lich_blk)
        .until_cast();
    s.wait_for_death(lich_blk, 1.s());
    s.advance(1.5.s());
    s.observe_damage_since(m_blk, lina_blk)
        .by_ability(Ab::CHAIN_FROST)
        .assert_eq(0);
    s.observe(lina_blk)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere enters cooldown after blocking Death Chain Frost",
            11.s()..=14.s(),
        ));

    // 2. Control: without Linken's Sphere, killing L20L Lich triggers death Chain Frost normally.
    s.hero(lich_ctrl).set_pools(1, 100);
    let m_ctrl = s.checkpoint();
    s.hero(lina_ctrl)
        .use_item_on(Item::DAGON_5, lich_ctrl)
        .until_cast();
    s.wait_for_death(lich_ctrl, 1.s());
    s.advance(1.5.s());
    s.observe_damage_since(m_ctrl, lina_ctrl)
        .by_ability(Ab::CHAIN_FROST)
        .assert_in(Interval::data(
            "Control: Death Chain Frost hits killer without Linken's (~329..342)",
            320..=350,
        ));
}

/// Sinister Gaze does not pull a Rooted enemy toward Lich (Rod of Atos).
/// Control: once Root expires, Sinister Gaze pulls the same enemy toward Lich.
#[test]
fn lich_sinister_gaze_does_not_pull_a_rooted_target() {
    let (mut s, [lich, foe]) = duel(
        me().level(15)
            .learn(Ab::SINISTER_GAZE, 4)
            .item("item_rod_of_atos"),
        lina_at(500).items([Item::HEART; 2]),
    );

    // 1. Rooted by Rod of Atos: Sinister Gaze leaves Lina in place at east(500).
    s.hero(lich)
        .use_item_on("item_rod_of_atos", foe)
        .until_cast();
    s.advance(0.5.s());
    s.observe(foe).rooted.assert_true();
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.advance(1.0.s());
    s.observe(foe).pos.assert_eq(arena_east(500));

    // 2. Control: after Root & Gaze end, unrooted Lina IS pulled toward Lich (~125u in 1.0s).
    s.advance(1.6.s());
    s.hero(lich).refresh_hero(true, true);
    s.hero(foe).at(arena_east(500)).hold();
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, foe)
        .until_effect(foe, Ef::LICH_SINISTER_GAZE);
    s.advance(1.0.s());
    s.observe(foe).pos.assert_within(
        arena_east(375),
        Interval::data(
            "Control: unrooted Lina is pulled ~125u toward Lich in 1.0s",
            fx(0)..=fx(25),
        ),
    );
}

/// Sinister Gaze scales its pull speed when Status Resistance shortens the debuff duration, so a
/// Bulldoze-buffed Spirit Breaker still travels ~189u instead of stopping at ~76u.
/// Control: without Bulldoze, Spirit Breaker travels the full 50% (250u) in both engines.
#[test]
fn lich_sinister_gaze_scales_pull_speed_with_status_resistance() {
    let (mut s, [lich, sb]) = duel(
        me().level(15).learn(Ab::SINISTER_GAZE, 4),
        Seat::dire(Hero::SPIRIT_BREAKER)
            .east(500)
            .level(10)
            .learn(Ab::BULLDOZE, 4)
            .items([Item::HEART; 2]),
    );

    // 1. Control without Bulldoze: R4 Sinister Gaze pulls 50% of 500u = 250u -> east(250).
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, sb)
        .until_effect(sb, Ef::LICH_SINISTER_GAZE);
    s.advance(2.2.s());
    s.observe(sb).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Control: unresisted R4 Sinister Gaze pulls 250u to east(250)",
            fx(0)..=fx(20),
        ),
    );

    // 2. With R4 Bulldoze status resistance: Gaze finishes early yet scales pull speed (~212u -> east(288), not ~71u).
    s.hero(lich).refresh_hero(true, true);
    s.hero(sb).at(arena_east(500)).hold();
    s.hero(sb).cast(Ab::BULLDOZE).until_cast();
    s.hero(lich)
        .cast_on(Ab::SINISTER_GAZE, sb)
        .until_effect(sb, Ef::LICH_SINISTER_GAZE);
    s.advance(1.5.s());
    s.observe(sb)
        .has_effect(Ef::LICH_SINISTER_GAZE)
        .assert_false();
    s.observe(sb).pos.assert_within(
        arena_east(288),
        Interval::data(
            "Bulldoze-shortened Sinister Gaze scales pull speed (~212u toward Lich -> east(288))",
            fx(0)..=fx(25),
        ),
    );
}

/// Frost Shield targets allied player summons (Lycan Wolf) and allied creep-heroes (Lone Druid
/// Spirit Bear) as well as allied lane creeps, and Ice Spire destroyed with Frost Blast at level 0
/// deals zero AoE damage.
#[test]
fn lich_frost_shield_allied_summons_and_ice_spire_with_unlearned_frost_blast() {
    let (mut s, [lich, lycan, ld, foe]) = TestServer::arena([
        me().level(10).learn(Ab::FROST_SHIELD, 4).shard().passive(),
        Seat::rad(Hero::LYCAN)
            .offset(0, 150)
            .learn(Ab::SUMMON_WOLVES, 1)
            .passive(),
        Seat::rad(Hero::LONE_DRUID).offset(0, -150).passive(),
        lina_at(200)
            .item("item_moon_shard")
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf1", 0);
    s.unit(wolf).hold();
    s.hero(lich).cast_on(Ab::FROST_SHIELD, wolf).until_cast();
    s.observe(wolf)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_true();

    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(0.2.s());
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    s.hero(lich).refresh_hero(true, true);
    s.hero(lich).cast_on(Ab::FROST_SHIELD, bear).until_cast();
    s.observe(bear)
        .has_effect(Ef::LICH_FROST_SHIELD)
        .assert_true();

    // Ice Spire destroyed when Lich has Frost Blast L0 deals 0 damage.
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(80))
        .until_cast();
    let spire = s.summoned(lich, Ab::ICE_SPIRE, "npc_dota_lich_ice_spire", 0);
    let m_sp = s.checkpoint();
    s.hero(foe).attack(spire);
    s.advance(3.5.s());
    s.hero(foe).hold();
    s.observe(spire).alive.assert_false();
    s.observe_damage_since(m_sp, foe)
        .by_ability(Ab::FROST_BLAST)
        .assert_eq(0);
}

/// Live 7029: `modifier_lich_ice_spire_debuff` is undispellable (aura linger survives Basic Dispel),
/// whereas `lich/definition.rs:106` declares it `dispellable_debuff`.
#[test]
fn lich_ice_spire_debuff_survives_basic_dispel() {
    let (mut s, [lich, foe]) = TestServer::arena([
        me().level(7).shard(),
        Seat::dire(Hero::SVEN)
            .east(200)
            .item(Item::MANTA)
            .item(Item::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(60))
        .until_cast();
    s.wait_for_effect(foe, Ef::LICH_ICE_SPIRE_DEBUFF, 1.s());
    // Move outside 550u aura so only the 0.5s linger runs, then apply Basic Dispel via Manta.
    s.hero(foe).at(arena_east(800)).hold();
    s.hero(foe).use_item(Item::MANTA).until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::LICH_ICE_SPIRE_DEBUFF)
        .assert_true();
}

/// The spire falls to 4 blows of heroes or 16 of creeps. Live a creep-hero strikes as a hero does.
#[test]
#[ignore = "pv3 RED: a creep-hero takes a quarter of a pip off Ice Spire"]
fn ice_spire_loses_a_whole_pip_to_a_spirit_bear() {
    let (mut s, [lich, druid]) = TestServer::arena([
        Seat::rad(Hero::LICH).level(6).shard(),
        Seat::dire(Hero::LONE_DRUID).east(1700).level(4),
    ])
    .passive()
    .build();
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(300))
        .until_cast();
    let spire = s.summoned(lich, Ab::ICE_SPIRE, "npc_dota_lich_ice_spire", 0);
    let bear = spirit_bear_at(&mut s, druid, arena_east(430));
    // Control: the spire stands whole until the bear strikes it.
    s.observe(spire).health_fraction.assert_eq(Fixed::ONE);
    s.unit(bear).attack(spire);
    s.advance(1.s());
    s.unit(bear).hold();
    s.advance(100.ms());
    s.observe(spire)
        .health_fraction
        .assert_eq(Fixed::from_ratio(3, 4));
}
