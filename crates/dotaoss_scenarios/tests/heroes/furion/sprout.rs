//! Section B: Q — Sprout (`furion_sprout`).

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::night_arena;
use std::time::Duration;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{furion_passive_vs_pudge, fx};

#[test]
fn sprout_rank_sweep_mana_cd_range_damage_gleipnir_ground_ally_and_bkb() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 70 / 80 / 90 / 100, CD = 14 / 12 / 10 / 8s, cast_point = 0.35s,
    // range = 625 / 700 / 775 / 850, radius = 275 (+60 Gleipnir -> 335),
    // Magical damage = 70 / 140 / 210 / 280 (on L1 Pudge 27% MR: 51 / 102 / 153 / 204).
    for (rank, mana_cost, cd_s, range, post_mr_dmg, dur_ms) in [
        (1u8, 70, 14u64, 625, 51, 3000u64),
        (2, 80, 12, 700, 102, 3500),
        (3, 90, 10, 775, 153, 4000),
        (4, 100, 8, 850, 204, 4500),
    ] {
        let (mut s, [np, pudge]) = furion_passive_vs_pudge(7, &[(Ab::SPROUT, rank)], range);
        s.hero(np).set_vitals(None, Some(300));
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(np).cast_on(Ab::SPROUT, pudge).until_cast();
        s.observe(np).pos.assert_eq(ARENA_WEST);
        s.observe(np).mana.assert_in(Interval::data(
            "300 - mana_cost + 0.35s regen",
            (300 - mana_cost)..=(300 - mana_cost + 2),
        ));
        s.observe(np)
            .ability(Ab::SPROUT)
            .cooldown
            .assert_in(Interval::data(
                "Sprout CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(100.ms());
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::SPROUT)
            .assert_in(Interval::data(
                "Sprout post-27% MR dmg",
                (post_mr_dmg - 1)..=(post_mr_dmg + 2),
            ));
        // Let Sprout temp trees expire cleanly before next scenario!
        s.advance(Duration::from_millis(dur_ms));
        s.observe(np).alive.assert_true();
    }

    // Gleipnir (+60 -> 335u radius) + Ground cast + Ally unit cast + BKB 60% MR:
    let (mut s2, [np2, ally, pudge2]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(7).learn(Ab::SPROUT, 4),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::PUDGE)
            .east(520) // 320u east of ally (200 -> 520): misses bare 275+24=299, hits Gleipnir 335+24=359!
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s2.advance(100.ms());

    // Bare ground cast at east(200) misses Pudge at east(520) (320u > 299u):
    let m1 = s2.checkpoint();
    s2.hero(np2)
        .cast_on(Ab::SPROUT, arena_east(200))
        .until_cast();
    s2.advance(150.ms());
    s2.observe_damage_since(m1, pudge2)
        .by_ability(Ab::SPROUT)
        .assert_eq(0);

    // With Gleipnir, unit-targeting Ally at east(200) hits Pudge at 320u through BKB (280 * 0.73 * 0.40 = 82)!
    s2.hero(np2).item("item_gungir").refresh_hero(true, true);
    s2.hero(pudge2).use_item("item_black_king_bar").until_cast();
    s2.advance(100.ms());
    let m2 = s2.checkpoint();
    s2.hero(np2).cast_on(Ab::SPROUT, ally).until_cast();
    s2.advance(150.ms());
    s2.observe_damage_since(m2, pudge2)
        .by_ability(Ab::SPROUT)
        .assert_in(Interval::data(
            "Gleipnir R4 Sprout on ally hits 320u enemy through BKB = 82",
            80..=84,
        ));
    s2.advance(4.5.s()); // Let Sprout temp trees expire cleanly!
    s2.observe(np2).alive.assert_true();
}

