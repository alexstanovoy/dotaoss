//! Section C: Q — Entangle (`lone_druid_entangle`) & W — Spirit Link (`lone_druid_spirit_link`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{arena_passive, dire, rad};
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east, offset,
};

use super::{fx, ld_passive_vs_pudge, summon_bear_bound};

#[test]
fn entangle_rank_sweep_mana_cd_hits_duration_damage_l10l_l25l_scepter_gleipnir_and_bkb() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 60, CD = 20 / 19 / 18 / 17s, cast_point = 0.3s, range = 700, radius = 350 (+100 Scepter -> 450, +60 Gleipnir -> 510),
    // hits_required = 5, active adds +2 stacks on heroes (instant root on creeps; instant root on heroes with Scepter!),
    // entangle_duration = 1.2 / 1.6 / 2.0 / 2.4s (+0.6s L25L -> 3.0s),
    // Magical DPS = 90 (+20 L10L -> 110), pierces BKB (mitigated by 60% BKB MR), undispellable!
    for (rank, cd_s, dur_ms, dotaoss_dmg, live_dmg) in [
        (1u8, 20u64, 1200u64, 84, 98), // 6 ticks dotaoss vs 7 ticks live (pinned in RED)
        (2, 19, 1600, 105, 126),
        (3, 18, 2000, 130, 154),
        (4, 17, 2400, 156, 182),
    ] {
        let (mut s, [ld, pudge]) = ld_passive_vs_pudge(7, &[(Ab::LONE_DRUID_ENTANGLE, rank)], 400);
        s.hero(ld).scepter().set_vitals(None, Some(300));
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(ld)
            .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(400))
            .until_cast();
        s.observe(ld)
            .mana
            .assert_in(Interval::data("300 - 60 + 0.3s regen", 240..=243));
        s.observe(ld)
            .ability(Ab::LONE_DRUID_ENTANGLE)
            .cooldown
            .assert_in(Interval::data(
                "Entangle CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(pudge).rooted.assert_true();
        s.observe(pudge)
            .has_effect(Ef::LONE_DRUID_ENTANGLED)
            .assert_true();

        // Wait past entangle expiry (extra t=0 tick pinned in `entangle_deals_immediate_t0_tick_and_7_ticks_at_r1`):
        s.advance(Duration::from_millis(dur_ms + 300));
        s.observe(pudge).rooted.assert_false();
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::LONE_DRUID_ENTANGLE)
            .assert_in(Interval::data(
                "Scepter Entangle total dmg (t=0 tick gap pinned in RED)",
                (dotaoss_dmg - 2)..=(live_dmg + 4),
            ));
    }

    // Bare (no Scepter): active roots creep immediately, gives hero +2 stacks (needs 3 empowered hits to root),
    // L10L (+20 DPS -> 110) + L25L (+0.6s -> 3.0s) + Scepter (+100 radius -> 450) + Gleipnir (+60 -> 510) + BKB pierce + undispellable!
    let (mut s2, [ld2, pudge2]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(25)
            .learn(Ab::LONE_DRUID_ENTANGLE, 4)
            .talent(TalentSlot::of::<0>()) // L10L +20 DPS -> 110
            .talent(TalentSlot::of::<6>()), // L25L +0.6s -> 3.0s
        Seat::dire(HeroId::PUDGE)
            .east(490)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    let creep = s2.spawn_demo_lane_creep(
        ld2,
        Team::Dire,
        UnitKind::CreepMelee,
        dotaoss_proto::CreepTier::Normal,
        arena_east(200),
    );
    s2.unit(creep).hold();
    s2.advance(100.ms());

    // Bare radius 350 around east(200): roots creep immediately, misses Pudge at 490 (290u away < 374u -> wait, hits Pudge for 2 stacks, NOT rooted!).
    s2.hero(ld2)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(200))
        .until_cast();
    s2.advance(100.ms());
    s2.observe(creep).rooted.assert_true();
    s2.observe(pudge2).rooted.assert_false();

    // Scepter (+100 -> 450) + Gleipnir (+60 -> 510) cast at ARENA_WEST hits Pudge at 490u through BKB,
    // lasts 3.0s (still rooted at 2.6s, free at 3.3s)!
    s2.hero(ld2)
        .scepter()
        .item("item_gungir")
        .refresh_hero(true, true);
    s2.hero(pudge2).use_item("item_black_king_bar").until_cast();
    s2.advance(100.ms());
    let m_bkb = s2.checkpoint();
    s2.hero(ld2)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, ARENA_WEST)
        .until_cast();
    s2.advance(200.ms());
    s2.observe(pudge2).rooted.assert_true();
    s2.advance(2.4.s()); // t=2.6s < 3.0s -> still rooted!
    s2.observe(pudge2).rooted.assert_true();
    s2.advance(0.7.s()); // t=3.3s > 3.0s -> expired!
    s2.observe(pudge2).rooted.assert_false();
    // 110 DPS * 3.0s = 330 raw * 0.73 * 0.40 (BKB) = 96.36 (plus 1 extra t=0 tick in live -> ~102, pinned in RED)!
    s2.observe_damage_since(m_bkb, pudge2)
        .by_ability(Ab::LONE_DRUID_ENTANGLE)
        .assert_in(Interval::data(
            "L10L+L25L Entangle through BKB (t=0 tick gap pinned in RED)",
            92..=112,
        ));
}

