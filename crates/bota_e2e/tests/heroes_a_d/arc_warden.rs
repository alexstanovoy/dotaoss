//! End-to-end causal tests for Arc Warden.

use bota_core::{DOTA_ID, RuneSpotKind, map_of, rules};
use bota_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, DraftedKit, EffectId as Ef, EventKind, Fixed,
    HeroId, Inflictor, ItemId, Order, RejectReason, RuneKind, SlotId, StatusFlags, Team, Vec2,
};
use bota_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    assert_duration_approx, east, item, offset,
};

use crate::support::{ab_dmg, ab_hits, ab_hits_over, fx, land_attack, wait_ab_hits};

fn arc_duel(flux: u8, field: u8, wraith: u8, double: u8) -> (TestServer, SeatHandle, SeatHandle) {
    let skills: Vec<_> = [
        (Ab::FLUX, flux),
        (Ab::MAGNETIC_FIELD, field),
        (Ab::SPARK_WRAITH, wraith),
        (Ab::TEMPEST_DOUBLE, double),
    ]
    .into_iter()
    .filter(|&(_, r)| r > 0)
    .collect();
    let (s, [arc, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(25)
            .skills(&skills)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(2500).held(),
    ])
    .build();
    (s, arc, foe)
}

fn summon_double(s: &mut TestServer, arc: SeatHandle) -> UnitHandle {
    let main_id = s.view(arc).id;
    let before: Vec<_> = s
        .find_units(arc, |u| {
            u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id
        })
        .into_iter()
        .map(UnitHandle::id)
        .collect();
    let dst = east(s.view(arc).pos, 300);
    s.hero(arc).cast_on(Ab::TEMPEST_DOUBLE, dst).until_cast();
    let body = s.wait_spawn(arc, "Tempest Double", |u| {
        u.hero == Some(HeroId::ARC_WARDEN) && u.id != main_id && !before.contains(&u.id)
    });
    s.unit(body).hold();
    body
}

fn dire_creep(s: &mut TestServer, arc: SeatHandle, dx: i32, dy: i32) -> UnitHandle {
    let c = s.spawn_demo_melee_creep(arc, Team::Dire, offset(ARENA_WEST, dx, dy));
    s.hero(arc).control(c, ControlKind::Disarm, 60.s());
    s.unit(c).hold();
    c
}

fn take_rune_at(s: &mut TestServer, actor: UnitHandle, kind: RuneKind) {
    let at = s.unit_view(actor).pos;
    let (rune_id, rpos) = s.spawn_and_find_rune(actor.controller(), kind, at);
    s.unit(actor).at(rpos).hold();
    s.advance(50.ms());
    s.unit(actor).take(rune_id);
    s.wait_until(1.s(), "rune picked up", |s| {
        s.view_of(actor.controller()).rune_of_kind(kind).is_none()
    });
}

fn nearest_rune_spot(near: Vec2) -> Vec2 {
    map_of(DOTA_ID)
        .rune_spots
        .iter()
        .min_by_key(|s| s.at.distance_squared(near))
        .unwrap()
        .at
}

fn ad_draft(hero: HeroId, drafted: Vec<Ab>, foe_dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let pudge = vec![Ab::MEAT_HOOK, Ab::ROT, Ab::MEAT_SHIELD, Ab::DISMEMBER];
    TestServer::builder()
        .arena_defaults()
        .ability_draft(vec![
            DraftedKit::new(SlotId(0), drafted),
            DraftedKit::new(SlotId(1), pudge),
        ])
        .seats([
            Seat::rad(hero).at(ARENA_WEST).held(),
            Seat::dire(HeroId::PUDGE).east(foe_dx).held(),
        ])
        .build()
}

// --- Flux ---

#[test]
fn flux_slows_ticks_half_second_and_respects_nearby_allies() {
    let (mut s, arc, _) = arc_duel(1, 0, 0, 0);
    let creep = dire_creep(&mut s, arc, 400, 0);
    let speed0 = s.unit_view(creep).move_speed;

    let m = s.checkpoint();
    s.hero(arc).cast_on(Ab::FLUX, creep).until_cast();
    assert!(!s.unit_view(creep).is_silenced());
    assert_eq!(s.unit_view(creep).move_speed, speed0.scale_pct(80));
    s.advance(1.05.s());
    assert_eq!(ab_hits(&s, arc, m, creep, Ab::FLUX), [7, 8]);

    // Radiant company near Dire victim does NOT mute Flux.
    let rad_creep = s.spawn_demo_melee_creep(arc, Team::Radiant, offset(ARENA_WEST, 400, 100));
    s.unit(rad_creep).hold();
    assert!(!ab_hits_over(&mut s, arc, creep, Ab::FLUX, 0.55.s()).is_empty());

    // Dire ally within 225u mutes Flux slow & damage; moving ally away resumes burn.
    let company = dire_creep(&mut s, arc, 400, 200);
    s.advance(100.ms());
    let muted = ab_hits_over(&mut s, arc, creep, Ab::FLUX, 0.8.s());
    assert_eq!(s.unit_view(creep).move_speed, speed0);
    assert!(muted.is_empty());

    s.unit(company).at(offset(ARENA_WEST, 400, 900)).hold();
    assert!(!ab_hits_over(&mut s, arc, creep, Ab::FLUX, 0.8.s()).is_empty());
}

#[test]
fn flux_scepter_silences_extends_duration_and_amplifies_dps() {
    let (mut s, arc, _) = arc_duel(1, 0, 0, 0);
    s.hero(arc).scepter();
    let creep = dire_creep(&mut s, arc, 400, 0);
    let m = s.checkpoint();
    s.hero(arc).cast_on(Ab::FLUX, creep).until_cast();
    assert!(s.unit_view(creep).is_silenced());
    let dur = s.unit_view(creep).effect_duration(Ef::FLUX_DEBUFF).unwrap();
    // On the 30 Hz tick grid the duration is exact.
    assert_duration_approx(dur, 8.s(), 0.ms(), "Scepter Flux 8s");
    s.advance(0.55.s());
    assert_eq!(ab_hits(&s, arc, m, creep, Ab::FLUX), [11]);
}

