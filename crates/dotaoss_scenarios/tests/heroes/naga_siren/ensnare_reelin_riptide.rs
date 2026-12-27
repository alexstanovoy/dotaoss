//! Ensnare (W), Reel In (D, incl. Scepter BKB / `unwired.txt`), and Rip Tide (E) tests for Naga Siren.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn naga_siren_ensnare_rank_sweep_dispel_sr_linkens_lotus_disjoint_and_scepter_bkb_break() {
    // Ensnare (W): mana 70/80/90/100, CD 21/18/15/12s, range 500/525/550/575 (+50% Scepter = 862.5),
    // speed 1500 (+60% Scepter = 2400), duration 2.75/3.5/4.25/5.0s (S&Y 16% SR -> 4.20s at R4),
    // Basic-dispellable (Lotus), Linken's block on impact, Lotus reflect on impact, disjointable (Blink).
    // Without Scepter: dormant under BKB. WITH Scepter: pierces BKB AND applies Break!
    let (mut s, [naga, kotl]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(12)
            .skills(&[(Ab::ENSNARE, 1)]),
        Seat::dire(HeroId::KEEPER_OF_THE_LIGHT)
            .level(1)
            .east(450)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Ensnare on impact!
    s.hero(naga).cast_on(Ab::ENSNARE, kotl).until_cast();
    s.advance(500.ms());
    s.observe(kotl).rooted.assert_false();
    s.observe(kotl)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "14s from the net's arrival, less than half a second ago",
            13.5.s()..=14.s(),
        ));
    s.hero(kotl)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(450));
    s.advance(100.ms());

    // 2. Rank sweep R1..R4: mana 70/80/90/100, CD 21/18/15/12s, R1 duration 2.75s!
    for (rank, mana_cost, cd_ms) in [
        (1u8, 70, 21_000u64),
        (2, 80, 18_000),
        (3, 90, 15_000),
        (4, 100, 12_000),
    ] {
        if rank > 1 {
            s.hero(naga).learn(Ab::ENSNARE, 1);
        }
        s.hero(naga).refresh_hero(true, true);
        s.set_mana(naga, 400);
        s.hero(naga).cast_on(Ab::ENSNARE, kotl).until_cast();
        s.observe(naga).mana.assert_in(Interval::data(
            "Ensnare mana cost 70/80/90/100",
            (400 - mana_cost - 2)..=(400 - mana_cost + 5),
        ));
        s.observe(naga)
            .ability(Ab::ENSNARE)
            .cooldown
            .assert_in(Interval::data(
                "Ensnare CD 21/18/15/12s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        if rank == 1 {
            // Flight 450/1500 = 0.30s: rooted at +0.5s & +2.7s (2.4s into 2.75s), expired at +3.3s!
            s.advance(500.ms());
            s.observe(kotl).rooted.assert_true();
            s.advance(2.2.s());
            s.observe(kotl).rooted.assert_true();
            s.advance(650.ms());
            s.observe(kotl).rooted.assert_false();
        } else if rank == 4 {
            // Basic dispel (Lotus self-cast) removes Ensnare & reflects next cast!
            s.advance(500.ms());
            s.observe(kotl).rooted.assert_true();
            s.hero(kotl)
                .use_item_on(ItemId::LOTUS_ORB, kotl)
                .until_cast();
            s.observe(kotl).rooted.assert_false();
        } else {
            s.advance(4.8.s());
        }
    }

    // 3. Lotus Orb reflects Ensnare onto Naga (at impact)!
    s.hero(naga).refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, kotl).until_cast();
    s.advance(800.ms());
    s.observe(kotl).rooted.assert_true();
    s.observe(naga).rooted.assert_true();
    s.advance(5.2.s());

    // 4. Status Resistance (S&Y 16% -> R4 5.0 * 0.84 = 4.20s): rooted at +4.1s (3.8s), gone at +4.8s!
    s.hero(kotl).item("item_sange_and_yasha");
    s.hero(naga).refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, kotl).until_cast();
    s.advance(4.1.s());
    s.observe(kotl).rooted.assert_true();
    s.advance(750.ms());
    s.observe(kotl).rooted.assert_false();

    // 5. Without Scepter: BKB blocks Ensnare root (dormant) AND KotL Bright Speed stays active (318 MS)!
    //    WITH Scepter: +50% cast range (575 -> 862.5), pierces BKB (rooted!), AND applies Break (KotL MS 318 -> 310)!
    s.hero(kotl)
        .drop_item("item_sange_and_yasha", arena_east(450));
    s.advance(100.ms());
    s.observe(kotl).move_speed.assert_eq(fx(318));
    s.hero(kotl).use_item("item_black_king_bar").until_cast();
    s.hero(naga).refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, kotl).until_cast();
    s.advance(500.ms());
    s.observe(kotl).rooted.assert_false();
    s.observe(kotl).move_speed.assert_eq(fx(318));

    // Now with Scepter at 750u (> 575 base, < 862.5 Scepter range) while BKB is STILL active!
    s.hero(kotl).at(arena_east(750)).hold();
    s.hero(naga).scepter().refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, kotl).until_cast();
    s.observe(naga).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Scepter +50% cast range casts at 750u without walking",
            fx(0)..=fx(5),
        ),
    );
    s.advance(500.ms());
    s.observe(kotl).rooted.assert_true();
    // Scepter Ensnare Break disables KotL Bright Speed (+8 MS): 318 -> 310!
    s.observe(kotl).move_speed.assert_eq(fx(310));

    // 6. Disjoint via Blink Dagger mid-flight -> not rooted!
    s.advance(9.2.s());
    s.hero(kotl)
        .at(arena_east(600))
        .hold()
        .item(ItemId::BLINK_DAGGER)
        .refresh_hero(true, true);
    s.hero(naga).refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, kotl).until_cast();
    s.hero(kotl)
        .use_item_on(ItemId::BLINK_DAGGER, arena_offset(600, 600))
        .until_cast();
    s.advance(800.ms());
    s.observe(kotl).rooted.assert_false();
}

