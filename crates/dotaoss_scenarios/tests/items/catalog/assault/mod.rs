//! Comprehensive parity scenarios for Assault Cuirass (`item_assault` + `item_recipe_assault`,
//! Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 5125 (`item_buckler` 425 + `item_hyperstone` 2000 + `item_platemail`
//! 1400 + `item_recipe_assault` 1300). Carried `+10` armor, `+30` attack speed.
//! Allied aura (`1200` radius, `affected_by_aoe_increase`): `+5` armor, `+30` attack speed.
//! Enemy aura (`1200` radius, `affected_by_aoe_increase`, pierces debuff immunity): `-5` armor.
//!
//! Note: `dotaoss_core` currently names `EffectId::ASSAULT_POSITIVE_ARMOR` as
//! `"modifier_item_assault_positive_armor"`, whereas live Dota 7029 uses
//! `"modifier_item_assault_positive"`, so oracle tests verify the ally aura via exact armor &
//! attack cadence rather than `has_effect(Ef::ASSAULT_POSITIVE_ARMOR)`.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn assault_cuirass_carrier_stats_ally_aura_and_enemy_minus_armor_amplifies_damage() {
    let (mut s, [carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_assault")
            .east(-120)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(140)
            .item("item_heart")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Carrier Lion: base 3 + 10 carried + 5 aura = 18 armor.
    // Ally Sven: base 3 + 5 aura = 8 armor.
    // Enemy Lion: base 3 - 5 aura = -2 armor, has Ef::ASSAULT_NEGATIVE_ARMOR.
    s.observe(carrier).armor.assert_eq(fx(18));
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));
    s.observe(foe)
        .has_effect(Ef::ASSAULT_NEGATIVE_ARMOR)
        .assert_true();
    s.observe(ally)
        .has_effect(Ef::ASSAULT_NEGATIVE_ARMOR)
        .assert_false();

    // Ally Sven (AS = 128 + 30 aura = 158 -> period 1.9/1.58 = 1.2025 s; dmg 64..=67) attacks
    // enemy Lion (-2 armor -> mult = 1 - (-0.12)/1.12 = 1.10714 -> 70..=75 per hit).
    // Over 5.2 s from first hit: hits at 0, 1.20, 2.41, 3.61, 4.81 s -> 5 hits (6th at 6.01 s).
    // 5 * (70..=75) = 350..=375.
    let m = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.advance(5.2.s());
    s.hero(ally).stop();
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "5 hits (+30 aura AS, period 1.20 s) of L1 Sven 64..=67 vs -2 armor (70..=75 per hit)",
            350..=375,
        ));
}

#[test]
fn assault_cuirass_auto_combines_with_paid_recipe_and_recipe_alone_is_inert() {
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(500)])
            .passive()
            .build();

    s.hero(lion).item("item_recipe_assault");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_assault")
        .has
        .assert_true();
    s.observe(lion).armor.assert_eq(fx(3));

    // Adding Buckler + Hyperstone + Platemail auto-combines with the recipe; wait past Buckler 0.5 s linger.
    s.hero(lion)
        .item("item_buckler")
        .item("item_hyperstone")
        .item("item_platemail");
    s.advance(0.7.s());
    s.observe(lion).item("item_assault").has.assert_true();
    s.observe(lion)
        .item("item_recipe_assault")
        .has
        .assert_false();
    s.observe(lion).item("item_buckler").has.assert_false();
    s.observe(lion).item("item_hyperstone").has.assert_false();
    s.observe(lion).item("item_platemail").has.assert_false();
    s.observe(lion).armor.assert_eq(fx(18));
}

