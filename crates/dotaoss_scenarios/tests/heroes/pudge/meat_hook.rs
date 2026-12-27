//! Meat Hook (`pudge_meat_hook`) tests for Pudge (`npc_dota_hero_pudge`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, HeroId, TalentSlot, Team};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn meat_hook_ranks_pure_damage_mana_cd_talents_kaya_bkb_and_tp_cancel() {
    // Meat Hook: Pure 150/220/290/360 (+150 L15L TalentSlot::of::<2>() -> 510), mana 120,
    // CD 18/16/14/12s (-4s L20L TalentSlot::of::<4>() -> 8s), range 1300 (+100 Shard -> 1400),
    // pierces BKB (pulls + full Pure dmg), cancels enemy TP Scroll, scales with Kaya (+6% Pure!).
    // L20 Pudge + Energy Booster: INT 16+19*1.8 = 50.2 -> 50 -> max_mana = 75 + 50*12 + 250 = 925.
    let (mut s, [p, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(20)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(500).items([
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_tpscroll",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Ranks 1..4 Pure damage (150/220/290/360), mana (925 - 120 = 805), CD (18/16/14/12s), pull to caster!
    for (exp_dmg, exp_cd_ms) in [
        (150, 18_000u64),
        (220, 16_000),
        (290, 14_000),
        (360, 12_000),
    ] {
        s.hero(p).learn(Ab::MEAT_HOOK, 1).refresh_hero(true, true);
        s.hero(foe)
            .at(arena_east(500))
            .hold()
            .refresh_hero(true, true);
        s.advance(100.ms());
        let mk = s.checkpoint();
        s.hero(p)
            .cast_on(Ab::MEAT_HOOK, arena_east(500))
            .until_damage_on(foe);
        s.observe_damage_since(mk, foe).assert_eq(exp_dmg);
        s.observe(p).mana.assert_in(Interval::data(
            "Meat Hook remaining mana (925-120)",
            802..=808,
        ));
        s.observe(p)
            .ability(Ab::MEAT_HOOK)
            .cooldown
            .assert_in(Interval::data(
                "Meat Hook rank CD",
                Duration::from_millis(exp_cd_ms - 800)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.advance(0.6.s());
        s.observe(foe).pos.assert_within(
            ARENA_WEST,
            Interval::data("Meat Hook drags foe to Pudge", fx(0)..=fx(120)),
        );
    }

    // 2. Pierces BKB (pulls + full Pure 360 dmg) & cancels enemy TP Scroll!
    s.hero(p).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(500))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1200));
    s.advance(0.4.s());
    let mk_bkb = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(500))
        .until_damage_on(foe);
    s.observe_damage_since(mk_bkb, foe).assert_eq(360);
    s.advance(3.2.s());
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "BKB-piercing Hook cancelled TP and pulled foe to Pudge",
            fx(0)..=fx(120),
        ),
    );

    // 3. L15L (+150 dmg -> 510), L20L (-4s CD -> 8s), and Kaya (+6% Pure -> 510*1.06 = 540.6)!
    s.hero(p)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .item("item_kaya")
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(500))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let mk_tal = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(500))
        .until_damage_on(foe);
    s.observe_damage_since(mk_tal, foe)
        .assert_in(Interval::data(
            "R4 + L15L (510) * Kaya (+6% = ~541)",
            538..=544,
        ));
    s.observe(p)
        .ability(Ab::MEAT_HOOK)
        .cooldown
        .assert_in(Interval::data(
            "L20L Meat Hook CD = 8s",
            7200.ms()..=8100.ms(),
        ));
}

#[test]
fn meat_hook_shard_distance_damage_range_ally_save_creeps_ancients_and_linkens_lotus() {
    // Shard: +100 cast range (1400), +20% pull distance bonus Pure dmg (min 10), NO ally CD refund.
    // Ally save: pulls ally without damage or stun.
    // Lane creep & non-Ancient neutral: instant kill; Ancient Black Dragon: passes through untouched.
    // Point-targeted skillshot ignores Linken's Sphere and Lotus Orb!
    let (mut s, [p, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(10)
            .learn(Ab::MEAT_HOOK, 4)
            .shard()
            .item("item_energy_booster"),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, 220)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).level(1).east(1000).items([
            "item_sphere",
            "item_lotus_orb",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(p, Team::Dire, arena_offset(400, -140));
    let ancient = s.spawn_demo_neutral_at(p, NeutralKind::BlackDragon, arena_offset(400, 140));
    s.unit(creep).hold();
    s.unit(ancient).hold();
    s.advance(100.ms());

    // 1. Shard Hook at 1000u ignores Linken's + Lotus AND adds 20% distance bonus (~190 -> 550 Pure)!
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let mk_foe = s.checkpoint();
    let mk_p = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(1000))
        .until_damage_on(foe);
    s.advance(0.9.s());
    s.observe_damage_since(mk_foe, foe)
        .assert_in(Interval::data(
            "Shard R4 Hook at 1000u: 360 + ~190 distance bonus = ~550 Pure",
            535..=570,
        ));
    s.observe_damage_since(mk_p, p).assert_eq(0);
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Shard Hook pulled Linken+Lotus foe to Pudge",
            fx(0)..=fx(120),
        ),
    );

    // 2. Ally save: pulls ally from east(600) with 0 damage, no stun, and full 12s CD (no refund!).
    s.hero(foe).at(arena_east(1400)).hold();
    s.hero(ally).at(arena_east(600)).hold();
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_ally = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(600))
        .until_cast();
    s.advance(1.1.s());
    s.observe_damage_since(mk_ally, ally).assert_eq(0);
    s.observe(ally).stunned.assert_false();
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data("Ally hooked to Pudge", fx(0)..=fx(120)),
    );
    s.observe(p)
        .ability(Ab::MEAT_HOOK)
        .cooldown
        .assert_in(Interval::data(
            "Shard ally hook keeps full 12s CD",
            10.s()..=12.s(),
        ));

    // 3. Lane creep instant-killed; Ancient Black Dragon passes through unharmed!
    s.hero(ally).at(arena_offset(0, 220)).hold();
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_offset(400, -140))
        .until_cast();
    s.advance(0.9.s());
    s.observe(creep).alive.assert_false();

    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    let mk_anc = s.checkpoint();
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_offset(400, 140))
        .until_cast();
    s.advance(1.1.s());
    s.observe(ancient).alive.assert_true();
    s.observe_damage_since(mk_anc, ancient).assert_eq(0);
}

