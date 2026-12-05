//! Jakiro (`npc_dota_hero_jakiro`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, Cheat, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Command, Entity, Modifier, UnitOrder, World, wire_id};

fn jak_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::JAKIRO, enemy_offset)
}

fn set_jak_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::DUAL_BREATH => q,
                    AbilityId::ICE_PATH => w,
                    AbilityId::LIQUID_FIRE | AbilityId::LIQUID_ICE => e,
                    AbilityId::MACROPYRE => r,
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
fn dual_breath_ice_slow_and_delayed_fire_burn_with_dormant_bkb() {
    let mut f = jak_arena(400);
    set_jak_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let ms_before = stats_of(&f.world, f.foe).move_speed;
    let hp_before = f.hp(f.foe);
    let q_slot = slot_of(&f.world, f.hero, AbilityId::DUAL_BREATH);
    f.cast(0, q_slot, Target::Pos(f.pos(f.foe)));
    f.step(60);

    assert!(
        f.world.has_effect(f.foe, EffectId::DUAL_BREATH_SLOW),
        "Dual Breath Ice wave must slow target"
    );
    // KV slow_movement_speed_pct level 4 = -40 of Pudge's 280.
    assert_eq!(ms_before, Fixed::from_int(280));
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_int(168),
        "Dual Breath slow must cut move speed by 40%"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::DUAL_BREATH_BURN),
        "Dual Breath Fire wave must apply burn DoT"
    );
    // Kept weak: the burn's tick cadence is not in the KV (only burn_damage per second).
    assert!(
        f.hp(f.foe) < hp_before,
        "Dual Breath burn must deal Magical damage"
    );

    // BKB: Fire burn Magical DoT damages BKB'd enemy; Ice slow attaches dormantly and activates
    // once BKB expires.
    let mut f = jak_arena(400);
    set_jak_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(50)),
    );
    f.world.refresh_stats();
    let ms_bkb = stats_of(&f.world, f.foe).move_speed;
    let hp_bkb = f.hp(f.foe);
    f.cast(0, q_slot, Target::Pos(f.pos(f.foe)));
    f.step(40);
    assert!(
        f.hp(f.foe) < hp_bkb,
        "Dual Breath Fire wave Magical DoT must damage BKB'd enemy under 7.42"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        ms_bkb,
        "Dual Breath Ice slow must be suppressed while BKB is active"
    );
    f.step(15);
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_int(168),
        "Dormant Dual Breath Ice slow must activate when BKB expires"
    );
}

#[test]
fn ice_path_delayed_stun_and_damage_with_dormant_bkb_stun() {
    let mut f = jak_arena(500);
    set_jak_skills(&mut f, 10, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::ICE_PATH);
    f.cast(0, w_slot, Target::Pos(f.pos(f.foe)));
    // Ice Path deals 50 Magical through 27% resistance.
    assert_eq!(
        f.step_hits_of(
            35,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::ICE_PATH)
        ),
        [37]
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::ICE_PATH_STUN),
        "Ice Path must apply stun debuff"
    );
    assert!(f.world.held(f.foe), "Ice Path must stun enemy");

    // BKB: Magical damage lands; stun attaches dormantly and activates when BKB expires early.
    let mut f = jak_arena(500);
    set_jak_skills(&mut f, 10, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(45)),
    );
    f.world.refresh_stats();
    f.cast(0, w_slot, Target::Pos(f.pos(f.foe)));
    // Avatar reduces the same 50 Magical by another 60%.
    assert_eq!(
        f.step_hits_of(
            35,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::ICE_PATH)
        ),
        [15]
    );
    assert!(
        !f.world.held(f.foe),
        "Ice Path stun must be suppressed while BKB is active"
    );
    f.step(15);
    assert!(
        f.world.held(f.foe),
        "Dormant Ice Path stun must activate once BKB expires"
    );
}

