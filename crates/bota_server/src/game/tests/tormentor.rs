//! Oracle-pinned tests for Dota 7.42a (`build 6997`) Tormentor (`npc_dota_miniboss`)
//! and Greater Horn of Battle (`item_horn_of_battle_greater`).

use bota_client_core::order_legality::{OrderContext, Verdict};
use bota_core::{
    Catalogue, HeroUpgrade, ModFlags, ModifierKind, StatDelta, TORMENTOR_DAY_CHASM,
    TORMENTOR_NIGHT_CHASM, map_of, rules, tormentor_reflect_permille, tormentor_shield_cap_fixed,
};
use bota_proto::{
    AbilityId, AbilitySlot, CreepTier, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ItemSlot, MapId, Order, Pick, RejectReason, SlotId, Target, Team, UnitKind, Vec2,
};

use crate::engine::{Fnv, StateHash};
use crate::game::{
    AlleviationZone, Command, Entity, GoldPool, Hit, HitEffect, IllusionLifetime, IllusionSpec,
    ItemStack, Laid, Modifier, Purpose, TormentorState, TrackingPayload, TrackingProjectile,
    Transform, UnitOrder, World, wire_id,
};

use super::support::*;

/// Patch 7.42: the first Tormentor spawns at 15:00 of game time.
const SPAWN_AFTER_HORN: u32 = 15 * 60 * rules::TICKS_PER_SECOND;
/// Patch 7.42: a killed Tormentor returns after ten minutes.
const RESPAWN_TICKS: u32 = 10 * 60 * rules::TICKS_PER_SECOND;
/// Ticks the Tormentor takes to change chasm after a day/night flip (named by the test that pins it).
const RELOCATE_DELAY_TICKS: u32 = 102;
/// Unreliable gold per player when every teammate already holds the Shard: the oracle's pinned number.
const ALL_SHARDED_GOLD: i32 = 415;

fn dota_tormentor_world(picks: &[(Team, HeroId)]) -> World {
    let mut cfg = config_on(MapId(0));
    cfg.rules.runes = bota_proto::RuneSet::NONE;
    cfg.picks = picks
        .iter()
        .enumerate()
        .map(|(slot, &(team, hero))| Pick {
            slot: SlotId(slot as u8),
            team,
            hero,
        })
        .collect();
    World::for_match(&cfg, cfg.rng())
}

fn jump_to_after_horn(world: &mut World, ticks_after_horn: u32) {
    let target_clock = world.schedule().horn + ticks_after_horn;
    world.clock_shift.game = target_clock.saturating_sub(world.tick + 1);
    world.step();
}

fn shield_left(world: &World, tormentor: Entity) -> i32 {
    world
        .modifiers
        .get(tormentor)
        .and_then(|mods| {
            mods.active().find_map(|held| match held.kind {
                ModifierKind::Barrier {
                    effect: EffectId::MINIBOSS_UNYIELDING_SHIELD,
                    remaining,
                    ..
                } => Some(remaining),
                _ => None,
            })
        })
        .unwrap_or(0)
}

fn place_still(world: &mut World, unit: Entity, at: Vec2) {
    if let Some(t) = world.transform.get_mut(unit) {
        t.pos = at;
    }
    world.set_order(unit, UnitOrder::Stand);
    world.settle();
}

fn slay_tormentor_as(world: &mut World, killer: Entity) {
    world.immortal_heroes = true;
    let t = world.tormentor.unit.expect("Tormentor standing");
    world.hits.push_back(Hit::spell(
        Some(killer),
        Some(Inflictor::Ability(AbilityId::SONIC_WAVE)),
        t,
        10_000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    world.step();
}

fn reliable_of(world: &World, seat_idx: usize) -> i32 {
    world.seats[seat_idx].gold - world.seats[seat_idx].unreliable_gold()
}

#[test]
fn spawns_at_15_00_on_se_day_chasm_and_relocates_nw_after_102_ticks() {
    assert_eq!(TORMENTOR_DAY_CHASM, Vec2::from_ints(16960, 3008));
    assert_eq!(TORMENTOR_NIGHT_CHASM, Vec2::from_ints(1536, 15552));
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN - 1);
    assert!(world.tormentor.unit.is_none());

    world.step();
    let tormentor = world.tormentor.unit.expect("Tormentor spawns at 15:00");
    assert_eq!(world.pos(tormentor), Some(TORMENTOR_DAY_CHASM));
    let stats = world.stats.get(tormentor).expect("derived stats");
    assert_eq!(stats.max_hp, Fixed::ONE);
    assert_eq!(stats.armor, Fixed::from_int(20));
    assert_eq!(stats.min_armor, Some(Fixed::ZERO));
    assert_eq!(stats.magic_resist_bp, 5500);
    assert_eq!(stats.status_resist_bp, 0);
    assert_eq!(stats.move_speed, Fixed::ZERO);
    assert_eq!(shield_left(&world, tormentor), 4750);
    assert!(world.has_effect(tormentor, EffectId::MINIBOSS_REFLECT));
    assert_eq!(world.abilities.get(tormentor).unwrap().slots.len(), 4);
    assert_eq!(
        world.tormentor.pending_relocation.map(|(to, _)| to),
        Some(TORMENTOR_NIGHT_CHASM)
    );

    let sven = world.seats[0].unit.unwrap();
    let bolt = world.spawn();
    world.set_team(bolt, Team::Radiant);
    let bolt_pos = TORMENTOR_DAY_CHASM - Vec2::from_ints(900, 0);
    world.transform.insert(
        bolt,
        Transform {
            pos: bolt_pos,
            facing: Default::default(),
        },
    );
    world.tracking.insert(
        bolt,
        TrackingProjectile {
            owner: sven,
            target: tormentor,
            last_pos: bolt_pos,
            speed: 100,
            disjointable: true,
            payload: TrackingPayload::ScreamBolt {
                damage: 100,
                damage_amp_bp: rules::NOMINAL_BP,
                reflect_to_self: false,
            },
        },
    );
    for _ in 0..(RELOCATE_DELAY_TICKS - 1) {
        world.step();
        assert_eq!(world.pos(tormentor), Some(TORMENTOR_DAY_CHASM));
    }
    world.step();
    assert_eq!(world.tormentor.unit, Some(tormentor));
    assert_eq!(world.pos(tormentor), Some(TORMENTOR_NIGHT_CHASM));
    assert!(world.tormentor.pending_relocation.is_none());
    assert!(!world.entities.contains(bolt));
}

#[test]
fn relocation_uses_natural_cycle_and_lags_20_00_flip_by_102_ticks() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::NIGHT_STALKER),
        (Team::Dire, HeroId::AXE),
    ]);
    jump_to_after_horn(&mut world, 20 * 60 * rules::TICKS_PER_SECOND - 1);
    let tormentor = world.tormentor.unit.expect("spawned");
    assert_eq!(world.pos(tormentor), Some(TORMENTOR_NIGHT_CHASM));

    world.step();
    assert_eq!(world.pos(tormentor), Some(TORMENTOR_NIGHT_CHASM));
    for _ in 0..(RELOCATE_DELAY_TICKS - 1) {
        world.step();
        assert_eq!(world.pos(tormentor), Some(TORMENTOR_NIGHT_CHASM));
    }
    world.step();
    assert_eq!(world.tormentor.unit, Some(tormentor));
    assert_eq!(world.pos(tormentor), Some(TORMENTOR_DAY_CHASM));

    let ns = world.seats[0].unit.unwrap();
    world.put_modifier(
        ns,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::DARK_ASCENSION,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(ns),
            Some(Inflictor::Ability(AbilityId::DARK_ASCENSION)),
            Some(300),
        ),
    );
    for _ in 0..120 {
        world.step();
    }
    assert_eq!(world.pos(tormentor), Some(TORMENTOR_DAY_CHASM));
}

