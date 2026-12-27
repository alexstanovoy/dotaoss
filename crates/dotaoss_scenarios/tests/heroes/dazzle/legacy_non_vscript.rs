//! Nothl Projection scenarios that read views the live oracle cannot replay.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, RejectReason,
    StatusFlags,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, UnitHandle, arena_east, east};

use dotaoss_scenarios::helpers::{duel, fx, pduel, pvs_pudge};

use super::nothl_soul;

fn wait_soul_at(s: &mut TestServer, soul: UnitHandle, at: dotaoss_proto::Vec2) {
    s.wait_until(1.5.s(), "the soul reaches its spot", |s| {
        s.unit_view(soul).pos == at
    });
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
    s.hero(d)
        .cast_on(Ab::NOTHL_PROJECTION, target)
        .until_effect(d, Ef::NOTHL_PROJECTION_BODY);
    let soul = nothl_soul(&mut s, d);
    wait_soul_at(&mut s, soul, target);
    let out = s.unit_view(soul);
    assert!(out.is_invulnerable() && out.is_phased());
    assert_eq!(
        (
            out.ability_level(Ab::NOTHL_PROJECTION_END),
            out.ability_level(Ab::THROUGH_THE_REALM)
        ),
        (Some(3), Some(3))
    );
    assert_eq!(s.view(d).ability_level(Ab::NOTHL_PROJECTION_END), None);

    assert_eq!(s.view(d).pos, p0);
    let hp0 = s.view(d).hp;
    s.hero(foe).hit(d, 200, DamageKind::Pure);
    s.advance(50.ms());
    assert_eq!(hp0 - s.view(d).hp, 200);
    assert_eq!(s.unit_view(soul).hp, s.view(d).hp);

    // End waits for the 1.0 s of min_duration; Poison Touch hexes; Shadow Wave 50% CD; Grave heals 375 on end.
    s.unit(soul)
        .try_cast(Ab::NOTHL_PROJECTION_END)
        .expect_rejected(RejectReason::OnCooldown);

    s.unit(soul)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH_HEX);
    assert!(s.view(foe).is_hexed());
    s.unit(soul).cast_on(Ab::SHADOW_WAVE, d).until_cast();
    assert_eq!(
        s.unit_view(soul)
            .ability_cooldown_remaining(Ab::SHADOW_WAVE),
        3.5.s(),
        "50% CD"
    );
    s.unit(soul)
        .cast_on(Ab::SHALLOW_GRAVE, d)
        .until_effect(d, Ef::SHALLOW_GRAVE);

    s.advance(0.6.s());
    s.unit(soul).cast(Ab::NOTHL_PROJECTION_END);
    s.wait_for_unit_gone(soul, 2.s());
    assert!(!s.view(d).is_stunned());
    assert_eq!(s.view(d).pos, p0);

    s.hero(d).set_pools(10, 100);
    let hpg = s.view(d).hp;
    s.wait_effect_end(d, Ef::SHALLOW_GRAVE);
    assert!(s.view(d).hp >= hpg + 375);

    // Through the Realm pulls the body to the soul, stunned by others or not; killing the body kills Dazzle.
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::NOTHL_PROJECTION, target)
        .until_effect(d, Ef::NOTHL_PROJECTION_BODY);
    let soul = nothl_soul(&mut s, d);
    wait_soul_at(&mut s, soul, target);
    s.hero(foe).stun(d, 2.s());
    s.unit(soul).cast(Ab::THROUGH_THE_REALM);
    s.wait_for_unit_gone(soul, 2.s());
    assert_eq!(s.view(d).pos, target);

    s.wait_status_end(d, StatusFlags::STUNNED);
    s.hero(d)
        .refresh_hero(true, true)
        .cast_on(Ab::NOTHL_PROJECTION, east(target, 300))
        .until_effect(d, Ef::NOTHL_PROJECTION_BODY);
    let soul = nothl_soul(&mut s, d);
    while s.try_view(d).is_some_and(|u| u.hp > 0) {
        let left = s.view(d).hp.clamp(1, 1000) as u32;
        s.hero(foe).hit(d, left, DamageKind::Pure);
    }
    s.wait_death(d);
    s.wait_for_unit_gone(soul, 100.ms());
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
    let soul = nothl_soul(&mut s, d);
    let start = s.view(d).pos;
    s.wait_until(2.s(), "the soul leaves", |s| {
        !s.unit_view(soul).pos.within(start, fx(200))
    });
    s.hero(d).control(d, ControlKind::Root, 4.s());
    assert!(s.view(d).has_status(StatusFlags::ROOTED));
    s.unit(soul)
        .try_cast(Ab::THROUGH_THE_REALM)
        .allow_rejected();
    s.advance(0.4.s());
    assert!(s.view(d).pos.within(start, Fixed::from_ratio(1, 100)));
    assert!(s.try_unit_view(soul).is_some());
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
        .until_effect(d, Ef::NOTHL_PROJECTION_BODY);
    let soul = nothl_soul(&mut s, d);
    s.advance(1.1.s());
    s.hero(lion).control(d, ControlKind::Stun, 6.s());
    s.unit(soul).cast(Ab::NOTHL_PROJECTION_END);
    s.wait_effect_end(d, Ef::NOTHL_PROJECTION_BODY);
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
        .until_effect(d, Ef::NOTHL_PROJECTION_BODY);
    let soul = nothl_soul(&mut s, d);
    s.advance(1.1.s());
    s.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, d)
        .until_effect(d, Ef::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(
        s.view(d).armor - armor_base,
        Fixed::from_int(-20),
        "Corrosive Haze level 3 reduces the body's armor by 20"
    );

    s.unit(soul).cast(Ab::NOTHL_PROJECTION_END);
    s.wait_effect_end(d, Ef::NOTHL_PROJECTION_BODY);
    assert!(
        s.view(d).has_effect(Ef::SLARDAR_AMPLIFY_DAMAGE),
        "Corrosive Haze stays on Dazzle"
    );
    assert_eq!(
        s.view(d).armor - armor_base,
        Fixed::from_int(-20),
        "Corrosive Haze keeps its -20 armor"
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
        .until_effect(d, Ef::NOTHL_PROJECTION_BODY);
    s.hero(omni).cast_on(Ab::PURIFICATION, d).until_cast();
    s.advance(1.s());
    assert!(s.view(d).hp >= (hp0 + 270).min(s.view(d).max_hp));
}
