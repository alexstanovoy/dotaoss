//! Sven (npc_dota_hero_sven) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, NeutralAbility, Talent, rules};
use bota_proto::{
    AbilitySlot, DamageKind, EffectId, Fixed, HeroId, ItemId, ItemSlot, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use crate::game::{
    AbilityState, Command, Dispel, DispelPower, Entity, ItemStack, Level, Modifier, Seat, World,
    wire_id,
};

use super::support::*;

const STORM_BOLT: u8 = 0;
const WARCRY: u8 = 2;
const GODS_STRENGTH: u8 = 3;

fn spawn_seated(world: &mut World, slot: u8, team: Team, hero: HeroId, at: Vec2) -> Entity {
    let unit = world.spawn_hero(team, at, SlotId(slot), hero);
    let mut seat = Seat::new(SlotId(slot), team, hero, 0, rules::STASH_SLOTS);
    seat.unit = Some(unit);
    world.seats.push(seat);
    unit
}

fn sven_arena(enemy_offset: i32) -> (World, Entity, Entity) {
    let mut world = World::new();
    world.all_vision = true;
    let mid = Vec2::from_ints(9000, 9000);
    let sven = spawn_seated(&mut world, 0, Team::Radiant, HeroId::SVEN, mid);
    let foe = spawn_seated(
        &mut world,
        1,
        Team::Dire,
        HeroId::PUDGE,
        mid + Vec2::from_ints(enemy_offset, 0),
    );
    world.refresh_stats();
    world.refresh_sight();
    (world, sven, foe)
}

fn order_for(world: &mut World, slot: u8, order: Order) {
    world.advance_trusted(&[Command {
        slot: SlotId(slot),
        unit: None,
        order,
        queue: false,
        seq: 0,
    }]);
    assert!(
        world.refused.is_empty(),
        "order {order:?} refused: {:?}",
        world.refused
    );
}

fn give_item(world: &mut World, unit: Entity, owner: SlotId, item: ItemId) {
    let stack = ItemStack::bought(item, owner, world.tick).expect("valid item");
    let bag = world.inventory.get_mut(unit).expect("inventory");
    let slot = bag
        .slots
        .iter_mut()
        .take(rules::INVENTORY_SLOTS)
        .find(|s| s.is_none())
        .expect("bag space");
    *slot = Some(stack);
    world.refresh_stats();
}

fn set_sven_level_and_skills(world: &mut World, sven: Entity, hero_level: u8, skills: [u8; 4]) {
    world.level.insert(sven, Level(hero_level));
    if let Some(seat) = world.seats.iter_mut().find(|s| s.unit == Some(sven)) {
        seat.level = hero_level;
    }
    if let Some(book) = world.abilities.get_mut(sven) {
        for (i, &lvl) in skills.iter().enumerate() {
            if let Some(slot) = book.slots.get_mut(i) {
                slot.level = lvl;
            }
        }
    }
    world.refresh_stats();
    if let Some(stats) = world.stats.get(sven).copied() {
        if let Some(hp) = world.health.get_mut(sven) {
            hp.hp = stats.max_hp;
        }
        if let Some(mp) = world.mana.get_mut(sven) {
            mp.mana = stats.max_mana;
        }
    }
}

fn learn_talent(world: &mut World, hero: Entity, talent: Talent) {
    let slot = bota_core::SVEN_TALENTS
        .iter()
        .position(|&t| t == talent)
        .expect("Sven talent");
    if let Some(book) = world.abilities.get_mut(hero) {
        book.talents = book.talents.with(TalentSlot(slot as u8));
    }
    world.refresh_stats();
}

fn grant_scepter(world: &mut World, hero: Entity) {
    world.grant_upgrade_on(hero, bota_core::HeroUpgrade::Scepter);
    world.refresh_stats();
}

fn grant_shard(world: &mut World, hero: Entity) {
    world.grant_upgrade_on(hero, bota_core::HeroUpgrade::Shard);
    world.refresh_stats();
}

#[test]
fn sven_body_stats_and_wrath_of_god_scaling_from_level_1_to_25() {
    let (mut world, sven, _) = sven_arena(400);

    // Level 1: STR 24, AGI 18, INT 16, BAS 110, base dmg 37..39 + 24 (STR) = 61..63 white,
    // Wrath of God = floor(24 * 0.10) = 2 green -> 63..65 total.
    let s1 = world.stats.get(sven).copied().expect("stats");
    assert_eq!(s1.attributes.strength, Fixed::from_int(24));
    assert_eq!(s1.attributes.agility, Fixed::from_int(18));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(16));
    assert_eq!(
        s1.max_hp,
        Fixed::from_int(200 + 24 * rules::HP_PER_STRENGTH)
    );
    assert_eq!(
        s1.max_mana,
        Fixed::from_int(75 + 16 * rules::MANA_PER_INTELLIGENCE)
    );
    assert_eq!(s1.attack_speed, Fixed::from_int(110 + 18));
    assert_eq!(s1.damage, 37 + 24 + 2);
    assert_eq!(s1.damage_spread, 2);
    assert_eq!(s1.move_speed, Fixed::from_int(325));

    // Level 25: STR = 24 + 24*3.5 = 108, Wrath of God = floor(108 * 0.58) = 62.
    set_sven_level_and_skills(&mut world, sven, 25, [0, 0, 0, 0]);
    let s25 = world.stats.get(sven).copied().expect("stats");
    assert_eq!(s25.attributes.strength, Fixed::from_int(108));
    let expected_white = 37 + 108;
    let expected_wrath = bota_core::wrath_of_god_damage(Fixed::from_int(108), 25);
    assert_eq!(expected_wrath, 62);
    assert_eq!(s25.damage, expected_white + expected_wrath);

    // Break disables Wrath of God.
    world.put_modifier(
        sven,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    world.refresh_stats();
    let broken = world.stats.get(sven).copied().expect("stats");
    assert_eq!(broken.damage, expected_white);
}

#[test]
fn storm_bolt_tracking_aoe_damage_stun_and_flying_vision() {
    let (mut world, sven, foe) = sven_arena(450);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    let foe_pos = world.pos(foe).expect("foe");
    let bystander = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::PUDGE,
        foe_pos + Vec2::from_ints(150, 0),
    );
    world.refresh_stats();
    world.refresh_sight();

    let foe_hp_before = world.health.get(foe).expect("hp").hp;
    let bystander_hp_before = world.health.get(bystander).expect("hp").hp;

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(STORM_BOLT),
            target: Target::Unit(wire_id(foe)),
        },
    );

    // Step past 0.2s cast point (6 ticks) -> projectile spawns and grants 225 flying vision.
    world.all_vision = false;
    run(&mut world, 8);
    let bolt_entity = world
        .entities
        .iter()
        .find(|&e| world.storm_bolt.contains(e))
        .expect("Storm Hammer projectile in flight");
    assert!(world.pos(bolt_entity).is_some());
    // Move Sven far away so only the Storm Hammer's 225 flying vision reveals the target area.
    if let Some(t) = world.transform.get_mut(sven) {
        t.pos = Vec2::from_ints(1000, 1000);
    }
    world.refresh_sight();
    let mut revealed_by_bolt = false;
    for _ in 0..25 {
        world.step();
        if world.can_see(Team::Radiant, foe) {
            revealed_by_bolt = true;
        }
    }
    assert!(
        revealed_by_bolt,
        "Storm Hammer projectile grants 225 flying vision while travelling"
    );
    assert!(
        !world.entities.iter().any(|e| world.storm_bolt.contains(e)),
        "bolt consumed on impact"
    );
    assert!(world.health.get(foe).expect("hp").hp < foe_hp_before);
    assert!(world.health.get(bystander).expect("hp").hp < bystander_hp_before);
    assert!(world.held(foe), "primary target stunned");
    assert!(world.held(bystander), "AoE bystander stunned");
}

