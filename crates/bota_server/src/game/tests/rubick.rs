//! Rubick (`npc_dota_hero_rubick`) Dota 7.42a end-to-end tests: Telekinesis and its Land, Fade
//! Bolt, Arcane Supremacy, Curiosity, and Spell Steal's stolen slots against Oracle B17.

use bota_core::rules;
use bota_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, Order, SlotId, Target, Team, Vec2,
};

use crate::game::{Command, Entity, Modifier, SlotProvenance, UnitOrder, World, wire_id};

use super::hero_harness::{HeroTestFixture, grant_scepter, stats_of};

const TELEKINESIS: u8 = 0;
const FADE_BOLT: u8 = 1;
const ARCANE_SUPREMACY: u8 = 2;
const SPELL_STEAL: u8 = 3;
const TELEKINESIS_LAND: u8 = 4;
const TELEKINESIS_LAND_SELF: u8 = 6;
const PUCK_ORB: u8 = 0;
const SF_RAZE_NEAR: u8 = 0;

fn rubick(enemy_offset: i32) -> HeroTestFixture {
    let mut f = HeroTestFixture::new(HeroId::RUBICK, enemy_offset);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1, 1, 1]);
    f.world.step();
    f
}

fn shown(world: &World, unit: Entity) -> Vec<(Ab, u8)> {
    world
        .view(Team::Radiant)
        .unit(wire_id(unit))
        .expect("own unit")
        .abilities
        .iter()
        .map(|ability| (ability.id, ability.level.unwrap()))
        .collect()
}

fn shown_id(world: &World, unit: Entity, slot: usize) -> Ab {
    shown(world, unit)
        .get(slot)
        .map_or(Ab::EMPTY, |&(id, _)| id)
}

fn book_entry(world: &World, unit: Entity, id: Ab) -> Option<usize> {
    let book = world.abilities.get(unit)?;
    book.slots.iter().position(|held| held.id == id)
}

fn ready(world: &mut World, unit: Entity) {
    if let Some(book) = world.abilities.get_mut(unit) {
        for held in &mut book.slots {
            held.cooldown = 0;
        }
    }
    let max = world.stats.get(unit).expect("stats").max_mana;
    world.mana.get_mut(unit).expect("mana").mana = max;
}

/// A Dire hero `x` units east of Rubick with every ability at `rank`.
fn donor(f: &mut HeroTestFixture, slot: u8, hero: HeroId, x: i32, rank: u8) -> Entity {
    let unit = f.spawn_seated(slot, Team::Dire, hero, (x, 0));
    f.set_level_and_skills(unit, 18, [rank; 8]);
    // Its first tick puts it in everyone's sight.
    f.step(1);
    unit
}

fn cast(world: &mut World, unit: Entity, entry: u8, target: Target) {
    ready(world, unit);
    assert!(world.begin_ability(unit, AbilitySlot(entry), target));
}

/// Rubick steals from `from` and waits for the essence to arrive.
fn steal(f: &mut HeroTestFixture, from: Entity) {
    cast(
        &mut f.world,
        f.hero,
        SPELL_STEAL,
        Target::Unit(wire_id(from)),
    );
    f.step(45);
    assert!(
        f.world.rubick.flights.is_empty(),
        "the stolen spell arrived"
    );
}

fn stolen(world: &World, unit: Entity) -> Vec<Ab> {
    let book = world.abilities.get(unit).expect("book");
    (0..book.slots.len())
        .filter(|&at| matches!(book.provenance(at), SlotProvenance::Stolen { .. }))
        .map(|at| book.slots[at].id)
        .collect()
}

#[test]
fn rubick_shows_the_b17_unstolen_layout_with_spell_steal_at_five() {
    let f = rubick(600);
    let ids: Vec<Ab> = shown(&f.world, f.hero).iter().map(|&(id, _)| id).collect();
    assert_eq!(
        ids,
        [
            Ab::TELEKINESIS,
            Ab::FADE_BOLT,
            Ab::ARCANE_SUPREMACY,
            Ab::EMPTY,
            Ab::EMPTY,
            Ab::SPELL_STEAL,
            Ab::CURIOSITY,
        ]
    );
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        Fixed::from_int(290),
        "6997 base move speed"
    );
}

#[test]
fn telekinesis_holds_the_target_aloft_for_the_lift_duration() {
    let mut f = rubick(500);
    cast(
        &mut f.world,
        f.hero,
        TELEKINESIS,
        Target::Unit(wire_id(f.foe)),
    );
    f.step(4);
    assert!(f.has_effect(f.foe, Ef::TELEKINESIS));
    assert_eq!(shown_id(&f.world, f.hero, 0), Ab::TELEKINESIS_LAND);
    // Arcane Supremacy extends the rank-four base duration of 51 ticks.
    let hold = telekinesis_modifier(&f, f.foe);
    assert_eq!(hold.ticks_total, Some(53));
    f.step(hold.ticks_left.unwrap() - 1);
    assert!(f.has_effect(f.foe, Ef::TELEKINESIS));
    f.step(2);
    assert!(!f.has_effect(f.foe, Ef::TELEKINESIS));
    assert_eq!(shown_id(&f.world, f.hero, 0), Ab::TELEKINESIS);
    assert!(f.world.rubick.lifts.is_empty());
}

#[test]
fn telekinesis_impact_stuns_nearby_enemies_but_not_the_thrown_unit() {
    let mut f = rubick(500);
    let near = donor(&mut f, 2, HeroId::AXE, 700, 1);
    cast(
        &mut f.world,
        f.hero,
        TELEKINESIS,
        Target::Unit(wire_id(f.foe)),
    );
    let mut waited = 0;
    while !f.has_effect(near, Ef::TELEKINESIS_STUN) {
        assert!(waited < 60, "the lifted unit lands");
        f.step(1);
        waited += 1;
    }
    assert!(!f.has_effect(f.foe, Ef::TELEKINESIS_STUN));
    let stun = f
        .world
        .modifiers
        .get(near)
        .and_then(|on| {
            on.active()
                .find(|held| held.kind.effect_id() == Ef::TELEKINESIS_STUN)
        })
        .map(|held| (held.ticks_left, held.ticks_total))
        .expect("timed stun");
    // Rank 4 `stun_duration` 1.5 s (45 ticks) lengthened 4% by Curiosity's debuff amplification,
    // as the lift's 51 ticks are to 53, whole on the landing's tick.
    assert_eq!(stun, (Some(47), Some(47)));
}

#[test]
fn telekinesis_land_throws_at_most_375_from_the_lift() {
    let mut f = rubick(500);
    f.world.set_order(f.foe, UnitOrder::Hold);
    let origin = f.pos(f.foe);
    cast(
        &mut f.world,
        f.hero,
        TELEKINESIS,
        Target::Unit(wire_id(f.foe)),
    );
    f.step(4);
    let aim = origin + Vec2::from_ints(0, 2000);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(TELEKINESIS_LAND), Target::Pos(aim))
    );
    assert_eq!(
        f.world.rubick.lifts[0].land,
        origin + Vec2::from_ints(0, 375),
        "the aim is clamped to max_land_distance"
    );
    let expected = f
        .world
        .resolve_landing_for(f.foe, origin + Vec2::from_ints(0, 375))
        .at;
    while f.has_effect(f.foe, Ef::TELEKINESIS) {
        f.step(1);
    }
    assert_eq!(f.pos(f.foe), expected);
}

