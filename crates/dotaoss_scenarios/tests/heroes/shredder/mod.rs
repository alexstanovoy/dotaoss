//! Timbersaw (`npc_dota_hero_shredder`, Dota 7.42a build 7029) black-box causal E2E tests.
//!
//! Every test uses the oracle-clean `observe()` API with a single `TestServer`
//! and is cross-verified against live Dota 2 (`install-742a-7029`) via
//! `tools/vscript_oracle.py`.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, StatusFlags,
    TalentSlot, Team, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{
    against_bear, against_half_dead_pudge, armor_near, assert_dealt, mark_at,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn me() -> Seat {
    Seat::rad(Hero::SHREDDER).at(ARENA_WEST)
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
// 1. Base Stats (Levels 1..30), Attack Range, L10L Talent & Innate Exposure Therapy
// =============================================================================

/// Timbersaw L1 stats (`STR 23 + 3.6`, `AGI 13 + 1.8`, `INT 24 + 2.7`,
/// `max_hp = 660`, `max_mana = 363`, `armor = 13/6`, `dmg = 48..52` avg `50`,
/// `MS = 280`, melee `attack_range = 150`), growth across all levels 2..30,
/// and L10L (`+1.5` mana regen) stat talent.
#[test]
fn shredder_base_stats_every_level_1_to_30_attack_range_and_l10l_mana_regen() {
    let (mut s, [ts, foe]) = duel(me(), lina_at(260).items([Item::HEART; 2]));

    s.observe(ts).max_hp.assert_eq(660);
    s.observe(ts).max_mana.assert_eq(363);
    s.observe(ts)
        .armor
        .assert_ratio(13, 6, "L1 Timbersaw armor 0 + 13/6");
    s.observe(ts).attack_damage.assert_eq(50);
    s.observe(ts).move_speed.assert_eq(fx(280));
    s.observe(ts).ability(Ab::WHIRLING_DEATH).level.assert_eq(0);

    // Melee range 150 (+48 hulls = 198): at 260u Timbersaw walks; at 175u attacks without moving.
    land_one_attack(&mut s, ts, foe);
    s.observe(ts).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(ts).at(ARENA_WEST).hold();
    s.hero(foe).at(arena_east(175)).hold();
    land_one_attack(&mut s, ts, foe);
    s.observe(ts).pos.assert_eq(ARENA_WEST);

    // Exact stat growth across levels 2..=30.
    for lvl in 2..=30u8 {
        let d = i32::from(lvl - 1);
        let str_i = 23 + (36 * d) / 10;
        let int_i = 24 + (27 * d) / 10;
        let agi_tenths = 130 + 18 * d;
        s.hero(ts).level(lvl);
        if (36 * d) % 10 != 0 && lvl != 26 && lvl != 30 {
            s.observe(ts).max_hp.assert_eq(200 + 20 * str_i);
            s.observe(ts).attack_damage.assert_eq(27 + str_i);
        }
        if (27 * d) % 10 != 0 {
            s.observe(ts).max_mana.assert_eq(75 + 12 * int_i);
        }
        let lo = Fixed::from_ratio(agi_tenths, 60) - Fixed { raw: 8 };
        let hi = Fixed::from_ratio(agi_tenths, 60) + Fixed { raw: 8 };
        s.observe(ts).armor.assert_in(Interval::data(
            "Timbersaw AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }

    // L10L (+1.5 mana regen): measure 10s mana recovery at L30 before vs after talent.
    s.hero(ts).set_pools(100, 10);
    s.advance(10.s());
    s.observe(ts).mana.assert_in(Interval::data(
        "L30 mana after 10s without L10L (~186)",
        180..=192,
    ));

    s.hero(ts).talent(TalentSlot::of::<0>()).set_pools(100, 10);
    s.advance(10.s());
    s.observe(ts).mana.assert_in(Interval::data(
        "L30 mana after 10s with L10L +1.5 mp/s (~201)",
        195..=207,
    ));
}

/// Live Dota 7029 RED: Timbersaw's innate `shredder_exposure_therapy` is exposed at `level == 1`
/// at L1 in live Dota 7029; `dotaoss` omits the hidden innate from the snapshot (`level == 0`).
/// Control: `shredder_whirling_death` is `level == 0` in both engines.
///
/// Note: Exposure Therapy's `tree_cut` mana/HP restore cannot be cross-verified in
/// `vscript_oracle` because `CreateUnitByName` spawns Timbersaw as a non-selected hero owned by a
/// Wisp bot (`tree_cut` restores 0 on both planted and real map trees in `vscript_oracle`).
#[test]
fn shredder_exposure_therapy_innate_exposed_at_level_one() {
    let (s, [ts, _foe]) = duel(me(), lina_at(500));
    s.observe(ts).ability(Ab::WHIRLING_DEATH).level.assert_eq(0);
    s.observe(ts)
        .ability(Ab::EXPOSURE_THERAPY)
        .level
        .assert_eq(1);
}

// =============================================================================
// 2. Q — Whirling Death (`shredder_whirling_death`)
// =============================================================================

/// Whirling Death rank sweep 1–4 (mana `100`, CD `7.5/7/6.5/6s`, Pure damage `60/120/180/240`,
/// tree bonus `7/14/21/28` per tree, AoE `325u` boundary), Universal hero debuff, L25R (`+65`
/// tree dmg -> `240 + 2*93 = 426`), Basic dispel (Lotus Orb), and silence / no-mana guards.
#[test]
fn shredder_whirling_death_ranks_trees_l25r_dispel_and_guards() {
    let (mut s, [ts, str_foe, univ_foe, far_foe]) = TestServer::arena([
        me().level(25).passive(),
        pudge_at(200)
            .level(10)
            .item(Item::LOTUS_ORB)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::SNAPFIRE)
            .offset(0, 200)
            .level(10)
            .items([Item::HEART; 2])
            .passive(),
        lina_at(390)
            .item("item_orchid")
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    let full_mp = 1131;
    s.observe(ts).max_mana.assert_eq(full_mp);
    s.observe(str_foe).max_hp.assert_eq(2840);
    let ranks: &[(f64, i32, bool)] = &[
        (7.5, 60, false),
        (7.0, 120, false),
        (6.5, 180, false),
        (6.0, 296, true),
    ];
    for &(cd_s, expected_dmg, with_trees) in ranks {
        s.hero(ts)
            .learn(Ab::WHIRLING_DEATH, 1)
            .refresh_hero(true, true);
        s.dispel(str_foe, false, false);
        s.dispel(univ_foe, false, false);
        s.hero(str_foe).refresh_hero(true, true);
        s.hero(univ_foe).refresh_hero(true, true);
        if with_trees {
            s.plant_tree(ts, arena_east(100));
            s.plant_tree(ts, arena_east(-100));
            s.advance(0.1.s());
        }
        let m = s.checkpoint();
        s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
        s.advance(0.1.s());
        // Exposure Therapy gives `2 * (4 + 0.5 * 25) = 33` mana back for the felled trees, after
        // the cost is paid.
        let restored = if with_trees { 33 } else { 0 };
        s.observe(ts).mana.assert_in(Interval::data(
            "Whirling Death 100 mana cost",
            (full_mp - 102)..=(full_mp - 98 + restored),
        ));
        s.observe(ts)
            .ability(Ab::WHIRLING_DEATH)
            .cooldown
            .assert_in(Interval::data(
                "Whirling Death rank CD",
                (cd_s - 0.3).s()..=cd_s.s(),
            ));
        s.observe_damage_since(m, str_foe).assert_in(Interval::data(
            "Whirling Death Pure dmg on Pudge",
            (expected_dmg - 2)..=(expected_dmg + 2),
        ));
        s.observe_damage_since(m, univ_foe)
            .assert_in(Interval::data(
                "Whirling Death Pure dmg on Snapfire",
                (expected_dmg - 2)..=(expected_dmg + 2),
            ));
        // Outside 325 + 24 = 349u: `far_foe` at 390u takes 0 damage!
        s.observe_damage_since(m, far_foe).assert_eq(0);
    }

    s.observe(str_foe)
        .has_effect(Ef::WHIRLING_DEATH_DEBUFF)
        .assert_true();
    s.observe(univ_foe)
        .has_effect(Ef::WHIRLING_DEATH_DEBUFF)
        .assert_true();

    // Basic dispel via Lotus Orb removes Whirling Death debuff & restores exact max_hp (2840).
    s.hero(str_foe)
        .use_item_on(Item::LOTUS_ORB, str_foe)
        .until_cast();
    s.advance(0.1.s());
    s.observe(str_foe)
        .has_effect(Ef::WHIRLING_DEATH_DEBUFF)
        .assert_false();
    s.observe(str_foe).max_hp.assert_eq(2840);

    // L25R (+65 tree dmg -> 240 + 2*93 = 426 Pure!).
    s.hero(ts)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.dispel(univ_foe, false, false);
    s.plant_tree(ts, arena_east(100));
    s.plant_tree(ts, arena_east(-100));
    s.advance(0.1.s());
    let m_tal = s.checkpoint();
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    s.advance(0.1.s());
    s.observe_damage_since(m_tal, str_foe)
        .assert_in(Interval::data(
            "L25R Whirling Death with 2 trees = 240 + 2*93 = 426 Pure",
            424..=428,
        ));

    // Silence & no-mana guards.
    s.hero(ts).refresh_hero(true, true);
    s.hero(far_foe).use_item_on("item_orchid", ts).until_cast();
    s.observe(ts).silenced.assert_true();
    s.hero(ts).try_cast(Ab::WHIRLING_DEATH).allow_rejected();
    s.advance(0.3.s());
    s.observe(ts)
        .ability(Ab::WHIRLING_DEATH)
        .cooldown
        .assert_eq(0.s());
    s.dispel(ts, false, false);

    s.hero(ts).set_pools(100, 0);
    s.hero(ts).try_cast(Ab::WHIRLING_DEATH).allow_rejected();
    s.advance(0.3.s());
    s.observe(ts)
        .ability(Ab::WHIRLING_DEATH)
        .cooldown
        .assert_eq(0.s());
}

/// Live Dota 7029: Whirling Death subtracts fractional primary stat before flooring remaining
/// STR (`132 - 17.16 = 114.84 -> 114 STR -> 2480 max_hp` at `-13%`, and `132 - 19.8 = 112.2 -> 112
/// STR -> 2440 max_hp` with L15R `-15%`).
/// Control: baseline Pudge has `2840` max HP in both engines.
#[test]
fn shredder_whirling_death_fractional_stat_loss_rounding_and_l15r() {
    let (mut s, [ts, str_foe]) = duel(
        me().level(15).learn(Ab::WHIRLING_DEATH, 4),
        pudge_at(200).level(10).items([Item::HEART; 2]),
    );

    // Control: baseline L10 Pudge + 2 Hearts = 132 STR -> 2840 max_hp in both engines.
    s.observe(str_foe).max_hp.assert_eq(2840);

    // Base -13% STR: 132 - 17.16 = 114.84 -> 114 STR -> 2480 max_hp.
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    s.advance(0.1.s());
    s.observe(str_foe).max_hp.assert_eq(2480);

    // L15R (-15% STR): 132 - 19.8 = 112.2 -> 112 STR -> 2440 max_hp.
    s.dispel(str_foe, false, false);
    s.hero(ts)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    s.advance(0.1.s());
    s.observe(str_foe).max_hp.assert_eq(2440);
}

// =============================================================================
// 3. W — Timber Chain (`shredder_timber_chain`)
// =============================================================================

/// Timber Chain rank sweep 1–4 (mana `60/70/80/90`, CD `4s`, Pure damage `45/105/165/225`,
/// range `750/900/1050/1200`), L25L (`+75%` range/speed -> reaches `1600u` tree), pull-path
/// `225u` radius hit vs off-axis miss, Root disables cast, and Stun interrupts active pull.
#[test]
fn shredder_timber_chain_ranks_l25l_root_and_stun_interrupt() {
    let (mut s, [ts, foe, off_axis, stunner]) = TestServer::arena([
        me().level(25).passive(),
        pudge_at(350)
            .level(15)
            .item("item_rod_of_atos")
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(350, -275)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::SVEN)
            .offset(260, 45)
            .item("item_abyssal_blade")
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    let full_mp = 1131;
    let ranks: &[(i32, i32, i32)] = &[
        (60, 700, 45),
        (70, 850, 105),
        (80, 1000, 165),
        (90, 1150, 225),
    ];
    for &(mana_cost, tree_dx, dmg) in ranks {
        s.hero(ts)
            .at(ARENA_WEST)
            .hold()
            .learn(Ab::TIMBER_CHAIN, 1)
            .refresh_hero(true, true);
        let tree_pos = arena_east(tree_dx);
        s.plant_tree(ts, tree_pos);
        s.advance(0.1.s());
        let m = s.checkpoint();
        s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree_pos).until_cast();
        s.observe(ts).mana.assert_in(Interval::data(
            "Timber Chain mana cost",
            (full_mp - mana_cost - 2)..=(full_mp - mana_cost + 2),
        ));
        s.observe(ts)
            .ability(Ab::TIMBER_CHAIN)
            .cooldown
            .assert_in(Interval::data("Timber Chain 4s CD", 3.6.s()..=4.0.s()));
        s.advance(1.2.s());
        // Pull reaches near the planted tree (exact 112u standoff vs 0u is pinned in dedicated RED below).
        s.observe(ts)
            .pos
            .assert_outside(ARENA_WEST, fx(tree_dx - 150));
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Timber Chain Pure damage on pull path",
            (dmg - 2)..=(dmg + 2),
        ));
        // `off_axis` at dy=-275 (> 225 + 24 = 249) takes 0 damage!
        s.observe_damage_since(m, off_axis).assert_eq(0);
    }

    // Instant Abyssal Blade stun interrupts an active pull mid-flight (plant off the y=0 line so L25L isn't blocked!).
    s.hero(ts).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(stunner).face_toward(ARENA_WEST);
    let tree_int = arena_offset(1100, 180);
    s.plant_tree(ts, tree_int);
    s.advance(0.25.s());
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree_int).until_cast();
    s.wait_for_effect(ts, Ef::TIMBER_CHAIN, 0.8.s());
    s.hero(stunner)
        .use_item_on("item_abyssal_blade", ts)
        .until_cast();
    s.advance(0.1.s());
    s.observe(ts).stunned.assert_true();
    s.observe(ts).has_effect(Ef::TIMBER_CHAIN).assert_false();
    s.advance(1.0.s());
    s.observe(ts).pos.assert_outside(tree_int, fx(200));

    // L25L (+75% range -> 2100): latches planted tree at 1600u (beyond base 1200u)!
    s.wait_for_status_end(ts, StatusFlags::STUNNED, 2.s());
    s.hero(ts)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    let far_tree = arena_east(1600);
    s.plant_tree(ts, far_tree);
    s.advance(0.1.s());
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, far_tree).until_cast();
    s.advance(1.0.s());
    s.observe(ts).pos.assert_outside(ARENA_WEST, fx(1400));

    // Root disables Timber Chain (Rod of Atos).
    s.hero(ts).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).use_item_on("item_rod_of_atos", ts).until_cast();
    s.wait_for_status(ts, StatusFlags::ROOTED, 1.s());
    s.hero(ts)
        .try_cast_on(Ab::TIMBER_CHAIN, arena_east(600))
        .allow_rejected();
    s.advance(0.4.s());
    s.observe(ts)
        .ability(Ab::TIMBER_CHAIN)
        .cooldown
        .assert_eq(0.s());
}

/// Live Dota 7029: Timber Chain stops `112u` in front of the latched tree center
/// (`east(700 - 112) = east(588)` live).
/// Control: pull deals exact `225` Pure damage to `foe` at `east(350)` in both engines.
#[test]
fn shredder_timber_chain_landing_standoff_112u_before_tree() {
    let (mut s, [ts, foe]) = duel(
        me().level(7).learn(Ab::TIMBER_CHAIN, 4),
        lina_at(350).items([Item::HEART; 2]),
    );
    let tree_pos = arena_east(700);
    s.plant_tree(ts, tree_pos);
    s.advance(0.1.s());
    let m = s.checkpoint();
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree_pos).until_cast();
    s.advance(1.0.s());
    // Control: Timber Chain R4 hits foe for 225 Pure in both engines.
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Control Timber Chain R4 Pure damage (225)",
        223..=227,
    ));
    // Live Dota 7029 stops at east(588) (112u short of tree).
    s.observe(ts).pos.assert_within(
        arena_east(588),
        Interval::data(
            "Timber Chain stops 112u short of tree in live Dota 7029",
            fx(0)..=fx(20),
        ),
    );
}

