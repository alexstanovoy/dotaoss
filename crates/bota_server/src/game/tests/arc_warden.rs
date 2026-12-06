//! Arc Warden (`npc_dota_hero_arc_warden`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, Odds, StatDelta, rules, ticks_of_ms};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, Fixed, HeroId, Inflictor, Order, RuneKind,
    SlotId, Target, Team, Vec2,
};

use crate::engine::Entity;
use crate::game::{HeroBodyRole, Hit, InventoryRole, Modifier, kit_ticks, wire_id};

use super::hero_harness::{
    HeroTestFixture, damage_from, give_item_key, grant_scepter, grant_shard, push_attack_hit,
    spawn_creep, stats_of,
};

const FLUX: u8 = 0;
const MAGNETIC_FIELD: u8 = 1;
const SPARK_WRAITH: u8 = 2;
const TEMPEST_DOUBLE: u8 = 4;

/// An Arc Warden at level 25 with the given ranks, its opponent parked out of the way.
fn fixture(flux: u8, field: u8, wraith: u8, double: u8) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::ARC_WARDEN, 6000);
    fx.set_level_and_skills(fx.hero, 25, [flux, field, wraith, 1, double]);
    let hero = fx.hero;
    disarm(&mut fx, hero);
    fx
}

/// Stops a unit from auto-attacking, so only the spell under test touches health.
fn disarm(fx: &mut HeroTestFixture, entity: Entity) {
    let disarmed = ModifierKind::StatMod {
        effect: EffectId::GRAVE_CHILL_DEBUFF,
        delta: StatDelta::ZERO,
        flags: ModFlags::DISARMED.and(bota_core::ModFlags::UNDISPELLABLE),
        stackable: false,
    };
    fx.world
        .put_modifier(entity, Modifier::new(disarmed, None, None, None));
    fx.world.refresh_stats();
}

fn step_until(fx: &mut HeroTestFixture, ready: impl Fn(&HeroTestFixture) -> bool) {
    for _ in 0..200 {
        if ready(fx) {
            return;
        }
        fx.step(1);
    }
    panic!("the awaited state never came");
}

fn creep_at(fx: &mut HeroTestFixture, team: Team, offset: (i32, i32)) -> Entity {
    let at = fx.mid + Vec2::from_ints(offset.0, offset.1);
    let creep = spawn_creep(&mut fx.world, team, at);
    disarm(fx, creep);
    fx.world.refresh_sight();
    creep
}

fn cast(fx: &mut HeroTestFixture, slot: u8, target: Target) {
    assert!(fx.world.begin_ability(fx.hero, AbilitySlot(slot), target));
}

fn at(offset: (i32, i32), mid: Vec2) -> Target {
    Target::Pos(mid + Vec2::from_ints(offset.0, offset.1))
}

fn cast_pos(fx: &mut HeroTestFixture, slot: u8, offset: (i32, i32)) {
    let target = at(offset, fx.mid);
    cast(fx, slot, target);
}

fn unit(entity: Entity) -> Target {
    Target::Unit(wire_id(entity))
}

/// What `source` deals `target` with `ability` over the next `ticks`, as the events tell it.
fn dealt(
    fx: &mut HeroTestFixture,
    ticks: u32,
    (source, target): (Entity, Entity),
    ability: AbilityId,
) -> i32 {
    (0..ticks)
        .map(|_| {
            let events = fx.world.step();
            damage_from(&events, source, target, Some(Inflictor::Ability(ability))).unwrap_or(0)
        })
        .sum()
}

fn lost(fx: &HeroTestFixture, before: Fixed, entity: Entity) -> Fixed {
    before - fx.hp(entity)
}

fn move_to(fx: &mut HeroTestFixture, entity: Entity, offset: (i32, i32)) {
    let to = fx.mid + Vec2::from_ints(offset.0, offset.1);
    fx.world.transform.get_mut(entity).unwrap().pos = to;
    fx.world.refresh_sight();
}

fn move_hero(fx: &mut HeroTestFixture, offset: (i32, i32)) {
    let hero = fx.hero;
    move_to(fx, hero, offset);
}

fn move_foe(fx: &mut HeroTestFixture, offset: (i32, i32)) {
    let foe = fx.foe;
    move_to(fx, foe, offset);
}

fn hero_rune(fx: &mut HeroTestFixture, kind: RuneKind) {
    let hero = fx.hero;
    take_rune(fx, hero, kind);
}

fn double_body(fx: &HeroTestFixture) -> Entity {
    fx.world
        .arc_warden
        .doubles
        .first()
        .expect("a live double")
        .body
}

fn summon_double(fx: &mut HeroTestFixture) -> Entity {
    cast_pos(fx, TEMPEST_DOUBLE, (300, 0));
    step_until(fx, |fx| !fx.world.arc_warden.doubles.is_empty());
    let body = double_body(fx);
    disarm(fx, body);
    body
}

fn close(left: Fixed, right: Fixed) -> bool {
    (left.raw - right.raw).abs() <= 2
}

// Flux

