//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Ring of Protection
//! (`item_ring_of_protection`).

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, Fixed, HeroId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn ring_of_protection_armor_stacking_and_physical_mitigation() {
    // Ring of Protection (`item_ring_of_protection`, cost 175): +2 flat armor, stacks across copies.
    // Lion L1 (ranged, zero innate melee damage block): base armor 18/6 = 3.0, MR 25 + 19*0.1 = 26.9%.
    //   0 Rings (3.0 armor): 200 phys * (1 - 0.18/1.18) = 169.49 -> 169..170
    //   1 Ring  (5.0 armor): 200 phys * (1 - 0.30/1.30) = 153.85 -> 153..154
    //   2 Rings (7.0 armor): 200 phys * (1 - 0.42/1.42) = 140.85 -> 140..141
    //   Magic damage (200 raw vs 26.9% MR = 146.2 -> 146..147) unchanged by armor.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).east(300),
    ])
    .passive()
    .build();

    s.observe(lion).armor.assert_eq(fx(3));

    // Control: 200 physical at 3.0 armor.
    let m0 = s.checkpoint();
    s.hero(foe).damage_on(lion, 200, DamageKind::Physical);
    s.advance(100.ms());
    s.observe_damage_since(m0, lion).assert_in(Interval::data(
        "200 physical on ranged Lion at 3.0 armor = 169.49",
        169..=170,
    ));

    // 1x Ring of Protection -> 5.0 armor.
    s.hero(lion).item("item_ring_of_protection");
    s.advance(100.ms());
    s.observe(lion).armor.assert_eq(fx(5));
    let m1 = s.checkpoint();
    s.hero(foe).damage_on(lion, 200, DamageKind::Physical);
    s.advance(100.ms());
    s.observe_damage_since(m1, lion).assert_in(Interval::data(
        "200 physical on ranged Lion at 5.0 armor = 153.85",
        153..=154,
    ));

    // 2x Ring of Protection -> 7.0 armor; 200 magical unaffected (146.2).
    s.hero(lion).item("item_ring_of_protection");
    s.advance(100.ms());
    s.observe(lion).armor.assert_eq(fx(7));
    let m2 = s.checkpoint();
    s.hero(foe).damage_on(lion, 200, DamageKind::Physical);
    s.advance(100.ms());
    s.observe_damage_since(m2, lion).assert_in(Interval::data(
        "200 physical on ranged Lion at 7.0 armor = 140.85",
        140..=141,
    ));
    let m3 = s.checkpoint();
    s.set_hp(lion, 560);
    s.hero(foe).damage_on(lion, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m3, lion).assert_in(Interval::data(
        "200 magical on Lion (26.9% MR -> 146.2) unaffected by armor",
        146..=147,
    ));
}

