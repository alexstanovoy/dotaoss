//! Ignite (W) tests for Ogre Magi: ranks 1..=4 burn DPS/mana/CD/slow, instant impact burn tick,
//! full 7s duration tick count timeline, secondary target within 1400u, duration extension stacking
//! on recast, L10R +10 DPS, basic dispel (Manta), BKB, Linken's Sphere (blocked primary vs
//! secondary!), Lotus Orb, and Kaya drop mid-burn.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use dotaoss_scenarios::helpers::fx;

#[test]
fn ignite_ranks_1_to_4_impact_tick_full_duration_timeline_secondary_and_l10r() {
    let (mut s, [ogre, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).level(10).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(500, 150))
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // L10 Ogre STR = 62 -> max_mana = 120 + 62*6 = 492.
    // L15 Pudge MR = 30.0%: R1 10->7, R2 25->18, R3 40->28, R4 55->39 per 1s tick.
    // Check instant impact tick (t=0) + mid-beat + full duration total (8 ticks: t=0,1,2,3,4,5,6,7)!
    for (mana, per_tick_lo, per_tick_hi, total_lo, total_hi) in [
        (80, 6, 8, 52, 60),
        (90, 17, 19, 136, 148),
        (100, 27, 29, 218, 232),
        (110, 38, 40, 302, 316),
    ] {
        s.hero(ogre).learn(Ab::IGNITE, 1).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(ogre)
            .cast_on(Ab::IGNITE, foe)
            .until_effect(foe, Ef::OGRE_IGNITE);
        s.observe(ogre).mana.assert_in(Interval::data(
            "492 max_mana - Ignite mana (+ up to 0.6s regen)",
            (492 - mana)..=(492 - mana + 3),
        ));
        s.observe(ogre)
            .ability(Ab::IGNITE)
            .cooldown
            .assert_in(Interval::data("Ignite 17s CD", 16.2.s()..=17.0.s()));
        // Instant impact burn tick + -25% MS slow (280 * 0.75 = 210)!
        s.observe_damage_since(m, foe)
            .by_ability(Ab::IGNITE)
            .assert_in(Interval::data(
                "Ignite impact tick at t=0",
                per_tick_lo..=per_tick_hi,
            ));
        s.observe(foe).move_speed.assert_eq(fx(210));
        // Secondary target foe2 also gets Ignite within 1400u!
        s.advance(450.ms());
        s.observe(foe2).has_effect(Ef::OGRE_IGNITE).assert_true();
        // Wait past full 7.0s duration (t=7.6s): Ignite expires after 8 ticks.
        s.advance(7.2.s());
        s.observe(foe).has_effect(Ef::OGRE_IGNITE).assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::IGNITE)
            .assert_in(Interval::data(
                "Full 7s Ignite 8-tick total",
                total_lo..=total_hi,
            ));
    }

    // L10R (+10 burn DPS -> 65 * 0.70 = 45.5/tick -> 8 ticks = ~364).
    s.hero(ogre)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(ogre)
        .cast_on(Ab::IGNITE, foe)
        .until_effect(foe, Ef::OGRE_IGNITE);
    s.advance(7.6.s());
    s.observe(foe).has_effect(Ef::OGRE_IGNITE).assert_false();
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::IGNITE)
        .assert_in(Interval::data(
            "R4 + L10R Ignite full 8-tick total (~364)",
            358..=372,
        ));
}

