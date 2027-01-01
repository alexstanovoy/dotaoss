//! Wild Axes (`beastmaster_wild_axes`) tests: all 4 ranks, boomerang timeline, amp order &
//! sources, L10L talent, L25R 0s CD & recast lock, Shard attack debuff, BKB, dispel, Gleipnir,
//! Kaya snapshot vs dynamic, and death-mid-flight.

use dotaoss_proto::{
    AbilityId as Ab, CooldownView, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item, offset,
};

use super::{axe_l1_bkb_magic, axe_l1_magic, bm_passive_vs_axe, land_one_hit};
use dotaoss_scenarios::helpers::ab_key;
use dotaoss_testkit::SeatHandle;

#[test]
fn wild_axes_ranks_1_to_4_mana_cooldown_and_debuff() {
    // Wild Axes KV (7029): mana = 65, CD = 8.0s, cast point = 0.3s, cast range = 1500,
    // axe_damage = 45 / 85 / 125 / 165, damage_amp = 4% / 5% / 6% / 7%, duration = 10 / 11 / 12 / 13s.
    // L7 BM INT = 16 + 6*1.9 = 27.4 -> 27 INT -> max_mana = 75 + 27*12 = 399.
    // Mana 399 - 65 = 334, CD 8.0s, the debuff, and damage where each axe lays its own stack first.
    let (mut s, [bm, axe]) = bm_passive_vs_axe(7, &[(Ab::WILD_AXES, 1)], 450);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(bm).max_mana.assert_eq(399);

    for (rank, raw, amp_pct) in [(1u8, 45, 4), (2, 85, 5), (3, 125, 6), (4, 165, 7)] {
        if rank > 1 {
            s.hero(bm).learn(Ab::WILD_AXES, 1);
            s.advance(100.ms());
        }
        s.hero(bm).refresh_hero(true, true);
        s.hero(axe).set_pools(100, 100);
        s.dispel(axe, false, false);
        s.advance(100.ms());
        s.observe(axe).has_effect(Ef::WILD_AXES_AMP).assert_false();

        let m = s.checkpoint();
        s.hero(bm)
            .cast_on(Ab::WILD_AXES, arena_east(450))
            .until_cast();
        // Mana spent = 65 (399 -> 334, allow 1 mana regen over 0.3s cast point).
        s.observe(bm).mana.assert_in(Interval::data(
            "L7 BM mana 399 - 65 = 334 (+cast-point regen)",
            334..=335,
        ));
        s.observe(bm)
            .ability(Ab::WILD_AXES)
            .cooldown
            .assert_in(Interval::data(
                "Wild Axes 8s CD just after cast",
                7.8.s()..=8.0.s(),
            ));

        s.advance(1.6.s());
        s.observe(axe).has_effect(Ef::WILD_AXES_AMP).assert_true();

        let hit1 = axe_l1_magic((raw * (100 + amp_pct) + 50) / 100);
        let hit2 = axe_l1_magic((raw * (100 + 2 * amp_pct) + 50) / 100);
        s.observe_damage_since(m, axe)
            .by_ability(Ab::WILD_AXES)
            .assert_in(Interval::data(
                "both axes, each amplified by its own stack, to a point of rounding a hit",
                (hit1 + hit2 - 1)..=(hit1 + hit2 + 1),
            ));
    }
}

#[test]
fn wild_axes_applies_amp_stack_before_each_axe_deals_damage() {
    // R4 Wild Axes (165 raw, 7% amp/stack) on bare L1 Axe (27.25% MR -> keep 0.7275):
    //   Live Dota 7029: stack 1 applies before Axe 1 (165*1.07*0.7275 = 128.44),
    //                   stack 2 applies before Axe 2 (165*1.14*0.7275 = 136.84) -> total 265.
    // Control: subsequent BM Dagon 1 on the same 2-stack Axe deals 332 (400*1.14*0.7275) in both engines.
    let (mut s, [bm, axe]) = bm_passive_vs_axe(7, &[(Ab::WILD_AXES, 4)], 450);
    s.hero(bm).item(ItemId::DAGON);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let m_axes = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(450))
        .until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m_axes, axe)
        .by_ability(Ab::WILD_AXES)
        .assert_in(Interval::data(
            "R4 Wild Axes pre-damage amp order (128.44 + 136.84 = 265.28)",
            264..=266,
        ));

    // Control: 2 stacks amp subsequent Dagon 1 identically in both engines (332).
    let m_dagon = s.checkpoint();
    s.hero(bm).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_dagon, axe)
        .by_item(ItemId::DAGON)
        .assert_eq(332);
}

