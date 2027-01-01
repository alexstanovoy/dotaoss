//! Section E: R — Fire Remnant (`ember_spirit_fire_remnant`) & D — Activate Fire Remnant
//! (`ember_spirit_activate_fire_remnant`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{ember_passive_vs_sven, fx, sven_l1_magic};

#[test]
fn fire_remnant_rank_sweep_charges_activate_mana_path_damage_and_root_block() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Fire Remnant: 0 mana, 3 charges, 35s restore, 1400 cast range, 45s duration.
    // Activate Fire Remnant: linked level 1..3, 100 / 125 / 150 mana, 100 / 185 / 270 Magical dmg,
    // 450 explosion radius, 225 dash path radius, ROOT_DISABLES.
    for (rank, mana_cost, raw_dmg) in [(1u8, 100, 100), (2, 125, 185), (3, 150, 270)] {
        let (mut s, [ember, path_sven, end_pudge]) = TestServer::arena([
            Seat::rad(HeroId::EMBER_SPIRIT)
                .level(18)
                .learn(Ab::FIRE_REMNANT, rank),
            Seat::dire(HeroId::SVEN).east(450).item(ItemId::HEART),
            Seat::dire(HeroId::PUDGE).east(900).item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.observe(ember)
            .ability(Ab::ACTIVATE_FIRE_REMNANT)
            .level
            .assert_eq(rank);
        s.observe(ember)
            .ability(Ab::FIRE_REMNANT)
            .charges
            .assert_eq(3);

        // Send remnant to east(900) (~1.25s travel at 2.5*295 = 737.5 u/s), check 0 mana & 2 charges left!
        s.hero(ember).set_vitals(None, Some(300));
        s.hero(ember)
            .cast_on(Ab::FIRE_REMNANT, arena_east(900))
            .until_cast();
        s.observe(ember)
            .ability(Ab::FIRE_REMNANT)
            .charges
            .assert_eq(2);
        s.advance(1.5.s());

        // Activate Fire Remnant: spends 100 / 125 / 150 mana, damages path_sven along dash AND end_pudge at destination!
        s.hero(ember).set_vitals(None, Some(300));
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(ember)
            .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(900))
            .until_cast();
        s.observe(ember).mana.assert_in(Interval::data(
            "Activate Fire Remnant mana cost + regen",
            (300 - mana_cost - 1)..=(300 - mana_cost + 3),
        ));
        s.advance(1.0.s());
        s.observe(ember).pos.assert_within(
            arena_east(900),
            Interval::data("Ember lands at Fire Remnant", fx(0)..=fx(70)),
        );
        let exp = sven_l1_magic(raw_dmg);
        s.observe_damage_since(m, path_sven)
            .by_ability(Ab::ACTIVATE_FIRE_REMNANT)
            .assert_in(Interval::data(
                "Activate dash-path Magical dmg on Sven",
                (exp - 3)..=(exp + 3),
            ));
        s.observe_damage_since(m, end_pudge)
            .by_ability(Ab::ACTIVATE_FIRE_REMNANT)
            .assert_in(Interval::data(
                "Activate endpoint Magical dmg on Pudge",
                (exp - 3)..=(exp + 3),
            ));
    }

    // Root disables Activate Fire Remnant (`ROOT_DISABLES`)!
    let (mut s2, [ember2, _sven2]) = ember_passive_vs_sven(6, &[(Ab::FIRE_REMNANT, 1)], 1200);
    s2.hero(ember2)
        .cast_on(Ab::FIRE_REMNANT, arena_east(600))
        .until_cast();
    s2.advance(1.1.s());
    s2.hero(ember2).control(ember2, ControlKind::Root, 2.s());
    s2.advance(100.ms());
    s2.hero(ember2)
        .try_cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(600))
        .allow_rejected();
    s2.advance(0.5.s());
    s2.observe(ember2).pos.assert_eq(ARENA_WEST);
}

