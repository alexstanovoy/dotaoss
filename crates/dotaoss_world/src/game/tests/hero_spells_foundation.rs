//! Unit and simulation tests for the Hero Foundation (Part 2: Reusable `dotaoss_server` Spell
//! Primitives, Cast Validation, Spatial Queries, `TrackingPayload::SpellHit`, `GroundZone`,
//! `GroundWave`, Generalized `Chain`, `TimedSummon`, and Compact Hook Registration).

use dotaoss_core::{ModFlags, ModifierKind, StatDelta, percent_to_bp, rules};
use dotaoss_proto::{
    AbilityId, Angle, Cheat, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, Period,
    SlotId, Target, Team, Vec2,
};

use super::support::{HeroTestFixture, give_item, push_attack_hit, spawn_creep, stats_of};
use crate::engine::{Fnv, StateHash};
use crate::game::{
    AbilityHooks, CastCx, Chain, ChainLife, CooldownAdjust, GroundWave, GroundZone, INERT,
    MAX_GROUND_WAVES, MAX_GROUND_ZONES, Modifier, UnitCast, WavePayload, WaveShape, WaveSpell,
    World, build_ability_hooks, hook_rows, wire_id,
};

/// Amounts of every blow `victim` took over `ticks`, in the order they landed.
fn damage_over(victim: crate::game::Entity, f: &mut HeroTestFixture, ticks: u32) -> Vec<i32> {
    let mut taken = Vec::new();
    for _ in 0..ticks {
        for event in f.world.advance_trusted(&[]) {
            if let dotaoss_proto::EventKind::Damaged { target, amount, .. } = event.kind()
                && target == wire_id(victim)
            {
                taken.push(amount);
            }
        }
    }
    taken
}

#[test]
fn validate_unit_cast_checks_fog_range_team_invulnerable_and_reflect_bypass() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 400);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1]);
    let ab = AbilityId::STORM_BOLT; // Range 600, enemy heroes & basic units

    // 1. Valid enemy target in range & vision returns Some(UnitCast).
    let valid = f
        .world
        .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), None, false);
    assert_eq!(
        valid,
        Some(UnitCast {
            target: f.foe,
            from: f.pos(f.hero),
            to: f.pos(f.foe),
            side: Team::Radiant,
        })
    );

    // 2. Non-unit target (`Target::Pos` / `Target::None`) is rejected.
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Pos(f.pos(f.foe)), None, false)
            .is_none()
    );
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::None, None, false)
            .is_none()
    );

    // 3. Allied target is rejected for enemy-only ability.
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (200, 0));
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(ally)), None, false)
            .is_none()
    );

    // 4. Invulnerable target is rejected when `allow_invulnerable == false`, allowed when `true`.
    let invuln_mod = ModifierKind::state(EffectId::FOUNTAIN_INVULNERABLE, ModFlags::INVULNERABLE);
    f.world.put_modifier(
        f.foe,
        Modifier::from_delta(invuln_mod, None, None, Some(60)),
    );
    f.world.refresh_stats();
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), None, false)
            .is_none()
    );
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), None, true)
            .is_some()
    );
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |m| {
            m.kind == invuln_mod.kind
        });
    f.world.refresh_stats();

    // 5. Out-of-range target is rejected, and `range_override` can widen or tighten the reach.
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), Some(50), false)
            .is_none()
    );
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos = f.mid + Vec2::from_ints(2000, 0);
    }
    f.world.refresh_sight();
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), None, false)
            .is_none()
    );
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), Some(2200), false)
            .is_some()
    );

    // 6. Fog-of-war rejection when `all_vision == false` and target is unseen, and reflection
    //    bypass (`cast_tracking.reflecting == true`) ignoring both fog and cast range.
    f.world.all_vision = false;
    f.world.refresh_sight();
    assert!(!f.world.can_see_of(f.hero, f.foe));
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), Some(2500), false)
            .is_none()
    );
    f.world.cast_tracking.reflecting = true;
    assert!(
        f.world
            .validate_unit_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), None, false)
            .is_some(),
        "Lotus reflection must bypass both fog-of-war and range checks"
    );
    f.world.cast_tracking.reflecting = false;
}

#[test]
fn validate_point_cast_resolves_point_and_unit_validates_reach_and_clamps_to_map() {
    let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 400);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1]);
    let ab = AbilityId::CRYSTAL_NOVA; // Cast range 700

    // 1. Point target within range succeeds.
    let target_pt = f.mid + Vec2::from_ints(500, 100);
    let res = f
        .world
        .validate_point_cast(f.hero, ab, Target::Pos(target_pt), None);
    assert_eq!(res, Some((f.mid, target_pt, Team::Radiant)));

    // 2. Point target beyond range (700) is rejected.
    let far_pt = f.mid + Vec2::from_ints(900, 0);
    assert!(
        f.world
            .validate_point_cast(f.hero, ab, Target::Pos(far_pt), None)
            .is_none()
    );
    assert!(
        f.world
            .validate_point_cast(f.hero, ab, Target::Pos(far_pt), Some(1000))
            .is_some()
    );

    // 3. Unit target resolves to the unit's position.
    let unit_res = f
        .world
        .validate_point_cast(f.hero, ab, Target::Unit(wire_id(f.foe)), None);
    assert_eq!(unit_res, Some((f.mid, f.pos(f.foe), Team::Radiant)));

    // 4. Out-of-bounds coordinates are clamped to map boundaries.
    if let Some(t) = f.world.transform.get_mut(f.hero) {
        t.pos = Vec2::from_ints(200, 200);
    }
    let out_of_map = Vec2::from_ints(-500, -500);
    let (_, clamped, _) = f
        .world
        .validate_point_cast(f.hero, ab, Target::Pos(out_of_map), Some(1000))
        .expect("clamped point cast within range");
    assert_eq!(clamped, dotaoss_core::clamp_to_map(out_of_map));
}

#[test]
fn radius_query_respects_bkb_invulnerability_aoe_and_slot_order() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 200);
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(300, 0));
    let c2 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(450, 0));
    let _ally = spawn_creep(&mut f.world, Team::Radiant, f.mid + Vec2::from_ints(150, 0));
    f.world.refresh_stats();

    // 1. `enemy_area_targets`: returns entities in ascending Entity index order.
    let enemies = f
        .world
        .enemy_area_targets(f.hero, f.mid, crate::game::Radius::aoe(350), false);
    assert_eq!(&*enemies, &[f.foe, c1]);
    assert!(enemies.windows(2).all(|w| w[0].index() < w[1].index()));

    // AoE bonus widens the radius so `c2` at 450u is reached by 380u + 80u AoE bonus.
    f.world.stats.get_mut(f.hero).expect("stats").aoe_bonus = 80;
    let widened_enemies =
        f.world
            .enemy_area_targets(f.hero, f.mid, crate::game::Radius::aoe(380), false);
    assert_eq!(&*widened_enemies, &[f.foe, c1, c2]);
    f.world.stats.get_mut(f.hero).expect("stats").aoe_bonus = 0;

    // BKB (`SpellImmunity`) on `c1`: still included in area spell queries (7.33+/7.42a Debuff
    // Immunity lets magical damage and dormant debuffs reach BKB'd units).
    f.world.put_modifier(
        c1,
        Modifier::new(ModifierKind::SpellImmunity, Some(c1), None, Some(100)),
    );
    f.world.refresh_stats();
    assert_eq!(
        &*f.world
            .enemy_area_targets(f.hero, f.mid, crate::game::Radius::aoe(500), false),
        &[f.foe, c1, c2]
    );
    assert_eq!(
        &*f.world
            .enemy_area_targets(f.hero, f.mid, crate::game::Radius::aoe(500), true),
        &[f.foe, c1, c2]
    );

    // Invulnerable unit (`c2`) is always excluded even when `pierces_bkb == true`.
    let invuln_mod = ModifierKind::state(EffectId::FOUNTAIN_INVULNERABLE, ModFlags::INVULNERABLE);
    f.world.put_modifier(
        c2,
        Modifier::from_delta(invuln_mod, Some(c2), None, Some(100)),
    );
    f.world.refresh_stats();
    assert_eq!(
        &*f.world
            .enemy_area_targets(f.hero, f.mid, crate::game::Radius::aoe(500), true),
        &[f.foe, c1]
    );
}

