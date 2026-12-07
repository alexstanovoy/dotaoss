//! End-to-end causal tests for Arc Warden.

use bota_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, CreepTier, EffectId as Ef, EventKind, Fixed, HeroId,
    Inflictor, ItemId, Order, RejectReason, RuneKind, SlotId, Team, UnitKind,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, UnitHandle, east, ms, offset, secs,
};

fn arc_duel(flux: u8, field: u8, wraith: u8, double: u8) -> (TestServer, SeatHandle, SeatHandle) {
    let (mut s, [arc, foe]) = TestServer::arena_duel_at(HeroId::ARC_WARDEN, HeroId::PUDGE, 2500);
    s.hero(arc).level(25);
    if flux > 0 {
        s.hero(arc).learn(Ab::FLUX, flux);
    }
    if field > 0 {
        s.hero(arc).learn(Ab::MAGNETIC_FIELD, field);
    }
    if wraith > 0 {
        s.hero(arc).learn(Ab::SPARK_WRAITH, wraith);
    }
    if double > 0 {
        s.hero(arc).learn(Ab::TEMPEST_DOUBLE, double);
    }
    s.hero(arc)
        .control(arc, ControlKind::Disarm, secs(60.0))
        .hold();
    s.hero(foe).hold();
    (s, arc, foe)
}

fn summon_double(s: &mut TestServer, arc: SeatHandle) -> UnitHandle {
    let main_id = s.view(arc).id;
    let before: Vec<_> = s
        .find_units(arc, |u| {
            u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id
        })
        .into_iter()
        .map(|h| h.id())
        .collect();
    let __v1 = s.view(arc).pos;
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, east(__v1, 300))
        .until_cast();
    s.wait_until(secs(1.5), "Tempest Double spawns", |s| {
        !s.find_units(arc, |u| {
            u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id && !before.contains(&u.id)
        })
        .is_empty()
    });
    let body = s.find_units(arc, |u| {
        u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id && !before.contains(&u.id)
    })[0];
    s.unit(body).hold();
    body
}

fn dire_creep(s: &mut TestServer, arc: SeatHandle, dx: i32, dy: i32) -> UnitHandle {
    let c = s.spawn_demo_lane_creep(
        arc,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        offset(ARENA_WEST, dx, dy),
    );
    s.hero(arc).control(c, ControlKind::Disarm, secs(60.0));
    s.unit(c).hold();
    c
}

fn take_rune_at(s: &mut TestServer, actor: UnitHandle, kind: RuneKind) {
    let at = s.unit_view(actor).pos;
    let (rune_id, rpos) = s.spawn_and_find_rune(actor.controller(), kind, at);
    s.unit(actor).at(rpos).hold();
    s.advance(ms(50));
    s.unit(actor).take(rune_id);
    s.wait_until(secs(1.0), "rune picked up", |s| {
        s.view_of(actor.controller()).rune_of_kind(kind).is_none()
    });
}

// --- Flux ---

#[test]
fn flux_slows_ticks_half_second_respects_allies_and_dispels() {
    let (mut s, arc, _foe) = arc_duel(1, 0, 0, 0);
    let creep = dire_creep(&mut s, arc, 400, 0);
    let speed0 = s.unit_view(creep).move_speed;

    let mark = s.checkpoint();
    s.hero(arc).cast_on(Ab::FLUX, creep).until_cast();
    assert!(
        !s.unit_view(creep).is_silenced(),
        "without Scepter, Flux does not silence"
    );
    assert!(
        (s.unit_view(creep).move_speed - Fixed::from_ratio(speed0.to_int() * 80, 100))
            .abs()
            .raw
            <= 64
    );
    s.advance(secs(1.05));
    assert_eq!(
        s.events_for(arc)
            .since(mark)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(Ab::FLUX))
            .amounts(),
        [7, 8],
        "L1 Flux deals 15 DPS in half-second beats (7, 8)"
    );

    // Radiant company near Dire victim does NOT mute Flux.
    let rad_creep = s.spawn_demo_lane_creep(
        arc,
        Team::Radiant,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        offset(ARENA_WEST, 400, 100),
    );
    s.unit(rad_creep).hold();
    let m_rad = s.checkpoint();
    s.advance(secs(0.55));
    assert!(
        s.events_for(arc)
            .since(m_rad)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(Ab::FLUX))
            .total()
            > 0
    );

    // Dire ally within 225u mutes Flux slow & damage; moving ally away resumes burn!
    let company = dire_creep(&mut s, arc, 400, 200);
    s.advance(ms(100));
    let m_mute = s.checkpoint();
    s.advance(secs(0.8));
    assert_eq!(s.unit_view(creep).move_speed, speed0);
    assert_eq!(
        s.events_for(arc)
            .since(m_mute)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(Ab::FLUX))
            .total(),
        0
    );
    s.unit(company).at(offset(ARENA_WEST, 400, 900)).hold();
    let m_res = s.checkpoint();
    s.advance(secs(0.8));
    assert!(
        s.events_for(arc)
            .since(m_res)
            .damaged_unit(creep.id())
            .by(Inflictor::Ability(Ab::FLUX))
            .total()
            > 0
    );

    // Scepter Flux silences while alone, lasts 8s, and deals +50% DPS (11 per beat at L1).
    let (mut s2, arc2, _) = arc_duel(1, 0, 0, 0);
    s2.hero(arc2).scepter();
    let c2 = dire_creep(&mut s2, arc2, 400, 0);
    let m2 = s2.checkpoint();
    s2.hero(arc2).cast_on(Ab::FLUX, c2).until_cast();
    assert!(s2.unit_view(c2).is_silenced());
    let dur = s2.ticks_to_dur(
        s2.unit_view(c2)
            .effect(Ef::FLUX_DEBUFF)
            .expect("flux")
            .ticks_total
            .expect("timed"),
    );
    assert!(
        (dur.as_secs_f64() - 8.0).abs() < 0.2,
        "Scepter Flux lasts 8s, got {dur:?}"
    );
    s2.advance(secs(0.55));
    assert_eq!(
        s2.events_for(arc2)
            .since(m2)
            .damaged_unit(c2.id())
            .by(Inflictor::Ability(Ab::FLUX))
            .amounts(),
        [11]
    );

    // Basic dispel removes Flux cleanly with zero phantom damage in final 0.5s window.
    let (mut s3, arc3, foe3) = arc_duel(4, 0, 0, 0);
    s3.hero(foe3)
        .at(east(ARENA_WEST, 400))
        .item(ItemId::LOTUS_ORB)
        .hold();
    s3.hero(arc3).cast_on(Ab::FLUX, foe3).until_cast();
    s3.advance(secs(5.55));
    assert!(s3.view(foe3).has_effect(Ef::FLUX_DEBUFF));
    let m3 = s3.checkpoint();
    s3.hero(foe3).use_item_on(ItemId::LOTUS_ORB, foe3);
    s3.wait_for_effect_end(foe3, Ef::FLUX_DEBUFF, secs(0.5));
    s3.advance(secs(0.8));
    assert_eq!(
        s3.events_for(arc3)
            .since(m3)
            .damaged(foe3)
            .by(Inflictor::Ability(Ab::FLUX))
            .total(),
        0,
        "dispelling Flux in final 0.5s leaves 0 phantom damage"
    );
}

// --- Magnetic Field ---