#[test]
fn arc_warden_flux_deals_no_damage_after_basic_dispel_in_final_interval() {
    let (mut s, [aw, axe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(7).learn(Ab::FLUX, 4),
        Seat::dire(HeroId::AXE).east(500).item(ItemId::LOTUS_ORB),
    ])
    .build();
    s.hero(axe).root_self(20.s()).disarm_self(20.s());
    s.hero(aw)
        .cast_on(Ab::FLUX, axe)
        .until_effect(axe, Ef::FLUX_DEBUFF);
    // Advance to 5.6s (after 11th 0.5s beat, inside final 0.5s before 6.0s).
    s.advance(5.6.s());
    s.expect_effect(axe, Ef::FLUX_DEBUFF);
    let m = s.checkpoint();
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.wait_effect_end(axe, Ef::FLUX_DEBUFF);
    s.advance(1.s());
    assert_eq!(s.ability_damage_since(aw, m, Ab::FLUX, axe), 0);
}

// --- Magnetic Field ---

#[test]
fn magnetic_field_evasion_true_strike_attack_speed_towers_and_fog_runes() {
    let (mut s, [arc, sniper, lina, ally_sven]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(25)
            .learn(Ab::MAGNETIC_FIELD, 1)
            .held(),
        Seat::dire(HeroId::SNIPER)
            .east(700)
            .level(18)
            .learn(Ab::TAKE_AIM, 4)
            .item("item_hyperstone")
            .held(),
        Seat::dire(HeroId::LINA)
            .east(150)
            .item("item_hyperstone")
            .held(),
        Seat::rad(HeroId::SVEN).east(900).held(),
    ])
    .build();

    let (arc_as0, ally_as0) = (s.view(arc).attack_speed, s.view(ally_sven).attack_speed);
    s.hero(arc)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_effect(arc, Ef::MAGNETIC_FIELD_BUFF);
    assert_eq!(
        (
            s.view(arc).attack_speed - arc_as0,
            s.view(ally_sven).attack_speed
        ),
        (30, ally_as0)
    );

    // Outside attacker (Sniper) misses; inside attacker (Lina) hits normally.
    let m = s.checkpoint();
    s.hero(sniper).attack(arc);
    s.advance(1.5.s());
    s.hero(sniper).hold();
    assert_eq!(
        s.events_for(arc)
            .since(m)
            .damaged(arc)
            .by_source_seat(sniper)
            .by_attack()
            .total(),
        0
    );
    land_attack(&mut s, lina, arc);

    // True Strike (Monkey King Bar) pierces Magnetic Field from outside.
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.hero(sniper).item("item_monkey_king_bar");
    let m2 = s.checkpoint();
    s.hero(sniper).attack(arc);
    s.wait_until(3.s(), "MKB pierces Magnetic Field", |s| {
        s.events_for(arc)
            .since(m2)
            .damaged(arc)
            .by_source_seat(sniper)
            .by_attack()
            .any()
    });
    s.hero(sniper).hold();

    // Leaving the field drops attack speed immediately; field expires after 4s at L1.
    s.hero(arc).at(arena_east(1500)).hold();
    s.wait_effect_end(arc, Ef::MAGNETIC_FIELD_BUFF);
    assert_eq!(s.view(arc).attack_speed, arc_as0);
    s.hero(arc).at(ARENA_WEST).hold();
    s.advance(4.2.s());
    assert_eq!(s.view(arc).attack_speed, arc_as0);

    // Magnetic Field does NOT give attack speed or evasion to an allied tower.
    let tower = s.tower(arc, Team::Radiant, 1, 1);
    let (tpos, tower_as0) = (s.unit_view(tower).pos, s.unit_view(tower).attack_speed);
    s.hero(arc)
        .at(east(tpos, -100))
        .refresh_hero(true, true)
        .cast_on(Ab::MAGNETIC_FIELD, tpos)
        .until_cast();
    s.advance(200.ms());
    s.expect_no_effect(tower, Ef::MAGNETIC_FIELD_BUFF);
    assert_eq!(s.unit_view(tower).attack_speed, tower_as0);
    s.hero(sniper)
        .at(east(tpos, 600))
        .attack(tower)
        .until_hit_on(tower);

    // Fog-of-war rune: does NOT activate hidden power rune at night, activates once warded.
    let (mut sf, af, _) = arc_duel(0, 4, 0, 0);
    let (_, rpos) = sf.spawn_and_find_rune(af, RuneKind::Haste, ARENA_WEST);
    sf.all_vision(false);
    sf.time_of_day(true);
    sf.hero(af).at(east(rpos, -850)).hold();
    sf.advance(100.ms());
    assert!(sf.view_of(af).rune_of_kind(RuneKind::Haste).is_none());
    sf.hero(af).cast_on(Ab::MAGNETIC_FIELD, rpos).until_cast();
    sf.advance(1.s());
    sf.expect_no_effect(af, Ef::RUNE_HASTE);
    sf.hero(af)
        .item(ItemId::OBSERVER_WARD)
        .use_item_on(ItemId::OBSERVER_WARD, east(rpos, -350));
    sf.wait_effect(af, Ef::RUNE_HASTE);
}

#[test]
fn arc_warden_magnetic_field_activates_power_rune_without_pickup_order() {
    let spot = nearest_rune_spot(ARENA_WEST);
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .at(east(spot, 350))
            .learn(Ab::MAGNETIC_FIELD, 1),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .passive()
    .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = *s.view_of(arc).rune_of_kind(RuneKind::Haste).unwrap();
    s.hero(arc)
        .cast_on(Ab::MAGNETIC_FIELD, rune.pos)
        .until_cast();
    s.wait_until(2.5.s(), "Haste rune activated inside Field", |s| {
        s.view_of(arc).runes.iter().all(|r| r.id != rune.id)
    });
}