/// Live Dota 7029: Kaya & Sange backpacked mid-Timber Chain dynamically drops pull damage to
/// `225` Pure.
/// Control: Kaya equipped throughout pull deals `248` Pure in both engines.
#[test]
fn shredder_timber_chain_kaya_backpack_mid_flight() {
    let (mut s, [ts, foe]) = duel(
        me().level(12)
            .learn(Ab::TIMBER_CHAIN, 4)
            .item(Item::KAYA_AND_SANGE),
        lina_at(900).items([Item::HEART; 2]),
    );

    let tree1 = arena_east(1100);
    s.plant_tree(ts, tree1);
    s.advance(0.1.s());
    let m_ctrl = s.checkpoint();
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree1).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control Timber Chain R4 with Kaya & Sange (~248 Pure)",
            245..=251,
        ));

    s.hero(ts).at(ARENA_WEST).hold().refresh_hero(true, true);
    let tree2 = arena_east(1100);
    s.plant_tree(ts, tree2);
    s.advance(0.1.s());
    let m_bp = s.checkpoint();
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree2).until_cast();
    s.hero(ts).backpack("item_kaya_and_sange", 0);
    s.advance(1.2.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Timber Chain R4 with Kaya backpacked mid-flight (225 dynamic vs 248 snapshotted)",
        223..=227,
    ));
}

