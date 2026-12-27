//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Mithril Hammer
//! (`item_mithril_hammer`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// L1 solo Axe (STR 25 + 1 One Man Army = 26 STR): base 57..61 (avg 59). Mithril Hammer (1600g): +24 raw bonus dmg.
/// Target: L1 Lion (ranged -> zero melee damage block; 3.0 armor -> phys mult 0.84746).
#[test]
fn mithril_hammer_bonus_damage_stacking_backpack_drop_and_hit() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(140))
            .item("item_heart"),
    ])
    .passive()
    .build();

    s.observe(axe).attack_damage.assert_eq(59);
    s.hero(axe).item("item_mithril_hammer");
    s.advance(100.ms());
    s.observe(axe).item("item_mithril_hammer").has.assert_true();
    s.observe(axe).attack_damage.assert_eq(83);

    // Landed hit: 81..85 * 0.84746 = 68..73.
    let m1 = s.checkpoint();
    s.hero(axe).attack(lion).until_hit_on(lion);
    s.hero(axe).stop();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "1x Mithril Hammer hit on 3.0 armor Lion (81..85 * 0.8475)",
            68..=73,
        ));

    // 2x Mithril Hammer: +48 -> avg 107.
    s.hero(axe).item("item_mithril_hammer");
    s.advance(100.ms());
    s.observe(axe).attack_damage.assert_eq(107);

    // Backpack slot 0 -> slot 6: immediate loss (-24 -> 83); wait 5.5s, return slot 6 -> slot 0: 6s mute then 107.
    s.hero(axe)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(axe).attack_damage.assert_eq(83);
    s.hero(axe)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(axe).attack_damage.assert_eq(83);
    s.advance(3.2.s());
    s.observe(axe).attack_damage.assert_eq(107);

    // Drop both copies adjacent -> back to 59.
    s.hero(axe)
        .drop_item("item_mithril_hammer", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(axe).attack_damage.assert_eq(83);
    s.hero(axe)
        .drop_item("item_mithril_hammer", arena_offset(40, 40));
    s.advance(400.ms());
    s.observe(axe)
        .item("item_mithril_hammer")
        .has
        .assert_false();
    s.observe(axe).attack_damage.assert_eq(59);
}

/// Passive +24 damage persists under Break/Mute/Silence/Hex, is muted on foreign owner, and is
/// NOT inherited by Manta illusions.
#[test]
fn mithril_hammer_status_immunity_foreign_mute_and_illusion_no_inheritance() {
    let (mut s, [axe, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_mithril_hammer")
            .item("item_manta"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 110)),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(220))
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Axe (58) + Manta (+10 STR = 68) + Mithril Hammer (+24) = 92.
    s.observe(axe).attack_damage.assert_eq(92);
    for ctrl in [
        ControlKind::Break,
        ControlKind::Mute,
        ControlKind::Silence,
        ControlKind::Hex,
    ] {
        s.hero(lion).control(axe, ctrl, 1.s());
        s.advance(100.ms());
        s.observe(axe).attack_damage.assert_eq(92);
        s.advance(1.1.s());
    }

    // Manta illusion deals 33% of base 66..70 only (NOT +24 raw) -> 18..20 on 3.0 armor Lion.
    // (With +24 raw inherited it would deal 90..94 * 0.33 * 0.8475 = 25..27.)
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(axe, 0);
    s.unit(ill).stop();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.unit(ill).attack(lion).until_hit_on(lion);
    s.unit(ill).stop();
    s.observe_damage_since(m_ill, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion ignores +24 raw Mithril Hammer (66..70*0.33*0.8475)",
            18..=20,
        ));

    // Give to ally Lion (base 51): foreign-owned -> muted -> stays 51.
    s.observe(ally).attack_damage.assert_eq(51);
    s.hero(axe).put_item("item_mithril_hammer", ally);
    s.advance(500.ms());
    s.observe(ally)
        .item("item_mithril_hammer")
        .has
        .assert_true();
    s.observe(ally).attack_damage.assert_eq(51);
}
