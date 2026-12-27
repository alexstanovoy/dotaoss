//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Roshan's Banner (`item_roshans_banner`).
//!
//! Covers: planting within 1200 cast range, aura fortifying allied lane creeps inside 600 radius
//! (complete damage immunity to enemy hits!) while leaving out-of-range allied creeps, enemy creeps,
//! and allied heroes unaffected, usable directly from backpack (`ItemCanBeUsedWithoutInventory`),
//! full shareability to ally, Mute blocks planting while Silence allows it, Tempest Double does
//! not clone it, and non-VScript unpurchasable/unsellable/fragile-pip-health checks.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, DamageKind, HeroId, ItemSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, offset};

#[test]
fn roshans_banner_fortifies_allied_lane_creeps_inside_600_radius_only() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_roshans_banner"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    let banner_spot = arena_east(300);
    // Allied creep inside 600 radius (at +450, dist 150), allied creep outside 600 radius
    // (at +1050, dist 750), enemy creep inside 600 radius (at +350, dist 50).
    let creep_in = s.spawn_demo_melee_creep(lina, Team::Radiant, arena_east(450));
    let creep_out = s.spawn_demo_melee_creep(lina, Team::Radiant, arena_east(1050));
    let enemy_creep = s.spawn_demo_melee_creep(lina, Team::Dire, arena_east(350));
    s.advance(100.ms());

    // Plant Roshan's Banner at banner_spot.
    s.hero(lina)
        .use_item_on("item_roshans_banner", banner_spot)
        .until_cast();
    s.advance(200.ms());
    s.observe(lina)
        .item("item_roshans_banner")
        .has
        .assert_false();

    // Allied creep inside 600 radius takes 0 damage from enemy hits (fortified);
    // out-of-range allied creep, enemy creep, and allied hero all take full 100 Pure damage.
    let mark = s.checkpoint();
    s.hero(foe).hit(creep_in, 100, DamageKind::Pure);
    s.hero(foe).hit(creep_out, 100, DamageKind::Pure);
    s.hero(lina).hit(enemy_creep, 100, DamageKind::Pure);
    s.hero(foe).hit(lina, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(mark, creep_in).assert_eq(0);
    s.observe_damage_since(mark, creep_out).assert_eq(100);
    s.observe_damage_since(mark, enemy_creep).assert_eq(100);
    s.observe_damage_since(mark, lina).assert_eq(100);
}

#[test]
fn roshans_banner_usable_from_backpack_and_fully_shareable() {
    let (mut s, [sniper, lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_roshans_banner"),
        Seat::rad(HeroId::LINA).offset(0, 120),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(lina, Team::Radiant, arena_east(250));
    s.advance(100.ms());

    // Give Roshan's Banner to ally Lina (fully shareable).
    s.hero(sniper).put_item("item_roshans_banner", lina);
    s.advance(600.ms());
    s.observe(sniper)
        .item("item_roshans_banner")
        .has
        .assert_false();
    s.observe(lina)
        .item("item_roshans_banner")
        .has
        .assert_true();

    // Move Roshan's Banner to Lina's backpack (slot 6) and plant directly from backpack:
    // ItemCanBeUsedWithoutInventory permits use directly from backpack!
    s.hero(lina)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(200.ms());
    s.hero(lina)
        .use_item_on("item_roshans_banner", arena_east(200))
        .until_cast();
    s.advance(200.ms());
    s.observe(lina)
        .item("item_roshans_banner")
        .has
        .assert_false();

    // Creep inside Banner aura takes 0 damage from enemy Pure 100 hit.
    let mark = s.checkpoint();
    s.hero(foe).hit(creep, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(mark, creep).assert_eq(0);
}

#[test]
fn roshans_banner_silence_allowed_mute_blocked() {
    let (mut s, [lina_sil, lina_mut, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_roshans_banner"),
        Seat::rad(HeroId::LINA)
            .offset(0, 150)
            .item("item_roshans_banner"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    s.hero(lina_sil)
        .control(lina_sil, ControlKind::Silence, 3.s());
    s.hero(lina_mut).mute(3.s());
    s.advance(100.ms());

    // Silenced hero can plant Roshan's Banner.
    s.hero(lina_sil)
        .use_item_on("item_roshans_banner", arena_east(200))
        .until_cast();
    s.advance(100.ms());
    s.observe(lina_sil)
        .item("item_roshans_banner")
        .has
        .assert_false();

    // Muted hero cannot plant Roshan's Banner (keep reject last).
    s.hero(lina_mut)
        .try_use_item_on("item_roshans_banner", offset(ARENA_WEST, 200, 150))
        .expect_any_rejected();
    s.observe(lina_mut)
        .item("item_roshans_banner")
        .has
        .assert_true();
}

#[test]
fn roshans_banner_is_not_cloned_onto_tempest_double() {
    let (mut s, [arc, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_quarterstaff")
            .item("item_roshans_banner"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    s.advance(200.ms());
    let dbl = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    // Control: the double clones an ordinary item (Quarterstaff) but not Roshan's Banner.
    s.observe(dbl).item("item_quarterstaff").has.assert_true();
    s.observe(dbl)
        .item("item_roshans_banner")
        .has
        .assert_false();
}

#[test]
fn roshans_banner_fortifies_allied_ranged_and_siege_creeps() {
    use dotaoss_proto::{CreepTier, UnitKind};

    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_roshans_banner"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    let ranged = s.spawn_demo_lane_creep(
        lina,
        Team::Radiant,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        offset(ARENA_WEST, 250, 0),
    );
    let siege = s.spawn_demo_lane_creep(
        lina,
        Team::Radiant,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        offset(ARENA_WEST, 250, 120),
    );
    s.unit(ranged).hold();
    s.unit(siege).hold();
    s.hero(lina)
        .use_item_on("item_roshans_banner", offset(ARENA_WEST, 200, 0))
        .until_cast();
    s.advance(400.ms());

    // Both ranged and siege allied lane creeps inside 600u radius are fortified (0 damage).
    let m1 = s.checkpoint();
    s.hit(foe, ranged, 100, DamageKind::Pure);
    s.observe_damage_since(m1, ranged).assert_eq(0);

    let m2 = s.checkpoint();
    s.hit(foe, siege, 100, DamageKind::Pure);
    s.observe_damage_since(m2, siege).assert_eq(0);
}

#[test]
fn roshans_banner_fortifies_siege_creeps_and_leaves_dominated_neutrals_unfortified() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_roshans_banner")
            .item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::EARTHSHAKER).east(900),
    ])
    .passive()
    .build();

    let siege = s.spawn_demo_lane_creep(
        lina,
        Team::Radiant,
        dotaoss_proto::UnitKind::CreepSiege,
        dotaoss_proto::CreepTier::Normal,
        arena_east(350),
    );
    let troll =
        s.spawn_demo_neutral_at(lina, dotaoss_core::NeutralKind::DarkTroll, arena_east(250));
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_helm_of_the_dominator", troll)
        .until_cast();
    s.advance(100.ms());

    s.hero(lina)
        .use_item_on("item_roshans_banner", arena_east(300))
        .until_cast();
    s.advance(200.ms());

    // Allied siege creep inside 600u Banner aura is fortified (takes 0 damage), while dominated
    // neutral creep is NOT a lane creep and takes full 100 Pure damage.
    let mark = s.checkpoint();
    s.hero(foe).hit(siege, 100, DamageKind::Pure);
    s.hero(foe).hit(troll, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(mark, siege).assert_eq(0);
    s.observe_damage_since(mark, troll).assert_eq(100);
}