#[test]
fn allies_cone_and_line_queries_keep_their_targeting_rules() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 200);
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(300, 0));
    let c2 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(450, 0));
    let ally1 = spawn_creep(&mut f.world, Team::Radiant, f.mid + Vec2::from_ints(150, 0));
    f.world.put_modifier(
        c1,
        Modifier::new(ModifierKind::SpellImmunity, Some(c1), None, Some(100)),
    );
    f.world.refresh_stats();

    // 2. `allies_in_radius`: respects `include_self` and excludes allied couriers.
    let courier = f.world.spawn_courier(
        Team::Radiant,
        f.mid + Vec2::from_ints(120, 0),
        SlotId::new(0).unwrap(),
        Default::default(),
    );
    let enemy_courier = f.world.spawn_courier(
        Team::Dire,
        f.mid + Vec2::from_ints(140, 0),
        SlotId::new(5).unwrap(),
        Default::default(),
    );
    let ally2 = spawn_creep(&mut f.world, Team::Radiant, f.mid + Vec2::from_ints(180, 0));
    f.world.refresh_stats();
    assert_eq!(
        f.world.allies_in_radius(f.hero, f.mid, 300, true),
        vec![f.hero, ally1, ally2]
    );
    assert_eq!(
        f.world.allies_in_radius(f.hero, f.mid, 300, false),
        vec![ally1, ally2]
    );

    // `allies_and_couriers_in_radius`: includes living, non-invulnerable allied couriers in
    // entity order (both before and after `lay_bodies`) and excludes enemy or invulnerable ones.
    assert_eq!(
        f.world
            .allies_and_couriers_in_radius(f.hero, f.mid, 300, true),
        vec![f.hero, ally1, courier, ally2]
    );
    f.world.lay_bodies();
    assert_eq!(
        f.world
            .allies_and_couriers_in_radius(f.hero, f.mid, 300, false),
        vec![ally1, courier, ally2]
    );
    assert!(
        !f.world
            .allies_and_couriers_in_radius(f.hero, f.mid, 300, true)
            .contains(&enemy_courier)
    );
    f.world.put_modifier(
        courier,
        Modifier::new(ModifierKind::Shielded, Some(courier), None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(
        f.world
            .allies_and_couriers_in_radius(f.hero, f.mid, 300, true),
        vec![f.hero, ally1, ally2]
    );

    // 3. `enemies_in_cone`: narrow at start (radius 80), wide at end (radius 300) over length 600.
    // Place an enemy off-axis near start (x=+100, y=+200 -> outside start width) and one off-axis
    // near end (x=+550, y=+220 -> inside end width), plus one behind origin (x=-150, y=0).
    let near_off = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(100, 200));
    let far_off = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(550, 220));
    let behind = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(-150, 0));
    f.world.refresh_stats();

    let cone_hits =
        f.world
            .enemies_in_cone(f.hero, f.mid, Vec2::from_ints(1, 0), 600, 80, 300, false);
    assert!(cone_hits.contains(&f.foe));
    assert!(cone_hits.contains(&c2));
    assert!(cone_hits.contains(&far_off));
    assert!(
        !cone_hits.contains(&near_off),
        "near off-axis enemy must miss narrow cone start"
    );
    assert!(
        !cone_hits.contains(&behind),
        "enemy behind cone origin must not be hit"
    );
    assert!(
        cone_hits.contains(&c1),
        "BKB enemy c1 must remain reachable in cone spell queries for damage/dormant debuffs"
    );
    assert!(
        f.world
            .enemies_in_cone(f.hero, f.mid, Vec2::from_ints(1, 0), 600, 80, 300, true)
            .contains(&c1)
    );

    // 4. `enemies_in_line`: segment from `mid` to `mid + (600, 0)` with width 100.
    let line_hits =
        f.world
            .enemies_in_line(f.hero, f.mid, f.mid + Vec2::from_ints(600, 0), 100, false);
    assert_eq!(line_hits, vec![f.foe, c1, c2]);
    let line_piercing =
        f.world
            .enemies_in_line(f.hero, f.mid, f.mid + Vec2::from_ints(600, 0), 100, true);
    assert_eq!(line_piercing, vec![f.foe, c1, c2]);
}

/// Throws a missile of 1000 speed at a foe 300 off and tells the ticks it takes to strike.
fn ticks_to_strike(f: &mut HeroTestFixture) -> u32 {
    f.world.spawn_spell_projectile(
        f.hero,
        f.foe,
        AbilityId::STORM_BOLT,
        1000,
        true,
        200,
        DamageKind::Pure,
        0,
        None,
        0,
        0,
        false,
        true,
    );
    (1..=20)
        .find(|_| !damage_over(f.foe, f, 1).is_empty())
        .expect("the missile strikes")
}

/// Two heroes 300 apart who do not move, in a match that has not had a tick.
fn stunned_pair() -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 300);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Stunned, None, None, Some(1000)),
        );
    }
    f.world.refresh_stats();
    f
}

#[test]
fn missile_flies_from_the_tick_it_is_launched_in_and_strikes_the_edge_of_its_target() {
    let mut f = stunned_pair();
    f.step(1);

    // 276 to the hull at 33.3 a tick: the ninth step strikes, and the first is the launch's own.
    assert_eq!(ticks_to_strike(&mut f), 8);

    // Launched ahead of its tick's walk, it has that tick's flight before it instead.
    *f.world.bodies = crate::game::BodyIndex::empty();
    assert_eq!(ticks_to_strike(&mut f), 9);
}

#[test]
fn missile_launched_before_the_first_walk_of_a_match_takes_no_step_of_its_own() {
    let mut f = stunned_pair();
    assert_eq!(f.world.tick, 0);
    assert_eq!(ticks_to_strike(&mut f), 9);
}