#[test]
fn magnetic_field_evasion_true_strike_attack_speed_towers_and_fog_runes() {
    let (mut s, [arc, sniper, lina, ally_sven]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN).at(ARENA_WEST),
            SeatSpec::dire(HeroId::SNIPER).at(east(ARENA_WEST, 700)),
            SeatSpec::dire(HeroId::LINA).at(east(ARENA_WEST, 150)),
            SeatSpec::radiant(HeroId::SVEN).at(east(ARENA_WEST, 900)),
        ])
        .build();
    s.hero(arc).level(25).learn(Ab::MAGNETIC_FIELD, 1).hold();
    s.hero(sniper)
        .level(18)
        .learn(Ab::TAKE_AIM, 4)
        .item("item_hyperstone")
        .hold();
    s.hero(lina).item("item_hyperstone").hold();
    s.hero(ally_sven).hold();

    let (arc_as0, ally_as0) = (s.view(arc).attack_speed, s.view(ally_sven).attack_speed);
    s.hero(arc)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(ms(150));

    // +30 AS inside only; outside ally unchanged.
    assert_eq!(s.view(arc).attack_speed - arc_as0, 30);
    assert_eq!(s.view(ally_sven).attack_speed, ally_as0);

    // Outside attacker (Sniper) misses; inside attacker (Lina) hits normally!
    let m_out = s.checkpoint();
    s.hero(sniper).attack(arc);
    s.advance(secs(1.5));
    assert_eq!(
        s.events_for(arc)
            .since(m_out)
            .damaged(arc)
            .by_source_seat(sniper)
            .by_attack()
            .total(),
        0,
        "outside attacker misses ally inside Magnetic Field"
    );
    s.hero(sniper).hold();

    let m_in = s.checkpoint();
    s.hero(lina).attack(arc);
    s.wait_until(secs(2.0), "inside attacker hits normally", |s| {
        s.events_for(arc)
            .since(m_in)
            .damaged(arc)
            .by_source_seat(lina)
            .by_attack()
            .total()
            > 0
    });
    s.hero(lina).hold();

    // True Strike (Monkey King Bar pierce) pierces Magnetic Field from outside.
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.hero(sniper).item("item_monkey_king_bar");
    let m_ts = s.checkpoint();
    s.hero(sniper).attack(arc);
    s.wait_until(
        secs(3.5),
        "True Strike (MKB) pierces Magnetic Field from outside",
        |s| {
            s.events_for(arc)
                .since(m_ts)
                .damaged(arc)
                .by_source_seat(sniper)
                .by_attack()
                .total()
                > 0
        },
    );
    s.hero(sniper).hold();

    // Leaving the field drops attack speed immediately; field expires after 4s at L1.
    s.hero(arc).at(east(ARENA_WEST, 1500)).hold();
    s.advance(ms(200));
    assert_eq!(s.view(arc).attack_speed, arc_as0);
    s.hero(arc).at(ARENA_WEST).hold();
    s.advance(secs(4.2));
    assert_eq!(s.view(arc).attack_speed, arc_as0);

    // Magnetic Field does NOT give attack speed or evasion to an allied tower.
    let tower = s.tower(arc, Team::Radiant, 1, 1);
    let tpos = s.unit_view(tower).pos;
    let tower_as0 = s.unit_view(tower).attack_speed;
    s.hero(arc)
        .at(east(tpos, -100))
        .refresh_hero(true, true)
        .cast_on(Ab::MAGNETIC_FIELD, tpos)
        .until_cast();
    s.advance(ms(200));
    assert!(!s.unit_view(tower).has_effect(Ef::MAGNETIC_FIELD_BUFF));
    assert_eq!(s.unit_view(tower).attack_speed, tower_as0);
    s.hero(sniper).at(east(tpos, 600)).attack(tower);
    let mt = s.checkpoint();
    s.wait_until(
        secs(2.5),
        "outside attacker hits tower inside Magnetic Field",
        |s| s.events_for(arc).since(mt).damaged_unit(tower.id()).total() > 0,
    );

    // Fog-of-war rune check: Magnetic Field does NOT activate a hidden power rune at night,
    // and activates it once Radiant gains vision of the rune!
    let (mut sf, af, _) = arc_duel(0, 4, 0, 0);
    let (_rid, rpos) = sf.spawn_and_find_rune(af, RuneKind::Haste, ARENA_WEST);
    sf.all_vision(false);
    sf.time_of_day(true);
    sf.hero(af).at(east(rpos, -850)).hold();
    sf.advance(ms(100));
    assert!(sf.view_of(af).rune_of_kind(RuneKind::Haste).is_none());
    sf.hero(af).cast_on(Ab::MAGNETIC_FIELD, rpos).until_cast();
    sf.advance(secs(1.0));
    assert!(
        !sf.view(af).has_effect(Ef::RUNE_HASTE),
        "must not activate fogged rune"
    );
    // Give Radiant vision via an Observer Ward near rpos -> activates Haste immediately!
    sf.hero(af)
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, east(rpos, -350));
    sf.wait_for_effect(af, Ef::RUNE_HASTE, secs(1.5));
}

// --- Spark Wraith ---

#[test]
fn spark_wraith_delay_damage_slow_single_target_vision_expiry_and_undisjointable() {
    let (mut s, arc, foe) = arc_duel(0, 0, 1, 0);
    s.all_vision(false);
    let c1 = dire_creep(&mut s, arc, 500, 50);
    let c2 = dire_creep(&mut s, arc, 500, 250);

    // Activation delay (1.5s): no hit before 1.3s; then hits ONLY nearest target for 100 Magical
    // with 100% slow (min 100 MS) for ~0.7s, leaving 2nd enemy untouched.
    let m1 = s.checkpoint();
    s.hero(arc)
        .cast_on(Ab::SPARK_WRAITH, east(ARENA_WEST, 500))
        .until_cast();
    s.advance(secs(1.2));
    assert_eq!(s.events_for(arc).since(m1).damaged_unit(c1.id()).total(), 0);
    s.wait_until(secs(2.0), "Spark Wraith hits nearest creep", |s| {
        s.events_for(arc)
            .since(m1)
            .damaged_unit(c1.id())
            .by(Inflictor::Ability(Ab::SPARK_WRAITH))
            .total()
            > 0
    });
    assert_eq!(
        s.events_for(arc)
            .since(m1)
            .damaged_unit(c1.id())
            .by(Inflictor::Ability(Ab::SPARK_WRAITH))
            .total(),
        100
    );
    assert_eq!(s.unit_view(c1).move_speed, Fixed::from_int(100));
    assert!(s.unit_view(c1).has_effect(Ef::SPARK_WRAITH_SLOW));
    s.wait_until(secs(1.2), "Spark Wraith slow expires", |s| {
        !s.unit_view(c1).has_effect(Ef::SPARK_WRAITH_SLOW)
    });
    s.advance(secs(1.0));
    assert_eq!(s.events_for(arc).since(m1).damaged_unit(c2.id()).total(), 0);

    // Vision grant around zone while waiting; does NOT acquire enemy outside sight; expires after 16s.
    // Test in Dire territory (far from Radiant towers/Watchers) with all_vision off & nighttime (800u sight),
    // using real Dire hero `foe` (demo creeps are shared-vision across both teams).
    let fog_base = bota_proto::Vec2::from_ints(10000, 10500);
    s.hero(arc).at(fog_base).hold();
    s.hero(foe).at(offset(fog_base, 1650, 0)).hold();
    s.all_vision(false);
    s.time_of_day(true);
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::SPARK_WRAITH, offset(fog_base, 1100, 0))
        .until_cast();
    s.advance(ms(100));
    assert!(
        s.view_of(arc).seat_hero(foe).is_none(),
        "foe outside Spark Wraith & night sight is hidden"
    );
    let m_hid = s.checkpoint();
    s.advance(secs(2.5));
    assert_eq!(s.events_for(arc).since(m_hid).damaged(foe).total(), 0);
    // Moving foe into Spark Wraith's vision radius reveals him (still >800u from Arc Warden at night!).
    s.hero(foe).at(offset(fog_base, 1100, 200)).hold();
    s.advance(ms(100));
    assert!(
        s.view_of(arc).seat_hero(foe).is_some(),
        "Spark Wraith grants sight around zone"
    );
    // Fresh wraith with foe back in fog expires cleanly after 16s without firing.
    s.hero(foe).at(offset(fog_base, 1650, 0)).hold();
    s.advance(secs(3.0));
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::SPARK_WRAITH, offset(fog_base, 1100, 0))
        .until_cast();
    s.advance(secs(17.0));
    assert!(
        s.view_of(arc).ground_zones.is_empty(),
        "Spark Wraith expires after 16s"
    );

    // Undisjointable: Blink Dagger does not disjoint an in-flight Spark Wraith!
    s.hero(arc).at(ARENA_WEST).hold();
    s.all_vision(true);
    s.hero(foe)
        .at(east(ARENA_WEST, 550))
        .item(ItemId::BLINK_DAGGER)
        .hold();
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::SPARK_WRAITH, east(ARENA_WEST, 500))
        .until_cast();
    let m_disj = s.checkpoint();
    s.wait_until(secs(2.5), "Spark Wraith projectile launches", |s| {
        !s.view_of(arc).projectiles.is_empty()
    });
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, east(ARENA_WEST, 1100));
    s.wait_until(
        secs(3.0),
        "undisjointable Spark Wraith still strikes blinked foe",
        |s| {
            s.events_for(arc)
                .since(m_disj)
                .damaged(foe)
                .by(Inflictor::Ability(Ab::SPARK_WRAITH))
                .total()
                > 0
        },
    );
}

