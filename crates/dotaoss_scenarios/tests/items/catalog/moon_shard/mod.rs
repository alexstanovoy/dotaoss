//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Moon Shard (`item_moon_shard`).
//!
//! Build 7029 KV: cost `4000` (`2x item_hyperstone`, 0-cost recipe), `UNIT_TARGET | IMMEDIATE`,
//! `FRIENDLY`, `HERO | CUSTOM`, flags `INVULNERABLE | OUT_OF_WORLD`, carried `+140` AS & `+400`
//! night vision, consumed `+60` AS & `+200` night vision.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// 2x Hyperstone auto-combines into Moon Shard; carried grants `+140` AS, consuming on self
/// removes the item and leaves permanent `+60` AS (persisting through death, Strong dispel, Mute,
/// and Break); second Moon Shard cannot be consumed on self, CAN be consumed on a distant ally
/// globally.
#[test]
fn moon_shard_combine_carried_vs_consumed_as_ally_global_and_death_persistence() {
    // Attacker: L1 Mars (BAT 1.8, AS 118, dmg 49..57 avg 53).
    // Ranged defender: L1 Lina (armor 3.5 -> /1.21, zero melee damage block -> 43.8/hit) with 2x Heart.
    // - Carried Moon Shard (+140 -> 258 AS): 1.8 / 2.58 = 0.698s/hit -> 1 + 14 = 15 hits in 10s (~657 dmg).
    // - Consumed Moon Shard (+60 -> 178 AS): 1.8 / 1.78 = 1.011s/hit -> 1 + 9 = 10 hits in 10s (~438 dmg).
    // - Bare hero (118 AS): 1.8 / 1.18 = 1.525s/hit -> 1 + 6 = 7 hits in 10s (~307 dmg).
    let (mut s, [hero, ally, target]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_hyperstone")
            .item("item_hyperstone"),
        Seat::rad(HeroId::MARS).east(1500),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 2x Hyperstone auto-combined into Moon Shard.
    s.observe(hero).item("item_moon_shard").has.assert_true();
    s.observe(hero).item("item_hyperstone").has.assert_false();

    // Carried Moon Shard (+140 AS -> ~15 hits in 10s -> ~657 dmg).
    let m_car = s.checkpoint();
    s.hero(hero).attack(target).until_hit_on(target);
    s.advance(10.s());
    s.hero(hero).stop();
    s.observe_damage_since(m_car, target)
        .by_attack()
        .assert_in(Interval::data(
            "Carried Moon Shard (+140 AS, 258 total, BAT 1.8): 14..=16 hits * 43.8 on Lina",
            580..=740,
        ));

    // Consume Moon Shard on self -> item deleted, permanent +60 AS (~10 hits in 10s -> ~438 dmg).
    s.hero(target).refresh_hero(true, true);
    s.hero(hero)
        .use_item_on("item_moon_shard", hero)
        .until_cast();
    s.observe(hero).item("item_moon_shard").has.assert_false();

    // Strong dispel + Mute + Break + Death/Respawn do NOT remove consumed Moon Shard buff.
    s.hero(hero).dispel(true, true);
    s.hero(hero).suicide();
    s.advance(200.ms());
    s.observe(hero).alive.assert_false();
    s.hero(hero).respawn();
    s.advance(100.ms());
    s.hero(hero)
        .at(ARENA_WEST)
        .mute(11.s())
        .break_passives(11.s());
    s.advance(100.ms());

    let m_con = s.checkpoint();
    s.hero(hero).attack(target).until_hit_on(target);
    s.advance(10.s());
    s.hero(hero).stop();
    s.observe_damage_since(m_con, target)
        .by_attack()
        .assert_in(Interval::data(
            "Consumed Moon Shard after death+dispel+Mute+Break (+60 AS, 178 total): 9..=11 hits * 43.8",
            375..=505,
        ));

    // Grant 2nd Moon Shard: self-consume rejected (already has buff); global consume on distant
    // ally 1500u away succeeds!
    s.advance(1.5.s());
    s.hero(hero).item("item_moon_shard");
    s.advance(100.ms());

    s.hero(hero)
        .try_use_item_on("item_moon_shard", hero)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(hero).item("item_moon_shard").has.assert_true();

    s.hero(hero)
        .use_item_on("item_moon_shard", ally)
        .until_cast();
    s.observe(hero).item("item_moon_shard").has.assert_false();

    // Verify ally now attacks at consumed +60 AS cadence (~10 hits in 10s, vs 7 bare).
    s.hero(target).refresh_hero(true, true);
    s.hero(ally).at(arena_offset(120, 100));
    s.advance(100.ms());
    let m_ally = s.checkpoint();
    s.hero(ally).attack(target).until_hit_on(target);
    s.advance(10.s());
    s.hero(ally).stop();
    s.observe_damage_since(m_ally, target)
        .by_attack()
        .assert_in(Interval::data(
            "Ally granted consumed Moon Shard (+60 AS, 178 total): 9..=11 hits * 43.8",
            375..=505,
        ));
}

/// Moon Shard's `INVULNERABLE` target flag allows consuming it onto a Cycloned ally, while Mute
/// blocks consuming it.
#[test]
fn moon_shard_targets_cycloned_ally_and_blocked_by_mute() {
    let (mut s, [hero, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_moon_shard")
            .item("item_cyclone"),
        Seat::rad(HeroId::LINA).east(200),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    // While Muted: cannot consume Moon Shard onto ally.
    s.hero(hero).mute(2.s());
    s.advance(100.ms());
    s.hero(hero)
        .try_use_item_on("item_moon_shard", ally)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(hero).item("item_moon_shard").has.assert_true();

    // After Mute expires: ally consumes Moon Shard onto Cycloned (invulnerable) hero.
    s.advance(2.1.s());
    s.hero(ally).item("item_moon_shard");
    s.advance(100.ms());
    s.hero(hero).use_item_on("item_cyclone", hero).until_cast();
    s.advance(200.ms());
    s.observe(hero).invulnerable.assert_true();

    s.hero(ally)
        .use_item_on("item_moon_shard", hero)
        .until_cast();
    s.observe(ally).item("item_moon_shard").has.assert_false();
}

/// Manta illusions inherit carried Moon Shard (`+140` AS) attack speed.
#[test]
fn moon_shard_carried_as_inherited_by_manta_illusions() {
    // L1 Faceless Void (AGI 24, Manta +26 AGI + 15 AS -> 165 AS bare; +140 Moon Shard -> 305 AS).
    // Ranged defender Lina (armor 3.5 -> /1.21, zero melee block) with 2x Heart:
    // Manta melee illusion deals 33% of 87 base dmg = 28.7 / 1.21 = 23.7/hit.
    // At 305 AS (1.7 / 3.05 = 0.557s -> 1 + 17 = 18 hits in 10s): ~427 dmg (bare 165 AS would be 10 hits = 237 dmg).
    let (mut s, [fv, target]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .item(ItemId::MANTA)
            .item("item_moon_shard"),
        Seat::dire(HeroId::LINA)
            .east(1000)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(fv).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(fv, 0);
    let ill1 = s.illusion(fv, 1);
    s.hero(fv).destroy(ill1);
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.hero(target).at(arena_east(220)).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(ill0).attack(target).until_hit_on(target);
    s.advance(10.s());
    s.unit(ill0).stop();
    s.observe_damage_since(m, target)
        .by_attack()
        .assert_in(Interval::data(
            "Single Manta illusion inherits carried Moon Shard (+140 AS -> 305 AS): 17..=19 hits * 23.7",
            380..=470,
        ));
}

/// Moon Shard ordered on self `0.5s` into a TP Scroll channel does not break it: live 7029 holds
/// the order until the channel ends (the Shard is still carried at `+0.3s`), lands the TP, and
/// consumes the Shard on landing.
#[test]
fn moon_shard_ordered_mid_tp_scroll_waits_for_the_channel() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_tpscroll")
            .item("item_moon_shard"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    let fountain = super::begin_second_fountain_tp(&mut s, hero);

    s.hero(hero)
        .try_use_item_on("item_moon_shard", hero)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(hero).item("item_moon_shard").has.assert_true();

    s.advance(2.7.s());
    super::assert_landed_at_fountain(&mut s, hero, fountain);
    s.observe(hero).item("item_moon_shard").has.assert_false();
}

#[test]
#[ignore = "pv3 RED: carried and consumed Moon Shard night vision stack to +600 (1400) instead of taking the unique +400 max (1200) (live Dota 7029: 1300u foe fogged; dotaoss: visible=true)"]
fn moon_shard_carried_and_consumed_night_vision_do_not_stack() {
    // Mars base night vision = 800. Carried Moon Shard (+400) + Consumed Moon Shard (+200):
    // Live Dota 7.42a build 7029 uses unique night vision max -> 800 + 400 = 1200 (1100u visible,
    // 1300u fogged). `dotaoss` adds both -> 1400 (1300u visible).
    let (mut s, [mars, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(1)
            .at(ARENA_WEST)
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::dire(HeroId::PUDGE).level(1).east(1100),
        Seat::dire(HeroId::LION).level(1).east(1300),
    ])
    .all_vision(false)
    .night()
    .passive()
    .build();
    s.advance(200.ms());
    // Consume one Moon Shard while keeping the second carried in inventory.
    s.hero(mars)
        .use_item_on("item_moon_shard", mars)
        .until_cast();
    s.advance(300.ms());
    s.observe(mars).item("item_moon_shard").has.assert_true();
    // Control: 1100u is inside 1200 night vision and visible.
    s.observe_visible(mars, near_foe).assert_true();
    // 1300u is outside 1200 night vision and must remain fogged.
    s.observe_visible(mars, far_foe).assert_false();
}

#[test]
fn moon_shard_consumed_as_not_inherited_by_manta_illusions() {
    // Live Dota 7.42a build 7029: Manta illusions inherit carried Moon Shard AS (+140) but do NOT
    // gain the +60 attack speed from a consumed Moon Shard (compare illusion damage against control).
    let (mut s, [mars_con, mars_ctrl, foe_con, foe_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(1)
            .at(ARENA_WEST)
            .item("item_moon_shard")
            .item(ItemId::MANTA),
        Seat::rad(HeroId::MARS)
            .level(1)
            .offset(0, 500)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(220)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .offset(220, 500)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(mars_con)
        .use_item_on("item_moon_shard", mars_con)
        .until_cast();
    s.advance(100.ms());
    s.hero(mars_con).use_item("item_manta").until_cast();
    s.hero(mars_ctrl).use_item("item_manta").until_cast();
    s.advance(300.ms());

    let ill_con = s.illusion(mars_con, 0);
    let ill_ctrl = s.illusion(mars_ctrl, 0);
    let ill_con_drop = s.illusion(mars_con, 1);
    let ill_ctrl_drop = s.illusion(mars_ctrl, 1);
    s.hero(mars_con).destroy(ill_con_drop);
    s.hero(mars_ctrl).destroy(ill_ctrl_drop);
    s.unit(ill_con).hold();
    s.unit(ill_ctrl).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(ill_con).attack(foe_con).until_hit_on(foe_con);
    s.unit(ill_ctrl).attack(foe_ctrl).until_hit_on(foe_ctrl);
    s.advance(5.s());
    s.unit(ill_con).stop();
    s.unit(ill_ctrl).stop();

    // Without consumed +60 AS, Mars L1 + Manta (+46 AGI, +10 AS -> ~159 AS, BAT 1.8 -> 1.13s/hit)
    // lands 5..=6 hits from first landed hit in 5s (~90..135 dmg); with +60 AS (219 AS -> 0.82s/hit)
    // it would land 7..=8 (~145..185).
    s.observe_damage_since(m, foe_ctrl)
        .by_attack()
        .assert_in(Interval::data(
            "Control Manta illusion without consumed MS",
            80..=135,
        ));
    s.observe_damage_since(m, foe_con)
        .by_attack()
        .assert_in(Interval::data(
            "Consumed MS Manta illusion matches bare control (no +60 AS)",
            80..=135,
        ));
}
