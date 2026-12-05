//! Dark Seer (`npc_dota_hero_dark_seer`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep, stats_of};
use crate::game::{Entity, Modifier, World, wire_id};

fn ds_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::DARK_SEER, enemy_offset)
}

fn set_ds_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::VACUUM => q,
                    AbilityId::ION_SHELL => w,
                    AbilityId::SURGE => e,
                    AbilityId::WALL_OF_REPLICA => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn dark_seer_base_stats_and_aggrandize_innate_level_up_restore_and_break() {
    let mut f = ds_arena(600);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.attributes.strength, Fixed::from_int(20));
    assert_eq!(st.attributes.agility, Fixed::from_int(19));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(23));
    assert_eq!(st.move_speed, Fixed::from_int(295));
    assert_eq!(st.max_mana, Fixed::from_int(351));
    // Aggrandize innate grants +1 Attack Speed per point of Intelligence (100 base + 19 AGI + 23 INT = 142).
    assert_eq!(
        st.attack_speed,
        Fixed::from_int(142),
        "Aggrandize must grant +1 Attack Speed per INT"
    );

    // Drop HP and Mana to 100 and trigger a level-up via grant_xp.
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(100);
    f.world.mana.get_mut(f.hero).expect("mp").mana = Fixed::from_int(100);
    let mut events = Vec::new();
    let xp_l2 = bota_core::rules::XP_THRESHOLDS[1];
    f.world.grant_xp(0, xp_l2, &mut events);
    assert_eq!(f.world.level.get(f.hero).expect("lvl").0, 2);
    let hp_after = f.hp(f.hero).to_int();
    let mp_after = f.world.mana.get(f.hero).expect("mp").mana.to_int();
    // Level 2 holds 640 HP (200 + 20 * 22 whole Strength) and 375 mana (75 + 12 * 25 whole
    // Intelligence), from 600 and 351 at level 1. A pool keeps its share across the level, and
    // Aggrandize restores 8.5% + 1.5% * 2 = 11.5% of the new maximum on top.
    assert_eq!(
        hp_after, 180,
        "Aggrandize must restore HP on level-up: 100 * 640 / 600 + 11.5% of 640"
    );
    assert_eq!(
        mp_after, 149,
        "Aggrandize must restore Mana on level-up: 100 * 375 / 351 + 11.5% of 375"
    );

    // Under Break, Aggrandize must NOT restore HP or Mana on level-up AND loses +INT Attack Speed.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let broken_as = stats_of(&f.world, f.hero).attack_speed;
    // 100 + 20.5 Agility at level 2, none of the 25.7 Intelligence.
    assert_eq!(
        broken_as,
        Fixed::from_ratio(1205, 10),
        "Break must disable Aggrandize +1 AS per INT"
    );
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(100);
    f.world.mana.get_mut(f.hero).expect("mp").mana = Fixed::from_int(100);
    assert_eq!(stats_of(&f.world, f.hero).max_hp, Fixed::from_int(640));
    f.world.grant_xp(0, 400, &mut events);
    assert_eq!(f.world.level.get(f.hero).expect("lvl").0, 3);
    f.world.refresh_stats();
    assert_eq!(stats_of(&f.world, f.hero).max_hp, Fixed::from_int(700));
    // Break only withholds the 11.5% restore: the pool still keeps its share across the level
    // (100 * 700 / 640 = 109.375), as the real server does for any hero (100 of 620 became 106 of 660).
    assert_eq!(
        f.hp(f.hero).to_int(),
        109,
        "a Broken Dark Seer must keep its health share on level-up without the Aggrandize restore"
    );
}

