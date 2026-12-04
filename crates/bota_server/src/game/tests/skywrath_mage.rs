//! Skywrath Mage (`npc_dota_hero_skywrath_mage`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, HeroId, TalentSlot, Target, Team, Vec2};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Dispel, DispelPower, Entity, Event, Modifier, World, wire_id};
use bota_proto::{EventKind, Inflictor};

/// Steps `ticks` ticks and returns every event they told.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every health loss `target` suffered in `events`, as `(inflictor, amount)`.
fn losses_of(events: &[Event], target: Entity) -> Vec<(Option<Inflictor>, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on,
                amount,
                inflictor,
                ..
            } if on == wire_id(target) => Some((inflictor, amount)),
            _ => None,
        })
        .collect()
}

fn sky_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::SKYWRATH_MAGE, enemy_offset)
}

fn set_sky_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::ARCANE_BOLT => q,
                    AbilityId::CONCUSSIVE_SHOT => w,
                    AbilityId::ANCIENT_SEAL => e,
                    AbilityId::MYSTIC_FLARE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_sky_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn shield_barrier_left(world: &World, unit: Entity) -> i32 {
    world
        .modifiers
        .get(unit)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Barrier {
                    effect: EffectId::SHIELD_OF_THE_SCION_BARRIER,
                    remaining,
                    ..
                } => Some(remaining),
                _ => None,
            })
        })
        .unwrap_or(0)
}

fn shield_int_stacks(world: &World, unit: Entity) -> u16 {
    world
        .modifiers
        .get(unit)
        .into_iter()
        .flat_map(|m| m.active())
        .filter_map(|h| match h.kind {
            ModifierKind::Stacks {
                effect: EffectId::SHIELD_OF_THE_SCION_STACK,
                stacks,
                ..
            } => Some(stacks),
            _ => None,
        })
        .sum()
}

#[test]
fn arcane_bolt_int_scaling_vision_linkens_shard_scepter_and_talents() {
    let mut f = sky_arena(400);
    f.world.all_vision = false;
    set_sky_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();

    // Base cast range at L4 is 875.
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::ARCANE_BOLT, 4, false),
        875
    );

    let hp_before = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events = run(&mut f, 40);
    let dealt = (hp_before - f.hp(f.foe)).to_int();
    // 150 + 1.5 × (25 + 9 × 4.1) = 242.85. Pudge's 27% resistance leaves 177.2805.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::ARCANE_BOLT)), 178)]
    );
    assert!(
        !f.world.fow_viewers.is_empty(),
        "Arcane Bolt impact grants flying vision"
    );

    // Linken's / SpellBlock blocks Arcane Bolt on impact.
    give_spell_block(&mut f.world, f.foe);
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    let hp_blocked = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(40);
    assert!(
        f.hp(f.foe) >= hp_blocked,
        "SpellBlock should absorb Arcane Bolt on impact"
    );

    // L10 Left talent (+125 cast range & pierces debuff immunity) + L25 Right (+1.5x INT multiplier).
    grant_sky_talent(&mut f.world, f.hero, 0);
    grant_sky_talent(&mut f.world, f.hero, 7);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::ARCANE_BOLT, 4, false),
        1000
    );

    // Target is debuff immune (BKB): with L10 Left talent, Arcane Bolt still targets and damages it.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(150)),
    );
    f.world.refresh_stats();
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    let hp_bkb = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(40);
    let dealt_bkb = (hp_bkb - f.hp(f.foe)).to_int();
    assert!(
        dealt_bkb > 70,
        "L10 Left talent must allow Arcane Bolt to target and damage BKB'd enemy, dealt {dealt_bkb}"
    );

    // Without BKB, L25 +1.5x INT talent deals more damage than base 1.5x INT, and Shard (+2) + Scepter (+1) fire extra bolts.
    f.world
        .take_modifier(f.foe, ModifierKind::SpellImmunity, Some(f.foe));
    f.world.refresh_stats();
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 100));
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(450, -100));
    grant_shard(&mut f.world, f.hero);
    grant_scepter(&mut f.world, f.hero);
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = f.world.stats.get(f.hero).unwrap().max_mana;
    let foe1_hp = f.hp(f.foe);
    let foe2_hp = f.hp(foe2);
    let creep_hp = f.hp(creep);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(45);
    let dealt_l25 = (foe1_hp - f.hp(f.foe)).to_int();
    assert!(
        dealt_l25 > dealt,
        "L25 +1.5x INT talent should deal more damage ({dealt_l25} vs {dealt})"
    );
    assert!(
        f.hp(foe2) < foe2_hp && f.hp(creep) < creep_hp,
        "Shard/Scepter extra Arcane Bolts must hit nearby secondary enemies"
    );
}

