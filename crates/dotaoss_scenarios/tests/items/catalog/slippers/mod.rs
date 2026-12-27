//! Dota 7.42a (`build 7029`) parity tests for Slippers of Agility (`item_slippers`).

use dotaoss_proto::{Fixed, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn slippers_bonus_agility_on_agi_str_int_and_universal_heroes() {
    // Slippers of Agility: +3 AGI (+0.50 armor = 3/6, +3 AS, +3 base dmg on AGI,
    // +0 on STR/INT, Universal +1.35 -> floor delta).
    let (mut s, [sniper, es, lion, aba, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).level(1),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(180),
        Seat::rad(HeroId::LION).level(1).east(360),
        Seat::rad(HeroId::ABADDON).level(1).east(540),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Baseline controls (unequipped).
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(9, 2)); // 4.50
    s.observe(sniper).attack_damage.assert_eq(43);
    s.observe(es).armor.assert_eq(Fixed::from_int(4)); // 4.00
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(lion).armor.assert_eq(Fixed::from_int(3)); // 3.00
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(aba).attack_damage.assert_eq(54);

    // Equip 1x Slippers (+3 AGI -> +0.50 armor).
    for h in [sniper, es, lion, aba] {
        s.hero(h).item("item_slippers");
    }
    s.observe(sniper).armor.assert_eq(Fixed::from_int(5)); // 5.00
    s.observe(sniper).attack_damage.assert_eq(46);
    s.observe(es).armor.assert_eq(Fixed::from_ratio(9, 2)); // 4.50
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(7, 2)); // 3.50
    s.observe(lion).attack_damage.assert_eq(51);
    // Abaddon +3 AGI -> 65 * 0.45 = 29.25 -> 27 + 29 = 56 (+2 avg dmg).
    s.observe(aba).attack_damage.assert_eq(56);
}

#[test]
fn slippers_stacking_backpack_drop_mute_break_and_manta_illusion() {
    // 2x Slippers (+6 AGI -> +1.00 armor, +6 dmg on AGI), backpack 6s mute lifecycle,
    // Mute & Break do not disable AGI, Manta illusions inherit +6 AGI armor, adjacent drop removes stats.
    let (mut s, [sniper, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_slippers")
            .item("item_slippers"),
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .offset(0, -240)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Sniper L1 (27 AGI = 4.50 armor, 43 dmg) + Manta (+26 AGI = +4.3333 armor, +26 dmg -> 69):
    // Control armor = 53/6; +2x Slippers (+6 AGI) -> armor = 59/6, dmg = 75.
    s.observe(ctrl).armor.assert_eq(Fixed::from_ratio(53, 6));
    s.observe(ctrl).attack_damage.assert_eq(69);
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(59, 6));
    s.observe(sniper).attack_damage.assert_eq(75);

    // Mute & Break preserve Slippers AGI bonus.
    s.hero(sniper).mute(2.s()).break_passives(2.s());
    s.advance(200.ms());
    s.observe(sniper).muted.assert_true();
    s.observe(sniper).broken.assert_true();
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(59, 6));
    s.observe(sniper).attack_damage.assert_eq(75);
    s.advance(2.s());

    // Manta illusion inherits Slippers +6 AGI (+1.00 armor).
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(sniper).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_sniper = s.illusion(sniper, 0);
    s.observe(ill_ctrl)
        .armor
        .assert_eq(Fixed::from_ratio(53, 6));
    s.observe(ill_sniper)
        .armor
        .assert_eq(Fixed::from_ratio(59, 6));

    // Backpack 1 Slippers -> immediately loses +3 AGI (+0.5 armor, +3 dmg).
    s.hero(sniper).backpack("item_slippers", 0);
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(56, 6));
    s.observe(sniper).attack_damage.assert_eq(72);
    // Wait past 5s first-entry grace, then unbackpack slot 6 -> slot 1 -> 6s mute (56/6 at +3s, 59/6 after +6.5s).
    s.advance(5500.ms());
    s.hero(sniper)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(56, 6));
    s.advance(3.5.s());
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(59, 6));
    s.observe(sniper).attack_damage.assert_eq(75);

    // Drop at hero's exact position (away from Manta illusions) removes both Slippers immediately.
    s.hero(sniper).at(arena_east(400));
    s.hero(sniper).drop_item("item_slippers", arena_east(400));
    s.advance(300.ms());
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(56, 6));
    s.hero(sniper).drop_item("item_slippers", arena_east(400));
    s.advance(300.ms());
    s.observe(sniper).item("item_slippers").has.assert_false();
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(53, 6));
    s.observe(sniper).attack_damage.assert_eq(69);
}

#[test]
fn slippers_combines_into_wraith_band_and_orb_of_corrosion() {
    // 1. Slippers of Agility + Circlet + Wraith Band Recipe -> Wraith Band.
    // 2. 2x Slippers of Agility + Orb of Frost + Blight Stone -> Orb of Corrosion (0-cost recipe).
    let (mut s, [sniper, mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .item("item_slippers")
            .item("item_circlet")
            .item("item_recipe_wraith_band"),
        Seat::rad(HeroId::MARS)
            .level(1)
            .offset(0, -250)
            .item("item_slippers")
            .item("item_slippers")
            .item("item_orb_of_frost")
            .item("item_blight_stone"),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.observe(sniper).item("item_wraith_band").has.assert_true();
    s.observe(sniper).item("item_slippers").has.assert_false();
    s.observe(mars)
        .item("item_orb_of_corrosion")
        .has
        .assert_true();
    s.observe(mars).item("item_slippers").has.assert_false();
}