// --- Runic Infusion ---

#[test]
fn runic_infusion_power_runes_stack_water_ignored_double_shares_and_shard_excluded() {
    let (mut s, arc, _) = arc_duel(0, 0, 0, 1);
    let arc_h = s.unit_handle(arc, s.view(arc).id);
    let attr0 = s.view(arc).attributes;

    // 1 power rune -> +1.5 all stats; 2 power runes -> +3.0 all stats; Water rune -> +0.
    take_rune_at(&mut s, arc_h, RuneKind::Haste);
    let attr1 = s.view(arc).attributes;
    assert_eq!(attr1.strength - attr0.strength, Fixed::from_ratio(3, 2));
    assert_eq!(attr1.agility - attr0.agility, Fixed::from_ratio(3, 2));
    assert_eq!(
        attr1.intelligence - attr0.intelligence,
        Fixed::from_ratio(3, 2)
    );

    take_rune_at(&mut s, arc_h, RuneKind::Arcane);
    assert_eq!(
        s.view(arc).attributes.strength - attr0.strength,
        Fixed::from_int(3)
    );

    take_rune_at(&mut s, arc_h, RuneKind::Water);
    assert_eq!(
        s.view(arc).attributes.strength - attr0.strength,
        Fixed::from_int(3)
    );

    // Double without Shard wears no runes; rune taken by Double feeds main hero +1.5 too!
    let double = summon_double(&mut s, arc);
    assert!(!s.unit_view(double).has_effect(Ef::RUNE_HASTE));
    take_rune_at(&mut s, double, RuneKind::AmplifyDamage);
    assert_eq!(
        s.view(arc).attributes.strength - attr0.strength,
        Fixed::from_ratio(9, 2)
    );

    // Shard runes on freshly summoned Double do NOT grant Runic Infusion stacks.
    let (mut s2, arc2, _) = arc_duel(0, 0, 0, 1);
    s2.hero(arc2).shard();
    let str0 = s2.view(arc2).attributes.strength;
    let d2 = summon_double(&mut s2, arc2);
    assert!(s2.unit_view(d2).has_effect(Ef::RUNE_HASTE));
    assert!(s2.unit_view(d2).has_effect(Ef::RUNE_ARCANE));
    assert!(s2.unit_view(d2).has_effect(Ef::RUNE_INVISIBILITY));
    assert_eq!(s2.view(arc2).attributes.strength, str0);
}

// --- Tempest Double lifecycle, items, cloning rules, bounty, net worth ---

#[test]
fn tempest_double_cloning_hp_mp_abilities_duration_recast_and_reset() {
    let (mut s, arc, _) = arc_duel(2, 3, 1, 2);
    // Cast Magnetic Field on main so it's on cooldown; verify Double copies levels/ranks with fresh 0 CDs.
    s.hero(arc)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    assert!(!s.view(arc).ability_ready(Ab::MAGNETIC_FIELD));

    // Full HP/MP summon copies full HP/MP; low HP/MP summon copies current HP/MP (does NOT refill).
    let d_full = summon_double(&mut s, arc);
    assert_eq!(s.unit_view(d_full).hp, s.unit_view(d_full).max_hp);
    assert_eq!(s.unit_view(d_full).max_hp, s.view(arc).max_hp);
    assert_eq!(s.unit_view(d_full).level, s.view(arc).level);
    assert_eq!(s.unit_view(d_full).hero, Some(HeroId::ARC_WARDEN));
    assert!(s.unit_view(d_full).ability_ready(Ab::MAGNETIC_FIELD));
    assert_eq!(s.unit_view(d_full).ability_level(Ab::FLUX), Some(2));
    assert_eq!(
        s.unit_view(d_full).ability_level(Ab::MAGNETIC_FIELD),
        Some(3)
    );
    assert_eq!(s.unit_view(d_full).ability_level(Ab::SPARK_WRAITH), Some(1));

    // Double cannot cast Tempest Double, CAN cast other abilities, lasts 18s/21s/24s per rank.
    let m_td = s.checkpoint();
    s.unit(d_full)
        .cast_on(Ab::TEMPEST_DOUBLE, offset(ARENA_WEST, 300, 300));
    s.advance(secs(0.5));
    s.events_for(arc)
        .since(m_td)
        .casts()
        .ability(Ab::TEMPEST_DOUBLE)
        .assert_none();
    assert_eq!(
        s.find_units(arc, |u| u.hero == Some(HeroId::ARC_WARDEN))
            .len(),
        2
    );
    let creep = dire_creep(&mut s, arc, 500, 0);
    s.unit(d_full).cast_on(Ab::FLUX, creep).until_cast();
    assert!(s.unit_view(creep).has_effect(Ef::FLUX_DEBUFF));

    // Recasting replaces old double; damaged main -> Double copies current HP & mana!
    s.hero(arc)
        .learn(Ab::TEMPEST_DOUBLE, 1)
        .refresh_hero(true, false);
    s.set_hp(arc, 350);
    let hp_main = s.view(arc).hp;
    let mp_main = s.view(arc).mana;
    let d_low = summon_double(&mut s, arc);
    assert!(
        s.try_unit_view(d_full).is_none(),
        "recast replaces old double"
    );
    assert!((s.unit_view(d_low).hp - hp_main).abs() <= 15);
    assert!((s.unit_view(d_low).mana - mp_main).abs() <= 15);

    // Rank 3 lasts 24s (rank 1 lasts 18s), despawns cleanly.
    s.advance(secs(23.2));
    assert!(s.try_unit_view(d_low).is_some());
    s.wait_until(secs(2.0), "L3 Double expires at 24s", |s| {
        s.try_unit_view(d_low).is_none()
    });

    // Rank 1 expires at 18s, and ResetHero retires Double & clears Flux/Field/Wraith state.
    let (mut s1, a1, _) = arc_duel(1, 1, 1, 1);
    let c1 = dire_creep(&mut s1, a1, 400, 0);
    let d1 = summon_double(&mut s1, a1);
    s1.hero(a1).control(d1, ControlKind::Disarm, secs(30.0));
    s1.advance(secs(17.2));
    assert!(s1.try_unit_view(d1).is_some());
    s1.wait_until(secs(2.0), "L1 Double expires at 18s", |s| {
        s.try_unit_view(d1).is_none()
    });

    s1.hero(a1).refresh_hero(true, true);
    let d1b = summon_double(&mut s1, a1);
    s1.hero(a1).control(d1b, ControlKind::Disarm, secs(30.0));
    s1.hero(a1).cast_on(Ab::FLUX, c1).until_cast();
    s1.hero(a1)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s1.hero(a1)
        .cast_on(Ab::SPARK_WRAITH, east(ARENA_WEST, 900))
        .until_cast();
    s1.hero(a1).reset_hero();
    assert!(s1.try_unit_view(d1b).is_none());
    assert!(!s1.unit_view(c1).has_effect(Ef::FLUX_DEBUFF));
}

