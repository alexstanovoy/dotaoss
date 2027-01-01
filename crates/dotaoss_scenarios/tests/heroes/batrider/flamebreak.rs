//! Section D: W — Flamebreak (`batrider_flamebreak`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{axe_l1_bkb_magic, axe_l1_magic, bat_passive_vs_axe};
use dotaoss_proto::ObjectiveKind;
use dotaoss_proto::ObjectiveSet;
use dotaoss_scenarios::helpers::fx;
use dotaoss_testkit::SeatHandle;

#[test]
fn flamebreak_rank_sweep_mana_cd_impact_burn_slow_and_duration() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 110, CD = 22 / 19 / 16 / 13s, cast_point = 0.2s, speed = 1700.
    // damage_impact = 30 / 60 / 90 / 120, damage_per_second = 25 / 30 / 35 / 40,
    // damage_duration = 2 / 3 / 4 / 5s, slow = 6 / 12 / 18 / 24%.
    for (rank, cd_s, impact_raw, dps_raw, dur_s, slow_pct) in [
        (1u8, 22u64, 30, 25, 2, 6),
        (2, 19, 60, 30, 3, 12),
        (3, 16, 90, 35, 4, 18),
        (4, 13, 120, 40, 5, 24),
    ] {
        let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::FLAMEBREAK, rank)], 340);
        s.hero(bat).set_vitals(None, Some(300));
        s.hero(axe).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(bat)
            .cast_on(Ab::FLAMEBREAK, arena_east(340))
            .until_cast();
        // Mana spent = 110 (300 -> 190..192 with 0.2s cast-point mana regen).
        s.observe(bat)
            .mana
            .assert_in(Interval::data("300 - 110 mana + 0.2s regen", 190..=192));
        s.observe(bat)
            .ability(Ab::FLAMEBREAK)
            .cooldown
            .assert_in(Interval::data(
                "Flamebreak CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Wait for projectile impact (340u / 1700 = 0.2s flight).
        s.wait_for_effect(axe, Ef::FLAMEBREAK_BURN, 1.s());
        s.observe_damage_since(m, axe)
            .by_ability(Ab::FLAMEBREAK)
            .assert_eq(axe_l1_magic(impact_raw));
        s.observe(axe)
            .move_speed
            .assert_ratio(315 * (100 - slow_pct), 100, "Flamebreak burn slow");

        // Timeline: wait through full burn duration and check total damage = impact + dur_s * dps.
        s.wait_for_effect_end(
            axe,
            Ef::FLAMEBREAK_BURN,
            Duration::from_secs(dur_s as u64 + 2),
        );
        s.observe(axe)
            .has_effect(Ef::FLAMEBREAK_BURN)
            .assert_false();
        s.observe(axe).move_speed.assert_eq(fx(315));
        s.observe_damage_since(m, axe)
            .by_ability(Ab::FLAMEBREAK)
            .assert_eq(axe_l1_magic(impact_raw) + dur_s * axe_l1_magic(dps_raw));
    }
}

#[test]
fn flamebreak_flight_and_knockback_timeline() {
    // Projectile speed 1700 over 850u = 0.50s flight (+ 0.20s cast point).
    // Target at east(900), explode at east(850) -> knocked east by 250u (to east(1150)) over 0.35s.
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::FLAMEBREAK, 4)], 900);
    s.hero(axe).item(ItemId::HEART);
    let m = s.checkpoint();
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(850))
        .until_cast();

    // Mid-flight at 0.25s post-cast: not hit yet!
    s.advance(0.25.s());
    s.observe(axe)
        .has_effect(Ef::FLAMEBREAK_BURN)
        .assert_false();
    s.observe_damage_since(m, axe).assert_eq(0);
    s.observe(axe).pos.assert_eq(arena_east(900));

    // Wait for impact.
    s.wait_for_effect(axe, Ef::FLAMEBREAK_BURN, 1.s());

    // Mid-knockback (~0.15s after impact): moving east between 900 and 1150 (phased forced motion, not stunned).
    s.advance(0.15.s());
    s.observe(axe).stunned.assert_false();
    s.observe(axe).pos.assert_outside(arena_east(900), fx(40));
    s.observe(axe).pos.assert_within(
        arena_east(1025),
        Interval::data("mid-knockback x in 900..1150", Fixed::ZERO..=fx(120)),
    );

    // After knockback completes (0.35s total -> at 0.45s post-impact): landed at east(1150).
    s.advance(0.30.s());
    s.observe(axe).pos.assert_eq(arena_east(1150));
}