#[test]
fn magnetic_field_draws_a_visible_haste_rune_from_outside_its_evasion_radius() {
    let spot = nearest_rune_spot(ARENA_WEST);
    let center = east(spot, 450);
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .at(center)
            .learn(Ab::MAGNETIC_FIELD, 1),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .build();
    s.spawn_rune(RuneKind::Haste, spot);
    let rune = *s.view_of(arc).rune_of_kind(RuneKind::Haste).unwrap();
    assert!(!rune.pos.within(center, fx(330)) && rune.pos.within(center, fx(800)));

    let m = s.checkpoint();
    s.hero(arc).cast_on(Ab::MAGNETIC_FIELD, center).until_cast();
    // 45 ticks = 1.5s pulls 115 units; still outside 300+30 activation buffer.
    s.advance(1.5.s());
    let cur = *s.view_of(arc).rune_of_kind(RuneKind::Haste).unwrap();
    // Acceleration is 100 u/s². Each of the 45 updates truncates velocity/30 in Q16.16.
    let step = Fixed::from_ratio(100, 30);
    let travel = (1..=45).fold(Fixed::ZERO, |sum, i| sum + step.mul_ratio(i, 30));
    let exp = Vec2 {
        x: rune.pos.x + travel,
        y: rune.pos.y,
    };
    assert_eq!(cur.pos.y, exp.y);
    assert_eq!(cur.pos.x, exp.x);

    // Next pull activates the Haste rune on Arc Warden.
    s.advance(34.ms());
    let arc_id = s.view(arc).id;
    assert!(s.events_for(arc).since(m).all().any(|e| matches!(
        e.kind,
        EventKind::RuneActivated { unit, kind: RuneKind::Haste, .. } if unit == arc_id
    )));
}

#[test]
fn arc_warden_magnetic_field_pulls_and_activates_bounty_rune() {
    let bounty_spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .find(|spot| spot.kind == RuneSpotKind::Jungle(Team::Radiant))
        .unwrap()
        .at;
    let (mut s, [aw, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .at(east(bounty_spot, -450))
            .level(6)
            .learn(Ab::MAGNETIC_FIELD, 4),
        Seat::dire(HeroId::AXE).at(Vec2::from_ints(14000, 14000)),
    ])
    .build();
    s.start_game();
    s.spawn_rune(RuneKind::Bounty, bounty_spot);
    s.wait_until(1.s(), "Bounty rune visible", |s| {
        s.view_of(aw).rune_of_kind(RuneKind::Bounty).is_some()
    });
    let start_pos = s.view_of(aw).rune_of_kind(RuneKind::Bounty).unwrap().pos;
    let (gold0, center) = (s.player(aw).gold, s.view(aw).pos);
    s.hero(aw).cast_on(Ab::MAGNETIC_FIELD, center).until_cast();
    s.advance(1.5.s());
    let ok = match s.view_of(aw).rune_of_kind(RuneKind::Bounty) {
        None => s.player(aw).gold > gold0,
        Some(r) => r.pos != start_pos,
    };
    assert!(ok, "Magnetic Field pulls/activates Bounty Rune");
}

// --- Spark Wraith ---

#[test]
fn spark_wraith_delay_damage_slow_single_target_vision_expiry_and_undisjointable() {
    let (mut s, arc, foe) = arc_duel(0, 0, 1, 0);
    s.all_vision(false);
    let (c1, c2) = (
        dire_creep(&mut s, arc, 500, 50),
        dire_creep(&mut s, arc, 500, 250),
    );

    // Activation delay (1.5s): no hit before 1.2s; hits ONLY nearest for 100 Magical + 100% slow.
    let m1 = s.checkpoint();
    s.hero(arc)
        .cast_on(Ab::SPARK_WRAITH, arena_east(500))
        .until_cast();
    s.advance(1.2.s());
    assert_eq!(s.events_for(arc).since(m1).damaged(c1).total(), 0);
    s.wait_effect(c1, Ef::SPARK_WRAITH_SLOW);
    assert_eq!(ab_dmg(&s, arc, m1, c1, Ab::SPARK_WRAITH), 100);
    assert_eq!(s.unit_view(c1).move_speed, fx(100));
    s.wait_effect_end(c1, Ef::SPARK_WRAITH_SLOW);
    s.advance(1.s());
    assert_eq!(s.events_for(arc).since(m1).damaged(c2).total(), 0);

    // Vision grant around zone in fog at night; ignores hidden foe; expires after 16s.
    let fog_base = Vec2::from_ints(10000, 10500);
    s.hero(arc).at(fog_base).hold();
    s.hero(foe).at(offset(fog_base, 1650, 0)).hold();
    s.all_vision(false);
    s.time_of_day(true);
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::SPARK_WRAITH, offset(fog_base, 1100, 0))
        .until_cast();
    s.advance(100.ms());
    assert!(s.view_of(arc).seat_hero(foe).is_none());
    let mf = s.checkpoint();
    s.advance(2.5.s());
    assert_eq!(s.events_for(arc).since(mf).damaged(foe).total(), 0);
    s.hero(foe).at(offset(fog_base, 1100, 200)).hold();
    s.wait_until(0.5.s(), "Spark Wraith grants sight", |s| {
        s.view_of(arc).seat_hero(foe).is_some()
    });

    s.hero(foe).at(offset(fog_base, 1650, 0)).hold();
    s.advance(3.s());
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::SPARK_WRAITH, offset(fog_base, 1100, 0))
        .until_cast();
    s.advance(17.s());
    assert!(
        s.view_of(arc).ground_zones.is_empty(),
        "Spark Wraith expires after 16s"
    );

    // Undisjointable: Blink Dagger does not disjoint an in-flight Spark Wraith.
    s.hero(arc).at(ARENA_WEST).hold();
    s.all_vision(true);
    s.hero(foe)
        .at(arena_east(550))
        .item(ItemId::BLINK_DAGGER)
        .hold();
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::SPARK_WRAITH, arena_east(500))
        .until_cast();
    let m_disj = s.checkpoint();
    s.wait_until(2.5.s(), "Spark Wraith launches", |s| {
        !s.view_of(arc).projectiles.is_empty()
    });
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1100));
    assert!(!wait_ab_hits(&mut s, arc, m_disj, foe, Ab::SPARK_WRAITH, 3.s()).is_empty());
}