#[test]
fn liquid_fire_and_ice_share_levels_and_cooldowns_and_respect_bkb() {
    let mut f = jak_arena(400);
    let lf_slot = slot_of(&f.world, f.hero, AbilityId::LIQUID_FIRE);
    let li_slot = slot_of(&f.world, f.hero, AbilityId::LIQUID_ICE);

    // Lockstep leveling: learning Liquid Fire levels Liquid Ice in lockstep for 1 point!
    assert!(f.world.learn(f.hero, usize::from(lf_slot)));
    assert_eq!(f.world.carried_level(f.hero, AbilityId::LIQUID_FIRE), 1);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::LIQUID_ICE), 1);

    set_jak_skills(&mut f, 10, 0, 0, 4, 0);
    let foe_pos = f.pos(f.foe);
    let near_creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + Fixed::from_int(150),
            y: foe_pos.y,
        },
    );

    // Cast Liquid Fire: without Shard, puts Liquid Ice on cooldown too and burns AoE.
    f.cast(0, lf_slot, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(
        f.world.has_effect(f.foe, EffectId::LIQUID_FIRE_BURN),
        "Liquid Fire must burn primary target"
    );
    assert!(
        f.world.has_effect(near_creep, EffectId::LIQUID_FIRE_BURN),
        "Liquid Fire must splash burn to nearby enemies"
    );
    let li_cd = f.world.abilities.get(f.hero).unwrap().slots[usize::from(li_slot)].cooldown;
    // KV cooldown level 4 = 4 s = 120 ticks, started as the attack launches: the 0.4 s attack
    // point at 100 + 25.8 agility attack speed is 0.318 s, 10 ticks after the order tick, so 10
    // of the 20 stepped ticks have counted it down.
    assert_eq!(
        li_cd, 110,
        "Without Shard, Liquid Fire must share cooldown with Liquid Ice"
    );

    // Liquid Fire attack-speed slow must NOT pierce BKB (suppressed while BKB is active).
    let mut fb = jak_arena(400);
    set_jak_skills(&mut fb, 10, 0, 0, 4, 0);
    fb.world.put_modifier(
        fb.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(150)),
    );
    fb.world.refresh_stats();
    let as_bkb = stats_of(&fb.world, fb.foe).attack_speed;
    fb.cast(0, lf_slot, Target::Unit(wire_id(fb.foe)));
    fb.step(20);
    assert_eq!(
        stats_of(&fb.world, fb.foe).attack_speed,
        as_bkb,
        "Liquid Fire attack speed slow must be suppressed by BKB"
    );
}

#[test]
fn liquid_fire_and_ice_use_independent_ability_cooldowns_with_shard() {
    for (ability, other, effect) in [
        (
            AbilityId::LIQUID_FIRE,
            AbilityId::LIQUID_ICE,
            EffectId::LIQUID_FIRE_BURN,
        ),
        (
            AbilityId::LIQUID_ICE,
            AbilityId::LIQUID_FIRE,
            EffectId::LIQUID_ICE_DEBUFF,
        ),
    ] {
        let mut f = jak_arena(400);
        set_jak_skills(&mut f, 10, 0, 0, 4, 0);
        grant_shard(&mut f.world, f.hero);
        f.world.set_order(f.hero, UnitOrder::Stand);
        f.world.set_order(f.foe, UnitOrder::Stand);
        let slot = bota_proto::AbilitySlot(slot_of(&f.world, f.hero, ability));
        let other_slot = bota_proto::AbilitySlot(slot_of(&f.world, f.hero, other));
        assert!(
            f.world
                .begin_ability(f.hero, slot, Target::Unit(wire_id(f.foe)))
        );
        // KV cooldown level 4 = 4s = 120 ticks, set whole by the cast.
        assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 120);
        assert_eq!(
            f.world.ability_state(f.hero, other_slot).unwrap().cooldown,
            0
        );
        f.step(25);
        assert!(f.has_effect(f.foe, effect));
    }
}

#[test]
fn double_trouble_innate_fires_two_projectiles_and_shared_range_talent() {
    let mut f = jak_arena(350);
    let hp_before = f.hp(f.foe);
    f.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
        queue: false,
        seq: 0,
    }]);
    // Step through 1 attack point + projectile flight + 0.2s second attack delay + second flight.
    f.step(35);
    assert!(
        f.hp(f.foe) < hp_before,
        "Double Trouble attacks must damage target"
    );
    // Verify L15 Right shared attack range talent (+175).
    let range_before = stats_of(&f.world, f.hero).attack_range;
    grant_talent(&mut f.world, f.hero, 3);
    assert_eq!(
        stats_of(&f.world, f.hero).attack_range,
        range_before + Fixed::from_int(175),
        "L15 Right talent must grant +175 attack range"
    );
}