#[test]
fn fire_remnant_routing_aimed_last_scepter_speed_range_and_l25l_restore() {
    // 1. Multi-remnant routing: visits other remnants first and ends at the aimed remnant LAST!
    //    Also tests Aghanim's Scepter (5 max charges, 3000 range, 2x remnant speed)!
    let (mut s, [ember, foe_east, foe_west]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(900).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(-300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(ember).refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(ember)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(5);

    // Place remnant at east(900) and east(-300), aim Activate at east(-300):
    // Even though east(-300) is closer, Ember visits east(900) FIRST and ends at east(-300) LAST!
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(900))
        .until_cast();
    s.advance(0.6.s());
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(-300))
        .until_cast();
    s.advance(0.8.s());

    let m = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(-300))
        .until_cast();
    s.advance(2.0.s());
    // Both enemies damaged (foe_east takes 2 * 197 = 394..396: leg 1 endpoint + leg 2 dash path)
    // AND Ember ends at east(-300) (the aimed remnant)!
    s.observe_damage_since(m, foe_east)
        .by_ability(Ab::ACTIVATE_FIRE_REMNANT)
        .assert_in(Interval::data(
            "Visited far east(900) remnant first (endpoint + leg 2 path = 396)",
            385..=405,
        ));
    s.observe_damage_since(m, foe_west)
        .by_ability(Ab::ACTIVATE_FIRE_REMNANT)
        .assert_in(Interval::data(
            "Ended at aimed east(-300) remnant last",
            190..=205,
        ));
    s.observe(ember).pos.assert_within(
        arena_east(-300),
        Interval::data("Ember finishes at aimed remnant east(-300)", fx(0)..=fx(70)),
    );

    // 2. L25L TalentSlot::of::<6>() (-12s charge restore time: 35s -> 23s)!
    let (mut s2, [ember2, _sven2]) = ember_passive_vs_sven(25, &[(Ab::FIRE_REMNANT, 3)], 1200);
    s2.hero(ember2).talent(TalentSlot::of::<6>());
    s2.advance(100.ms());
    for _ in 0..3 {
        s2.hero(ember2)
            .cast_on(Ab::FIRE_REMNANT, arena_east(200))
            .until_cast();
        s2.advance(0.6.s());
    }
    s2.observe(ember2)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(0);
    // At ~20s after 1st cast (< 23s): still 0 charges; by ~25s (> 23s, < base 35s): 1 charge restored!
    s2.advance(18.5.s());
    s2.observe(ember2)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(0);
    s2.advance(5.s());
    s2.observe(ember2)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(1);
}

#[test]
fn fire_remnant_scepter_activate_mana_cost_stays_150() {
    // Verified on live Dota 7029: despite unused `scepter_mana_cost = 75` KV, R3 Activate Fire Remnant
    // with Scepter still costs 150 mana (300 -> ~151 in both engines).
    let (mut s, [ember, _sven]) = ember_passive_vs_sven(18, &[(Ab::FIRE_REMNANT, 3)], 1200);
    s.hero(ember).scepter();
    s.advance(100.ms());
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(500))
        .until_cast();
    s.advance(0.8.s());
    s.hero(ember).set_vitals(None, Some(300));
    s.advance(100.ms());
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(500))
        .until_cast();
    s.observe(ember).mana.assert_in(Interval::data(
        "Scepter R3 Activate Fire Remnant costs 150 mana (~151)",
        148..=154,
    ));
}

#[test]
fn fire_remnant_shard_charge_refund_real_hero_vs_illusion_and_death_remnant() {
    // 1. Aghanim's Shard: killing real enemy hero within 400u refunds 1 Fire Remnant charge;
    //    killing enemy illusion (TB Conjure Image) refunds 0 charges!
    let (mut s, [ember, tb]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(12)
            .learn(Ab::FIRE_REMNANT, 2)
            .shard(),
        Seat::dire(HeroId::TERRORBLADE)
            .east(250)
            .level(7)
            .learn(Ab::CONJURE_IMAGE, 4),
    ])
    .passive()
    .build();
    for _ in 0..3 {
        s.hero(ember)
            .cast_on(Ab::FIRE_REMNANT, arena_east(50))
            .until_cast();
        s.advance(0.6.s());
    }
    s.observe(ember)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(0);

    // Spawn single TB illusion, kill it -> 0 charges refunded!
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let illu = s.illusion(tb, 0);
    s.unit(illu).at(arena_east(150)).hold();
    s.hero(ember).destroy(illu);
    s.wait_death(illu);
    s.advance(100.ms());
    s.observe(ember)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(0);

    // Kill real enemy TB within 400u -> 1 charge refunded!
    s.hero(tb).suicide();
    s.wait_death(tb);
    s.advance(100.ms());
    s.observe(ember)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(1);

    // 2. Shard drops a Fire Remnant on Ember's death -> respawned Ember can Activate back to death spot!
    //    Fountain -> ARENA_WEST is ~11000u (~8.5s dash at 1300 u/s), so advance 10.5s!
    let (mut s2, [ember2, _sven2]) = ember_passive_vs_sven(12, &[(Ab::FIRE_REMNANT, 2)], 1200);
    s2.hero(ember2).shard();
    s2.advance(100.ms());
    s2.hero(ember2).suicide();
    s2.wait_death(ember2);
    s2.hero(ember2).respawn();
    s2.advance(0.5.s());
    s2.hero(ember2).set_vitals(None, Some(300));
    s2.hero(ember2)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, ARENA_WEST)
        .until_cast();
    s2.advance(10.5.s());
    s2.observe(ember2).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Respawned Ember activates Shard death remnant back to ARENA_WEST",
            fx(0)..=fx(80),
        ),
    );
    let _ = (Ef::FIRE_REMNANT_DASH, offset(ARENA_WEST, 0, 0));
}

