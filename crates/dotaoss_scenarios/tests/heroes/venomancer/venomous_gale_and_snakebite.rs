//! Venomous Gale (Q) and Snakebite (W) scenarios for Venomancer.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::summons;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    offset,
};

use super::{fx, use_bkb, veno_passive_vs_axe};

#[test]
fn venomancer_venomous_gale_ranks_slow_decay_dot_cd_bkb_l10r_and_shard() {
    // Venomous Gale R1..R4:
    // strike: 25/50/75/100, tick: 10/40/70/100 every 3s over 15s,
    // slow: -35/-40/-45/-50% decaying linearly over 15s,
    // cd: 21/20/19/18 (-5s L10R TalentSlot::of::<1>() -> 13s), range: 800 (+200 Shard -> 1000),
    // BKB: still takes 60% mitigated Magical damage; Basic Dispel removes Gale!
    let (mut s, [v, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(10)
            .learn(Ab::PLAGUE_WARD, 2),
        Seat::dire(HeroId::AXE)
            .east(360)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. R1..R4 sweep (CD 21/20/19/18s, strike dmg 18/36/55/73 vs L1 Axe 0.7275, initial slow)!
    for (cd_s, exp_strike) in [(21u64, 18i32), (20, 36), (19, 55), (18, 73)] {
        s.hero(v)
            .learn(Ab::VENOMOUS_GALE, 1)
            .refresh_hero(true, true);
        s.hero(foe).dispel(false, false);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(v)
            .cast_on(Ab::VENOMOUS_GALE, arena_east(360))
            .until_cast();
        s.observe(v)
            .ability(Ab::VENOMOUS_GALE)
            .cooldown
            .assert_in(Interval::data(
                "Venomous Gale rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.wait_for_effect(foe, Ef::VENOMANCER_VENOMOUS_GALE, 1.5.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::VENOMOUS_GALE)
            .assert_in(Interval::data(
                "Venomous Gale rank strike dmg",
                (exp_strike - 3)..=(exp_strike + 3),
            ));
    }

    // 2. R4 timeline: initial -50% slow (315 * 0.50 = 157.5), then at +7.0s two 3s DoT ticks (2 * 73 = 146)
    //    AND linear slow decay brings MS up above 215!
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R4 Venomous Gale initial -50% slow (157.5..170)",
        fx(156)..=fx(175),
    ));
    let m_dot = s.checkpoint();
    s.advance(7.0.s());
    s.observe_damage_since(m_dot, foe)
        .by_ability(Ab::VENOMOUS_GALE)
        .assert_in(Interval::data(
            "R4 Venomous Gale 2 ticks over 7s (2 * 73 = 146)",
            140..=152,
        ));
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R4 Venomous Gale slow decayed after 7s (~225..245)",
        fx(215)..=fx(260),
    ));

    // Basic Dispel removes Gale!
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_VENOMOUS_GALE)
        .assert_false();

    // 3. L10R (-5s CD -> 13s) + Shard (+200 range -> 1000u, reaches 900u without walking, damages BKB enemy)!
    s.hero(v)
        .talent(TalentSlot::of::<1>())
        .shard()
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(900)).hold().set_pools(100, 100);
    use_bkb(&mut s, foe);
    let m_shard = s.checkpoint();
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(900))
        .until_cast();
    s.observe(v).pos.assert_eq(ARENA_WEST);
    s.observe(v)
        .ability(Ab::VENOMOUS_GALE)
        .cooldown
        .assert_in(Interval::data(
            "L10R -5s Venomous Gale CD (13s)",
            12.7.s()..=13.0.s(),
        ));
    s.advance(1.2.s());
    // R4 strike 100 * 0.7275 * 0.40 BKB = ~29!
    s.observe_damage_since(m_shard, foe)
        .by_ability(Ab::VENOMOUS_GALE)
        .assert_in(Interval::data(
            "Shard R4 Venomous Gale hits BKB enemy at 900u (~29 Magical)",
            25..=34,
        ));
}