#[test]
fn respawns_ten_minutes_after_death_directly_on_current_phase_chasm() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN + 150);
    let sven = world.seats[0].unit.unwrap();
    place_still(
        &mut world,
        sven,
        TORMENTOR_NIGHT_CHASM + Vec2::from_ints(200, 0),
    );
    slay_tormentor_as(&mut world, sven);
    assert!(world.tormentor.unit.is_none());
    assert_eq!(world.tormentor.falls, 1);

    let death_after_horn = world.clock() - world.schedule().horn;
    jump_to_after_horn(&mut world, death_after_horn + RESPAWN_TICKS - 1);
    assert!(world.tormentor.unit.is_none());

    world.step();
    let reborn = world.tormentor.unit.expect("respawned after 10:00");
    assert_eq!(world.pos(reborn), Some(TORMENTOR_NIGHT_CHASM));
    assert!(world.tormentor.pending_relocation.is_none());
    // 4000 + 50 a minute of game time, read at the respawn tick (10:00 after the death).
    let respawn_clock = (death_after_horn + RESPAWN_TICKS) as i32;
    assert_eq!(
        shield_left(&world, reborn),
        (4000 * 1800 + 50 * respawn_clock) / 1800
    );
}

#[test]
fn shield_capacity_is_clock_continuous_and_growth_adds_when_wounded() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
    let sched = world.schedule();
    let h = sched.horn;
    assert_eq!(
        tormentor_shield_cap_fixed(h + 18, sched),
        Fixed::from_int(4000) + Fixed::from_ratio(1, 2)
    );
    assert_eq!(tormentor_shield_cap_fixed(h + 541, sched).to_int(), 4015);
    assert_eq!(
        tormentor_shield_cap_fixed(h + 1053, sched),
        Fixed::from_int(4029) + Fixed::from_ratio(1, 4)
    );
    assert_eq!(
        tormentor_shield_cap_fixed(h + 27_000, sched),
        Fixed::from_int(4750)
    );
    assert_eq!(
        tormentor_shield_cap_fixed(h + 45_000, sched),
        Fixed::from_int(5250)
    );
    assert_eq!(
        tormentor_shield_cap_fixed(h + 63_000, sched),
        Fixed::from_int(5750)
    );

    world.tormentor.spawned = true;
    world.tormentor.respawn_at = h + 541;
    jump_to_after_horn(&mut world, 541);
    let tormentor = world.tormentor.unit.expect("spawned at 18.033s");
    assert_eq!(shield_left(&world, tormentor), 4015);

    let sven = world.seats[0].unit.unwrap();
    place_still(
        &mut world,
        sven,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(2000, 0),
    );
    world.immortal_heroes = true;
    world.hits.push_back(Hit::spell(
        Some(sven),
        Some(Inflictor::Ability(AbilityId::SONIC_WAVE)),
        tormentor,
        1000,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    world.step();
    assert_eq!(shield_left(&world, tormentor), 3015);
    for _ in 0..90 {
        world.step();
    }
    assert_eq!(shield_left(&world, tormentor), 3077);
}

#[test]
fn zero_status_resistance_keeps_full_storm_bolt_stun_duration() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN + 120);
    let tormentor = world.tormentor.unit.expect("spawned");
    let sven = world.seats[0].unit.unwrap();
    let axe = world.seats[1].unit.unwrap();
    place_still(
        &mut world,
        sven,
        TORMENTOR_NIGHT_CHASM + Vec2::from_ints(250, 0),
    );
    place_still(
        &mut world,
        axe,
        TORMENTOR_NIGHT_CHASM + Vec2::from_ints(500, 0),
    );
    world.abilities.get_mut(sven).unwrap().slots[0].level = 1;
    world.stats.get_mut(sven).unwrap().max_mana = Fixed::from_int(500);
    world.mana.get_mut(sven).unwrap().mana = Fixed::from_int(500);
    world.wtf = true;
    assert!(world.cast_storm_bolt(sven, 0, Target::Unit(wire_id(tormentor))));
    for _ in 0..10 {
        world.step();
    }
    let stun_left = |w: &World, u: Entity| {
        w.modifiers
            .get(u)
            .unwrap()
            .active()
            .find_map(|m| (m.kind == ModifierKind::Stunned).then_some(m.ticks_left))
            .flatten()
            .expect("stunned")
    };
    let torm_stun = stun_left(&world, tormentor);
    world.mana.get_mut(sven).unwrap().mana = Fixed::from_int(500);
    assert!(world.cast_storm_bolt(sven, 0, Target::Unit(wire_id(axe))));
    for _ in 0..10 {
        world.step();
    }
    assert_eq!(torm_stun, stun_left(&world, axe));
}

