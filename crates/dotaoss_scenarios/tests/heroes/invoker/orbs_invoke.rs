//! Base stats, level growth, Quas/Wex/Exort orbs, L20R double orb passives, and Invoke tests.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

use super::{E, Q, W, fx, invoke_orbs, invoker_passive_vs, press_invoke, press_orb};

#[test]
fn invoker_base_stats_level_growth_and_invoke_innate_at_l1() {
    // Base stats (build 7029): INT primary, STR 19 (+2.5), AGI 14 (+2.0), INT 22 (+4.0),
    // base armor -1, base HP 200 (+20/STR), base mana 75 (+12/INT), base dmg 19..=25, MS 280.
    // L1: HP = 200 + 19*20 = 580, Mana = 75 + 22*12 = 339, Armor = -1 + 14/6 = 4/3, avg dmg = 44.
    let (mut s, [inv, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(900),
    ])
    .passive()
    .build();

    s.observe(inv).max_hp.assert_eq(580);
    s.observe(inv).max_mana.assert_eq(339);
    s.observe(inv).move_speed.assert_eq(fx(280));
    s.observe(inv)
        .armor
        .assert_ratio(4, 3, "L1 armor -1 + 14/6 = 4/3");
    s.observe(inv).attack_damage.assert_eq(44);
    s.observe(inv).ability(Ab::INVOKE).level.assert_eq(1);

    // L11 (+10 levels): STR 44 (HP 1080), AGI 34 (armor 28/6), INT 62 (mana 819, avg dmg 84).
    s.hero(inv).level(11);
    s.observe(inv).max_hp.assert_eq(1080);
    s.observe(inv).max_mana.assert_eq(819);
    s.observe(inv)
        .armor
        .assert_ratio(28, 6, "L11 armor -1 + 34/6 = 28/6");
    s.observe(inv).attack_damage.assert_eq(84);

    // L21 (+20 levels): STR 69 (HP 1580), AGI 54 (armor 8.0), INT 102 (mana 1299, avg dmg 124).
    s.hero(inv).level(21);
    s.observe(inv).max_hp.assert_eq(1580);
    s.observe(inv).max_mana.assert_eq(1299);
    s.observe(inv).armor.assert_in(Interval::data(
        "L21 armor -1 + 54/6 = 8.0",
        fx(8) - Fixed::from_ratio(1, 100)..=fx(8) + Fixed::from_ratio(1, 100),
    ));
    s.observe(inv).attack_damage.assert_eq(124);
}

