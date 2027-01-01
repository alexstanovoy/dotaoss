//! Waveform (Q) and Adaptive Strike (W) tests for Morphling.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

use super::fx;

#[test]
fn morphling_waveform_rank_sweep_invuln_l15r_l25r_octarine_kaya_bkb_root_and_aoe() {
    // Waveform (Q): mana 115, CD 21/18/15/12s (-40% L25R `TalentSlot::of::<7>()` = 7.2s, +Octarine -20% = 5.76s),
    // range 700/775/850/925 (+250 L15R `TalentSlot::of::<3>()` = 1175), speed 1250, width 200 (+60 Gleipnir),
    // Magical damage 75/150/225/300 -> L1 Sven (0.73x): 54.75 / 109.5 / 164.25 / 219.0.
    // +Kaya (+6%): 300 * 0.7738 = 232.14; vs BKB: 300 * 0.30952 = 92.86.
    // Invulnerable during dash (disjoints tracking projectiles!), ROOT_DISABLES.
    let (mut s, [morph, foe, rooter]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(25)
            .skills(&[(Ab::WAVEFORM, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::MEEPO)
            .level(7)
            .offset(0, 250)
            .skills(&[(Ab::EARTHBIND, 4)]),
    ])
    .passive()
    .build();

    // Rank sweep R1..R4: mana 115, CD 21/18/15/12s, damage 55/110/164/219, travel distance!
    for (rank, cd_ms, lo, hi) in [
        (1u8, 21_000u64, 54, 56),
        (2, 18_000, 108, 111),
        (3, 15_000, 163, 166),
        (4, 12_000, 218, 221),
    ] {
        if rank > 1 {
            s.hero(morph).learn(Ab::WAVEFORM, 1);
        }
        s.hero(morph).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.set_mana(morph, 400);
        let m = s.checkpoint();
        s.hero(morph)
            .cast_on(Ab::WAVEFORM, arena_east(650))
            .until_cast();
        s.observe(morph).mana.assert_in(Interval::data(
            "Waveform costs 115 mana (400 -> ~285)",
            283..=290,
        ));
        s.observe(morph)
            .ability(Ab::WAVEFORM)
            .cooldown
            .assert_in(Interval::data(
                "Waveform CD 21/18/15/12s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        if rank == 1 {
            // Timeline: 650u / 1250 u/s = 0.52s -> mid-flight at 0.2s (has WAVEFORM, invulnerable),
            // arrived at 0.7s (near east(650), WAVEFORM ended).
            s.advance(200.ms());
            s.observe(morph).has_effect(Ef::WAVEFORM).assert_true();
            s.advance(550.ms());
            s.observe(morph).has_effect(Ef::WAVEFORM).assert_false();
            s.observe(morph).pos.assert_within(
                arena_east(650),
                Interval::data("Waveform arrives at ~east(650)", fx(0)..=fx(45)),
            );
        } else {
            s.advance(750.ms());
        }
        s.observe_damage_since(m, foe)
            .by_ability(Ab::WAVEFORM)
            .assert_in(Interval::data("Waveform R1..R4 dmg on L1 Sven", lo..=hi));
    }

    // L15R (+250 cast range -> overshoot reaches ~1175u!) + L25R (-40% CD -> 7.2s) + Octarine (-20% -> 5.76s)!
    s.hero(morph)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(1400))
        .until_cast();
    s.observe(morph)
        .ability(Ab::WAVEFORM)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L25R -40% CD = 7.2s",
            6950.ms()..=7250.ms(),
        ));
    s.advance(1.2.s());
    // With L25 STR (83.2 -> +20.8 Ebb&Flow cast range) + 925 + 250 = ~1195u!
    s.observe(morph).pos.assert_outside(ARENA_WEST, fx(1100));

    s.hero(morph)
        .at(ARENA_WEST)
        .hold()
        .item("item_octarine_core")
        .item("item_kaya")
        .refresh_hero(true, true);
    let m_kaya = s.checkpoint();
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(650))
        .until_cast();
    s.observe(morph)
        .ability(Ab::WAVEFORM)
        .cooldown
        .assert_in(Interval::data(
            "L25R + Octarine (-20%) = 5.76s",
            5500.ms()..=5820.ms(),
        ));
    s.advance(750.ms());
    s.observe_damage_since(m_kaya, foe)
        .by_ability(Ab::WAVEFORM)
        .assert_in(Interval::data("R4 Waveform + Kaya = 232.1", 230..=235));

    // BKB: Waveform deals reduced Magical damage through BKB (300 * 0.30952 = 92.86)!
    s.hero(morph).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(650))
        .until_cast();
    s.advance(750.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::WAVEFORM)
        .assert_in(Interval::data("R4 Waveform + Kaya vs BKB = 92.9", 91..=95));

    // Root disables Waveform (`ROOT_DISABLES`)!
    s.hero(morph).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(rooter)
        .cast_on(Ab::EARTHBIND, ARENA_WEST)
        .until_effect(morph, Ef::EARTHBIND);
    s.hero(morph)
        .try_cast_on(Ab::WAVEFORM, arena_east(650))
        .allow_rejected();
    s.advance(300.ms());
    s.observe(morph)
        .ability(Ab::WAVEFORM)
        .cooldown
        .assert_eq(0.ms());
    s.observe(morph).pos.assert_within(
        ARENA_WEST,
        Interval::data("Rooted Morphling did not Waveform", fx(0)..=fx(5)),
    );
}

