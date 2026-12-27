//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Quarterstaff (`item_quarterstaff`).
//!
//! Covers: +10 bonus (green) attack damage, +10 attack speed, stacking multiple copies,
//! real landed attack damage & cadence verification on ranged targets (zero melee damage block),
//! Manta illusion inheritance (+10 bonus green damage NOT dealt by illusions!), backpack + 6 s
//! mute CD, drop, non-shareable ally mute, and Break/Mute invariance.

mod legacy_non_vscript;

use dotaoss_proto::{HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

#[test]
fn quarterstaff_grants_bonus_damage_and_stacks_additively() {
    // L1 Earthshaker (51..61 raw, mid 56) attacking ranged L1 Lina (3.5 armor, mult 0.82645,
    // zero innate melee damage block).
    // +1 Quarterstaff: 61..71 raw (mid 66) -> 50..59 dmg on Lina.
    // +2 Quarterstaves: 71..81 raw (mid 76) -> 58..67 dmg on Lina.
    let (mut s, [shaker, lina]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).held().no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(shaker).attack_damage.assert_eq(56);

    s.hero(shaker).item("item_quarterstaff");
    s.advance(100.ms());
    s.observe(shaker).attack_damage.assert_eq(66);

    let m1 = s.checkpoint();
    s.hero(shaker).attack(lina).until_hit_on(lina);
    s.hero(shaker).stop();
    s.observe_damage_since(m1, lina)
        .by_attack()
        .assert_in(Interval::data(
            "L1 Shaker + Quarterstaff hit vs 3.5 armor",
            50..=59,
        ));

    s.hero(shaker).item("item_quarterstaff");
    s.advance(100.ms());
    s.observe(shaker).attack_damage.assert_eq(76);

    let m2 = s.checkpoint();
    s.hero(shaker).attack(lina).until_hit_on(lina);
    s.hero(shaker).stop();
    s.observe_damage_since(m2, lina)
        .by_attack()
        .assert_in(Interval::data(
            "L1 Shaker + 2x Quarterstaff hit vs 3.5 armor",
            58..=67,
        ));
}

#[test]
fn quarterstaff_increases_attack_speed_cadence() {
    // Hit ranged L1 Lina (3.5 armor, 0.82645 mult, zero innate damage block).
    // L1 Earthshaker (BAT 1.7, base AS 100, AGI 12 -> 112 IAS -> 1.518s/hit, 51..61 raw -> 42..51/hit)
    // vs +3x Quarterstaff (+30 AS -> 142 IAS -> 1.197s/hit, 81..91 raw -> 66..76/hit).
    // Over 4.2s window:
    // - Control Shaker: hits at ~0.42s, ~1.94s, ~3.45s -> 3 hits -> 126..153 dmg.
    // - 3x Quarterstaff Shaker: hits at ~0.33s, ~1.53s, ~2.72s, ~3.92s -> 4 hits -> 264..304 dmg.
    let (mut s, [shaker_ctrl, shaker_qs, target_a, target_b]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).held().no_auto_attack(),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 260)
            .item("item_quarterstaff")
            .item("item_quarterstaff")
            .item("item_quarterstaff")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(120, 260)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
    ])
    .build();

    let mark = s.checkpoint();
    s.hero(shaker_ctrl).attack(target_a);
    s.hero(shaker_qs).attack(target_b);
    s.advance(4.2.s());
    s.hero(shaker_ctrl).stop();
    s.hero(shaker_qs).stop();

    s.observe_damage_since(mark, target_a)
        .by_attack()
        .assert_in(Interval::data(
            "3 control Shaker hits on L1 Lina",
            125..=155,
        ));
    s.observe_damage_since(mark, target_b)
        .by_attack()
        .assert_in(Interval::data(
            "4 Quarterstaff Shaker hits on L1 Lina",
            264..=305,
        ));
}

#[test]
fn quarterstaff_backpack_drop_ally_mute_and_break_mute_invariance() {
    let (mut s, [shaker, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_quarterstaff"),
        Seat::rad(HeroId::LINA).offset(0, 120),
        Seat::dire(HeroId::SNIPER).east(600),
    ])
    .passive()
    .build();

    // Break & Mute do not disable Quarterstaff.
    s.hero(shaker).break_passives(2.s()).mute(2.s());
    s.advance(200.ms());
    s.observe(shaker).attack_damage.assert_eq(66);
    s.advance(2.2.s());

    // Backpack removes +10 damage; wait > 5s then return for 6s mute.
    s.hero(shaker)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(5.5.s());
    s.observe(shaker).attack_damage.assert_eq(56);

    s.hero(shaker)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(2.s());
    s.observe(shaker).attack_damage.assert_eq(56);
    s.advance(4.5.s());
    s.observe(shaker).attack_damage.assert_eq(66);

    // Giving to ally leaves it muted (Lina stays at base 53 damage).
    s.hero(shaker).put_item("item_quarterstaff", ally);
    s.advance(600.ms());
    s.observe(shaker).attack_damage.assert_eq(56);
    s.observe(ally).item("item_quarterstaff").has.assert_true();
    s.observe(ally).attack_damage.assert_eq(53);

    // Drop removes from ally's bag.
    s.hero(ally)
        .drop_item("item_quarterstaff", offset(ARENA_WEST, 0, 120));
    s.advance(600.ms());
    s.observe(ally).item("item_quarterstaff").has.assert_false();
}