#[test]
fn shredder_timber_chain_preserves_tp_channel_and_allows_whirling_death() {
    let (mut s, [ts, foe]) = duel(
        me().level(12)
            .skills(&[(Ab::TIMBER_CHAIN, 4), (Ab::WHIRLING_DEATH, 4)])
            .item("item_tpscroll"),
        lina_at(500).items([Item::HEART; 2]),
    );

    // 1. A TP Scroll started while the chain extends completes after the chain latches and pulls.
    s.hero(ts).refresh_hero(true, true);
    let tree1 = arena_east(1100);
    s.plant_tree(ts, tree1);
    s.advance(100.ms());
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree1).until_cast();
    s.hero(ts).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(dotaoss_proto::Team::Radiant),
    );
    s.wait_until(
        1.s(),
        "Timber Chain begins pulling during TP channel",
        |s| s.view(ts).forced.is_some(),
    );
    s.advance(3.5.s());
    s.observe(ts).pos.assert_outside(tree1, fx(1000));

    // 2. Whirling Death can still be cast during an active Timber Chain pull.
    s.hero(ts).at(ARENA_WEST).hold().refresh_hero(true, true);
    let tree2 = arena_east(1100);
    s.plant_tree(ts, tree2);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree2).until_cast();
    s.wait_until(1.s(), "Timber Chain pulls past enemy", |s| {
        s.view(ts).forced.is_some() && s.view(ts).pos.x >= arena_east(300).x
    });
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::WHIRLING_DEATH)
        .assert_in(Interval::data("Whirling Death hits during pull", 150..=300));
}

// =============================================================================
// 4. E — Reactive Armor (`shredder_reactive_armor`) & Scepter Bomb
// =============================================================================

/// Reactive Armor passive:
/// - Passive without Scepter (cannot be cast).
/// - R4: `4` stacks per hero hit (`+2.8` armor), `1` stack per Dire lane creep hit (`+0.7` armor),
///   undispellable by enemy Basic dispel.
/// - L10R (`+0.25` regen/stack) & L15L (`+1` stack/hero hit -> `5` stacks = `+3.5` armor).
/// - Silver Edge Break prevents gaining NEW Reactive Armor stacks.
#[test]
fn shredder_reactive_armor_stacks_creeps_dispel_l15l_and_break() {
    let (mut s, [ts, axe, breaker]) = TestServer::arena([
        me().level(15)
            .learn(Ab::REACTIVE_ARMOR, 4)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::AXE).east(150).level(15).passive(),
        Seat::dire(Hero::LINA)
            .offset(0, 200)
            .item("item_silver_edge")
            .passive(),
    ])
    .build();

    let base_armor = Fixed::from_ratio(382, 60);
    s.observe(ts).armor.assert_in(Interval::data(
        "L15 Timbersaw base armor ~6.37",
        (base_armor - Fixed { raw: 8 })..=(base_armor + Fixed { raw: 8 }),
    ));

    // Without Scepter, Reactive Armor is passive (cannot be cast).
    s.hero(ts).try_cast(Ab::REACTIVE_ARMOR).allow_rejected();
    s.advance(0.2.s());
    s.observe(ts)
        .has_effect(Ef::REACTIVE_ARMOR_BOMB)
        .assert_false();

    // 1 hero hit -> 4 stacks (+2.8 armor -> ~9.17).
    land_one_attack(&mut s, axe, ts);
    s.observe(ts)
        .has_effect(Ef::REACTIVE_ARMOR_STACK)
        .assert_true();
    let after_hero = base_armor + Fixed::from_ratio(28, 10);
    s.observe(ts).armor.assert_in(Interval::data(
        "R4 Reactive Armor 4 stacks (+2.8 armor -> ~9.17)",
        (after_hero - Fixed::from_ratio(1, 5))..=(after_hero + Fixed::from_ratio(1, 5)),
    ));

    // Enemy Basic dispel does NOT remove Reactive Armor stacks (`Dispel::No`).
    s.dispel(ts, false, true);
    s.observe(ts)
        .has_effect(Ef::REACTIVE_ARMOR_STACK)
        .assert_true();

    // Wait 16.5s for stacks to expire, then verify 1 Dire melee creep hit grants 1 stack (+0.7 armor)!
    s.advance(16.5.s());
    s.observe(ts)
        .has_effect(Ef::REACTIVE_ARMOR_STACK)
        .assert_false();
    let creep = s.spawn_demo_melee_creep(ts, Team::Dire, arena_offset(-120, 0));
    s.advance(0.1.s());
    s.unit(creep).attack(ts);
    s.wait_for_effect(ts, Ef::REACTIVE_ARMOR_STACK, 3.s());
    s.unit(creep).stop().hold();
    s.advance(0.1.s());
    let after_creep = base_armor + Fixed::from_ratio(7, 10);
    s.observe(ts).armor.assert_in(Interval::data(
        "Dire creep hit grants 1 Reactive Armor stack (+0.7 armor -> ~7.07)",
        (after_creep - Fixed::from_ratio(1, 5))..=(after_creep + Fixed::from_ratio(1, 5)),
    ));
    s.unit(creep).at(arena_east(1200)).hold();

    // Wait stacks out, learn L15L (+1 stack/hero hit -> 5 stacks = +3.5 armor) + L10R.
    s.advance(16.5.s());
    s.observe(ts)
        .has_effect(Ef::REACTIVE_ARMOR_STACK)
        .assert_false();
    s.hero(ts)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>());
    land_one_attack(&mut s, axe, ts);
    let after_l15l = base_armor + Fixed::from_ratio(35, 10);
    s.observe(ts).armor.assert_in(Interval::data(
        "L15L hero hit grants 5 Reactive Armor stacks (+3.5 armor -> ~9.87)",
        (after_l15l - Fixed::from_ratio(1, 5))..=(after_l15l + Fixed::from_ratio(1, 5)),
    ));

    // Wait stacks out, apply Silver Edge Break -> hero attack while Broken grants 0 stacks!
    s.advance(16.5.s());
    s.observe(ts)
        .has_effect(Ef::REACTIVE_ARMOR_STACK)
        .assert_false();
    s.hero(breaker).use_item("item_silver_edge").until_cast();
    land_one_attack(&mut s, breaker, ts);
    s.observe(ts).broken.assert_true();
    land_one_attack(&mut s, axe, ts);
    s.observe(ts).armor.assert_in(Interval::data(
        "Broken Timbersaw gains 0 Reactive Armor stacks on hero attack (~6.37)",
        (base_armor - Fixed::from_ratio(1, 5))..=(base_armor + Fixed::from_ratio(1, 5)),
    ));
}

