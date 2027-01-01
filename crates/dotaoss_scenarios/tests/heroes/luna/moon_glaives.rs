//! Moon Glaives (E) tests for Luna: ranks 1..=4 bounces & falloff, L10R -5% reduction,
//! `by_ability(Ab::MOON_GLAIVE)` inflictor, Gleipnir widening 500u -> 575u, Diffusal 60% potency,
//! Manta illusion bouncing, Break, and cancelled attack windup.

use dotaoss_proto::{AbilityId as Ab, CreepTier, HeroId, ItemId, TalentSlot, Team, UnitKind};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{arena_passive, rad};
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east, offset,
};

#[test]
fn moon_glaives_ranks_1_to_4_bounces_falloff_l10r_gleipnir_and_break() {
    let (mut s, [luna, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(10)
            .items(["item_eagle"; 2]) // +50 AGI dwarfs the oracle Lunar Blessing +20 gap cleanly
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // L10 Luna + 2x Eaglesong: 131 avg dmg live (~83 phys on L15 Lina) vs 151 dotaoss (~96 phys).
    // Wait 2.0s for all 3..6 bounces across 200u to complete cleanly.
    for (lo, hi) in [(44, 72), (52, 86), (68, 114), (80, 134)] {
        s.hero(luna).learn(Ab::MOON_GLAIVE, 1);
        let m = s.checkpoint();
        s.hero(luna).attack(foe1).until_hit_on(foe1);
        s.hero(luna).stop();
        s.advance(2.0.s());
        s.observe_damage_since(m, foe2)
            .by_ability(Ab::MOON_GLAIVE)
            .assert_in(Interval::data(
                "Moon Glaives multi-bounce damage on foe2",
                lo..=hi,
            ));
    }

    // L10R (-5% reduction -> 70% retained at R4): 3 bounces on foe2 (0.70 + 0.70^3 + 0.70^5 = 1.211x).
    s.hero(luna).talent(TalentSlot::of::<1>());
    let m_tal = s.checkpoint();
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    s.advance(2.0.s());
    s.observe_damage_since(m_tal, foe2)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_in(Interval::data(
            "R4 + L10R Moon Glaives damage on foe2",
            94..=156,
        ));

    // Bare bounce range 500u: foe2 at east(790) = 540u from foe1 -> missed bare, hit with Gleipnir (+75 -> 575u)!
    s.hero(foe2).at(arena_east(790)).hold();
    let m_far = s.checkpoint();
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    s.advance(1.5.s());
    s.observe_damage_since(m_far, foe2)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_eq(0);

    s.hero(luna).item("item_gungir");
    let m_gl = s.checkpoint();
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    // 6 bounces across 540u at 900 speed takes 3.6s — wait 4.2s so all bounces finish before Break!
    s.advance(4.2.s());
    s.observe_damage_since(m_gl, foe2)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_in(Interval::data(
            "Gleipnir 575u Moon Glaive reaches foe2 at 540u",
            85..=160,
        ));

    // Break disables Moon Glaives completely.
    s.hero(foe2).at(arena_east(450)).hold();
    s.apply_silver_edge_break(luna);
    s.observe(luna).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    s.advance(1.6.s());
    s.observe_damage_since(m_brk, foe2)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_eq(0);
}

#[test]
fn moon_glaives_diffusal_potency_manta_illusion_and_cancelled_attack() {
    let (mut s, [luna, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(10)
            .learn(Ab::MOON_GLAIVE, 1)
            .item(ItemId::DIFFUSAL_BLADE)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // L15 Lina max_mana = 1083. Single R1 attack bounces 3 times:
    // foe1 loses 40 + 14 = 54 mana -> ~1029..1042; foe2 loses 24 + 8..9 = 32..33 mana -> ~1050..1062.
    s.observe(foe1).mana.assert_eq(1083);
    s.observe(foe2).mana.assert_eq(1083);
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    s.advance(1.4.s());
    s.observe(foe1).mana.assert_in(Interval::data(
        "L15 Lina primary + 2nd bounce Diffusal burn (54 mana + ~1.4s regen)",
        1029..=1042,
    ));
    s.observe(foe2).mana.assert_in(Interval::data(
        "L15 Lina 1st + 3rd bounce Diffusal burn (32..33 mana + ~1.4s regen)",
        1050..=1062,
    ));

    // Manta illusion triggers Moon Glaives on attack.
    s.hero(luna).at(arena_east(-150)).hold();
    s.hero(luna).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill0 = s.illusion(luna, 0);
    let ill1 = s.illusion(luna, 1);
    s.hero(luna).destroy(ill1);
    s.unit(ill0).at(arena_east(50)).hold();
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe1).until_hit_on(foe1);
    s.unit(ill0).stop();
    s.advance(1.2.s());
    s.observe_damage_since(m_ill, foe2)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_in(Interval::data(
            "Luna Manta illusion triggers Moon Glaives bounce",
            8..=60,
        ));
    s.hero(luna).destroy(ill0);

    // Cancelled attack windup produces 0 bounce damage.
    s.hero(luna).at(arena_east(0)).hold();
    let m_cancel = s.checkpoint();
    s.hero(luna).attack(foe1);
    s.advance(100.ms());
    s.hero(luna).stop();
    s.advance(1.0.s());
    s.observe_damage_since(m_cancel, foe2)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_eq(0);
}

#[test]
fn moon_glaives_does_not_bounce_to_invisible_enemy() {
    let (mut s, [luna, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(10)
            .learn(Ab::MOON_GLAIVE, 4)
            .items(["item_eagle"; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(200)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .item("item_invis_sword")
            .passive(),
    ])
    .build();

    // Control: while foe2 is visible, Moon Glaives bounces from foe1 to foe2.
    let m_vis = s.checkpoint();
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    s.advance(1.6.s());
    s.observe_damage_since(m_vis, foe2)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_in(Interval::data(
            "Control: bounce hits visible foe2",
            50..=150,
        ));

    // Turn foe2 invisible with Shadow Blade: Moon Glaives must not bounce to an unseen unit.
    s.hero(foe2).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(foe2).invisible.assert_true();

    let m_inv = s.checkpoint();
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    s.advance(1.6.s());
    s.observe_damage_since(m_inv, foe2)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_eq(0);
}

#[test]
fn moon_glaives_two_concurrent_chains_in_flight() {
    // Two fast attacks launch two overlapping Moon Glaive bounce chains that travel simultaneously
    // across wide spacing (450u at 900 u/s -> 0.5s/hop, 2.0s+ total flight) so the second attack
    // lands while the first chain is still mid-flight. Both chains must resolve all bounces.
    let (mut s, [luna, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(20)
            .learn(Ab::MOON_GLAIVE, 4)
            .items(["item_moon_shard", "item_moon_shard", "item_rapier"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(200)
            .level(20)
            .items([ItemId::HEART; 4])
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(650)
            .level(20)
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .build();

    // Baseline: 1 attack launches 1 chain (6 bounces -> 3 hits on foe2).
    let m_one = s.checkpoint();
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    s.advance(3.5.s());
    let one_chain = s
        .observe_damage_since(m_one, foe2)
        .by_ability(Ab::MOON_GLAIVE);
    one_chain.assert_in(Interval::data("single chain bounces onto foe2", 250..=700));

    // Two consecutive attacks (~0.3s apart) while chain 1 is still on its first 0.5s hop:
    // both chains stay in flight concurrently and deal ~2x the single-chain bounce damage on foe2!
    let m_two = s.checkpoint();
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).attack(foe1).until_hit_on(foe1);
    s.hero(luna).stop();
    s.advance(4.0.s());
    let two_chains = s
        .observe_damage_since(m_two, foe2)
        .by_ability(Ab::MOON_GLAIVE);
    two_chains.assert_in(Interval::data(
        "two concurrent Moon Glaive chains both complete (~2x single chain)",
        550..=1400,
    ));
}

/// An ethereal unit cannot be attacked, so a glaive passes it over for the foe behind it.
#[test]
#[ignore = "pv3 RED: Moon Glaives spend their bounces on an ethereal unit"]
fn moon_glaives_pass_over_an_ethereal_unit() {
    let (mut s, [luna, front, ghost, back]) = arena_passive([
        rad(HeroId::LUNA, 18, &[(Ab::MOON_GLAIVE, 1)]),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(18)
            .item("item_heart"),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(18)
            .items(["item_ghost", "item_heart"]),
        Seat::dire(HeroId::LINA)
            .east(600)
            .level(18)
            .item("item_heart"),
    ]);
    s.hero(ghost).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    s.observe(ghost).ethereal.assert_true();
    let blow = s.checkpoint();
    s.hero(luna).attack(front).until_hit_on(front);
    s.hero(luna).stop();
    s.advance(2.s());
    // Control: nothing hurts the ghost.
    s.observe_damage_since(blow, ghost).assert_eq(0);
    // Front, back, front, back: the first bounce (43) and the third (11) are the back one's.
    s.observe_damage_since(blow, back)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_in(Interval::data("the first and third of three", 50..=58));
}

/// A glaive leaves with what Luna's attack is worth, not with what the siege creep let through.
#[test]
#[ignore = "pv3 RED: Moon Glaives carry on the half a siege creep takes off the attack"]
fn moon_glaives_from_a_siege_creep_keep_the_whole_attack_damage() {
    let (mut s, [luna, lina]) = arena_passive([
        rad(HeroId::LUNA, 18, &[(Ab::MOON_GLAIVE, 1)]),
        Seat::dire(HeroId::LINA)
            .east(450)
            .level(18)
            .item("item_heart"),
    ]);
    let siege = s.spawn_demo_lane_creep(
        luna,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Mega,
        arena_east(250),
    );
    s.unit(siege).root_self(20.s()).disarm_self(20.s());
    s.advance(100.ms());
    let blow = s.checkpoint();
    s.hero(luna).attack(siege).until_hit_on(siege);
    s.hero(luna).stop();
    s.advance(1500.ms());
    // Control: the siege creep takes half of the attack itself.
    s.observe_damage_since(blow, siege)
        .by_attack()
        .assert_in(Interval::data("half of 140..=147", 69..=74));
    // 143 loses half to the first bounce and a tenth of that again to the third.
    s.observe_damage_since(blow, lina)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_in(Interval::data(
            "70..=74 and 17..=19 through Lina's armor",
            52..=60,
        ));
}

fn luna_at_a_tower() -> (TestServer, SeatHandle, UnitHandle, UnitHandle) {
    let (mut s, [luna, axe]) = TestServer::arena([
        rad(HeroId::LUNA, 18, &[(Ab::MOON_GLAIVE, 4)]),
        Seat::dire(HeroId::AXE).east(2500),
    ])
    .immortal_structures(false)
    .immortal_heroes(true)
    .build();
    let tower = s.tower(axe, Team::Dire, 1, 1);
    let at = s.unit_view(tower).pos;
    let creep = s.spawn_demo_lane_creep(
        luna,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Mega,
        arena_east(300),
    );
    s.unit(creep)
        .at(offset(at, -250, -250))
        .root_self(20.s())
        .disarm_self(20.s());
    s.hero(luna).at(offset(at, -450, -450));
    s.advance(200.ms());
    (s, luna, tower, creep)
}

#[test]
#[ignore = "pv3 RED: Moon Glaives never fly on to a building"]
fn moon_glaives_bounce_from_a_creep_to_a_tower() {
    let (mut s, luna, tower, creep) = luna_at_a_tower();
    let blow = s.checkpoint();
    s.hero(luna).attack(creep).until_hit_on(creep);
    s.hero(luna).stop();
    s.advance(2.s());
    // Control: the attack landed.
    s.observe_damage_since(blow, creep).by_attack().assert_gt(0);
    s.observe_damage_since(blow, tower)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: an attack on a building lets no Moon Glaive fly on"]
fn moon_glaives_bounce_from_a_tower_to_a_creep() {
    let (mut s, luna, tower, creep) = luna_at_a_tower();
    let blow = s.checkpoint();
    s.hero(luna).attack(tower).until_hit_on(tower);
    s.hero(luna).stop();
    s.advance(2.s());
    s.observe_damage_since(blow, tower).by_attack().assert_gt(0);
    s.observe_damage_since(blow, creep)
        .by_ability(Ab::MOON_GLAIVE)
        .assert_gt(0);
}