#[test]
fn invoker_orb_passive_attributes_and_active_three_orb_ring() {
    // Each orb level grants +1 STR (Quas), +1 AGI (Wex), +1 INT (Exort) passively.
    // Active instances (max 3 FIFO):
    //   Quas R1..R8: +1..+8 HP/s per orb
    //   Wex  R1..R8: +0.6%..+4.8% MS & +1..+8 AS per orb
    //   Exort R1..R8: +2..+16 dmg per orb
    let (mut s, [inv, _]) = invoker_passive_vs(HeroId::SVEN, 900, 25, &[]);
    // L25 with 0 orb levels: STR 79 (HP 1780), AGI 62, INT 118 (mana 1491, avg dmg 140).
    s.observe(inv).max_hp.assert_eq(1780);
    s.observe(inv).max_mana.assert_eq(1491);
    s.observe(inv).attack_damage.assert_eq(140);
    s.observe(inv).move_speed.assert_eq(fx(280));

    // Learn Q8/W8/E8 -> +8 STR (+160 HP -> 1940), +8 AGI, +8 INT (+96 mana -> 1587, +8 dmg -> 148).
    s.hero(inv).skills(&[(Q, 8), (W, 8), (E, 8)]);
    s.observe(inv).max_hp.assert_eq(1940);
    s.observe(inv).max_mana.assert_eq(1587);
    s.observe(inv).attack_damage.assert_eq(148);
    s.observe(inv).move_speed.assert_eq(fx(280));

    // Cast 3x Exort (R8): +3 * 16 = +48 dmg -> 196.
    for _ in 0..3 {
        press_orb(&mut s, inv, E);
    }
    s.observe(inv)
        .has_effect(Ef::INVOKER_EXORT_INSTANCE)
        .assert_true();
    s.observe(inv).attack_damage.assert_eq(196);

    // Cast 1x Wex (R8): pushes 1 Exort out -> 2x Exort (180 dmg), 1x Wex (+4.8% MS -> 293.44).
    press_orb(&mut s, inv, W);
    s.observe(inv).attack_damage.assert_eq(180);
    s.observe(inv)
        .move_speed
        .assert_ratio(280 * 1048, 1000, "1x Wex 8 (+4.8% MS)");

    // Cast 2 more Wex (3x Wex 8): 0 Exort (148 dmg), +14.4% MS (320.32).
    press_orb(&mut s, inv, W);
    press_orb(&mut s, inv, W);
    s.observe(inv).attack_damage.assert_eq(148);
    s.observe(inv)
        .move_speed
        .assert_ratio(280 * 1144, 1000, "3x Wex 8 (+14.4% MS)");

    // Cast 3x Quas (R8): +24 HP/s regen + base 8.95 = 32.95 HP/s -> over 2.0s gains ~66 HP.
    for _ in 0..3 {
        press_orb(&mut s, inv, Q);
    }
    s.observe(inv)
        .has_effect(Ef::INVOKER_QUAS_INSTANCE)
        .assert_true();
    s.observe(inv).move_speed.assert_eq(fx(280));
    s.set_hp(inv, 500);
    s.advance(2.s());
    s.observe(inv).hp.assert_in(Interval::data(
        "3x Quas 8 regen over 2s (~66 HP)",
        563..=569,
    ));
}

#[test]
fn invoker_l20r_talent_doubles_orb_active_bonuses_retroactively() {
    // L20R (`TalentSlot::of::<5>()`): 2x Quas/Wex/Exort passive orb instance effects.
    // Learning L20R AFTER orbs are already active updates them immediately.
    let (mut s, [inv, _]) = invoker_passive_vs(HeroId::SVEN, 900, 25, &[(Q, 8), (W, 8), (E, 8)]);

    // 3x Exort 8 before talent: 148 + 48 = 196 dmg.
    for _ in 0..3 {
        press_orb(&mut s, inv, E);
    }
    s.observe(inv).attack_damage.assert_eq(196);

    // Learning L20R retroactively: dotaoss updates already-active Exort orbs immediately (196 -> 244),
    // while live Dota 7029 leaves pre-existing orb instances at 196 until orbs are re-pressed.
    s.hero(inv).talent(TalentSlot::of::<5>());
    s.advance(100.ms());
    s.observe(inv).max_mana.assert_eq(1587);
    s.observe(inv)
        .attack_damage
        .expect_dota_bug(
            "invoker_l20r_stale_active_orbs",
            "Dota 7029 does not refresh pre-existing orb instances on L20R learn until re-pressed",
        )
        .assert_eq(244);

    // Re-pressing 3x Exort after L20R gives 244 in BOTH engines.
    for _ in 0..3 {
        press_orb(&mut s, inv, E);
    }
    s.observe(inv).attack_damage.assert_eq(244);

    // 3x Wex 8 with L20R: 3 * 9.6% = +28.8% MS (280 * 1.288 = 360.64).
    for _ in 0..3 {
        press_orb(&mut s, inv, W);
    }
    s.observe(inv)
        .move_speed
        .assert_ratio(280 * 1288, 1000, "3x Wex 8 + L20R (+28.8% MS)");

    // 3x Quas 8 with L20R: +48 HP/s + base 8.95 = 56.95 HP/s -> over 2.0s gains ~114 HP.
    for _ in 0..3 {
        press_orb(&mut s, inv, Q);
    }
    s.set_hp(inv, 500);
    s.advance(2.s());
    s.observe(inv).hp.assert_in(Interval::data(
        "3x Quas 8 + L20R over 2s (~114 HP)",
        611..=617,
    ));
}

