//! Leshrac (`npc_dota_hero_leshrac`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta};
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, ItemId, TalentSlot, Target, Team, Vec2};

use super::hero_harness::{
    HeroTestFixture, grant_scepter, grant_shard, hits_on, spawn_creep, stats_of,
};
use crate::game::{Entity, ItemStack, Modifier, TeardownReason, World, wire_id};

fn leshrac_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::LESHRAC, enemy_offset)
}

fn set_leshrac_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::SPLIT_EARTH => q,
                    AbilityId::DIABOLIC_EDICT => w,
                    AbilityId::LIGHTNING_STORM => e,
                    AbilityId::PULSE_NOVA => r,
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
fn defilement_innate_scales_aoe_per_int_and_respects_break() {
    let mut f = leshrac_arena(400);
    set_leshrac_skills(&mut f, 10, 1, 0, 0, 0);
    f.world.refresh_stats();

    // The radius increase is 0.6 × (22 + 3.5 × 9) = 32.1 at level 10.
    assert_eq!(
        f.world.widened_of(f.hero, 100),
        Fixed::from_ratio(1321, 10),
        "Defilement must grant 0.6 AoE per Intelligence"
    );

    // Break suppresses Defilement.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(
        f.world.widened_of(f.hero, 100),
        Fixed::from_int(100),
        "Break must disable Defilement AoE bonus"
    );
}

#[test]
fn split_earth_delayed_damage_stun_bkb_and_shard_repeats() {
    let mut f = leshrac_arena(300);
    set_leshrac_skills(&mut f, 12, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let q_slot = slot_of(&f.world, f.hero, AbilityId::SPLIT_EARTH);
    let foe_pos = f.pos(f.foe);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    // Cast point (0.7s = 21 ticks) + delay (0.35s = 11 ticks).
    let events: Vec<_> = (0..35).flat_map(|_| f.world.step()).collect();
    // Rank-four Split Earth deals 280 Magical through 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::SPLIT_EARTH))
        ),
        Some(205)
    );
    assert!(f.world.held(f.foe), "Split Earth must stun non-BKB enemy");
    let stun_ticks = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == bota_proto::EffectId::STUNNED)
                .and_then(|h| h.ticks_total)
        })
        .expect("Split Earth stun modifier");
    assert_eq!(
        stun_ticks, 51,
        "Split Earth stun duration must be 1.7s (51 ticks)"
    );

    // 7.42 BKB: magical damage hits BKB'd enemy, stun attaches dormantly (suppressed while BKB
    // holds, then activates if BKB expires before the 1.7s stun ends).
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Reset);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(45)),
    );
    f.world.refresh_stats();
    f.cast(0, q_slot, Target::Pos(foe_pos));
    let events: Vec<_> = (0..35).flat_map(|_| f.world.step()).collect();
    // Avatar reduces the rank-four 280 Magical by another 60% after 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::SPLIT_EARTH))
        ),
        Some(82)
    );
    assert!(
        !f.world.held(f.foe),
        "Split Earth stun must remain dormant while Debuff Immune holds"
    );
    f.step(15);
    assert!(
        f.world.held(f.foe),
        "Dormant Split Earth stun must activate once BKB expires early"
    );

    assert_shard_split_earth_repeats(&mut f, q_slot, foe_pos);
}

fn assert_shard_split_earth_repeats(f: &mut HeroTestFixture, q_slot: u8, foe_pos: Vec2) {
    // Aghanim's Shard: repeats 2 additional expanding rings at 5s intervals.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    grant_shard(&mut f.world, f.hero);
    f.cast(0, q_slot, Target::Pos(foe_pos));
    f.step(35);
    assert!(
        f.world
            .owned_effects
            .records
            .ground_zones
            .iter()
            .any(|zone| zone.ability == AbilityId::SPLIT_EARTH),
        "Shard Split Earth must queue expanding repeat pulses"
    );
    let events: Vec<_> = (0..155).flat_map(|_| f.world.step()).collect();
    // Rank-four Split Earth deals 280 Magical through 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::SPLIT_EARTH))
        ),
        Some(205)
    );
}