#[test]
fn vacuum_pulls_damages_destroys_trees_bkb_and_l15_cooldown_talent() {
    let mut f = ds_arena(450);
    set_ds_skills(&mut f, 15, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let center = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(200),
        y: f.pos(f.hero).y,
    };
    // Plant a tree near the vacuum center to verify tree destruction.
    f.world.trees.plant(center, f.world.tick + 600);
    assert!(
        f.world
            .trees
            .nearest(center, Fixed::from_int(150))
            .is_some(),
        "planted tree should exist before Vacuum"
    );

    let q_slot = slot_of(&f.world, f.hero, AbilityId::VACUUM);
    f.cast(0, q_slot, Target::Pos(center));
    // Rank-four Vacuum deals 250 Magical through 27% resistance.
    assert_eq!(
        f.step_hits_of(35, f.foe, bota_proto::Inflictor::Ability(AbilityId::VACUUM)),
        [183]
    );
    assert_eq!(
        f.pos(f.foe),
        center,
        "Vacuum must pull enemy to target center"
    );
    assert!(
        f.world
            .trees
            .nearest(center, Fixed::from_int(150))
            .is_none(),
        "Vacuum must destroy trees within radius_tree"
    );

    // L15 Right talent (`special_bonus_unique_dark_seer_2`, slot 3): -4s Vacuum cooldown.
    let cd_base = f.world.ability_cooldown(f.hero, AbilityId::VACUUM, 4);
    grant_talent(&mut f.world, f.hero, 3);
    let cd_talent = f.world.ability_cooldown(f.hero, AbilityId::VACUUM, 4);
    assert_eq!(cd_base - cd_talent, 120, "-4s cooldown = 120 ticks");

    // 7.42 BKB: Magical damage still hits BKB'd enemy, but pull/stun does NOT apply.
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(q_slot)].cooldown = 0;
    let far_pos = Vec2 {
        x: center.x + Fixed::from_int(250),
        y: center.y,
    };
    f.world.transform.get_mut(f.foe).unwrap().pos = far_pos;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
    );
    f.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    f.cast(0, q_slot, Target::Pos(center));
    // Avatar reduces the same hit by another 60%.
    assert_eq!(
        f.step_hits_of(20, f.foe, bota_proto::Inflictor::Ability(AbilityId::VACUUM)),
        [73]
    );
    assert!(
        f.world.dark_seer.pulls.is_empty(),
        "7.42 BKB: Vacuum must NOT queue a pull on debuff-immune enemy"
    );
    assert_eq!(
        f.pos(f.foe),
        far_pos,
        "7.42 BKB: Vacuum must NOT pull debuff-immune enemy"
    );
    assert!(
        !f.has_effect(f.foe, EffectId::DARK_SEER_VACUUM),
        "7.42 BKB: Vacuum must NOT stun debuff-immune enemy"
    );
}

#[test]
fn ion_shell_ally_enemy_periodic_damage_bkb_talents_and_charges() {
    let mut f = ds_arena(150);
    set_ds_skills(&mut f, 25, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::ION_SHELL);
    f.cast(0, w_slot, Target::Unit(wire_id(f.hero)));
    let damage = f.step_hits_of(
        40,
        f.foe,
        bota_proto::Inflictor::Ability(AbilityId::ION_SHELL),
    );
    assert!(
        f.has_effect(f.hero, EffectId::DARK_SEER_ION_SHELL),
        "Ion Shell buff must be active on Dark Seer"
    );
    // Rank-four Ion Shell deals 90 Magical per second at 0.2 s intervals.
    assert_eq!(damage, [14; 5]);

    // Ion Shell cast on an ENEMY unit must NOT damage that enemy bearer itself,
    // while still damaging other enemies near it.
    let mut f2 = ds_arena(150);
    set_ds_skills(&mut f2, 10, 0, 4, 0, 0);
    f2.world.put_modifier(
        f2.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    let foe2_pos = f2.pos(f2.foe);
    let enemy_creep = spawn_creep(&mut f2.world, Team::Dire, foe2_pos);
    f2.world.refresh_stats();
    let w2 = slot_of(&f2.world, f2.hero, AbilityId::ION_SHELL);
    f2.cast(0, w2, Target::Unit(wire_id(f2.foe)));
    let mut bearer = Vec::new();
    let mut beside = Vec::new();
    for _ in 0..40 {
        for event in f2.world.advance_trusted(&[]) {
            if let bota_proto::EventKind::Damaged { target, amount, .. } = event.kind() {
                if target == wire_id(f2.foe) {
                    bearer.push(amount);
                }
                if target == wire_id(enemy_creep) {
                    beside.push(amount);
                }
            }
        }
    }
    assert_eq!(
        bearer,
        Vec::<i32>::new(),
        "Ion Shell must NEVER damage its own enemy bearer"
    );
    // 90 a second in beats of 0.2 s: 18 on a creep that resists no magic.
    assert!(
        !beside.is_empty() && beside.iter().all(|&blow| blow == 18),
        "Ion Shell on enemy hero must damage adjacent enemy creep: {beside:?}"
    );

    // L25 Right talent (`special_bonus_unique_dark_seer_14`, slot 7): 2 charges on Ion Shell.
    grant_talent(&mut f.world, f.hero, 7);
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(w_slot)].cooldown = 0;
    f.cast(0, w_slot, Target::Unit(wire_id(f.hero)));
    f.step(10);
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[usize::from(w_slot)].cooldown,
        0,
        "With L25 2 charges, first Ion Shell cast leaves a charge ready immediately"
    );
}

