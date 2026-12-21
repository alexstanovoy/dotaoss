//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Energy Booster
//! (`item_energy_booster`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, ItemSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset};

/// L1 Lion: base mana 75 + 19*12 = 303.
/// Energy Booster (`item_energy_booster`, 800g, Secret Shop): +250 max mana.
/// Tests equip, 2x stacking (+500), backpack immediate loss + 6s mute on return, drop adjacent,
/// status immunity (Break/Mute/Silence/Hex), foreign-owner mute, and Manta illusion inheritance.
#[test]
fn energy_booster_mana_stacking_backpack_drop_and_status_immunity() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(400)),
    ])
    .passive()
    .build();

    // Control: 303 max mana.
    s.observe(lion).max_mana.assert_eq(303);

    // 1x Energy Booster: +250 -> 553 max mana.
    s.hero(lion).item("item_energy_booster");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_energy_booster")
        .has
        .assert_true();
    s.observe(lion).max_mana.assert_eq(553);

    // 2x Energy Booster: stacks additively -> +500 -> 803 max mana.
    s.hero(lion).item("item_energy_booster");
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(803);

    // Break, Mute, Silence, Hex do NOT remove passive max mana bonus.
    for ctrl in [
        ControlKind::Break,
        ControlKind::Mute,
        ControlKind::Silence,
        ControlKind::Hex,
    ] {
        s.hero(axe).control(lion, ctrl, 1.s());
        s.advance(100.ms());
        s.observe(lion).max_mana.assert_eq(803);
        s.advance(1.1.s());
    }

    // Move slot 0 copy to backpack (slot 6) -> immediate -250 (553); wait 5.5s before return.
    s.hero(lion)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(lion).max_mana.assert_eq(553);

    // Unbackpack slot 6 -> slot 0 outside shop -> muted for 6s (stays 553 at 3s, restores 803 after 6s).
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(lion).max_mana.assert_eq(553);
    s.advance(3.2.s());
    s.observe(lion).max_mana.assert_eq(803);

    // Drop both copies adjacent -> back to 303.
    s.hero(lion)
        .drop_item("item_energy_booster", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(lion).max_mana.assert_eq(553);
    s.hero(lion)
        .drop_item("item_energy_booster", arena_offset(40, 40));
    s.advance(400.ms());
    s.observe(lion)
        .item("item_energy_booster")
        .has
        .assert_false();
    s.observe(lion).max_mana.assert_eq(303);
}

/// Manta illusions inherit flat +250 max mana from Energy Booster; foreign-owned copy given to an
/// ally grants +0 max mana.
#[test]
fn energy_booster_illusion_inheritance_and_foreign_owner_mute() {
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_energy_booster")
            .item("item_manta"),
        Seat::rad(HeroId::SVEN).level(1).at(arena_offset(0, 110)),
    ])
    .passive()
    .build();

    // Lion (303) + Manta (+10 INT = +120) + Energy Booster (+250) = 673 max mana.
    s.observe(lion).max_mana.assert_eq(673);
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_mana.assert_eq(673);

    // Give Energy Booster to ally Sven (base 267 max mana): foreign-owned -> muted -> stays 267.
    s.observe(ally).max_mana.assert_eq(267);
    s.hero(lion).put_item("item_energy_booster", ally);
    s.advance(500.ms());
    s.observe(lion)
        .item("item_energy_booster")
        .has
        .assert_false();
    s.observe(ally)
        .item("item_energy_booster")
        .has
        .assert_true();
    s.observe(ally).max_mana.assert_eq(267);
}

/// Live Dota 7.42a (`7029`): the five-second backpack grace (7.38b) covers only an item that
/// ARRIVES in the backpack. Granted while the six inventory slots are full, an Energy Booster lands
/// in backpack slot 6 and, swapped in `0.1 s` later, grants `+250` max mana at once (`553`, both
/// engines). An Energy Booster moved by hand from an inventory slot into the backpack and back
/// `0.1 s` later is muted for the full 6 s (live `553` at +3 s, `803` at +6.2 s).
/// `dotaoss` (`gear.rs::track_backpack` -> `BackpackHistory::enter`) starts the grace on ANY first
/// entry, so the manual round trip stays unmuted (`803` at +3 s).
#[test]
#[ignore = "pv3 RED: inventory->backpack->inventory round trip within 0.1s keeps a 5s grace in dotaoss (live max_mana=553 muted 3 s later; dotaoss max_mana expected == 553, got 803)"]
fn energy_booster_manual_active_to_backpack_swap_incurs_six_second_mute() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blades_of_attack")
            .item("item_blades_of_attack")
            .item("item_blades_of_attack")
            .item("item_blades_of_attack")
            .item("item_blades_of_attack")
            .item("item_blades_of_attack"),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(600)),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(303);

    // Control (equal in both engines): with the inventory full, the booster arrives in backpack
    // slot 6 (no mana) and, swapped into slot 0 within the grace, counts at once.
    s.hero(lion).item("item_energy_booster");
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(303);
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(553);
    s.advance(3.s());
    s.observe(lion).max_mana.assert_eq(553);

    // Free inventory slot 1, so a second booster arrives there, not in the backpack.
    s.hero(lion)
        .move_item(ItemSlot::of::<1>(), ItemSlot::of::<7>());
    s.advance(100.ms());
    s.hero(lion).item("item_energy_booster");
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(803);

    // Probe: inventory slot 1 -> backpack slot 8 -> slot 1 within 0.1 s still mutes it for 6 s.
    s.hero(lion)
        .move_item(ItemSlot::of::<1>(), ItemSlot::of::<8>());
    s.advance(100.ms());
    s.observe(lion).max_mana.assert_eq(553);
    s.hero(lion)
        .move_item(ItemSlot::of::<8>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.observe(lion).max_mana.assert_eq(553);
    s.advance(3.2.s());
    s.observe(lion).max_mana.assert_eq(803);
}