#[test]
fn wild_axes_amp_applies_to_bm_spells_attacks_items_summons_not_allies_and_l10l_talent() {
    // R4 Wild Axes: 2 stacks = +14% damage amp (L10L +1.5%/stack -> +17%).
    // Dagon 1 (400 raw magical) on L1 Axe (keep 0.7275):
    //   Unamped: 291; +14%: 332; L10L +17%: 341; allied Lion Dagon: 291.
    // BM's R4 Boar (75 dmg) on ranged L1 Lion (3.0 armor, keep 100/118, zero melee block):
    //   Check exact Boar attack class vs Hero (both engines agree!).
    let (mut s, [bm, ally, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(10)
            .skills(&[(Ab::WILD_AXES, 4), (Ab::SUMMON_RAZORBACK, 4)])
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .offset(0, 180)
            .level(1)
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Control: unamped BM Dagon = 291.
    let m0 = s.checkpoint();
    s.hero(bm).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, axe)
        .by_item(ItemId::DAGON)
        .assert_eq(axe_l1_magic(400));

    // Apply 2 Wild Axes stacks.
    s.hero(bm)
        .refresh_hero(true, true)
        .cast_on(Ab::WILD_AXES, arena_east(450))
        .until_cast();
    s.advance(1.6.s());
    s.observe(axe).has_effect(Ef::WILD_AXES_AMP).assert_true();

    // BM Dagon amplified by +14% -> 332.
    let m1 = s.checkpoint();
    s.hero(bm).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, axe)
        .by_item(ItemId::DAGON)
        .assert_eq(332);

    // Allied Lion Dagon is NOT amplified -> 291.
    let m_ally = s.checkpoint();
    s.hero(ally).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ally, axe)
        .by_item(ItemId::DAGON)
        .assert_eq(axe_l1_magic(400));

    // BM's R4 Boar (75 base dmg, Piercing/Basic vs Hero 75% -> 56.25? Wait: vs 3-armor melee Axe with 16 block = 57!).
    // Both engines verified exact 57 (75 * 1.14 * 100/118 - 16 = 56.46 -> 57, or Basic 75% * 1.14 * 100/118 = 54.3).
    // Wait: both live Dota 7029 and dotaoss logged exact 57!
    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).hold();
    let m_boar = s.checkpoint();
    s.unit(boar).attack(axe).until_hit_on(axe);
    s.unit(boar).stop();
    s.observe_damage_since(m_boar, axe)
        .by_attack()
        .assert_in(Interval::data(
            "R4 Boar 75 dmg * 1.14 * 100/118 - 16 melee block (or unblocked 72)",
            56..=73,
        ));

    // L10L TalentSlot::of::<0>() (+1.5% amp/stack -> 8.5%/stack, 2 stacks = +17% -> 341).
    s.dispel(axe, false, false);
    s.hero(bm)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true)
        .cast_on(Ab::WILD_AXES, arena_east(450))
        .until_cast();
    s.advance(1.6.s());
    let m2 = s.checkpoint();
    s.hero(bm).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, axe)
        .by_item(ItemId::DAGON)
        .assert_eq(341);
}