/// Live Dota 7029: A single isolated Manta illusion hit grants hero stacks (`4` stacks =
/// `+2.8` armor -> `9.17`) in live Dota 7029.
/// Control: baseline L15 Timbersaw armor is `~6.37` in both engines.
#[test]
fn shredder_reactive_armor_manta_illusion_grants_hero_stacks() {
    let (mut s, [ts, axe]) = duel(
        me().level(15)
            .learn(Ab::REACTIVE_ARMOR, 4)
            .items([Item::HEART; 2]),
        Seat::dire(Hero::AXE).east(800).level(15).item(Item::MANTA),
    );
    let base_armor = Fixed::from_ratio(382, 60);
    s.observe(ts).armor.assert_in(Interval::data(
        "Baseline L15 Timbersaw armor ~6.37",
        (base_armor - Fixed { raw: 8 })..=(base_armor + Fixed { raw: 8 }),
    ));
    s.hero(axe).use_item(Item::MANTA).until_cast();
    s.advance(0.25.s());
    let ill0 = s.illusion(axe, 0);
    let ill1 = s.illusion(axe, 1);
    s.unit(ill0).stop().hold();
    s.unit(ill1).stop().hold();
    s.unit(ill0).at(arena_east(120)).hold();
    s.advance(0.1.s());
    s.unit(ill0).attack(ts);
    s.wait_for_damage_on(ts, ts, 3.s());
    s.unit(ill0).stop().hold();
    s.advance(0.1.s());
    let after_4 = base_armor + Fixed::from_ratio(28, 10);
    s.observe(ts).armor.assert_in(Interval::data(
        "Single isolated Manta illusion hit grants 4 stacks (+2.8 -> ~9.17 live)",
        (after_4 - Fixed::from_ratio(1, 5))..=(after_4 + Fixed::from_ratio(1, 5)),
    ));
}

/// Reactive Armor Scepter Bomb:
/// - Mana `200`, CD `45s`, grants max Reactive Armor stacks + escalating barrier (`150` initial,
///   `+100/s` base + `+75/s` per nearby enemy hero within `450u`, capped at `800`), explodes on
///   `8s` expiry for `200 + remaining` Magical (`1000 * 0.715 = 715` on L1 Lina), hits heroes only
///   (`0` damage on Dire lane creep), and deals mitigated Magical damage through BKB.
#[test]
fn shredder_reactive_armor_scepter_bomb_full_expiry_heroes_only_and_bkb() {
    let (mut s, [ts, foe]) = duel(
        me().level(12).learn(Ab::REACTIVE_ARMOR, 4).scepter(),
        lina_at(350)
            .item("item_black_king_bar")
            .items([Item::HEART; 2]),
    );
    let creep = s.spawn_demo_melee_creep(ts, Team::Dire, arena_east(200));
    s.advance(0.1.s());

    // L12 Timbersaw max_mana = 711 (INT 53). Full 8s expiry -> 1000 * 0.715 = 715 Magical on hero, 0 on creep!
    s.observe(ts).max_mana.assert_eq(711);
    let m_full = s.checkpoint();
    s.hero(ts)
        .cast(Ab::REACTIVE_ARMOR)
        .until_effect(ts, Ef::REACTIVE_ARMOR_BOMB);
    s.observe(ts).mana.assert_in(Interval::data(
        "Scepter Reactive Armor 200 mana cost (711 - 200 = 511)",
        509..=513,
    ));
    s.observe(ts)
        .ability(Ab::REACTIVE_ARMOR)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Reactive Armor 45s CD",
            44.5.s()..=45.0.s(),
        ));
    s.wait_for_effect_end(ts, Ef::REACTIVE_ARMOR_BOMB, 8.5.s());
    s.advance(0.1.s());
    s.observe_damage_since(m_full, foe)
        .assert_in(Interval::data(
            "Full 8s Scepter Bomb = 1000 * 0.715 = 715 Magical on L1 Lina",
            710..=720,
        ));
    s.observe_damage_since(m_full, creep).assert_eq(0);

    // BKB enemy inside 450u charges the bomb and takes 40% mitigated Magical on 8s expiry (1000 * 0.715 * 0.4 = 286)!
    s.hero(ts).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(ts)
        .cast(Ab::REACTIVE_ARMOR)
        .until_effect(ts, Ef::REACTIVE_ARMOR_BOMB);
    s.wait_for_effect_end(ts, Ef::REACTIVE_ARMOR_BOMB, 8.5.s());
    s.advance(0.1.s());
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "8s Scepter Bomb through BKB = 1000 * 0.715 * 0.4 = 286 Magical",
        280..=292,
    ));
}

/// Live Dota 7029: Depleting the Scepter Reactive Armor barrier early (`Dagon 5` overflowing
/// `373` HP past the `150` initial barrier) does NOT end `modifier_shredder_reactive_armor_bomb`
/// or trigger an early explosion (`has_effect == true`, `0` dmg to `foe` at `+0.5s` live).
/// Control: `Dagon 5` overflows damage onto Timbersaw in both engines.
#[test]
fn shredder_reactive_armor_scepter_bomb_does_not_explode_early_on_barrier_break() {
    let (mut s, [ts, foe, killer]) = TestServer::arena([
        me().level(12)
            .learn(Ab::REACTIVE_ARMOR, 4)
            .scepter()
            .passive(),
        lina_at(350).items([Item::HEART; 2]).passive(),
        Seat::dire(Hero::AXE)
            .east(600)
            .item(Item::DAGON_5)
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(ts)
        .cast(Ab::REACTIVE_ARMOR)
        .until_effect(ts, Ef::REACTIVE_ARMOR_BOMB);
    s.hero(killer).use_item_on(Item::DAGON_5, ts).until_cast();
    s.advance(0.5.s());
    // Control: Dagon 5 overflowed the 150 barrier and damaged Timbersaw in both engines.
    // Barrier-size agnostic: live absorbs ~167 here (379 overflow).
    s.observe_damage_since(m, ts).assert_in(Interval::data(
        "Control: Dagon 5 overflows the barrier, 1..=546.3 (800 * (1 - 0.3171 MR) with no barrier)",
        1..=546,
    ));
    // Live Dota 7029 keeps REACTIVE_ARMOR_BOMB active with 0 early explosion damage.
    s.observe(ts)
        .has_effect(Ef::REACTIVE_ARMOR_BOMB)
        .assert_true();
    s.observe_damage_since(m, foe).assert_eq(0);
}

/// Live Dota 7029: Kaya & Sange backpacked mid-Scepter Bomb dynamically drops 8s explosion
/// damage to `715` Magical.
/// Control: Kaya equipped throughout 8s expiry deals `787` Magical in both engines.
#[test]
fn shredder_reactive_armor_scepter_bomb_kaya_backpack_mid_buff() {
    let (mut s, [ts, foe]) = duel(
        me().level(12)
            .learn(Ab::REACTIVE_ARMOR, 4)
            .scepter()
            .item(Item::KAYA_AND_SANGE),
        lina_at(300).items([Item::HEART; 2]),
    );

    let m_ctrl = s.checkpoint();
    s.hero(ts)
        .cast(Ab::REACTIVE_ARMOR)
        .until_effect(ts, Ef::REACTIVE_ARMOR_BOMB);
    s.wait_for_effect_end(ts, Ef::REACTIVE_ARMOR_BOMB, 8.5.s());
    s.advance(0.1.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Control 8s Scepter Bomb with Kaya & Sange (~787)",
            782..=792,
        ));

    s.hero(ts).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_bp = s.checkpoint();
    s.hero(ts)
        .cast(Ab::REACTIVE_ARMOR)
        .until_effect(ts, Ef::REACTIVE_ARMOR_BOMB);
    s.hero(ts).backpack("item_kaya_and_sange", 0);
    s.wait_for_effect_end(ts, Ef::REACTIVE_ARMOR_BOMB, 8.5.s());
    s.advance(0.1.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "8s Scepter Bomb with Kaya backpacked mid-buff (715 dynamic vs 787 snapshotted)",
        710..=720,
    ));
}