#[test]
fn tracking_payload_spell_hit_single_target_aoe_stun_modifiers_linkens_lotus_and_bkb() {
    let mut f = HeroTestFixture::new(HeroId::SVEN, 400);
    // Disarm both heroes so auto-attacks do not alter HP during projectile flight.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.refresh_stats();

    // 1. Single-target SpellHit with Magical damage, stun, and StatMod slow.
    let slow_mod = ModifierKind::stat_mod(
        EffectId::CRYSTAL_NOVA,
        StatDelta {
            move_speed_bp: percent_to_bp(-30),
            ..StatDelta::ZERO
        },
        ModFlags::NONE,
    );
    let base_ms = stats_of(&f.world, f.foe).move_speed;
    f.world.spawn_spell_projectile(
        f.hero,
        f.foe,
        AbilityId::STORM_BOLT,
        1200,
        true,
        200,
        DamageKind::Pure,
        60,
        Some(slow_mod),
        90,
        0,
        false,
        true,
    );
    assert_eq!(
        damage_over(f.foe, &mut f, 15),
        [200],
        "foe must take 200 Pure damage from SpellHit"
    );
    assert!(f.world.held(f.foe), "foe must be stunned by SpellHit");
    assert_eq!(base_ms, Fixed::from_int(280));
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_int(196),
        "foe must have the 30% StatMod move slow applied"
    );

    // Clear debuffs before next sub-test (keeping Disarmed).
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |m| {
            m.kind != ModifierKind::Disarmed
        });
    f.world.fill_pools(f.foe);

    // 2. AoE splash (`aoe_radius = 250`) + `ModifierKind::Periodic` attachment.
    let foe_pos = f.pos(f.foe);
    let nearby_creep = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(120, 0));
    let dot_mod = ModifierKind::periodic(
        EffectId::FIREBALL_BURN,
        Period::of_ticks::<15>(),
        40,
        DamageKind::Pure,
        false,
        true,
        0,
        dotaoss_core::PeriodicStats::ZERO,
        ModFlags::NONE,
    );
    f.world.spawn_spell_projectile(
        f.hero,
        f.foe,
        AbilityId::STORM_BOLT,
        1200,
        true,
        100,
        DamageKind::Pure,
        0,
        Some(dot_mod),
        30,
        250,
        false,
        true,
    );
    // 11 ticks to impact at 400u / (1200/30 = 40u/tick), plus 31 ticks for two 15-tick DoT beats.
    let mut foe_blows = Vec::new();
    let mut creep_blows = Vec::new();
    for _ in 0..43 {
        for event in f.world.advance_trusted(&[]) {
            if let dotaoss_proto::EventKind::Damaged { target, amount, .. } = event.kind() {
                if target == wire_id(f.foe) {
                    foe_blows.push(amount);
                }
                if target == wire_id(nearby_creep) {
                    creep_blows.push(amount);
                }
            }
        }
    }
    assert_eq!(
        foe_blows,
        [100, 40, 40],
        "foe must take 100 impact + 2x40 Periodic Pure DoT damage"
    );
    assert_eq!(
        creep_blows,
        [100, 40, 40],
        "nearby creep in AoE radius must take 100 splash + 2x40 Periodic Pure DoT damage"
    );
    f.world.despawn(nearby_creep);
    f.world.fill_pools(f.foe);

    // 3. Linken's / Spell Block absorbs `blockable: true` SpellHit (and `resolve_unit_spell_target`).
    give_spell_block(&mut f.world, f.foe);
    assert!(
        !f.world
            .resolve_unit_spell_target(f.hero, f.foe, AbilityId::STORM_BOLT, false),
        "resolve_unit_spell_target must return false when Spell Block absorbs the cast"
    );
    // Re-ready Spell Block for projectile impact test.
    if let Some(book) = f.world.abilities.get_mut(f.foe) {
        for s in &mut book.slots {
            s.cooldown = 0;
        }
    }
    let foe_hp_linkens = f.hp(f.foe);
    f.world.spawn_spell_projectile(
        f.hero,
        f.foe,
        AbilityId::STORM_BOLT,
        1200,
        true,
        250,
        DamageKind::Pure,
        60,
        None,
        0,
        0,
        false,
        true,
    );
    f.step(15);
    assert_eq!(
        f.hp(f.foe).to_int(),
        foe_hp_linkens.to_int(),
        "Spell Block must completely absorb blockable SpellHit on impact"
    );
    assert!(!f.world.held(f.foe));

    // 4. Lotus Orb (`EchoShell`) reflects `blockable: true` SpellHit back at `f.hero`!
    if let Some(book) = f.world.abilities.get_mut(f.foe) {
        book.slots
            .retain(|s| s.id != dotaoss_core::NeutralAbility::SpellBlock.id());
    }
    give_item(&mut f.world, f.foe, SlotId::of::<1>(), ItemId::LOTUS_ORB);
    f.use_item(1, 0, Target::Unit(wire_id(f.foe)));
    f.step(1);
    assert!(f.world.has_echo_shell(f.foe));

    f.world.spawn_spell_projectile(
        f.hero,
        f.foe,
        AbilityId::STORM_BOLT,
        1200,
        true,
        150,
        DamageKind::Pure,
        45,
        None,
        0,
        0,
        false,
        true,
    );
    let mut foe_blows = Vec::new();
    let mut hero_blows = Vec::new();
    for _ in 0..30 {
        for event in f.world.advance_trusted(&[]) {
            if let dotaoss_proto::EventKind::Damaged { target, amount, .. } = event.kind() {
                if target == wire_id(f.foe) {
                    foe_blows.push(amount);
                }
                if target == wire_id(f.hero) {
                    hero_blows.push(amount);
                }
            }
        }
    }
    assert_eq!(
        foe_blows,
        [150],
        "Lotus Orb does not block the incoming SpellHit on foe"
    );
    assert_eq!(
        hero_blows,
        [150],
        "Lotus Orb must reflect SpellHit back onto the caster"
    );
    assert!(
        f.world.held(f.foe) && f.world.held(f.hero),
        "both target and caster must be stunned"
    );

    // 5. BKB (`SpellImmunity`): blocks `pierces_bkb: false` SpellHit, allows `pierces_bkb: true`.
    f.world
        .remove_modifiers_where(f.hero, crate::game::RemovalReason::Replaced, |m| {
            m.kind != ModifierKind::Disarmed
        });
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |m| {
            m.kind != ModifierKind::Disarmed
        });
    f.world.fill_pools(f.foe);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();

    f.world.spawn_spell_projectile(
        f.hero,
        f.foe,
        AbilityId::STORM_BOLT,
        1200,
        true,
        200,
        DamageKind::Pure,
        60,
        None,
        0,
        0,
        false,
        false,
    );
    assert_eq!(
        damage_over(f.foe, &mut f, 15),
        Vec::<i32>::new(),
        "non-piercing SpellHit must not damage a BKB target"
    );
    assert!(
        !f.world.held(f.foe),
        "non-piercing SpellHit must not stun a BKB target"
    );

    f.world.spawn_spell_projectile(
        f.hero,
        f.foe,
        AbilityId::DISMEMBER, // Pierces::Yes ability
        1200,
        true,
        200,
        DamageKind::Pure,
        60,
        None,
        0,
        0,
        true,
        false,
    );
    assert_eq!(
        damage_over(f.foe, &mut f, 15),
        [200],
        "pierces_bkb SpellHit must deal Pure damage through BKB"
    );
    assert!(
        f.world.held(f.foe),
        "pierces_bkb SpellHit from Pierces::Yes ability must stun through BKB"
    );
}

#[test]
fn ground_zone_periodic_damage_ally_heal_modifiers_vision_pool_cap_and_reset_hero_cleanup() {
    let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 300);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.refresh_stats();

    let foe_pos = f.pos(f.foe);
    assert_ground_zone_damage_modifiers_and_vision(&mut f);
    assert_ground_zone_heals(&mut f, foe_pos);
    assert_ground_zone_fifo_and_reset(&mut f);
}