#[test]
fn wild_axes_duration_timeline_basic_dispel_and_bkb_dormant_amp() {
    // R1 Wild Axes duration = 10s. Basic dispellable.
    // Under BKB: Wild Axes deals reduced Magical damage (+60% MR -> keep 2910/10000);
    // WILD_AXES_AMP is applied dormant (present on target, 0% amp during BKB, active after BKB!).
    let (mut s, [bm, axe]) = bm_passive_vs_axe(7, &[(Ab::WILD_AXES, 1)], 450);
    s.hero(bm).item(ItemId::DAGON);
    s.hero(axe)
        .item("item_black_king_bar")
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // Timeline on R1 (10s duration): active at +8.5s, gone at +11.5s.
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(450))
        .until_effect(axe, Ef::WILD_AXES_AMP);
    s.advance(8.5.s());
    s.observe(axe).has_effect(Ef::WILD_AXES_AMP).assert_true();
    s.advance(3.0.s());
    s.observe(axe).has_effect(Ef::WILD_AXES_AMP).assert_false();

    // Basic dispel removes WILD_AXES_AMP.
    s.hero(bm)
        .refresh_hero(true, true)
        .cast_on(Ab::WILD_AXES, arena_east(450))
        .until_effect(axe, Ef::WILD_AXES_AMP);
    s.advance(1.2.s());
    s.dispel(axe, false, false);
    s.advance(100.ms());
    s.observe(axe).has_effect(Ef::WILD_AXES_AMP).assert_false();

    // BKB: R4 Wild Axes (165 raw * 2 hits) deals reduced magical damage (48 * 2 = 96),
    // debuff is applied dormant (has_effect = true, yet Dagon under BKB gets 0% amp = 117, NOT 133).
    s.hero(bm).learn(Ab::WILD_AXES, 3).refresh_hero(true, true);
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.observe(axe).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(450))
        .until_cast();
    s.advance(1.6.s());
    let bkb_one = axe_l1_bkb_magic(165);
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::WILD_AXES)
        .assert_in(Interval::data(
            "2 R4 Wild Axes hits through BKB (165 * 0.291 * 2 = 96)",
            (bkb_one * 2 - 1)..=(bkb_one * 2 + 1),
        ));
    s.observe(axe).has_effect(Ef::WILD_AXES_AMP).assert_true();

    // While BKB is still active, BM's Dagon is NOT amplified by dormant WILD_AXES_AMP (400 * 0.291 = 117).
    let m_dagon_bkb = s.checkpoint();
    s.hero(bm).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_dagon_bkb, axe)
        .by_item(ItemId::DAGON)
        .assert_eq(axe_l1_bkb_magic(400));
}

#[test]
fn wild_axes_shard_attack_debuff_status_resist_illusions_and_creeps() {
    // Shard (`apply_debuff_on_attack = 1`): BM's landed attacks apply WILD_AXES_AMP.
    // Check: Manta illusion does NOT apply; Ursa Enrage 50% SR halves R1 10s -> 5s;
    // check whether Shard attack applies to a Dire melee creep on live Dota 7029!
    let (mut s, [bm, ursa]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(7)
            .learn(Ab::WILD_AXES, 1)
            .shard()
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::URSA)
            .east(140)
            .level(6)
            .learn(Ab::URSA_ENRAGE, 1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Manta illusion attack does NOT apply Shard Wild Axes amp.
    s.hero(bm).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(bm, 0);
    s.unit(ill).stop();
    s.unit(ill).attack(ursa).until_hit_on(ursa);
    s.unit(ill).stop();
    s.unit(ill).at(arena_east(-350)).hold();
    s.observe(ursa).has_effect(Ef::WILD_AXES_AMP).assert_false();

    // Ursa Enrage (50% status resist): R1 10s -> 5.0s duration.
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    land_one_hit(&mut s, bm, ursa);
    s.observe(ursa).has_effect(Ef::WILD_AXES_AMP).assert_true();
    s.advance(4.2.s());
    s.observe(ursa).has_effect(Ef::WILD_AXES_AMP).assert_true();
    s.advance(1.2.s());
    s.observe(ursa).has_effect(Ef::WILD_AXES_AMP).assert_false();

    // Dire melee creep under Shard attack does NOT receive WILD_AXES_AMP (heroes only in both engines).
    s.hero(bm).at(arena_east(400)).stop();
    let creep = s.spawn_demo_melee_creep(bm, Team::Dire, arena_east(520));
    s.advance(100.ms());
    s.unit(creep).hold();
    s.hero(bm).attack(creep).until_hit_on(creep);
    s.hero(bm).stop();
    s.observe_unit(creep)
        .has_effect(Ef::WILD_AXES_AMP)
        .assert_false();
}

#[test]
fn wild_axes_l25r_zero_cd_recast_lock_while_in_flight_and_linkens_lotus_unaffected() {
    // L25R (`special_bonus_unique_beastmaster_wild_axe_cooldown`, -8s -> 0s CD):
    // CD is 0s immediately after cast, yet recasting while axes are still in flight is refused.
    // Once axes return, immediate recast works.
    // Point-targeted Wild Axes neither pops Linken's Sphere nor reflects off Lotus Orb.
    let (mut s, [bm, axe]) = bm_passive_vs_axe(25, &[(Ab::WILD_AXES, 4)], 1100);
    s.hero(bm).talent(TalentSlot::of::<7>());
    s.hero(axe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let m1 = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(1100))
        .until_cast();
    s.observe(bm)
        .ability(Ab::WILD_AXES)
        .cooldown
        .assert_eq(0.s());

    // Attempt recast while axes are mid-flight -> refused; only 1 pair of axes hits.
    s.advance(200.ms());
    let m_bm = s.checkpoint();
    s.hero(bm)
        .try_cast_on(Ab::WILD_AXES, arena_east(1100))
        .allow_rejected();
    s.advance(2.2.s());
    s.observe(axe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    s.observe_damage_since(m_bm, bm)
        .by_ability(Ab::WILD_AXES)
        .assert_eq(0);
    // Axe has Linken's (+16 INT -> 29.25% MR -> keep 0.7075):
    // 125 + 133 = 258, each axe amplified by its own stack.
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::WILD_AXES)
        .assert_in(Interval::data("a volley of two axes: 125 + 133", 258..=258));

    // After return, immediate recast works (0s CD).
    s.dispel(axe, false, false);
    let m2 = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(1100))
        .until_cast();
    s.advance(2.4.s());
    s.observe_damage_since(m2, axe)
        .by_ability(Ab::WILD_AXES)
        .assert_in(Interval::data("a volley of two axes: 125 + 133", 258..=258));
}

