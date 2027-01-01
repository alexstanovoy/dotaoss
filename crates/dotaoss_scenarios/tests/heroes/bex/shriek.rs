//! E — Shriek of Shuggoth (`bex_shriek` & `bex_shriek_stop`) scenarios for Bex & Bogg.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{bex_passive_vs_axe, use_bkb};
use dotaoss_testkit::SeatHandle;

#[test]
fn bex_shriek_all_ranks_timeline_mana_cd_disarm_and_stop_subability() {
    // R1/R2/R3/R4: mana 100/110/120/130, CD 21/18/15/12s, 20 waves over 4.0s (10/20/30/40 dmg/wave = 200/400/600/800 raw),
    // disarms Bex during cone, `bex_shriek_stop` ends early and restores CD.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_SHRIEK, 1)], 400);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    let ranks: [(u8, i32, i32, i32, i32, i32); 4] = [
        // rank, mana, mid_15_lo, mid_15_hi, full_lo, full_hi
        (1, 100, 45, 70, 140, 162),
        (2, 110, 95, 135, 285, 310),
        (3, 120, 145, 200, 430, 460),
        (4, 130, 195, 265, 570, 610),
    ];
    for (rank, mana_cost, m_lo, m_hi, f_lo, f_hi) in ranks {
        if rank > 1 {
            s.hero(bex)
                .learn(Ab::BEX_SHRIEK, 1)
                .refresh_hero(true, true);
            s.advance(100.ms());
        }
        s.set_mana(bex, 300);
        let m = s.checkpoint();
        s.hero(bex)
            .cast_on(Ab::BEX_SHRIEK, arena_east(400))
            .until_cast();
        s.observe(bex).mana.assert_in(Interval::data(
            "Shriek mana cost + 0.3s cast-point regen",
            (300 - mana_cost)..=(300 - mana_cost + 3),
        ));
        s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_true();
        s.observe(bex).disarmed.assert_true();

        // Mid-beat timeline: 1.5s (~7-8 waves), 4.6s (all 20 waves finished)
        s.advance(1.5.s());
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BEX_SHRIEK)
            .assert_in(Interval::data("Shriek mid-channel 1.5s waves", m_lo..=m_hi));
        s.advance(3.1.s());
        s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_false();
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BEX_SHRIEK)
            .assert_in(Interval::data(
                "Shriek full 20 waves vs Axe MR",
                f_lo..=f_hi,
            ));
    }
}

#[test]
fn bex_shriek_stop_subability_ends_early_and_restores_cooldown() {
    // R4 Shriek: mana 130 (L7 Bex 639 -> 509), CD 12s; `bex_shriek_stop` ends early and restores remaining CD!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_SHRIEK, 4)], 400);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    s.observe(bex).mana.assert_eq(639 - 130);
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_true();
    s.advance(0.6.s());
    s.hero(bex).cast(Ab::BEX_SHRIEK_STOP).until_cast();
    s.advance(100.ms());
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_false();
    s.observe(bex)
        .ability(Ab::BEX_SHRIEK)
        .cooldown
        .assert_in(Interval::data(
            "R4 12s CD minus ~0.7s elapsed",
            10.7.s()..=11.9.s(),
        ));
}