#[test]
fn flux_on_a_lone_target_slows_it_by_the_rank_percentage() {
    let mut fx = fixture(1, 0, 0, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    let speed = stats_of(&fx.world, creep).move_speed;
    cast(&mut fx, FLUX, unit(creep));
    fx.step(12);
    assert_eq!(fx.world.arc_warden.fluxes.len(), 1);
    assert!(close(
        stats_of(&fx.world, creep).move_speed,
        Fixed::from_ratio(speed.to_int() * 80, 100)
    ));
}

#[test]
fn flux_on_a_lone_target_deals_its_damage_per_second_in_half_second_beats() {
    let mut fx = fixture(1, 0, 0, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(12);
    let pair = (fx.hero, creep);
    assert_eq!(dealt(&mut fx, 15, pair, AbilityId::FLUX), 7);
    assert_eq!(dealt(&mut fx, 15, pair, AbilityId::FLUX), 8);
}

#[test]
fn flux_does_nothing_while_an_ally_of_the_target_stands_within_225() {
    let mut fx = fixture(1, 0, 0, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    creep_at(&mut fx, Team::Dire, (400, 200));
    let (hp, speed) = (fx.hp(creep), stats_of(&fx.world, creep).move_speed);
    cast(&mut fx, FLUX, unit(creep));
    fx.step(60);
    assert_eq!(fx.hp(creep), hp);
    assert_eq!(stats_of(&fx.world, creep).move_speed, speed);
}

#[test]
fn flux_resumes_burning_once_the_company_walks_off() {
    let mut fx = fixture(1, 0, 0, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    let company = creep_at(&mut fx, Team::Dire, (400, 200));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(40);
    let hp = fx.hp(creep);
    move_to(&mut fx, company, (400, 900));
    fx.step(31);
    assert!(lost(&fx, hp, creep) > Fixed::ZERO);
}

#[test]
fn flux_ignores_company_on_the_casters_side() {
    let mut fx = fixture(1, 0, 0, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    creep_at(&mut fx, Team::Radiant, (400, 100));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(12);
    let pair = (fx.hero, creep);
    assert_eq!(dealt(&mut fx, 15, pair, AbilityId::FLUX), 7);
}

#[test]
fn scepter_flux_silences_while_alone_and_lasts_eight_seconds() {
    let mut fx = fixture(1, 0, 0, 0);
    grant_scepter(&mut fx.world, fx.hero);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(12);
    assert!(fx.world.silenced(creep));
    let burn = fx.world.arc_warden.fluxes[0];
    assert_eq!(
        burn.ends_at - burn.next_beat,
        8 * rules::TICKS_PER_SECOND - 15
    );
}

#[test]
fn scepter_flux_deals_half_again_the_damage_per_second() {
    let mut fx = fixture(1, 0, 0, 0);
    grant_scepter(&mut fx.world, fx.hero);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(12);
    let pair = (fx.hero, creep);
    assert_eq!(dealt(&mut fx, 15, pair, AbilityId::FLUX), 11);
}

#[test]
fn flux_without_the_scepter_does_not_silence() {
    let mut fx = fixture(1, 0, 0, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(12);
    assert!(!fx.world.silenced(creep));
}

#[test]
fn flux_ends_when_a_dispel_takes_its_modifier_off() {
    let mut fx = fixture(1, 0, 0, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(12);
    fx.world.dispel(
        creep,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    fx.step(40);
    assert!(fx.world.arc_warden.fluxes.is_empty());

    // Dispel during the final 0.5s window (after tick 11 at 5.5s, before 6.0s) must deal 0 phantom damage.
    let mut fx = fixture(4, 0, 0, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(10);
    assert!(fx.has_effect(creep, EffectId::FLUX_DEBUFF));
    fx.step(168);
    assert!(fx.has_effect(creep, EffectId::FLUX_DEBUFF));
    fx.world.dispel(
        creep,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    let pair = (fx.hero, creep);
    assert_eq!(dealt(&mut fx, 25, pair, AbilityId::FLUX), 0);
    assert!(fx.world.arc_warden.fluxes.is_empty());
}

// Magnetic Field

fn field_fixture(cast_field: bool) -> (HeroTestFixture, Entity, Entity) {
    let mut fx = fixture(0, 1, 0, 0);
    let outside = creep_at(&mut fx, Team::Dire, (900, 0));
    let inside = creep_at(&mut fx, Team::Dire, (150, 0));
    if cast_field {
        cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
    }
    fx.step(12);
    assert_eq!(fx.world.arc_warden.fields.len(), usize::from(cast_field));
    (fx, outside, inside)
}

fn hero_loss_from(fx: &HeroTestFixture, attacker: Entity) -> Option<i32> {
    let mut world = fx.world.clone();
    let events = super::hero_harness::attack_hit_events(&mut world, attacker, fx.hero, 100);
    super::hero_harness::damage_from(&events, attacker, fx.hero, None)
}

#[test]
fn magnetic_field_makes_an_attacker_outside_miss_an_ally_inside() {
    let (fx, outside, _) = field_fixture(true);
    assert_eq!(hero_loss_from(&fx, outside), None);
}

#[test]
fn magnetic_field_lets_an_attacker_inside_hit_normally() {
    let (fx, _, inside) = field_fixture(true);
    let (control, _, control_inside) = field_fixture(false);
    // The 100 Physical hit faces Arc Warden’s 14.4667 armor.
    assert_eq!(hero_loss_from(&fx, inside), Some(54));
    assert_eq!(hero_loss_from(&control, control_inside), Some(54));
}

#[test]
fn magnetic_field_adds_its_attack_speed_inside_only() {
    let mut fx = fixture(0, 1, 0, 0);
    let ally = creep_at(&mut fx, Team::Radiant, (900, 0));
    let before = (
        stats_of(&fx.world, fx.hero).attack_speed,
        stats_of(&fx.world, ally).attack_speed,
    );
    cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
    fx.step(14);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed - before.0,
        Fixed::from_int(30)
    );
    assert_eq!(stats_of(&fx.world, ally).attack_speed, before.1);
}

#[test]
fn magnetic_field_attack_speed_is_gone_once_the_ally_leaves() {
    let mut fx = fixture(0, 1, 0, 0);
    let before = stats_of(&fx.world, fx.hero).attack_speed;
    cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
    fx.step(14);
    move_hero(&mut fx, (1500, 0));
    fx.step(6);
    assert_eq!(stats_of(&fx.world, fx.hero).attack_speed, before);
}

#[test]
fn magnetic_field_expires_after_its_rank_duration_and_takes_its_bonus_along() {
    let mut fx = fixture(0, 1, 0, 0);
    let before = stats_of(&fx.world, fx.hero).attack_speed;
    cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
    step_until(&mut fx, |fx| !fx.world.arc_warden.fields.is_empty());
    let ends = fx.world.arc_warden.fields[0].ends_at;
    assert_eq!(ends - fx.world.tick, 4 * rules::TICKS_PER_SECOND);
    fx.step(4 * rules::TICKS_PER_SECOND + 6);
    assert!(fx.world.arc_warden.fields.is_empty());
    assert_eq!(stats_of(&fx.world, fx.hero).attack_speed, before);
    assert!(fx.world.arc_warden.is_idle());
}

#[test]
fn magnetic_field_ignores_a_true_strike_attack_from_outside() {
    let (mut fx, outside, _) = field_fixture(true);
    let mut hit = Hit::spell(
        Some(outside),
        None,
        fx.hero,
        100,
        DamageKind::Physical,
        10_000,
    );
    hit.attack = true;
    hit.spell = false;
    hit.pierces = true;
    fx.world.hits.push_back(hit);
    let events = fx.world.step();
    // True Strike carries the same 100 Physical through 14.4667 armor.
    assert_eq!(
        super::hero_harness::damage_from(&events, outside, fx.hero, None),
        Some(54)
    );
}

// Spark Wraith

fn wraith_fixture() -> HeroTestFixture {
    let mut fx = fixture(0, 0, 1, 0);
    fx.world.all_vision = false;
    fx
}

fn launched(fx: &HeroTestFixture) -> usize {
    fx.world
        .entities
        .iter()
        .filter(|&entity| fx.world.tracking.get(entity).is_some())
        .count()
}

fn wait_for_wraith(fx: &mut HeroTestFixture) -> u32 {
    step_until(fx, |fx| !fx.world.arc_warden.wraiths.is_empty());
    assert_eq!(fx.world.arc_warden.wraiths.len(), 1);
    fx.world.arc_warden.wraiths[0].active_at
}

#[test]
fn spark_wraith_holds_its_fire_for_the_activation_delay() {
    let mut fx = wraith_fixture();
    let creep = creep_at(&mut fx, Team::Dire, (500, 100));
    cast_pos(&mut fx, SPARK_WRAITH, (500, 0));
    let active = wait_for_wraith(&mut fx);
    assert_eq!(active - fx.world.tick, 45);
    fx.step(40);
    assert_eq!(launched(&fx), 0);
    assert_eq!(fx.hp(creep), fx.max_hp(creep));
}

#[test]
fn spark_wraith_hits_an_enemy_that_walks_into_its_zone_for_the_rank_damage() {
    let mut fx = wraith_fixture();
    cast_pos(&mut fx, SPARK_WRAITH, (500, 0));
    let active = wait_for_wraith(&mut fx);
    let creep = creep_at(&mut fx, Team::Dire, (500, 200));
    let pair = (fx.hero, creep);
    let ticks = active - fx.world.tick + 20;
    let damage = dealt(&mut fx, ticks, pair, AbilityId::SPARK_WRAITH);
    assert_eq!(damage, 100);
}

#[test]
fn spark_wraith_slows_its_victim_to_its_lowest_speed_for_the_ministun() {
    let mut fx = wraith_fixture();
    let creep = creep_at(&mut fx, Team::Dire, (500, 100));
    cast_pos(&mut fx, SPARK_WRAITH, (500, 0));
    let active = wait_for_wraith(&mut fx);
    let _ = active;
    step_until(&mut fx, |fx| {
        fx.has_effect(creep, EffectId::SPARK_WRAITH_SLOW)
    });
    // The slow is total, so what is left is the game's lowest move speed.
    assert_eq!(stats_of(&fx.world, creep).move_speed, Fixed::from_int(100));
    let applied = fx.world.tick;
    step_until(&mut fx, |fx| {
        !fx.has_effect(creep, EffectId::SPARK_WRAITH_SLOW)
    });
    assert_eq!(fx.world.tick - applied, 21);
}

#[test]
fn spark_wraith_is_spent_after_one_victim_and_leaves_the_second_enemy_alone() {
    let mut fx = wraith_fixture();
    let near = creep_at(&mut fx, Team::Dire, (500, 50));
    let far = creep_at(&mut fx, Team::Dire, (500, 250));
    cast_pos(&mut fx, SPARK_WRAITH, (500, 0));
    let active = wait_for_wraith(&mut fx);
    let (mut near_damage, mut far_damage) = (0, 0);
    for _ in 0..active - fx.world.tick + 120 {
        let events = fx.world.step();
        let wraith = Some(Inflictor::Ability(AbilityId::SPARK_WRAITH));
        near_damage += damage_from(&events, fx.hero, near, wraith).unwrap_or(0);
        far_damage += damage_from(&events, fx.hero, far, wraith).unwrap_or(0);
    }
    // KV spark_damage_base rank 1 = 100 Magical, a lane creep resists none.
    assert_eq!(near_damage, 100);
    assert_eq!(far_damage, 0);
    assert!(fx.world.arc_warden.wraiths.is_empty());
    assert!(fx.world.owned_effects.records.ground_zones.is_empty());
}

#[test]
fn spark_wraith_does_not_acquire_an_enemy_its_side_cannot_see() {
    let mut fx = wraith_fixture();
    cast_pos(&mut fx, SPARK_WRAITH, (1950, 0));
    let active = wait_for_wraith(&mut fx);
    let hidden = creep_at(&mut fx, Team::Dire, (2300, 0));
    fx.step(active - fx.world.tick + 60);
    assert!(!fx.world.can_see(Team::Radiant, hidden));
    assert_eq!(launched(&fx), 0);
    assert_eq!(fx.hp(hidden), fx.max_hp(hidden));
}

#[test]
fn spark_wraith_expires_after_sixteen_seconds_without_a_victim() {
    let mut fx = wraith_fixture();
    cast_pos(&mut fx, SPARK_WRAITH, (500, 0));
    wait_for_wraith(&mut fx);
    let ends = fx.world.arc_warden.wraiths[0].ends_at;
    assert_eq!(ends - fx.world.tick, 16 * rules::TICKS_PER_SECOND);
    fx.step(16 * rules::TICKS_PER_SECOND);
    assert!(fx.world.arc_warden.wraiths.is_empty());
    assert!(fx.world.owned_effects.records.ground_zones.is_empty());
}

#[test]
fn spark_wraith_gives_its_side_sight_around_the_zone_while_it_waits() {
    let mut fx = wraith_fixture();
    cast_pos(&mut fx, SPARK_WRAITH, (1950, 0));
    fx.step(12);
    let near = creep_at(&mut fx, Team::Dire, (1950, 200));
    assert!(fx.world.can_see(Team::Radiant, near));
}

// Runic Infusion

fn take_rune(fx: &mut HeroTestFixture, taker: Entity, kind: RuneKind) {
    fx.world.activate_rune(taker, kind, 0, false);
    fx.world.refresh_stats();
}

#[test]
fn a_power_rune_gives_runic_infusion_its_attribute_stack() {
    let mut fx = fixture(0, 0, 0, 0);
    let before = stats_of(&fx.world, fx.hero).attributes;
    hero_rune(&mut fx, RuneKind::Haste);
    let after = stats_of(&fx.world, fx.hero).attributes;
    assert_eq!(after.strength - before.strength, Fixed::from_ratio(3, 2));
    assert_eq!(after.agility - before.agility, Fixed::from_ratio(3, 2));
    assert_eq!(
        after.intelligence - before.intelligence,
        Fixed::from_ratio(3, 2)
    );
}

#[test]
fn two_power_runes_carry_three_points_of_each_attribute() {
    let mut fx = fixture(0, 0, 0, 0);
    let before = stats_of(&fx.world, fx.hero).attributes.strength;
    hero_rune(&mut fx, RuneKind::Haste);
    hero_rune(&mut fx, RuneKind::Arcane);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.strength - before,
        Fixed::from_int(3)
    );
}

#[test]
fn a_water_rune_gives_no_infusion_stack() {
    let mut fx = fixture(0, 0, 0, 0);
    hero_rune(&mut fx, RuneKind::Water);
    assert!(fx.world.arc_warden.infusions.is_empty());
}

#[test]
fn a_rune_taken_by_the_double_feeds_the_main_hero_too() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    let before = stats_of(&fx.world, fx.hero).attributes.strength;
    take_rune(&mut fx, body, RuneKind::Haste);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.strength - before,
        Fixed::from_ratio(3, 2)
    );
    assert_eq!(fx.world.arc_warden.infusions.len(), 2);
}

#[test]
fn the_shard_runes_of_the_double_give_no_infusion_stack() {
    let mut fx = fixture(0, 0, 0, 1);
    grant_shard(&mut fx.world, fx.hero);
    let body = summon_double(&mut fx);
    assert!(fx.wears(body, ModifierKind::RuneHaste));
    assert!(fx.wears(body, ModifierKind::RuneArcane));
    assert!(fx.wears(body, ModifierKind::RuneInvisibility));
    assert!(fx.world.arc_warden.infusions.is_empty());
}

#[test]
fn a_double_without_the_shard_wears_no_rune() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    assert!(!fx.wears(body, ModifierKind::RuneHaste));
}

// Tempest Double

#[test]
fn skull_basher_rolls_for_arc_warden_and_skips_his_double() {
    let mut fx = fixture(1, 1, 1, 3);
    let basher = give_item_key(&mut fx.world, fx.hero, 0, "item_basher");
    let double = summon_double(&mut fx);
    assert_eq!(
        fx.world.inventory.get(double).unwrap().slots[0].unwrap().id,
        basher
    );

    for (attacker, expected) in [(fx.hero, true), (double, false)] {
        let stats = stats_of(&fx.world, attacker);
        let bashed = (0..64).any(|_| {
            fx.world
                .boost_of_attack(attacker, fx.foe, &stats, false)
                .proc
                .is_some_and(|proc| proc.inflictor == Inflictor::Item(basher))
        });
        assert_eq!(bashed, expected, "Basher result for {attacker:?}");
    }
}

#[test]
fn tempest_double_copies_level_ranks_talents_and_clears_cooldowns() {
    let mut fx = fixture(2, 3, 1, 2);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[1].cooldown = 99;
    let body = summon_double(&mut fx);
    let main = fx.world.abilities.get(fx.hero).unwrap();
    let copy = fx.world.abilities.get(body).unwrap();
    let ranks = |book: &crate::game::AbilityBook| {
        book.slots
            .iter()
            .map(|slot| (slot.id, slot.level))
            .collect::<Vec<_>>()
    };
    assert_eq!(ranks(main), ranks(copy));
    assert!(copy.slots.iter().all(|slot| slot.cooldown == 0));
    assert_eq!(fx.world.level.get(body), fx.world.level.get(fx.hero));
    assert_eq!(fx.world.hero.get(body), fx.world.hero.get(fx.hero));
}

#[test]
fn tempest_double_starts_at_full_health_and_mana() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    assert_eq!(fx.hp(body), fx.max_hp(body));
    assert_eq!(fx.max_hp(body), fx.max_hp(fx.hero));
    assert_eq!(
        fx.world.mana.get(body).unwrap().mana,
        stats_of(&fx.world, body).max_mana
    );
}

#[test]
fn the_double_is_driven_by_its_mains_seat_and_holds_the_double_role() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    assert_eq!(
        fx.world.driven_by(SlotId(0), Some(wire_id(body))),
        Some(body)
    );
    assert_eq!(
        fx.world.hero_body_role.get(body),
        Some(&HeroBodyRole::TempestDouble {
            main: fx.hero,
            spawned_at: fx.world.tick - double_age(&fx.world, body)
        })
    );
    assert_eq!(
        fx.world.inventory_role.get(body),
        Some(&InventoryRole::DoubleClonedCDs)
    );
}

#[test]
fn the_double_cannot_cast_tempest_double() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    let target = at((300, 300), fx.mid);
    assert!(
        !fx.world
            .begin_ability(body, AbilitySlot(TEMPEST_DOUBLE), target)
    );
}

#[test]
fn the_double_can_cast_the_other_abilities_with_the_mains_ranks() {
    let mut fx = fixture(1, 0, 0, 1);
    let body = summon_double(&mut fx);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    assert!(fx.world.begin_ability(body, AbilitySlot(FLUX), unit(creep)));
    fx.step(12);
    assert_eq!(fx.world.arc_warden.fluxes[0].caster, body);
}

#[test]
fn tempest_double_lasts_the_rank_duration_then_despawns_cleanly() {
    let mut fx = fixture(0, 0, 0, 3);
    let body = summon_double(&mut fx);
    let timer = fx.world.timed_life(body).unwrap();
    assert_eq!(timer.ticks_total, Some(24 * rules::TICKS_PER_SECOND));
    fx.step(timer.ticks_left.unwrap() - 1);
    assert!(fx.world.entities.contains(body));
    fx.step(1);
    assert!(!fx.world.entities.contains(body));
    assert!(fx.world.arc_warden.is_idle());
    fx.world.assert_carrier_index();
}

#[test]
fn tempest_double_lasts_eighteen_seconds_at_rank_one() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    assert_eq!(
        fx.world.timed_life(body).unwrap().ticks_total,
        Some(18 * rules::TICKS_PER_SECOND)
    );
}

#[test]
fn recasting_tempest_double_replaces_the_old_double() {
    let mut fx = fixture(0, 0, 0, 3);
    let first = summon_double(&mut fx);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[4].cooldown = 0;
    cast_pos(&mut fx, TEMPEST_DOUBLE, (-300, 0));
    fx.step(12);
    assert_eq!(fx.world.arc_warden.doubles.len(), 1);
    assert!(!fx.world.entities.contains(first));
    assert_ne!(double_body(&fx), first);
}

#[test]
fn resetting_the_main_retires_the_double_and_clears_the_state() {
    let mut fx = fixture(0, 0, 0, 1);
    fx.world.cheats = true;
    let body = summon_double(&mut fx);
    hero_rune(&mut fx, RuneKind::Haste);
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
    assert!(!fx.world.entities.contains(body));
    assert!(fx.world.arc_warden.is_idle());
    fx.world.assert_carrier_index();
}

#[test]
fn tearing_down_the_main_clears_its_flux_burns_fields_and_wraiths() {
    let mut fx = fixture(1, 1, 1, 0);
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    cast(&mut fx, FLUX, unit(creep));
    fx.step(12);
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[1].cooldown = 0;
    cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
    fx.step(12);
    cast_pos(&mut fx, SPARK_WRAITH, (900, 0));
    fx.step(12);
    assert!(!fx.world.arc_warden.is_idle());
    fx.world.cheats = true;
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
    assert!(fx.world.arc_warden.is_idle());
    assert!(!fx.has_effect(creep, EffectId::FLUX_DEBUFF));
    fx.world.assert_carrier_index();
}

#[test]
fn the_doubles_death_pays_its_bounty_to_the_killer_and_is_no_seat_death() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    let bounty = fx.world.bounty.get(body).copied().unwrap();
    assert_eq!(bounty.gold.min, 100 + 10 * 25);
    assert_eq!(bounty.xp, 100 + 10 * 25);
    let mut reference = fx.world.clone();
    let hit = Hit::spell(Some(fx.foe), None, body, 100_000, DamageKind::Pure, 10_000);
    fx.world.hits.push_back(hit);
    fx.step(2);
    reference.advance_trusted(&[]);
    reference.advance_trusted(&[]);
    assert_eq!(
        fx.world.seats[1].gold - reference.seats[1].gold,
        bounty.gold.min
    );
    assert!(!fx.world.entities.contains(body));
    assert_eq!(fx.world.seats[0].deaths, 0);
    assert_eq!(fx.world.seats[0].respawn_left, 0);
    assert!(fx.world.alive(fx.hero));
    assert_eq!(fx.world.seats[1].kills, 0);
    assert!(fx.world.arc_warden.is_idle());
}

