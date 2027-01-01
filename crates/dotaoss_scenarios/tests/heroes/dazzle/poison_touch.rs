//! Poison Touch (Q) ranks, timelines, cone/Gleipnir AoE, refresh/bonus_slow, talents, SR, dispels,
//! Linken's/Lotus/BKB/Blink, and Kaya drop scenarios for Dazzle.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{dazzle_passive_vs_axe, dazzle_vs_axe, fx, land_hits, use_bkb};

#[test]
fn dazzle_poison_touch_all_ranks_mana_cd_slow_and_periodic_ticks() {
    // Poison Touch R1..R4:
    // mana: 125/130/135/140, cd: 24/21/18/15, slow: -13/-16/-19/-22%,
    // dps: 16/28/40/52 Physical (1.0s interval), duration: 3.5/5.0/6.5/8.0s.
    // L10 Dazzle max_mana = 723 (+250 Energy Booster = 973); Weave = -2.0 on Axe (3.0 -> 1.0 armor).
    // Checkpoint is taken 0.2s after impact so periodic ticks t=1,2,3 are checked cleanly here
    // (the missing immediate t=0 impact tick in dotaoss is pinned in `dazzle_poison_touch_impact_deals_immediate_t0_tick_all_ranks`).
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(10, &[], 350);
    s.hero(dazzle).item("item_energy_booster");
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(dazzle).max_mana.assert_eq(973);

    let ranks: [(u8, i32, u64, i32, i32, u64); 4] = [
        // (rank, mana, cd_s, slow_pct, per_tick_at_1_armor, dur_ms)
        (1, 125, 24, 13, 16, 3500),
        (2, 130, 21, 16, 27, 5000),
        (3, 135, 18, 19, 38, 6500),
        (4, 140, 15, 22, 50, 8000),
    ];

    for (_rank, mana, cd_s, slow_pct, per_tick, dur_ms) in ranks {
        s.hero(dazzle)
            .learn(Ab::POISON_TOUCH, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        s.hero(dazzle)
            .cast_on(Ab::POISON_TOUCH, foe)
            .until_effect(foe, Ef::POISON_TOUCH);

        s.observe(dazzle).mana.assert_in(Interval::data(
            "Poison Touch mana remaining from 973 with ~0.5s regen",
            (973 - mana)..=(973 - mana + 4),
        ));
        s.observe(dazzle)
            .ability(Ab::POISON_TOUCH)
            .cooldown
            .assert_in(Interval::data(
                "Poison Touch cooldown right after projectile impact (~0.3s flight)",
                (cd_s * 1000 - 500).ms()..=(cd_s * 1000).ms(),
            ));

        // Exact base slow on L1 Axe (315 MS).
        s.observe(foe)
            .move_speed
            .assert_eq(Fixed::from_ratio(315 * (100 - slow_pct), 100));

        // Take checkpoint after impact (t = 0.2s) and verify 3 mid-beat periodic ticks (t=1.25s, 2.25s, 3.25s).
        s.advance(200.ms());
        let m_post = s.checkpoint();

        s.advance(1.05.s());
        s.observe_damage_since(m_post, foe)
            .by_ability(Ab::POISON_TOUCH)
            .assert_in(Interval::data(
                "t=1s periodic Poison Touch tick",
                (per_tick - 2)..=(per_tick + 1),
            ));

        s.advance(1.0.s());
        s.observe_damage_since(m_post, foe)
            .by_ability(Ab::POISON_TOUCH)
            .assert_in(Interval::data(
                "t=1s+2s periodic Poison Touch ticks",
                (per_tick * 2 - 3)..=(per_tick * 2 + 2),
            ));

        s.advance(1.0.s());
        s.observe_damage_since(m_post, foe)
            .by_ability(Ab::POISON_TOUCH)
            .assert_in(Interval::data(
                "t=1s+2s+3s periodic Poison Touch ticks",
                (per_tick * 3 - 4)..=(per_tick * 3 + 3),
            ));

        // Wait past full expiry and verify debuff ends.
        s.advance((dur_ms - 2800).ms());
        s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();

        // Wait for Weave (7.9s at L10) to expire so next rank starts clean at 0 Weave stacks.
        s.advance(8.5.s());
        s.observe(foe)
            .has_effect(Ef::INNATE_WEAVE_ARMOR)
            .assert_false();
    }
}

#[test]
fn dazzle_poison_touch_impact_deals_immediate_t0_tick_all_ranks() {
    // Positive controls: R1..R4 base slow (-13/-16/-19/-22%) and full expiry.
    // At t = 0.07s after impact it deals 14/24/34/45 Physical damage (at pre-Weave 3.0 armor),
    // so the mid-beat t=2.5s read holds 3 ticks (t=0/1/2).
    // (Full-duration totals are NOT asserted: R2's final tick lands exactly on its 5.0s expiry and live
    // drops it in 1 of 3 runs, 159/159/132.)
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(10, &[], 350);
    s.hero(dazzle).item("item_energy_booster");
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    for (slow_pct, t0_dmg, mid_lo, mid_hi, dur_ms) in [
        (13i32, 14i32, 45i32, 47i32, 3500u64),
        (16, 24, 77, 79, 5000),
        (19, 34, 109, 111, 6500),
        (22, 45, 144, 146, 8000),
    ] {
        s.hero(dazzle)
            .learn(Ab::POISON_TOUCH, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(dazzle)
            .cast_on(Ab::POISON_TOUCH, foe)
            .until_effect(foe, Ef::POISON_TOUCH);
        // Positive control: exact base slow on 315 MS Axe.
        s.observe(foe)
            .move_speed
            .assert_eq(Fixed::from_ratio(315 * (100 - slow_pct), 100));

        s.advance(70.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::POISON_TOUCH)
            .assert_in(Interval::data(
                "immediate t=0 Poison Touch impact tick (live 14/24/34/45)",
                (t0_dmg - 1)..=(t0_dmg + 1),
            ));

        s.advance(2430.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::POISON_TOUCH)
            .assert_in(Interval::data(
                "mid-beat t=2.5s: 3 live ticks t=0/1/2 (act 46/78/110/145 in 2 runs; SOFT 2 ticks 32/54/76/100)",
                mid_lo..=mid_hi,
            ));

        s.advance((dur_ms - 2200).ms());
        s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();

        s.advance(8.5.s());
        s.observe(foe)
            .has_effect(Ef::INNATE_WEAVE_ARMOR)
            .assert_false();
    }
}

#[test]
fn dazzle_poison_touch_cast_range_boundaries_and_aether_lens() {
    // R1 cast_range = 500, R4 cast_range = 800; Aether Lens adds +225 (1025).
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(7, &[(Ab::POISON_TOUCH, 1)], 480);

    // Inside R1 500u: casts without walking.
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);

    // Outside R1 500u (at 620u): dispel previous debuff, must walk east (~72..120u) before casting.
    s.hero(foe).dispel(true, false).at(arena_east(620));
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(dazzle).pos.assert_within(
        arena_east(90),
        Interval::data(
            "walked ~72..120u east to enter R1 500u range",
            fx(0)..=fx(45),
        ),
    );

    // At R4 (800u): casts at 780u without walking; at 980u needs Aether Lens (+225 -> 1025u).
    s.hero(foe).dispel(true, false).at(arena_east(780));
    s.hero(dazzle)
        .at(ARENA_WEST)
        .hold()
        .learn(Ab::POISON_TOUCH, 3)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);

    s.hero(foe).dispel(true, false).at(arena_east(980));
    s.hero(dazzle)
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(dazzle).pos.assert_eq(ARENA_WEST);
}