#[test]
fn morphling_adaptive_strike_rank_sweep_agi_vs_str_l20r_sr_linkens_lotus_dispel_bkb_and_disjoint() {
    // Adaptive Strike (W): mana 40/50/60/70, CD 17/14/11/8s (-3s L20R `TalentSlot::of::<5>()` = 5s at R4),
    // range 600/675/750/825, proj speed 1150 (disjointable), Magical:
    //   damage_base = 50/70/90/110 + (0.5 .. 1.0/1.5/2.0/2.5) * AGI (ratio AGI/STR in [0.5, 1.5])
    //   stun = 0.5 .. 1.4/1.8/2.2/2.6s, knockback = 50 .. 350 over 0.5s (ratio STR/AGI in [0.5, 1.5]).
    // At L20 base: STR = 16 + 19*2.8 = 69.2, AGI = 33 + 19*4.2 = 112.8 -> AGI/STR = 1.63 >= 1.5!
    //   Full-AGI multiplier at L20 base (no shifting needed!):
    //   R1: (50 + 1.0*112) * 0.73 = 118.3..119.0
    //   R2: (70 + 1.5*112) * 0.73 = 173.7..174.6
    //   R3: (90 + 2.0*112) * 0.73 = 229.2..230.4
    //   R4: (110 + 2.5*112) * 0.73 = 284.7..286.2
    //   Stun at AGI/STR >= 1.5 is min = 0.5s; KB is min = 50u!
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(20)
            .skills(&[(Ab::ADAPTIVE_STRIKE, 1), (Ab::ATTRIBUTE_SHIFT_AGI, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Adaptive Strike on impact!
    let m_lk = s.checkpoint();
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_lk, foe)
        .by_ability(Ab::ADAPTIVE_STRIKE)
        .assert_eq(0);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "14s from the strike's arrival, less than 0.6s ago",
            13.4.s()..=14.s(),
        ));
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(450));
    s.advance(100.ms());

    // 2. Rank sweep R1..R4 at full-AGI ratio (AGI 112.8 / STR 69.2 = 1.63 >= 1.5):
    //    mana 40/50/60/70, CD 17/14/11/8s, damage 118/174/230/285, min stun 0.5s, min KB 50u!
    for (rank, mana_cost, cd_ms, lo, hi) in [
        (1u8, 40, 17_000u64, 117, 121),
        (2, 50, 14_000, 172, 177),
        (3, 60, 11_000, 228, 233),
        (4, 70, 8_000, 283, 289),
    ] {
        if rank > 1 {
            s.hero(morph).learn(Ab::ADAPTIVE_STRIKE, 1);
        }
        s.hero(foe).at(arena_east(450)).hold();
        s.hero(morph).refresh_hero(true, true);
        s.set_mana(morph, 400);
        let m = s.checkpoint();
        s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
        s.observe(morph).mana.assert_in(Interval::data(
            "Adaptive Strike mana cost 40/50/60/70",
            (400 - mana_cost - 2)..=(400 - mana_cost + 5),
        ));
        s.observe(morph)
            .ability(Ab::ADAPTIVE_STRIKE)
            .cooldown
            .assert_in(Interval::data(
                "Adaptive Strike CD 17/14/11/8s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        s.advance(600.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ADAPTIVE_STRIKE)
            .assert_in(Interval::data(
                "Adaptive Strike R1..R4 max-AGI dmg",
                lo..=hi,
            ));
        if rank == 4 {
            // L20 base STR/AGI = 69.2 / 112.8 = 0.613 -> share 0.113 -> KB = 50 + 34 = 84u (~east(534)),
            // flight 0.39s + 0.5s KB = 0.89s; wait 1.0s total so KB completes cleanly;
            // stun = 0.5 + 0.113 * 2.1 = 0.74s -> expires by 0.39 + 0.74 = 1.13s (< 1.3s)!
            s.advance(400.ms());
            s.observe(foe).pos.assert_within(
                arena_east(534),
                Interval::data("L20 base KB pushes ~84u east (450 -> 534)", fx(0)..=fx(20)),
            );
            s.advance(350.ms());
            s.observe(foe).stunned.assert_false();
        } else {
            s.advance(1.0.s());
        }
    }

    // 3. L20R (`TalentSlot::of::<5>()` -3s CD -> 5s at R4) + Lotus Orb reflection onto Morphling!
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(morph)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_ref = s.checkpoint();
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
    s.observe(morph)
        .ability(Ab::ADAPTIVE_STRIKE)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L20R -3s CD = 5.0s",
            4750.ms()..=5050.ms(),
        ));
    s.advance(900.ms());
    s.observe_damage_since(m_ref, morph)
        .by_ability(Ab::ADAPTIVE_STRIKE)
        .assert_in(Interval::data(
            "it comes back; `reflected_adaptive_strike_goes_by_the_reflectors_attributes` holds how hard",
            80..=265,
        ));

    // 4. Full-STR shift (shift 60 pts -> STR ~129, AGI ~52 -> STR/AGI = 2.48 >= 1.5!):
    //    R4 min damage = (110 + 0.5 * 52) * 0.73 = ~99, max stun = 2.6s, max KB = 350u!
    s.advance(5.5.s()); // wait for Lotus Echo Shell to expire
    s.hero(morph).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR);
    s.advance(4.0.s()); // 4s * 16/s = 64 pts shifted -> STR ~133, AGI ~48.8 -> ratio 2.73 >= 1.5!
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR);
    s.advance(100.ms());
    s.hero(foe).at(arena_east(450)).hold();
    let m_str = s.checkpoint();
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
    // Proj flight 450/1150 = 0.39s -> lands ~0.4s: check stunned at +1.0s and +2.7s, gone at +3.3s!
    s.advance(1.0.s());
    s.observe_damage_since(m_str, foe)
        .by_ability(Ab::ADAPTIVE_STRIKE)
        .assert_in(Interval::data(
            "Full-STR R4 min dmg: (110 + 0.5*49)*0.73 = ~98",
            92..=104,
        ));
    s.observe(foe).stunned.assert_true();
    s.observe(foe).pos.assert_within(
        arena_east(800),
        Interval::data("Full-STR max KB pushes 350u (450 -> 800)", fx(0)..=fx(25)),
    );
    s.advance(1.7.s());
    s.observe(foe).stunned.assert_true();
    s.advance(600.ms());
    s.observe(foe).stunned.assert_false();

    // 5. Status Resistance (S&Y 16% -> 2.6 * 0.84 = 2.184s): stunned at +1.9s, gone at +2.45s!
    s.hero(foe)
        .item("item_sange_and_yasha")
        .at(arena_east(450))
        .hold();
    s.hero(morph).refresh_hero(true, true);
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
    s.advance(2.2.s()); // 0.39s flight + 1.81s stun -> still stunned
    s.observe(foe).stunned.assert_true();
    s.advance(550.ms()); // 2.36s after hit > 2.18s -> stun ended!
    s.observe(foe).stunned.assert_false();

    // 6. BKB: blocks knockback & keeps stun dormant while dealing reduced Magical damage!
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(morph).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
    s.advance(700.ms());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).pos.assert_within(
        arena_east(450),
        Interval::data("BKB blocks Adaptive Strike knockback", fx(0)..=fx(5)),
    );
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::ADAPTIVE_STRIKE)
        .assert_in(Interval::data(
            "Adaptive Strike vs BKB: ~134 * 0.292 = ~39",
            36..=43,
        ));

    // 7. Disjoint via Blink Dagger mid-flight -> 0 damage, not stunned!
    s.advance(9.2.s());
    s.hero(foe)
        .at(arena_east(550))
        .hold()
        .item(ItemId::BLINK_DAGGER)
        .refresh_hero(true, true);
    s.hero(morph).refresh_hero(true, true);
    let m_disj = s.checkpoint();
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
    s.advance(150.ms());
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1300))
        .until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_disj, foe)
        .by_ability(Ab::ADAPTIVE_STRIKE)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();
}