#[test]
fn concussive_shot_hero_priority_aoe_slow_scepter_and_talents() {
    let mut f = sky_arena(700);
    set_sky_skills(&mut f, 15, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();
    // Closer creep at 300u, hero at 700u: Concussive Shot prioritizes the enemy hero.
    let near_creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(300, 0));
    let creep_near_foe = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(750, 0));
    let near_creep_hp = f.hp(near_creep);
    let foe_ms_before = stats_of(&f.world, f.foe).move_speed;

    f.cast(0, 1, Target::None);
    let events = run(&mut f, 40);

    assert_eq!(
        f.hp(near_creep),
        near_creep_hp,
        "Concussive Shot must prioritize enemy hero over closer creep"
    );
    // L4 300 Magical: through Pudge's 27%, and whole on the creep beside him.
    assert_eq!(
        losses_of(&events, f.foe),
        [(Some(Inflictor::Ability(AbilityId::CONCUSSIVE_SHOT)), 219)]
    );
    assert_eq!(
        losses_of(&events, creep_near_foe),
        [(Some(Inflictor::Ability(AbilityId::CONCUSSIVE_SHOT)), 300)],
        "Concussive Shot must deal 250-radius AoE damage around primary hero target"
    );
    assert!(f.has_effect(f.foe, EffectId::CONCUSSIVE_SHOT_SLOW));
    let ms_slow40 = stats_of(&f.world, f.foe).move_speed;
    assert_eq!(foe_ms_before, Fixed::from_int(280));
    // movement_slow 40% of Pudge's 280.
    assert_eq!(ms_slow40, Fixed::from_int(168));

    // Basic dispel removes Concussive Shot slow.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.world.refresh_stats();
    assert!(!f.has_effect(f.foe, EffectId::CONCUSSIVE_SHOT_SLOW));

    // L15 Left talent (+25% slow: 40% -> 65%) and L20 Right talent (global launch range).
    grant_sky_talent(&mut f.world, f.hero, 2);
    grant_sky_talent(&mut f.world, f.hero, 5);
    // Move foe to 2500u (beyond normal 1600 launch_radius) and spawn second hero for Scepter.
    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(2500, 0);
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (2650, 0));
    grant_scepter(&mut f.world, f.hero);
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;

    f.cast(0, 1, Target::None);
    f.step(110);
    assert!(
        f.has_effect(f.foe, EffectId::CONCUSSIVE_SHOT_SLOW),
        "L20 global Concussive Shot must reach foe at 2500u"
    );
    assert!(
        f.has_effect(foe2, EffectId::CONCUSSIVE_SHOT_SLOW),
        "Scepter Concussive Shot must fire a second shot at nearby enemy"
    );
    // 40% + 25% is 65% off 280, which the 100 minimum movement speed holds up.
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        Fixed::from_int(100),
        "L15 +25% slow talent must slow more than base 40%"
    );
}

#[test]
fn ancient_seal_silence_mr_reduction_scepter_and_talents() {
    let mut f = sky_arena(500);
    set_sky_skills(&mut f, 20, 0, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    let mr_before = stats_of(&f.world, f.foe).magic_resist_bp;

    f.cast(0, 2, Target::Unit(wire_id(f.foe)));
    f.step(6);

    assert!(f.has_effect(f.foe, EffectId::ANCIENT_SEAL));
    assert!(f.world.silenced(f.foe));
    // L4 -28% magic resistance: 0.73 taken becomes 0.73 * 1.28 = 0.9344.
    assert_eq!(mr_before, 2700);
    assert_eq!(stats_of(&f.world, f.foe).magic_resist_bp, 656);

    // L15 Right talent (-5s cooldown: 14s -> 9s = 270 ticks) & L20 Left talent (-8% magic resist).
    grant_sky_talent(&mut f.world, f.hero, 3);
    grant_sky_talent(&mut f.world, f.hero, 4);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::ANCIENT_SEAL, 4),
        270
    );

    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (600, 0));
    grant_scepter(&mut f.world, f.hero);
    f.world.abilities.get_mut(f.hero).unwrap().slots[2].cooldown = 0;
    f.cast(0, 2, Target::Unit(wire_id(f.foe)));
    f.step(6);
    // With the L20L -8%: 0.73 * 1.36 = 0.9928.
    assert_eq!(
        stats_of(&f.world, f.foe).magic_resist_bp,
        72,
        "L20 -8% MR talent must further reduce target magic resistance"
    );
    assert!(
        f.has_effect(foe2, EffectId::ANCIENT_SEAL),
        "Scepter Ancient Seal must also seal a secondary enemy within 500u"
    );
}

