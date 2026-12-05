//! Morphling (`npc_dota_hero_morphling`) Dota 7.42a end-to-end tests: the Oracle B17 HUD,
//! Waveform, Adaptive Strike, Attribute Shift, Morph's overlay of a Sven form, Shard, talents
//! and Ability Draft.

use bota_core::{ModifierKind, map_of};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, MapId, Order, RejectReason,
    SlotId, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, cast_for, full_mana, grant_shard, has_effect, set_level_and_skills, stats_of,
    step_ticks,
};
use super::support::seated_hero;
use crate::game::tree_positions;
use crate::game::{Entity, SlotProvenance, World, wire_id};

const WAVEFORM: u8 = 0;
const ADAPTIVE_STRIKE: u8 = 1;
const SHIFT_AGILITY: u8 = 3;
const SHIFT_STRENGTH: u8 = 4;
const MORPH: u8 = 5;

/// Morphling at level 18 with every ability at its last rank.
fn morphling(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::MORPHLING, enemy_offset);
    fx.set_level_and_skills(fx.hero, 18, []);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    for held in &mut book.slots {
        if let Some(def) = bota_core::ability_def(held.id)
            && !def.innate
            && !bota_core::ABILITIES[usize::from(held.id.0)].every_unit
        {
            held.level = def.max_level;
        }
    }
    fx.world.refresh_stats();
    fx
}

fn hud(world: &World, hero: Entity) -> Vec<Ab> {
    let view = world.view(Team::Radiant);
    let unit = view.unit(wire_id(hero)).unwrap();
    unit.abilities.iter().map(|slot| slot.id).collect()
}

fn press(fx: &mut HeroTestFixture, hud: u8, target: Target) {
    fx.order(
        0,
        Order::Cast {
            slot: AbilitySlot(hud),
            target,
        },
    );
}

fn cooldown(world: &World, hero: Entity, id: Ab) -> u32 {
    let book = world.abilities.get(hero).unwrap();
    book.slots
        .iter()
        .find(|held| held.id == id)
        .unwrap()
        .cooldown
}

/// A Sven at ranks Storm Bolt 4, Great Cleave 3, Warcry 2, God's Strength 1 (Oracle B17).
fn sven(fx: &mut HeroTestFixture) -> Entity {
    let sven = fx.spawn_seated(2, Team::Dire, HeroId::SVEN, (500, 200));
    fx.set_level_and_skills(sven, 12, [4, 3, 2, 1]);
    sven
}

fn morph_into(fx: &mut HeroTestFixture, target: Entity) {
    let at = fx.pos(target);
    super::hero_harness::face_toward(&mut fx.world, fx.hero, at);
    press(fx, MORPH, Target::Unit(wire_id(target)));
    fx.step(10);
}

#[test]
fn hud_matches_oracle_b17_within_the_wire_bound() {
    let fx = morphling(500);
    let shown = hud(&fx.world, fx.hero);
    assert_eq!(
        shown,
        [
            Ab::WAVEFORM,
            Ab::ADAPTIVE_STRIKE,
            Ab::EMPTY,
            Ab::ATTRIBUTE_SHIFT_AGI,
            Ab::ATTRIBUTE_SHIFT_STR,
            Ab::MORPH
        ]
    );
    assert!(shown.len() <= MAX_ABILITY_SLOTS);
}

#[test]
fn waveform_carries_an_invulnerable_morphling_through_the_enemy() {
    let mut fx = morphling(400);
    let to = fx.pos(fx.foe) + bota_proto::Vec2::from_ints(300, 0);
    press(&mut fx, WAVEFORM, Target::Pos(to));
    fx.step(10);
    assert!(stats_of(&fx.world, fx.hero).invulnerable);
    let mut blows = Vec::new();
    for _ in 0..20 {
        for event in fx.world.advance_trusted(&[]) {
            if let bota_proto::EventKind::Damaged {
                target,
                amount,
                inflictor: Some(bota_proto::Inflictor::Ability(Ab::WAVEFORM)),
                ..
            } = event.kind()
                && target == wire_id(fx.foe)
            {
                blows.push(amount);
            }
        }
    }
    assert_eq!(fx.pos(fx.hero), to);
    // 300 Magical at rank 4 through Pudge's 27%: 219.
    assert_eq!(blows, [219]);
    assert!(!fx.has_effect(fx.hero, Ef::WAVEFORM));
}

/// The wave flows over anything, but Morphling must come out on ground a unit may stand on:
/// a wave aimed into the forest would otherwise park him where no melee reaches.
#[test]
fn waveform_into_the_forest_lands_on_the_nearest_clear_spot() {
    let map = map_of(MapId(0));
    let mut world = World::on_map(map);
    let (start, tree) = tree_positions(map, crate::game::terrain_of(map))
        .into_iter()
        .map(|tree| (tree + Vec2::from_ints(600, 0), tree))
        .find(|&(start, tree)| {
            world.clearance.stands_clear(start)
                && world.clearance.stands_clear(tree + Vec2::from_ints(200, 0))
        })
        .expect("some tree has open ground east of it");
    let hero = seated_hero(&mut world, start, HeroId::MORPHLING);
    set_level_and_skills(&mut world, hero, 1, [1]);
    full_mana(&mut world, hero);
    assert!(!world.landing_clear(hero, tree));
    cast_for(&mut world, 0, WAVEFORM, Target::Pos(tree));
    step_ticks(&mut world, 40);
    assert!(!has_effect(&world, hero, Ef::WAVEFORM));
    let landed = world.pos(hero).expect("placed");
    assert!(
        world.landing_clear(hero, landed),
        "Waveform left Morphling inside the forest at {landed:?}"
    );
    assert!(landed.within(tree, bota_core::rules::units(250)));
}