// --- Runic Infusion ---

#[test]
fn runic_infusion_power_runes_stack_water_ignored_double_shares_and_shard_excluded() {
    let (mut s, arc, _) = arc_duel(0, 0, 0, 1);
    let arc_h = s.unit_handle(arc, s.view(arc).id);
    let a0 = s.view(arc).attributes;

    // 1 power rune -> +1.5 all stats; 2 power runes -> +3.0; Water rune -> +0.
    take_rune_at(&mut s, arc_h, RuneKind::Haste);
    let a1 = s.view(arc).attributes;
    let half3 = Fixed::from_ratio(3, 2);
    assert_eq!(
        (
            a1.strength - a0.strength,
            a1.agility - a0.agility,
            a1.intelligence - a0.intelligence
        ),
        (half3, half3, half3)
    );

    take_rune_at(&mut s, arc_h, RuneKind::Arcane);
    assert_eq!(s.view(arc).attributes.strength - a0.strength, fx(3));
    take_rune_at(&mut s, arc_h, RuneKind::Water);
    assert_eq!(s.view(arc).attributes.strength - a0.strength, fx(3));

    // Double without Shard wears no runes; rune taken by Double feeds main hero +1.5 too.
    let double = summon_double(&mut s, arc);
    s.expect_no_effect(double, Ef::RUNE_HASTE);
    take_rune_at(&mut s, double, RuneKind::AmplifyDamage);
    assert_eq!(
        s.view(arc).attributes.strength - a0.strength,
        Fixed::from_ratio(9, 2)
    );

    // Shard runes on freshly summoned Double do NOT grant Runic Infusion stacks.
    let (mut s2, arc2, _) = arc_duel(0, 0, 0, 1);
    s2.hero(arc2).shard();
    let str0 = s2.view(arc2).attributes.strength;
    let d2 = summon_double(&mut s2, arc2);
    for ef in [Ef::RUNE_HASTE, Ef::RUNE_ARCANE, Ef::RUNE_INVISIBILITY] {
        s2.expect_effect(d2, ef);
    }
    assert_eq!(s2.view(arc2).attributes.strength, str0);
}

// --- Tempest Double ---

#[test]
fn tempest_double_cloning_hp_mp_abilities_duration_recast_and_reset() {
    let (mut s, arc, _) = arc_duel(2, 3, 1, 2);
    s.hero(arc)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    assert!(!s.view(arc).ability_ready(Ab::MAGNETIC_FIELD));

    // Full HP/MP summon copies current pools and levels/ranks with fresh 0 CDs; at level 25 with
    // unspent points on main, Dota 7.42a grants the Double all 7 automatic Attribute Bonus ranks
    // (+14 STR -> +280 max HP).
    let d_full = summon_double(&mut s, arc);
    let dv = s.unit_view(d_full);
    let auto_hp_bonus = i32::from(rules::auto_attribute_bonus_ranks(s.view(arc).level))
        * rules::ATTRIBUTE_BONUS_POINTS
        * rules::HP_PER_STRENGTH;
    assert_eq!(
        (dv.hp, dv.max_hp, dv.level, dv.hero),
        (
            s.view(arc).hp,
            s.view(arc).max_hp + auto_hp_bonus,
            s.view(arc).level,
            Some(HeroId::ARC_WARDEN)
        )
    );
    assert!(dv.ability_ready(Ab::MAGNETIC_FIELD));
    assert_eq!(
        (
            dv.ability_level(Ab::FLUX),
            dv.ability_level(Ab::MAGNETIC_FIELD),
            dv.ability_level(Ab::SPARK_WRAITH)
        ),
        (Some(2), Some(3), Some(1))
    );

    // Double cannot cast Tempest Double, CAN cast other abilities.
    let m = s.checkpoint();
    s.unit(d_full)
        .cast_on(Ab::TEMPEST_DOUBLE, offset(ARENA_WEST, 300, 300));
    s.advance(0.5.s());
    s.events_for(arc)
        .since(m)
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
    s.expect_effect(creep, Ef::FLUX_DEBUFF);

    // Recasting replaces old double; damaged main -> Double copies current HP & mana.
    s.hero(arc)
        .learn(Ab::TEMPEST_DOUBLE, 1)
        .refresh_hero(true, false);
    s.set_hp(arc, 350);
    let d_low = summon_double(&mut s, arc);
    assert!(s.try_unit_view(d_full).is_none());
    // Compare contemporaneous pools so regeneration during the cast is included on both sides.
    let main = s.view(arc);
    let copy = s.unit_view(d_low);
    assert_eq!((copy.hp, copy.mana), (main.hp, main.mana));

    // Rank 3 lasts 24s, despawns cleanly.
    s.advance(23.2.s());
    assert!(s.try_unit_view(d_low).is_some());
    s.wait_gone(d_low);

    // Rank 1 expires at 18s; ResetHero retires Double & clears Flux/Field/Wraith state.
    let (mut s1, a1, _) = arc_duel(1, 1, 1, 1);
    let c1 = dire_creep(&mut s1, a1, 400, 0);
    let d1 = summon_double(&mut s1, a1);
    s1.hero(a1).control(d1, ControlKind::Disarm, 30.s());
    s1.advance(17.2.s());
    assert!(s1.try_unit_view(d1).is_some());
    s1.wait_gone(d1);

    s1.hero(a1).refresh_hero(true, true);
    let d1b = summon_double(&mut s1, a1);
    s1.hero(a1).control(d1b, ControlKind::Disarm, 30.s());
    s1.hero(a1).cast_on(Ab::FLUX, c1).until_cast();
    s1.hero(a1)
        .cast_on(Ab::MAGNETIC_FIELD, ARENA_WEST)
        .until_cast();
    s1.hero(a1)
        .cast_on(Ab::SPARK_WRAITH, arena_east(900))
        .until_cast();
    s1.hero(a1).reset_hero();
    assert!(s1.try_unit_view(d1b).is_none());
    s1.expect_no_effect(c1, Ef::FLUX_DEBUFF);
}

