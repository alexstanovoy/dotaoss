//! Dota 7.42a (`build 7029`) parity tests for Staff of Wizardry (`item_staff_of_wizardry`).

use dotaoss_proto::{DamageKind, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn staff_of_wizardry_bonus_intellect_mana_regen_mr_and_primary_scaling() {
    // Staff of Wizardry: +10 INT (+120 max mana, +0.5 mana/s regen, +1.0% magic resist,
    // +10 base dmg on INT, +0 on STR/AGI, Universal +4.5 -> +5 avg dmg on Abaddon).
    let (mut s, [lion, es, sniper, aba, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item(ItemId::HEART),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(180),
        Seat::rad(HeroId::SNIPER).level(1).east(360),
        Seat::rad(HeroId::ABADDON).level(1).east(540),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Baseline controls.
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).attack_damage.assert_eq(51);
    let m0 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m0, lion).assert_eq(727);

    // Equip 1x Staff of Wizardry (+10 INT): Lion INT 29 -> max mana 423, dmg 61, MR 28.625% (1000 -> 714).
    for h in [lion, es, sniper, aba] {
        s.hero(h).item("item_staff_of_wizardry");
    }
    s.observe(lion).max_mana.assert_eq(423);
    s.observe(lion).attack_damage.assert_eq(61);
    s.observe(es).max_mana.assert_eq(411);
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(sniper).max_mana.assert_eq(375);
    s.observe(sniper).attack_damage.assert_eq(43);
    s.observe(aba).max_mana.assert_eq(423);
    // Abaddon +10 INT -> 72 * 0.45 = 32.4 -> 27 + 32 = 59 (+5 avg dmg).
    s.observe(aba).attack_damage.assert_eq(59);

    s.hero(lion).refresh_hero(false, true);
    let m1 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m1, lion).assert_eq(714);

    // Mana regen: Lion INT 29 -> 29/20 = 1.45/s -> 29 over 20s.
    s.set_mana(lion, 100);
    s.advance(20.s());
    s.observe(lion).mana.assert_eq(129);
}

#[test]
fn staff_of_wizardry_stacking_backpack_drop_mute_break_and_manta_illusion() {
    // 2x Staff of Wizardry (+20 INT -> +240 max mana, +20 dmg on INT), backpack 6s mute lifecycle,
    // Mute & Break preserve INT, Manta illusions inherit +20 INT max mana, adjacent drop removes stats.
    let (mut s, [lion, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_staff_of_wizardry")
            .item("item_staff_of_wizardry"),
        Seat::rad(HeroId::LION)
            .level(1)
            .offset(0, -240)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Control (Manta only): 423 max mana, 61 dmg. With 2x Staff: 663 max mana, 81 dmg.
    s.observe(ctrl).max_mana.assert_eq(423);
    s.observe(ctrl).attack_damage.assert_eq(61);
    s.observe(lion).max_mana.assert_eq(663);
    s.observe(lion).attack_damage.assert_eq(81);

    // Mute & Break preserve Staff INT bonus.
    s.hero(lion).mute(2.s()).break_passives(2.s());
    s.advance(200.ms());
    s.observe(lion).muted.assert_true();
    s.observe(lion).broken.assert_true();
    s.observe(lion).max_mana.assert_eq(663);
    s.observe(lion).attack_damage.assert_eq(81);
    s.advance(2.s());

    // Manta illusion inherits +20 INT (+240 max mana).
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_lion = s.illusion(lion, 0);
    s.observe(ill_ctrl).max_mana.assert_eq(423);
    s.observe(ill_lion).max_mana.assert_eq(663);

    // Backpack 1 Staff -> immediately loses +10 INT (663 -> 543, 81 -> 71).
    s.hero(lion).backpack("item_staff_of_wizardry", 0);
    s.observe(lion).max_mana.assert_eq(543);
    s.observe(lion).attack_damage.assert_eq(71);
    // Wait past 5s first-entry grace, then unbackpack slot 6 -> slot 1 -> 6s mute (543 at +3s, 663 after +6.5s).
    s.advance(5500.ms());
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.observe(lion).max_mana.assert_eq(543);
    s.advance(3.5.s());
    s.observe(lion).max_mana.assert_eq(663);
    s.observe(lion).attack_damage.assert_eq(81);

    // Drop at hero's exact position (away from Manta illusions) removes both Staffs immediately.
    s.hero(lion).at(arena_east(400));
    s.hero(lion)
        .drop_item("item_staff_of_wizardry", arena_east(400));
    s.advance(300.ms());
    s.observe(lion).max_mana.assert_eq(543);
    s.hero(lion)
        .drop_item("item_staff_of_wizardry", arena_east(400));
    s.advance(300.ms());
    s.observe(lion)
        .item("item_staff_of_wizardry")
        .has
        .assert_false();
    s.observe(lion).max_mana.assert_eq(423);
    s.observe(lion).attack_damage.assert_eq(61);
}