#[test]
fn storm_bolt_blocked_by_spell_block_and_ignored_by_spell_immunity() {
    // 1. Spell Block (Linken's / Roshan Spell Block) blocks Storm Hammer on impact.
    let (mut world, sven, foe) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    world
        .abilities
        .get_mut(foe)
        .expect("book")
        .slots
        .push(AbilityState {
            id: NeutralAbility::SpellBlock.id(),
            level: 1,
            cooldown: 0,
            auto_cast: false,
        });
    // Stop Sven from auto-attacking after Spell Block absorbs the bolt.
    order_for(
        &mut world,
        0,
        Order::Move {
            target: Target::None,
        },
    );
    let hp_before = world.health.get(foe).expect("hp").hp;
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(STORM_BOLT),
            target: Target::Unit(wire_id(foe)),
        },
    );
    run(&mut world, 20);
    assert!(
        world.health.get(foe).expect("hp").hp >= hp_before,
        "spell block prevented Storm Hammer damage"
    );
    assert!(!world.held(foe), "spell block prevented stun");

    // 2. Spell Immunity (BKB): Storm Hammer does not pierce debuff immunity.
    let (mut world, sven, foe) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    world.put_modifier(
        foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(150)),
    );
    world.refresh_stats();
    let hp_before = world.health.get(foe).expect("hp").hp;
    let foe_pos = world.pos(foe).expect("foe");
    let nearby = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::PUDGE,
        foe_pos + Vec2::from_ints(50, 0),
    );
    world.refresh_stats();
    world.refresh_sight();
    order_for(
        &mut world,
        0,
        Order::Move {
            target: Target::None,
        },
    );
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(STORM_BOLT),
            target: Target::Unit(wire_id(nearby)),
        },
    );
    run(&mut world, 20);
    assert!(
        world.health.get(foe).expect("hp").hp >= hp_before,
        "spell-immune foe takes no Storm Hammer damage"
    );
    assert!(!world.held(foe), "spell-immune foe is not stunned");
    assert!(world.held(nearby), "non-immune target is stunned");
}