#[test]
fn armor_floors_at_zero_under_stat_mods_desolator_and_marksmanship() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::DROW_RANGER),
        (Team::Dire, HeroId::AXE),
    ]);
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("spawned");
    let drow = world.seats[0].unit.unwrap();
    world.immortal_heroes = true;
    place_still(
        &mut world,
        drow,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(500, 0),
    );

    // Desolator (-6 armor: 20 -> 14) + Marksmanship (ignores 20 base armor: 14 - 20 = -6)
    // must still mitigate at >= 0 armor, dealing 200 (not 253) into the shield.
    let mut laid = Laid::NONE;
    laid.add(bota_core::item_by_key("item_desolator").unwrap());
    let mut proc_hit = Hit::spell(
        Some(drow),
        None,
        tormentor,
        200,
        DamageKind::Physical,
        10_000,
    )
    .with_effect(HitEffect::Marksmanship);
    proc_hit.attack = true;
    proc_hit.spell = false;
    proc_hit.laid = laid;
    let s0 = shield_left(&world, tormentor);
    world.hits.push_back(proc_hit);
    world.step();
    assert_eq!(
        world.stats.get(tormentor).unwrap().armor,
        Fixed::from_int(14)
    );
    assert_eq!(s0 - shield_left(&world, tormentor), 200);

    // -35 Amplify Damage floors derived armor at 0, and a further hit stays at 0 armor.
    let amp_dmg = ModifierKind::StatMod {
        effect: EffectId::SLARDAR_AMPLIFY_DAMAGE,
        stackable: false,
        delta: StatDelta {
            armor_tenths: -350,
            ..StatDelta::ZERO
        },
        flags: ModFlags::NONE,
    };
    world.put_modifier(
        tormentor,
        Modifier::new(amp_dmg, Some(drow), None, Some(300)),
    );
    world.settle();
    assert_eq!(world.stats.get(tormentor).unwrap().armor, Fixed::ZERO);
}

#[test]
fn culling_blade_hits_shield_and_kills_only_on_overflow_without_cd_reset() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SVEN)]);
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("spawned at 4000 shield");
    let axe = world.seats[0].unit.unwrap();
    let slot_id = world.seats[0].slot;
    world.immortal_heroes = true;
    place_still(
        &mut world,
        axe,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(120, 0),
    );
    world.set_order(axe, UnitOrder::Hold);
    let tormentor_at = world.pos(tormentor).expect("the tormentor stands");
    super::hero_harness::face_toward(&mut world, axe, tormentor_at);
    let cull_slot = world
        .abilities
        .get(axe)
        .unwrap()
        .slots
        .iter()
        .position(|s| s.id == AbilityId::CULLING_BLADE)
        .unwrap();
    world.abilities.get_mut(axe).unwrap().slots[cull_slot].level = 3;
    world.stats.get_mut(axe).unwrap().max_mana = Fixed::from_int(500);
    world.mana.get_mut(axe).unwrap().mana = Fixed::from_int(500);

    let order = Order::Cast {
        slot: AbilitySlot(cull_slot as u8),
        target: Target::Unit(wire_id(tormentor)),
    };
    let cast_cull = |w: &mut World, seq: u32| {
        w.advance_trusted(&[Command {
            slot: slot_id,
            unit: Some(wire_id(axe)),
            order,
            queue: false,
            seq,
        }]);
        while w.abilities.get(axe).unwrap().slots[cull_slot].cooldown == 0 {
            w.step();
        }
    };
    cast_cull(&mut world, 1);
    assert!(world.alive(tormentor));
    assert_eq!(world.health.get(tormentor).unwrap().hp, Fixed::ONE);
    // 4000 at the spawn, less Culling Blade's 475 at level 3.
    assert_eq!(shield_left(&world, tormentor), 3525);
    assert_eq!(
        world.abilities.get(axe).unwrap().slots[cull_slot].cooldown,
        2100
    );

    world.abilities.get_mut(axe).unwrap().slots[cull_slot].cooldown = 0;
    world.mana.get_mut(axe).unwrap().mana = Fixed::from_int(500);
    let wound = Hit::spell(Some(axe), None, tormentor, 3425, DamageKind::Pure, 10_000);
    world.hits.push_back(wound);
    world.step();
    assert_eq!(shield_left(&world, tormentor), 3525 - 3425);
    cast_cull(&mut world, 2);
    assert!(!world.alive(tormentor));
    assert_eq!(world.tormentor.falls, 1);
    assert_eq!(
        world.abilities.get(axe).unwrap().slots[cull_slot].cooldown,
        2100
    );
}

#[test]
fn ice_blast_shatter_does_not_execute_shielded_tormentor() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::ANCIENT_APPARITION),
        (Team::Dire, HeroId::AXE),
    ]);
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("spawned");
    let aa = world.seats[0].unit.unwrap();
    world.immortal_heroes = true;
    place_still(
        &mut world,
        aa,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(1500, 0),
    );

    // Put Tormentor below the 14% L3 Ice Blast shatter threshold (0.1 HP / 1.0 max HP = 10%)
    // while Unyielding Shield still holds 4,000 barrier HP.
    world.health.get_mut(tormentor).unwrap().hp = Fixed::from_ratio(1, 10);
    world.put_modifier(
        tormentor,
        Modifier::new(
            ModifierKind::IceBlast {
                dps: 30,
                kill_pct: 14,
                since: world.tick,
                damage_amp_bp: rules::NOMINAL_BP,
            },
            Some(aa),
            Some(Inflictor::Ability(AbilityId::ICE_BLAST)),
            Some(300),
        ),
    );
    let s0 = shield_left(&world, tormentor);
    let inf = Some(Inflictor::Ability(AbilityId::COLD_FEET));
    world.hits.push_back(Hit::spell(
        Some(aa),
        inf,
        tormentor,
        50,
        DamageKind::Magical,
        10_000,
    ));
    for _ in 0..35 {
        world.step();
    }
    assert!(world.alive(tormentor));
    assert_eq!(world.tormentor.falls, 0);
    assert!(shield_left(&world, tormentor) < s0);
}

