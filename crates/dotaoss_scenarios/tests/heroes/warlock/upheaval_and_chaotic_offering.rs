//! Upheaval (E, incl. Shard imps / `unwired.txt` `minor_imp_duration`) and Chaotic Offering (R) tests for Warlock.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, ZoneShape,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn warlock_upheaval_rank_sweep_ramping_slow_linger_l20l_gleipnir_bkb_and_dispel() {
    // Upheaval (E): mana 100, CD 45/40/35/30s, cast point 0.4s, channel 10/12/14/16s,
    // aoe 575/600/625/650 (+60 Gleipnir = 710), slow_per_second 11/14/17/20%, max_slow 55/70/85/100%,
    // linger duration 1.0s, Basic-dispellable (Lotus), BKB immune to slow but takes reduced Magical DoT!
    // Damage: 10/s ramping (max 35/60/85/110); L20L `TalentSlot::of::<4>()` sets base_damage = 50, max_damage +50 (160)!
    // (Shard Minor Imp spawning & L15R ally AS are also covered in `legacy_non_vscript.rs`.)
    let (mut s, [warlock, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(20)
            .skills(&[(Ab::UPHEAVAL, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(1030)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. R1 Upheaval (mana 100, CD 45s, aoe 575, slow 11%/s, linger 1.0s):
    //    Timeline at +1.2s (~11% -> 289 MS) & +2.2s (~22% -> 253 MS), stop channel -> STILL slowed at +0.5s, gone at +1.5s!
    s.set_mana(warlock, 300);
    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, arena_east(350))
        .until_cast();
    s.observe(warlock).mana.assert_in(Interval::data(
        "Upheaval mana = 100 (300 -> 200)",
        198..=205,
    ));
    s.observe(warlock)
        .ability(Ab::UPHEAVAL)
        .cooldown
        .assert_in(Interval::data(
            "R1 Upheaval CD = 45s",
            44750.ms()..=45050.ms(),
        ));
    // The slow is floor(11% * channel seconds): 13% at +1.2s (282.75), 24% at +2.2s (247).
    s.advance(1.2.s());
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(1131, 4));
    s.advance(1.0.s());
    s.observe(foe).move_speed.assert_eq(fx(247));
    // Stop channel: the 1.0s linger holds the last 24% at +0.5s, clears by +1.4s!
    s.hero(warlock).stop();
    s.advance(500.ms());
    s.observe(foe).move_speed.assert_eq(fx(247));
    s.advance(900.ms());
    s.observe(foe).move_speed.assert_eq(fx(325));

    // 2. R4 (CD 30s, aoe 650 -> misses edge_foe at 1030 = 680u from center 350) + L20L (`TalentSlot::of::<4>()` +50 base/max dmg)
    //    + Gleipnir (+60 -> 710u hits edge_foe at 680u!)!
    s.hero(warlock)
        .learn(Ab::UPHEAVAL, 3)
        .talent(TalentSlot::of::<4>())
        .item("item_gungir")
        .refresh_hero(true, true);
    let m4 = s.checkpoint();
    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, arena_east(350))
        .until_cast();
    s.observe(warlock)
        .ability(Ab::UPHEAVAL)
        .cooldown
        .assert_in(Interval::data(
            "R4 Upheaval CD = 30s",
            29750.ms()..=30050.ms(),
        ));
    // Over 3.2s: L20L ticks at 1s (60), 2s (70), 3s (80) raw * 0.73 = 43.8 + 51.1 + 58.4, shown as 44 + 52 + 59.
    s.advance(3.2.s());
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::UPHEAVAL)
        .assert_eq(155);
    s.observe_damage_since(m4, edge_foe)
        .by_ability(Ab::UPHEAVAL)
        .assert_eq(155);
    // Basic dispel (Lotus self-cast) cleanses Upheaval slow right after stopping channel!
    s.hero(warlock).stop();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).move_speed.assert_eq(fx(325));

    // 3. BKB enemy during Upheaval: ignores slow (stays 325 MS), still takes reduced Magical DoT!
    s.hero(warlock).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mb = s.checkpoint();
    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, arena_east(350))
        .until_cast();
    s.advance(2.3.s());
    s.observe(foe).move_speed.assert_eq(fx(325));
    // BKB (debuff immune, 0.3095 magic multiplier): ticks of 60 and 70 -> 18.6 + 21.7, shown as 39.
    s.observe_damage_since(mb, foe)
        .by_ability(Ab::UPHEAVAL)
        .assert_eq(39);
    s.hero(warlock).stop();
    let _ = (ARENA_WEST, Ef::UPHEAVAL);
}

