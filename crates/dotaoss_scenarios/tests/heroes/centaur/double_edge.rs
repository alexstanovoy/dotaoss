//! Double Edge (`centaur_double_edge`): ranks 1–4 STR scaling, L15R +25% STR talent, non-lethal
//! Magical self-damage (BKB), fractional STR RED, AoE radius & Gleipnir, Linken's/Lotus, and Shard
//! (pre-damage linear STR stacking up to 5 stacks, 12s duration, dispellability RED, creep slow RED,
//! enemy illusions, and BKB).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{cw_passive_vs_axe, fx};

#[test]
fn double_edge_ranks_1_to_4_l15r_nonlethal_self_damage_and_cd() {
    // KV 7029 `centaur_double_edge`:
    //   edge_damage:     120 / 190 / 260 / 330
    //   strength_damage: 60% / 85% / 110% / 135% (+25% L15R `special_bonus_unique_centaur_4` -> 160%)
    //   mana: 0, CD: 3.5s, cast point: 0.25s, range: 175
    // Use L1 Centaur + 2x Heart (STR = 28 + 80 = 108.0 exact integer, no fractional drift!).
    let (mut s, [c, axe]) = cw_passive_vs_axe(15, &[(Ab::DOUBLE_EDGE, 1)], 150);
    s.hero(c).item(ItemId::HEART); // L15 STR = 88.2 + 40 = 128.2
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // R1: 120 + 0.60 * 128.2 = 196.92 -> * 0.7275 = 143.26 (live 144 / dotaoss 143; fractional RED below).
    let m1 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "R1 Double Edge on L1 Axe (143 dotaoss / 144 live)",
            143..=144,
        ));
    s.observe(c).mana.assert_eq(519);
    s.observe(c)
        .ability(Ab::DOUBLE_EDGE)
        .cooldown
        .assert_in(Interval::data("Double Edge 3.5s CD", 3.3.s()..=3.5.s()));
    s.observe_damage_since(m1, c)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "R1 Double Edge self-damage on L15 Centaur (196.92 * 0.70325 = 138.5)",
            137..=140,
        ));

    // R2: 190 + 0.85 * 128.2 = 298.97 -> * 0.7275 = 217.50 (217 dotaoss / 218 live).
    s.hero(c).learn(Ab::DOUBLE_EDGE, 1).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "R2 Double Edge on L1 Axe (217 dotaoss / 218 live)",
            217..=218,
        ));

    // R3: 260 + 1.10 * 128.2 = 401.02 -> * 0.7275 = 291.74 -> 292 in both engines!
    s.hero(c).learn(Ab::DOUBLE_EDGE, 1).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m3, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_eq(292);

    // R4 + L15R (`special_bonus_unique_centaur_4`, +25% -> 160% STR):
    // 330 + 1.60 * 128.2 = 535.12 -> * 0.7275 = 389.30 -> 390!
    // Set Centaur HP to 1% (~27 HP) -> self-damage (~376) MUST leave Centaur alive at 1 HP!
    s.hero(c)
        .learn(Ab::DOUBLE_EDGE, 1)
        .talent("special_bonus_unique_centaur_4")
        .refresh_hero(true, true)
        .set_pools(1, 100);
    let m4 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m4, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "R4+L15R Double Edge on L1 Axe (535.12 * 0.7275 = 389.3)",
            389..=390,
        ));
    s.observe(c).alive.assert_true();
    s.observe(c).hp.assert_in(Interval::data(
        "Non-lethal self-damage floor 1 HP (+1 tick regen)",
        1..=3,
    ));

    // Self-damage is reduced by BKB (+60% MR) on Centaur!
    s.hero(c)
        .item("item_black_king_bar")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(c).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    // STR 128.2 + 10 (BKB) = 138.2 -> raw = 330 + 1.60 * 138.2 = 551.12;
    // L15 Centaur MR with BKB: keep 28.13% -> ~155 self dmg!
    s.observe_damage_since(m_bkb, c)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "R4+L15R self-damage under BKB (~155)",
            154..=156,
        ));
}

