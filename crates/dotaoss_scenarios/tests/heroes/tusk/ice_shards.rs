//! Ice Shards (Q) rank sweep, cast point, directional range, wall blocking, BKB, AoE bonus, and L25R DPS.

use super::*;
use dotaoss_proto::fixed;
use dotaoss_testkit::{Interval, arena_offset};

#[test]
fn ice_shards_rank_sweep_damage_mana_and_cooldown() {
    // Ranks 1..4: damage 75/150/225/300 (0% MR creep), mana 100, CD 23/20/17/14s.
    // L11 Tusk max_mana = 507.
    let (mut s, [t, _foe]) = duel(me().level(11), target_pudge(1500));
    let creep = s.spawn_demo_melee_creep(t, Team::Dire, arena_east(300));
    s.advance(33.ms());

    for (expected_dmg, expected_cd) in [(75, 23.s()), (150, 20.s()), (225, 17.s()), (300, 14.s())] {
        s.hero(t).learn(Ab::ICE_SHARDS, 1).refresh();
        s.set_hp(creep, 550);
        let mark = s.checkpoint();
        s.hero(t)
            .cast_on(Ab::ICE_SHARDS, arena_east(500))
            .until_cast();
        s.observe(t).mana.assert_eq(507 - 100);
        s.observe(t)
            .ability(Ab::ICE_SHARDS)
            .cooldown
            .assert_in(Interval::data(
                "Ice Shards CD (0..=0.15s elapsed before checkpoint)",
                (expected_cd - 150.ms())..=expected_cd,
            ));
        s.advance(450.ms());
        s.observe_damage_since(mark, creep)
            .by_ability(Ab::ICE_SHARDS)
            .assert_eq(expected_dmg);
    }
}

#[test]
fn ice_shards_cast_point_cancel_directional_range_invis_and_negative_controls() {
    // Cancelling during the 0.1s cast point spends 0 mana and triggers 0 cooldown.
    let (mut s, [t, foe]) = duel(
        me().level(11).learn(Ab::ICE_SHARDS, 4),
        target_pudge(400).item("item_invis_sword"),
    );
    let _ = s.hero(t).cast_on(Ab::ICE_SHARDS, arena_east(500));
    s.advance(33.ms());
    s.hero(t).stop();
    s.advance(200.ms());
    s.observe(t).mana.assert_eq(507);
    s.observe(t)
        .ability(Ab::ICE_SHARDS)
        .cooldown
        .assert_eq(0.s());

    // Silence blocks Ice Shards; insufficient mana blocks Ice Shards.
    s.hero(t).control(t, ControlKind::Silence, 1.5.s());
    s.observe(t).silenced.assert_true();
    s.hero(t)
        .try_cast_on(Ab::ICE_SHARDS, arena_east(500))
        .allow_rejected();
    s.advance(250.ms());
    s.observe(t)
        .ability(Ab::ICE_SHARDS)
        .cooldown
        .assert_eq(0.s());
    s.wait_status_end(t, Sf::SILENCED);

    s.set_mana(t, 50);
    s.hero(t)
        .try_cast_on(Ab::ICE_SHARDS, arena_east(500))
        .expect_any_rejected();

    // Cast within 1400 range damages an invisible enemy along the path (300 * 0.73 = 219).
    s.hero(t).refresh();
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_status(foe, Sf::INVISIBLE);
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::ICE_SHARDS, arena_east(1200))
        .until_damage_on(foe);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ICE_SHARDS)
        .assert_eq(219);
}

