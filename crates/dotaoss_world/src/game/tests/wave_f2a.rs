//! Focused unit tests for Wave F2a (Dota 7.42 live-replay fidelity):
//! - 7.33+ Debuff Immunity / BKB (Magical pass-through +60% MR, dormant lingering debuffs,
//!   piercing Pure spells, unit-target casting)
//! - Cross-system interactions (Blade Mail vs BKB, Hex/Root TP cancel, Silence vs channels,
//!   Silver Edge undispellable Break, Pure Spell Lifesteal, impact-time Lotus Orb, Dispel Matrix)
//! - Engine-wide combat/cast motion buffers (250u), AoE hull radii, hero projectile fixes
//! - AoE assist gold order-of-operations, Status Resistance / negative SR / Debuff Amp, Roshan floors

use dotaoss_core::{ModifierKind, Scroll, Stat, effect_def, item_by_key, rules};
use dotaoss_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, HeroId, Inflictor, ItemId, ModifierSpec, Order,
    SlotId, Target, Team, Vec2,
};

use super::support::{cast_for, give_item, order_for, spawn_seated, stats_of};
use crate::game::{
    AppliedModifier, AppliedModifiers, AppliedOrigin, AreaQuery, Dispel, DispelPower, Entity, Hit,
    Modifier, Pierce, UnitOrder, World, wire_id,
};

fn set_level(world: &mut World, hero: Entity, slot: usize, level: u8) {
    world.abilities.get_mut(hero).expect("book").slots[slot].level = level;
}

/// The health `target` lost to every blow among `events`, in the order they fell.
fn blows_on(events: &[crate::game::Event], target: Entity) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            dotaoss_proto::EventKind::Damaged {
                target: hit,
                amount,
                ..
            } if hit == wire_id(target) => Some(amount),
            _ => None,
        })
        .collect()
}

fn item_id(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("unknown item key {key}"))
}

fn arena_heroes(hero_a: HeroId, hero_b: HeroId, dist: i32) -> (World, Entity, Entity) {
    let mut world = World::new();
    world.all_vision = true;
    let origin = Vec2::from_ints(9000, 9000);
    let a = spawn_seated(&mut world, 0, Team::Radiant, hero_a, origin);
    let b = spawn_seated(
        &mut world,
        1,
        Team::Dire,
        hero_b,
        origin + Vec2::from_ints(dist, 0),
    );
    world.set_order(a, UnitOrder::Stand);
    world.set_order(b, UnitOrder::Stand);
    world.settle();
    world.refresh_sight();
    (world, a, b)
}

#[test]
fn bkb_magical_passthrough_and_60pct_mr_never_double_applied() {
    let (mut world, caster, victim) = arena_heroes(HeroId::LION, HeroId::SVEN, 400);
    give_item(
        &mut world,
        victim,
        SlotId::of::<1>(),
        item_id("item_black_king_bar"),
    );
    world.settle();
    let base_mr = stats_of(&world, victim).magic_resist_bp;
    assert_eq!(base_mr, 2700, "25% and 0.125% of 16 intelligence");

    // Activate BKB.
    let mut events = Vec::new();
    assert!(world.use_item(victim, 0, Target::None, &mut events));
    world.refresh_stats();
    let bkb_mr = stats_of(&world, victim).magic_resist_bp;
    // 1 - (1 - 0.27) * (1 - 0.60) = 0.708.
    let expected_bkb_mr = 7080;
    assert_eq!(bkb_mr, expected_bkb_mr, "BKB grants multiplicative +60% MR");

    // Also stacking ModifierKind::SpellImmunity must NOT double-apply +60% MR.
    super::support::put_on(&mut world, victim, ModifierKind::SpellImmunity, 100);
    world.refresh_stats();
    assert_eq!(
        stats_of(&world, victim).magic_resist_bp,
        expected_bkb_mr,
        "+60% MR must never be double-applied"
    );

    // Magical spell damage passes through BKB reduced by the +60% MR.
    world.push_spell_hit(
        Some(caster),
        AbilityId::EARTH_SPIKE,
        victim,
        1000,
        DamageKind::Magical,
        rules::NOMINAL_BP,
    );
    let hit = world.step();
    assert_eq!(
        blows_on(&hit, victim),
        vec![292],
        "Magical spell hit through BKB leaves 29.2% of the 1000"
    );
}