#[test]
fn invoker_orbs_persist_through_death_and_survive_break() {
    // Active orb instances persist through death & respawn, and are NOT disabled by Break (Viper Strike).
    let (mut s, [inv, viper]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)]),
        Seat::dire(HeroId::VIPER)
            .level(18)
            .skills(&[(Ab::VIPER_STRIKE, 3)])
            .east(350),
    ])
    .passive()
    .build();

    for _ in 0..3 {
        press_orb(&mut s, inv, E);
    }
    s.observe(inv).attack_damage.assert_eq(196);

    // Break via Viper Strike: orb active +48 dmg & passive +8 STR/INT remain intact.
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, inv).until_cast();
    s.advance(800.ms());
    s.observe(inv).broken.assert_true();
    s.observe(inv).attack_damage.assert_eq(196);
    s.observe(inv).max_hp.assert_eq(1940);
    s.observe(inv).max_mana.assert_eq(1587);

    // Die & respawn: 3x Exort +48 dmg persists after respawn.
    s.hero(inv).suicide();
    s.wait_death(inv);
    s.hero(inv).respawn();
    s.advance(100.ms());
    s.hero(inv).at(ARENA_WEST);
    s.advance(200.ms());
    s.observe(inv).attack_damage.assert_eq(196);
}

#[test]
fn invoker_invoke_cooldown_scaling_all_ranks_octarine_and_fewer_than_three_orbs() {
    // Invoke base CD = 7.0s - 0.3s * (Q + W + E), 0 mana.
    // - 1/1/1 (3 levels): 6.1s.
    // - 4/4/4 (12 levels): 3.4s; with Octarine Core (-20% CDR in 7.42a): 2.72s.
    // - 7/7/7 (21 levels): 0.7s.
    // - 8/8/8 (24 levels): 0.0s (7.0 - 7.2 -> 0s).
    // Casting Invoke with < 3 orbs leaves slots unchanged and still triggers Invoke CD.
    let (mut s, [inv, _]) = invoker_passive_vs(HeroId::SVEN, 900, 25, &[(Q, 1), (W, 1), (E, 1)]);

    // < 3 orbs starts Invoke CD (6.1s; observed 100ms later -> ~6.0s).
    press_orb(&mut s, inv, Q);
    press_invoke(&mut s, inv);
    s.observe(inv)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_in(Interval::data(
            "1/1/1 <3 orbs Invoke CD ~6.0s",
            5850.ms()..=6120.ms(),
        ));

    // 1/1/1 full invoke: 6.1s CD, 0 mana cost.
    s.hero(inv).refresh_hero(true, true);
    s.set_mana(inv, 400);
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, Q);
    press_invoke(&mut s, inv);
    s.observe(inv)
        .mana
        .assert_in(Interval::data("Invoke costs 0 mana", 400..=406));
    s.observe(inv)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_in(Interval::data(
            "1/1/1 Invoke CD ~6.0s",
            5850.ms()..=6120.ms(),
        ));

    // 4/4/4 (12 levels): 7.0 - 3.6 = 3.4s (~3.3s after 100ms).
    s.hero(inv)
        .skills(&[(Q, 3), (W, 3), (E, 3)])
        .refresh_hero(true, true);
    press_orb(&mut s, inv, W);
    press_orb(&mut s, inv, W);
    press_orb(&mut s, inv, W);
    press_invoke(&mut s, inv);
    s.observe(inv)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_in(Interval::data(
            "4/4/4 Invoke CD ~3.3s",
            3150.ms()..=3420.ms(),
        ));

    // Octarine Core (-20% CDR) on 4/4/4: 3.4 * 0.80 = 2.72s (~2.62s after 100ms).
    s.hero(inv)
        .item(ItemId::OCTARINE_CORE)
        .refresh_hero(true, true);
    press_orb(&mut s, inv, E);
    press_orb(&mut s, inv, E);
    press_orb(&mut s, inv, E);
    press_invoke(&mut s, inv);
    s.observe(inv)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_in(Interval::data(
            "4/4/4 + Octarine CD ~2.62s",
            2480.ms()..=2750.ms(),
        ));

    // 7/7/7 (21 levels) without Octarine: 7.0 - 6.3 = 0.7s (~0.6s after 100ms).
    s.hero(inv)
        .drop_item(ItemId::OCTARINE_CORE, ARENA_WEST)
        .skills(&[(Q, 3), (W, 3), (E, 3)])
        .refresh_hero(true, true);
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, W);
    press_invoke(&mut s, inv);
    s.observe(inv)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_in(Interval::data("7/7/7 Invoke CD ~0.6s", 450.ms()..=720.ms()));

    // 8/8/8 (24 levels): 7.0 - 7.2 -> 0.0s CD (immediately ready!).
    s.hero(inv)
        .skills(&[(Q, 1), (W, 1), (E, 1)])
        .refresh_hero(true, true);
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, W);
    press_orb(&mut s, inv, E);
    press_invoke(&mut s, inv);
    s.observe(inv)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn invoker_invoke_slot_rotation_free_reinvoke_and_hidden_cooldown_tick() {
    // 1. Invoking an already-invoked spell (front or back slot) puts Invoke on 0s CD.
    // 2. Rotating Cold Snap out of the 2 slots keeps its cooldown ticking while hidden.
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 500, 25, &[(Q, 4), (W, 4), (E, 4)]);

    // Invoke Cold Snap (slot 1), then EMP -> [EMP, Cold Snap].
    invoke_orbs(&mut s, inv, [Q, Q, Q]);
    invoke_orbs(&mut s, inv, [W, W, W]);
    s.hero(inv).refresh_hero(true, true);

    // Cast Cold Snap (19s CD), then re-invoke Cold Snap (back slot -> front slot): FREE (0s Invoke CD)!
    s.hero(inv).cast_on(Ab::COLD_SNAP, foe).until_cast();
    s.observe(inv)
        .ability(Ab::COLD_SNAP)
        .cooldown
        .assert_in(Interval::data(
            "Cold Snap initial CD 19s",
            18750.ms()..=19050.ms(),
        ));
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, Q);
    press_invoke(&mut s, inv);
    s.observe(inv)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_eq(0.ms());
    // Re-invoke front-slot Cold Snap again -> still FREE!
    press_invoke(&mut s, inv);
    s.observe(inv)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_eq(0.ms());

    // Rotate Cold Snap completely out by invoking Tornado then Sun Strike.
    press_orb(&mut s, inv, W);
    press_orb(&mut s, inv, W);
    press_orb(&mut s, inv, Q);
    press_invoke(&mut s, inv);
    s.advance(3.6.s());
    press_orb(&mut s, inv, E);
    press_orb(&mut s, inv, E);
    press_orb(&mut s, inv, E);
    press_invoke(&mut s, inv);
    // Cold Snap is now hidden; wait 3.6s then re-invoke Cold Snap and check CD ticked down by ~8.5s (to ~10.5s).
    s.advance(3.6.s());
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, Q);
    press_orb(&mut s, inv, Q);
    press_invoke(&mut s, inv);
    s.observe(inv)
        .ability(Ab::COLD_SNAP)
        .cooldown
        .assert_in(Interval::data(
            "Cold Snap CD ticked while rotated out",
            8800.ms()..=11800.ms(),
        ));
}

/// Invoke goes off with no orb about Invoker: 7 s of cooldown, nothing invoked, nothing shortened.
#[test]
fn invoke_starts_cooldown_with_no_orbs() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [invoker, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    s.hero(invoker).try_cast(Ab::INVOKE).allow_rejected();
    s.advance(233.ms());
    s.observe(invoker)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_in(Interval::data(
            "7 s of cooldown, less the time since",
            6.7.s()..=6.9.s(),
        ));
}
