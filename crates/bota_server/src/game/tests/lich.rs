//! Lich (`npc_dota_hero_lich`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, Cheat, DamageKind, EffectId, Fixed, HeroId, Inflictor,
    Order, RejectReason, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, push_attack_hit, spawn_creep,
    stats_of,
};
use crate::game::{Entity, Hit, Modifier, World, wire_id};
use bota_core::heroes::lich::data::LICH_CHAIN_FROST_V;

fn lich_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::LICH, enemy_offset)
}

fn set_lich_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::FROST_BLAST => q,
                    AbilityId::FROST_SHIELD => w,
                    AbilityId::SINISTER_GAZE => e,
                    AbilityId::CHAIN_FROST => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn find_spire(world: &World) -> Option<Entity> {
    world.entities.iter().find(|&e| {
        world.alive(e)
            && world.modifiers.get(e).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::LICH_ICE_SPIRE)
            })
    })
}

#[test]
fn lich_base_stats_and_sacrifice_denies_without_a_passive() {
    let mut f = lich_arena(400);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(20));
    assert_eq!(st.attributes.agility, Fixed::from_int(17));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(28));
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.attack_range, Fixed::from_int(550));
    // L1 HP: 200 + 20 * 20 = 600; L1 MP: 75 + 28 * 12 = 411.
    assert_eq!(st.max_hp, Fixed::from_int(600));
    assert_eq!(st.max_mana, Fixed::from_int(411));

    // 1. Build 6997's Sacrifice is active only: the 7.36 passive's mana for deaths nearby is gone.
    f.world.mana.get_mut(f.hero).expect("mana").mana = Fixed::from_int(100);
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(300, 0));
    f.world.kill_by_hp_removal(f.hero, c1);
    f.world.kill_by_hp_removal(f.hero, f.foe);
    assert_eq!(f.world.mana.get(f.hero).expect("mana").mana.to_int(), 100);

    // 2. Death Charge innate active (slot 4, granted at L1): sacrifices an allied basic creep via Order::Cast.
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[4].id,
        AbilityId::DEATH_CHARGE
    );
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[4].level,
        1
    );
    // Sacrifice begins with no charges (the restore below shows one coming back each 120 s).
    f.step(1);
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::DEATH_CHARGE),
        Some(0)
    );
    // A refresh fills it.
    f.world.refresh_cooldowns(f.hero, false);
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::DEATH_CHARGE),
        Some(3)
    );

    // Rejects enemy creep target (friendly non-hero creep only).
    let enemy_creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(200, 100));
    let death_charge = super::hero_harness::button_of_book_slot(&f.world, 0, 4);
    assert_eq!(
        f.world.validate_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: death_charge,
                target: Target::Unit(wire_id(enemy_creep)),
            },
        ),
        Err(RejectReason::WrongTargetKind),
        "Death Charge must reject enemy targets"
    );
    f.world.despawn(enemy_creep);

    // Spend all 3 charges via Order::Cast on allied creeps and verify automatic charge restoration!
    for i in 0..3 {
        f.world.mana.get_mut(f.hero).expect("mana").mana = Fixed::from_int(50);
        let ally_creep = spawn_creep(&mut f.world, Team::Radiant, f.mid + Vec2::from_ints(200, 0));
        let creep_hp = f.hp(ally_creep).to_int();
        f.cast(0, 4, Target::Unit(wire_id(ally_creep)));
        f.step(15);
        assert!(!f.world.alive(ally_creep), "the sacrificed creep dies");
        assert_eq!(
            f.world.seats[0].denies,
            i + 1,
            "a sacrificed creep counts as Lich's deny"
        );
        let mp_sac = f.world.mana.get(f.hero).expect("mana").mana.to_int();
        assert!(
            mp_sac >= 50 + creep_hp * 45 / 100,
            "Death Charge active must restore 45% of sacrificed creep's current HP as mana"
        );
        let slot = f.world.abilities.get(f.hero).expect("book").slots[4];
        let def = bota_core::ability_def(slot.id).expect("Death Charge def");
        let wait = f.world.cast_wait(f.hero, slot, def);
        let (charges_left, recharge_left) = f.world.project_ability_charges(f.hero, &slot);
        if i < 2 {
            assert_eq!(
                wait, 0,
                "Death Charge must stay off cooldown while charges remain"
            );
            assert_eq!(charges_left, 2 - i as u8);
        } else {
            assert!(
                wait > 0 && recharge_left > 0,
                "spending 3rd Death Charge must put slot on restore cooldown"
            );
            assert_eq!(charges_left, 0);
        }
    }
    // Step 120s (3600 ticks) so unified ability charge clocks restore 1 charge and clear lockout.
    f.step(3600);
    let slot = f.world.abilities.get(f.hero).expect("book").slots[4];
    let def = bota_core::ability_def(slot.id).expect("Death Charge def");
    assert_eq!(
        f.world.cast_wait(f.hero, slot, def),
        0,
        "Death Charge must automatically restore a charge after 120s"
    );
    assert_eq!(
        f.world.remaining_charges(f.hero, AbilityId::DEATH_CHARGE),
        Some(1)
    );
}