#[test]
#[ignore = "pv3 RED: after combining Buckler + Hyperstone + Platemail + Recipe into Assault Cuirass, live Dota 7029 lets Buckler's +1 armor aura linger 0.5 s alongside AC (armor=19 at 0.1 s, dropping to 18 at 0.7 s), while dotaoss strips Buckler's aura immediately (armor=18 at 0.1 s)"]
fn assault_cuirass_buckler_component_aura_lingers_briefly_after_assembly() {
    let (mut s, [lion, _]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::SVEN).east(500)])
            .passive()
            .build();

    s.hero(lion)
        .item("item_buckler")
        .item("item_hyperstone")
        .item("item_platemail");
    s.advance(100.ms());
    // Control: Lion (3) + Buckler (2 carried + 1 aura = 3) + Platemail (10) = 16 armor before recipe.
    s.observe(lion).item("item_buckler").has.assert_true();
    s.observe(lion).armor.assert_eq(fx(16));

    s.hero(lion).item("item_recipe_assault");
    s.advance(100.ms());
    s.observe(lion).item("item_assault").has.assert_true();
    // Lion 3 + AC 10 carried + 5 aura + Buckler's lingering +1 aura.
    s.observe(lion).armor.assert_eq(fx(19));
    s.advance(300.ms());
    s.observe(lion).armor.assert_eq(fx(19));
    // Control: once the 0.5 s linger ends both engines read 3 + 10 + 5 = 18.
    s.advance(300.ms());
    s.observe(lion).armor.assert_eq(fx(18));
}

#[test]
fn assault_cuirass_recipe_alone_cannot_be_activated() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_recipe_assault"),
        Seat::dire(HeroId::SVEN).east(500),
    ])
    .passive()
    .build();

    s.observe(lion)
        .item("item_recipe_assault")
        .has
        .assert_true();
    s.observe(lion).armor.assert_eq(fx(3));
    s.hero(lion)
        .try_use_item("item_recipe_assault")
        .expect_any_rejected();
}

#[test]
fn assault_cuirass_aura_radius_1200_and_linger() {
    // Carrier at -300 -> 1180 u = +880, 1250 u = +950, 1330 u = +1030 (all inside [-350, +1550]).
    let (mut s, [_carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).east(-300).item("item_assault"),
        Seat::rad(HeroId::SVEN).east(880),
        Seat::dire(HeroId::LION).east(800),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));
    s.observe(foe)
        .has_effect(Ef::ASSAULT_NEGATIVE_ARMOR)
        .assert_true();

    // Clearly outside 1200 + 24 hull (1250 u / 1330 u): lingers 0.5 s, expires by 0.8 s.
    s.hero(ally).at(arena_east(950));
    s.hero(foe).at(arena_east(1030));
    s.advance(0.2.s());
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));
    s.advance(0.6.s());
    s.observe(ally).armor.assert_eq(fx(3));
    s.observe(foe).armor.assert_eq(fx(3));
    s.observe(foe)
        .has_effect(Ef::ASSAULT_NEGATIVE_ARMOR)
        .assert_false();
}

#[test]
fn assault_cuirass_aura_radius_widened_by_shivas_guard_aoe_bonus() {
    // Shiva's Guard (+60 AoE bonus) widens Assault Cuirass aura from 1200 to 1260:
    // carrier at -300 -> ally at +950 (1250 u) and foe at +950 (moved sequentially) receive aura;
    // at +1080 (1380 u > 1260 + 24 hull) aura drops after 0.5 s linger.
    let (mut s, [_carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(-300)
            .item("item_shivas_guard")
            .item("item_assault"),
        Seat::rad(HeroId::SVEN).east(950),
        Seat::dire(HeroId::LION).east(1050),
    ])
    .passive()
    .build();
    s.advance(0.8.s());
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(3));

    // Move ally out first (1380 u = +1080), then move foe into 1250 u (+950) — zero collision.
    s.hero(ally).at(arena_east(1150));
    s.hero(foe).at(arena_east(950));
    s.advance(0.8.s());
    s.observe(ally).armor.assert_eq(fx(3));
    s.observe(foe).armor.assert_eq(fx(-2));
}

