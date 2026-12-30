//! Section D: E — Arcane Aura (`crystal_maiden_brilliance_aura`).

use dotaoss_proto::{AbilityId as Ab, CreepTier, EffectId as Ef, HeroId, Team, UnitKind};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn arcane_aura_global_proximity_self_amp_gleipnir_creeps_break_and_death() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Global = 0.4 / 0.6 / 0.8 / 1.0 MP/s, Proximity (<= 1200u, 3x) = 1.2 / 1.8 / 2.4 / 3.0 MP/s,
    // Self mana regen amp = +20 / 40 / 60 / 80%!
    // Gleipnir widens proximity_bonus_radius (+60 -> 1260u)!
    let (mut s, [cm, _foe, near_ally, edge_ally, far_ally]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN).level(7),
        Seat::dire(HeroId::PUDGE).east(500),
        Seat::rad(HeroId::SVEN).east(400),
        Seat::rad(HeroId::SVEN).east(1235),
        Seat::rad(HeroId::SVEN).east(2500),
    ])
    .passive()
    .build();
    let ranged = s.spawn_demo_lane_creep(
        cm,
        Team::Radiant,
        UnitKind::CreepRanged,
        CreepTier::Normal,
        arena_east(-150),
    );
    s.advance(100.ms());

    // Before learning Arcane Aura: no effect on allies or creep.
    s.observe(near_ally)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_false();
    s.observe(far_ally)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_false();
    s.observe(ranged)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_false();

    // Learn R4 Arcane Aura: near_ally (+3.0 MP/s), edge_ally (1235u > 1200 -> +1.0 MP/s),
    // far_ally (+1.0 MP/s), CM self (+3.0 MP/s & +80% amp), allied ranged creep gets aura!
    // L1 Sven base mana regen = 16 * 0.05 = 0.8 MP/s -> over 5.0s from 50 mana:
    //   near_ally: 50 + (0.8 + 3.0) * 5 = 69 mana!
    //   edge_ally: 50 + (0.8 + 1.0) * 5 = 59 mana!
    //   far_ally:  50 + (0.8 + 1.0) * 5 = 59 mana!
    // L7 CM INT = 39.8 -> base 1.99 + 3.0 = 4.99 * 1.80 = 8.98 MP/s -> over 5.0s = 50 + 45 = 95 mana!
    s.hero(cm).learn(Ab::BRILLIANCE_AURA, 4);
    s.advance(200.ms());
    s.observe(near_ally)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_true();
    s.observe(far_ally)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_true();
    s.observe(ranged)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_true();

    for u in [cm, near_ally, edge_ally, far_ally] {
        s.hero(u).set_vitals(None, Some(50));
    }
    s.advance(5.0.s());
    s.observe(near_ally)
        .mana
        .assert_in(Interval::data("near ally 50 + 3.8 MP/s * 5s = 69", 68..=70));
    s.observe(edge_ally).mana.assert_in(Interval::data(
        "1235u edge ally global 50 + 1.8 MP/s * 5s = 59",
        58..=60,
    ));
    s.observe(far_ally).mana.assert_in(Interval::data(
        "far ally global 50 + 1.8 MP/s * 5s = 59",
        58..=60,
    ));
    s.observe(cm).mana.assert_in(Interval::data(
        "L7 CM self 50 + 8.98 MP/s * 5s = 95",
        93..=97,
    ));

    // Equip Gleipnir (+60 AoE -> 1260u): edge_ally at 1235u now receives 3x proximity (69 mana in 5s)!
    s.hero(cm).item("item_gungir");
    s.advance(300.ms());
    s.hero(edge_ally).set_vitals(None, Some(50));
    s.advance(5.0.s());
    s.observe(edge_ally).mana.assert_in(Interval::data(
        "1235u edge ally with Gleipnir (1260u) 50 + 3.8 MP/s * 5s = 69",
        68..=70,
    ));

    // Break suppresses Arcane Aura regen (near_ally drops from 3.8 MP/s back to base 0.8 MP/s = +3..4 in 4s)!
    s.hero(cm).break_passives(6.s());
    s.advance(0.8.s());
    s.observe(cm).broken.assert_true();
    s.hero(near_ally).set_vitals(None, Some(50));
    s.advance(4.0.s());
    s.observe(near_ally).mana.assert_in(Interval::data(
        "Broken CM: Sven base 50 + 0.8 MP/s * 4s = 53..54",
        53..=54,
    ));

    // Wait Break end -> aura returns; CM death removes aura!
    s.advance(2.0.s());
    s.observe(near_ally)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_true();
    s.hero(cm).suicide();
    s.wait_death(cm);
    s.advance(0.8.s());
    s.observe(near_ally)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_false();
}