#[test]
fn frost_blast_primary_and_aoe_damage_slow_and_l10_l15_talents() {
    let mut f = lich_arena(400);
    set_lich_skills(&mut f, 15, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    let foe_pos = f.pos(f.foe);
    // Place creep 280u from primary target (outside base 200 radius, inside 200+125=325 L10 radius).
    let outer_creep = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(0, 280));
    f.world.refresh_stats();

    let foe_hp0 = f.hp(f.foe);
    let creep_hp0 = f.hp(outer_creep);
    let foe_ms0 = stats_of(&f.world, f.foe).move_speed;

    // 1. Base L4 Frost Blast: primary takes 160 + 200 = 360 Magical damage; outer_creep at 280u is untouched.
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert!(
        f.hp(f.foe) < foe_hp0 - Fixed::from_int(240),
        "primary target must take both primary and AoE Frost Blast damage"
    );
    assert_eq!(f.hp(outer_creep), creep_hp0);
    assert!(f.has_effect(f.foe, EffectId::LICH_FROSTNOVA_SLOW));
    // Frost Blast `slow_movement_speed` -25.
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        foe_ms0.mul_ratio(75, 100)
    );

    // 2. Grant L10 Left (`special_bonus_unique_lich_6`: +125 radius & AoE damage) and L15 Left (`-3.5s` cd).
    grant_talent_slot(&mut f.world, f.hero, 0);
    grant_talent_slot(&mut f.world, f.hero, 2);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::FROST_BLAST, 4),
        105
    ); // 7.0s - 3.5s = 3.5s = 105 ticks

    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    f.world.fill_pools(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert!(
        f.hp(outer_creep) < creep_hp0 - Fixed::from_int(300),
        "L10 +125 radius & AoE damage talent must hit outer creep at 280u for 325 AoE damage"
    );

    // 3. Debuff-Immune (BKB) enemy in Frost Blast AoE still takes reduced Magical damage while slow is suppressed.
    f.world.put_modifier(
        outer_creep,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.fill_pools(outer_creep);
    let bkb_creep_hp0 = f.hp(outer_creep);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert!(
        f.hp(outer_creep) < bkb_creep_hp0,
        "Debuff-Immune enemy in Frost Blast AoE must still take reduced Magical damage"
    );
}

#[test]
fn frost_shield_attack_reduction_pulses_and_l10_l20_l25_talents() {
    let mut f = lich_arena(300);
    set_lich_skills(&mut f, 25, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.refresh_stats();

    // Measure unshielded physical attack damage vs spell damage on Lich.
    let hp0 = f.hp(f.hero);
    push_attack_hit(&mut f.world, f.foe, f.hero, 200);
    f.step(1);
    let unshielded_atk_loss = (hp0 - f.hp(f.hero)).to_int();
    f.world.fill_pools(f.hero);

    // Grant L10 Right (+10% reduction -> 70%), L20 Right (2 charges), L25 Right (+50 HP regen).
    grant_talent_slot(&mut f.world, f.hero, 1);
    grant_talent_slot(&mut f.world, f.hero, 5);
    grant_talent_slot(&mut f.world, f.hero, 7);
    let regen_before = stats_of(&f.world, f.hero).hp_regen;

    // Frost Shield (slot 1) must reject enemy targets.
    assert_eq!(
        f.world.validate_order(
            SlotId(0),
            None,
            &Order::Cast {
                slot: AbilitySlot(1),
                target: Target::Unit(wire_id(f.foe)),
            },
        ),
        Err(RejectReason::WrongTargetKind),
        "Frost Shield must reject enemy unit targets"
    );

    // Cast Frost Shield (slot 1) on self.
    f.cast(0, 1, Target::Unit(wire_id(f.hero)));
    f.step(8);
    assert!(f.has_effect(f.hero, EffectId::LICH_FROST_SHIELD));
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[1].cooldown,
        0,
        "L20 2-charge Frost Shield must leave 0 cooldown after 1st cast"
    );
    assert!(
        stats_of(&f.world, f.hero).hp_regen > regen_before + Fixed::from_int(1),
        "L25 +50 HP regen talent must increase Frost Shield bearer's HP regen"
    );

    // Attack damage is reduced by 70% (60% base + 10% L10 talent), while spell Pure damage is not reduced.
    f.world.fill_pools(f.hero);
    let hp_shield = f.hp(f.hero);
    push_attack_hit(&mut f.world, f.foe, f.hero, 200);
    f.step(1);
    let shielded_atk_loss = (hp_shield - f.hp(f.hero)).to_int();
    assert!(
        shielded_atk_loss <= unshielded_atk_loss * 35 / 100,
        "Frost Shield with L10 talent must reduce attack damage by ~70% ({shielded_atk_loss} vs {unshielded_atk_loss})"
    );

    f.world.fill_pools(f.hero);
    let hp_spell = f.hp(f.hero);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        Some(Inflictor::Ability(AbilityId::ARC_LIGHTNING)),
        f.hero,
        200,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    f.step(1);
    assert!(
        (hp_spell - f.hp(f.hero)).to_int() >= 195,
        "Frost Shield must NOT reduce incoming spell damage"
    );

    // Step 30 ticks (1.0s) so Frost Shield's periodic pulse damages and slows nearby foe.
    let foe_hp_before_pulse = f.hp(f.foe);
    f.step(30);
    assert!(
        f.hp(f.foe) < foe_hp_before_pulse,
        "Frost Shield must pulse AoE damage every 1.0s"
    );
    assert!(f.has_effect(f.foe, EffectId::LICH_FROST_SHIELD_SLOW));
}

/// Dota's server (`wsb_per2`): Frost Shield first pulses the third tick after it takes hold and
/// then every 30 ticks, not after the first second.
#[test]
fn frost_shield_pulses_on_the_third_tick_after_it_takes_hold_then_every_30_ticks() {
    let mut f = lich_arena(300);
    set_lich_skills(&mut f, 25, 0, 4, 0, 0);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(2000)),
        );
    }
    f.world.refresh_stats();
    let shield = Some(Inflictor::Ability(AbilityId::FROST_SHIELD));
    let (mut held_at, mut pulses) = (None, Vec::new());
    for tick in 0..100u32 {
        f.world.fill_pools(f.foe);
        let cast = [crate::game::Command {
            slot: SlotId(0),
            unit: None,
            order: Order::Cast {
                slot: AbilitySlot(1),
                target: Target::Unit(wire_id(f.hero)),
            },
            queue: false,
            seq: 0,
        }];
        for event in f.world.advance_trusted(if tick == 0 { &cast } else { &[] }) {
            if let bota_proto::EventKind::Damaged {
                amount,
                target,
                inflictor,
                ..
            } = event.kind()
                && target == wire_id(f.foe)
                && inflictor == shield
            {
                pulses.push((tick, amount));
            }
        }
        if held_at.is_none() && f.has_effect(f.hero, EffectId::LICH_FROST_SHIELD) {
            held_at = Some(tick);
        }
    }
    let held_at = held_at.expect("the shield took hold");
    let beats: Vec<u32> = pulses.iter().map(|(tick, _)| tick - held_at).collect();
    assert_eq!(beats, [3, 33, 63, 93]);
}

