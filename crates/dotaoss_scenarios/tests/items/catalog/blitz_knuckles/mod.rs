//! Comprehensive parity scenarios for Blitz Knuckles (`item_blitz_knuckles`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 1000, component, passive `+35` attack speed.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

/// L1 Sven (`BAT = 1.9`, `base_attack_speed = 110`, `AGI = 18` -> `AS = 128`, period
/// `1.9 / 1.28 = 1.4844 s`; base dmg `61..=63` + Wrath of God `+3.6` -> `64..=67`, avg `65`)
/// vs L1 Lion (`armor = 3` -> physical keep `100/118 = 0.84746`, unblocked hit `54..=57`).
/// - Base (`AS = 128`, period `1.484 s`): over `5.2 s` from first hit -> hits at `0, 1.48, 2.97, 4.45 s` = 4 hits (`216..=228`), 5th at `5.94 s`.
/// - 1x Blitz Knuckles (`AS = 163`, period `1.166 s`): hits at `0, 1.17, 2.33, 3.50, 4.66 s` = 5 hits (`270..=285`), 6th at `5.83 s`.
/// - 2x Blitz Knuckles (`AS = 198`, period `0.960 s`): hits at `0, 0.96, 1.92, 2.88, 3.84, 4.80 s` = 6 hits (`324..=342`), 7th at `5.76 s`.

#[test]
fn blitz_knuckles_grants_35_attack_speed_and_no_other_stats() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(sven).max_hp.assert_eq(680);
    s.observe(sven).max_mana.assert_eq(267);
    s.observe(sven).armor.assert_eq(fx(3));
    s.observe(sven).move_speed.assert_eq(fx(325));
    s.observe(sven).attack_damage.assert_eq(65);

    let m0 = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.advance(5.2.s());
    s.hero(sven).stop();
    s.observe_damage_since(m0, lion)
        .by_attack()
        .assert_in(Interval::data(
            "4 base Sven hits (AS 128, period 1.484 s; 54..=57 per hit vs 3 armor)",
            216..=228,
        ));

    s.hero(sven).item("item_blitz_knuckles");
    s.advance(100.ms());
    s.observe(sven)
        .item("item_blitz_knuckles")
        .has
        .assert_true();
    s.observe(sven).max_hp.assert_eq(680);
    s.observe(sven).max_mana.assert_eq(267);
    s.observe(sven).armor.assert_eq(fx(3));
    s.observe(sven).move_speed.assert_eq(fx(325));
    s.observe(sven).attack_damage.assert_eq(65);

    s.advance(2.s());
    let m1 = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.advance(5.2.s());
    s.hero(sven).stop();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "5 hits with +35 AS (AS 163, period 1.166 s; 54..=57 per hit vs 3 armor)",
            270..=285,
        ));
}

#[test]
fn blitz_knuckles_stacks_additively_with_second_copy() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_blitz_knuckles")
            .item("item_blitz_knuckles")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.advance(5.2.s());
    s.hero(sven).stop();
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "6 hits with +70 AS (AS 198, period 0.960 s; 54..=57 per hit vs 3 armor)",
            324..=342,
        ));
}

#[test]
fn blitz_knuckles_backpack_six_second_mute_and_drop_lifecycle() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_blitz_knuckles")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Move to backpack -> immediately loses +35 AS (4 hits in 5.2 s, also past 5 s grace).
    s.hero(sven).backpack("item_blitz_knuckles", 0);
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.advance(5.2.s());
    s.hero(sven).stop();
    s.observe_damage_since(m_bp, lion)
        .by_attack()
        .assert_in(Interval::data(
            "4 base hits while Blitz Knuckles is in backpack",
            216..=228,
        ));

    // Return to active slot -> 6 s mute outside shop, then +35 AS restored (5 hits in 5.2 s).
    s.hero(sven).unbackpack("item_blitz_knuckles", 0);
    s.advance(6.5.s());
    let m_unbp = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.advance(5.2.s());
    s.hero(sven).stop();
    s.observe_damage_since(m_unbp, lion)
        .by_attack()
        .assert_in(Interval::data(
            "5 hits after 6 s backpack mute expires",
            270..=285,
        ));

    // Drop adjacent -> leaves inventory and reverts to 4 base hits.
    s.advance(2.s());
    s.hero(sven)
        .drop_item("item_blitz_knuckles", arena_east(30));
    s.advance(0.4.s());
    s.observe(sven)
        .item("item_blitz_knuckles")
        .has
        .assert_false();
    let m_drop = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.advance(5.2.s());
    s.hero(sven).stop();
    s.observe_damage_since(m_drop, lion)
        .by_attack()
        .assert_in(Interval::data(
            "4 base hits after Blitz Knuckles is dropped",
            216..=228,
        ));
}