fn assert_ground_zone_heals(f: &mut HeroTestFixture, foe_pos: Vec2) {
    // 2. Ally-healing GroundZone (`is_heal: true`, `affect_allies: true`).
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos = foe_pos;
    }
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(100);
    let low_hp = f.hp(f.hero);
    f.world.spawn_ground_zone(GroundZone {
        period: Some(Period::of_ticks::<10>()),
        next_tick_in: 10,
        damage: 50,
        is_heal: true,
        affect_allies: true,
        heroes_only: true,
        ..GroundZone::new(
            f.hero,
            Team::Radiant,
            AbilityId::VOODOO_RESTORATION,
            f.mid,
            300,
            30,
        )
    });
    let regeneration = f.world.stats.get(f.hero).expect("settled").hp_regen * Fixed::from_int(30);
    f.step(30);
    assert_eq!(
        f.hp(f.hero),
        low_hp + Fixed::from_int(150) + regeneration,
        "Ally-healing GroundZone must heal 3 pulses of 50 HP"
    );
}

fn assert_ground_zone_damage_modifiers_and_vision(f: &mut HeroTestFixture) {
    // Verify empty `ground_zones` contributes zero bytes to world hash.
    let empty_hash = f.world.hash();

    // 1. Enemy-damaging GroundZone with modifier application and ground vision.
    f.world.all_vision = false;
    // Move foe outside hero's vision (day vision 1800) to (12000, 9000) to test zone ground vision.
    let far_spot = Vec2::from_ints(12000, 9000);
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos = far_spot;
    }
    f.world.refresh_sight();
    assert!(!f.world.can_see(Team::Radiant, f.foe));

    let slow = ModifierKind::stat_mod(
        EffectId::CRYSTAL_NOVA,
        StatDelta {
            move_speed_bp: percent_to_bp(-25),
            ..StatDelta::ZERO
        },
        ModFlags::NONE,
    );
    f.world.spawn_ground_zone(GroundZone {
        period: Some(Period::of_ticks::<15>()),
        next_tick_in: 15,
        damage: 60,
        damage_kind: DamageKind::Pure,
        affect_enemies: true,
        modifier: Some(slow),
        modifier_ticks: 30,
        vision_radius: 350,
        ..GroundZone::new(
            f.hero,
            Team::Radiant,
            AbilityId::CRYSTAL_NOVA,
            far_spot,
            300,
            45,
        )
    });
    assert_ne!(f.world.hash(), empty_hash);

    let mut blows = damage_over(f.foe, f, 1);
    assert!(
        f.world.can_see(Team::Radiant, f.foe) && f.world.can_see_point(Team::Radiant, far_spot),
        "GroundZone with vision_radius > 0 must grant ground vision to its team"
    );

    // Step through remaining 44 ticks (total 45 ticks -> 3 pulses at ticks 15, 30, 45 = 180 Pure damage).
    blows.extend(damage_over(f.foe, f, 44));
    assert!(
        f.world.owned_effects.records.ground_zones.is_empty(),
        "GroundZone must expire when remaining_ticks reaches 0"
    );
    assert_eq!(
        blows,
        [60, 60, 60],
        "foe must take 3 pulses of 60 Pure damage from GroundZone"
    );
    assert!(f.has_effect(f.foe, EffectId::CRYSTAL_NOVA));
}

fn assert_ground_zone_fifo_and_reset(f: &mut HeroTestFixture) {
    // 3. Pool cap `MAX_GROUND_ZONES = 128` FIFO eviction and `ResetHero` cleanup.
    for i in 0..(MAX_GROUND_ZONES + 5) {
        f.world.spawn_ground_zone(GroundZone {
            period: Some(Period::SECOND),
            next_tick_in: 30,
            damage: 10,
            affect_enemies: true,
            ..GroundZone::new(
                f.hero,
                Team::Radiant,
                AbilityId::CRYSTAL_NOVA,
                Vec2::from_ints(i as i32, 0),
                100,
                100,
            )
        });
    }
    assert_eq!(
        f.world.owned_effects.records.ground_zones.len(),
        MAX_GROUND_ZONES
    );
    assert_eq!(
        f.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .next()
            .unwrap()
            .center,
        Vec2::from_ints(5, 0),
        "FIFO eviction must drop the oldest 5 zones"
    );

    f.world.cheats = true;
    f.cheat(0, Cheat::ResetHero);
    assert!(
        f.world.owned_effects.records.ground_zones.is_empty(),
        "ResetHero must clean up all GroundZones owned by the hero"
    );
}

#[test]
fn ground_wave_expanding_cone_single_hit_dedup_stun_modifier_and_reset_hero_cleanup() {
    let mut f = HeroTestFixture::new(HeroId::QUEEN_OF_PAIN, 250);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );

    // Enemy near start but off-axis (x=+100, y=+200 -> misses start_radius=80).
    let near_miss = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(100, 200));
    // Enemy near end and off-axis (x=+550, y=+200 -> hit by end_radius=300).
    let far_hit = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(550, 200));
    f.world.refresh_stats();

    let foe_hp0 = f.hp(f.foe);
    let near_hp0 = f.hp(near_miss);
    let far_hp0 = f.hp(far_hit);
    let debuff = ModifierKind::stat_mod(
        EffectId::CRYSTAL_NOVA,
        StatDelta {
            move_speed_bp: percent_to_bp(-20),
            ..StatDelta::ZERO
        },
        ModFlags::STUNNED,
    );
    let spell = WaveSpell {
        damage_kind: DamageKind::Pure,
        modifier: Some((debuff, 60)),
        ..WaveSpell::magical(AbilityId::CRYPT_SWARM, 120)
    };
    f.world.spawn_ground_wave(
        Angle::default(),
        Team::Radiant,
        GroundWave::new(
            f.hero,
            f.mid,
            (1000, 0),
            600,
            1800,
            WaveShape::ExpandingCone {
                start_radius: 80,
                end_radius: 300,
            },
            WavePayload::Spell(spell),
        ),
    );

    let foe = f.foe;
    assert_ground_wave_contacts(
        &mut f,
        [(foe, foe_hp0), (near_miss, near_hp0), (far_hit, far_hp0)],
    );
    assert_ground_wave_cap_and_reset(&mut f);
}

fn assert_ground_wave_contacts(
    f: &mut HeroTestFixture,
    targets: [(crate::game::Entity, Fixed); 3],
) {
    let [(_, _), (near_miss, near_hp0), (far_hit, far_hp0)] = targets;
    // Wave travels 600u at 60u/tick = 10 ticks, overlapping each enemy across multiple ticks.
    let foe_blows = damage_over(f.foe, f, 12);
    assert!(
        f.world.ground_wave.is_empty(),
        "GroundWave must finish once it travels its full distance"
    );
    assert_eq!(
        f.hp(far_hit).to_int(),
        far_hp0.to_int() - 120,
        "far off-axis enemy in wide cone end must be hit exactly once (single-hit dedup)"
    );
    assert_eq!(foe_blows, [120], "on-axis foe must be hit once");
    assert!(f.world.held(f.foe) && f.has_effect(f.foe, EffectId::CRYSTAL_NOVA));
    assert_eq!(
        f.hp(near_miss).to_int(),
        near_hp0.to_int(),
        "near off-axis enemy outside start_radius must not be hit"
    );
}