#[test]
#[ignore = "pv3 RED: Assault Cuirass aura radius includes target 24 u hull bound on live Dota 7029 (ally at 1220 u keeps armor=8, foe at 1220 u keeps armor=-2), while dotaoss omits target hull bound for item auras (both drop to armor=3)"]
fn assault_cuirass_aura_radius_includes_target_hull_bound_at_1220u() {
    let (mut s, [_carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).east(-300).item("item_assault"),
        Seat::rad(HeroId::SVEN).east(880),
        Seat::dire(HeroId::LION).east(800),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: inside 1180 u both have auras; outside 1260 u / 1340 u both lose them.
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));
    s.hero(ally).at(arena_east(960));
    s.hero(foe).at(arena_east(1040));
    s.advance(0.8.s());
    s.observe(ally).armor.assert_eq(fx(3));
    s.observe(foe).armor.assert_eq(fx(3));

    // Control at the boundary: 1228 u (+928) lies past 1200 + 24 hull in both engines.
    s.hero(ally).at(arena_east(928));
    s.advance(0.8.s());
    s.observe(ally).armor.assert_eq(fx(3));
    // At 1220 u (+920 from -300; 1220 - 24 hull = 1196 <= 1200), live Dota 7029 applies both auras.
    s.hero(ally).at(arena_east(920));
    s.advance(0.8.s());
    s.observe(ally).armor.assert_eq(fx(8));
    s.hero(ally).at(arena_east(1120));
    s.hero(foe).at(arena_east(920));
    s.advance(0.8.s());
    s.observe(foe).armor.assert_eq(fx(-2));
    s.observe(foe)
        .has_effect(Ef::ASSAULT_NEGATIVE_ARMOR)
        .assert_true();
}