#[test]
fn tempest_double_items_clonability_independent_cooldowns_midas_refresher_and_basher() {
    // 1. Non-clonable consumables/wards/Moon Shard/Refresher Shard/Cheese/Lotuses are NOT copied.
    let (mut s, arc, _) = arc_duel(0, 0, 0, 1);
    for key in [
        "item_moon_shard",
        "item_refresher_shard",
        "item_ward_observer",
        "item_ward_sentry",
        "item_smoke_of_deceit",
        "item_cheese",
        "item_famango",
        "item_great_famango",
        "item_greater_famango",
    ] {
        s.hero(arc).item(key);
    }
    let d = summon_double(&mut s, arc);
    assert!(
        s.unit_view(d).items.iter().all(Option::is_none),
        "none of the 9 non-clonable items are copied to Double"
    );

    // 2. Combat kit IS copied (BKB, Mjollnir, Midas, Travel Boots, Refresher, TP scroll) with fresh CDs
    //    (except Refresher Orb starting at 180s) and zero net worth added!
    let (mut s2, arc2, _) = arc_duel(1, 0, 0, 1);
    for it in [
        "item_refresher",
        "item_black_king_bar",
        "item_mjollnir",
        "item_hand_of_midas",
        "item_travel_boots",
    ] {
        s2.hero(arc2).item(it);
    }
    // Put main's BKB on cooldown before summoning Double.
    s2.hero(arc2).use_item("item_black_king_bar");
    assert!(!s2.view(arc2).item_ready("item_black_king_bar"));
    let nw_before = s2.player(arc2).current_net_worth.unwrap_or(0);
    let d2 = summon_double(&mut s2, arc2);
    assert_eq!(
        s2.player(arc2).current_net_worth.unwrap_or(0),
        nw_before,
        "Double adds 0 net worth"
    );
    for it in [
        "item_refresher",
        "item_black_king_bar",
        "item_mjollnir",
        "item_hand_of_midas",
        "item_travel_boots",
    ] {
        assert!(s2.unit_view(d2).has_item(it), "Double copied {it:?}");
    }
    assert!(s2.unit_view(d2).town_portal.is_some());
    assert!(s2.unit_view(d2).item_ready("item_black_king_bar"));
    assert!(s2.unit_view(d2).item_ready(ItemId::TRAVEL_BOOTS));
    let ref_cd = s2.ticks_to_dur(s2.unit_view(d2).item("item_refresher").cooldown_left);
    assert!(
        ref_cd > secs(179.0) && ref_cd <= secs(180.0),
        "Refresher starts at 180s, got {ref_cd:?}"
    );
    assert!(s2.view(arc2).item_ready("item_refresher"));

    // Double's Flux and BKB cooldowns are independent of main hero (and Double cannot use Refresher on 180s start CD).
    let c2 = dire_creep(&mut s2, arc2, 500, 0);
    s2.unit(d2).cast_on(Ab::FLUX, c2).until_cast();
    s2.unit(d2).use_item("item_black_king_bar");
    assert!(!s2.unit_view(d2).ability_ready(Ab::FLUX));
    assert!(s2.view(arc2).ability_ready(Ab::FLUX));
    assert!(!s2.unit_view(d2).item_ready("item_black_king_bar"));
    s2.unit(d2)
        .try_use_item("item_refresher")
        .expect_rejected(RejectReason::OnCooldown);

    // Double's Hand of Midas pays the exact same gold & XP to main's seat as main's Midas!
    let (mut s3, a3, _) = arc_duel(0, 0, 0, 1);
    s3.hero(a3).item(ItemId::HAND_OF_MIDAS).item(ItemId::DAGON);
    let d3 = summon_double(&mut s3, a3);
    let cm1 = dire_creep(&mut s3, a3, 350, 0);
    let cm2 = dire_creep(&mut s3, a3, 350, 100);
    let (g0, xp0) = (s3.player(a3).gold(), s3.player(a3).xp);
    s3.unit(d3).use_item_on(ItemId::HAND_OF_MIDAS, cm1);
    s3.wait_until(secs(1.0), "Double Midas kills creep", |s| {
        s.try_unit_view(cm1).is_none()
    });
    let (dg_double, dxp_double) = (s3.player(a3).gold() - g0, s3.player(a3).xp - xp0);
    assert!(
        dg_double >= 160,
        "Double Midas pays >=160 gold, got {dg_double}"
    );
    let (g1, xp1) = (s3.player(a3).gold(), s3.player(a3).xp);
    s3.hero(a3).use_item_on(ItemId::HAND_OF_MIDAS, cm2);
    s3.wait_until(secs(1.0), "Main Midas kills creep", |s| {
        s.try_unit_view(cm2).is_none()
    });
    assert_eq!(s3.player(a3).gold() - g1, dg_double);
    assert_eq!(s3.player(a3).xp - xp1, dxp_double);

    // Double's Dagon has independent cooldown and deals 400 Magical to creep.
    let cd_creep = dire_creep(&mut s3, a3, 450, 0);
    let m_dag = s3.checkpoint();
    s3.unit(d3).use_item_on(ItemId::DAGON, cd_creep);
    s3.wait_until(secs(1.0), "Double Dagon hits creep", |s| {
        s.events_for(a3)
            .since(m_dag)
            .damaged_unit(cd_creep.id())
            .by(Inflictor::Item(ItemId::DAGON))
            .total()
            > 0
    });
    assert_eq!(
        s3.events_for(a3)
            .since(m_dag)
            .damaged_unit(cd_creep.id())
            .by(Inflictor::Item(ItemId::DAGON))
            .total(),
        400
    );
    assert!(!s3.unit_view(d3).item_ready(ItemId::DAGON));
    assert!(s3.view(a3).item_ready(ItemId::DAGON));

    // Skull Basher rolls for Arc Warden and NEVER bashes for his Double.
    let (mut s4, [a4, foe4]) = TestServer::arena_duel_at(HeroId::ARC_WARDEN, HeroId::PUDGE, 150);
    s4.hero(a4)
        .level(25)
        .learn(Ab::TEMPEST_DOUBLE, 3)
        .item(ItemId::SKULL_BASHER)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone")
        .hold();
    s4.hero(foe4)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .hold();
    s4.hero(a4).control(foe4, ControlKind::Disarm, secs(30.0));
    let d4 = summon_double(&mut s4, a4);
    s4.hero(a4).at(east(ARENA_WEST, -1000)).hold();
    s4.unit(d4).at(east(ARENA_WEST, 80)).attack(foe4);
    let m_b = s4.checkpoint();
    s4.wait_until(secs(18.0), "Double lands 15 attacks without bashing", |s| {
        assert!(
            !s.view(foe4).is_stunned(),
            "Double must NEVER proc Skull Basher"
        );
        s.events_for(a4)
            .since(m_b)
            .damaged(foe4)
            .by_source(d4.id())
            .by_attack()
            .amounts()
            .len()
            >= 15
    });
    s4.unit(d4).hold();
    s4.hero(a4).at(ARENA_WEST).attack(foe4);
    s4.wait_for_status(foe4, bota_proto::StatusFlags::STUNNED, secs(12.0));
}