#[test]
fn morphling_waveform_gleipnir_aoe_widens_hit_radius() {
    // Live Dota 7029 PASS: Waveform `width = 200` is a 200u radius (`affected_by_aoe_increase =
    // 1`); foe at offset(350, 240) misses without Gleipnir (control: 0 dmg) and is hit for 219 WITH
    // Gleipnir (+60 -> 260u).
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(7)
            .skills(&[(Ab::WAVEFORM, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(350, 240)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control at y=240: missed without Gleipnir (width 200 -> 200 + 24 = 224 < 240)!
    let m0 = s.checkpoint();
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(650))
        .until_cast();
    s.advance(750.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::WAVEFORM)
        .assert_eq(0);

    // With Gleipnir (+60 AoE): hits at y=240!
    s.hero(morph)
        .at(ARENA_WEST)
        .hold()
        .item("item_gungir")
        .refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(650))
        .until_cast();
    s.advance(750.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::WAVEFORM)
        .assert_in(Interval::data(
            "Gleipnir widens Waveform to hit y=240 = 219",
            218..=221,
        ));
}

#[test]
fn morphling_waveform_width_is_the_hit_radius_from_the_path() {
    // Live Dota 7029: `width = 200` is the distance from the path, so with a 24u hero hull a Sven
    // 218u off the path takes R4 Waveform (300 * 0.73 = 219) and a Sven 232u off it is untouched.
    let (mut s, [morph, near, far]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(7)
            .skills(&[(Ab::WAVEFORM, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(300, 218)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(600, 232)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(750))
        .until_cast();
    s.advance(900.ms());
    // Control: 232u off the path is outside 200 + 24.
    s.observe_damage_since(m, far)
        .by_ability(Ab::WAVEFORM)
        .assert_eq(0);
    // Live Dota 7029: 218u off the path is inside 200 + 24.
    s.observe_damage_since(m, near)
        .by_ability(Ab::WAVEFORM)
        .assert_eq(219);
}

/// Morphling Waveform sets `invulnerable` and `phased` while traveling (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_morphling_waveform_missing_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [morph, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_morphling"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("morphling_waveform"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(morph)
        .cast_on(ab("morphling_waveform"), arena_east(800));
    s.advance(0.3.s());

    let obs = s.observe(morph);
    obs.invulnerable.assert_true();
    obs.phased.assert_true();
}

#[test]
fn adaptive_strike_pushes_its_target_at_1200_units_a_second() {
    // Dota 7029 moves the target 40 units a tick whatever the distance: the 84 units of a level 20
    // Morphling take 3 ticks (400 -> 440 -> 480 -> 484), the 350 of a full-Strength one 9.
    // `knockback_duration` (0.5 s) is how long the modifier stays, not the way.
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(20)
            .learn(Ab::ADAPTIVE_STRIKE, 4),
        Seat::dire(HeroId::AXE).east(400).level(20),
    ])
    .passive()
    .build();
    s.hero(morph)
        .cast_on(Ab::ADAPTIVE_STRIKE, foe)
        .until_effect(foe, Ef::STUNNED);
    s.advance(200.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).pos.assert_within(
        arena_east(484),
        Interval::data("50 + 300 * 0.113 = 84 units, over", fx(0)..=fx(1)),
    );
    // Control: both push it as far.
    s.advance(500.ms());
    s.observe(foe).pos.assert_within(
        arena_east(484),
        Interval::data("50 + 300 * 0.113 = 84 units", fx(0)..=fx(1)),
    );
}

/// A Spirit Breaker under Bulldoze, struck 500 units away and told to walk to -300 as soon as his
/// shortened stun ends.
fn struck_and_walking_away() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(20)
            .learn(Ab::ADAPTIVE_STRIKE, 4),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(500)
            .level(20)
            .skills(&[(Ab::BULLDOZE, 4), (Ab::CHARGE_OF_DARKNESS, 4)]),
    ])
    .passive()
    .build();
    s.hero(foe).cast(Ab::BULLDOZE).until_cast();
    s.hero(morph)
        .cast_on(Ab::ADAPTIVE_STRIKE, foe)
        .until_effect(foe, Ef::STUNNED);
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.hero(foe).move_to(arena_east(-300));
    (s, [morph, foe])
}