fn strike_with(points: i16) -> (i32, u32) {
    let mut fx = morphling(500);
    let shifted = crate::game::ShiftedPoints {
        owner: fx.hero,
        agility: Fixed::from_int(i32::from(points)),
        progress: 0,
    };
    fx.world.morphling.shifted.push(shifted);
    fx.world
        .lay_shifted_points(fx.hero, Fixed::from_int(i32::from(points)));
    let foe = Target::Unit(wire_id(fx.foe));
    press(&mut fx, ADAPTIVE_STRIKE, foe);
    fx.step(11);
    let strike = fx.world.morphling.strikes[0];
    (strike.damage, strike.stun_ticks)
}

#[test]
fn adaptive_strike_trades_damage_for_stun_with_the_attribute_balance() {
    let (agile_damage, agile_stun) = strike_with(15);
    let (strong_damage, strong_stun) = strike_with(-15);
    assert!(
        agile_damage > strong_damage,
        "{agile_damage} vs {strong_damage}"
    );
    assert!(strong_stun > agile_stun, "{strong_stun} vs {agile_stun}");
}

#[test]
fn attribute_shift_moves_points_shifts_health_one_to_one_and_stops_at_one() {
    let mut fx = morphling(2000);
    let before = stats_of(&fx.world, fx.hero).attributes;
    let max0 = fx.max_hp(fx.hero);
    fx.world.health.get_mut(fx.hero).unwrap().hp = max0 / Fixed::from_int(2);
    press(&mut fx, SHIFT_AGILITY, Target::None);
    fx.step(31);
    let after = stats_of(&fx.world, fx.hero).attributes;
    assert!(after.agility > before.agility);
    assert_eq!(
        after.agility - before.agility,
        before.strength - after.strength
    );
    let hp_before = max0 / Fixed::from_int(2);
    let expected_hp = hp_before - (max0 - fx.max_hp(fx.hero));
    assert!(
        fx.hp(fx.hero) >= expected_hp - Fixed::from_int(1)
            && fx.hp(fx.hero) <= expected_hp + Fixed::from_int(15),
        "Attribute Shift moves current HP by the whole Strength HP change, as real Dota does (790 of 1580 became 458 of 1240: 790 - 340 + regen): got {:?}, expected ~{:?}",
        fx.hp(fx.hero),
        expected_hp
    );
    fx.step(30 * 30);
    assert_eq!(stats_of(&fx.world, fx.hero).attributes.strength, Fixed::ONE);
    assert!(fx.hp(fx.hero) >= Fixed::ONE);
    press(&mut fx, SHIFT_STRENGTH, Target::None);
    fx.step(31);
    assert!(stats_of(&fx.world, fx.hero).attributes.strength > Fixed::ONE);
    assert!(
        !fx.has_effect(fx.hero, Ef::ATTRIBUTE_SHIFT_AGI),
        "one shift at a time"
    );
}