#[test]
fn tempest_double_does_not_copy_consumables_or_wards() {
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
    assert!(s.unit_view(d).items.iter().all(Option::is_none));
}

#[test]
fn tempest_double_copies_combat_items_with_independent_cooldowns_and_refresher_start_cd() {
    let kit = [
        "item_refresher",
        "item_black_king_bar",
        "item_mjollnir",
        "item_hand_of_midas",
        "item_travel_boots",
    ];
    let (mut s, arc, _) = arc_duel(1, 0, 0, 1);
    for it in kit {
        s.hero(arc).item(it);
    }
    s.hero(arc).use_item("item_black_king_bar");
    assert!(!s.view(arc).item_ready("item_black_king_bar"));
    let nw0 = s.player(arc).current_net_worth.unwrap_or(0);
    let d = summon_double(&mut s, arc);
    assert_eq!(s.player(arc).current_net_worth.unwrap_or(0), nw0);
    for it in kit {
        assert!(s.unit_view(d).has_item(it), "copied {it}");
    }
    assert!(
        s.unit_view(d).town_portal.is_some() && s.unit_view(d).item_ready("item_black_king_bar")
    );
    assert!(
        s.unit_view(d).item_ready(ItemId::TRAVEL_BOOTS) && s.view(arc).item_ready("item_refresher")
    );
    let ref_cd = s.unit_view(d).item_cooldown("item_refresher");
    assert!(ref_cd > 179.s() && ref_cd <= 180.s());

    // Independent Flux/BKB CDs; Refresher rejected on 180s start CD.
    let creep = dire_creep(&mut s, arc, 500, 0);
    s.unit(d).cast_on(Ab::FLUX, creep).until_cast();
    s.unit(d).use_item("item_black_king_bar");
    assert!(!s.unit_view(d).ability_ready(Ab::FLUX) && s.view(arc).ability_ready(Ab::FLUX));
    assert!(!s.unit_view(d).item_ready("item_black_king_bar"));
    s.unit(d)
        .try_use_item("item_refresher")
        .expect_rejected(RejectReason::OnCooldown);
}

#[test]
fn tempest_double_midas_and_dagon_pay_gold_xp_with_independent_cooldowns() {
    let (mut s, arc, _) = arc_duel(0, 0, 0, 1);
    s.hero(arc).items(&[ItemId::HAND_OF_MIDAS, ItemId::DAGON]);
    let d = summon_double(&mut s, arc);
    let (cm1, cm2) = (
        dire_creep(&mut s, arc, 350, 0),
        dire_creep(&mut s, arc, 350, 100),
    );

    let (g0, xp0) = (s.player(arc).gold(), s.player(arc).xp);
    s.unit(d).use_item_on(ItemId::HAND_OF_MIDAS, cm1);
    s.wait_gone(cm1);
    let (dg, dxp) = (s.player(arc).gold() - g0, s.player(arc).xp - xp0);
    assert!(dg >= 160);

    let (g1, xp1) = (s.player(arc).gold(), s.player(arc).xp);
    s.hero(arc).use_item_on(ItemId::HAND_OF_MIDAS, cm2);
    s.wait_gone(cm2);
    assert_eq!(
        (s.player(arc).gold() - g1, s.player(arc).xp - xp1),
        (dg, dxp)
    );

    // Double's Dagon has independent cooldown and deals 400 Magical to creep.
    let c3 = dire_creep(&mut s, arc, 450, 0);
    assert_eq!(
        s.unit(d)
            .use_item_on(ItemId::DAGON, c3)
            .until_hit_on(c3)
            .amounts_on(c3),
        [400]
    );
    assert!(!s.unit_view(d).item_ready(ItemId::DAGON) && s.view(arc).item_ready(ItemId::DAGON));
}

#[test]
fn tempest_double_cannot_proc_skull_basher_while_main_hero_can() {
    let (mut s, [arc, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(25)
            .learn(Ab::TEMPEST_DOUBLE, 3)
            .item(ItemId::SKULL_BASHER)
            .items(["item_hyperstone"; 5])
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .items([ItemId::HEART; 3])
            .passive(),
    ])
    .build();
    let d = summon_double(&mut s, arc);
    assert!(s.unit_view(d).has_item(ItemId::SKULL_BASHER));
    s.hero(arc).at(arena_east(-1000)).hold();
    s.unit(d).at(arena_east(80)).attack(foe);
    let m = s.checkpoint();
    s.wait_until(18.s(), "Double lands 15 attacks without bashing", |s| {
        assert!(!s.view(foe).is_stunned() && !s.view(foe).has_effect(Ef::BASHED));
        s.events_for(arc)
            .since(m)
            .damaged(foe)
            .by_source(d.id())
            .by_attack()
            .count()
            >= 15
    });
    s.unit(d).hold();
    s.hero(arc).at(ARENA_WEST).attack(foe);
    s.wait_for_status(foe, StatusFlags::STUNNED, 12.s());
}

#[test]
fn tempest_double_death_pays_level_bounty_without_hero_kill_or_death() {
    let (mut s, arc, foe) = arc_duel(0, 0, 0, 1);
    let d = summon_double(&mut s, arc);
    let dpos = s.unit_view(d).pos;
    s.hero(foe)
        .at(east(dpos, 100))
        .items(&[ItemId::RAPIER; 2])
        .hold();
    let (foe_g0, t0) = (s.player(foe).gold(), s.game_time());
    s.set_hp(d, 50);
    s.hero(foe).attack(d);
    s.wait_gone(d);
    // The killer earns 350 plus one passive gold per 20 frames, starting at unknown phase.
    let frames = ((s.game_time() - t0).as_nanos() * 30 + 500_000_000) / 1_000_000_000;
    let gained = s.player(foe).gold() - foe_g0;
    assert!((350 + (frames / 20) as i32..=350 + frames.div_ceil(20) as i32).contains(&gained));
    assert_eq!((s.player(arc).deaths, s.player(foe).kills), (0, 0));
    assert!(s.is_alive(arc));
}