fn assert_ground_wave_cap_and_reset(f: &mut HeroTestFixture) {
    // Pool cap `MAX_GROUND_WAVES = 128` and `ResetHero` cleanup.
    for _ in 0..(MAX_GROUND_WAVES + 3) {
        f.world.spawn_ground_wave(
            Angle::default(),
            Team::Radiant,
            GroundWave::new(
                f.hero,
                f.mid,
                (1000, 0),
                300,
                900,
                WaveShape::ExpandingCone {
                    start_radius: 100,
                    end_radius: 100,
                },
                WavePayload::Spell(WaveSpell::magical(AbilityId::CRYPT_SWARM, 50)),
            ),
        );
    }
    assert_eq!(f.world.ground_wave.iter().count(), MAX_GROUND_WAVES);

    f.world.cheats = true;
    f.cheat(0, Cheat::ResetHero);
    assert!(
        f.world.ground_wave.is_empty(),
        "ResetHero must clean up all active GroundWaves owned by the hero"
    );
}

#[test]
fn spawn_chain_cast_bounce_ordering_damage_decay_and_source_death_lifecycle() {
    let mut f = HeroTestFixture::new(HeroId::RAZOR, 200);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(350, 0));
    let c2 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(500, 0));
    f.world.refresh_stats();

    // 1. Verify default Chain StateHash matches legacy encoding (no extension tag when Magical and Primary).
    let default_chain = Chain {
        source: f.hero,
        inflictor: Inflictor::Ability(AbilityId::PLASMA_FIELD),
        at: f.mid,
        struck: vec![f.foe],
        leaps_left: 2,
        damage: 100,
        keep_pct: 80,
        radius: rules::units(500),
        delay: 6,
        wait: 6,
        life: ChainLife::Outlives,
        damage_kind: DamageKind::Magical,
        origin: crate::game::CastOrigin::Primary,
        static_field_pct: 100,
    };
    let mut fnv_default = Fnv::new();
    default_chain.state_hash(&mut fnv_default);
    let mut fnv_manual = Fnv::new();
    default_chain.source.state_hash(&mut fnv_manual);
    default_chain.inflictor.state_hash(&mut fnv_manual);
    default_chain.at.state_hash(&mut fnv_manual);
    default_chain.struck.state_hash(&mut fnv_manual);
    default_chain.leaps_left.state_hash(&mut fnv_manual);
    default_chain.damage.state_hash(&mut fnv_manual);
    default_chain.keep_pct.state_hash(&mut fnv_manual);
    default_chain.radius.state_hash(&mut fnv_manual);
    default_chain.delay.state_hash(&mut fnv_manual);
    default_chain.wait.state_hash(&mut fnv_manual);
    default_chain.life.state_hash(&mut fnv_manual);
    assert_eq!(
        fnv_default.done(),
        fnv_manual.done(),
        "Default Chain StateHash must be bit-for-bit identical to legacy Chain hash"
    );

    // 2. Bounce ordering (foe -> c1 -> c2) and damage decay (100 -> 80 -> 64 Pure damage).
    let foe_hp0 = f.hp(f.foe);
    let c1_hp0 = f.hp(c1);
    let c2_hp0 = f.hp(c2);
    assert!(f.world.spawn_chain_cast(
        f.hero,
        AbilityId::PLASMA_FIELD,
        f.foe,
        100,
        DamageKind::Pure,
        80,
        2,
        300,
        4,
        ChainLife::Outlives,
    ));
    f.step(1);
    assert_eq!(f.hp(f.foe).to_int(), foe_hp0.to_int() - 100);
    assert_eq!(f.hp(c1).to_int(), c1_hp0.to_int());
    f.step(4);
    assert_eq!(f.hp(c1).to_int(), c1_hp0.to_int() - 80);
    assert_eq!(f.hp(c2).to_int(), c2_hp0.to_int());
    f.step(4);
    assert_eq!(f.hp(c2).to_int(), c2_hp0.to_int() - 64);

    // 3. `ChainLife::EndsWithSource` stops bouncing if caster dies before next bounce.
    f.world.fill_pools(c1);
    let c1_hp1 = f.hp(c1);
    assert!(f.world.spawn_chain_cast(
        f.hero,
        AbilityId::PLASMA_FIELD,
        f.foe,
        100,
        DamageKind::Pure,
        100,
        2,
        300,
        6,
        ChainLife::EndsWithSource,
    ));
    f.world.kill_by_hp_removal(f.foe, f.hero);
    f.step(8);
    assert_eq!(
        f.hp(c1).to_int(),
        c1_hp1.to_int(),
        "ChainLife::EndsWithSource must cancel remaining leaps when source dies"
    );

    // 4. `ChainLife::Outlives` continues bouncing even after source dies.
    f.world.cheats = true;
    f.cheat(0, Cheat::Respawn);
    assert!(f.world.alive(f.hero));
    assert!(f.world.spawn_chain_cast(
        f.hero,
        AbilityId::PLASMA_FIELD,
        f.foe,
        100,
        DamageKind::Pure,
        100,
        1,
        300,
        6,
        ChainLife::Outlives,
    ));
    f.world.kill_by_hp_removal(f.foe, f.hero);
    f.step(8);
    assert_eq!(
        f.hp(c1).to_int(),
        c1_hp1.to_int() - 100,
        "ChainLife::Outlives must continue bouncing after source dies"
    );
}

#[test]
fn spawn_timed_summon_owner_cap_fifo_eviction_hit_count_health_timed_life_and_reset_hero() {
    let mut f = HeroTestFixture::new(HeroId::WITCH_DOCTOR, 400);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.refresh_stats();

    // 1. Owner cap FIFO eviction (`owner_cap = 2`).
    let s1 = f.world.spawn_timed_summon(
        f.hero,
        AbilityId::DEATH_WARD,
        &dotaoss_core::MELEE_CREEP,
        f.mid + Vec2::from_ints(100, 0),
        90,
        Some(3),
        2,
    );
    let s2 = f.world.spawn_timed_summon(
        f.hero,
        AbilityId::DEATH_WARD,
        &dotaoss_core::MELEE_CREEP,
        f.mid + Vec2::from_ints(150, 0),
        90,
        Some(3),
        2,
    );
    assert!(f.world.alive(s1) && f.world.alive(s2));

    let s3 = f.world.spawn_timed_summon(
        f.hero,
        AbilityId::DEATH_WARD,
        &dotaoss_core::MELEE_CREEP,
        f.mid + Vec2::from_ints(200, 0),
        90,
        Some(3),
        2,
    );
    assert!(
        !f.world.alive(s1) && !f.world.entities.contains(s1),
        "spawning 3rd summon with owner_cap=2 must FIFO-evict oldest summon s1"
    );
    assert!(f.world.alive(s2) && f.world.alive(s3));

    // 2. Fixed hit-count health (`fixed_hits: Some(3)`): ignores spell damage, takes 3 hero attacks.
    let s2_hp_full = f.hp(s2);
    assert_eq!(
        s2_hp_full,
        Fixed::from_int(3 * dotaoss_core::QUARTERS_A_PIP)
    );
    f.world.push_hit(
        Some(f.foe),
        s2,
        500,
        DamageKind::Magical,
        Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
    );
    f.step(1);
    assert_eq!(
        f.hp(s2),
        s2_hp_full,
        "hit-count summon must ignore non-attack spell damage"
    );

    // Deliver 3 hero attack hits (using Striker::MeleeHero).
    for remaining_hits in [2, 1, 0] {
        let mut hit = crate::game::Hit::spell_damage(
            Some(f.foe),
            dotaoss_core::Credit::World,
            s2,
            50,
            DamageKind::Physical,
        )
        .at_share(rules::NOMINAL_BP);
        hit.attack = true;
        hit.spell = false;
        hit.striker = Some(dotaoss_core::Striker::MeleeHero);
        f.world.hits.push_back(hit);
        f.step(1);
        if remaining_hits > 0 {
            assert!(f.world.alive(s2));
            assert_eq!(
                f.hp(s2),
                Fixed::from_int(remaining_hits * dotaoss_core::QUARTERS_A_PIP)
            );
        } else {
            assert!(!f.world.alive(s2), "summon must die on 3rd hero attack");
        }
    }
    let _ = push_attack_hit;

    // 3. `TimedLife` natural expiry on `s3` after remaining ticks elapse.
    f.step(90);
    assert!(
        !f.world.alive(s3) && f.world.timed_summons.is_empty(),
        "s3 must expire when TimedLife runs out and clear timed_summons"
    );

    // 4. `ResetHero` cleanup removes all active summons of the hero.
    let s4 = f.world.spawn_timed_summon(
        f.hero,
        AbilityId::DEATH_WARD,
        &dotaoss_core::MELEE_CREEP,
        f.mid + Vec2::from_ints(120, 0),
        300,
        None,
        2,
    );
    assert!(f.world.alive(s4));
    f.world.cheats = true;
    f.cheat(0, Cheat::ResetHero);
    assert!(
        !f.world.alive(s4) && f.world.timed_summons.is_empty(),
        "ResetHero must despawn all active timed summons of the reset hero"
    );
}