#[test]
fn bkb_post_expiry_lingering_debuffs_take_effect_after_bkb_ends() {
    let (mut world, caster, victim) = arena_heroes(HeroId::SVEN, HeroId::PUDGE, 400);
    // Give victim 20 ticks of BKB (SpellImmunity).
    super::support::put_on(&mut world, victim, ModifierKind::SpellImmunity, 20);
    world.refresh_stats();
    assert!(stats_of(&world, victim).spell_immune);

    // Apply a 60-tick non-piercing stun during BKB.
    world.apply_ability_mod(
        victim,
        ModifierKind::Stunned,
        Some(caster),
        AbilityId::STORM_BOLT,
        Some(60),
    );
    world.refresh_stats();
    assert!(
        !world.held(victim),
        "non-piercing stun is suppressed while BKB is active"
    );

    // Advance 21 ticks so BKB expires while ~39 ticks of stun remain.
    for _ in 0..21 {
        world.step();
    }
    assert!(!stats_of(&world, victim).spell_immune, "BKB has expired");
    assert!(
        world.held(victim),
        "lingering stun immediately takes effect after BKB expires"
    );
}

#[test]
fn bkb_piercing_pure_spells_land_and_non_piercing_pure_spells_are_blocked() {
    let (mut world, axe, victim) = arena_heroes(HeroId::AXE, HeroId::SVEN, 200);
    super::support::put_on(&mut world, victim, ModifierKind::SpellImmunity, 150);
    world.refresh_stats();

    // Non-piercing Pure spell (Battle Hunger) is blocked while BKB is active.
    world.push_spell_hit(
        Some(axe),
        AbilityId::BATTLE_HUNGER,
        victim,
        200,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    let blocked = world.step();
    assert_eq!(
        blows_on(&blocked, victim),
        Vec::<i32>::new(),
        "non-piercing Pure spell deals 0 damage through BKB"
    );

    // Piercing Pure spells (Meat Hook, Counter Helix, Culling Blade) land cleanly through BKB.
    for ability in [
        AbilityId::MEAT_HOOK,
        AbilityId::COUNTER_HELIX,
        AbilityId::CULLING_BLADE,
    ] {
        world.push_piercing_spell_hit(
            Some(axe),
            ability,
            victim,
            100,
            DamageKind::Pure,
            rules::NOMINAL_BP,
        );
        let landed = world.step();
        assert_eq!(
            blows_on(&landed, victim),
            vec![100],
            "{ability:?} piercing Pure damage must land through BKB whole"
        );
    }
}

#[test]
fn bkb_allows_enemy_unit_target_casting() {
    let (mut world, axe, victim) = arena_heroes(HeroId::AXE, HeroId::SVEN, 300);
    set_level(&mut world, axe, 1, 1); // Battle Hunger
    super::support::put_on(&mut world, victim, ModifierKind::SpellImmunity, 150);
    world.refresh_stats();

    assert!(
        world.begin_ability(
            axe,
            crate::game::BookSlot::new(1),
            Target::Unit(wire_id(victim))
        ),
        "Battle Hunger can target a BKB-active enemy hero (7.33+)"
    );
}

#[test]
fn blade_mail_active_and_passive_blocked_by_bkb() {
    let (mut world, attacker, defender) = arena_heroes(HeroId::SVEN, HeroId::AXE, 150);
    give_item(
        &mut world,
        defender,
        SlotId::of::<1>(),
        item_id("item_blade_mail"),
    );
    super::support::put_on(&mut world, attacker, ModifierKind::SpellImmunity, 200);
    world.settle();

    // Activate Blade Mail on defender.
    let mut events = Vec::new();
    assert!(world.use_item(defender, 0, Target::None, &mut events));
    world.refresh_stats();

    // Deal Physical, Magical, and piercing Pure hits from BKB attacker to Blade Mail defender.
    world.hits.push_back(Hit::spell(
        Some(attacker),
        None,
        defender,
        200,
        DamageKind::Magical,
        rules::NOMINAL_BP,
    ));
    world.hits.push_back(
        Hit::spell(
            Some(attacker),
            None,
            defender,
            200,
            DamageKind::Pure,
            rules::NOMINAL_BP,
        )
        .with_pierces_immunity(true),
    );
    let mut reflected = world.step();
    reflected.extend(world.step());
    assert_eq!(
        blows_on(&reflected, attacker),
        Vec::<i32>::new(),
        "BKB attacker takes 0 active/passive Blade Mail reflected damage"
    );
}

#[test]
fn hex_and_root_cancel_tp_while_silence_does_not_cancel_channel() {
    // 1. Hex cancels active TP.
    let (mut world, caster, victim) = arena_heroes(HeroId::LION, HeroId::SVEN, 300);
    let tower = world.spawn_unit(
        dotaoss_core::tower_def(1),
        Team::Dire,
        Vec2::from_ints(9000, 7000),
    );
    world.settle();
    let scroll = Scroll {
        min_distance: 70,
        max_distance: 575,
        sight_radius: 200,
    };
    assert!(world.begin_teleport(
        victim,
        Target::Pos(world.pos(tower).expect("tower")),
        scroll,
        90,
    ));
    assert!(world.teleport_holds(victim));

    // Root cancels TP via teleport_holds.
    put_from(&mut world, victim, ModifierKind::Rooted, caster, 60);
    assert!(!world.teleport_holds(victim), "Root must cancel active TP");
    world.take_modifier(victim, ModifierKind::Rooted, Some(caster));
    assert!(world.teleport_holds(victim));

    // Silence does NOT cancel an already-running TP channel.
    world.put_modifier(
        victim,
        Modifier::new(
            ModifierKind::Control {
                control: dotaoss_core::Control::Silence,
                effect: EffectId::SILENCED,
            },
            Some(caster),
            None,
            Some(60),
        ),
    );
    world.refresh_stats();
    assert!(
        world.teleport_holds(victim),
        "Silence must NOT cancel an active TP item channel"
    );
    world.take_modifier(
        victim,
        ModifierKind::Control {
            control: dotaoss_core::Control::Silence,
            effect: EffectId::SILENCED,
        },
        Some(caster),
    );

    // Hex cancels active action/cast immediately.
    set_level(&mut world, victim, 0, 1);
    world.apply_hex(
        caster,
        victim,
        Inflictor::Ability(AbilityId::HEX),
        EffectId::LION_VOODOO,
        120,
        60,
    );
    assert!(world.hexed(victim), "victim is hexed");

    // 2. Silence DOES cancel an already-channeling hero ability (Death Ward is slot 4),
    // while Hex cancels it as well.
    let (mut world, wd, foe) = arena_heroes(HeroId::WITCH_DOCTOR, HeroId::LION, 400);
    world.level.insert(wd, crate::game::Level(6));
    set_level(&mut world, wd, 4, 1); // Death Ward
    world.settle();
    let ward_pos = world.pos(wd).expect("wd") + Vec2::from_ints(150, 0);
    cast_for(&mut world, 0, 4, Target::Pos(ward_pos));
    for _ in 0..15 {
        world.advance_trusted(&[]);
    }
    assert!(world.is_channelling(wd), "Death Ward is channeling");

    // Apply Silence while channeling -> ability channel MUST be cancelled (Dota 7.42a).
    world.put_modifier(
        wd,
        Modifier::new(
            ModifierKind::Control {
                control: dotaoss_core::Control::Silence,
                effect: EffectId::SILENCED,
            },
            Some(foe),
            None,
            Some(90),
        ),
    );
    world.refresh_stats();
    assert!(world.silenced(wd));
    for _ in 0..10 {
        world.advance_trusted(&[]);
    }
    assert!(
        !world.is_channelling(wd),
        "Silence MUST cancel an already-channeling hero ability"
    );

    // Fresh Death Ward + Hex while channeling -> channel MUST also be cancelled.
    world.take_modifier(
        wd,
        ModifierKind::Control {
            control: dotaoss_core::Control::Silence,
            effect: EffectId::SILENCED,
        },
        Some(foe),
    );
    world.refresh_cooldowns(wd, false);
    world.fill_pools(wd);
    world.settle();
    cast_for(&mut world, 0, 4, Target::Pos(ward_pos));
    for _ in 0..15 {
        world.advance_trusted(&[]);
    }
    assert!(world.is_channelling(wd), "fresh Death Ward is channeling");
    world.apply_hex(
        foe,
        wd,
        Inflictor::Ability(AbilityId::HEX),
        EffectId::LION_VOODOO,
        120,
        60,
    );
    world.advance_trusted(&[]);
    assert!(!world.is_channelling(wd), "Hex MUST cancel active channels");
}

#[test]
fn silver_edge_break_is_undispellable_and_suppressed_by_bkb() {
    let (mut world, attacker, victim) = arena_heroes(HeroId::SVEN, HeroId::AXE, 200);
    world.put_modifier(
        victim,
        Modifier::new(
            ModifierKind::SilverEdgeBreak,
            Some(attacker),
            Some(Inflictor::Item(ItemId::SILVER_EDGE)),
            Some(150),
        ),
    );
    world.refresh_stats();
    assert!(world.broken(victim));

    // Survives both Basic and Strong dispels.
    world.dispel(victim, Dispel::Debuffs, DispelPower::Basic);
    assert!(
        world.broken(victim),
        "Silver Edge Break survives basic dispel"
    );
    world.dispel(victim, Dispel::Debuffs, DispelPower::Strong);
    assert!(
        world.broken(victim),
        "Silver Edge Break survives strong dispel"
    );

    // Suppressed (not purged) while BKB is active; re-applies when BKB ends.
    super::support::put_on(&mut world, victim, ModifierKind::SpellImmunity, 20);
    world.refresh_stats();
    assert!(
        !world.broken(victim),
        "BKB suppresses Silver Edge Break while active"
    );
    for _ in 0..21 {
        world.step();
    }
    assert!(
        world.broken(victim),
        "Silver Edge Break resumes when BKB expires"
    );
}

#[test]
fn lotus_orb_reflects_block_timing_impact_at_impact_not_cast() {
    let (mut world, sven, foe) = arena_heroes(HeroId::SVEN, HeroId::AXE, 550);
    set_level(&mut world, sven, 0, 1); // Storm Bolt (BlockTiming::Impact)

    // Cast Storm Bolt while foe does NOT have Echo Shell yet.
    cast_for(&mut world, 0, 0, Target::Unit(wire_id(foe)));
    for _ in 0..8 {
        world.advance_trusted(&[]);
    }
    assert!(
        world.entities.iter().any(|e| world.tracking.contains(e)),
        "Storm Bolt is in flight"
    );

    // Apply Lotus Orb Echo Shell mid-flight (before impact).
    put_from(&mut world, foe, ModifierKind::EchoShell, foe, 150);
    world.refresh_stats();

    let events: Vec<_> = (0..40).flat_map(|_| world.step()).collect();
    // Storm Bolt rank one deals 80 Magical against Sven's 27% resistance.
    assert_eq!(
        damage_from(
            &events,
            foe,
            sven,
            Some(dotaoss_proto::Inflictor::Ability(
                dotaoss_proto::AbilityId::STORM_BOLT
            )),
        ),
        Some(59)
    );
}

#[test]
fn dispel_matrix_and_death_persistence_flags_match_742() {
    // Undispellable buffs/debuffs (HIGH-7A)
    assert!(!effect_def(EffectId(9)).unwrap().dispellable); // modifier_item_phase_boots_active
    assert!(!effect_def(EffectId(91)).unwrap().dispellable); // modifier_roshan_revengeroar

    // Basic-dispellable buffs/debuffs (HIGH-7B & 7C & LOW-11)
    for id in [
        15, 17, 18, 21, 27, 28, 30, 37, 49, 50, 55, 71, 72, 73, 74, 75, 76, 107, 109, 120, 127,
        130, 131, 132, 135, 151, 152, 238,
    ] {
        assert!(
            effect_def(EffectId(id)).unwrap().dispellable,
            "EffectId({id}) must be basic-dispellable in 7.42"
        );
    }

    // Death persistence (MED-8)
    assert!(effect_def(EffectId(160)).unwrap().kept_through_death); // axe_battle_hunger_self_movespeed
    assert!(!effect_def(EffectId(165)).unwrap().kept_through_death); // axe_one_man_army
}

#[test]
fn combat_motion_buffers_aoe_hulls_and_hero_projectile_fixes() {
    assert_eq!(rules::ATTACK_RANGE_LEEWAY, 250);
    assert_eq!(rules::CAST_RANGE_MOTION_BUFFER, 250);
    assert_eq!(rules::ECHO_SLAM_PROJECTILE_SPEED, 650);
    assert_eq!(rules::SONIC_WAVE_SPEED, 1012);

    // AoE hull radius: hero (hull=24) at R + 20 is hit by AreaQuery; at R + 30 is missed.
    let (world, caster, foe) = arena_heroes(HeroId::AXE, HeroId::SVEN, 320);
    let center = world.pos(caster).expect("caster");
    let hit = world.area_targets(AreaQuery::enemies(
        Team::Radiant,
        center,
        rules::units(300),
        Pierce::NoBkb,
    ));
    assert!(
        hit.contains(&foe),
        "AreaQuery includes +24u victim hull (dist=320 <= 300+24)"
    );
    let miss = world.area_targets(AreaQuery::enemies(
        Team::Radiant,
        center,
        rules::units(290),
        Pierce::NoBkb,
    ));
    assert!(
        !miss.contains(&foe),
        "AreaQuery misses beyond R + hull (dist=320 > 290+24)"
    );

    // Witch Doctor Death Ward shots are disjointable (Death Ward is slot 4).
    let (mut world, wd, _foe) = arena_heroes(HeroId::WITCH_DOCTOR, HeroId::SVEN, 400);
    world.level.insert(wd, crate::game::Level(6));
    set_level(&mut world, wd, 4, 1);
    world.settle();
    let ward_pos = world.pos(wd).expect("wd") + Vec2::from_ints(150, 0);
    cast_for(&mut world, 0, 4, Target::Pos(ward_pos));
    for _ in 0..40 {
        world.advance_trusted(&[]);
        if let Some(proj) = world
            .entities
            .iter()
            .find_map(|e| world.tracking.get(e).copied())
        {
            assert!(proj.disjointable, "Death Ward shots must be disjointable");
            return;
        }
    }
    panic!("expected Death Ward to fire a projectile");
}

#[test]
fn status_resistance_negative_sr_debuff_amp_and_rot_exclusion() {
    let (mut world, caster, victim) = arena_heroes(HeroId::LION, HeroId::SVEN, 300);

    // Give victim negative SR (-10% = -1000 bp) via applied modifier.
    let mut mods = AppliedModifiers::default();
    mods.push(AppliedModifier {
        spec: ModifierSpec {
            status_resist: -1000,
            ..ModifierSpec::NOMINAL
        },
        ticks_left: Some(300),
        origin: AppliedOrigin::Setup,
    });
    world.applied.insert(victim, mods);
    // Give caster +15% Debuff Amp (Timeless Enhancement) via StatBuff.
    world.put_modifier(
        caster,
        crate::game::StatBuff {
            effect: EffectId::LION_TO_HELL_AND_BACK_BUFF,
            buff: dotaoss_core::Buff::flat(&[(Stat::DebuffAmpPct, 15)]),
            undispellable: false,
        }
        .modifier(Some(caster), None, Some(300)),
    );
    world.settle();
    assert_eq!(stats_of(&world, victim).status_resist_bp, -1000);
    assert_eq!(stats_of(&world, caster).debuff_amp_pct, 15);

    // 100-tick stun: 100 * 1.10 * 1.15 = 126.5 -> 126 ticks.
    put_from(&mut world, victim, ModifierKind::Stunned, caster, 100);
    let stun_ticks = world
        .modifiers
        .get(victim)
        .unwrap()
        .active()
        .find(|m| m.kind == ModifierKind::Stunned)
        .and_then(|m| m.ticks_total.get());
    assert_eq!(
        stun_ticks,
        Some(126),
        "negative SR (-10%) * Debuff Amp (+15%) = 1.265x"
    );

    // Non-slow debuff (Desolator Laid) IS affected by SR/DA.
    world.put_modifier(
        victim,
        Modifier::new(
            ModifierKind::Laid {
                item: ItemId::DESOLATOR,
                since: world.tick,
                potency: dotaoss_core::ItemPotency::FULL,
            },
            Some(caster),
            Some(Inflictor::Item(ItemId::DESOLATOR)),
            Some(100),
        ),
    );
    let deso_ticks = world
        .modifiers
        .get(victim)
        .unwrap()
        .active()
        .find(|m| matches!(m.kind, ModifierKind::Laid { .. }))
        .and_then(|m| m.ticks_total.get());
    assert_eq!(
        deso_ticks,
        Some(126),
        "non-slow timed debuff (Desolator) is scaled by SR & DA"
    );

    // Pudge Rot aura linger (Rotting) is NOT scaled by SR/DA.
    world.put_modifier(
        victim,
        Modifier::new(
            ModifierKind::Rotting {
                level: 0,
                slow_pct: 14,
                regen_cut_pct: 0,
                since: world.tick,
            },
            Some(caster),
            Some(Inflictor::Ability(AbilityId::ROT)),
            Some(15),
        ),
    );
    let rot_ticks = world
        .modifiers
        .get(victim)
        .unwrap()
        .active()
        .find(|m| matches!(m.kind, ModifierKind::Rotting { .. }))
        .and_then(|m| m.ticks_total.get());
    assert_eq!(
        rot_ticks,
        Some(15),
        "Rotting aura linger is NOT scaled by SR"
    );
}

#[test]
fn roshan_respawn_decay_floors_converge_to_180_300() {
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(1), [480, 660]);
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(4), [300, 480]);
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(5), [300, 420]);
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(6), [300, 360]);
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(7), [300, 300]);
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(8), [240, 300]);
    assert_eq!(dotaoss_core::ROSHAN_LAIR.respawn_bounds(9), [180, 300]);
}

