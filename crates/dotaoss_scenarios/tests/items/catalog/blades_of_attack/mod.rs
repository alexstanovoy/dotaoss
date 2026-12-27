//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Blades of Attack
//! (`item_blades_of_attack`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// L1 solo Axe (STR 25 + 1 from One Man Army innate at 3.0 armor = 26 STR): base 31..35 + 26 = 57..61 (avg 59).
/// Target: L1 Lion (ranged -> zero melee damage block; 3.0 armor -> phys mult 1 - 0.18/1.18 = 0.84746).
/// Blades of Attack (`item_blades_of_attack`, 450g): +9 raw bonus attack damage.
#[test]
fn blades_of_attack_bonus_damage_stacking_backpack_drop_and_hit() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(140))
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control without Blades of Attack: avg 59; hit on 3.0 armor Lion = 57..61 * 0.84746 = 48..52.
    s.observe(axe).attack_damage.assert_eq(59);
    let m0 = s.checkpoint();
    s.hero(axe).attack(lion).until_hit_on(lion);
    s.hero(axe).stop();
    s.observe_damage_since(m0, lion)
        .by_attack()
        .assert_in(Interval::data(
            "L1 solo Axe control hit on 3.0 armor Lion (57..61 * 0.8475)",
            48..=52,
        ));

    // Equip 1x Blades of Attack: +9 dmg -> avg 68; hit = 66..70 * 0.84746 = 55..60.
    s.hero(axe).item("item_blades_of_attack");
    s.advance(100.ms());
    s.observe(axe)
        .item("item_blades_of_attack")
        .has
        .assert_true();
    s.observe(axe).attack_damage.assert_eq(68);
    let m1 = s.checkpoint();
    s.hero(axe).attack(lion).until_hit_on(lion);
    s.hero(axe).stop();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "1x Blades of Attack hit on 3.0 armor Lion (66..70 * 0.8475)",
            55..=60,
        ));

    // Equip 2nd Blades of Attack: raw damage stacks (+18 total -> avg 77).
    s.hero(axe).item("item_blades_of_attack");
    s.advance(100.ms());
    s.observe(axe).attack_damage.assert_eq(77);

    // Move slot 0 copy to backpack (slot 6) -> immediate loss of 9 damage (avg 68).
    // Wait 5.5s in backpack (past dotaoss's spurious first-entry grace; immediate swap pinned by RED in energy_booster).
    s.hero(axe)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(axe).attack_damage.assert_eq(68);

    // Return slot 6 to slot 0 outside shop -> muted for 6s (68 at 3s, restores 77 after 6s).
    s.hero(axe)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(axe).attack_damage.assert_eq(68);
    s.advance(3.2.s());
    s.observe(axe).attack_damage.assert_eq(77);

    // Drop both copies adjacent -> returns to base 59.
    s.hero(axe)
        .drop_item("item_blades_of_attack", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(axe).attack_damage.assert_eq(68);
    s.hero(axe)
        .drop_item("item_blades_of_attack", arena_offset(40, 40));
    s.advance(400.ms());
    s.observe(axe)
        .item("item_blades_of_attack")
        .has
        .assert_false();
    s.observe(axe).attack_damage.assert_eq(59);
}

/// Passive raw damage persists under Break, Mute, Silence, and Hex; foreign-owned Blades of Attack
/// given to an ally is muted (grants +0); Manta illusions do NOT inherit raw `+bonus_damage`.
#[test]
fn blades_of_attack_status_immunity_foreign_mute_and_illusion_no_inheritance() {
    let (mut s, [axe, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blades_of_attack")
            .item("item_manta"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 110)),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(220))
            .item("item_heart"),
    ])
    .passive()
    .build();

    // L1 Axe + Manta (+10 STR -> base 66..70 avg 68) + Blades (+9) = 77.
    s.observe(axe).attack_damage.assert_eq(77);

    // Break, Mute, Silence, Hex do NOT strip passive raw attack damage.
    for ctrl in [
        ControlKind::Break,
        ControlKind::Mute,
        ControlKind::Silence,
        ControlKind::Hex,
    ] {
        s.hero(lion).control(axe, ctrl, 1.s());
        s.advance(100.ms());
        s.observe(axe).attack_damage.assert_eq(77);
        s.advance(1.1.s());
    }

    // Manta melee illusion deals 33% of BASE damage only (raw +9 is NOT inherited).
    // Base = 66..70; 33% = 21.78..23.10; on 3.0 armor Lion (0.84746) = 18..20 dmg.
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
            "Manta illusion hit ignores +9 raw Blades damage (66..70*0.33*0.8475)",
            18..=20,
        ));

    // Give Blades of Attack to ally Lion (base avg 51): foreign-owned non-shareable item grants +0.
    s.observe(ally).attack_damage.assert_eq(51);
    s.hero(axe).put_item("item_blades_of_attack", ally);
    s.advance(500.ms());
    s.observe(axe)
        .item("item_blades_of_attack")
        .has
        .assert_false();
    s.observe(ally)
        .item("item_blades_of_attack")
        .has
        .assert_true();
    s.observe(ally).attack_damage.assert_eq(51);
}

/// Blades of Attack (+9 raw damage) is apportioned by Divided We Stand R1 (50% penalty -> +5 dmg
/// on main and clone: L10 Meepo 72 -> 77) and auto-combines with Boots and Chainmail into Phase Boots.
#[test]
fn blades_of_attack_meepo_apportionment_and_phase_boots_combine() {
    let (mut s, [meepo, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .learn(dotaoss_proto::AbilityId::DIVIDED_WE_STAND, 1),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    let clone = s.summoned(
        meepo,
        dotaoss_proto::AbilityId::DIVIDED_WE_STAND,
        "npc_dota_hero_meepo",
        0,
    );
    s.advance(100.ms());
    s.hero(meepo).item("item_blades_of_attack");
    s.advance(100.ms());
    s.observe(meepo).attack_damage.assert_eq(77);
    s.observe(clone).attack_damage.assert_eq(77);

    s.hero(meepo).item("item_boots").item("item_chainmail");
    s.advance(100.ms());
    s.observe(meepo).item("item_phase_boots").has.assert_true();
}