#[test]
fn sprout_linkens_blocks_lotus_reflects_and_rejects_ancient() {
    let (mut s, [np, pudge]) = furion_passive_vs_pudge(7, &[(Ab::SPROUT, 4)], 450);
    s.hero(np).item(ItemId::HEART);
    s.hero(pudge)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE)
        .item("item_lotus_orb");
    s.advance(100.ms());

    // 1. Linken's Sphere blocks unit-targeted Sprout (0 damage, Linken's on CD).
    let m_lk = s.checkpoint();
    s.hero(np).cast_on(Ab::SPROUT, pudge).until_cast();
    s.advance(200.ms());
    s.observe(pudge)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's CD after blocking Sprout",
            12.s()..=14.s(),
        ));
    s.observe_damage_since(m_lk, pudge)
        .by_ability(Ab::SPROUT)
        .assert_eq(0);

    // 2. Lotus Orb reflects unit-targeted Sprout back onto Furion (both take 1 Sprout hit).
    s.hero(np).refresh_hero(true, true);
    s.hero(pudge)
        .use_item_on("item_lotus_orb", pudge)
        .until_cast();
    let m_lot = s.checkpoint();
    s.hero(np).cast_on(Ab::SPROUT, pudge).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(m_lot, pudge)
        .by_ability(Ab::SPROUT)
        .assert_in(Interval::data("Sprout hits Lotus Pudge = 200", 198..=202));
    s.observe_damage_since(m_lot, np)
        .by_ability(Ab::SPROUT)
        .assert_in(Interval::data(
            "Reflected Sprout hits Furion = 198",
            195..=202,
        ));
    s.advance(4.2.s()); // Let both Sprout rings expire cleanly!

    // 3. Ancient creep rejects unit-targeted Sprout (hard-stopping check last!).
    s.hero(np).refresh_hero(true, true);
    let dragon = s.spawn_demo_neutral_at(np, NeutralKind::BlackDragon, arena_east(350));
    s.advance(100.ms());
    s.hero(np)
        .try_cast_on(Ab::SPROUT, dragon)
        .expect_any_rejected();
}

#[test]
fn furion_sprout_during_tp_scroll_completes_tp_and_defers_cast() {
    let (mut s, [np, pudge]) = furion_passive_vs_pudge(7, &[(Ab::SPROUT, 4)], 450);
    s.hero(np)
        .item("item_tpscroll")
        .refresh_hero(true, true)
        .set_vitals(None, Some(300));
    s.advance(100.ms());

    // In-test control: TP Scroll starts channeling cleanly at ARENA_WEST spending 75 mana.
    s.hero(np).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(Team::Radiant),
    );
    s.advance(0.6.s());
    s.observe(np).pos.assert_eq(ARENA_WEST);
    s.observe(np)
        .mana
        .assert_in(Interval::data("TP Scroll spent 75 mana", 225..=229));

    let m = s.checkpoint();
    s.hero(np).try_cast_on(Ab::SPROUT, pudge).allow_rejected();
    s.advance(3.2.s());
    s.observe(np).pos.assert_outside(ARENA_WEST, fx(1000));
    s.observe_damage_since(m, pudge)
        .by_ability(Ab::SPROUT)
        .assert_eq(0);
    s.advance(4.5.s()); // Ensure any cast Sprout ring expires cleanly here.
    s.observe(np).alive.assert_true();
}