#[test]
fn tempest_double_bounty_fog_death_no_permanent_stacks_and_upgrades() {
    // 1. Killing Double pays 100 + 10*level (350g at L25) without seat death or hero kill!
    let (mut s, arc, foe) = arc_duel(0, 0, 0, 1);
    let d = summon_double(&mut s, arc);
    let __v1 = s.unit_view(d).pos;
    s.hero(foe)
        .at(east(__v1, 100))
        .item(ItemId::RAPIER)
        .item(ItemId::RAPIER)
        .hold();
    let foe_g0 = s.player(foe).gold();
    let t0 = s.game_time();
    let __v1 = s.unit_view(d).max_hp;
    s.set_unit_hp(d, 50);
    s.hero(foe).attack(d);
    s.wait_until(secs(2.0), "foe kills Double", |s| {
        s.try_unit_view(d).is_none()
    });
    let passive_drift = (s.game_time().saturating_sub(t0).as_secs_f64() * 2.0) as i32;
    let gained = s.player(foe).gold() - foe_g0;
    assert!(
        gained >= 350 && gained <= 350 + passive_drift + 5,
        "L25 Double pays 350g bounty, got {gained}"
    );
    assert_eq!(s.player(arc).deaths, 0);
    assert_eq!(s.player(foe).kills, 0);
    assert!(s.is_alive(arc));

    // 2. Fogged Tempest Double death is NOT announced to Dire, while Radiant sees it.
    let (mut sf, af, ff) = arc_duel(0, 0, 0, 1);
    sf.all_vision(false);
    sf.hero(ff).at(offset(ARENA_WEST, 4000, 4000)).hold();
    let df = summon_double(&mut sf, af);
    assert!(sf.view_of(ff).unit(df.id()).is_none());
    let mf = sf.checkpoint();
    sf.kill_unit(df);
    sf.wait_until(secs(1.0), "fogged Double dies", |s| {
        s.try_unit_view(df).is_none()
    });
    assert!(
        !sf.events_for(ff)
            .since(mf)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::Died { unit, .. } if unit == df.id())),
        "fogged Double death never announced to Dire"
    );
    assert!(
        sf.events_for(af)
            .since(mf)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::Died { unit, .. } if unit == df.id())),
        "Radiant sees its own Double fall"
    );

    // 3. Double inherits consumed Scepter Blessing, Shard, and consumed Moon Shard dynamically!
    let (mut su, au, fu) = arc_duel(1, 1, 1, 3);
    let du = summon_double(&mut su, au);
    let as_before = su.unit_view(du).attack_speed;
    su.hero(au)
        .scepter()
        .shard()
        .item("item_moon_shard")
        .use_item_on("item_moon_shard", au);
    su.advance(ms(150));
    assert_eq!(
        su.unit_view(du).attack_speed - as_before,
        bota_core::MOON_SHARD_CONSUMED_AS
    );
    // Double casts Scepter Flux off main's consumed Scepter blessing -> silences lone foe!
    su.hero(fu).at(east(ARENA_WEST, 500)).hold();
    su.unit(du).cast_on(Ab::FLUX, fu).until_cast();
    assert!(
        su.view(fu).is_silenced(),
        "Double uses main's consumed Scepter for Flux silence"
    );

    // 4. Double feeds ZERO permanent kill stacks (Pudge Flesh Heap, Silencer Brain Drain, Slark Essence Shift,
    //    Lion Finger, Desolator, Urn, Legion Duel, Ringmaster Souvenir, Axe Culling Blade), while main feeds ALL!
    let run_feeders = |kill_double: bool| {
        let (mut s, [arc, pudge, silencer, slark, lion, legion, ringmaster, axe]) =
            TestServer::builder()
                .arena_defaults()
                .seats([
                    SeatSpec::radiant(HeroId::ARC_WARDEN).at(ARENA_WEST),
                    SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 200)),
                    SeatSpec::dire(HeroId::SILENCER).at(offset(ARENA_WEST, 250, 100)),
                    SeatSpec::dire(HeroId::SLARK).at(offset(ARENA_WEST, 130, -100)),
                    SeatSpec::dire(HeroId::LION).at(east(ARENA_WEST, 350)),
                    SeatSpec::dire(HeroId::LEGION_COMMANDER).at(offset(ARENA_WEST, 150, -80)),
                    SeatSpec::dire(HeroId::RINGMASTER).at(offset(ARENA_WEST, 200, 100)),
                    SeatSpec::dire(HeroId::AXE).at(east(ARENA_WEST, 120)),
                ])
                .build();
        s.hero(arc)
            .level(25)
            .learn(Ab::TEMPEST_DOUBLE, 3)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .hold();
        s.hero(pudge).level(6).hold();
        s.hero(silencer).level(6).hold();
        s.hero(slark).level(7).hold();
        s.hero(lion)
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .item(ItemId::DESOLATOR)
            .item(ItemId::URN_OF_SHADOWS)
            .hold();
        s.hero(legion).level(6).learn(Ab::DUEL, 1).hold();
        s.hero(ringmaster).level(6).hold();
        s.hero(axe).level(6).learn(Ab::CULLING_BLADE, 1).hold();

        let victim_h = if kill_double {
            let d = summon_double(&mut s, arc);
            s.unit(d).at(ARENA_WEST).hold();
            s.hero(arc).at(east(ARENA_WEST, -3000)).hold();
            d
        } else {
            s.unit_handle(arc, s.view(arc).id)
        };
        // Apply Slark Essence Shift, Lion Desolator + Finger grace, and Legion Duel!
        s.hero(slark).attack(victim_h);
        s.wait_until(secs(2.0), "Slark Essence Shift lands", |s| {
            s.unit_view(victim_h).has_effect(Ef::ESSENCE_SHIFT_DEBUFF)
        });
        s.hero(slark).hold();
        s.hero(lion).attack(victim_h);
        s.wait_until(secs(2.0), "Lion Desolator lands", |s| {
            s.unit_view(victim_h).has_effect(Ef::DESOLATOR_CORRUPTION)
        });
        s.hero(lion).hold();
        s.hero(lion)
            .cast_on(Ab::FINGER_OF_DEATH, victim_h)
            .until_cast();
        // Capture Lion's attack damage AFTER Finger of Death (which grants temporary attack damage in 7.42a)
        // so `attack_damage - lion_dmg0` isolates Desolator Soul Stealer stacks (+2 per real hero death).
        let lion_dmg0 = s.view(lion).attack_damage;
        s.hero(legion).cast_on(Ab::DUEL, victim_h).until_cast();
        // Disarm Legion during Duel so she does not finish off the low-HP victim before Axe's Culling Blade commits.
        s.hero(axe).control(legion, ControlKind::Disarm, secs(5.0));

        // Execute with Axe Culling Blade at 240 HP (<= 275 L1 threshold).
        let cur_hp = s.unit_view(victim_h).hp;
        if cur_hp > 240 {
            s.set_unit_hp(victim_h, 240);
        }
        s.hero(axe)
            .cast_on(Ab::CULLING_BLADE, victim_h)
            .until_cast();

        [
            s.view(pudge).effect_stacks(Ef::FLESH_HEAP).unwrap_or(0),
            s.view(silencer)
                .effect_stacks(Ef::BRAIN_DRAIN_GAIN)
                .unwrap_or(0),
            s.view(slark)
                .effect_stacks(Ef::ESSENCE_SHIFT_PERMANENT)
                .unwrap_or(0),
            s.view(lion)
                .effect_stacks(Ef::LION_FINGER_OF_DEATH_KILL_COUNTER)
                .unwrap_or(0),
            (s.view(lion).attack_damage - lion_dmg0).max(0) as u32,
            u32::from(
                s.view(lion)
                    .item(ItemId::URN_OF_SHADOWS)
                    .charges
                    .unwrap_or(0),
            ),
            s.view(legion)
                .effect_stacks(Ef::DUEL_DAMAGE_BOOST)
                .unwrap_or(0),
            s.view(ringmaster)
                .effect_stacks(Ef::RINGMASTER_SOUVENIR_CHARGES)
                .unwrap_or(0),
            u32::from(s.view(axe).has_effect(Ef::CULLING_BLADE_PERMANENT)),
            u32::from(s.view(axe).ability_ready(Ab::CULLING_BLADE)),
        ]
    };
    assert_eq!(
        run_feeders(true),
        [0; 10],
        "Double must feed ZERO permanent kill stacks"
    );
    let main_stacks = run_feeders(false);
    for (i, val) in main_stacks.iter().enumerate() {
        assert!(*val > 0, "main Arc Warden feeds feeder {i}, got {val}");
    }
}

