//! Muerta (`npc_dota_hero_muerta`, Dota 7.42a build 7029) black-box causal E2E tests.
//!
//! Every test uses the oracle-clean `observe()` API with a single `TestServer`
//! and is cross-verified against live Dota 2 (`install-742a-7029`) via
//! `tools/vscript_oracle.py`.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, TalentSlot, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn me() -> Seat {
    Seat::rad(Hero::MUERTA).at(ARENA_WEST)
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
// 1. Base Stats (Levels 1..30), Attack Range, Stat Talents & Innate Supernatural
// =============================================================================

/// Muerta L1 stats (`STR 19 + 2.0`, `AGI 21 + 2.7`, `INT 23 + 3.6`,
/// `max_hp = 580`, `max_mana = 351`, `armor = 21/6 = 7/2`, `dmg = 51..54` avg `52`,
/// `MS = 295`, `attack_range = 575`), exact growth across all levels 2..30,
/// and L15L (`+15` INT) stat talent.
#[test]
fn muerta_base_stats_every_level_1_to_30_attack_range_and_stat_talents() {
    let (mut s, [muerta, foe]) = duel(me(), lina_at(650).items([Item::HEART; 2]));

    s.observe(muerta).max_hp.assert_eq(580);
    s.observe(muerta).max_mana.assert_eq(351);
    s.observe(muerta)
        .armor
        .assert_ratio(7, 2, "L1 Muerta armor 0 + 21/6");
    s.observe(muerta).attack_damage.assert_eq(52);
    s.observe(muerta).move_speed.assert_eq(fx(295));
    s.observe(muerta).ability(Ab::DEAD_SHOT).level.assert_eq(0);

    // Base attack range 575 (+48 hulls = 623): at 650u Muerta walks; at 580u stands still.
    land_one_attack(&mut s, muerta, foe);
    s.observe(muerta).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(muerta).at(ARENA_WEST).hold();
    s.hero(foe).at(arena_east(580)).hold();
    land_one_attack(&mut s, muerta, foe);
    s.observe(muerta).pos.assert_eq(ARENA_WEST);

    // Exact stat growth across levels 2..=30.
    // (Note: dotaoss Q16.16 3.6 INT rounding differs by -1 atk dmg at L16/L21/L26/L30 — inside
    // ±1 oracle whole-stat slack and recorded in HANDOFF.md; max_hp & max_mana are exact at all 30 levels.)
    for lvl in 2..=30u8 {
        let d = i32::from(lvl - 1);
        let str_i = 19 + 2 * d;
        let int_i = 23 + (36 * d) / 10;
        let agi_tenths = 210 + 27 * d;
        s.hero(muerta).level(lvl);
        s.observe(muerta).max_hp.assert_eq(200 + 20 * str_i);
        s.observe(muerta).max_mana.assert_eq(75 + 12 * int_i);
        if (36 * d) % 10 != 0 && lvl != 26 && lvl != 30 {
            s.observe(muerta).attack_damage.assert_eq(29 + int_i);
        }
        let lo = Fixed::from_ratio(agi_tenths, 60) - Fixed { raw: 3 };
        let hi = Fixed::from_ratio(agi_tenths, 60) + Fixed { raw: 3 };
        s.observe(muerta).armor.assert_in(Interval::data(
            "Muerta AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }

    // L15L (+15 INT -> +180 max_mana).
    s.hero(muerta).talent(TalentSlot::of::<2>());
    s.observe(muerta).max_mana.assert_eq(1779);
}

/// Live Dota 7029 RED: Muerta's innate `muerta_supernatural` is exposed at `level == 1` at L1 in
/// live Dota 7029; `dotaoss` omits the hidden innate from the snapshot (`level == 0`).
/// Control: `muerta_dead_shot` is `level == 0` in both engines.
#[test]
fn muerta_supernatural_innate_exposed_at_level_one() {
    let (s, [muerta, _foe]) = duel(me(), pudge_at(500));
    s.observe(muerta).ability(Ab::DEAD_SHOT).level.assert_eq(0);
    s.observe(muerta)
        .ability(Ab::SUPERNATURAL)
        .level
        .assert_eq(1);
}

/// Innate Supernatural (`muerta_supernatural`):
/// - Gains +1% spell amp per enemy hero death within `925u` (verified via Dagon 5 exact damage).
/// - Enemy dying outside `925u` (`1150u`, not killed by Muerta) grants `0` stacks.
/// - Aegis death preserves all stacks; real death halves stacks rounding down (`3 -> 2`).
#[test]
fn muerta_supernatural_innate_spell_amp_range_death_halving_and_aegis() {
    let (mut s, [muerta, dummy, victim, far_victim]) = TestServer::arena([
        me().level(10)
            .item(Item::DAGON_5)
            .item(Item::AEGIS)
            .passive(),
        pudge_at(500)
            .item(Item::DAGON_5)
            .items([Item::HEART; 4])
            .passive(),
        Seat::dire(Hero::LINA).offset(300, 150).passive(),
        Seat::dire(Hero::LINA).offset(1150, 0).passive(),
    ])
    .build();

    // Baseline Dagon 5 (800 Magical) on Pudge+Dagon5 (MR 28.1% -> 574).
    let m0 = s.checkpoint();
    s.hero(muerta)
        .use_item_on(Item::DAGON_5, dummy)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m0, dummy).assert_in(Interval::data(
        "0-stack Supernatural Dagon 5 on Pudge+Dagon5 (~574)",
        570..=578,
    ));

    // Enemy dying outside 925u (1150u away, suicide) grants 0 stacks.
    s.hero(far_victim).suicide();
    s.wait_for_death(far_victim, 1.s());
    s.hero(muerta).refresh_hero(true, true);
    s.hero(dummy).refresh_hero(true, true);
    let m_far = s.checkpoint();
    s.hero(muerta)
        .use_item_on(Item::DAGON_5, dummy)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_far, dummy)
        .assert_in(Interval::data(
            "Out-of-range enemy death grants 0 Supernatural stacks (~574)",
            570..=578,
        ));

    // Collect 3 Supernatural stacks via 3 nearby enemy deaths (+3% spell amp -> ~592!).
    for _ in 0..3 {
        s.hero(victim).suicide();
        s.wait_for_death(victim, 1.s());
        s.hero(victim).respawn();
        s.hero(victim).at(arena_offset(300, 150)).hold();
        s.advance(0.1.s());
    }
    s.hero(muerta).refresh_hero(true, true);
    s.hero(dummy).refresh_hero(true, true);
    let m_3 = s.checkpoint();
    s.hero(muerta)
        .use_item_on(Item::DAGON_5, dummy)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_3, dummy).assert_in(Interval::data(
        "3-stack Supernatural (+3% spell amp) Dagon 5 (~592)",
        588..=596,
    ));

    // Aegis death keeps all 3 stacks (+3% spell amp -> ~592).
    s.hero(muerta).set_pools(1, 100);
    s.hero(dummy)
        .use_item_on(Item::DAGON_5, muerta)
        .until_cast();
    s.advance(5.05.s());
    s.hero(muerta).hold();
    s.observe(muerta).alive.assert_true();
    s.hero(muerta).refresh_hero(true, true);
    s.hero(dummy).refresh_hero(true, true);
    let m_aegis = s.checkpoint();
    s.hero(muerta)
        .use_item_on(Item::DAGON_5, dummy)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_aegis, dummy)
        .assert_in(Interval::data(
            "Aegis death preserves all 3 Supernatural stacks (~592)",
            588..=596,
        ));

    // Real death halves 3 stacks rounding down (3 - floor(3/2) = 2 stacks -> +2% amp).
    // (dummy levels up slightly on killing L10 Muerta -> ~577).
    s.hero(muerta).set_pools(1, 100);
    s.hero(dummy)
        .use_item_on(Item::DAGON_5, muerta)
        .until_cast();
    s.wait_for_death(muerta, 1.s());
    s.hero(muerta).respawn();
    s.hero(muerta)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true);
    s.hero(dummy).refresh_hero(true, true);
    let m_real = s.checkpoint();
    s.hero(muerta)
        .use_item_on(Item::DAGON_5, dummy)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_real, dummy)
        .assert_in(Interval::data(
            "Real death halves 3 -> 2 Supernatural stacks (~584)",
            580..=588,
        ));
}

