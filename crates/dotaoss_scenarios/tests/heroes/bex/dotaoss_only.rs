//! What the client is told of Bex beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{
    AbilityId as Ab, BarrierKind, DamageKind, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId,
    TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// The buttons shown, in order.
fn bar(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat)
        .visible_abilities()
        .map(|button| button.id)
        .collect()
}

#[test]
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
fn bex_howling_mass_publishes_its_all_damage_barrier() {
    // R1 Howling Mass grants a 600 all-damage barrier projected directly from `BarrierPool`.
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
    assert!(s.view(bex).has_effect(Ef::BEX_HOWLING_MASS));
    let barriers = s.view(bex).barriers.clone();
    assert_eq!(
        barriers.len(),
        1,
        "Howling Mass barrier missing from UnitView.barriers"
    );
    assert_eq!((barriers[0].remaining, barriers[0].maximum), (600, 600));
    assert_eq!(barriers[0].kind, BarrierKind::All);
    assert_eq!(barriers[0].effect, Some(Ef::BEX_HOWLING_MASS));
    assert_eq!(
        barriers[0].inflictor,
        Some(Inflictor::Ability(Ab::BEX_HOWLING_MASS))
    );
}

#[test]
fn bex_howling_mass_barrier_drains_accumulates_shard_and_updates_view() {
    let (mut s, [bex, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .learn(Ab::BEX_COSMIC_HORRORS, 4)
            .learn(Ab::BEX_HOWLING_MASS, 1)
            .talent(TalentSlot::of::<4>()), // L20L: +350 shield per swallowed enemy hero
        Seat::dire(HeroId::AXE)
            .east(160)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.hero(bex).shard().item(ItemId::HEART);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(10.s());

    // Initial R1 barrier projects 600/600 in UnitView.barriers.
    let b0 = &s.view(bex).barriers;
    assert_eq!(b0.len(), 1);
    assert_eq!((b0[0].remaining, b0[0].maximum), (600, 600));

    // 350 Pure damage reduces projected barrier to 250/600 with zero HP lost and feeds Shard
    // retaliation through `drained`, releasing Cosmic Horror #0 (260 HP).
    let m0 = s.checkpoint();
    s.hero(bex).damage(350, DamageKind::Pure);
    s.observe_damage_since(m0, bex).total().assert_eq(0);
    let b1 = &s.view(bex).barriers;
    assert_eq!(b1.len(), 1);
    assert_eq!((b1[0].remaining, b1[0].maximum), (250, 600));
    let h0 = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.observe(h0).alive.assert_true();
    s.observe(h0).max_hp.assert_eq(260);

    // L20L Engorge on 1 enemy hero adds +350 to both remaining and capacity (250/600 -> 600/950).
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.advance(100.ms());
    let b2 = &s.view(bex).barriers;
    assert_eq!(b2.len(), 1);
    assert_eq!((b2[0].remaining, b2[0].maximum), (600, 950));

    // Breaking the remaining 600 barrier drops it from UnitView.barriers while keeping Howling Mass active.
    let m1 = s.checkpoint();
    s.hero(bex).damage(650, DamageKind::Pure);
    s.observe_damage_since(m1, bex).total().assert_eq(50);
    assert!(s.view(bex).barriers.is_empty());
    assert!(s.view(bex).has_effect(Ef::BEX_HOWLING_MASS));
}

#[test]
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

/// How many missiles of `ability` `viewer` sees.
fn missiles(s: &TestServer, viewer: SeatHandle, ability: Ab) -> usize {
    s.view_of(viewer)
        .projectiles
        .iter()
        .filter(|shot| shot.inflictor == Some(Inflictor::Ability(ability)))
        .count()
}

#[test]
#[ignore = "pv3 RED: no client is shown what Bex throws or the waves of his Shriek"]
fn the_horrors_and_the_shriek_of_bex_are_shown_in_flight() {
    let (mut s, [bex, foe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .skills(&[(Ab::BEX_COSMIC_HORRORS, 4), (Ab::BEX_SHRIEK, 4)]),
        Seat::dire(HeroId::AXE).east(700).item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(700))
        .until_cast();
    s.advance(100.ms());
    for viewer in [bex, foe] {
        assert_eq!(missiles(&s, viewer, Ab::BEX_COSMIC_HORRORS), 1);
    }
    s.hero(bex)
        .cast_on(Ab::BEX_SHRIEK, arena_east(700))
        .until_cast();
    s.advance(200.ms());
    assert!(missiles(&s, foe, Ab::BEX_SHRIEK) > 0);
}

#[test]
#[ignore = "pv3 RED: no client is shown the missile a Mad hero throws at his ally"]
fn the_blow_of_a_mad_hero_is_shown_in_flight() {
    let (mut s, [bex, sven, _]) = TestServer::arena([
        Seat::rad(HeroId::BEX).level(20).item("item_moon_shard"),
        Seat::dire(HeroId::SVEN).east(220).items(["item_heart"; 2]),
        Seat::dire(HeroId::LINA)
            .offset(220, 450)
            .items(["item_heart"; 2]),
    ])
    .passive()
    .build();
    for _ in 0..10 {
        s.hero(bex).attack(sven).until_hit_on(sven);
        s.hero(bex).stop();
    }
    s.observe(sven)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
    let shown = (0..30).any(|_| {
        s.advance(33.ms());
        missiles(&s, bex, Ab::BEX_MADNESS) > 0
    });
    assert!(shown);
}