#[test]
fn shield_of_the_scion_innate_barrier_int_stacks_break_and_l10_talent() {
    let mut f = sky_arena(400);
    set_sky_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();
    let int_before = stats_of(&f.world, f.hero).attributes.intelligence;

    // Deal spell damage to enemy hero via Arcane Bolt -> grants 13.5 + 1.5*10 = 28 magical barrier and +1 INT stack.
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(35);
    assert_eq!(shield_barrier_left(&f.world, f.hero), 28);
    assert_eq!(shield_int_stacks(&f.world, f.hero), 1);
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.intelligence,
        int_before + Fixed::from_int(1)
    );

    // Magical barrier absorbs magical damage.
    f.world
        .push_hit(Some(f.foe), f.hero, 20, DamageKind::Magical, None);
    let events = run(&mut f, 1);
    assert_eq!(
        losses_of(&events, f.hero),
        [(None, 0)],
        "Shield of the Scion magical barrier must absorb magical damage whole"
    );
    assert!(shield_barrier_left(&f.world, f.hero) < 28);

    // L10 Right talent (+5 barrier per stack -> 28 + 5 = 33 added).
    grant_sky_talent(&mut f.world, f.hero, 1);
    f.world.dispel(f.hero, Dispel::Buffs, DispelPower::Basic);
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(35);
    assert_eq!(shield_barrier_left(&f.world, f.hero), 33);
    assert_eq!(shield_int_stacks(&f.world, f.hero), 2);

    // Break disables Shield of the Scion from gaining new stacks/barrier.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(200)),
    );
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(35);
    assert_eq!(shield_int_stacks(&f.world, f.hero), 2);
}

#[test]
fn mystic_flare_even_damage_split_scepter_and_l25_talent() {
    // 1. Single hero in Mystic Flare takes full L3 damage (1450 raw -> ~1050 after MR).
    let mut f1 = sky_arena(500);
    set_sky_skills(&mut f1, 18, 0, 0, 0, 3);
    f1.set_level_and_skills(f1.foe, 25, [0, 0, 0, 0]);
    f1.world.put_modifier(
        f1.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(200)),
    );
    let foe_pos = f1.pos(f1.foe);
    let hp_before1 = f1.hp(f1.foe);
    f1.cast(0, 3, Target::Pos(foe_pos));
    let events = run(&mut f1, 70);
    let flare = Some(Inflictor::Ability(AbilityId::MYSTIC_FLARE));
    let flare_losses = |events: &[Event], foe| {
        losses_of(events, foe)
            .into_iter()
            .filter_map(|(cause, damage)| (cause == flare).then_some(damage))
            .collect::<Vec<_>>()
    };
    // 1,450 / 20 = 72.5 per beat. Level 25 Pudge's 32.4% resistance leaves 49.01.
    assert_eq!(flare_losses(&events, f1.foe), [50; 20]);
    let solo_dealt = (hp_before1 - f1.hp(f1.foe)).to_int();
    assert!(
        (950..=1120).contains(&solo_dealt),
        "expected ~1050 solo Mystic Flare damage, got {solo_dealt}"
    );

    // 2. Two enemy heroes inside the same Mystic Flare split the damage evenly (~half each).
    let mut f2 = sky_arena(500);
    set_sky_skills(&mut f2, 18, 0, 0, 0, 3);
    f2.set_level_and_skills(f2.foe, 25, [0, 0, 0, 0]);
    let foe2 = f2.spawn_seated(2, Team::Dire, HeroId::PUDGE, (520, 0));
    f2.set_level_and_skills(foe2, 25, [0, 0, 0, 0]);
    for u in [f2.foe, foe2] {
        f2.world.put_modifier(
            u,
            Modifier::new(ModifierKind::Rooted, None, None, Some(200)),
        );
    }
    let hp_a = f2.hp(f2.foe);
    let hp_b = f2.hp(foe2);
    f2.cast(0, 3, Target::Pos(foe_pos));
    let events = run(&mut f2, 70);
    // Each equally resistant target pays half the beat, 36.25 × 0.676 = 24.505.
    assert_eq!(flare_losses(&events, f2.foe), [25; 20]);
    assert_eq!(flare_losses(&events, foe2), [25; 20]);
    let split_a = (hp_a - f2.hp(f2.foe)).to_int();
    let split_b = (hp_b - f2.hp(foe2)).to_int();
    assert!(
        (450..=580).contains(&split_a) && (450..=580).contains(&split_b),
        "expected ~520 split damage each, got {split_a} and {split_b}"
    );

    assert_mystic_flare_scepter_skips_overlaps(foe_pos, solo_dealt);
    assert_mystic_flare_scepter_uses_other_enemy(foe_pos, solo_dealt);
}