// =============================================================================
// 5. D — Flamethrower (`shredder_flamethrower`, Shard)
// =============================================================================

/// Flamethrower (Shard):
/// - Mana `100`, CD `20s`, `70` dps Magical in `0.5s` ticks, `-40%` MS slow (`290 -> 174`), `2s`
///   debuff linger, directional cone (`400` length, `275` width) hits front enemy and misses enemy
///   behind, ignores Eul's Cycloned invulnerable enemy, Basic dispellable, and deals mitigated
///   Magical damage through BKB without slowing.
/// - Burn windows start `0.25s` after the cast so they hold the same ticks in both engines; the
///   cast-tick burn is pinned by `shredder_flamethrower_burn_ticks_on_cast`.
#[test]
fn shredder_flamethrower_cone_slow_linger_dispel_cyclone_and_bkb() {
    let (mut s, [ts, front, behind, cycloned]) = TestServer::arena([
        me().level(15).shard().passive(),
        lina_at(200)
            .item("item_black_king_bar")
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(-90, 0)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(175, 50)
            .item(Item::CYCLONE)
            .items([Item::HEART; 2])
            .passive(),
    ])
    .build();

    let full_mp = 807;
    s.observe(ts).max_mana.assert_eq(full_mp);
    s.hero(ts).face_toward(front);
    s.hero(cycloned)
        .use_item_on(Item::CYCLONE, cycloned)
        .until_cast();
    s.wait_for_status(cycloned, StatusFlags::INVULNERABLE, 0.5.s());

    let m = s.checkpoint();
    s.hero(ts)
        .cast(Ab::FLAMETHROWER)
        .until_effect(ts, Ef::FLAMETHROWER);
    s.observe(ts).mana.assert_in(Interval::data(
        "Flamethrower 100 mana cost (807 - 100 = 707)",
        705..=709,
    ));
    s.observe(ts)
        .ability(Ab::FLAMETHROWER)
        .cooldown
        .assert_in(Interval::data("Flamethrower 20s CD", 19.5.s()..=20.0.s()));

    s.advance(0.25.s());
    let m_burn = s.checkpoint();
    s.advance(1.0.s());
    s.observe(front)
        .has_effect(Ef::FLAMETHROWER_DAMAGE)
        .assert_true();
    s.observe(front).move_speed.assert_eq(fx(174));
    s.observe_damage_since(m_burn, front)
        .assert_in(Interval::data(
            "Flamethrower front burn: 2 ticks (+0.5 s, +1.0 s) of 26 on L1 Lina",
            52..=52,
        ));
    s.observe(behind)
        .has_effect(Ef::FLAMETHROWER_DAMAGE)
        .assert_false();
    s.observe_damage_since(m, behind).assert_eq(0);
    s.observe(cycloned)
        .has_effect(Ef::FLAMETHROWER_DAMAGE)
        .assert_false();
    s.observe_damage_since(m, cycloned).assert_eq(0);

    s.hero(front).at(arena_east(1000)).hold();
    s.advance(1.0.s());
    s.observe(front)
        .has_effect(Ef::FLAMETHROWER_DAMAGE)
        .assert_true();
    s.dispel(front, false, false);
    s.observe(front)
        .has_effect(Ef::FLAMETHROWER_DAMAGE)
        .assert_false();
    s.observe(front).move_speed.assert_eq(fx(290));

    s.wait_for_effect_end(ts, Ef::FLAMETHROWER, 8.s());
    s.hero(ts).refresh_hero(true, true);
    s.hero(front)
        .at(arena_east(200))
        .hold()
        .refresh_hero(true, true);
    s.hero(front).use_item("item_black_king_bar").until_cast();
    s.hero(ts)
        .cast(Ab::FLAMETHROWER)
        .until_effect(ts, Ef::FLAMETHROWER);
    s.advance(0.25.s());
    let m_bkb = s.checkpoint();
    s.advance(2.0.s());
    s.observe(front).move_speed.assert_eq(fx(290));
    s.observe_damage_since(m_bkb, front)
        .assert_in(Interval::data(
            "Flamethrower burns the BKB enemy: 4 ticks (+0.5..+2.0 s) of 11 (BKB-mitigated 26)",
            44..=44,
        ));
}

/// Flamethrower dynamic Kaya & Sange spell amp check (both engines evaluate Periodic ticks dynamically).
#[test]
fn shredder_flamethrower_kaya_backpack_mid_channel() {
    let (mut s, [ts, foe]) = duel(
        me().level(12).shard().item(Item::KAYA_AND_SANGE),
        lina_at(200).items([Item::HEART; 2]),
    );
    s.hero(ts).face_toward(foe);
    s.advance(0.2.s());

    s.hero(ts)
        .cast(Ab::FLAMETHROWER)
        .until_effect(ts, Ef::FLAMETHROWER);
    s.advance(0.25.s());
    let m1 = s.checkpoint();
    s.advance(2.0.s());
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Control: 4 Flamethrower ticks (+0.5..+2.0 s) of 28 with Kaya & Sange",
        112..=112,
    ));

    s.hero(ts).backpack("item_kaya_and_sange", 0);
    s.advance(0.1.s());
    let m2 = s.checkpoint();
    s.advance(4.0.s());
    s.observe_damage_since(m2, foe).assert_in(Interval::data(
        "Flamethrower 4.0s after Kaya backpacked (~200 dynamic)",
        194..=208,
    ));
}

/// Live Dota 7029: Flamethrower's burn ticks on the cast tick and then every `0.5s` (`26`
/// per tick on an L1 Lina): `26` right after the cast and `130` at `+2.1s` (5 ticks).
/// Control: the 2 ticks between `+0.25s` and `+1.25s` deal `52` in both engines.
#[test]
fn shredder_flamethrower_burn_ticks_on_cast() {
    let (mut s, [ts, foe]) = duel(me().level(15).shard(), lina_at(200).items([Item::HEART; 2]));
    s.hero(ts).face_toward(foe);
    s.advance(0.2.s());
    let m = s.checkpoint();
    s.hero(ts)
        .cast(Ab::FLAMETHROWER)
        .until_effect(ts, Ef::FLAMETHROWER);
    s.observe_damage_since(m, foe).assert_eq(26);

    // Control: 2 ticks of 26 at +0.5 s and +1.0 s in both engines.
    s.advance(0.25.s());
    let m_ticks = s.checkpoint();
    s.advance(1.0.s());
    s.observe_damage_since(m_ticks, foe).assert_eq(52);

    s.advance(0.85.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "5 ticks of 26 by +2.1 s (cast tick + 0.5/1.0/1.5/2.0 s)",
        130..=130,
    ));
}

// =============================================================================
// 6. R — Chakram & Return Chakram (`shredder_chakram` / `shredder_return_chakram`)
// =============================================================================

