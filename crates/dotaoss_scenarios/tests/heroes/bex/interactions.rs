//! Global mechanics & cross-item interactions for Bex & Bogg (TP Scroll, Kaya drop mid-flight,
//! Octarine CDR, Aether Lens range, Aegis reincarnation).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{bex_passive_vs_axe, fx};

#[test]
fn bex_tp_scroll_interrupted_by_cosmic_horrors_root() {
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s.hero(axe)
        .item("item_tpscroll")
        .item(ItemId::HEART)
        .refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(axe)
        .use_item_on("item_tpscroll", arena_east(2200))
        .until_cast();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s.advance(3.5.s());
    s.observe(axe).pos.assert_within(
        arena_east(400),
        Interval::data(
            "TP interrupted by Cosmic Horrors root",
            Fixed::ZERO..=fx(20),
        ),
    );
}

#[test]
fn bex_tp_scroll_not_cancelled_by_eldritch_grasp_order() {
    // Positive control: a bare TP Scroll completes (>800u from ARENA_WEST) in BOTH engines.
    // Contract: Bex ordering `bex_eldritch_grasp` (lacks IGNORE_CHANNEL) mid-TP Scroll still
    // completes TP on live Dota 7029.
    let (mut s, [bex, _axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_ELDRITCH_GRASP, 4)], 800);
    s.hero(bex).item("item_tpscroll").refresh_hero(true, true);
    s.advance(100.ms());

    // Control: bare TP Scroll completes.
    s.hero(bex)
        .use_item_on("item_tpscroll", arena_east(-1800))
        .until_cast();
    s.advance(3.6.s());
    s.observe(bex).pos.assert_outside(ARENA_WEST, fx(800));

    // Return to ARENA_WEST, fresh TP Scroll to Radiant fountain (>=1600u from the first TP), order Eldritch Grasp mid-TP.
    s.hero(bex)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex)
        .use_item_on("item_tpscroll", Vec2::from_ints(2200, 2200))
        .until_cast();
    s.advance(0.6.s());
    s.hero(bex)
        .try_cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .allow_rejected();
    s.advance(3.6.s());
    s.observe(bex).pos.assert_outside(ARENA_WEST, fx(800));
    // Live defers the order: the ability casts right after the 3.0s TP completes (14 - 1.1 = 12.9s
    // left at +3.6s).
    s.observe(bex)
        .ability(Ab::BEX_ELDRITCH_GRASP)
        .cooldown
        .assert_in(Interval::data(
            "`bex_eldritch_grasp` deferred until the TP completes: 14s CD cast ~3.1s after the TP order (live act 12.9s in 2 runs)",
            12800.ms()..=13000.ms(),
        ));

    // Positive control (same order outside a channel): it casts and enters its 14s cooldown in BOTH engines.
    s.hero(bex).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.observe(bex)
        .ability(Ab::BEX_ELDRITCH_GRASP)
        .cooldown
        .assert_in(Interval::data(
            "Control: R4 Eldritch Grasp 14s CD right after the cast",
            13800.ms()..=14000.ms(),
        ));
}

#[test]
fn bex_kaya_drop_mid_flight_octarine_cdr_and_aether_cast_range() {
    // 1. Drop Kaya adjacent mid-flight of Cosmic Horrors 0.75s glob (assert max_mana drops before impact!):
    //    checks whether spell amp is evaluated on impact (91) vs snapshotted on cast (96)!
    // 2. Octarine Core (-25% CDR): Q 16s -> 12s, W 14s -> 10.5s, E 12s -> 9s.
    // 3. Aether Lens (+225 cast range): Q 900 -> 1125 (casts at east(1050) without walking!).
    let (mut s, [bex, axe]) = bex_passive_vs_axe(
        7,
        &[
            (Ab::BEX_COSMIC_HORRORS, 4),
            (Ab::BEX_ELDRITCH_GRASP, 4),
            (Ab::BEX_SHRIEK, 4),
        ],
        500,
    );
    s.hero(bex).item(ItemId::KAYA);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    // L7 Bex INT 47 (639 mana) + Kaya (+16 INT = +192 mana -> 831 max_mana)
    s.observe(bex).max_mana.assert_eq(831);

    // Cast Q with Kaya, immediately drop Kaya adjacent while glob is in 0.75s flight!
    let m_drop = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(500))
        .until_cast();
    s.hero(bex).drop_item(ItemId::KAYA, ARENA_WEST);
    s.advance(200.ms());
    s.observe(bex).max_mana.assert_eq(639);
    s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    // Live Dota evaluates spell amp at impact: 125 * 0.732 = ~91 (NOT 96 with Kaya)!
    s.observe_damage_since(m_drop, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "Q impact after mid-flight Kaya drop",
            89..=94,
        ));

    // Octarine Core (-20% CDR in 7.42a: 16s -> 12.8s, 14s -> 11.2s) + Aether Lens (+225 cast range: Q 900 -> 1125)
    s.hero(bex)
        .item(ItemId::OCTARINE_CORE)
        .item(ItemId::AETHER_LENS)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(1050))
        .until_cast();
    s.observe(bex).pos.assert_eq(ARENA_WEST);
    s.observe(bex)
        .ability(Ab::BEX_COSMIC_HORRORS)
        .cooldown
        .assert_in(Interval::data(
            "Q 16s * 0.80 Octarine = 12.8s",
            12.6.s()..=12.9.s(),
        ));

    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.observe(bex)
        .ability(Ab::BEX_ELDRITCH_GRASP)
        .cooldown
        .assert_in(Interval::data(
            "W 14s * 0.80 Octarine = 11.2s",
            11.0.s()..=11.3.s(),
        ));
}