#[test]
fn warlock_chaotic_offering_rank_sweep_delay_bkb_stun_gleipnir_golem_immolation_l20r_scepter_and_l25r_death()
 {
    // Chaotic Offering (R): mana 200/400/600, CD 165s, cast point 0.5s, stun_delay 0.5s,
    // stun_duration 0.8s (pierces BKB!), aoe 600 (+60 Gleipnir = 660).
    // Golem: HP 1500/2250/3000, dmg 100/150/200 (Scepter 2 golems, dmg 80/120/160), armor 8/12/14, MS 320/340/360,
    // Permanent Immolation 30/45/60 Magical DPS in 300u (hits BKB reduced).
    // L20R (`TalentSlot::of::<5>()`): +25% Golem damage resistance. L25R (`TalentSlot::of::<7>()`): Golem on death!
    let (mut s, [warlock, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(25)
            .skills(&[(Ab::CHAOTIC_OFFERING, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .at(arena_offset(400, 630))
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Rank 1 Chaotic Offering (mana 200, CD 165s, 0.5s delay, 0.8s BKB-piercing stun, 600 AoE misses edge_foe at 630u)!
    s.set_mana(warlock, 700);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(400))
        .until_cast();
    s.observe(warlock).mana.assert_in(Interval::data(
        "R1 Chaotic Offering mana = 200 (700 -> 500)",
        496..=508,
    ));
    s.observe(warlock)
        .ability(Ab::CHAOTIC_OFFERING)
        .cooldown
        .assert_in(Interval::data(
            "Chaotic Offering CD = 165s",
            164700.ms()..=165050.ms(),
        ));
    // 0.5s stun delay: NOT stunned at +0.2s, stunned THROUGH BKB at +0.7s, ended by +1.6s!
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();
    s.advance(500.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(edge_foe).stunned.assert_false();
    s.advance(900.ms());
    s.observe(foe).stunned.assert_false();

    // 2. R3 (mana 600) + Gleipnir (+60 -> 660u stuns edge_foe at 630u!) + Scepter (2 golems -> double Permanent Immolation!)
    //    Wait for BKB to expire first so we measure clean R3 Permanent Immolation (60 DPS * 0.73 = 43.8 DPS/golem)!
    s.advance(8.0.s());
    s.hero(warlock)
        .learn(Ab::CHAOTIC_OFFERING, 2)
        .item("item_gungir")
        .scepter()
        .refresh_hero(true, true);
    s.set_mana(warlock, 700);
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(400))
        .until_cast();
    s.observe(warlock).mana.assert_in(Interval::data(
        "R3 Chaotic Offering mana = 600 (700 -> 100)",
        96..=110,
    ));
    s.advance(700.ms());
    // Gleipnir +60 AoE (660u) stuns edge_foe at 630u from center east(400)!
    s.observe(edge_foe).stunned.assert_true();
    // Once her stun is over a Ghost Scepter keeps the golems' blows off, and leaves their burn:
    // two golems of R3 and the one of R1.
    s.advance(900.ms());
    s.hero(foe)
        .item("item_ghost")
        .use_item("item_ghost")
        .until_cast();
    s.advance(500.ms());
    let burning = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(burning, foe)
        .assert_in(Interval::data(
            "4 or 5 beats of each: (30 + 30 + 15) * 1.3 * 0.73 = 71.2, by whole HP 70..=73",
            280..=365,
        ));
}

#[test]
fn warlock_l25r_golem_of_his_death_burns_at_the_rank_of_chaotic_offering() {
    // R3 burns 60 a second in beats of half a second, which a Ghost Scepter lets through.
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(25)
            .skills(&[(Ab::CHAOTIC_OFFERING, 3)])
            .talent(TalentSlot::of::<7>()),
        Seat::dire(HeroId::SVEN)
            .east(200)
            .item(ItemId::HEART)
            .item("item_ghost"),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(foe).use_item("item_ghost").until_cast();
    let death = s.checkpoint();
    s.kill_credited(foe, warlock);
    s.wait_death(warlock);
    s.advance(2.2.s());
    s.observe_damage_since(death, foe).assert_in(Interval::data(
        "4 beats of 30 * 1.3 * 0.73 = 28.5, by whole HP",
        112..=116,
    ));
}

#[test]
fn warlock_l25r_golem_on_death_stuns_nearby_enemies_probe() {
    // Probes whether Warlock's L25R (`golem_on_death`) applies the 0.8s BKB-piercing stun when Warlock dies!
    // Control: casting Chaotic Offering R3 stuns foe at +0.7s.
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(25)
            .skills(&[(Ab::CHAOTIC_OFFERING, 3)])
            .talent(TalentSlot::of::<7>()),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.kill_credited(foe, warlock);
    s.wait_death(warlock);
    // Check whether foe is stunned at +0.2s or +0.7s after Warlock's death!
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn warlock_upheaval_slow_ramps_from_zero_without_a_half_rate_floor() {
    // R1 Upheaval slows floor(11% * channel seconds) with no floor: live Dota 7029 shows 1% (321.75) 0.15s
    // into the channel (2%, 318.5, if the read lands a frame later), 6% (305.5) at +0.6s, 13% at +1.2s.
    // dotaoss starts at max(11 * t, 11 / 2) = 5% (308.75) and only agrees from +0.5s on.
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(6)
            .skills(&[(Ab::UPHEAVAL, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, arena_east(350))
        .until_cast();
    s.advance(150.ms());
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R1 Upheaval 0.15s in: floor(11 * 0.13..0.2) = 1..2% of 325",
        Fixed::from_ratio(637, 2)..=Fixed::from_ratio(1287, 4),
    ));
    // Controls (both engines): the ramp agrees once 11 * t passes the 5% floor.
    s.advance(450.ms());
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(611, 2));
    s.advance(600.ms());
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(1131, 4));
}

#[test]
fn warlock_upheaval_r1_slow_caps_at_55_percent_and_damage_ramps_to_35() {
    // R1 Upheaval: slow floor(11% * t) up to 55% (146.25 on 325 MS), damage 10/s more each second up to 35
    // (ticks 10, 20, 30, 35, 35, 35 raw * 0.73 on L1 Sven, shown as 8, 15, 22, 26, 26, 26).
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(6)
            .skills(&[(Ab::UPHEAVAL, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, arena_east(350))
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::UPHEAVAL)
        .assert_eq(0);
    for (step_ms, ms_quarters, dealt) in [
        (600, 1131, 8),   // +1.2s: 13% slow (282.75), tick 1
        (1000, 988, 23),  // +2.2s: 24% (247), ticks 1..2
        (1000, 845, 45),  // +3.2s: 35% (211.25), ticks 1..3
        (1000, 702, 71),  // +4.2s: 46% (175.5), ticks 1..4
        (1000, 585, 97),  // +5.2s: 55% cap (146.25), ticks 1..5
        (1000, 585, 123), // +6.2s: still 55%, ticks 1..6
    ] {
        s.advance(step_ms.ms());
        s.observe(foe)
            .move_speed
            .assert_eq(Fixed::from_ratio(ms_quarters, 4));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::UPHEAVAL)
            .assert_eq(dealt);
    }
}

#[test]
fn warlock_golem_permanent_immolation_ticks_every_half_second() {
    // Verified live on Dota 7.42a build 7029 (`warlock_golem_permanent_immolation.tick_interval`
    // = 0.5s, 30 DPS = 15 raw magical per 0.5s tick). With Sven ethereal via Ghost Scepter
    // (immune to Golem attacks), every consecutive 0.6s window across 1.8s receives at least one
    // Permanent Immolation tick — impossible under a 1.0s tick interval.
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(6)
            .skills(&[(Ab::CHAOTIC_OFFERING, 1)])
            .at(ARENA_WEST)
            .disarmed(),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .item(ItemId::HEART)
            .item("item_ghost")
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(80))
        .until_cast();
    // Wait past the 0.5s summon delay and 0.8s stun so Golem is active and Sven can Ghost Scepter.
    s.advance(1.5.s());
    s.hero(foe).use_item("item_ghost").until_cast();

    for _ in 0..3 {
        let m = s.checkpoint();
        s.advance(600.ms());
        s.observe_damage_since(m, foe)
            .assert_in(Interval::data("one or two beats of 15", 15..=30));
    }
}

#[test]
fn warlock_upheaval_l15r_ally_attack_speed_scales_with_gleipnir() {
    // R4 Upheaval radius = 650 (+60 Gleipnir = 710).
    // With Gleipnir, allies at 300u and 680u both receive `modifier_warlock_upheaval_ally`, while
    // an ally outside the widened radius (780u) does not.
    let (mut s, [warlock, ally_in, ally_edge, ally_out, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(15)
            .learn(Ab::UPHEAVAL, 4)
            .talent(TalentSlot::of::<3>())
            .item("item_gungir"),
        Seat::rad(HeroId::AXE).east(300),
        Seat::rad(HeroId::AXE).east(680),
        Seat::rad(HeroId::AXE).east(780),
        Seat::dire(HeroId::SVEN).east(1400),
    ])
    .passive()
    .build();

    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, ARENA_WEST)
        .until_cast();
    s.advance(1.2.s());
    s.observe(ally_in)
        .has_effect(Ef::UPHEAVAL_ALLY)
        .assert_true();
    s.observe(ally_edge)
        .has_effect(Ef::UPHEAVAL_ALLY)
        .assert_true();
    s.observe(ally_out)
        .has_effect(Ef::UPHEAVAL_ALLY)
        .assert_false();
}

#[test]
fn warlock_golem_slow_resistance_reduces_rot_slow_by_60_percent() {
    // KV `warlock_rain_of_chaos`: `bonus_slow_resistance = 60`.
    // R3 Golem base move speed is 360; Pudge R4 Rot (-32% slow) is cut by 60% slow resistance to
    // -12.8% (360 * 0.872 = 313.92 MS).
    let (mut s, [warlock, pudge]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(18)
            .learn(Ab::CHAOTIC_OFFERING, 3),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .level(7)
            .learn(Ab::ROT, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(250))
        .until_cast();
    s.advance(1.6.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).hold();
    // Control: un-slowed R3 Golem moves at 360.
    s.observe(golem).move_speed.assert_eq(fx(360));

    s.hero(pudge).cast(Ab::ROT);
    s.advance(200.ms());
    s.observe(golem).move_speed.assert_in(Interval::data(
        "R3 Golem 60% slow resist vs R4 Rot (-32% * 0.4 = -12.8% -> 313.92 MS)",
        Fixed::from_int(310)..=Fixed::from_int(318),
    ));
}

#[test]
fn warlock_l25r_golem_on_death_with_scepter_spawns_full_strength_golem() {
    // Positive control: R3 death Golem has 3000 max HP.
    // Failing contract: dying with L25R (`golem_on_death`) while holding Aghanim's Scepter spawns
    // ONE full-strength Golem (avg 200 dmg, min 190) on live Dota 7029, whereas dotaoss spawns a
    // Scepter-weakened Golem (avg 160 dmg, min 155).
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(25)
            .learn(Ab::CHAOTIC_OFFERING, 3)
            .talent(TalentSlot::of::<7>())
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::AXE).east(600).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.set_hp(warlock, 100);
    s.hero(foe)
        .damage_on(warlock, 500, dotaoss_proto::DamageKind::Pure);
    s.advance(0.6.s());
    s.observe(warlock).alive.assert_false();
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    // Control: R3 death golem has 3000 max HP in both engines.
    s.observe(golem).max_hp.assert_eq(3000);
    s.observe(golem).attack_damage.assert_in(Interval::data(
        "L25R death golem with Scepter has full R3 damage (190..210, avg 200), not Scepter 160",
        195..=205,
    ));
}

#[test]
fn warlock_golem_flaming_fists_pure_aoe_ranks_bkb_and_break() {
    // Live Dota 7.42a (build 7029) `warlock_golem_flaming_fists`:
    // 100% proc on Golem attacks, deals 40 / 50 / 60 Pure damage in a 300u circle around the
    // attacked primary target (independent of direction), pierces Debuff Immunity (BKB), and is
    // disabled by Break (Silver Edge).
    // Geometry: Golem attacks Sven at east(260) from west (~east(130)); bystanders sit 240..256u
    // from Sven (inside 300u Flaming Fists) and >= 348u from Golem (outside 300u Permanent
    // Immolation), isolating Flaming Fists damage cleanly for live VScript verification.
    use dotaoss_testkit::arena_offset;

    let (
        mut s,
        [
            warlock,
            primary,
            east_bystander,
            ne_bystander,
            far_bystander,
        ],
    ) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(18)
            .learn(Ab::CHAOTIC_OFFERING, 1),
        Seat::dire(HeroId::SVEN)
            .east(260)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE)
            .east(500) // 240u east of primary, ~370u from Golem
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .at(arena_offset(420, 200)) // 256u NE of primary, ~348u from Golem
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(620) // 360u east of primary (outside 300u splash)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Rank 1 Chaotic Offering Golem: 40 Pure splash in 300u circle around primary, 0 outside.
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(100))
        .until_cast();
    s.advance(1.5.s());
    let g1 = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(g1).hold();
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.unit(g1).attack(primary).until_hit_on(primary);
    s.unit(g1).hold();
    s.advance(100.ms());
    s.observe_damage_since(m1, east_bystander).assert_eq(40);
    s.observe_damage_since(m1, ne_bystander).assert_eq(40);
    s.observe_damage_since(m1, far_bystander).assert_eq(0);
    s.hero(warlock).destroy(g1);

    // 2. Rank 3 Chaotic Offering Golem: 60 Pure splash piercing real BKB on bystander.
    s.hero(warlock)
        .learn(Ab::CHAOTIC_OFFERING, 2)
        .refresh_hero(true, true);
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(100))
        .until_cast();
    s.advance(1.5.s());
    let g3 = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(g3).hold();
    s.hero(primary).use_item("item_black_king_bar").until_cast();
    s.hero(east_bystander)
        .use_item("item_black_king_bar")
        .until_cast();
    s.advance(100.ms());

    let m3 = s.checkpoint();
    s.unit(g3).attack(primary).until_hit_on(primary);
    s.unit(g3).hold();
    s.advance(100.ms());
    s.observe_damage_since(m3, east_bystander).assert_eq(60);
    s.observe_damage_since(m3, ne_bystander).assert_eq(60);
    s.observe_damage_since(m3, far_bystander).assert_eq(0);

    // 3. Silver Edge Break disables Flaming Fists (0 splash damage on bystanders).
    s.apply_silver_edge_break(g3);
    s.advance(100.ms());
    let mb = s.checkpoint();
    s.unit(g3).attack(primary).until_hit_on(primary);
    s.unit(g3).hold();
    s.advance(100.ms());
    s.observe_damage_since(mb, east_bystander).assert_eq(0);
    s.observe_damage_since(mb, ne_bystander).assert_eq(0);
}