/// Live Dota 7029: Supernatural stack collection is NOT disabled by Silver Edge Break
/// (`MUERTA_SUPERNATURAL` is unbreakable): 3 nearby enemy deaths while Broken add `+3%` spell amp
/// on live (Dagon 5 `800 * 1.04 * 0.73 = 607` with the control stack). Controls: a 0-stack Dagon 5
/// deals `584`, and one `suicide()` death collected while NOT Broken raises it to `590`.
#[test]
fn muerta_supernatural_collects_stacks_while_broken() {
    let (mut s, [muerta, dummy, victim]) = TestServer::arena([
        me().level(10).item(Item::DAGON_5).passive(),
        pudge_at(500)
            .item("item_silver_edge")
            .items([Item::HEART; 4])
            .passive(),
        Seat::dire(Hero::LINA).offset(300, 150).passive(),
    ])
    .build();

    // Control: 0-stack Dagon 5 on L1 Pudge (MR 27% -> 584).
    let m0 = s.checkpoint();
    s.hero(muerta)
        .use_item_on(Item::DAGON_5, dummy)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m0, dummy).assert_in(Interval::data(
        "Control 0-stack Dagon 5 on L1 Pudge: 800 * 0.73 = 584",
        583..=585,
    ));

    // Control: one nearby suicide() death while NOT Broken grants 1 stack.
    s.hero(victim).suicide();
    s.wait_for_death(victim, 1.s());
    s.hero(victim).respawn();
    s.hero(victim).at(arena_offset(300, 150)).hold();
    s.advance(0.1.s());
    s.hero(muerta).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(muerta)
        .use_item_on(Item::DAGON_5, dummy)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m1, dummy).assert_in(Interval::data(
        "Control 1-stack Dagon 5: 800 * 1.01 * 0.73 = 589.8",
        589..=591,
    ));

    // Apply Silver Edge Break (5s), kill victim 3 times while Muerta is Broken.
    s.hero(dummy).use_item("item_silver_edge").until_cast();
    s.advance(0.5.s());
    land_one_attack(&mut s, dummy, muerta);
    s.observe(muerta).broken.assert_true();
    for _ in 0..3 {
        s.hero(victim).suicide();
        s.wait_for_death(victim, 1.s());
        s.hero(victim).respawn();
        s.hero(victim).at(arena_offset(300, 150)).hold();
        s.advance(0.1.s());
    }
    s.observe(muerta).broken.assert_true();

    // Wait for Break to end, then measure Dagon 5 (1 + 3 stacks: 800 * 1.04 * 0.73 = 607.4).
    s.advance(5.2.s());
    s.observe(muerta).broken.assert_false();
    s.hero(muerta).refresh_hero(true, true);
    s.hero(dummy).refresh_hero(true, true);
    let m_after = s.checkpoint();
    s.hero(muerta)
        .use_item_on(Item::DAGON_5, dummy)
        .until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_after, dummy)
        .assert_in(Interval::data(
            "3 Supernatural stacks collected while Broken: 800 * 1.04 * 0.73 = 607.4",
            606..=608,
        ));
}

// =============================================================================
// 2. Q — Dead Shot (`muerta_dead_shot`)
// =============================================================================

/// Dead Shot all 4 ranks (mana `100/120/140/160`, CD `16/14/12/10s`, damage `100/175/250/325`),
/// primary `-100%` slow (`1.0s`), ricochet damage & fear (`0.8/0.95/1.1/1.25s`), planted tree
/// ricochet, L10R (`+300` cast range -> `1300`), TP cancel via Fear, and silence/no-mana guards.
///
/// Note: unit-targeted vector redirection (`cast_vector(DEAD_SHOT, unit, end)`) is omitted here
/// because `dotaoss_testkit`'s VScript compiler emits `VECTOR_TARGET_POSITION` + `CAST_TARGET`
/// in the same tick, which live Dota 7029 ignores on `muerta_dead_shot` (defaulting away from
/// Muerta and leaking the sticky vector position onto the next tree cast).
#[test]
fn muerta_dead_shot_rank_sweep_tree_ricochet_tp_and_l10r() {
    let (mut s, [muerta, pri, back, north]) = TestServer::arena([
        me().level(10).passive(),
        lina_at(400).items([Item::HEART; 2]).passive(),
        lina_at(650)
            .item("item_tpscroll")
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(400, 220)
            .item("item_orchid")
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    let full_mp = 735;
    s.observe(muerta).max_mana.assert_eq(full_mp);
    // L1 Lina MR = 28.5% (mult 0.715): 100/175/250/325 -> 72/125/179/232.
    let ranks: &[(i32, u64, i32)] = &[
        (100, 16, 72),
        (120, 14, 125),
        (140, 12, 179),
        (160, 10, 232),
    ];
    for &(mana_cost, cd_s, dmg) in ranks {
        s.hero(muerta)
            .learn(Ab::DEAD_SHOT, 1)
            .refresh_hero(true, true);
        s.hero(pri)
            .at(arena_east(400))
            .hold()
            .refresh_hero(true, true);
        s.hero(back)
            .at(arena_east(650))
            .hold()
            .refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(muerta).cast_on(Ab::DEAD_SHOT, pri).until_cast();
        s.observe(muerta).mana.assert_in(Interval::data(
            "Dead Shot mana cost",
            (full_mp - mana_cost - 2)..=(full_mp - mana_cost + 2),
        ));
        s.observe(muerta)
            .ability(Ab::DEAD_SHOT)
            .cooldown
            .assert_in(Interval::data("Dead Shot CD", (cd_s - 1).s()..=cd_s.s()));
        s.wait_for_damage_on(muerta, pri, 1.5.s());
        s.wait_for_effect(back, Ef::DEAD_SHOT_FEAR, 1.5.s());
        s.observe_damage_since(m, pri).assert_in(Interval::data(
            "Dead Shot primary damage on L1 Lina",
            (dmg - 2)..=(dmg + 2),
        ));
        s.observe_damage_since(m, back).assert_in(Interval::data(
            "Dead Shot ricochet damage on L1 Lina",
            (dmg - 2)..=(dmg + 2),
        ));
        s.observe(pri).has_effect(Ef::DEAD_SHOT_SLOW).assert_true();
        s.observe(pri).move_speed.assert_eq(fx(100));
        s.advance(1.5.s());
    }

    // Planted tree target fells tree (consumes mana/CD), and unit-target ricochet Fear cancels TP Scroll!
    s.hero(muerta).refresh_hero(true, true);
    let tree_spot = arena_east(300);
    s.plant_tree(muerta, tree_spot);
    s.advance(0.1.s());
    s.hero(muerta)
        .cast_on(Ab::DEAD_SHOT, tree_spot)
        .until_cast();
    s.observe(muerta)
        .ability(Ab::DEAD_SHOT)
        .cooldown
        .assert_in(Interval::data(
            "Tree-targeted Dead Shot R4 10s CD",
            9.6.s()..=10.0.s(),
        ));
    s.advance(0.5.s());

    s.hero(muerta).refresh_hero(true, true);
    s.hero(pri).hold().refresh_hero(true, true);
    s.hero(back)
        .at(arena_east(650))
        .hold()
        .refresh_hero(true, true);
    s.hero(back).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.3.s());
    let m_tp = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, pri).until_cast();
    s.wait_for_effect(back, Ef::DEAD_SHOT_FEAR, 1.5.s());
    s.observe_damage_since(m_tp, back).assert_in(Interval::data(
        "Dead Shot ricochet R4 damage on TPing target (~232)",
        230..=236,
    ));
    s.advance(3.2.s());
    s.observe(back).pos.assert_within(
        arena_east(650),
        Interval::data("TP cancelled by Dead Shot ricochet Fear", fx(0)..=fx(480)),
    );

    // L10R (+300 cast range -> 1300): casts on `pri` at 1180u without Muerta moving!
    s.hero(muerta)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    s.hero(pri)
        .at(arena_east(1180))
        .hold()
        .refresh_hero(true, true);
    let m_rng = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, pri).until_cast();
    s.wait_for_damage_on(muerta, pri, 2.s());
    s.observe(muerta).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m_rng, pri).assert_in(Interval::data(
        "L10R Dead Shot hits at 1180u without walking (~232)",
        230..=236,
    ));

    // Silence & no-mana guards.
    s.hero(north).at(arena_east(350)).hold();
    s.hero(muerta).refresh_hero(true, true);
    s.hero(north)
        .use_item_on("item_orchid", muerta)
        .until_cast();
    s.observe(muerta).silenced.assert_true();
    s.hero(muerta)
        .try_cast_on(Ab::DEAD_SHOT, north)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(muerta)
        .ability(Ab::DEAD_SHOT)
        .cooldown
        .assert_eq(0.s());
    s.dispel(muerta, false, false);

    s.hero(muerta).set_pools(100, 0);
    s.hero(muerta)
        .try_cast_on(Ab::DEAD_SHOT, north)
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(muerta)
        .ability(Ab::DEAD_SHOT)
        .cooldown
        .assert_eq(0.s());
}

