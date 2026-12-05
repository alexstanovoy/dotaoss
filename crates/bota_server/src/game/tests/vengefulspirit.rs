//! Vengeful Spirit (`npc_dota_hero_vengefulspirit`) Dota 7.42a end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, Fixed, HeroId, Inflictor, Order, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, hits_on, spawn_creep, stats_of,
};
use crate::game::{Command, Entity, Hit, Modifier, World, wire_id};

fn vs_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::VENGEFUL_SPIRIT, enemy_offset)
}

fn set_vs_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::MAGIC_MISSILE => q,
                    AbilityId::WAVE_OF_TERROR => w,
                    AbilityId::VENGEANCE_AURA => e,
                    AbilityId::NETHER_SWAP => r,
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
fn magic_missile_damage_stun_dormant_bkb_range_talent_linkens_and_shard_bounce() {
    // 1. Base Magic Missile: deals Magical damage and stuns.
    let mut f = vs_arena(400);
    set_vs_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let q_slot = slot_of(&f.world, f.hero, AbilityId::MAGIC_MISSILE);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    // Rank-four Magic Missile deals 340 Magical through 27% resistance.
    assert_eq!(
        f.step_hits_of(
            25,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::MAGIC_MISSILE)
        ),
        [249]
    );
    assert!(f.world.held(f.foe), "Magic Missile must stun target");

    // 2. BKB: Magical damage lands, stun is dormant while BKB is active, and activates if BKB ends early.
    let mut f = vs_arena(400);
    set_vs_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(30)),
    );
    f.world.refresh_stats();
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    // Avatar reduces that hit by another 60%.
    assert_eq!(
        f.step_hits_of(
            25,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::MAGIC_MISSILE)
        ),
        [100]
    );
    assert!(
        !f.world.held(f.foe),
        "Magic Missile stun must be suppressed while BKB is active"
    );
    f.step(10);
    assert!(
        f.world.held(f.foe),
        "Dormant Magic Missile stun must activate once BKB expires before stun ends"
    );

    // 3. L10 Left talent (+100 cast range): reaches 750 units.
    let mut f = vs_arena(730);
    set_vs_skills(&mut f, 10, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, 0);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::MAGIC_MISSILE, 4, false),
        750,
        "L10 Left talent must scale Magic Missile cast range to 750"
    );

    // 4. Aghanim's Shard: bounces to a second nearby enemy.
    let mut f = vs_arena(400);
    set_vs_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    grant_shard(&mut f.world, f.hero);
    let foe_pos = f.pos(f.foe);
    let creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + Fixed::from_int(250),
            y: foe_pos.y,
        },
    );
    f.step(1);
    // The bounce carries the full 340 Magical; a lane creep resists none of it.
    assert_eq!(
        f.cast_hits((0, q_slot, Target::Unit(wire_id(f.foe))), 45, creep),
        [340],
        "Shard Magic Missile must bounce to nearby enemy"
    );

    // 5. Linken's Sphere blocks on impact.
    let mut f = vs_arena(400);
    set_vs_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    give_spell_block(&mut f.world, f.foe);
    let hp_linken = f.hp(f.foe);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert_eq!(f.hp(f.foe), hp_linken, "Linken's must block Magic Missile");
}