#[test]
fn naga_siren_reel_in_speed_l10r_stop_distance_stun_cancel_gleipnir_and_scepter_bkb() {
    // Reel In (D): 8s CD, 5s channel, 1600 radius (+60 Gleipnir = 1660), 200 u/s pull
    // (+125 L10R `TalentSlot::of::<1>()` = 325 u/s), min_pull_distance = 100u, stun cancels channel.
    // Also audits `unwired.txt` entry `NAGA_SIREN_REEL_IN_V: can_target_magic_immune`:
    //   - Without Scepter: BKB target with dormant Ensnare is NOT pulled by Reel In.
    //   - With Scepter: BKB target with Scepter Ensnare IS pulled by Reel In!
    let (mut s, [naga, foe, stunner]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(10)
            .skills(&[(Ab::ENSNARE, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(500)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::OGRE_MAGI)
            .level(6)
            .offset(0, 350)
            .skills(&[(Ab::FIREBLAST, 1)]),
    ])
    .passive()
    .build();

    // 1. Base pull speed = 200 u/s: over 1.0s pulls ~200u west (east(500) -> ~east(300)), CD = 8s!
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.advance(500.ms());
    s.observe(foe).rooted.assert_true();
    s.hero(naga).cast(Ab::REEL_IN).until_cast();
    s.observe(naga)
        .ability(Ab::REEL_IN)
        .cooldown
        .assert_in(Interval::data("Reel In CD = 8.0s", 7750.ms()..=8050.ms()));
    s.advance(1.0.s());
    // Stun (Ogre Fireblast) interrupts Reel In channel -> stops pulling!
    s.hero(stunner).cast_on(Ab::FIREBLAST, naga).until_cast();
    s.advance(500.ms());
    s.observe(foe).pos.assert_within(
        arena_east(210),
        Interval::data(
            "Stun interrupts Reel In after ~1.45s (~290u pulled, stops)",
            fx(0)..=fx(35),
        ),
    );

    // 2. L10R (`TalentSlot::of::<1>()` +125 pull speed -> 325 u/s) & stops at min_pull_distance = 100u!
    s.advance(4.5.s());
    s.hero(foe).at(arena_east(500)).hold();
    s.hero(naga)
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.advance(500.ms());
    s.hero(naga).cast(Ab::REEL_IN).until_cast();
    s.advance(1.0.s());
    s.observe(foe).pos.assert_within(
        arena_east(175),
        Interval::data(
            "L10R Reel In pulls 325u in 1.0s (500 -> ~175)",
            fx(0)..=fx(25),
        ),
    );
    s.advance(600.ms());
    s.observe(foe).pos.assert_within(
        arena_east(100),
        Interval::data("Reel In clamps at 100u min_pull_distance", fx(0)..=fx(15)),
    );
    s.hero(naga).stop();

    // 3. `unwired.txt` `can_target_magic_immune`: without Scepter, BKB blocks Reel In pull;
    //    WITH Scepter, Reel In pulls the Scepter-Ensnared BKB target!
    s.advance(4.5.s());
    s.hero(foe).at(arena_east(500)).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(naga).refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.advance(500.ms());
    s.hero(naga).try_cast(Ab::REEL_IN).allow_rejected();
    s.advance(800.ms());
    s.observe(foe).pos.assert_within(
        arena_east(500),
        Interval::data(
            "Without Scepter, Reel In does not pull BKB target",
            fx(0)..=fx(5),
        ),
    );

    // Equip Scepter while BKB is STILL active -> Scepter Ensnare + Reel In pulls BKB target!
    s.hero(naga).scepter().refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, foe).until_cast();
    s.advance(500.ms());
    s.hero(naga).cast(Ab::REEL_IN).until_cast();
    s.advance(1.0.s());
    s.hero(naga).stop();
    s.observe(foe).pos.assert_within(
        arena_east(175),
        Interval::data(
            "With Scepter, Reel In pulls BKB target 325u in 1.0s",
            fx(0)..=fx(25),
        ),
    );
}