#[test]
fn bex_aegis_reincarnation_during_howling_mass_and_engorge() {
    // When Bex dies with Aegis while Howling Mass + Engorge are active:
    // swallowed Axe is ejected immediately and Howling Mass ends cleanly; Bex reincarnates 5s later!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 160);
    s.hero(bex).item(ItemId::AEGIS);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();

    // Lethal damage triggers Aegis (1800 barrier + 1400 HP = 3200 -> 4 x 1000 Pure):
    // Axe ejected immediately, Mass cleared, Bex reincarnates after 5s!
    for _ in 0..4 {
        s.hero(bex).damage(1000, DamageKind::Pure);
    }
    s.advance(300.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_false();
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_false();
    s.advance(5.5.s());
    s.observe(bex).alive.assert_true();
}

#[test]
fn rubick_casts_stolen_shriek_with_valid_view_and_cooldown_reduction() {
    let (mut s, [rubick, bex]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .learn(Ab::SPELL_STEAL, 3),
        Seat::dire(HeroId::BEX)
            .east(400)
            .level(18)
            .learn(Ab::BEX_SHRIEK, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());

    s.hero(bex).cast_on(Ab::BEX_SHRIEK, ARENA_WEST).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, bex).until_cast();
    s.wait_until(3.s(), "Rubick holds stolen Shriek", |s| {
        s.view(rubick)
            .visible_abilities()
            .any(|a| a.id == Ab::BEX_SHRIEK)
    });
    let shriek_slot = s.view(rubick).ability_slot(Ab::BEX_SHRIEK);

    s.hero(rubick)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    for step in [0.ms(), 500.ms()] {
        if step > 0.ms() {
            s.advance(step);
        }
        let view = s.view(rubick).as_view();
        let stop_count = view
            .abilities
            .iter()
            .filter(|a| a.id == Ab::BEX_SHRIEK_STOP)
            .count();
        assert!(
            stop_count <= 1,
            "stolen Shriek must not duplicate Stop on Rubick's view"
        );
    }

    assert_eq!(
        s.view(rubick).ability_slot(Ab::BEX_SHRIEK_STOP),
        shriek_slot,
        "Stop must take Shriek's slot on Rubick's bar"
    );
    s.hero(rubick).cast(Ab::BEX_SHRIEK_STOP).until_cast();
    s.advance(100.ms());
    s.observe(rubick).has_effect(Ef::BEX_SHRIEK).assert_false();
    assert_eq!(
        s.view(rubick).ability_slot(Ab::BEX_SHRIEK),
        shriek_slot,
        "Shriek must return to its slot after Stop"
    );
    s.observe(rubick)
        .ability(Ab::BEX_SHRIEK)
        .cooldown
        .assert_in(Interval::data(
            "stolen R4 Shriek keeps Spell Steal 3 30% cooldown reduction after early Stop (~7.7s left)",
            7.4.s()..=8.1.s(),
        ));
}

#[test]
fn rubick_casts_stolen_howling_mass_with_engorge_and_cooldown_reduction() {
    let (mut s, [rubick, axe, bex]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(18)
            .learn(Ab::SPELL_STEAL, 3),
        Seat::dire(HeroId::AXE)
            .east(160)
            .level(18)
            .item(ItemId::HEART),
        Seat::dire(HeroId::BEX)
            .east(450)
            .level(18)
            .learn(Ab::BEX_HOWLING_MASS, 3)
            .item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());

    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, bex).until_cast();
    s.wait_until(3.s(), "Rubick holds stolen Howling Mass", |s| {
        s.view(rubick)
            .visible_abilities()
            .any(|a| a.id == Ab::BEX_HOWLING_MASS)
    });
    let mass_slot = s.view(rubick).ability_slot(Ab::BEX_HOWLING_MASS);
    assert_eq!(
        s.view(rubick)
            .visible_abilities()
            .find(|a| a.id == Ab::BEX_HOWLING_MASS)
            .and_then(|a| a.level),
        Some(3),
        "stolen Howling Mass keeps rank 3"
    );

    s.hero(rubick).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(rubick, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    assert_eq!(
        s.view(rubick)
            .as_view()
            .abilities
            .iter()
            .filter(|a| a.id == Ab::BEX_ENGORGE)
            .count(),
        1,
        "stolen Howling Mass must not duplicate Engorge on Rubick's view"
    );
    assert_eq!(
        s.view(rubick).ability_slot(Ab::BEX_ENGORGE),
        mass_slot,
        "Engorge must take Howling Mass's slot on Rubick's bar"
    );

    s.hero(rubick).cast(Ab::BEX_ENGORGE).until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();

    s.wait_for_effect_end(rubick, Ef::BEX_HOWLING_MASS, 20.s());
    assert_eq!(
        s.view(rubick).ability_slot(Ab::BEX_HOWLING_MASS),
        mass_slot,
        "Howling Mass must return to its slot when it ends"
    );
    s.observe(rubick)
        .ability(Ab::BEX_HOWLING_MASS)
        .cooldown
        .assert_in(Interval::data(
            "stolen R3 Howling Mass keeps Spell Steal 3 30% cooldown reduction (63s vs 90s base)",
            40.s()..=52.s(),
        ));
}