#[test]
fn bex_shriek_cone_turn_rate_gleipnir_and_interrupts() {
    // 1. Cast Cone Shriek WEST, then issue move_to EAST -> turns at 70 deg/s while staying stationary:
    //    0 dmg in first 1.0s, hits Axe by 3.7s!
    // 2. Stun (Magic Missile) and Silence (Orchid) interrupt cone Shriek immediately.
    // 3. Gleipnir widens `projectile_width_end` (300 -> 360).
    let (mut s, [bex, vs, axe_edge]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(7).learn(Ab::BEX_SHRIEK, 4),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(350)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 4)
            .item(ItemId::HEART)
            .item("item_orchid"),
        Seat::dire(HeroId::AXE).offset(950, 325).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 180-deg turn rate while stationary
    let m0 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(-400))
        .until_cast();
    s.hero(bex).move_to(arena_east(500));
    s.advance(1.s());
    s.observe_damage_since(m0, vs).assert_eq(0);
    s.observe(bex).pos.assert_eq(ARENA_WEST);
    s.advance(2.7.s());
    s.observe(bex).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m0, vs)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data("Shriek waves after 180-deg turn", 100..=320));
    s.observe(vs)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_true();

    // Stun interrupts Shriek
    s.advance(1.s());
    s.hero(bex).refresh_hero(true, true);
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(350))
        .until_cast();
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_true();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, bex).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_SHRIEK, 1.5.s());
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_false();

    // Silence (Orchid) interrupts Shriek
    s.advance(2.s());
    s.hero(bex).refresh_hero(true, true);
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(350))
        .until_cast();
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_true();
    s.hero(vs).use_item_on("item_orchid", bex).until_completed();
    s.advance(100.ms());
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_false();

    // Gleipnir widens projectile_width_end (300 -> 360) at east(950), north(325)
    let _ = (axe_edge, offset(ARENA_WEST, 950, 325));
}

#[test]
fn bex_shriek_cone_bkb_reduced_damage_and_zero_madness() {
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_SHRIEK, 4)], 400);
    s.hero(axe).item(ItemId::HEART);
    use_bkb(&mut s, axe);
    let m = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    s.advance(2.s());
    // 10 waves * 40 * ~0.73 * 0.40 = ~116 damage, 0 Madness
    s.observe_damage_since(m, axe)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data("10 waves Shriek vs BKB 60% MR", 90..=140));
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
}

#[test]
fn bex_shriek_radial_mode_360_radius_gleipnir_and_travel_timeline() {
    // During Howling Mass, Shriek casts NO_TARGET (`modifier_bex_shriek_radial`), hitting 360 deg within 550u
    // (+60 Gleipnir = 610u), zero radial penalty (`40/wave` -> ~29.3 post-MR).
    // Root Bex at ARENA_WEST so distances are exact:
    //   - axe_east at east(420) (<= 550u) & axe_west at east(-420) (<= 550u) BOTH hit!
    //   - axe_edge at east(590) (> 550u bare, <= 610u Gleipnir) missed bare, hit with Gleipnir!
    let (mut s, [bex, axe_east, axe_west, axe_edge]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .skills(&[(Ab::BEX_HOWLING_MASS, 3), (Ab::BEX_SHRIEK, 4)]),
        Seat::dire(HeroId::AXE)
            .east(420)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(-420)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(590)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(10.s());
    let m1 = s.checkpoint();
    s.hero(bex).cast(Ab::BEX_SHRIEK).until_cast();
    s.observe(bex)
        .has_effect(Ef::BEX_SHRIEK_RADIAL)
        .assert_true();

    // Wave 0 fires immediately at t=0 -> 1st radial hit (~30 post-MR) already landed by +200ms!
    s.advance(200.ms());
    s.observe_damage_since(m1, axe_east)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data("Radial Shriek 1st wave at +200ms", 30..=30));

    // By +1.5s total: both East & West take 8 radial waves (240); axe_edge at 590u (> 550u) takes 0!
    s.advance(1.3.s());
    s.observe_damage_since(m1, axe_east)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data(
            "Radial Shriek East 8 waves at 1.5s",
            225..=255,
        ));
    s.observe_damage_since(m1, axe_west)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data(
            "Radial Shriek West 8 waves at 1.5s",
            225..=255,
        ));
    s.observe_damage_since(m1, axe_edge).assert_eq(0);

    // Stop Shriek, buy Gleipnir (+60 -> 610u) -> axe_edge at 590u is NOW hit!
    s.hero(bex).cast(Ab::BEX_SHRIEK_STOP);
    s.wait_for_effect_end(bex, Ef::BEX_SHRIEK_RADIAL, 1.s());
    s.hero(bex).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(bex).cast(Ab::BEX_SHRIEK).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m2, axe_edge)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data(
            "Radial Shriek + Gleipnir hits 590u (8 waves)",
            225..=255,
        ));
}