#[test]
fn dazzle_poison_touch_cone_targets_cap_and_boundary() {
    // R1 targets = 2, end_distance = 600, start_radius = 200, end_radius = 300.
    // Orient cone NORTH from (0, -250) toward (0, +50) inside ARENA_WEST's verified clear ground.
    let origin = offset(ARENA_WEST, 0, -250);
    let (mut s, [dazzle, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .at(origin)
            .level(7)
            .skills(&[(Ab::POISON_TOUCH, 1)]),
        Seat::dire(HeroId::AXE).at(offset(origin, 0, 300)).level(1),
    ])
    .passive()
    .build();
    let c1 = s.spawn_demo_melee_creep(dazzle, Team::Dire, offset(origin, 70, 400));
    let c2 = s.spawn_demo_melee_creep(dazzle, Team::Dire, offset(origin, -70, 480));
    let c_out = s.spawn_demo_melee_creep(dazzle, Team::Dire, offset(origin, 380, 400));
    s.advance(100.ms());

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.advance(450.ms());
    s.observe(c1).has_effect(Ef::POISON_TOUCH).assert_true();
    s.observe(c2).has_effect(Ef::POISON_TOUCH).assert_false();
    s.observe(c_out).has_effect(Ef::POISON_TOUCH).assert_false();

    // Rank 2 raises targets to 4 -> hits foe + c1 + c2, still misses c_out.
    s.hero(dazzle)
        .learn(Ab::POISON_TOUCH, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(c2, Ef::POISON_TOUCH);
    s.advance(300.ms());
    s.observe(c2).has_effect(Ef::POISON_TOUCH).assert_true();
    s.observe(c_out).has_effect(Ef::POISON_TOUCH).assert_false();
}

#[test]
fn dazzle_poison_touch_bare_cone_edge_misses_at_290u() {
    // At R2 (targets=4, end_distance=700, start_radius=200, end_radius=300), at dy=400 bare
    // half-width = 257.1u (+24u creep hull = 281.1u): held c_in at dx=200 hits, held c_edge at
    // dx=290 misses bare (Gleipnir widening is tracked by `dazzle_poison_touch_cone_end_radius_widens_with_aoe_bonus`).
    let origin = offset(ARENA_WEST, 0, -250);
    let (mut s, [dazzle, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .at(origin)
            .level(7)
            .skills(&[(Ab::POISON_TOUCH, 2)]),
        Seat::dire(HeroId::AXE).at(offset(origin, 0, 300)).level(1),
    ])
    .passive()
    .build();
    let c_in = s.spawn_demo_melee_creep(dazzle, Team::Dire, offset(origin, 200, 400));
    let c_edge = s.spawn_demo_melee_creep(dazzle, Team::Dire, offset(origin, 290, 400));
    s.unit(c_in).hold();
    s.unit(c_edge).hold();
    s.advance(100.ms());

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(c_in, Ef::POISON_TOUCH);
    s.advance(350.ms());
    s.observe(c_in).has_effect(Ef::POISON_TOUCH).assert_true();
    s.observe(c_edge)
        .has_effect(Ef::POISON_TOUCH)
        .assert_false();
}

#[test]
fn dazzle_poison_touch_attack_refresh_integer_slow_and_negative_controls() {
    // R2: slow = -16%, bonus_slow = -3.0%, duration = 5.0s.
    // 2 Dazzle attacks -> -22% slow (315 * 0.78 = 245.7) and duration refreshed past original 5.0s!
    // Negative control: Dazzle Manta illusion attack does NOT refresh/add slow.
    let (mut s, [dazzle, foe]) = dazzle_vs_axe(7, &[(Ab::POISON_TOUCH, 2)], 300);
    s.hero(dazzle).item("item_moon_shard").item(ItemId::MANTA);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 84, 100));

    s.hero(dazzle).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu = s.illusion(dazzle, 0);
    let illu1 = s.illusion(dazzle, 1);
    s.unit(illu).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());
    s.unit(illu).attack(foe).until_hit_on(foe);
    s.unit(illu).stop();
    s.advance(100.ms());
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 84, 100));

    s.advance(2.5.s());
    land_hits(&mut s, dazzle, foe, 2);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 78, 100));
    s.advance(3.5.s());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_true();
    s.advance(2.0.s());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();
}

