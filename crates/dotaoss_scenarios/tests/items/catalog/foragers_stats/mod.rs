//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Forager's Pine Cone (`item_foragers_stats`).
//!
//! Build 7029 KV: unpurchasable/unsellable Forager's Kit consumable (`ItemCost = 0`,
//! `ItemPurchasable = 0`, `ItemSellable = 0`, `ItemStackable = 1`, `ItemStackableMax = 5`,
//! `IsTempestDoubleClonable = 0`, `AbilityBehavior = IMMEDIATE | NO_TARGET |
//! OPTIONAL_UNIT_TARGET | DONT_RESUME_ATTACK`), `bonus_stat = 1`, `bonus_stat_uni = 0.4`,
//! `bonus_move_speed = 3` (passive per charge while carried).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, fixed};

/// Carrying 1x `item_foragers_stats` grants passive `+3` MS (`310 -> 313`), and eating it grants
/// a permanent, undispellable, death-persistent `+1` primary attribute on non-Universal heroes
/// (Mars STR +1 -> `+20` HP, `+1` dmg) and `+0.4` all stats on Universal heroes (Bane x5 -> `+2.0`
/// all stats = `+40` HP / `+24` mana), blocked by Mute (not Silence), unaffected by Break, and
/// dropping passive MS cleanly once consumed.
#[test]
fn foragers_stats_primary_vs_universal_consume_death_persist_mute_silence_and_break() {
    // L1 Mars: STR 23 (660 HP), avg dmg 53, MS 310 (+3 passive while carrying 1x = 313).
    // Eating 2x sequentially -> STR +2 (700 HP, avg dmg 55), MS back to 310 once bag is empty!
    // L1 Bane: Universal 23/23/23 (660 HP, 351 mana, MS 305).
    // Eating 5x sequentially -> +2.0 all stats (700 HP, 375 mana), MS back to 305!
    let (mut s, [mars, bane, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_foragers_stats"),
        Seat::rad(HeroId::BANE).east(250),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();

    // 1. Passive while carrying 1 charge: +3 MS (310 -> 313), 0 HP bonus before eating.
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).move_speed.assert_eq(fixed!(313));

    // 2. Mute blocks eating; Silence allows eating!
    s.hero(mars).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item("item_foragers_stats")
        .allow_rejected();
    s.advance(100.ms());
    s.observe(mars)
        .item("item_foragers_stats")
        .has
        .assert_true();

    s.advance(2.1.s());
    s.hero(mars).control(mars, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(mars).use_item("item_foragers_stats").until_cast();
    s.observe(mars)
        .item("item_foragers_stats")
        .has
        .assert_false();
    s.observe(mars).max_hp.assert_eq(680);
    s.observe(mars).attack_damage.assert_eq(54);
    s.observe(mars).move_speed.assert_eq(fixed!(310));

    // Eating a 2nd Pine Cone stacks permanent +2 STR (700 HP, avg dmg 55).
    s.hero(mars).item("item_foragers_stats");
    s.advance(100.ms());
    s.hero(mars).use_item("item_foragers_stats").until_cast();
    s.observe(mars).max_hp.assert_eq(700);
    s.observe(mars).attack_damage.assert_eq(55);

    // 3. Undispellable (Strong dispel), unaffected by Break, persists through death & respawn!
    s.hero(mars)
        .dispel(true, true)
        .control(mars, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(700);
    s.hero(mars).suicide();
    s.advance(200.ms());
    s.hero(mars).respawn();
    s.advance(100.ms());
    s.observe(mars).max_hp.assert_eq(700);

    // 4. Universal hero Bane eating 5x sequentially -> +2.0 all stats (700 HP, 375 mana)!
    for _ in 0..5 {
        s.hero(bane).item("item_foragers_stats");
        s.advance(100.ms());
        s.hero(bane).use_item("item_foragers_stats").until_cast();
    }
    s.observe(bane)
        .item("item_foragers_stats")
        .has
        .assert_false();
    s.observe(bane).max_hp.assert_eq(700);
    s.observe(bane).max_mana.assert_eq(375);
}

/// On live Dota 7029, carrying a 2-charge stack of `item_foragers_stats` grants `+6` passive move
/// speed (`310 -> 316`, `+3` per charge).
#[test]
fn foragers_stats_passive_move_speed_scales_with_stack_charges() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_foragers_stats"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    // Control: 1 charge grants +3 MS (310 -> 313).
    s.observe(mars).move_speed.assert_eq(fixed!(313));

    // Adding a 2nd charge stacks passive move speed to +6 (310 -> 316) on live Dota 7029!
    s.hero(mars).item("item_foragers_stats");
    s.advance(100.ms());
    s.observe(mars)
        .item("item_foragers_stats")
        .charges
        .assert_eq(2);
    s.observe(mars).move_speed.assert_eq(fixed!(316));
}

/// A Forager's Pine Cone eaten `0.5s` into a TP Scroll channel does not break it: live 7029 holds
/// the order until the channel ends (the Pine Cone is still carried at `+0.3s`), lands the TP,
/// and eats it on landing (`+1` STR: `660 -> 680` max HP).
#[test]
fn foragers_stats_ordered_mid_tp_scroll_waits_for_the_channel() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_tpscroll")
            .item("item_foragers_stats"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    let fountain = super::begin_second_fountain_tp(&mut s, mars);

    s.hero(mars)
        .try_use_item("item_foragers_stats")
        .allow_rejected();
    s.advance(300.ms());
    s.observe(mars)
        .item("item_foragers_stats")
        .has
        .assert_true();

    s.advance(2.7.s());
    super::assert_landed_at_fountain(&mut s, mars, fountain);
    s.observe(mars)
        .item("item_foragers_stats")
        .has
        .assert_false();
    s.observe(mars).max_hp.assert_eq(680);
}

/// Tempest Double does not copy Forager's Pine Cone (`IsTempestDoubleClonable = 0`), though it copies the
/// Ogre Axe beside it.
#[test]
fn foragers_stats_is_not_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_foragers_stats", false);
}

/// Manta illusions do not inherit permanent attributes granted by consumed Forager's Pine Cones
/// (`modifier_item_foragers_nuts_consumed`).
#[test]
#[ignore = "pv3 RED: Manta illusions inherit permanent stats from consumed Forager's Pine Cones (live act: illusion max_hp=860; dotaoss SOFT: max_hp=920)"]
fn foragers_stats_manta_illusion_does_not_inherit_consumed_stats() {
    // L1 Mars: STR 23 (660 HP) + Manta (+10 STR -> 860 HP).
    // Eating 3 Pine Cones grants Mars +3 STR (+60 HP -> 920 HP), while Manta illusions stay at 860 HP.
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_manta"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    // Control: bare Mars + Manta starts at 860 HP.
    s.observe(mars).max_hp.assert_eq(860);

    for _ in 0..3 {
        s.hero(mars).item("item_foragers_stats");
        s.advance(100.ms());
        s.hero(mars).use_item("item_foragers_stats").until_cast();
    }
    // Control: hero Mars gains +60 max HP (920).
    s.observe(mars).max_hp.assert_eq(920);

    s.hero(mars).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(mars, 0);
    // Illusion inherits Manta's +10 STR (860 HP) but not the consumed Pine Cones.
    s.observe(ill).max_hp.assert_eq(860);
}