#[test]
fn blocked_ion_shell_spends_one_charge_without_locking_the_second() {
    let mut f = ds_arena(250);
    set_ds_skills(&mut f, 25, 0, 4, 0, 0);
    grant_talent(&mut f.world, f.hero, 7);
    let slot = bota_proto::AbilitySlot(slot_of(&f.world, f.hero, AbilityId::ION_SHELL));
    super::hero_harness::give_spell_block(&mut f.world, f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, slot, Target::Unit(wire_id(f.foe)))
    );
    assert!(!f.has_effect(f.foe, EffectId::DARK_SEER_ION_SHELL));
    assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
    assert!(
        f.world
            .begin_ability(f.hero, slot, Target::Unit(wire_id(f.hero)))
    );
    assert!(f.has_effect(f.hero, EffectId::DARK_SEER_ION_SHELL));
    let held = f.world.ability_state(f.hero, slot).unwrap();
    // Both charges are spent; the first started the 9 s it takes one to come back.
    assert_eq!(f.world.project_ability_charges(f.hero, &held).1, 270);
}

#[test]
fn depleted_ion_shell_regains_both_charges() {
    let mut f = ds_arena(600);
    set_ds_skills(&mut f, 25, 0, 4, 0, 0);
    grant_talent(&mut f.world, f.hero, 7);
    let id = AbilityId::ION_SHELL;
    let slot = bota_proto::AbilitySlot(slot_of(&f.world, f.hero, id));
    let target = Target::Unit(wire_id(f.hero));
    assert!(f.world.begin_ability(f.hero, slot, target));
    assert!(f.world.begin_ability(f.hero, slot, target));
    assert!(!f.world.begin_ability(f.hero, slot, target));
    let period = 270; // Ion Shell's 9 s a charge
    assert_eq!(f.world.ability_cooldown(f.hero, id, 4), period);
    f.step(period);
    let held = f.world.ability_state(f.hero, slot).unwrap();
    assert_eq!(f.world.project_ability_charges(f.hero, &held), (1, period));
    f.step(period);
    assert_eq!(f.world.project_ability_charges(f.hero, &held), (2, 0));
}

#[test]
fn surge_friendly_only_haste_phased_shard_trail_and_l25_aoe() {
    let mut f = ds_arena(200);
    set_ds_skills(&mut f, 25, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    let e_slot = slot_of(&f.world, f.hero, AbilityId::SURGE);

    // Friendly-only check: casting Surge on an enemy MUST be refused!
    assert!(
        !f.world.begin_ability(
            f.hero,
            bota_proto::AbilitySlot(e_slot),
            Target::Unit(wire_id(f.foe))
        ),
        "Surge must refuse enemy target"
    );
    assert!(!f.has_effect(f.foe, EffectId::DARK_SEER_SURGE));

    // Cast Surge on self: must reach >= 550 move speed and phased movement.
    f.cast(0, e_slot, Target::Unit(wire_id(f.hero)));
    f.step(15);
    assert!(f.has_effect(f.hero, EffectId::DARK_SEER_SURGE));
    let st = stats_of(&f.world, f.hero);
    assert_eq!(
        st.move_speed,
        Fixed::from_int(550),
        "Surge must grant 550 haste speed"
    );
    assert!(st.phased, "Surge must grant phased movement");

    // Walk past enemy hero so Aghanim's Shard trail drops a damaging/slowing puddle on them.
    let foe_pos = f.pos(f.foe);
    f.order(
        0,
        Order::Move {
            target: Target::Pos(Vec2 {
                x: foe_pos.x + Fixed::from_int(250),
                y: foe_pos.y,
            }),
        },
    );
    // The shard trail deals 40 Magical per second in half-second pulses.
    let damage = f.step_hits_of(60, f.foe, bota_proto::Inflictor::Ability(AbilityId::SURGE));
    assert!(!damage.is_empty());
    assert!(damage.iter().all(|&amount| amount == 15), "{damage:?}");

    // L25 Left talent (`special_bonus_unique_dark_seer_3`, slot 6): 350 AoE Surge hits nearby allies.
    grant_talent(&mut f.world, f.hero, 6);
    let hero_pos = f.pos(f.hero);
    let ally_creep = spawn_creep(&mut f.world, Team::Radiant, hero_pos);
    f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(e_slot)].cooldown = 0;
    f.cast(0, e_slot, Target::Unit(wire_id(f.hero)));
    f.step(15);
    assert!(
        f.has_effect(ally_creep, EffectId::DARK_SEER_SURGE),
        "L25 AoE Surge must buff nearby allied unit"
    );
}