fn assert_mystic_flare_scepter_uses_other_enemy(foe_pos: Vec2, solo_dealt: i32) {
    // 4. Scepter spawns a second Mystic Flare when a valid enemy exists outside primary_r within scepter_radius (500u), and L25 Left talent adds +350 damage.
    let mut f3 = sky_arena(500);
    set_sky_skills(&mut f3, 25, 0, 0, 0, 3);
    f3.set_level_and_skills(f3.foe, 25, [0, 0, 0, 0]);
    let far_foe = f3.spawn_seated(2, Team::Dire, HeroId::PUDGE, (850, 0));
    f3.set_level_and_skills(far_foe, 25, [0, 0, 0, 0]);
    for u in [f3.foe, far_foe] {
        f3.world.put_modifier(
            u,
            Modifier::new(ModifierKind::Rooted, None, None, Some(200)),
        );
    }
    grant_scepter(&mut f3.world, f3.hero);
    grant_sky_talent(&mut f3.world, f3.hero, 6);
    let hp_main = f3.hp(f3.foe);
    let hp_second = f3.hp(far_foe);
    f3.cast(0, 3, Target::Pos(foe_pos));
    f3.step(70);
    let dealt_main = (hp_main - f3.hp(f3.foe)).to_int();
    let dealt_second = (hp_second - f3.hp(far_foe)).to_int();
    assert!(
        dealt_main > solo_dealt,
        "L25 +350 Mystic Flare talent must increase damage ({dealt_main} vs {solo_dealt})"
    );
    assert!(
        dealt_second > 900,
        "Scepter secondary Mystic Flare must bombard the second hero at 850u, dealt {dealt_second}"
    );
}

fn assert_mystic_flare_scepter_skips_overlaps(foe_pos: Vec2, solo_dealt: i32) {
    // 3. With Scepter, a solo enemy inside Mystic Flare must ONLY spawn 1 flare (never 2x overlapping damage).
    let mut f_solo_scepter = sky_arena(500);
    set_sky_skills(&mut f_solo_scepter, 18, 0, 0, 0, 3);
    f_solo_scepter.set_level_and_skills(f_solo_scepter.foe, 25, [0, 0, 0, 0]);
    f_solo_scepter.world.put_modifier(
        f_solo_scepter.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(200)),
    );
    grant_scepter(&mut f_solo_scepter.world, f_solo_scepter.hero);
    let hp_solo_scepter_before = f_solo_scepter.hp(f_solo_scepter.foe);
    f_solo_scepter.cast(0, 3, Target::Pos(foe_pos));
    f_solo_scepter.step(10);
    let active_solo_flares = f_solo_scepter
        .world
        .owned_effects
        .records
        .ground_zones
        .iter()
        .filter(|z| z.ability == AbilityId::MYSTIC_FLARE)
        .count();
    assert_eq!(
        active_solo_flares, 1,
        "Scepter Mystic Flare on a solo enemy must not spawn a duplicate overlapping flare"
    );
    f_solo_scepter.step(60);
    let solo_scepter_dealt =
        (hp_solo_scepter_before - f_solo_scepter.hp(f_solo_scepter.foe)).to_int();
    assert_eq!(
        solo_scepter_dealt, solo_dealt,
        "solo enemy with Scepter must take 1x Mystic Flare damage ({solo_scepter_dealt} vs {solo_dealt})"
    );
}