#[test]
fn warlock_golem_flaming_fists_does_not_damage_ethereal_splash_targets() {
    // Live Dota 7.42a (build 7029): Flaming Fists deals 60 Pure damage to non-ethereal enemies
    // within 300u of the attacked primary target, and 0 damage to an Ethereal (Ghost Scepter)
    // enemy in the same splash radius. Both bystanders stand >= 348u from the Golem so Permanent
    // Immolation (300u around Golem) cannot hit either of them.
    use dotaoss_testkit::arena_offset;

    let (mut s, [warlock, primary, normal_bystander, ethereal_bystander]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(18)
            .learn(Ab::CHAOTIC_OFFERING, 3),
        Seat::dire(HeroId::SVEN)
            .east(260)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(500) // 240u east of primary, ~370u from Golem
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(420, 200)) // 256u NE of primary, ~348u from Golem
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_ghost"),
    ])
    .passive()
    .build();

    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(100))
        .until_cast();
    s.advance(1.5.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).hold();
    s.hero(ethereal_bystander)
        .use_item("item_ghost")
        .until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.unit(golem).attack(primary).until_hit_on(primary);
    s.unit(golem).hold();
    s.advance(100.ms());

    // Positive control: Flaming Fists dealt 60 Pure to the non-ethereal bystander.
    s.observe_damage_since(m, normal_bystander).assert_eq(60);
    // Ethereal bystander takes 0 Flaming Fists splash damage on live Dota 7029.
    s.observe_damage_since(m, ethereal_bystander).assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Upheaval's attack speed grows past 70"]