#[test]
fn adaptive_strikes_push_lets_go_of_a_target_that_walks_away() {
    // Dota 7029: the push is over after 3 ticks, long before the stun, and he walks the 884 units
    // back at his own speed. Here the push goes on until he stands where it aimed: after three
    // seconds and more he is still at 55.
    let (mut s, [_, foe]) = struck_and_walking_away();
    s.advance(3200.ms());
    // Control: nothing holds him.
    s.observe(foe).stunned.assert_false();
    s.observe(foe).rooted.assert_false();
    s.observe(foe).pos.assert_within(
        arena_east(-300),
        Interval::data("884 units in 3.2 s at 350 and more", fx(0)..=fx(1)),
    );
}

#[test]
fn adaptive_strikes_push_does_not_break_the_casts_of_a_target_that_walked_away() {
    // Dota 7029: a second after the stun he charges. Here the push that still drags him breaks off
    // every spell that has a cast point.
    let (mut s, [morph, foe]) = struck_and_walking_away();
    s.advance(1.s());
    // Control: nothing disables him.
    s.observe(foe).stunned.assert_false();
    s.observe(foe).silenced.assert_false();
    // Far enough that the charge is still on its way when it is looked at.
    s.hero(morph).at(arena_east(-1200));
    s.hero(foe).cast_on(Ab::CHARGE_OF_DARKNESS, morph);
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
}

