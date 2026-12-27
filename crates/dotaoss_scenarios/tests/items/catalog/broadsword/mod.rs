//! Comprehensive parity tests for Broadsword (`item_broadsword`).
//!
//! Verified against live Dota 7.42a (`build 7029`): `+15` bonus attack damage, exact physical
//! hit increase vs ranged target (zero melee innate block), duplicate stacking, backpack/drop/
//! break/mute lifecycle, non-inheritance of bonus damage by Manta illusions on landed hits, and
//! Blade Mail auto-combine.

mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Build 7029 `item_broadsword`: `+15` bonus attack damage on equip (Pudge L1 `73 -> 88`, Lina
/// L1 `53 -> 68`), stacks additively (`2x -> +30`), and raises landed attack damage against
/// ranged Lina L1 (`3.5` armor, factor `100/121`, zero innate damage block).
#[test]
fn broadsword_bonus_damage_duplicate_stacking_and_hit_damage() {
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA).east(140).passive(),
    ]);

    s.observe(pudge).attack_damage.assert_eq(73);
    s.observe(lina).attack_damage.assert_eq(53);

    // Control hit bare Pudge (70..=76) vs Lina L1 (3.5 armor -> factor 100/121): 57..=63.
    let mark0 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(mark0, lina)
        .by_attack()
        .assert_in(Interval::data(
            "bare Pudge 70..76 vs Lina 3.5 armor",
            57..=63,
        ));

    // Equip 1x Broadsword (+15 bonus damage).
    s.hero(pudge).item("item_broadsword");
    s.hero(lina).item("item_broadsword");
    s.observe(pudge).attack_damage.assert_eq(88);
    s.observe(lina).attack_damage.assert_eq(68);

    // Hit with Broadsword (85..=91) vs Lina L1 (3.5 armor): floor(70.25)..=ceil(75.21) -> 70..=76.
    let mark1 = s.checkpoint();
    s.hero(pudge).attack(lina).until_hit_on(lina);
    s.hero(pudge).stop();
    s.observe_damage_since(mark1, lina)
        .by_attack()
        .assert_in(Interval::data(
            "Pudge + Broadsword 85..91 vs Lina 3.5 armor",
            70..=76,
        ));

    // 2nd Broadsword stacks additively (+30 total -> 103).
    s.hero(pudge).item("item_broadsword");
    s.observe(pudge).attack_damage.assert_eq(103);
}

/// Backpack immediately removes Broadsword damage, unbackpacking past 5s grace incurs 6s mute
/// CD, drop removes damage immediately, and Break / Mute do not disable passive bonus damage.
#[test]
fn broadsword_backpack_drop_break_and_mute_lifecycle() {
    let (mut s, [pudge, _foe]) = duel(Seat::rad(Hero::PUDGE).item("item_broadsword"), sven_at(500));
    s.observe(pudge).attack_damage.assert_eq(88);

    s.hero(pudge).break_passives(3.s()).mute(3.s());
    s.advance(0.5.s());
    s.observe(pudge).broken.assert_true();
    s.observe(pudge).muted.assert_true();
    s.observe(pudge).attack_damage.assert_eq(88);
    s.advance(3.s());

    s.hero(pudge).backpack("item_broadsword", 0);
    s.advance(0.2.s());
    s.observe(pudge).attack_damage.assert_eq(73);
    s.advance(5.5.s());

    s.hero(pudge).unbackpack("item_broadsword", 0);
    s.advance(5.s());
    s.observe(pudge).attack_damage.assert_eq(73);
    s.advance(1.5.s());
    s.observe(pudge).attack_damage.assert_eq(88);

    s.hero(pudge).drop_item("item_broadsword", ARENA_WEST);
    s.advance(0.4.s());
    s.observe(pudge).item("item_broadsword").has.assert_false();
    s.observe(pudge).attack_damage.assert_eq(73);
}