#[test]
fn entangle_is_removed_by_basic_dispel() {
    // Live Dota 7029 confirms basic dispel removes `modifier_lone_druid_spirit_bear_entangle_effect`.
    let (mut s, [ld, pudge]) = ld_passive_vs_pudge(7, &[(Ab::LONE_DRUID_ENTANGLE, 4)], 350);
    s.hero(ld).scepter();
    s.advance(100.ms());

    s.hero(ld)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(350))
        .until_cast();
    s.advance(100.ms());
    s.observe(pudge).rooted.assert_true();
    s.hero(pudge).dispel(false, false);
    s.advance(100.ms());
    s.observe(pudge).rooted.assert_false();
}

#[test]
fn entangle_deals_immediate_t0_tick_and_7_ticks_at_r1() {
    let (mut s, [ld, pudge]) = ld_passive_vs_pudge(7, &[(Ab::LONE_DRUID_ENTANGLE, 1)], 400);
    s.hero(ld).scepter();
    s.hero(pudge).item(ItemId::HEART);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(ld)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(400))
        .until_cast();
    // In-test control: Entangle root is applied immediately in both engines.
    s.observe(pudge).rooted.assert_true();
    // At t=0.1s (before first 0.2s interval): live already dealt 1 tick (~13..14); dotaoss deals 0!
    s.advance(100.ms());
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::LONE_DRUID_ENTANGLE)
        .assert_in(Interval::data(
            "Immediate t=0 Entangle tick = 90 DPS * 0.2s * 0.75 MR = 13.5 -> 14 (live 14 in 2 runs)",
            14..=14,
        ));
    // Past expiry (t=1.5s): live totals 7 ticks = 98 (vs dotaoss 6 ticks = 84)!
    s.advance(1.4.s());
    s.observe(pudge).rooted.assert_false();
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::LONE_DRUID_ENTANGLE)
        .assert_in(Interval::data(
            "R1 Entangle 7 ticks total = 7 * 14 = 98 (live 98 in 2 runs)",
            98..=98,
        ));
}