#[test]
fn tempest_penalty_slow_miss_distance_independence_and_landed_damage() {
    let speed_at = |seconds: f64, distance: i32| {
        let (mut s, arc, _) = arc_duel(0, 0, 0, 3);
        s.hero(arc).item(ItemId::TRAVEL_BOOTS); // +90 MS -> base 285 + 90 = 375 or exact base+90
        let d = summon_double(&mut s, arc);
        let base_ms = s.unit_view(d).move_speed;
        assert!(s.unit_view(d).has_effect(Ef::TEMPEST_DOUBLE_PENALTY));
        s.hero(arc).at(east(ARENA_WEST, -distance)).hold();
        s.advance(secs(seconds));
        (base_ms, s.unit_view(d).move_speed)
    };
    // Distance-independent: same speed at 100u and 3500u from main at 6s, 12s, 18s; approaches -35% near 24s!
    for sec in [6.0, 12.0, 18.0] {
        let (base, ms_near) = speed_at(sec, 100);
        let (_, ms_far) = speed_at(sec, 3500);
        assert_eq!(
            ms_near, ms_far,
            "Tempest Penalty is distance-independent at {sec}s"
        );
        let expected_ratio = 1.0 - 0.35 * (sec / 24.0);
        let actual_ratio = f64::from(ms_near.to_f32()) / f64::from(base.to_f32());
        assert!(
            (actual_ratio - expected_ratio).abs() < 0.03,
            "at {sec}s: actual_ratio={actual_ratio:.3} vs expected={expected_ratio:.3}"
        );
    }
    let (base_end, ms_end) = speed_at(23.2, 100);
    let end_ratio = f64::from(ms_end.to_f32()) / f64::from(base_end.to_f32());
    assert!(
        (end_ratio - 0.65).abs() < 0.04,
        "reaches ~35% slow near expiry: {end_ratio:.3}"
    );

    // Landed hit from aged Double deals full damage (same as main) while misses occur from Penalty blind!
    let (mut s, [arc, foe]) = TestServer::arena_duel_at(HeroId::ARC_WARDEN, HeroId::PUDGE, 200);
    s.hero(arc).hold();
    s.hero(foe).hold();
    s.hero(arc).control(foe, ControlKind::Disarm, secs(30.0));
    s.hero(arc)
        .level(25)
        .learn(Ab::TEMPEST_DOUBLE, 3)
        .item("item_moon_shard")
        .item("item_hyperstone")
        .hold();
    s.hero(foe)
        .level(25)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .hold();
    let d = summon_double(&mut s, arc);
    s.hero(arc).hold();
    s.advance(secs(12.0));
    let m_main = s.checkpoint();
    s.hero(arc).attack(foe);
    s.wait_until(secs(2.0), "main hits foe", |s| {
        s.events_for(arc)
            .since(m_main)
            .damaged(foe)
            .by_source_seat(arc)
            .by_attack()
            .total()
            > 0
    });
    let main_hit = s
        .events_for(arc)
        .since(m_main)
        .damaged(foe)
        .by_source_seat(arc)
        .by_attack()
        .amounts()[0];
    s.hero(arc).hold();

    let m_dbl = s.checkpoint();
    s.unit(d).at(east(ARENA_WEST, 100)).attack(foe);
    s.wait_until(secs(4.0), "aged Double lands hit", |s| {
        s.events_for(arc)
            .since(m_dbl)
            .damaged(foe)
            .by_source(d.id())
            .by_attack()
            .total()
            > 0
    });
    let dbl_hit = s
        .events_for(arc)
        .since(m_dbl)
        .damaged(foe)
        .by_source(d.id())
        .by_attack()
        .amounts()[0];
    assert!(
        (dbl_hit - main_hit).abs() <= 10,
        "landed Double hit matches main damage: main={main_hit}, dbl={dbl_hit}"
    );
}

