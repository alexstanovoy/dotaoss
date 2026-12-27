//! Dota 7.42a (`build 7029`) parity tests for Eaglesong (`item_eagle`).

use dotaoss_proto::{Fixed, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn eagle_bonus_agility_armor_damage_attack_speed_and_primary_scaling() {
    // Eaglesong: +25 AGI (+25/6 armor, +25 AS, +25 base dmg on AGI, +0 on STR/INT,
    // Universal +11.25 -> Abaddon 62->87 total stats: 87*0.45 = 39.15 -> 27 + 39 = 66 avg dmg).
    let (mut s, [sniper, es, lion, aba, target]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).level(1),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(180),
        Seat::rad(HeroId::LION).level(1).east(360),
        Seat::rad(HeroId::ABADDON).level(1).east(540),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(800)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Baseline controls.
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(9, 2)); // 27/6 = 4.50
    s.observe(sniper).attack_damage.assert_eq(43);
    s.observe(es).armor.assert_eq(Fixed::from_int(4)); // 2 + 12/6 = 4.00
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(lion).armor.assert_eq(Fixed::from_int(3)); // 18/6 = 3.00
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(aba).attack_damage.assert_eq(54);

    // Equip 1x Eaglesong (+25 AGI -> +25/6 armor).
    for h in [sniper, es, lion, aba] {
        s.hero(h).item("item_eagle");
    }
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(52, 6)); // 27+25 = 52/6 = 8.6667
    s.observe(sniper).attack_damage.assert_eq(68);
    s.observe(es).armor.assert_eq(Fixed::from_ratio(49, 6)); // 2 + 37/6 = 8.1667
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(43, 6)); // 43/6 = 7.1667
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(aba).attack_damage.assert_eq(66);

    // Verify +25 AGI also grants +25 AS on Sniper (BAT 1.7, 100 + 52 AGI = 152 AS -> 1.1184s/hit;
    // dmg 65..71 * 0.84746 (Lion 3 armor) = 55.08..60.17/hit -> 7 hits in 7.00s = 385..422 dmg;
    // without Eaglesong's +25 AS it would be 127 AS = 1.3386s/hit -> 6 hits!).
    // Teleport Sniper beside target so projectile flight is 1 tick.
    s.hero(sniper).at(arena_east(720)).hold();
    let m = s.checkpoint();
    s.hero(sniper).attack(target).until_damage_on(target);
    s.advance(7.s());
    s.hero(sniper).hold();
    s.advance(200.ms());
    s.observe_damage_since(m, target)
        .by_attack()
        .assert_in(Interval::data(
            "Sniper + Eaglesong (152 AS): 7 hits of 65..71 * 0.84746 (385..422)",
            385..=422,
        ));
}

#[test]
fn eagle_stacking_backpack_drop_mute_break_and_manta_illusion() {
    // 2x Eaglesong (+50 AGI -> +50/6 armor, +50 dmg on AGI), backpack 6s mute lifecycle,
    // Mute & Break preserve AGI, Manta illusions inherit +50 AGI armor, adjacent drop removes stats.
    let (mut s, [sniper, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_eagle")
            .item("item_eagle"),
        Seat::rad(HeroId::SNIPER)
            .level(1)
            .offset(0, -240)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Control (Sniper + Manta): 53 AGI -> 53/6 armor, 69 dmg.
    // +2x Eaglesong: 103 AGI -> 103/6 armor, 119 dmg.
    s.observe(ctrl).armor.assert_eq(Fixed::from_ratio(53, 6));
    s.observe(ctrl).attack_damage.assert_eq(69);
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(103, 6));
    s.observe(sniper).attack_damage.assert_eq(119);

    // Mute & Break preserve Eaglesong AGI bonus.
    s.hero(sniper).mute(2.s()).break_passives(2.s());
    s.advance(200.ms());
    s.observe(sniper).muted.assert_true();
    s.observe(sniper).broken.assert_true();
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(103, 6));
    s.observe(sniper).attack_damage.assert_eq(119);
    s.advance(2.s());

    // Manta illusion inherits Eaglesong +50 AGI armor.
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
        .assert_eq(Fixed::from_ratio(103, 6));

    // Backpack 1 Eaglesong -> immediately loses +25 AGI (103/6 -> 78/6 = 13.00, 119 -> 94).
    s.hero(sniper).backpack("item_eagle", 0);
    s.observe(sniper).armor.assert_eq(Fixed::from_int(13));
    s.observe(sniper).attack_damage.assert_eq(94);
    // Wait past 5s first-entry grace, then unbackpack slot 6 -> slot 1 -> 6s mute (13.00 at +3s, 103/6 after +6.5s).
    s.advance(5500.ms());
    s.hero(sniper)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.observe(sniper).armor.assert_eq(Fixed::from_int(13));
    s.advance(3.5.s());
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(103, 6));
    s.observe(sniper).attack_damage.assert_eq(119);

    // Drop at hero's exact position (away from Manta illusions) removes both Eaglesongs immediately.
    s.hero(sniper).at(arena_east(400));
    s.hero(sniper).drop_item("item_eagle", arena_east(400));
    s.advance(300.ms());
    s.observe(sniper).armor.assert_eq(Fixed::from_int(13));
    s.hero(sniper).drop_item("item_eagle", arena_east(400));
    s.advance(300.ms());
    s.observe(sniper).item("item_eagle").has.assert_false();
    s.observe(sniper).armor.assert_eq(Fixed::from_ratio(53, 6));
    s.observe(sniper).attack_damage.assert_eq(69);
}