#[test]
fn compact_ability_hook_macros_and_passive_innate_default_inert() {
    let mut f = HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, 350);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1]);

    // 1. Verify macro- constructed hooks for targeted, self, adjust, and channeled abilities.
    let foe_pos = f.pos(f.foe);
    let hooks: &[(AbilityId, AbilityHooks)] = hook_rows! {
        AbilityId::CRYSTAL_NOVA => cast_crystal_nova;
        AbilityId::DARK_PACT => cast_dark_pact;
        AbilityId::CRYPT_SWARM => cast_crypt_swarm;
        AbilityId::FREEZING_FIELD => freezing_field_begins, on_during freezing_field_holds,
            on_cancel freezing_field_ends, on_complete freezing_field_ends;
    };
    let [
        (_, targeted_hook),
        (_, self_hook),
        (_, adjust_hook),
        (_, chan_hook),
    ] = hooks
    else {
        panic!("a hook for each row");
    };
    let cast = |world: &World, ability, target| CastCx::of(world, f.hero, ability, target);
    let nova = cast(&f.world, AbilityId::CRYSTAL_NOVA, Target::Pos(foe_pos));
    assert_eq!(
        (targeted_hook.on_cast)(&mut f.world, nova),
        Some(CooldownAdjust::None)
    );

    let dark_pact = cast(&f.world, AbilityId::DARK_PACT, Target::None);
    assert_eq!(
        (self_hook.on_cast)(&mut f.world, dark_pact),
        Some(CooldownAdjust::None)
    );

    let swarm = cast(&f.world, AbilityId::CRYPT_SWARM, Target::Pos(foe_pos));
    assert_eq!(
        (adjust_hook.on_cast)(&mut f.world, swarm),
        Some(CooldownAdjust::None)
    );

    f.world
        .abilities
        .get_mut(f.hero)
        .and_then(|book| {
            book.slots
                .iter_mut()
                .find(|slot| slot.id == AbilityId::FREEZING_FIELD)
        })
        .expect("Crystal Maiden carries Freezing Field")
        .level = 1;
    let field = cast(&f.world, AbilityId::FREEZING_FIELD, Target::None);
    assert_eq!(
        (chan_hook.on_cast)(&mut f.world, field),
        Some(CooldownAdjust::None)
    );
    assert!((chan_hook.on_during)(&mut f.world, f.hero, Target::None));
    (chan_hook.on_cancel)(&mut f.world, f.hero, Target::None);
    assert!(!f.world.has_freezing_field(f.hero));

    // 2. Verify `build_ability_hooks` succeeds when all passive, innate, and retired abilities
    //    are OMITTED from the input slice, defaulting them automatically to `INERT`.
    let mut active_only = Vec::new();
    for id_num in 0..(dotaoss_core::ABILITY_COUNT as u16) {
        let id = AbilityId(id_num);
        if dotaoss_core::NeutralAbility::of(id).is_some() {
            continue;
        }
        let def = &dotaoss_core::ABILITIES[usize::from(id_num)];
        if def.passive || def.innate || def.retired || def.delegates_hooks_to.is_some() {
            // Omit passive, innate, retired, and delegated abilities completely!
            continue;
        }
        active_only.push((
            id,
            *crate::game::ability_hooks(id).expect("active ability has hooks"),
        ));
    }
    let table = build_ability_hooks(&active_only);
    // Passive abilities (e.g. BRILLIANCE_AURA, GREAT_CLEAVE) and innates (e.g. FLESH_HEAP,
    // GLACIAL_GUARD) must default to INERT (`on_cast` returns `None`).
    for passive_id in [
        AbilityId::FLESH_HEAP,
        AbilityId::GREAT_CLEAVE,
        AbilityId::BRILLIANCE_AURA,
        AbilityId::GLACIAL_GUARD,
    ] {
        let hooks = &table[usize::from(passive_id.0)];
        let passive = cast(&f.world, passive_id, Target::None);
        assert_eq!(
            (hooks.on_cast)(&mut f.world, passive),
            (INERT.on_cast)(&mut f.world, passive)
        );
    }
}

#[test]
fn area_visits_current_bodies_in_slot_order_and_acquire_uses_seeker_sight() {
    use crate::game::{AreaQuery, Pierce, Prefer, Sight};

    let center = Vec2::from_ints(9000, 9000);
    let mut f = HeroTestFixture::new(HeroId::SVEN, 2_000);
    let visible = spawn_creep(&mut f.world, Team::Dire, center + Vec2::from_ints(100, 0));
    f.world.lay_bodies();

    // Movement between layouts can cross several buckets. A new body can also lack a hull.
    f.world.transform.get_mut(f.foe).unwrap().pos = center + Vec2::from_ints(45, 0);
    let late = spawn_creep(&mut f.world, Team::Dire, center + Vec2::from_ints(-100, 0));
    f.world.hull.remove(late);
    f.world.all_vision = false;
    f.world.visibility.remove(f.foe);
    f.world.visibility.remove(late);
    let mut seen = crate::game::Visibility::NONE;
    seen.add(Team::Radiant);
    f.world.visibility.insert(visible, seen);

    let mut query = AreaQuery::enemies(
        Team::Radiant,
        center,
        dotaoss_proto::Fixed::from_int(150),
        Pierce::Bkb,
    );
    f.world.backwards = true;
    let mut targets = Vec::new();
    f.world.for_each_in_area(query, |unit| targets.push(unit));
    assert_eq!(targets, [f.foe, visible, late]);

    query.sight = Sight::Require(Team::Dire);
    assert_eq!(
        f.world.acquire(f.hero, query, Prefer::Nearest),
        Some(visible)
    );

    query.kinds = dotaoss_core::UnitTargets::HERO;
    assert_eq!(
        f.world.acquire(f.hero, query, Prefer::HeroThenNearest),
        None
    );
}