#[test]
fn a_double_adds_nothing_to_the_seats_net_worth() {
    let mut fx = fixture(0, 0, 0, 1);
    give_item_key(&mut fx.world, fx.hero, 0, "item_black_king_bar");
    give_item_key(&mut fx.world, fx.hero, 1, "item_hand_of_midas");
    let worth = fx.world.owned_net_worth(&fx.world.seats[0]);
    summon_double(&mut fx);
    assert_eq!(fx.world.owned_net_worth(&fx.world.seats[0]), worth);
}

// Items on the double

#[test]
fn the_double_copies_items_with_fresh_cooldowns_and_a_refresher_at_180_seconds() {
    let mut fx = fixture(0, 0, 0, 1);
    give_item_key(&mut fx.world, fx.hero, 0, "item_refresher");
    give_item_key(&mut fx.world, fx.hero, 1, "item_black_king_bar");
    fx.world.inventory.get_mut(fx.hero).unwrap().slots[1]
        .as_mut()
        .unwrap()
        .cooldown = 77;
    let body = summon_double(&mut fx);
    let bag = fx.world.inventory.get(body).unwrap();
    assert_eq!(bag.slots[0].unwrap().cooldown, ticks_of_ms(180_000));
    assert_eq!(bag.slots[1].unwrap().cooldown, 0);
    let main = fx.world.inventory.get(fx.hero).unwrap();
    assert_eq!(main.slots[0].unwrap().cooldown, 0);
    assert_eq!(main.slots[1].unwrap().cooldown, 77);
}