#[test]
fn flamebreak_burn_tick_timeline_and_napalm_synergy() {
    // R4 Flamebreak (120 impact + 40 DPS for 5s = 5 ticks at 1.0s interval)
    // on Axe with 2 stacks of R4 Sticky Napalm (+48 raw per damage instance).
    // Total instances: 1 impact + 5 burn ticks = 6 triggers of Sticky Napalm!
    let (mut s, [bat, axe]) =
        bat_passive_vs_axe(7, &[(Ab::STICKY_NAPALM, 4), (Ab::FLAMEBREAK, 4)], 340);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(bat)
        .cast_on(Ab::STICKY_NAPALM, arena_east(340))
        .until_cast();
    s.hero(bat)
        .refresh_hero(true, true)
        .cast_on(Ab::STICKY_NAPALM, arena_east(340))
        .until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(340))
        .until_cast();
    s.wait_for_effect(axe, Ef::FLAMEBREAK_BURN, 1.s());

    // Checkpoint 1 (right on impact): 1 Flamebreak impact + 1 Napalm proc (48 raw).
    s.observe_damage_since(m, axe)
        .by_ability(Ab::FLAMEBREAK)
        .assert_eq(axe_l1_magic(120));
    s.observe_damage_since(m, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(48));

    // Checkpoint 2 (after 1.3s): 1st burn tick landed (impact + 1*40, Napalm = 2*48).
    s.advance(1.3.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::FLAMEBREAK)
        .assert_eq(axe_l1_magic(120) + axe_l1_magic(40));
    s.observe_damage_since(m, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(2 * axe_l1_magic(48));

    // Checkpoint 3 (after 2.3s total): 2nd burn tick landed.
    s.advance(1.0.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::FLAMEBREAK)
        .assert_eq(axe_l1_magic(120) + 2 * axe_l1_magic(40));
    s.observe_damage_since(m, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(3 * axe_l1_magic(48));

    // Checkpoint 4 (burn ends): all 5 burn ticks landed (total 6 Napalm triggers!).
    s.wait_for_effect_end(axe, Ef::FLAMEBREAK_BURN, 4.s());
    s.observe_damage_since(m, axe)
        .by_ability(Ab::FLAMEBREAK)
        .assert_eq(axe_l1_magic(120) + 5 * axe_l1_magic(40));
    s.observe_damage_since(m, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(6 * axe_l1_magic(48));
}

#[test]
fn flamebreak_aoe_radius_and_gleipnir_aoe_increase() {
    // explosion_radius = 400 (`affected_by_aoe_increase = 1`),
    // knockback_distance = 250 (`affected_by_aoe_increase = 1`).
    // Center at east(500). Axe at east(880) is 380u away (hit);
    // Pudge at east(945) is 445u away (> 400 + 24 hull -> miss without Gleipnir).
    // With Gleipnir (`item_gungir`, +60 AoE -> radius 460u, knockback 310u):
    // Pudge at east(945) IS hit and knocked back 310u to east(1255)!
    let (mut s, [bat, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(7)
            .learn(Ab::FLAMEBREAK, 4),
        Seat::dire(HeroId::AXE).east(880).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(945).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(500))
        .until_cast();
    s.wait_for_effect(axe, Ef::FLAMEBREAK_BURN, 1.5.s());
    s.observe(axe).has_effect(Ef::FLAMEBREAK_BURN).assert_true();
    s.observe(pudge)
        .has_effect(Ef::FLAMEBREAK_BURN)
        .assert_false();

    // Equip Gleipnir (+60 AoE) and cast at east(500): Pudge at 445u is hit and knocked +310u!
    s.hero(bat).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(500))
        .until_cast();
    s.wait_for_effect(pudge, Ef::FLAMEBREAK_BURN, 1.5.s());
    s.advance(0.5.s());
    s.observe(pudge)
        .has_effect(Ef::FLAMEBREAK_BURN)
        .assert_true();
    s.observe(pudge).pos.assert_eq(arena_east(1255));
}

#[test]
fn flamebreak_l20l_cooldown_talent() {
    // L20L TalentSlot::of::<4>() (`special_bonus_unique_batrider_5`, -6s CD): R4 CD 13s -> 7s!
    let (mut s, [bat, _axe]) = bat_passive_vs_axe(20, &[(Ab::FLAMEBREAK, 4)], 340);
    s.hero(bat).talent(TalentSlot::of::<4>());
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(340))
        .until_cast();
    s.observe(bat)
        .ability(Ab::FLAMEBREAK)
        .cooldown
        .assert_in(Interval::data(
            "L20L Flamebreak R4 CD = 7s",
            6.5.s()..=7.0.s(),
        ));
}

#[test]
fn flamebreak_l25l_napalm_stacks_applies_before_impact() {
    // Live Dota 7029: L25L (+3 Sticky Napalm stacks) triggers application_damage + 2-stack bonus
    // (35) AND 3-stack bonus on impact (53) = 88 total Napalm damage on impact!
    let (mut s, [bat, axe]) =
        bat_passive_vs_axe(25, &[(Ab::STICKY_NAPALM, 4), (Ab::FLAMEBREAK, 4)], 340);
    s.hero(bat).talent(TalentSlot::of::<6>());
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    let m = s.checkpoint();
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(340))
        .until_cast();
    s.wait_for_effect(axe, Ef::FLAMEBREAK_BURN, 1.s());

    // Control: 3 Napalm stacks + Flamebreak burn -> 48% slow = 163.8 MS.
    s.observe(axe).has_effect(Ef::STICKY_NAPALM).assert_true();
    s.observe(axe).move_speed.assert_ratio(
        315 * 52,
        100,
        "Flamebreak 24% + 3 Napalm stacks 24% slow",
    );

    // Live Dota 7029 triggers 88 Napalm damage on impact (2*24 + 3*24 = 120 raw -> 88),
    // plus 53 (3*24 = 72 raw) on the first burn tick!
    s.observe_damage_since(m, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(48) + axe_l1_magic(72));
    let m_burn = s.checkpoint();
    s.advance(1.3.s());
    s.observe_damage_since(m_burn, axe)
        .by_ability(Ab::STICKY_NAPALM)
        .assert_eq(axe_l1_magic(72));
}