#[test]
fn entangle_kaya_and_sange_drop_updates_dynamically() {
    // Scepter R4 + L25 duration talent (3.0s) Entangle: 90 DPS -> 18 raw per 0.2s tick on L1 Pudge (25% MR).
    // Kaya and Sange (+10% spell amp) separates the per-tick values: amped 18 * 1.10 * 0.75 = 14.85 -> 15,
    // unamped 13.5 -> 14 (Kaya's +6% rounds to 14 either way, so it cannot tell dynamic from snapshot).
    let (mut s, [ld, pudge]) = ld_passive_vs_pudge(25, &[(Ab::LONE_DRUID_ENTANGLE, 4)], 350);
    s.hero(ld)
        .scepter()
        .talent(TalentSlot::of::<6>())
        .item("item_kaya_and_sange");
    s.hero(pudge).item(ItemId::HEART);
    s.advance(100.ms());
    // L25 INT = 13 + 24 * 1.4 = 46.6 -> 627 max mana; +16 INT Kaya and Sange -> 62.6 -> 819.
    s.observe(ld).max_mana.assert_eq(819);

    let m0 = s.checkpoint();
    s.hero(ld)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(350))
        .until_cast();
    s.advance(0.5.s());
    // Control: amped ticks before the drop: live t=0/0.2/0.4s = 3 * 15 = 45, dotaoss t=0.2/0.4s = 2 * 15 = 30
    // (span pinned by RED `entangle_deals_immediate_t0_tick_and_7_ticks_at_r1`).
    s.observe_damage_since(m0, pudge)
        .by_ability(Ab::LONE_DRUID_ENTANGLE)
        .assert_in(Interval::data(
            "Amped Entangle ticks before the drop [dotaoss 2 * 15, live 3 * 15] (pinned by RED entangle_deals_immediate_t0_tick_and_7_ticks_at_r1)",
            30..=45,
        ));

    // Drop Kaya and Sange adjacent at t=0.5s and prove it left (819 -> 627 max mana) by t=0.9s.
    s.hero(ld)
        .drop_item("item_kaya_and_sange", offset(ARENA_WEST, 40, 0));
    s.advance(0.4.s());
    s.observe(ld).max_mana.assert_eq(627);
    // Window t=0.9..2.7s holds the same 9 ticks (t=1.0..=2.6s) in both engines, clear of the t=0 phase RED:
    // dynamic spell amp -> 9 * 14 = 126; a cast-time snapshot would keep 9 * 15 = 135.
    let m_after = s.checkpoint();
    s.advance(1.8.s());
    s.observe_damage_since(m_after, pudge)
        .by_ability(Ab::LONE_DRUID_ENTANGLE)
        .assert_in(Interval::data(
            "9 unamped Entangle ticks after the drop = 9 * 14 (snapshot would be 9 * 15 = 135)",
            126..=126,
        ));
    s.advance(1.0.s());
    s.observe(pudge).rooted.assert_false();
}

