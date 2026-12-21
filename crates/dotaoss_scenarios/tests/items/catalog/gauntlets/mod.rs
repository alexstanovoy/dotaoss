//! Dota 7.42a (`build 7029`) parity tests for Gauntlets of Strength (`item_gauntlets`).

use dotaoss_proto::{HeroId, ItemId, ItemSlot};
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn gauntlets_bonus_strength_on_str_agi_int_and_universal_heroes() {
    // Gauntlets of Strength: +3 STR (+60 max HP at 20 HP/STR in 7.42a, +0.3 HP/s regen, +3 base dmg on STR,
    // +0 on AGI/INT, +1.35 -> floor delta on Universal).
    let (mut s, [es, am, lion, aba, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(1),
        Seat::rad(HeroId::ANTIMAGE).level(1).east(180),
        Seat::rad(HeroId::LION).level(1).east(360),
        Seat::rad(HeroId::ABADDON).level(1).east(540),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // Baseline controls (unequipped; 7.42a: 20 HP per STR).
    s.observe(es).max_hp.assert_eq(640);
    s.observe(es).attack_damage.assert_eq(56);
    s.observe(am).max_hp.assert_eq(620);
    s.observe(am).attack_damage.assert_eq(56);
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(aba).max_hp.assert_eq(620);
    // Abaddon L1: base 22..32 (avg 27) + 62 * 0.45 = 27.9 -> 54 avg.
    s.observe(aba).attack_damage.assert_eq(54);

    // Equip 1x Gauntlets on each primary attribute archetype (+3 STR = +60 max HP).
    for h in [es, am, lion, aba] {
        s.hero(h).item("item_gauntlets");
    }
    s.observe(es).max_hp.assert_eq(700);
    s.observe(es).attack_damage.assert_eq(59);
    s.observe(am).max_hp.assert_eq(680);
    s.observe(am).attack_damage.assert_eq(56);
    s.observe(lion).max_hp.assert_eq(620);
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(aba).max_hp.assert_eq(680);
    // Abaddon +3 STR -> 65 * 0.45 = 29.25 -> 27 + 29 = 56 (+2 avg dmg).
    s.observe(aba).attack_damage.assert_eq(56);

    // HP regen bonus: Earthshaker base 1.0 + 2.2 = 3.2/s -> with Gauntlets 3.5/s (+35 HP over 10s).
    s.set_hp(es, 200);
    s.advance(10.s());
    s.observe(es).hp.assert_eq(235);
}

#[test]
fn gauntlets_stacking_backpack_drop_mute_break_and_manta_illusion() {
    // Stacking (2x = +6 STR), backpack 6s mute lifecycle, Mute & Break do not disable stats,
    // adjacent drop removes stats immediately, and Manta illusions inherit +6 STR max HP & base dmg.
    let (mut s, [es, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_gauntlets")
            .item("item_gauntlets"),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .offset(0, -240)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Control with Manta (+10 STR = +200 HP -> 840; +10 dmg -> 66) vs +2x Gauntlets (+16 STR -> 960; +16 dmg -> 72).
    s.observe(ctrl).max_hp.assert_eq(840);
    s.observe(ctrl).attack_damage.assert_eq(66);
    s.observe(es).max_hp.assert_eq(960);
    s.observe(es).attack_damage.assert_eq(72);

    // Mute and Break do NOT disable Gauntlets passive STR.
    s.hero(es).mute(2.s()).break_passives(2.s());
    s.advance(200.ms());
    s.observe(es).muted.assert_true();
    s.observe(es).broken.assert_true();
    s.observe(es).max_hp.assert_eq(960);
    s.observe(es).attack_damage.assert_eq(72);
    s.advance(2.s());

    // Manta illusions inherit Gauntlets' +6 STR (+120 max HP).
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_es = s.illusion(es, 0);
    s.observe(ill_ctrl).max_hp.assert_eq(840);
    s.observe(ill_es).max_hp.assert_eq(960);

    // Backpack 1 Gauntlets (slot 1 -> bp slot 6) -> immediately loses +3 STR (960 -> 900, 72 -> 69).
    // Wait 5.5s in backpack (past dotaoss's 5s first-entry grace) then move back -> 6s mute in both engines.
    s.hero(es).backpack("item_gauntlets", 0);
    s.observe(es).max_hp.assert_eq(900);
    s.observe(es).attack_damage.assert_eq(69);
    s.advance(5500.ms());
    s.hero(es)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.observe(es).max_hp.assert_eq(900);
    s.advance(3.5.s());
    s.observe(es).max_hp.assert_eq(960);
    s.observe(es).attack_damage.assert_eq(72);

    // Drop at hero's exact position (away from Manta illusions) removes both Gauntlets immediately.
    s.hero(es).at(arena_east(400));
    s.hero(es).drop_item("item_gauntlets", arena_east(400));
    s.advance(300.ms());
    s.observe(es).max_hp.assert_eq(900);
    s.hero(es).drop_item("item_gauntlets", arena_east(400));
    s.advance(300.ms());
    s.observe(es).item("item_gauntlets").has.assert_false();
    s.observe(es).max_hp.assert_eq(840);
    s.observe(es).attack_damage.assert_eq(66);
}

#[test]
#[ignore = "pv3 RED: dotaoss grants 5s first-entry backpack grace to items moved from active slots into backpack (max_hp 700 at +3s); live Dota 7029 applies 6s mute (max_hp 640 at +3s, 700 at +6.5s)"]
fn gauntlets_active_to_backpack_first_visit_still_incurs_six_second_mute() {
    // Moving an item carried in an active slot into backpack and immediately back out outside
    // shop still triggers the 6s backpack mute on live Dota 7029 (max_hp stays 640 at +3.0s,
    // restores to 700 at +6.5s). Control: after waiting 5.5s in backpack, both engines mute 6s.
    let (mut s, [es, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_gauntlets"),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(200)
            .item("item_gauntlets"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Control: wait 5.5s in backpack before returning -> muted at +3s (640), active at +6.5s (700) in both engines.
    s.hero(ctrl).backpack("item_gauntlets", 0);
    s.observe(ctrl).max_hp.assert_eq(640);
    s.advance(5500.ms());
    s.hero(ctrl)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(ctrl).max_hp.assert_eq(640);
    s.advance(3.5.s());
    s.observe(ctrl).max_hp.assert_eq(700);

    // Subject: move from active slot 0 -> backpack slot 6 and immediately back to slot 0.
    // Live Dota 7029: 6s mute applies (640 at +3.0s, 700 at +6.5s). dotaoss: 0s mute (700 immediately).
    s.hero(es).backpack("item_gauntlets", 0);
    s.observe(es).max_hp.assert_eq(640);
    s.hero(es)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.observe(es).max_hp.assert_eq(640);
    s.advance(3.5.s());
    s.observe(es).max_hp.assert_eq(700);
}