#[test]
fn dazzle_poison_touch_fractional_bonus_slow_r1() {
    // Positive control: R1 base -13% slow on 315 MS Axe = 274.05.
    // After 1 attack the slow is -15.5% (266.175), not a whole -15% (267.75).
    let (mut s, [dazzle, foe]) = dazzle_vs_axe(7, &[(Ab::POISON_TOUCH, 1)], 300);
    s.hero(dazzle).item("item_moon_shard");
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 87, 100));

    land_hits(&mut s, dazzle, foe, 1);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 845, 1000));
}

#[test]
fn dazzle_poison_touch_ally_attack_does_not_refresh() {
    // Verified on live Dota 7029: only Dazzle's own attacks refresh Poison Touch & add bonus_slow.
    let (mut s, [dazzle, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .skills(&[(Ab::POISON_TOUCH, 2)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .level(1)
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(320)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 84, 100));

    land_hits(&mut s, ally, foe, 2);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 84, 100));
}

#[test]
fn dazzle_poison_touch_missed_attack_does_not_refresh_or_slow() {
    // Blinded Dazzle (Tinker Laser 100% blind) misses attack -> no bonus_slow added.
    let (mut s, [dazzle, foe, tinker]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .skills(&[(Ab::POISON_TOUCH, 4)])
            .item("item_moon_shard")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::TINKER)
            .east(400)
            .level(7)
            .skills(&[(Ab::LASER, 4)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 78, 100));

    s.hero(tinker).cast_on(Ab::LASER, dazzle).until_cast();
    s.advance(100.ms());
    s.hero(dazzle).attack(foe);
    s.advance(600.ms());
    s.hero(dazzle).stop();
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 78, 100));
}