#[test]
fn fade_bolt_strikes_each_enemy_once_six_percent_weaker_per_jump() {
    // Out of Rubick's 550 attack range, so only the bolt lands on either Pudge.
    let mut f = rubick(700);
    f.world.set_order(f.hero, UnitOrder::Hold);
    let second = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (1000, 0));
    f.step(1);
    let first_hp = f.hp(f.foe);
    let second_hp = f.hp(second);
    cast(
        &mut f.world,
        f.hero,
        FADE_BOLT,
        Target::Unit(wire_id(f.foe)),
    );
    f.step(30);
    let first_loss = first_hp - f.hp(f.foe);
    let second_loss = second_hp - f.hp(second);
    // Rank 4: 325 magical, then 6% less (305) for the jump, on two identical Pudges.
    let ratio = second_loss.to_int() * 1000 / first_loss.to_int();
    assert!((936..=946).contains(&ratio), "{ratio}");
    assert_eq!(
        f.world.carried_level(f.hero, Ab::FADE_BOLT),
        4,
        "rank 4 rows of the VPK are read"
    );
    assert!(f.has_effect(f.foe, Ef::FADE_BOLT_DEBUFF));
    assert!(f.has_effect(second, Ef::FADE_BOLT_DEBUFF));
    f.step(30);
    assert!(f.world.rubick.fade_bolts.is_empty());
}

#[test]
fn arcane_supremacy_rank_four_adds_200_cast_range_and_21_percent_spell_amp() {
    let mut f = rubick(500);
    let with = stats_of(&f.world, f.hero);
    assert_eq!(with.cast_range_bonus, 200);
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(ARCANE_SUPREMACY)].level = 0;
    f.world.step();
    let without = stats_of(&f.world, f.hero);
    assert_eq!(without.cast_range_bonus, 0);
    assert_eq!(with.spell_amp_pct - without.spell_amp_pct, 21);
}

#[test]
fn curiosity_counts_hero_levels_and_two_stacks_per_enemy_cast_seen_for_20_seconds() {
    let mut f = rubick(500);
    assert_eq!(f.world.curiosity_stacks(f.hero), 18);
    let base = stats_of(&f.world, f.hero).damage;
    let axe = donor(&mut f, 2, HeroId::AXE, 400, 1);
    cast(&mut f.world, axe, 0, Target::None);
    f.step(15);
    assert_eq!(f.world.curiosity_stacks(f.hero), 20);
    assert_eq!(stats_of(&f.world, f.hero).damage, base + 2);
    f.step(20 * rules::TICKS_PER_SECOND);
    assert_eq!(f.world.curiosity_stacks(f.hero), 18);
    assert!(f.world.rubick.curiosity.is_empty());
}

#[test]
fn spell_steal_copies_the_donors_orb_rank_with_jaunt_kept_at_seven() {
    let mut f = rubick(2500);
    let puck = donor(&mut f, 2, HeroId::PUCK, 600, 3);
    cast(
        &mut f.world,
        puck,
        PUCK_ORB,
        Target::Pos(f.mid + Vec2::from_ints(1600, 0)),
    );
    f.step(5);
    steal(&mut f, puck);
    let slots = shown(&f.world, f.hero);
    assert_eq!(slots[3], (Ab::ILLUSORY_ORB, 3));
    assert_eq!(slots[4].0, Ab::EMPTY);
    assert_eq!(slots[5].0, Ab::SPELL_STEAL);
    let jaunt = f.world.carried_level(puck, Ab::ETHEREAL_JAUNT);
    assert_eq!(slots[7], (Ab::ETHEREAL_JAUNT, jaunt));
    assert_eq!(
        stolen(&f.world, f.hero),
        [Ab::ILLUSORY_ORB, Ab::ETHEREAL_JAUNT]
    );
    f.world.assert_carrier_index();
}

fn rubick_with_orb() -> (HeroTestFixture, Entity) {
    let mut f = rubick(2500);
    let puck = donor(&mut f, 2, HeroId::PUCK, 600, 3);
    cast(
        &mut f.world,
        puck,
        PUCK_ORB,
        Target::Pos(f.mid + Vec2::from_ints(1600, 0)),
    );
    f.step(5);
    steal(&mut f, puck);
    (f, puck)
}

#[test]
fn a_stolen_orb_in_flight_swaps_jaunt_into_slot_three_and_jaunt_restores_it() {
    let (mut f, _) = rubick_with_orb();
    let orb = book_entry(&f.world, f.hero, Ab::ILLUSORY_ORB).unwrap() as u8;
    let jaunt = book_entry(&f.world, f.hero, Ab::ETHEREAL_JAUNT).unwrap() as u8;
    let start = f.pos(f.hero);
    cast(
        &mut f.world,
        f.hero,
        orb,
        Target::Pos(start + Vec2::from_ints(0, 1500)),
    );
    f.step(10);
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::ETHEREAL_JAUNT);
    assert_eq!(shown_id(&f.world, f.hero, 7), Ab::ILLUSORY_ORB);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(jaunt), Target::None)
    );
    f.step(3);
    assert!(f.pos(f.hero).y > start.y + Fixed::from_int(100));
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::ILLUSORY_ORB);
    assert_eq!(shown_id(&f.world, f.hero, 7), Ab::ETHEREAL_JAUNT);
}

#[test]
fn near_shadowraze_replaces_the_orb_pair_without_scepter() {
    let (mut f, _) = rubick_with_orb();
    let sf = donor(&mut f, 3, HeroId::SHADOW_FIEND, 700, 3);
    cast(&mut f.world, sf, SF_RAZE_NEAR, Target::None);
    f.step(10);
    steal(&mut f, sf);
    assert_eq!(stolen(&f.world, f.hero), [Ab::RAZE_NEAR]);
    let slots = shown(&f.world, f.hero);
    assert_eq!(slots[3], (Ab::RAZE_NEAR, 3));
    assert_eq!(slots[4].0, Ab::EMPTY);
    assert!(
        slots
            .iter()
            .all(|&(id, _)| id != Ab::RAZE_MID && id != Ab::ETHEREAL_JAUNT)
    );
    f.world.assert_carrier_index();
}

#[test]
fn scepter_keeps_the_previous_spell_in_slot_four_through_the_orb_swap() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    let sf = donor(&mut f, 3, HeroId::SHADOW_FIEND, 700, 3);
    cast(&mut f.world, sf, SF_RAZE_NEAR, Target::None);
    f.step(10);
    steal(&mut f, sf);
    let puck = donor(&mut f, 2, HeroId::PUCK, 600, 3);
    cast(
        &mut f.world,
        puck,
        PUCK_ORB,
        Target::Pos(f.mid + Vec2::from_ints(1600, 0)),
    );
    f.step(5);
    steal(&mut f, puck);
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::ILLUSORY_ORB);
    assert_eq!(shown_id(&f.world, f.hero, 4), Ab::RAZE_NEAR);
    let orb = book_entry(&f.world, f.hero, Ab::ILLUSORY_ORB).unwrap() as u8;
    cast(
        &mut f.world,
        f.hero,
        orb,
        Target::Pos(f.mid + Vec2::from_ints(0, 1500)),
    );
    f.step(10);
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::ETHEREAL_JAUNT);
    assert_eq!(shown_id(&f.world, f.hero, 4), Ab::RAZE_NEAR);
    assert_eq!(shown_id(&f.world, f.hero, 7), Ab::ILLUSORY_ORB);
}

#[test]
fn replacing_a_stolen_spell_refuses_a_queued_click_on_its_old_slot() {
    let (mut f, _) = rubick_with_orb();
    let epoch = f.world.abilities.get(f.hero).unwrap().layout_epoch();
    f.world.set_order(f.hero, UnitOrder::Hold);
    let click = Command {
        slot: SlotId(0),
        unit: None,
        seq: 1,
        queue: true,
        order: Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Pos(f.mid + Vec2::from_ints(0, 900)),
        },
    };
    f.world.advance_checked(&[click]);
    assert!(f.world.has_queued(f.hero));
    assert!(f.world.grant_stolen_spell(f.hero, Ab::RAZE_NEAR, 2, [0; 3]));
    assert!(f.world.abilities.get(f.hero).unwrap().layout_epoch() > epoch);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.advance_checked(&[]);
    assert!(!f.world.has_queued(f.hero));
    assert_eq!(
        f.world.refused[0].reason,
        bota_proto::RejectReason::EmptySlot
    );
    let raze = book_entry(&f.world, f.hero, Ab::RAZE_NEAR).unwrap();
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[raze].cooldown,
        0
    );
}