#[test]
fn storm_bolt_disjointed_by_blink() {
    let (mut world, sven, foe) = sven_arena(550);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    give_item(&mut world, foe, SlotId(1), ItemId::BLINK_DAGGER);
    let hp_before = world.health.get(foe).expect("hp").hp;

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(STORM_BOLT),
            target: Target::Unit(wire_id(foe)),
        },
    );
    // Wait until bolt is in flight.
    run(&mut world, 8);
    assert!(world.entities.iter().any(|e| world.storm_bolt.contains(e)));

    // Foe blinks away -> disjoints Storm Hammer.
    let blink_to = world.pos(foe).expect("foe") + Vec2::from_ints(600, 0);
    order_for(
        &mut world,
        1,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Pos(blink_to),
        },
    );
    run(&mut world, 20);
    assert!(!world.entities.iter().any(|e| world.storm_bolt.contains(e)));
    assert_eq!(world.health.get(foe).expect("hp").hp, hp_before);
    assert!(!world.held(foe));
}

#[test]
fn storm_bolt_scepter_range_speed_dispel_and_alt_cast_flight() {
    // 1. Scepter range (+30% = 780), speed (+30% = 1300), basic dispel, WITHOUT alt-cast flight.
    let (mut world, sven, foe) = sven_arena(740);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    grant_scepter(&mut world, sven);

    // Put a basic-dispellable buff on foe.
    world.put_modifier(
        foe,
        Modifier::new(ModifierKind::Phased, None, None, Some(300)),
    );
    world.refresh_stats();

    let sven_start = world.pos(sven).expect("sven");
    let foe_hp_before = world.health.get(foe).expect("hp").hp;

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(STORM_BOLT),
            target: Target::Unit(wire_id(foe)),
        },
    );
    // Cast immediately at 740 range (within 780 Scepter range, without walking).
    run(&mut world, 8);
    let bolt = world
        .entities
        .iter()
        .find_map(|e| world.storm_bolt.get(e).copied())
        .expect("bolt in flight");
    assert_eq!(bolt.speed, 1300);
    assert_eq!(bolt.damage, 320, "no +180 bonus when alt-cast is OFF");
    assert!(!bolt.carrying_sven);

    run(&mut world, 25);
    assert_eq!(
        world.pos(sven).expect("sven"),
        sven_start,
        "Sven did not fly when alt-cast was OFF"
    );
    assert!(
        !world.wears(foe, ModifierKind::Phased),
        "Scepter Storm Hammer basic-dispelled enemy buff"
    );
    let plain_dmg = foe_hp_before - world.health.get(foe).expect("hp").hp;

    // 2. Scepter WITH alt-cast toggled ON: +180 bonus magical damage, Sven flies with
    // modifier_sven_stormbolt_hide (invulnerable/hidden), lands adjacent, and attacks target.
    let (mut world, sven, foe) = sven_arena(740);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    grant_scepter(&mut world, sven);

    order_for(
        &mut world,
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(STORM_BOLT),
        },
    );
    assert!(world.ability_auto_cast(sven, bota_proto::AbilityId::STORM_BOLT));

    let foe_hp_before = world.health.get(foe).expect("hp").hp;
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(STORM_BOLT),
            target: Target::Unit(wire_id(foe)),
        },
    );

    // Mid-flight: Sven wears modifier_sven_stormbolt_hide (invulnerable & hidden).
    run(&mut world, 10);
    assert!(
        world.wears(sven, ModifierKind::StormboltHide),
        "Sven hidden in flight"
    );
    let mid_stats = world.stats.get(sven).copied().expect("stats");
    assert!(mid_stats.invulnerable);
    assert!(mid_stats.hides);

    // On impact: Sven lands adjacent to foe, hide removed, +180 bonus damage applied, attacks target.
    run(&mut world, 20);
    assert!(!world.wears(sven, ModifierKind::StormboltHide));
    let landed_dist = world
        .pos(sven)
        .expect("sven")
        .distance_squared(world.pos(foe).expect("foe"));
    assert!(
        landed_dist <= Fixed::from_int(200).squared_raw(),
        "Sven landed adjacent to target"
    );
    assert_eq!(
        world.target_of(sven),
        Some(foe),
        "Sven immediately targets foe for attack on arrival"
    );
    let alt_dmg = foe_hp_before - world.health.get(foe).expect("hp").hp;
    assert!(
        alt_dmg > plain_dmg,
        "alt-cast Scepter Storm Hammer deals +180 bonus magical damage ({alt_dmg:?} > {plain_dmg:?})"
    );

    // 3. Invulnerable target: refused without Scepter, allowed with Scepter.
    let (mut world, sven, foe) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    world.put_modifier(
        foe,
        Modifier::new(ModifierKind::FountainInvulnerable, None, None, Some(120)),
    );
    world.refresh_stats();
    assert!(
        !world.cast_storm_bolt(sven, 3, Target::Unit(wire_id(foe))),
        "Storm Hammer without Scepter cannot target invulnerable enemy"
    );
    grant_scepter(&mut world, sven);
    assert!(
        world.cast_storm_bolt(sven, 3, Target::Unit(wire_id(foe))),
        "Scepter Storm Hammer can target invulnerable enemy"
    );
}