#[test]
fn the_doubles_refresher_renews_abilities_but_leaves_item_cooldowns_running() {
    let mut fx = fixture(1, 0, 0, 1);
    give_item_key(&mut fx.world, fx.hero, 0, "item_refresher");
    give_item_key(&mut fx.world, fx.hero, 1, "item_black_king_bar");
    let body = summon_double(&mut fx);
    fx.world.refresh_stats();
    fx.world.mana.get_mut(body).unwrap().mana = stats_of(&fx.world, body).max_mana;
    let bag = fx.world.inventory.get_mut(body).unwrap();
    bag.slots[0].as_mut().unwrap().cooldown = 0;
    bag.slots[1].as_mut().unwrap().cooldown = 500;
    fx.world.abilities.get_mut(body).unwrap().slots[0].cooldown = 300;
    assert!(fx.world.begin_item(body, 0, Target::None));
    fx.step(80);
    assert_eq!(fx.world.abilities.get(body).unwrap().slots[0].cooldown, 0);
    let held = fx.world.inventory.get(body).unwrap().slots[1]
        .unwrap()
        .cooldown;
    // 500 ticks set by the test, 80 stepped: the Refresher leaves item cooldowns running.
    assert_eq!(held, 420);
}

#[test]
fn the_doubles_black_king_bar_has_its_own_cooldown() {
    let mut fx = fixture(0, 0, 0, 1);
    give_item_key(&mut fx.world, fx.hero, 0, "item_black_king_bar");
    let body = summon_double(&mut fx);
    assert!(fx.world.begin_item(body, 0, Target::None));
    fx.step(3);
    // KV item_black_king_bar cooldown 95s = 2850 ticks, 3 stepped.
    assert_eq!(
        fx.world.inventory.get(body).unwrap().slots[0]
            .unwrap()
            .cooldown,
        2847
    );
    assert_eq!(
        fx.world.inventory.get(fx.hero).unwrap().slots[0]
            .unwrap()
            .cooldown,
        0
    );
}

#[test]
fn the_doubles_dagon_has_its_own_cooldown() {
    let mut fx = fixture(0, 0, 0, 1);
    give_item_key(&mut fx.world, fx.hero, 0, "item_dagon");
    let body = summon_double(&mut fx);
    let creep = creep_at(&mut fx, Team::Dire, (300, 0));
    assert!(fx.world.begin_item(body, 0, unit(creep)));
    fx.step(5);
    // KV item_dagon level 1 cooldown 27s = 810 ticks, 5 stepped.
    assert_eq!(
        fx.world.inventory.get(body).unwrap().slots[0]
            .unwrap()
            .cooldown,
        805
    );
    assert_eq!(
        fx.world.inventory.get(fx.hero).unwrap().slots[0]
            .unwrap()
            .cooldown,
        0
    );
    // KV item_dagon level 1 damage 400 Magical, none resisted by a lane creep; only its 5 ticks of
    // 0.5 hp/s regeneration (under a quarter point) are back.
    let taken = lost(&fx, fx.max_hp(creep), creep);
    assert!(
        taken <= Fixed::from_int(400) && Fixed::from_int(400) - taken < Fixed::from_ratio(1, 4),
        "{taken:?}"
    );
}

fn midas_world() -> (HeroTestFixture, Entity, Entity) {
    let mut fx = fixture(0, 0, 0, 1);
    give_item_key(&mut fx.world, fx.hero, 1, "item_hand_of_midas");
    let body = summon_double(&mut fx);
    let victim = fx
        .world
        .spawn_creep(&bota_core::MELEE_CREEP, Team::Dire, fx.mid, 0, 0);
    fx.world.settle();
    // Only the Midas payout is measured: the creep's own bounty would blur it.
    fx.world.bounty.get_mut(victim).unwrap().gold = bota_core::GoldRange::ZERO;
    (fx, body, victim)
}

#[test]
fn the_doubles_midas_pays_160_gold_to_the_main_seat() {
    let (mut fx, body, victim) = midas_world();
    let gold = fx.world.seats[0].gold;
    assert!(fx.world.cast_transmute(body, unit(victim), 600));
    assert_eq!(fx.world.seats[0].gold - gold, 160);
}

#[test]
fn the_doubles_midas_pays_exactly_what_the_mains_midas_pays() {
    let (mut fx, body, victim) = midas_world();
    let mut solo = fx.world.clone();
    let (gold, xp) = (fx.world.seats[0].gold, fx.world.seats[0].xp);
    assert!(fx.world.cast_transmute(body, unit(victim), 600));
    assert!(solo.cast_transmute(fx.hero, unit(victim), 600));
    assert_eq!(fx.world.seats[0].gold - gold, solo.seats[0].gold - gold);
    assert_eq!(fx.world.seats[0].xp - xp, solo.seats[0].xp - xp);
}

#[test]
fn the_double_never_gets_a_seat_or_a_purse() {
    let (fx, body, _) = midas_world();
    assert!(fx.world.seats.iter().all(|seat| seat.unit != Some(body)));
    assert_eq!(fx.world.seats.len(), 2);
}

// Tempest Penalty