#[test]
fn a_launched_stolen_orb_finishes_its_flight_after_it_is_replaced() {
    let (mut f, _) = rubick_with_orb();
    let victim = donor(&mut f, 4, HeroId::AXE, 900, 1);
    let hp = f.hp(victim);
    let orb = book_entry(&f.world, f.hero, Ab::ILLUSORY_ORB).unwrap() as u8;
    cast(
        &mut f.world,
        f.hero,
        orb,
        Target::Pos(f.mid + Vec2::from_ints(1500, 0)),
    );
    f.step(5);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::RAZE_NEAR, 1, [0; 3]));
    assert_eq!(stolen(&f.world, f.hero), [Ab::RAZE_NEAR]);
    f.step(90);
    assert!(f.hp(victim) < hp, "the orb kept flying and struck");
    assert!(f.world.latest_illusory_orb(f.hero).is_none());
}

#[test]
fn stolen_spells_last_the_steal_duration_and_leave_no_carrier_rows() {
    let (mut f, puck) = rubick_with_orb();
    let book = f.world.abilities.get(f.hero).unwrap();
    let orb = book_entry(&f.world, f.hero, Ab::ILLUSORY_ORB).unwrap();
    let SlotProvenance::Stolen {
        grant_id,
        expires_at,
        ..
    } = book.provenance(orb)
    else {
        panic!("a stolen orb");
    };
    assert_eq!(grant_id, 1, "the match's first grant");
    // Rank 3 Spell Steal holds a spell 300 s from the tick it arrived, within the 45 ticks
    // `steal` waited for it.
    let held = expires_at - f.world.tick;
    let lasts = 300 * rules::TICKS_PER_SECOND;
    assert!(held <= lasts && held + 45 > lasts, "{held} ticks left");
    // Skip the lanes' five minutes of fighting: only the clock matters here.
    f.world.tick = expires_at - 2;
    f.step(1);
    assert_eq!(stolen(&f.world, f.hero).len(), 2);
    f.step(2);
    assert!(stolen(&f.world, f.hero).is_empty());
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::EMPTY);
    f.world.assert_carrier_index();
    f.world.despawn(puck);
    f.world.step();
    assert!(f.world.rubick.sources.is_empty());
}

#[test]
fn a_dead_thief_loses_its_stolen_spells() {
    let (mut f, _) = rubick_with_orb();
    let killer = f.foe;
    f.world.kill_by_hp_removal(killer, f.hero);
    f.world.step();
    assert!(stolen(&f.world, f.hero).is_empty());
    f.world.assert_carrier_index();
}

#[test]
fn spell_steal_cuts_a_stolen_cooldown_by_30_percent_at_rank_three() {
    let (mut f, puck) = rubick_with_orb();
    let orb = book_entry(&f.world, f.hero, Ab::ILLUSORY_ORB).unwrap();
    cast(
        &mut f.world,
        f.hero,
        orb as u8,
        Target::Pos(f.mid + Vec2::from_ints(0, 900)),
    );
    f.step(4);
    let own = f.world.ability_cooldown(puck, Ab::ILLUSORY_ORB, 3);
    let held = f.world.abilities.get(f.hero).unwrap().slots[orb].cooldown;
    assert!(
        held <= own * 70 / 100 && held + 4 >= own * 70 / 100,
        "{held} vs {own}"
    );
}

#[test]
fn spell_steal_refuses_a_hero_with_nothing_to_steal() {
    let mut f = rubick(600);
    ready(&mut f.world, f.hero);
    f.world.begin_ability(
        f.hero,
        AbilitySlot(SPELL_STEAL),
        Target::Unit(wire_id(f.foe)),
    );
    f.step(30);
    assert!(stolen(&f.world, f.hero).is_empty());
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(book.slots[usize::from(SPELL_STEAL)].cooldown, 0);
}

#[test]
fn no_cast_is_remembered_where_nobody_holds_spell_steal() {
    let mut f = HeroTestFixture::new(HeroId::AXE, 300);
    f.set_level_and_skills(f.hero, 10, [4, 4, 4, 2]);
    cast(&mut f.world, f.hero, 0, Target::None);
    f.step(30);
    assert!(f.world.rubick.is_idle());
}

#[test]
fn a_drafted_spell_steal_steals_the_drafted_donors_spell_and_lays_out_its_slots() {
    let mut f = HeroTestFixture::drafted(
        [Ab::BATTLE_HUNGER, Ab::BERSERKERS_CALL, Ab::FADE_BOLT],
        Ab::SPELL_STEAL,
    );
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3]);
    f.set_level_and_skills(f.foe, 18, [3; 8]);
    f.world.step();
    let spike = book_entry(&f.world, f.foe, Ab::EARTH_SPIKE).unwrap() as u8;
    cast(&mut f.world, f.foe, spike, Target::Unit(wire_id(f.hero)));
    // Earth Spike stuns the thief first.
    f.step(120);
    let steal_at = book_entry(&f.world, f.hero, Ab::SPELL_STEAL).unwrap() as u8;
    cast(&mut f.world, f.hero, steal_at, Target::Unit(wire_id(f.foe)));
    f.step(45);
    let slots = shown(&f.world, f.hero);
    assert_eq!(slots[3], (Ab::EARTH_SPIKE, 3));
    assert_eq!(slots[5].0, Ab::SPELL_STEAL);
    assert_eq!(slots[2].0, Ab::FADE_BOLT);
    f.world.assert_carrier_index();
}

#[test]
fn rubick_kit_ticks_skip_only_as_pure_no_ops() {
    super::super::kit_ticks::with_kit_gate_checks(|| {
        let (mut f, puck) = rubick_with_orb();
        cast(&mut f.world, f.hero, FADE_BOLT, Target::Unit(wire_id(puck)));
        f.step(60);
        let mut axe = HeroTestFixture::new(HeroId::AXE, 300);
        axe.step(30);
        assert!(axe.world.rubick.is_idle());
    });
}

fn stolen_cooldown(world: &World, unit: Entity, id: Ab) -> u32 {
    let book = world.abilities.get(unit).expect("book");
    let at = book_entry(world, unit, id).expect("held");
    assert!(matches!(book.provenance(at), SlotProvenance::Stolen { .. }));
    book.slots[at].cooldown
}

fn cast_stolen_orb(f: &mut HeroTestFixture) -> u32 {
    let orb = book_entry(&f.world, f.hero, Ab::ILLUSORY_ORB).unwrap() as u8;
    let aim = Target::Pos(f.mid + Vec2::from_ints(0, 900));
    cast(&mut f.world, f.hero, orb, aim);
    f.step(5);
    let cooldown = stolen_cooldown(&f.world, f.hero, Ab::ILLUSORY_ORB);
    assert!(cooldown > 0);
    cooldown
}

#[test]
fn re_stealing_from_slot_four_with_scepter_keeps_the_running_cooldown() {
    let (mut f, _) = rubick_with_orb();
    grant_scepter(&mut f.world, f.hero);
    cast_stolen_orb(&mut f);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::RAZE_NEAR, 3, [0; 3]));
    // The orb still flies, so slot 4 shows its Jaunt; the orb itself moved to the second grant.
    assert_eq!(stolen(&f.world, f.hero)[1], Ab::ILLUSORY_ORB);
    f.step(30);
    let left = stolen_cooldown(&f.world, f.hero, Ab::ILLUSORY_ORB);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::ILLUSORY_ORB, 3, [0; 3])
    );
    assert_eq!(
        stolen(&f.world, f.hero)[0],
        Ab::ILLUSORY_ORB,
        "promoted to slot 3"
    );
    assert_eq!(stolen_cooldown(&f.world, f.hero, Ab::ILLUSORY_ORB), left);
}

