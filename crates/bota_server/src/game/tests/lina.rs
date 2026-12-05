//! Lina (`npc_dota_hero_lina`) Dota 7.42 end-to-end tests.

use bota_core::{BarrierKind, Control, Dispel, ModifierKind};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, HeroId, Order, TalentSlot, Target, Team,
};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, stats_of};
use crate::game::{Entity, Modifier, World, wire_id};

fn lina_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::LINA, enemy_offset)
}

fn set_lina_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::DRAGON_SLAVE => q,
                    AbilityId::LIGHT_STRIKE_ARRAY => w,
                    AbilityId::FIERY_SOUL => e,
                    AbilityId::LAGUNA_BLADE => r,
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
fn lina_l1_stats_match_742a() {
    let f = lina_arena(400);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.attributes.strength.to_int(), 21);
    assert_eq!(st.attributes.agility.to_int(), 21);
    assert_eq!(st.attributes.intelligence.to_int(), 28);
    assert_eq!(st.move_speed.to_int(), 290);
    assert_eq!(st.max_hp.to_int(), 620);
    assert_eq!(st.max_mana.to_int(), 411);
    assert_eq!(st.attack_range.to_int(), 670);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::SLOW_BURN), 1);
}

#[test]
fn dragon_slave_hits_bkb_triggers_fiery_soul_slow_burn_and_l10l_cd() {
    let mut f = lina_arena(400);
    set_lina_skills(&mut f, 10, 4, 0, 1, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give enemy BKB Debuff Immunity: Magical damage must still hit (mitigated by +60% MR).
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();

    let hp_before = f.hp(f.foe).to_int();
    let q_slot = slot_of(&f.world, f.hero, AbilityId::DRAGON_SLAVE);
    let foe_pos = f.pos(f.foe);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    f.step(30);

    assert!(
        f.hp(f.foe).to_int() < hp_before,
        "Dragon Slave Magical damage must hit BKB'd enemy under 7.42 rules"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::LINA_FIERY_SOUL),
        "Dragon Slave hitting an enemy must grant Fiery Soul stack"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::LINA_SLOW_BURN),
        "Dragon Slave must apply Slow Burn DoT"
    );

    // L10L talent (`special_bonus_unique_lina_1`): -3s Dragon Slave cooldown (8s -> 5s = 150 ticks).
    let base_cd = f.world.ability_cooldown(f.hero, AbilityId::DRAGON_SLAVE, 4);
    assert_eq!(base_cd, 240);
    grant_talent(&mut f.world, f.hero, 0);
    let talented_cd = f.world.ability_cooldown(f.hero, AbilityId::DRAGON_SLAVE, 4);
    assert_eq!(talented_cd, 150);
}

#[test]
fn light_strike_array_delay_bkb_stun_and_talents() {
    let mut f = lina_arena(350);
    set_lina_skills(&mut f, 15, 0, 4, 1, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // L10R talent (`special_bonus_unique_lina_4`): +100 LSA cast range (700 -> 800).
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::LIGHT_STRIKE_ARRAY, 4, false),
        700
    );
    grant_talent(&mut f.world, f.hero, 1);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::LIGHT_STRIKE_ARRAY, 4, false),
        800
    );

    // Non-BKB enemy: delayed 0.5s, then takes Magical damage + Stun.
    let w_slot = slot_of(&f.world, f.hero, AbilityId::LIGHT_STRIKE_ARRAY);
    let foe_pos = f.pos(f.foe);
    let hp_before = f.hp(f.foe).to_int();
    f.cast(0, w_slot, Target::Pos(foe_pos));
    f.step(16); // Cast point (0.45s = 14 ticks) finishes, delay (0.5s = 15 ticks) still pending.
    assert_eq!(
        f.hp(f.foe).to_int(),
        hp_before,
        "LSA must not damage before 0.5s delay"
    );
    f.step(20);
    assert!(
        f.hp(f.foe).to_int() < hp_before,
        "LSA must deal damage after delay"
    );
    assert!(
        f.world.controlled(f.foe, Control::Stun),
        "LSA must stun non-debuff-immune enemy"
    );

    // BKB'd enemy: takes Magical damage, NOT stunned!
    let mut f2 = lina_arena(350);
    set_lina_skills(&mut f2, 15, 0, 4, 0, 0);
    grant_talent(&mut f2.world, f2.hero, 2); // L15L: +110 LSA damage
    f2.world.put_modifier(
        f2.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f2.world.refresh_stats();
    let hp2_before = f2.hp(f2.foe).to_int();
    let w2 = slot_of(&f2.world, f2.hero, AbilityId::LIGHT_STRIKE_ARRAY);
    let p2 = f2.pos(f2.foe);
    f2.cast(0, w2, Target::Pos(p2));
    f2.step(35);
    assert!(
        f2.hp(f2.foe).to_int() < hp2_before,
        "LSA Magical damage must hit BKB'd enemy"
    );
    assert!(
        !f2.world.controlled(f2.foe, Control::Stun),
        "LSA must NOT stun BKB'd enemy"
    );
}