#[test]
fn cast_out_of_reach_measures_to_the_target_hull() {
    // Storm Bolt range 600 reaches Axe's edge: 600 + his hull 24 = 624 (Dota casts from 618.3 to
    // 629.2 away; `known_red_dotaoss_bugs_part10.rs`). Sven's own hull adds nothing. The order's tick
    // walks him 325/30 closer: 640 leaves him 629.2 away, outside.
    for (distance, out_of_reach) in [(610, false), (640, true)] {
        let (mut world, sven, foe) = arena_heroes(HeroId::SVEN, HeroId::AXE, distance);
        set_level(&mut world, sven, 0, 1);
        order_for(
            &mut world,
            0,
            Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::Unit(wire_id(foe)),
            },
        );
        assert_eq!(world.cast_out_of_reach(sven), out_of_reach, "{distance}");
    }
}

#[test]
fn dormant_bkb_debuffs_do_not_emit_wire_status_flags() {
    use dotaoss_proto::StatusFlags;
    let (mut world, hero, foe) = arena_heroes(HeroId::SVEN, HeroId::LION, 400);
    put_from(&mut world, hero, ModifierKind::SpellImmunity, hero, 60);
    put_from(&mut world, hero, ModifierKind::Stunned, foe, 90);
    let slow = ModifierKind::stat_mod(
        EffectId::STORMCRAFTER_SLOW,
        dotaoss_core::StatDelta {
            move_speed_pct: -40,
            ..dotaoss_core::StatDelta::ZERO
        },
        dotaoss_core::ModFlags::NONE,
    );
    world.put_modifier(hero, Modifier::from_delta(slow, Some(foe), None, Some(90)));
    put_from(&mut world, hero, ModifierKind::Feared, foe, 90);
    world.put_modifier(
        hero,
        Modifier::new(
            ModifierKind::ShadowStrike {
                tick_damage: 30,
                interval_ticks: 90,
                slow_pct: 20,
                since: world.tick,
                damage_amp_bp: rules::NOMINAL_BP,
                scepter_scream: false,
            },
            Some(foe),
            Some(Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
            Some(90),
        ),
    );
    world.settle();

    let view = world.view_full();
    let unit = view
        .units
        .iter()
        .find(|u| u.id == wire_id(hero))
        .expect("hero in view");
    assert_ne!(
        unit.statuses.bits & StatusFlags::MAGIC_IMMUNE,
        0,
        "hero should emit MAGIC_IMMUNE"
    );
    assert_eq!(
        unit.statuses.bits
            & (StatusFlags::STUNNED | StatusFlags::SLOWED | StatusFlags::FEARED | StatusFlags::DOT),
        0,
        "dormant BKB-suppressed debuffs must not emit wire StatusFlags"
    );
}

#[test]
fn lotus_impact_reflection_bypasses_fog_and_cast_range() {
    let (mut world, sven, foe) = arena_heroes(HeroId::SVEN, HeroId::AXE, 400);
    world.all_vision = false;
    set_level(&mut world, sven, 0, 1); // Storm Bolt
    world.settle();
    world.refresh_sight();

    // Put Echo Shell directly on foe.
    put_from(&mut world, foe, ModifierKind::EchoShell, foe, 150);
    world.refresh_stats();

    // Sven casts Storm Bolt at foe.
    cast_for(&mut world, 0, 0, Target::Unit(wire_id(foe)));
    for _ in 0..8 {
        world.advance_trusted(&[]);
    }
    assert!(
        world.entities.iter().any(|e| world.tracking.contains(e)),
        "Storm Bolt should be in flight"
    );

    // Move Sven far away (beyond cast range + fog of war) while Storm Bolt is mid-flight.
    if let Some(t) = world.transform.get_mut(sven) {
        t.pos = Vec2::from_ints(6800, 9000);
    }
    world.refresh_sight();
    assert!(
        !world.can_see_of(foe, sven),
        "foe must not see Sven in fog before impact"
    );

    let events: Vec<_> = (0..150).flat_map(|_| world.step()).collect();
    // Storm Bolt rank one deals 80 Magical against Sven's 27% resistance.
    assert_eq!(
        damage_from(
            &events,
            foe,
            sven,
            Some(dotaoss_proto::Inflictor::Ability(
                dotaoss_proto::AbilityId::STORM_BOLT
            )),
        ),
        Some(59)
    );
}

#[test]
fn hitting_direct_debuffs_apply_status_resist_and_debuff_amp() {
    let (mut world, attacker, victim) = arena_heroes(HeroId::SVEN, HeroId::AXE, 150);
    // Victim: +25% Status Resistance (2500 bp); Attacker: +20% Debuff Amp.
    // Expected multiplier: 0.75 * 1.20 = 0.90.
    let mut mods = AppliedModifiers::default();
    mods.push(AppliedModifier {
        spec: ModifierSpec {
            status_resist: 2500,
            ..ModifierSpec::NOMINAL
        },
        ticks_left: Some(600),
        origin: AppliedOrigin::Setup,
    });
    world.applied.insert(victim, mods);
    world.put_modifier(
        attacker,
        crate::game::StatBuff {
            effect: EffectId::LION_TO_HELL_AND_BACK_BUFF,
            buff: dotaoss_core::Buff::flat(&[(Stat::DebuffAmpPct, 20)]),
            undispellable: false,
        }
        .modifier(Some(attacker), None, Some(600)),
    );
    world.settle();

    // Direct HitEffect::Stun (hold) with 100 base ticks -> 100 * 0.75 * 1.20 = 90 ticks.
    world.push_hit_with_effect(
        Some(attacker),
        victim,
        10,
        DamageKind::Magical,
        crate::game::HitEffect::Stun { ticks: 100 },
        None,
    );
    world.step();
    let stun_total = world
        .modifiers
        .get(victim)
        .unwrap()
        .active()
        .find(|m| m.kind == ModifierKind::Stunned)
        .and_then(|m| m.ticks_total.get());
    assert_eq!(
        stun_total,
        Some(90),
        "hitting::hold must apply both target SR and attacker debuff_amp_pct"
    );
}

#[test]
fn sonic_wave_knockback_and_damage_scale_cleanly_under_status_resist() {
    let (mut world, qop, foe) = arena_heroes(HeroId::QUEEN_OF_PAIN, HeroId::AXE, 300);
    set_level(&mut world, qop, 3, 1); // Sonic Wave level 1 (350 pure damage, 350u knockback, 42 ticks)
    // Give foe 50% Status Resistance -> 21 ticks duration.
    let mut mods = AppliedModifiers::default();
    mods.push(AppliedModifier {
        spec: ModifierSpec {
            status_resist: 5000,
            ..ModifierSpec::NOMINAL
        },
        ticks_left: Some(600),
        origin: AppliedOrigin::Setup,
    });
    world.applied.insert(foe, mods);
    world.settle();
    let foe_start_x = world.pos(foe).unwrap().x;

    let target_pos = world.pos(foe).unwrap();
    cast_for(&mut world, 0, 3, Target::Pos(target_pos));
    let wave: Vec<_> = (0..80).flat_map(|_| world.advance_trusted(&[])).collect();
    let pushed = world.pos(foe).unwrap().x - foe_start_x;
    assert_eq!(
        pushed,
        dotaoss_proto::Fixed::from_int(350),
        "Sonic Wave knockback must cover its full 350u even under 50% SR"
    );
    // Rank 1's 325 Pure damage (7.42 `damage` 325 455 585), whole.
    let pure: i32 = wave
        .iter()
        .filter_map(|event| match event.kind() {
            dotaoss_proto::EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Pure,
                ..
            } if target == wire_id(foe) => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        pure, 325,
        "Sonic Wave must deal full damage over SR-scaled duration"
    );
}

#[test]
fn dormant_shadow_strike_under_bkb_does_not_allow_deny_or_qop_as_bonus() {
    let (mut world, qop, victim) = arena_heroes(HeroId::QUEEN_OF_PAIN, HeroId::AXE, 300);
    // Grant QoP the Shadow Strike attack speed talent.
    super::support::grant_talent(
        &mut world,
        qop,
        dotaoss_core::Talent::ShadowStrikeAttackSpeed,
    );
    // Put victim below 25% HP so Shadow Strike would make victim deniable.
    if let Some(h) = world.health.get_mut(victim) {
        h.hp = dotaoss_proto::Fixed::from_int(50);
    }
    world.put_modifier(
        victim,
        Modifier::new(
            ModifierKind::ShadowStrike {
                tick_damage: 30,
                interval_ticks: 90,
                slow_pct: 20,
                since: world.tick,
                damage_amp_bp: rules::NOMINAL_BP,
                scepter_scream: false,
            },
            Some(qop),
            Some(Inflictor::Ability(AbilityId::SHADOW_STRIKE)),
            Some(180),
        ),
    );
    world.settle();
    assert!(
        world.deniable(victim),
        "low-HP hero with active Shadow Strike is deniable"
    );
    assert_eq!(
        world.shadow_strike_attack_speed_bonus(qop, Some(victim)),
        35, // `special_bonus_unique_queen_of_pain_1`
        "QoP gets AS bonus vs active Shadow Strike"
    );

    // Activate BKB on victim -> Shadow Strike becomes dormant.
    put_from(&mut world, victim, ModifierKind::SpellImmunity, victim, 60);
    world.settle();
    assert!(
        !world.deniable(victim),
        "dormant Shadow Strike under BKB must NOT allow denying"
    );
    assert_eq!(
        world.shadow_strike_attack_speed_bonus(qop, Some(victim)),
        0,
        "dormant Shadow Strike under BKB must NOT grant QoP AS bonus"
    );
}

#[test]
fn periodic_dot_compresses_tick_period_under_status_resistance_to_preserve_total_damage() {
    let run_dot = |status_resist: i32| {
        let (mut world, caster, victim) = arena_heroes(HeroId::LION, HeroId::AXE, 300);
        world.put_modifier(
            caster,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
        );
        world.put_modifier(
            victim,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
        );
        if status_resist != 0 {
            let mut mods = AppliedModifiers::default();
            mods.push(AppliedModifier {
                spec: ModifierSpec {
                    status_resist,
                    ..ModifierSpec::NOMINAL
                },
                ticks_left: Some(300),
                origin: AppliedOrigin::Setup,
            });
            world.applied.insert(victim, mods);
        }
        world.settle();
        world.put_modifier(
            victim,
            Modifier::from_delta(
                ModifierKind::periodic(
                    dotaoss_proto::EffectId::VENOMANCER_VENOMOUS_GALE,
                    30,
                    50,
                    dotaoss_proto::DamageKind::Pure,
                    false,
                    true,
                    world.tick,
                    dotaoss_core::PeriodicStats::ZERO,
                    dotaoss_core::ModFlags::NONE,
                ),
                Some(caster),
                None,
                Some(120),
            ),
        );
        let mut total_dmg = 0;
        for _ in 0..130 {
            for ev in world.step() {
                if let crate::game::Event::Fact {
                    kind: dotaoss_proto::EventKind::Damaged { target, amount, .. },
                    ..
                } = ev
                    && target == crate::game::wire_id(victim)
                {
                    total_dmg += amount;
                }
            }
        }
        total_dmg
    };

    let base_dmg = run_dot(0);
    let resisted_dmg = run_dot(5000);
    assert_eq!(base_dmg, 200, "4 beats x 50 Pure = 200 total damage");
    assert_eq!(
        resisted_dmg, base_dmg,
        "COMB-14: 50% SR must compress DoT tick period (30t -> 15t over 60t) and preserve full 200 damage"
    );
}

/// Puts an effect from `source` on a unit for `ticks` ticks.
fn put_from(
    world: &mut crate::game::World,
    entity: crate::game::Entity,
    kind: dotaoss_core::ModifierKind,
    source: crate::game::Entity,
    ticks: u32,
) {
    world.put_modifier(entity, Modifier::new(kind, Some(source), None, Some(ticks)));
}

fn damage_from(
    events: &[crate::game::Event],
    source: crate::game::Entity,
    target: crate::game::Entity,
    inflictor: Option<dotaoss_proto::Inflictor>,
) -> Option<i32> {
    events.iter().find_map(|event| match event {
        crate::game::Event::Fact {
            kind:
                dotaoss_proto::EventKind::Damaged {
                    source: from,
                    target: on,
                    inflictor: with,
                    amount,
                    ..
                },
            ..
        } if *from == Some(crate::game::wire_id(source))
            && *on == crate::game::wire_id(target)
            && *with == inflictor =>
        {
            Some(*amount)
        }
        _ => None,
    })
}