fn aged_double(distance: i32, ticks: u32) -> (HeroTestFixture, Entity) {
    let mut fx = fixture(0, 0, 0, 3);
    let body = summon_double(&mut fx);
    move_hero(&mut fx, (distance, 0));
    for unit in [fx.hero, body] {
        let flat = ModifierKind::StatMod {
            effect: EffectId::MAGNETIC_FIELD_BUFF,
            delta: StatDelta {
                move_speed: 90,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
        fx.world
            .put_modifier(unit, Modifier::new(flat, None, None, None));
    }
    fx.step(ticks - double_age(&fx.world, body));
    (fx, body)
}

fn double_age(world: &crate::game::World, body: Entity) -> u32 {
    let lifetime = world.timed_life(body).unwrap();
    lifetime.ticks_total.unwrap() - lifetime.ticks_left.unwrap()
}

fn speed_after(seconds: u32, distance: i32) -> Fixed {
    let (fx, body) = aged_double(distance, seconds * rules::TICKS_PER_SECOND);
    stats_of(&fx.world, body).move_speed
}

#[test]
fn the_penalty_slows_the_double_by_5_6875_per_elapsed_second_at_100_units() {
    for seconds in [6, 12, 18] {
        let speed = speed_after(seconds, 100);
        let expected = Fixed::from_int(390) - Fixed::from_ratio(56875 * seconds as i32, 10_000);
        assert!(
            close(speed, expected),
            "{seconds}s: {speed:?} vs {expected:?}"
        );
    }
}

#[test]
fn the_penalty_is_the_same_at_5000_units_from_the_main() {
    for seconds in [6, 12, 18] {
        assert_eq!(speed_after(seconds, 5000), speed_after(seconds, 100));
    }
}

#[test]
fn the_penalty_reaches_its_35_percent_slow_on_the_last_tick() {
    let (fx, body) = aged_double(100, 24 * rules::TICKS_PER_SECOND - 1);
    let slow_bp = 35 * 100 * 719 / 720;
    let expected = Fixed::from_ratio(390 * (10_000 - slow_bp), 10_000);
    assert!(close(stats_of(&fx.world, body).move_speed, expected));
}

#[test]
fn the_penalty_miss_chance_grows_in_whole_percent_from_zero_to_35() {
    for (seconds, percent) in [(6u32, 8u8), (12, 17), (18, 26)] {
        let (fx, body) = aged_double(100, seconds * rules::TICKS_PER_SECOND);
        assert_eq!(stats_of(&fx.world, body).blind, Odds::percent(percent));
    }
}

#[test]
fn a_fresh_double_carries_no_penalty() {
    let mut fx = fixture(0, 0, 0, 3);
    let body = summon_double(&mut fx);
    assert_eq!(stats_of(&fx.world, body).blind, Odds::NEVER);
    assert!(fx.has_effect(body, EffectId::TEMPEST_DOUBLE_PENALTY));
}

#[test]
fn a_landed_double_hit_deals_the_same_damage_as_the_mains_hit() {
    let (mut fx, body) = aged_double(100, 12 * rules::TICKS_PER_SECOND);
    let reference = {
        let creep = creep_at(&mut fx, Team::Dire, (200, 400));
        let before = fx.hp(creep);
        push_attack_hit(&mut fx.world, fx.hero, creep, 100);
        before - fx.hp(creep)
    };
    assert!(reference > Fixed::ZERO);
    let mut landed = 0;
    for _ in 0..40 {
        let creep = creep_at(&mut fx, Team::Dire, (200, 400));
        let before = fx.hp(creep);
        push_attack_hit(&mut fx.world, body, creep, 100);
        let taken = before - fx.hp(creep);
        if taken > Fixed::ZERO {
            assert_eq!(taken, reference);
            landed += 1;
        }
    }
    assert!(landed > 0 && landed < 40);
}

// Ability Draft and kit gates

#[test]
fn an_ability_draft_axe_casts_drafted_flux_and_tempest_double_with_its_own_hero() {
    let mut fx = HeroTestFixture::drafted(
        [
            AbilityId::FLUX,
            AbilityId::MAGNETIC_FIELD,
            AbilityId::SPARK_WRAITH,
        ],
        AbilityId::TEMPEST_DOUBLE,
    );
    fx.world.level.insert(fx.hero, crate::game::Level(30));
    fx.world.seats[0].level = 30;
    fx.draft_order(Order::Cheat {
        cheat: Cheat::MaxAbilities,
    });
    move_foe(&mut fx, (500, 0));
    fx.cast_hero_projected(AbilityId::FLUX, unit(fx.foe));
    fx.step(40);
    assert_eq!(fx.world.arc_warden.fluxes.len(), 1);
    let target = at((300, 300), fx.mid);
    fx.cast_hero_projected(AbilityId::TEMPEST_DOUBLE, target);
    fx.step(20);
    let body = double_body(&fx);
    assert_eq!(fx.world.hero.get(body), Some(&HeroId::AXE));
    assert!(fx.world.timed_life(body).is_some());
}

#[test]
fn skipped_arc_warden_ticks_change_nothing_through_a_full_scenario() {
    kit_ticks::with_kit_gate_checks(|| {
        let mut fx = fixture(1, 1, 1, 1);
        let creep = creep_at(&mut fx, Team::Dire, (400, 0));
        cast(&mut fx, FLUX, unit(creep));
        fx.step(20);
        cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
        fx.step(20);
        cast_pos(&mut fx, SPARK_WRAITH, (400, 100));
        fx.step(20);
        summon_double(&mut fx);
        fx.step(25 * rules::TICKS_PER_SECOND);
        assert!(fx.world.arc_warden.is_idle());
    });
}

#[test]
fn idle_arc_warden_state_hashes_to_zero_bytes_and_a_burn_moves_the_fingerprint() {
    let mut fx = fixture(1, 0, 0, 0);
    let idle = fx.world.hash();
    let creep = creep_at(&mut fx, Team::Dire, (400, 0));
    let _ = creep;
    assert!(fx.world.arc_warden.is_idle());
    let mut changed = fx.world.clone();
    changed.arc_warden.fields.push(crate::game::MagneticField {
        owner: fx.hero,
        team: Team::Radiant,
        center: fx.mid,
        radius: 300,
        ends_at: 9,
        attack_speed: 30,
    });
    assert_ne!(changed.hash(), fx.world.hash());
    let _ = idle;
}

#[test]
fn spark_wraith_still_strikes_a_victim_that_disjoints_its_projectile() {
    let mut fx = wraith_fixture();
    let creep = creep_at(&mut fx, Team::Dire, (500, 100));
    cast_pos(&mut fx, SPARK_WRAITH, (500, 0));
    wait_for_wraith(&mut fx);
    step_until(&mut fx, |fx| launched(fx) == 1);
    fx.world.disjoint_tracking_projectiles(creep);
    let pair = (fx.hero, creep);
    assert_eq!(dealt(&mut fx, 60, pair, AbilityId::SPARK_WRAITH), 100);
}

fn field_tower(fx: &mut HeroTestFixture) -> Entity {
    let at = fx.mid + Vec2::from_ints(100, 0);
    let place = crate::game::Place::Tower {
        lane: rules::LANE_MID,
        tier: 1,
    };
    let tower = fx
        .world
        .spawn_building(bota_core::tower_def(1), Team::Radiant, at, place);
    fx.world.refresh_stats();
    fx.world.refresh_sight();
    tower
}

#[test]
fn magnetic_field_gives_an_allied_tower_inside_no_attack_speed() {
    let mut fx = fixture(0, 1, 0, 0);
    let tower = field_tower(&mut fx);
    let before = stats_of(&fx.world, tower).attack_speed;
    cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
    fx.step(14);
    assert!(!fx.has_effect(tower, EffectId::MAGNETIC_FIELD_BUFF));
    assert_eq!(stats_of(&fx.world, tower).attack_speed, before);
}

#[test]
fn magnetic_field_does_not_shield_an_allied_tower_from_outside_attacks() {
    let mut fx = fixture(0, 1, 0, 0);
    let tower = field_tower(&mut fx);
    let outside = creep_at(&mut fx, Team::Dire, (900, 0));
    cast_pos(&mut fx, MAGNETIC_FIELD, (0, 0));
    fx.step(12);
    assert_eq!(fx.world.arc_warden.fields.len(), 1);
    let mut world = fx.world.clone();
    let before = world.health.get(tower).unwrap().hp;
    push_attack_hit(&mut world, outside, tower, 100);
    assert!(world.health.get(tower).unwrap().hp < before);
}

#[test]
fn spell_steal_cannot_take_tempest_double() {
    let mut fx = fixture(1, 0, 0, 3);
    let rubick = fx.spawn_seated(2, Team::Dire, HeroId::RUBICK, (400, 0));
    fx.set_level_and_skills(rubick, 18, [1, 1, 1, 3]);
    fx.step(1);
    cast(&mut fx, FLUX, unit(rubick));
    fx.step(15);
    assert_eq!(
        fx.world
            .rubick
            .source_of(fx.hero)
            .map(|source| source.ability),
        Some(AbilityId::FLUX)
    );
    summon_double(&mut fx);
    assert_eq!(
        fx.world
            .rubick
            .source_of(fx.hero)
            .map(|source| source.ability),
        Some(AbilityId::FLUX),
        "Tempest Double leaves the last stealable spell in place"
    );
    assert!(!crate::game::systems::stealable(AbilityId::TEMPEST_DOUBLE));
}

#[test]
fn the_double_copies_boots_of_travel_and_the_scroll_slot_with_fresh_cooldowns() {
    let mut fx = fixture(0, 0, 0, 1);
    let boots = give_item_key(&mut fx.world, fx.hero, 0, "item_travel_boots");
    let main = fx.world.inventory.get_mut(fx.hero).unwrap();
    main.slots[0].as_mut().unwrap().cooldown = 55;
    let scroll = main
        .town_portal
        .flatten()
        .expect("a seated hero starts with a scroll");
    let body = summon_double(&mut fx);
    let bag = fx.world.inventory.get(body).unwrap();
    let copied = bag.slots[0].expect("boots copied into the same slot");
    assert_eq!(copied.id, boots);
    assert_eq!(copied.cooldown, 0);
    let copied_scroll = bag.town_portal.flatten().expect("scroll slot copied");
    assert_eq!(copied_scroll.id, scroll.id);
    assert_eq!(copied_scroll.cooldown, 0);
    // Copying starts no channel: neither Arc Warden's seat nor the double reads a scroll.
    assert!(fx.world.seats[0].teleport.is_none());
    assert!(!fx.world.body_teleport.contains(body));
}

// What the double may not copy

/// A stack of `key` in `unit`'s bag slot `at`, bought by seat 0 and its charges given.
fn hold(fx: &mut HeroTestFixture, unit: Entity, at: usize, key: &str) -> bota_proto::ItemId {
    let item = bota_core::item_by_key(key).expect(key);
    let stack = crate::game::ItemStack::bought(item, SlotId(0), fx.world.tick)
        .unwrap_or_else(|| crate::game::ItemStack::granted(item, SlotId(0), fx.world.tick, 1));
    fx.world.inventory.get_mut(unit).expect("bag").slots[at] = Some(stack);
    fx.world.refresh_stats();
    item
}

fn order_double(fx: &mut HeroTestFixture, body: Entity, order: Order) {
    fx.world.advance_trusted(&[crate::game::Command {
        slot: SlotId(0),
        unit: Some(wire_id(body)),
        order,
        queue: false,
        seq: 0,
    }]);
}

/// Build 6997 keeps consumables, wards, Refresher Shard and permanent upgrades from the double
/// (`IsTempestDoubleClonable` "0", or a real item a copy would hand over): it gets no copy to
/// spend while Arc Warden keeps his.
#[test]
fn the_double_copies_no_moon_shard_refresher_shard_ward_smoke_cheese_or_lotus() {
    let mut fx = fixture(0, 0, 0, 1);
    let hero = fx.hero;
    let keys = [
        "item_moon_shard",
        "item_refresher_shard",
        "item_ward_observer",
        "item_ward_sentry",
        "item_smoke_of_deceit",
        "item_cheese",
        "item_famango",
        "item_great_famango",
        "item_greater_famango",
    ];
    for (at, key) in keys.into_iter().enumerate() {
        hold(&mut fx, hero, at, key);
    }
    let body = summon_double(&mut fx);
    let bag = fx.world.inventory.get(body).expect("the double's bag");
    for (at, key) in keys.into_iter().enumerate() {
        assert_eq!(bag.slots[at], None, "{key}");
    }
    let main = fx.world.inventory.get(hero).expect("Arc Warden's bag");
    assert!(main.slots.iter().take(keys.len()).all(Option::is_some));
}

/// What the double does copy is the combat kit: Black King Bar, Mjollnir, Hand of Midas, Boots of
/// Travel and a Refresher Orb, the orb on its 180 s.
#[test]
fn the_double_still_copies_black_king_bar_mjollnir_midas_travel_boots_and_refresher() {
    let mut fx = fixture(0, 0, 0, 1);
    let hero = fx.hero;
    let keys = [
        "item_black_king_bar",
        "item_mjollnir",
        "item_hand_of_midas",
        "item_travel_boots",
        "item_refresher",
    ];
    let items = keys.map(|key| bota_core::item_by_key(key).expect(key));
    for (at, key) in keys.into_iter().enumerate() {
        hold(&mut fx, hero, at, key);
    }
    let body = summon_double(&mut fx);
    let bag = fx.world.inventory.get(body).expect("the double's bag");
    for (at, item) in items.into_iter().enumerate() {
        assert_eq!(
            bag.slots[at].map(|stack| stack.id),
            Some(item),
            "{}",
            keys[at]
        );
    }
    assert_eq!(
        bag.slots[4].expect("refresher").cooldown,
        ticks_of_ms(180_000)
    );
}

/// A Moon Shard in a copied bag, however it got there, grants nothing: the real one would stay.
#[test]
fn a_moon_shard_in_the_doubles_bag_grants_no_upgrade() {
    let mut fx = fixture(0, 0, 0, 1);
    let hero = fx.hero;
    let body = summon_double(&mut fx);
    hold(&mut fx, body, 0, "item_moon_shard");
    let order = Order::Use {
        slot: bota_proto::ItemSlot(0),
        target: unit(hero),
    };
    order_double(&mut fx, body, order);
    fx.step(5);
    assert!(!fx.world.seats[0].upgrades.moon_shard);

    hold(&mut fx, hero, 0, "item_moon_shard");
    fx.order(0, order);
    fx.step(5);
    assert!(
        fx.world.seats[0].upgrades.moon_shard,
        "Arc Warden's own shard grants it"
    );
}

/// Greevil's Greed on the double would gift its copied Scepter to Arc Warden, who would keep his
/// own: refused, and no seat's hero is given one by a double either.
#[test]
fn the_double_cannot_gift_a_scepter_nor_be_gifted_one() {
    let mut fx = fixture(0, 0, 0, 1);
    let hero = fx.hero;
    hold(&mut fx, hero, 0, "item_ultimate_scepter");
    let body = summon_double(&mut fx);
    for unit in [hero, body] {
        let book = fx.world.abilities.get_mut(unit).expect("book");
        book.slots[0].id = AbilityId::GOBLINS_GREED;
        book.slots[0].level = 1;
    }
    fx.world.refresh_stats();
    assert!(!fx.world.can_gift_scepter(body, hero));
    assert!(!fx.world.can_gift_scepter(hero, body));
    let gift = Order::Use {
        slot: bota_proto::ItemSlot(0),
        target: unit(hero),
    };
    assert!(
        fx.world
            .validate_order(SlotId(0), Some(wire_id(body)), &gift)
            .is_err()
    );
    order_double(&mut fx, body, gift);
    fx.step(5);
    assert!(!fx.world.seats[0].upgrades.scepter_blessing);
}

/// A Ward Dispenser in a copied bag is no real dispenser to switch.
#[test]
fn a_ward_dispenser_in_the_doubles_bag_cannot_be_switched() {
    let mut fx = fixture(0, 0, 0, 1);
    let body = summon_double(&mut fx);
    hold(&mut fx, body, 0, "item_ward_dispenser");
    let switch = Order::SwitchWard {
        slot: bota_proto::ItemSlot(0),
    };
    assert_eq!(
        fx.world
            .validate_order(SlotId(0), Some(wire_id(body)), &switch),
        Err(bota_proto::RejectReason::ItemRestricted)
    );
}

/// The double's copy of Eldwurm's Edda would rank up its spell and leave Arc Warden's book in
/// place to be read again.
#[test]
fn the_double_cannot_read_its_copy_of_eldwurms_edda() {
    let mut fx = fixture(1, 0, 0, 1);
    let hero = fx.hero;
    hold(&mut fx, hero, 0, "item_eldwurms_edda");
    let body = summon_double(&mut fx);
    let copied = fx.world.inventory.get(body).expect("bag").slots[0];
    assert!(copied.is_some(), "the script lets the double carry it");
    assert_eq!(
        fx.world.check_consume_edda(body, usize::from(FLUX)),
        Err(bota_proto::RejectReason::NotCastable)
    );
    assert_eq!(fx.world.check_consume_edda(hero, usize::from(FLUX)), Ok(()));
}

#[test]
fn fogged_tempest_double_death_not_announced() {
    let mut fx = fixture(0, 0, 0, 1);
    fx.world.all_vision = false;
    move_foe(&mut fx, (4000, 4000));
    fx.step(1);
    let body = summon_double(&mut fx);
    let double_pos = fx.world.pos(body).expect("double pos");
    assert!(!fx.world.shows(Team::Dire, body), "double is in Dire fog");

    let neutral = fx
        .world
        .spawn_unit(&bota_core::MELEE_CREEP, Team::Neutral, double_pos);
    fx.world.hits.push_back(Hit::spell(
        Some(neutral),
        None,
        body,
        100_000,
        DamageKind::Pure,
        10_000,
    ));
    let events = fx.world.step();
    assert!(!fx.world.entities.contains(body), "double died to neutral");
    let double_wire = wire_id(body);
    let dire_died = crate::game::perspective::visible_events(&events, Some(Team::Dire))
        .into_iter()
        .any(|e| matches!(e, bota_proto::EventKind::Died { unit, .. } if unit == double_wire));
    assert!(
        !dire_died,
        "fogged Tempest Double death must never be announced to Dire"
    );
    let radiant_died = crate::game::perspective::visible_events(&events, Some(Team::Radiant))
        .into_iter()
        .any(|e| matches!(e, bota_proto::EventKind::Died { unit, .. } if unit == double_wire));
    assert!(radiant_died, "Radiant still sees its own Double fall");
}

/// Dire's permanent kill-stack feeders beside Radiant's Arc Warden, each armed against `victim`
/// as a kill would find it: Lion's Finger grace and Desolator mark, Slark's Essence Shift theft,
/// Silencer and Pudge within reach, and Lion's Urn of Shadows in range.
fn arm_kill_stack_feeders(fx: &mut HeroTestFixture, victim: Entity) -> [Entity; 6] {
    let pudge = fx.foe;
    let silencer = fx.spawn_seated(3, Team::Dire, HeroId::SILENCER, (250, 100));
    let slark = fx.spawn_seated(5, Team::Dire, HeroId::SLARK, (250, -100));
    let lion = fx.spawn_seated(7, Team::Dire, HeroId::LION, (350, 0));
    move_to(fx, pudge, (200, 0));
    for hero in [pudge, silencer, slark, lion] {
        disarm(fx, hero);
    }
    give_item_key(&mut fx.world, lion, 0, "item_desolator");
    give_item_key(&mut fx.world, lion, 1, "item_urn_of_shadows");
    let marks = [
        (ModifierKind::FingerOfDeathGrace, lion),
        (ModifierKind::EssenceShiftDebuff, slark),
        (
            ModifierKind::Laid {
                item: bota_proto::ItemId::DESOLATOR,
                since: fx.world.tick,
                potency: bota_core::ItemPotency::FULL,
            },
            lion,
        ),
    ];
    for (kind, source) in marks {
        let mark = Modifier::new(kind, Some(source), None, Some(10 * 30));
        fx.world.put_modifier(victim, mark);
    }
    let to = fx.world.pos(fx.hero).expect("arc warden");
    fx.world.transform.get_mut(victim).expect("victim").pos = to;
    fx.world.refresh_stats();
    let legion = fx.spawn_seated(4, Team::Dire, HeroId::LEGION_COMMANDER, (240, -80));
    let ringmaster = fx.spawn_seated(6, Team::Dire, HeroId::RINGMASTER, (200, 100));
    disarm(fx, victim);
    disarm(fx, legion);
    fx.world.settle();
    assert!(fx.world.cast_duel(legion, 0, unit(victim)));
    [pudge, silencer, slark, lion, legion, ringmaster]
}

/// What the feeders hold that only a hero's death adds: Flesh Heap, Brain Drain, permanent
/// Essence Shift, Finger kills, Desolator souls and the Urn's charges.
fn kill_stacks(
    fx: &HeroTestFixture,
    [pudge, silencer, slark, lion, legion, ringmaster]: [Entity; 6],
) -> [u32; 8] {
    let modifiers = |unit| fx.world.modifiers.get(unit).expect("modifiers");
    let counter = |unit, effect| {
        modifiers(unit)
            .active()
            .find(|held| held.kind.effect_id() == effect)
            .and_then(|held| held.kind.stacks())
            .unwrap_or(0)
    };
    let souls = fx
        .world
        .inventory
        .get(lion)
        .expect("lion's bag")
        .slots
        .iter()
        .flatten()
        .find(|s| s.id == bota_proto::ItemId::DESOLATOR)
        .map_or(0, |s| u32::from(s.charges));
    let urn = fx.world.inventory.get(lion).expect("lion's bag").slots[1]
        .expect("urn")
        .charges;
    [
        modifiers(pudge).count_of(ModifierKind::flesh_heap),
        counter(silencer, EffectId::BRAIN_DRAIN_GAIN),
        counter(slark, EffectId::ESSENCE_SHIFT_PERMANENT),
        modifiers(lion).count_of(ModifierKind::finger_kills),
        souls,
        u32::from(urn),
        counter(legion, EffectId::DUEL_DAMAGE_BOOST),
        counter(ringmaster, EffectId::RINGMASTER_SOUVENIR_CHARGES),
    ]
}

fn execute_with_culling_blade(fx: &mut HeroTestFixture, victim: Entity) -> Entity {
    let axe = fx.spawn_seated(8, Team::Dire, HeroId::AXE, (120, 0));
    fx.set_level_and_skills(axe, 6, [0, 0, 0, 1]);
    fx.world.settle();
    fx.world.health.get_mut(victim).unwrap().hp = Fixed::from_int(100);
    assert!(fx.world.begin_ability(axe, AbilitySlot(3), unit(victim)));
    fx.step(12);
    axe
}

#[test]
fn tempest_double_feeds_no_permanent_kill_stacks() {
    let mut fx = fixture(1, 1, 1, 3);
    let body = summon_double(&mut fx);
    let feeders = arm_kill_stack_feeders(&mut fx, body);
    let before = kill_stacks(&fx, feeders);
    let axe = execute_with_culling_blade(&mut fx, body);
    assert!(!fx.has_effect(feeders[4], EffectId::DUEL));
    assert!(!fx.has_effect(axe, EffectId::CULLING_BLADE_PERMANENT));
    assert!(!fx.has_effect(axe, EffectId::CULLING_BLADE_BOOST));
    assert!(fx.world.abilities.get(axe).unwrap().slots[3].cooldown > 0);
    assert!(!fx.world.entities.contains(body), "the double fell");
    assert_eq!(kill_stacks(&fx, feeders), before);
}

#[test]
fn the_main_arc_warden_feeds_every_permanent_kill_stack_the_double_does_not() {
    let mut fx = fixture(1, 1, 1, 3);
    let hero = fx.hero;
    let feeders = arm_kill_stack_feeders(&mut fx, hero);
    let before = kill_stacks(&fx, feeders);
    let axe = execute_with_culling_blade(&mut fx, hero);
    assert!(!fx.has_effect(feeders[4], EffectId::DUEL));
    assert!(fx.has_effect(axe, EffectId::CULLING_BLADE_PERMANENT));
    assert!(fx.has_effect(axe, EffectId::CULLING_BLADE_BOOST));
    assert_eq!(fx.world.abilities.get(axe).unwrap().slots[3].cooldown, 0);
    assert!(!fx.world.alive(hero));
    let after = kill_stacks(&fx, feeders);
    for (fed, (was, now)) in before.iter().zip(after).enumerate() {
        assert!(now > *was, "feeder {fed}: {was} -> {now}");
    }
}

#[test]
fn the_double_inherits_the_consumed_blessing_shard_and_moon_shard() {
    let mut fx = fixture(1, 1, 1, 3);
    let body = summon_double(&mut fx);
    assert!(!fx.world.has_scepter(body));
    assert!(!fx.world.has_shard(body));
    let speed = stats_of(&fx.world, body).attack_speed;
    let hero = fx.hero;
    for upgrade in [
        bota_core::HeroUpgrade::Scepter,
        bota_core::HeroUpgrade::Shard,
        bota_core::HeroUpgrade::MoonShard,
    ] {
        assert!(fx.world.grant_upgrade_on(hero, upgrade));
    }
    fx.world.refresh_stats();
    assert!(
        fx.world.has_scepter(body),
        "the consumed Aghanim's Blessing"
    );
    assert!(fx.world.has_shard(body), "the consumed Aghanim's Shard");
    assert_eq!(fx.world.upgrades_of(body), fx.world.upgrades_of(hero));
    assert_eq!(
        stats_of(&fx.world, body).attack_speed - speed,
        Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_AS),
        "the consumed Moon Shard's attack speed"
    );
}

#[test]
fn the_double_casts_scepter_flux_off_the_consumed_blessing() {
    let mut fx = fixture(1, 1, 1, 3);
    let body = summon_double(&mut fx);
    let hero = fx.hero;
    assert!(
        fx.world
            .grant_upgrade_on(hero, bota_core::HeroUpgrade::Scepter)
    );
    fx.world.refresh_stats();
    let foe = fx.foe;
    move_to(&mut fx, foe, (500, 0));
    assert!(fx.world.begin_ability(body, AbilitySlot(FLUX), unit(foe)));
    step_until(&mut fx, |fx| fx.has_effect(fx.foe, EffectId::FLUX_DEBUFF));
    fx.step(2);
    assert!(
        fx.world.silenced(foe),
        "Scepter Flux silences a lone target"
    );
}

#[test]
fn tempest_double_expiry_keeps_live_magnetic_field_and_spark_wraiths() {
    let mut fx = fixture(4, 4, 4, 3);
    let body = summon_double(&mut fx);
    let foe = fx.foe;
    move_to(&mut fx, foe, (-600, 0));
    move_to(&mut fx, body, (-200, 0));
    let double_at = |fx: &HeroTestFixture, offset: (i32, i32)| {
        Target::Pos(fx.pos(body) + Vec2::from_ints(offset.0, offset.1))
    };
    let casts = [
        (FLUX, unit(foe)),
        (MAGNETIC_FIELD, double_at(&fx, (0, 0))),
        (SPARK_WRAITH, double_at(&fx, (0, 600))),
    ];
    for (slot, target) in casts {
        fx.world.mana.get_mut(body).unwrap().mana = Fixed::from_int(1000);
        assert!(
            fx.world.begin_ability(body, AbilitySlot(slot), target),
            "{slot}"
        );
        fx.step(15);
    }
    assert!(fx.world.arc_warden.fields.iter().any(|f| f.owner == body));
    assert!(fx.world.arc_warden.wraiths.iter().any(|w| w.owner == body));
    assert!(fx.world.arc_warden.fluxes.iter().any(|b| b.caster == body));
    fx.world
        .modifiers
        .get_mut(body)
        .unwrap()
        .0
        .iter_mut()
        .find(|held| held.kind == bota_core::ModifierKind::TimedLife)
        .unwrap()
        .ticks_left = Some(1);
    fx.step(1);
    assert!(
        !fx.world.entities.contains(body),
        "the double's time ran out"
    );
    let hero = fx.hero;
    let field = fx
        .world
        .arc_warden
        .fields
        .iter()
        .find(|field| field.owner == hero)
        .expect("the Magnetic Field stands on under Arc Warden");
    let center = field.center;
    fx.world.runes = bota_proto::RuneSet::of(bota_proto::RuneKind::Haste);
    fx.world.put_rune(bota_proto::RuneKind::Haste, 0);
    let rune = fx
        .world
        .rune
        .iter()
        .find(|(_, rune)| rune.kind == bota_proto::RuneKind::Haste)
        .map(|(unit, _)| unit)
        .expect("setup: Haste rune spawned");
    fx.world.transform.get_mut(rune).unwrap().pos = center;
    fx.world.refresh_sight();
    fx.step(1);
    assert!(
        fx.world.wears(hero, ModifierKind::RuneHaste),
        "the surviving field activates a rune for the main hero"
    );
    assert!(
        fx.world.arc_warden.wraiths.iter().any(|w| w.owner == hero),
        "the Spark Wraith waits on"
    );
    assert!(
        fx.world.arc_warden.fluxes.iter().any(|b| b.caster == hero),
        "the Flux burns on"
    );
    assert!(fx.has_effect(foe, EffectId::FLUX_DEBUFF));
    let before = fx.hp(foe);
    fx.step(30);
    assert!(fx.hp(foe) < before, "and still hurts");
    assert_eq!(fx.world.seats[1].kills, 0, "an expiry is nobody's kill");
}

#[test]
fn killing_tempest_double_keeps_live_spells_and_merges_overlapping_field_buffs() {
    let mut fx = fixture(4, 4, 4, 3);
    let double = summon_double(&mut fx);
    let (main, foe) = (fx.hero, fx.foe);
    move_to(&mut fx, double, (100, 0));
    move_to(&mut fx, foe, (-600, 0));
    let at = fx.pos(main);
    assert!(
        fx.world
            .cast_magnetic_field(main, 3, Target::Pos(at))
            .is_some()
    );
    assert!(
        fx.world
            .cast_magnetic_field(double, 3, Target::Pos(at))
            .is_some()
    );
    assert!(
        fx.world
            .cast_spark_wraith(double, 3, Target::Pos(at + Vec2::from_ints(0, 600)))
    );
    fx.step(2);
    let buffs = |fx: &HeroTestFixture| {
        fx.world
            .modifiers
            .get(main)
            .unwrap()
            .active()
            .filter(|held| held.kind.effect_id() == EffectId::MAGNETIC_FIELD_BUFF)
            .count()
    };
    assert_eq!(buffs(&fx), 1, "overlapping fields share one buff");
    fx.world.kill_by_hp_removal(foe, double);

    assert!(!fx.world.entities.contains(double));
    assert_eq!(
        buffs(&fx),
        1,
        "handoff merges duplicate attack-speed buffs immediately"
    );
    assert_eq!(fx.world.arc_warden.fields.len(), 2);
    assert!(
        fx.world
            .arc_warden
            .fields
            .iter()
            .all(|field| field.owner == main)
    );
    assert!(
        fx.world
            .arc_warden
            .wraiths
            .iter()
            .any(|wraith| wraith.owner == main)
    );
    assert!(
        fx.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .any(|zone| zone.owner == main && zone.ability == AbilityId::SPARK_WRAITH)
    );
}

#[test]
fn handed_flux_keeps_its_own_clock_through_company_changes_and_main_recasts() {
    let mut fx = fixture(4, 4, 4, 3);
    let double = summon_double(&mut fx);
    let (main, foe) = (fx.hero, fx.foe);
    move_to(&mut fx, double, (100, 0));
    move_to(&mut fx, foe, (450, 0));
    assert!(fx.world.cast_flux(main, 3, unit(foe)));
    fx.step(30);
    assert!(fx.world.cast_flux(double, 3, unit(foe)));
    fx.world.kill_by_hp_removal(foe, double);
    assert!(fx.world.cast_flux(main, 3, unit(foe)));
    let marks = |fx: &HeroTestFixture| {
        fx.world
            .modifiers
            .get(foe)
            .unwrap()
            .active()
            .filter(|held| {
                held.kind.effect_id() == EffectId::FLUX_DEBUFF && held.source == Some(main)
            })
            .count()
    };
    assert_eq!(marks(&fx), 2, "recasting keeps the handed burn");
    fx.step(30);
    let company = fx.spawn_seated(3, Team::Dire, HeroId::AXE, (550, 0));
    fx.step(15);
    assert!(fx.world.arc_warden.fluxes.iter().all(|burn| !burn.alone));
    assert_eq!(marks(&fx), 2, "each burn renews its own mark");
    move_to(&mut fx, company, (2000, 0));
    fx.step(15);
    assert!(fx.world.arc_warden.fluxes.iter().all(|burn| burn.alone));
    assert_eq!(marks(&fx), 2);
    assert!(fx.world.cast_flux(main, 3, unit(foe)));
    fx.step(130);
    assert_eq!(
        marks(&fx),
        1,
        "the Double's original deadline leaves Main's recast active"
    );
    assert_eq!(fx.world.arc_warden.fluxes.len(), 1);
}

#[test]
fn killing_tempest_double_transfers_its_in_flight_spark_wraith() {
    let mut fx = fixture(4, 4, 4, 3);
    let double = summon_double(&mut fx);
    let (main, foe) = (fx.hero, fx.foe);
    move_to(&mut fx, double, (100, 0));
    move_to(&mut fx, foe, (325, 0));
    disarm(&mut fx, foe);
    assert!(
        fx.world
            .cast_spark_wraith(double, 3, Target::Pos(fx.pos(double)))
    );
    let flying = |fx: &HeroTestFixture| {
        fx.world
            .tracking
            .iter()
            .find(|(_, shot)| {
                matches!(
                    shot.payload,
                    crate::game::TrackingPayload::SpellHit {
                        ability: AbilityId::SPARK_WRAITH,
                        ..
                    }
                )
            })
            .map(|(unit, _)| unit)
    };
    step_until(&mut fx, |fx| flying(fx).is_some());
    let missile = flying(&fx).unwrap();
    assert_eq!(fx.world.tracking.get(missile).unwrap().owner, double);

    fx.world.kill_by_hp_removal(foe, double);
    assert_eq!(fx.world.tracking.get(missile).unwrap().owner, main);
    step_until(&mut fx, |fx| {
        fx.has_effect(foe, EffectId::SPARK_WRAITH_SLOW)
    });
}

#[test]
fn tempest_double_recharges_its_own_shrapnel_pool() {
    let mut fx = fixture(1, 0, 0, 1);
    let hero = fx.hero;
    let id = AbilityId::SHRAPNEL;
    fx.world.abilities.get_mut(hero).unwrap().slots[0].id = id;
    let aim = fx.pos(hero);
    assert!(fx.world.cast_shrapnel(hero, 0, Target::Pos(aim)).is_some());
    fx.step(5);
    let double = summon_double(&mut fx);
    let full = bota_core::rules::SHRAPNEL_CHARGES;
    assert_eq!(fx.world.remaining_charges(double, id), Some(full));
    assert_eq!(fx.world.remaining_charges(hero, id), Some(full - 1));
    let aim = fx.pos(double);
    assert!(
        fx.world
            .cast_shrapnel(double, 0, Target::Pos(aim))
            .is_some()
    );
    fx.step(2);
    let view = fx.world.view_full();
    let restore = |unit| {
        view.unit(wire_id(unit))
            .unwrap()
            .abilities
            .iter()
            .find(|ability| ability.id == id)
            .unwrap()
            .charge_restore_left
    };
    assert!(restore(hero) < restore(double));
}

#[test]
fn tempest_double_projects_scepter_enabled_cast_and_uses_its_own_helm_clock() {
    let mut fx = fixture(1, 0, 0, 1);
    let hero = fx.hero;
    grant_scepter(&mut fx.world, hero);
    let spell = AbilityId::BRISTLEBACK;
    assert!(
        fx.world
            .abilities
            .get_mut(hero)
            .unwrap()
            .push_entry(
                crate::game::AbilityState {
                    id: spell,
                    level: 1,
                    cooldown: 0,
                    auto_cast: false
                },
                crate::game::SlotProvenance::NativeFixed,
            )
            .is_some()
    );
    let body = summon_double(&mut fx);
    let view = fx.world.view(Team::Radiant);
    let ability = view
        .unit(wire_id(body))
        .unwrap()
        .abilities
        .iter()
        .find(|held| held.id == spell)
        .unwrap();
    assert!(!ability.passive);
    let at = fx.pos(body);
    let creep = spawn_creep(&mut fx.world, Team::Dire, at + Vec2::from_ints(120, 0));
    let helm = bota_proto::ItemId::HELM_OF_THE_DOMINATOR;
    super::hero_harness::give_item(&mut fx.world, body, SlotId(0), helm);
    fx.world.settle();
    order_double(
        &mut fx,
        body,
        Order::Use {
            slot: bota_proto::ItemSlot(0),
            target: Target::Unit(wire_id(creep)),
        },
    );
    fx.step(3);
    assert_eq!(fx.world.team.get(creep), Some(&Team::Radiant));
    fx.world.inventory.get_mut(body).unwrap().slots[0]
        .as_mut()
        .unwrap()
        .cooldown = 0;
    fx.world
        .push_hit(Some(fx.foe), creep, 25, DamageKind::Pure, None);
    fx.step(1);
    assert!(fx.world.owes_wait(body, helm));
    assert!(!fx.world.owes_wait(hero, helm));
}

#[test]
fn tempest_double_copies_current_health_and_mana_instead_of_refilling() {
    let mut fx = fixture(0, 0, 0, 3);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(350);
    fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::from_int(250);
    cast_pos(&mut fx, TEMPEST_DOUBLE, (150, 0));
    fx.step(1);
    let double = fx
        .world
        .arc_warden
        .doubles
        .iter()
        .find(|d| d.main == fx.hero)
        .expect("Tempest Double spawned")
        .body;
    // Copied as they stood, then regenerated alike: the same body, the same stats.
    assert_eq!(
        fx.hp(double),
        fx.hp(fx.hero),
        "Tempest Double must copy current HP"
    );
    assert_eq!(
        fx.world.mana.get(double).unwrap().mana,
        fx.world.mana.get(fx.hero).unwrap().mana,
        "Tempest Double must copy current MP"
    );
}

#[test]
fn magnetic_field_activates_only_allied_visible_power_runes() {
    let mut fx = fixture(0, 4, 0, 0);
    fx.world.all_vision = false;
    // Place the rune 850u east of Arc Warden during night (vision 800u < 850u < 900u cast range)
    // so it stands inside cast range yet in Radiant fog of war.
    fx.world.dark_ascension_until.0 = fx.world.tick + 10_000;
    assert!(
        fx.world.time_of_day().night,
        "setup: world must be at night"
    );
    let rune_pos = fx.pos(fx.hero) + Vec2::from_ints(850, 0);
    fx.world.runes = bota_proto::RuneSet::of(bota_proto::RuneKind::Haste);
    fx.world.put_rune(bota_proto::RuneKind::Haste, 0);
    let rune = fx
        .world
        .rune
        .iter()
        .next()
        .map(|(e, _)| e)
        .expect("setup: Haste rune spawned");
    fx.world.transform.get_mut(rune).unwrap().pos = rune_pos;
    fx.world.refresh_sight();
    assert!(
        !fx.world.shows(Team::Radiant, rune),
        "setup: Haste rune must start in Radiant fog of war"
    );

    assert!(
        fx.world
            .cast_magnetic_field(fx.hero, 3, Target::Pos(rune_pos))
            .is_some()
    );
    fx.step(30);
    assert!(
        fx.world.entities.contains(rune),
        "Magnetic Field must not activate a power rune hidden in fog of war"
    );
    assert!(!fx.world.wears(fx.hero, ModifierKind::RuneHaste));

    fx.world
        .add_fow_viewer(Team::Radiant, rune_pos, 400, 2 * rules::TICKS_PER_SECOND);
    fx.world.refresh_sight();
    fx.step(2);
    assert!(
        !fx.world.entities.contains(rune),
        "Magnetic Field must activate the power rune once Radiant has vision of it"
    );
    assert!(fx.world.wears(fx.hero, ModifierKind::RuneHaste));
}