/// Whoever lands on a unit is set down beside it, 58 units off, and the unit stays where it stood.
#[test]
fn activate_fire_remnant_does_not_shove_an_enemy_on_the_remnant() {
    let (mut s, [ember, sven]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::SVEN).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(900))
        .until_cast();
    s.advance(1.5.s());
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(900))
        .until_cast();
    s.advance(1.2.s());
    // Control: Ember Spirit has landed beside the remnant (~58u clear of Sven).
    s.observe(ember).pos.assert_within(
        arena_east(900),
        Interval::data(
            "58 beside Sven on live, landed in clear space",
            fx(0)..=fx(59),
        ),
    );
    s.observe(ember).pos.assert_outside(arena_east(900), fx(48));
    s.observe(sven).pos.assert_eq(arena_east(900));
}

/// Live Dota 7029: Activate Fire Remnant scales its dash speed to `max(1300, dist / 0.4)` so even
/// a 2200 u dash completes within 0.4 s of travel (0.65 s total including the 0.2 s cast point).
#[test]
fn activate_fire_remnant_long_distance_dash_finishes_within_max_travel_time() {
    let (mut s, [ember, _sven]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(2600).item(ItemId::HEART),
    ])
    .passive()
    .build();
    // Place remnant at east(2200) (within Scepter 3000 range) and wait for it to arrive.
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(2200))
        .until_cast();
    s.advance(1.8.s());
    // Control: Activate Fire Remnant casts and starts the dash in both engines.
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(2200))
        .until_cast();
    s.observe(ember)
        .has_effect(Ef::FIRE_REMNANT_DASH)
        .assert_true();

    // 0.65 s after cast settle (> 0.4 s max travel time, < 1.69 s fixed 1300 u/s): arrived!
    s.advance(0.65.s());
    s.observe(ember).pos.assert_within(
        arena_east(2200),
        Interval::data(
            "2200 u Activate dash finishes within 0.4 s max travel time",
            fx(0)..=fx(70),
        ),
    );
}

/// Live Dota 7029: casting Activate Fire Remnant while a remnant is still in flight chases the
/// moving remnant toward its target point rather than stopping where the remnant stood at cast.
#[test]
fn activate_fire_remnant_chases_a_still_flying_remnant() {
    let (mut s, [ember, _sven]) = ember_passive_vs_sven(18, &[(Ab::FIRE_REMNANT, 3)], 1600);
    // Send remnant 1200 u east at 737.5 u/s (~1.63 s flight) and Activate after only 0.25 s (~184 u).
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(1200))
        .until_cast();
    s.observe(ember)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(2);
    s.advance(0.25.s());
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(1200))
        .until_cast();
    s.advance(1.5.s());
    // Live chases the moving remnant and intercepts it near ~811 u east (far past cast-time ~368 u).
    s.observe(ember).pos.assert_within(
        arena_east(811),
        Interval::data(
            "Ember intercepts the flying remnant near ~811 u east (not cast-time ~368 u)",
            fx(0)..=fx(90),
        ),
    );
}

/// Live Dota 7029: with Aghanim's Shard, a Fire Remnant deals zero Immolation damage to enemies
/// it flies past in transit, and only burns once it arrives at its destination; an arrived Shard
/// remnant continues burning even after Ember Spirit dies.
#[test]
fn fire_remnant_shard_does_not_burn_in_flight_and_keeps_burning_after_ember_dies() {
    let (mut s, [ember, pudge_mid, pudge_end]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(450).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Send remnant 900 u east (737.5 u/s -> ~1.22 s flight); passes pudge_mid at ~0.61 s.
    let m_fly = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(900))
        .until_cast();
    s.observe(ember)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(2);
    s.advance(1.5.s());
    // Flying past pudge_mid deals 0 Immolation damage.
    s.observe_damage_since(m_fly, pudge_mid)
        .by_ability(Ab::IMMOLATION)
        .assert_eq(0);

    // Once arrived at east(900), the Shard remnant burns pudge_end while Ember is alive.
    let m_alive = s.checkpoint();
    s.advance(1.2.s());
    s.observe_damage_since(m_alive, pudge_end)
        .by_ability(Ab::IMMOLATION)
        .assert_in(Interval::data(
            "Arrived Shard remnant burns pudge_end while Ember is alive",
            25..=60,
        ));

    // After Ember dies at ARENA_WEST, the arrived Shard remnant continues burning pudge_end.
    s.hero(ember).suicide();
    s.wait_death(ember);
    s.advance(0.6.s());
    let m_dead = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_dead, pudge_end)
        .by_ability(Ab::IMMOLATION)
        .assert_in(Interval::data(
            "Arrived Shard remnant keeps burning pudge_end after Ember dies",
            30..=60,
        ));
}