#[test]
fn only_aghanims_shard_lets_a_stunned_morphling_start_a_shift() {
    let mut fx = morphling(2000);
    fx.world.apply_ability_mod(
        fx.hero,
        ModifierKind::Stunned,
        None,
        Ab::STORM_BOLT,
        Some(90),
    );
    fx.world.refresh_stats();
    let order = Order::Cast {
        slot: AbilitySlot(SHIFT_AGILITY),
        target: Target::None,
    };
    fx.world.advance_trusted(&[crate::game::Command {
        slot: SlotId(0),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    fx.step(2);
    assert!(!fx.has_effect(fx.hero, Ef::ATTRIBUTE_SHIFT_AGI));
    grant_shard(&mut fx.world, fx.hero);
    fx.world.advance_trusted(&[crate::game::Command {
        slot: SlotId(0),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    fx.step(2);
    assert!(fx.has_effect(fx.hero, Ef::ATTRIBUTE_SHIFT_AGI));
}

#[test]
fn morph_copies_svens_ranked_basics_and_keeps_morphlings_body() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    let before = stats_of(&fx.world, fx.hero);
    morph_into(&mut fx, target);
    let shown = hud(&fx.world, fx.hero);
    assert_eq!(shown[..3], [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY]);
    assert_eq!(shown[5], Ab::MORPH_REPLICATE);
    assert!(
        !shown.contains(&Ab::GODS_STRENGTH),
        "the ultimate is not copied"
    );
    assert_eq!(fx.world.carried_level(fx.hero, Ab::STORM_BOLT), 4);
    assert_eq!(fx.world.carried_level(fx.hero, Ab::GREAT_CLEAVE), 3);
    assert_eq!(fx.world.carried_level(fx.hero, Ab::WARCRY), 2);
    assert_eq!(
        fx.world.carried_level(fx.hero, Ab::WRATH_OF_GOD),
        1,
        "the innate rides hidden"
    );
    let after = stats_of(&fx.world, fx.hero);
    assert_eq!(after.attributes, before.attributes);
    assert_eq!(after.max_hp, before.max_hp);
    assert_eq!(after.max_mana, before.max_mana);
    let book = fx.world.abilities.get(fx.hero).unwrap();
    let at = book
        .slots
        .iter()
        .position(|held| held.id == Ab::STORM_BOLT)
        .unwrap();
    assert!(matches!(
        book.provenance(at),
        SlotProvenance::MorphedOverlay { .. }
    ));
}

#[test]
fn the_toggle_trades_forms_keeping_each_forms_cooldowns() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    morph_into(&mut fx, target);
    let foe = wire_id(fx.foe);
    fx.world.transform.get_mut(fx.foe).unwrap().pos =
        fx.pos(fx.hero) + bota_proto::Vec2::from_ints(300, 0);
    press(&mut fx, 0, Target::Unit(foe));
    fx.step(20);
    let bolt = cooldown(&fx.world, fx.hero, Ab::STORM_BOLT);
    assert!(bolt > 0);
    let epoch = fx.world.abilities.get(fx.hero).unwrap().layout_epoch();
    press(&mut fx, MORPH, Target::None);
    fx.step(1);
    let own = hud(&fx.world, fx.hero);
    assert_eq!(own[..2], [Ab::WAVEFORM, Ab::ADAPTIVE_STRIKE]);
    assert_eq!(own[5], Ab::MORPH_REPLICATE);
    assert!(fx.world.abilities.get(fx.hero).unwrap().layout_epoch() > epoch);
    fx.world
        .abilities
        .get_mut(fx.hero)
        .unwrap()
        .slots
        .iter_mut()
        .for_each(|held| {
            if held.id == Ab::MORPH_REPLICATE {
                held.cooldown = 0;
            }
        });
    press(&mut fx, MORPH, Target::None);
    fx.step(1);
    assert_eq!(hud(&fx.world, fx.hero)[0], Ab::STORM_BOLT);
    let left = cooldown(&fx.world, fx.hero, Ab::STORM_BOLT);
    // The two toggles took two ticks each, over which the copied cooldown ran on.
    assert_eq!(left, bolt - 4, "the copied cooldown ran on: {left}");
}

#[test]
fn the_copied_innate_is_held_only_while_its_form_is_worn() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    morph_into(&mut fx, target);
    assert_eq!(fx.world.carried_level(fx.hero, Ab::WRATH_OF_GOD), 1);
    press(&mut fx, MORPH, Target::None);
    fx.step(1);
    assert_eq!(hud(&fx.world, fx.hero)[0], Ab::WAVEFORM);
    assert_eq!(
        fx.world.carried_level(fx.hero, Ab::WRATH_OF_GOD),
        0,
        "Morphling's own form holds no copied innate"
    );
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    for held in book.slots.iter_mut() {
        if held.id == Ab::MORPH_REPLICATE {
            held.cooldown = 0;
        }
    }
    press(&mut fx, MORPH, Target::None);
    fx.step(1);
    assert_eq!(hud(&fx.world, fx.hero)[0], Ab::STORM_BOLT);
    assert_eq!(fx.world.carried_level(fx.hero, Ab::WRATH_OF_GOD), 1);
}

#[test]
fn morph_reverts_cleanly_when_it_runs_out() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    morph_into(&mut fx, target);
    fx.step(30 * 25);
    assert_eq!(hud(&fx.world, fx.hero)[5], Ab::MORPH);
    let book = fx.world.abilities.get(fx.hero).unwrap();
    assert!(
        book.slots
            .iter()
            .all(|held| held.id != Ab::STORM_BOLT && held.id != Ab::WRATH_OF_GOD)
    );
    assert!(fx.world.morphling.is_idle());
}

#[test]
fn morph_reverts_on_death_without_leaking_copies() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    morph_into(&mut fx, target);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::ONE;
    super::hero_harness::push_attack_hit(&mut fx.world, fx.foe, fx.hero, 500);
    fx.step(3);
    let book = fx.world.abilities.get(fx.hero).unwrap();
    assert!(book.slots.iter().all(|held| held.id != Ab::STORM_BOLT));
    assert!(fx.world.morphling.forms.is_empty());
}

#[test]
fn a_queued_click_on_a_form_slot_is_refused_after_the_toggle() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    morph_into(&mut fx, target);
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Hold);
    let queued = crate::game::Command {
        slot: SlotId(0),
        unit: None,
        seq: 1,
        queue: true,
        order: Order::Cast {
            slot: AbilitySlot(2),
            target: Target::None,
        },
    };
    fx.world.advance_checked(&[queued]);
    press(&mut fx, MORPH, Target::None);
    fx.step(1);
    fx.world.set_order(fx.hero, crate::game::UnitOrder::Stand);
    fx.world.advance_checked(&[]);
    assert!(
        fx.world
            .refused
            .iter()
            .any(|r| r.reason == RejectReason::EmptySlot)
    );
}