#[test]
fn ring_of_protection_backpack_drop_break_mute_and_illusion() {
    // Backpack removes +2 armor immediately and holds a 6s mute CD after sitting >5s in backpack;
    // drop removes armor; Break & Mute preserve passive armor; Manta illusions exclude raw +2 armor.
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_ring_of_protection"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(axe).armor.assert_eq(fx(5));

    // Break & Mute preserve passive +2 armor.
    s.hero(axe).break_passives(2.s()).mute(2.s());
    s.advance(100.ms());
    s.observe(axe).armor.assert_eq(fx(5));

    // Backpack -> immediate loss; after >5s in backpack, unbackpack -> 6s mute CD.
    s.hero(axe).backpack("item_ring_of_protection", 0);
    s.advance(100.ms());
    s.observe(axe).armor.assert_eq(fx(3));
    s.advance(6.s());

    s.hero(axe).unbackpack("item_ring_of_protection", 0);
    s.advance(3.s());
    s.observe(axe).armor.assert_eq(fx(3));
    s.advance(3.5.s());
    s.observe(axe).armor.assert_eq(fx(5));

    // Drop adjacent -> loses armor.
    s.hero(axe)
        .drop_item("item_ring_of_protection", arena_east(40));
    s.advance(500.ms());
    s.observe(axe)
        .item("item_ring_of_protection")
        .has
        .assert_false();
    s.observe(axe).armor.assert_eq(fx(3));

    // Manta illusion inheritance: Axe L1 + Manta (+26 AGI -> 44/6 = 7.333 armor) + 2x Ring (+4).
    // Hero has 11.333 armor; illusion excludes raw +4 Ring armor -> 7.333 armor.
    s.hero(axe)
        .item("item_manta")
        .item("item_ring_of_protection")
        .item("item_ring_of_protection");
    s.advance(100.ms());
    s.observe(axe).armor.assert_in(Interval::data(
        "Axe L1 + Manta + 2x Ring = 7.333 + 4 = 11.333 armor",
        Fixed::from_ratio(1131, 100)..=Fixed::from_ratio(1136, 100),
    ));
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(axe, 0);
    s.observe(ill).armor.assert_in(Interval::data(
        "Manta illusion excludes raw +4 Ring armor (44/6 = 7.333)",
        Fixed::from_ratio(731, 100)..=Fixed::from_ratio(736, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: moving an active item to the backpack and back within 0.1s still mutes it 6s on live Dota 7.42a (armor 3.833 at +3s, 5.833 at +6.5s), while dotaoss grants it the 5s first-entry backpack grace (armor 5.833 at +3s)"]
fn ring_of_protection_first_entry_backpack_return_within_5s_still_mutes_6s() {
    // Live Dota 7.42a (`7029`): the 5s backpack grace covers only an item that lands in the
    // backpack when it is acquired (full inventory). An item the player moves from the active
    // slots into the backpack and straight back is muted for the full 6s (armor 3.833 at +3s,
    // 5.833 at +6.5s). `dotaoss` (`BackpackHistory::enter`) grants the first-entry grace to any
    // first move into the backpack, so the ring keeps working (armor 5.833 at +3s).
    // Controls (same move out of the backpack, both sides of the grace boundary):
    //   1. A ring that lands in the backpack from a full inventory and is moved out at once
    //      works at once (armor 4.0 -> 5.833 at +1s) in both engines.
    //   2. The RED ring's second trip, 6s in the backpack, mutes it for 6s in both engines.
    // `BackpackHistory` lives on the item, so the RED uses a second, fresh ring that lands
    // straight in an active slot.
    let (mut s, [axe, _foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_branches")
            .item("item_branches")
            .item("item_branches")
            .item("item_branches")
            .item("item_branches")
            .item("item_branches"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    // Control 1: Axe L1 3.0 armor + 6 Branches (+6 AGI -> +1.0) = 4.0; the ring lands in the
    // backpack (no armor), a Branch is dropped, and the ring moved out works at once:
    // 3.0 + 5/6 + 2 = 5.833.
    s.observe(axe).armor.assert_eq(fx(4));
    s.hero(axe).item("item_ring_of_protection");
    s.advance(100.ms());
    s.observe(axe).armor.assert_eq(fx(4));
    s.hero(axe).drop_item("item_branches", arena_east(40));
    s.advance(500.ms());
    s.hero(axe).unbackpack("item_ring_of_protection", 0);
    s.advance(1.s());
    s.observe(axe).armor.assert_in(Interval::data(
        "Axe 3.0 + 5 Branches (5/6) + Ring 2 = 5.833 (Q16.16 neighbours)",
        Fixed::from_ratio(5833, 1000)..=Fixed::from_ratio(5834, 1000),
    ));

    // Swap in a fresh ring that never saw the backpack: it lands in the freed slot 0.
    s.hero(axe)
        .drop_item("item_ring_of_protection", arena_east(40));
    s.advance(500.ms());
    s.observe(axe).armor.assert_in(Interval::data(
        "Axe 3.0 + 5 Branches (5/6) = 3.833 (Q16.16 neighbours)",
        Fixed::from_ratio(3833, 1000)..=Fixed::from_ratio(3834, 1000),
    ));
    s.hero(axe).item("item_ring_of_protection");
    s.advance(100.ms());
    s.observe(axe).armor.assert_in(Interval::data(
        "Fresh ring active at once: 5.833 (Q16.16 neighbours)",
        Fixed::from_ratio(5833, 1000)..=Fixed::from_ratio(5834, 1000),
    ));

    // The RED: active -> backpack -> active within 0.1s, outside a shop: muted 6s on live.
    s.hero(axe).backpack("item_ring_of_protection", 1);
    s.advance(100.ms());
    s.observe(axe).armor.assert_in(Interval::data(
        "Ring in the backpack: 3.0 + 5/6 = 3.833 (Q16.16 neighbours)",
        Fixed::from_ratio(3833, 1000)..=Fixed::from_ratio(3834, 1000),
    ));
    s.hero(axe).unbackpack("item_ring_of_protection", 0);
    s.advance(3.s());
    s.observe(axe).armor.assert_in(Interval::data(
        "Ring muted 6s after leaving the backpack: 3.833",
        Fixed::from_ratio(3833, 1000)..=Fixed::from_ratio(3834, 1000),
    ));
    s.advance(3.5.s());
    s.observe(axe).armor.assert_in(Interval::data(
        "Mute over at +6.5s: 5.833",
        Fixed::from_ratio(5833, 1000)..=Fixed::from_ratio(5834, 1000),
    ));

    // Control 2 (same trigger, second entry after 6s in the backpack): muted 6s in both engines.
    s.hero(axe).backpack("item_ring_of_protection", 1);
    s.advance(6.s());
    s.hero(axe).unbackpack("item_ring_of_protection", 0);
    s.advance(3.s());
    s.observe(axe).armor.assert_in(Interval::data(
        "Ring muted 6s after leaving the backpack: 3.833",
        Fixed::from_ratio(3833, 1000)..=Fixed::from_ratio(3834, 1000),
    ));
    s.advance(3.5.s());
    s.observe(axe).armor.assert_in(Interval::data(
        "Mute over at +6.5s: 5.833",
        Fixed::from_ratio(5833, 1000)..=Fixed::from_ratio(5834, 1000),
    ));
}
