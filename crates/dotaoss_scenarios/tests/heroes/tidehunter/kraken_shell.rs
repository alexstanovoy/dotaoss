//! Tidehunter Kraken Shell (W) passive/active damage block, undispellable active buff,
//! Break disable, and BKB Break suppression scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn tidehunter_kraken_shell_block_active_undispellable_break_and_bkb_suppression() {
    // Build 7029 Kraken Shell:
    //   passive block = 15 / 35 / 55 / 75 (+1 per Leviathan's Catch stack);
    //   active: 45 mana, 30s CD, 4.0s duration, doubles block (200%), slows self -40% (300 -> 180 MS),
    //   UNDISPELLABLE by Basic dispel, Break disables BOTH passive and active block; BKB suppresses Break!
    let (mut s, [tide, sven]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(20)
            .learn(Ab::KRAKEN_SHELL, 4)
            .items(["item_black_king_bar", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(10)
            .items(["item_relic", "item_relic", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Activate Kraken Shell: -40% self slow (300 -> 180 MS), 30s CD, undispellable by Basic dispel!
    s.hero(tide)
        .cast(Ab::KRAKEN_SHELL)
        .until_effect(tide, Ef::TIDEHUNTER_KRAKEN_SHELL_BOOST);
    s.observe(tide).move_speed.assert_eq(fx(180));
    s.observe(tide)
        .ability(Ab::KRAKEN_SHELL)
        .cooldown
        .assert_in(Interval::data("Kraken Shell 30s CD", 29.0.s()..=30.0.s()));
    s.hero(tide).dispel(false, true);
    s.observe(tide)
        .has_effect(Ef::TIDEHUNTER_KRAKEN_SHELL_BOOST)
        .assert_true();

    // Active doubles block (75+10 catches = 85 -> 170 block): Sven (~330 raw) hits for ~109!
    let m_act = s.checkpoint();
    s.hero(sven).attack(tide).until_hit_on(tide);
    s.hero(sven).stop();
    s.observe_damage_since(m_act, tide)
        .by_attack()
        .assert_in(Interval::data(
            "Kraken Shell active doubles block (~109 dmg vs ~221 broken)",
            90..=130,
        ));

    // Break disables active Kraken Shell block completely -> Sven deals full ~221 post-armor damage!
    s.break_passives(tide, 3.s());
    s.observe(tide).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(sven).attack(tide).until_hit_on(tide);
    s.hero(sven).stop();
    s.observe_damage_since(m_brk, tide)
        .by_attack()
        .assert_in(Interval::data(
            "Broken Kraken Shell active blocks 0 (~200..=245 dmg)",
            195..=250,
        ));

    // BKB suppresses Break (wait 100ms for suppression to apply) -> active block returns (~110 dmg)!
    s.hero(tide).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(tide).broken.assert_false();
    let m_bkb = s.checkpoint();
    s.hero(sven).attack(tide).until_hit_on(tide);
    s.hero(sven).stop();
    s.observe_damage_since(m_bkb, tide)
        .by_attack()
        .assert_in(Interval::data(
            "BKB suppresses Break and restores Kraken Shell block (~110)",
            90..=135,
        ));

    // Active boost expires after 4.0s and MS returns to 300.
    s.advance(4.5.s());
    s.observe(tide)
        .has_effect(Ef::TIDEHUNTER_KRAKEN_SHELL_BOOST)
        .assert_false();
    s.observe(tide).move_speed.assert_eq(fx(300));
}

#[test]
fn tidehunter_kraken_shell_active_does_not_cancel_tp_scroll() {
    // Build 7029 Kraken Shell active is NO_TARGET | IMMEDIATE without IGNORE_CHANNEL. Live Dota
    // runs IMMEDIATE casts beside the current channel, so the TP Scroll still lands at the
    // fountain.
    let (mut s, [tide, _]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(10)
            .learn(Ab::KRAKEN_SHELL, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1500).held().no_auto_attack(),
    ])
    .build();
    let start_pos = arena_east(0);
    let radiant_fountain = Vec2::from_ints(1760, 2278);

    // Control: an uninterrupted TP Scroll lands far from the arena in both engines.
    s.hero(tide).refresh_hero(true, true);
    s.hero(tide)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, radiant_fountain);
    s.advance(4.s());
    s.observe(tide).pos.assert_outside(start_pos, fx(2000));

    s.hero(tide)
        .at(start_pos)
        .stop()
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.hero(tide)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, radiant_fountain);
    s.advance(1.s());
    s.hero(tide).cast(Ab::KRAKEN_SHELL).until_cast();
    // Control: the active applies its boost in both engines.
    s.observe(tide)
        .has_effect(Ef::TIDEHUNTER_KRAKEN_SHELL_BOOST)
        .assert_true();
    // Live keeps channelling and teleports.
    s.advance(3.s());
    s.observe(tide).pos.assert_outside(start_pos, fx(2000));
}

#[test]
#[ignore = "pv3 RED: Kraken Shell forgets the damage past its threshold"]
fn kraken_shell_counts_on_from_the_damage_past_its_threshold() {
    let (mut s, [tidehunter, lion]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(18)
            .learn(Ab::KRAKEN_SHELL, 1)
            .items([ItemId::HEART, ItemId::HEART]),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // 600 at rank 1: the shell purges once, with 300 to spare.
    s.hero(lion).hit(tidehunter, 900, DamageKind::Pure);
    s.advance(100.ms());
    s.hero(lion).stun(tidehunter, 5.s());
    s.advance(100.ms());
    s.hero(lion).hit(tidehunter, 250, DamageKind::Pure);
    s.advance(100.ms());
    // Control: 550 purge nothing.
    s.observe(tidehunter).stunned.assert_true();
    s.hero(lion).hit(tidehunter, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(tidehunter).stunned.assert_false();
}