#[test]
fn reflected_adaptive_strike_goes_by_the_reflectors_attributes() {
    // Dota 7029: Sven's 26.8 agility to 38 strength at level 5 make 0.91 of his agility, and what he
    // sends back hits for 91. Here it hits for the 265 of Morphling's 2.5 times 112.8.
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(20)
            .learn(Ab::ADAPTIVE_STRIKE, 4),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .level(5)
            .item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let start = s.checkpoint();
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
    s.advance(900.ms());
    // Control: it hits Sven as well.
    s.observe_damage_since(start, foe).assert_in(Interval::data(
        "(110 + 2.5 x 112.8) x 0.72 = 282.3 (live act 283)",
        282..=283,
    ));
    s.observe_damage_since(start, morph)
        .assert_in(Interval::data(
            "(110 + 0.91 x 26.8) x 0.676 = 90.9 (live act 91)",
            90..=91,
        ));
}

#[test]
fn adaptive_strike_can_be_cast_during_waveform() {
    // Morphling can cast Adaptive Strike while traveling inside Waveform.
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .skills(&[(Ab::WAVEFORM, 4), (Ab::ADAPTIVE_STRIKE, 4)]),
        Seat::dire(HeroId::SVEN)
            .offset(400, 350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Start Waveform east to 850u (speed 1250 -> ~0.68s flight); at +200ms Morphling is mid-wave.
    let m = s.checkpoint();
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(850))
        .until_cast();
    s.advance(200.ms());
    // Control: Morphling is currently in Waveform (invulnerable).
    s.observe(morph).invulnerable.assert_true();

    // Cast Adaptive Strike on foe mid-Waveform (0.25s cast point, R4 CD 8.0s)!
    s.hero(morph)
        .try_cast_on(Ab::ADAPTIVE_STRIKE, foe)
        .allow_rejected();
    s.advance(350.ms());
    s.observe(morph)
        .ability(Ab::ADAPTIVE_STRIKE)
        .cooldown
        .assert_in(Interval::data(
            "Adaptive Strike cast mid-Waveform enters 8s CD",
            7.5.s()..=8.0.s(),
        ));
    s.advance(800.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ADAPTIVE_STRIKE)
        .assert_in(Interval::data(
            "Adaptive Strike launched during Waveform lands on foe",
            240..=290,
        ));
}

