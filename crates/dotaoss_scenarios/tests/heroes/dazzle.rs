//! Black-box causal E2E tests for Dazzle (7.42a).

use dotaoss_core::heroes::dazzle::data::DAZZLE_NOTHL_PROJECTION_V;
use dotaoss_core::{Bonus, hero_def};
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, ModifierSpec,
    StatusFlags, TalentSlot, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, dist_units, east, offset,
};

use dotaoss_scenarios::helpers::{
    ab_hits, ab_hits_over, cast_on_hits, duel, fx, pduel, pvs_pudge, vs_pudge,
};

fn dazz(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::DAZZLE, dx, lvl, skills)
}

fn find_body(s: &TestServer, v: SeatHandle) -> UnitHandle {
    s.require_unit(v, |u| {
        u.effects.iter().any(|e| e.id == Ef::NOTHL_PROJECTION_BODY)
    })
}

#[test]
fn dazzle_l1_stats_and_innate_weave_match_742a_vpk_and_replay() {
    let (mut s, [d, foe]) = dazz(500, 1, &[]);
    let (st, def) = (s.view(d), hero_def(HeroId::DAZZLE).unwrap());
    let a = st.attributes;
    assert_eq!(
        (st.primary, a.strength, a.agility, a.intelligence),
        (None, fx(19), fx(20), fx(23))
    );
    assert_eq!(
        (
            st.max_hp,
            st.max_mana,
            st.attack_damage_min,
            st.attack_damage_max - st.attack_damage_min
        ),
        (580, 351, 46, 6)
    );
    assert_eq!((st.move_speed, st.attack_range), (fx(305), fx(575)));
    assert_eq!(
        (
            def.unit.projectile_speed,
            def.unit.attack_time,
            st.attack_time
        ),
        (Some(1200), 1700, dotaoss_proto::GameSpan::from_millis(1416),)
    );
    assert!(dotaoss_core::is_hero_innate(Ab::INNATE_WEAVE));

    // L1 Weave applies -1.1 armor and survives basic dispel.
    let arm0 = s.view(foe).armor;
    s.hero(d)
        .learn(Ab::POISON_TOUCH, 1)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::INNATE_WEAVE_ARMOR);
    assert_eq!(s.view(foe).armor, arm0 - Fixed::from_ratio(11, 10));
    s.activate_lotus(foe);
    s.advance(150.ms());
    s.expect_effect(foe, Ef::INNATE_WEAVE_ARMOR);
}

#[test]
fn poison_touch_hits_cone_refreshes_and_increases_slow_on_attack_and_respects_l25_undispellable() {
    let base = Vec2::from_ints(7000, 7000);
    let (mut s, [d, foe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE).at(base).level(7).skills(&[
            (Ab::POISON_TOUCH, 3),
            (Ab::SHALLOW_GRAVE, 1),
            (Ab::SHADOW_WAVE, 1),
        ]),
        Seat::dire(HeroId::PUDGE).at(east(base, 400)).held(),
    ])
    .build();
    s.hero(d)
        .control(d, ControlKind::Disarm, 2.6.s())
        .control(foe, ControlKind::Disarm, 20.s());
    let extra = s.spawn_demo_melee_creep(d, Team::Dire, offset(base, 500, 80));
    let arm0 = s.view(foe).armor;

    s.hero(d)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.wait_until(1.s(), "cone hits creep", |s| {
        s.unit_view(extra).has_effect(Ef::POISON_TOUCH)
    });
    assert_eq!(s.view(foe).armor, arm0 - Fixed::from_ratio(17, 10));
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(foe).move_speed,
        Fixed::from_ratio(280 * 81, 100),
        "-19% slow"
    );

    assert_eq!(
        ab_hits_over(&mut s, d, foe, Ab::POISON_TOUCH, 2.05.s()),
        [39, 39]
    );
    let rem0 = s.view(foe).effect_remaining(Ef::POISON_TOUCH).unwrap();

    // 2 attacks add -7% slow (-19% -> -26%) and refresh full duration.
    s.wait_status_end(d, StatusFlags::DISARMED);
    s.hero(d).apply_modifier(
        d,
        ModifierSpec {
            attack_speed: 400,
            ..ModifierSpec::NOMINAL
        },
        10.s(),
    );
    for _ in 0..2 {
        s.hero(d).attack(foe).until_hit_on(foe);
        s.hero(d).stop();
    }
    let (rem1, dur1) = (
        s.view(foe).effect_remaining(Ef::POISON_TOUCH).unwrap(),
        s.view(foe).effect_duration(Ef::POISON_TOUCH).unwrap(),
    );
    assert!(rem1 > rem0 && rem1 + 100.ms() >= dur1);
    // Fixed-point arithmetic gives the value exactly.
    assert_eq!(
        s.view(foe).move_speed,
        Fixed::from_ratio(280 * 74, 100),
        "-26% slow"
    );

    // Basic dispel removes before L25, NOT after L25 undispellable talent.
    s.activate_lotus(foe);
    s.hero(foe).hold();
    s.wait_effect_end(foe, Ef::POISON_TOUCH);
    s.hero(d)
        .level(25)
        .learn(Ab::POISON_TOUCH, 1)
        .talent(TalentSlot(7))
        .refresh_hero(true, true)
        .control(d, ControlKind::Disarm, 10.s());
    s.hero(foe).refresh_hero(true, true);
    s.hero(d)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe);
    s.advance(150.ms());
    s.expect_effect(foe, Ef::POISON_TOUCH);
}