#[test]
fn great_cleave_geometry_break_bkb_and_battle_fury_stacking() {
    let (mut world, sven, primary) = sven_arena(120);
    set_sven_level_and_skills(&mut world, sven, 7, [0, 4, 0, 0]);
    let sven_pos = world.pos(sven).expect("sven");

    // Enemy inside cleave trapezoid behind primary (distance 300 < 700, offset 50).
    let in_cone = spawn_seated(
        &mut world,
        2,
        Team::Dire,
        HeroId::PUDGE,
        sven_pos + Vec2::from_ints(300, 50),
    );
    // Spell-immune enemy inside cleave trapezoid (Great Cleave pierces debuff immunity).
    let bkb_in_cone = spawn_seated(
        &mut world,
        3,
        Team::Dire,
        HeroId::PUDGE,
        sven_pos + Vec2::from_ints(350, -50),
    );
    world.put_modifier(
        bkb_in_cone,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    // Enemy behind Sven (outside cleave cone).
    let behind = spawn_seated(
        &mut world,
        4,
        Team::Dire,
        HeroId::PUDGE,
        sven_pos + Vec2::from_ints(-200, 0),
    );
    world.refresh_stats();
    world.refresh_sight();

    let in_cone_hp = world.health.get(in_cone).expect("hp").hp;
    let bkb_hp = world.health.get(bkb_in_cone).expect("hp").hp;
    let behind_hp = world.health.get(behind).expect("hp").hp;

    order_for(
        &mut world,
        0,
        Order::Attack {
            target: Target::Unit(wire_id(primary)),
        },
    );
    // Step through one melee swing (~12 ticks at 400ms attack point).
    run(&mut world, 18);

    let cleave_dmg = in_cone_hp - world.health.get(in_cone).expect("hp").hp;
    let bkb_dmg = bkb_hp - world.health.get(bkb_in_cone).expect("hp").hp;
    assert!(cleave_dmg > Fixed::ZERO, "enemy in cleave cone took damage");
    assert!(bkb_dmg > Fixed::ZERO, "Great Cleave pierces spell immunity");
    assert_eq!(
        world.health.get(behind).expect("hp").hp,
        behind_hp,
        "enemy behind Sven took no cleave"
    );

    // Break disables Great Cleave.
    world.put_modifier(
        sven,
        Modifier::new(ModifierKind::Broken, None, None, Some(100)),
    );
    world.refresh_stats();
    let hp_before_break_swing = world.health.get(in_cone).expect("hp").hp;
    run(&mut world, 50);
    assert!(
        world.health.get(in_cone).expect("hp").hp >= hp_before_break_swing,
        "Break disables Great Cleave (no cleave damage taken)"
    );

    // Clear Break, cast God's Strength, and verify Great Cleave scales with God's Strength.
    world.take_modifier(sven, ModifierKind::Broken, None);
    set_sven_level_and_skills(&mut world, sven, 18, [0, 4, 0, 3]);
    assert!(world.cast_gods_strength(sven, 2));
    let hp_before_gs = world.health.get(in_cone).expect("hp").hp;
    run(&mut world, 50);
    let gs_cleave_dmg = hp_before_gs - world.health.get(in_cone).expect("hp").hp;
    assert!(
        gs_cleave_dmg > cleave_dmg,
        "God's Strength amplifies Great Cleave damage ({gs_cleave_dmg:?} > {cleave_dmg:?})"
    );

    // Give Battle Fury: Great Cleave stacks independently with Battle Fury.
    give_item(&mut world, sven, SlotId(0), ItemId::BATTLE_FURY);
    let hp_before_bfury = world.health.get(in_cone).expect("hp").hp;
    run(&mut world, 50);
    let stacked_dmg = hp_before_bfury - world.health.get(in_cone).expect("hp").hp;
    assert!(
        stacked_dmg > gs_cleave_dmg,
        "Great Cleave stacks with Battle Fury ({stacked_dmg:?} > {gs_cleave_dmg:?})"
    );
}

#[test]
fn warcry_immediate_cast_buff_dispel_and_shard_barrier() {
    let (mut world, sven, foe) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 7, [0, 0, 4, 0]);
    let sven_pos = world.pos(sven).expect("sven");
    let near_ally = spawn_seated(
        &mut world,
        2,
        Team::Radiant,
        HeroId::PUDGE,
        sven_pos + Vec2::from_ints(500, 0),
    );
    let far_ally = spawn_seated(
        &mut world,
        3,
        Team::Radiant,
        HeroId::PUDGE,
        sven_pos + Vec2::from_ints(820, 0),
    );
    world.refresh_stats();

    let sven_armor_before = world.stats.get(sven).expect("s").armor;
    let sven_ms_before = world.stats.get(sven).expect("s").move_speed;

    // Issue a move order, then cast Warcry: immediate cast (0 cast point) does NOT interrupt movement.
    let dest = sven_pos + Vec2::from_ints(0, 600);
    order_for(
        &mut world,
        0,
        Order::Move {
            target: Target::Pos(dest),
        },
    );
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(WARCRY),
            target: Target::None,
        },
    );
    run(&mut world, 2);

    assert!(
        world.pos(sven).expect("sven").y > sven_pos.y,
        "Warcry is immediate and did not interrupt movement"
    );
    let sven_stats = world.stats.get(sven).expect("s");
    assert_eq!(sven_stats.armor, sven_armor_before + Fixed::from_int(14));
    assert!(sven_stats.move_speed > sven_ms_before);
    assert!(
        world
            .modifiers
            .get(near_ally)
            .expect("m")
            .active()
            .any(|m| m.kind.effect_id() == EffectId::WARCRY),
        "near ally (500 <= 700) got Warcry"
    );
    assert!(
        !world
            .modifiers
            .get(far_ally)
            .expect("m")
            .active()
            .any(|m| m.kind.effect_id() == EffectId::WARCRY),
        "far ally (820 > 700) did NOT get Warcry without Shard"
    );

    // Without Shard: Warcry is basic-dispellable.
    world.dispel(sven, Dispel::Buffs, DispelPower::Basic);
    world.refresh_stats();
    assert_eq!(
        world.stats.get(sven).expect("s").armor,
        sven_armor_before,
        "Warcry without Shard is basic-dispellable"
    );

    // With Aghanim's Shard: +200 radius (900 reaches far_ally at 820), +3% MS, undispellable,
    // and grants 350 physical damage barrier (modifier_sven_warcry_barrier).
    grant_shard(&mut world, sven);
    if let Some(book) = world.abilities.get_mut(sven) {
        book.slots[usize::from(WARCRY)].cooldown = 0;
    }
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(WARCRY),
            target: Target::None,
        },
    );

    assert!(
        world
            .modifiers
            .get(far_ally)
            .expect("m")
            .active()
            .any(|m| m.kind.effect_id() == EffectId::WARCRY),
        "Shard Warcry (+200 = 900 radius) reaches ally at 820"
    );
    assert!(
        world
            .modifiers
            .get(sven)
            .expect("m")
            .active()
            .any(|m| m.kind.effect_id() == EffectId::WARCRY_BARRIER),
        "Shard Warcry grants physical barrier"
    );

    // Undispellable by basic or strong dispel with Shard.
    world.dispel(sven, Dispel::Buffs, DispelPower::Strong);
    world.refresh_stats();
    assert!(
        world
            .modifiers
            .get(sven)
            .expect("m")
            .active()
            .any(|m| m.kind.effect_id() == EffectId::WARCRY),
        "Shard Warcry is undispellable"
    );

    // Barrier soaks physical damage (not magical damage).
    let hp_before = world.health.get(sven).expect("hp").hp;
    world.push_hit(Some(foe), sven, 200, DamageKind::Physical, None);
    run(&mut world, 1);
    assert_eq!(
        world.health.get(sven).expect("hp").hp,
        hp_before,
        "Shard Warcry physical barrier soaked 200 physical damage"
    );
    world.push_hit(Some(foe), sven, 200, DamageKind::Magical, None);
    run(&mut world, 1);
    assert!(
        world.health.get(sven).expect("hp").hp < hp_before,
        "Shard Warcry physical barrier does NOT soak magical damage"
    );
}