#[test]
fn re_stealing_a_let_go_spell_without_scepter_restores_its_cooldown() {
    let (mut f, _) = rubick_with_orb();
    let cooldown = cast_stolen_orb(&mut f);
    let cast_tick = f.world.tick;
    assert!(f.world.grant_stolen_spell(f.hero, Ab::RAZE_NEAR, 3, [0; 3]));
    assert_eq!(stolen(&f.world, f.hero), [Ab::RAZE_NEAR]);
    f.step(60);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::ILLUSORY_ORB, 3, [0; 3])
    );
    let elapsed = f.world.tick - cast_tick;
    assert_eq!(
        stolen_cooldown(&f.world, f.hero, Ab::ILLUSORY_ORB),
        cooldown - elapsed
    );
}

#[test]
fn a_thief_remembers_the_cooldowns_of_its_five_last_stolen_spells() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    for (at, id) in [
        Ab::RAZE_NEAR,
        Ab::ILLUSORY_ORB,
        Ab::EARTH_SPIKE,
        Ab::HEX,
        Ab::MANA_DRAIN,
        Ab::FINGER_OF_DEATH,
        Ab::BATTLE_HUNGER,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(f.world.grant_stolen_spell(f.hero, id, 1, [0; 3]));
        let entry = book_entry(&f.world, f.hero, id).unwrap();
        f.world.abilities.get_mut(f.hero).unwrap().slots[entry].cooldown = 900 + at as u32;
    }
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::BERSERKERS_CALL, 1, [0; 3])
    );
    let history = &f.world.rubick.history;
    assert_eq!(history.len(), 5);
    assert!(history.iter().all(|held| held.thief == f.hero));
    assert!(history.iter().all(|held| held.ability != Ab::RAZE_NEAR));
    assert!(history.iter().any(|held| held.ability == Ab::BATTLE_HUNGER));
}

#[test]
fn spell_steal_never_remembers_passives_innates_or_its_own_spell_and_allows_toggles() {
    for id in [
        Ab::ARCANE_SUPREMACY,
        Ab::CURIOSITY,
        Ab::SPELL_STEAL,
        Ab::PUCKISH,
    ] {
        assert!(!crate::game::systems::stealable(id), "{id:?}");
    }
    for id in [
        Ab::ILLUSORY_ORB,
        Ab::ROT,
        Ab::PULSE_NOVA,
        Ab::VOODOO_RESTORATION,
    ] {
        assert!(crate::game::systems::stealable(id), "{id:?}");
    }
}

#[test]
fn an_item_use_preserves_rot_as_the_last_stealable_spell() {
    let mut f = rubick(2500);
    let pudge = donor(&mut f, 2, HeroId::PUDGE, 600, 2);
    let rot = book_entry(&f.world, pudge, Ab::ROT).unwrap() as u8;
    cast(&mut f.world, pudge, rot, Target::None);
    super::hero_harness::give_item(&mut f.world, pudge, SlotId(2), bota_proto::ItemId::DAGON);
    assert!(f.world.begin_item(pudge, 0, Target::Unit(wire_id(f.hero))));
    f.step(10);
    assert_eq!(
        f.world.rubick.source_of(pudge).map(|source| source.ability),
        Some(Ab::ROT)
    );
    ready(&mut f.world, f.hero);
    f.world.begin_ability(
        f.hero,
        AbilitySlot(SPELL_STEAL),
        Target::Unit(wire_id(pudge)),
    );
    f.step(30);
    assert_eq!(stolen(&f.world, f.hero), [Ab::ROT]);
    let rot = book_entry(&f.world, f.hero, Ab::ROT).unwrap() as u8;
    cast(&mut f.world, f.hero, rot, Target::None);
    assert!(f.has_modifier(f.hero, |held| matches!(
        held.kind,
        bota_core::ModifierKind::Rot { .. }
    )));

    assert!(f.world.grant_stolen_spell(f.hero, Ab::MEAT_HOOK, 1, [0; 3]));
    assert_eq!(stolen(&f.world, f.hero), [Ab::MEAT_HOOK]);
    assert!(!f.has_modifier(f.hero, |held| matches!(
        held.kind,
        bota_core::ModifierKind::Rot { .. }
    )));
    assert!(f.world.mark_of(f.hero, Ab::ROT).is_none());
}

fn curiosity_book_off(f: &mut HeroTestFixture) {
    let at = book_entry(&f.world, f.hero, Ab::CURIOSITY).unwrap();
    f.world.abilities.get_mut(f.hero).unwrap().slots[at].level = 0;
    f.world.step();
}

#[test]
fn curiosity_adds_three_tenths_of_a_percent_debuff_and_buff_duration_a_stack() {
    let mut f = rubick(2500);
    let with = stats_of(&f.world, f.hero).debuff_amp_pct;
    assert_eq!(f.world.curiosity_buff_amp_pct(f.hero), 18 * 3 / 10);
    curiosity_book_off(&mut f);
    assert_eq!(
        with - stats_of(&f.world, f.hero).debuff_amp_pct,
        18 * 3 / 10
    );
    assert_eq!(f.world.curiosity_buff_amp_pct(f.hero), 0);
}

#[test]
fn the_curiosity_talent_scales_every_bonus_by_one_and_a_half() {
    let mut f = rubick(2500);
    let base = stats_of(&f.world, f.hero).damage;
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.talents = book.talents.with(bota_proto::TalentSlot(7));
    f.world.ensure_stats(f.hero);
    assert_eq!(stats_of(&f.world, f.hero).damage - base, 18 * 3 / 2 - 18);
    assert_eq!(f.world.curiosity_buff_amp_pct(f.hero), 18 * 3 * 3 / 2 / 10);
}

fn watched_axe(f: &mut HeroTestFixture) -> Entity {
    // Rubick only hurts the Axe where a test says so.
    let disarmed = bota_core::ModifierKind::StatMod {
        effect: Ef::GRAVE_CHILL_DEBUFF,
        delta: bota_core::StatDelta::ZERO,
        flags: bota_core::ModFlags::DISARMED.and(bota_core::ModFlags::UNDISPELLABLE),
        stackable: false,
    };
    let modifier = crate::game::Modifier::new(disarmed, None, None, None);
    f.world.put_modifier(f.hero, modifier);
    let axe = donor(f, 2, HeroId::AXE, 400, 1);
    cast(&mut f.world, axe, 0, Target::None);
    f.step(15);
    assert_eq!(f.world.curiosity_stacks(f.hero), 20);
    axe
}

#[test]
fn a_watched_hero_dying_within_three_seconds_of_the_holders_damage_leaves_one_stack() {
    let mut f = rubick(2500);
    let axe = watched_axe(&mut f);
    super::hero_harness::push_attack_hit(&mut f.world, f.hero, axe, 50);
    f.step(2 * rules::TICKS_PER_SECOND);
    let killer = f.foe;
    f.world.kill_by_hp_removal(killer, axe);
    f.step(2);
    assert_eq!(f.world.curiosity_stacks(f.hero), 19);
    assert!(f.world.rubick.curiosity.is_empty());
}

#[test]
fn a_watched_hero_dying_after_the_grace_period_leaves_nothing() {
    let mut f = rubick(2500);
    let axe = watched_axe(&mut f);
    super::hero_harness::push_attack_hit(&mut f.world, f.hero, axe, 50);
    f.step(4 * rules::TICKS_PER_SECOND);
    let killer = f.foe;
    f.world.kill_by_hp_removal(killer, axe);
    f.step(2);
    assert_eq!(f.world.curiosity_stacks(f.hero), 18);
    assert!(f.world.rubick.kills.is_empty());
}

#[test]
fn spell_steal_counts_the_stolen_spell_as_a_watched_cast() {
    let (f, puck) = rubick_with_orb();
    let charges: Vec<_> = f
        .world
        .rubick
        .curiosity
        .iter()
        .filter(|charge| charge.holder == f.hero && charge.from == puck)
        .map(|charge| charge.stacks)
        .collect();
    // One for watching the orb's cast, one for stealing it, each two stacks at factor 1.
    assert_eq!(charges, [2, 2]);
}