#[test]
fn venomancer_venomous_gale_kaya_drop_mid_flight_is_dynamic() {
    // Control: R4 Venomous Gale at 750u with Kaya (+6% amp -> 100 * 1.06 * 0.7275 = ~77).
    // Probe: dropping Kaya mid-flight (750u / 1200 = 0.625s flight): dynamic (~73) vs snapshotted (~77)!
    let (mut s, [v, foe]) = veno_passive_vs_axe(10, &[(Ab::VENOMOUS_GALE, 4)], 750);
    s.hero(v).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Control with Kaya: ~77 strike dmg!
    let m_ctrl = s.checkpoint();
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(750))
        .until_cast();
    s.wait_for_effect(foe, Ef::VENOMANCER_VENOMOUS_GALE, 1.5.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::VENOMOUS_GALE)
        .assert_in(Interval::data(
            "Control: R4 Venomous Gale strike with Kaya (78 in both engines)",
            75..=80,
        ));

    // Clear Gale, recast at 750u and drop Kaya mid-flight -> probe ~73 vs ~77!
    s.hero(foe).dispel(false, false);
    s.hero(foe).set_pools(100, 100);
    s.hero(v).refresh_hero(true, true);
    s.advance(100.ms());
    let m_drop = s.checkpoint();
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(750))
        .until_cast();
    s.hero(v)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.wait_for_effect(foe, Ef::VENOMANCER_VENOMOUS_GALE, 1.5.s());
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::VENOMOUS_GALE)
        .assert_in(Interval::data(
            "R4 Venomous Gale strike after dropping Kaya mid-flight (live 73)",
            71..=75,
        ));
}

#[test]
fn venomancer_snakebite_all_ranks_dot_attack_trigger_linkens_lotus_dispel_and_l20r() {
    // Snakebite R1..R4:
    // base_damage: 40/70/100/130, tick_damage: 10/20/30/40 DPS (0.5s beats over 6s),
    // cd: 20/18/16/14, mana: 70/80/90/100, range: 600/650/700/750,
    // triggers base_damage again whenever debuffed target lands an attack!
    // Linken's blocks, Lotus reflects, Basic Dispel removes bare, L20R TalentSlot::of::<5>() undispellable by Strong Dispel!
    let (mut s, [v, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).level(20).item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Snakebite!
    s.hero(v).learn(Ab::SNAKEBITE, 1);
    s.advance(100.ms());
    let m_lnk = s.checkpoint();
    s.hero(v).cast_on(Ab::SNAKEBITE, foe).until_cast();
    s.observe_damage_since(m_lnk, foe)
        .by_ability(Ab::SNAKEBITE)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's CD (~14s)", 12.0.s()..=14.0.s()));

    // Drop Linken's so Axe returns to bare 18 INT (0.7275) for exact R1..R4 sweep!
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(420));
    s.advance(0.4.s());

    // 2. R1..R4 sweep (CD 20/18/16/14s, base dmg 29/51/73/95)!
    for (idx, (cd_s, exp_base)) in [(20u64, 29i32), (18, 51), (16, 73), (14, 95)]
        .into_iter()
        .enumerate()
    {
        if idx > 0 {
            s.hero(v).learn(Ab::SNAKEBITE, 1);
        }
        s.hero(v).refresh_hero(true, true);
        s.hero(foe).dispel(false, false);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(v).cast_on(Ab::SNAKEBITE, foe).until_cast();
        s.observe(v)
            .ability(Ab::SNAKEBITE)
            .cooldown
            .assert_in(Interval::data(
                "Snakebite rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe(foe)
            .has_effect(Ef::VENOMANCER_SNAKEBITE)
            .assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SNAKEBITE)
            .assert_in(Interval::data(
                "Snakebite rank instant base dmg",
                (exp_base - 3)..=(exp_base + 3),
            ));
    }

    // 3. R4 0.5s DoT timeline (2.2s -> 4 beats * 20 * 0.7275 = ~58) + debuffed Axe attacking Veno triggers ~95 again!
    let m_dot = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_dot, foe)
        .by_ability(Ab::SNAKEBITE)
        .assert_in(Interval::data(
            "R4 Snakebite 4 beats over 2.2s (~58)",
            50..=76,
        ));
    s.hero(foe).at(arena_east(120)).hold();
    s.advance(100.ms());
    let m_atk = s.checkpoint();
    s.hero(foe).attack(v).until_hit_on(v);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_atk, foe)
        .by_ability(Ab::SNAKEBITE)
        .assert_in(Interval::data(
            "Snakebite attack-landed trigger deals base ~95 (+ optional 0.5s beat ~15)",
            88..=130,
        ));

    // 4. Basic Dispel removes bare Snakebite!
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_false();

    // 5. Lotus Orb reflects Snakebite back onto Venomancer!
    s.hero(v).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(v).cast_on(Ab::SNAKEBITE, foe).until_cast();
    s.observe(v)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();
    s.hero(v).dispel(false, false);
    s.hero(foe).dispel(false, false);

    // 6. L20R TalentSlot::of::<5>(): Snakebite becomes undispellable even by Strong Dispel!
    s.hero(v)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true)
        .cast_on(Ab::SNAKEBITE, foe)
        .until_cast();
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();
}