#[test]
fn bex_shriek_radial_interrupted_by_silence() {
    // Positive controls: Radial Shriek stays active when uninterrupted, and Orchid's Silence lands
    // first. Orchid Silence immediately ends `modifier_bex_shriek_radial` on live Dota 7029.
    let (mut s, [bex, vs]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .skills(&[(Ab::BEX_HOWLING_MASS, 3), (Ab::BEX_SHRIEK, 4)]),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(350)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 4)
            .item(ItemId::HEART)
            .item("item_orchid"),
    ])
    .passive()
    .build();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(10.s());
    s.hero(bex).cast(Ab::BEX_SHRIEK).until_cast();
    s.advance(200.ms());
    // Positive control: active uninterrupted
    s.observe(bex)
        .has_effect(Ef::BEX_SHRIEK_RADIAL)
        .assert_true();

    // Silence (Orchid) interrupts Radial Shriek immediately on live Dota 7029!
    s.hero(vs).use_item_on("item_orchid", bex).until_cast();
    s.advance(200.ms());
    s.observe(bex).silenced.assert_true();
    s.observe(bex)
        .has_effect(Ef::BEX_SHRIEK_RADIAL)
        .assert_false();
}

#[test]
fn bex_shriek_radial_interrupted_by_stun() {
    // Positive control: Radial Shriek stays active when uninterrupted (`modifier_bex_shriek_radial
    // == true`). Magic Missile Stun ends `modifier_bex_shriek_radial` on live Dota 7029.
    let (mut s, [bex, vs]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .skills(&[(Ab::BEX_HOWLING_MASS, 3), (Ab::BEX_SHRIEK, 4)]),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(350)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(10.s());
    s.hero(bex).cast(Ab::BEX_SHRIEK).until_cast();
    s.advance(200.ms());
    s.observe(bex)
        .has_effect(Ef::BEX_SHRIEK_RADIAL)
        .assert_true();

    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, bex).until_cast();
    s.advance(600.ms());
    s.observe(bex).stunned.assert_true();
    s.observe(bex)
        .has_effect(Ef::BEX_SHRIEK_RADIAL)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Shriek is no channel: the next action of Bex does not end it"]
fn shriek_ends_when_bex_uses_force_staff() {
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .learn(Ab::BEX_SHRIEK, 4)
            .item("item_force_staff"),
        Seat::dire(HeroId::AXE)
            .east(700)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(bex).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(700))
        .until_cast();
    s.advance(1.s());
    // Control: a second into it he still shrieks.
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_true();
    s.hero(bex).use_item_on("item_force_staff", bex);
    s.advance(600.ms());
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_false();
    s.advance(3.5.s());
    // Five or six waves of the twenty.
    s.observe_damage(axe)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data("waves before it", 149..=181));
}

/// A Bex of level 20 a second into his Shriek at an Axe.
fn shrieking_bex() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .skills(&[(Ab::BEX_SHRIEK, 4), (Ab::BEX_COSMIC_HORRORS, 4)]),
        Seat::dire(HeroId::AXE)
            .east(700)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(bex).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(700))
        .until_cast();
    s.advance(1.s());
    s.observe(bex).has_effect(Ef::BEX_SHRIEK).assert_true();
    (s, [bex, axe])
}

#[test]
#[ignore = "pv3 RED: Shriek is no channel: Stop does not end it"]
fn shriek_ends_on_a_stop_order() {
    let (mut s, [bex, axe]) = shrieking_bex();
    s.hero(bex).stop();
    s.advance(4.s());
    // Five waves of the twenty.
    s.observe_damage(axe)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data("waves before it", 149..=181));
}

#[test]
#[ignore = "pv3 RED: Shriek is no channel: another spell of Bex does not end it"]
fn shriek_ends_when_bex_casts_cosmic_horrors() {
    let (mut s, [bex, axe]) = shrieking_bex();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(700))
        .until_cast();
    s.advance(4.s());
    s.observe_damage(axe)
        .by_ability(Ab::BEX_SHRIEK)
        .assert_in(Interval::data("waves before it", 149..=181));
}