#[test]
fn the_waveform_range_talent_adds_250_to_its_cast_range() {
    let mut fx = morphling(2000);
    assert_eq!(
        fx.world.ability_cast_range(fx.hero, Ab::WAVEFORM, 4, false),
        925
    );
    let keys = bota_core::hero_talent_keys(HeroId::MORPHLING).unwrap();
    let slot = keys
        .iter()
        .position(|k| *k == "special_bonus_unique_morphling_1")
        .unwrap();
    fx.set_level_and_skills(fx.hero, 25, []);
    assert!(
        fx.world
            .learn_talent(fx.hero, bota_proto::TalentSlot(slot as u8))
    );
    assert_eq!(
        fx.world.ability_cast_range(fx.hero, Ab::WAVEFORM, 4, false),
        1175
    );
}

#[test]
fn the_morph_duration_talent_lengthens_the_form() {
    let mut fx = morphling(2000);
    let keys = bota_core::hero_talent_keys(HeroId::MORPHLING).unwrap();
    let slot = keys
        .iter()
        .position(|k| *k == "special_bonus_unique_morphling_8")
        .unwrap();
    fx.set_level_and_skills(fx.hero, 25, []);
    assert!(
        fx.world
            .learn_talent(fx.hero, bota_proto::TalentSlot(slot as u8))
    );
    let target = sven(&mut fx);
    let level = fx.world.carried_level(fx.hero, Ab::MORPH);
    assert!(level > 0);
    morph_into(&mut fx, target);
    let form = fx.world.morphling.forms[0];
    let lasts = form.expires_at - fx.world.tick;
    // The 0.25 s cast point is 8 ticks, so the form has run 2 of the 10 stepped ticks.
    assert_eq!(lasts, 36 * 30 - 2, "24 s and 12 more, less 2 ticks run");
}

#[test]
fn a_drafted_morph_copies_onto_any_body() {
    let mut fx = HeroTestFixture::drafted([Ab::WAVEFORM, Ab::HEX, Ab::MANA_DRAIN], Ab::MORPH);
    let book = fx.world.abilities.get_mut(fx.hero).unwrap();
    book.slots
        .iter_mut()
        .filter(|h| h.id == Ab::MORPH)
        .for_each(|h| h.level = 1);
    let slot = fx.draft_slot(Ab::MORPH);
    let foe = wire_id(fx.foe);
    fx.draft_order(Order::Cast {
        slot: AbilitySlot(slot),
        target: Target::Unit(foe),
    });
    fx.step(60);
    assert_eq!(fx.world.morphling.forms.len(), 1);
    assert!(
        hud(&fx.world, fx.hero).contains(&Ab::MORPH_REPLICATE),
        "the toggle replaces Morph"
    );
    assert!(hud(&fx.world, fx.hero).len() <= MAX_ABILITY_SLOTS);
}

#[test]
fn every_running_morphling_spell_ticks_under_the_kit_gate_oracle() {
    crate::game::kit_ticks::with_kit_gate_checks(|| {
        let mut fx = morphling(600);
        let to = fx.pos(fx.foe);
        press(&mut fx, WAVEFORM, Target::Pos(to));
        fx.step(30);
        let foe = Target::Unit(wire_id(fx.foe));
        press(&mut fx, ADAPTIVE_STRIKE, foe);
        fx.step(40);
        let target = sven(&mut fx);
        morph_into(&mut fx, target);
        fx.step(30 * 26);
        assert!(fx.world.morphling.is_idle());
        fx.world.assert_carrier_index();
    });
}

#[test]
fn morph_takes_an_allied_hero_too() {
    let mut fx = morphling(2000);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0));
    fx.set_level_and_skills(ally, 12, [4, 3, 2, 1]);
    morph_into(&mut fx, ally);
    assert_eq!(
        hud(&fx.world, fx.hero)[..3],
        [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY]
    );
}

#[test]
fn attribute_shift_fifteen_strength_adds_three_hundred_max_health() {
    let mut fx = morphling(2000);
    let before_str = stats_of(&fx.world, fx.hero).attributes.strength;
    let before_hp = fx.max_hp(fx.hero);
    assert!(fx.world.cast_shift_strength(fx.hero, 3));
    // Rank four shifts one point per beat at 16 beats per second. The fifteenth beat
    // falls at ceil(15 * 30 / 16), and each point of Strength pays 20 max HP.
    fx.step((15_u32 * bota_core::rules::TICKS_PER_SECOND).div_ceil(16));
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.strength - before_str,
        Fixed::from_int(15)
    );
    assert_eq!(fx.max_hp(fx.hero) - before_hp, Fixed::from_int(300));
}