#[test]
fn dazzle_poison_touch_talents_l10r_l15r_l25r_and_dispels() {
    // L10R TalentSlot::of::<1>(): -15% slow (R4 -22% -> -37%, 315 * 0.63 = 198.45).
    // L15R TalentSlot::of::<3>(): +50 DPS (R4 52 -> 102 Physical DPS; at L25 Weave -3.5 -> -0.5 armor -> 105/tick).
    // L25R TalentSlot::of::<7>(): undispellable (survives Basic Lotus and Strong Press the Attack).
    let (mut s, [dazzle, foe, lc]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(25)
            .skills(&[(Ab::POISON_TOUCH, 4)])
            .talent(TalentSlot::of::<1>())
            .talent(TalentSlot::of::<3>()),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .east(500)
            .level(7)
            .skills(&[(Ab::PRESS_THE_ATTACK, 4)]),
    ])
    .passive()
    .build();

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 63, 100));
    s.advance(200.ms());
    let m_post = s.checkpoint();
    s.advance(1.05.s());
    s.observe_damage_since(m_post, foe)
        .by_ability(Ab::POISON_TOUCH)
        .assert_in(Interval::data(
            "R4 + L15R (102 DPS) periodic t=1s tick at -0.5 armor (105)",
            103..=107,
        ));

    // Before L25R: Lotus basic dispel removes Poison Touch.
    s.hero(foe)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();

    // Learn L25R: neither Basic dispel (Lotus) nor Strong dispel (Press the Attack) removes Poison Touch.
    s.hero(dazzle)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_true();

    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_true();
}

#[test]
fn dazzle_poison_touch_unaffected_by_status_resistance() {
    // Verified on live Dota 7029: R2 Poison Touch (5.0s) is fixed-duration and unaffected by Status Resistance
    // (Sange & Yasha + Spirit Breaker Bulldoze: still active at 4.5s, expires by 5.4s).
    let (mut s, [dazzle, sb]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .skills(&[(Ab::POISON_TOUCH, 2)]),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(350)
            .level(7)
            .skills(&[(Ab::BULLDOZE, 4)])
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .passive()
    .build();

    s.hero(sb).cast(Ab::BULLDOZE).until_cast();
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, sb)
        .until_effect(sb, Ef::POISON_TOUCH);
    s.advance(4.5.s());
    s.observe(sb).has_effect(Ef::POISON_TOUCH).assert_true();
    s.advance(0.9.s());
    s.observe(sb).has_effect(Ef::POISON_TOUCH).assert_false();
}

#[test]
fn dazzle_poison_touch_blink_disjoint_and_lotus_reflect() {
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(7, &[(Ab::POISON_TOUCH, 4)], 700);
    s.hero(foe)
        .item(ItemId::BLINK_DAGGER)
        .item(ItemId::LOTUS_ORB)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Blink disjoint at 700u (~0.54s projectile flight).
    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe).until_cast();
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1050))
        .until_cast();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();
    s.observe(foe)
        .has_effect(Ef::INNATE_WEAVE_ARMOR)
        .assert_false();

    // 2. Lotus Orb reflects Poison Touch onto Dazzle (foe at 400u).
    s.hero(foe).at(arena_east(400)).refresh_hero(true, true);
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.wait_for_effect(dazzle, Ef::POISON_TOUCH, 1.5.s());
    s.observe(dazzle).has_effect(Ef::POISON_TOUCH).assert_true();
}