#[test]
fn sinister_gaze_pull_mana_drain_l15_talent_and_scepter_aoe_cast_while_channeling() {
    let mut f = lich_arena(400);
    set_lich_skills(&mut f, 15, 4, 4, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.refresh_stats();

    // 1. Grant L15 Right (`special_bonus_unique_lich_2`: +0.3s Sinister Gaze duration -> 2.3s = 69 ticks).
    grant_talent_slot(&mut f.world, f.hero, 3);
    assert_eq!(
        f.world
            .ability_duration(f.hero, AbilityId::SINISTER_GAZE, 4),
        69
    );

    let foe_x0 = f.pos(f.foe).x;
    let foe_mp0 = f.world.mana.get(f.foe).expect("mana").mana;
    f.world.mana.get_mut(f.hero).expect("mana").mana = Fixed::from_int(100);

    // Cast Sinister Gaze (slot 2) on foe.
    f.cast(0, 2, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(f.has_effect(f.foe, EffectId::LICH_SINISTER_GAZE));
    assert!(f.world.held(f.foe), "Sinister Gaze victim must be disabled");
    assert!(
        f.pos(f.foe).x < foe_x0 - Fixed::from_int(50),
        "Sinister Gaze must pull target toward Lich"
    );
    assert!(
        f.world.mana.get(f.foe).expect("mana").mana < foe_mp0,
        "Sinister Gaze must drain victim's current mana"
    );

    // 1b. Non-Scepter Sinister Gaze does NOT pull or mana-drain a Debuff-Immune (BKB) enemy,
    // and Linken's-blocked non-Scepter Sinister Gaze does NOT enter an empty channel.
    f.step(50);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.fill_pools(f.foe);
    f.world.fill_pools(f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[2].cooldown = 0;
    }
    let bkb_x0 = f.pos(f.foe).x;
    let bkb_mp0 = f.world.mana.get(f.foe).expect("mana").mana;
    f.cast(0, 2, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert_eq!(
        f.pos(f.foe).x,
        bkb_x0,
        "non-Scepter Sinister Gaze must not pull a Debuff-Immune target"
    );
    assert_eq!(
        f.world.mana.get(f.foe).expect("mana").mana,
        bkb_mp0,
        "non-Scepter Sinister Gaze must not drain mana from a Debuff-Immune target"
    );
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |m| {
            m.kind == ModifierKind::SpellImmunity
        });
    f.step(60);

    give_spell_block(&mut f.world, f.foe);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[2].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    f.cast(0, 2, Target::Unit(wire_id(f.foe)));
    assert!(
        !f.world.is_channelling(f.hero),
        "Linken's-blocked non-Scepter Sinister Gaze must not enter ActionPhase::During"
    );

    // 2. Scepter upgrades Sinister Gaze to 400 AoE point target and allows casting other spells while channeling.
    f.step(50);
    grant_scepter(&mut f.world, f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[2].cooldown = 0;
        book.slots[0].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    let aim_pt = f.pos(f.foe);
    let c1 = spawn_creep(&mut f.world, Team::Dire, aim_pt + Vec2::from_ints(0, 150));

    f.cast(0, 2, Target::Pos(aim_pt));
    f.step(5);
    assert!(
        f.has_effect(f.foe, EffectId::LICH_SINISTER_GAZE)
            && f.has_effect(c1, EffectId::LICH_SINISTER_GAZE),
        "Scepter Sinister Gaze point-cast must hypnotize all enemies in 400 AoE"
    );
    assert!(f.world.is_channelling_scepter_gaze(f.hero));

    // Cast Frost Blast (slot 0) on foe WHILE channeling Scepter Sinister Gaze!
    let foe_hp_before_q = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(2);
    assert!(
        f.hp(f.foe) < foe_hp_before_q - Fixed::from_int(200),
        "Frost Blast must fire immediately during Scepter Sinister Gaze"
    );
    assert!(
        f.world.is_channelling_scepter_gaze(f.hero),
        "casting Frost Blast during Scepter Sinister Gaze must NOT interrupt the channel"
    );
}

#[test]
fn shard_ice_spire_and_chain_frost_bounces_unlimited_and_on_death_talents() {
    let mut f = lich_arena(350);
    set_lich_skills(&mut f, 25, 0, 4, 0, 3);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(1000)),
    );
    grant_shard(&mut f.world, f.hero);

    // 1. Cast Shard Ice Spire (slot 3) near foe: applies `-25%` slow aura and can be targeted by Frost Shield & Chain Frost.
    let spire_pos = f.pos(f.foe) + Vec2::from_ints(0, 200);
    f.cast(0, 3, Target::Pos(spire_pos));
    f.step(12);
    let spire = find_spire(&f.world).expect("Ice Spire spawned");
    f.step(3);
    assert!(
        f.has_effect(f.foe, EffectId::LICH_ICE_SPIRE_DEBUFF),
        "Ice Spire must apply slow aura to nearby enemies"
    );

    // Frost Shield can heal the pip that Chain Frost spends when it bounces off the spire.
    f.cast(0, 1, Target::Unit(wire_id(spire)));
    f.step(10);
    assert!(f.has_effect(spire, EffectId::LICH_FROST_SHIELD));

    let full = f.hp(spire);
    let pip = Fixed::from_int(bota_core::QUARTERS_A_PIP);
    f.world.change_pips(
        spire,
        -bota_core::QUARTERS_A_PIP,
        f.hero,
        Inflictor::Ability(AbilityId::CHAIN_FROST),
    );
    assert_eq!(f.hp(spire), full - pip);
    f.world.pulse_frost_shield(spire, Some(f.hero), 0);
    assert_eq!(f.hp(spire), full);

    let foe_hp0 = f.hp(f.foe);
    f.cast(0, 5, Target::Unit(wire_id(spire)));
    f.step(60);
    assert!(
        f.hp(f.foe) < foe_hp0 - Fixed::from_int(400),
        "Chain Frost cast on Ice Spire must bounce to nearby enemy hero and back"
    );
    assert!(f.has_effect(f.foe, EffectId::LICH_CHAINFROST_SLOW));

    // Verify ResetHero cleans up active Chain Frost tracking projectiles AND active Ice Spire summon,
    // while keeping innate Death Charge (slot 4) at level 1.
    assert!(
        f.world
            .entities
            .iter()
            .any(|e| f.world.tracking.contains(e)),
        "Chain Frost orb must still be bouncing before ResetHero"
    );
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(
        !f.world
            .entities
            .iter()
            .any(|e| f.world.tracking.contains(e)),
        "ResetHero must clean up in-flight Chain Frost tracking projectiles"
    );
    assert!(
        find_spire(&f.world).is_none(),
        "ResetHero must despawn Lich's Ice Spire summon"
    );
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[4].level,
        1,
        "Death Charge innate must start at level 1 after ResetHero"
    );
    if let Some(t) = f.world.transform.get_mut(f.hero) {
        t.pos = f.mid;
    }
    set_lich_skills(&mut f, 25, 0, 4, 0, 3);

    // 2. L25 Left (`special_bonus_unique_lich_5`: unlimited bounces) & L20 Left (`special_bonus_unique_lich_7`: Chain Frost on death).
    grant_talent_slot(&mut f.world, f.hero, 4);
    grant_talent_slot(&mut f.world, f.hero, 6);
    assert_eq!(
        f.world
            .lv_int(f.hero, &LICH_CHAIN_FROST_V.has_unlimited_jumps, 2),
        1
    );

    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Replaced, |m| {
            m.kind.effect_id() == EffectId::LICH_CHAINFROST_SLOW
        });
    f.world.fill_pools(f.foe);
    let foe_hp_death = f.hp(f.foe);

    // Kill Lich with `f.foe` as killer: L20 talent must fire Chain Frost at `f.foe` on death!
    f.world.kill_by_hp_removal(f.foe, f.hero);
    f.step(20);
    assert!(
        f.hp(f.foe) < foe_hp_death - Fixed::from_int(250)
            && f.has_effect(f.foe, EffectId::LICH_CHAINFROST_SLOW),
        "L20 talent must fire Chain Frost on Lich death and damage/slow the killer"
    );

    // 3. Linken's Sphere absorbs primary Chain Frost impact and prevents bouncing.
    f.world.fill_pools(f.foe);
    give_spell_block(&mut f.world, f.foe);
    let foe_hp_linkens = f.hp(f.foe);
    f.world.launch_chain_frost(f.hero, 2, f.foe, true);
    f.step(20);
    assert_eq!(
        f.hp(f.foe),
        foe_hp_linkens,
        "Spell Block must absorb primary Chain Frost impact"
    );
}