#[test]
fn rank_four_attribute_shift_moves_exactly_sixteen_points_a_second() {
    let mut fx = morphling(2000);
    let before = stats_of(&fx.world, fx.hero).attributes.agility;
    press(&mut fx, SHIFT_AGILITY, Target::None);
    fx.step(30);
    let moved = (stats_of(&fx.world, fx.hero).attributes.agility - before).to_int();
    assert_eq!(moved, 16, "morph_rate 16 at rank 4");
    let shifted = fx.world.morphling.shifted[0].agility;
    assert_eq!(shifted.to_int(), moved);
}

#[test]
fn shifted_points_outlive_death_and_respawn() {
    let mut fx = morphling(2000);
    press(&mut fx, SHIFT_AGILITY, Target::None);
    fx.step(45);
    press(&mut fx, SHIFT_AGILITY, Target::None);
    fx.step(1);
    let before = stats_of(&fx.world, fx.hero).attributes;
    let shifted = fx.world.morphling.shifted[0].agility;
    assert!(shifted > Fixed::ZERO);
    let foe = fx.foe;
    super::invoker::die_and_respawn(&mut fx, foe);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes,
        before,
        "the shift stays put"
    );
    assert!(fx.has_effect(fx.hero, Ef::ATTRIBUTE_SHIFT));
    press(&mut fx, SHIFT_AGILITY, Target::None);
    fx.step(2);
    let after = stats_of(&fx.world, fx.hero).attributes.agility;
    assert!(
        after - before.agility <= Fixed::ONE,
        "no burst of stored points"
    );
}

#[test]
fn ebb_and_flow_turns_agility_and_strength_into_range_speed_and_resistance() {
    let fx = morphling(2000);
    let stats = stats_of(&fx.world, fx.hero);
    let agility = stats.attributes.agility;
    let strength = stats.attributes.strength;
    // Level 18: Agility 33 + 17 * 4.2, Strength 16 + 17 * 2.8.
    let epsilon = Fixed::from_ratio(1, 1000);
    assert!(
        (agility - Fixed::from_ratio(1044, 10)).abs() <= epsilon,
        "{agility:?}"
    );
    assert!(
        (strength - Fixed::from_ratio(636, 10)).abs() <= epsilon,
        "{strength:?}"
    );
    // A quarter of Agility as attack range on top of the 350, a quarter of Strength as cast range
    // and slow resistance.
    assert!(
        (stats.attack_range - Fixed::from_ratio(3761, 10)).abs() <= epsilon,
        "{:?}",
        stats.attack_range
    );
    assert_eq!(stats.cast_range_bonus, 15);
    assert_eq!(stats.slow_resist_bp, strength.to_int() * 25);
}

#[test]
fn ebb_and_flow_is_broken_by_break() {
    let mut fx = morphling(2000);
    let with = stats_of(&fx.world, fx.hero).attack_range;
    fx.world.apply_ability_mod(
        fx.hero,
        ModifierKind::Broken,
        None,
        Ab::STORM_BOLT,
        Some(60),
    );
    fx.world.refresh_stats();
    assert!(
        (with - Fixed::from_ratio(3761, 10)).abs() <= Fixed::from_ratio(1, 1000),
        "{with:?}"
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_range,
        Fixed::from_int(350),
        "Break leaves the base range"
    );
}

#[test]
fn the_process_procs_talent_makes_waveform_attack_what_it_passes() {
    static KEYS: [&str; 8] = [
        "special_bonus_unique_morphling_4",
        "special_bonus_magic_resistance_15",
        "special_bonus_attack_range_75",
        "special_bonus_unique_morphling_1",
        "special_bonus_agility_15",
        "special_bonus_unique_morphling_7",
        "special_bonus_strength_35",
        "special_bonus_unique_morphling_waveform_cooldown",
    ];
    let mut plain = morphling(400);
    let mut talented = morphling(400);
    let book = talented.world.abilities.get_mut(talented.hero).unwrap();
    book.talent_keys = Some(&KEYS);
    book.talents = book.talents.with(bota_proto::TalentSlot(0));
    let lost = |fx: &mut HeroTestFixture| {
        let disarm = ModifierKind::Disarmed;
        fx.world
            .apply_ability_mod(fx.hero, disarm, None, Ab::STORM_BOLT, None);
        let hp0 = fx.hp(fx.foe);
        let to = fx.pos(fx.foe) + bota_proto::Vec2::from_ints(300, 0);
        press(fx, WAVEFORM, Target::Pos(to));
        fx.step(30);
        hp0 - fx.hp(fx.foe)
    };
    assert!(
        lost(&mut talented) > lost(&mut plain),
        "the talent adds an attack"
    );
}

