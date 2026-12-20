//! Legacy non-VScript Nothl Projection coverage preserved intact.
//!
//! These 5 tests rely on `dotaoss`'s inverted Nothl Projection entity architecture (`rad_0` as
//! invulnerable soul + separate unnamed body unit looked up via `find_body`) and cannot replay on
//! live Dota 7029 until the `dotaoss_bug_dazzle_nothl_projection_body_flags` entity-inversion bug
//! is fixed and `dotaoss_testkit` exposes a handle for Dazzle's spawned soul clone.
//! (`dazzle_nothl_projection_travels_at_1700_speed_not_instant_blink` was dropped because it
//! asserted `rad_0` moved on cast, directly contradicted by live Dota 7029.)

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags,
};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east, east};

use dotaoss_scenarios::helpers::{duel, fx, pduel, pvs_pudge};

fn find_body(s: &TestServer, v: SeatHandle) -> UnitHandle {
    s.require_unit(v, |u| {
        u.effects.iter().any(|e| e.id == Ef::NOTHL_PROJECTION_BODY)
    })
}

#[test]
fn nothl_projection_spawns_attackable_physical_body_with_shared_hp_and_supports_end_and_through_the_realm()
 {
    let skills = [
        (Ab::POISON_TOUCH, 4),
        (Ab::SHALLOW_GRAVE, 4),
        (Ab::SHADOW_WAVE, 4),
        (Ab::NOTHL_PROJECTION, 3),
    ];
    let (mut s, [d, foe]) = pvs_pudge(HeroId::DAZZLE, 600, 18, &skills);
    s.hero(d).shard();
    s.hero(foe).item(ItemId::HEART);

    let (p0, target) = (s.view(d).pos, east(s.view(d).pos, 200));
    s.hero(d).cast_on(Ab::NOTHL_PROJECTION, target);
    s.wait_until(1.5.s(), "soul reaches target", |s| {
        let u = s.view(d);
        u.is_invulnerable() && u.is_phased() && u.pos == target
    });
    assert_eq!(
        (
            s.view(d).ability_level(Ab::NOTHL_PROJECTION_END),
            s.view(d).ability_level(Ab::THROUGH_THE_REALM)
        ),
        (Some(3), Some(3))
    );

    let body = find_body(&s, d);
    assert_eq!(s.unit_view(body).pos, p0);
    let hp0 = s.view(d).hp;
    s.hero(foe).damage_on(body, 200, DamageKind::Pure);
    s.advance(50.ms());
    assert_eq!(hp0 - s.view(d).hp, 200);

    // End refused during first 1.0s min_duration; Poison Touch hexes; Shadow Wave 50% CD; Grave heals 375 on end.
    s.hero(d).cast(Ab::NOTHL_PROJECTION_END);
    s.advance(150.ms());
    assert!(s.view(d).is_invulnerable());

    s.hero(d)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH_HEX);
    assert!(s.view(foe).is_hexed());
    s.hero(d).cast_on(Ab::SHADOW_WAVE, d).until_cast();
    assert_eq!(
        s.view(d).ability_cooldown_remaining(Ab::SHADOW_WAVE),
        3.5.s(),
        "50% CD"
    );
    s.hero(d).cast_on(Ab::SHALLOW_GRAVE, d).until_cast();

    s.advance(0.6.s());
    s.hero(d).cast(Ab::NOTHL_PROJECTION_END);
    s.wait_until(2.s(), "soul returns", |s| {
        !s.view(d).is_invulnerable() && s.view(d).pos == p0
    });
    assert!(s.try_unit_view(body).is_none());

    s.hero(d).set_pools(10, 100);
    let hpg = s.view(d).hp;
    s.wait_effect_end(d, Ef::SHALLOW_GRAVE);
    assert!(s.view(d).hp >= hpg + 375);

    // Through the Realm castable while stunned, pulls body to spirit; killing body kills Dazzle.
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::NOTHL_PROJECTION, target);
    s.wait_until(1.5.s(), "soul at target", |s| {
        s.view(d).is_invulnerable() && s.view(d).pos == target
    });
    let spos = s.view(d).pos;
    s.hero(foe).stun(d, 2.s());
    s.hero(d).cast(Ab::THROUGH_THE_REALM);
    s.wait_until(2.s(), "Through the Realm ends", |s| {
        !s.view(d).is_invulnerable()
    });
    assert_eq!(s.view(d).pos, spos);

    s.wait_status_end(d, StatusFlags::STUNNED);
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::NOTHL_PROJECTION, east(spos, 300));
    s.wait_until(1.s(), "2nd projection", |s| s.view(d).is_invulnerable());
    let body2 = find_body(&s, d);
    while s.try_view(d).is_some_and(|u| u.hp > 0) && s.try_unit_view(body2).is_some() {
        let dmg = s.unit_view(body2).hp.clamp(1, 1000) as u16;
        s.hero(foe).damage_on(body2, dmg, DamageKind::Pure);
    }
    s.wait_death(d);
}