#[test]
fn assault_cuirass_negative_aura_pierces_bkb_and_affects_lane_creeps() {
    let (mut s, [_carrier, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_assault"),
        Seat::dire(HeroId::LION)
            .east(300)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    let ally_creep = s.spawn_demo_melee_creep(_carrier, Team::Radiant, arena_east(150));
    let enemy_creep = s.spawn_demo_melee_creep(_carrier, Team::Dire, arena_east(-150));
    s.advance(100.ms());

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(0.7.s());
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe).armor.assert_eq(fx(-2));
    s.observe(foe)
        .has_effect(Ef::ASSAULT_NEGATIVE_ARMOR)
        .assert_true();

    s.observe(ally_creep).armor.assert_eq(fx(7));
    s.observe(enemy_creep).armor.assert_eq(fx(-3));
}

#[test]
fn assault_cuirass_non_stacking_supersedes_buckler_and_stacks_with_vladmir() {
    let (mut s, [_c1, _c2, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_assault"),
        Seat::rad(HeroId::LION)
            .east(-100)
            .item("item_assault")
            .item("item_buckler")
            .item("item_vladmir"),
        Seat::rad(HeroId::SVEN).east(150),
        Seat::dire(HeroId::LION).east(300),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 2x AC does NOT double +5/-5; AC supersedes Buckler (+1), stacks with Vladmir's (+1 aura).
    // Ally Sven: 3 base + 5 AC + 1 Vladmir = 9 armor. Enemy Lion: 3 - 5 = -2 armor.
    s.observe(ally).armor.assert_eq(fx(9));
    s.observe(foe).armor.assert_eq(fx(-2));
}

#[test]
fn assault_cuirass_backpack_drop_break_mute_invulnerable_and_manta_illusions() {
    let (mut s, [carrier, ally, foe, naga]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .east(-200)
            .item("item_assault")
            .item(ItemId::MANTA),
        Seat::rad(HeroId::SVEN).east(-100),
        Seat::dire(HeroId::LION),
        Seat::dire(HeroId::NAGA_SIREN)
            .east(100)
            .level(6)
            .skills(&[(Ab::SONG_OF_THE_SIREN, 1)]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Carrier Lion + Manta (+26 AGI = 44/6) + 10 carried + 5 aura = 134/6 (= 22.3333).
    // Ally Sven: 3 + 5 = 8; enemy Lion: 3 - 5 = -2.
    s.observe(carrier)
        .armor
        .assert_ratio(134, 6, "Lion + Manta + AC armor 44/6 + 15");
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));

    // Song of the Siren makes carrier & ally invulnerable: carrier still keeps its +5 ally aura.
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.advance(1.0.s());
    s.observe(carrier).invulnerable.assert_true();
    s.observe(carrier)
        .armor
        .assert_ratio(134, 6, "AC carrier keeps +5 aura while invulnerable");
    s.observe(ally).armor.assert_eq(fx(8));
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN_CANCEL).until_cast();
    s.wait_status_end(carrier, StatusFlags::INVULNERABLE);

    // Manta illusion emits both ally (+5) and enemy (-5) auras when real carrier parks at 1500 u,
    // while illusions themselves ignore bonus armor (both carried +10 and aura +5 -> 44/6 AGI only).
    s.hero(carrier).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let illu0 = s.illusion(carrier, 0);
    let illu1 = s.illusion(carrier, 1);
    s.hero(carrier).at(arena_east(1500));
    s.advance(0.8.s());
    s.observe(illu0)
        .armor
        .assert_ratio(44, 6, "Manta illusion 44/6 AGI only (no bonus AC armor)");
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));

    // Destroy illusions so only carrier's own AC aura affects ally & foe, then return carrier.
    s.hero(carrier).destroy(illu0).destroy(illu1);
    s.hero(carrier).at(arena_east(-200));
    s.advance(0.2.s());
    s.hero(carrier).break_passives(2.s()).mute(2.s());
    s.advance(0.7.s());
    s.observe(carrier).broken.assert_true();
    s.observe(carrier).muted.assert_true();
    s.observe(carrier)
        .armor
        .assert_ratio(134, 6, "Break + Mute do not disable AC");
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));
    s.advance(1.5.s());

    // Backpack (wait 6 s past grace) -> both auras expire.
    s.hero(carrier).backpack("item_assault", 0);
    s.advance(6.s());
    s.observe(ally).armor.assert_eq(fx(3));
    s.observe(foe).armor.assert_eq(fx(3));

    // Unbackpack (6 s mute -> wait 6.5 s), then drop -> both auras expire.
    s.hero(carrier).unbackpack("item_assault", 0);
    s.advance(6.5.s());
    s.observe(ally).armor.assert_eq(fx(8));
    s.hero(carrier).drop_item("item_assault", arena_east(-170));
    s.advance(0.8.s());
    s.observe(carrier).item("item_assault").has.assert_false();
    s.observe(ally).armor.assert_eq(fx(3));
    s.observe(foe).armor.assert_eq(fx(3));
}

#[test]
fn assault_cuirass_supersedes_buckler_from_a_separate_carrier() {
    let (mut s, [_ac, _buckler, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_assault"),
        Seat::rad(HeroId::LION).east(-100).item("item_buckler"),
        Seat::rad(HeroId::SVEN).east(150),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Sven 3 base + 5 AC aura: a second carrier's Buckler (+1) does not stack on top.
    s.observe(ally).armor.assert_eq(fx(8));
}

#[test]
fn assault_cuirass_auras_linger_half_a_second_after_drop() {
    let (mut s, [carrier, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).east(-200).item("item_assault"),
        Seat::rad(HeroId::SVEN).east(-100),
        Seat::dire(HeroId::LION).east(100),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Control: both auras on before the drop.
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));

    s.hero(carrier).drop_item("item_assault", arena_east(-170));
    s.advance(200.ms());
    // The item left the bag, yet both auras linger 0.5 s: 0.2 s and 0.4 s reads keep +5 / -5.
    s.observe(carrier).item("item_assault").has.assert_false();
    s.observe(ally).armor.assert_eq(fx(8));
    s.observe(foe).armor.assert_eq(fx(-2));
    s.advance(200.ms());
    s.observe(ally).armor.assert_eq(fx(8));
    s.advance(600.ms());
    s.observe(ally).armor.assert_eq(fx(3));
    s.observe(foe).armor.assert_eq(fx(3));
}