#[test]
fn morphling_waveform_hides_body_and_allows_casting_and_attacking_mid_dash() {
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .skills(&[(Ab::WAVEFORM, 4), (Ab::ADAPTIVE_STRIKE, 4)])
            .items(["item_moon_shard"; 3]),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(18)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let start = s.checkpoint();
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(900))
        .until_cast();
    s.advance(150.ms());

    // Mid-Waveform: invulnerable, phased, NOT out-of-game, AND body hidden (wave replaces hero mesh).
    let mid = s.view(morph);
    assert!(mid.has_status(StatusFlags::INVULNERABLE));
    assert!(mid.has_status(StatusFlags::PHASED));
    assert!(!mid.has_status(StatusFlags::OUT_OF_GAME));
    assert!(
        mid.has_status(StatusFlags::HIDDEN_BODY),
        "Morphling Waveform must project HIDDEN_BODY during wave travel (bits={:#x})",
        mid.statuses.bits
    );

    // Live 7029: Morphling can cast Adaptive Strike AND attack enemies during Waveform.
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe);
    s.hero(morph).attack(foe);
    s.advance(1.2.s());
    assert!(
        s.ability_damage_since(morph, start, Ab::ADAPTIVE_STRIKE, foe) > 0,
        "Morphling must be able to cast Adaptive Strike during Waveform"
    );
    assert!(
        s.attack_damage_since(morph, start, foe) > 0,
        "Morphling must be able to auto-attack enemies during Waveform"
    );
}

