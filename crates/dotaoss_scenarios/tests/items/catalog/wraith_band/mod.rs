//! Dota 7.42a (`build 7029`) parity tests for Wraith Band (`item_wraith_band`) and its recipe
//! (`item_recipe_wraith_band`).

use dotaoss_proto::{Fixed, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn wraith_band_recipe_auto_combine_and_exact_stats_on_all_primary_types() {
    // Wraith Band = Circlet + Slippers + Recipe (505g total):
    // +5 AGI, +2 STR, +2 INT, +10 AS, +1.75 bonus armor.
    let (mut s, [am, es, lion, aba, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1),
        Seat::rad(HeroId::EARTHSHAKER).level(1).east(180),
        Seat::rad(HeroId::LION).level(1).east(360),
        Seat::rad(HeroId::ABADDON).level(1).east(540),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Auto-combine from components + recipe on Anti-Mage!
    s.hero(am)
        .item("item_circlet")
        .item("item_slippers")
        .item("item_recipe_wraith_band");
    // Advance 100ms so Source 2 finishes clearing consumed components' modifiers after combine.
    s.advance(100.ms());
    s.observe(am).item("item_wraith_band").has.assert_true();
    s.observe(am).item("item_circlet").has.assert_false();
    s.observe(am).item("item_slippers").has.assert_false();
    s.observe(am)
        .item("item_recipe_wraith_band")
        .has
        .assert_false();

    // Grant directly to STR / INT / Universal heroes too.
    for h in [es, lion, aba] {
        s.hero(h).item("item_wraith_band");
    }

    // Anti-Mage (AGI): HP 620+40=660, mana 219+24=243, armor 2 + (25+5)/6 + 1.75 = 8.75 exact, dmg 56+5=61.
    s.observe(am).max_hp.assert_eq(660);
    s.observe(am).max_mana.assert_eq(243);
    s.observe(am).armor.assert_eq(Fixed::from_ratio(35, 4));
    s.observe(am).attack_damage.assert_eq(61);

    // Earthshaker (STR): HP 640+40=680, mana 291+24=315, armor 2 + 17/6 + 1.75 = 79/12, dmg 56+2=58.
    s.observe(es).max_hp.assert_eq(680);
    s.observe(es).max_mana.assert_eq(315);
    s.observe(es).armor.assert_eq(Fixed::from_ratio(79, 12));
    s.observe(es).attack_damage.assert_eq(58);

    // Lion (INT): HP 560+40=600, mana 303+24=327, armor 23/6 + 1.75 = 67/12, dmg 51+2=53.
    s.observe(lion).max_hp.assert_eq(600);
    s.observe(lion).max_mana.assert_eq(327);
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(67, 12));
    s.observe(lion).attack_damage.assert_eq(53);

    // Abaddon (Universal): total stats 62 + 9 = 71 -> 71*0.45 = 31.95 -> 27 + 31 = 58 avg dmg (+4).
    s.observe(aba).max_hp.assert_eq(660);
    s.observe(aba).max_mana.assert_eq(327);
    s.observe(aba).attack_damage.assert_eq(58);
}

#[test]
fn wraith_band_stacking_as_backpack_drop_mute_break_and_manta_illusion() {
    // 2x Wraith Band (+10 AGI, +4 STR, +4 INT, +20 AS, +3.50 bonus armor):
    // - All stats stack across copies.
    // - Attack speed (+10 AGI + 20 AS = +30 AS on AM: 125 -> 155 AS, 0.9032s/hit).
    // - Manta illusion inherits attributes (+10 AGI = +10/6 armor, +4 STR = +88 HP, +4 INT = +48 mana)
    //   and does NOT inherit the +3.50 raw bonus armor!
    let (mut s, [am, ctrl, target]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_wraith_band")
            .item("item_wraith_band"),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .offset(0, -240)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(900)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control (AM + Manta: +10 STR, +26 AGI, +10 INT):
    // HP 620+200=820, mana 219+120=339, armor 2 + 51/6 = 10.50 (21/2), dmg 56+26=82.
    s.observe(ctrl).max_hp.assert_eq(820);
    s.observe(ctrl).max_mana.assert_eq(339);
    s.observe(ctrl).armor.assert_eq(Fixed::from_ratio(21, 2));
    s.observe(ctrl).attack_damage.assert_eq(82);

    // +2x Wraith Band: HP 820+80=900, mana 339+48=387, armor 10.50 + 10/6 + 3.50 = 47/3 (15.6667), dmg 82+10=92.
    s.observe(am).max_hp.assert_eq(900);
    s.observe(am).max_mana.assert_eq(387);
    s.observe(am).armor.assert_eq(Fixed::from_ratio(47, 3));
    s.observe(am).attack_damage.assert_eq(92);

    // Mute & Break preserve Wraith Band bonuses.
    s.hero(am).mute(2.s()).break_passives(2.s());
    s.advance(200.ms());
    s.observe(am).muted.assert_true();
    s.observe(am).broken.assert_true();
    s.observe(am).armor.assert_eq(Fixed::from_ratio(47, 3));
    s.observe(am).attack_damage.assert_eq(92);
    s.advance(2.s());

    // Manta illusion inherits attributes (+80 HP, +48 mana, +10/6 AGI armor = 12.1667 = 73/6)
    // and NOT the +3.50 raw bonus armor!
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(am).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_am = s.illusion(am, 0);
    s.observe(ill_ctrl).max_hp.assert_eq(820);
    s.observe(ill_ctrl)
        .armor
        .assert_eq(Fixed::from_ratio(21, 2));
    s.observe(ill_am).max_hp.assert_eq(900);
    s.observe(ill_am).max_mana.assert_eq(387);
    s.observe(ill_am).armor.assert_eq(Fixed::from_ratio(73, 6));

    // Attack speed check: AM + Manta + 2x Wraith Band has 100 + 61 AGI + 15 + 20 = 196 AS (0.7143s/hit).
    // Destroy illusions (capture handles first so indices do not shift) and teleport AM beside target.
    let ill_ctrl_2 = s.illusion(ctrl, 1);
    let ill_am_2 = s.illusion(am, 1);
    s.hero(ctrl).destroy(ill_ctrl).destroy(ill_ctrl_2);
    s.hero(am).destroy(ill_am).destroy(ill_am_2);
    s.hero(am).at(arena_east(800)).hold();
    let m = s.checkpoint();
    s.hero(am).attack(target).until_damage_on(target);
    s.advance(4.s());
    s.hero(am).hold();
    s.observe_damage_since(m, target)
        .by_attack()
        .assert_in(Interval::data(
            "AM + Manta + 2x Wraith Band (196 AS): 6 hits in 4.0s (457..478)",
            457..=478,
        ));

    // Backpack 1 Wraith Band (slot 1 -> bp slot 6) -> immediately loses half bonus (HP 860, armor 157/12, dmg 87).
    s.hero(am).backpack("item_wraith_band", 0);
    s.observe(am).max_hp.assert_eq(860);
    s.observe(am).armor.assert_eq(Fixed::from_ratio(157, 12));
    s.observe(am).attack_damage.assert_eq(87);
    // Wait past 5s first-entry grace, then unbackpack slot 6 -> slot 1 -> 6s mute (860 at +3s, 900 after +6.5s).
    s.advance(5500.ms());
    s.hero(am)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.observe(am).max_hp.assert_eq(860);
    s.advance(3.5.s());
    s.observe(am).max_hp.assert_eq(900);
    s.observe(am).armor.assert_eq(Fixed::from_ratio(47, 3));

    // Drop at hero's exact position removes both Wraith Bands immediately.
    s.hero(am).at(arena_east(800));
    s.hero(am).drop_item("item_wraith_band", arena_east(800));
    s.advance(300.ms());
    s.observe(am).max_hp.assert_eq(860);
    s.hero(am).drop_item("item_wraith_band", arena_east(800));
    s.advance(300.ms());
    s.observe(am).item("item_wraith_band").has.assert_false();
    s.observe(am).max_hp.assert_eq(820);
    s.observe(am).armor.assert_eq(Fixed::from_ratio(21, 2));
}

#[test]
fn wraith_band_recipe_standalone_is_inert_droppable_and_shareable() {
    // Standalone `item_recipe_wraith_band` grants 0 stats, can be dropped on the ground,
    // and can be handed to an ally (where it combines with that ally's own Circlet + Slippers? No,
    // owned by another hero — check ally receives it without gaining stats!).
    let (mut s, [am, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .item("item_recipe_wraith_band"),
        Seat::rad(HeroId::SNIPER).level(1).east(70),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Recipe alone gives 0 stats.
    s.observe(am)
        .item("item_recipe_wraith_band")
        .has
        .assert_true();
    s.observe(am).max_hp.assert_eq(620);
    s.observe(am).max_mana.assert_eq(219);
    s.observe(am).armor.assert_eq(Fixed::from_ratio(37, 6));
    s.observe(am).attack_damage.assert_eq(56);

    // Give recipe to adjacent ally -> leaves AM, appears on ally, grants 0 stats.
    s.hero(am).face_toward(ally);
    s.hero(am).put_item("item_recipe_wraith_band", ally);
    s.advance(500.ms());
    s.observe(am)
        .item("item_recipe_wraith_band")
        .has
        .assert_false();
    s.observe(ally)
        .item("item_recipe_wraith_band")
        .has
        .assert_true();
    s.observe(ally).armor.assert_eq(Fixed::from_ratio(9, 2));

    // Ally drops recipe at own feet -> leaves ally immediately.
    s.hero(ally)
        .drop_item("item_recipe_wraith_band", arena_east(70));
    s.advance(300.ms());
    s.observe(ally)
        .item("item_recipe_wraith_band")
        .has
        .assert_false();
    let _ = ARENA_WEST;
}