#[test]
fn normal_punch_scepter_distance_charge_damage_stun_knockback_and_illusion() {
    let mut f = HeroTestFixture::with_foe(HeroId::DARK_SEER, HeroId::LINA, 500);
    set_ds_skills(&mut f, 18, 0, 0, 4, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    // Give the enemy 100% evasion to verify Normal Punch grants True Strike!
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::DARK_SEER_SURGE,
                stackable: false,
                delta: bota_core::StatDelta {
                    evasion_pct: 100,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::UNDISPELLABLE,
            },
            None,
            None,
            Some(900),
        ),
    );
    f.world.refresh_stats();

    let np_slot = slot_of(&f.world, f.hero, AbilityId::NORMAL_PUNCH);
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[usize::from(np_slot)].level,
        1,
        "Scepter must grant Normal Punch at level 1"
    );

    // Walk toward the enemy hero to charge Normal Punch travel distance, then attack.
    let foe_pos = f.pos(f.foe);
    let hp_before = f.hp(f.foe);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(90);

    assert!(
        f.hp(f.foe) < hp_before - Fixed::from_int(100),
        "Normal Punch must deal bonus Magical damage on top of attack (lost {:?})",
        hp_before - f.hp(f.foe)
    );
    assert!(
        f.world.abilities.get(f.hero).unwrap().slots[usize::from(np_slot)].cooldown > 0,
        "Normal Punch must go on cooldown after proccing"
    );
    let ill_count = f
        .world
        .entities
        .iter()
        .filter(|&e| {
            f.world.alive(e)
                && f.world.illusion.get(e).is_some_and(|i| i.owner() == f.hero)
                && f.world.team.get(e) == Some(&Team::Radiant)
        })
        .count();
    assert_eq!(
        ill_count, 1,
        "Normal Punch must spawn a controlled illusion of the struck enemy hero"
    );
    assert_ne!(
        f.pos(f.foe),
        foe_pos,
        "Normal Punch must knock back the struck enemy hero"
    );
}