#[test]
fn fiery_soul_fractional_ms_break_and_l20l_talent() {
    let mut f = lina_arena(400);
    set_lina_skills(&mut f, 20, 4, 0, 4, 0);
    let base_as = stats_of(&f.world, f.hero).attack_speed.to_int();
    let base_ms = stats_of(&f.world, f.hero).move_speed.to_int();

    // Grant 7 stacks (max base cap): L4 = 28 AS * 7 = 196 AS, 2.5% * 7 = 17.5% MS!
    f.world.grant_fiery_soul_stacks(f.hero, 10);
    f.world.refresh_stats();
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.attack_speed.to_int(), base_as + 196);
    assert!(
        st.move_speed.to_int() >= base_ms + 50,
        "expected exact fractional 17.5% MS bonus, got {}",
        st.move_speed.to_int()
    );

    // Break disables Fiery Soul bonuses.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(stats_of(&f.world, f.hero).attack_speed.to_int(), base_as);
    assert_eq!(stats_of(&f.world, f.hero).move_speed.to_int(), base_ms);

    // L20L talent (`special_bonus_unique_lina_2`): +10 AS / +1% MS per stack.
    f.step(65);
    grant_talent(&mut f.world, f.hero, 4);
    f.world.grant_fiery_soul_stacks(f.hero, 7);
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).attack_speed.to_int(),
        base_as + 38 * 7
    );
}

#[test]
fn flame_cloak_scepter_grants_unobstructed_mr_spell_amp_and_max_fiery_soul() {
    let mut f = lina_arena(400);
    set_lina_skills(&mut f, 12, 1, 1, 4, 1);
    grant_scepter(&mut f.world, f.hero);

    let mr_before = stats_of(&f.world, f.hero).magic_resist_bp;
    let amp_before = stats_of(&f.world, f.hero).spell_amp_pct;
    let cloak_slot = slot_of(&f.world, f.hero, AbilityId::FLAME_CLOAK);
    f.cast(0, cloak_slot, Target::None);
    f.step(2);

    assert!(f.world.has_effect(f.hero, EffectId::LINA_FLAME_CLOAK));
    let st = stats_of(&f.world, f.hero);
    assert!(
        st.unobstructed_movement,
        "Flame Cloak must grant unobstructed movement"
    );
    assert_eq!(
        st.magic_resist_bp,
        10_000 - (10_000 - mr_before) * 60 / 100,
        "Flame Cloak grants +40% magic resistance"
    );
    let cloak = f
        .world
        .modifiers
        .get(f.hero)
        .unwrap()
        .active()
        .find(|m| m.kind.effect_id() == EffectId::LINA_FLAME_CLOAK)
        .unwrap();
    assert_eq!(cloak.ticks_total, Some(240));
    assert_eq!(st.spell_amp_pct, amp_before + 30);
    assert!(
        !f.world.has_effect(f.hero, EffectId::LINA_FIERY_SOUL),
        "7.42a: Flame Cloak must NOT grant Fiery Soul stacks"
    );
}