#[test]
fn ice_shards_spell_amp_magic_resist_bkb_and_gleipnir_width() {
    // Kaya (+6% spell amp), Cloak (18% MR -> total MR 1 - 0.73*0.82 = 40.14% -> *0.5986),
    // BKB (+60% MR -> *0.73*0.40 = 0.292 -> 300 * 0.292 = 87.6 -> 87..=88).
    let (mut s, [t, foe_cloak, foe_bkb]) = arena_passive([
        me().level(11).learn(Ab::ICE_SHARDS, 4).item("item_kaya"),
        target_pudge(300).item("item_cloak"),
        Seat::dire(Hero::PUDGE)
            .at(arena_offset(500, 0))
            .passive()
            .item("item_black_king_bar"),
    ]);
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();

    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::ICE_SHARDS, arena_east(700))
        .until_damage_on(foe_bkb);
    // Cloak Pudge + Kaya (+6%): 300 * 1.06 * 0.73 * 0.82 = 190.35 -> 190..=191.
    s.observe_damage_since(mark, foe_cloak)
        .by_ability(Ab::ICE_SHARDS)
        .assert_in(Interval::data(
            "300 * 1.06 * 0.73 * 0.82 = 190.35",
            190..=191,
        ));
    // BKB Pudge + Kaya (+6%): 300 * 1.06 * 0.73 * 0.40 = 92.86 -> 92..=93.
    s.observe_damage_since(mark, foe_bkb)
        .by_ability(Ab::ICE_SHARDS)
        .assert_in(Interval::data("300 * 1.06 * 0.73 * 0.40 = 92.86", 92..=93));

    // Gleipnir widens shard_width from 200 to 260 (+60 AoE): a creep offset +230y perpendicular
    // misses without Gleipnir (200 + 16 hull = 216 < 230) and hits with Gleipnir (260 + 16 = 276 > 230).
    let (mut s2, [t2, _foe2]) = duel(me().level(11).learn(Ab::ICE_SHARDS, 4), target_pudge(1500));
    let side_creep = s2.spawn_demo_melee_creep(t2, Team::Dire, arena_offset(200, 230));
    s2.advance(33.ms());

    let mark_miss = s2.checkpoint();
    s2.hero(t2)
        .cast_on(Ab::ICE_SHARDS, arena_east(600))
        .until_cast();
    s2.advance(700.ms());
    s2.observe_damage_since(mark_miss, side_creep)
        .by_ability(Ab::ICE_SHARDS)
        .assert_eq(0);

    s2.hero(t2).item("item_gungir").refresh();
    let mark_hit = s2.checkpoint();
    s2.hero(t2)
        .cast_on(Ab::ICE_SHARDS, arena_east(600))
        .until_damage_on(side_creep);
    s2.observe_damage_since(mark_hit, side_creep)
        .by_ability(Ab::ICE_SHARDS)
        .assert_eq(300);
}

#[test]
fn ice_shards_wall_blocks_movement_and_expires_after_rank1_4s_duration() {
    // R1 wall duration = 4.0s. Cast at arena_east(400) so the semicircular arc blocks Pudge at
    // arena_east(300) from walking straight east to arena_east(800).
    let (mut s, [t, foe]) = duel(me().level(11).learn(Ab::ICE_SHARDS, 1), target_pudge(300));
    s.hero(t)
        .cast_on(Ab::ICE_SHARDS, arena_east(400))
        .until_damage_on(foe);
    s.advance(250.ms());
    // Try walking straight east through the ice barrier for 0.8s: wall impedes straight passage
    // (unblocked 280 MS * 0.8s = 224u -> would reach x >= 520).
    let _ = s.hero(foe).move_to(arena_east(800));
    s.advance(800.ms());
    s.hero(foe).stop();
    s.observe(foe)
        .pos
        .assert_outside(arena_east(800), fixed!(350));

    // After R1 4.0s duration expires, Pudge can walk straight through to arena_east(800).
    s.advance(3.5.s());
    let _ = s.hero(foe).move_to(arena_east(800));
    s.advance(2.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(800),
        Interval::data("walked through after wall expired", fixed!(0)..=fixed!(64)),
    );
}