#[test]
fn naga_siren_rip_tide_rank_sweep_l10l_armor_dispel_kaya_bkb_break_gleipnir_and_illusions() {
    // Rip Tide (E): passive, breakable, procs every 6 attacks by Naga/illusions, radius 300 (+60 Gleipnir = 360),
    // duration 4s, Basic-dispellable (Lotus), armor cut -3.5/-5.0/-6.5/-8.0,
    // Magical dmg 30/40/50/60 (+30% L10L `TalentSlot::of::<0>()` = 78; +Kaya +6% = 82.68):
    //   On L1 Sven with Lotus Orb (+10 armor -> base 13.0, MR 27% -> 0.73x):
    //   R1: 30 * 0.73 = 21.9 (armor 13.0 -> 9.5)
    //   R4: 60 * 0.73 = 43.8 (armor 13.0 -> 5.0)
    //   R4 + L10L: 78 * 0.73 = 56.94
    //   R4 + L10L + Kaya: 78 * 0.7738 = 60.36
    //   R4 + L10L + Kaya vs BKB: 78 * 0.30952 = 24.14 (armor stays 13.0 while BKB active!)
    let (mut s, [naga, foe, bystander, nyx]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(10)
            .skills(&[(Ab::RIP_TIDE, 1), (Ab::MIRROR_IMAGE, 1)])
            .item("item_hyperstone")
            .item("item_hyperstone"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(340)
            .item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .offset(0, 140)
            .skills(&[(Ab::VENDETTA, 1)]),
    ])
    .passive()
    .build();

    let six_hits = |s: &mut TestServer| {
        for _ in 0..6 {
            s.hero(naga).attack(foe).until_hit_on(foe);
            s.hero(naga).stop();
        }
    };

    // R1: 6 hits proc Rip Tide -> 22 dmg on foe (120u), 0 dmg on bystander (340u > 300u), armor 13.0 -> 9.5!
    let m1 = s.checkpoint();
    six_hits(&mut s);
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::RIP_TIDE)
        .assert_in(Interval::data("R1 Rip Tide dmg: 30 * 0.73 = 21.9", 21..=23));
    s.observe_damage_since(m1, bystander)
        .by_ability(Ab::RIP_TIDE)
        .assert_eq(0);
    s.observe(foe).armor.assert_in(Interval::data(
        "R1 Rip Tide -3.5 armor (13.0 -> 9.5)",
        Fixed::from_ratio(945, 100)..=Fixed::from_ratio(955, 100),
    ));

    // R4 + L10L (+30% -> 78) + Gleipnir (+60 AoE -> 360u hits bystander at 340u!) + Basic dispel via Lotus Orb!
    s.hero(naga)
        .learn(Ab::RIP_TIDE, 3)
        .talent(TalentSlot::of::<0>())
        .item("item_gungir");
    let m4 = s.checkpoint();
    six_hits(&mut s);
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::RIP_TIDE)
        .assert_in(Interval::data(
            "R4 + L10L Rip Tide: 78 * 0.73 = 56.9",
            56..=58,
        ));
    s.observe_damage_since(m4, bystander)
        .by_ability(Ab::RIP_TIDE)
        .assert_in(Interval::data(
            "Gleipnir +60 AoE hits bystander at 340u (360u radius)",
            56..=58,
        ));
    s.observe(foe).armor.assert_in(Interval::data(
        "R4 Rip Tide -8.0 armor (13.0 -> 5.0)",
        Fixed::from_ratio(495, 100)..=Fixed::from_ratio(505, 100),
    ));
    // Lotus Orb Basic dispel removes Rip Tide armor debuff (restores 13.0)!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).armor.assert_in(Interval::data(
        "Lotus Orb Basic dispel restores armor to 13.0",
        Fixed::from_ratio(1295, 100)..=Fixed::from_ratio(1305, 100),
    ));

    // Kaya (+6% -> 60.4) + BKB (dormant armor, reduced dmg = 24.1)!
    s.hero(naga).item("item_kaya");
    let mk = s.checkpoint();
    six_hits(&mut s);
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::RIP_TIDE)
        .assert_in(Interval::data(
            "R4 + L10L + Kaya: 78 * 0.7738 = 60.4",
            59..=62,
        ));

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mb = s.checkpoint();
    six_hits(&mut s);
    s.observe_damage_since(mb, foe)
        .by_ability(Ab::RIP_TIDE)
        .assert_in(Interval::data(
            "Rip Tide vs BKB: 78 * 0.30952 = 24.1",
            23..=26,
        ));

    // Break (Nyx Vendetta) suppresses Rip Tide procs (run BEFORE illusions so Naga is undisguised)!
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(naga).until_hit_on(naga);
    s.hero(nyx).stop();
    let mbrk = s.checkpoint();
    six_hits(&mut s);
    s.observe_damage_since(mbrk, foe)
        .by_ability(Ab::RIP_TIDE)
        .assert_eq(0);

    // Wait for BKB & Break to expire -> shared Rip Tide counter with Mirror Image illusion (3 Naga + 3 Illusion = 1 proc)!
    s.advance(9.2.s());
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(600.ms());
    let ill = s.illusion(naga, 0);
    let ill1 = s.illusion(naga, 1);
    let ill2 = s.illusion(naga, 2);
    s.unit(ill)
        .at(dotaoss_testkit::arena_offset(120, -100))
        .hold();
    s.unit(ill1).at(arena_east(900)).hold();
    s.unit(ill2).at(arena_east(1000)).hold();
    let mill = s.checkpoint();
    for _ in 0..3 {
        s.hero(naga).attack(foe).until_hit_on(foe);
        s.hero(naga).stop();
    }
    for _ in 0..3 {
        s.unit(ill).attack(foe).until_hit_on(foe);
        s.unit(ill).stop();
    }
    s.observe_damage_since(mill, foe)
        .by_ability(Ab::RIP_TIDE)
        .assert_in(Interval::data(
            "3 Naga + 3 Illusion hits share 6-hit Rip Tide counter",
            59..=62,
        ));
}