#[test]
fn wall_of_replica_spawns_enemy_illusions_slows_damages_talents_and_teardown() {
    let mut f = ds_arena(300);
    set_ds_skills(&mut f, 20, 0, 0, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    // L20 Right talent (`special_bonus_unique_dark_seer_13`, slot 5): -40s Wall cooldown.
    let cd_base = f
        .world
        .ability_cooldown(f.hero, AbilityId::WALL_OF_REPLICA, 3);
    grant_talent(&mut f.world, f.hero, 5);
    let cd_talent = f
        .world
        .ability_cooldown(f.hero, AbilityId::WALL_OF_REPLICA, 3);
    assert_eq!(cd_base - cd_talent, 1200, "-40s cooldown = 1200 ticks");

    // Verify Wall of Replica slow pierces Debuff Immunity (SPELL_IMMUNITY_ENEMIES_YES).
    let base_ms = stats_of(&f.world, f.foe).move_speed;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();
    let r_slot = slot_of(&f.world, f.hero, AbilityId::WALL_OF_REPLICA);
    let foe_pos = f.pos(f.foe);
    f.cast(0, r_slot, Target::Pos(foe_pos));
    // Rank-three Wall deals 55 Magical through Pudge’s 27% and Avatar’s 60%.
    assert_eq!(
        f.step_hits_of(
            20,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::WALL_OF_REPLICA)
        ),
        [17]
    );
    assert!(
        f.has_effect(f.foe, EffectId::DARK_SEER_WALL_SLOW),
        "Wall of Replica must slow crossing enemy hero even through BKB"
    );
    assert_eq!(base_ms, Fixed::from_int(280));
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_int(168),
        "Wall of Replica slow must cut BKB'd enemy's move speed by 40%"
    );
    let replicas: Vec<Entity> = f
        .world
        .entities
        .iter()
        .filter(|&e| {
            f.world.alive(e)
                && f.world.illusion.get(e).is_some_and(|i| i.owner() == f.hero)
                && f.world.team.get(e) == Some(&Team::Radiant)
        })
        .collect();
    assert_eq!(
        replicas.len(),
        1,
        "Wall of Replica must spawn exactly 1 controlled illusion of the crossing enemy hero"
    );

    // Clean teardown on ResetHero removes walls and illusions.
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(f.world.dark_seer.walls.is_empty(), "Reset must clear walls");
    assert!(
        f.world.dark_seer.owned_illusions.is_empty(),
        "Reset must clear tracked illusions"
    );
}

#[test]
fn wall_replica_projects_the_enemy_template_sheet() {
    let mut f = ds_arena(300);
    set_ds_skills(&mut f, 18, 0, 0, 0, 3);
    let sven = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (650, 0));
    f.set_level_and_skills(sven, 7, [4, 0, 0, 0]);
    let at = f.pos(sven);
    assert!(f.world.cast_wall_of_replica(f.hero, 2, Target::Pos(at)));
    f.step(12);

    let replica = f
        .world
        .entities
        .iter()
        .find(|&e| {
            f.world.illusion_from(e, AbilityId::WALL_OF_REPLICA)
                && f.world.hero.get(e) == Some(&HeroId::SVEN)
        })
        .expect("Sven crossed the wall");
    let original = super::support::shown(&f.world, None, sven);
    let copied = super::support::shown(&f.world, None, replica);
    assert_eq!(copied.hero, original.hero);
    assert_eq!(copied.attributes, original.attributes);
    let skills = |unit: &bota_proto::UnitView| {
        unit.abilities
            .iter()
            .map(|skill| (skill.id, skill.level))
            .collect::<Vec<_>>()
    };
    assert_eq!(skills(&copied), skills(&original));
    let enemy_copy = super::support::shown(&f.world, Some(Team::Dire), replica);
    // Valve's 6.85 appearance note identifies Wall replicas to opponents.
    assert!(copied.is_illusion && enemy_copy.is_illusion);
    let enemy_marker = enemy_copy
        .effects
        .iter()
        .find(|effect| effect.id == EffectId::ILLUSION)
        .unwrap();
    assert_eq!(
        (enemy_marker.ticks_left, enemy_marker.ticks_total),
        (None, None)
    );
    assert!(
        enemy_copy
            .abilities
            .iter()
            .all(|skill| skill.level.is_none())
    );
}

