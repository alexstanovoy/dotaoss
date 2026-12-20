//! Split Earth (Q) ranks, 0.35s delay, 1.7s stun, Shard expanding repeats, BKB, dispel,
//! Status Resistance, death persistence, and Kaya drop scenarios for Leshrac.

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{leshrac_passive_vs_axe, leshrac_vs_axe, use_bkb};

#[test]
fn leshrac_split_earth_all_ranks_mana_cd_damage_delay_and_stun_duration() {
    // Split Earth R1..R4:
    // mana: 80/100/120/140, cd: 11s, cast_point: 0.7s, delay: 0.35s, stun: 1.7s,
    // damage: 115/170/225/280 Magical, radius: 150/170/190/210 (+Defilement).
    // L10 Leshrac max_mana = 75 + 53*12 = 711.
    // L1 Axe MR = 27.25% (mult 0.7275 -> 84, 124, 164, 204).
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(10, &[], 350);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lesh).max_mana.assert_eq(711);

    for (mana, exp_dmg) in [(80i32, 84i32), (100, 124), (120, 164), (140, 204)] {
        s.hero(lesh)
            .learn(Ab::SPLIT_EARTH, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(lesh)
            .cast_on(Ab::SPLIT_EARTH, arena_east(350))
            .until_cast();

        s.observe(lesh).mana.assert_in(Interval::data(
            "Split Earth mana remaining from 711",
            (711 - mana)..=(711 - mana + 5),
        ));
        s.observe(lesh)
            .ability(Ab::SPLIT_EARTH)
            .cooldown
            .assert_in(Interval::data("Split Earth 11s CD", 10.7.s()..=11.0.s()));

        // Mid-delay (t = 0.15s < 0.35s): no damage or stun yet!
        s.advance(150.ms());
        s.observe(foe).stunned.assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SPLIT_EARTH)
            .assert_eq(0);

        // Post-detonation (t = 0.50s): damaged & stunned!
        s.advance(350.ms());
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SPLIT_EARTH)
            .assert_in(Interval::data(
                "Split Earth rank Magical damage",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));

        // Stun duration 1.7s: still stunned at +1.40s after impact (t=1.75s), unstunned at +1.95s (t=2.30s)!
        s.advance(1.25.s());
        s.observe(foe).stunned.assert_true();
        s.advance(0.60.s());
        s.observe(foe).stunned.assert_false();
    }
}

#[test]
fn leshrac_split_earth_shard_expanding_repeats_and_death_persistence() {
    // Shard: +2 repeats at 5.0s intervals (t=0.35s, 5.35s, 10.35s), each expanding radius by +45!
    // L10 Leshrac (INT 53 -> +31.8 Defilement):
    // Pulse 1 radius ~242 (+24 hull = 266), Pulse 2 ~287 (+24 = 311), Pulse 3 ~332 (+24 = 356).
    // center_foe at 0u takes all 3 pulses (~612 dmg); ring2_foe at 285u takes pulses 2+3 (~408);
    // ring3_foe at 330u takes pulse 3 only (~204), even if Leshrac dies right after Pulse 1!
    let (mut s, [lesh, center_foe, ring2_foe, ring3_foe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(10)
            .skills(&[(Ab::SPLIT_EARTH, 4)])
            .shard(),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(635) // 285u from east(350): outside pulse 1 (266), inside pulse 2 (311) & 3 (356)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(650, 140) // 331u from east(350), 145u clear of Sven at (635,0): outside pulse 1 & 2, inside pulse 3 (356)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(350))
        .until_cast();

    // After Pulse 1 (t=0.6s): only center_foe hit!
    s.advance(0.6.s());
    s.observe_damage_since(m, center_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Shard Pulse 1 hits center_foe (~204)",
            198..=210,
        ));
    s.observe_damage_since(m, ring2_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_eq(0);
    s.observe_damage_since(m, ring3_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_eq(0);

    // Kill Leshrac after Pulse 1: Pulses 2 and 3 MUST still fire!
    s.set_hp(lesh, 10);
    s.hit(center_foe, lesh, 500, DamageKind::Pure);
    s.wait_death(lesh);

    // After Pulse 2 (t=5.6s): center_foe (2 hits) & ring2_foe (1 hit) damaged; ring3_foe still 0!
    s.advance(5.0.s());
    s.observe_damage_since(m, center_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Shard Pulse 2 hits center_foe (2x ~408)",
            398..=418,
        ));
    s.observe_damage_since(m, ring2_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Shard Pulse 2 expands to hit ring2_foe (~204)",
            198..=210,
        ));
    s.observe_damage_since(m, ring3_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_eq(0);

    // After Pulse 3 (t=10.7s): all three hit!
    s.advance(5.1.s());
    s.observe_damage_since(m, center_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Shard Pulse 3 hits center_foe (3x ~612)",
            598..=626,
        ));
    s.observe_damage_since(m, ring2_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Shard Pulse 3 hits ring2_foe (2x ~408)",
            398..=418,
        ));
    s.observe_damage_since(m, ring3_foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Shard Pulse 3 expands to hit ring3_foe (~204)",
            198..=210,
        ));
}