#[test]
fn blitz_knuckles_persists_through_break_and_mute_and_ignored_when_borrowed() {
    // Use L1 Tidehunter (`BAT = 1.7`, `AS = 115`, dmg `50..=56`, no breakable damage innate)
    // vs L1 Lion (`armor = 3`, keep `100/118 = 0.84746` -> `42..=48` per hit).
    // Base period = 1.7/1.15 = 1.478 s -> 4 hits in 5.2 s (`168..=192`, 5th at `5.91 s`).
    // +35 AS period = 1.7/1.50 = 1.133 s -> 5 hits in 5.2 s (`210..=240`, 6th at `5.67 s`).
    let (mut s, [tide, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .item("item_blitz_knuckles")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::TIDEHUNTER)
            .east(-80)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(tide).break_passives(8.s()).mute(8.s());
    s.observe(tide).broken.assert_true();
    s.observe(tide).muted.assert_true();
    let m_bm = s.checkpoint();
    s.hero(tide).attack(lion).until_hit_on(lion);
    s.advance(5.2.s());
    s.hero(tide).stop();
    s.observe_damage_since(m_bm, lion)
        .by_attack()
        .assert_in(Interval::data(
            "5 Tidehunter hits under Break + Mute (passive +35 AS unaffected; 42..=48 per hit)",
            210..=240,
        ));

    // Give Blitz Knuckles to ally -> muted foreign item grants 0 AS (4 base hits in 5.2 s).
    s.hero(tide).put_item("item_blitz_knuckles", ally);
    s.advance(0.4.s());
    s.observe(tide)
        .item("item_blitz_knuckles")
        .has
        .assert_false();
    s.observe(ally)
        .item("item_blitz_knuckles")
        .has
        .assert_true();
    s.hero(tide).at(arena_east(-250));
    s.hero(ally).at(ARENA_WEST);
    let m_borrow = s.checkpoint();
    s.hero(ally).attack(lion).until_hit_on(lion);
    s.advance(5.2.s());
    s.hero(ally).stop();
    s.observe_damage_since(m_borrow, lion)
        .by_attack()
        .assert_in(Interval::data(
            "4 base Tidehunter hits for ally holding borrowed Blitz Knuckles (42..=48 per hit)",
            168..=192,
        ));
}

#[test]
fn blitz_knuckles_attack_speed_inherited_by_manta_illusions() {
    // L1 Sven + Manta (`+26 AGI`, `+15 AS` -> `AS = 169`) + 2x Blitz Knuckles (`+70 AS` -> `AS = 239`,
    // period `1.9 / 2.39 = 0.795 s`). Over `4.4 s` from first hit: hits at 0, 0.80, 1.59, 2.38,
    // 3.18, 3.97 s = 6 hits (7th at 4.77 s); without Blitz Knuckles (AS 169, period 1.124 s) only 4 hits!
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item(ItemId::MANTA)
            .item("item_blitz_knuckles")
            .item("item_blitz_knuckles")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let illu = s.illusion(sven, 0);
    s.unit(illu).stop();
    s.unit(s.illusion(sven, 1)).at(arena_east(1200)).hold();
    s.hero(sven).at(arena_east(1050)).hold();
    s.unit(illu).at(ARENA_WEST);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(illu).attack(lion).until_hit_on(lion);
    s.advance(4.4.s());
    s.unit(illu).stop();
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "6 Manta illusion hits with inherited +70 AS (20..=23 per hit vs 3 armor)",
            120..=138,
        ));
}

#[test]
fn blitz_knuckles_auto_combines_into_oblivion_staff_and_tempest_double_inherits() {
    let (mut s, [arc, lion]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(dotaoss_proto::AbilityId::TEMPEST_DOUBLE, 1)
            .item("item_blitz_knuckles")
            .item("item_robe")
            .item("item_sobi_mask")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .items(["item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Blitz Knuckles + Robe of the Magi + Sage's Mask auto-combine into Oblivion Staff!
    s.advance(100.ms());
    s.observe(arc).item("item_oblivion_staff").has.assert_true();
    s.observe(arc)
        .item("item_blitz_knuckles")
        .has
        .assert_false();

    // Give fresh Blitz Knuckles + summon Tempest Double -> Double inherits Blitz Knuckles!
    s.hero(arc).item("item_blitz_knuckles");
    s.hero(arc)
        .cast_on(dotaoss_proto::AbilityId::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    s.advance(200.ms());
    let dbl = s.summoned_by_template(arc, "npc_dota_hero_arc_warden", 0);
    s.observe(dbl).item("item_blitz_knuckles").has.assert_true();
    let _ = lion;
}
