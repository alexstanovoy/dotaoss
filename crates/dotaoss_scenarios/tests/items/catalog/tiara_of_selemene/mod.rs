//! Dota 7.42a (`build 7029`) parity tests for Tiara of Selemene (`item_tiara_of_selemene`).

use dotaoss_proto::{HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn tiara_of_selemene_mana_regen_stacking_kaya_amp_mute_break_backpack_and_drop() {
    // Tiara of Selemene: +5.0 mana/s regen, 0 other stats. Stacks across multiple copies and
    // scales with Kaya's +20% mana regen amp!
    // Lion L1 (19 INT -> 0.95/s):
    //   - 0 Tiara: 10s -> +9.5 (50 -> 59)
    //   - 1 Tiara (+5.0 -> 5.95/s): 10s -> +59.5 (50 -> 109)
    //   - 2 Tiaras (+10.0 -> 10.95/s): 10s -> +109.5 (50 -> 159)
    //   - 1 Tiara + Kaya (+16 INT -> 35 INT = 1.75/s + 5.0 = 6.75/s; * 1.20 = 8.10/s): 10s -> +81 (50 -> 131).
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Baseline control (0 Tiara).
    s.set_mana(lion, 50);
    s.advance(10.s());
    s.observe(lion).mana.assert_eq(59);

    // 1x Tiara (+5.0/s -> 5.95/s), zero max_hp/max_mana/damage bonus.
    s.hero(lion).item("item_tiara_of_selemene");
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).attack_damage.assert_eq(51);
    s.set_mana(lion, 50);
    s.advance(10.s());
    s.observe(lion).mana.assert_eq(109);

    // 2x Tiara (+10.0/s -> 10.95/s) + Mute & Break -> passive mana regen unaffected!
    s.hero(lion)
        .item("item_tiara_of_selemene")
        .mute(11.s())
        .break_passives(11.s());
    s.advance(100.ms());
    s.observe(lion).muted.assert_true();
    s.observe(lion).broken.assert_true();
    s.set_mana(lion, 50);
    s.advance(10.s());
    s.observe(lion).mana.assert_eq(159);
    s.advance(1.s());

    // Backpack 1 Tiara -> wait 100ms for swap to settle, then loses +5.0/s (5.95/s -> +59 in 10s).
    s.hero(lion).backpack("item_tiara_of_selemene", 0);
    s.advance(100.ms());
    s.set_mana(lion, 50);
    s.advance(10.s());
    s.observe(lion).mana.assert_eq(109);

    // Unbackpack (past 5s grace) -> muted for 6s (still 5.95/s during first 3s -> +17.85 from 50 = 67),
    // restored after 6.5s (+10.95/s -> +109 in 10s).
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.set_mana(lion, 50);
    s.advance(3.s());
    s.observe(lion).mana.assert_eq(68);
    s.advance(3.5.s());
    s.set_mana(lion, 50);
    s.advance(10.s());
    s.observe(lion).mana.assert_eq(159);

    // Drop 1 Tiara + equip Kaya (+16 INT, +20% mana regen amp): (1.75 + 5.0) * 1.20 = 8.10/s -> +81 in 10s!
    s.hero(lion)
        .at(arena_east(400))
        .drop_item("item_tiara_of_selemene", arena_east(400));
    s.advance(300.ms());
    s.hero(lion).item("item_kaya");
    s.set_mana(lion, 50);
    s.advance(10.s());
    s.observe(lion).mana.assert_eq(131);

    // Drop last Tiara -> loses Tiara regen (1.75 * 1.20 = 2.10/s -> +21 in 10s).
    s.hero(lion)
        .drop_item("item_tiara_of_selemene", arena_east(400));
    s.advance(300.ms());
    s.observe(lion)
        .item("item_tiara_of_selemene")
        .has
        .assert_false();
    s.set_mana(lion, 50);
    s.advance(10.s());
    s.observe(lion).mana.assert_eq(71);
}

#[test]
fn tiara_of_selemene_manta_illusion_inherits_flat_mana_regen() {
    // Verified on live Dota 7029: Manta illusions DO inherit flat mana regen from Tiara of Selemene!
    let (mut s, [lion, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_tiara_of_selemene")
            .item("item_tiara_of_selemene"),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(200)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_lion = s.illusion(lion, 0);
    s.set_mana(ill_ctrl, 50);
    s.set_mana(ill_lion, 50);
    // Over 10s: control illusion (29 INT = 1.45/s) -> 64; 2x Tiara illusion (+10.0/s -> 11.45/s) -> 164!
    s.advance(10.s());
    s.observe(ill_ctrl).mana.assert_eq(64);
    s.observe(ill_lion).mana.assert_eq(164);
}

/// Spirit Bear carrying Tiara of Selemene gains +5.0 mana/s regen (+50 mana in 10s).
#[test]
fn tiara_of_selemene_spirit_bear_gains_mana_regen() {
    use dotaoss_proto::AbilityId as Ab;
    let (mut s, [ld, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7),
        Seat::dire(HeroId::LINA).east(900),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.advance(100.ms());
    s.set_mana(bear, 50);
    s.advance(10.s());
    s.observe(bear).mana.assert_eq(56);
    s.hero(ld)
        .item("item_tiara_of_selemene")
        .put_item("item_tiara_of_selemene", bear);
    s.advance(100.ms());
    s.set_mana(bear, 50);
    s.advance(10.s());
    s.observe(bear).mana.assert_eq(106);
}