/// Chakram rank sweep 1–3 (`mana = 90/120/150`, `pass_damage = 70/140/210` Pure), self-disarm
/// (`CHAKRAM_DISARM`), `RETURN_CHAKRAM` (`IGNORE_CHANNEL` recalls cleanly while channeling TP
/// Scroll!), out-of-mana auto-return, and `2000u` break-distance auto-return.
#[test]
fn shredder_chakram_ranks_disarm_return_tp_mana_and_break_distance() {
    let (mut s, [ts, foe]) = duel(
        me().level(20).item("item_tpscroll"),
        lina_at(350).items([Item::HEART; 4]),
    );

    let full_mp = 975;
    s.observe(ts).max_mana.assert_eq(full_mp);
    let ranks: &[(i32, i32)] = &[(90, 70), (120, 140), (150, 210)];
    for &(mana_cost, pass_dmg) in ranks {
        s.hero(ts).learn(Ab::CHAKRAM, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(ts)
            .cast_on(Ab::CHAKRAM, arena_east(350))
            .until_cast();
        s.observe(ts).mana.assert_in(Interval::data(
            "Chakram rank mana cost",
            (full_mp - mana_cost - 5)..=(full_mp - mana_cost + 2),
        ));
        s.observe(ts).has_effect(Ef::CHAKRAM_DISARM).assert_true();
        s.observe(ts).disarmed.assert_true();

        s.advance(0.45.s());
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Chakram outbound pass Pure damage",
            (pass_dmg - 2)..=(pass_dmg + 2),
        ));

        s.hero(ts).cast(Ab::RETURN_CHAKRAM);
        s.wait_for_effect_end(ts, Ef::CHAKRAM_DISARM, 1.5.s());
        s.observe(ts).disarmed.assert_false();
    }

    // RETURN_CHAKRAM while channeling TP Scroll does NOT cancel TP Scroll (IGNORE_CHANNEL)!
    s.hero(ts).refresh_hero(true, true);
    s.hero(ts)
        .cast_on(Ab::CHAKRAM, arena_east(350))
        .until_cast();
    s.advance(0.6.s());
    s.hero(ts).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.3.s());
    s.hero(ts).cast(Ab::RETURN_CHAKRAM);
    s.wait_for_effect_end(ts, Ef::CHAKRAM_DISARM, 1.5.s());
    s.advance(3.2.s());
    s.observe(ts).pos.assert_outside(ARENA_WEST, fx(500));

    // Out-of-mana auto-return: 2% mana (~20 mana, R3 drains 20/s) -> returns within 2.5s!
    s.hero(ts).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(ts)
        .cast_on(Ab::CHAKRAM, arena_east(350))
        .until_cast();
    s.advance(0.6.s());
    s.hero(ts).set_pools(100, 2);
    s.wait_for_effect_end(ts, Ef::CHAKRAM_DISARM, 2.5.s());

    // Break-distance (> 2000u) auto-return: cast at east(-260), then teleport to offset(1600, -800) (2024u)!
    s.hero(ts).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(ts)
        .cast_on(Ab::CHAKRAM, arena_east(-260))
        .until_cast();
    s.advance(0.45.s());
    s.observe(ts).has_effect(Ef::CHAKRAM_DISARM).assert_true();
    s.hero(ts).at(arena_offset(1600, -800)).hold();
    s.wait_for_effect_end(ts, Ef::CHAKRAM_DISARM, 4.s());
}

/// Live Dota 7029 RED: Chakram's `8s` cooldown starts immediately on cast (`7.6..=8.0s` live);
/// `dotaoss` reports `ability_cd.shredder_chakram == 0s` while Chakram is active.
/// Control: casting Chakram R3 spends `150` mana and applies `CHAKRAM_DISARM` in both engines.
#[test]
fn shredder_chakram_cooldown_starts_on_cast() {
    let (mut s, [ts, _foe]) = duel(me().level(18).learn(Ab::CHAKRAM, 3), lina_at(500));
    let full_mp = 903;
    s.observe(ts).max_mana.assert_eq(full_mp);
    s.hero(ts)
        .cast_on(Ab::CHAKRAM, arena_east(350))
        .until_cast();
    s.observe(ts).mana.assert_in(Interval::data(
        "Chakram R3 150 mana cost (control)",
        (full_mp - 155)..=(full_mp - 148),
    ));
    s.observe(ts).has_effect(Ef::CHAKRAM_DISARM).assert_true();
    s.observe(ts)
        .ability(Ab::CHAKRAM)
        .cooldown
        .assert_in(Interval::data(
            "Chakram 8s CD starts on cast",
            7.6.s()..=8.0.s(),
        ));
}

/// Live Dota 7029: Chakram missing-HP slow includes a base step (`1 + floor(missing_pct / 5)`):
/// - Full HP (`100%`): `-5%` -> `275.5` MS live.
/// - `50%` HP: `-55%` -> `130.5` MS live.
/// - L20L (`+6%` -> `11%`/step) at `75%` HP: `-66%` -> `100` MS floor live.
///
/// Control: `CHAKRAM_DEBUFF` attaches and outbound pass deals `210` Pure in both engines.
#[test]
fn shredder_chakram_missing_hp_slow_includes_base_step_and_l20l() {
    let (mut s, [ts, foe]) = duel(
        me().level(20).learn(Ab::CHAKRAM, 3),
        lina_at(350).items([Item::HEART; 4]),
    );

    let m = s.checkpoint();
    s.hero(ts)
        .cast_on(Ab::CHAKRAM, arena_east(350))
        .until_cast();
    s.advance(0.6.s());
    s.observe(foe).has_effect(Ef::CHAKRAM_DEBUFF).assert_true();
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Control: one Chakram R3 pass, 210 Pure",
        210..=210,
    ));

    s.hero(foe).set_pools(100, 100);
    s.advance(0.2.s());
    s.observe(foe)
        .move_speed
        .assert_ratio(551, 2, "Chakram -5% base slow at 100% HP (275.5 MS)");

    s.hero(foe).set_pools(50, 100);
    s.advance(0.2.s());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Chakram -55% slow at 50% HP (~130.5 MS live)",
        fx(128)..=fx(134),
    ));

    s.hero(ts).cast(Ab::RETURN_CHAKRAM);
    s.wait_for_effect_end(ts, Ef::CHAKRAM_DISARM, 1.5.s());
    s.hero(ts)
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(ts)
        .cast_on(Ab::CHAKRAM, arena_east(350))
        .until_cast();
    s.advance(0.6.s());
    s.hero(foe).set_pools(75, 100);
    s.advance(0.2.s());
    s.observe(foe).move_speed.assert_eq(fx(100));
}

/// Dormant Whirling Death & Chakram debuffs attach during BKB (0 Pure non-piercing damage,
/// max_mana unchanged during BKB) and activate once BKB expires (`-13` exact INT = `-156` max_mana
/// on 100-INT Lina, and Chakram Pure DPS resumes).
#[test]
fn shredder_bkb_dormant_whirling_death_and_chakram_debuffs() {
    let (mut s, [ts, foe]) = duel(
        me().level(7)
            .skills(&[(Ab::WHIRLING_DEATH, 4), (Ab::CHAKRAM, 1)]),
        // L1 Lina (30 INT) + 2 Mystic Staff (+48) + 1 Staff of Wizardry (+10) + 2 Robe of the Magi (+12) = exact 100 INT (1275 max_mana)!
        lina_at(200)
            .item("item_black_king_bar")
            .item("item_mystic_staff")
            .item("item_mystic_staff")
            .item("item_staff_of_wizardry")
            .item("item_robe")
            .item("item_robe"),
    );

    s.observe(foe).max_mana.assert_eq(1275);

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(7.8.s());
    let m_bkb = s.checkpoint();
    s.hero(ts).cast(Ab::WHIRLING_DEATH).until_cast();
    s.hero(ts)
        .cast_on(Ab::CHAKRAM, arena_east(200))
        .until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(m_bkb, foe).assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::WHIRLING_DEATH_DEBUFF)
        .assert_true();
    s.observe(foe).has_effect(Ef::CHAKRAM_DEBUFF).assert_true();
    s.observe(foe).max_mana.assert_eq(1275);

    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, 1.5.s());
    let m_post = s.checkpoint();
    s.advance(0.6.s());
    s.observe(foe).max_mana.assert_eq(1119);
    s.observe_damage_since(m_post, foe)
        .assert_in(Interval::data(
            "Chakram R1 Pure DPS resumes after BKB (~25 per 0.5s tick)",
            24..=52,
        ));
}