#[test]
#[ignore = "pv3 RED: Double Edge keeps the fractional `strength_damage% x STR` part before magic-resist mitigation in Dota 7029 (live: L1 R1 100, L15+Heart R1 144 & R2 218 on L1 Axe; dotaoss integer-truncates the raw damage: 99, 143 & 217)"]
fn double_edge_keeps_fractional_strength_damage_before_mitigation() {
    // Raw damage = edge_damage + strength_damage% x STR, Magical on L1 Axe (72.75% keep, ceiled).
    // dotaoss (`centaur.rs` `cast_double_edge`) integer-divides the STR part, dropping its fraction
    // even for a whole STR value:
    //   L1 (STR 28 whole)     R1: 120 + 0.60 x 28    = 136.80 -> live 99.52 -> 100; dotaoss 136 -> 99.
    //   L15 + Heart (128.2)   R1: 120 + 0.60 x 128.2 = 196.92 -> live 143.26 -> 144; dotaoss 196 -> 143.
    //                         R2: 190 + 0.85 x 128.2 = 298.97 -> live 217.50 -> 218; dotaoss 298 -> 217.
    // Control: R3 260 + 1.10 x 128.2 = 401.02 -> 291.74 -> 292 in both engines (401 x 0.7275 = 291.73).
    let (mut s, [c, axe]) = cw_passive_vs_axe(1, &[(Ab::DOUBLE_EDGE, 1)], 150);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "L1 (STR 28) R1 136.8 raw on L1 Axe = 100",
            100..=100,
        ));

    s.hero(c)
        .level(15)
        .item(ItemId::HEART)
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "L15 + Heart R1 196.92 raw on L1 Axe = 144",
            144..=144,
        ));

    s.hero(c).learn(Ab::DOUBLE_EDGE, 1).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "L15 + Heart R2 298.97 raw on L1 Axe = 218",
            218..=218,
        ));

    s.hero(c).learn(Ab::DOUBLE_EDGE, 1).refresh_hero(true, true);
    let m3 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m3, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "control: L15 + Heart R3 401.02 raw on L1 Axe = 292 in both engines",
            292..=292,
        ));
}

#[test]
#[ignore = "pv3 RED: five Shard Double Edge stacks add 5 x 12% of the fractional STR in Dota 7029 (live: L15 + Heart STR 128.2 + 76.92 = 205.12 -> max_hp 4300; dotaoss truncates each stack to 15.3 STR -> 204.7 -> 4280)"]
fn double_edge_shard_five_stacks_add_sixty_percent_of_fractional_strength() {
    // L15 Centaur + Heart: STR 88.2 + 40 = 128.2 -> max_hp 200 + 128 x 20 = 2760 in both engines.
    // Each enemy hero hit adds +12% of base STR (15.384) for 12s, up to 5 stacks:
    //   Control 1 stack: 128.2 + 15.384 = 143.58 -> 200 + 143 x 20 = 3060 in both engines.
    //   5 stacks: 128.2 + 76.92 = 205.12 -> 4300 live; dotaoss (`gain_double_edge_strength`) keeps
    //   each stack in whole STR tenths (15.3) -> 128.2 + 76.5 = 204.7 -> 4280.
    let (mut s, [c, axe]) = cw_passive_vs_axe(15, &[(Ab::DOUBLE_EDGE, 4)], 150);
    s.hero(c).shard().item(ItemId::HEART);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(2760);

    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe(c).max_hp.assert_in(Interval::data(
        "control: 1 stack STR 143.58 -> 3060",
        3060..=3060,
    ));

    for _ in 0..4 {
        s.hero(c).refresh_hero(true, true);
        s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    }
    s.observe(c).max_hp.assert_in(Interval::data(
        "5 stacks STR 128.2 + 5 x 15.384 = 205.12 -> 4300",
        4300..=4300,
    ));
}

#[test]
fn double_edge_aoe_radius_gleipnir_creeps_linkens_and_lotus() {
    // Bare radius 220 + hull 24 = 244u around primary target: hits 230u (east 380), misses 274u (offset(410, 90) so hulls don't overlap!).
    // Gleipnir (+75 -> 295 + 24 = 319u): hits 300u (east 450), misses 347u (offset(485, 90)).
    // Linken's Sphere blocks Double Edge completely; Lotus Orb reflects Double Edge onto Centaur!
    let (mut s, [c, primary, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(7)
            .learn(Ab::DOUBLE_EDGE, 4),
        Seat::dire(HeroId::AXE)
            .east(150)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(380).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(410, 90)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L7 Centaur STR = 53.8 -> raw = 330 + 1.35 * 53.8 = 402.63.
    let m1 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, primary).until_cast();
    s.observe_damage_since(m1, primary)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data("bare R4 primary Axe (~293)", 292..=294));
    s.observe_damage_since(m1, near_foe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "bare R4 splash Pudge at 230u (~294)",
            293..=295,
        ));
    s.observe_damage_since(m1, far_foe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_eq(0);

    // Gleipnir (+75 -> 295 + 24 = 319u): hits 300u (east 450), misses 347u (offset(485, 90)).
    s.hero(near_foe).at(arena_east(450)).hold();
    s.hero(far_foe).at(offset(arena_east(485), 0, 90)).hold();
    s.hero(c).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, primary).until_cast();
    s.observe_damage_since(m2, near_foe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "Gleipnir R4 splash Pudge at 300u (~294)",
            293..=295,
        ));
    s.observe_damage_since(m2, far_foe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_eq(0);

    // Linken's Sphere on primary blocks Double Edge completely (primary, splash, AND self-damage = 0).
    s.hero(near_foe).at(arena_east(300)).hold();
    s.hero(primary).item(ItemId::LINKENS_SPHERE);
    s.hero(c).refresh_hero(true, true);
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, primary).until_cast();
    s.observe_damage_since(m3, primary)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_eq(0);
    s.observe_damage_since(m3, near_foe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_eq(0);
    s.observe_damage_since(m3, c)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_eq(0);
    s.observe(primary)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD popped",
            13.0.s()..=14.0.s(),
        ));

    // Lotus Orb reflects Double Edge onto Centaur (uses Axe's STR!).
    s.hero(primary)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(150))
        .item(ItemId::LOTUS_ORB);
    s.hero(c).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(primary)
        .use_item_on(ItemId::LOTUS_ORB, primary)
        .until_cast();
    let m4 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, primary).until_cast();
    s.observe_damage_since(m4, c)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "Centaur self-dmg + Lotus-reflected Axe Double Edge (608 in both engines)",
            606..=610,
        ));
}