/// Build 6997 applies the same attack slow to primary and secondary targets.
#[test]
fn frost_blast_attack_slow_hits_primary_and_secondary_targets() {
    let mut f = lich_arena(400);
    set_lich_skills(&mut f, 15, 4, 0, 0, 0);
    let foe_pos = f.pos(f.foe);
    let near_creep = spawn_creep(&mut f.world, Team::Dire, foe_pos + Vec2::from_ints(0, 100));
    f.world.refresh_stats();
    let (foe_as, creep_as, creep_ms) = (
        stats_of(&f.world, f.foe).attack_speed,
        stats_of(&f.world, near_creep).attack_speed,
        stats_of(&f.world, near_creep).move_speed,
    );

    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(12);

    assert!(f.has_effect(near_creep, EffectId::LICH_FROSTNOVA_SLOW));
    assert!(
        stats_of(&f.world, near_creep).move_speed < creep_ms,
        "the burst slows the creep's movement"
    );
    assert_eq!(
        stats_of(&f.world, near_creep).attack_speed,
        creep_as - Fixed::from_int(60),
        "a secondary target also loses rank four's 60 attack speed"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).attack_speed,
        foe_as - Fixed::from_int(60),
        "the primary target loses rank four's 60 attack speed"
    );
}

#[test]
fn sacrifice_gains_its_first_charge_120_seconds_after_lich_holds_it() {
    let mut f = lich_arena(4000);
    f.step(1);
    let charges = |f: &HeroTestFixture| f.world.remaining_charges(f.hero, AbilityId::DEATH_CHARGE);
    assert_eq!(charges(&f), Some(0));
    f.step(120 * rules::TICKS_PER_SECOND - 1);
    assert_eq!(charges(&f), Some(0));
    f.step(1);
    assert_eq!(charges(&f), Some(1));
}

