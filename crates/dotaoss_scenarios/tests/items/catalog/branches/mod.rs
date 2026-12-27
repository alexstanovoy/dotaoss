//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Iron Branch (`item_branches`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, Fixed, HeroId, ItemId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn branches_all_stats_stacking_and_universal_hero_scaling() {
    // Iron Branch (`item_branches`, cost 55): +1 all stats per copy (+20 HP, +12 mana, +1/6 armor).
    // Lion L1 (INT): STR 18, AGI 18, INT 19 -> HP 200+360=560, Mana 75+228=303, Armor 3.0, Avg dmg 51 (48..54).
    // +1 Branch: HP 580, Mana 315, Armor 19/6 (3.167), Avg dmg 52.
    // +2 Branches: HP 600, Mana 327, Armor 20/6 (3.333), Avg dmg 53.
    // Wisp L1 (Universal): STR 19, AGI 14, INT 21 -> HP 200+380=580, Mana 75+252=327.
    // +2 Branches: HP 620 (+40), Mana 351 (+24).
    let (mut s, [lion, wisp]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::WISP).level(1).east(600),
    ])
    .passive()
    .build();

    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).armor.assert_eq(fx(3));
    s.observe(lion).attack_damage.assert_eq(51);
    s.observe(wisp).max_hp.assert_eq(580);
    s.observe(wisp).max_mana.assert_eq(327);

    s.hero(lion).item("item_branches");
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(580);
    s.observe(lion).max_mana.assert_eq(315);
    s.observe(lion).armor.assert_in(Interval::data(
        "Lion L1 + 1 Iron Branch armor = 19/6 = 3.167",
        Fixed::from_ratio(315, 100)..=Fixed::from_ratio(318, 100),
    ));
    s.observe(lion).attack_damage.assert_eq(52);

    s.hero(lion).item("item_branches");
    s.hero(wisp).item("item_branches").item("item_branches");
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(600);
    s.observe(lion).max_mana.assert_eq(327);
    s.observe(lion).armor.assert_in(Interval::data(
        "Lion L1 + 2 Iron Branches armor = 20/6 = 3.333",
        Fixed::from_ratio(332, 100)..=Fixed::from_ratio(335, 100),
    ));
    s.observe(lion).attack_damage.assert_eq(53);
    s.observe(wisp).max_hp.assert_eq(620);
    s.observe(wisp).max_mana.assert_eq(351);
}

#[test]
fn branches_plant_tree_range_walk_in_aether_lens_and_consumption() {
    // Iron Branch active (`DOTA_ABILITY_BEHAVIOR_POINT`, cast_range 400, cast_point 0, CD 0):
    // Plants a tree and consumes one branch, removing its +1 all stats immediately.
    // Within 400u plants in place; beyond 400u walks into range; Aether Lens (+200 cast range -> 600u)
    // plants at 550u without walking.
    let (mut s, [lion, caster_lens]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_branches")
            .item("item_branches"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(900)
            .item("item_aether_lens")
            .item("item_branches"),
    ])
    .passive()
    .build();

    s.observe(lion).max_hp.assert_eq(600);

    // 1. Within 400u (300u east): plants immediately without moving, consumes 1 of 2 branches.
    s.hero(lion).use_item_on("item_branches", arena_east(300));
    s.advance(200.ms());
    s.observe(lion).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "planted within 400u cast range without walking",
            fx(0)..=fx(1),
        ),
    );
    s.observe(lion).item("item_branches").has.assert_true();
    s.observe(lion).max_hp.assert_eq(580);

    // 2. Beyond 400u (550u east): hero walks into 400u range then plants last branch.
    s.hero(lion)
        .use_item_on("item_branches", arena_east(550))
        .until_cast();
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(100));
    s.observe(lion).item("item_branches").has.assert_false();
    s.observe(lion).max_hp.assert_eq(560);

    // 3. With Aether Lens (+200 cast range -> 600u): planting 550u away needs zero movement.
    let lens_origin = arena_east(900);
    s.observe(caster_lens).max_hp.assert_eq(580);
    s.hero(caster_lens)
        .use_item_on("item_branches", arena_east(1450))
        .until_cast();
    s.observe(caster_lens).pos.assert_within(
        lens_origin,
        Interval::data(
            "Aether Lens 600u plant cast range without walking",
            fx(0)..=fx(1),
        ),
    );
    s.observe(caster_lens)
        .item("item_branches")
        .has
        .assert_false();
    s.observe(caster_lens).max_hp.assert_eq(560);
}