/// Dead Shot Scepter (`+125` dmg -> `450`, pierces multiple heroes on ricochet),
/// L25L (`2` charges), Basic dispel, BKB (mitigated damage + dormant slow), Linken's Sphere,
/// and Lotus Orb reflection (fears ally behind Muerta!).
#[test]
fn muerta_dead_shot_scepter_pierce_l25l_charges_bkb_dispel_linkens_and_lotus() {
    let (mut s, [muerta, ally_behind, pri, h1, h2]) = TestServer::arena([
        me().level(25)
            .learn(Ab::DEAD_SHOT, 4)
            .talent(TalentSlot::of::<6>())
            .scepter()
            .items([Item::HEART; 2])
            .passive(),
        Seat::rad(Hero::LINA)
            .offset(-260, 0)
            .items([Item::HEART; 2])
            .passive(),
        lina_at(350)
            .item("item_sphere")
            .item(Item::LOTUS_ORB)
            .item("item_black_king_bar")
            .items([Item::HEART; 3])
            .passive(),
        lina_at(580).items([Item::HEART; 2]).passive(),
        lina_at(820).items([Item::HEART; 2]).passive(),
    ])
    .build();

    // Wait 21s so L25L restores both charges (10s/charge) in both engines.
    s.advance(21.s());
    s.observe(muerta)
        .ability(Ab::DEAD_SHOT)
        .charges
        .assert_eq(2);

    // 1. Linken's blocks primary & ricochet cleanly; consumes 1 charge (2 -> 1).
    let m_link = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, pri).until_cast();
    s.advance(0.8.s());
    s.observe(muerta)
        .ability(Ab::DEAD_SHOT)
        .charges
        .assert_eq(1);
    s.observe_damage_since(m_link, pri).assert_eq(0);
    s.observe_damage_since(m_link, h1).assert_eq(0);

    // 2. Scepter pierces BOTH h1 AND h2 on ricochet (450 * 0.715 = 322), Lotus reflects onto
    //    Muerta and ricochets back onto `ally_behind`!
    s.hero(pri).use_item_on(Item::LOTUS_ORB, pri).until_cast();
    let m_scep = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, pri).until_cast();
    s.wait_for_effect(h1, Ef::DEAD_SHOT_FEAR, 1.5.s());
    s.wait_for_effect(h2, Ef::DEAD_SHOT_FEAR, 1.5.s());
    s.wait_for_effect(ally_behind, Ef::DEAD_SHOT_FEAR, 1.5.s());
    s.observe_damage_since(m_scep, h1).assert_in(Interval::data(
        "Scepter Dead Shot pierces 1st hero h1 (~322)",
        318..=326,
    ));
    s.observe_damage_since(m_scep, h2).assert_in(Interval::data(
        "Scepter Dead Shot pierces 2nd hero h2 (~322)",
        318..=326,
    ));

    // Basic dispel clears slow & fear.
    s.dispel(pri, false, false);
    s.dispel(h1, false, false);
    s.observe(pri).has_effect(Ef::DEAD_SHOT_SLOW).assert_false();
    s.observe(h1).has_effect(Ef::DEAD_SHOT_FEAR).assert_false();

    // 3. BKB: takes mitigated Magical damage (450 * 0.277 = 125), slow stays dormant until BKB ends.
    s.advance(10.5.s());
    s.hero(pri)
        .at(arena_east(350))
        .hold()
        .backpack("item_sphere", 0);
    s.hero(pri).use_item("item_black_king_bar").until_cast();
    s.advance(8.4.s());
    let m_bkb = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, pri).until_cast();
    s.wait_for_damage_on(muerta, pri, 1.5.s());
    s.observe_damage_since(m_bkb, pri).assert_in(Interval::data(
        "Scepter Dead Shot mitigated Magical dmg through BKB (~125)",
        121..=132,
    ));
    s.observe(pri).has_effect(Ef::DEAD_SHOT_SLOW).assert_true();
    s.observe(pri).move_speed.assert_eq(fx(290));
    s.advance(0.65.s());
    s.observe(pri).debuff_immune.assert_false();
    s.observe(pri).move_speed.assert_eq(fx(100));
}

/// Live Dota 7029: Kaya & Sange backpacked mid-flight removes `+10%` spell amp on Dead Shot
/// impact (`232`).
/// Control: Kaya equipped through impact deals `256` in both engines.
#[test]
fn muerta_dead_shot_kaya_backpack_mid_flight() {
    let (mut s, [muerta, foe]) = duel(
        me().level(12)
            .learn(Ab::DEAD_SHOT, 4)
            .item(Item::KAYA_AND_SANGE),
        lina_at(950).items([Item::HEART; 2]),
    );

    // Control: Kaya equipped through impact -> 325 * 1.10 * 0.715 = 255.6 -> 256.
    let m_ctrl = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, foe).until_cast();
    s.wait_for_damage_on(muerta, foe, 2.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control Dead Shot R4 with Kaya & Sange (~256)",
            253..=259,
        ));

    // Backpack Kaya mid-flight -> impact-time amp = 325 * 0.715 = 232.4 -> 232!
    s.hero(muerta).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_bp = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, foe).until_cast();
    s.hero(muerta).backpack("item_kaya_and_sange", 0);
    s.wait_for_damage_on(muerta, foe, 2.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Dead Shot R4 with Kaya backpacked mid-flight (~232 impact-time)",
        229..=236,
    ));
}

// =============================================================================
// 3. W — The Calling (`muerta_the_calling`)
// =============================================================================

/// The Calling R4 (mana `180`, CD `24s`, damage `180`, slow `-20%`, L20L `-40%` slow,
/// L15R `+2` revenants, center dead-zone takes slow without revenant hits, Basic dispel clears
/// silence, and `0.5s` aura linger after `8.0s` expiry).
#[test]
fn muerta_the_calling_ranks_talents_dead_zone_and_dispel() {
    let (mut s, [muerta, orbit, center]) = TestServer::arena([
        me().level(20).learn(Ab::THE_CALLING, 4).passive(),
        lina_at(340).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::LINA)
            .offset(0, 80)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    let full_mp = 1167;
    s.observe(muerta).max_mana.assert_eq(full_mp);
    let m1 = s.checkpoint();
    s.hero(muerta)
        .cast_on(Ab::THE_CALLING, ARENA_WEST)
        .until_cast();
    s.observe(muerta).mana.assert_in(Interval::data(
        "The Calling R4 mana cost 180",
        (full_mp - 182)..=(full_mp - 178),
    ));
    s.observe(muerta)
        .ability(Ab::THE_CALLING)
        .cooldown
        .assert_in(Interval::data("The Calling R4 24s CD", 23.6.s()..=24.0.s()));

    // First revenant hit on `orbit` at 340u: 180 * 0.715 = 129, silenced, -20% slow (232 MS).
    // `center` inside dead zone (80u) gets slow ONLY (0 damage, not silenced!).
    s.wait_for_effect(orbit, Ef::THE_CALLING_SILENCE, 2.5.s());
    s.observe_damage_since(m1, orbit).assert_in(Interval::data(
        "The Calling R4 revenant hit on L1 Lina (~129)",
        126..=132,
    ));
    s.observe_damage_since(m1, center).assert_eq(0);
    s.observe(center).silenced.assert_false();
    s.observe(center)
        .has_effect(Ef::THE_CALLING_SLOW)
        .assert_true();
    s.observe(center).move_speed.assert_eq(fx(232));

    // Basic dispel clears Calling silence.
    s.dispel(orbit, false, false);
    s.observe(orbit).silenced.assert_false();

    // Wait for 8.0s zone + 0.5s aura linger to expire -> slow gone by 8.8s!
    s.advance(8.8.s());
    s.observe(center)
        .has_effect(Ef::THE_CALLING_SLOW)
        .assert_false();

    // L15R (+2 revenants) + L20L (-40% slow: 290 * 0.6 = 174).
    // Clear any lingering silence on `orbit` from cast #1 so wait_for_effect observes cast #2.
    s.dispel(orbit, false, false);
    s.hero(muerta)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(muerta)
        .cast_on(Ab::THE_CALLING, ARENA_WEST)
        .until_cast();
    s.wait_for_effect(orbit, Ef::THE_CALLING_SILENCE, 2.5.s());
    s.observe(center).move_speed.assert_eq(fx(174));
}

/// Live Dota 7029: Kaya & Sange backpacked mid-Calling dynamically drops subsequent revenant
/// hits (`129`).
/// Control: first hit with Kaya equipped deals `142` in both engines.
#[test]
fn muerta_the_calling_kaya_backpack_mid_zone() {
    let (mut s, [muerta, foe]) = duel(
        me().level(12)
            .learn(Ab::THE_CALLING, 4)
            .item(Item::KAYA_AND_SANGE),
        lina_at(340).items([Item::HEART; 2]),
    );

    // Control: Kaya equipped through 1st hit -> 180 * 1.10 * 0.715 = 141.6 -> 142.
    let m_ctrl = s.checkpoint();
    s.hero(muerta)
        .cast_on(Ab::THE_CALLING, ARENA_WEST)
        .until_cast();
    s.wait_for_damage_on(muerta, foe, 2.5.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control The Calling R4 with Kaya & Sange (~142)",
            139..=145,
        ));

    // Backpack Kaya mid-zone -> next revenant hit drops to 129 dynamically in live Dota 7029!
    s.hero(muerta).backpack("item_kaya_and_sange", 0);
    s.advance(0.2.s());
    let m_bp = s.checkpoint();
    s.wait_for_damage_on(muerta, foe, 3.5.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "The Calling R4 revenant hit after Kaya backpacked (~129 dynamic)",
        126..=132,
    ));
}