#[test]
fn fatal_bonds_shared_damage_lands_in_unyielding_shield_without_hp_removal() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::WARLOCK), (Team::Dire, HeroId::SVEN)]);
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("spawned");
    let (warlock, sven) = (world.seats[0].unit.unwrap(), world.seats[1].unit.unwrap());
    world.immortal_heroes = true;
    place_still(
        &mut world,
        warlock,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(700, 0),
    );
    place_still(
        &mut world,
        sven,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(200, 0),
    );

    assert!(world.cast_fatal_bonds(warlock, 3, Target::Unit(wire_id(sven))));
    assert!(world.has_effect(sven, EffectId::FATAL_BONDS));
    assert!(world.has_effect(tormentor, EffectId::FATAL_BONDS));

    let s0 = shield_left(&world, tormentor);
    let inf = Some(Inflictor::Ability(AbilityId::SONIC_WAVE));
    world.hits.push_back(Hit::spell(
        Some(warlock),
        inf,
        sven,
        500,
        DamageKind::Pure,
        10_000,
    ));
    world.step();
    assert!(world.alive(tormentor));
    assert_eq!(world.health.get(tormentor).unwrap().hp, Fixed::ONE);
    // L4 Fatal Bonds shares 24% of 500 = 120 Pure damage into Unyielding Shield.
    assert_eq!(s0 - shield_left(&world, tormentor), 120);
}

#[test]
fn force_staff_spends_mana_and_exact_cooldown_with_zero_displacement_while_captures_fail() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::CLINKZ),
        (Team::Radiant, HeroId::ENCHANTRESS),
        (Team::Radiant, HeroId::RIKI),
        (Team::Dire, HeroId::SNAPFIRE),
    ]);
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN + 120);
    let tormentor = world.tormentor.unit.expect("spawned");
    let [clinkz, ench, riki] = [0, 1, 2].map(|i| world.seats[i].unit.unwrap());
    for u in [clinkz, ench, riki] {
        place_still(
            &mut world,
            u,
            TORMENTOR_NIGHT_CHASM + Vec2::from_ints(200, 0),
        );
    }
    super::hero_harness::give_item(&mut world, clinkz, SlotId(0), ItemId::FORCE_STAFF);
    world.settle();
    world.mana.get_mut(clinkz).unwrap().mana = world.stats.get(clinkz).unwrap().max_mana;
    let mana_before = world.mana.get(clinkz).unwrap().mana;
    assert!(world.use_item(clinkz, 0, Target::Unit(wire_id(tormentor)), &mut Vec::new()));
    assert_eq!(
        mana_before - world.mana.get(clinkz).unwrap().mana,
        Fixed::from_int(150)
    );
    assert_eq!(
        world.inventory.get(clinkz).unwrap().slots[0]
            .unwrap()
            .cooldown,
        570
    );
    for _ in 0..20 {
        world.step();
    }
    assert_eq!(world.pos(tormentor), Some(TORMENTOR_NIGHT_CHASM));

    assert!(!world.cast_transmute(clinkz, Target::Unit(wire_id(tormentor)), 900));
    assert!(!world.dominate_unit(clinkz, ItemId::HELM_OF_THE_OVERLORD, true, tormentor));
    assert!(!world.cast_enchant(ench, 3, Target::Unit(wire_id(tormentor))));
    assert!(!world.valid_death_pact_target(clinkz, tormentor, 3));
    let hits_before = world.hits.len();
    world.apply_backstab_hit(riki, tormentor, true);
    assert_eq!(world.hits.len(), hits_before);
}

#[test]
fn client_order_legality_rejects_death_pact_on_tormentor() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::CLINKZ),
        (Team::Dire, HeroId::SNAPFIRE),
    ]);
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN + 120);
    let clinkz = world.seats[0].unit.unwrap();
    place_still(
        &mut world,
        clinkz,
        TORMENTOR_NIGHT_CHASM + Vec2::from_ints(200, 0),
    );
    world.learn(clinkz, 1);
    world.settle();

    let view = world.view(Team::Radiant);
    let player = &view.players[0];
    let death_pact_slot = view
        .units
        .iter()
        .find(|u| Some(u.id) == player.unit)
        .unwrap()
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::DEATH_PACT)
        .unwrap();
    let tormentor_wire = view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Tormentor)
        .unwrap()
        .id;
    let verdict = OrderContext::new(
        &view,
        player,
        map_of(MapId(0)),
        world.rules,
        Catalogue::FULL,
        false,
    )
    .check(
        player.unit,
        Order::Cast {
            slot: AbilitySlot(death_pact_slot as u8),
            target: Target::Unit(tormentor_wire),
        },
        false,
    );
    assert_eq!(verdict, Verdict::Illegal(RejectReason::WrongTargetKind));
}