#[test]
fn gods_strength_white_damage_multiplier_slow_resist_and_undispellable() {
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 18, [0, 0, 0, 3]);
    // Give Blades of Attack (+9 flat green damage) to prove God's Strength only multiplies white damage.
    give_item(&mut world, sven, SlotId(0), ItemId::BLADES_OF_ATTACK);

    let before = world.stats.get(sven).copied().expect("stats");
    let str_pts = before.attributes.strength.to_int();
    let white = 37 + str_pts;
    let wrath = bota_core::wrath_of_god_damage(before.attributes.strength, 18);
    let green = 9 + wrath;
    assert_eq!(before.damage, white + green);

    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(GODS_STRENGTH),
            target: Target::None,
        },
    );
    // Cast point is 0.3s (9 ticks).
    run(&mut world, 11);

    let after = world.stats.get(sven).copied().expect("stats");
    // Level 3 God's Strength = +190% white damage ONLY (not green).
    assert_eq!(after.damage, white + white * 190 / 100 + green);
    // +40% Slow Resistance = 4000 bp.
    assert_eq!(after.slow_resist_bp, 4000);

    // Undispellable.
    world.dispel(sven, Dispel::Buffs, DispelPower::Strong);
    world.refresh_stats();
    assert_eq!(world.stats.get(sven).expect("s").damage, after.damage);
}