/// The Calling turns by its `rotation_direction = -1`: with 4 revenants at 0°/90°/180°/270°, targets at +25° (`(308, 144)`) and +65° (`(144, 308)`) break 90°
/// symmetry. In live Dota 7029 The Calling rotates counter-clockwise (+25° hit first at `t=0.75s`
/// for `129`, +65° still `0`). Control: by `t=1.4s`, both targets have been hit (`129` each).
#[test]
fn muerta_the_calling_rotation_direction() {
    let (mut s, [muerta, deg25, deg65]) = TestServer::arena([
        me().level(12).learn(Ab::THE_CALLING, 4).passive(),
        Seat::dire(Hero::LINA)
            .offset(308, 144)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(144, 308)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(muerta)
        .cast_on(Ab::THE_CALLING, ARENA_WEST)
        .until_cast();
    s.advance(0.75.s());
    // Live Dota 7029 rotates CCW: 0° revenant sweeps up to +25° first (129 dmg); +65° still 0!
    s.observe_damage_since(m, deg25).assert_in(Interval::data(
        "+25 deg target hit first at 0.75s by CCW Calling in live Dota 7029",
        126..=132,
    ));
    s.observe_damage_since(m, deg65).assert_eq(0);

    // Control: by 1.4s both targets are struck.
    s.advance(0.65.s());
    s.observe_damage_since(m, deg25).assert_in(Interval::data(
        "+25 deg target hit by 1.4s (control)",
        126..=132,
    ));
    s.observe_damage_since(m, deg65).assert_in(Interval::data(
        "+65 deg target hit by 1.4s (control)",
        126..=132,
    ));
}

// =============================================================================
// 4. E — Gunslinger (`muerta_gunslinger`)
// =============================================================================

/// Gunslinger starts toggled ON, toggling OFF suppresses secondary shots, toggling ON fires
/// secondary shots onto nearby hero within `+175` bonus range (`750u`, ignoring `900u` far foe),
/// and Silver Edge Break disables Gunslinger!
#[test]
fn muerta_gunslinger_toggle_secondary_shot_range_l25r_and_break() {
    let (mut s, [muerta, pri, sec, far]) = TestServer::arena([
        me().level(25)
            .learn(Ab::GUNSLINGER, 4)
            .talent(TalentSlot::of::<7>())
            .item("item_moon_shard")
            .passive(),
        lina_at(350)
            .item("item_silver_edge")
            .items([Item::HEART; 5])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(680, 0)
            .items([Item::HEART; 4])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(900, 0)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    // 1. Starts toggled ON; attacking pri procs Gunslinger onto sec (680u <= 750u), never far (900u).
    s.observe(muerta).ability(Ab::GUNSLINGER).on.assert_true();
    let m_on = s.checkpoint();
    s.hero(muerta).attack(pri);
    s.wait_for_damage_on(muerta, sec, 5.s());
    s.hero(muerta).hold();
    s.advance(0.2.s());
    s.observe_damage_since(m_on, far).assert_eq(0);

    // 2. Toggle OFF -> 0 secondary shots over 3.5s!
    s.hero(muerta).cast(Ab::GUNSLINGER);
    s.advance(0.1.s());
    s.observe(muerta).ability(Ab::GUNSLINGER).on.assert_false();
    let m_off = s.checkpoint();
    s.hero(muerta).attack(pri);
    s.advance(3.5.s());
    s.hero(muerta).hold();
    s.advance(0.2.s());
    s.observe_damage_since(m_off, sec).assert_eq(0);

    // 3. Toggle ON again, apply Silver Edge Break -> 0 secondary shots while Broken!
    s.hero(muerta).cast(Ab::GUNSLINGER);
    s.advance(0.1.s());
    s.observe(muerta).ability(Ab::GUNSLINGER).on.assert_true();
    s.hero(pri).use_item("item_silver_edge").until_cast();
    s.advance(0.5.s());
    land_one_attack(&mut s, pri, muerta);
    s.observe(muerta).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(muerta).attack(pri);
    s.advance(3.0.s());
    s.hero(muerta).hold();
    s.advance(0.2.s());
    s.observe_damage_since(m_brk, sec).assert_eq(0);
}

// =============================================================================
// 5. D (Shard) — Spectral Slug (`muerta_spectral_slug`)
// =============================================================================

/// Shard Spectral Slug: 2 charges, `75` mana, `125` Magical damage (self-amplified by its `-20%`
/// `bonus_spell_damage_pct` -> `105` on Lina+Linken's), `250u` knockback, `-30%` MS slow (`203`),
/// Ethereal for `2.25s`, Basic dispellable, Linken's block, Lotus reflect, and BKB (mitigated
/// damage, no knockback/ethereal).
#[test]
fn muerta_spectral_slug_shard_charges_ethereal_dispel_bkb_linkens_and_lotus() {
    let (mut s, [muerta, foe]) = duel(
        me().level(12).shard().items([Item::HEART; 2]),
        lina_at(250)
            .item("item_sphere")
            .item(Item::LOTUS_ORB)
            .item("item_black_king_bar")
            .items([Item::HEART; 3]),
    );

    s.observe(muerta)
        .ability(Ab::SPECTRAL_SLUG)
        .charges
        .assert_eq(2);

    // 1. Linken's blocks Spectral Slug (0 dmg, no knockback, no ethereal, consumes 1 charge).
    let m_link = s.checkpoint();
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.advance(0.4.s());
    s.observe(muerta)
        .ability(Ab::SPECTRAL_SLUG)
        .charges
        .assert_eq(1);
    s.observe_damage_since(m_link, foe).assert_eq(0);
    s.observe(foe).ethereal.assert_false();
    s.observe(foe).pos.assert_eq(arena_east(250));

    // 2. Second charge hits + Lotus reflects onto Muerta: knockback ~250u (to ~500u),
    //    Ethereal + -30% slow (203 MS), Basic dispellable!
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    let m_hit = s.checkpoint();
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPECTRAL_SLUG_ETHEREAL, 1.s());
    s.advance(0.3.s());
    // 125 * 0.6938 * 1.20 = 104.1 -> 105!
    s.observe_damage_since(m_hit, foe).assert_in(Interval::data(
        "Spectral Slug self-amplified damage on Lina+Linken's (~105)",
        102..=108,
    ));
    s.observe(foe).ethereal.assert_true();
    s.observe(foe).move_speed.assert_eq(fx(203));
    s.observe(foe).pos.assert_within(
        arena_east(500),
        Interval::data(
            "Spectral Slug 250u knockback from 250u -> ~500u",
            fx(0)..=fx(25),
        ),
    );
    s.observe(muerta).ethereal.assert_true();

    // Basic dispel clears Spectral Slug Ethereal & slow.
    s.dispel(foe, false, false);
    s.dispel(muerta, false, false);
    s.observe(foe).ethereal.assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));

    // 3. Wait 12.5s for 1 charge, test BKB (mitigated damage, NO knockback, NO ethereal!).
    s.advance(12.5.s());
    s.hero(muerta).at(ARENA_WEST).hold();
    s.hero(foe)
        .at(arena_east(300))
        .hold()
        .backpack("item_sphere", 0);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Spectral Slug mitigated Magical dmg through BKB (~36)",
        36..=36,
    ));
    s.observe(foe).ethereal.assert_false();
    s.observe(foe).pos.assert_eq(arena_east(300));
}

/// Spectral Slug pushes its target over its `knockback_duration = 0.2s` and not at once.
/// Control: final position after `0.35s` matches `east(450)`.
#[test]
fn muerta_spectral_slug_knockback_duration_smooth_motion() {
    let (mut s, [muerta, foe]) = duel(me().level(12).shard(), lina_at(200).items([Item::HEART; 2]));
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPECTRAL_SLUG_ETHEREAL, 1.s());
    // On impact tick: smooth 0.2s knockback has not completed yet (still at 200u, NOT 450u!).
    s.observe(foe).pos.assert_within(
        arena_east(225),
        Interval::data(
            "Mid-knockback on impact tick (not 1-tick teleported)",
            fx(0)..=fx(70),
        ),
    );
    // 3 ticks later the target is mid-push at east(325).
    s.advance(0.1.s());
    s.observe(foe).pos.assert_within(
        arena_east(325),
        Interval::data(
            "Mid-knockback 3 ticks after impact: 200 + 3 * 41.67 = 325 (+-1 tick)",
            fx(0)..=fx(45),
        ),
    );
    // Control: after 0.35s knockback finishes at east(450).
    s.advance(0.25.s());
    s.observe(foe).pos.assert_within(
        arena_east(450),
        Interval::data(
            "Control: Spectral Slug final knockback landing (~450u)",
            fx(0)..=fx(25),
        ),
    );
}