#[test]
fn venomancer_shard_gale_with_plague_ward_level_zero_spawns_no_wards() {
    // Live Dota 7029: Aghanim's Shard Venomous Gale spawns 2 Plague Wards on hero hit ONLY when
    // `venomancer_plague_ward` is learned (level >= 1). At level 0 it spawns 0 wards.
    // Control (same trigger): after learning Plague Ward rank 1, Shard Gale spawns wards that attack.
    let (mut s, [v, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(10)
            .learn(Ab::VENOMOUS_GALE, 4)
            .shard(),
        Seat::dire(HeroId::LION)
            .east(360)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(v).ability(Ab::PLAGUE_WARD).level.assert_eq(0);
    let m0 = s.checkpoint();
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(360))
        .until_cast();
    s.wait_for_effect(foe, Ef::VENOMANCER_VENOMOUS_GALE, 1.5.s());
    s.advance(1.5.s());
    s.observe_damage_since(m0, foe).by_attack().assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_POISON_STING_WARD)
        .assert_false();

    // Control: learning Plague Ward rank 1 causes Shard Gale to spawn 2 attacking wards.
    s.hero(v).learn(Ab::PLAGUE_WARD, 1).refresh_hero(true, true);
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(360))
        .until_cast();
    s.wait_for_effect(foe, Ef::VENOMANCER_POISON_STING_WARD, 3.0.s());
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_POISON_STING_WARD)
        .assert_true();
}

#[test]
fn venomancer_shard_gale_hitting_bkb_hero_still_spawns_plague_wards() {
    // Live Dota 7029: Aghanim's Shard Venomous Gale hitting a Debuff Immune (BKB) hero still
    // spawns 2 Plague Wards whose physical attacks damage the BKB hero (~35 dmg over 1.8s).
    let (mut s, [v, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(10)
            .skills(&[(Ab::VENOMOUS_GALE, 4), (Ab::PLAGUE_WARD, 4)])
            .shard(),
        Seat::dire(HeroId::LION)
            .east(360)
            .level(1)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(v)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(360))
        .until_cast();
    s.advance(1.8.s());
    // Control: Gale wave struck BKB Lion (~30 Magical).
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::VENOMOUS_GALE)
        .assert_in(Interval::data(
            "Control: Shard Gale strikes BKB Lion",
            24..=34,
        ));
    // Subject: 2 spawned Plague Wards attack BKB Lion during 1.8s (~34..35 dmg).
    s.observe_damage_since(m_bkb, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Shard Gale spawns Plague Wards on BKB hit",
            20..=55,
        ));
}