/// Manta illusions do NOT deal raw `+15` bonus damage from Broadsword on landed hits: a single
/// melee Manta illusion of Pudge + 5x Broadsword (`+75` raw bonus damage) deals the exact same
/// base-only 33% damage (`80..86 * 0.33 * 100/121 = 21..=24`, NOT `(155..161) * 0.33 * 100/121
/// = 42..=44`) as a bare Manta control illusion.
#[test]
fn broadsword_manta_illusion_deals_no_bonus_damage_on_hit() {
    let (mut s, [with_swords, control, lina]) = arena_passive([
        Seat::rad(Hero::PUDGE)
            .item("item_manta")
            .item("item_broadsword")
            .item("item_broadsword")
            .item("item_broadsword")
            .item("item_broadsword")
            .item("item_broadsword"),
        Seat::rad(Hero::PUDGE).east(-400).item("item_manta"),
        Seat::dire(Hero::LINA).east(800),
    ]);

    // Hero has base 83 (Pudge 73 + Manta 10 STR) + 75 (5x Broadsword) = 158.
    s.observe(with_swords).attack_damage.assert_eq(158);
    s.observe(control).attack_damage.assert_eq(83);

    s.hero(with_swords).use_item("item_manta").until_completed();
    s.hero(control).use_item("item_manta").until_completed();
    s.advance(0.25.s());
    let ill_sword0 = s.illusion(with_swords, 0);
    let ill_sword1 = s.illusion(with_swords, 1);
    let ill_ctrl0 = s.illusion(control, 0);
    let ill_ctrl1 = s.illusion(control, 1);
    // Disarm the second illusion of each pair so only one illusion swings at Lina.
    s.unit(ill_sword1).disarm_self(10.s());
    s.unit(ill_ctrl1).disarm_self(10.s());
    s.unit(ill_ctrl0).at(arena_east(660)).hold();
    s.unit(ill_sword0).at(arena_east(940)).hold();
    s.advance(0.1.s());

    // Control illusion single hit (80..=86 * 0.33 * 100/121 = 21.8..=23.5 -> 21..=24).
    let m_ctrl = s.checkpoint();
    s.unit(ill_ctrl0).attack(lina).until_hit_on(lina);
    s.unit(ill_ctrl0).stop();
    s.observe_damage_since(m_ctrl, lina)
        .by_attack()
        .assert_in(Interval::data(
            "bare Manta illusion single hit (33% of 80..86 vs 3.5 armor)",
            21..=24,
        ));

    // 5x Broadsword illusion single hit: identical 21..=24 (no +75 bonus damage).
    let m_sword = s.checkpoint();
    s.unit(ill_sword0).attack(lina).until_hit_on(lina);
    s.unit(ill_sword0).stop();
    s.observe_damage_since(m_sword, lina)
        .by_attack()
        .assert_in(Interval::data(
            "5x Broadsword Manta illusion single hit (no +75 bonus)",
            21..=24,
        ));
}

/// Broadsword auto-combines with Splintmail + Blade Mail recipe into `item_blade_mail`.
#[test]
fn broadsword_auto_combines_into_blade_mail() {
    let (mut s, [pudge, _foe]) = duel(
        Seat::rad(Hero::PUDGE)
            .item("item_splintmail")
            .item("item_recipe_blade_mail"),
        sven_at(500),
    );
    s.observe(pudge).item("item_blade_mail").has.assert_false();

    s.hero(pudge).item("item_broadsword");
    s.advance(0.1.s());
    s.observe(pudge).item("item_blade_mail").has.assert_true();
    s.observe(pudge).item("item_broadsword").has.assert_false();
}

/// Spirit Bear carrying Broadsword gains the full +15 bonus attack damage.
#[test]
fn broadsword_spirit_bear_gains_full_15_bonus_damage() {
    let (mut s, [ld, _foe]) = TestServer::arena([
        Seat::rad(Hero::LONE_DRUID).level(7),
        Seat::dire(Hero::LINA).east(900),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.advance(100.ms());
    s.observe(bear).attack_damage.assert_eq(53);
    s.hero(ld)
        .item("item_broadsword")
        .put_item("item_broadsword", bear);
    s.advance(100.ms());
    s.observe(bear).attack_damage.assert_eq(68);
}