#[test]
fn double_trouble_second_projectile_skips_vanguard_block_rolls() {
    let mut f = jak_arena(350);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::VANGUARD);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::RAPIER);
    let block = stats_of(&f.world, f.foe).damage_blocks[0].expect("Vanguard damage block");
    // KV item_vanguard block_damage_melee 50 (Pudge carries it).
    assert_eq!(block.amount, 50);

    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    let mut block_states = Vec::new();
    for _ in 0..45 {
        for event in f.world.step() {
            if matches!(event.kind(), EventKind::Damaged { source: Some(source), target, inflictor: None, .. }
                if source == wire_id(f.hero) && target == wire_id(f.foe))
            {
                let state = f
                    .world
                    .prd
                    .get(f.foe)
                    .and_then(|bank| bank.block.as_ref())
                    .expect("Vanguard rolls against the primary attack")
                    .state();
                block_states.push(state);
            }
        }
        if block_states.len() >= 2 {
            break;
        }
    }
    let [primary, second] = block_states.as_slice() else {
        panic!("both attacks must land on the Vanguard carrier: {block_states:?}");
    };
    assert_eq!(primary, second, "the second attack must skip damage block");
}

#[test]
fn liquid_ice_attack_bonus_resumes_after_debuff_immunity() {
    let mut f = jak_arena(350);
    set_jak_skills(&mut f, 10, 0, 0, 4, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(35)),
    );
    let slot = slot_of(&f.world, f.hero, AbilityId::LIQUID_ICE);
    f.cast(0, slot, Target::Unit(wire_id(f.foe)));
    f.step(20);
    f.world.set_order(f.hero, UnitOrder::Stand);
    assert!(f.world.has_effect(f.foe, EffectId::LIQUID_ICE_DEBUFF));
    assert!(f.world.is_debuff_immune(f.foe));

    let foe = f.foe;
    let hero = f.hero;
    let attack_bonus = |world: &mut World| {
        let mut hit = crate::game::Hit::spell(
            Some(hero),
            None,
            foe,
            50,
            bota_proto::DamageKind::Physical,
            bota_core::rules::NOMINAL_BP,
        );
        hit.attack = true;
        hit.spell = false;
        world.hits.push_back(hit);
        let events = world.step();
        super::hero_harness::damage_from(
            &events,
            hero,
            foe,
            Some(Inflictor::Ability(AbilityId::LIQUID_ICE)),
        )
    };
    assert_eq!(
        attack_bonus(&mut f.world),
        None,
        "a dormant Liquid Ice debuff must not proc"
    );

    f.step(15);
    assert!(!f.world.is_debuff_immune(f.foe));
    assert!(f.world.has_effect(f.foe, EffectId::LIQUID_ICE_DEBUFF));
    // Rank-four Liquid Ice deals 32 Magical through 27% resistance.
    assert_eq!(
        attack_bonus(&mut f.world),
        Some(24),
        "the same debuff procs once immunity lifts"
    );
}

#[test]
fn liquid_orb_orders_use_extended_attack_range() {
    for (ability, effect) in [
        (AbilityId::LIQUID_FIRE, EffectId::LIQUID_FIRE_BURN),
        (AbilityId::LIQUID_ICE, EffectId::LIQUID_ICE_DEBUFF),
    ] {
        let mut f = jak_arena(705);
        set_jak_skills(&mut f, 15, 0, 0, 4, 0);
        grant_talent(&mut f.world, f.hero, 3);
        give_item(&mut f.world, f.hero, SlotId(0), ItemId::DRAGON_LANCE);
        let from = f.pos(f.hero);
        let slot = slot_of(&f.world, f.hero, ability);

        f.cast(0, slot, Target::Unit(wire_id(f.foe)));
        assert_eq!(super::support::swinging(&f.world, f.hero), Some(f.foe));
        f.step(45);

        assert!(
            f.world.has_effect(f.foe, effect),
            "{ability:?} reaches its target"
        );
        assert_eq!(f.pos(f.hero), from, "{ability:?} needs no walk into range");
    }
}