/// Live Dota 7029: Kaya & Sange backpacked mid-Chakram dynamically drops return pass damage
/// to `210` Pure.
/// Control: outbound pass with Kaya equipped deals `231` Pure in both engines.
#[test]
fn shredder_chakram_kaya_backpack_mid_spin() {
    let (mut s, [ts, foe]) = duel(
        me().level(18)
            .learn(Ab::CHAKRAM, 3)
            .item(Item::KAYA_AND_SANGE),
        lina_at(350).items([Item::HEART; 4]),
    );

    let m1 = s.checkpoint();
    s.hero(ts)
        .cast_on(Ab::CHAKRAM, arena_east(350))
        .until_cast();
    s.advance(0.45.s());
    s.observe_damage_since(m1, foe).assert_in(Interval::data(
        "Control Chakram R3 pass with Kaya & Sange (~231 Pure)",
        228..=234,
    ));

    s.hero(ts).backpack("item_kaya_and_sange", 0);
    s.advance(0.1.s());
    let m2 = s.checkpoint();
    s.hero(ts).cast(Ab::RETURN_CHAKRAM);
    s.wait_for_effect_end(ts, Ef::CHAKRAM_DISARM, 1.5.s());
    s.observe_damage_since(m2, foe).assert_in(Interval::data(
        "Chakram R3 return pass after Kaya backpacked (210 dynamic vs 231 snapshotted)",
        207..=213,
    ));
}

// =============================================================================
// 7. Cross-mechanics — TP Scroll channel
// =============================================================================

/// TP Scroll destination far from `arena_east(1500)`, so its landing never counts toward the
/// multi-TP channel penalty (`1600u`) of a teleport aimed east.
const FAR_TP: Vec2 = arena_offset(-6000, -4000);

/// Channels a TP Scroll to `arena_east(1500)` and orders the `IMMEDIATE` (no `IGNORE_CHANNEL`)
/// `ability` `0.5s` in: live Dota 7029 drops the order (`0s` CD) and completes the teleport.
/// Control: a bare TP Scroll to `FAR_TP` completes in both engines.
fn assert_immediate_order_dropped_mid_tp(timbersaw: Seat, ability: Ab) {
    let (mut s, [ts, _foe]) = duel(timbersaw.item("item_tpscroll"), lina_at(1600));
    s.hero(ts).refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(ts).use_item_on("item_tpscroll", FAR_TP);
    s.advance(3.8.s());
    s.observe(ts).pos.assert_outside(ARENA_WEST, fx(500));

    // The first TP Scroll is consumed on live Dota 7029; grant a fresh one.
    s.hero(ts)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(ts).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.5.s());
    s.hero(ts).try_cast(ability).allow_rejected();
    s.advance(0.3.s());
    s.observe(ts).ability(ability).cooldown.assert_eq(0.s());
    s.advance(3.0.s());
    s.observe(ts).pos.assert_outside(ARENA_WEST, fx(500));
}

/// Live Dota 7029: Whirling Death ordered mid-TP Scroll is dropped (`0s` CD) and the TP lands
/// `1741u` away.
#[test]
fn shredder_whirling_death_mid_tp_scroll_is_dropped_and_tp_completes() {
    assert_immediate_order_dropped_mid_tp(
        me().level(10).learn(Ab::WHIRLING_DEATH, 4),
        Ab::WHIRLING_DEATH,
    );
}

/// Live Dota 7029: Flamethrower (Shard) ordered mid-TP Scroll is dropped (`0s` CD) and the TP
/// lands `1741u` away.
#[test]
fn shredder_flamethrower_mid_tp_scroll_is_dropped_and_tp_completes() {
    assert_immediate_order_dropped_mid_tp(me().level(15).shard(), Ab::FLAMETHROWER);
}

#[test]
fn shredder_timber_chain_stops_immediately_when_latched_tree_is_cut() {
    // Timber Chain L1 (750u, speed 2200) toward a planted tree 700u east; an allied Enigma cuts
    // the tree with Midnight Pulse right after the chain latches. Live Dota 7029 stops the pull
    // immediately; dotaoss never rechecks the tree mid-pull and pulls all the way to ~588u.
    // Control: when the tree is NOT cut, Timber Chain pulls Timbersaw all the way to >550u east.
    let (mut s, [ts, enigma, _foe]) = TestServer::arena([
        me().level(7).learn(Ab::TIMBER_CHAIN, 1).passive(),
        Seat::rad(Hero::ENIGMA)
            .east(600)
            .level(7)
            .learn(Ab::MIDNIGHT_PULSE, 1)
            .passive(),
        pudge_at(1500).passive(),
    ])
    .build();

    // Control: uncut tree pulls Timbersaw past 550u east.
    let tree_pos = arena_east(700);
    s.plant_tree(ts, tree_pos);
    s.advance(100.ms());
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree_pos).until_cast();
    s.advance(0.8.s());
    s.observe(ts).pos.assert_outside(ARENA_WEST, fx(550));

    // Now reset, plant fresh tree at 700u east, cast Timber Chain, and cut tree with Midnight Pulse
    // right as the chain latches (700 / 2200 = 0.318s after cast finishes)!
    s.hero(ts).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.plant_tree(ts, tree_pos);
    s.advance(100.ms());
    s.hero(ts).cast_on(Ab::TIMBER_CHAIN, tree_pos).until_cast();
    s.advance(250.ms());
    s.hero(enigma).cast_on(Ab::MIDNIGHT_PULSE, tree_pos);
    s.advance(0.8.s());
    // Tree cut early in pull -> Timbersaw stops far short of the 588u standoff!
    s.observe(ts).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Timber Chain stops when latched tree is destroyed mid-pull",
            fx(0)..=fx(400),
        ),
    );
}

#[test]
fn shredder_reactive_armor_stacks_expire_independently() {
    // Reactive Armor L1: +0.4 armor/stack, 4 stacks/hero attack, stack_duration = 10s.
    // Hit 1 at t=0 -> 4 stacks (+1.6 armor); Hit 2 at t=6s -> 8 stacks (+3.2 armor).
    // At t=11.5s (past hit 1's 10s, before hit 2's 16s): live Dota 7029 expires hit 1's 4 stacks
    // independently, leaving 4 stacks (+1.6 armor); dotaoss refreshes all 8 stacks (+3.2 armor).
    let (mut s, [ts, lina]) = TestServer::arena([
        me().level(1)
            .learn(Ab::REACTIVE_ARMOR, 1)
            .item("item_heart")
            .passive(),
        lina_at(250).passive(),
    ])
    .facing_each_other()
    .build();
    // L1 Timbersaw base armor: -0.5 + 16/6 = 2.1667.
    let base_armor = Fixed::from_ratio(13, 6);
    s.observe(ts).armor.assert_in(Interval::data(
        "L1 Timbersaw baseline armor = 2.167",
        base_armor - Fixed::from_ratio(1, 20)..=base_armor + Fixed::from_ratio(1, 20),
    ));
    // Hit 1: +4 stacks (+1.6 armor -> 3.767).
    land_one_attack(&mut s, lina, ts);
    s.observe(ts).armor.assert_in(Interval::data(
        "4 Reactive Armor stacks: 2.167 + 1.6 = 3.767",
        Fixed::from_ratio(37, 10)..=Fixed::from_ratio(385, 100),
    ));
    // Wait 6s, then Hit 2: +4 stacks -> 8 stacks total (+3.2 armor -> 5.367).
    s.advance(6.s());
    land_one_attack(&mut s, lina, ts);
    // Control: both hits' stacks are active right after Hit 2 (8 stacks -> 5.367 armor).
    s.observe(ts).armor.assert_in(Interval::data(
        "8 Reactive Armor stacks right after Hit 2: 2.167 + 3.2 = 5.367",
        Fixed::from_ratio(53, 10)..=Fixed::from_ratio(545, 100),
    ));
    // Advance 5.5s (11.5s after Hit 1 > 10s; 5.5s after Hit 2 < 10s): Hit 1 expired -> 4 stacks (3.767)!
    s.advance(5.5.s());
    s.observe(ts).armor.assert_in(Interval::data(
        "Hit 1 stacks expired independently at 11.5s, leaving 4 stacks (3.767 armor)",
        Fixed::from_ratio(37, 10)..=Fixed::from_ratio(385, 100),
    ));
}