#[test]
fn quarterstaff_bonus_damage_is_not_dealt_by_manta_illusions() {
    // Manta illusions do NOT deal Quarterstaff's +10 green bonus damage on attacks!
    // L10 Sniper: base AGI 55.8 (+26 Manta = 81.8 -> 81) -> base dmg 13..19 + 81 = 94..100 (mid 97).
    // With 3x Quarterstaff (+30 green): hero displays 127; Manta ranged illusion deals 28% of BASE
    // (94..100) = 26.32..28.0 raw -> vs L1 Lina (3.5 armor, 0.82645 mult) = 21..24 dmg (NOT 28% of
    // 124..130 = 28..30!). Keep illusion 1 stopped far away so only illusion 0 attacks.
    let (mut s, [sniper, lina]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .level(10)
            .item(ItemId::MANTA)
            .item("item_quarterstaff")
            .item("item_quarterstaff")
            .item("item_quarterstaff")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(900)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(sniper).attack_damage.assert_eq(127);

    s.hero(sniper).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(sniper, 0);
    let ill1 = s.illusion(sniper, 1);
    s.unit(ill1).hold();
    s.unit(ill0).at(arena_east(500));
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.unit(ill0).attack(lina).until_hit_on(lina);
    s.unit(ill0).stop();
    s.observe_damage_since(mark, lina)
        .by_attack()
        .assert_in(Interval::data(
            "Manta ranged illusion 28% of 94..100 vs 3.5 armor",
            21..=24,
        ));
}

/// Manta illusions inherit flat attack speed (`+10` AS each) from Quarterstaff (`am_hero_as =
/// am_ill_as = 1.96` with 3x Quarterstaff + Manta on L1 Anti-Mage): 3x Quarterstaff illusion lands
/// more hits than a bare Manta illusion over the same attack window.
#[test]
fn quarterstaff_attack_speed_is_inherited_by_manta_illusions() {
    // L1 Anti-Mage (BAT 1.4, base AS 100, AGI 24 + Manta 26 AGI + 12 AS = 162 IAS -> 0.864s/hit;
    // + 3x Quarterstaff (+30 AS -> 192 IAS -> 0.729s/hit)).
    // Illusion deals 33% of AM base (29..33 + 50 = 79..83 -> ~26.7 raw -> ~22.1 vs 3.5 armor Lina).
    // Over 3.8s:
    // - Control Manta illusion: ~4 hits (~84..94 dmg).
    // - 3x Quarterstaff Manta illusion: ~5 hits (~105..118 dmg).
    let (mut s, [am_ctrl, am_qs, target_a, target_b]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::ANTIMAGE)
            .offset(0, -240)
            .item(ItemId::MANTA)
            .item("item_quarterstaff")
            .item("item_quarterstaff")
            .item("item_quarterstaff")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .items([ItemId::VITALITY_BOOSTER, ItemId::VITALITY_BOOSTER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .offset(450, -240)
            .items([ItemId::VITALITY_BOOSTER, ItemId::VITALITY_BOOSTER])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(am_ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(am_qs).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());

    let ill_ctrl = s.illusion(am_ctrl, 0);
    let ill_ctrl_extra = s.illusion(am_ctrl, 1);
    let ill_qs = s.illusion(am_qs, 0);
    let ill_qs_extra = s.illusion(am_qs, 1);
    s.unit(ill_ctrl_extra).at(arena_east(-300)).hold();
    s.unit(ill_qs_extra)
        .at(offset(ARENA_WEST, -300, -240))
        .hold();
    s.unit(ill_ctrl).at(arena_east(370)).hold();
    s.unit(ill_qs).at(offset(ARENA_WEST, 370, -240)).hold();
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.unit(ill_ctrl).attack(target_a);
    s.unit(ill_qs).attack(target_b);
    s.advance(3.8.s());
    s.unit(ill_ctrl).stop();
    s.unit(ill_qs).stop();

    s.observe_damage_since(mark, target_a)
        .by_attack()
        .assert_in(Interval::data(
            "control Manta illusion hits over 3.8s",
            104..=125,
        ));
    s.observe_damage_since(mark, target_b)
        .by_attack()
        .assert_in(Interval::data(
            "3x Quarterstaff Manta illusion lands an extra hit",
            128..=152,
        ));
}
