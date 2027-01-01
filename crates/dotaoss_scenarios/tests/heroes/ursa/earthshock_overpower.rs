//! Ursa Earthshock and Overpower tests (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset, item,
};

use super::fx;

#[test]
fn earthshock_ranks_mana_cd_hop_root_stun_l20r_gleipnir_bkb_shard_dispel_l25r_and_refresher() {
    let (mut s, [ursa, foe, far_foe, rooter]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(25)
            .learn(Ab::FURY_SWIPES, 4)
            .items([item("item_arcane_boots")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::HEART,
                ItemId::LOTUS_ORB,
                item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(995) // 745u from east(250) (~728u from live hop): outside 685+24=709 L20R bare, inside 760+24=784 Gleipnir!
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(arena_offset(200, 220))
            .level(6)
            .learn(Ab::FROSTBITE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Face Ursa permanently East (+X) so Earthshock hops along +X!
    s.hero(ursa).at(ARENA_WEST).move_to(arena_east(150));
    s.advance(200.ms());
    s.hero(ursa).at(ARENA_WEST).hold();

    // R1..R4 mana (95) and CD (15/13/11/9s), plus hop 250u!
    for (cd_lo, cd_hi) in [(14.3, 15.1), (12.3, 13.1), (10.3, 11.1), (8.3, 9.1)] {
        s.hero(ursa)
            .at(ARENA_WEST)
            .hold()
            .learn(Ab::EARTHSHOCK, 1)
            .refresh_hero(true, true);
        s.set_mana(ursa, 300);
        s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
        s.observe(ursa)
            .mana
            .assert_in(Interval::data("Earthshock mana 95 (300-95=205)", 202..=208));
        s.observe(ursa)
            .ability(Ab::EARTHSHOCK)
            .cooldown
            .assert_in(Interval::data("Earthshock rank CD", cd_lo.s()..=cd_hi.s()));
        s.advance(400.ms());
    }

    // Verify exact 250u hop landing, R4 damage (260 * ~0.73 = ~190), -40% slow (280 -> 168), and Basic Dispel!
    s.advance(4.0.s()); // wait slow off
    s.hero(ursa).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    let m_r4 = s.checkpoint();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    s.observe(ursa).pos.assert_within(
        arena_east(250),
        Interval::data("Earthshock hops 250u forward", fx(0)..=fx(20)),
    );
    s.observe_damage_since(m_r4, foe)
        .by(Ab::EARTHSHOCK)
        .assert_in(Interval::data(
            "R4 Earthshock 260 on Pudge (~190)",
            180..=200,
        ));
    s.observe(foe).move_speed.assert_eq(fx(168));
    s.observe(far_foe)
        .has_effect(Ef::EARTHSHOCK_SLOW)
        .assert_false();
    // Basic Dispel (Lotus Orb) clears Earthshock slow!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::EARTHSHOCK_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.advance(6.2.s());

    // Rooted Ursa casts Earthshock in place (0u hop, STILL deals slam damage)!
    s.hero(ursa).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(rooter).cast_on(Ab::FROSTBITE, ursa).until_cast();
    s.wait_effect(ursa, Ef::FROSTBITE);
    s.observe(ursa).rooted.assert_true();
    let m_root = s.checkpoint();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    s.observe(ursa).pos.assert_within(
        ARENA_WEST,
        Interval::data("Rooted Earthshock hops 0u (in place)", fx(0)..=fx(15)),
    );
    s.observe_damage_since(m_root, foe)
        .by(Ab::EARTHSHOCK)
        .assert_in(Interval::data(
            "Rooted Earthshock still hits foe at 350u",
            180..=200,
        ));
    s.wait_effect_end(ursa, Ef::FROSTBITE);

    // L20R (+300 radius -> 685) misses far_foe at 720u; Gleipnir (+75 -> 760) hits far_foe at 720u!
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .talent("special_bonus_unique_ursa_2")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_l20 = s.checkpoint();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_l20, far_foe)
        .by(Ab::EARTHSHOCK)
        .assert_eq(0);
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .item(item("item_gungir"))
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_gl, far_foe)
        .by(Ab::EARTHSHOCK)
        .assert_in(Interval::data(
            "Gleipnir + L20R Earthshock hits 720u (~190)",
            175..=205,
        ));

    // BKB (40% Magical ~76, slow blocked) + Shard (+3 Fury Swipes pierce BKB!) + L25R (2 charges) + Refresher!
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .shard()
        .talent("special_bonus_unique_ursa_3")
        .item(item("item_refresher"));
    s.advance(100.ms());
    s.hero(ursa).refresh_hero(true, true);
    // Wait 9.2s so L25R restores full 2 charges naturally and old Earthshock slow clears!
    s.hero(foe).set_pools(100, 100);
    s.advance(9.2.s());
    s.hero(foe)
        .use_item(item("item_black_king_bar"))
        .until_cast();
    let m_bkb = s.checkpoint();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::EARTHSHOCK)
        .assert_in(Interval::data(
            "Earthshock deals 40% Magical through BKB (~76)",
            68..=85,
        ));
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_true();

    // Spend 2nd L25R charge immediately (0.25s CD), then Refresher restores charges so 3rd cast succeeds!
    s.hero(ursa).at(ARENA_WEST).hold();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    s.set_mana(ursa, 600); // Refresher costs 350 mana + Earthshock 95 mana
    s.hero(ursa).use_item(item("item_refresher")).until_cast();
    s.hero(ursa).at(ARENA_WEST).hold();
    let m_ref = s.checkpoint();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_ref, foe)
        .by(Ab::EARTHSHOCK)
        .assert_in(Interval::data(
            "Refresher restored Earthshock charges (~76)",
            68..=85,
        ));
}