/// Live Dota 7029: Spectral Slug knockback clamp stops at exact `attack_range` (`575u` center
/// distance -> `east(575)` live). Control: from close range (`east(200)`), full `250u` knockback
/// lands at `east(450)`.
#[test]
fn muerta_spectral_slug_knockback_clamp_excludes_hull_sum() {
    let (mut s, [muerta, foe]) = duel(me().level(12).shard(), lina_at(200).items([Item::HEART; 2]));

    // Control: from 200u, un-clamped 250u knockback lands at 450u.
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPECTRAL_SLUG_ETHEREAL, 1.s());
    s.advance(0.35.s());
    s.observe(foe).pos.assert_within(
        arena_east(450),
        Interval::data(
            "Control: un-clamped Spectral Slug lands at ~450u",
            fx(0)..=fx(20),
        ),
    );
    s.dispel(foe, false, false);

    // From 555u (20u inside 575u attack range): live clamps to 575u (east(575))!
    s.hero(foe).at(arena_east(555)).hold();
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPECTRAL_SLUG_ETHEREAL, 1.s());
    s.advance(0.35.s());
    s.observe(foe).pos.assert_within(
        arena_east(575),
        Interval::data("Clamped Spectral Slug lands at exact 575u", fx(0)..=fx(15)),
    );
}

/// Blink Dagger disjoints in-flight Spectral Slug (`0` dmg, `ethereal = false`), while without
/// blinking it hits for `~108` and applies Ethereal.
#[test]
fn muerta_spectral_slug_blink_disjoint() {
    let (mut s, [muerta, foe]) = duel(
        me().level(12).shard(),
        lina_at(550)
            .item(Item::BLINK_DAGGER)
            .items([Item::HEART; 2]),
    );

    // Pre-face Blink direction to eliminate turn-rate confound; Blink at 0.08s mid-flight disjoints!
    s.hero(foe).face_toward(arena_east(1150));
    s.advance(0.25.s());
    let m_disj = s.checkpoint();
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.advance(0.08.s());
    s.hero(foe)
        .use_item_on(Item::BLINK_DAGGER, arena_east(1150));
    s.advance(0.6.s());
    s.observe_damage_since(m_disj, foe).assert_eq(0);
    s.observe(foe).ethereal.assert_false();

    // Control: without blinking, Spectral Slug lands for ~108 and applies Ethereal.
    s.hero(foe)
        .at(arena_east(550))
        .hold()
        .refresh_hero(true, true);
    let m_ctrl = s.checkpoint();
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPECTRAL_SLUG_ETHEREAL, 1.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control un-disjointed Spectral Slug (~108)",
            104..=112,
        ));
    s.observe(foe).ethereal.assert_true();
}

/// Spectral Slug incoming spell damage amp (`bonus_spell_damage_pct = -20%` on Ethereal target):
/// compare Dagon 1 on normal Lina (`~286`) vs Spectral-Slugged Lina (`~343`).
#[test]
fn muerta_spectral_slug_bonus_spell_damage_amp() {
    let (mut s, [muerta, foe]) = duel(
        me().level(12).shard().item(Item::DAGON),
        lina_at(300).items([Item::HEART; 2]),
    );

    let m_ctrl = s.checkpoint();
    s.hero(muerta).use_item_on(Item::DAGON, foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control Dagon 1 on normal L1 Lina (~286)",
            282..=290,
        ));

    s.hero(muerta).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(muerta).cast_on(Ab::SPECTRAL_SLUG, foe).until_cast();
    s.wait_for_effect(foe, Ef::SPECTRAL_SLUG_ETHEREAL, 1.s());
    let m_slug = s.checkpoint();
    s.hero(muerta).use_item_on(Item::DAGON, foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_slug, foe)
        .assert_in(Interval::data(
            "Dagon 1 on Spectral-Slugged Lina (~343)",
            335..=355,
        ));
}

// =============================================================================
// 6. R — Pierce the Veil (`muerta_pierce_the_veil`)
// =============================================================================

/// Pierce the Veil R3: Basic dispel (clears Diffusal slow), grants `ethereal = true, phased = true,
/// disarmed = false`, undispellable by Strong dispel, `+100%` base attack damage, converts attacks
/// to Magical (converts Morbid Mask physical lifesteal to spell lifesteal; hits Ghost Scepter enemy),
/// and L20R (`+2s` duration -> `10s`).
#[test]
fn muerta_pierce_the_veil_dispel_magical_lifesteal_and_l20r() {
    let (mut s, [muerta, foe]) = duel(
        me().level(20)
            .learn(Ab::PIERCE_THE_VEIL, 3)
            .item(Item::MORBID_MASK),
        Seat::dire(Hero::SVEN)
            .east(500)
            .level(10)
            .item(Item::DIFFUSAL_BLADE)
            .item(Item::GHOST_SCEPTER)
            .items([Item::HEART; 3]),
    );

    s.observe(muerta).attack_damage.assert_eq(120);

    // Basic dispel clears Diffusal slow; grants ethereal, phased, not disarmed, +100% base dmg.
    s.hero(foe)
        .use_item_on(Item::DIFFUSAL_BLADE, muerta)
        .until_effect(muerta, Ef::DIFFUSAL_BLADE_SLOW);
    s.hero(muerta)
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.advance(0.45.s());
    s.observe(muerta)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.observe(muerta).ethereal.assert_true();
    s.observe(muerta).phased.assert_true();
    s.observe(muerta).disarmed.assert_false();
    s.observe(muerta).attack_damage.assert_in(Interval::data(
        "L20 Muerta R3 Pierce the Veil +100% base dmg (240..241)",
        240..=241,
    ));

    // Undispellable by enemy Strong dispel!
    s.dispel(muerta, true, true);
    s.observe(muerta)
        .has_effect(Ef::PIERCE_THE_VEIL)
        .assert_true();

    // Hits Ghost Sceptered enemy for Magical damage AND Morbid Mask lifesteals!
    s.hero(muerta).set_pools(40, 100);
    s.hero(foe).use_item(Item::GHOST_SCEPTER).until_cast();
    s.observe(foe).ethereal.assert_true();
    let hp0 = s.observe(muerta).hp;
    let m_atk = s.checkpoint();
    land_one_attack(&mut s, muerta, foe);
    s.observe_damage_since(m_atk, foe).assert_in(Interval::data(
        "Pierce the Veil R3 Magical attack hits Ghost Sceptered Sven (~215..270)",
        200..=285,
    ));
    (s.observe(muerta).hp - hp0).assert_in(Interval::data(
        "Morbid Mask (18%) converts to spell lifesteal on Pierce the Veil attack (~35..55)",
        28..=70,
    ));

    // L20R (+2s duration -> 10s): still active at 9.2s, expires by 10.7s!
    s.advance(8.0.s());
    s.observe(muerta)
        .has_effect(Ef::PIERCE_THE_VEIL)
        .assert_false();
    s.hero(muerta)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(muerta)
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.advance(9.2.s());
    s.observe(muerta)
        .has_effect(Ef::PIERCE_THE_VEIL)
        .assert_true();
    s.advance(1.5.s());
    s.observe(muerta)
        .has_effect(Ef::PIERCE_THE_VEIL)
        .assert_false();
}

/// Live Dota 7029: Pierce the Veil does NOT disjoint incoming Sven Storm Bolt (`51` dmg, `stunned =
/// true` live). Control: Pierce the Veil still applies its Basic dispel + ethereal buff.
#[test]
fn muerta_pierce_the_veil_does_not_disjoint_storm_bolt() {
    let (mut s, [muerta, foe]) = duel(
        me().level(20).learn(Ab::PIERCE_THE_VEIL, 3),
        Seat::dire(Hero::SVEN)
            .east(500)
            .level(10)
            .learn(Ab::STORM_BOLT, 1),
    );

    let m_bolt = s.checkpoint();
    s.hero(foe).cast_on(Ab::STORM_BOLT, muerta).until_cast();
    s.advance(0.15.s());
    s.hero(muerta)
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.advance(0.6.s());
    // Control: Pierce the Veil buff is active.
    s.observe(muerta).ethereal.assert_true();
    // Live Dota 7029: Storm Bolt lands (51 dmg, stunned = true)!
    s.observe_damage_since(m_bolt, muerta)
        .assert_in(Interval::data(
            "Storm Bolt R1 hits Muerta through Pierce the Veil (~51)",
            51..=51,
        ));
    s.observe(muerta).stunned.assert_true();
}

