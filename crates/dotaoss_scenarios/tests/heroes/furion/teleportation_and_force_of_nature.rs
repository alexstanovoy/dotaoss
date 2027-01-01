//! Section C: W — Teleportation (`furion_teleportation`), E — Nature's Call
//! (`furion_force_of_nature`) & D (Shard) — Curse of the Oldgrowth (`furion_curse_of_the_forest`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::idle_spirit_bear_at;
use dotaoss_scenarios::helpers::prelude::{dire, duel};
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, offset,
};

use super::{furion_passive_vs_pudge, fx};

#[test]
fn teleportation_rank_sweep_mana_cd_3s_cast_point_cancel_root_and_l25r_zero_cd() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 50 / 60 / 70 / 80, CD = 80 / 60 / 40 / 20s, global point cast, cast_point = 3.0s!
    // Cancelling during cast point spends 0 mana and 0 CD; L25R TalentSlot::of::<7>() -> 0s CD; Root disables!
    for (rank, mana_cost, cd_s) in [(1u8, 50, 80u64), (2, 60, 60), (3, 70, 40), (4, 80, 20)] {
        let (mut s, [np, _pudge]) = furion_passive_vs_pudge(7, &[(Ab::TELEPORTATION, rank)], 1200);
        s.hero(np).set_vitals(None, Some(300));
        s.advance(100.ms());

        let dest = arena_east(800);
        s.hero(np).cast_on(Ab::TELEPORTATION, dest);
        // Mid-cast (1.5s < 3.0s): still at ARENA_WEST!
        s.advance(1.5.s());
        s.observe(np).pos.assert_eq(ARENA_WEST);
        // Completes at 3.0s -> check at 3.3s:
        s.advance(1.8.s());
        s.observe(np).pos.assert_within(
            dest,
            Interval::data("Teleportation lands near dest", fx(0)..=fx(100)),
        );
        s.observe(np).mana.assert_in(Interval::data(
            "300 - mana_cost + 3.3s regen",
            (300 - mana_cost)..=(300 - mana_cost + 12),
        ));
        s.observe(np)
            .ability(Ab::TELEPORTATION)
            .cooldown
            .assert_in(Interval::data(
                "Teleportation CD right after landing",
                Duration::from_secs(cd_s - 2)..=Duration::from_secs(cd_s),
            ));
    }

    // Cast-point cancel spends 0 CD, L25R TalentSlot::of::<7>() gives 0s CD, Root (Rod of Atos) disables!
    let (mut s2, [np2, pudge2]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(25)
            .learn(Ab::TELEPORTATION, 4)
            .talent(TalentSlot::of::<7>()),
        Seat::dire(HeroId::PUDGE).east(450).item("item_rod_of_atos"),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // Cancel after 1.0s windup: still at ARENA_WEST, 0 CD!
    s2.hero(np2).cast_on(Ab::TELEPORTATION, arena_east(800));
    s2.advance(1.0.s());
    s2.hero(np2).stop();
    s2.advance(0.2.s());
    s2.observe(np2).pos.assert_eq(ARENA_WEST);
    s2.observe(np2)
        .ability(Ab::TELEPORTATION)
        .cooldown
        .assert_eq(0.s());

    // Complete cast with L25R -> lands and CD is 0s!
    s2.hero(np2)
        .cast_on(Ab::TELEPORTATION, arena_east(700))
        .until_cast();
    s2.observe(np2).pos.assert_within(
        arena_east(700),
        Interval::data("Landed near east(700)", fx(0)..=fx(100)),
    );
    s2.observe(np2)
        .ability(Ab::TELEPORTATION)
        .cooldown
        .assert_eq(0.s());

    // Root disables Teleportation!
    s2.hero(pudge2)
        .use_item_on("item_rod_of_atos", np2)
        .until_cast();
    s2.advance(0.4.s());
    s2.observe(np2).rooted.assert_true();
    s2.hero(np2)
        .try_cast_on(Ab::TELEPORTATION, ARENA_WEST)
        .expect_any_rejected();
}