#[test]
fn enemy_illusion_rune_pickup_preserves_wall_replica_and_no_cross_team_leak() {
    let mut f = ds_arena(300);
    f.world.all_vision = false;
    set_ds_skills(&mut f, 18, 0, 0, 0, 3);
    let sven = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (650, 0));
    f.set_level_and_skills(sven, 7, [4, 0, 0, 0]);
    let at = f.pos(sven);
    assert!(f.world.cast_wall_of_replica(f.hero, 2, Target::Pos(at)));
    f.step(12);

    let replica = f
        .world
        .entities
        .iter()
        .find(|&e| {
            f.world.illusion_from(e, AbilityId::WALL_OF_REPLICA)
                && f.world.hero.get(e) == Some(&HeroId::SVEN)
        })
        .expect("Sven crossed the wall");

    // Move Sven far into fog, raise his level/talents, and have him pick up an Illusion Rune.
    f.world.transform.get_mut(sven).unwrap().pos = Vec2::from_ints(5000, 5000);
    f.world.set_order(sven, crate::game::UnitOrder::Stand);
    f.step(2);
    f.set_level_and_skills(sven, 15, [4, 0, 0, 0]);
    assert!(f.world.learn_talent(sven, bota_proto::TalentSlot(0)));
    f.world.make_rune_illusions(sven);
    f.step(1);

    assert!(
        f.world.alive(replica),
        "enemy Illusion Rune pickup must never despawn Radiant's Wall replica of that enemy"
    );
    assert_eq!(
        f.world.illusion.get(replica).unwrap().owner(),
        f.hero,
        "Wall replica remains owned by Dark Seer"
    );

    // Controlling Radiant's own Wall replica while Dire Sven is in fog must not expose Sven's
    // live level or talents to Radiant.
    let radiant_view = f.world.view(Team::Radiant);
    let sven_player = radiant_view
        .players
        .iter()
        .find(|p| p.hero == HeroId::SVEN)
        .expect("Sven seat");
    assert_eq!(
        sven_player.level, 7,
        "cross-team replica must not leak unseen enemy hero's new level"
    );
    assert!(
        !radiant_view
            .talents
            .iter()
            .any(|t| t.slot == sven_player.slot),
        "cross-team replica must not leak unseen enemy hero's talents"
    );

    // When Dire Sven walks back into Radiant vision (with no Dire-owned illusions of his own),
    // Radiant must see Sven's real unit ID (not hidden by Radiant's own Wall replica).
    let sven_rune_illusions: Vec<_> = f
        .world
        .entities
        .iter()
        .filter(|&e| f.world.illusion.get(e).is_some_and(|il| il.owner() == sven))
        .collect();
    for e in sven_rune_illusions {
        f.world.despawn(e);
    }
    f.world.transform.get_mut(sven).unwrap().pos = f.pos(f.hero) + Vec2::from_ints(200, 0);
    f.step(2);
    let radiant_view = f.world.view(Team::Radiant);
    let sven_player = radiant_view
        .players
        .iter()
        .find(|p| p.hero == HeroId::SVEN)
        .expect("Sven seat");
    assert_eq!(
        sven_player.unit,
        Some(wire_id(sven)),
        "enemy-controlled replica must not hide the real hero's unit ID from that enemy team"
    );
}

#[test]
fn surge_with_its_aoe_talent_buffs_allies_at_the_ordered_point() {
    let mut f = ds_arena(700);
    set_ds_skills(&mut f, 25, 0, 0, 4, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (450, 0));
    let book = f.world.abilities.get_mut(f.hero).unwrap();
    book.talents = book.talents.with(bota_proto::TalentSlot(6));
    let point = f.pos(ally);
    f.cast_hero_projected(AbilityId::SURGE, Target::Pos(point));
    f.step(15);
    // The L25 KV talent is a 350-unit area. The caster stands outside it.
    assert_eq!(
        (
            f.has_effect(ally, EffectId::DARK_SEER_SURGE),
            f.has_effect(f.hero, EffectId::DARK_SEER_SURGE)
        ),
        (true, false)
    );
    assert_eq!(stats_of(&f.world, ally).move_speed, Fixed::from_int(550));
}

#[test]
fn ion_shell_accepts_a_friendly_summon_and_applies_its_full_duration() {
    let mut f = ds_arena(800);
    set_ds_skills(&mut f, 7, 0, 4, 0, 0);
    let spirit = f.world.spawn_timed_summon(
        f.hero,
        AbilityId::FORGE_SPIRIT,
        &bota_core::heroes::invoker::FORGED_SPIRIT_UNITS[0][0],
        f.mid + Vec2::from_ints(250, 0),
        300,
        None,
        2,
    );
    f.world.settle();
    f.cast_hero_projected(AbilityId::ION_SHELL, Target::Unit(wire_id(spirit)));
    f.step(15);
    let duration = f
        .world
        .modifiers
        .get(spirit)
        .unwrap()
        .active()
        .find(|m| m.kind.effect_id() == EffectId::DARK_SEER_ION_SHELL)
        .and_then(|m| m.ticks_total);
    // Rank-four KV duration is 26 seconds on a hero or basic unit.
    assert_eq!(duration, Some(26 * bota_core::rules::TICKS_PER_SECOND));
}