#[test]
fn leshrac_split_earth_bkb_dispels_and_status_resist() {
    // 1. BKB: Split Earth deals reduced Magical damage (~81) without stunning.
    // 2. Basic Dispel does NOT clear Split Earth stun; Strong Dispel DOES.
    // 3. Status Resistance (S&Y 20% + Spirit Breaker Bulldoze 55% -> 64% SR) cuts 1.7s stun to ~0.61s!
    let (mut s, [lesh, foe, sb]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(10)
            .skills(&[(Ab::SPLIT_EARTH, 4)]),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(1200)
            .level(10)
            .skills(&[(Ab::BULLDOZE, 4)])
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. BKB takes reduced Magical damage (~81) and is NOT stunned.
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(350))
        .until_cast();
    s.advance(0.55.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Split Earth R4 vs BKB 60% MR (~81)",
            78..=85,
        ));

    // 2. Basic Dispel does NOT remove stun; Strong Dispel DOES!
    s.hero(lesh).refresh_hero(true, true);
    s.hero(foe).at(arena_east(1400)).hold();
    s.hero(sb).at(arena_east(350)).hold();
    s.advance(100.ms());
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(350))
        .until_cast();
    s.advance(0.55.s());
    s.observe(sb).stunned.assert_true();
    s.hero(sb).dispel(false, false);
    s.advance(100.ms());
    s.observe(sb).stunned.assert_true();
    s.hero(sb).dispel(true, false);
    s.advance(100.ms());
    s.observe(sb).stunned.assert_false();

    // 3. Status Resist (S&Y + Bulldoze): 1.7s stun shortened to <0.9s (unstunned at +1.0s)!
    s.hero(lesh).refresh_hero(true, true);
    s.hero(sb).cast(Ab::BULLDOZE).until_cast();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(350))
        .until_cast();
    s.advance(0.55.s());
    s.observe(sb).stunned.assert_true();
    s.advance(0.85.s()); // t = 1.05s after impact (bare 1.7s would still be stunned!)
    s.observe(sb).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: Split Earth Shard repeat evaluates Kaya spell amp dynamically at detonation on live (204 after dropping Kaya) vs snapshotted at cast in dotaoss (216)"]
fn leshrac_split_earth_kaya_drop_mid_delay_is_dynamic() {
    // L10 Leshrac max_mana = 711 (+192 Kaya = 903). Kaya = +6% spell amp.
    // Positive control: keeping Kaya through detonation deals 216 in both engines.
    // Dropping Kaya before Shard Pulse 2 (5.0s later): live deals 204 vs dotaoss 216!
    let (mut s, [lesh, foe]) = leshrac_vs_axe(10, &[(Ab::SPLIT_EARTH, 4)], 350);
    s.hero(lesh).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lesh).max_mana.assert_eq(903);

    // Control: keeping Kaya -> ~216.
    let m_ctrl = s.checkpoint();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(350))
        .until_cast();
    s.advance(0.55.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Control: Split Earth with Kaya (~216)",
            213..=219,
        ));

    // Cast Split Earth with Shard, drop Kaya before Pulse 2 (5.0s later!):
    s.advance(2.0.s());
    s.hero(lesh).shard().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(350))
        .until_cast();
    s.advance(0.6.s());
    s.hero(lesh)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(400.ms());
    s.observe(lesh).max_mana.assert_eq(711);
    let m2 = s.checkpoint();
    s.advance(4.7.s());
    // Probe: ~204 if dynamic at Pulse 2, ~216 if snapshotted at cast!
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::SPLIT_EARTH)
        .assert_in(Interval::data(
            "Shard Pulse 2 after dropping Kaya (live 204 vs dotaoss 216)",
            201..=207,
        ));
}