#[test]
#[ignore = "pv3 RED: killing Naga Siren while Ensnare is in flight deletes the projectile (live: net still lands and roots foe; dotaoss: net deleted, rooted=false)"]
fn in_flight_ensnare_still_roots_target_when_naga_dies() {
    let (mut s, [naga, ctrl, victim]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(10)
            .skills(&[(Ab::ENSNARE, 4)]),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(10)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(500, 200)
            .level(10)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: a living Naga's Ensnare at 500u lands and roots.
    s.hero(naga).cast_on(Ab::ENSNARE, ctrl).until_cast();
    s.advance(500.ms());
    s.observe(ctrl).rooted.assert_true();

    // Launch Ensnare at victim, then kill Naga while net is mid-flight (~1500 u/s -> 0.33s flight).
    s.hero(naga).refresh_hero(true, true);
    s.hero(naga).cast_on(Ab::ENSNARE, victim).until_cast();
    s.advance(60.ms());
    s.observe(victim).rooted.assert_false();
    s.hero(ctrl)
        .hit(naga, 5000, dotaoss_proto::DamageKind::Pure);
    s.advance(500.ms());

    s.observe(naga).alive.assert_false();
    s.observe(victim).rooted.assert_true();
}

#[test]
fn reel_in_pulls_song_sleeping_ensnared_enemy_without_breaking_channel() {
    let (mut s, [naga, cm]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(18)
            .skills(&[(Ab::ENSNARE, 4), (Ab::SONG_OF_THE_SIREN, 3)]),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(450)
            .level(10)
            .skills(&[(Ab::FREEZING_FIELD, 1)]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(naga).cast_on(Ab::ENSNARE, cm).until_cast();
    s.advance(500.ms());
    s.observe(cm).rooted.assert_true();

    // Song sleeps Ensnared CM, and Reel In still pulls her toward Naga.
    s.hero(naga).cast(Ab::SONG_OF_THE_SIREN).until_cast();
    s.advance(300.ms());
    s.observe(cm).invulnerable.assert_true();
    s.hero(naga).cast(Ab::REEL_IN).until_cast();
    s.advance(800.ms());
    s.observe(cm).pos.assert_outside(arena_east(450), fx(120));
}

/// Parity contract (code audit): breaking real Naga Siren does NOT suppress Rip Tide procs on her unbroken
/// Mirror Image illusions (`naga_siren.rs:374` checks owner's Break state).
#[test]
#[ignore = "pv3 RED: R4-060 breaking real Naga Siren suppresses Rip Tide on her unbroken illusions (naga_siren.rs:374)"]
fn breaking_real_naga_does_not_suppress_unbroken_illusions_rip_tide() {
    let (mut s, [naga, foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(18)
            .skills(&[(Ab::MIRROR_IMAGE, 4), (Ab::RIP_TIDE, 4)])
            .item("item_moon_shard"),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(18)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(700.ms());
    let ill = s.illusion(naga, 0);
    s.unit(ill).at(arena_east(140)).hold();
    // Break ONLY real Naga Siren (NOT the illusion).
    s.hero(naga).break_passives(8.s());
    s.advance(100.ms());
    let m = s.checkpoint();
    s.unit(ill).attack(foe);
    s.advance(4.5.s());
    s.unit(ill).hold();
    let rt_dmg = s
        .events_for(naga)
        .since(m)
        .damaged(foe)
        .by_ability(Ab::RIP_TIDE)
        .total();
    assert!(
        rt_dmg > 0,
        "unbroken Naga illusion must still proc Rip Tide while real Naga is Broken (got {rt_dmg})"
    );
}