#[test]
fn tempest_double_fogged_death_is_hidden_from_enemies_and_visible_to_allies() {
    let (mut s, arc, foe) = arc_duel(0, 0, 0, 1);
    s.all_vision(false);
    s.hero(foe).at(offset(ARENA_WEST, 4000, 4000)).hold();
    let d = summon_double(&mut s, arc);
    assert!(s.view_of(foe).unit(d.id()).is_none());
    let m = s.checkpoint();
    s.kill_unit(d);
    s.wait_gone(d);
    let saw_death = |v| {
        s.events_for(v)
            .since(m)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::Died { unit, .. } if unit == d.id()))
    };
    assert!(!saw_death(foe) && saw_death(arc));
}

#[test]
fn tempest_double_inherits_consumed_scepter_shard_and_moon_shard_dynamically() {
    let (mut s, arc, foe) = arc_duel(1, 1, 1, 3);
    let d = summon_double(&mut s, arc);
    let as0 = s.unit_view(d).attack_speed;
    s.hero(arc)
        .scepter()
        .shard()
        .item("item_moon_shard")
        .use_item_on("item_moon_shard", arc);
    s.wait_until(1.s(), "Double inherits consumed Moon Shard", |s| {
        s.unit_view(d).attack_speed - as0 == bota_core::MOON_SHARD_CONSUMED_AS
    });
    s.hero(foe).at(arena_east(500)).hold();
    s.unit(d).cast_on(Ab::FLUX, foe).until_cast();
    assert!(s.view(foe).is_silenced());
}

#[test]
fn tempest_double_feeds_zero_permanent_kill_stacks_while_main_feeds_all() {
    let run_feeders = |kill_double: bool| {
        let (mut s, [arc, pudge, silencer, slark, lion, legion, ringmaster, axe]) =
            TestServer::arena([
                Seat::rad(HeroId::ARC_WARDEN)
                    .level(25)
                    .learn(Ab::TEMPEST_DOUBLE, 3)
                    .items([ItemId::HEART; 2])
                    .held(),
                Seat::dire(HeroId::PUDGE).east(200).level(6).held(),
                Seat::dire(HeroId::SILENCER)
                    .offset(250, 100)
                    .level(6)
                    .held(),
                Seat::dire(HeroId::SLARK).offset(130, -100).level(7).held(),
                Seat::dire(HeroId::LION)
                    .east(350)
                    .level(6)
                    .learn(Ab::FINGER_OF_DEATH, 1)
                    .items([ItemId::DESOLATOR, ItemId::URN_OF_SHADOWS])
                    .held(),
                Seat::dire(HeroId::LEGION_COMMANDER)
                    .offset(150, -80)
                    .level(6)
                    .learn(Ab::DUEL, 1)
                    .held(),
                Seat::dire(HeroId::RINGMASTER)
                    .offset(200, 100)
                    .level(6)
                    .held(),
                Seat::dire(HeroId::AXE)
                    .east(120)
                    .level(6)
                    .learn(Ab::CULLING_BLADE, 1)
                    .held(),
            ])
            .build();

        let victim = if kill_double {
            let d = summon_double(&mut s, arc);
            s.unit(d).at(ARENA_WEST).hold();
            s.hero(arc).at(arena_east(-3000)).hold();
            d
        } else {
            s.unit_handle(arc, s.view(arc).id)
        };
        s.hero(slark)
            .attack(victim)
            .until_effect(victim, Ef::ESSENCE_SHIFT_DEBUFF)
            .hold();
        s.hero(lion)
            .attack(victim)
            .until_effect(victim, Ef::DESOLATOR_CORRUPTION)
            .hold()
            .cast_on(Ab::FINGER_OF_DEATH, victim)
            .until_cast();
        let lion_dmg0 = s.view(lion).attack_damage;
        s.hero(legion).cast_on(Ab::DUEL, victim).until_cast();
        s.hero(axe).control(legion, ControlKind::Disarm, 5.s());
        if s.unit_view(victim).hp > 240 {
            s.set_hp(victim, 240);
        }
        s.hero(axe).cast_on(Ab::CULLING_BLADE, victim).until_cast();

        [
            s.view(pudge).effect_stack_count(Ef::FLESH_HEAP),
            s.view(silencer).effect_stack_count(Ef::BRAIN_DRAIN_GAIN),
            s.view(slark)
                .effect_stack_count(Ef::ESSENCE_SHIFT_PERMANENT),
            s.view(lion)
                .effect_stack_count(Ef::LION_FINGER_OF_DEATH_KILL_COUNTER),
            (s.view(lion).attack_damage - lion_dmg0).max(0) as u32,
            u32::from(
                s.view(lion)
                    .item(ItemId::URN_OF_SHADOWS)
                    .charges
                    .unwrap_or(0),
            ),
            s.view(legion).effect_stack_count(Ef::DUEL_DAMAGE_BOOST),
            s.view(ringmaster)
                .effect_stack_count(Ef::RINGMASTER_SOUVENIR_CHARGES),
            u32::from(s.view(axe).has_effect(Ef::CULLING_BLADE_PERMANENT)),
            u32::from(s.view(axe).ability_ready(Ab::CULLING_BLADE)),
        ]
    };
    assert_eq!(run_feeders(true), [0; 10]);
    for (i, val) in run_feeders(false).iter().enumerate() {
        assert!(*val > 0, "main feeds feeder {i}, got {val}");
    }
}