#[test]
fn reflect_includes_1224_hull_edge_and_excludes_1225() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::SNIPER)]);
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("early Tormentor (15% reflect)");
    let (sven, sniper) = (world.seats[0].unit.unwrap(), world.seats[1].unit.unwrap());
    let hp_of = |w: &World, u: Entity| w.health.get(u).unwrap().hp.to_int();

    place_still(
        &mut world,
        sniper,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(2500, 0),
    );
    place_still(
        &mut world,
        sven,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(1224, 0),
    );
    let (sven_0, sniper_0) = (hp_of(&world, sven), hp_of(&world, sniper));
    world.hits.push_back(Hit::spell(
        Some(sniper),
        Some(Inflictor::Ability(AbilityId::SONIC_WAVE)),
        tormentor,
        120,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    world.step();
    assert_eq!(sven_0 - hp_of(&world, sven), 9);
    assert_eq!(sniper_0 - hp_of(&world, sniper), 9);

    for u in [sven, sniper] {
        world.health.get_mut(u).unwrap().hp = world.stats.get(u).unwrap().max_hp;
    }
    place_still(
        &mut world,
        sven,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(1225, 0),
    );
    let (sven_1, sniper_1) = (hp_of(&world, sven), hp_of(&world, sniper));
    world.hits.push_back(Hit::spell(
        Some(sniper),
        Some(Inflictor::Ability(AbilityId::SONIC_WAVE)),
        tormentor,
        120,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    world.step();
    assert_eq!(sven_1 - hp_of(&world, sven), 0);
    assert_eq!(sniper_1 - hp_of(&world, sniper), 18);
}

#[test]
fn reflect_counts_debuff_immune_hero_in_split_with_exact_typed_losses() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::SNIPER)]);
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("early Tormentor (15% reflect)");
    let (axe, sniper) = (world.seats[0].unit.unwrap(), world.seats[1].unit.unwrap());

    place_still(
        &mut world,
        sniper,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(2500, 0),
    );
    place_still(
        &mut world,
        axe,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(300, 0),
    );
    world.put_modifier(
        axe,
        Modifier::new(ModifierKind::SpellImmunity, Some(axe), None, Some(180)),
    );
    world.settle();
    let axe_max = world.stats.get(axe).unwrap().max_hp;
    let sniper_max = world.stats.get(sniper).unwrap().max_hp;
    let inf = Some(Inflictor::Ability(AbilityId::SONIC_WAVE));

    // 240 input × 15% ÷ two eligible heroes leaves an 18-point pre-mitigation share.
    // Sniper has 27 AGI (4.5 armor) and 15 INT (26.875% magic resistance).
    for (kind, expected, report) in [
        (DamageKind::Pure, Fixed::from_int(18), 18),
        (DamageKind::Physical, Fixed::from_ratio(1800, 127), 15),
        (DamageKind::Magical, Fixed::from_ratio(1053, 80), 14),
    ] {
        world.health.get_mut(sniper).unwrap().hp = sniper_max;
        world
            .hits
            .push_back(Hit::spell(Some(sniper), inf, tormentor, 240, kind, 10_000));
        let events = world.step();
        assert_eq!(world.health.get(axe).unwrap().hp, axe_max);
        assert_eq!(
            super::hero_harness::hits_on(&events, sniper).collect::<Vec<_>>(),
            [report]
        );
        let lost = sniper_max - world.health.get(sniper).unwrap().hp;
        assert!(
            (lost - expected).abs() <= Fixed::from_ratio(1, 1000),
            "{lost:?} vs {expected:?}"
        );
    }
    assert_eq!(tormentor_reflect_permille(15, 6), 675);
    assert_eq!(tormentor_reflect_permille(15, 10), 675);
}

#[test]
fn reflect_excludes_invulnerable_doubles_illusions_and_ignores_blade_mail() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::SNIPER),
        (Team::Dire, HeroId::LION),
    ]);
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("spawned");
    let [sven, axe, sniper] = [0, 1, 2].map(|i| world.seats[i].unit.unwrap());
    for (u, dx, dy) in [(sven, 300, 0), (axe, 0, 300), (sniper, 2000, 0)] {
        place_still(&mut world, u, TORMENTOR_DAY_CHASM - Vec2::from_ints(dx, dy));
    }
    let bm = bota_core::item_by_key("item_blade_mail").unwrap();
    super::hero_harness::give_item(&mut world, sven, SlotId(0), bm);
    assert!(world.use_item(sven, 0, Target::None, &mut Vec::new()));
    let invuln = ModifierKind::StatMod {
        effect: EffectId::CYCLONE,
        stackable: false,
        delta: StatDelta::ZERO,
        flags: ModFlags::INVULNERABLE.and(bota_core::ModFlags::UNDISPELLABLE),
    };
    world.put_modifier(axe, Modifier::new(invuln, Some(axe), None, Some(90)));
    let ill = world
        .spawn_illusion(IllusionSpec {
            owner: sven,
            template_unit: sven,
            pos: TORMENTOR_DAY_CHASM - Vec2::from_ints(250, 250),
            facing: Default::default(),
            dealt_bp: 5000,
            taken_bp: rules::NOMINAL_BP,
            item_potency: bota_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .expect("illusion");
    world.settle();
    let [sven_0, axe_0, sniper_0, ill_0] =
        [sven, axe, sniper, ill].map(|u| world.health.get(u).unwrap().hp.to_int());
    let shield_0 = shield_left(&world, tormentor);
    let inf = Some(Inflictor::Ability(AbilityId::SONIC_WAVE));
    world.hits.push_back(Hit::spell(
        Some(sniper),
        inf,
        tormentor,
        240,
        DamageKind::Pure,
        10_000,
    ));
    world.step();
    assert_eq!(sven_0 - world.health.get(sven).unwrap().hp.to_int(), 18);
    assert_eq!(sniper_0 - world.health.get(sniper).unwrap().hp.to_int(), 18);
    assert_eq!(world.health.get(axe).unwrap().hp.to_int(), axe_0);
    assert_eq!(ill_0 - world.health.get(ill).unwrap().hp.to_int(), 36);
    assert_eq!(shield_0 - shield_left(&world, tormentor), 240);
}

#[test]
fn death_rewards_credit_unreliable_gold_only_and_grant_shard_by_net_worth() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::LION),
        (Team::Radiant, HeroId::SNIPER),
        (Team::Dire, HeroId::PUDGE),
    ]);
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN + 120);
    let sven = world.seats[0].unit.unwrap();
    place_still(
        &mut world,
        sven,
        TORMENTOR_NIGHT_CHASM + Vec2::from_ints(2000, 0),
    );

    let snap = |w: &World| -> Vec<(i32, i32)> {
        (0..6)
            .map(|i| (reliable_of(w, i), w.seats[i].unreliable_gold()))
            .collect()
    };
    let s0 = snap(&world);
    slay_tormentor_as(&mut world, sven);
    let passive0 = reliable_of(&world, 5) - s0[5].0;
    for (i, &(r0, u0)) in s0.iter().take(5).enumerate() {
        assert!(!world.seats[i].upgrades.shard);
        assert_eq!(world.seats[i].unreliable_gold() - u0, 125);
        assert_eq!(reliable_of(&world, i) - r0, passive0);
    }

    for (i, bonus) in [(0, 5000), (1, 4000), (2, 3000)] {
        world.seats[i].earn_gold(bonus, GoldPool::Reliable);
    }
    let after_1 = world.clock() - world.schedule().horn;
    jump_to_after_horn(&mut world, after_1 + RESPAWN_TICKS);
    let s1 = snap(&world);
    slay_tormentor_as(&mut world, sven);
    let passive1 = reliable_of(&world, 5) - s1[5].0;
    let sharded: Vec<usize> = (0..5).filter(|&i| world.seats[i].upgrades.shard).collect();
    assert_eq!(sharded.len(), 1);
    let winner = sharded[0];
    assert!(winner == 3 || winner == 4);
    assert_eq!(world.seats[winner].unreliable_gold() - s1[winner].1, 0);
    for (i, &(r1, u1)) in s1.iter().take(5).enumerate().filter(|&(i, _)| i != winner) {
        assert_eq!(world.seats[i].unreliable_gold() - u1, 175);
        assert_eq!(reliable_of(&world, i) - r1, passive1);
    }
}