#[test]
fn wave_of_terror_damage_outgoing_reduction_and_l20_steal_talent() {
    let mut f = vs_arena(400);
    set_vs_skills(&mut f, 20, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // L15 Right (slot 3): -3 armor, L20 Right (slot 5): 25% steal.
    grant_talent(&mut f.world, f.hero, 3);
    grant_talent(&mut f.world, f.hero, 5);

    let armor_before = stats_of(&f.world, f.foe).armor;
    let dmg_before = stats_of(&f.world, f.foe).damage;
    let vs_armor_before = stats_of(&f.world, f.hero).armor;

    let w_slot = slot_of(&f.world, f.hero, AbilityId::WAVE_OF_TERROR);
    f.cast(0, w_slot, Target::Pos(f.pos(f.foe)));
    // Rank-four Wave of Terror deals 120 Magical through 27% resistance.
    assert_eq!(
        f.step_hits_of(
            25,
            f.foe,
            bota_proto::Inflictor::Ability(AbilityId::WAVE_OF_TERROR)
        ),
        [88]
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::WAVE_OF_TERROR),
        "Wave of Terror must apply debuff"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).armor,
        armor_before - Fixed::from_int(9),
        "Wave of Terror level 4 (-6) + L15 talent (-3) must shred -9 armor"
    );
    // Kept weak: attack_reduction 25% is not defined against base or total damage in the KV.
    assert!(
        stats_of(&f.world, f.foe).damage < dmg_before,
        "Wave of Terror must reduce total outgoing attack damage"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::WAVE_OF_TERROR_BUFF),
        "L20 Right talent must grant Wave of Terror steal buff"
    );
    // Kept weak: steal_pct 25 of the stolen armor is not specified as rounded or exact.
    assert!(
        stats_of(&f.world, f.hero).armor > vs_armor_before,
        "Wave of Terror steal buff must increase caster armor"
    );
}

#[test]
fn vengeance_aura_buffs_allied_heroes_only_and_respects_break() {
    let mut f = vs_arena(800);
    set_vs_skills(&mut f, 10, 0, 0, 4, 0);
    let hero_pos = f.pos(f.hero);
    let creep = spawn_creep(&mut f.world, Team::Radiant, hero_pos);
    let vs_base_dmg = stats_of(&f.world, f.hero).damage;
    f.step(2);
    assert!(
        f.world.has_effect(f.hero, EffectId::VENGEANCE_AURA),
        "Vengeance Aura must buff allied hero (self)"
    );
    assert!(
        !f.world.has_effect(creep, EffectId::VENGEANCE_AURA),
        "Vengeance Aura must apply only to allied heroes, not creeps"
    );
    assert!(
        stats_of(&f.world, f.hero).damage > vs_base_dmg,
        "Vengeance Aura must increase allied hero damage"
    );

    // Break disables Vengeance Aura emission; after linger expires, buff drops.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    f.step(20);
    assert!(
        !f.world.has_effect(f.hero, EffectId::VENGEANCE_AURA),
        "Broken Vengeful Spirit must not emit Vengeance Aura"
    );
}

#[test]
fn nether_swap_exchanges_sides_with_an_allied_hero_through_spell_block() {
    let mut f = vs_arena(1000);
    set_vs_skills(&mut f, 18, 0, 0, 0, 3);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (500, 0));
    give_spell_block(&mut f.world, ally);
    f.world.set_order(ally, crate::game::UnitOrder::Stand);

    let slot = slot_of(&f.world, f.hero, AbilityId::NETHER_SWAP);
    f.cast(0, slot, Target::Unit(wire_id(ally)));
    // The swap lands as the 0.4 s cast point ends, 12 ticks after the order tick: each hero
    // takes the place the other held the tick before.
    f.step(11);
    let (hero_was, ally_was) = (f.pos(f.hero), f.pos(ally));
    f.step(1);
    assert_eq!(f.pos(f.hero), ally_was, "the caster takes the ally's place");
    assert_eq!(f.pos(ally), hero_was, "the ally takes the caster's place");
    f.step(8);
    assert!(f.has_effect(ally, EffectId::NETHER_SWAP_SHIELD));
}