#[test]
fn macropyre_scepter_pure_bkb_pierce_ice_edge_slow_and_teardown() {
    let mut f = jak_arena(500);
    set_jak_skills(&mut f, 18, 0, 0, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(200)),
    );
    f.world.refresh_stats();

    // Place a second BKB'd enemy in the ice-edge band outside the burn.
    let hero_pos = f.pos(f.hero);
    let edge_foe = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: hero_pos.x + Fixed::from_int(500),
            y: hero_pos.y + Fixed::from_int(300),
        },
    );
    f.world.put_modifier(
        edge_foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(200)),
    );
    f.world.refresh_stats();
    let edge_ms_before = stats_of(&f.world, edge_foe).move_speed;

    let r_slot = slot_of(&f.world, f.hero, AbilityId::MACROPYRE);
    let foe_at = f.pos(f.foe);
    let hits = f.cast_hits((0, r_slot, Target::Pos(foe_at)), 60, f.foe);

    assert!(
        f.world.has_effect(f.foe, EffectId::MACROPYRE_BURN),
        "Macropyre must apply burn modifier"
    );
    // KV damage level 3 = 180 per second in 0.5s ticks: 90 Pure each, unmitigated by BKB or MR.
    // Kept open: how many ticks fall in 60 steps depends on where the path starts.
    assert!(!hits.is_empty());
    assert!(
        hits.iter().all(|&hit| hit == 90),
        "Scepter Macropyre must deal Pure damage piercing BKB: {hits:?}"
    );
    assert!(
        f.world.has_effect(edge_foe, EffectId::MACROPYRE_ICE_SLOW),
        "Scepter Macropyre must apply ice-edge slow along outer border"
    );
    assert!(!f.world.has_effect(edge_foe, EffectId::MACROPYRE_BURN));
    assert!(f.world.is_debuff_immune(edge_foe));
    // KV ice_edge_movement_slow 60 of the creep's 325.
    assert_eq!(edge_ms_before, Fixed::from_int(325));
    assert_eq!(
        stats_of(&f.world, edge_foe).move_speed,
        Fixed::from_int(130),
        "Scepter Macropyre ice-edge slow must pierce BKB"
    );

    assert_reset_clears_macropyre(&mut f);
}

fn assert_reset_clears_macropyre(f: &mut HeroTestFixture) {
    // ResetHero cleans up active Macropyre zones.
    f.world.cheats = true;
    f.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cheat {
            cheat: Cheat::ResetHero,
        },
        queue: false,
        seq: 0,
    }]);
    f.step(1);
    assert!(
        f.world.owned_effects.records.macropyres.is_empty(),
        "ResetHero must clear active Macropyre zones"
    );
}

#[test]
fn manual_liquid_fire_and_ice_require_a_ready_attack() {
    for ability in [AbilityId::LIQUID_FIRE, AbilityId::LIQUID_ICE] {
        let mut f = jak_arena(200);
        set_jak_skills(&mut f, 1, 0, 0, 1, 0);
        let slot = bota_proto::AbilitySlot(slot_of(&f.world, f.hero, ability));
        let foe = Target::Unit(wire_id(f.foe));
        f.order(0, Order::Attack { target: foe });
        let released = (0..25).any(|_| {
            f.world.step().iter().any(|event| matches!(
                event, crate::game::Event::AttackLaunched { attacker, .. } if *attacker == wire_id(f.hero)
            ))
        });
        assert!(released, "the normal attack must launch first");
        let mana = f.world.mana.get(f.hero).unwrap().mana;
        assert!(!f.world.begin_ability(f.hero, slot, foe));
        assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
        assert_eq!(f.world.mana.get(f.hero).unwrap().mana, mana);
    }
}

#[test]
fn liquid_fire_targets_bkb_enemy_and_enemy_tower() {
    let mut f = jak_arena(250);
    set_jak_skills(&mut f, 7, 0, 0, 4, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(180)),
    );
    f.world.refresh_stats();
    let lf_slot = bota_proto::AbilitySlot(slot_of(&f.world, f.hero, AbilityId::LIQUID_FIRE));
    assert!(
        f.world
            .begin_ability(f.hero, lf_slot, Target::Unit(wire_id(f.foe))),
        "Liquid Fire must remain castable on a Debuff Immune enemy hero"
    );
    f.step(20);
    assert!(
        f.world.has_effect(f.foe, EffectId::LIQUID_FIRE_BURN),
        "Liquid Fire burn applies dormantly on BKB enemy"
    );

    // Liquid Fire must also remain castable on enemy towers and apply burn damage.
    let mut ft = jak_arena(250);
    set_jak_skills(&mut ft, 7, 0, 0, 4, 0);
    let lf_slot_t = bota_proto::AbilitySlot(slot_of(&ft.world, ft.hero, AbilityId::LIQUID_FIRE));
    let tpos = ft.pos(ft.hero) + Vec2::from_ints(250, 0);
    let tower = ft
        .world
        .spawn_unit(bota_core::tower_def(1), Team::Dire, tpos);
    ft.world.set_order(ft.hero, UnitOrder::Stand);
    ft.step(1);
    let hp_before = ft.hp(tower);
    assert!(
        ft.world
            .begin_ability(ft.hero, lf_slot_t, Target::Unit(wire_id(tower))),
        "Liquid Fire must remain castable on an enemy tower"
    );
    ft.step(40);
    assert!(
        ft.world.has_effect(tower, EffectId::LIQUID_FIRE_BURN) && ft.hp(tower) < hp_before,
        "Liquid Fire must burn and damage enemy towers"
    );
}