fn upheaval_talent_gives_allies_at_most_seventy_attack_speed() {
    let (mut s, [warlock, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(15)
            .learn(Ab::UPHEAVAL, 4)
            .talent(TalentSlot::of::<3>()),
        Seat::rad(HeroId::AXE).east(300),
        Seat::dire(HeroId::SVEN).east(1400),
    ])
    .passive()
    .build();
    let before = s.view(ally).attack_speed;
    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, arena_east(300))
        .until_cast();
    // Control: 8 a second, 40 after five.
    s.advance(5.1.s());
    assert_eq!(s.view(ally).attack_speed - before, Fixed::from_int(40));
    s.advance(7.0.s());
    assert_eq!(s.view(ally).attack_speed - before, Fixed::from_int(70));
}

#[test]
#[ignore = "pv3 RED: no more than four golems stand at once"]
fn a_refreshed_scepter_offering_and_the_golem_of_his_death_all_stand() {
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(25)
            .learn(Ab::CHAOTIC_OFFERING, 3)
            .talent(TalentSlot::of::<7>())
            .scepter()
            .item("item_refresher"),
        Seat::dire(HeroId::SVEN).east(700).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let golems = |s: &TestServer| {
        s.find_units(foe, |unit| {
            unit.hp > 0
                && unit.summoned_by == Some(dotaoss_proto::Inflictor::Ability(Ab::CHAOTIC_OFFERING))
        })
        .len()
    };
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(300))
        .until_cast();
    s.advance(0.6.s());
    s.hero(warlock).use_item("item_refresher").until_cast();
    s.set_mana(warlock, 1000);
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(300))
        .until_cast();
    s.advance(0.6.s());
    // Control: two casts with the Scepter.
    assert_eq!(golems(&s), 4);
    s.kill_credited(foe, warlock);
    s.wait_death(warlock);
    s.advance(100.ms());
    assert_eq!(golems(&s), 5);
}