#[test]
fn nether_swap_range_scaling_bkb_pierce_and_single_lotus_reflection() {
    let mut f = vs_arena(500);
    set_vs_skills(&mut f, 18, 0, 0, 0, 3);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::NETHER_SWAP, 1, false),
        850
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::NETHER_SWAP, 2, false),
        975
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::NETHER_SWAP, 3, false),
        1100
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(150)),
    );
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    f.world.refresh_stats();

    let hero_start = f.pos(f.hero);
    let foe_start = f.pos(f.foe);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::NETHER_SWAP);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    // The swap lands as the 0.4 s cast point ends, 12 ticks after the order tick.
    let mut damage = f.step_hits_of(
        12,
        f.foe,
        bota_proto::Inflictor::Ability(AbilityId::NETHER_SWAP),
    );
    assert_eq!(f.pos(f.hero), foe_start, "Caster must swap to foe's side");
    assert_eq!(f.pos(f.foe), hero_start, "Foe must swap to caster's side");
    damage.extend(f.step_hits_of(
        8,
        f.foe,
        bota_proto::Inflictor::Ability(AbilityId::NETHER_SWAP),
    ));
    // Rank-three Nether Swap deals 450 Magical through 27% resistance and Avatar’s 60%.
    assert_eq!(damage, [132]);
    assert!(
        f.world.has_effect(f.hero, EffectId::NETHER_SWAP_SHIELD),
        "Nether Swap must grant barrier shield to caster"
    );

    // Lotus Orb (EchoShell): reflects Nether Swap ONCE (2 total swaps -> both end back at start!).
    let mut f = vs_arena(500);
    set_vs_skills(&mut f, 18, 0, 0, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, None, None, Some(150)),
    );
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    f.world.refresh_stats();
    let h0 = f.pos(f.hero);
    let e0 = f.pos(f.foe);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    // Both swaps land as the cast point ends, 12 ticks after the order tick.
    f.step(12);
    assert_eq!(
        f.pos(f.hero),
        h0,
        "Single Lotus reflection must swap twice (returning caster to start)"
    );
    assert_eq!(
        f.pos(f.foe),
        e0,
        "Single Lotus reflection must swap twice (returning foe to start)"
    );
}

#[test]
fn retribution_and_scepter_strong_illusion_full_respawn_survival_shard_and_respawn() {
    let mut f = vs_arena(400);
    set_vs_skills(&mut f, 12, 4, 0, 4, 0);
    grant_scepter(&mut f.world, f.hero);
    grant_shard(&mut f.world, f.hero);
    f.world.refresh_stats();

    // Kill Vengeful Spirit by enemy hero -> triggers Retribution tracker + Scepter Strong Illusion.
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        10_000,
        DamageKind::Pure,
        10_000,
    ));
    f.step(2);

    assert!(
        f.world.has_effect(f.foe, EffectId::RETRIBUTION_TRACKER),
        "Killer hero must receive Retribution tracker on VS death"
    );
    let real_respawn_left = f.world.seats[0].respawn_left;
    assert!(
        real_respawn_left > 120,
        "L12 hero must have a multi-second respawn timer (got {real_respawn_left} ticks)"
    );
    let ill = f
        .world
        .entities
        .iter()
        .find(|&e| f.world.has_effect(e, EffectId::VENGEANCE_HYBRID))
        .expect("Scepter must spawn Vengeance Aura Strong Illusion on death");
    assert!(f.world.alive(ill), "Strong Illusion must be alive");
    assert!(f.world.illusion.get(ill).expect("Scepter illusion").strong);
    assert!(
        f.world.has_shard(ill),
        "Scepter Strong Illusion must inherit seat's Aghanim's Shard"
    );

    // Step 100 ticks (> old 60-tick bug!): Strong Illusion must still be alive!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(2000)),
    );
    f.step(100);
    assert!(
        f.world.alive(ill),
        "Strong Illusion must survive past 60 ticks for full respawn duration"
    );

    // Strong Illusion must survive instant illusion-kill spells (Hex & destroy_illusion_on_spell).
    f.world.apply_hex(
        f.foe,
        ill,
        Inflictor::Ability(AbilityId::HEX),
        EffectId::SHADOW_SHAMAN_VOODOO,
        100,
        30,
    );
    assert!(f.world.has_effect(ill, EffectId::SHADOW_SHAMAN_VOODOO));
    assert!(!f.world.destroy_illusion_on_spell(
        f.foe,
        ill,
        Inflictor::Ability(AbilityId::MANA_DRAIN)
    ));
    f.step(2);
    assert!(
        f.world.alive(ill),
        "Strong Illusion must be immune to instant illusion-kill spells"
    );
    f.step(35);

    // Strong Illusion can cast Shard Magic Missile through the real order path (and it bounces!).
    let foe_pos = f.pos(f.foe);
    let creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: foe_pos.x + Fixed::from_int(200),
            y: foe_pos.y,
        },
    );
    f.step(1);
    let q_slot = slot_of(&f.world, ill, AbilityId::MAGIC_MISSILE);
    let order = Order::Cast {
        slot: AbilitySlot(q_slot),
        target: Target::Unit(wire_id(f.foe)),
    };
    let view = f.world.view(Team::Radiant);
    let context = bota_client_core::order_legality::OrderContext::new(
        &view,
        &view.players[0],
        f.world.map,
        f.world.rules,
        bota_core::Catalogue::FULL,
        false,
    );
    assert!(!context.check(Some(wire_id(ill)), order, false).is_illegal());
    f.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(ill)),
        order,
        queue: false,
        seq: 0,
    }]);
    assert!(
        f.world.refused.is_empty(),
        "Strong Illusion cast refused: {:?}",
        f.world.refused
    );
    let mut events = Vec::new();
    for _ in 0..40 {
        events.extend(f.world.advance_trusted(&[]));
    }
    // Retribution amplifies the rank-four 340 Magical against Vengeful Spirit’s
    // killer by 20%, then Pudge resists 27%.
    let missile = Some(Inflictor::Ability(AbilityId::MAGIC_MISSILE));
    assert_eq!(
        super::hero_harness::damage_from(&events, ill, f.foe, missile),
        Some(298)
    );
    assert_eq!(
        hits_on(&events, creep).collect::<Vec<_>>(),
        [340],
        "Strong Illusion must inherit Shard and bounce Magic Missile"
    );

    // Step through the REAL remaining respawn timer without overwriting respawn_left!
    let ill_pos = f.pos(ill);
    let remaining = f.world.seats[0].respawn_left;
    f.step(remaining + 2);
    assert!(f.world.alive(f.hero), "VS must respawn after real timer");
    assert_eq!(
        f.pos(f.hero),
        ill_pos,
        "VS must respawn at Strong Illusion's location"
    );
    assert!(
        !f.world.entities.contains(ill),
        "Strong Illusion must despawn when VS respawns"
    );

    // ResetHero cleans up Retribution tracker cleanly.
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
        !f.world.has_effect(f.foe, EffectId::RETRIBUTION_TRACKER),
        "ResetHero must remove Retribution tracker"
    );
}