#[test]
fn scepter_does_not_echo_a_copied_point_target_spell() {
    // Dragon Slave has no Scepter upgrade of its own, so only echoes could change its damage.
    let slave_damage = |scepter: bool| {
        let mut fx = morphling(400);
        if scepter {
            super::hero_harness::grant_scepter(&mut fx.world, fx.hero);
        }
        let disarm = ModifierKind::Disarmed;
        fx.world
            .apply_ability_mod(fx.hero, disarm, None, Ab::STORM_BOLT, None);
        let lina = fx.spawn_seated(2, Team::Radiant, HeroId::LINA, (0, 300));
        fx.set_level_and_skills(lina, 12, [4, 1, 1, 1]);
        morph_into(&mut fx, lina);
        assert_eq!(hud(&fx.world, fx.hero)[0], Ab::DRAGON_SLAVE);
        let at = Target::Pos(fx.pos(fx.foe));
        press(&mut fx, 0, at);
        fx.step_hits_of(60, fx.foe, bota_proto::Inflictor::Ability(Ab::DRAGON_SLAVE))
    };
    // Rank-four Dragon Slave deals 245 Magical through 27% resistance. It hits once either way.
    assert_eq!(slave_damage(false), [179]);
    assert_eq!(slave_damage(true), [179]);
}

fn invoker_to_copy(fx: &mut HeroTestFixture) -> Entity {
    let invoker = fx.spawn_seated(2, Team::Dire, HeroId::INVOKER, (500, 200));
    fx.set_level_and_skills(invoker, 12, [3, 3, 3]);
    invoker
}

/// Morphling copies Invoker's orbs and presses Quas three times: reverting takes the orbs'
/// instances, attributes and ring with them, for good.
#[test]
fn morphling_revert_clears_invoker_orbs() {
    let mut fx = morphling(2000);
    let before = stats_of(&fx.world, fx.hero).attributes;
    let invoker = invoker_to_copy(&mut fx);
    morph_into(&mut fx, invoker);
    assert_eq!(hud(&fx.world, fx.hero)[..3], [Ab::QUAS, Ab::WEX, Ab::EXORT]);
    for _ in 0..3 {
        press(&mut fx, 0, Target::None);
        fx.step(1);
    }
    assert!(fx.has_effect(fx.hero, Ef::INVOKER_QUAS_INSTANCE));
    assert!(fx.world.invoker.ring(fx.hero).is_some());
    fx.world.revert_morph(fx.hero);
    fx.step(1);
    for effect in [
        Ef::INVOKER_QUAS_INSTANCE,
        Ef::INVOKER_WEX_INSTANCE,
        Ef::INVOKER_EXORT_INSTANCE,
    ] {
        assert!(!fx.has_effect(fx.hero, effect), "{effect:?}");
    }
    assert!(fx.world.invoker.ring(fx.hero).is_none());
    assert_eq!(stats_of(&fx.world, fx.hero).attributes, before);
}

/// A Morph the match has no room to remember is refused before Morphling's book or HUD
/// changes: a form with no record could never be reverted.
#[test]
fn a_morph_past_the_form_cap_changes_nothing() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    fx.step(1);
    let form = crate::game::MorphForm {
        owner: fx.foe,
        expires_at: u32::MAX,
        worn: false,
        own_hud: [None; MAX_ABILITY_SLOTS],
        form_hud: [None; MAX_ABILITY_SLOTS],
        primary_attribute: None,
        projectile_speed: None,
        attack_range: Fixed::ZERO,
    };
    fx.world.morphling.forms = vec![form; crate::game::MAX_MORPHLINGS];
    let book = fx.world.abilities.get(fx.hero).unwrap().clone();
    let aim = Target::Unit(wire_id(target));
    assert!(!fx.world.cast_morph(fx.hero, 0, aim));
    assert_eq!(fx.world.abilities.get(fx.hero), Some(&book));
    assert!(!fx.has_effect(fx.hero, Ef::MORPH));
}

#[test]
fn morph_into_a_sai_kez_stands_in_the_sai_until_it_reverts() {
    let mut fx = morphling(3000);
    let kez = fx.spawn_seated(2, Team::Dire, HeroId::KEZ, (500, 200));
    fx.set_level_and_skills(kez, 18, []);
    let book = fx.world.abilities.get_mut(kez).unwrap();
    for held in &mut book.slots {
        if bota_core::heroes::kez::KATANA.contains(&held.id)
            || bota_core::heroes::kez::SAI.contains(&held.id)
        {
            held.level = bota_core::ability_def(held.id).unwrap().max_level;
        }
    }
    fx.world.refresh_stats();
    assert!(fx.world.cast_switch_discipline(kez, 0).is_some());
    fx.step(1);
    assert!(fx.world.kez_in_sai(kez));
    morph_into(&mut fx, kez);
    assert!(hud(&fx.world, fx.hero).contains(&Ab::FALCON_RUSH));
    assert!(
        fx.world.kez_in_sai(fx.hero),
        "a Sai Kez's form is a Sai body"
    );
    fx.world.revert_morph(fx.hero);
    assert!(!fx.world.kez_in_sai(fx.hero));
}

#[test]
fn morph_into_a_katana_kez_stands_in_the_katana() {
    let mut fx = morphling(3000);
    let kez = fx.spawn_seated(2, Team::Dire, HeroId::KEZ, (500, 200));
    fx.set_level_and_skills(kez, 18, []);
    let book = fx.world.abilities.get_mut(kez).unwrap();
    for held in &mut book.slots {
        if bota_core::heroes::kez::KATANA.contains(&held.id) {
            held.level = bota_core::ability_def(held.id).unwrap().max_level;
        }
    }
    fx.world.refresh_stats();
    morph_into(&mut fx, kez);
    assert!(hud(&fx.world, fx.hero).contains(&Ab::ECHO_SLASH));
    assert!(!fx.world.kez_in_sai(fx.hero));
}