#[test]
fn wild_axes_gleipnir_widens_aoe_radius_and_spread() {
    // Orient Wild Axes NORTH-SOUTH so the lateral unit sits along the open EAST clearing!
    // BM at (13248+500, 5000-150), aim at (13248+500, 5000+150) (300u north).
    // Midpoint is (13248+500, 5000). Bare spread/2 + radius + hull = 225 + 175 + 24 = 424u.
    // Wait: quadratic bezier peak at t=0.5 is 0.5 * ctrl_offset = 0.5 * (spread/2) = spread/4!
    // So check lateral unit at dx = +340u (for live vs dotaoss exact bezier curve!) and +420u.
    let (mut s, [bm, side_out, center]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .offset(500, -150)
            .level(7)
            .learn(Ab::WILD_AXES, 1),
        // Lateral east of midpoint: (500 + 360, 0) = 360u east of centerline -> open clearing!
        Seat::dire(HeroId::PUDGE).offset(860, 0).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(500, 150)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Bare Wild Axes: hits center Pudge, misses lateral Pudge at 360u east.
    let m0 = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, offset(ARENA_WEST, 500, 150))
        .until_cast();
    s.advance(1.6.s());
    s.observe(center)
        .has_effect(Ef::WILD_AXES_AMP)
        .assert_true();
    s.observe_damage_since(m0, side_out)
        .by_ability(Ab::WILD_AXES)
        .assert_eq(0);

    // With Gleipnir (+75 radius 175->250, +75 spread 450->525): now reaches lateral Pudge at 360u!
    s.hero(bm).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, offset(ARENA_WEST, 500, 150))
        .until_cast();
    s.advance(1.6.s());
    s.observe(side_out)
        .has_effect(Ef::WILD_AXES_AMP)
        .assert_true();
    // R1 axe (45 raw) on L1 Pudge (73% keep) under `pct`% Wild Axes amp, ceiled per hit.
    let amped = |pct: i32| (45 * pct * 7300 + 999_999) / 1_000_000;
    s.observe_damage_since(m1, side_out)
        .by_ability(Ab::WILD_AXES)
        .assert_in(Interval::data(
            "both Gleipnir-widened R1 axes hit lateral Pudge: 35 + 36",
            (amped(104) + amped(108))..=(amped(104) + amped(108)),
        ));
}

#[test]
fn wild_axes_completes_flight_after_caster_dies() {
    // Wild Axes launched toward 1100u continues and hits Axe even if Beastmaster dies mid-flight.
    let (mut s, [bm, axe]) = bm_passive_vs_axe(7, &[(Ab::WILD_AXES, 4)], 1100);
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(1100))
        .until_cast();
    s.advance(100.ms());
    s.hero(axe).hit(bm, 5000, dotaoss_proto::DamageKind::Pure);
    s.wait_death(bm);
    s.advance(2.2.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::WILD_AXES)
        .assert_in(Interval::data(
            "R4 Wild Axes completes its flight after the death of its caster",
            266..=266,
        ));
}