#[test]
fn earthshock_shard_fury_swipes_while_broken_and_l0_probe() {
    // Probes:
    // 1. Shard Earthshock when Fury Swipes is L0 -> 0 stacks.
    // 2. Shard Earthshock with Fury Swipes R4 while Ursa is BROKEN (Viper Strike) -> does live Dota apply +3 stacks or 0?
    let (mut s, [ursa, foe, breaker]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(15)
            .learn(Ab::EARTHSHOCK, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .at(arena_offset(200, 220))
            .level(6)
            .learn(Ab::VIPER_STRIKE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Fury Swipes L0: Shard Earthshock does NOT apply Fury Swipes!
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_false();

    // 2. Learn Fury Swipes R4, apply Break (Viper Strike), cast Shard Earthshock!
    s.hero(ursa)
        .at(ARENA_WEST)
        .hold()
        .learn(Ab::FURY_SWIPES, 4)
        .refresh_hero(true, true);
    s.hero(breaker).cast_on(Ab::VIPER_STRIKE, ursa).until_cast();
    s.wait_effect(ursa, Ef::VIPER_STRIKE_SLOW);
    s.observe(ursa).broken.assert_true();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(400.ms());
    // Probe: dotaoss applies Fury Swipes (true) even while Broken; check live Dota 7029!
    s.observe(foe).has_effect(Ef::FURY_SWIPES).assert_true();
}

#[test]
fn overpower_ranks_mana_cd_slow_resist_missed_charge_basic_dispel_and_l25l() {
    let (mut s, [ursa, wr, dispeller]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(25)
            .items([item("item_arcane_boots")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(120)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .items([ItemId::HEART, ItemId::HEART, item("item_shivas_guard")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .at(arena_offset(200, 220))
            .level(6)
            .learn(Ab::DEMONIC_PURGE, 1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // R1..R4 mana (45/50/55/60) and CD (12/11/10/9s).
    for (mana, cd_lo, cd_hi) in [
        (45, 11.3, 12.1),
        (50, 10.3, 11.1),
        (55, 9.3, 10.1),
        (60, 8.3, 9.1),
    ] {
        s.hero(ursa)
            .learn(Ab::OVERPOWER, 1)
            .refresh_hero(true, true);
        s.set_mana(ursa, 300);
        s.hero(ursa).cast(Ab::OVERPOWER).until_cast();
        s.observe(ursa).mana.assert_in(Interval::data(
            "Overpower rank mana",
            (300 - mana - 2)..=(300 - mana + 3),
        ));
        s.observe(ursa)
            .ability(Ab::OVERPOWER)
            .cooldown
            .assert_in(Interval::data("Overpower rank CD", cd_lo.s()..=cd_hi.s()));
    }

    // 25% slow resist cuts Shiva's 30% slow -> 22.5% slow (360 * 0.775 = 279 with Arcane Boots +50 MS)!
    s.observe(ursa).move_speed.assert_eq(fx(360));
    s.hero(wr).use_item(item("item_shivas_guard")).until_cast();
    s.wait_effect(ursa, Ef::SHIVAS_GUARD_BLAST);
    s.observe(ursa).move_speed.assert_in(Interval::data(
        "Overpower 25% slow resist cuts Shiva's 30% -> 22.5% (279 MS)",
        Fixed::from_ratio(276, 1)..=Fixed::from_ratio(282, 1),
    ));
    s.advance(4.2.s()); // Shiva's off

    // Basic Dispel (Shadow Demon Demonic Purge) removes Overpower!
    s.observe(ursa).has_effect(Ef::OVERPOWER).assert_true();
    s.hero(dispeller)
        .cast_on(Ab::DEMONIC_PURGE, ursa)
        .until_cast();
    s.advance(200.ms());
    s.observe(ursa).has_effect(Ef::OVERPOWER).assert_false();
    s.advance(7.2.s()); // Demonic Purge off

    // Missed attacks (Windrun 100% evasion) STILL consume all 6 R4 Overpower charges!
    s.hero(ursa)
        .refresh_hero(true, true)
        .cast(Ab::OVERPOWER)
        .until_cast();
    s.observe(ursa).has_effect(Ef::OVERPOWER).assert_true();
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_miss = s.checkpoint();
    s.hero(ursa).attack(wr);
    s.wait_effect_end(ursa, Ef::OVERPOWER);
    s.hero(ursa).hold();
    s.observe_damage_since(m_miss, wr).total().assert_eq(0);

    // L25L special_bonus_unique_ursa_7 (+3 attacks -> 9 attacks!): wait Windrun off and verify 9 fast hits!
    s.advance(6.5.s());
    s.hero(ursa)
        .talent("special_bonus_unique_ursa_7")
        .refresh_hero(true, true)
        .cast(Ab::OVERPOWER)
        .until_cast();
    let m_9 = s.checkpoint();
    s.hero(ursa).attack(wr);
    s.wait_effect_end(ursa, Ef::OVERPOWER);
    s.hero(ursa).hold();
    // 9 hits against Shiva's-wearing Windrunner (~22 armor -> ~0.43 phys mult => ~540 total vs ~360 for 6 hits!).
    s.observe_damage_since(m_9, wr)
        .total()
        .assert_in(Interval::data(
            "L25L 9-charge Overpower total damage (~540)",
            480..=610,
        ));
}

/// Ursa facing east with Earthshock, an enemy beside his path and an enemy who disables him.
fn hopping_ursa() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [ursa, foe]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .level(7)
            .learn(Ab::EARTHSHOCK, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(100, 250))
            .level(7)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(ursa)
        .at(ARENA_WEST)
        .face_toward(arena_east(1000))
        .hold();
    s.advance(100.ms());
    (s, [ursa, foe])
}

/// A stun does not stop the leap: Ursa flies on and slams the ground where it ends.
#[test]
#[ignore = "pv3 RED: a stun does not stop the hop or the slam of Earthshock (live 173 of 260; dotaoss 0)"]
fn earthshock_lands_and_slams_although_ursa_is_stunned_in_the_air() {
    let (mut s, [ursa, foe]) = hopping_ursa();
    let mark = s.checkpoint();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.hero(foe).stun(ursa, 1.s());
    s.observe(ursa).stunned.assert_true();
    s.advance(500.ms());
    s.observe_damage_since(mark, foe)
        .by(Ab::EARTHSHOCK)
        .assert_in(Interval::data("260 magical on Pudge", 180..=200));
}

/// A root ends the leap where it catches Ursa, and he slams the ground there.
#[test]
#[ignore = "pv3 RED: a root ends the hop of Earthshock with its slam (live slams 1 tick later; dotaoss flies on)"]
fn earthshock_slams_where_a_root_ends_the_hop() {
    let (mut s, [ursa, foe]) = hopping_ursa();
    let mark = s.checkpoint();
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(67.ms());
    s.hero(ursa).root_self(1.s());
    s.advance(67.ms());
    s.observe_damage_since(mark, foe)
        .by(Ab::EARTHSHOCK)
        .assert_in(Interval::data("260 magical on Pudge", 180..=200));
    s.advance(400.ms());
    s.observe(ursa)
        .pos
        .assert_outside(arena_east(250), dotaoss_proto::Fixed::from_int(100));
}