#[test]
fn drafted_vengeance_illusion_from_clone_death_belongs_to_main_and_sets_respawn() {
    use AbilityId as Ab;
    let mut f = HeroTestFixture::draft(
        HeroId::VENGEFUL_SPIRIT,
        [Ab::MAGIC_MISSILE, Ab::WAVE_OF_TERROR, Ab::VENGEANCE_AURA],
        Ab::DIVIDED_WE_STAND,
    );
    let (main, killer) = (f.hero, f.foe);
    f.set_level_and_skills(main, 12, [1, 1, 1, 1]);
    grant_scepter(&mut f.world, main);
    f.step(1);
    let clone = f.world.linked_members(main).next().expect("drafted clone");
    let death_spot = f.mid + Vec2::from_ints(-1500, 0);
    f.world.transform.get_mut(clone).unwrap().pos = death_spot;
    f.world.settle();

    f.world.kill_by_hp_removal(killer, clone);
    assert!(!f.world.entities.contains(clone));
    let illusion = f
        .world
        .illusion
        .iter()
        .find(|&(unit, _)| f.has_effect(unit, EffectId::VENGEANCE_HYBRID))
        .map(|(unit, illusion)| {
            assert_eq!(illusion.owner(), main);
            unit
        })
        .expect("Scepter Vengeance illusion");
    assert_eq!(f.pos(illusion), death_spot);
    assert!(f.has_modifier(killer, |held| {
        held.kind.effect_id() == EffectId::RETRIBUTION_TRACKER && held.source == Some(main)
    }));

    let respawn_spot = death_spot + Vec2::from_ints(-500, 0);
    f.world.transform.get_mut(illusion).unwrap().pos = respawn_spot;
    f.world.seats[0].respawn_left = 1;
    f.world.tick_respawns();
    assert!(f.world.alive(main));
    assert_eq!(f.pos(main), respawn_spot);
    assert!(!f.world.entities.contains(illusion));
}