#[test]
fn tempest_penalty_slow_miss_distance_independence_and_landed_damage() {
    let speed_at = |seconds: f64, distance: i32| {
        let (mut s, arc, _) = arc_duel(0, 0, 0, 3);
        s.hero(arc).item(ItemId::TRAVEL_BOOTS);
        let d = summon_double(&mut s, arc);
        s.expect_effect(d, Ef::TEMPEST_DOUBLE_PENALTY);
        s.hero(arc).at(arena_east(-distance)).hold();
        s.advance(seconds.s());
        s.unit_view(d).move_speed
    };
    // The penalty grows linearly to 35% in 24 seconds. Hold on the copy, then teleport,
    // stop and hold on the main each spend one frame before the observation window.
    for sec in [6.0, 12.0, 18.0, 23.2] {
        let ms_near = speed_at(sec, 100);
        assert_eq!(ms_near, speed_at(sec, 3500));
        let frames = (sec * 30.0) as i32 + 4;
        let slow_bp = 3500 * frames / (24 * 30);
        // Arc Warden's 300 base speed plus 90 from Boots of Travel.
        assert_eq!(
            ms_near,
            bota_proto::Fixed::from_int(390).mul_ratio(10000 - slow_bp, 10000)
        );
    }

    // Landed hit from aged Double deals full damage (same as main).
    let (mut s, [arc, foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(25)
            .learn(Ab::TEMPEST_DOUBLE, 3)
            .items(["item_moon_shard", "item_hyperstone"])
            .held(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(25)
            .items([ItemId::HEART; 4])
            .passive(),
    ])
    .build();
    let d = summon_double(&mut s, arc);
    s.hero(arc).hold();
    s.advance(12.s());
    let spread = s.view(arc).attack_damage_max - s.view(arc).attack_damage_min;
    let main_hit = land_attack(&mut s, arc, foe);
    let dbl_hit = s
        .unit(d)
        .at(arena_east(100))
        .attack(foe)
        .until_hit_on(foe)
        .amounts_on(foe)[0];
    assert!(
        // Independent base rolls. Positive armor can only shrink their spread.
        (dbl_hit - main_hit).abs() <= spread,
        "main={main_hit}, dbl={dbl_hit}"
    );
}

#[test]
fn tempest_double_cannot_be_stolen_by_rubick() {
    let (mut s, [arc, rubick]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(25)
            .skills(&[(Ab::FLUX, 1), (Ab::TEMPEST_DOUBLE, 3)])
            .held(),
        Seat::dire(HeroId::RUBICK)
            .east(400)
            .level(18)
            .learn(Ab::SPELL_STEAL, 3)
            .held(),
    ])
    .build();
    s.hero(arc).cast_on(Ab::FLUX, rubick).until_cast();
    let _d = summon_double(&mut s, arc);
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, arc).until_cast();
    s.wait_until(1.5.s(), "Rubick steals Flux", |s| {
        s.view(rubick).try_ability(Ab::FLUX).is_some()
    });
    assert!(s.view(rubick).try_ability(Ab::TEMPEST_DOUBLE).is_none());
}

#[test]
fn tempest_double_cannot_consume_eldwurms_edda() {
    let (mut s, arc, _) = arc_duel(1, 0, 0, 1);
    s.hero(arc).item("item_eldwurms_edda");
    let d = summon_double(&mut s, arc);
    assert!(s.unit_view(d).has_item("item_eldwurms_edda"));
    s.unit(d)
        .try_order(Order::ConsumeEdda {
            slot: AbilitySlot(0),
        })
        .expect_rejected(RejectReason::NotCastable);
    s.hero(arc).consume_edda(Ab::FLUX);
}

#[test]
fn tempest_double_ability_draft_clones_drafter_hero_and_enforces_charges_and_scepter_rules() {
    // Axe drafts Flux + Tempest Double -> Double has HeroId::AXE.
    let (mut sad, [axe, foe]) = ad_draft(
        HeroId::AXE,
        vec![
            Ab::FLUX,
            Ab::MAGNETIC_FIELD,
            Ab::SPARK_WRAITH,
            Ab::TEMPEST_DOUBLE,
        ],
        500,
    );
    sad.hero(axe)
        .level(30)
        .max_abilities()
        .cast_on(Ab::FLUX, foe)
        .until_effect(foe, Ef::FLUX_DEBUFF);
    let axe_id = sad.view(axe).id;
    sad.hero(axe)
        .cast_on(Ab::TEMPEST_DOUBLE, offset(ARENA_WEST, 300, 300))
        .until_cast();
    let axe_dbl = sad.wait_spawn(axe, "Axe Double", |u| {
        u.hero == Some(HeroId::AXE) && u.id != axe_id
    });
    assert_eq!(sad.unit_view(axe_dbl).hero, Some(HeroId::AXE));

    // Alchemist drafts Shrapnel + Bristleback + Tempest Double: own charges, active Scepter BB, no gifting.
    let (mut sg, [alch, _]) = ad_draft(
        HeroId::ALCHEMIST,
        vec![Ab::FLUX, Ab::SHRAPNEL, Ab::BRISTLEBACK, Ab::TEMPEST_DOUBLE],
        1200,
    );
    sg.hero(alch)
        .level(25)
        .skills(&[
            (Ab::FLUX, 1),
            (Ab::SHRAPNEL, 1),
            (Ab::BRISTLEBACK, 1),
            (Ab::TEMPEST_DOUBLE, 1),
        ])
        .item("item_ultimate_scepter")
        .item("item_helm_of_the_dominator")
        .cast_on(Ab::SHRAPNEL, ARENA_WEST)
        .until_cast();
    sg.advance(200.ms());
    let main_id = sg.view(alch).id;
    sg.hero(alch)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(300))
        .until_cast();
    let dg = sg.wait_spawn(alch, "Alchemist Double", |u| {
        u.hero == Some(HeroId::ALCHEMIST) && u.id != main_id
    });
    sg.unit(dg).hold();
    assert_eq!(
        sg.unit_view(dg).ability(Ab::SHRAPNEL).charges,
        rules::SHRAPNEL_CHARGES
    );
    assert_eq!(
        sg.view(alch).ability(Ab::SHRAPNEL).charges,
        rules::SHRAPNEL_CHARGES - 1
    );
    let dg_pos = sg.unit_view(dg).pos;
    sg.unit(dg).cast_on(Ab::SHRAPNEL, dg_pos).until_cast();
    assert!(
        sg.view(alch).ability_charge_restore_remaining(Ab::SHRAPNEL)
            < sg.unit_view(dg)
                .ability_charge_restore_remaining(Ab::SHRAPNEL)
    );
    assert!(!sg.unit_view(dg).ability(Ab::BRISTLEBACK).passive);
    sg.unit(dg)
        .try_use_item_on("item_ultimate_scepter", alch)
        .expect_any_rejected();
    sg.hero(alch)
        .try_use_item_on("item_ultimate_scepter", dg)
        .expect_any_rejected();
    assert!(!sg.player(alch).has_scepter_blessing());
}