#[test]
fn dazzle_poison_touch_linkens_blocks_primary_but_secondary_cone_still_hits() {
    // Positive control: primary foe with Linken's Sphere blocks Poison Touch (false).
    // The secondary cone creep still receives Poison Touch.
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(7, &[(Ab::POISON_TOUCH, 4)], 350);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let c_cone = s.spawn_demo_melee_creep(dazzle, Team::Dire, offset(ARENA_WEST, 450, 80));
    s.advance(100.ms());

    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe).until_cast();
    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();
    s.observe(c_cone).has_effect(Ef::POISON_TOUCH).assert_true();
}

#[test]
fn dazzle_poison_touch_bkb_suppresses_slow_and_dot_damage() {
    // Verified on live Dota 7029 and dotaoss: activating BKB after Poison Touch lands suppresses
    // both the movement slow (245.7 -> 315.0) and periodic Physical DoT damage (0 during BKB).
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(7, &[(Ab::POISON_TOUCH, 4)], 350);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 78, 100));

    use_bkb(&mut s, foe);
    let m = s.checkpoint();
    s.observe(foe).move_speed.assert_eq(fx(315));
    s.advance(1.5.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::POISON_TOUCH)
        .assert_eq(0);
}

#[test]
fn dazzle_poison_touch_kaya_amp_and_mid_flight_drop() {
    // L10 Dazzle max_mana = 723; with Kaya (+16 INT = +192 mana) -> 915.
    // Drop Kaya adjacent mid-flight (assert max_mana returns to 723 before impact!) and check t=1s periodic tick.
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(10, &[(Ab::POISON_TOUCH, 4)], 750);
    s.hero(dazzle).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(dazzle).max_mana.assert_eq(915);

    // 1. With Kaya held: t=1s periodic tick at 1.0 armor with +8% Kaya (~53..55).
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.advance(200.ms());
    let m1 = s.checkpoint();
    s.advance(1.05.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::POISON_TOUCH)
        .assert_in(Interval::data(
            "R4 Poison Touch t=1s tick with Kaya",
            51..=56,
        ));

    // Clean up and drop Kaya adjacent mid-flight before projectile lands.
    s.hero(foe).dispel(true, false);
    s.advance(8.5.s());
    s.hero(dazzle).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe).until_cast();
    s.hero(dazzle)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.wait_for_effect(foe, Ef::POISON_TOUCH, 1.5.s());
    s.observe(dazzle).max_mana.assert_eq(723);
    s.advance(200.ms());
    let m2 = s.checkpoint();
    s.advance(1.05.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::POISON_TOUCH)
        .assert_in(Interval::data(
            "R4 Poison Touch t=1s tick after dropping Kaya mid-flight",
            48..=51,
        ));
}

/// Live 7029: Poison Touch triggers Linken's Sphere and Lotus Orb on projectile IMPACT, not on cast
/// (`dazzle.rs:234` resolves spell block/reflection synchronously on cast instead of on impact).
#[test]
fn dazzle_poison_touch_triggers_linkens_and_lotus_on_impact_not_cast() {
    let (mut s, [dazzle, foe]) = dazzle_passive_vs_axe(7, &[(Ab::POISON_TOUCH, 4)], 700);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.advance(100.ms());

    // 1. Linken's Sphere pops on projectile impact (~538ms flight), not on cast.
    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe).until_cast();
    s.advance(34.ms());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.advance(700.ms());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_gt(10.s());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();

    // 2. Lotus Orb reflects on projectile impact (~538ms outbound + ~538ms return = ~1076ms),
    //    not synchronously on cast (~538ms return).
    let (mut s2, [dazzle2, foe2]) = dazzle_passive_vs_axe(7, &[(Ab::POISON_TOUCH, 4)], 700);
    s2.hero(foe2).item("item_lotus_orb");
    s2.advance(100.ms());
    s2.hero(foe2)
        .use_item_on("item_lotus_orb", foe2)
        .until_cast();
    s2.hero(dazzle2)
        .cast_on(Ab::POISON_TOUCH, foe2)
        .until_cast();
    // At +700ms after cast, outbound hit just happened (~538ms), so the reflected projectile
    // has NOT arrived back at Dazzle yet (~1076ms total). Cast-time reflection hits at ~538ms!
    s2.advance(700.ms());
    s2.observe(dazzle2)
        .has_effect(Ef::POISON_TOUCH)
        .assert_false();
    s2.advance(700.ms());
    s2.observe(dazzle2)
        .has_effect(Ef::POISON_TOUCH)
        .assert_true();
}