#[test]
fn spirit_link_rank_sweep_ms_shared_lifesteal_both_ways_creep_penalty_and_break() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Druid flat MS: +15 / +30 / +45 / +60 (300 -> 315 / 330 / 345 / 360)
    // Bear flat MS:  +20 / +40 / +60 / +80 (310 -> 330 / 350 / 370 / 390)
    // Shared lifesteal: 15% / 30% / 45% / 60% both ways (40% creep penalty -> 60% of hero rate).
    let (mut s, [ld, pudge]) = ld_passive_vs_pudge(7, &[], 500);
    let bear = summon_bear_bound(&mut s, ld);
    s.advance(100.ms());
    s.observe(ld).move_speed.assert_eq(fx(300));
    s.observe(bear).move_speed.assert_eq(fx(310));

    for (_rank, d_ms, b_ms) in [(1u8, 315, 330), (2, 330, 350), (3, 345, 370), (4, 360, 390)] {
        s.hero(ld).learn(Ab::LONE_DRUID_SPIRIT_LINK, 1);
        s.advance(100.ms());
        s.observe(ld).move_speed.assert_eq(fx(d_ms));
        s.observe(bear).move_speed.assert_eq(fx(b_ms));
    }

    // Break on Druid removes Spirit Link MS from Druid (Bear's own Spirit Link MS stays 390 in live,
    // pinned by `spirit_link_breaking_druid_leaves_bears_ms_intact`).
    s.hero(ld).break_passives(3.s());
    s.advance(150.ms());
    s.observe(ld).broken.assert_true();
    s.observe(ld).move_speed.assert_eq(fx(300));
    s.advance(3.2.s());
    s.observe(ld).move_speed.assert_eq(fx(360));
    s.observe(bear).move_speed.assert_eq(fx(390));

    // R4 (60%) Druid attack heals injured Bear!
    s.hero(ld).item(ItemId::RAPIER);
    s.hero(pudge).item(ItemId::HEART);
    s.set_hp(bear, 500);
    s.advance(100.ms());
    let b_hp0 = s.observe(bear).hp;
    let m = s.checkpoint();
    s.hero(ld).attack(pudge).until_hit().hold();
    s.advance(100.ms());
    s.observe_damage_since(m, pudge)
        .by_attack()
        .assert_in(Interval::data(
            "L7 Rapier Druid hit on L1 Pudge (incl. melee block)",
            340..=405,
        ));
    (s.observe(bear).hp - b_hp0).assert_in(Interval::data(
        "R4 Spirit Link heals Bear by 60%",
        200..=250,
    ));
}

#[test]
fn spirit_link_breaking_druid_leaves_bears_ms_intact() {
    let (mut s, [ld, _pudge]) = ld_passive_vs_pudge(7, &[(Ab::LONE_DRUID_SPIRIT_LINK, 4)], 500);
    let bear = summon_bear_bound(&mut s, ld);
    s.advance(100.ms());
    // In-test control: un-broken, Druid is 360 and Bear is 390 in both engines.
    s.observe(ld).move_speed.assert_eq(fx(360));
    s.observe(bear).move_speed.assert_eq(fx(390));

    // Break Druid: Druid drops to 300 in both; live keeps Bear at 390 while dotaoss drops Bear to 310!
    s.hero(ld).break_passives(3.s());
    s.advance(150.ms());
    s.observe(ld).move_speed.assert_eq(fx(300));
    s.observe(bear).move_speed.assert_eq(fx(390));
}

#[test]
fn spirit_link_hastes_the_druid_without_a_bear() {
    // `bonus_movement_speed_druid` 15 / 30 / 45 / 60 is the Druid's own: he has it from the moment he
    // learns the ability, before he ever calls a bear.
    let (mut s, [ld, _]) = ld_passive_vs_pudge(12, &[], 1200);
    s.observe(ld).move_speed.assert_eq(fx(300));
    s.hero(ld).learn(Ab::LONE_DRUID_SPIRIT_LINK, 4);
    s.advance(100.ms());
    // Control: learned to rank 4, and with a bear out the same rank gives 360 in both engines
    // (`entangle_and_spirit_link`).
    s.observe(ld)
        .ability(Ab::LONE_DRUID_SPIRIT_LINK)
        .level
        .assert_eq(4);
    s.observe(ld).move_speed.assert_eq(fx(360));
}

fn summon_golem(s: &mut TestServer, warlock: SeatHandle, at: i32) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(at))
        .until_cast();
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    // The stun of its landing passes first.
    s.advance(1500.ms());
    s.unit(golem).at(arena_east(at)).hold();
    golem
}

fn manta_image(s: &mut TestServer, owner: SeatHandle, at: i32) -> UnitHandle {
    s.hero(owner).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let image = s.illusion(owner, 0);
    s.unit(image).at(arena_east(at)).hold();
    image
}