#[test]
fn flamebreak_bkb_basic_dispel_and_caster_death_mid_flight() {
    // 1. BKB (Debuff Immunity): blocks knockback & burn slow, deals reduced magical damage (60% MR).
    let (mut s, [bat, axe]) = bat_passive_vs_axe(7, &[(Ab::FLAMEBREAK, 4)], 340);
    s.hero(axe).item(ItemId::HEART).item("item_black_king_bar");
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(290))
        .until_cast();
    s.advance(0.6.s());
    s.observe(axe).pos.assert_eq(arena_east(340));
    s.observe(axe).move_speed.assert_eq(fx(315));
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::FLAMEBREAK)
        .assert_eq(axe_l1_bkb_magic(120));

    // 2. Basic dispel removes Flamebreak burn and stops remaining ticks.
    let (mut s2, [bat2, axe2]) = bat_passive_vs_axe(7, &[(Ab::FLAMEBREAK, 4)], 340);
    s2.hero(axe2).item(ItemId::HEART);
    s2.hero(bat2)
        .cast_on(Ab::FLAMEBREAK, arena_east(340))
        .until_cast();
    s2.wait_for_effect(axe2, Ef::FLAMEBREAK_BURN, 1.s());
    let m_disp = s2.checkpoint();
    s2.hero(axe2).dispel(false, false);
    s2.advance(2.5.s());
    s2.observe(axe2)
        .has_effect(Ef::FLAMEBREAK_BURN)
        .assert_false();
    s2.observe(axe2).move_speed.assert_eq(fx(315));
    s2.observe_damage_since(m_disp, axe2)
        .by_ability(Ab::FLAMEBREAK)
        .assert_eq(0);

    // 3. Caster dying mid-flight: Flamebreak still explodes, knocks back 250u (850 -> 1100), and burns!
    let (mut s3, [bat3, axe3]) = bat_passive_vs_axe(7, &[(Ab::FLAMEBREAK, 4)], 850);
    s3.hero(axe3).item(ItemId::HEART);
    s3.hero(bat3)
        .cast_on(Ab::FLAMEBREAK, arena_east(800))
        .until_cast();
    s3.hero(bat3).suicide();
    s3.wait_death(bat3);
    s3.wait_for_effect(axe3, Ef::FLAMEBREAK_BURN, 1.5.s());
    s3.advance(0.5.s());
    s3.observe(axe3).pos.assert_eq(arena_east(1100));
    s3.observe(axe3)
        .has_effect(Ef::FLAMEBREAK_BURN)
        .assert_true();
}