#[test]
fn force_of_nature_rank_sweep_treant_stats_and_all_four_treant_talents() {
    // Ranks 1..4 (Dota 7.42a build 7029) using planted Sprout ring (8 trees on open arena):
    // Mana = 85 / 90 / 95 / 100, CD = 45 / 40 / 35 / 30s,
    // Treant (`npc_dota_furion_treant`) HP = 425 / 450 / 475 / 500, armor = 1 / 2 / 3 / 4,
    // MS = 300 / 315 / 330 / 345, base dmg = 15 / 25 / 35 / 45 (+5/10/15/20 bonus vs heroes)!
    for (rank, mana_cost, cd_s, hp, armor, ms, dmg) in [
        (1u8, 85, 45u64, 425, 1, 300, 15),
        (2, 90, 40, 450, 2, 315, 25),
        (3, 95, 35, 475, 3, 330, 35),
        (4, 100, 30, 500, 4, 345, 45),
    ] {
        let (mut s, [np, _pudge]) =
            furion_passive_vs_pudge(7, &[(Ab::SPROUT, 1), (Ab::FORCE_OF_NATURE, rank)], 1200);
        s.hero(np).cast_on(Ab::SPROUT, arena_east(250)).until_cast();
        s.hero(np).set_vitals(None, Some(300));
        s.advance(100.ms());

        s.hero(np)
            .cast_on(Ab::FORCE_OF_NATURE, arena_east(250))
            .until_cast();
        s.observe(np).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.5s regen",
            (300 - mana_cost)..=(300 - mana_cost + 3),
        ));
        s.observe(np)
            .ability(Ab::FORCE_OF_NATURE)
            .cooldown
            .assert_in(Interval::data(
                "Force of Nature CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        let treant = s.summoned(np, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", 0);
        s.observe(treant).max_hp.assert_eq(hp);
        s.observe(treant).armor.assert_eq(fx(armor));
        s.observe(treant).move_speed.assert_eq(fx(ms));
        // Treant attack_damage is +1 higher in dotaoss due to damage_spread=3 (16/26/36/46 vs live 15/25/35/45),
        // pinned by `force_of_nature_treant_attack_damage_matches_live_dota`.
        s.observe(treant).attack_damage.assert_in(Interval::data(
            "Treant avg dmg (pinned by force_of_nature_treant_attack_damage_matches_live_dota)",
            dmg..=(dmg + 1),
        ));
        s.advance(3.0.s()); // Let unused Sprout trees expire cleanly!
        s.observe(np).alive.assert_true();
    }

    // All 4 Treant talents at L25:
    // L10R TalentSlot::of::<1>() (-10s CD -> 20s), L15R TalentSlot::of::<3>() (+50 MS -> 395),
    // L20L TalentSlot::of::<4>() (+2 Treants -> 7, +50 AoE), L25L TalentSlot::of::<6>() (3x HP 1500 & dmg 135)!
    let (mut s2, [np2, _p2]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(25)
            .skills(&[(Ab::SPROUT, 4), (Ab::FORCE_OF_NATURE, 4)])
            .talent(TalentSlot::of::<1>())
            .talent(TalentSlot::of::<3>())
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s2.hero(np2)
        .cast_on(Ab::SPROUT, arena_east(250))
        .until_cast();
    s2.hero(np2)
        .cast_on(Ab::FORCE_OF_NATURE, arena_east(250))
        .until_cast();
    s2.observe(np2)
        .ability(Ab::FORCE_OF_NATURE)
        .cooldown
        .assert_in(Interval::data(
            "L10R Force of Nature CD = 20s",
            19.s()..=20.s(),
        ));
    let t0 = s2.summoned(np2, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", 0);
    let t6 = s2.summoned(np2, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", 6);
    s2.observe(t0).max_hp.assert_eq(1500);
    s2.observe(t0).move_speed.assert_eq(fx(395));
    s2.observe(t0)
        .attack_damage
        .assert_in(Interval::data("L25L 3x Treant avg dmg", 135..=135));
    s2.observe(t6).alive.assert_true();
    s2.advance(4.5.s()); // Let unused Sprout trees expire cleanly!
    s2.observe(np2).alive.assert_true();
}

#[test]
fn force_of_nature_treant_attack_damage_matches_live_dota() {
    let (mut s, [np, _pudge]) =
        furion_passive_vs_pudge(7, &[(Ab::SPROUT, 1), (Ab::FORCE_OF_NATURE, 1)], 1200);
    s.hero(np).cast_on(Ab::SPROUT, arena_east(250)).until_cast();
    s.hero(np)
        .cast_on(Ab::FORCE_OF_NATURE, arena_east(250))
        .until_cast();
    let treant = s.summoned(np, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", 0);
    // In-test control: R1 Treant max_hp is 425 in both engines.
    s.observe(treant).max_hp.assert_eq(425);
    s.observe(treant)
        .attack_damage
        .assert_in(Interval::data("R1 Treant avg dmg = 15", 15..=15));
    s.advance(3.0.s()); // Let remaining Sprout trees expire cleanly!
    s.observe(np).alive.assert_true();
}

#[test]
fn curse_of_the_forest_shard_hero_treant_timeline_dispel_bkb_and_break() {
    // Shard passive `furion_curse_of_the_forest` (Dota 7.42a build 7029):
    // Hero attack -> 24 Magical DPS + 10% MS slow for 5.0s (`modifier_furion_curse_of_the_forest`).
    // Treant attack -> 12 Magical DPS + 5% MS slow for 5.0s (independent stack!).
    // Basic-dispellable, respects Break & BKB!
    let (mut s, [np, pudge]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(10)
            .skills(&[(Ab::SPROUT, 1), (Ab::FORCE_OF_NATURE, 1)])
            .shard(),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Hero attack applies Curse (-10% MS -> 280 * 0.90 = 252), 24 * 0.73 = 17.52 -> 18/tick!
    let m1 = s.checkpoint();
    s.hero(np).attack(pudge).until_hit().hold();
    s.observe(pudge)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(252));
    // Check 0.3s (no t=0 tick) vs 1.2s (1 tick ~18) vs 5.4s (5 ticks ~88, expired)!
    s.advance(300.ms());
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .assert_eq(0);
    s.advance(900.ms());
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .assert_in(Interval::data("Curse tick 1 (1.0s) = 17..18", 17..=19));
    s.advance(4.2.s());
    s.observe(pudge)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_false();
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .assert_in(Interval::data("5 ticks of Curse = 87..90", 85..=92));

    // 2. Basic dispel removes Curse cleanly; Break prevents Furion from applying Curse!
    s.hero(np).attack(pudge).until_hit().hold();
    s.observe(pudge)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_true();
    s.hero(pudge).dispel(false, false);
    s.advance(100.ms());
    s.observe(pudge)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_false();

    s.hero(np).break_passives(5.s());
    s.advance(100.ms());
    s.observe(np).broken.assert_true();
    s.hero(np).attack(pudge).until_hit().hold();
    s.observe(pudge)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_false();
}

#[test]
fn curse_of_the_forest_kaya_drop_updates_dynamically() {
    // Applying Shard Curse with Kaya (+6% -> 18.57/tick) and dropping Kaya after tick 1
    // updates the remaining 4 ticks dynamically (~70) in both live Dota 7029 and dotaoss.
    let (mut s, [np, pudge]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(10)
            .shard()
            .item("item_kaya"),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(np).attack(pudge).until_hit().hold();
    s.advance(1.2.s());
    s.observe_damage_since(m0, pudge)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .assert_in(Interval::data("Tick 1 with Kaya = 18..19", 18..=20));

    s.hero(np).drop_item("item_kaya", offset(ARENA_WEST, 40, 0));
    s.advance(300.ms());
    let m_after = s.checkpoint();
    s.advance(4.2.s());
    s.observe_damage_since(m_after, pudge)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .assert_in(Interval::data(
            "4 post-drop Curse ticks (70 dynamic vs 74 snap)",
            68..=72,
        ));
}

#[test]
fn force_of_nature_on_empty_ground_spends_neither_mana_nor_cooldown() {
    // Casting Nature's Call on genuinely treeless ground spends neither mana nor cooldown
    // (both live Dota 7029 and dotaoss refuse the cast cleanly).
    let (mut s, [np, _pudge]) =
        furion_passive_vs_pudge(7, &[(Ab::SPROUT, 1), (Ab::FORCE_OF_NATURE, 4)], 1200);
    s.hero(np).cast_on(Ab::SPROUT, arena_east(250)).until_cast();
    s.hero(np).set_vitals(None, Some(300));
    s.advance(100.ms());

    // Control: casting on Sprout trees spends 100 mana and starts the 30s cooldown.
    s.hero(np)
        .cast_on(Ab::FORCE_OF_NATURE, arena_east(250))
        .until_cast();
    s.observe(np)
        .ability(Ab::FORCE_OF_NATURE)
        .cooldown
        .assert_in(Interval::data(
            "Control: R4 Force of Nature CD",
            29.s()..=30.s(),
        ));
    s.advance(3.5.s());

    // Refresh and try casting on open treeless ground at ARENA_WEST.
    s.hero(np)
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());
    s.hero(np)
        .try_cast_on(Ab::FORCE_OF_NATURE, ARENA_WEST)
        .allow_rejected();
    s.advance(700.ms());
    s.observe(np)
        .ability(Ab::FORCE_OF_NATURE)
        .cooldown
        .assert_eq(0.s());
    s.observe(np).mana.assert_in(Interval::data(
        "No mana spent on treeless ground (300 + 0.7s regen)",
        300..=304,
    ));
}

#[test]
fn curse_of_the_forest_applies_and_burns_through_bkb() {
    // Shard Curse of the Oldgrowth applies through BKB: the slow stays dormant under Debuff
    // Immunity (280 MS on L1 Pudge), while magical DoT ticks still deal BKB-reduced damage
    // (2 ticks * 24 * 0.73 * 0.40 = 14.0).
    let (mut s, [np, pudge]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(10).shard(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: without BKB, one attack applies Curse, slows Pudge to 252, and burns ~35 over 2 ticks.
    let m_ctrl = s.checkpoint();
    s.hero(np).attack(pudge).until_hit().hold();
    s.observe(pudge)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(252));
    s.advance(2.3.s());
    s.observe_damage_since(m_ctrl, pudge)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .assert_in(Interval::data("Control: 2 bare Curse ticks = 35", 33..=37));
    s.hero(pudge).dispel(false, false);
    s.advance(100.ms());

    // Activate BKB, then attack Pudge once and observe 2 ticks.
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(np).attack(pudge).until_hit().hold();
    s.observe(pudge)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(280));
    s.advance(2.3.s());
    s.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .assert_in(Interval::data(
            "2 Curse ticks through BKB 60% MR = 14",
            13..=16,
        ));
}

/// The images of Nature's Prophet curse whom they strike, as he and his treants do: 10% slower for
/// Pudge, and the burn with it.
#[test]
#[ignore = "pv3 RED: an image of Nature's Prophet lays no Curse of the Oldgrowth"]
fn curse_of_the_oldgrowth_is_laid_by_an_image_of_natures_prophet() {
    let (mut s, [prophet, foe]) = duel(
        Seat::rad(HeroId::FURION)
            .level(15)
            .shard()
            .item(ItemId::MANTA),
        dire(HeroId::PUDGE, 400).item(ItemId::HEART),
    );
    s.hero(prophet).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let (image, spare) = (s.illusion(prophet, 0), s.illusion(prophet, 1));
    s.hero(prophet).destroy(spare);
    s.hero(prophet).at(arena_east(-300)).hold();

    let struck = s.checkpoint();
    s.unit(image).attack(foe).until_hit_on(foe);
    s.unit(image).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::CURSE_OF_THE_FOREST)
        .assert_true();
    s.advance(1.s());
    s.observe_damage_since(struck, foe)
        .by_ability(Ab::CURSE_OF_THE_FOREST)
        .assert_eq(18);
}

/// A treant has Spirit of the Forest of its own, so a Break on Nature's Prophet takes his bonus and
/// leaves the treant its.
#[test]
#[ignore = "pv3 RED: a Break on Nature's Prophet takes Spirit of the Forest from his treants too"]
fn treants_keep_spirit_of_the_forest_while_their_prophet_is_broken() {
    let (mut s, [prophet, foe]) = duel(
        Seat::rad(HeroId::FURION)
            .level(15)
            .skills(&[(Ab::SPROUT, 4), (Ab::FORCE_OF_NATURE, 4)]),
        dire(HeroId::LINA, 700).items([ItemId::HEART; 2]),
    );
    let grove = arena_east(200);
    s.hero(prophet).cast_on(Ab::SPROUT, grove).until_cast();
    s.advance(100.ms());
    s.hero(prophet)
        .cast_on(Ab::FORCE_OF_NATURE, grove)
        .until_cast();
    s.advance(100.ms());
    let treant = |s: &mut TestServer, n| {
        s.summoned(prophet, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", n)
    };
    let striker = treant(&mut s, 0);
    s.unit(striker).at(arena_east(600)).hold();
    for (n, (dx, dy)) in (1..).zip([(700, 100), (700, -100), (790, 60), (790, -60)]) {
        let beside = treant(&mut s, n);
        s.unit(beside).disarm_self(20.s());
        s.unit(beside).at(arena_offset(dx, dy)).hold();
    }
    s.apply_silver_edge_break(prophet);
    s.advance(100.ms());
    s.observe(prophet).broken.assert_true();
    let struck = s.checkpoint();
    s.unit(striker).attack(foe).until_hit_on(foe);
    s.observe_damage_since(struck, foe)
        .assert_in(Interval::data(
            "43..47 with at least 16% for four treants, and 20 on heroes, past 3.5 armor",
            57..=65,
        ));
}

fn druid(east: i32) -> Seat {
    dire(HeroId::LONE_DRUID, east).level(18)
}

/// The extra damage a treant deals heroes reaches a Spirit Bear: 65 raw a blow, not 45, past his
/// armor and his 16 of block.
#[test]
#[ignore = "pv3 RED: a treant deals a Spirit Bear no hero damage"]
fn a_treants_hero_damage_counts_a_spirit_bear() {
    let (mut s, [prophet, druid]) = duel(
        Seat::rad(HeroId::FURION)
            .level(18)
            .skills(&[(Ab::SPROUT, 1), (Ab::FORCE_OF_NATURE, 4)]),
        druid(1200),
    );
    let bear = idle_spirit_bear_at(&mut s, druid, arena_offset(0, 300));
    let grove = arena_offset(0, 900);
    s.hero(prophet).cast_on(Ab::SPROUT, grove).until_cast();
    s.advance(200.ms());
    s.hero(prophet)
        .cast_on(Ab::FORCE_OF_NATURE, grove)
        .until_cast();
    s.advance(300.ms());
    let treant = |s: &mut TestServer, nth| {
        s.summoned(prophet, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", nth)
    };
    for nth in 1..5 {
        let idle = treant(&mut s, nth);
        s.unit(idle).at(arena_offset(1500, 0)).hold();
        s.unit(idle).disarm_self(30.s());
    }
    let treant = treant(&mut s, 0);
    let start = s.checkpoint();
    for _ in 0..6 {
        s.unit(treant).attack(bear).until_hit_on(bear);
    }
    s.unit(treant).stop();
    s.observe_damage_since(start, bear).assert_gt(175);
}
