//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Sentry Ward (`item_ward_sentry`).
//!
//! Covers: 1050 true-sight radius revealing invisible enemy heroes inside (and NOT outside) the
//! radius verified via attack-move & targeted nuke, stackable charges + 1.0 s plant cooldown +
//! deletion at 0, giving a single Sentry Ward to an allied hero by casting on them, auto-combining
//! with Observer Ward into Ward Dispenser, Silence allowed vs Mute blocked, and non-VScript stock
//! (initial 3, max 8, 70 s restock, 50 g cost) and 0 ground vision in fog; Tempest Double does
//! not clone Sentry Wards.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

#[test]
fn ward_sentry_reveals_invisible_enemy_inside_1050_radius_and_not_outside() {
    // Radiant Sniper plants Sentry Ward at ARENA_WEST; Dire Linas turn invis via Shadow Blade.
    // - foe_in at 900 u east (< 1050 true sight): revealed! Sniper's Dagon lands on foe_in.
    // - foe_out at 1200 u east (> 1050 true sight): unrevealed! Attack-moving across foe_out deals 0 dmg.
    let (mut s, [sniper, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .item("item_ward_sentry")
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(900)
            .item("item_invis_sword")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(1200)
            .item("item_invis_sword")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Both enemies go invisible via Shadow Blade (fade time 0.3s).
    s.hero(foe_in).use_item("item_invis_sword").until_cast();
    s.hero(foe_out).use_item("item_invis_sword").until_cast();
    s.advance(600.ms());
    s.observe(foe_in).invisible.assert_true();
    s.observe(foe_out).invisible.assert_true();

    // Plant Sentry Ward at ARENA_WEST.
    s.hero(sniper)
        .use_item_on("item_ward_sentry", ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    s.observe(sniper)
        .item("item_ward_sentry")
        .has
        .assert_false();

    // Move Sniper within Dagon range of foe_in (at +500) -> Dagon hits revealed foe_in!
    s.hero(sniper).at(arena_east(500));
    s.advance(100.ms());
    let m_in = s.checkpoint();
    s.hero(sniper)
        .use_item_on(ItemId::DAGON, foe_in)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_in, foe_in)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data("L1 Dagon 400 vs 28.5% MR = 286", 285..=287));

    // Move Sniper right next to unrevealed foe_out (+1120) and attack-move over foe_out (+1250):
    // foe_out is outside 1050 true sight -> Sniper walks past without attacking (0 damage!).
    s.hero(sniper).at(arena_east(1120));
    s.advance(100.ms());
    let m_out = s.checkpoint();
    s.hero(sniper).attack(arena_east(1250));
    s.advance(1.5.s());
    s.observe_damage_since(m_out, foe_out).assert_eq(0);
}

#[test]
fn ward_sentry_stacks_charges_has_one_second_cd_and_shares_one_to_ally() {
    let (mut s, [sniper, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_ward_sentry"),
        Seat::rad(HeroId::LINA).offset(0, 120),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    // Grant 2 more Sentry Wards post-setup so VScript stacks all 3 cleanly into 3 charges.
    s.hero(sniper)
        .item("item_ward_sentry")
        .item("item_ward_sentry");
    s.advance(100.ms());
    s.observe(sniper).item("item_ward_sentry").has.assert_true();
    s.observe(sniper)
        .item("item_ward_sentry")
        .charges
        .assert_eq(3);

    // Plant 1st ward: charges drop 3 -> 2, enters 1.0s CD.
    s.hero(sniper)
        .use_item_on("item_ward_sentry", arena_east(150))
        .until_cast();
    s.advance(100.ms());
    s.observe(sniper)
        .item("item_ward_sentry")
        .charges
        .assert_eq(2);
    s.observe(sniper)
        .item("item_ward_sentry")
        .cooldown
        .assert_in(Interval::data("Sentry 1.0s CD after 0.1s", 0.7.s()..=1.s()));

    // Wait past 1.0s CD, cast Sentry Ward on allied Lina -> hands her 1 Sentry Ward!
    s.advance(1.1.s());
    s.hero(sniper).use_item_on("item_ward_sentry", ally);
    s.advance(300.ms());
    s.observe(sniper)
        .item("item_ward_sentry")
        .charges
        .assert_eq(1);
    s.observe(ally).item("item_ward_sentry").has.assert_true();
    s.observe(ally)
        .item("item_ward_sentry")
        .charges
        .assert_eq(1);

    // Ally plants their given Sentry Ward -> vanishes at 0 charges.
    s.hero(ally)
        .use_item_on("item_ward_sentry", offset(ARENA_WEST, 150, 120))
        .until_cast();
    s.advance(100.ms());
    s.observe(ally).item("item_ward_sentry").has.assert_false();
}

#[test]
fn ward_sentry_combines_with_observer_into_ward_dispenser() {
    let (mut s, [sniper, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_ward_sentry"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    s.observe(sniper).item("item_ward_sentry").has.assert_true();
    s.hero(sniper).item("item_ward_observer");
    s.advance(100.ms());
    s.observe(sniper)
        .item("item_ward_dispenser")
        .has
        .assert_true();
    s.observe(sniper)
        .item("item_ward_sentry")
        .has
        .assert_false();
}

#[test]
fn ward_sentry_allowed_while_silenced_blocked_while_muted() {
    let (mut s, [sniper_sil, sniper_mut, _foe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER).item("item_ward_sentry"),
        Seat::rad(HeroId::SNIPER)
            .offset(0, 150)
            .item("item_ward_sentry"),
        Seat::dire(HeroId::EARTHSHAKER).east(800),
    ])
    .passive()
    .build();

    s.hero(sniper_sil)
        .control(sniper_sil, ControlKind::Silence, 3.s());
    s.hero(sniper_mut).mute(3.s());
    s.advance(100.ms());

    s.hero(sniper_sil)
        .use_item_on("item_ward_sentry", arena_east(150))
        .until_cast();
    s.advance(100.ms());
    s.observe(sniper_sil)
        .item("item_ward_sentry")
        .has
        .assert_false();

    s.hero(sniper_mut)
        .try_use_item_on("item_ward_sentry", offset(ARENA_WEST, 150, 150))
        .expect_any_rejected();
    s.observe(sniper_mut)
        .item("item_ward_sentry")
        .has
        .assert_true();
}

#[test]
fn ward_sentry_is_not_cloned_onto_tempest_double() {
    let (mut s, [arc, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(6)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .item("item_quarterstaff")
            .item("item_ward_sentry"),
        Seat::dire(HeroId::EARTHSHAKER).east(600),
    ])
    .passive()
    .build();

    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(120))
        .until_cast();
    s.advance(200.ms());
    let dbl = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    // Control: the double clones an ordinary item (Quarterstaff) but not Sentry Wards.
    s.observe(dbl).item("item_quarterstaff").has.assert_true();
    s.observe(dbl).item("item_ward_sentry").has.assert_false();
}