/// Live 7029 regression guard (`R4-081` already handled by `enemies_in_cone`'s `Radius::aoe`):
/// Poison Touch cone `start_radius` / `end_radius` widen with AoE bonus (Gleipnir +60), hitting
/// a held creep at `(290, 400)` that bare Poison Touch misses.
#[test]
fn dazzle_poison_touch_cone_end_radius_widens_with_aoe_bonus() {
    let origin = offset(ARENA_WEST, 0, -250);
    let (mut s, [dazzle, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .at(origin)
            .level(7)
            .skills(&[(Ab::POISON_TOUCH, 2)]),
        Seat::dire(HeroId::AXE).at(offset(origin, 0, 300)).level(1),
    ])
    .passive()
    .build();
    let c_edge = s.spawn_demo_melee_creep(dazzle, Team::Dire, offset(origin, 290, 400));
    s.unit(c_edge).hold();
    s.advance(100.ms());

    // Control: bare Poison Touch misses held c_edge at dx=290, dy=400.
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.advance(500.ms());
    s.observe(c_edge)
        .has_effect(Ef::POISON_TOUCH)
        .assert_false();

    // Clear the first cast's Poison Touch from `foe` so `until_effect` waits for the Gleipnir cast!
    s.dispel(foe, true, false);
    s.hero(dazzle).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::POISON_TOUCH).assert_false();

    // With Gleipnir (+60 AoE): widened cone must hit held c_edge at dx=290, dy=400!
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.advance(700.ms());
    s.observe(c_edge).has_effect(Ef::POISON_TOUCH).assert_true();
}

/// Dota's cone takes only the enemies its caster can see.
#[test]
#[ignore = "pv3 RED: Poison Touch finds an invisible hero in its cone"]
fn poison_touch_passes_over_an_unseen_hero_in_its_cone() {
    let (mut s, [dazzle, foe, unseen]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(10)
            .learn(Ab::POISON_TOUCH, 4),
        Seat::dire(HeroId::LINA).east(400).level(10),
        Seat::dire(HeroId::SVEN)
            .offset(400, 150)
            .level(10)
            .item("item_invis_sword"),
    ])
    .passive()
    .build();
    s.hero(unseen).use_item("item_invis_sword").until_cast();
    s.advance(600.ms());
    s.observe(unseen).invisible.assert_true();
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.advance(200.ms());
    s.observe(unseen)
        .has_effect(Ef::POISON_TOUCH)
        .assert_false();
}

/// Casting Poison Touch again on a poisoned hero keeps the slow that Dazzle's attacks have added.
/// Dota even adds the slow of the cast to it: 22% and three attacks of 4% become 56%.
#[test]
#[ignore = "pv3 RED: a second Poison Touch takes back the slow that attacks have added"]
fn poison_touch_cast_again_keeps_the_slow_that_attacks_added() {
    let (mut s, [dazzle, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(20)
            .learn(Ab::POISON_TOUCH, 4)
            .item("item_refresher")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CENTAUR).east(400).level(20).passive(),
    ])
    .build();
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    for _ in 0..3 {
        s.hero(dazzle).attack(foe).until_hit_on(foe);
    }
    s.hero(dazzle).stop();
    let built_up = Interval::data("339 less 34%, the three attacks counted", fx(223)..=fx(224));
    s.observe(foe).move_speed.assert_in(built_up);
    s.hero(dazzle).use_item("item_refresher").until_cast();
    s.hero(dazzle).cast_on(Ab::POISON_TOUCH, foe).until_cast();
    s.advance(700.ms());
    s.observe(foe)
        .move_speed
        .assert_in(Interval::data("no faster than before", fx(100)..=fx(224)));
}