fn shard_rubick() -> (HeroTestFixture, Entity) {
    let mut f = rubick(2500);
    super::hero_harness::grant_shard(&mut f.world, f.hero);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (300, 0));
    f.step(1);
    (f, ally)
}

fn telekinesis_modifier(f: &HeroTestFixture, target: Entity) -> Modifier {
    *f.world
        .modifiers
        .get(target)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == Ef::TELEKINESIS)
        .unwrap()
}

#[test]
fn shard_telekinesis_throws_an_ally_after_half_a_second_without_stunning_it() {
    let (mut f, ally) = shard_rubick();
    let enemy = donor(&mut f, 3, HeroId::PUDGE, 300, 1);
    cast(
        &mut f.world,
        f.hero,
        TELEKINESIS,
        Target::Unit(wire_id(ally)),
    );
    f.step(4);
    assert!(f.has_effect(ally, Ef::TELEKINESIS));
    let lift = f.world.rubick.lifts[0];
    assert!(lift.friendly);
    // `shard_teammate_throw_delay` 0.5 s (15 ticks).
    assert_eq!(telekinesis_modifier(&f, ally).ticks_total, Some(15));
    f.step(20);
    assert!(!f.has_effect(ally, Ef::TELEKINESIS));
    assert!(f.has_effect(enemy, Ef::TELEKINESIS_STUN));
    assert!(!f.has_effect(ally, Ef::TELEKINESIS_STUN));
}

#[test]
fn telekinesis_refuses_an_ally_without_the_shard() {
    let mut f = rubick(2500);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::AXE, (300, 0));
    f.step(1);
    ready(&mut f.world, f.hero);
    f.world.begin_ability(
        f.hero,
        AbilitySlot(TELEKINESIS),
        Target::Unit(wire_id(ally)),
    );
    f.step(5);
    assert!(f.world.rubick.lifts.is_empty());
}

#[test]
fn shard_self_telekinesis_shows_land_self_and_lands_where_it_aims() {
    let (mut f, _) = shard_rubick();
    let origin = f.pos(f.hero);
    cast(
        &mut f.world,
        f.hero,
        TELEKINESIS,
        Target::Unit(wire_id(f.hero)),
    );
    f.step(4);
    assert_eq!(shown_id(&f.world, f.hero, 0), Ab::TELEKINESIS_LAND_SELF);
    let aim = Target::Pos(origin + Vec2::from_ints(0, 2000));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(TELEKINESIS_LAND_SELF), aim)
    );
    // Aghanim's Shard raises the throw to 375 + 225.
    assert_eq!(
        f.world.rubick.lifts[0].land,
        origin + Vec2::from_ints(0, 600)
    );
    f.step(20);
    assert_eq!(shown_id(&f.world, f.hero, 0), Ab::TELEKINESIS);
}

fn grant_rubick_talent(f: &mut HeroTestFixture, slot: u8) {
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.talents = book.talents.with(bota_proto::TalentSlot(slot));
    f.world.ensure_stats(f.hero);
}

#[test]
fn the_mana_talent_takes_40_percent_off_a_stolen_spells_cost_only() {
    let (mut f, puck) = rubick_with_orb();
    let own = f.world.ability_mana_cost(puck, Ab::ILLUSORY_ORB, 3);
    let before = f.world.ability_mana_cost(f.hero, Ab::ILLUSORY_ORB, 3);
    let fade = f.world.ability_mana_cost(f.hero, Ab::FADE_BOLT, 4);
    grant_rubick_talent(&mut f, 3);
    assert_eq!(before, own);
    assert_eq!(
        f.world.ability_mana_cost(f.hero, Ab::ILLUSORY_ORB, 3),
        own - own * 40 / 100
    );
    assert_eq!(f.world.ability_mana_cost(f.hero, Ab::FADE_BOLT, 4), fade);
}

#[test]
fn the_spell_amp_talent_adds_30_percent_to_stolen_spell_hits_only() {
    let (mut f, _) = rubick_with_orb();
    let hero = Some(f.hero);
    assert_eq!(f.world.stolen_spell_amp_bp(hero, Ab::ILLUSORY_ORB), 0);
    grant_rubick_talent(&mut f, 6);
    assert_eq!(f.world.stolen_spell_amp_bp(hero, Ab::ILLUSORY_ORB), 3000);
    assert_eq!(f.world.stolen_spell_amp_bp(hero, Ab::FADE_BOLT), 0);
}

/// Kez's Ability Draft pairs (Raptor Dance with Raven's Veil, Echo Slash with Falcon Rush) are
/// draft bundles, not companion actions: one steal takes one spell.
#[test]
fn a_stolen_spell_brings_none_of_its_draft_bundle() {
    for (spell, bundled) in [
        (Ab::RAPTOR_DANCE, Ab::RAVENS_VEIL),
        (Ab::ECHO_SLASH, Ab::FALCON_RUSH),
        (Ab::RAZE_NEAR, Ab::RAZE_MID),
    ] {
        let mut f = rubick(2500);
        assert!(f.world.grant_stolen_spell(f.hero, spell, 1, [0; 3]));
        assert_eq!(
            stolen(&f.world, f.hero),
            [spell],
            "{bundled:?} stays behind"
        );
    }
}

/// Every companion action of a stolen spell comes with it, not only the first.
#[test]
fn a_stolen_spell_brings_every_companion_action() {
    for (spell, companions) in [
        (Ab::TREE_DANCE, [Ab::PRIMAL_SPRING, Ab::PRIMAL_SPRING_EARLY]),
        (Ab::ANCESTRAL_SPIRIT, [Ab::MOVE_SPIRIT, Ab::RETURN_SPIRIT]),
    ] {
        let mut f = rubick(2500);
        assert!(f.world.grant_stolen_spell(f.hero, spell, 1, [0; 3]));
        let mut want = vec![spell];
        want.extend(companions);
        assert_eq!(stolen(&f.world, f.hero), want);
    }
}

/// With Aghanim's Scepter, a Fire Remnant pushed to the second stolen slot by an Earth Spike
/// keeps Activate Fire Remnant on the HUD, in the companion slot the first spell leaves free.
#[test]
fn the_scepters_second_stolen_spell_keeps_its_companion_reachable() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::FIRE_REMNANT, 1, [0; 3])
    );
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::EARTH_SPIKE, 1, [0; 3])
    );
    f.step(1);
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::EARTH_SPIKE);
    assert_eq!(shown_id(&f.world, f.hero, 4), Ab::FIRE_REMNANT);
    assert_eq!(shown_id(&f.world, f.hero, 7), Ab::ACTIVATE_FIRE_REMNANT);
}

/// Two steals landing on one tick (the Scepter's) take two grant ids.
#[test]
fn two_steals_on_one_tick_take_two_grant_ids() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::FIRE_REMNANT, 1, [0; 3])
    );
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::EARTH_SPIKE, 1, [0; 3])
    );
    let book = f.world.abilities.get(f.hero).unwrap();
    let grant = |id| match book.provenance(book_entry(&f.world, f.hero, id).unwrap()) {
        SlotProvenance::Stolen { grant_id, .. } => grant_id,
        _ => panic!("stolen"),
    };
    assert_ne!(grant(Ab::FIRE_REMNANT), grant(Ab::EARTH_SPIKE));
}