#[test]
fn flamebreak_knockback_does_not_interrupt_channeling() {
    // Live Dota 7029: Flamebreak knocks Bane back 250u WITHOUT interrupting Fiend's Grip channel!
    let (mut s, [bat, ally, bane]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(7)
            .learn(Ab::FLAMEBREAK, 4),
        Seat::rad(HeroId::AXE).east(300).item(ItemId::HEART),
        Seat::dire(HeroId::BANE)
            .east(400)
            .level(6)
            .learn(Ab::FIENDS_GRIP, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, ally)
        .until_effect(ally, Ef::BANE_FIENDS_GRIP);
    s.observe(ally).stunned.assert_true();
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(360))
        .until_cast();
    s.wait_for_effect(bane, Ef::FLAMEBREAK_BURN, 1.5.s());
    s.advance(0.5.s());
    // Control: Flamebreak hit & knocked Bane back to east(650).
    s.observe(bane).pos.assert_eq(arena_east(650));
    // Live Dota 7029: Bane's Fiend's Grip continues channeling uninterrupted!
    s.observe(ally)
        .has_effect(Ef::BANE_FIENDS_GRIP)
        .assert_true();
}

/// Dota leaves the victim's stunned flag clear during Flamebreak's knockback.
/// Rule class is forced-movement control.
#[test]
fn dotaoss_bug_flamebreak_knockback_does_not_stun() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [batrider, axe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .learn(Ab::FLAMEBREAK, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(220).passive(),
    ])
    .build();
    s.hero(batrider)
        .cast_on(Ab::FLAMEBREAK, arena_east(185))
        .until_damage_on(axe);
    s.advance(100.ms());
    s.observe(axe).stunned.assert_false();
}