// Whole HP differences can only floor or ceil the sum of the heal and regeneration.
fn check_wave(
    s: &TestServer,
    target: SeatHandle,
    start: std::time::Duration,
    before: i32,
    heal: Fixed,
) {
    let frames = ((s.game_time() - start).as_nanos() * 30 + 500_000_000) / 1_000_000_000;
    let unit = s.view(target);
    let gain = heal + unit.hp_regen.mul_ratio(frames as i32, 30);
    assert!(
        (gain.to_int()..=-(-gain).to_int()).contains(&(unit.hp - before)),
        "gain={gain:?}, delta={}",
        unit.hp - before
    );
}

#[test]
fn shallow_grave_rejects_enemies_prevents_death_at_1hp_amplifies_healing_and_dies_to_culling_blade()
{
    let (mut s, [d, foe, axe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE).level(7).skills(&[
            (Ab::POISON_TOUCH, 1),
            (Ab::SHALLOW_GRAVE, 4),
            (Ab::SHADOW_WAVE, 1),
        ]),
        Seat::dire(HeroId::PUDGE).east(500).held(),
        Seat::dire(HeroId::AXE)
            .east(-100)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .held(),
    ])
    .build();
    s.hero(d)
        .try_cast_on(Ab::SHALLOW_GRAVE, foe)
        .expect_any_rejected();

    let arm0 = s.view(d).armor;
    s.hero(d)
        .cast_on(Ab::SHALLOW_GRAVE, d)
        .until_effect(d, Ef::SHALLOW_GRAVE);
    assert_eq!(s.view(d).armor, arm0 + Fixed::from_ratio(17, 10));

    s.deal_damage(foe, d, 5000, DamageKind::Pure);
    s.advance(60.ms());
    assert_eq!(s.view(d).hp, 1);

    let before = s.view(d).hp;
    let start = s.game_time();
    s.hero(d).cast_on(Ab::SHADOW_WAVE, d).until_cast();
    // Nine whole 10% missing-HP brackets grant 9% each on the 85 heal.
    check_wave(&s, d, start, before, Fixed::from_ratio(85 * 181, 100));

    s.deal_damage(foe, d, 5000, DamageKind::Pure);
    s.advance(50.ms());
    s.expect_effect(d, Ef::SHALLOW_GRAVE);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, d);
    s.wait_death(d);
}