/// Crystal Maiden's Manta Style illusions emit Arcane Aura (`modifier_crystal_maiden_brilliance_aura_effect`),
/// so an allied hero standing near a living Manta illusion retains the aura buff even after the real
/// Crystal Maiden dies on live Dota 7029 (`dotaoss` drops the aura on real CM's death).
#[test]
fn arcane_aura_manta_illusion_emits_brilliance_aura() {
    let (mut s, [cm, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(7)
            .learn(Ab::BRILLIANCE_AURA, 4)
            .item("item_manta"),
        Seat::rad(HeroId::SVEN).east(300),
        Seat::dire(HeroId::PUDGE).east(1800),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // Control: ally has Arcane Aura while real Crystal Maiden is alive.
    s.observe(ally)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_true();

    // Create Manta illusion near ally, then kill real CM away from ally: live illusion keeps
    // emitting Arcane Aura (true at +800ms past aura linger), whereas dotaoss drops it (false).
    s.hero(cm).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(cm, 0);
    s.unit(ill0).at(arena_east(200)).hold();
    s.hero(cm).at(arena_east(-2500)).hold();
    s.hero(cm).suicide();
    s.wait_death(cm);
    s.advance(800.ms());
    s.observe(ally)
        .has_effect(Ef::BRILLIANCE_AURA_EFFECT)
        .assert_true();
}

/// A far Crystal Maiden Manta illusion (>1200u) must NOT overwrite the real hero's 3x near
/// Arcane Aura bonus for an ally standing next to Crystal Maiden (300u).
#[test]
fn arcane_aura_far_manta_illusion_does_not_downgrade_near_hero_bonus() {
    let (mut s, [cm, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(7)
            .learn(Ab::BRILLIANCE_AURA, 4)
            .item("item_manta"),
        Seat::rad(HeroId::SVEN).east(300),
        Seat::dire(HeroId::PUDGE).east(2200),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    s.hero(cm).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(cm, 0);
    let ill1 = s.illusion(cm, 1);
    s.unit(ill0).at(arena_east(1900)).hold();
    s.unit(ill1).at(arena_east(1900)).hold();
    s.advance(200.ms());

    // Sven base 0.8 + near R4 Arcane Aura 3.0 = 3.8 MP/s -> +19 mana in 5s (50 -> 69, not 59).
    s.hero(ally).set_vitals(None, Some(50));
    s.advance(5.0.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "ally 300u from CM keeps 3x near regen (69) despite illusions at 1900u",
        68..=70,
    ));
}

/// Live Dota 7029: when the real Crystal Maiden is Broken (Silver Edge) while standing right next
/// to an ally, an unbroken Crystal Maiden illusion still supplies Arcane Aura (both 3x near at
/// 300u -> 3.8 MP/s and 1x global at 1900u -> 1.8 MP/s).
#[test]
fn arcane_aura_broken_real_cm_does_not_suppress_unbroken_illusion_aura() {
    let (mut s, [cm, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(7)
            .learn(Ab::BRILLIANCE_AURA, 4)
            .item("item_manta"),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::PUDGE).east(2200),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    s.hero(cm).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(cm, 0);
    let ill1 = s.illusion(cm, 1);
    s.unit(ill0).at(arena_east(300)).hold();
    s.unit(ill1).at(arena_east(1900)).hold();

    // Break real CM (200u from Sven) for 12s while unbroken ill0 stands 100u from Sven:
    // Sven must still receive ill0's 3x near Arcane Aura (0.8 + 3.0 = 3.8 MP/s -> 69 mana in 5s).
    s.hero(cm).break_passives(12.s());
    s.advance(800.ms());
    s.observe(cm).broken.assert_true();
    s.hero(ally).set_vitals(None, Some(50));
    s.advance(5.0.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "Broken real CM at 200u + unbroken near illusion at 300u -> 50 + 3.8 * 5 = 69",
        68..=70,
    ));

    // Move ill0 far (1900u) while real CM is still Broken: Sven must receive unbroken far
    // illusion's 1x global Arcane Aura (0.8 + 1.0 = 1.8 MP/s -> 59 mana in 5s, not 54).
    s.unit(ill0).at(arena_east(1900)).hold();
    s.advance(800.ms());
    s.observe(cm).broken.assert_true();
    s.hero(ally).set_vitals(None, Some(50));
    s.advance(5.0.s());
    s.observe(ally).mana.assert_in(Interval::data(
        "Broken real CM at 200u + unbroken far illusions at 1900u -> 50 + 1.8 * 5 = 59",
        58..=60,
    ));
}