#[test]
fn all_eight_sven_talents_apply_exact_742_bonuses() {
    // 1. L10L: +20% God's Strength Slow Resistance (40% -> 60% = 6000 bp)
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 25, [4, 4, 4, 3]);
    learn_talent(&mut world, sven, Talent::GodsStrengthSlowResist);
    assert!(world.cast_gods_strength(sven, 2));
    assert_eq!(world.stats.get(sven).expect("s").slow_resist_bp, 6000);

    // 2. L10R: +3.5s Warcry Duration (8s -> 11.5s = 345 ticks)
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 25, [4, 4, 4, 3]);
    learn_talent(&mut world, sven, Talent::WarcryDuration);
    assert!(world.cast_warcry(sven, 3));
    let warcry_ticks = world
        .modifiers
        .get(sven)
        .expect("m")
        .active()
        .find_map(|m| (m.kind.effect_id() == EffectId::WARCRY).then_some(m.ticks_total?))
        .expect("warcry ticks");
    assert_eq!(warcry_ticks, bota_core::Ms(11_500).ticks());

    // 3. L15L: +25% Great Cleave Damage (90% -> 115%)
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 25, [4, 4, 4, 3]);
    assert_eq!(
        world
            .talented(sven, rules::GREAT_CLEAVE_DAMAGE_VALUE, 3)
            .int(),
        90
    );
    learn_talent(&mut world, sven, Talent::GreatCleaveDamage);
    assert_eq!(
        world
            .talented(sven, rules::GREAT_CLEAVE_DAMAGE_VALUE, 3)
            .int(),
        115
    );

    // 4. L15R: -12s God's Strength Cooldown (100s -> 88s at L3)
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 25, [4, 4, 4, 3]);
    assert_eq!(
        world.ability_cooldown(sven, bota_proto::AbilityId::GODS_STRENGTH, 3),
        100 * rules::TICKS_PER_SECOND
    );
    learn_talent(&mut world, sven, Talent::GodsStrengthCooldown);
    assert_eq!(
        world.ability_cooldown(sven, bota_proto::AbilityId::GODS_STRENGTH, 3),
        88 * rules::TICKS_PER_SECOND
    );

    // 5. L20L: +8 Warcry Armor (14 -> 22 at L4)
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 25, [4, 4, 4, 3]);
    let base_armor = world.stats.get(sven).expect("s").armor;
    learn_talent(&mut world, sven, Talent::WarcryArmor);
    assert!(world.cast_warcry(sven, 3));
    assert_eq!(
        world.stats.get(sven).expect("s").armor,
        base_armor + Fixed::from_int(22)
    );

    // 6. L20R: -25% Storm Hammer Cooldown and Mana Cost (12s -> 9s, 110 -> 82)
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 25, [4, 4, 4, 3]);
    assert_eq!(
        world.ability_cooldown(sven, bota_proto::AbilityId::STORM_BOLT, 4),
        12 * rules::TICKS_PER_SECOND
    );
    assert_eq!(
        world.ability_mana_cost(sven, bota_proto::AbilityId::STORM_BOLT, 4),
        110
    );
    learn_talent(&mut world, sven, Talent::StormHammerCooldown);
    assert_eq!(
        world.ability_cooldown(sven, bota_proto::AbilityId::STORM_BOLT, 4),
        9 * rules::TICKS_PER_SECOND
    );
    assert_eq!(
        world.ability_mana_cost(sven, bota_proto::AbilityId::STORM_BOLT, 4),
        82
    );

    // 7. L25L: +1s Storm Hammer Stun Duration (1.75s -> 2.75s)
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 25, [4, 4, 4, 3]);
    assert_eq!(
        world
            .talented(sven, rules::STORM_BOLT_STUN_VALUE, 3)
            .secs()
            .ticks(),
        bota_core::Ms(1750).ticks()
    );
    learn_talent(&mut world, sven, Talent::StormHammerStun);
    assert_eq!(
        world
            .talented(sven, rules::STORM_BOLT_STUN_VALUE, 3)
            .secs()
            .ticks(),
        bota_core::Ms(2750).ticks()
    );

    // 8. L25R: +50% God's Strength Damage (+190% -> +240% white damage)
    let (mut world, sven, _) = sven_arena(400);
    set_sven_level_and_skills(&mut world, sven, 25, [4, 4, 4, 3]);
    let white = 37
        + world
            .stats
            .get(sven)
            .expect("s")
            .attributes
            .strength
            .to_int();
    let wrath =
        bota_core::wrath_of_god_damage(world.stats.get(sven).expect("s").attributes.strength, 25);
    learn_talent(&mut world, sven, Talent::GodsStrengthDamage);
    assert!(world.cast_gods_strength(sven, 2));
    assert_eq!(
        world.stats.get(sven).expect("s").damage,
        white + white * 240 / 100 + wrath
    );
}