#[test]
fn shredder_reactive_armor_sheds_oldest_stacks_at_cap() {
    // L1 Reactive Armor: cap = 10, hero hit = 4, creep hit = 1, stack_duration = 10s, +0.4 armor/stack.
    // Hero hit at t=0 (+4), then 6 wolf hits around t=3s (total 10 = cap), then 3 more wolf hits at
    // cap must shed 3 stacks from the oldest hero-hit row (4 -> 1) rather than dropping newer creep
    // hits. When the oldest row expires past t=10s, 9 stacks (+3.6 armor -> 5.767) remain, not 6!
    let (mut s, [ts, lycan]) = TestServer::arena([
        me().level(1)
            .learn(Ab::REACTIVE_ARMOR, 1)
            .items([Item::HEART; 2])
            .passive(),
        Seat::dire(Hero::LYCAN)
            .east(220)
            .level(1)
            .learn(Ab::SUMMON_WOLVES, 1)
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Hit 1 (t=0): Lycan hero hit BEFORE summoning wolves -> exactly 4 stacks (expires at t=10s).
    land_one_attack(&mut s, lycan, ts);
    let total_stacks = |s: &TestServer| -> u32 {
        s.view(ts)
            .effects
            .iter()
            .filter(|e| e.id == Ef::REACTIVE_ARMOR_STACK)
            .map(|e| e.stacks.unwrap_or(0))
            .sum()
    };
    assert_eq!(total_stacks(&s), 4);

    // Wait 2s, summon two wolves away from Timbersaw, then land 9 exact wolf hits:
    // first 6 reach cap (10), next 3 trim oldest hero-hit row 4 -> 1.
    s.advance(2.s());
    s.hero(lycan)
        .at(arena_east(1000))
        .cast(Ab::SUMMON_WOLVES)
        .until_cast();
    let wolf0 = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf", 0);
    let wolf1 = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf", 1);
    s.unit(wolf0).at(arena_east(1000)).hold();
    s.unit(wolf1).at(arena_east(1000)).hold();
    for i in 0..9 {
        let w = if i % 2 == 0 { wolf0 } else { wolf1 };
        s.unit(w).at(arena_east(120)).attack(ts).until_hit_on(ts);
        s.unit(w).at(arena_east(1000)).hold();
    }
    assert_eq!(total_stacks(&s), 10);

    // Wait until the oldest t=0 row expires while all t>=2s wolf hits remain live.
    s.wait_until(10.s(), "oldest Reactive Armor row expires", |s| {
        total_stacks(s) < 10
    });
    assert_eq!(
        total_stacks(&s),
        9,
        "shedding oldest stacks at cap must leave 9 stacks when the t=0 hit expires"
    );
    s.observe(ts).armor.assert_in(Interval::data(
        "9 Reactive Armor stacks: 2.167 + 3.6 = 5.767",
        Fixed::from_ratio(57, 10)..=Fixed::from_ratio(585, 100),
    ));
}

mod dotaoss_only;
mod legacy_non_vscript;

/// Chakram's blade is 200 units in radius and strikes whoever it touches, hull and all, on its
/// way as it does where it spins.
#[test]
#[ignore = "pv3 RED: a Chakram on its way strikes whose hull it touches (live at 222 aside; dotaoss to 200)"]
fn chakram_strikes_a_hero_on_its_way_whose_hull_it_touches() {
    let (mut s, [saw, inside, touched, touched_far, outside]) = TestServer::arena([
        Seat::rad(Hero::SHREDDER).level(18).learn(Ab::CHAKRAM, 3),
        mark_at((300, 195)),
        mark_at((300, -211)),
        mark_at((600, 218)),
        mark_at((800, 234)),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let aim = (Ab::CHAKRAM, Some(arena_east(1150)));
    let each = [
        (inside, 210),
        (touched, 210),
        (touched_far, 210),
        (outside, 0),
    ];
    assert_dealt(&mut s, saw, aim, 1200.ms(), each);
}

/// Timber Chain strikes everyone within 225 units of Timbersaw as it pulls him, hull and all.
#[test]
#[ignore = "pv3 RED: Timber Chain strikes whose hull it touches (live at 247 aside; dotaoss to 225)"]
fn timber_chain_strikes_a_hero_on_its_way_whose_hull_it_touches() {
    let (mut s, [saw, inside, touched, touched_far, outside]) = TestServer::arena([
        Seat::rad(Hero::SHREDDER)
            .level(18)
            .learn(Ab::TIMBER_CHAIN, 4),
        mark_at((300, 220)),
        mark_at((300, -236)),
        mark_at((600, 243)),
        mark_at((850, 262)),
    ])
    .passive()
    .build();
    let tree = arena_east(1100);
    s.plant_tree(saw, tree);
    s.advance(100.ms());
    let each = [
        (inside, 225),
        (touched, 225),
        (touched_far, 225),
        (outside, 0),
    ];
    assert_dealt(&mut s, saw, (Ab::TIMBER_CHAIN, Some(tree)), 1200.ms(), each);
}

/// Flamethrower's width of 275 is how far its flames reach to either side 400 units out: a hero
/// 300 units ahead burns 190 units to the side, and one 200 ahead does not at 200.
#[test]
#[ignore = "pv3 RED: Flamethrower burns to its width on either side (live 275 and the hull at 400 out; dotaoss 137)"]
fn flamethrower_burns_to_its_width_on_either_side() {
    let (mut s, [saw, ahead, near, far, outside]) = TestServer::arena([
        Seat::rad(Hero::SHREDDER).level(18).shard(),
        mark_at((120, 0)),
        mark_at((200, 160)),
        mark_at((300, 190)),
        mark_at((200, -200)),
    ])
    .passive()
    .build();
    s.hero(saw).face_toward(arena_east(800));
    s.advance(500.ms());
    let each = [(ahead, 69), (near, 69), (far, 69), (outside, 0)];
    assert_dealt(&mut s, saw, (Ab::FLAMETHROWER, None), 1200.ms(), each);
}

/// Whirling Death takes the 220 health of the strength it cuts off whole, and 240 damage.
#[test]
#[ignore = "pv3 RED: Whirling Death takes the health of the strength it cuts whole (live 920 to 460; dotaoss 573)"]
fn whirling_death_takes_the_health_of_the_strength_it_cuts_whole() {
    let (mut s, [saw, pudge]) = against_half_dead_pudge(Hero::SHREDDER, Ab::WHIRLING_DEATH);
    s.hero(saw).cast(Ab::WHIRLING_DEATH).until_cast();
    s.advance(300.ms());
    s.observe(pudge).max_hp.assert_eq(1620);
    s.observe(pudge)
        .hp
        .assert_in(Interval::data("920 - 220 - 240, regeneration", 458..=470));
}

/// The attack of a Spirit Bear is worth the four stacks of a hero's, 0.7 of armor each at rank
/// four, on the 47.2 agility Timbersaw has at level 20.
#[test]
#[ignore = "pv3 RED: the attack of a Spirit Bear gives Reactive Armor four stacks (live 2.8 armor; dotaoss 0.7)"]
fn reactive_armor_takes_four_stacks_from_the_attack_of_a_spirit_bear() {
    let saw = Seat::rad(Hero::SHREDDER)
        .level(20)
        .learn(Ab::REACTIVE_ARMOR, 4);
    let (mut s, saw, bear) = against_bear(saw);
    s.observe(saw).armor.assert_in(armor_near(472, 0));
    s.unit(bear).at(arena_offset(130, 0));
    s.unit(bear).attack(saw).until_hit_on(saw);
    s.unit(bear).stop();
    s.observe(saw).armor.assert_in(armor_near(472, 28));
}

/// The blast that ends the barrier of Reactive Armor strikes a Spirit Bear as it does a hero.
#[test]
#[ignore = "pv3 RED: the blast of Reactive Armor strikes a Spirit Bear (live; dotaoss 0)"]
fn reactive_armor_blast_strikes_a_spirit_bear() {
    let saw = Seat::rad(Hero::SHREDDER)
        .level(20)
        .scepter()
        .learn(Ab::REACTIVE_ARMOR, 4);
    let (mut s, saw, bear) = against_bear(saw);
    s.hero(saw).cast(Ab::REACTIVE_ARMOR).until_cast();
    s.advance(8500.ms());
    s.observe_damage(bear)
        .by_ability(Ab::REACTIVE_ARMOR)
        .assert_gt(0);
}