#[test]
fn meat_hook_followthrough_states_latch_release_drag_phasing_and_first_tick_drag() {
    // Preserves and unifies the 4 VScript-clean Meat Hook mechanical parity tests:
    //   1. In-flight followthrough roots, mutes, and disarms Pudge without stunning him.
    //   2. Latch immediately frees Pudge from followthrough (muted=false, rooted=false).
    //   3. Hooked hero is stunned and phased while dragged back.
    //   4. First tick after latch does not teleport-jump the victim.
    let (mut s, [p, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1),
        Seat::dire(HeroId::SVEN).offset(0, 220),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. In-flight followthrough (throwing into empty space east(1300)): rooted+muted+disarmed, NOT stunned!
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(1300))
        .until_cast();
    s.advance(200.ms());
    s.observe(p).muted.assert_true();
    s.observe(p).stunned.assert_false();
    s.observe(p).rooted.assert_true();
    s.observe(p).disarmed.assert_true();
    s.advance(1.6.s());

    // 2. Latch on Sven at east(800): first tick stays at east(800), then Pudge is freed and Sven is stunned+phased!
    s.hero(p).refresh_hero(true, true);
    s.hero(foe).at(arena_east(800)).hold();
    s.advance(100.ms());
    s.hero(p)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_damage_on(foe);
    s.advance(33.ms());
    s.observe(foe).pos.assert_eq(arena_east(800));
    s.advance(167.ms());
    s.observe(p).muted.assert_false();
    s.observe(p).rooted.assert_false();
    s.observe(foe).stunned.assert_true();
    s.observe(foe).phased.assert_true();
}

/// Meat Hook drags its victim right in front of Pudge clear of his 24+24=48u hero hull without
/// displacing Pudge (without pinning Source 2's +29u radial clear-space search constant).
#[test]
fn meat_hook_sets_its_victim_down_clear_in_front_of_pudge() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(7)
            .learn(Ab::MEAT_HOOK, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .level(10)
            .east(500)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(500))
        .until_damage_on(foe);
    // Control: hooked where he stood.
    s.observe(foe).pos.assert_eq(arena_east(500));
    s.advance(1.s());
    s.observe(pudge).pos.assert_within(
        ARENA_WEST,
        Interval::data("Pudge stays at cast spot", fx(0)..=fx(8)),
    );
    s.observe(foe).pos.assert_outside(ARENA_WEST, fx(40));
    s.observe(foe).pos.assert_within(
        arena_east(62),
        Interval::data("clear in front of Pudge (42..=82u)", fx(0)..=fx(20)),
    );
}

#[test]
#[ignore = "pv3 RED: the Shard bonus counts 950 units for an enemy 1000 away instead of 880: \
            damage live 536, Rust 550"]
fn meat_hook_shard_bonus_is_20_percent_of_880_units_for_an_enemy_1000_away() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(10).learn(Ab::MEAT_HOOK, 4),
        Seat::dire(HeroId::LINA).east(1000).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Control: 360 without the Shard, at the same distance.
    let plain = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1000))
        .until_damage_on(foe);
    s.advance(1.s());
    s.observe_damage_since(plain, foe).assert_eq(360);

    s.hero(pudge).shard().refresh_hero(true, true);
    s.hero(foe)
        .refresh_hero(true, true)
        .at(arena_east(1000))
        .hold();
    s.advance(100.ms());
    let cast = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1000))
        .until_damage_on(foe);
    s.advance(1.s());
    // 360 of the hook and 20% of the way it flew until it touched her.
    s.observe_damage_since(cast, foe)
        .assert_in(Interval::data("360 + 0.2 * 880", 536..=536));
}

#[test]
#[ignore = "pv3 RED: Meat Hook aborts if Pudge dies mid-flight; live 7029 lands for 360 pure (control alive=360), dotaoss 0"]
fn meat_hook_continues_and_damages_target_when_pudge_dies_mid_flight() {
    // Positive control: while Pudge stays alive, R4 Meat Hook at 800u deals 360 Pure damage.
    // Failing contract: when Pudge is killed mid-flight, live Dota 7029 lets the hook finish its
    // flight and deal 360 Pure damage, while dotaoss despawns the hook immediately (0 damage).
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(7).learn(Ab::MEAT_HOOK, 4),
        Seat::dire(HeroId::AXE)
            .east(800)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: alive Pudge hook lands for 360 Pure.
    let m0 = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_damage_on(foe);
    s.advance(1.0.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::MEAT_HOOK)
        .assert_eq(360);

    // Reset, throw hook again, then kill Pudge mid-flight (~200ms after cast -> hook ~290u out).
    s.hero(pudge).refresh_hero(true, true);
    s.hero(foe).at(arena_east(800)).refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_cast();
    s.advance(150.ms());
    s.set_hp(pudge, 100);
    s.hero(foe)
        .damage_on(pudge, 500, dotaoss_proto::DamageKind::Pure);
    s.advance(1.2.s());
    s.observe(pudge).alive.assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MEAT_HOOK)
        .assert_eq(360);
}
