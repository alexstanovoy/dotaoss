//! Comprehensive parity scenarios for Splintmail (`item_splintmail`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 950, component, passive `+7` armor.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn splintmail_grants_7_armor_reduces_physical_damage_and_keeps_other_stats() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(lion).armor.assert_eq(fx(3));
    s.observe(lion).max_hp.assert_eq(1360);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).attack_damage.assert_eq(51);

    // Hit vs 3 armor (mult 100/118 = 0.84746): L1 Sven 64..=67 -> 54..=57.
    let m0 = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.hero(sven).stop();
    s.observe_damage_since(m0, lion)
        .by_attack()
        .assert_in(Interval::data(
            "L1 Sven 64..=67 vs 3 armor (mult 100/118)",
            54..=57,
        ));

    // Equip Splintmail on Lion -> exact +7 armor (= 10), other stats unchanged.
    s.hero(lion).item("item_splintmail");
    s.advance(100.ms());
    s.observe(lion).item("item_splintmail").has.assert_true();
    s.observe(lion).armor.assert_eq(fx(10));
    s.observe(lion).max_hp.assert_eq(1360);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).attack_damage.assert_eq(51);

    // Hit vs 10 armor (mult 0.625): L1 Sven 64..=67 -> 40.0..=41.875 -> 40..=42.
    s.advance(2.s());
    let m1 = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.hero(sven).stop();
    s.observe_damage_since(m1, lion)
        .by_attack()
        .assert_in(Interval::data(
            "L1 Sven 64..=67 vs 10 armor (mult 0.625)",
            40..=42,
        ));
}

#[test]
fn splintmail_stacks_additively_with_second_copy() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_splintmail")
            .item("item_splintmail")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 3 base + 14 from 2x Splintmail = 17 armor (mult 100/202 = 0.49505).
    s.observe(lion).armor.assert_eq(fx(17));
    let m = s.checkpoint();
    s.hero(sven).attack(lion).until_hit_on(lion);
    s.hero(sven).stop();
    // 64..=67 * 100/202 = 31.68..=33.17 -> 31..=34.
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "L1 Sven 64..=67 vs 17 armor (mult 100/202)",
            31..=34,
        ));
}

#[test]
fn splintmail_backpack_six_second_mute_and_drop_lifecycle() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_splintmail"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(lion).armor.assert_eq(fx(10));

    // Move to backpack past 5 s grace -> immediately drops to 3 armor.
    s.hero(lion).backpack("item_splintmail", 0);
    s.advance(6.s());
    s.observe(lion).armor.assert_eq(fx(3));

    // Unbackpack outside shop -> 6 s mute (still 3 at 5.5 s, restores 10 by 6.5 s).
    s.hero(lion).unbackpack("item_splintmail", 0);
    s.advance(5.5.s());
    s.observe(lion).armor.assert_eq(fx(3));
    s.advance(1.s());
    s.observe(lion).armor.assert_eq(fx(10));

    s.hero(lion).drop_item("item_splintmail", arena_east(30));
    s.advance(0.4.s());
    s.observe(lion).item("item_splintmail").has.assert_false();
    s.observe(lion).armor.assert_eq(fx(3));
}

#[test]
fn splintmail_flat_armor_not_inherited_by_manta_illusions() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item(ItemId::MANTA)
            .item("item_splintmail"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(lion)
        .armor
        .assert_ratio(86, 6, "Lion + Manta + Splintmail armor 44/6 + 7");

    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let illu = s.illusion(lion, 0);
    s.observe(illu)
        .armor
        .assert_ratio(44, 6, "Manta illusion armor 44/6 (no +7 Splintmail)");
}

#[test]
fn splintmail_persists_through_break_mute_and_ignored_when_borrowed() {
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_splintmail"),
        Seat::rad(HeroId::LION).east(80),
    ])
    .passive()
    .build();

    s.hero(lion).break_passives(5.s()).mute(5.s());
    s.observe(lion).broken.assert_true();
    s.observe(lion).muted.assert_true();
    s.observe(lion).armor.assert_eq(fx(10));

    s.hero(lion).put_item("item_splintmail", ally);
    s.advance(0.4.s());
    s.observe(lion).item("item_splintmail").has.assert_false();
    s.observe(ally).item("item_splintmail").has.assert_true();
    s.observe(lion).armor.assert_eq(fx(3));
    s.observe(ally).armor.assert_eq(fx(3));
}