#[test]
fn sprout_unit_target_casts_on_a_bkb_enemy_hero() {
    // Sprout can directly unit-target a Debuff-Immune (BKB) enemy hero: enters 8s CD, plants
    // the ring, and deals BKB-reduced magical damage (280 * 0.73 * 0.40 = 82).
    let (mut s, [np, pudge]) = TestServer::arena([
        Seat::rad(HeroId::FURION).level(7).learn(Ab::SPROUT, 4),
        Seat::dire(HeroId::PUDGE)
            .east(450)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: ground-cast Sprout at BKB Pudge's position hits for ~82.
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_ctrl = s.checkpoint();
    s.hero(np).cast_on(Ab::SPROUT, arena_east(450)).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_ctrl, pudge)
        .by_ability(Ab::SPROUT)
        .assert_in(Interval::data(
            "Control: ground Sprout deals 82 through BKB",
            80..=84,
        ));
    s.advance(4.5.s());

    // Unit-target BKB Pudge directly.
    s.hero(np).refresh_hero(true, true);
    s.hero(pudge).refresh_hero(true, true);
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_unit = s.checkpoint();
    s.hero(np).try_cast_on(Ab::SPROUT, pudge).allow_rejected();
    s.advance(600.ms());
    s.observe(np)
        .ability(Ab::SPROUT)
        .cooldown
        .assert_in(Interval::data(
            "Unit-target Sprout on BKB enters 8s CD",
            7.s()..=8.s(),
        ));
    s.observe_damage_since(m_unit, pudge)
        .by_ability(Ab::SPROUT)
        .assert_in(Interval::data(
            "Unit-target Sprout on BKB deals 82",
            80..=84,
        ));
    s.advance(4.5.s());
    s.observe(np).alive.assert_true();
}

#[test]
fn sprout_traps_standard_and_small_hull_heroes_inside_ring() {
    use dotaoss_testkit::arena_offset;

    for hero in [HeroId::AXE, HeroId::NAGA_SIREN] {
        let (mut s, [np, victim]) = TestServer::arena([
            Seat::rad(HeroId::FURION)
                .at(arena_east(-350))
                .level(7)
                .learn(Ab::SPROUT, 4),
            Seat::dire(hero).at(ARENA_WEST).level(7),
        ])
        .passive()
        .build();
        s.hero(np).cast_on(Ab::SPROUT, ARENA_WEST).until_cast();
        s.advance(100.ms());

        // Attempt to walk out in 4 directions while all 8 Sprout trees (4.5s) remain standing.
        let targets = [
            arena_offset(500, 0),
            arena_offset(500, 500),
            arena_offset(0, 500),
            arena_offset(-500, 500),
        ];
        for dst in targets {
            s.hero(victim).move_to(dst);
            s.advance(800.ms());
            let pos = s.view(victim).pos;
            let dist = ((pos.x.to_int() - ARENA_WEST.x.to_int()).pow(2)
                + (pos.y.to_int() - ARENA_WEST.y.to_int()).pow(2)) as f64;
            assert!(
                dist.sqrt() < 140.0,
                "{hero:?} escaped Sprout ring to {pos:?} (dist={:.1}u >= 140u)",
                dist.sqrt()
            );
        }
    }
}

#[test]
fn sprout_offset_ring_pushes_overlapping_hero_clear_of_trees() {
    let measure = |dx: i32| {
        let (mut s, [np, axe]) = TestServer::arena([
            Seat::rad(HeroId::FURION)
                .at(arena_east(-350))
                .level(7)
                .learn(Ab::SPROUT, 4),
            Seat::dire(HeroId::AXE).at(ARENA_WEST).level(7),
        ])
        .passive()
        .build();
        let center = arena_east(dx);
        s.hero(np).cast_on(Ab::SPROUT, center).until_cast();
        s.advance(150.ms());
        let p = s.view(axe).pos;
        let moved = (((p.x.to_int() - ARENA_WEST.x.to_int()).pow(2)
            + (p.y.to_int() - ARENA_WEST.y.to_int()).pow(2)) as f64)
            .sqrt();
        let dc = (((p.x.to_int() - center.x.to_int()).pow(2)
            + (p.y.to_int() - center.y.to_int()).pow(2)) as f64)
            .sqrt();
        (moved, dc)
    };

    // Center +110u east overlaps Axe with the west tree -> live pushes Axe inward (dc=23u).
    let (moved_110, dc_110) = measure(110);
    assert!(
        moved_110 > 40.0 && dc_110 < 70.0,
        "Sprout at +110u must push Axe inward (moved={moved_110:.1}, dc={dc_110:.1})"
    );

    // Center +150u east places the west tree directly on Axe -> live pushes Axe clear (>70u).
    let (moved_150, _dc_150) = measure(150);
    assert!(
        moved_150 > 70.0,
        "Sprout tree planted directly on Axe (+150u) must push Axe clear (moved={moved_150:.1})"
    );
}

#[test]
fn sprout_ring_never_traps_hero_standing_on_tree_ring() {
    for hero in [HeroId::AXE, HeroId::NAGA_SIREN] {
        for dx in [130, 140, 150, 160, 170, 180, 190] {
            let (mut s, [np, victim]) = TestServer::arena([
                Seat::rad(HeroId::FURION)
                    .at(arena_east(-350))
                    .level(7)
                    .learn(Ab::SPROUT, 4),
                Seat::dire(hero).at(arena_east(dx)).level(7),
            ])
            .passive()
            .build();
            s.hero(np).cast_on(Ab::SPROUT, ARENA_WEST).until_cast();
            s.advance(100.ms());
            let after_spawn = s.view(victim).pos;
            assert_ne!(
                after_spawn,
                arena_east(dx),
                "{hero:?} at +{dx}u must be pushed clear of newly planted Sprout trees"
            );

            // Heroes pushed clear outside the ring walk out east to +900 immediately; heroes pushed
            // clear inside the ring can walk freely across the interior rather than being frozen
            // inside a closed tree cell until expiry.
            let dc_spawn = (((after_spawn.x.to_int() - ARENA_WEST.x.to_int()).pow(2)
                + (after_spawn.y.to_int() - ARENA_WEST.y.to_int()).pow(2))
                as f64)
                .sqrt();
            if dc_spawn > 150.0 {
                s.hero(victim).move_to(arena_east(900));
                s.advance(3.s());
                let after_walk = s.view(victim).pos;
                assert!(
                    after_walk.x.to_int() >= arena_east(890).x.to_int(),
                    "{hero:?} pushed outside Sprout from +{dx}u (dc={dc_spawn:.1}) must walk out to +900, ended at {after_walk:?}"
                );
            } else {
                s.hero(victim).move_to(arena_east(-500));
                s.advance(1.s());
                let after_walk = s.view(victim).pos;
                assert_ne!(
                    after_walk, after_spawn,
                    "{hero:?} pushed inside Sprout from +{dx}u must still be able to walk inside the ring"
                );
            }
        }
    }
}

/// The sight Sprout gives lies over its ring: an enemy outside the trees and within 400 of the
/// middle is seen at night from 1000 away.
#[test]
#[ignore = "pv3 RED: the trees of Sprout stand in the way of its own sight"]
fn sprout_shows_the_ground_beyond_its_own_trees() {
    let (mut s, [prophet, foe]) = night_arena([
        Seat::rad(HeroId::FURION).level(18).learn(Ab::SPROUT, 1),
        Seat::dire(HeroId::LION).offset(950, 380),
    ]);
    s.observe_visible(prophet, foe).assert_false();
    s.hero(prophet).at(arena_east(450));
    s.hero(prophet)
        .cast_on(Ab::SPROUT, arena_east(1000))
        .until_cast();
    s.hero(prophet).at(ARENA_WEST).hold();
    s.advance(500.ms());
    s.observe_visible(prophet, foe).assert_true();
}

/// The eight trees stand 150 from the middle. Each keeps 104 around itself clear for a hero, whatever
/// the size of its body, so an Axe beside a tree, 150 from the middle, comes out on the far side.
#[test]
#[ignore = "pv3 RED: Sprout takes in an Axe who stands 150 from its middle (live pushes him out)"]
fn sprout_pushes_out_a_hero_who_stands_in_a_tree_of_its_ring() {
    let (mut s, [prophet, axe]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .at(arena_east(-350))
            .level(7)
            .learn(Ab::SPROUT, 4),
        Seat::dire(HeroId::AXE).east(150).level(7),
    ])
    .passive()
    .build();
    s.hero(prophet).cast_on(Ab::SPROUT, ARENA_WEST).until_cast();
    s.advance(200.ms());
    s.observe(axe)
        .pos
        .assert_outside(ARENA_WEST, Fixed::from_int(200));
}