/// Live 7029: Gleipnir (+60 AoE on 450 radius) widens Activate Fire Remnant dash-path half-width
/// by +30u (`(450+60)/2 + 24 = 279u`), NOT +60u (`225 + 60 + 24 = 309u` in `ember_spirit.rs:662`).
#[test]
fn ember_fire_remnant_dash_path_radius_does_not_double_add_aoe_bonus() {
    let (mut s, [ember, ctrl, off_foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3)
            .item("item_gungir"),
        Seat::dire(HeroId::SVEN).offset(600, 0).item(ItemId::HEART),
        // Off-axis y=295u: > 279u live Gleipnir dash-path reach, < 309u buggy double-added reach,
        // and ~669u from the endpoint remnant at (1200, 0) (> 534u endpoint explosion).
        Seat::dire(HeroId::SVEN)
            .offset(600, 295)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(1200))
        .until_cast();
    s.advance(1.5.s());
    let m = s.checkpoint();
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(1200))
        .until_cast();
    s.advance(1.5.s());
    // Control: dash hit ctrl on the path.
    s.observe_damage_since(m, ctrl)
        .by_ability(Ab::ACTIVATE_FIRE_REMNANT)
        .assert_gt(0);
    // Off-axis foe at y=295u must NOT be hit!
    s.observe_damage_since(m, off_foe)
        .by_ability(Ab::ACTIVATE_FIRE_REMNANT)
        .assert_eq(0);
}

/// The Shard gives a charge back for an enemy hero that dies near Ember Spirit.
#[test]
#[ignore = "pv3 RED: the Shard restores a Fire Remnant charge when a Spirit Bear dies (live 1; dotaoss 0)"]
fn ember_shard_restores_a_charge_when_a_spirit_bear_dies_nearby() {
    let (mut s, [ember, druid]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(20)
            .learn(Ab::FIRE_REMNANT, 3)
            .shard(),
        Seat::dire(HeroId::LONE_DRUID).east(1500).level(20),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(250));
    for _ in 0..3 {
        s.hero(ember)
            .cast_on(Ab::FIRE_REMNANT, arena_east(700))
            .until_cast();
        s.advance(700.ms());
    }
    s.observe(ember)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(0);
    s.hero(ember).hit(bear, 50_000, DamageKind::Pure);
    s.advance(300.ms());
    s.observe(ember)
        .ability(Ab::FIRE_REMNANT)
        .charges
        .assert_eq(1);
}

/// 1100 units take 0.85 s at the dash's 1300 speed. Only a longer way is flown in 0.4 s.
#[test]
#[ignore = "pv3 RED: Activate Fire Remnant flies 1100 units at 1300 speed (live 649 units in 0.5 s; dotaoss 1100)"]
fn activate_fire_remnant_flies_a_middling_way_at_its_own_speed() {
    let (mut s, [ember, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::PUDGE).east(1900),
    ])
    .passive()
    .build();
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(1100))
        .until_cast();
    s.advance(2500.ms());
    s.hero(ember)
        .cast_on(Ab::ACTIVATE_FIRE_REMNANT, arena_east(1100))
        .until_cast();
    s.advance(500.ms());
    s.observe(ember).pos.assert_within(
        arena_east(0),
        Interval::data("0.5 s at 1300 speed", Fixed::ZERO..=Fixed::from_int(750)),
    );
    s.advance(500.ms());
    s.observe(ember).pos.assert_within(
        arena_east(1100),
        Interval::data("the remnant", Fixed::ZERO..=Fixed::from_int(50)),
    );
}

/// The Fire Remnant likewise.
#[test]
#[ignore = "pv3 RED: an enemy is never told of a Fire Remnant in his plain sight"]
fn fire_remnant_is_seen_by_an_enemy_beside_it() {
    let (mut s, [ember, foe]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(18)
            .learn(Ab::FIRE_REMNANT, 3),
        Seat::dire(HeroId::AXE).offset(700, 300).level(10),
    ])
    .passive()
    .build();
    s.hero(ember)
        .cast_on(Ab::FIRE_REMNANT, arena_east(300))
        .until_cast();
    s.advance(1.s());
    let remnant = s.summoned(ember, Ab::FIRE_REMNANT, "npc_dota_ember_spirit_remnant", 0);
    s.observe_visible(foe, remnant).assert_true();
}
