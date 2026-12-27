//! Sunder (`terrorblade_sunder`): ranks 1–3 HP floor (35/30/25%), mana/CD, allies,
//! Spirit Bear, Aether Lens cast range, L15R -25% HP floor (down to 0%/1 HP!),
//! L25L -30s CD + Octarine, Ice Blast both directions, BKB refusal (ally & enemy),
//! Linken's + Lotus talent inheritance, and Sundering own Conjure Image illusion.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::tb_passive_vs_pudge;

#[test]
fn sunder_ranks_1_to_3_hp_floor_allies_spirit_bear_aether_and_talents() {
    // KV 7029 `terrorblade_sunder`:
    //   mana: 100/75/50, CD: 110/75/40s (-30s L25L `special_bonus_unique_terrorblade` -> 10s)
    //   hit_point_minimum_pct: 35/30/25% (-25% L15R `special_bonus_unique_terrorblade_sunder_hp_threshold` -> 10/5/0%)
    //   cast range: 475 (+225 Aether Lens -> 700)
    let (mut s, [tb, ally, pudge, ld]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(25)
            .learn(Ab::SUNDER, 1),
        Seat::rad(HeroId::SVEN)
            .east(-200)
            .item(ItemId::LINKENS_SPHERE),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LONE_DRUID)
            .at(offset(ARENA_WEST, 300, -240))
            .level(2),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // R1: 100 mana, 110s CD, 35% floor: TB at 10% Sunders 100% Pudge (max HP 2300) -> TB ~100%, Pudge 35% (805)!
    s.observe(tb).max_hp.assert_eq(1520);
    s.observe(pudge).max_hp.assert_eq(2300);
    s.hero(tb).set_pools(10, 100);
    s.advance(50.ms());
    s.hero(tb).cast_on(Ab::SUNDER, pudge).until_cast();
    s.observe(tb)
        .ability(Ab::SUNDER)
        .cooldown
        .assert_in(Interval::data("R1 Sunder 110s CD", 109.4.s()..=110.0.s()));
    s.observe(tb).hp.assert_in(Interval::data(
        "R1 Sunder raises TB to ~100% (1520)",
        1510..=1520,
    ));
    s.observe(pudge).hp.assert_in(Interval::data(
        "R1 Sunder clamps Pudge to 35% floor (2300 * 0.35 = 805 + regen)",
        802..=825,
    ));

    // Ally Sunder: heals low-HP Sven (20%) to TB's 100% HP (1020 with Linken's) WITHOUT popping Sven's Linken's Sphere!
    s.hero(tb).learn(Ab::SUNDER, 2).refresh_hero(true, true);
    s.hero(ally).set_pools(20, 100);
    s.advance(50.ms());
    s.hero(tb).cast_on(Ab::SUNDER, ally).until_cast();
    s.observe(ally).hp.assert_in(Interval::data(
        "Ally Sunder heals Sven to ~100% (1020)",
        1010..=1020,
    ));
    s.observe(ally)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());

    // Spirit Bear target works!
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned_by_template(ld, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(offset(ARENA_WEST, 260, -180)).hold();
    s.hero(tb).refresh_hero(true, true).set_pools(20, 100);
    s.advance(50.ms());
    s.hero(tb).cast_on(Ab::SUNDER, bear).until_cast();
    s.observe(tb).hp.assert_in(Interval::data(
        "Sunder on full-HP Spirit Bear raises TB to ~100%",
        1510..=1520,
    ));

    // R3 + L15R (-25% -> 0% floor!) + L25L (-30s -> 10s CD) + Aether Lens (475 -> 700 range):
    // Move Pudge to 620u (> bare 475u, < 700u Aether), set TB to 10%, Pudge to 100% -> Pudge drops to ~10% (224, below bare 25% = 560)!
    s.hero(pudge)
        .at(arena_east(620))
        .hold()
        .refresh_hero(true, true);
    s.hero(tb)
        .talent("special_bonus_unique_terrorblade_sunder_hp_threshold")
        .talent("special_bonus_unique_terrorblade")
        .item(ItemId::AETHER_LENS)
        .refresh_hero(true, true)
        .set_pools(10, 100);
    s.advance(50.ms());
    s.hero(tb).cast_on(Ab::SUNDER, pudge).until_cast();
    s.observe(tb)
        .ability(Ab::SUNDER)
        .cooldown
        .assert_in(Interval::data("R3+L25L Sunder 10s CD", 9.5.s()..=10.0.s()));
    s.observe(pudge).hp.assert_in(Interval::data(
        "R3+L15R (0% floor) drops Pudge to TB's ~10% (224, well below bare 25% = 560)",
        215..=250,
    ));
}