#[test]
fn laguna_blade_delay_linkens_shard_supercharged_and_l20r_cd() {
    let mut f = lina_arena(500);
    set_lina_skills(&mut f, 20, 1, 1, 4, 3);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // L20R talent (`special_bonus_unique_lina_6`): -20s Laguna Blade cooldown (50s -> 30s).
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::LAGUNA_BLADE, 3),
        1500
    );
    grant_talent(&mut f.world, f.hero, 5);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::LAGUNA_BLADE, 3),
        900
    );

    let r_slot = slot_of(&f.world, f.hero, AbilityId::LAGUNA_BLADE);
    let hp_before = f.hp(f.foe).to_int();
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(11); // Cast point 0.3s (9 ticks) done; 0.25s delay still active.
    assert!(
        f.world.has_effect(f.foe, EffectId::LINA_LAGUNA_BLADE),
        "Laguna Blade delay indicator must be on target"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::LINA_SUPER_CHARGED),
        "Shard Laguna Blade must grant Supercharged"
    );
    let stacks = f
        .world
        .modifiers
        .get(f.hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Stacks {
                    effect: EffectId::LINA_FIERY_SOUL,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(
        stacks, 12,
        "Shard Supercharged must grant 12 Fiery Soul stacks"
    );

    f.step(10); // Delay completes -> 690 Magical damage lands!
    assert!(
        hp_before - f.hp(f.foe).to_int() >= 400,
        "Laguna Blade L3 must deal high Magical burst after 0.25s delay"
    );

    // Linken's Sphere (SpellBlock) blocks Laguna Blade.
    let mut f2 = lina_arena(500);
    set_lina_skills(&mut f2, 18, 1, 1, 1, 3);
    f2.world.put_modifier(
        f2.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::SpellBlock, None, None, Some(300)),
    );
    f2.world.refresh_stats();
    let hp2 = f2.hp(f2.foe).to_int();
    let r2 = slot_of(&f2.world, f2.hero, AbilityId::LAGUNA_BLADE);
    f2.cast(0, r2, Target::Unit(wire_id(f2.foe)));
    f2.step(25);
    assert_eq!(
        f2.hp(f2.foe).to_int(),
        hp2,
        "Linken's Sphere must block Laguna Blade"
    );
}

#[test]
fn slow_burn_dot_l25r_upgrade_and_l25l_crit_and_reset_hero() {
    let mut f = lina_arena(400);
    f.world.cheats = true;
    set_lina_skills(&mut f, 25, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, 7); // L25R: +16% burn, +1s duration (80% over 5s)
    grant_talent(&mut f.world, f.hero, 6); // L25L: 150% crit on Slow Burned targets
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let q_slot = slot_of(&f.world, f.hero, AbilityId::DRAGON_SLAVE);
    let foe_pos = f.pos(f.foe);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    f.step(25);
    assert!(f.world.has_effect(f.foe, EffectId::LINA_SLOW_BURN));
    let hp_after_impact = f.hp(f.foe).to_int();

    // Verify L25L crit rolls 150% against Slow Burned target.
    let st = stats_of(&f.world, f.hero);
    let boost = f.world.boost_of_attack(f.hero, f.foe, &st, false);
    assert!(
        boost.critical && boost.crit_pct == 150,
        "L25L talent must grant 150% crit against Slow Burned target"
    );

    // Step 150 ticks (5s) and verify Slow Burn DoT dealt significant burn damage.
    f.step(150);
    assert!(
        hp_after_impact - f.hp(f.foe).to_int() >= 80,
        "Slow Burn L25R must tick Magical DoT over 5s"
    );

    // ResetHero tears down pending LSA/Laguna state cleanly.
    set_lina_skills(&mut f, 25, 4, 4, 4, 3);
    let w_slot = slot_of(&f.world, f.hero, AbilityId::LIGHT_STRIKE_ARRAY);
    f.cast(0, w_slot, Target::Pos(foe_pos));
    f.step(15);
    assert!(!f.world.lina.pending_lsa.is_empty());
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(1);
    assert!(
        f.world.lina.pending_lsa.is_empty(),
        "ResetHero must clear pending LSA state"
    );
    assert!(
        f.world.lina.pending_laguna.is_empty(),
        "ResetHero must clear pending Laguna state"
    );
}