#[test]
fn chain_frost_linger_respects_fow_stays_anchored_after_death_and_cleans_up() {
    // 1. FoW: lingering Chain Frost must not bounce to an invisible enemy and must expire cleanly.
    let mut f = lich_arena(350);
    f.world.all_vision = false;
    set_lich_skills(&mut f, 18, 0, 0, 0, 3);
    let hidden = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 0));
    f.world.put_modifier(
        hidden,
        Modifier::new(
            ModifierKind::ItemInvis {
                effect: EffectId::SHADOW_BLADE_INVIS,
                fade_left: 0,
                move_pct: 0,
                backstab_damage: 0,
                break_ticks: 0,
                magic_barrier_left: 0,
                phased: false,
            },
            Some(hidden),
            Some(Inflictor::Item(bota_proto::ItemId::SHADOW_BLADE)),
            Some(300),
        ),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    let hidden_hp = f.hp(hidden);
    f.cast(0, 5, Target::Unit(wire_id(f.foe)));
    f.step(40);
    assert!(
        !f.world.owned_effects.records.chain_frost_lingers.is_empty(),
        "setup: Chain Frost is lingering on the only visible target"
    );
    assert_eq!(
        f.hp(hidden),
        hidden_hp,
        "lingering Chain Frost must not bounce to an invisible enemy"
    );
    // After the 2s linger window expires, the record must be cleaned up.
    f.step(70);
    assert!(
        f.world.owned_effects.records.chain_frost_lingers.is_empty(),
        "expired Chain Frost linger must be cleaned up"
    );

    // 2. If the lingered target dies and respawns far away (e.g. buyback), the linger must stay
    // anchored at the death spot and bounce to a new enemy near the death spot.
    let mut g = lich_arena(350);
    set_lich_skills(&mut g, 18, 0, 0, 0, 3);
    let death_spot = g.pos(g.foe);
    g.world.health.get_mut(g.foe).unwrap().hp = Fixed::from_int(10);
    g.cast(0, 5, Target::Unit(wire_id(g.foe)));
    g.step(25);
    assert!(!g.world.alive(g.foe), "setup: Chain Frost killed foe");
    assert_eq!(
        g.world.owned_effects.records.chain_frost_lingers.len(),
        1,
        "setup: Chain Frost lingers at the death spot"
    );
    // Simulate buyback/respawn far away while visible to Radiant (e.g. enemy TPs into vision in
    // another lane) while a second enemy approaches the original death spot.
    let far_pos = Vec2::from_ints(15_000, 15_000);
    g.world.respawn(1);
    g.world.transform.get_mut(g.foe).unwrap().pos = far_pos;
    g.world.add_fow_viewer(Team::Radiant, far_pos, 500, 120);
    let newcomer = g.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 0));
    g.world.transform.get_mut(newcomer).unwrap().pos = death_spot + Vec2::from_ints(150, 0);
    g.world.refresh_sight();
    assert!(
        g.world.shows(Team::Radiant, g.foe),
        "setup: respawned foe is visible elsewhere on the map"
    );
    g.step(30);
    assert!(
        g.has_effect(newcomer, EffectId::LICH_CHAINFROST_SLOW),
        "lingering Chain Frost must stay anchored at the death spot after target buyback and bounce to newcomer"
    );
}
