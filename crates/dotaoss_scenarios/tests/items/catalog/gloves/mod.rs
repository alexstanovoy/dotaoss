//! Dota 7.42a (`build 7029`) parity tests for Gloves of Haste (`item_gloves`).

use dotaoss_proto::{Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn gloves_attack_speed_cadence_stacking_mute_break_backpack_and_drop() {
    // Gloves of Haste: +20 AS, 0 HP/mana/armor/dmg.
    // Anti-Mage L1 (BAT 1.4, base AS 100 + 25 AGI = 125 AS, dmg 54..58) vs Lion L1 (3.00 armor -> 0.84746x -> 45.76..49.15/hit):
    //   - 0 Gloves (125 AS, 1.120s/hit): 8.05s from first hit -> 8 hits (366..394 dmg).
    //   - 1 Gloves (145 AS, 0.9655s/hit): 8.05s from first hit -> 9 hits (411..443 dmg).
    //   - 3 Gloves (185 AS, 0.7568s/hit): 8.05s from first hit -> 11 hits (503..541 dmg).
    let (mut s, [am, target]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: 0 Gloves -> 8 hits in 8.05s from first landed hit.
    let m0 = s.checkpoint();
    s.hero(am).attack(target).until_damage_on(target);
    s.advance(8050.ms());
    s.hero(am).hold();
    s.observe_damage_since(m0, target)
        .by_attack()
        .assert_in(Interval::data(
            "0 Gloves: 8 hits of 54..58 * 0.84746 (366..394)",
            366..=394,
        ));
    s.advance(1.5.s());

    // 1x Gloves (+20 AS, zero other stats) -> 9 hits in 8.05s.
    s.hero(am).item("item_gloves");
    s.observe(am).max_hp.assert_eq(620);
    s.observe(am).max_mana.assert_eq(219);
    s.observe(am).armor.assert_eq(Fixed::from_ratio(37, 6));
    s.observe(am).attack_damage.assert_eq(56);

    let m1 = s.checkpoint();
    s.hero(am).attack(target).until_damage_on(target);
    s.advance(8050.ms());
    s.hero(am).hold();
    s.observe_damage_since(m1, target)
        .by_attack()
        .assert_in(Interval::data(
            "1x Gloves (+20 AS): 9 hits of 54..58 * 0.84746 (411..443)",
            411..=443,
        ));
    s.advance(1.5.s());

    // 3x Gloves (+60 AS) + Mute + Break -> passive AS unaffected, 11 hits in 8.05s!
    s.hero(am)
        .item("item_gloves")
        .item("item_gloves")
        .mute(10.s())
        .break_passives(10.s());
    s.advance(100.ms());
    s.observe(am).muted.assert_true();
    s.observe(am).broken.assert_true();

    let m3 = s.checkpoint();
    s.hero(am).attack(target).until_damage_on(target);
    s.advance(8050.ms());
    s.hero(am).hold();
    s.observe_damage_since(m3, target)
        .by_attack()
        .assert_in(Interval::data(
            "3x Gloves (+60 AS) under Mute+Break: 11 hits (503..541)",
            503..=541,
        ));
    s.advance(2.s());

    // Backpack all 3 Gloves -> cadence drops immediately back to 8 hits!
    s.hero(am)
        .backpack("item_gloves", 0)
        .backpack("item_gloves", 1)
        .backpack("item_gloves", 2);
    let mbp = s.checkpoint();
    s.hero(am).attack(target).until_damage_on(target);
    s.advance(8050.ms());
    s.hero(am).hold();
    s.observe_damage_since(mbp, target)
        .by_attack()
        .assert_in(Interval::data(
            "All 3 Gloves in backpack: back to 8 hits (366..394)",
            366..=394,
        ));
    s.advance(1.5.s());

    // Unbackpack all 3: muted during first 6s -> restore after 6.5s -> drop all 3 -> back to 8 hits.
    s.hero(am)
        .unbackpack("item_gloves", 0)
        .unbackpack("item_gloves", 1)
        .unbackpack("item_gloves", 2);
    s.advance(6.5.s());
    for _ in 0..3 {
        s.hero(am).drop_item("item_gloves", ARENA_WEST);
        s.advance(300.ms());
    }
    s.observe(am).item("item_gloves").has.assert_false();
    let mdrop = s.checkpoint();
    s.hero(am).attack(target).until_damage_on(target);
    s.advance(8050.ms());
    s.hero(am).hold();
    s.observe_damage_since(mdrop, target)
        .by_attack()
        .assert_in(Interval::data(
            "All 3 Gloves dropped: back to 8 hits (366..394)",
            366..=394,
        ));
}

#[test]
fn gloves_manta_illusion_inherits_raw_attack_speed() {
    // Manta illusions inherit raw attack speed from Gloves of Haste (+80 AS from 4x Gloves).
    // Anti-Mage L1 + Manta (+26 AGI + 15 AS -> 166 AS, 0.8434s/hit; illusion 33% dmg of 80..84 = 26.4..27.72 -> *0.84746 = 22.37..23.49/hit):
    //   - Control illusion (166 AS, 0.8434s/hit): 6.5s from first hit -> 8 hits (178..188 dmg).
    //   - 4x Gloves illusion (246 AS, 0.5691s/hit): 6.5s from first hit -> 12 hits (268..282 dmg).
    let (mut s, [am, ctrl, target]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_gloves")
            .item("item_gloves")
            .item("item_gloves")
            .item("item_gloves"),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .offset(0, -240)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(800)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control illusion attack window: hold both illusions, teleport only illusion #0 beside target.
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_ctrl_2 = s.illusion(ctrl, 1);
    s.unit(ill_ctrl_2).hold();
    s.unit(ill_ctrl).at(arena_east(720)).hold();
    let m0 = s.checkpoint();
    s.unit(ill_ctrl).attack(target).until_damage_on(target);
    s.advance(6500.ms());
    s.unit(ill_ctrl).hold();
    s.observe_damage_since(m0, target)
        .by_attack()
        .assert_in(Interval::data(
            "Control Manta illusion (166 AS): 8 hits in 6.5s (175..192)",
            175..=192,
        ));
    // Remove control illusions before testing 4x Gloves illusion so they cannot interfere or block placement.
    s.hero(ctrl).destroy(ill_ctrl).destroy(ill_ctrl_2);
    s.advance(500.ms());

    // 4x Gloves illusion attack window (+80 AS -> 246 AS -> 12 hits in 6.5s).
    s.hero(am).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_am = s.illusion(am, 0);
    let ill_am_2 = s.illusion(am, 1);
    s.unit(ill_am_2).hold();
    s.unit(ill_am).at(arena_east(720)).hold();
    let m1 = s.checkpoint();
    s.unit(ill_am).attack(target).until_damage_on(target);
    s.advance(6500.ms());
    s.unit(ill_am).hold();
    s.observe_damage_since(m1, target)
        .by_attack()
        .assert_in(Interval::data(
            "4x Gloves Manta illusion (246 AS): 12 hits in 6.5s (264..288)",
            264..=288,
        ));
}

#[test]
fn gloves_tempest_double_inherits_attack_speed() {
    let (mut s, [aw, target]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(dotaoss_proto::AbilityId::TEMPEST_DOUBLE, 1)
            .items(["item_gloves"; 3]),
        Seat::dire(HeroId::LION)
            .east(450)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    s.hero(aw)
        .cast_on(dotaoss_proto::AbilityId::TEMPEST_DOUBLE, arena_east(200))
        .until_cast();
    s.advance(300.ms());
    let clone = s.summoned(
        aw,
        dotaoss_proto::AbilityId::TEMPEST_DOUBLE,
        "npc_dota_hero_arc_warden",
        0,
    );
    s.observe(clone).item("item_gloves").has.assert_true();
    let m = s.checkpoint();
    s.unit(clone).attack(target).until_damage_on(target);
    s.advance(6.s());
    // L6 Arc Warden + 3x Gloves (+60 AS -> ~194 AS, BAT 1.7 -> 0.876s/hit -> 8 hits in 6s, vs 5 bare).
    s.observe_damage_since(m, target)
        .by_attack()
        .assert_in(Interval::data(
            "Tempest Double with 3x Gloves lands 8 attacks in 6s",
            440..=540,
        ));
}