#[test]
fn sunder_ice_blast_both_directions_bkb_refusal_and_linkens_lotus_talent_inheritance() {
    // 1. Ice Blast does NOT block Sunder HP swap in EITHER direction (TB gaining HP or losing HP).
    // 2. Sunder refuses BOTH BKB'd enemy AND BKB'd ally (0 CD, no HP change).
    // 3. Linken's + Lotus on enemy: Linken's blocks TB's cast while Lotus reflects Sunder
    //    inheriting TB's L15R talent floor (0% at R3 -> TB drops to enemy's 10%, not bare 25%!).
    let (mut s, [tb, ally, pudge, aa]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::SUNDER, 3)
            .talent("special_bonus_unique_terrorblade_sunder_hp_threshold"),
        Seat::rad(HeroId::SVEN)
            .east(-200)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item("item_black_king_bar")
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
        Seat::dire(HeroId::ANCIENT_APPARITION)
            .at(offset(ARENA_WEST, 200, 280))
            .level(6)
            .learn(Ab::ICE_BLAST, 1),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's + Lotus reflection inherits TB's L15R talent floor (0% at R3)!
    // TB at 100% (1240 HP), Pudge at 10% (144 HP) -> Lotus reflects Sunder -> Pudge jumps to 100%, TB drops to ~10% (~124..180, well below bare 25% = 310)!
    s.hero(pudge)
        .use_item_on(ItemId::LOTUS_ORB, pudge)
        .until_cast();
    s.hero(pudge).set_pools(10, 100);
    s.advance(50.ms());
    s.hero(tb).cast_on(Ab::SUNDER, pudge).until_cast();
    s.advance(100.ms());
    s.observe(pudge).hp.assert_in(Interval::data(
        "Reflected Sunder raises Pudge to ~100% (2040)",
        2010..=2040,
    ));
    s.observe(tb).hp.assert_in(Interval::data(
        "Reflected Sunder inherits TB's L15R talent floor (~10% = 124..185 vs bare 25% = 310)",
        115..=195,
    ));
    s.observe(pudge)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD popped",
            13.0.s()..=14.0.s(),
        ));

    // Drop Linken's for BKB & Ice Blast tests!
    s.hero(pudge)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(300));
    s.advance(6.2.s()); // wait out Lotus

    // 2. BKB refusal on BOTH enemy AND ally!
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(tb).refresh_hero(true, true).set_pools(20, 100);
    s.advance(50.ms());
    s.hero(tb).try_cast_on(Ab::SUNDER, pudge).allow_rejected();
    s.hero(tb).try_cast_on(Ab::SUNDER, ally).allow_rejected();
    s.advance(400.ms());
    s.observe(tb).ability(Ab::SUNDER).cooldown.assert_eq(0.s());
    s.observe(tb).hp.assert_in(Interval::data(
        "TB HP unchanged after BKB refusals (~20% of 1240 = 248)",
        245..=280,
    ));

    // 3. Ice Blast on TB: Sunder STILL swaps HP in BOTH directions!
    s.advance(9.5.s()); // wait out 9s first-use BKB!
    s.hero(tb).refresh_hero(true, true);
    s.hero(pudge).refresh_hero(true, true);
    s.hero(aa).cast_on(Ab::ICE_BLAST, ARENA_WEST).until_cast();
    s.advance(400.ms());
    s.hero(aa).cast(Ab::ICE_BLAST_RELEASE).until_cast();
    s.advance(600.ms());
    s.observe(tb).has_effect(Ef::ICE_BLAST).assert_true();

    // Direction A: TB low (30% = ~372) -> Pudge high (100%) -> TB jumps to ~100% (~1200+) despite Ice Blast!
    s.hero(tb).set_pools(30, 100);
    s.hero(pudge).set_pools(100, 100);
    s.advance(50.ms());
    s.hero(tb).cast_on(Ab::SUNDER, pudge).until_cast();
    s.observe(tb).has_effect(Ef::ICE_BLAST).assert_true();
    s.observe(tb).hp.assert_in(Interval::data(
        "Sunder raises Ice Blasted TB to ~100% (1120..1240)",
        1120..=1240,
    ));

    // Direction B: TB high (100%) -> Pudge low (30%) -> TB drops to ~30% (~372) and Pudge jumps to ~100%!
    s.hero(tb).refresh_hero(true, true);
    s.hero(pudge).set_pools(30, 100);
    s.advance(50.ms());
    s.hero(tb).cast_on(Ab::SUNDER, pudge).until_cast();
    s.observe(pudge).hp.assert_in(Interval::data(
        "Sunder from Ice Blasted TB raises Pudge to ~100% (1650..1720)",
        1650..=1720,
    ));
}

#[test]
fn sunder_own_conjure_image_illusion_probe() {
    // Classic Dota 2 mechanic: Terrorblade CAN Sunder his own Conjure Image illusion!
    let (mut s, [tb, _pudge]) =
        tb_passive_vs_pudge(18, &[(Ab::CONJURE_IMAGE, 4), (Ab::SUNDER, 3)], 1200);
    s.advance(100.ms());

    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tb, 0);
    s.unit(ill).hold();

    // Reduce TB to 20% HP (~248 of 1240) while Conjure Image stays at 100% HP, then Sunder own illusion!
    s.hero(tb).set_pools(20, 100);
    s.advance(50.ms());
    s.hero(tb).cast_on(Ab::SUNDER, ill).until_cast();
    s.observe(tb).hp.assert_in(Interval::data(
        "Sunder own full-HP Conjure Image heals TB to ~100% (1240)",
        1220..=1240,
    ));
}