#[test]
fn shadow_wave_heals_allies_deals_overlapping_physical_damage_and_scepter_bounces_with_cd_increase()
{
    let (mut s, [d, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE).level(7).skills(&[
            (Ab::POISON_TOUCH, 1),
            (Ab::SHALLOW_GRAVE, 1),
            (Ab::SHADOW_WAVE, 4),
        ]),
        Seat::dire(HeroId::PUDGE).east(150).passive(),
        Seat::rad(HeroId::SVEN).at(arena_offset(0, 50)).passive(),
    ])
    .build();
    s.hero(d).control(d, ControlKind::Disarm, 1.s());
    s.set_hp(d, 200);
    s.set_hp(ally, 200);
    s.hero(foe).spell_immune(15.s());

    s.hero(d)
        .try_cast_on(Ab::SHADOW_WAVE, foe)
        .expect_any_rejected();
    let (start, dhp0, ahp0) = (s.game_time(), s.view(d).hp, s.view(ally).hp);
    assert_eq!(
        cast_on_hits(&mut s, d, Ab::SHADOW_WAVE, ally, foe),
        [129, 129]
    );
    let cd0 = s.view(d).ability_cooldown_remaining(Ab::SHADOW_WAVE);
    check_wave(&s, d, start, dhp0, fx(145));
    check_wave(&s, ally, start, ahp0, fx(145));

    // Scepter: unchanged CD, targets enemy directly, single heal on Dazzle, 3 bounces + instant attack.
    s.wait_status_end(d, StatusFlags::DISARMED);
    s.hero(foe).set_pools(100, 100);
    s.hero(d).scepter().refresh_hero(true, true).hold();
    s.set_hp(d, 100);
    let (start, dhp1, fhp0, m) = (s.game_time(), s.view(d).hp, s.view(foe).hp, s.checkpoint());
    s.hero(d).cast_on(Ab::SHADOW_WAVE, foe).until_cast();
    let cd1 = s.view(d).ability_cooldown_remaining(Ab::SHADOW_WAVE);
    s.hero(d).hold();
    assert_eq!(cd1, cd0);
    check_wave(&s, d, start, dhp1, fx(145));
    s.wait_until(1.s(), "Scepter instant attack", |s| {
        s.events_for(d).since(m).damaged(foe).by_attack().any()
    });
    assert_eq!(ab_hits(&s, d, m, foe, Ab::SHADOW_WAVE), [129, 129, 129]);
    assert!(s.view(foe).hp < fhp0 - 129 * 3);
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
    // On the 30 Hz tick grid the duration is exact.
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
fn patch_742a_shadow_wave_talent_and_projection_shard_ranges() {
    let (mut s, [d, foe]) = dazz(850, 10, &[(Ab::SHADOW_WAVE, 1), (Ab::NOTHL_PROJECTION, 1)]);
    s.hero(d)
        .scepter()
        .cast_on(Ab::SHADOW_WAVE, foe)
        .until_cast();
    assert!(s.view(d).pos.x > ARENA_WEST.x);
    s.hero(d).stop();
    s.advance(50.ms());
    s.hero(d)
        .at(ARENA_WEST)
        .talent(TalentSlot(0))
        .refresh_hero(true, true)
        .hold()
        .cast_on(Ab::SHADOW_WAVE, foe)
        .until_cast();
    assert!(dist_units(s.view(d).pos, ARENA_WEST) <= 5);

    // Shard +200 Nothl Projection range (450 -> 650) verified causally from 600u.
    let base = Vec2::from_ints(7000, 7000);
    s.hero(d).stop().refresh_hero(true, true);
    s.advance(50.ms());
    s.hero(d)
        .at(base)
        .hold()
        .cast_on(Ab::NOTHL_PROJECTION, east(base, 600))
        .until_cast();
    assert!(s.unit_view(find_body(&s, d)).pos.x > base.x + fx(50));

    s.hero(d)
        .reset_hero()
        .level(10)
        .learn(Ab::NOTHL_PROJECTION, 1)
        .shard()
        .at(base)
        .hold()
        .cast_on(Ab::NOTHL_PROJECTION, east(base, 600))
        .until_cast();
    assert!(dist_units(s.unit_view(find_body(&s, d)).pos, base) <= 5);

    let Bonus::Add(vals) = DAZZLE_NOTHL_PROJECTION_V.leash_start.value.bonuses[0].1 else {
        panic!("unexpected leash_start bonus");
    };
    assert_eq!(
        DAZZLE_NOTHL_PROJECTION_V.leash_start.value.at(1).0 + vals[0].0,
        2_050_000
    );
}

#[test]
fn poison_touch_impact_deals_no_instant_damage() {
    let (mut s, [d, foe]) = pvs_pudge(HeroId::DAZZLE, 400, 7, &[(Ab::POISON_TOUCH, 4)]);
    let (hp0, m) = (s.view(foe).hp, s.checkpoint());
    s.hero(d)
        .cast_on(Ab::POISON_TOUCH, foe)
        .until_effect(foe, Ef::POISON_TOUCH);
    s.advance(70.ms());
    assert_eq!(s.view(foe).hp, hp0);
    assert!(ab_hits(&s, d, m, foe, Ab::POISON_TOUCH).is_empty());
    assert_eq!(
        ab_hits_over(&mut s, d, foe, Ab::POISON_TOUCH, 1.05.s()),
        [51]
    );
}

