//! Dota 7.42a (`build 7029`) parity tests for Robe of the Magi (`item_robe`).

use dotaoss_proto::{DamageKind, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn robe_bonus_intellect_mana_regen_mr_and_primary_scaling() {
    // Robe of the Magi: +6 INT (+72 max mana, +0.3 mana/s regen, +0.6% magic resist,
    // +6 base dmg on INT, +0 on STR/AGI, Universal +2.7 -> +3 avg dmg on Abaddon).
    let (mut s, [lion, es, sniper, aba, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item(ItemId::HEART),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(180),
        Seat::rad(HeroId::SNIPER).level(1).east(360),
        Seat::rad(HeroId::ABADDON).level(1).east(540),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Baseline controls: Lion L1 INT 19 -> max mana 303, avg dmg 51, MR 25% + 19*0.125% = 27.375% (1000 magic -> 726..727).
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(es).max_mana.assert_eq(291);
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(sniper).max_mana.assert_eq(255);
    s.observe(sniper).attack_damage.assert_eq(43);
    s.observe(aba).max_mana.assert_eq(303);
    s.observe(aba).attack_damage.assert_eq(54);

    let m0 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m0, lion).assert_eq(727);

    // Equip 1x Robe (+6 INT): Lion INT 25 -> max mana 375, avg dmg 57, MR 28.125% (1000 magic -> 719).
    for h in [lion, es, sniper, aba] {
        s.hero(h).item("item_robe");
    }
    s.observe(lion).max_mana.assert_eq(375);
    s.observe(lion).attack_damage.assert_eq(57);
    s.observe(es).max_mana.assert_eq(363);
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(sniper).max_mana.assert_eq(327);
    s.observe(sniper).attack_damage.assert_eq(43);
    s.observe(aba).max_mana.assert_eq(375);
    // Abaddon +6 INT -> 68 * 0.45 = 30.6 -> 27 + 30 = 57 (+3 avg dmg).
    s.observe(aba).attack_damage.assert_eq(57);

    s.hero(lion).refresh_hero(false, true);
    let m1 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m1, lion).assert_eq(719);

    // Mana regen: Lion base 0 + 25*0.05 = 1.25/s -> +12.5 over 10s -> 112
    // (`robe_intellect_mana_regen_exact_over_80s` looks at a longer time).
    s.set_mana(lion, 100);
    s.advance(10.s());
    s.observe(lion).mana.assert_eq(112);
}

#[test]
fn robe_intellect_mana_regen_exact_over_80s() {
    // Lion L1 (19 INT) + Robe (+6 INT) = 25 INT -> exact 1.25 mana/s.
    // By 80.1s that makes 150.125, 3 ticks of regen above 150, so +-2 ticks of live read jitter
    // cannot flip it.
    // Control: 50 + 10s * 1.25 = 62.5 -> 62 in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_robe"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    s.set_mana(lion, 50);
    s.advance(10.s());
    s.observe(lion)
        .mana
        .assert_in(dotaoss_testkit::Interval::data(
            "Control: 50 + 10s * 1.25/s = 62.5 -> 62",
            62..=62,
        ));

    // +70.1s more (80.1s total): exact 50 + 100.125 = 150.125 -> 150.
    s.advance(70.s());
    s.advance(100.ms());
    s.observe(lion)
        .mana
        .assert_in(dotaoss_testkit::Interval::data(
            "Exact: 50 + 80.1s * 1.25/s = 150.125",
            150..=150,
        ));
}

#[test]
fn robe_stacking_backpack_drop_mute_break_and_manta_illusion() {
    // 2x Robe (+12 INT -> +144 max mana, +12 dmg on INT), backpack 6s mute lifecycle,
    // Mute & Break preserve INT, Manta illusions inherit +12 INT max mana, adjacent drop removes stats.
    let (mut s, [lion, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_robe")
            .item("item_robe"),
        Seat::rad(HeroId::LION)
            .level(1)
            .offset(0, -240)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Lion L1 (19 INT -> 303 mana, 51 dmg) + Manta (+10 INT -> 423 mana, 61 dmg);
    // +2x Robe (+12 INT -> 567 mana, 73 dmg).
    s.observe(ctrl).max_mana.assert_eq(423);
    s.observe(ctrl).attack_damage.assert_eq(61);
    s.observe(lion).max_mana.assert_eq(567);
    s.observe(lion).attack_damage.assert_eq(73);

    // Mute & Break do not disable Robe INT bonus.
    s.hero(lion).mute(2.s()).break_passives(2.s());
    s.advance(200.ms());
    s.observe(lion).muted.assert_true();
    s.observe(lion).broken.assert_true();
    s.observe(lion).max_mana.assert_eq(567);
    s.observe(lion).attack_damage.assert_eq(73);
    s.advance(2.s());

    // Manta illusion inherits Robe +12 INT (+144 max mana).
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_lion = s.illusion(lion, 0);
    s.observe(ill_ctrl).max_mana.assert_eq(423);
    s.observe(ill_lion).max_mana.assert_eq(567);

    // Backpack 1 Robe -> immediately loses +6 INT (567 -> 495, 73 -> 67).
    s.hero(lion).backpack("item_robe", 0);
    s.observe(lion).max_mana.assert_eq(495);
    s.observe(lion).attack_damage.assert_eq(67);
    // Wait past 5s first-entry grace, then unbackpack slot 6 -> slot 1 -> 6s mute (495 at +3s, 567 after +6.5s).
    s.advance(5500.ms());
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.observe(lion).max_mana.assert_eq(495);
    s.advance(3.5.s());
    s.observe(lion).max_mana.assert_eq(567);
    s.observe(lion).attack_damage.assert_eq(73);

    // Drop at hero's exact position (away from Manta illusions) removes both Robes immediately.
    s.hero(lion).at(arena_east(400));
    s.hero(lion).drop_item("item_robe", arena_east(400));
    s.advance(300.ms());
    s.observe(lion).max_mana.assert_eq(495);
    s.hero(lion).drop_item("item_robe", arena_east(400));
    s.advance(300.ms());
    s.observe(lion).item("item_robe").has.assert_false();
    s.observe(lion).max_mana.assert_eq(423);
    s.observe(lion).attack_damage.assert_eq(61);
}

/// Robe of the Magi (+6 INT) is shared in full across Divided We Stand clones (L10 Meepo 495 ->
/// 567 max mana on both main and clone) and auto-combines with Staff of Wizardry + Recipe into Kaya.
#[test]
fn robe_meepo_clone_full_int_and_kaya_combine() {
    let (mut s, [meepo, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(10)
            .learn(dotaoss_proto::AbilityId::DIVIDED_WE_STAND, 1)
            .item("item_robe"),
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
    // L10 Meepo base max_mana = 495 + Robe (+6 INT = +72) = 567 on BOTH main and clone!
    s.observe(meepo).max_mana.assert_eq(567);
    s.observe(clone).max_mana.assert_eq(567);

    // Combine Robe + Staff of Wizardry + Recipe Kaya -> item_kaya!
    s.hero(meepo)
        .item("item_staff_of_wizardry")
        .item("item_recipe_kaya");
    s.advance(100.ms());
    s.observe(meepo).item("item_kaya").has.assert_true();
}