/// A thief that already holds the spell (one it drafted) is refused the steal at the cast,
/// before it pays mana or cooldown for a grant that could not land.
#[test]
fn stealing_a_spell_the_thief_already_holds_is_refused_before_it_is_paid() {
    let mut f = rubick(2500);
    let puck = donor(&mut f, 2, HeroId::PUCK, 600, 3);
    assert!(f.world.edit_ability_book(f.hero, |book| {
        let orb = crate::game::AbilityState {
            id: Ab::ILLUSORY_ORB,
            level: 1,
            cooldown: 0,
            auto_cast: false,
        };
        book.push_entry(orb, SlotProvenance::NativeFixed).is_some()
    }));
    cast(
        &mut f.world,
        puck,
        PUCK_ORB,
        Target::Pos(f.mid + Vec2::from_ints(1600, 0)),
    );
    f.step(5);
    ready(&mut f.world, f.hero);
    let mana = f.world.mana.get(f.hero).unwrap().mana;
    let _ = f.world.begin_ability(
        f.hero,
        AbilitySlot(SPELL_STEAL),
        Target::Unit(wire_id(puck)),
    );
    f.step(45);
    let steal = book_entry(&f.world, f.hero, Ab::SPELL_STEAL).unwrap();
    let book = f.world.abilities.get(f.hero).unwrap();
    assert_eq!(book.slots[steal].cooldown, 0, "no cooldown spent");
    assert!(
        f.world.mana.get(f.hero).unwrap().mana >= mana,
        "no mana spent"
    );
    assert!(f.world.rubick.flights.is_empty());
}

/// Spell Steal never takes a spell whose kit state would outlive the steal: Meepo's clones,
/// Invoker's orbs and Invoke, Morph, Kez's stances, the Spirit Bear, Tempest Double, itself.
#[test]
fn kit_structural_spells_are_never_stealable() {
    for id in [
        Ab::SPELL_STEAL,
        Ab::TEMPEST_DOUBLE,
        Ab::DIVIDED_WE_STAND,
        Ab::FLING_RELEASE,
        Ab::MORPH,
        Ab::MORPH_REPLICATE,
        Ab::QUAS,
        Ab::WEX,
        Ab::EXORT,
        Ab::INVOKE,
        Ab::SWITCH_DISCIPLINE,
        Ab::SPIRIT_BEAR,
    ] {
        assert!(!bota_core::ability_def(id).unwrap().stealable, "{id:?}");
    }
    assert!(bota_core::ability_def(Ab::SUN_STRIKE).unwrap().stealable);
}

/// Invoker presses an orb between spells: the orb is never his last stealable spell.
#[test]
fn an_invoker_orb_is_never_a_steal_source() {
    let mut f = rubick(2500);
    let invoker = donor(&mut f, 2, HeroId::INVOKER, 600, 7);
    cast(&mut f.world, invoker, 0, Target::None);
    f.step(1);
    assert!(f.world.invoker.ring(invoker).is_some(), "Quas pressed");
    assert!(f.world.rubick.source_of(invoker).is_none());
}

/// A Shard Meepo picking up an ally with Divided We Stand leaves Rubick nothing to steal: a
/// stolen one would make the thief Meepo's linked clones for the rest of the match.
#[test]
fn rubick_cannot_steal_divided_we_stand_clones() {
    let mut f = rubick(2500);
    let meepo = donor(&mut f, 2, HeroId::MEEPO, 600, 2);
    super::hero_harness::grant_shard(&mut f.world, meepo);
    let at = f.pos(meepo) + Vec2::from_ints(100, 0);
    let creep = super::hero_harness::spawn_creep(&mut f.world, Team::Dire, at);
    ready(&mut f.world, meepo);
    let pick_up = Target::Unit(wire_id(creep));
    assert!(f.world.begin_ability(meepo, AbilitySlot(5), pick_up));
    f.step(2);
    assert!(
        f.world.rubick.source_of(meepo).is_none(),
        "nothing to steal"
    );
    ready(&mut f.world, f.hero);
    let _ = f.world.begin_ability(
        f.hero,
        AbilitySlot(SPELL_STEAL),
        Target::Unit(wire_id(meepo)),
    );
    f.step(60);
    assert_eq!(f.world.carried_level(f.hero, Ab::DIVIDED_WE_STAND), 0);
    assert!(
        stolen(&f.world, f.hero).is_empty(),
        "no clones of the thief to come"
    );
}

/// Rubick holding a stolen Poof and a rune illusion of himself `x` units west.
fn rubick_with_stolen_poof(x: i32) -> (HeroTestFixture, Entity, u8) {
    let mut f = rubick(2500);
    let meepo = donor(&mut f, 2, HeroId::MEEPO, 600, 2);
    cast(&mut f.world, meepo, 1, Target::Unit(wire_id(meepo)));
    f.step(50);
    assert!(f.world.rubick.source_of(meepo).is_some(), "Poof was cast");
    steal(&mut f, meepo);
    let poof = book_entry(&f.world, f.hero, Ab::POOF).expect("Poof was stolen") as u8;
    let hero = f.hero;
    f.world.make_rune_illusions(hero);
    let illusion = f
        .world
        .illusion
        .iter()
        .find(|(_, illusion)| illusion.of == hero)
        .map(|(unit, _)| unit)
        .expect("a rune illusion of Rubick");
    f.world.transform.get_mut(illusion).unwrap().pos = f.mid + Vec2::from_ints(-x, 0);
    f.world.settle();
    (f, illusion, poof)
}

/// Poof lands only by a Meepo: a thief may Poof onto himself, never across the map to his own
/// illusions.
#[test]
fn a_stolen_poof_cannot_land_by_the_thiefs_own_illusion() {
    let (mut f, illusion, poof) = rubick_with_stolen_poof(5000);
    let start = f.pos(f.hero);
    ready(&mut f.world, f.hero);
    let _ = f
        .world
        .begin_ability(f.hero, AbilitySlot(poof), Target::Unit(wire_id(illusion)));
    f.step(60);
    assert!(f.pos(f.hero).within(start, rules::units(300)));
    ready(&mut f.world, f.hero);
    let near_the_illusion = f.pos(illusion) + Vec2::from_ints(50, 0);
    let _ = f
        .world
        .begin_ability(f.hero, AbilitySlot(poof), Target::Pos(near_the_illusion));
    f.step(60);
    assert!(f.pos(f.hero).within(start, rules::units(300)));
}

#[test]
fn a_stolen_poof_still_poofs_the_thief_onto_himself() {
    let (mut f, _, poof) = rubick_with_stolen_poof(5000);
    let foe_hp = f.hp(f.foe);
    let hero = f.hero;
    f.world.transform.get_mut(f.foe).unwrap().pos = f.pos(hero) + Vec2::from_ints(150, 0);
    f.world.settle();
    cast(&mut f.world, hero, poof, Target::Unit(wire_id(hero)));
    f.step(60);
    assert!(f.hp(f.foe) < foe_hp, "the self-Poof burned beside Rubick");
}

/// A stolen invoked spell keeps its donor's orb levels: an Exort 7 Invoker's Sun Strike deals
/// 415 for the thief too, not the first level's 175.
#[test]
fn a_stolen_invoked_spell_scales_with_its_donors_orbs() {
    let mut f = rubick(2500);
    let invoker = donor(&mut f, 2, HeroId::INVOKER, 600, 7);
    assert_eq!(f.world.orb_level(invoker, Ab::EXORT), 7);
    f.world.rubick.sources.push(crate::game::StealSource {
        caster: invoker,
        ability: Ab::SUN_STRIKE,
        level: 1,
    });
    steal(&mut f, invoker);
    assert_eq!(stolen(&f.world, f.hero), [Ab::SUN_STRIKE]);
    let damage = &bota_core::heroes::invoker::data::INVOKER_SUN_STRIKE_V.damage;
    assert_eq!(f.world.invoked_value(f.hero, damage).int(), 415);
}

/// Spell Steal "Does not trigger spell reflect": a Shard Anti-Mage's Counterspell makes no
/// illusion of it.
#[test]
fn spell_steal_triggers_no_counterspell_reflect() {
    let mut f = rubick(2500);
    let am = donor(&mut f, 2, HeroId::ANTIMAGE, 600, 4);
    super::hero_harness::grant_shard(&mut f.world, am);
    cast(&mut f.world, am, 2, Target::None);
    f.step(1);
    assert!(f.has_effect(am, Ef::COUNTERSPELL));
    ready(&mut f.world, f.hero);
    let _ = f
        .world
        .begin_ability(f.hero, AbilitySlot(SPELL_STEAL), Target::Unit(wire_id(am)));
    f.step(20);
    let illusions = f
        .world
        .entities
        .iter()
        .filter(|&unit| f.world.illusion.get(unit).is_some_and(|held| held.of == am))
        .count();
    assert_eq!(illusions, 0, "Counterspell turned nothing back");
}

