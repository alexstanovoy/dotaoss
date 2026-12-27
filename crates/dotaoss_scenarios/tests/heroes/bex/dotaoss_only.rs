//! What the client is told of Bex beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// The buttons shown, in order.
fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat)
        .abilities
        .iter()
        .filter(|button| button.visible())
        .map(|button| button.id)
        .collect()
}

#[test]
#[ignore = "pv3 RED: the button that stops Shriek takes its place a tick late: on the tick of the cast live Dota 7029 shows [Horrors, Grasp, Stop, Howling Mass], dotaoss [Horrors, Grasp, Shriek, Howling Mass]"]
fn the_stop_button_stands_in_for_shriek_from_the_tick_it_is_cast() {
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(400))
        .until_cast();
    let on_the_tick = bar(&s, bex);
    let stopping = [
        Ab::BEX_COSMIC_HORRORS,
        Ab::BEX_ELDRITCH_GRASP,
        Ab::BEX_SHRIEK_STOP,
        Ab::BEX_HOWLING_MASS,
    ];
    // Control: half a second in.
    s.advance(500.ms());
    s.observe(axe).alive.assert_true();
    assert_eq!(bar(&s, bex), stopping, "half a second in");
    assert_eq!(on_the_tick, stopping, "on the tick of the cast");
}

#[test]
#[ignore = "pv3 RED: Howling Mass swaps in Engorge 1 tick late; live 7029 swaps on cast tick [928,929,930,934], dotaoss [928,929,930,933]"]
fn bex_howling_mass_swaps_in_engorge_on_the_cast_tick() {
    let (mut s, [bex, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(18).max_abilities(),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    let on_the_tick = bar(&s, bex);
    let engorging = [
        Ab::BEX_COSMIC_HORRORS,
        Ab::BEX_ELDRITCH_GRASP,
        Ab::BEX_SHRIEK,
        Ab::BEX_ENGORGE,
    ];
    // Control: half a second in, Engorge is on the bar in both engines.
    s.advance(500.ms());
    assert_eq!(bar(&s, bex), engorging, "half a second in");
    assert_eq!(on_the_tick, engorging, "on the tick of the cast");
}

#[test]
#[ignore = "pv3 RED: modifier_bex_madness_tracker publishes 6.5s instead of 6.0s; live 7029 dur=6.00s, dotaoss Some(6.5s)"]
fn bex_madness_tracker_shows_six_second_duration() {
    // Live Dota 7029: `modifier_bex_madness_tracker` has `GetDuration() == 6.00` (the 6.0 s
    // decay delay); dotaoss sets duration to `delay + 15 ticks` = 6.50 s.
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(1),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(bex).attack(axe).until_hit_on(axe);
    s.hero(bex).stop();
    // Control: tracker row is present with 5 stacks on L1 Bex.
    assert_eq!(s.view(axe).effect_stacks(Ef::BEX_MADNESS_TRACKER), Some(5));
    assert_eq!(
        s.view(axe).effect_duration(Ef::BEX_MADNESS_TRACKER),
        Some(6.s())
    );
}

#[test]
#[ignore = "pv3 RED: Howling Mass barrier absent from UnitView.barriers; live 7029 exposes 600 all-damage shield, dotaoss barriers.len() == 0"]
fn bex_howling_mass_publishes_its_all_damage_barrier() {
    // R1 Howling Mass grants a 600 all-damage barrier (shown as the white barrier bar on live
    // Dota 7029, soaking 500 Pure damage with zero HP loss). dotaoss tracks `barrier_remaining`
    // inside `bex.howling_masses` and never projects it into `UnitView.barriers` (empty `[]`).
    let (mut s, [bex, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .learn(Ab::BEX_HOWLING_MASS, 1),
        Seat::dire(HeroId::AXE).east(400).item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    // Control: Howling Mass is active and absorbs 500 Pure damage with zero HP lost.
    assert!(s.view(bex).has_effect(Ef::BEX_HOWLING_MASS));
    let barriers = s.view(bex).barriers.clone();
    assert_eq!(
        barriers.len(),
        1,
        "Howling Mass barrier missing from UnitView.barriers"
    );
    assert_eq!((barriers[0].remaining, barriers[0].maximum), (600, 600));
}

#[test]
#[ignore = "pv3 RED: Engorge disgorge knockback has no vertical arc; live 7029 peak Z 176.34u (knockback_enemy_height=300), dotaoss forced.height 0.00000"]
fn bex_engorge_disgorge_launches_victims_into_the_air() {
    // KV `bex_engorge`: `knockback_enemy_height = 300`.
    // Live Dota 7029: disgorged victim rises high off the ground (Z offset 176.34u mid-arc).
    // dotaoss ignores `knockback_enemy_height` and leaves `UnitView.height == 0`.
    let (mut s, [bex, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .learn(Ab::BEX_HOWLING_MASS, 3),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_ENGORGE, 3.s());
    // Control: disgorge knockback modifier is active on Sven.
    assert!(
        s.view(sven)
            .has_effect(Ef::BEX_HOWLING_MASS_EJECTION_KNOCKBACK)
    );
    let mut peak = Fixed::ZERO;
    for _ in 0..15 {
        if let Some(forced) = s.view(sven).forced {
            peak = peak.max(forced.height);
        }
        s.advance(33.ms());
    }
    assert!(
        peak > Fixed::from_int(100),
        "disgorge knockback should arc airborne (live peak > 176u, Rust peak {peak})"
    );
}

#[test]
#[ignore = "pv3 RED: Bex Tendril is owner-controllable on wire; live 7029 IsControllableByAnyPlayer()==false (Some(0)), dotaoss controllable_by=None"]
fn bex_tendril_is_uncontrollable() {
    // Live Dota 7029: `npc_dota_bex_tendril` reports `IsControllableByAnyPlayer() == false`.
    let (mut s, [bex, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .passive()
    .build();
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(200))
        .until_cast();
    s.advance(500.ms());
    let tendril = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);
    let view = s.unit_view(tendril);
    // Control: Tendril has 60 max HP.
    assert_eq!(view.max_hp, 60);
    assert_eq!(
        view.controllable_by(),
        Some(0),
        "Tendril is uncontrollable in live 7029 (ctrl=false)"
    );
}