#[test]
fn through_the_realm_cannot_pull_dazzles_rooted_body() {
    let (mut s, [d, _]) = duel(HeroId::DAZZLE, HeroId::AXE, 1000, 18, &[]);
    s.hero(d)
        .max_abilities()
        .shard()
        .refresh()
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(400))
        .until_cast();
    s.wait_until(1.s(), "Nothl body exists", |s| {
        s.find_unit(d, |u| {
            u.effects.iter().any(|e| e.id == Ef::NOTHL_PROJECTION_BODY)
        })
        .is_some()
    });
    let body = find_body(&s, d);
    let start = s.unit_view(body).pos;
    s.wait_until(2.s(), "spirit separates", |s| {
        !s.view(d).pos.within(start, fx(200))
    });
    s.hero(d).control(body, ControlKind::Root, 4.s());
    assert!(s.unit_view(body).has_status(StatusFlags::ROOTED));
    s.hero(d).try_cast(Ab::THROUGH_THE_REALM).allow_rejected();
    s.advance(0.4.s());
    assert!(
        s.unit_view(body)
            .pos
            .within(start, Fixed::from_ratio(1, 100))
    );
}

#[test]
fn dazzle_nothl_projection_end_preserves_body_stun() {
    let (mut s, [d, lion]) = pduel(
        HeroId::DAZZLE,
        HeroId::LION,
        150,
        6,
        &[(Ab::NOTHL_PROJECTION, 1)],
    );
    s.hero(d)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(-450))
        .until_effect(d, Ef::NOTHL_PROJECTION_SOUL);
    s.advance(1.1.s());
    let body = find_body(&s, lion);
    s.hero(lion).control(body, ControlKind::Stun, 6.s());
    assert!(s.unit_view(body).is_stunned());
    s.hero(d).cast(Ab::NOTHL_PROJECTION_END).until_cast();
    s.wait_effect_end(d, Ef::NOTHL_PROJECTION_SOUL);
    assert!(s.view(d).is_stunned());
}

#[test]
fn dazzle_nothl_projection_end_preserves_body_stat_delta_debuff() {
    let (mut s, [d, slardar]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(6)
            .learn(Ab::NOTHL_PROJECTION, 1),
        Seat::dire(HeroId::SLARDAR)
            .east(300)
            .level(25)
            .learn(Ab::CORROSIVE_HAZE, 3),
    ])
    .passive()
    .build();
    let armor_base = s.view(d).armor;
    s.hero(d)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(-450))
        .until_effect(d, Ef::NOTHL_PROJECTION_SOUL);
    s.advance(1.1.s());
    let body = find_body(&s, slardar);
    let body_armor_before = s.unit_view(body).armor;
    s.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, body)
        .until_effect(body, Ef::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(
        s.unit_view(body).armor - body_armor_before,
        Fixed::from_int(-20),
        "Corrosive Haze level 3 reduces physical body armor by 20"
    );

    s.hero(d).cast(Ab::NOTHL_PROJECTION_END).until_cast();
    s.wait_effect_end(d, Ef::NOTHL_PROJECTION_SOUL);
    assert!(
        s.view(d).has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE),
        "Corrosive Haze must transfer from body to Dazzle"
    );
    assert_eq!(
        s.view(d).armor - armor_base,
        Fixed::from_int(-20),
        "transferred Corrosive Haze must keep its -20 armor StatDelta"
    );
}

#[test]
fn dazzle_nothl_projection_body_preserves_ally_heal() {
    let (mut s, [d, omni, _]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(6)
            .learn(Ab::NOTHL_PROJECTION, 1),
        Seat::rad(HeroId::OMNIKNIGHT)
            .east(120)
            .level(7)
            .learn(Ab::PURIFICATION, 4),
        Seat::dire(HeroId::AXE).east(2250),
    ])
    .passive()
    .build();
    s.hero(d).set_pools(40, 100);
    let hp0 = s.view(d).hp;
    s.hero(d)
        .cast_on(Ab::NOTHL_PROJECTION, arena_east(-450))
        .until_effect(d, Ef::NOTHL_PROJECTION_SOUL);
    let body = find_body(&s, omni);
    s.hero(omni).cast_on(Ab::PURIFICATION, body).until_cast();
    s.advance(1.s());
    assert!(s.view(d).hp >= (hp0 + 270).min(s.view(d).max_hp));
}