#[test]
fn tempest_double_restrictions_spell_steal_edda_scepter_gift_ability_draft_and_handoff() {
    // 1. Rubick Spell Steal cannot steal Tempest Double (keeps Flux).
    let (mut s, [arc, rubick]) = TestServer::arena_duel_at(HeroId::ARC_WARDEN, HeroId::RUBICK, 400);
    s.hero(arc)
        .level(25)
        .learn(Ab::FLUX, 1)
        .learn(Ab::TEMPEST_DOUBLE, 3)
        .hold();
    s.hero(rubick).level(18).learn(Ab::SPELL_STEAL, 3).hold();
    s.hero(arc).cast_on(Ab::FLUX, rubick).until_cast();
    let _d = summon_double(&mut s, arc);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, arc).until_cast();
    s.wait_until(secs(1.5), "Rubick steals Flux, not Tempest Double", |s| {
        s.view(rubick).try_ability(Ab::FLUX).is_some()
    });
    assert!(s.view(rubick).try_ability(Ab::TEMPEST_DOUBLE).is_none());

    // 2. Double cannot read Eldwurm's Edda; main CAN.
    let (mut se, ae, _) = arc_duel(1, 0, 0, 1);
    se.hero(ae).item("item_eldwurms_edda");
    let de = summon_double(&mut se, ae);
    assert!(se.unit_view(de).has_item("item_eldwurms_edda"));
    se.unit(de)
        .try_order(Order::ConsumeEdda {
            slot: AbilitySlot(0),
        })
        .expect_rejected(RejectReason::NotCastable);
    se.hero(ae).consume_edda(Ab::FLUX);

    // 3. Ability Draft: Axe drafts Flux + Tempest Double -> Double has HeroId::AXE;
    //    Arc Warden drafts Greevil's Greed -> Double cannot gift or be gifted Scepter;
    //    Arc Warden drafts Shrapnel -> Double has its own Shrapnel charge pool;
    //    Arc Warden drafts Bristleback + Scepter -> Double sees active Bristleback & own Helm clock!
    let (mut sad, [axe, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            bota_proto::DraftedKit::new(
                SlotId(0),
                vec![
                    Ab::FLUX,
                    Ab::MAGNETIC_FIELD,
                    Ab::SPARK_WRAITH,
                    Ab::TEMPEST_DOUBLE,
                ],
            ),
            bota_proto::DraftedKit::new(
                SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 500)),
        ])
        .build();
    sad.hero(axe).level(30).max_abilities().hold();
    sad.hero(foe).hold();
    sad.hero(axe).cast_on(Ab::FLUX, foe).until_cast();
    assert!(sad.view(foe).has_effect(Ef::FLUX_DEBUFF));
    sad.hero(axe)
        .cast_on(Ab::TEMPEST_DOUBLE, offset(ARENA_WEST, 300, 300))
        .until_cast();
    let axe_id = sad.view(axe).id;
    let axe_dbl = sad.find_units(axe, |u| u.hero == Some(HeroId::AXE) && u.id != axe_id)[0];
    assert_eq!(sad.unit_view(axe_dbl).hero, Some(HeroId::AXE));

    let (mut sg, [alch_g, _]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            bota_proto::DraftedKit::new(
                SlotId(0),
                vec![Ab::FLUX, Ab::SHRAPNEL, Ab::BRISTLEBACK, Ab::TEMPEST_DOUBLE],
            ),
            bota_proto::DraftedKit::new(
                SlotId(1),
                vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER],
            ),
        ])
        .seats([
            SeatSpec::radiant(HeroId::ALCHEMIST).at(ARENA_WEST),
            SeatSpec::dire(HeroId::PUDGE).at(east(ARENA_WEST, 1200)),
        ])
        .build();
    sg.hero(alch_g)
        .level(25)
        .learn(Ab::FLUX, 1)
        .learn(Ab::SHRAPNEL, 1)
        .learn(Ab::BRISTLEBACK, 1)
        .learn(Ab::TEMPEST_DOUBLE, 1)
        .item("item_ultimate_scepter")
        .item(ItemId::HELM_OF_THE_DOMINATOR)
        .hold();
    // Spend 1 Shrapnel charge on main before summoning Double -> Double starts with full charges!
    sg.hero(alch_g)
        .cast_on(Ab::SHRAPNEL, ARENA_WEST)
        .until_cast();
    sg.advance(ms(200));
    let main_alch_id = sg.view(alch_g).id;
    sg.hero(alch_g)
        .cast_on(Ab::TEMPEST_DOUBLE, east(ARENA_WEST, 300))
        .until_cast();
    sg.wait_until(secs(1.5), "Alchemist Tempest Double spawns", |s| {
        !s.find_units(alch_g, |u| {
            u.hero == Some(HeroId::ALCHEMIST) && u.id != main_alch_id
        })
        .is_empty()
    });
    let dg = sg.find_units(alch_g, |u| {
        u.hero == Some(HeroId::ALCHEMIST) && u.id != main_alch_id
    })[0];
    sg.unit(dg).hold();
    assert_eq!(
        sg.unit_view(dg).ability(Ab::SHRAPNEL).charges,
        bota_core::rules::SHRAPNEL_CHARGES
    );
    assert_eq!(
        sg.view(alch_g).ability(Ab::SHRAPNEL).charges,
        bota_core::rules::SHRAPNEL_CHARGES - 1
    );
    let __v1 = sg.unit_view(dg).pos;
    sg.unit(dg).cast_on(Ab::SHRAPNEL, __v1).until_cast();
    assert!(
        sg.view(alch_g).ability(Ab::SHRAPNEL).charge_restore_left
            < sg.unit_view(dg).ability(Ab::SHRAPNEL).charge_restore_left
    );
    // Double sees Scepter-enabled Bristleback as non-passive & cannot gift Scepter (nor be gifted).
    assert!(!sg.unit_view(dg).ability(Ab::BRISTLEBACK).passive);
    sg.unit(dg)
        .try_use_item_on("item_ultimate_scepter", alch_g)
        .expect_any_rejected();
    sg.hero(alch_g)
        .try_use_item_on("item_ultimate_scepter", dg)
        .expect_any_rejected();
    assert!(!sg.player(alch_g).has_scepter_blessing());

    // 4. Handoff on Double expiry and death: surviving Magnetic Field activates runes for main,
    //    overlapping fields merge buffs, handed Flux keeps independent clock through company changes
    //    and main recasts, and in-flight Spark Wraith still lands after Double dies!
    let (mut sh, ah, fh) = arc_duel(4, 4, 4, 3);
    let rpos = bota_core::map_of(bota_core::DOTA_ID).rune_spots[0].at;
    sh.hero(ah).at(rpos).hold();
    sh.hero(fh).at(east(rpos, 450)).item(ItemId::HEART).hold();
    let dh = summon_double(&mut sh, ah);
    sh.unit(dh).at(east(rpos, 100)).hold();

    sh.hero(ah).cast_on(Ab::MAGNETIC_FIELD, rpos).until_cast();
    sh.unit(dh).cast_on(Ab::MAGNETIC_FIELD, rpos).until_cast();
    sh.unit(dh)
        .cast_on(Ab::SPARK_WRAITH, east(rpos, 200))
        .until_cast();
    sh.hero(ah).cast_on(Ab::FLUX, fh).until_cast();
    sh.advance(secs(1.0));
    sh.unit(dh).cast_on(Ab::FLUX, fh).until_cast();

    // Wait for Double's Spark Wraith to launch, then kill Double -> missile still lands, fields & Flux survive!
    sh.wait_until(secs(2.5), "Double's Spark Wraith launches", |s| {
        !s.view_of(ah).projectiles.is_empty()
    });
    sh.kill_unit(dh);
    sh.wait_until(secs(1.0), "Double dies", |s| s.try_unit_view(dh).is_none());

    // Surviving in-flight Spark Wraith still hits & slows foe!
    sh.wait_for_effect(fh, Ef::SPARK_WRAITH_SLOW, secs(2.5));
    // Surviving Magnetic Field activates a Haste rune for main hero, and overlapping fields share 1 buff!
    let field_buffs = sh
        .view(ah)
        .effects
        .iter()
        .filter(|e| e.id == Ef::MAGNETIC_FIELD_BUFF)
        .count();
    assert_eq!(field_buffs, 1);
    sh.spawn_rune(RuneKind::Haste, rpos);
    sh.wait_for_effect(ah, Ef::RUNE_HASTE, secs(1.0));
    // Handed Flux continues burning foe even after Double died & main recasts Flux!
    sh.hero(ah)
        .refresh_hero(true, true)
        .cast_on(Ab::FLUX, fh)
        .until_cast();
    let m_fx = sh.checkpoint();
    sh.advance(secs(0.6));
    assert!(
        sh.events_for(ah)
            .since(m_fx)
            .damaged(fh)
            .by(Inflictor::Ability(Ab::FLUX))
            .total()
            > 0,
        "handed Flux keeps burning after Double death"
    );
}

#[test]
fn arc_warden_tempest_double_cannot_proc_skull_basher() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::EventKind;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::ModifierSpec;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [arc, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item("item_basher")
                .refresh(),
            SeatSpec::dire(HeroId::AXE)
                .at(ARENA_EAST)
                .item("item_heart"),
        ])
        .build();
    s.hero(axe)
        .apply_modifier(
            axe,
            ModifierSpec {
                max_hp: 40_000,
                ..ModifierSpec::NOMINAL
            },
            secs(30.0),
        )
        .set_pools(100, 100);
    s.hero(arc)
        .cast_on(AbilityId::TEMPEST_DOUBLE, Vec2::from_ints(8100, 5000));
    let arc_id = s.view(arc).id;
    s.wait_until(secs(1.5), "Tempest Double spawned", |srv| {
        srv.find_unit(arc, |u| {
            u.hero == Some(HeroId::ARC_WARDEN) && u.id != arc_id
        })
        .is_some()
    });
    s.hero(arc).stop();
    let clone = s.require_unit(arc, |u| {
        u.hero == Some(HeroId::ARC_WARDEN) && u.id != arc_id
    });
    s.unit(clone).apply_modifier(
        clone,
        ModifierSpec {
            attack_speed: 600,
            physical_damage: 2500,
            ..ModifierSpec::NOMINAL
        },
        secs(24.0),
    );
    assert!(s.unit_view(clone).has_item(ItemId::SKULL_BASHER));
    let mark = s.checkpoint();
    s.unit(clone).attack(axe);
    let mut bash = false;
    for _ in 0..160 {
        s.advance(ms(100));
        if s.view(axe).has_effect(EffectId::BASHED) {
            bash = true;
            break;
        }
    }
    assert!(s.events_for(arc).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::Damaged { source: Some(src), .. } if src == clone.id()
    )));
    assert!(!bash);
}

#[test]
fn arc_warden_runic_infusion_retains_half_attribute_after_rune_pickup() {
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::RuneKind;
    use bota_proto::Target;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::east;
    use bota_testkit::secs;

    let spot = bota_core::map_of(bota_core::DOTA_ID).rune_spots[0].at;
    let (mut s, [aw, _lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN).at(spot),
            SeatSpec::dire(HeroId::LINA).at(east(ARENA_WEST, 250)),
        ])
        .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune_id = s
        .view_of(aw)
        .rune_of_kind(RuneKind::Haste)
        .expect("Haste rune")
        .id;
    let str0 = s.view(aw).attributes.strength;
    let mark = s.checkpoint();
    s.hero(aw).take(Target::Unit(rune_id));
    s.wait_until(secs(1.5), "Haste rune activated", |s| {
        s.events_for(aw)
            .since(mark)
            .find(|ev| {
                matches!(
                    ev,
                    EventKind::RuneActivated {
                        kind: RuneKind::Haste,
                        ..
                    }
                )
            })
            .is_some()
    });
    assert_eq!(
        s.view(aw).attributes.strength - str0,
        Fixed::from_ratio(3, 2)
    );
}