#[test]
fn diabolic_edict_pure_pierces_bkb_hits_buildings_and_talents() {
    let mut f = leshrac_arena(200);
    set_leshrac_skills(&mut f, 25, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give foe BKB — Diabolic Edict is Pure and pierces BKB.
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::STUNNED,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: 60,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE.and(bota_core::ModFlags::UNDISPELLABLE),
            },
            None,
            None,
            Some(300),
        ),
    );
    // Grant L20R (+10 explosions) and L25R (+1 target per explosion).
    grant_talent(&mut f.world, f.hero, 5);
    grant_talent(&mut f.world, f.hero, 7);
    f.world.refresh_stats();

    let w_slot = slot_of(&f.world, f.hero, AbilityId::DIABOLIC_EDICT);
    let hits = f.cast_hits((0, w_slot, Target::None), 40, f.foe);

    assert!(
        f.has_effect(f.hero, EffectId::LESHRAC_DIABOLIC_EDICT),
        "Diabolic Edict buff must be active on caster"
    );
    // KV damage level 4 = 30 Pure per explosion: no resistance or BKB touches it. How many land
    // in 40 ticks follows the explosion cadence (duration 8s over num_explosions), not a KV number.
    assert!(!hits.is_empty(), "Diabolic Edict must damage BKB'd enemy");
    assert!(
        hits.iter().all(|&hit| hit == 30),
        "Diabolic Edict Pure explosions: {hits:?}"
    );

    // Move near a Dire tower (or check structure targeting): spawn an enemy tower unit.
    let tower_pos = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(150),
        y: f.pos(f.hero).y,
    };
    let tower = f
        .world
        .spawn_unit(&bota_core::TOWERS[0], Team::Dire, tower_pos);
    f.world.refresh_stats();
    let tower_hits = f.step_hits(60, tower);
    assert!(
        !tower_hits.is_empty(),
        "Diabolic Edict must damage enemy structures"
    );
    assert!(
        tower_hits.iter().all(|&hit| hit == 30),
        "Diabolic Edict deals its full 30 to structures (tower_bonus 0): {tower_hits:?}"
    );

    // Diabolic Edict persists at Leshrac's death position after Leshrac dies.
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Death);
    if let Some(hp) = f.world.health.get_mut(f.hero) {
        hp.hp = Fixed::ZERO;
    }
    let after_death = f.step_hits(40, tower);
    assert!(
        !after_death.is_empty(),
        "Diabolic Edict must continue pulsing at Leshrac's death position after he dies"
    );
    assert!(after_death.iter().all(|&hit| hit == 30), "{after_death:?}");
}

#[test]
fn lightning_storm_chains_slows_and_respects_bkb_and_linkens() {
    let mut f = leshrac_arena(350);
    set_leshrac_skills(&mut f, 15, 0, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // L15R: +80 Lightning Storm damage.
    grant_talent(&mut f.world, f.hero, 3);
    f.world.refresh_stats();

    let creep_pos = Vec2 {
        x: f.pos(f.foe).x + Fixed::from_int(200),
        y: f.pos(f.foe).y,
    };
    let creep = spawn_creep(&mut f.world, Team::Dire, creep_pos);

    let e_slot = slot_of(&f.world, f.hero, AbilityId::LIGHTNING_STORM);
    let events = f.cast_events((0, e_slot, Target::Unit(wire_id(f.foe))), 25);

    // Rank-four Lightning Storm 240 + 80 talent through 27% resistance.
    assert_eq!(hits_on(&events, f.foe).collect::<Vec<_>>(), [234]);
    assert!(
        f.has_effect(f.foe, EffectId::LESHRAC_LIGHTNING_STORM_SLOW),
        "Primary target must receive Lightning Storm slow"
    );
    // movespeed_slow 75 of Pudge's 280 is 70, under the 100 movement speed floor (Liquipedia);
    // slow_duration level 4 = 1.2s still running.
    assert_eq!(stats_of(&f.world, f.foe).move_speed, Fixed::from_int(100));
    assert_eq!(
        hits_on(&events, creep).collect::<Vec<_>>(),
        [320],
        "Lightning Storm must jump to nearby enemy creep"
    );

    // Linken's Sphere blocks primary cast.
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    f.world.inventory.get_mut(f.foe).expect("inv").slots[0] = Some(ItemStack::granted(
        ItemId::LINKENS_SPHERE,
        bota_proto::SlotId(1),
        f.world.tick,
        0,
    ));
    f.world.refresh_stats();
    let hp_linkens = f.hp(f.foe);
    f.cast(0, e_slot, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert_eq!(
        f.hp(f.foe),
        hp_linkens,
        "Linken's Sphere must block Lightning Storm primary cast"
    );
}

#[test]
fn nihilism_scepter_742_disarms_enemies_dispels_continuously_no_linger_and_works_during_bkb() {
    let mut f = leshrac_arena(250);
    set_leshrac_skills(&mut f, 12, 1, 1, 1, 1);
    grant_scepter(&mut f.world, f.hero);
    // Give Leshrac BKB + a basic-dispellable debuff, and give enemy a basic-dispellable buff.
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::STUNNED,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::DEBUFF_IMMUNE.and(bota_core::ModFlags::UNDISPELLABLE),
            },
            None,
            None,
            Some(200),
        ),
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::LESHRAC_LIGHTNING_STORM_SLOW,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -30,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(120),
        ),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::WARCRY,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: 20,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(120),
        ),
    );
    f.world.refresh_stats();

    let d_slot = slot_of(&f.world, f.hero, AbilityId::GREATER_LIGHTNING_STORM);
    f.cast(0, d_slot, Target::None);
    f.step(2);

    assert!(
        f.has_effect(f.hero, EffectId::LESHRAC_NIHILISM),
        "Nihilism must be castable while Debuff Immune"
    );
    assert!(
        !f.has_effect(f.hero, EffectId::LESHRAC_LIGHTNING_STORM_SLOW),
        "Nihilism must Basic-Dispel Leshrac's debuffs"
    );
    assert!(
        !f.has_effect(f.foe, EffectId::WARCRY),
        "Nihilism must Basic-Dispel nearby enemy buffs"
    );
    assert!(
        f.has_effect(f.foe, EffectId::LESHRAC_NIHILISM_DEBUFF) && f.world.disarmed(f.foe),
        "Nihilism must Disarm nearby non-BKB enemy"
    );
    assert!(
        !stats_of(&f.world, f.foe).ethereal,
        "Dota 7.42 Nihilism must NOT apply Ethereal"
    );

    // Move enemy outside radius -> disarm is stripped immediately with zero linger!
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos.x += Fixed::from_int(1500);
    }
    f.step(1);
    assert!(
        !f.has_effect(f.foe, EffectId::LESHRAC_NIHILISM_DEBUFF) && !f.world.disarmed(f.foe),
        "Nihilism disarm must have zero linger duration on leaving radius"
    );
}