#[test]
fn death_rewards_grant_sole_dead_unsharded_hero_and_pay_415_unreliable_fallback() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::LION),
        (Team::Radiant, HeroId::SNIPER),
        (Team::Dire, HeroId::PUDGE),
    ]);
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN + 120);
    let (sven, sniper) = (world.seats[0].unit.unwrap(), world.seats[4].unit.unwrap());
    let dire = world.seats[5].unit.unwrap();
    place_still(
        &mut world,
        sven,
        TORMENTOR_NIGHT_CHASM + Vec2::from_ints(2000, 0),
    );
    world.kill_by_hp_removal(dire, sniper);
    assert!(!world.alive(sniper));

    world.tormentor.falls = 2;
    for seat in &mut world.seats[..4] {
        HeroUpgrade::Shard.grant(&mut seat.upgrades);
    }
    let u2: Vec<i32> = (0..5).map(|i| world.seats[i].unreliable_gold()).collect();
    slay_tormentor_as(&mut world, sven);
    assert!(world.seats[4].upgrades.shard);
    assert_eq!(world.seats[4].unreliable_gold() - u2[4], 0);
    for (i, &u) in u2.iter().enumerate().take(4) {
        assert_eq!(world.seats[i].unreliable_gold() - u, 225);
    }

    let after_3 = world.clock() - world.schedule().horn;
    jump_to_after_horn(&mut world, after_3 + RESPAWN_TICKS);
    let s3: Vec<(i32, i32)> = (0..6)
        .map(|i| (reliable_of(&world, i), world.seats[i].unreliable_gold()))
        .collect();
    slay_tormentor_as(&mut world, sven);
    let passive3 = reliable_of(&world, 5) - s3[5].0;
    for (i, &(r3, u3)) in s3.iter().take(5).enumerate() {
        assert_eq!(world.seats[i].unreliable_gold() - u3, ALL_SHARDED_GOLD);
        assert_eq!(reliable_of(&world, i) - r3, passive3);
    }
}

#[test]
fn greater_horn_is_unsellable_and_isolates_wave_rng_when_spawning_super_creeps() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
    let sven = world.seats[0].unit.unwrap();
    let slot_id = world.seats[0].slot;
    let horn = ItemStack::granted(ItemId::HORN_OF_BATTLE_GREATER, slot_id, world.tick, 1);
    world.inventory.get_mut(sven).unwrap().slots[6] = Some(horn);
    world.settle();

    let sell = Order::Sell { slot: ItemSlot(6) };
    assert_eq!(
        world.validate_order(slot_id, Some(wire_id(sven)), &sell),
        Err(RejectReason::Unsellable)
    );
    let use_horn = Order::Use {
        slot: ItemSlot(6),
        target: Target::None,
    };
    let view = world.view(Team::Radiant);
    let ctx = OrderContext::new(
        &view,
        &view.players[0],
        map_of(MapId(0)),
        world.rules,
        Catalogue::FULL,
        false,
    );
    assert_eq!(
        ctx.check(view.players[0].unit, use_horn, false),
        Verdict::Legal
    );

    let wave_before = world.rng.global_draws().nth(Purpose::Wave as usize);
    let cmd = Command {
        slot: slot_id,
        unit: Some(wire_id(sven)),
        order: use_horn,
        queue: false,
        seq: 1,
    };
    let events = world.advance_trusted(&[cmd]);
    assert_eq!(
        world.rng.global_draws().nth(Purpose::Wave as usize),
        wave_before
    );
    assert!(events.iter().any(|ev| matches!(
        ev.kind(),
        EventKind::ItemUsed {
            item: ItemId::HORN_OF_BATTLE_GREATER,
            ..
        }
    )));
    let supers: Vec<Entity> = world
        .entities
        .iter()
        .filter(|&e| {
            world.team.get(e) == Some(&Team::Radiant)
                && world.creep_tier.get(e) == Some(&CreepTier::Super)
        })
        .collect();
    assert_eq!(supers.len(), 15);
    for &e in &supers {
        let hp = world.stats.get(e).unwrap().max_hp.to_int();
        match world.kind.get(e).copied().unwrap() {
            UnitKind::CreepMelee | UnitKind::CreepFlagbearer => {
                assert_eq!(hp, 700)
            }
            UnitKind::CreepRanged => assert_eq!(hp, 475),
            UnitKind::CreepSiege => assert_eq!(hp, 935),
            other => panic!("unexpected unit kind {other:?}"),
        }
    }
}