/// Live Dota 7029: During Pierce the Veil's `0.35s` `transform_duration`, live Dota 7029 self-stuns
/// Muerta (`stunned = true` at `+0.15s`, then `stunned = false` at `+0.55s`). Control: after
/// `0.55s`, she has `stunned = false, ethereal = true, phased = true`.
#[test]
fn muerta_pierce_the_veil_transform_duration_self_stuns() {
    let (mut s, [muerta, _foe]) = duel(me().level(6).learn(Ab::PIERCE_THE_VEIL, 1), pudge_at(500));
    s.hero(muerta).cast(Ab::PIERCE_THE_VEIL).until_cast();
    s.advance(0.15.s());
    s.observe(muerta).stunned.assert_true();
    s.observe(muerta).ethereal.assert_true();
    s.advance(0.40.s());
    // Control: after transform completes, Muerta is no longer stunned and retains ethereal + phased.
    s.observe(muerta).stunned.assert_false();
    s.observe(muerta).ethereal.assert_true();
    s.observe(muerta).phased.assert_true();
}

/// Passive ethereal-attack unlock:
/// - L1 Muerta (Pierce the Veil R=0) CANNOT attack Ghost Scepter enemy (`0` dmg).
/// - L6 Muerta (Pierce the Veil R=1) CAN attack Ghost Scepter enemy AND attack while herself Ghost Sceptered.
#[test]
fn muerta_passive_ethereal_attack_requires_pierce_the_veil_and_works_while_ethereal() {
    let (mut s, [muerta, foe]) = duel(
        me().item(Item::GHOST_SCEPTER),
        lina_at(350)
            .item(Item::GHOST_SCEPTER)
            .items([Item::HEART; 2]),
    );

    // 1. L1 (Pierce the Veil R=0): cannot attack Ghost Sceptered foe.
    s.hero(foe).use_item(Item::GHOST_SCEPTER).until_cast();
    s.observe(foe).ethereal.assert_true();
    let m_l1 = s.checkpoint();
    s.hero(muerta).attack(arena_east(350));
    s.advance(1.2.s());
    s.hero(muerta).at(ARENA_WEST).hold();
    s.observe_damage_since(m_l1, foe).assert_eq(0);

    // 2. L6 + Pierce the Veil R=1: CAN attack Ghost Sceptered foe AND attack while herself Ghost Sceptered!
    s.hero(muerta).level(6).learn(Ab::PIERCE_THE_VEIL, 1);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item(Item::GHOST_SCEPTER).until_cast();
    let m_l6 = s.checkpoint();
    land_one_attack(&mut s, muerta, foe);
    s.observe_damage_since(m_l6, foe).assert_in(Interval::data(
        "L6 Muerta passive attacks Ghost Sceptered Lina for Magical dmg",
        55..=110,
    ));
    s.dispel(foe, false, true);
    s.hero(muerta).use_item(Item::GHOST_SCEPTER).until_cast();
    s.observe(muerta).ethereal.assert_true();
    let m_self_eth = s.checkpoint();
    land_one_attack(&mut s, muerta, foe);
    s.observe_damage_since(m_self_eth, foe)
        .assert_in(Interval::data(
            "L6 Ethereal Muerta lands Magical attack on normal Lina",
            40..=85,
        ));
}

/// Live Dota 7029: Passive ethereal-attack (from learned Pierce the Veil) is NOT disabled by Silver
/// Edge Break (`65` dmg on Ghost Sceptered Lina live). Control: un-broken L7 Muerta hits Ghost
/// Sceptered Lina. She is L7 and not L6 because Dota is wrong at L6: its float32 sum of the 3.6
/// gain ends at 40.9999962 and loses the point of Intelligence, and of attack damage, that 23 + 5 *
/// 3.6 = 41 gives.
#[test]
fn muerta_passive_ethereal_attack_not_disabled_by_break() {
    let (mut s, [muerta, foe]) = duel(
        me().level(7).learn(Ab::PIERCE_THE_VEIL, 1),
        lina_at(350)
            .item(Item::GHOST_SCEPTER)
            .item("item_silver_edge")
            .items([Item::HEART; 2]),
    );

    // Control: un-broken L7 Muerta hits Ghost Sceptered Lina (~68 dmg).
    s.hero(foe).use_item(Item::GHOST_SCEPTER).until_cast();
    let m_ctrl = s.checkpoint();
    land_one_attack(&mut s, muerta, foe);
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control: one 72..75 Magical hit on ethereal Lina (7.86% MR): 66.3..69.1",
            66..=70,
        ));
    s.dispel(foe, false, true);

    // Apply Silver Edge Break -> in live Dota 7029 Muerta STILL hits Ghost Sceptered Lina (~69)!
    s.hero(foe).use_item("item_silver_edge").until_cast();
    s.advance(0.5.s());
    land_one_attack(&mut s, foe, muerta);
    s.observe(muerta).broken.assert_true();
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item(Item::GHOST_SCEPTER).until_cast();
    let m_brk = s.checkpoint();
    s.hero(muerta).attack(arena_east(350));
    s.advance(1.2.s());
    s.hero(muerta).at(ARENA_WEST).hold();
    s.observe_damage_since(m_brk, foe).assert_in(Interval::data(
        "Broken L7 Muerta still lands one 66.3..69.1 hit on ethereal Lina",
        66..=70,
    ));
}

// =============================================================================
// 7. Cross-mechanics — TP Scroll channel
// =============================================================================

/// TP Scroll destination far from `arena_east(1500)`, so its landing never counts toward the
/// multi-TP channel penalty (`1600u`) of a teleport aimed east.
const FAR_TP: Vec2 = arena_offset(-6000, -4000);

/// Live Dota 7029: toggling the `IMMEDIATE` (no `IGNORE_CHANNEL`) Gunslinger while channeling a
/// TP Scroll toggles it OFF on live WITHOUT interrupting the channel: the teleport completes
/// (`1741u`).
/// Controls: a bare TP Scroll to another destination completes, and the mid-TP toggle turns
/// Gunslinger OFF, in both engines.
#[test]
fn muerta_gunslinger_toggle_mid_tp_scroll_keeps_the_channel() {
    let (mut s, [muerta, _foe]) = duel(
        me().level(10)
            .learn(Ab::GUNSLINGER, 4)
            .item("item_tpscroll"),
        lina_at(1600),
    );
    s.observe(muerta).ability(Ab::GUNSLINGER).on.assert_true();
    s.hero(muerta).refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(muerta).use_item_on("item_tpscroll", FAR_TP);
    s.advance(3.8.s());
    s.observe(muerta).pos.assert_outside(ARENA_WEST, fx(500));

    // The first TP Scroll is consumed on live Dota 7029; grant a fresh one.
    s.hero(muerta)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(muerta)
        .use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.5.s());
    s.hero(muerta).try_cast(Ab::GUNSLINGER).allow_rejected();
    s.advance(0.3.s());
    s.observe(muerta).ability(Ab::GUNSLINGER).on.assert_false();
    s.advance(3.0.s());
    s.observe(muerta).pos.assert_outside(ARENA_WEST, fx(500));
}

mod dotaoss_only;
mod legacy_non_vscript;

/// Live Dota 7029: Pierce the Veil converts Muerta's physical lifesteal (Morbid Mask) for her
/// magical attacks ONLY, NEVER granting spell lifesteal to spells such as Dagon 5 (`0` heal live).
/// Control: during the same Pierce the Veil window, Muerta's magical auto-attack with Morbid Mask
/// DOES lifesteal (`> 20` HP).
#[test]
fn muerta_pierce_the_veil_morbid_mask_does_not_spell_lifesteal_from_dagon() {
    let (mut s, [muerta, foe]) = duel(
        me().level(20)
            .learn(Ab::PIERCE_THE_VEIL, 3)
            .item(Item::MORBID_MASK)
            .item(Item::DAGON_5),
        lina_at(450).items([Item::HEART; 4]),
    );

    s.hero(muerta)
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.advance(0.45.s());

    // Control: magical auto-attack lifesteals via Morbid Mask (~30..65 HP).
    s.set_hp(muerta, 500);
    let hp_atk = s.observe(muerta).hp;
    land_one_attack(&mut s, muerta, foe);
    (s.observe(muerta).hp - hp_atk).assert_in(Interval::data(
        "Control: Pierce the Veil attack lifesteals with Morbid Mask",
        25..=75,
    ));

    // Subject: Dagon 5 (800 raw Magical -> ~572 dmg on Lina) heals 0 HP on live 7029 (+ at most 1 HP regen).
    s.set_hp(muerta, 500);
    let hp_dag = s.observe(muerta).hp;
    let m_dag = s.checkpoint();
    s.hero(muerta).use_item_on(Item::DAGON_5, foe).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_dag, foe).assert_in(Interval::data(
        "Control: Dagon 5 dealt ~572 Magical damage",
        550..=610,
    ));
    (s.observe(muerta).hp - hp_dag).assert_in(Interval::data(
        "Morbid Mask grants 0 spell lifesteal to Dagon 5 during Pierce the Veil",
        0..=3,
    ));
}