#[test]
fn branches_silence_root_break_vs_mute_and_magic_stick_non_trigger() {
    // Iron Branch active is an item: Silenced, Rooted (no ROOT_DISABLES), and Broken heroes can
    // all plant it; Break & Mute never suppress passive +1 all stats; planting an item never
    // grants Magic Stick charges; Muted hero cannot plant (rejection asserted last).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_branches"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(250)
            .item(ItemId::MAGIC_STICK),
    ])
    .passive()
    .build();

    // Silenced -> can still plant.
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(lion)
        .use_item_on("item_branches", arena_offset(150, 128))
        .until_cast();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(foe)
        .item(ItemId::MAGIC_STICK)
        .charges
        .assert_eq(0);

    // Rooted -> can still plant (distinct clear spot).
    s.hero(lion).item("item_branches").root_self(2.s());
    s.hero(lion)
        .use_item_on("item_branches", arena_offset(150, -128))
        .until_cast();
    s.observe(lion).max_hp.assert_eq(560);

    // Broken -> keeps passive stats and can plant.
    s.hero(lion).item("item_branches").break_passives(2.s());
    s.observe(lion).max_hp.assert_eq(580);
    s.hero(lion)
        .use_item_on("item_branches", arena_offset(-150, 0))
        .until_cast();
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(foe)
        .item(ItemId::MAGIC_STICK)
        .charges
        .assert_eq(0);

    // Muted -> keeps passive +1 all stats, but active plant is refused.
    s.hero(lion).item("item_branches").mute(2.s());
    s.observe(lion).max_hp.assert_eq(580);
    s.hero(lion)
        .try_use_item_on("item_branches", arena_offset(-150, 128))
        .expect_any_rejected();
    s.observe(lion).item("item_branches").has.assert_true();
}

#[test]
fn branches_backpack_drop_and_manta_illusion_inheritance() {
    // Backpack swap immediately removes +1 all stats; after sitting >5s in backpack, returning to
    // active slot outside shop applies the 6s mute CD before restoring stats; dropping adjacent
    // removes stats; Manta illusions inherit +1 all stats from Iron Branches.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_branches"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.observe(lion).max_hp.assert_eq(580);

    // Backpack -> immediate loss. Sit 6s in backpack, then unbackpack -> 6s mute CD.
    s.hero(lion).backpack("item_branches", 0);
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(560);
    s.advance(6.s());

    s.hero(lion).unbackpack("item_branches", 0);
    s.advance(3.s());
    s.observe(lion).max_hp.assert_eq(560);
    s.advance(3.5.s());
    s.observe(lion).max_hp.assert_eq(580);

    // Drop adjacent -> loses stats.
    s.hero(lion).drop_item("item_branches", arena_east(40));
    s.advance(500.ms());
    s.observe(lion).item("item_branches").has.assert_false();
    s.observe(lion).max_hp.assert_eq(560);

    // Manta illusion inherits +3 all stats from 3 Iron Branches:
    // Lion L1 (STR 18, AGI 18, INT 19) + Manta (+10 STR, +26 AGI, +10 INT) + 3 Branches (+3 all):
    // STR 31 -> HP 200+620 = 820; INT 32 -> Mana 75+384 = 459; AGI 47 -> Armor 47/6 = 7.833.
    s.hero(lion)
        .item("item_manta")
        .item("item_branches")
        .item("item_branches")
        .item("item_branches");
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(820);
    s.observe(lion).max_mana.assert_eq(459);

    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(820);
    s.observe(ill).max_mana.assert_eq(459);
    s.observe(ill).armor.assert_in(Interval::data(
        "Manta illusion inherits +3 AGI armor (47/6 = 7.833)",
        Fixed::from_ratio(781, 100)..=Fixed::from_ratio(786, 100),
    ));
}