#[test]
fn greater_horn_requires_all_six_enemy_barracks_down_before_spawning_mega_waves() {
    for (fallen, tier, hp) in [
        (5, CreepTier::Super, [700, 475, 935]),
        (6, CreepTier::Mega, [1270, 1015, 935]),
    ] {
        let mut world =
            dota_tormentor_world(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
        world.creeps_halted = true;
        let sven = world.seats[0].unit.unwrap();
        let slot_id = world.seats[0].slot;
        let dire_racks: Vec<Entity> = world
            .entities
            .iter()
            .filter(|&e| {
                world.team.get(e) == Some(&Team::Dire)
                    && world.kind.get(e) == Some(&UnitKind::Barracks)
            })
            .collect();
        assert_eq!(dire_racks.len(), 6);
        for &rax in &dire_racks[..fallen] {
            world.kill_by_hp_removal(sven, rax);
        }
        world.step();

        let horn = ItemStack::granted(ItemId::HORN_OF_BATTLE_GREATER, slot_id, world.tick, 1);
        world.inventory.get_mut(sven).unwrap().slots[6] = Some(horn);
        world.settle();
        assert!(world.use_item(sven, 6, Target::None, &mut Vec::new()));
        let wave: Vec<_> = world
            .creep_tier
            .iter()
            .filter(|&(unit, _)| world.team.get(unit) == Some(&Team::Radiant))
            .collect();
        assert_eq!(wave.len(), 15);
        for (unit, &actual) in wave {
            assert_eq!(actual, tier, "{fallen} enemy barracks down");
            let expected = match world.kind.get(unit).copied().unwrap() {
                UnitKind::CreepMelee | UnitKind::CreepFlagbearer => hp[0],
                UnitKind::CreepRanged => hp[1],
                UnitKind::CreepSiege => hp[2],
                other => panic!("unexpected unit kind {other:?}"),
            };
            assert_eq!(world.stats.get(unit).unwrap().max_hp.to_int(), expected);
        }
    }
}

#[test]
fn the_shining_pulses_every_6_ticks_for_10_seconds_and_clears_on_the_next_tick() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::AXE)]);
    world.creeps_halted = true;
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("spawned early");
    let sniper = world.seats[0].unit.unwrap();
    place_still(
        &mut world,
        sniper,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(1800, 0),
    );
    world.set_order(sniper, UnitOrder::Hold);
    let creep_pos = TORMENTOR_DAY_CHASM - Vec2::from_ints(470, 0);
    let creep = super::hero_harness::spawn_creep(&mut world, Team::Radiant, creep_pos);
    world.march.remove(creep);
    world.set_order(creep, UnitOrder::Hold);
    world.settle();

    let hp0 = world.health.get(creep).unwrap().hp;
    for _ in 0..36 {
        world.step();
    }
    assert_eq!(world.health.get(creep).unwrap().hp, hp0);
    assert!(!world.has_effect(tormentor, EffectId::MINIBOSS_RADIANCE));

    let inf = Some(Inflictor::Ability(AbilityId::SONIC_WAVE));
    world.hits.push_back(Hit::spell(
        Some(sniper),
        inf,
        tormentor,
        100,
        DamageKind::Pure,
        10_000,
    ));
    world.step();
    assert!(world.has_effect(tormentor, EffectId::MINIBOSS_RADIANCE));

    let mut pulse_ticks = Vec::new();
    let mut cleared_at = None;
    for t in 1..=330 {
        world.health.get_mut(creep).unwrap().hp = hp0;
        world.step();
        if world.health.get(creep).unwrap().hp < hp0 {
            pulse_ticks.push(t);
        }
        if cleared_at.is_none() && !world.has_effect(tormentor, EffectId::MINIBOSS_RADIANCE) {
            cleared_at = Some(t);
        }
    }
    let expected: Vec<u32> = (6..=300).step_by(6).collect();
    assert_eq!(pulse_ticks, expected);
    assert_eq!(cleared_at, Some(301));
}

#[test]
fn renewed_combat_keeps_the_shining_pulse_cadence() {
    let mut world =
        dota_tormentor_world(&[(Team::Radiant, HeroId::SNIPER), (Team::Dire, HeroId::AXE)]);
    world.creeps_halted = true;
    world.tormentor.spawned = true;
    world.tormentor.respawn_at = world.schedule().horn + 1;
    jump_to_after_horn(&mut world, 1);
    let tormentor = world.tormentor.unit.expect("spawned early");
    let sniper = world.seats[0].unit.unwrap();
    place_still(
        &mut world,
        sniper,
        TORMENTOR_DAY_CHASM - Vec2::from_ints(1800, 0),
    );
    world.set_order(sniper, UnitOrder::Hold);
    let creep_pos = TORMENTOR_DAY_CHASM - Vec2::from_ints(470, 0);
    let creep = super::hero_harness::spawn_creep(&mut world, Team::Radiant, creep_pos);
    world.march.remove(creep);
    world.set_order(creep, UnitOrder::Hold);
    world.settle();

    let hp0 = world.health.get(creep).unwrap().hp;
    let poke = Hit::spell(Some(sniper), None, tormentor, 1, DamageKind::Pure, 10_000);
    let mut pulse_ticks = Vec::new();
    for t in 0..=30 {
        if t % 4 == 0 {
            world.hits.push_back(poke);
        }
        world.health.get_mut(creep).unwrap().hp = hp0;
        world.step();
        if world.health.get(creep).unwrap().hp < hp0 {
            pulse_ticks.push(t);
        }
    }
    assert_eq!(pulse_ticks, [6, 12, 18, 24, 30]);
}

#[test]
fn the_shining_splits_10_every_6_ticks_within_1024u_and_hits_bkb_with_exact_mr() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::SVEN),
        (Team::Radiant, HeroId::AXE),
        (Team::Radiant, HeroId::LINA),
        (Team::Radiant, HeroId::LION),
        (Team::Dire, HeroId::SNIPER),
        (Team::Dire, HeroId::PUDGE),
    ]);
    world.creeps_halted = true;
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN + 120);
    let tormentor = world.tormentor.unit.expect("settled at NW chasm at 15:04");
    let [h999, h1024, h_bkb, h1025, poker, pudge] =
        [0, 1, 2, 3, 4, 5].map(|i| world.seats[i].unit.unwrap());
    let dists = [999, 1024, 510, 1025, 1800, 600];
    for (u, d) in [h999, h1024, h_bkb, h1025, poker, pudge]
        .into_iter()
        .zip(dists)
    {
        place_still(&mut world, u, TORMENTOR_NIGHT_CHASM + Vec2::from_ints(d, 0));
    }
    let creep_pos = TORMENTOR_NIGHT_CHASM + Vec2::from_ints(470, 0);
    let creep = super::hero_harness::spawn_creep(&mut world, Team::Radiant, creep_pos);
    world.march.remove(creep);
    world.set_order(creep, UnitOrder::Hold);
    let bkb = bota_core::item_by_key("item_black_king_bar").unwrap();
    super::hero_harness::give_item(&mut world, h_bkb, SlotId(2), bkb);
    world.settle();
    world.mana.get_mut(h_bkb).unwrap().mana = world.stats.get(h_bkb).unwrap().max_mana;
    assert!(world.use_item(h_bkb, 0, Target::None, &mut Vec::new()));
    let poke = Hit::spell(Some(poker), None, tormentor, 10, DamageKind::Pure, 10_000);
    world.hits.push_back(poke);
    world.step();
    for _ in 0..5 {
        world.step();
    }
    for u in [creep, h1024, h1025, h_bkb] {
        world.health.get_mut(u).unwrap().hp = world.stats.get(u).unwrap().max_hp;
    }
    let events = world.step();
    let lost = |u| world.stats.get(u).unwrap().max_hp - world.health.get(u).unwrap().hp;
    // Five recipients share the 10-point tick. The creep has no MR, Axe
    // resists 27.25%, and Lina resists 28.5% followed by Avatar’s 60%.
    for (unit, exact, reports) in [
        (creep, Fixed::from_int(2), &[2][..]),
        (h1024, Fixed::from_ratio(1455, 1000), &[2][..]),
        (h_bkb, Fixed::from_ratio(572, 1000), &[1][..]),
        (h1025, Fixed::ZERO, &[][..]),
    ] {
        assert_eq!(
            super::hero_harness::hits_on(&events, unit).collect::<Vec<_>>(),
            reports
        );
        assert!((lost(unit) - exact).abs() <= Fixed::from_ratio(1, 1000));
    }
}