/// A creep-hero counts as a hero: the cast lays two stacks on it, short of the five that root.
#[test]
#[ignore = "pv3 RED: Entangle roots a creep-hero on the cast instead of giving it two stacks"]
fn entangle_cast_gives_a_creep_hero_two_stacks_and_no_root() {
    let (mut s, [druid, warlock]) = arena_passive([
        rad(HeroId::LONE_DRUID, 18, &[(Ab::LONE_DRUID_ENTANGLE, 4)]),
        dire(HeroId::WARLOCK, 700, 18, &[(Ab::CHAOTIC_OFFERING, 1)]),
    ]);
    let golem = summon_golem(&mut s, warlock, 300);
    s.hero(druid)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    // Control: the golem lives through the cast.
    s.observe(golem).alive.assert_true();
    s.observe(golem).rooted.assert_false();
    s.observe(golem)
        .has_effect(Ef::LONE_DRUID_ENTANGLE_COUNTER)
        .assert_true();
}

/// An illusion of a hero takes the two stacks a hero does.
#[test]
#[ignore = "pv3 RED: Entangle roots a hero's illusion on the cast instead of giving it two stacks"]
fn entangle_cast_gives_an_illusion_two_stacks_and_no_root() {
    let (mut s, [druid, axe]) = arena_passive([
        rad(HeroId::LONE_DRUID, 18, &[(Ab::LONE_DRUID_ENTANGLE, 4)]),
        Seat::dire(HeroId::AXE)
            .east(1200)
            .level(18)
            .item(ItemId::MANTA),
    ]);
    let image = manta_image(&mut s, axe, 300);
    s.hero(druid)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    s.observe(image).alive.assert_true();
    s.observe(image).rooted.assert_false();
    s.observe(image)
        .has_effect(Ef::LONE_DRUID_ENTANGLE_COUNTER)
        .assert_true();
}

/// With the Scepter a rooted foe can be rooted again, and each root burns for its own 2.4 s.
#[test]
#[ignore = "pv3 RED: a second Scepter Entangle takes the place of the first instead of burning beside it"]
fn scepter_entangle_burns_twice_while_two_roots_overlap() {
    let (mut s, [druid, axe]) = arena_passive([
        rad(HeroId::LONE_DRUID, 18, &[(Ab::LONE_DRUID_ENTANGLE, 4)]).scepter(),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(18)
            .items(["item_heart"; 2]),
    ]);
    let first = s.checkpoint();
    s.hero(druid)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(300))
        .until_effect(axe, Ef::LONE_DRUID_ENTANGLED);
    // Control: one root has burnt 65 in its first 0.9 s.
    s.advance(900.ms());
    s.observe_damage_since(first, axe)
        .assert_in(Interval::data("five beats of 13, one either way", 52..=78));
    s.hero(druid).refresh_hero(true, true);
    s.hero(druid)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(300))
        .until_cast();
    s.advance(3.s());
    s.observe(axe).rooted.assert_false();
    s.observe_damage_since(first, axe).assert_in(Interval::data(
        "two whole roots of 13 beats of 13, one beat either way each",
        312..=364,
    ));
}

/// The stacks are a debuff like any other: 16% status resistance makes their 7 s 5.88.
#[test]
#[ignore = "pv3 RED: status resistance does not shorten the stacks of Entangle"]
fn entangle_stacks_are_shortened_by_status_resistance() {
    let (mut s, [druid, axe]) = arena_passive([
        rad(HeroId::LONE_DRUID, 18, &[(Ab::LONE_DRUID_ENTANGLE, 1)]),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(18)
            .item("item_sange_and_yasha"),
    ]);
    s.hero(druid)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(300))
        .until_effect(axe, Ef::LONE_DRUID_ENTANGLE_COUNTER);
    // Control: they last most of it.
    s.advance(5500.ms());
    s.observe(axe)
        .has_effect(Ef::LONE_DRUID_ENTANGLE_COUNTER)
        .assert_true();
    s.advance(900.ms());
    s.observe(axe)
        .has_effect(Ef::LONE_DRUID_ENTANGLE_COUNTER)
        .assert_false();
}