/// A Dire `hero` at level 12 with every ability at rank one.
fn donor(fx: &mut HeroTestFixture, hero: HeroId) -> Entity {
    let unit = fx.spawn_seated(2, Team::Dire, hero, (500, 200));
    fx.set_level_and_skills(unit, 12, [1; 8]);
    unit
}

fn morphed(world: &World, hero: Entity, id: Ab) -> bool {
    let book = world.abilities.get(hero).unwrap();
    book.slots.iter().enumerate().any(|(at, held)| {
        held.id == id && matches!(book.provenance(at), SlotProvenance::MorphedOverlay { .. })
    })
}

/// Morph copies three basics, never a companion action as one, and with each copied basic
/// the companion actions it is cast through: Ethereal Jaunt, Concoction's Throw, X Marks' Return.
#[test]
fn morph_copies_each_basic_with_its_companion_actions_on_the_form() {
    for (hero, basics, companion) in [
        (
            HeroId::PUCK,
            [Ab::ILLUSORY_ORB, Ab::WANING_RIFT, Ab::PHASE_SHIFT],
            Ab::ETHEREAL_JAUNT,
        ),
        (
            HeroId::ALCHEMIST,
            [
                Ab::ACID_SPRAY,
                Ab::UNSTABLE_CONCOCTION,
                Ab::CORROSIVE_WEAPONRY,
            ],
            Ab::UNSTABLE_CONCOCTION_THROW,
        ),
        (
            HeroId::KUNKKA,
            [Ab::TORRENT, Ab::TIDEBRINGER, Ab::X_MARKS_THE_SPOT],
            Ab::KUNKKA_RETURN,
        ),
    ] {
        let mut fx = morphling(3000);
        let target = donor(&mut fx, hero);
        morph_into(&mut fx, target);
        let shown = hud(&fx.world, fx.hero);
        assert_eq!(shown[..3], basics, "{hero:?}");
        assert!(morphed(&fx.world, fx.hero, companion), "{companion:?}");
        assert!(shown.contains(&companion), "{companion:?} on {shown:?}");
        assert_eq!(fx.world.carried_level(fx.hero, companion), 1);
        fx.world.revert_morph(fx.hero);
        assert_eq!(
            fx.world.carried_level(fx.hero, companion),
            0,
            "{companion:?}"
        );
    }
}

/// A copied Illusory Orb's Jaunt works on the form: Morphling jaunts to his own orb.
#[test]
fn a_morphed_jaunt_moves_morphling_to_his_orb() {
    let mut fx = morphling(3000);
    let puck = donor(&mut fx, HeroId::PUCK);
    morph_into(&mut fx, puck);
    let start = fx.pos(fx.hero);
    press(
        &mut fx,
        0,
        Target::Pos(start + bota_proto::Vec2::from_ints(1500, 0)),
    );
    fx.step(12);
    let orb = fx.pos(
        fx.world
            .latest_illusory_orb(fx.hero)
            .expect("the copied orb flies"),
    );
    assert!(!fx.pos(fx.hero).within(orb, bota_core::rules::units(100)));
    let jaunt = hud(&fx.world, fx.hero)
        .iter()
        .position(|&id| id == Ab::ETHEREAL_JAUNT)
        .expect("Jaunt on the form");
    press(&mut fx, jaunt as u8, Target::None);
    fx.step(2);
    assert!(fx.world.refused.is_empty(), "{:?}", fx.world.refused);
    assert!(fx.pos(fx.hero).within(orb, bota_core::rules::units(100)));
}

/// "Morph won't copy Shard/Scepter abilities unless Morphling owns the respective item": a
/// Shard Crystal Maiden's Crystal Clone comes only to a Shard Morphling.
#[test]
fn morph_copies_a_shard_ability_only_for_a_shard_morphling() {
    for shard in [false, true] {
        let mut fx = morphling(3000);
        if shard {
            grant_shard(&mut fx.world, fx.hero);
        }
        let maiden = fx.spawn_seated(2, Team::Dire, HeroId::CRYSTAL_MAIDEN, (500, 200));
        fx.set_level_and_skills(maiden, 12, [1, 1, 0]);
        grant_shard(&mut fx.world, maiden);
        fx.step(1);
        assert!(fx.world.carried_level(maiden, Ab::CRYSTAL_CLONE) > 0);
        morph_into(&mut fx, maiden);
        assert_eq!(
            morphed(&fx.world, fx.hero, Ab::CRYSTAL_CLONE),
            shard,
            "shard {shard}"
        );
        let shown = hud(&fx.world, fx.hero);
        assert_eq!(shown[..2], [Ab::CRYSTAL_NOVA, Ab::FROSTBITE]);
    }
}