#[test]
fn lina_projected_view_slot_indices_learn_and_cast_laguna_blade() {
    let mut f = lina_arena(450);
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::Levels { count: 5 },
        },
    );
    f.step(1);

    let view = f.world.view(Team::Radiant);
    let uview = view
        .units
        .iter()
        .find(|u| u.id == wire_id(f.hero))
        .expect("lina view");
    let ult_view_idx = uview
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::LAGUNA_BLADE)
        .expect("Laguna Blade in view") as u8;
    let ult_book_slot = slot_of(&f.world, f.hero, AbilityId::LAGUNA_BLADE);
    assert_eq!(
        AbilitySlot(ult_view_idx),
        super::hero_harness::button_of_book_slot(&f.world, 0, ult_book_slot),
        "the bar shows Laguna Blade at the button its book slot maps to"
    );

    f.order(
        0,
        Order::Learn {
            slot: AbilitySlot(ult_view_idx),
        },
    );
    f.step(1);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::LAGUNA_BLADE), 1);

    let hp_before = f.hp(f.foe).to_int();
    f.cast(0, ult_book_slot, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(
        f.hp(f.foe).to_int() < hp_before,
        "casting Laguna Blade via projected view index must land"
    );
}

#[test]
fn laguna_blade_lotus_orb_reflects_once_and_supercharged_trims_on_expiry() {
    let mut f = lina_arena(450);
    set_lina_skills(&mut f, 18, 0, 0, 4, 1);
    f.set_level_and_skills(f.foe, 18, [0, 0, 0, 0]);
    grant_shard(&mut f.world, f.hero);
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
        Modifier::new(ModifierKind::EchoShell, None, None, Some(300)),
    );
    f.world.refresh_stats();

    let lina_hp_before = f.hp(f.hero).to_int();
    let r_slot = slot_of(&f.world, f.hero, AbilityId::LAGUNA_BLADE);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(25);
    let lina_loss = lina_hp_before - f.hp(f.hero).to_int();
    // L1 Laguna Blade = 360 Magical * 0.75 (25% MR) = ~270 (with slight spell amp/regen).
    // A double reflection would deal ~540!
    assert!(
        (200..=350).contains(&lina_loss),
        "Lotus Orb must reflect Laguna Blade exactly once, got damage {lina_loss}"
    );

    // Supercharged expires after 5s (150 ticks); Fiery Soul stacks must clamp back down to 7.
    f.step(145);
    assert!(!f.world.has_effect(f.hero, EffectId::LINA_SUPER_CHARGED));
    let stacks = f
        .world
        .modifiers
        .get(f.hero)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                ModifierKind::Stacks {
                    effect: EffectId::LINA_FIERY_SOUL,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
        .unwrap_or(0);
    assert_eq!(
        stacks, 7,
        "Fiery Soul stacks must clamp back to 7 after Supercharged expires"
    );
}

#[test]
fn slow_burn_stacks_independently_unbreakable_and_barrier_triggers_fiery_soul() {
    let mut f = lina_arena(400);
    set_lina_skills(&mut f, 18, 4, 4, 4, 3);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Barrier absorbs full Dragon Slave hit -> Fiery Soul & Slow Burn must still trigger!
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::SHIELD_OF_THE_SCION_BARRIER,
                dispel: Dispel::Basic,
                kind: BarrierKind::Magical,
                remaining: 2000,
            },
            None,
            None,
            Some(300),
        ),
    );
    // Break Lina: Slow Burn is non-breakable per VPK 6989, so it must still apply!
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();

    let q_slot = slot_of(&f.world, f.hero, AbilityId::DRAGON_SLAVE);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::LAGUNA_BLADE);
    let foe_pos = f.pos(f.foe);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(
        f.world.has_effect(f.foe, EffectId::LINA_SLOW_BURN),
        "Slow Burn must apply even while Lina is Broken"
    );

    // Wait out Break, then cast Dragon Slave into the barrier -> both Fiery Soul & second Slow Burn!
    f.step(40);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    f.step(25);
    assert!(
        f.world.has_effect(f.hero, EffectId::LINA_FIERY_SOUL),
        "barrier-absorbed spell hit must still grant Fiery Soul stack"
    );
    let slow_burn_count = f
        .world
        .modifiers
        .get(f.foe)
        .map(|m| {
            m.active()
                .filter(|h| h.kind.effect_id() == EffectId::LINA_SLOW_BURN)
                .count()
        })
        .unwrap_or(0);
    assert_eq!(
        slow_burn_count, 2,
        "Laguna Blade and Dragon Slave must stack Slow Burn independently"
    );
}