/// Live Dota 7.42a (`build 7029`): sibling banish and invulnerable-dash status flags
/// (Storm Ball Lightning, OD Astral Imprisonment, Puck Phase Shift, Shadow Demon Disruption,
/// Ember Sleight of Fist, Void Spirit Dissimilate, Faceless Void Time Walk).
#[test]
fn banish_and_invulnerable_dash_sibling_status_flags_match_live_7029() {
    // 1. Storm Spirit Ball Lightning: live 7029 sets INVULNERABLE | PHASED (not OUT_OF_GAME).
    {
        let (mut s, [storm, _foe]) = TestServer::arena([
            Seat::rad(HeroId::STORM_SPIRIT)
                .level(18)
                .learn(Ab::BALL_LIGHTNING, 3)
                .item("item_mystic_staff"),
            Seat::dire(HeroId::AXE).east(1000),
        ])
        .passive()
        .build();
        s.hero(storm)
            .cast_on(Ab::BALL_LIGHTNING, arena_east(800))
            .until_cast();
        s.advance(150.ms());
        let v = s.view(storm);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::PHASED));
        assert!(!v.has_status(StatusFlags::OUT_OF_GAME));
    }

    // 2. Outworld Destroyer Astral Imprisonment: live 7029 sets INVULNERABLE | OUT_OF_GAME | STUNNED.
    {
        let (mut s, [od, _foe]) = TestServer::arena([
            Seat::rad(HeroId::OBSIDIAN_DESTROYER)
                .level(18)
                .learn(Ab::ASTRAL_IMPRISONMENT, 4),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.hero(od).cast_on(Ab::ASTRAL_IMPRISONMENT, od).until_cast();
        s.advance(150.ms());
        let v = s.view(od);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::OUT_OF_GAME));
        assert!(v.has_status(StatusFlags::STUNNED));
    }

    // 3. Puck Phase Shift: live 7029 sets INVULNERABLE | OUT_OF_GAME | HIDDEN_BODY (not STUNNED).
    {
        let (mut s, [puck, _foe]) = TestServer::arena([
            Seat::rad(HeroId::PUCK).level(18).learn(Ab::PHASE_SHIFT, 4),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
        s.advance(150.ms());
        let v = s.view(puck);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::OUT_OF_GAME));
        assert!(v.has_status(StatusFlags::HIDDEN_BODY));
        assert!(!v.has_status(StatusFlags::STUNNED));
    }

    // 4. Shadow Demon Disruption: live 7029 sets INVULNERABLE | OUT_OF_GAME | STUNNED.
    {
        let (mut s, [sd, _foe]) = TestServer::arena([
            Seat::rad(HeroId::SHADOW_DEMON)
                .level(18)
                .learn(Ab::DISRUPTION, 4),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.hero(sd).cast_on(Ab::DISRUPTION, sd).until_cast();
        s.advance(150.ms());
        let v = s.view(sd);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::OUT_OF_GAME));
        assert!(v.has_status(StatusFlags::STUNNED));
    }

    // 5. Ember Spirit Sleight of Fist: live 7029 sets INVULNERABLE | PHASED | DISARMED (not OUT_OF_GAME).
    {
        let (mut s, [ember, _f1, _f2, _f3]) = TestServer::arena([
            Seat::rad(HeroId::EMBER_SPIRIT)
                .level(18)
                .learn(Ab::SLEIGHT_OF_FIST, 4),
            Seat::dire(HeroId::AXE).east(300),
            Seat::dire(HeroId::SVEN).offset(340, 80),
            Seat::dire(HeroId::LINA).offset(340, -80),
        ])
        .passive()
        .build();
        s.hero(ember)
            .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(320))
            .until_cast();
        s.advance(150.ms());
        let v = s.view(ember);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::PHASED));
        assert!(v.has_status(StatusFlags::DISARMED));
        assert!(!v.has_status(StatusFlags::OUT_OF_GAME));
    }

    // 6. Void Spirit Dissimilate: live 7029 sets INVULNERABLE | OUT_OF_GAME | HIDDEN_BODY | DISARMED.
    {
        let (mut s, [vs, _foe]) = TestServer::arena([
            Seat::rad(HeroId::VOID_SPIRIT)
                .level(18)
                .learn(Ab::DISSIMILATE, 4),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.hero(vs).cast(Ab::DISSIMILATE).until_cast();
        s.advance(150.ms());
        let v = s.view(vs);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::OUT_OF_GAME));
        assert!(v.has_status(StatusFlags::HIDDEN_BODY));
        assert!(v.has_status(StatusFlags::DISARMED));
    }

    // 7. Faceless Void Time Walk: live 7029 sets INVULNERABLE | PHASED (not OUT_OF_GAME).
    {
        let (mut s, [fv, _foe]) = TestServer::arena([
            Seat::rad(HeroId::FACELESS_VOID)
                .level(18)
                .learn(Ab::TIME_WALK, 4),
            Seat::dire(HeroId::AXE).east(1000),
        ])
        .passive()
        .build();
        s.hero(fv)
            .cast_on(Ab::TIME_WALK, arena_east(650))
            .until_cast();
        s.advance(66.ms());
        let v = s.view(fv);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::PHASED));
        assert!(!v.has_status(StatusFlags::OUT_OF_GAME));
    }
}