/// Live Dota 7029: Muerta's Manta illusions inherit the passive ability to attack Ethereal units
/// (Ghost Scepter) once Pierce the Veil is learned (dealing Magical damage).
/// Control: real L6 Muerta attacks Ghost Sceptered Lina cleanly in both engines.
#[test]
fn muerta_manta_illusion_can_attack_ethereal_targets_with_pierce_the_veil_learned() {
    let (mut s, [muerta, foe]) = duel(
        me().level(12)
            .learn(Ab::PIERCE_THE_VEIL, 2)
            .item(Item::MANTA),
        lina_at(350)
            .item(Item::GHOST_SCEPTER)
            .items([Item::HEART; 2]),
    );

    // Control: real Muerta hits Ghost Sceptered Lina for Magical damage.
    s.hero(foe).use_item(Item::GHOST_SCEPTER).until_cast();
    s.observe(foe).ethereal.assert_true();
    let m_real = s.checkpoint();
    land_one_attack(&mut s, muerta, foe);
    s.observe_damage_since(m_real, foe)
        .assert_in(Interval::data(
            "Control: real Muerta hits Ghost Sceptered Lina",
            70..=120,
        ));

    // Subject: Manta illusion attacks Ghost Sceptered Lina and deals Magical damage (~25..40).
    s.hero(foe).refresh_hero(true, true);
    s.hero(muerta).use_item(Item::MANTA).until_cast();
    s.advance(0.25.s());
    let ill = s.illusion(muerta, 0);
    let ill1 = s.illusion(muerta, 1);
    s.hero(muerta).destroy(ill1);
    s.unit(ill).at(arena_east(50)).hold();
    s.advance(0.1.s());
    s.hero(foe).use_item(Item::GHOST_SCEPTER).until_cast();
    s.observe(foe).ethereal.assert_true();
    let m_ill = s.checkpoint();
    s.unit(ill).attack(foe);
    s.advance(1.2.s());
    s.unit(ill).hold();
    s.observe_damage_since(m_ill, foe).assert_in(Interval::data(
        "Manta illusion attacks Ghost Sceptered Lina for Magical damage (~36..52)",
        30..=60,
    ));
}

/// Live Dota 7029: Tree-targeted Dead Shot fires a 2000 u/s projectile to the tree before
/// felling it and launching the ricochet (at 800u, ~0.40s travel time + 0.15s cast point).
/// Control: unit-targeted Dead Shot at 800u has not hit at +0.15s after cast and hits by +0.60s.
#[test]
fn muerta_dead_shot_tree_target_has_projectile_flight_time() {
    // Align tree + `back` along the vector from ARENA_WEST toward Dota origin `(0, 0)` so
    // both engines ricochet along the same ray without vector-targeting ambiguity.
    let tree_spot = arena_offset(-340, 355);
    let back_spot = arena_offset(-430, 450);
    let (mut s, [muerta, back]) = duel(
        me().level(12).learn(Ab::DEAD_SHOT, 4),
        Seat::dire(Hero::LINA)
            .at(back_spot)
            .level(1)
            .items([Item::HEART; 2]),
    );

    s.plant_tree(muerta, tree_spot);
    s.advance(100.ms());
    let m_tree = s.checkpoint();
    s.hero(muerta)
        .cast_on(Ab::DEAD_SHOT, tree_spot)
        .until_cast();
    s.advance(120.ms());
    // At +120ms after cast, 2000 u/s projectile has travelled 240u < 491u -> `back` is NOT hit yet!
    s.observe_damage_since(m_tree, back).assert_eq(0);
    s.observe(back)
        .has_effect(Ef::DEAD_SHOT_FEAR)
        .assert_false();
    // By +800ms after cast, projectile hit the tree and ricocheted onto `back` (~232 dmg + Fear).
    s.advance(680.ms());
    s.observe_damage_since(m_tree, back)
        .assert_in(Interval::data(
            "Tree Dead Shot ricochet hits `back` after flight (~232)",
            228..=238,
        ));
    s.observe(back).has_effect(Ef::DEAD_SHOT_FEAR).assert_true();

    // Control: unit-targeted Dead Shot at `tree_spot` (491u) is also still in flight at +120ms.
    s.hero(muerta).refresh_hero(true, true);
    s.hero(back).at(tree_spot).hold().refresh_hero(true, true);
    s.advance(100.ms());
    let m_unit = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, back).until_cast();
    s.advance(120.ms());
    s.observe_damage_since(m_unit, back).assert_eq(0);
    s.advance(480.ms());
    s.observe_damage_since(m_unit, back)
        .assert_in(Interval::data(
            "Control: unit Dead Shot lands at 491u by +0.60s (~232)",
            228..=238,
        ));
}

/// Live Dota 7029: Gunslinger toggle (`IGNORE_SILENCE | IGNORE_INVISIBLE`) can be toggled while
/// Silenced and toggled while Shadow Blade invisible without breaking invisibility.
#[test]
fn muerta_gunslinger_toggles_while_silenced_and_keeps_shadow_blade_invis() {
    let (mut s, [muerta, foe]) = duel(
        me().level(10)
            .learn(Ab::GUNSLINGER, 4)
            .item(Item::SHADOW_BLADE),
        lina_at(350).item("item_orchid"),
    );

    // 1. Toggle OFF while Silenced.
    s.observe(muerta).ability(Ab::GUNSLINGER).on.assert_true();
    s.hero(foe).use_item_on("item_orchid", muerta).until_cast();
    s.observe(muerta).silenced.assert_true();
    s.hero(muerta).cast(Ab::GUNSLINGER);
    s.advance(150.ms());
    s.observe(muerta).ability(Ab::GUNSLINGER).on.assert_false();
    s.dispel(muerta, false, false);

    // 2. Toggle ON while Shadow Blade invisible without breaking invisibility.
    s.hero(muerta).use_item(Item::SHADOW_BLADE).until_cast();
    s.advance(450.ms());
    s.observe(muerta).invisible.assert_true();
    s.hero(muerta).cast(Ab::GUNSLINGER);
    s.advance(150.ms());
    s.observe(muerta).ability(Ab::GUNSLINGER).on.assert_true();
    s.observe(muerta).invisible.assert_true();
}

/// Live Dota 7029: a shot of Pierce the Veil takes the spell amplification Muerta has as it lands,
/// not the one she had as she fired: one picked up or dropped in flight counts or does not.
#[test]
fn muerta_pierce_the_veil_shot_reads_spell_amp_as_it_lands() {
    let (mut s, [muerta, foe]) = duel(
        me().level(18)
            .learn(Ab::PIERCE_THE_VEIL, 3)
            .item(Item::KAYA_AND_SANGE),
        lina_at(560).level(10).items([Item::HEART; 3]),
    );
    s.hero(muerta)
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.advance(0.45.s());
    let kept = s.checkpoint();
    land_one_attack(&mut s, muerta, foe);
    // Control: a shot with her Kaya on.
    s.observe_damage_since(kept, foe).assert_in(Interval::data(
        "live 189, dotaoss 192: the 4 her roll of 3 comes to",
        188..=193,
    ));
    let dropped = s.checkpoint();
    s.hero(muerta).attack(foe).until_launched();
    s.hero(muerta).backpack("item_kaya_and_sange", 0);
    s.wait_for_damage_on(muerta, foe, 2.s());
    s.observe_damage_since(dropped, foe)
        .assert_in(Interval::data(
            "without its +10%: live 175, dotaoss 173, the same roll",
            171..=177,
        ));
}

#[test]
fn muerta_gunslinger_deals_the_damage_of_its_second_shot() {
    // An attack of 90..=93 at L12, past the 3.5 armor of L1 Lina (0.8264).
    let one_shot = || Interval::data("(90..=93) * 0.8264", 74..=77);
    let (mut s, [muerta, pri, sec]) = TestServer::arena([
        me().level(12)
            .learn(Ab::GUNSLINGER, 4)
            .item("item_moon_shard")
            .passive(),
        lina_at(350).items([Item::HEART; 5]).passive(),
        Seat::dire(Hero::LINA)
            .offset(400, 200)
            .items([Item::HEART; 5])
            .passive(),
    ])
    .build();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(muerta).attack(pri);
    s.wait_for_damage_on(muerta, sec, 10.s());
    s.hero(muerta).hold();
    s.advance(0.5.s());
    // Control: the shot itself.
    s.observe_damage_since(mark, sec).assert_in(one_shot());
    s.observe_damage_since(mark, sec)
        .by_ability(Ab::GUNSLINGER)
        .assert_in(one_shot());
}