/// The ids `unit` holds stolen, in id order.
fn stolen_set(world: &World, unit: Entity) -> Vec<Ab> {
    let mut held = stolen(world, unit);
    held.sort_unstable_by_key(|id| id.0);
    held
}

fn sorted<const N: usize>(mut ids: [Ab; N]) -> [Ab; N] {
    ids.sort_unstable_by_key(|id| id.0);
    ids
}

fn stolen_companion_of(world: &World, unit: Entity, id: Ab) -> Option<Ab> {
    let book = world.abilities.get(unit)?;
    let at = book_entry(world, unit, id)?;
    match book.provenance(at) {
        SlotProvenance::Stolen { companion_of, .. } => companion_of,
        _ => None,
    }
}

/// Spectre's Shadow Step and Haunt share Reality: a Scepter Rubick holding one steals the other,
/// and both keep the one Reality entry they share.
#[test]
fn two_stolen_spells_share_one_companion_reality() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::SHADOW_STEP, 1, [0; 3])
    );
    f.step(1);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::HAUNT, 1, [0; 3]));
    let held = stolen_set(&f.world, f.hero);
    assert_eq!(held, sorted([Ab::HAUNT, Ab::REALITY, Ab::SHADOW_STEP]));
    let owner = stolen_companion_of(&f.world, f.hero, Ab::REALITY);
    assert_eq!(owner, Some(Ab::HAUNT), "the first stolen spell's");
}

/// When the grant holding a shared Reality ends first, Reality passes to the other stolen spell
/// with its cooldown, rather than leaving with the grant.
#[test]
fn a_shared_companion_outlives_the_grant_that_held_it() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::SHADOW_STEP, 1, [0; 3])
    );
    // A lower Spell Steal rank holds the next steal for less time than the first.
    let steal = book_entry(&f.world, f.hero, Ab::SPELL_STEAL).unwrap();
    f.world.abilities.get_mut(f.hero).unwrap().slots[steal].level = 1;
    f.step(1);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::HAUNT, 1, [0; 3]));
    let reality = book_entry(&f.world, f.hero, Ab::REALITY).unwrap();
    f.world.abilities.get_mut(f.hero).unwrap().slots[reality].cooldown = 900;
    let book = f.world.abilities.get(f.hero).unwrap();
    let haunt = book.provenance(book_entry(&f.world, f.hero, Ab::HAUNT).unwrap());
    let SlotProvenance::Stolen { expires_at, .. } = haunt else {
        panic!("a stolen Haunt");
    };
    f.world.tick = expires_at - 1;
    f.step(1);
    let held = stolen_set(&f.world, f.hero);
    assert_eq!(held, sorted([Ab::REALITY, Ab::SHADOW_STEP]));
    let owner = stolen_companion_of(&f.world, f.hero, Ab::REALITY);
    assert_eq!(owner, Some(Ab::SHADOW_STEP));
    let reality = book_entry(&f.world, f.hero, Ab::REALITY).unwrap();
    let cooldown = f.world.abilities.get(f.hero).unwrap().slots[reality].cooldown;
    assert!(cooldown > 800, "Reality keeps its cooldown: {cooldown}");
}

/// Rubick's permanent Curiosity from kills goes with a reset of him, and with a holder that
/// left the match.
#[test]
fn reset_hero_clears_rubick_kill_stacks() {
    let mut f = rubick(2500);
    f.world.cheats = true;
    let kills = |holder| crate::game::CuriosityKills { holder, stacks: 3 };
    let gone = super::hero_harness::spawn_creep(&mut f.world, Team::Radiant, f.mid);
    f.world.rubick.kills = vec![kills(f.hero), kills(gone)];
    f.world.despawn(gone);
    f.step(1);
    assert_eq!(
        f.world.rubick.kills,
        [kills(f.hero)],
        "a vanished holder's go"
    );
    let reset = bota_proto::Cheat::ResetHero;
    f.world
        .cheat(SlotId(0), Some(f.hero), reset, &mut Vec::new());
    assert!(f.world.rubick.kills.is_empty());
    assert!(
        f.world
            .rubick
            .sources
            .iter()
            .all(|source| source.caster != f.hero)
    );
}

/// A stolen spell replaced by another steal takes the timerless modifiers it laid on its
/// thief with it; one with a timer runs out on its own.
#[test]
fn a_replaced_steal_takes_its_timerless_modifiers_with_it() {
    use bota_core::{ModFlags, ModifierKind, StatDelta};
    let mut f = rubick(2500);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::WARCRY, 1, [0; 3]));
    let laid = |effect| ModifierKind::StatMod {
        effect,
        stackable: false,
        delta: StatDelta::ZERO,
        flags: ModFlags::NONE,
    };
    let (kit, timed) = (Ef::WARCRY, Ef::BATTLE_HUNGER);
    f.world
        .apply_ability_mod(f.hero, laid(kit), Some(f.hero), Ab::WARCRY, None);
    f.world
        .apply_ability_mod(f.hero, laid(timed), Some(f.hero), Ab::WARCRY, Some(300));
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::EARTH_SPIKE, 1, [0; 3])
    );
    assert!(
        !f.has_effect(f.hero, kit),
        "the kit modifier left with Warcry"
    );
    assert!(
        f.has_effect(f.hero, timed),
        "a timed one runs out on its own"
    );
}

/// A Scepter Rubick holding Ice Blast first and Fire Remnant second: each companion is
/// reachable. A live Activate Fire Remnant takes the second slot, and Fire Remnant itself moves
/// to the companion slot the idle Release leaves.
#[test]
fn both_scepter_steals_keep_their_companions_reachable() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::FIRE_REMNANT, 1, [0; 3])
    );
    assert!(f.world.grant_stolen_spell(f.hero, Ab::ICE_BLAST, 1, [0; 3]));
    f.step(1);
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::ICE_BLAST);
    assert_eq!(shown_id(&f.world, f.hero, 4), Ab::FIRE_REMNANT);
    assert_eq!(shown_id(&f.world, f.hero, 7), Ab::ICE_BLAST_RELEASE);
    let remnant = book_entry(&f.world, f.hero, Ab::FIRE_REMNANT).unwrap() as u8;
    let aim = Target::Pos(f.mid + Vec2::from_ints(-400, 0));
    cast(&mut f.world, f.hero, remnant, aim);
    f.step(5);
    assert_eq!(shown_id(&f.world, f.hero, 3), Ab::ICE_BLAST);
    assert_eq!(shown_id(&f.world, f.hero, 4), Ab::ACTIVATE_FIRE_REMNANT);
    assert_eq!(shown_id(&f.world, f.hero, 7), Ab::FIRE_REMNANT);
}

/// Every companion a stolen spell brings that can act shows in its spell's place: X Marks'
/// Return while a mark stands, from the Scepter's second slot.
#[test]
fn a_second_stolen_x_marks_shows_its_return_while_a_mark_stands() {
    let mut f = rubick(2500);
    grant_scepter(&mut f.world, f.hero);
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::X_MARKS_THE_SPOT, 1, [0; 3])
    );
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::ILLUSORY_ORB, 1, [0; 3])
    );
    f.step(1);
    assert_eq!(shown_id(&f.world, f.hero, 4), Ab::X_MARKS_THE_SPOT);
    assert_eq!(shown_id(&f.world, f.hero, 7), Ab::ETHEREAL_JAUNT);
    let mark = book_entry(&f.world, f.hero, Ab::X_MARKS_THE_SPOT).unwrap() as u8;
    cast(&mut f.world, f.hero, mark, Target::Unit(wire_id(f.hero)));
    f.step(5);
    assert!(f.world.has_active_x_mark(f.hero));
    assert_eq!(shown_id(&f.world, f.hero, 4), Ab::KUNKKA_RETURN);
    assert_eq!(shown_id(&f.world, f.hero, 7), Ab::X_MARKS_THE_SPOT);
}