#[test]
fn storm_bolt_alt_cast_releases_sven_when_target_dies_mid_flight() {
    let (mut world, sven, foe) = sven_arena(740);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    grant_scepter(&mut world, sven);

    order_for(
        &mut world,
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(STORM_BOLT),
        },
    );
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(STORM_BOLT),
            target: Target::Unit(wire_id(foe)),
        },
    );

    // Wait until bolt is mid-flight carrying Sven.
    run(&mut world, 10);
    assert!(world.wears(sven, ModifierKind::StormboltHide));
    let last_foe_pos = world.pos(foe).expect("foe pos");

    // Kill the target mid-flight.
    world.push_hit(None, foe, 99_999, DamageKind::Pure, None);
    run(&mut world, 1);
    assert!(!world.alive(foe), "target died mid-flight");

    // Bolt finishes at last_pos and releases Sven cleanly on valid ground with no leaked hide.
    run(&mut world, 25);
    assert!(
        !world.wears(sven, ModifierKind::StormboltHide),
        "StormboltHide removed when target died mid-flight"
    );
    let stats = world.stats.get(sven).copied().expect("stats");
    assert!(!stats.invulnerable);
    assert!(!stats.hides);
    let landed_dist = world
        .pos(sven)
        .expect("sven")
        .distance_squared(last_foe_pos);
    assert!(
        landed_dist <= Fixed::from_int(200).squared_raw(),
        "Sven landed near target's last position"
    );
}