#[test]
fn venomancer_lotus_reflected_snakebite_deals_single_impact_damage() {
    // Live Dota 7029: casting Rank 4 Snakebite onto a Lotus Orb hero reflects Snakebite ONCE,
    // dealing a single Rank 4 impact (~89 Magical) to Venomancer, NOT double (~178).
    // Control: Venomancer's original Rank 4 Snakebite deals single impact (~92) to Axe.
    let (mut s, [v, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(20)
            .learn(Ab::SNAKEBITE, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(1)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let m_cast = s.checkpoint();
    s.hero(v).cast_on(Ab::SNAKEBITE, axe).until_cast();
    // Control: original Snakebite hits Axe once (~92).
    s.observe_damage_since(m_cast, axe)
        .by_ability(Ab::SNAKEBITE)
        .assert_in(Interval::data(
            "Control: original R4 Snakebite impact on Axe",
            85..=98,
        ));
    // Subject: Lotus Orb reflects Snakebite onto Venomancer ONCE (~89; dotaoss double-reflects 178).
    s.observe_damage_since(m_cast, v)
        .by_ability(Ab::SNAKEBITE)
        .assert_in(Interval::data(
            "Single Lotus-reflected R4 Snakebite impact on Venomancer (~89)",
            84..=96,
        ));
}

#[test]
fn venomancer_lotus_reflected_rank_four_snakebite_attack_trigger_uses_rank_four_damage() {
    // Live Dota 7029: when Lotus Orb reflects Venomancer's Rank 4 Snakebite (130 raw base damage)
    // back onto Venomancer, attacking while afflicted triggers Rank 4 damage (~89 + 1 beat ~103),
    // not Rank 1 damage (~28 + 1 beat ~42).
    // Control: Venomancer is afflicted with `modifier_venomancer_snakebite` from the reflection.
    let (mut s, [v, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(20)
            .learn(Ab::SNAKEBITE, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(1)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(v).cast_on(Ab::SNAKEBITE, axe).until_cast();
    s.observe(v)
        .has_effect(Ef::VENOMANCER_SNAKEBITE)
        .assert_true();

    // Subject: Venomancer attacks Axe while afflicted -> triggers Rank 4 base damage (~89..110),
    // completely disjoint from Rank 1 (~28..45).
    let m_atk = s.checkpoint();
    s.hero(v).attack(axe).until_hit_on(axe);
    s.hero(v).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_atk, v)
        .by_ability(Ab::SNAKEBITE)
        .assert_in(Interval::data(
            "Reflected R4 Snakebite attack trigger deals R4 base dmg (~103), not R1 (~42)",
            84..=120,
        ));
}

/// Venomancer, a Lina he can bite 600 units away, and an ally for her to shoot at.
fn snakebite_trio(ally: Seat) -> (TestServer, [SeatHandle; 3]) {
    TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(10)
            .learn(Ab::SNAKEBITE, 4)
            .passive(),
        Seat::dire(HeroId::LINA)
            .level(10)
            .item(ItemId::HEART)
            .east(600)
            .passive(),
        ally,
    ])
    .build()
}

/// Bites `victim` and tells what the bite itself dealt.
fn bite(s: &mut TestServer, venomancer: SeatHandle, victim: SeatHandle) -> i32 {
    let mark = s.checkpoint();
    s.hero(venomancer)
        .cast_on(Ab::SNAKEBITE, victim)
        .until_effect(victim, Ef::VENOMANCER_SNAKEBITE);
    s.observe_damage_since(mark, victim)
        .by_ability(Ab::SNAKEBITE)
        .total()
        .into_inner()
}

#[test]
#[ignore = "pv3 RED: Snakebite does not punish an attack that misses"]
fn snakebite_punishes_an_attack_that_misses() {
    let (mut s, [venomancer, lina, runner]) = snakebite_trio(
        Seat::rad(HeroId::WINDRUNNER)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .offset(0, 300)
            .passive(),
    );
    s.hero(runner).cast(Ab::WINDRUN).until_cast();
    let bitten = bite(&mut s, venomancer, lina);

    let mark = s.checkpoint();
    s.hero(lina).attack(runner);
    s.advance(1.2.s());
    s.hero(lina).stop();
    // Two beats of the poison come to a third of a bite, so only a second bite reaches this.
    s.observe_damage_since(mark, lina)
        .by_ability(Ab::SNAKEBITE)
        .assert_ge(bitten);
}

#[test]
#[ignore = "pv3 RED: Snakebite does not punish an attack on the bitten hero's own creep"]
fn snakebite_punishes_an_attack_on_an_own_creep() {
    let (mut s, [venomancer, lina, _]) =
        snakebite_trio(Seat::rad(HeroId::SVEN).offset(0, 900).passive());
    let creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_offset(600, 200));
    s.set_unit_hp(creep, 60);
    let bitten = bite(&mut s, venomancer, lina);

    let mark = s.checkpoint();
    s.hero(lina).attack(creep);
    s.advance(1.2.s());
    s.hero(lina).stop();
    s.observe_damage_since(mark, lina)
        .by_ability(Ab::SNAKEBITE)
        .assert_ge(bitten);
}

#[test]
#[ignore = "pv3 RED: the Shard's wards of Venomous Gale stand in a fixed row on the map"]
fn venomous_gale_shard_wards_stand_on_both_sides_of_its_path() {
    let (mut s, [venomancer, _axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(10)
            .learn(Ab::VENOMOUS_GALE, 4)
            .learn(Ab::PLAGUE_WARD, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::AXE).level(10).east(400).passive(),
    ])
    .build();
    s.hero(venomancer)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(500))
        .until_cast();
    s.advance(600.ms());

    let mut across: Vec<i32> = summons(&s, venomancer, Ab::PLAGUE_WARD)
        .into_iter()
        .map(|ward| (s.unit_view(ward).pos.y - arena_east(0).y).to_int())
        .collect();
    across.sort_unstable();
    let [below, above] = across[..] else {
        panic!("a Shard's Gale leaves two wards at the hero it hits, not {across:?}");
    };
    // 50 units off the victim, 80 degrees to either side of the way the Gale flew.
    Interval::data("50 * sin 80 degrees below the path", -55..=-44)
        .assert_contains(below, "the lower ward");
    Interval::data("50 * sin 80 degrees above the path", 44..=55)
        .assert_contains(above, "the upper ward");
}

/// The Shard's Gale leaves its two wards at creep-heroes too.
#[test]
#[ignore = "pv3 RED: the Shard's Venomous Gale leaves no wards at a Warlock Golem (live two)"]
fn venomous_gale_shard_raises_wards_at_a_warlock_golem() {
    let (mut s, [venomancer, warlock]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(18)
            .skills(&[(Ab::VENOMOUS_GALE, 4), (Ab::PLAGUE_WARD, 4)])
            .shard(),
        Seat::dire(HeroId::WARLOCK)
            .level(20)
            .east(1500)
            .learn(Ab::CHAOTIC_OFFERING, 3),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(900))
        .until_cast();
    s.advance(1.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(400)).hold();
    s.advance(200.ms());
    s.hero(venomancer)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(700))
        .until_cast();
    s.advance(800.ms());
    assert_eq!(summons(&s, venomancer, Ab::PLAGUE_WARD).len(), 2);
}