/// Spell Steal "Does not trigger spell reflect": a donor under Lotus Orb's Echo Shell gives its
/// spell up and turns nothing back at the thief.
#[test]
fn spell_steal_is_not_reflected_by_lotus_orb() {
    let mut f = rubick(2500);
    let puck = donor(&mut f, 2, HeroId::PUCK, 600, 3);
    super::hero_harness::give_item(&mut f.world, puck, SlotId(2), bota_proto::ItemId::LOTUS_ORB);
    cast(
        &mut f.world,
        puck,
        PUCK_ORB,
        Target::Pos(f.mid + Vec2::from_ints(1600, 0)),
    );
    f.step(5);
    f.use_item_on(2, 0, puck);
    f.step(2);
    assert!(f.has_effect(puck, Ef::LOTUS_ORB_ACTIVE));
    let fade_bolt = Target::Unit(wire_id(puck));
    cast(&mut f.world, f.hero, FADE_BOLT, fade_bolt);
    f.step(5);
    steal(&mut f, puck);
    assert_eq!(
        stolen(&f.world, f.hero),
        [Ab::ILLUSORY_ORB, Ab::ETHEREAL_JAUNT]
    );
    assert!(stolen(&f.world, puck).is_empty(), "nothing turned back");
    assert_eq!(f.world.carried_level(puck, Ab::FADE_BOLT), 0);
}

/// The stolen rank is the donor's when Spell Steal is cast: one the donor learns while the
/// essence flies, or after it lands, leaves the thief's rank as it was.
#[test]
fn the_stolen_rank_is_the_donors_at_the_cast() {
    let mut f = rubick(2500);
    let puck = donor(&mut f, 2, HeroId::PUCK, 600, 3);
    let orb = Target::Pos(f.mid + Vec2::from_ints(1600, 0));
    cast(&mut f.world, puck, PUCK_ORB, orb);
    f.step(5);
    cast(
        &mut f.world,
        f.hero,
        SPELL_STEAL,
        Target::Unit(wire_id(puck)),
    );
    f.step(2);
    assert_eq!(f.world.rubick.flights.len(), 1, "the essence flies");
    let raise = |world: &mut World, rank| {
        let book = world.abilities.get_mut(puck).unwrap();
        let orb = book
            .slots
            .iter_mut()
            .find(|held| held.id == Ab::ILLUSORY_ORB);
        orb.unwrap().level = rank;
    };
    raise(&mut f.world, 4);
    f.step(45);
    assert!(f.world.rubick.flights.is_empty());
    assert_eq!(f.world.carried_level(f.hero, Ab::ILLUSORY_ORB), 3);
    raise(&mut f.world, 1);
    f.step(1);
    assert_eq!(f.world.carried_level(f.hero, Ab::ILLUSORY_ORB), 3);
    assert_eq!(f.world.carried_level(f.hero, Ab::ETHEREAL_JAUNT), 3);
}

#[test]
fn stolen_shrapnel_keeps_spent_charges_across_scepter_slide_re_steal_and_eviction() {
    let mut f = rubick(2500);
    super::hero_harness::grant_scepter(&mut f.world, f.hero);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::SHRAPNEL, 4, [0; 3]));
    assert_eq!(f.world.remaining_charges(f.hero, Ab::SHRAPNEL), Some(3));
    assert!(
        f.world
            .consume_ability_charge(f.hero, Ab::SHRAPNEL)
            .is_some()
    );
    assert_eq!(f.world.remaining_charges(f.hero, Ab::SHRAPNEL), Some(2));

    // Scepter slide moves Shrapnel to the second stolen slot without resetting spent charges.
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::MAGIC_MISSILE, 4, [0; 3])
    );
    assert_eq!(f.world.remaining_charges(f.hero, Ab::SHRAPNEL), Some(2));

    // Re-stealing Shrapnel directly keeps the spent charge count.
    assert!(f.world.grant_stolen_spell(f.hero, Ab::SHRAPNEL, 4, [0; 3]));
    assert_eq!(f.world.remaining_charges(f.hero, Ab::SHRAPNEL), Some(2));

    // Evicting Shrapnel with two other steals and re-stealing it back still preserves debt.
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::LAGUNA_BLADE, 3, [0; 3])
    );
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::FINGER_OF_DEATH, 3, [0; 3])
    );
    f.step(30);
    assert!(f.world.grant_stolen_spell(f.hero, Ab::SHRAPNEL, 4, [0; 3]));
    assert_eq!(f.world.remaining_charges(f.hero, Ab::SHRAPNEL), Some(2));

    // Refresh resets active and remembered charge debt.
    assert!(f.world.refresh_cooldowns(f.hero, false));
    assert_eq!(f.world.remaining_charges(f.hero, Ab::SHRAPNEL), Some(3));
    assert!(f.world.grant_stolen_spell(f.hero, Ab::SHRAPNEL, 4, [0; 3]));
    assert_eq!(f.world.remaining_charges(f.hero, Ab::SHRAPNEL), Some(3));
}

#[test]
fn ad_sync_does_not_inject_permanent_extras_from_stolen_spells() {
    let mut f = rubick(2500);
    f.world.drafted_kits.enabled = true;
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::WUKONGS_COMMAND, 3, [0; 3])
    );
    f.step(2);
    assert!(book_entry(&f.world, f.hero, Ab::MISCHIEF).is_none());
    assert!(book_entry(&f.world, f.hero, Ab::UNTRANSFORM).is_none());
    assert!(
        f.world
            .grant_stolen_spell(f.hero, Ab::MAGIC_MISSILE, 4, [0; 3])
    );
    f.step(2);
    assert!(book_entry(&f.world, f.hero, Ab::WUKONGS_COMMAND).is_none());
    assert!(book_entry(&f.world, f.hero, Ab::MISCHIEF).is_none());
    assert!(book_entry(&f.world, f.hero, Ab::UNTRANSFORM).is_none());
}

/// Build 6997 Telekinesis reaches an enemy 550/575/600/625 away by rank.
#[test]
fn rubick_enemy_telekinesis_reach_grows_with_rank() {
    let f = rubick(620);
    for (level, reach) in [(1, 550), (2, 575), (3, 600), (4, 625)] {
        let range = f
            .world
            .ability_cast_range(f.hero, Ab::TELEKINESIS, level, false);
        assert_eq!(range, reach, "level {level}");
    }
}

#[test]
fn ordered_telekinesis_lands_a_lifted_enemy_at_the_point() {
    let mut f = rubick(480);
    f.cast_hero_projected(Ab::TELEKINESIS, Target::Unit(wire_id(f.foe)));
    f.step(10);
    assert!(f.has_effect(f.foe, Ef::TELEKINESIS));
    let origin = f.world.rubick.lifts[0].origin;
    // KV Telekinesis Land is POINT with a maximum rank-four displacement of 375.
    f.cast_hero_projected(
        Ab::TELEKINESIS_LAND,
        Target::Pos(origin + Vec2::from_ints(0, 600)),
    );
    assert_eq!(
        f.world.rubick.lifts[0].land,
        origin + Vec2::from_ints(0, 375)
    );
}

#[test]
fn ordered_shard_telekinesis_self_lands_at_the_point() {
    let mut f = rubick(800);
    super::hero_harness::grant_shard(&mut f.world, f.hero);
    let origin = f.pos(f.hero);
    f.cast_hero_projected(Ab::TELEKINESIS, Target::Unit(wire_id(f.hero)));
    f.step(6);
    assert!(f.has_effect(f.hero, Ef::TELEKINESIS));
    // Telekinesis Land Self takes a ground point. The aim is within its KV radius.
    let point = origin + Vec2::from_ints(200, 0);
    f.cast_hero_projected(Ab::TELEKINESIS_LAND_SELF, Target::Pos(point));
    assert_eq!(f.world.rubick.lifts[0].land, point);
}