#[test]
fn arc_warden_magnetic_field_activates_power_rune_without_pickup_order() {
    use bota_core::DOTA_ID;
    use bota_core::map_of;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RuneKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .min_by_key(|spot| spot.at.distance_squared(ARENA_WEST))
        .expect("map rune spot")
        .at;
    let (mut s, [arc, lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(spot + Vec2::from_ints(350, 0))
                .learn(AbilityId::MAGNETIC_FIELD, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[arc, lina], secs(15.0));

    s.spawn_rune(RuneKind::Haste, spot);
    let rune = *s
        .view_of(arc)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Haste)
        .expect("spawned Haste rune");
    s.hero(arc)
        .cast_on(AbilityId::MAGNETIC_FIELD, rune.pos)
        .until_cast();
    s.advance(secs(2.5));
    assert!(
        !s.view_of(arc).runes.iter().any(|r| r.id == rune.id),
        "Haste rune must be activated inside Magnetic Field"
    );
}

#[test]
fn magnetic_field_draws_a_visible_haste_rune_from_outside_its_evasion_radius() {
    use bota_core::DOTA_ID;
    use bota_core::map_of;
    use bota_proto::AbilityId;
    use bota_proto::EventKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::RuneKind;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .min_by_key(|s| s.at.distance_squared(ARENA_WEST))
        .expect("rune spot")
        .at;
    let center = spot + Vec2::from_ints(450, 0);
    let (mut s, [arc, _lina]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(center)
                .learn(AbilityId::MAGNETIC_FIELD, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = *s.view_of(arc).rune_of_kind(RuneKind::Haste).unwrap();
    assert!(!rune.pos.within(center, Fixed::from_int(330)));
    assert!(rune.pos.within(center, Fixed::from_int(800)));

    let mark = s.checkpoint();
    s.hero(arc)
        .cast_on(AbilityId::MAGNETIC_FIELD, center)
        .until_cast_within(secs(1.0));
    // 45 ticks = 1.5s pulls 115 units; still outside 300+30 activation buffer.
    s.advance(secs(1.5));
    let current = *s.view_of(arc).rune_of_kind(RuneKind::Haste).unwrap();
    let expected = rune.pos + Vec2::from_ints(115, 0);
    assert_eq!(current.pos.y, expected.y);
    assert!((current.pos.x - expected.x).abs() <= Fixed::from_ratio(1, 1000));

    // Next pull activates the Haste rune on Arc Warden.
    s.advance(ms(34));
    let arc_id = s.view(arc).id;
    assert!(s.events_for(arc).since(mark).all().any(|e| matches!(
        e.kind,
        EventKind::RuneActivated { unit, kind: RuneKind::Haste, .. } if unit == arc_id
    )));
}

#[test]
fn arc_warden_magnetic_field_pulls_and_activates_bounty_rune() {
    use bota_core::DOTA_ID;
    use bota_core::RuneSpotKind;
    use bota_core::map_of;
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::RuneKind;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let bounty_spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .find(|spot| spot.kind == RuneSpotKind::Jungle(Team::Radiant))
        .expect("Radiant bounty rune spot")
        .at;
    let (mut s, [aw, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(bounty_spot + Vec2::from_ints(-450, 0))
                .level(6)
                .learn(AbilityId::MAGNETIC_FIELD, 4),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
        ])
        .build();
    s.start_game();
    s.spawn_rune(RuneKind::Bounty, bounty_spot);
    s.advance(ms(150));
    let start_pos = s
        .view_of(aw)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Bounty)
        .expect("visible Bounty Rune")
        .pos;
    let gold_before = s.player(aw).gold;
    let field_center = s.view(aw).pos;
    s.hero(aw)
        .cast_on(AbilityId::MAGNETIC_FIELD, field_center)
        .until_cast();
    s.advance(secs(1.5));
    let moved_or_activated = match s
        .view_of(aw)
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Bounty)
    {
        None => s.player(aw).gold > gold_before,
        Some(rune) => rune.pos != start_pos,
    };
    assert!(
        moved_or_activated,
        "Magnetic Field must pull and/or activate visible Bounty Rune"
    );
}

#[test]
fn arc_warden_flux_deals_no_damage_after_basic_dispel_in_final_interval() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [aw, axe]) = TestServer::arena_duel_at(HeroId::ARC_WARDEN, HeroId::AXE, 500);
    s.hero(aw).level(7).skills(&[(AbilityId::FLUX, 4)]);
    s.hero(axe)
        .root_self(secs(20.0))
        .disarm_self(secs(20.0))
        .item(ItemId::LOTUS_ORB)
        .at(arena_east(500));
    s.hero(aw).cast_on(AbilityId::FLUX, axe).until_cast();
    s.wait_for_effect(axe, EffectId::FLUX_DEBUFF, secs(1.0));
    // Advance to 5.6s (after 11th 0.5s beat, inside final 0.5s before 6.0s).
    s.advance(secs(5.6));
    assert!(s.view(axe).has_effect(EffectId::FLUX_DEBUFF));
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.advance(ms(50));
    assert!(!s.view(axe).has_effect(EffectId::FLUX_DEBUFF));
    let mark = s.checkpoint();
    s.advance(secs(1.0));
    assert_eq!(s.ability_damage_since(aw, mark, AbilityId::FLUX, axe), 0);
}

#[test]
fn urn_of_shadows_on_tempest_double_does_not_gain_charges_from_enemy_death() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::Team;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [arc, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::ARC_WARDEN)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .item(ItemId::URN_OF_SHADOWS),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    s.hold_and_disarm_all(&[arc, axe], secs(15.0));
    s.hero(arc).refresh();

    s.hero(arc)
        .cast_on(
            AbilityId::TEMPEST_DOUBLE,
            ARENA_EAST - Vec2::from_ints(100, 0),
        )
        .until_cast();
    s.advance(secs(0.35));
    let arc_id = s.view(arc).id;
    let double = s.unit_handle(
        arc,
        s.view_of(arc)
            .units()
            .find(|u| {
                u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != arc_id
            })
            .expect("Tempest Double spawned")
            .id,
    );
    s.hero(arc).at(ARENA_WEST - Vec2::from_ints(2500, 0)).hold();
    s.advance(ms(100));

    s.hero(arc).destroy(axe);
    s.advance(ms(100));
    assert_eq!(
        s.unit_view(double)
            .item(ItemId::URN_OF_SHADOWS)
            .charges
            .unwrap_or(0),
        0
    );
}

/// M4 / items-01 #13: Arc Warden's Tempest Double must inherit the main hero's BKB duration tier,
/// not start at a fresh 9.0s tier.
#[test]
fn arc_warden_tempest_double_inherits_main_hero_bkb_duration_tier() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Team;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::arena_east;
    use bota_testkit::item;
    use bota_testkit::secs;

    let (mut s, [aw, _axe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(15)
            .max_abilities()
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();

    // Burn main hero's BKB 3 times (9s -> 8s -> 7s -> next is 7s floor in 7.42a).
    for _ in 0..3 {
        s.hero(aw).use_item("item_black_king_bar").until_cast();
        s.hero(aw).refresh();
    }
    let main_id = s.view(aw).id;
    s.hero(aw)
        .cast_on(AbilityId::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.wait_spawn(aw, "Tempest Double", |u| {
        u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id
    });
    s.unit(double).use_item("item_black_king_bar").until_cast();
    let bkb_eff = s
        .unit_view(double)
        .effect_from(Inflictor::Item(item("item_black_king_bar")))
        .expect("setup: Tempest Double must have BKB buff");
    let dur = s.ticks_to_dur(bkb_eff.ticks_total.or(bkb_eff.ticks_left).expect("timed"));
    // Dota 7.42a BKB has 3 duration tiers: 9s -> 8s -> 7s.
    assert_eq!(
        dur,
        secs(7.0),
        "Dota 7.42a: Tempest Double must inherit main hero's 7.0s BKB tier, not fresh 9.0s"
    );
}