#[test]
fn double_edge_shard_str_pre_damage_linear_cap_illusions_and_bkb() {
    // Shard (`centaur_double_edge`):
    //   +12% STR per enemy hero hit (max 5 stacks, 12s duration), applied BEFORE damage,
    //   scales linearly off base STR (each stack adds the same STR delta!).
    //   -25% MS slow for 2s (Basic dispellable).
    //   Enemy Manta illusions do NOT grant STR stacks (and DO receive slow).
    //   BKB'd enemy takes 40% dmg, grants STR stack, and receives dormant slow.
    let (mut s, [c, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(15)
            .learn(Ab::DOUBLE_EDGE, 4)
            .shard()
            .item(ItemId::HEART), // L15 STR 88.2 + 40 = 128.2 -> max_hp = 200 + 128*20 = 2760
        Seat::dire(HeroId::AXE)
            .east(150)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::PUDGE)
            .east(1200)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Baseline L15 + Heart max_hp = 2760 (STR 128.2).
    s.observe(c).max_hp.assert_eq(2760);

    // 1st cast on Axe: +12% of 128.2 = +15.38 STR -> total STR 143.58 -> max_hp = 200 + 143*20 = 3060!
    // Axe has Manta (+6% MS) - 25% slow = 315 * 0.81 = 255.15!
    // Pre-damage STR 143.58 -> raw = 330 + 1.35 * 143.58 = 523.8 -> * 0.7275 = 381!
    let m1 = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe(c).has_effect(Ef::DOUBLE_EDGE_BUFF).assert_true();
    s.observe(axe)
        .has_effect(Ef::DOUBLE_EDGE_SLOW)
        .assert_true();
    s.observe(axe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 81, 100));
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "Shard 1-stack pre-damage Double Edge on Manta Axe (374 dotaoss / 375 live; fractional STR RED)",
            374..=375,
        ));
    s.observe(c).max_hp.assert_eq(3060);

    // Basic dispel removes DOUBLE_EDGE_SLOW on Axe.
    s.dispel(axe, false, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::DOUBLE_EDGE_SLOW)
        .assert_false();

    // 4 more casts on Axe -> 5 stacks (+60% of 128.2 = +76.92 STR -> 205.12 -> max_hp 4300 live;
    // dotaoss 4280 pinned in `double_edge_shard_five_stacks_add_sixty_percent_of_fractional_strength`).
    // A 6th cast must stay at the same max_hp.
    for _ in 0..4 {
        s.hero(c).refresh_hero(true, true);
        s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    }
    s.observe(c).max_hp.assert_in(Interval::data(
        "5 Shard stacks (+60% of 128.2 STR: dotaoss 4280 / live 4300; double_edge_shard_five_stacks_add_sixty_percent_of_fractional_strength RED)",
        4280..=4300,
    ));
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe(c).max_hp.assert_in(Interval::data(
        "6th cast capped at 5 Shard stacks (dotaoss 4280 / live 4300; five-stacks STR RED)",
        4280..=4300,
    ));

    // Wait 12.5s for Shard STR buff to expire back to 2760.
    s.advance(12.5.s());
    s.observe(c).has_effect(Ef::DOUBLE_EDGE_BUFF).assert_false();
    s.observe(c).max_hp.assert_eq(2760);

    // Enemy Manta illusion does NOT grant Shard STR stack, DOES receive DOUBLE_EDGE_SLOW!
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(axe, 0);
    s.hero(axe).at(arena_east(1050)).hold();
    s.unit(ill).at(arena_east(150)).hold();
    s.advance(100.ms());
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, ill).until_cast();
    s.observe(c).has_effect(Ef::DOUBLE_EDGE_BUFF).assert_false();
    s.observe(c).max_hp.assert_eq(2760);
    s.observe_unit(ill)
        .has_effect(Ef::DOUBLE_EDGE_SLOW)
        .assert_true();

    // Against BKB'd Pudge: deals 40% dmg (~153), still grants Centaur STR buff + dormant slow!
    s.unit(ill).at(arena_east(850)).hold();
    s.hero(pudge).at(arena_east(150)).hold();
    s.advance(100.ms());
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.hero(c).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, pudge).until_cast();
    s.observe(c).has_effect(Ef::DOUBLE_EDGE_BUFF).assert_true();
    s.observe(pudge)
        .has_effect(Ef::DOUBLE_EDGE_SLOW)
        .assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(280));
    s.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "Shard R4 Double Edge vs BKB'd L1 Pudge (523.8 * 0.292 = 153)",
            152..=154,
        ));
}