#[test]
fn disarmed_dazzle_deals_spell_damage_without_a_scepter_shadow_wave_attack() {
    let (mut s, [d, axe]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(18)
            .max_abilities()
            .scepter()
            .refresh(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    s.hero(d).control(d, ControlKind::Disarm, 4.s());
    let m = s.checkpoint();
    s.hero(d).cast_on(Ab::SHADOW_WAVE, d).until_cast();
    s.advance(0.5.s());
    assert!(s.view(d).has_status(StatusFlags::DISARMED));
    assert!(!ab_hits(&s, d, m, axe, Ab::SHADOW_WAVE).is_empty());
    s.events_for(d)
        .since(m)
        .damaged(axe)
        .by_source_seat(d)
        .by_attack()
        .assert_none();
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

#[test]
fn dazzle_nothl_projection_travels_at_1700_speed_not_instant_blink() {
    let (mut s, [d, _]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(6)
            .learn(Ab::NOTHL_PROJECTION, 1),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(2000, 14000)),
    ])
    .passive()
    .build();
    let (p0, dest) = (s.view(d).pos, arena_east(450));
    s.hero(d)
        .cast_on(Ab::NOTHL_PROJECTION, dest)
        .until_effect(d, Ef::NOTHL_PROJECTION_SOUL);
    // One frame of projection at 1700 units/s, floored by dist_units.
    assert_eq!(dist_units(s.view(d).pos, p0), 1700 / 30);
    s.advance(0.35.s());
    assert_eq!(s.view(d).pos, dest);
}

/// [Track 2 / Run #1 C0063 (310 hits)] Dazzle Nothl Projection body is `stunned` and vulnerable (NOT `invulnerable`, `debuff_immune`, or `phased`).
///
/// - Dota `7.42a`: while Dazzle's soul projects out, Dazzle's physical body stays vulnerable and
///   `stunned == true` (`invulnerable == false`, `debuff_immune == false`, `phased == false`).
/// - `DotaOSS`: erroneously applies `invulnerable=true, debuff_immune=true, phased=true, stunned=false`
///   to Dazzle's physical body.
/// - Root cause: `crates/dotaoss_server/src/game/systems/dazzle.rs` (`cast_nothl_projection`).
#[test]
#[ignore = "pv3 RED: W22 hero lane (layers of G-ARCH-1..8)"]
fn dotaoss_bug_dazzle_nothl_projection_body_flags() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [dazzle, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dazzle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dazzle_nothl_projection"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(dazzle)
        .cast_on(ab("dazzle_nothl_projection"), arena_east(250));
    s.advance(0.8.s());

    let obs = s.observe(dazzle);
    obs.stunned.assert_true();
    obs.invulnerable.assert_false();
    obs.debuff_immune.assert_false();
    obs.phased.assert_false();
}

/// Dota refuses Shallow Grave on an invulnerable ally. The target checks at
/// `crates/dotaoss_server/src/game/systems/dazzle.rs:370` omit invulnerability.
#[test]
fn dotaoss_bug_shallow_grave_rejects_an_invulnerable_ally() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [dazzle, ally]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .learn(Ab::SHALLOW_GRAVE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(ally).invulnerable(true);
    s.observe(ally).invulnerable.assert_true();
    s.hero(dazzle)
        .try_cast_on(Ab::SHALLOW_GRAVE, ally)
        .allow_rejected();
    s.advance(600.ms());
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn dazzle_weave_persists_through_a_friendly_manta_dispel() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [dazzle, axe]) = arena_all([
        Seat::rad(HeroId::DAZZLE)
            .at(ARENA)
            .learn(AbilityId::POISON_TOUCH, 1),
        Seat::dire(HeroId::AXE).at(east(200)).item(ItemId::MANTA),
    ]);
    s.hero(dazzle)
        .cast_on(AbilityId::POISON_TOUCH, axe)
        .until_effect(axe, EffectId::INNATE_WEAVE_ARMOR);
    s.hero(axe).use_item(ItemId::MANTA).until_cast_within(1.s());
    s.advance(250.ms());
    s.expect_effect(axe, EffectId::INNATE_WEAVE_ARMOR);
}
