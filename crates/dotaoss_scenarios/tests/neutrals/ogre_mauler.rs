//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Ogre Bruiser / Ogre Mauler
//! (`npc_dota_neutral_ogre_mauler`) and Ogre Smash! (`ogre_bruiser_ogre_smash`).

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Base stats (`800` HP, `1` armor, `270` MS, `22..24` avg `23` dmg), dominated `1.4s` player
/// cast point (`player_cast_point = 1.4` vs wild `2.8`), `damage_pct = 8%` scaling off target's
/// **current** HP (`200 + 8% * current_hp`), `2.4s` hero stun duration, strong-dispellable,
/// and BKB interaction (60% MR magical damage, stun blocked).
#[test]
fn ogre_mauler_base_stats_dominated_smash_current_hp_scaling_stun_and_bkb() {
    let (mut s, [rad, low_foe, high_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .at(arena_east(360))
            .items(["item_vitality_booster"; 5]),
        Seat::dire(HeroId::AXE)
            .level(1)
            .at(arena_offset(360, 80))
            .items(["item_vitality_booster"; 5]),
        Seat::dire(HeroId::AXE)
            .level(1)
            .at(arena_offset(360, -80))
            .items([
                "item_black_king_bar",
                "item_vitality_booster",
                "item_vitality_booster",
                "item_vitality_booster",
                "item_vitality_booster",
            ]),
    ])
    .passive()
    .build();

    // 1. Exact build 7029 base stats on freshly spawned Ogre Mauler (before Dominator HP/MS floor).
    let wild_ogre = s.spawn_demo_neutral_at(rad, NeutralKind::OgreMauler, arena_offset(180, 220));
    s.unit(wild_ogre).hold();
    s.advance(100.ms());
    s.observe(wild_ogre).max_hp.assert_eq(800);
    s.observe(wild_ogre).armor.assert_eq(Fixed::from_int(1));
    s.observe(wild_ogre)
        .move_speed
        .assert_eq(Fixed::from_int(270));
    s.observe(wild_ogre).attack_damage.assert_eq(23);
    s.hero(rad).destroy(wild_ogre);

    // 2. Spawn Ogre Mauler 160u east, let it settle, then dominate with pre-equipped Dominator.
    let ogre = s.spawn_demo_neutral_at(rad, NeutralKind::OgreMauler, arena_east(160));
    s.unit(ogre).hold();
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", ogre)
        .until_cast();
    s.unit(ogre).hold();
    s.advance(100.ms());

    // Prepare identical-max-HP Axe targets at 500 HP vs 1500 HP + BKB Axe at 1500 HP.
    // L1 Axe (18 INT -> 26.8% MR -> ~0.732 mult):
    //   low_foe (500 cur HP):  raw = 200 + 8%*500  = 240 -> ~176 dmg!
    //   high_foe (1500 cur HP): raw = 200 + 8%*1500 = 320 -> ~234 dmg!
    //   bkb_foe (1500 cur HP, BKB 60% MR): raw = 320 * 0.732 * 0.4 = ~94 dmg, NOT stunned!
    s.hero(low_foe).set_vitals(Some(500), None);
    s.hero(high_foe).set_vitals(Some(1500), None);
    s.hero(bkb_foe).set_vitals(Some(1500), None);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(ogre)
        .cast_on(NeutralAbility::OgreSmash.id(), arena_east(360));
    // Wait past full 2.8s cast point check separately; here verify at +2.0s for dominated 1.4s cp!
    s.advance(2.0.s());
    s.observe(ogre)
        .ability(NeutralAbility::OgreSmash.id())
        .cooldown
        .assert_in(Interval::data(
            "Ogre Smash 12s CD after 1.4s player cast point",
            10.5.s()..=12.05.s(),
        ));
    s.observe_damage_since(m, low_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_in(Interval::data(
            "Ogre Smash on 500 cur HP Axe (240 * 0.732 = ~176)",
            168..=184,
        ));
    s.observe_damage_since(m, high_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_in(Interval::data(
            "Ogre Smash on 1500 cur HP Axe (320 * 0.732 = ~234)",
            225..=244,
        ));
    s.observe_damage_since(m, bkb_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_in(Interval::data(
            "Ogre Smash on BKB 1500 HP Axe (60% MR -> ~94)",
            86..=102,
        ));
    s.observe(low_foe).stunned.assert_true();
    s.observe(high_foe).stunned.assert_true();
    s.observe(bkb_foe).stunned.assert_false();

    // Strong dispel clears Ogre Smash stun on low_foe; natural 2.4s duration holds on high_foe!
    s.dispel(low_foe, true, false);
    s.observe(low_foe).stunned.assert_false();
    s.advance(1.5.s());
    s.observe(high_foe).stunned.assert_true();
    s.advance(900.ms());
    s.observe(high_foe).stunned.assert_false();
}

/// Ogre Smash lands `200u` ahead of the caster toward the aimed point (NOT at a distant aimed
/// point), stuns lane creeps, and Gleipnir widens its `200u` radius to `275u`.
#[test]
fn ogre_mauler_doom_devour_smash_offset_gleipnir_and_creep_stun() {
    let (mut s, [doom, near_foe, far_foe, rim_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .at(ARENA_WEST),
        Seat::dire(HeroId::AXE)
            .level(1)
            .at(arena_east(200))
            .items(["item_vitality_booster"; 3]),
        Seat::dire(HeroId::AXE)
            .level(1)
            .at(arena_east(650))
            .items(["item_vitality_booster"; 3]),
        Seat::dire(HeroId::AXE)
            .level(1)
            .at(arena_offset(200, 260)) // outside base 200 (+24 hull = 224), inside Gleipnir 275 (+24 = 299)!
            .items(["item_vitality_booster"; 3]),
    ])
    .passive()
    .build();

    let food = s.spawn_demo_neutral_at(doom, NeutralKind::OgreMauler, arena_offset(0, 120));
    s.unit(food).hold();
    s.hero(doom).cast_on(Ab::DEVOUR, food).until_cast();
    s.advance(100.ms());

    // Aim 650u east: Smash strikes 200u ahead of Doom (hits near_foe at 200u and stuns melee
    // creep, misses far_foe at 650u and rim_foe at y=260).
    let creep = s.spawn_demo_melee_creep(near_foe, Team::Dire, arena_offset(200, -80));
    s.unit(creep).hold();
    let m1 = s.checkpoint();
    s.hero(doom)
        .cast_on(NeutralAbility::OgreSmash.id(), arena_east(650));
    s.advance(3.2.s());
    s.observe_damage_since(m1, near_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_in(Interval::data("Doom Ogre Smash hits 200u ahead", 180..=260));
    s.observe_damage_since(m1, far_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_eq(0);
    s.observe_damage_since(m1, rim_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_eq(0);
    s.observe(creep).stunned.assert_true();

    // With Gleipnir (+75 AoE -> 275u radius), rim_foe at (200, 260) IS hit and stunned!
    s.hero(doom).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(doom)
        .cast_on(NeutralAbility::OgreSmash.id(), arena_east(650));
    s.advance(3.2.s());
    s.observe_damage_since(m2, rim_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_in(Interval::data(
            "Gleipnir widens Ogre Smash to 275u radius",
            180..=260,
        ));
    s.observe(rim_foe).stunned.assert_true();
}

/// Live Dota 7029 (player-controlled hero): Doom casting Devoured `ogre_bruiser_ogre_smash` uses
/// the `1.4s` `player_cast_point` (not the neutral creep's `2.8s` `AbilityCastPoint`), so by
/// `+1.8s` it has already landed for `~230` damage on both live Dota 7029 and DotaOSS.
#[test]
fn ogre_mauler_doom_devour_smash_uses_1_4s_player_cast_point() {
    let (mut s, [doom, near_foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .at(ARENA_WEST),
        Seat::dire(HeroId::AXE)
            .level(1)
            .at(arena_east(200))
            .items(["item_vitality_booster"; 3]),
    ])
    .passive()
    .build();

    let food = s.spawn_demo_neutral_at(doom, NeutralKind::OgreMauler, arena_offset(0, 120));
    s.unit(food).hold();
    s.hero(doom).cast_on(Ab::DEVOUR, food).until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(doom)
        .cast_on(NeutralAbility::OgreSmash.id(), arena_east(200));

    // At +1.0s (before 1.4s player_cast_point): has not struck yet.
    s.advance(1.0.s());
    s.observe_damage_since(m, near_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_eq(0);

    // At +1.8s (past 1.4s player_cast_point): lands for ~230 damage in both engines.
    s.advance(800.ms());
    s.observe_damage_since(m, near_foe)
        .by_ability(NeutralAbility::OgreSmash.id())
        .assert_in(Interval::data("Doom Ogre Smash lands by +1.8s", 220..=240));
}

#[test]
#[ignore = "pv3 RED: the smash asks for the centre of whom it strikes"]
fn ogre_smash_strikes_a_hero_whose_edge_it_reaches() {
    let (mut s, [lion, near, far]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(20).offset(-500, 500),
        Seat::dire(HeroId::SVEN).east(250).items([ItemId::HEART; 2]),
        Seat::dire(HeroId::SVEN).east(415).items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    let mauler = s.dominate_neutral(lion, NeutralKind::OgreMauler, arena_east(0));
    s.unit(mauler).at(arena_east(0)).hold();
    s.hero(near).at(arena_east(250)).hold();
    s.hero(far).at(arena_east(415)).hold();
    s.advance(200.ms());
    let ordered = s.checkpoint();
    s.unit(mauler)
        .cast_on(NeutralAbility::OgreSmash.id(), arena_east(300))
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(ordered, near).assert_gt(0);
    // It strikes 200 around a spot 200 ahead: his centre is 15 past that, his edge is not.
    s.observe_damage_since(ordered, far).assert_gt(0);
}