/// The form is Morphling's once cast: its donor dying, or learning, changes nothing of it.
#[test]
fn a_morph_outlives_its_donors_death_and_keeps_the_ranks_it_copied() {
    let mut fx = morphling(2000);
    let target = sven(&mut fx);
    morph_into(&mut fx, target);
    fx.set_level_and_skills(target, 12, [1, 1, 1, 1]);
    fx.world
        .push_hit(None, target, 100_000, bota_proto::DamageKind::Pure, None);
    fx.step(3);
    assert!(!fx.world.alive(target));
    assert_eq!(fx.world.morphling.forms.len(), 1, "the form runs on");
    assert_eq!(
        hud(&fx.world, fx.hero)[..3],
        [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY]
    );
    assert_eq!(fx.world.carried_level(fx.hero, Ab::STORM_BOLT), 4);
    assert_eq!(fx.world.carried_level(fx.hero, Ab::WARCRY), 2);
    fx.step(30 * 25);
    assert!(fx.world.morphling.forms.is_empty());
    assert_eq!(fx.world.carried_level(fx.hero, Ab::STORM_BOLT), 0);
}

#[test]
fn morphling_revert_and_recast_preserve_spent_copied_charges() {
    let mut fx = morphling(2500);
    let sniper = fx.spawn_seated(2, Team::Dire, HeroId::SNIPER, (400, 0));
    fx.set_level_and_skills(sniper, 12, [4, 1, 1, 1]);
    morph_into(&mut fx, sniper);
    assert_eq!(fx.world.remaining_charges(fx.hero, Ab::SHRAPNEL), Some(3));
    assert!(
        fx.world
            .consume_ability_charge(fx.hero, Ab::SHRAPNEL)
            .is_some()
    );
    assert!(
        fx.world
            .consume_ability_charge(fx.hero, Ab::SHRAPNEL)
            .is_some()
    );
    assert_eq!(fx.world.remaining_charges(fx.hero, Ab::SHRAPNEL), Some(1));

    let reset_morph = |fx: &mut HeroTestFixture| {
        fx.world
            .abilities
            .get_mut(fx.hero)
            .unwrap()
            .slots
            .iter_mut()
            .find(|s| s.id == Ab::MORPH)
            .unwrap()
            .cooldown = 0;
        fx.world.mana.get_mut(fx.hero).unwrap().mana = Fixed::from_int(1000);
    };

    fx.world.revert_morph(fx.hero);
    fx.step(60);
    reset_morph(&mut fx);
    morph_into(&mut fx, sniper);
    assert_eq!(fx.world.remaining_charges(fx.hero, Ab::SHRAPNEL), Some(1));

    // Refresh clears Morphling's remembered charge debt.
    fx.world.revert_morph(fx.hero);
    assert!(fx.world.refresh_cooldowns(fx.hero, false));
    reset_morph(&mut fx);
    morph_into(&mut fx, sniper);
    assert_eq!(fx.world.remaining_charges(fx.hero, Ab::SHRAPNEL), Some(3));
}

#[test]
fn adaptive_strike_stun_attaches_under_immunity_without_knockback() {
    let mut fx = morphling(150);
    let (by, on) = (fx.hero, fx.foe);
    super::support::put_on(&mut fx.world, on, ModifierKind::SpellImmunity, 100);
    fx.world.refresh_stats();
    assert!(
        fx.world
            .cast_adaptive_strike(by, 3, Target::Unit(wire_id(on)))
    );
    let end = fx.world.morphling.strikes[0].land_in;
    let before = fx.pos(on);
    fx.step(end + 2);
    assert!(fx.has_effect(on, Ef::STUNNED));
    assert!(!fx.world.controlled(on, bota_core::Control::Stun));
    assert_eq!(fx.pos(on), before);
}

#[test]
fn morph_copies_base_range_and_applies_take_aim_once() {
    let mut fx = morphling(1500);
    let target = fx.spawn_seated(2, Team::Dire, HeroId::SNIPER, (350, 0));
    fx.set_level_and_skills(target, 10, [2, 2, 1, 0]);
    assert_eq!(fx.world.carried_level(target, Ab::TAKE_AIM), 1);
    fx.world.refresh_stats();
    let without_lance = stats_of(&fx.world, target).attack_range;
    super::hero_harness::give_item(
        &mut fx.world,
        target,
        SlotId(2),
        bota_proto::ItemId::DRAGON_LANCE,
    );
    fx.world.refresh_stats();
    // Dragon Lance, base_attack_range, 130 to a ranged hero.
    assert_eq!(
        stats_of(&fx.world, target).attack_range,
        without_lance + Fixed::from_int(130)
    );
    morph_into(&mut fx, target);
    assert!(fx.has_effect(fx.hero, Ef::MORPH));
    assert_eq!(fx.world.carried_level(fx.hero, Ab::TAKE_AIM), 1);
    let form = stats_of(&fx.world, fx.hero);
    // The form's range is the donor's base plus a quarter of Morphling's Agility (104.4).
    assert!(
        (form.attack_range - (without_lance + Fixed::from_ratio(261, 10))).abs()
            <= Fixed::from_ratio(1, 1000),
        "{:?}",
        form.attack_range
    );
}