#[test]
fn equally_near_units_go_by_the_seekers_seeded_rank_and_a_held_one_stays_first() {
    use crate::game::{AreaQuery, Pierce};

    let center = Vec2::from_ints(9000, 9000);
    let mut f = HeroTestFixture::new(HeroId::SVEN, 2_000);
    let west = spawn_creep(&mut f.world, Team::Dire, center + Vec2::from_ints(-100, 0));
    let east = spawn_creep(&mut f.world, Team::Dire, center + Vec2::from_ints(100, 0));
    let far = spawn_creep(&mut f.world, Team::Dire, center + Vec2::from_ints(0, 250));
    let seekers: Vec<_> = (0..16)
        .map(|at| {
            spawn_creep(
                &mut f.world,
                Team::Radiant,
                center + Vec2::from_ints(at, 600),
            )
        })
        .collect();
    f.world.lay_bodies();
    let query =
        AreaQuery::enemies(Team::Radiant, center, Fixed::from_int(300), Pierce::Bkb).nearest();
    assert_eq!(
        f.world.area_targets(query).to_vec(),
        [west, east, far],
        "with no seeker the slot breaks the tie"
    );

    let mut firsts = std::collections::BTreeSet::new();
    for &seeker in &seekers {
        let found = f.world.area_targets(query.seeking(seeker)).to_vec();
        let mut equals = [west, east];
        equals.sort_by_key(|&unit| f.world.tie_key(seeker, unit));
        assert_eq!(
            found,
            [equals[0], equals[1], far],
            "the seeded rank orders the tie"
        );
        firsts.insert(found[0]);
    }
    assert_eq!(
        firsts.len(),
        2,
        "neither side of the tie wins for every seeker: the slot no longer decides"
    );

    let away = |unit| f.world.pos(unit).map(|at| at.distance_squared(center));
    let seeker = seekers[0];
    assert_eq!(
        f.world
            .best_ranked(seeker, Some(far), [west, east, far], away),
        Some(far),
        "a held target that is still a candidate stays first however far it is"
    );
    assert_eq!(
        f.world
            .best_ranked(seeker, Some(seekers[1]), [west, east, far], away),
        Some(
            if f.world.tie_key(seeker, west) < f.world.tie_key(seeker, east) {
                west
            } else {
                east
            }
        ),
        "a held target that is no candidate any more is forgotten"
    );
}

fn sample_ground_zone(owner: crate::game::Entity, center: Vec2) -> GroundZone {
    GroundZone {
        period: Some(Period::of_ticks::<5>()),
        next_tick_in: 5,
        damage: 1,
        affect_enemies: true,
        ..GroundZone::new(owner, Team::Dire, AbilityId::CRYSTAL_NOVA, center, 100, 20)
    }
}

#[test]
fn a_wide_ground_zone_needs_a_live_sight_source() {
    let world = crate::game::World::new(&crate::KITS);
    assert!(!world.can_see_circle(Team::Neutral, Vec2::ZERO, i32::MAX));
}

#[test]
fn ground_zone_views_bound_only_the_authorized_zones() {
    let mut world = crate::game::World::new(&crate::KITS);
    let near = Vec2::from_ints(4000, 4000);
    let far = Vec2::from_ints(13000, 13000);
    let observer = super::support::hero_at(&mut world, near);
    let foe = world.spawn_hero(Team::Dire, far, SlotId::of::<1>(), HeroId::PUDGE);
    world.settle();
    assert!(world.can_see_point(Team::Radiant, near));
    assert!(!world.can_see_point(Team::Radiant, far));

    let zone = sample_ground_zone(foe, far);
    world.spawn_ground_zone(zone);
    world.spawn_ground_zone(GroundZone {
        center: near,
        remaining_ticks: 100,
        ..zone
    });
    let visible = world.view(Team::Radiant).ground_zones;
    assert_eq!(visible.len(), 1);
    assert!(visible[0].id > 0);
    assert_eq!(visible[0].at, near);
    assert!(
        world
            .view_full()
            .ground_zones
            .iter()
            .any(|zone| zone.at == far)
    );

    let own = GroundZone {
        owner: observer,
        team: Team::Radiant,
        ..zone
    };
    let cap = dotaoss_proto::MAX_GROUND_ZONES_VIEW;
    for radius in 1..=cap {
        world.spawn_ground_zone(GroundZone {
            radius: radius as i32,
            ..own
        });
    }
    world.spawn_ground_zone(GroundZone {
        radius: 90,
        remaining_ticks: 40,
        ..own
    });

    let radiant = world.view(Team::Radiant).ground_zones;
    let expected = std::iter::once(90).chain((2..=cap as i32).rev());
    assert!(
        radiant
            .iter()
            .map(|zone| match zone.shape {
                dotaoss_proto::ZoneShape::Circle { radius } => radius,
                dotaoss_proto::ZoneShape::Ring { outer, .. } => outer,
                dotaoss_proto::ZoneShape::Wall { half_width, .. } => half_width,
            })
            .eq(expected)
    );
    let mut seen_ids = std::collections::BTreeSet::new();
    assert!(
        radiant
            .iter()
            .all(|zone| zone.id > 0 && seen_ids.insert(zone.id) && zone.team == Team::Radiant)
    );
    assert_eq!(world.view(Team::Radiant).ground_zones, radiant);

    let full = world.view_full().ground_zones;
    assert_eq!(full.len(), cap);
    assert_eq!((full[0].team, full[0].at), (Team::Dire, near));

    // A fogged enemy Split Earth echo stays withheld from the opposing team's view while remaining
    // present in the full snapshot, and a sighted one is disclosed with remaining timer redacted.
    let mut echo_world = crate::game::World::new(&crate::KITS);
    let _observer = super::support::hero_at(&mut echo_world, near);
    let echo_foe = echo_world.spawn_hero(Team::Dire, far, SlotId::of::<1>(), HeroId::PUDGE);
    echo_world.settle();
    echo_world.spawn_ground_zone(
        GroundZone::new(echo_foe, Team::Dire, AbilityId::SPLIT_EARTH, far, 100, 50).with_impact(
            echo_world.tick,
            crate::game::GroundImpactPayload::SplitEarth {
                repeats_left: 0,
                interval: 0,
                radius_increase: 0,
            },
        ),
    );
    let full = echo_world.view_full().ground_zones;
    let radiant = echo_world.view(Team::Radiant).ground_zones;
    assert_eq!(full.len(), 1);
    assert!(
        full.iter()
            .any(|z| z.inflictor == dotaoss_proto::Inflictor::Ability(AbilityId::SPLIT_EARTH)),
        "full view retains fogged Split Earth echo"
    );
    assert!(
        radiant.is_empty(),
        "fogged Split Earth echo must not leak to Radiant"
    );

    echo_world.spawn_ground_zone(
        GroundZone::new(echo_foe, Team::Dire, AbilityId::SPLIT_EARTH, near, 100, 50).with_impact(
            echo_world.tick,
            crate::game::GroundImpactPayload::SplitEarth {
                repeats_left: 0,
                interval: 0,
                radius_increase: 0,
            },
        ),
    );
    let full = echo_world.view_full().ground_zones;
    let radiant = echo_world.view(Team::Radiant).ground_zones;
    assert_eq!(radiant.len(), 1);
    let full_near = full
        .iter()
        .find(|z| z.at == near)
        .copied()
        .expect("full view retains sighted Split Earth echo");
    assert_eq!(
        full_near.inflictor,
        dotaoss_proto::Inflictor::Ability(AbilityId::SPLIT_EARTH)
    );
    assert_eq!(full_near.remaining, dotaoss_proto::Ticks::new(50));
    assert_eq!(
        radiant[0],
        dotaoss_proto::GroundZoneView {
            remaining: dotaoss_proto::Ticks::ZERO,
            ..full_near
        }
    );
}