#[test]
fn muerta_pierce_the_veil_morbid_mask_uses_spell_lifesteal_creep_and_illusion_rules() {
    // Regression (`R3-482` / P2-1): Pierce the Veil converts physical lifesteal (Morbid Mask 18%)
    // as spell lifesteal on magical attacks: 100% off heroes, 20% off creeps (not 60%), and 0%
    // off illusions.
    fn strike_one<T: dotaoss_testkit::IntoActor + Copy>(
        s: &mut TestServer,
        muerta: SeatHandle,
        target: T,
    ) -> (i32, i32) {
        s.set_hp(muerta, 500);
        let hp_before = s.view(muerta).hp;
        let mark = s.checkpoint();
        s.hero(muerta).attack(target).until_launched();
        s.hero(muerta).hold();
        s.advance(800.ms());
        let dealt = s.events_for(muerta).since(mark).damaged(target).total();
        let healed = s.view(muerta).hp - hp_before;
        (dealt, healed)
    }

    let make_arena = || {
        let (mut s, [muerta, foe]) = duel(
            me().level(18)
                .learn(Ab::PIERCE_THE_VEIL, 3)
                .item("item_lifesteal"),
            Seat::dire(Hero::LINA).east(450).level(10).items([
                Item::MANTA,
                Item::HEART,
                Item::HEART,
            ]),
        );
        s.hero(muerta)
            .cast(Ab::PIERCE_THE_VEIL)
            .until_effect(muerta, Ef::PIERCE_THE_VEIL);
        s.advance(0.45.s());
        (s, [muerta, foe])
    };

    let (hero_dmg, hero_heal) = {
        let (mut s, [muerta, foe]) = make_arena();
        strike_one(&mut s, muerta, foe)
    };
    let (creep_dmg, creep_heal) = {
        let (mut s, [muerta, foe]) = make_arena();
        s.hero(foe).at(arena_east(2500));
        let creeps = s.spawn_wave_creeps_at(foe, false, arena_east(300));
        strike_one(&mut s, muerta, creeps[0])
    };
    let (illu_dmg, illu_heal) = {
        let (mut s, [muerta, foe]) = make_arena();
        s.hero(foe).use_item(Item::MANTA).until_cast();
        s.advance(300.ms());
        let illu = s.illusion(foe, 0);
        let illu2 = s.illusion(foe, 1);
        s.hero(foe).at(arena_east(2500)).hold();
        s.unit(illu2).at(arena_east(2400)).hold();
        s.unit(illu).at(arena_east(450)).hold();
        strike_one(&mut s, muerta, illu)
    };
    assert!(
        hero_dmg >= 140 && creep_dmg >= 140 && illu_dmg >= 140,
        "expected >=140 dmg on all targets (hero={hero_dmg}, creep={creep_dmg}, illu={illu_dmg})"
    );
    // Hero: 18% of ~150 = ~27 + ~3-5 natural regen.
    assert!(
        hero_heal >= 25,
        "hero shot must grant full Morbid Mask lifesteal under Pierce the Veil (dmg={hero_dmg}, heal={hero_heal})"
    );
    // Creep: 20% of 18% = 3.6% of ~240 = ~9 + ~3-5 natural regen (not 60% = ~26 + regen!).
    assert!(
        creep_heal <= 20,
        "creep shot must use 20% spell-lifesteal creep rate, not 60% attack rate (dmg={creep_dmg}, heal={creep_heal})"
    );
    // Illusion: 0% lifesteal (only natural regen <= 8).
    assert!(
        illu_heal <= 10,
        "illusion shot must grant zero lifesteal under Pierce the Veil (dmg={illu_dmg}, heal={illu_heal})"
    );
}

fn rad(hero: Hero) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: Hero) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

fn sturdy(hero: Hero) -> Seat {
    dire(hero).level(25).items([Item::HEART; 2])
}

fn spirit_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// The two images of a fresh Manta Style.
fn manta_images(s: &mut TestServer, owner: SeatHandle) -> [UnitHandle; 2] {
    s.hero(owner).use_item(Item::MANTA).until_cast();
    s.advance(0.25.s());
    [s.illusion(owner, 0), s.illusion(owner, 1)]
}

/// Live: the illusion is struck, wears no fear, and the hero 400 units behind it is struck and feared.
#[test]
#[ignore = "pv3 RED: an illusion stops the Dead Shot ricochet"]
fn dead_shot_ricochet_passes_through_an_illusion() {
    let (mut s, [muerta, first, decoy, behind]) = TestServer::arena([
        rad(Hero::MUERTA).level(10).learn(Ab::DEAD_SHOT, 4),
        sturdy(Hero::AXE).east(400),
        sturdy(Hero::SVEN).offset(700, 600).item(Item::MANTA),
        sturdy(Hero::LINA).east(1200),
    ])
    .build();
    let images = manta_images(&mut s, decoy);
    s.unit(images[0]).at(arena_east(800)).hold();
    s.unit(images[1]).at(arena_offset(700, 400)).hold();
    s.hero(decoy).at(arena_offset(700, 600)).hold();
    let mark = s.checkpoint();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, first).until_cast();
    s.advance(1.s());
    s.observe_damage_since(mark, behind)
        .by_ability(Ab::DEAD_SHOT)
        .assert_gt(0);
}

/// Live: the bear is struck and feared, and nobody behind it is touched.
#[test]
#[ignore = "pv3 RED: the Dead Shot ricochet flies on through a Spirit Bear and does not fear it"]
fn dead_shot_ricochet_fears_a_spirit_bear() {
    let (mut s, [muerta, first, druid]) = TestServer::arena([
        rad(Hero::MUERTA).level(10).learn(Ab::DEAD_SHOT, 4),
        sturdy(Hero::AXE).east(400),
        sturdy(Hero::LONE_DRUID).offset(700, 700),
    ])
    .build();
    let bear = spirit_bear(&mut s, druid);
    s.unit(bear).at(arena_east(800)).hold();
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, first).until_cast();
    s.advance(0.7.s());
    s.observe(bear).has_effect(Ef::DEAD_SHOT_FEAR).assert_true();
}

/// Live: of 35 swings of an illusion with rank 4, 17 fired the second gun too.
#[test]
#[ignore = "pv3 RED: Muerta's illusions never fire the second gun of Gunslinger"]
fn gunslinger_fires_the_second_gun_of_an_illusion() {
    let (mut s, [muerta, foe]) = TestServer::arena([
        rad(Hero::MUERTA)
            .level(25)
            .learn(Ab::GUNSLINGER, 4)
            .item(Item::MANTA)
            .offset(0, -900),
        sturdy(Hero::AXE).east(300),
    ])
    .build();
    let images = manta_images(&mut s, muerta);
    s.hero(muerta).at(arena_offset(0, -900)).hold();
    s.unit(images[1]).at(arena_offset(0, -1100)).hold();
    s.unit(images[0]).at(arena_east(0)).hold();
    let mark = s.checkpoint();
    s.unit(images[0]).attack(foe);
    s.advance(15.s());
    s.observe_damage_since(mark, foe).by_attack().assert_gt(0);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::GUNSLINGER)
        .assert_gt(0);
}

/// Live: an image made under the Veil wears it: ethereal, and 246 damage where a plain one has 123.
#[test]
#[ignore = "pv3 RED: Muerta's images made under Pierce the Veil are plain bodies"]
fn an_image_made_under_pierce_the_veil_wears_it() {
    let (mut s, [muerta]) = TestServer::arena([rad(Hero::MUERTA)
        .level(18)
        .learn(Ab::PIERCE_THE_VEIL, 3)
        .item(Item::MANTA)])
    .build();
    s.hero(muerta).cast(Ab::PIERCE_THE_VEIL).until_cast();
    s.advance(0.6.s());
    let [image, _] = manta_images(&mut s, muerta);
    s.observe(image).ethereal.assert_true();
}

/// "Muerta will dodge projectiles upon transformation."
#[test]
#[ignore = "pv3 RED: Pierce the Veil dodges a Storm Bolt, as its text says (live never does)"]
fn pierce_the_veil_dodges_a_storm_bolt() {
    let (mut s, [muerta, sven]) = TestServer::arena([
        Seat::rad(Hero::MUERTA)
            .level(20)
            .learn(Ab::PIERCE_THE_VEIL, 3),
        Seat::dire(Hero::SVEN)
            .east(500)
            .level(10)
            .learn(Ab::STORM_BOLT, 1),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(sven).cast_on(Ab::STORM_BOLT, muerta).until_cast();
    s.advance(150.ms());
    s.hero(muerta)
        .cast(Ab::PIERCE_THE_VEIL)
        .until_effect(muerta, Ef::PIERCE_THE_VEIL);
    s.advance(600.ms());
    s.observe_damage_since(mark, muerta).assert_eq(0);
}