/// Live Dota 7.42a (build 7029): the L25R pocket damage is one 110 tick a second, the first more
/// than 1.2s after the shards' first hit (nothing at +1.0s, one `110 * 0.73 = 80.3` tick by +2.0s,
/// six ticks by +6.9s; Dota reports `0 / 81 / 486`). `dotaoss` pulses 55 every 0.5s from the
/// wall's spawn (`systems/tusk.rs`, `spawn_ice_shards_wall`: `interval = 15`): `82 / 164 / 574`.
#[test]
fn ice_shards_l25_pocket_damage_ticks_once_a_second() {
    let (mut s, [t, foe]) = duel(
        me().level(25)
            .learn(Ab::ICE_SHARDS, 4)
            .talent("special_bonus_unique_tusk_shard_dps"),
        target_pudge(300).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    s.hero(t)
        .cast_on(Ab::ICE_SHARDS, arena_east(450))
        .until_damage_on(foe);
    let mark = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ICE_SHARDS)
        .assert_eq(0);
    s.advance(1.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ICE_SHARDS)
        .assert_in(Interval::data(
            "1 tick: 110 * 0.73 = 80.3 (Dota 7029: 81)",
            80..=81,
        ));
    s.advance(4.9.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ICE_SHARDS)
        .assert_in(Interval::data(
            "6 ticks: 6 * 110 * 0.73 = 481.8 (Dota 7029: 486)",
            480..=487,
        ));
}

#[test]
fn ice_shards_l25_talent_deals_dps_and_50_pct_slow_and_bkb_suppresses_slow() {
    // L25R (`special_bonus_unique_tusk_shard_dps`): 50% move slow (280 -> 140 MS) and 110 DPS
    // inside the shard pocket (cast at 450, target standing in pocket at 300).
    let (mut s, [t, foe]) = duel(
        me().level(25)
            .learn(Ab::ICE_SHARDS, 4)
            .talent("special_bonus_unique_tusk_shard_dps"),
        target_pudge(300).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::ICE_SHARDS, arena_east(450))
        .until_damage_on(foe);
    s.advance(2.8.s());
    // Initial 300 * 0.73 = 219 plus pocket ticks -> total 381 on live Dota 7029.
    // The exact tick schedule is pinned by `ice_shards_l25_pocket_damage_ticks_once_a_second`.
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ICE_SHARDS)
        .assert_in(Interval::data(
            "219 and two pocket ticks, live 381",
            380..=382,
        ));
    s.observe(foe).move_speed.assert_eq(fixed!(140));

    // Under BKB, the 50% slow is suppressed (move_speed stays 280).
    let (mut s2, [t2, foe2]) = duel(
        me().level(25)
            .learn(Ab::ICE_SHARDS, 4)
            .talent("special_bonus_unique_tusk_shard_dps"),
        target_pudge(300).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_black_king_bar",
        ]),
    );
    s2.hero(foe2).use_item("item_black_king_bar").until_cast();
    let mark2 = s2.checkpoint();
    s2.hero(t2)
        .cast_on(Ab::ICE_SHARDS, arena_east(450))
        .until_damage_on(foe2);
    s2.advance(1.5.s());
    s2.observe(foe2).move_speed.assert_eq(fixed!(280));
    s2.observe_damage_since(mark2, foe2)
        .by_ability(Ab::ICE_SHARDS)
        .assert_in(Interval::data("what BKB lets through, live 121", 120..=122));
}

/// A hero standing where the wall comes up is set down beside it.
#[test]
#[ignore = "pv3 RED: Ice Shards leaves a hero standing inside its wall: live sets Pudge down 116 units from the spot, dotaoss leaves him on it"]
fn ice_shards_sets_aside_a_hero_who_stands_where_the_wall_rises() {
    let (mut s, [tusk, pudge]) = arena_passive([
        me().level(20).learn(Ab::ICE_SHARDS, 4),
        target_pudge(600).level(20),
    ]);
    s.advance(300.ms());
    let mark = s.checkpoint();
    s.hero(tusk)
        .cast_on(Ab::ICE_SHARDS, arena_east(600))
        .until_cast();
    s.advance(1.s());
    // Control: the shards have hit him.
    s.observe_damage_since(mark, pudge)
        .by_ability(Ab::ICE_SHARDS)
        .assert_in(Interval::data("300 less Pudge's 31 %", 206..=208));
    s.observe(pudge)
        .pos
        .assert_outside(arena_east(600), fixed!(100));
}