#[test]
fn pulse_nova_toggle_drain_auto_off_bkb_and_talents() {
    let mut f = leshrac_arena(250);
    set_leshrac_skills(&mut f, 25, 0, 0, 4, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // L15L (+10% damage resistance), L20L (+30 Pulse Nova dmg), L25L (Pulse Nova Lightning Storm).
    grant_talent(&mut f.world, f.hero, 2);
    grant_talent(&mut f.world, f.hero, 4);
    grant_talent(&mut f.world, f.hero, 6);
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::PULSE_NOVA);
    // Rank-three Pulse Nova 180 + 30 talent through 27% resistance.
    assert_eq!(f.cast_hits((0, r_slot, Target::None), 2, f.foe), [154]);

    assert!(
        f.has_effect(f.hero, EffectId::LESHRAC_PULSE_NOVA),
        "Pulse Nova toggle buff must be active"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).damage_taken_bp,
        9000,
        "L15L talent must grant 10% incoming damage resistance while Pulse Nova is active"
    );

    // Wait 2.1s (63 ticks) for L25L periodic Lightning Storm strike.
    f.step(65);
    assert!(
        f.has_effect(f.foe, EffectId::LESHRAC_LIGHTNING_STORM_SLOW),
        "L25L talent must trigger Lightning Storm slow during Pulse Nova"
    );

    // Toggling Pulse Nova OFF incurs the 1.0s (30 ticks) cooldown and costs 0 mana.
    f.step(35);
    let mana_before_off = f.world.mana.get(f.hero).expect("m").mana.to_int();
    f.cast(0, r_slot, Target::None);
    f.step(1);
    assert!(
        !f.has_effect(f.hero, EffectId::LESHRAC_PULSE_NOVA),
        "Toggling Pulse Nova OFF must remove the aura"
    );
    assert!(
        f.world.mana.get(f.hero).expect("m").mana.to_int() >= mana_before_off,
        "Toggling Pulse Nova OFF must cost 0 mana"
    );
    let off_cd = f.world.abilities.get(f.hero).expect("b").slots[usize::from(r_slot)].cooldown;
    assert_eq!(
        off_cd, 29,
        "Toggling Pulse Nova OFF must trigger the 1.0s (30 tick) cooldown, one tick elapsed"
    );

    // Toggle back ON after cooldown, then drain mana to 0 -> Pulse Nova auto-toggles off.
    f.step(35);
    f.cast(0, r_slot, Target::None);
    f.step(2);
    if let Some(m) = f.world.mana.get_mut(f.hero) {
        m.mana = Fixed::ZERO;
    }
    f.step(35);
    assert!(
        !f.has_effect(f.hero, EffectId::LESHRAC_PULSE_NOVA),
        "Pulse Nova must auto-toggle off when out of mana"
    );
    assert!(
        f.world.leshrac.pulse_novas.is_empty(),
        "Pulse Nova runtime state must clean up on auto-off"
    );
}