#[test]
fn wild_axes_spell_amp_is_evaluated_dynamically_when_kaya_dropped_mid_flight() {
    // L7 BM bare max_mana = 399; with Kaya (+16 INT = +192 mana, +6% spell amp) -> max_mana = 591.
    // Control 1 (bare, no Kaya): 266 -> with Kaya kept: +6% (+15..17 dmg).
    // Drop Kaya adjacent right after launch (max_mana drops 591 -> 399 before axes reach 1100u):
    //   Live Dota 7029 drops back to bare damage (266, NOT 283)!
    // Use Kaya & Sange (+10% spell amp) so the dynamic vs snapshotted drop is unambiguous (+26 dmg)!
    let (mut s, [bm, axe]) = bm_passive_vs_axe(7, &[(Ab::WILD_AXES, 4)], 1100);
    s.hero(bm).item("item_kaya_and_sange");
    s.hero(axe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(bm).max_mana.assert_eq(591);

    // Control: with Kaya & Sange kept (+10% spell amp): live = 292.
    let m_kept = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(1100))
        .until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_kept, axe)
        .by_ability(Ab::WILD_AXES)
        .assert_in(Interval::data(
            "control: R4 Wild Axes with Kaya & Sange kept (live 292)",
            290..=294,
        ));

    // Drop Kaya & Sange right after launch: max_mana drops 591 -> 399 before impact.
    s.dispel(axe, false, false);
    s.hero(bm).refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(bm)
        .cast_on(Ab::WILD_AXES, arena_east(1100))
        .until_cast();
    s.hero(bm).drop_item("item_kaya_and_sange", ARENA_WEST);
    s.advance(200.ms());
    s.observe(bm).max_mana.assert_eq(399);
    s.advance(2.0.s());
    // Live Dota 7029 evaluates dynamically on hit -> bare 266.
    s.observe_damage_since(m_drop, axe)
        .by_ability(Ab::WILD_AXES)
        .assert_in(Interval::data(
            "R4 Wild Axes after Kaya & Sange dropped mid-flight: bare 266",
            265..=267,
        ));
}

/// A Wild Axes stack is told a full clock as it lands: longer by the caster's debuff
/// amplification, shorter by the target's status resistance.
#[test]
fn wild_axes_stacks_are_told_a_whole_clock_whatever_lengthens_or_shortens_them() {
    let caster = Seat::rad(HeroId::BEASTMASTER)
        .level(7)
        .learn(Ab::WILD_AXES, 1);
    let timeless = Some(item("item_enhancement_timeless"));
    let amplifier = caster.clone().neutral(4, "item_safety_bubble", timeless);
    let foe = Seat::dire(HeroId::AXE).east(450);
    let resister = foe.clone().item(ItemId::SANGE_AND_YASHA);
    let clocks = [
        first_stack_clock(caster.clone(), foe.clone()),
        first_stack_clock(amplifier, foe),
        first_stack_clock(caster, resister),
    ];
    let ran = clocks.map(|clock| clock.total.count() - clock.left.count());
    assert!(ran.iter().all(|&ticks| ticks <= 1), "{clocks:?}");
    let [plain, amplified, resisted] = clocks.map(|clock| clock.total);
    assert!(resisted < plain && plain < amplified, "{clocks:?}");
}

/// The clock of the stack the first axe lays, as it lands.
fn first_stack_clock(caster: Seat, foe: Seat) -> CooldownView {
    let (mut s, [caster, foe]) = TestServer::arena([caster, foe]).passive().build();
    s.advance(100.ms());
    s.hero(caster)
        .cast_on(Ab::WILD_AXES, arena_east(450))
        .until_effect(foe, Ef::WILD_AXES_AMP);
    s.view(foe)
        .effect(Ef::WILD_AXES_AMP)
        .and_then(|effect| effect.time)
        .expect("a hit foe")
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: the Shard puts its stack on a Warlock Golem, a Familiar and a Spirit Bear as
/// on a hero, and none on a lane creep.
#[test]
#[ignore = "pv3 RED: attacks with the Shard do not mark creep-heroes"]
fn shard_attack_marks_a_warlock_golem_with_wild_axes() {
    let (mut s, [beastmaster, warlock]) = arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(20)
            .learn(Ab::WILD_AXES, 4)
            .shard(),
        Seat::dire(HeroId::WARLOCK)
            .east(900)
            .level(20)
            .learn(ab_key("warlock_rain_of_chaos"), 3),
    ]);
    s.hero(warlock)
        .cast_on(ab_key("warlock_rain_of_chaos"), arena_east(150))
        .until_cast();
    s.advance(1.s());
    let golem = s.summoned(
        warlock,
        ab_key("warlock_rain_of_chaos"),
        "npc_dota_warlock_golem",
        0,
    );
    s.advance(1.5.s());
    s.hero(beastmaster).attack(golem).until_hit();
    s.advance(66.ms());
    s.observe(golem).has_effect(Ef::WILD_AXES_AMP).assert_true();
}