/// The push runs from the middle of the blast, so it has no way to go for one who stands on it.
#[test]
fn flamebreak_does_not_push_a_target_on_the_very_spot_it_lands() {
    let (mut s, [batrider, middle, beside]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(10)
            .learn(Ab::FLAMEBREAK, 4),
        Seat::dire(HeroId::PUDGE).east(700),
        Seat::dire(HeroId::SVEN).at(arena_offset(700, 200)),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(batrider)
        .cast_on(Ab::FLAMEBREAK, arena_east(700))
        .until_cast();
    s.advance(1.5.s());
    // Control: the one beside it is pushed its 250 units.
    s.observe(beside).pos.assert_within(
        arena_offset(700, 450),
        Interval::data("the whole push", fx(0)..=fx(1)),
    );
    s.observe(middle).pos.assert_eq(arena_east(700));
}

/// Live 7029: Batrider Smoldering Resin innate burn (`2.0s`, 2 ticks) ignores Status
/// Resistance (`batrider/definition.rs` omits `.with_fixed_duration()`).
#[test]
fn smoldering_resin_burn_ignores_status_resistance() {
    let (mut s, [bat, foe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER).level(10),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bat).attack(foe).until_hit_on(foe);
    s.hero(bat).stop();
    s.observe(foe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();
    // 2.0s fixed duration: at +1.82s (> 1.68s SR-cut), Smoldering Resin must still be active!
    s.advance(1.82.s());
    s.observe(foe)
        .has_effect(Ef::SMOLDERING_RESIN)
        .assert_true();
}

/// Live 7029: Batrider Flamebreak burn (`5.0s`, 6 ticks) ignores Status Resistance
/// (`batrider/definition.rs` omits `.with_fixed_duration()`).
#[test]
fn flamebreak_burn_ignores_status_resistance() {
    let (mut s, [bat, foe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .level(7)
            .learn(Ab::FLAMEBREAK, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(10)
            .item("item_sange_and_yasha")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bat)
        .cast_on(Ab::FLAMEBREAK, arena_east(350))
        .until_effect(foe, Ef::FLAMEBREAK_BURN);
    // 5.0s fixed duration: at +4.55s (> 4.20s SR-cut), Flamebreak burn must still be active!
    s.advance(4.55.s());
    s.observe(foe).has_effect(Ef::FLAMEBREAK_BURN).assert_true();
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: three Flamebreaks 1.4 s apart left 5.0, 8.6 and 12.3 s of burn, one debuff throughout.
/// "Debuff no longer stacks with multiple instances, but instead adds to the duration".
#[test]
#[ignore = "pv3 RED: a second Flamebreak starts the burn anew instead of adding to it"]
fn second_flamebreak_adds_to_the_burn_left() {
    let (mut s, [batrider, foe]) = arena([
        Seat::rad(HeroId::BATRIDER)
            .level(20)
            .learn(Ab::FLAMEBREAK, 4),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(25)
            .item("item_heart"),
    ]);
    s.hero(batrider)
        .cast_on(Ab::FLAMEBREAK, arena_east(500))
        .until_effect(foe, Ef::FLAMEBREAK_BURN);
    s.advance(1.s());
    s.hero(batrider).refresh_hero(true, true);
    s.hero(batrider)
        .cast_on(Ab::FLAMEBREAK, arena_east(700))
        .until_cast();
    s.advance(700.ms());
    let left = s
        .view(foe)
        .effect_remaining(Ef::FLAMEBREAK_BURN)
        .expect("control: he burns");
    assert!(
        left > 6.s(),
        "what was left and 5 s more expected, got {left:?}"
    );
}

#[track_caller]
fn roshan_takes_nothing_from(spell: Ab) {
    let (mut s, [batrider, _]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER).level(20).learn(spell, 4),
        Seat::dire(HeroId::AXE).offset(0, 2500),
    ])
    .rule(|rules| rules.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
    .build();
    let (roshan, lair) = s.find_roshan_in_pit(batrider);
    s.hero(batrider).at(dotaoss_testkit::east(lair, -200));
    let mark = s.checkpoint();
    if spell == Ab::FIREFLY {
        s.hero(batrider).cast(spell).until_cast();
    } else {
        s.hero(batrider).cast_on(spell, lair).until_cast();
    }
    s.advance(1.5.s());
    s.observe_damage_since(mark, roshan)
        .by_ability(spell)
        .assert_eq(0);
}

/// Live: three beats of Firefly over Roshan, and Flamebreak on the spot he stood on, did nothing to
/// him, while an ancient dragon took both.
#[test]
#[ignore = "pv3 RED: Firefly burns Roshan"]
fn firefly_does_not_burn_roshan() {
    roshan_takes_nothing_from(Ab::FIREFLY);
}

#[test]
#[ignore = "pv3 RED: Flamebreak hits Roshan"]
fn flamebreak_does_not_touch_roshan() {
    roshan_takes_nothing_from(Ab::FLAMEBREAK);
}