#[test]
fn leshrac_teardown_cleans_all_state() {
    let mut f = leshrac_arena(250);
    set_leshrac_skills(&mut f, 18, 4, 4, 4, 3);
    grant_shard(&mut f.world, f.hero);
    let q_slot = slot_of(&f.world, f.hero, AbilityId::SPLIT_EARTH);
    let w_slot = slot_of(&f.world, f.hero, AbilityId::DIABOLIC_EDICT);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::PULSE_NOVA);
    f.cast(0, q_slot, Target::Pos(f.pos(f.foe)));
    f.step(25);
    f.cast(0, w_slot, Target::None);
    f.step(20);
    f.cast(0, r_slot, Target::None);
    f.step(2);

    assert!(!f.world.leshrac.is_empty());
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Reset);
    assert!(
        f.world.leshrac.is_empty(),
        "ResetHero must clear all Leshrac runtime state"
    );
}

#[test]
fn nihilism_aura_does_not_dispel_buffs_through_bkb() {
    let mut f = leshrac_arena(200);
    set_leshrac_skills(&mut f, 18, 4, 4, 4, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(180)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::HASTENED,
                stackable: false,
                delta: bota_core::StatDelta {
                    move_speed_pct: 25,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(180),
        ),
    );
    f.world.refresh_stats();
    let nihilism = slot_of(&f.world, f.hero, AbilityId::GREATER_LIGHTNING_STORM);
    f.cast(0, nihilism, Target::None);
    f.step(5);
    assert!(
        f.has_effect(f.foe, EffectId::HASTENED),
        "Leshrac Nihilism aura must not dispel buffs on a Debuff-Immune enemy"
    );
}

/// Raises Pulse Nova's rank in place, the way a skill point does, without refilling pools.
fn raise_pulse_nova(f: &mut HeroTestFixture, rank: u8) {
    let slot = usize::from(slot_of(&f.world, f.hero, AbilityId::PULSE_NOVA));
    f.world.abilities.get_mut(f.hero).expect("book").slots[slot].level = rank;
    f.world.refresh_stats();
}

/// What one second of Pulse Nova pulses drain from Leshrac and deal to the foe, toggled on at
/// rank one and raised to rank two while it stays on (`raise_while_on`), or toggled at rank two.
fn pulse_nova_second(raise_while_on: bool) -> (Fixed, Fixed) {
    let mut f = leshrac_arena(250);
    set_leshrac_skills(&mut f, 6, 0, 0, 0, if raise_while_on { 1 } else { 2 });
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    let r_slot = slot_of(&f.world, f.hero, AbilityId::PULSE_NOVA);
    f.cast(0, r_slot, Target::None);
    f.step(5);
    if raise_while_on {
        raise_pulse_nova(&mut f, 2);
    }
    let (mana, hp) = (f.world.mana.get(f.hero).expect("m").mana, f.hp(f.foe));
    f.step(30);
    (
        mana - f.world.mana.get(f.hero).expect("m").mana,
        hp - f.hp(f.foe),
    )
}

/// Pulse Nova reads its rank on every pulse: one raised while it is on drains and strikes like
/// one toggled on at the new rank.
#[test]
fn pulse_nova_raised_while_on_pulses_at_its_new_rank() {
    assert_eq!(pulse_nova_second(true), pulse_nova_second(false));
}

/// The L15 damage resistance talent learned while Pulse Nova is on reaches it by the next
/// pulse, as it would have at the toggle.
#[test]
fn pulse_nova_resistance_follows_a_talent_learned_while_on() {
    let mut f = leshrac_arena(2000);
    set_leshrac_skills(&mut f, 25, 0, 0, 0, 3);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::PULSE_NOVA);
    f.cast(0, r_slot, Target::None);
    f.step(2);
    let untalented = stats_of(&f.world, f.hero).damage_taken_bp;
    grant_talent(&mut f.world, f.hero, 2);
    f.step(31);
    assert_eq!(untalented, 10_000);
    assert_eq!(
        stats_of(&f.world, f.hero).damage_taken_bp,
        9000,
        "the talent's extra 10% resistance applies while Pulse Nova stays on"
    );
}
