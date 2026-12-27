//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Sacred Relic
//! (`item_relic`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// L1 solo Axe (STR 25 + 1 One Man Army = 26 STR): base 57..61 (avg 59). Sacred Relic (3400g): +55 raw dmg.
/// Target: L1 Lion (ranged -> zero melee block; 3.0 armor -> phys mult 0.84746).
#[test]
fn relic_bonus_damage_stacking_backpack_drop_and_hit() {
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
    s.hero(axe).item("item_relic");
    s.advance(100.ms());
    s.observe(axe).item("item_relic").has.assert_true();
    s.observe(axe).attack_damage.assert_eq(114);

    // Landed hit: 112..116 * 0.84746 = 94..99.
    let m1 = s.checkpoint();
    s.hero(axe).attack(lion).until_hit_on(lion);
    s.hero(axe).stop();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "1x Sacred Relic hit on 3.0 armor Lion (112..116 * 0.8475)",
            94..=99,
        ));

    // 2x Sacred Relic: +110 -> avg 169.
    s.hero(axe).item("item_relic");
    s.advance(100.ms());
    s.observe(axe).attack_damage.assert_eq(169);

    // Backpack slot 0 -> slot 6: immediate loss (-55 -> 114); wait 5.5s, return slot 6 -> slot 0: 6s mute then 169.
    s.hero(axe)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(axe).attack_damage.assert_eq(114);
    s.hero(axe)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(axe).attack_damage.assert_eq(114);
    s.advance(3.2.s());
    s.observe(axe).attack_damage.assert_eq(169);

    // Drop both copies adjacent -> back to 59.
    s.hero(axe).drop_item("item_relic", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(axe).attack_damage.assert_eq(114);
    s.hero(axe).drop_item("item_relic", arena_offset(40, 40));
    s.advance(400.ms());
    s.observe(axe).item("item_relic").has.assert_false();
    s.observe(axe).attack_damage.assert_eq(59);
}

/// Passive +55 damage persists under Break/Mute/Silence/Hex, is muted on foreign owner, and is
/// NOT inherited by Manta illusions (huge contrast: 18..20 without vs 34..36 if inherited).
#[test]
fn relic_status_immunity_foreign_mute_and_illusion_no_inheritance() {
    let (mut s, [axe, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_relic")
            .item("item_manta"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 110)),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(220))
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Axe (58) + Manta (+10 STR = 68) + Relic (+55) = 123.
    s.observe(axe).attack_damage.assert_eq(123);
    for ctrl in [
        ControlKind::Break,
        ControlKind::Mute,
        ControlKind::Silence,
        ControlKind::Hex,
    ] {
        s.hero(lion).control(axe, ctrl, 1.s());
        s.advance(100.ms());
        s.observe(axe).attack_damage.assert_eq(123);
        s.advance(1.1.s());
    }

    // Manta illusion deals 33% of base 66..70 only (18..20); raw +55 is NOT inherited.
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
            "Manta illusion ignores +55 raw Relic (66..70*0.33*0.8475)",
            18..=20,
        ));

    // Give to ally Lion (base 51): foreign-owned -> muted -> stays 51.
    s.observe(ally).attack_damage.assert_eq(51);
    s.hero(axe).put_item("item_relic", ally);
    s.advance(500.ms());
    s.observe(ally).item("item_relic").has.assert_true();
    s.observe(ally).attack_damage.assert_eq(51);
}