#[test]
fn storm_bolt_alt_cast_releases_sven_when_scepter_lost_mid_flight() {
    let (mut world, sven, foe) = sven_arena(740);
    set_sven_level_and_skills(&mut world, sven, 7, [4, 0, 0, 0]);
    give_item(&mut world, sven, SlotId(0), bota_core::SCEPTER_ITEM);

    order_for(
        &mut world,
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(STORM_BOLT),
        },
    );
    order_for(
        &mut world,
        0,
        Order::Cast {
            slot: AbilitySlot(STORM_BOLT),
            target: Target::Unit(wire_id(foe)),
        },
    );

    // Wait until bolt is mid-flight carrying Sven.
    run(&mut world, 10);
    assert!(world.wears(sven, ModifierKind::StormboltHide));

    // Remove Aghanim's Scepter from Sven's inventory mid-flight.
    if let Some(bag) = world.inventory.get_mut(sven) {
        bag.slots[0] = None;
    }
    world.refresh_stats();
    assert!(!world.has_scepter(sven));

    // Next tick releases Sven cleanly with no leaked StormboltHide; bolt finishes normally.
    run(&mut world, 1);
    assert!(
        !world.wears(sven, ModifierKind::StormboltHide),
        "losing Scepter mid-flight releases Sven immediately"
    );
    let stats = world.stats.get(sven).copied().expect("stats");
    assert!(!stats.invulnerable);
    assert!(!stats.hides);

    run(&mut world, 25);
    assert!(!world.wears(sven, ModifierKind::StormboltHide));
    assert!(!world.entities.iter().any(|e| world.storm_bolt.contains(e)));
}
