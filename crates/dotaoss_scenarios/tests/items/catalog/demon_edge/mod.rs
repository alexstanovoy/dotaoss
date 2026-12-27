//! Comprehensive parity scenarios for Demon Edge (`item_demon_edge`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 2200, SecretShop = 1, passive `+40` bonus attack damage.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn demon_edge_grants_40_bonus_damage_and_no_other_stats() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Baseline L1 Sven: avg dmg 65 (61..=63 base + 3.6 Wrath of God -> 64..=67), HP 680, mana 267, armor 3, MS 325.
    s.observe(sven).attack_damage.assert_eq(65);
    s.observe(sven).max_hp.assert_eq(680);
    s.observe(sven).max_mana.assert_eq(267);
    s.observe(sven).armor.assert_eq(fx(3));
    s.observe(sven).move_speed.assert_eq(fx(325));

    // 1 base Sven hit vs L1 Lion (3 armor, mult 100/118 = 0.84746): 64..=67 -> 54..=57.
    let m0 = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.hero(sven).stop();
    s.observe_damage_since(m0, lion)
        .by_attack()
        .assert_in(Interval::data(
            "1 base Sven hit (64..=67) vs 3 armor (mult 100/118)",
            54..=57,
        ));

    // Equip Demon Edge -> +40 bonus damage (avg 105, roll 104..=107), all other stats unchanged.
    s.hero(sven).item("item_demon_edge");
    s.advance(100.ms());
    s.observe(sven).item("item_demon_edge").has.assert_true();
    s.observe(sven).attack_damage.assert_eq(105);
    s.observe(sven).max_hp.assert_eq(680);
    s.observe(sven).max_mana.assert_eq(267);
    s.observe(sven).armor.assert_eq(fx(3));
    s.observe(sven).move_speed.assert_eq(fx(325));

    // 1 hit with +40 bonus damage: 104..=107 * 100/118 = 88.14..=90.68 -> 88..=91.
    s.advance(2.s());
    let m1 = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.hero(sven).stop();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "1 Demon Edge Sven hit (104..=107) vs 3 armor (mult 100/118)",
            88..=91,
        ));
}

#[test]
fn demon_edge_stacks_additively_with_second_copy() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_demon_edge")
            .item("item_demon_edge")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 2x Demon Edge: 65 + 80 = 145 avg (roll 144..=147).
    s.observe(sven).attack_damage.assert_eq(145);
    let m = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.hero(sven).stop();
    // 144..=147 * 100/118 = 122.03..=124.58 -> 122..=125.
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "1 hit with 2x Demon Edge (144..=147) vs 3 armor (mult 100/118)",
            122..=125,
        ));
}

#[test]
fn demon_edge_backpack_six_second_mute_and_drop_lifecycle() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).item("item_demon_edge"),
        Seat::dire(HeroId::LION).east(500),
    ])
    .passive()
    .build();

    s.observe(sven).attack_damage.assert_eq(105);

    // Move to backpack and stay past 5 s first-entry grace -> immediately loses +40 damage.
    s.hero(sven).backpack("item_demon_edge", 0);
    s.advance(6.s());
    s.observe(sven).attack_damage.assert_eq(65);

    // Return to active slot outside shop -> muted for 6 s (still 65 at 5.5 s, restores 105 by 6.5 s).
    s.hero(sven).unbackpack("item_demon_edge", 0);
    s.advance(5.5.s());
    s.observe(sven).attack_damage.assert_eq(65);
    s.advance(1.s());
    s.observe(sven).attack_damage.assert_eq(105);

    // Drop adjacent -> leaves inventory and loses +40 damage.
    s.hero(sven).drop_item("item_demon_edge", arena_east(30));
    s.advance(0.4.s());
    s.observe(sven).item("item_demon_edge").has.assert_false();
    s.observe(sven).attack_damage.assert_eq(65);
}

#[test]
fn demon_edge_bonus_damage_not_inherited_by_manta_illusions() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::MANTA)
            .item("item_demon_edge")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Real Sven: Manta (+10 STR -> STR 34 -> 71..=73 + 5.1 Wrath of God = 77 avg) + 40 Demon Edge = 117.
    s.observe(sven).attack_damage.assert_eq(117);

    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let illu = s.illusion(sven, 0);
    s.unit(illu).stop();
    s.unit(s.illusion(sven, 1)).at(arena_east(1200)).hold();
    s.hero(sven).at(arena_east(1050)).hold();
    s.unit(illu).at(ARENA_WEST);
    s.advance(100.ms());

    // Illusion ignores green +40 Demon Edge: 33% of 71..=78 vs 3 armor -> 19..=23 (would be ~33 with +40!).
    let m = s.checkpoint();
    s.unit(illu).attack(lion).until_hit_on(lion);
    s.unit(illu).stop();
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion hit ignores +40 green Demon Edge damage",
            19..=23,
        ));
}

#[test]
fn demon_edge_persists_through_break_mute_and_ignored_when_borrowed() {
    // Use L1 Lion (`attack_damage = 51`, no breakable damage innate).
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_demon_edge"),
        Seat::rad(HeroId::LION).east(80),
    ])
    .passive()
    .build();

    s.hero(lion).break_passives(5.s()).mute(5.s());
    s.observe(lion).broken.assert_true();
    s.observe(lion).muted.assert_true();
    s.observe(lion).attack_damage.assert_eq(91);

    // Give to ally -> foreign-owned item is muted and grants 0 damage.
    s.hero(lion).put_item("item_demon_edge", ally);
    s.advance(0.4.s());
    s.observe(lion).item("item_demon_edge").has.assert_false();
    s.observe(ally).item("item_demon_edge").has.assert_true();
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(ally).attack_damage.assert_eq(51);
}

#[test]
fn demon_edge_works_on_tempest_double_and_is_not_amped_by_gods_strength() {
    let (mut s, [arc, sven, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(dotaoss_proto::AbilityId::TEMPEST_DOUBLE, 1)
            .item("item_demon_edge"),
        Seat::rad(HeroId::SVEN)
            .offset(0, 300)
            .level(6)
            .learn(dotaoss_proto::AbilityId::GODS_STRENGTH, 1)
            .item("item_demon_edge"),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Tempest Double inherits Demon Edge's +40 bonus attack damage (L6 Arc Warden + Demon Edge = 112).
    s.observe(arc).attack_damage.assert_eq(112);
    s.hero(arc)
        .cast_on(dotaoss_proto::AbilityId::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    s.advance(200.ms());
    let dbl = s.summoned(
        arc,
        dotaoss_proto::AbilityId::TEMPEST_DOUBLE,
        "npc_dota_hero_arc_warden",
        0,
    );
    s.observe(dbl).attack_damage.assert_eq(112);

    // Sven L6 + Demon Edge (126 avg) with God's Strength R1 (+120% base damage): jumps to 213
    // (if +40 green Demon Edge were erroneously multiplied by 2.2x, it would be ~261).
    s.observe(sven).attack_damage.assert_in(Interval::data(
        "L6 Sven + Demon Edge before God's Strength",
        124..=130,
    ));
    s.hero(sven)
        .cast(dotaoss_proto::AbilityId::GODS_STRENGTH)
        .until_cast();
    s.advance(200.ms());
    s.observe(sven).attack_damage.assert_eq(213);
}