#[test]
#[ignore = "pv3 RED: Shard Double Edge applies its -25% slow to enemy creeps in Dota 7029 (live: creep has modifier_centaur_doubleedge_slow & 243.75 MS, dotaoss: false & 325 MS)"]
fn double_edge_shard_slows_enemy_creeps() {
    // Control: enemy hero Axe receives DOUBLE_EDGE_SLOW in both engines.
    // Enemy melee creep also receives DOUBLE_EDGE_SLOW (-25% MS: 325 -> 243.75) in live Dota 7029,
    // whereas dotaoss restricts the slow to `self.is_hero(enemy)` (centaur.rs:235 -> false, 325 MS).
    let (mut s, [c, axe]) = cw_passive_vs_axe(15, &[(Ab::DOUBLE_EDGE, 4)], 150);
    s.hero(c).shard();
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    let creep = s.spawn_demo_melee_creep(c, Team::Dire, offset(arena_east(150), 0, -90));
    s.advance(100.ms());
    s.unit(creep).hold();

    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    // Control: Axe slowed in both engines.
    s.observe(axe)
        .has_effect(Ef::DOUBLE_EDGE_SLOW)
        .assert_true();
    // Creep slowed in live Dota 7029 (dotaoss: false / 325).
    s.observe_unit(creep)
        .has_effect(Ef::DOUBLE_EDGE_SLOW)
        .assert_true();
    s.observe_unit(creep)
        .move_speed
        .assert_eq(Fixed::from_ratio(325 * 75, 100));
}

#[test]
#[ignore = "pv3 RED: Shard Double Edge STR buff is Basic-dispellable in Dota 7029 (live: has_effect=false & max_hp returns to 2760 after Basic enemy dispel, dotaoss: true & 3060)"]
fn double_edge_shard_str_buff_is_basic_dispellable() {
    // Control: casting Shard Double Edge on Axe grants DOUBLE_EDGE_BUFF (2760 -> 3060 max_hp) in both engines.
    // Basic enemy dispel (`dispel(c, false, true)`) removes DOUBLE_EDGE_BUFF in live Dota 7029,
    // whereas dotaoss marks it `CoreDispel::No` (centaur.rs:200 -> stays active at 3060).
    let (mut s, [c, axe]) = cw_passive_vs_axe(15, &[(Ab::DOUBLE_EDGE, 4)], 150);
    s.hero(c).shard().item(ItemId::HEART);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(c).max_hp.assert_eq(2760);

    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    // Control: buff granted in both engines.
    s.observe(c).has_effect(Ef::DOUBLE_EDGE_BUFF).assert_true();
    s.observe(c).max_hp.assert_eq(3060);

    // Basic enemy dispel removes it in live Dota 7029 (dotaoss keeps it).
    s.dispel(c, false, true);
    s.advance(100.ms());
    s.observe(c).has_effect(Ef::DOUBLE_EDGE_BUFF).assert_false();
    s.observe(c).max_hp.assert_eq(2760);
}

#[test]
fn double_edge_base_check_against_l1_axe_and_pudge() {
    // Bare L1 Centaur (STR 28) R1 Double Edge cast on L1 Axe splashes L1 Pudge at 90u:
    // raw 120 + 0.60 x 28 = 136.8 -> Pudge (73% keep): 99.86 -> 100 in both engines (dotaoss 136 -> 99.28 -> 100).
    // (The primary Axe's 100 live / 99 dotaoss is pinned in `double_edge_keeps_fractional_strength_damage_before_mitigation`.)
    let (mut s, [c, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR).learn(Ab::DOUBLE_EDGE, 1),
        Seat::dire(HeroId::AXE).east(150).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(150, 90)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(c).cast_on(Ab::DOUBLE_EDGE, axe).until_cast();
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::DOUBLE_EDGE)
        .assert_in(Interval::data(
            "L1 Centaur R1 Double Edge splash on L1 Pudge (136.8 * 0.73 = 99.86 -> 100)",
            100..=100,
        ));
}
