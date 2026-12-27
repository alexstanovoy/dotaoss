//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Falcon Blade (`item_falcon_blade`)
//! and its paid recipe (`item_recipe_falcon_blade`).

mod legacy_non_vscript;

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn falcon_blade_recipe_auto_combine_and_exact_stats() {
    // Falcon Blade (`item_falcon_blade`, cost 1125):
    //   Recipe: item_blades_of_attack (450) + item_fluffy_hat (250) + item_sobi_mask (175) +
    //           item_recipe_falcon_blade (250) = 1125.
    //   Stats: +200 max HP, +1.8 mana regen/s, +14 bonus attack damage.
    // Pudge L1 base: STR 25 (HP 200+500=700), INT 16 (mana regen 0.80/s), base dmg 45..51 + 25 = 70..76 (avg 73).
    let (mut s, [pudge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    // Standalone paid recipe grants ZERO stats and stays as recipe until components arrive.
    s.hero(pudge).item("item_recipe_falcon_blade");
    s.advance(100.ms());
    s.observe(pudge)
        .item("item_recipe_falcon_blade")
        .has
        .assert_true();
    s.observe(pudge)
        .item("item_falcon_blade")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);

    // Grant all 3 components -> auto-combines into Falcon Blade, consuming components + recipe.
    s.hero(pudge)
        .item("item_blades_of_attack")
        .item("item_fluffy_hat")
        .item("item_sobi_mask");
    s.advance(200.ms());
    s.observe(pudge).item("item_falcon_blade").has.assert_true();
    s.observe(pudge)
        .item("item_recipe_falcon_blade")
        .has
        .assert_false();
    s.observe(pudge)
        .item("item_blades_of_attack")
        .has
        .assert_false();
    s.observe(pudge).item("item_fluffy_hat").has.assert_false();
    s.observe(pudge).item("item_sobi_mask").has.assert_false();

    // Verify all 3 stats on assembled Falcon Blade.
    s.observe(pudge).max_hp.assert_eq(900);
    s.observe(pudge).attack_damage.assert_eq(87);
    s.set_mana(pudge, 50);
    s.advance(10.s());
    s.observe(pudge).mana.assert_in(Interval::data(
        "Pudge L1 + Falcon Blade mana regen: (0.8 + 1.8) * 10s from 50 = 76",
        75..=77,
    ));
}

#[test]
fn falcon_blade_stacking_backpack_drop_and_control_immunity() {
    // 2x Falcon Blade stacks (+400 HP, +28 damage, +3.6 mana regen/s);
    // backpack removes stats immediately with 6s mute CD after >5s in backpack;
    // Break & Mute do not disable passive stats; dropping removes stats.
    let (mut s, [pudge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_falcon_blade")
            .item("item_falcon_blade"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    // 2x Falcon Blade stacking.
    s.observe(pudge).max_hp.assert_eq(1100);
    s.observe(pudge).attack_damage.assert_eq(101);
    s.set_mana(pudge, 50);
    s.advance(10.s());
    s.observe(pudge).mana.assert_in(Interval::data(
        "2x Falcon Blade mana regen: (0.8 + 3.6) * 10s from 50 = 94",
        93..=95,
    ));

    // Break + Mute preserve stats.
    s.hero(pudge).break_passives(2.s()).mute(2.s());
    s.advance(100.ms());
    s.observe(pudge).max_hp.assert_eq(1100);
    s.observe(pudge).attack_damage.assert_eq(101);

    // Drop one Falcon Blade -> drops to single-copy stats.
    s.hero(pudge).drop_item("item_falcon_blade", arena_east(40));
    s.advance(500.ms());
    s.observe(pudge).max_hp.assert_eq(900);
    s.observe(pudge).attack_damage.assert_eq(87);

    // Backpack remaining Falcon Blade -> immediate loss; sit >5s then unbackpack -> 6s mute CD.
    s.hero(pudge).backpack("item_falcon_blade", 0);
    s.advance(100.ms());
    s.observe(pudge).max_hp.assert_eq(700);
    s.observe(pudge).attack_damage.assert_eq(73);
    s.advance(6.s());

    s.hero(pudge).unbackpack("item_falcon_blade", 0);
    s.advance(3.s());
    s.observe(pudge).max_hp.assert_eq(700);
    s.advance(3.5.s());
    s.observe(pudge).max_hp.assert_eq(900);
    s.observe(pudge).attack_damage.assert_eq(87);
}

#[test]
fn falcon_blade_combines_from_backpack_component() {
    // Component placed in backpack (slot 6) auto-combines into Falcon Blade when the remaining
    // components + recipe are granted to the active bag.
    let (mut s, [pudge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_sobi_mask"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.hero(pudge).backpack("item_sobi_mask", 0);
    s.advance(100.ms());
    s.hero(pudge)
        .item("item_blades_of_attack")
        .item("item_fluffy_hat")
        .item("item_recipe_falcon_blade");
    s.advance(200.ms());
    s.observe(pudge).item("item_falcon_blade").has.assert_true();
    s.observe(pudge).item("item_sobi_mask").has.assert_false();
    s.observe(pudge)
        .item("item_recipe_falcon_blade")
        .has
        .assert_false();
}

#[test]
fn falcon_blade_manta_illusion_inherits_hp_not_raw_damage() {
    // Manta illusion inherits flat +200 max HP from Falcon Blade, but does NOT inherit raw
    // +14 bonus attack damage (green damage).
    // Pudge L1 (STR 25, base 45..51) + Manta (+10 STR -> 900 HP, base dmg 80..86 avg 83; melee illusion 33% outgoing).
    // + 2x Falcon Blade (+400 HP -> 1300 HP, +28 raw dmg -> hero avg 111).
    // Attacking ranged Lion L1 (3.0 armor -> 0.84746 physical mult, zero innate melee damage block!):
    //   Illusion without green dmg: 80..86 * 0.33 * 0.84746 = 22.37..24.05 -> 22..25.
    //   (If illusion wrongly inherited +28 green dmg: 108..114 * 0.33 * 0.84746 = 30.2..31.9!)
    let (mut s, [pudge, lion]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_manta")
            .item("item_falcon_blade")
            .item("item_falcon_blade"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(680)
            .passive()
            .item("item_heart"),
    ])
    .build();

    s.observe(pudge).max_hp.assert_eq(1300);
    s.observe(pudge).attack_damage.assert_eq(111);

    s.hero(pudge).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(pudge, 0);
    s.observe(ill).max_hp.assert_eq(1300);

    let m = s.checkpoint();
    s.unit(ill).attack(lion).until_hit_on(lion);
    s.unit(ill).stop();
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Melee Manta illusion excludes +28 Falcon Blade raw dmg: 80..86 * 0.33 * 0.8475 = 22.4..24.1",
            22..=25,
        ));
}

#[test]
fn falcon_blade_recipe_droppable_and_non_activatable() {
    // Standalone `item_recipe_falcon_blade` can be dropped and cannot be activated.
    let (mut s, [pudge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_falcon_blade")
            .item("item_recipe_falcon_blade"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.hero(pudge)
        .drop_item("item_recipe_falcon_blade", arena_east(40));
    s.advance(500.ms());
    s.observe(pudge)
        .item("item_recipe_falcon_blade")
        .has
        .assert_true();

    s.hero(pudge)
        .try_use_item("item_recipe_falcon_blade")
        .expect_any_rejected();
}