#[test]
fn morphling_waveform_enemy_replay_matches_live_view() {
    // Regression (`OS-015` / P1-1): Waveform sets `HIDDEN_BODY`, so `TeamProjector` must keep
    // Morphling visible to an enemy team with sight of him, matching the live server view on
    // every frame of the dash.
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .learn(Ab::WAVEFORM, 4),
        Seat::dire(HeroId::SVEN).east(450).item(ItemId::HEART),
    ])
    .passive()
    .with_replay_parity()
    .build();
    s.advance(100.ms());
    let mark = s.checkpoint();

    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(900))
        .until_cast();
    let mut saw_waveform = 0u32;
    for _ in 0..30 {
        s.advance(33.ms());
        let foe_view = s.view_of(foe);
        let seen = foe_view
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::MORPHLING))
            .expect("Dire must see Morphling in plain sight throughout Waveform");
        if seen.effects.iter().any(|e| e.id == Ef::WAVEFORM) {
            saw_waveform += 1;
        }
    }
    assert!(
        saw_waveform >= 10,
        "expected Dire to witness Morphling during Waveform, saw {saw_waveform} frames"
    );
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn reflected_adaptive_strike_knocks_morphling_back() {
    // Regression (`R2-S3-094` / P2-8): Lotus Orb reflection of Adaptive Strike not only recomputes
    // damage from the reflector's attributes, it also knocks Morphling back away from the reflector.
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(10)
            .learn(Ab::ADAPTIVE_STRIKE, 4),
        Seat::dire(HeroId::SVEN).east(450).level(20).items([
            ItemId::LOTUS_ORB,
            ItemId::HEART,
            ItemId::HEART,
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let before = s.view(morph).pos;
    let foe_pos = s.view(foe).pos;
    let gap_before = dotaoss_core::isqrt64(before.distance_squared(foe_pos))
        / i64::from(dotaoss_proto::Fixed::ONE.raw);

    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_cast();
    s.advance(1.2.s());

    let after = s.view(morph).pos;
    let gap_after = dotaoss_core::isqrt64(after.distance_squared(foe_pos))
        / i64::from(dotaoss_proto::Fixed::ONE.raw);
    assert!(
        gap_after >= gap_before + 200,
        "reflected Adaptive Strike must knock Morphling back (>=200u); gap {gap_before} -> {gap_after}"
    );
}

fn rad(hero: HeroId) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: HeroId) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

fn sturdy(hero: HeroId) -> Seat {
    dire(hero).level(25).items([ItemId::HEART; 2])
}

/// Live: 444 raw without the Butterflies and 631 with 75 more agility, whichever of the two he
/// has as the bolt lands.
#[test]
#[ignore = "pv3 RED: Adaptive Strike keeps the damage of the agility Morphling had at the cast"]
fn adaptive_strike_deals_damage_of_the_agility_at_landing() {
    let (mut s, [morphling, foe]) = TestServer::arena([
        rad(HeroId::MORPHLING)
            .level(25)
            .learn(Ab::ADAPTIVE_STRIKE, 4)
            .items([ItemId::BUTTERFLY; 2]),
        sturdy(HeroId::AXE).east(750),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(morphling)
        .cast_on(Ab::ADAPTIVE_STRIKE, foe)
        .until_cast();
    s.hero(morphling).backpack(ItemId::BUTTERFLY, 0);
    s.hero(morphling).backpack(ItemId::BUTTERFLY, 1);
    s.advance(1.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ADAPTIVE_STRIKE)
        .assert_in(Interval::data(
            "110 + 2.5 * 133 agility = 444 through 31.8% resistance",
            298..=306,
        ));
}

/// Live: the bolt, still 600 units away as the wave begins, never reaches him.
#[test]
#[ignore = "pv3 RED: Waveform does not shake off the missiles on their way to Morphling"]
fn waveform_shakes_off_a_missile_on_its_way() {
    let (mut s, [morphling, sven]) = TestServer::arena([
        rad(HeroId::MORPHLING).level(12).learn(Ab::WAVEFORM, 4),
        dire(HeroId::SVEN)
            .level(12)
            .learn(Ab::STORM_BOLT, 4)
            .east(900),
    ])
    .build();
    s.hero(sven).cast_on(Ab::STORM_BOLT, morphling).until_cast();
    s.advance(0.1.s());
    s.hero(morphling)
        .cast_on(Ab::WAVEFORM, arena_east(-300))
        .until_cast();
    s.advance(2.s());
    s.observe_damage(morphling)
        .by_ability(Ab::STORM_BOLT)
        .assert_eq(0);
}