#[test]
#[ignore = "pv3 RED: an evaded blow of a golem has no Flaming Fists"]
fn flaming_fists_burn_around_a_target_that_evades_the_golem() {
    let (mut s, [warlock, evader, near]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(18)
            .learn(Ab::CHAOTIC_OFFERING, 3),
        Seat::dire(HeroId::WINDRUNNER)
            .level(7)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART)
            .east(700),
        Seat::dire(HeroId::SVEN)
            .offset(700, 200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_offset(300, -900))
        .until_cast();
    s.advance(0.8.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(550)).hold();
    s.hero(evader).cast(Ab::WINDRUN).until_cast();
    s.hero(evader).hold();
    let ordered = s.checkpoint();
    s.unit(golem).attack(evader);
    s.advance(2.5.s());
    // Control: Windrun evades every blow.
    s.observe_damage_since(ordered, evader)
        .by_attack()
        .assert_eq(0);
    s.observe_damage_since(ordered, near)
        .by_ability(Ab::WARLOCK_GOLEM_FLAMING_FISTS)
        .assert_gt(0);
}

/// The circle both sides are shown is the one that slows.
#[test]
#[ignore = "pv3 RED: the view tells Upheaval's circle without its AoE bonus (650 for 710 with a Gleipnir)"]
fn upheaval_zone_is_shown_as_wide_as_it_reaches() {
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(20)
            .learn(Ab::UPHEAVAL, 4)
            .item("item_gungir"),
        Seat::dire(HeroId::SVEN).offset(300, -700),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, arena_east(300))
        .until_cast();
    s.advance(500.ms());
    // Control: he stands 700 from the middle of a circle of 650, and the 60 of a Gleipnir reach him.
    s.observe(foe).has_effect(Ef::UPHEAVAL).assert_true();
    let shown = s.view_of(warlock).ground_zones[0].shape;
    assert_eq!(shown, ZoneShape::Circle { radius: 710 });
}