#[test]
fn enchantress_enchant_rejects_ancient_creeps_and_refreshes_vision_on_capture() {
    use dotaoss_core::NeutralKind;

    let mut world = crate::game::World::new(&crate::KITS);
    let origin = Vec2::from_ints(5000, 5000);
    let hero = world.spawn_hero(
        Team::Radiant,
        origin,
        SlotId::of::<0>(),
        HeroId::ENCHANTRESS,
    );
    if let Some(book) = world.abilities.get_mut(hero) {
        book.slots[1].level = 4;
    }
    if let Some(pool) = world.mana.get_mut(hero) {
        pool.mana = Fixed::from_int(500);
    }
    let dragon = world.spawn_neutral(
        NeutralKind::BlackDragon,
        origin + Vec2::from_ints(300, 0),
        0,
        0,
    );
    let kobold_pos = origin + Vec2::from_ints(450, 0);
    let kobold = world.spawn_neutral(NeutralKind::Kobold, kobold_pos, 0, 0);
    world.settle();

    assert!(
        !world.begin_ability(
            hero,
            crate::game::BookSlot::new(1),
            Target::Unit(wire_id(dragon)),
        ),
        "Enchant must refuse Ancient neutral creeps"
    );
    assert_eq!(world.team.get(dragon), Some(&Team::Neutral));

    let beyond_hero_vision = kobold_pos + Vec2::from_ints(650, 0);
    assert!(!world.can_see_point(Team::Radiant, beyond_hero_vision));
    assert!(
        world.begin_ability(
            hero,
            crate::game::BookSlot::new(1),
            Target::Unit(wire_id(kobold)),
        ),
        "Enchant must capture eligible non-ancient neutral creep"
    );
    assert_eq!(world.team.get(kobold), Some(&Team::Radiant));
    assert!(
        world.can_see_point(Team::Radiant, beyond_hero_vision),
        "capturing a neutral creep must immediately refresh team visibility"
    );
}

#[test]
fn kez_grappling_claw_pulls_to_tree_and_shard_katana_lifesteals_only_on_impale() {
    let mut fx = HeroTestFixture::new(HeroId::KEZ, 250);
    fx.set_level_and_skills(fx.hero, 7, [1, 4, 4, 1]);
    super::support::grant_shard(&mut fx.world, fx.hero);
    let tree_pos = fx.mid + Vec2::from_ints(0, 350);
    fx.world.trees.plant(tree_pos, fx.world.tick + 600);
    fx.world.lay_passability();
    fx.step(1);

    // 1. Grappling Claw ground-targeted onto a known tree pulls Kez toward the tree.
    let start_y = fx.pos(fx.hero).y;
    fx.cast_hero_projected(AbilityId::GRAPPLING_CLAW, Target::Pos(tree_pos));
    fx.step(20);
    assert!(
        fx.pos(fx.hero).y > start_y + Fixed::from_int(150),
        "Grappling Claw must pull Kez to a known tree (start={start_y:?}, now={:?})",
        fx.pos(fx.hero).y
    );

    // 2. Shard Kazurai Katana heals on active impale, NOT on periodic passive bleed ticks.
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Hold);
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Hold);
    // The impale roots rather than stuns (7.42a): a foe free to attack would hit back while
    // the heal is measured.
    fx.world.put_modifier(
        fx.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, None),
    );
    fx.world.refresh_stats();
    fx.world.transform.get_mut(fx.foe).expect("foe").pos =
        fx.pos(fx.hero) + Vec2::from_ints(150, 0);
    fx.world.health.get_mut(fx.hero).expect("hp").hp = Fixed::from_int(250);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 400);
    let hp_after_hit = fx.hp(fx.hero);
    let regeneration = fx.world.stats.get(fx.hero).expect("settled").hp_regen * Fixed::from_int(35);
    fx.step(35);
    assert_eq!(
        fx.hp(fx.hero) - hp_after_hit,
        regeneration,
        "passive Katana bleed ticks must not trigger Shard lifesteal"
    );
    let hp_before_impale = fx.hp(fx.hero);
    fx.cast_hero_projected(AbilityId::KAZURAI_KATANA, Target::Unit(wire_id(fx.foe)));
    // It heals as the katana comes out, half a second after it went in.
    fx.step(65);
    assert!(
        fx.hp(fx.hero) - hp_before_impale > Fixed::from_int(40),
        "active Kazurai Katana impale must heal Kez via Shard lifesteal (gained {:?})",
        fx.hp(fx.hero) - hp_before_impale
    );
}

#[test]
fn flaming_lasso_primal_roar_and_nether_strike_emit_non_piercing_magical_hits() {
    let cases = [
        (HeroId::BATRIDER, AbilityId::FLAMING_LASSO, [0, 0, 0, 0, 3]),
        (HeroId::BEASTMASTER, AbilityId::PRIMAL_ROAR, [0, 0, 0, 0, 3]),
        (
            HeroId::SPIRIT_BREAKER,
            AbilityId::NETHER_STRIKE,
            [0, 0, 0, 0, 3],
        ),
    ];
    for (hero_id, ability, skills) in cases {
        let mut fx = HeroTestFixture::new(hero_id, 200);
        fx.set_level_and_skills(fx.hero, 18, skills);
        if hero_id == HeroId::SPIRIT_BREAKER {
            fx.set_level_and_skills(fx.hero, 18, [0, 0, 4, 0, 1, 3]);
        }
        fx.world.put_modifier(
            fx.foe,
            Modifier::new(ModifierKind::SpellImmunity, Some(fx.foe), None, Some(300)),
        );
        fx.world.refresh_stats();
        // `begin_ability` takes a book place, which is not the bar button of a hero whose bar hides an upgrade's ability.
        let slot = crate::game::BookSlot::new(
            fx.world
                .abilities
                .get(fx.hero)
                .and_then(|book| book.slots.iter().position(|held| held.id == ability))
                .expect("the ability is in the book") as u8,
        );
        assert!(
            fx.world
                .begin_ability(fx.hero, slot, Target::Unit(wire_id(fx.foe)))
        );
        if ability == AbilityId::FLAMING_LASSO {
            // Advance until the first periodic lasso pulse queues a hit.
            for _ in 0..40 {
                if !fx.world.hits.is_empty() {
                    break;
                }
                fx.world.tick += 1;
                fx.world.tick_batrider();
            }
        }
        let matching: Vec<_> = fx
            .world
            .hits
            .iter()
            .filter(|h| h.target == fx.foe && h.inflictor() == Some(Inflictor::Ability(ability)))
            .copied()
            .collect();
        assert!(!matching.is_empty(), "{ability:?} must queue a damage hit");
        assert!(
            matching
                .iter()
                .all(|h| h.kind == DamageKind::Magical && !h.pierces_immunity),
            "{ability:?} Magical hit must respect Debuff Immunity MR (pierces_immunity=false)"
        );
        assert!(
            fx.world.held(fx.foe),
            "{ability:?} must still land its piercing disable on a BKB target"
        );
    }
}

fn give_spell_block(world: &mut crate::game::World, unit: crate::game::Entity) {
    if let Some(book) = world.abilities.get_mut(unit) {
        book.slots.push(crate::game::AbilityState {
            id: dotaoss_core::NeutralAbility::SpellBlock.id(),
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
    }
}