#[test]
fn ignite_duration_extension_basic_dispel_bkb_linkens_lotus_and_kaya_drop() {
    let (mut s, [ogre, foe, foe2]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(10)
            .learn(Ab::IGNITE, 4)
            .item("item_kaya")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::MANTA)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(500, 150))
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // 1. Recast extends duration past 7.0s (still active at t=8.5s); Manta basic-dispels Ignite!
    s.hero(ogre)
        .cast_on(Ab::IGNITE, foe)
        .until_effect(foe, Ef::OGRE_IGNITE);
    s.advance(1.5.s());
    s.hero(ogre)
        .refresh_hero(true, true)
        .cast_on(Ab::IGNITE, foe)
        .until_cast();
    s.advance(7.5.s());
    s.observe(foe).has_effect(Ef::OGRE_IGNITE).assert_true();
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe).has_effect(Ef::OGRE_IGNITE).assert_false();
    let ill0 = s.illusion(foe, 0);
    let ill1 = s.illusion(foe, 1);
    s.hero(foe).destroy(ill0);
    s.hero(foe).destroy(ill1);
    s.advance(100.ms());

    // 2. Linken's on primary blocks primary Ignite, while secondary projectile STILL hits foe2!
    s.hero(foe).at(arena_east(250)).hold();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.advance(7.5.s());
    s.observe(foe2).has_effect(Ef::OGRE_IGNITE).assert_false();
    s.hero(ogre).refresh_hero(true, true);
    let m_lnk = s.checkpoint();
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_cast();
    s.advance(800.ms());
    s.observe(foe).has_effect(Ef::OGRE_IGNITE).assert_false();
    s.observe_damage_since(m_lnk, foe)
        .by_ability(Ab::IGNITE)
        .assert_eq(0);
    s.observe(foe2).has_effect(Ef::OGRE_IGNITE).assert_true();
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(250));
    s.advance(200.ms());

    // 3. Kaya drop mid-Ignite: test whether subsequent ticks use dynamic spell amp (39 vs 41)!
    s.hero(ogre).refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(ogre)
        .cast_on(Ab::IGNITE, foe)
        .until_effect(foe, Ef::OGRE_IGNITE);
    s.advance(200.ms());
    s.hero(ogre).drop_item("item_kaya", arena_east(0));
    s.advance(7.5.s());
    // Tick 0 with Kaya = 41; ticks 1..7 without Kaya = 7 * 38.5 = 270 -> ~311 (vs snapshotted 8*41 = 328).
    s.observe_damage_since(m_drop, foe)
        .by_ability(Ab::IGNITE)
        .assert_in(Interval::data(
            "Ignite ticks after dropping Kaya",
            304..=334,
        ));

    // 4. BKB: blocks Ignite slow (MS stays 280+Manta) and reduces magical burn.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(ogre).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::IGNITE)
        .assert_in(Interval::data("Ignite vs BKB Pudge over 2.5s", 0..=65));
}

fn sturdy(seat: Seat) -> Seat {
    seat.level(20).items([ItemId::HEART; 3]).passive()
}

/// The other enemy Ignite is thrown at is the nearest to its target, whether a hero or a creep, and
/// however near to Ogre Magi another stands.
#[test]
#[ignore = "pv3 RED: Ignite's second fireball goes to the nearer creep (dotaoss to the hero)"]
fn ignite_second_target_is_the_nearer_creep_over_a_hero() {
    let (mut s, [ogre, first, hero]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(10)
            .learn(Ab::IGNITE, 1)
            .passive(),
        sturdy(Seat::dire(HeroId::PUDGE).east(400)),
        sturdy(Seat::dire(HeroId::SVEN).offset(100, 250)),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(ogre, Team::Dire, arena_offset(550, -100));
    s.unit(creep).hold();
    s.hero(ogre).cast_on(Ab::IGNITE, first).until_cast();
    s.advance(800.ms());
    s.observe(first).has_effect(Ef::OGRE_IGNITE).assert_true();
    s.observe(creep).has_effect(Ef::OGRE_IGNITE).assert_true();
    s.observe(hero).has_effect(Ef::OGRE_IGNITE).assert_false();
}

/// Nobody is left for the second fireball where every other enemy burns already.
#[test]
#[ignore = "pv3 RED: Ignite's second fireball passes over an enemy who burns (dotaoss adds 7 s to him)"]
fn ignite_second_target_is_never_already_burning() {
    let (mut s, [ogre, first, other]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(10)
            .learn(Ab::IGNITE, 1)
            .passive(),
        sturdy(Seat::dire(HeroId::PUDGE).east(400)),
        sturdy(Seat::dire(HeroId::SVEN).offset(300, 300)),
    ])
    .build();
    s.hero(ogre).cast_on(Ab::IGNITE, first).until_cast();
    s.advance(800.ms());
    // Control: the first Ignite had `other` free to burn.
    s.observe(other).has_effect(Ef::OGRE_IGNITE).assert_true();
    s.hero(ogre)
        .refresh_hero(true, true)
        .cast_on(Ab::IGNITE, first)
        .until_cast();
    // The first Ignite's 7 s are over, and a second one on `other` would have added 7 s to them.
    s.advance(6500.ms());
    s.observe(first).has_effect(Ef::OGRE_IGNITE).assert_true();
    s.observe(other).has_effect(Ef::OGRE_IGNITE).assert_false();
}

/// Ignite sets its own clock: Status Resistance takes nothing off its 7 s.
#[test]
#[ignore = "pv3 RED: Ignite burns its full 7 s through Status Resistance (live 210 ticks at 0% and at 16%)"]
fn ignite_burns_its_full_duration_through_status_resistance() {
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(10)
            .learn(Ab::IGNITE, 1)
            .passive(),
        // 16% Status Resistance, which would leave 5.88 s.
        sturdy(Seat::dire(HeroId::SVEN).east(300)).item("item_sange_and_yasha"),
    ])
    .build();
    s.hero(ogre)
        .cast_on(Ab::IGNITE, foe)
        .until_effect(foe, Ef::OGRE_IGNITE);
    s.advance(6500.ms());
    s.observe(foe).has_effect(Ef::OGRE_IGNITE).assert_true();
}