#[test]
fn alleviation_heals_both_teams_2_25_pct_max_hp_within_924u_for_15_seconds() {
    let mut world = dota_tormentor_world(&[
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::LINA),
        (Team::Dire, HeroId::PUDGE),
    ]);
    world.creeps_halted = true;
    jump_to_after_horn(&mut world, SPAWN_AFTER_HORN + 120);
    let (sven_900, lina_924, pudge_925) = (
        world.seats[0].unit.unwrap(),
        world.seats[1].unit.unwrap(),
        world.seats[2].unit.unwrap(),
    );
    for (u, d) in [(sven_900, 900), (lina_924, 924), (pudge_925, 925)] {
        place_still(&mut world, u, TORMENTOR_NIGHT_CHASM + Vec2::from_ints(d, 0));
    }
    let base_sven_regen = world.stats.get(sven_900).unwrap().hp_regen;
    let base_lina_regen = world.stats.get(lina_924).unwrap().hp_regen;
    let base_pudge_regen = world.stats.get(pudge_925).unwrap().hp_regen;

    slay_tormentor_as(&mut world, sven_900);
    assert!(world.has_effect(sven_900, EffectId::MINIBOSS_ALLEVIATION_ACTIVE));
    assert!(world.has_effect(lina_924, EffectId::MINIBOSS_ALLEVIATION_ACTIVE));
    assert!(!world.has_effect(pudge_925, EffectId::MINIBOSS_ALLEVIATION_ACTIVE));

    let expected_add = |w: &World, u: Entity| Fixed {
        raw: (i64::from(w.stats.get(u).unwrap().max_hp.raw) * 2250 / (100_000 * 30)) as i32,
    };
    assert_eq!(
        world.stats.get(sven_900).unwrap().hp_regen - base_sven_regen,
        expected_add(&world, sven_900)
    );
    assert_eq!(
        world.stats.get(lina_924).unwrap().hp_regen - base_lina_regen,
        expected_add(&world, lina_924)
    );
    assert_eq!(
        world.stats.get(pudge_925).unwrap().hp_regen,
        base_pudge_regen
    );

    for _ in 0..450 {
        world.step();
    }
    assert!(world.has_effect(sven_900, EffectId::MINIBOSS_ALLEVIATION_ACTIVE));
    for _ in 0..16 {
        world.step();
    }
    assert!(!world.has_effect(sven_900, EffectId::MINIBOSS_ALLEVIATION_ACTIVE));
    assert!(!world.has_effect(lina_924, EffectId::MINIBOSS_ALLEVIATION_ACTIVE));
}

#[test]
fn state_hash_uses_0xb0_zero_default_and_covers_all_fields() {
    let hash_of = |s: &TormentorState| {
        let mut fnv = Fnv::new();
        s.state_hash(&mut fnv);
        fnv.done()
    };
    let empty_fnv = Fnv::new().done();
    assert_eq!(hash_of(&TormentorState::default()), empty_fnv);

    let active = TormentorState {
        spawned: true,
        unit: None,
        home: TORMENTOR_DAY_CHASM,
        pending_relocation: Some((TORMENTOR_NIGHT_CHASM, 27_102)),
        falls: 1,
        respawn_at: 36_000,
        last_cap: Fixed::from_int(4750),
        shield_frac: Fixed::from_ratio(1, 2),
        shining_left: 300,
        shining_pulse_in: 6,
        alleviations: [
            AlleviationZone {
                at: TORMENTOR_NIGHT_CHASM,
                ticks_left: 450,
            },
            AlleviationZone::default(),
        ],
    };
    let h0 = hash_of(&active);
    assert_ne!(h0, empty_fnv);
    let check = |mutate: fn(&mut TormentorState)| {
        let mut s = active;
        mutate(&mut s);
        assert_ne!(hash_of(&s), h0);
    };
    check(|s| s.spawned = false);
    check(|s| s.home = TORMENTOR_NIGHT_CHASM);
    check(|s| s.pending_relocation = None);
    check(|s| s.pending_relocation = Some((Vec2::ZERO, 27_102)));
    check(|s| s.pending_relocation = Some((TORMENTOR_NIGHT_CHASM, 27_103)));
    check(|s| s.falls = 2);
    check(|s| s.respawn_at = 36_001);
    check(|s| s.last_cap = Fixed::ZERO);
    check(|s| s.shield_frac = Fixed::ZERO);
    check(|s| s.shining_left = 299);
    check(|s| s.shining_pulse_in = 5);
    check(|s| s.alleviations[0].at = TORMENTOR_DAY_CHASM);
    check(|s| s.alleviations[0].ticks_left = 449);
}

#[test]
fn tormentor_shield_cap_minute_575_saturates_without_fixed_overflow() {
    let schedule = crate::game::World::new().schedule();
    let cap = tormentor_shield_cap_fixed(schedule.horn + 1_035_648, schedule);
    assert!(cap > Fixed::from_int(32_000));
}