#[test]
fn tempest_double_death_hands_off_active_field_flux_and_in_flight_spark_wraith() {
    let (mut s, arc, foe) = arc_duel(4, 4, 4, 3);
    let rpos = map_of(DOTA_ID).rune_spots[0].at;
    s.hero(arc).at(rpos).hold();
    s.hero(foe).at(east(rpos, 450)).item(ItemId::HEART).hold();
    let d = summon_double(&mut s, arc);
    s.unit(d).at(east(rpos, 100)).hold();

    s.hero(arc).cast_on(Ab::MAGNETIC_FIELD, rpos).until_cast();
    s.unit(d).cast_on(Ab::MAGNETIC_FIELD, rpos).until_cast();
    s.unit(d)
        .cast_on(Ab::SPARK_WRAITH, east(rpos, 200))
        .until_cast();
    s.hero(arc).cast_on(Ab::FLUX, foe).until_cast();
    s.advance(1.s());
    s.unit(d).cast_on(Ab::FLUX, foe).until_cast();

    s.wait_until(2.5.s(), "Double Spark Wraith launches", |s| {
        !s.view_of(arc).projectiles.is_empty()
    });
    s.kill_unit(d);
    s.wait_gone(d);

    // Surviving in-flight Spark Wraith still hits; overlapping fields share 1 buff; handed Flux burns on.
    s.wait_effect(foe, Ef::SPARK_WRAITH_SLOW);
    assert_eq!(
        s.view(arc)
            .effects
            .iter()
            .filter(|e| e.id == Ef::MAGNETIC_FIELD_BUFF)
            .count(),
        1
    );
    s.spawn_rune(RuneKind::Haste, rpos);
    s.wait_effect(arc, Ef::RUNE_HASTE);
    s.hero(arc)
        .refresh_hero(true, true)
        .cast_on(Ab::FLUX, foe)
        .until_cast();
    assert!(!ab_hits_over(&mut s, arc, foe, Ab::FLUX, 0.6.s()).is_empty());
}

#[test]
fn urn_of_shadows_on_tempest_double_does_not_gain_charges_from_enemy_death() {
    let (mut s, [arc, axe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(18)
            .max_abilities()
            .item(ItemId::URN_OF_SHADOWS)
            .refresh(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .passive()
    .build();
    let d = summon_double(&mut s, arc);
    s.unit(d).at(east(ARENA_EAST, -100)).hold();
    s.hero(arc).at(arena_east(-2500)).hold();
    s.advance(100.ms());
    s.hero(arc).destroy(axe);
    s.advance(100.ms());
    assert_eq!(
        s.unit_view(d)
            .item(ItemId::URN_OF_SHADOWS)
            .charges
            .unwrap_or(0),
        0
    );
}

#[test]
fn arc_warden_tempest_double_inherits_main_hero_bkb_duration_tier() {
    let (mut s, [aw, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(15)
            .max_abilities()
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    // Burn main hero's BKB 3 times (9s -> 8s -> 7s floor in 7.42a).
    for _ in 0..3 {
        s.hero(aw)
            .use_item("item_black_king_bar")
            .until_cast()
            .refresh();
    }
    let d = summon_double(&mut s, aw);
    s.unit(d).use_item("item_black_king_bar").until_cast();
    let bkb_id = s
        .unit_view(d)
        .effect_from(Inflictor::Item(item("item_black_king_bar")))
        .unwrap()
        .id;
    assert_eq!(s.unit_view(d).effect_duration(bkb_id), Some(7.s()));
}

/// Dota 7.42a: leveling a newly spawned Tempest Double up to its caster's level grants the
/// automatic `special_bonus_attributes` ranks on empty levels (`15, 16, 17` -> 3 ranks = `+6` all
/// stats at level 18).
/// Main Lv18 Arc Warden (0 attribute bonus):
/// - `max_hp = 200 + 20 * floor(20 + 17 * 2.2) = 1340`
/// - `max_mana = 75 + 12 * floor(24 + 17 * 2.6) = 891`
///
/// Tempest Double (+6 STR, +6 INT):
/// - `max_hp = 1340 + 6 * 20 = 1460`
/// - `max_mana = 891 + 6 * 12 = 963`
#[test]
fn tempest_double_gains_free_attributes_at_level_eighteen() {
    let (mut s, [arc, _]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN)
            .level(18)
            .learn(Ab::TEMPEST_DOUBLE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.observe(arc).max_hp.assert_eq(1340);
    s.observe(arc).max_mana.assert_eq(891);
    s.hero(arc)
        .cast_on(Ab::TEMPEST_DOUBLE, arena_east(100))
        .until_cast();
    let double = s.summoned(arc, Ab::TEMPEST_DOUBLE, "npc_dota_hero_arc_warden", 0);
    s.observe(double).max_hp.assert_eq(1460);
    s.observe(double).max_mana.assert_eq(963);
    s.observe(double).hp.assert_eq(1340);
    s.observe(double).mana.assert_eq(891);
}
