//! Juggernaut (`npc_dota_hero_juggernaut`) Dota 7.42a end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, Order,
    RejectReason, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Command, Entity, InstantAttackSpec, Modifier, World, wire_id};
use bota_core::heroes::juggernaut::data::{
    JUGGERNAUT_BLADE_DANCE_V as BLADE_DANCE_V, JUGGERNAUT_BLADEFORM_V as BLADEFORM_V,
    JUGGERNAUT_HEALING_WARD_V as HEALING_WARD_V, JUGGERNAUT_OMNI_SLASH_V as OMNI_SLASH_V,
};

fn jugg_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::JUGGERNAUT, enemy_offset)
}

fn set_jugg_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::BLADE_FURY => q,
                    AbilityId::HEALING_WARD => w,
                    AbilityId::BLADE_DANCE => e,
                    AbilityId::OMNISLASH => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn find_healing_ward(world: &World, jugg: Entity) -> Option<Entity> {
    world
        .timed_summons
        .iter()
        .find(|s| s.owner == jugg && s.ability == AbilityId::HEALING_WARD && world.alive(s.entity))
        .map(|s| s.entity)
}

#[test]
fn blade_fury_start_and_end_dispel_debuff_immunity_aoe_dot_scepter_attacks_and_l15_ms() {
    let mut f = jugg_arena(200);
    set_jugg_skills(&mut f, 15, 4, 0, 0, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    // Learn L15 left talent (slot 2: +45 Blade Fury Movement Speed).
    learn_slot(&mut f.world, f.hero, 2);
    let base_ms = stats_of(&f.world, f.hero).move_speed;
    let base_mr = stats_of(&f.world, f.hero).magic_resist_bp;
    let foe_hp_before = f.hp(f.foe);

    // Put a basic-dispellable slow on Juggernaut before casting Blade Fury.
    let slow = ModifierKind::StatMod {
        effect: EffectId::CRYSTAL_NOVA,
        stackable: false,
        delta: StatDelta {
            move_speed_pct: -40,
            ..StatDelta::ZERO
        },
        flags: ModFlags::NONE,
    };
    f.world
        .put_modifier(f.hero, Modifier::new(slow, Some(f.foe), None, Some(200)));
    f.world.refresh_stats();
    assert!(f.has_effect(f.hero, EffectId::CRYSTAL_NOVA));

    // Cast Q (Blade Fury L4: 175 DPS -> 35 dmg every 0.2s = 6 ticks for 5.0s = 150 ticks).
    f.cast(0, 0, Target::None);
    f.step(2);

    assert!(f.world.has_blade_fury(f.hero));
    assert!(
        f.world.disarmed(f.hero),
        "Blade Fury must disarm Juggernaut so he cannot perform normal attack swings"
    );
    assert!(
        !f.has_effect(f.hero, EffectId::CRYSTAL_NOVA),
        "Blade Fury must apply a Basic Dispel on cast"
    );
    let spinning = stats_of(&f.world, f.hero);
    assert!(
        spinning.spell_immune,
        "Blade Fury must grant Debuff Immunity"
    );
    // `immunity_resist` 80, stacked on the base resistance.
    assert_eq!(
        spinning.magic_resist_bp,
        10_000 - (10_000 - base_mr) * (100 - 80) / 100
    );
    assert_eq!(spinning.move_speed, base_ms + Fixed::from_int(45));

    // Attach a dormant basic-dispellable debuff while spinning and verify Blade Fury's end dispel
    // removes it when the 5.0s spin finishes.
    f.world
        .put_modifier(f.hero, Modifier::new(slow, Some(f.foe), None, Some(300)));
    f.step(150);
    assert!(!f.world.has_blade_fury(f.hero));
    assert!(!f.world.disarmed(f.hero));
    assert!(
        !f.has_effect(f.hero, EffectId::CRYSTAL_NOVA),
        "Blade Fury must apply a Basic Dispel when it ends"
    );
    let dealt = (foe_hp_before - f.hp(f.foe)).to_int();
    assert!(
        (550..=670).contains(&dealt),
        "expected ~575-620 net magical damage from L4 Blade Fury over 5.0s, got {dealt}"
    );

    // Without Scepter, Blade Fury disarms Juggernaut even against a Debuff-Immune (BKB) enemy:
    // normal attack swings cannot begin during Blade Fury.
    f.world.fill_pools(f.foe);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(400)),
    );
    f.world.refresh_stats();
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::None);
    f.step(2);
    f.world.set_target(f.hero, f.foe);
    for _ in 0..20 {
        f.step(1);
        assert!(
            !matches!(
                f.world.action.get(f.hero).unwrap().state,
                crate::game::ActionState::Attack { .. }
            ),
            "disarmed Juggernaut must never enter ActionState::Attack during Blade Fury"
        );
    }
    f.step(135);
    assert!(!f.world.has_blade_fury(f.hero));

    // Scepter upgrade: Blade Fury performs periodic instant attacks at 75% damage against nearby
    // visible enemies even while Juggernaut is disarmed by Blade Fury.
    f.world.fill_pools(f.foe);
    grant_scepter(&mut f.world, f.hero);
    let hp_before_scepter = f.hp(f.foe);
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::None);
    f.step(60); // 2.0s of Scepter Blade Fury -> multiple 75% physical attacks land on BKB foe
    let scepter_dealt = (hp_before_scepter - f.hp(f.foe)).to_int();
    // The foe, a melee hero, blocks 16 of about half of them before its armor.
    assert!(
        scepter_dealt >= 100,
        "Scepter Blade Fury must land physical attacks on BKB foe, dealt {scepter_dealt}"
    );
}

#[test]
fn healing_ward_percentage_regen_linger_hits_to_kill_shard_and_talents() {
    let mut f = jugg_arena(1200);
    set_jugg_skills(&mut f, 20, 0, 4, 0, 0);
    // Wound Juggernaut to 400 HP (out of ~1500+ max HP).
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(400);

    // Cast W (Healing Ward L4: 5.0% max HP/sec in 400 radius, 1 hero hit to kill).
    let ward_pos = f.mid + Vec2::from_ints(100, 0);
    f.cast(0, 1, Target::Pos(ward_pos));
    f.step(40); // 0.3s cast point (9 ticks) + 1.0s (30 ticks) for first heal beat

    let ward = find_healing_ward(&f.world, f.hero).expect("Healing Ward summoned");
    assert!(f.has_effect(f.hero, EffectId::HEALING_WARD_HEAL));
    assert!(
        f.hp(f.hero) > Fixed::from_int(460),
        "Healing Ward L4 must heal >= 5% max HP per second"
    );

    // Without Shard, 1 hero attack kills the Healing Ward.
    f.world
        .perform_instant_attack(InstantAttackSpec::with_procs(f.foe, ward));
    f.step(1);
    assert!(!f.world.alive(ward), "base Healing Ward dies in 1 hero hit");
    // Aura heal buff lingers for 2.5s (75 ticks) after the ward dies.
    assert!(f.has_effect(f.hero, EffectId::HEALING_WARD_HEAL));
    f.step(80);
    assert!(!f.has_effect(f.hero, EffectId::HEALING_WARD_HEAL));

    // With Shard (+1 hit to kill -> 2 hero hits, +1.5% max HP/sec -> 6.5%/s) and L10 right talent
    // (slot 1: -12s CD: 60s -> 48s = 1440 ticks).
    grant_shard(&mut f.world, f.hero);
    learn_slot(&mut f.world, f.hero, 1);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::HEALING_WARD, 4),
        1440
    );
    assert_eq!(
        f.world
            .lv(f.hero, &HEALING_WARD_V.healing_ward_heal_amount, 3)
            .0,
        6500 // 5.0% + 1.5% (Shard) = 6.5%
    );

    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;
    f.cast(0, 1, Target::Pos(ward_pos));
    f.step(12);
    let shard_ward = find_healing_ward(&f.world, f.hero).expect("Shard Healing Ward summoned");
    f.world
        .perform_instant_attack(InstantAttackSpec::with_procs(f.foe, shard_ward));
    f.step(1);
    assert!(
        f.world.alive(shard_ward),
        "Shard Healing Ward must survive 1 hero hit"
    );
    f.world
        .perform_instant_attack(InstantAttackSpec::with_procs(f.foe, shard_ward));
    f.step(1);
    assert!(
        !f.world.alive(shard_ward),
        "Shard Healing Ward must die on 2nd hero hit"
    );
}

#[test]
fn blade_dance_prd_crit_l20_mult_l25_lifesteal_and_break() {
    let mut f = jugg_arena(150);
    set_jugg_skills(&mut f, 25, 0, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    // Learn L20 right talent (slot 5: +15% Blade Dance Crit Damage -> 215%) and
    // L25 left talent (slot 6: +40% Blade Dance Lifesteal).
    learn_slot(&mut f.world, f.hero, 5);
    learn_slot(&mut f.world, f.hero, 6);
    assert_eq!(
        f.world
            .lv_int(f.hero, &BLADE_DANCE_V.blade_dance_crit_mult, 3),
        215
    );

    // Give foe level 30 HP pool and wound Juggernaut so we can observe crits and L25 crit lifesteal.
    f.set_level_and_skills(f.foe, 30, [0, 0, 0, 0]);
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(300);

    let mut crits = 0;
    for _ in 0..12 {
        let jugg_hp_before = f.hp(f.hero);
        let foe_hp_before = f.hp(f.foe);
        f.world
            .perform_instant_attack(InstantAttackSpec::with_procs(f.hero, f.foe));
        f.step(1);
        let dealt = (foe_hp_before - f.hp(f.foe)).to_int();
        if dealt >= 130 {
            crits += 1;
            assert!(
                f.hp(f.hero) > jugg_hp_before + Fixed::from_int(50),
                "L25 Blade Dance crit must heal Juggernaut for 40% of crit damage"
            );
        }
    }
    assert!(
        (2..=8).contains(&crits),
        "expected ~4 PRD crits in 12 swings at 35% chance, got {crits}"
    );

    // Break suspends Blade Dance completely (0 crits).
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(200)),
    );
    f.world.refresh_stats();
    for _ in 0..10 {
        let foe_hp_before = f.hp(f.foe);
        f.world
            .perform_instant_attack(InstantAttackSpec::with_procs(f.hero, f.foe));
        f.step(1);
        let dealt = (foe_hp_before - f.hp(f.foe)).to_int();
        assert!(
            dealt < 120,
            "Broken Juggernaut must not crit, dealt {dealt}"
        );
    }
}

#[test]
fn bladeform_innate_stack_gain_agi_and_ms_scaling_damage_linger_and_l10_talent() {
    let mut f = jugg_arena(1500);
    // 0. Freshly spawned Level 1 Juggernaut naturally has BLADEFORM at level 1, and retains it
    //    after Cheat::ResetHero.
    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::BLADEFORM),
        1,
        "freshly spawned L1 Juggernaut must have innate BLADEFORM at level 1"
    );
    f.world.cheats = true;
    f.world.cheat(
        bota_proto::SlotId(0),
        Some(f.hero),
        bota_proto::Cheat::ResetHero,
        &mut Vec::new(),
    );
    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::BLADEFORM),
        1,
        "ResetHero must keep innate BLADEFORM at level 1"
    );

    set_jugg_skills(&mut f, 10, 0, 0, 0, 0);
    let agi_0 = stats_of(&f.world, f.hero).attributes.agility;
    let ms_0 = stats_of(&f.world, f.hero).move_speed;

    // Every 2.0s (60 ticks) out of combat, Juggernaut gains 1 Bladeform stack (up to 12).
    f.step(120); // 2 stacks
    assert!(f.has_effect(f.hero, EffectId::BLADEFORM));
    let st_2 = stats_of(&f.world, f.hero);
    assert!(st_2.attributes.agility > agi_0);
    assert!(st_2.move_speed > ms_0);

    // While Broken, existing Bladeform Agility and MS bonuses stay intact, but no new stacks gain.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(65)),
    );
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.agility,
        st_2.attributes.agility,
        "Broken Juggernaut must keep existing Bladeform Agility bonus"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        st_2.move_speed,
        "Broken Juggernaut must keep existing Bladeform MS bonus"
    );
    f.step(60);
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.agility,
        st_2.attributes.agility,
        "Broken Juggernaut must not gain additional Bladeform stacks"
    );
    f.world
        .take_modifier(f.hero, ModifierKind::Broken, Some(f.foe));
    f.world.refresh_stats();

    // Taking damage resets BLADEFORM stacks immediately and carries their bonuses in
    // BLADEFORM_LINGER for 2.0s (60 ticks), without refreshing on subsequent hits.
    f.world
        .push_hit(Some(f.foe), f.hero, 50, DamageKind::Pure, None);
    f.step(1);
    assert!(f.has_effect(f.hero, EffectId::BLADEFORM_LINGER));
    assert!(
        !f.has_effect(f.hero, EffectId::BLADEFORM),
        "Bladeform stacks must reset immediately into linger on damage"
    );
    assert!(
        stats_of(&f.world, f.hero).attributes.agility > agi_0
            && stats_of(&f.world, f.hero).move_speed > ms_0,
        "Bladeform bonuses must remain during the 2.0s linger"
    );

    f.step(62);
    assert!(!f.has_effect(f.hero, EffectId::BLADEFORM_LINGER));
    assert!(
        !f.has_effect(f.hero, EffectId::BLADEFORM),
        "Bladeform bonuses must clear when the 2.0s linger expires"
    );
    assert_eq!(stats_of(&f.world, f.hero).attributes.agility, agi_0);

    // L10 left talent (slot 0: -1s Bladeform Stack Gain Time -> 1.0s = 30 ticks per stack).
    learn_slot(&mut f.world, f.hero, 0);
    assert_eq!(
        f.world.lv_ticks(f.hero, &BLADEFORM_V.stack_gain_time, 0),
        30
    );
}

#[test]
fn omnislash_invulnerability_dispel_jumps_early_end_linkens_and_l25_duration_talent() {
    let mut f = jugg_arena(250);
    set_jugg_skills(&mut f, 25, 0, 0, 4, 3);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    let foe_hp_before = f.hp(f.foe);

    // Cast R (Omnislash L3: 3.5s = 105 ticks, +35 bonus damage, +40 AS, 1.4x attack rate).
    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(12); // past 0.3s cast point; initial slash lands on cast

    assert!(f.world.has_omnislash(f.hero));
    assert!(stats_of(&f.world, f.hero).invulnerable);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "initial Omnislash strike must land on cast"
    );

    // Step through the 3.5s Omnislash duration: multiple jump-slashes land on `f.foe`.
    f.step(105);
    assert!(!f.world.has_omnislash(f.hero));
    let total_dealt = (foe_hp_before - f.hp(f.foe)).to_int();
    assert!(
        total_dealt >= 600,
        "expected >= 600 physical damage over 3.5s Omnislash, got {total_dealt}"
    );

    // Early termination when the only visible target in 425 radius dies — invisible enemies
    // without True Sight must not be jumped to by Omnislash.
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(150, 0));
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos = f.mid + Vec2::from_ints(200, 0);
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::RuneInvisibility, Some(f.foe), None, Some(200)),
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    let invis_foe_hp = f.hp(f.foe);
    f.world.health.get_mut(creep).unwrap().hp = Fixed::from_int(10);
    f.world.abilities.get_mut(f.hero).unwrap().slots[4].cooldown = 0;
    f.cast(0, 4, Target::Unit(wire_id(creep)));
    f.step(30);
    assert!(!f.world.alive(creep));
    assert_eq!(
        f.hp(f.foe),
        invis_foe_hp,
        "Omnislash must not jump to an invisible enemy without True Sight"
    );
    assert!(
        !f.world.has_omnislash(f.hero),
        "Omnislash must end early when no visible valid targets remain within 425 radius"
    );
    f.world
        .take_modifier(f.foe, ModifierKind::RuneInvisibility, Some(f.foe));

    // Linken's / SpellBlock blocks Omnislash on cast.
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.pos = f.mid + Vec2::from_ints(200, 0);
    }
    f.world.refresh_stats();
    f.world.refresh_sight();
    give_spell_block(&mut f.world, f.foe);
    f.world.abilities.get_mut(f.hero).unwrap().slots[4].cooldown = 0;
    f.cast(0, 4, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert!(!f.world.has_omnislash(f.hero));

    // L25 right talent (slot 7: +1.0s Omnislash Duration: 3.5s -> 4.5s = 135 ticks).
    learn_slot(&mut f.world, f.hero, 7);
    assert_eq!(f.world.lv_ticks(f.hero, &OMNI_SLASH_V.duration, 2), 135);
}

#[test]
fn bladeform_stops_at_twelve_stacks() {
    let mut f = jugg_arena(1500);
    f.step(13 * 60);
    let hold = f
        .world
        .modifiers
        .get(f.hero)
        .unwrap()
        .active()
        .find_map(|held| match held.kind {
            ModifierKind::Stacks {
                effect: EffectId::BLADEFORM,
                stacks,
                ..
            } => Some(stacks),
            _ => None,
        });
    assert_eq!(hold, Some(12));
}

#[test]
fn bladeform_linger_triggers_on_hostile_non_removal_damage_including_creeps() {
    let mut f = jugg_arena(1400);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (1200, 0));
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(1800, 0));
    for (source, removal, linger) in [
        (ally, false, false),
        (f.hero, false, false),
        (f.foe, true, false),
        (creep, false, true),
        (f.foe, false, true),
    ] {
        f.world
            .remove_modifiers_where(f.hero, crate::game::RemovalReason::Teardown, |h| {
                h.kind.effect_id() == EffectId::BLADEFORM_LINGER
            });
        let mut hit =
            crate::game::Hit::spell(Some(source), None, f.hero, 80, DamageKind::Pure, 10_000);
        hit.removal = removal;
        f.world.hits.push_back(hit);
        let hp = f.hp(f.hero);
        f.step(1);
        assert!(f.hp(f.hero) < hp);
        assert_eq!(f.has_effect(f.hero, EffectId::BLADEFORM_LINGER), linger);
    }
}

#[test]
fn blade_fury_damages_debuff_immune_enemy_with_immunity_mr() {
    let mut f = jugg_arena(150);
    f.set_level_and_skills(f.hero, 10, [4, 0, 0, 0, 0]);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(150)),
    );
    f.world.refresh_stats();
    let hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(0), Target::None)
    );
    f.step(30);
    assert!(
        f.hp(f.foe) < hp_before,
        "Blade Fury must deal reduced magical damage through Debuff Immunity"
    );
}

/// The ticks Juggernaut's Scepter Blade Fury attacks the foe on, over `ticks`, after `boost`
/// attack speed lands right after its first attack.
fn scepter_spin_attack_ticks(boost: i16, ticks: u32) -> Vec<u32> {
    let mut f = jugg_arena(150);
    set_jugg_skills(&mut f, 18, 4, 0, 0, 0);
    grant_scepter(&mut f.world, f.hero);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    let foe = wire_id(f.foe);
    let mut attacks = Vec::new();
    assert!(f.world.cast_blade_fury(f.hero, 3));
    for tick in 0..ticks {
        f.world.fill_pools(f.foe);
        let attacked = f.world.step().iter().any(|event| {
            matches!(
                event.kind(),
                bota_proto::EventKind::Damaged { target, inflictor: None, kind: DamageKind::Physical, .. }
                    if target == foe
            )
        });
        if attacked {
            attacks.push(tick);
            if attacks.len() == 1 {
                let haste = ModifierKind::StatMod {
                    effect: EffectId::BLADE_FURY,
                    stackable: false,
                    delta: StatDelta {
                        attack_speed: boost,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                };
                f.world
                    .put_modifier(f.hero, Modifier::new(haste, None, None, None));
                f.world.refresh_stats();
            }
        }
    }
    attacks
}

#[test]
fn scepter_blade_fury_attacks_keep_their_rhythm_through_an_attack_speed_change() {
    let attacks = scepter_spin_attack_ticks(300, 90);
    assert!(attacks.len() >= 4, "{attacks:?}");
    let faster: Vec<u32> = attacks.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let steady = faster[faster.len() - 1];
    assert!(
        faster.iter().all(|&gap| gap + 1 >= steady),
        "no attack comes sooner than the quicker rhythm allows: {attacks:?}"
    );
}

/// The ticks, counted from the cast, on which `victim` took a Blade Fury blow and what each did,
/// with the reasons the `order` given on tick `at` was refused for, if it was.
fn blade_fury_blows(
    f: &mut HeroTestFixture,
    victim: Entity,
    ticks: u32,
    order: Option<(u32, Order)>,
) -> (Vec<(u32, i32)>, Vec<RejectReason>) {
    let mut blows = Vec::new();
    let mut refusals = Vec::new();
    let mut events = f.cast_events((0, 0, Target::None), 0);
    for tick in 0..ticks {
        for event in events.drain(..) {
            if let crate::game::Event::Fact {
                kind:
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(AbilityId::BLADE_FURY)),
                        ..
                    },
                ..
            } = event
                && target == wire_id(victim)
            {
                blows.push((tick, amount));
            }
        }
        let given: Vec<Command> = order
            .iter()
            .filter(|(at, _)| *at == tick + 1)
            .map(|(_, order)| Command {
                slot: SlotId(0),
                unit: None,
                order: *order,
                queue: false,
                seq: 0,
            })
            .collect();
        events = f.world.advance_checked(&given);
        refusals.extend(f.world.refused.iter().map(|refused| refused.reason));
    }
    (blows, refusals)
}

fn spin_creep(f: &mut HeroTestFixture) -> Entity {
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(150, 0));
    f.world.put_modifier(
        creep,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();
    creep
}

#[test]
fn blade_fury_blows_start_at_the_cast_and_come_every_six_ticks_for_25_blows_of_17_at_level_one() {
    let mut f = jugg_arena(1200);
    set_jugg_skills(&mut f, 6, 1, 0, 0, 0);
    let creep = spin_creep(&mut f);

    let (blows, refusals) = blade_fury_blows(&mut f, creep, 160, None);

    // Captured from Dota 7.42a: 25 blows of 85 x 0.2 = 17, the first in the cast's own tick, then
    // one every 0.2 s, the last at 4.8 s, the spin gone at 5.0 s.
    let expected: Vec<(u32, i32)> = (0..25).map(|beat| (beat * 6, 17)).collect();
    assert_eq!(blows, expected);
    assert_eq!(refusals, vec![]);
}

#[test]
fn blade_fury_ends_exactly_150_ticks_after_the_cast() {
    let mut f = jugg_arena(1200);
    set_jugg_skills(&mut f, 6, 1, 0, 0, 0);
    f.cast(0, 0, Target::None);
    f.step(149);
    assert!(
        f.world.has_blade_fury(f.hero),
        "Blade Fury must still spin 149 ticks after the cast"
    );
    f.step(1);
    assert!(
        !f.world.has_blade_fury(f.hero),
        "Blade Fury must be gone 150 ticks after the cast"
    );
}

#[test]
fn omnislash_order_during_blade_fury_is_refused_and_the_spin_keeps_its_25_blows() {
    let mut f = jugg_arena(1200);
    set_jugg_skills(&mut f, 6, 1, 0, 0, 1);
    let creep = spin_creep(&mut f);
    let omnislash = Order::Cast {
        slot: AbilitySlot(4),
        target: Target::Unit(wire_id(creep)),
    };

    // The Dota capture orders Omnislash 3.2 s into the spin; nothing came of it and the spin
    // ran to 5.0 s.
    let (blows, refusals) = blade_fury_blows(&mut f, creep, 160, Some((96, omnislash)));

    assert_eq!(refusals, vec![RejectReason::Disabled]);
    let expected: Vec<(u32, i32)> = (0..25).map(|beat| (beat * 6, 17)).collect();
    assert_eq!(blows, expected);
    assert!(
        !f.world.has_omnislash(f.hero),
        "a refused Omnislash must not start"
    );
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[4].cooldown,
        0,
        "a refused Omnislash must not go on cooldown"
    );
}

#[test]
fn blade_fury_order_during_omnislash_is_refused_and_the_slash_keeps_running() {
    let mut f = jugg_arena(1200);
    set_jugg_skills(&mut f, 6, 1, 0, 0, 1);
    let creep = spin_creep(&mut f);
    f.cast(0, 4, Target::Unit(wire_id(creep)));
    f.step(30);
    assert!(f.world.has_omnislash(f.hero), "Omnislash must be running");

    let blade_fury = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    };
    assert_eq!(
        f.world.validate_order(SlotId(0), None, &blade_fury),
        Err(RejectReason::Disabled)
    );
    f.world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: None,
        order: blade_fury,
        queue: false,
        seq: 0,
    }]);

    assert!(
        f.world
            .refused
            .iter()
            .any(|refused| refused.reason == RejectReason::Disabled),
        "the Blade Fury order must be refused: {:?}",
        f.world.refused
    );
    assert!(!f.world.has_blade_fury(f.hero));
    assert!(f.world.has_omnislash(f.hero));
    assert_eq!(
        f.world.abilities.get(f.hero).expect("book").slots[0].cooldown,
        0,
        "a refused Blade Fury must not go on cooldown"
    );
}

/// A Juggernaut twenty ticks into Blade Fury or Omnislash, ordered about on the tick of the
/// caller's choosing.
struct Spin {
    f: HeroTestFixture,
}

impl Spin {
    /// A level-six Juggernaut in `context`, twenty ticks into it, mana full.
    fn begin(context: Context) -> Self {
        let mut f = jugg_arena(1200);
        set_jugg_skills(&mut f, 6, 1, 1, 0, 1);
        let creep = spin_creep(&mut f);
        super::hero_harness::full_mana(&mut f.world, f.hero);
        match context {
            Context::BladeFury => f.cast(0, 0, Target::None),
            Context::Omnislash => f.cast(0, 4, Target::Unit(wire_id(creep))),
        }
        f.step(20);
        Self { f }
    }

    /// Orders the cast injected on this very tick, the way a player's click arrives.
    fn order_now(&mut self, order: Order) -> Vec<crate::game::Event> {
        self.f.world.advance_trusted(&[crate::game::Command {
            slot: SlotId(0),
            unit: None,
            order,
            queue: false,
            seq: 0,
        }])
    }

    /// The tick, counted from the order's own, the ward first stands.
    fn ward_after_order(&mut self, ward_at: Vec2) -> Option<u32> {
        let order = Order::Cast {
            slot: bota_proto::AbilitySlot(1),
            target: Target::Pos(ward_at),
        };
        self.order_now(order);
        let hero = self.f.hero;
        for tick in 0..40u32 {
            if find_healing_ward(&self.f.world, hero).is_some() {
                return Some(tick);
            }
            self.f.step(1);
        }
        None
    }
}

#[derive(Clone, Copy, Debug)]
enum Context {
    BladeFury,
    Omnislash,
}

/// Dota's server (`wsb_jugg2b`, `wsb_tol4`): Healing Ward is cast in either, the ward stands after
/// a turn of the facing and its 0.3 s cast point (a quarter turn opens the cast point on the third
/// tick, and the ward stands nine ticks after: the 12th of the per-tick probe, `wsb_tol4`; 10 in
/// Omnislash, which needs no turn), the spell goes on running, and the ward's own mana is paid.
/// The per-tick probe's ticks count from the order's, one more than the world's here (11 for a
/// quarter turn, 9 with none to make).
#[test]
fn healing_ward_is_cast_during_blade_fury_and_omnislash_after_the_turn_and_the_cast_point() {
    for (context, expected_ticks) in [(Context::BladeFury, 11), (Context::Omnislash, 9)] {
        let mut spin = Spin::begin(context);
        let hero_at = spin.f.pos(spin.f.hero);
        let ward_at = hero_at + Vec2::from_ints(0, 150);
        // The ward is asked for to the side of where the hero faces (a quarter turn: a first
        // step of 14.8 degrees and three of 25.2 cover 90).
        let facing = bota_core::facing_towards(hero_at, hero_at + Vec2::from_ints(150, 0));
        if let Context::BladeFury = context {
            spin.f
                .world
                .transform
                .get_mut(spin.f.hero)
                .expect("hero")
                .facing = facing;
        } else {
            super::hero_harness::face_toward(&mut spin.f.world, spin.f.hero, ward_at);
        }
        let mana = spin.f.world.mana.get(spin.f.hero).expect("mana").mana;
        let stood = spin.ward_after_order(ward_at);
        assert_eq!(stood, Some(expected_ticks), "{context:?}: the ward's tick");
        assert!(
            spin.f.world.refused.is_empty(),
            "{:?}",
            spin.f.world.refused
        );
        let spent = mana - spin.f.world.mana.get(spin.f.hero).expect("mana").mana;
        assert!(
            spent > Fixed::from_int(100),
            "{context:?}: the ward's mana is paid: {spent}"
        );
        match context {
            Context::BladeFury => assert!(spin.f.world.has_blade_fury(spin.f.hero)),
            Context::Omnislash => assert!(spin.f.world.has_omnislash(spin.f.hero)),
        }
    }
}

/// Dota's server (`wsb_jugg2b`): while Blade Fury runs Black King Bar, Phase Boots, Blink Dagger
/// and Force Staff all work; while Omnislash runs only Black King Bar and Phase Boots do, the two
/// that move him are not used and take no cooldown.
#[test]
fn items_during_blade_fury_all_work_and_during_omnislash_only_those_that_do_not_move_him() {
    use super::hero_harness::give_item_key;
    // The cooldown left forty ticks after the order, or none where the item was not used.
    let cooldown_after = |context: Context, key: &str| -> u32 {
        let mut spin = Spin::begin(context);
        let hero = spin.f.hero;
        give_item_key(&mut spin.f.world, hero, 0, key);
        let here = spin.f.pos(hero);
        let target = match key {
            "item_blink" => Target::Pos(here + Vec2::from_ints(0, 400)),
            "item_force_staff" => Target::Unit(wire_id(hero)),
            _ => Target::None,
        };
        if let Target::Pos(spot) = target {
            super::hero_harness::face_toward(&mut spin.f.world, hero, spot);
        }
        spin.order_now(Order::Use {
            slot: bota_proto::ItemSlot(0),
            target,
        });
        spin.f.step(40);
        spin.f
            .world
            .inventory
            .get(hero)
            .and_then(|bag| bag.slots[0].map(|item| item.cooldown))
            .expect("the item stands")
    };
    let expected = [
        ("item_black_king_bar", 2810, 2810),
        ("item_phase_boots", 200, 200),
        ("item_blink", 410, 0),
        ("item_force_staff", 530, 0),
    ];
    for (key, blade_fury, omnislash) in expected {
        assert_eq!(
            cooldown_after(Context::BladeFury, key),
            blade_fury,
            "{key} in Blade Fury"
        );
        assert_eq!(
            cooldown_after(Context::Omnislash, key),
            omnislash,
            "{key} in Omnislash"
        );
    }
}

/// A Juggernaut twenty ticks into `context` with a scroll to read and a fountain of his side to
/// carry him to.
fn spin_with_scroll(context: Context) -> Spin {
    let mut spin = Spin::begin(context);
    let at = bota_core::fountain_pos(spin.f.world.map, Team::Radiant);
    spin.f
        .world
        .spawn_unit(&bota_core::FOUNTAIN, Team::Radiant, at);
    spin.f.world.settle();
    let scroll = crate::game::ItemStack::free_scroll(SlotId(0), spin.f.world.tick);
    spin.f
        .world
        .inventory
        .get_mut(spin.f.hero)
        .expect("the hero's bag")
        .receive(scroll);
    spin
}

fn read_scroll_order() -> Order {
    Order::Use {
        slot: bota_proto::ItemSlot::TOWN_PORTAL,
        target: Target::None,
    }
}

/// The ticks the scroll in the hero's town portal slot still has to cool, as his side is shown.
fn scroll_cooldown(world: &World, hero: Entity) -> u32 {
    world
        .view(Team::Radiant)
        .unit(wire_id(hero))
        .and_then(|unit| unit.town_portal.as_ref().map(|scroll| scroll.cooldown_left))
        .expect("the scroll is shown")
}

/// Dota's server (`wsb_jugg2b`, `wsb_per3`/`per4`): a Town Portal Scroll is read in Blade Fury. He
/// comes round to the portal first and the channel starts on the 2nd, 3rd and 5th tick for a
/// fountain 36, 93 and 180 degrees round (`evidence/periodic/probe_per4.log`; the same ticks as a
/// Blink Dagger goes on, `cast_start.rs`). The 75 mana of the read is paid and the scroll cools
/// down for its 80 seconds when the channel starts, the blades go on cutting through the whole
/// channel, and he lands 90 ticks after it started.
#[test]
fn a_town_portal_scroll_is_read_during_blade_fury_which_keeps_cutting_until_he_lands() {
    for (degrees, started_at) in [(36, 2u32), (93, 3), (180, 5)] {
        let mut spin = spin_with_scroll(Context::BladeFury);
        let hero = spin.f.hero;
        let fountain = bota_core::fountain_pos(spin.f.world.map, Team::Radiant);
        let toward = bota_core::facing_towards(spin.f.pos(hero), fountain);
        spin.f.world.transform.get_mut(hero).expect("hero").facing = bota_proto::Angle {
            brads: toward
                .brads
                .wrapping_sub((f64::from(degrees) * 65536.0 / 360.0).round() as u16),
        };
        let mana_before = spin.f.world.mana.get(hero).expect("mana").mana;
        let start = spin.f.pos(hero);
        let read = [Command {
            slot: SlotId(0),
            unit: None,
            order: read_scroll_order(),
            queue: false,
            seq: 0,
        }];
        spin.f.world.advance_checked(&read);
        assert!(
            spin.f.world.refused.is_empty(),
            "{:?}",
            spin.f.world.refused
        );
        let mut channel_started = None;
        let mut landed_at = None;
        let mut last_blow_at = 0;
        for tick in 1..=130u32 {
            let paid = mana_before - spin.f.world.mana.get(hero).expect("mana").mana;
            if channel_started.is_none() && scroll_cooldown(&spin.f.world, hero) > 0 {
                channel_started = Some(tick);
                assert!(
                    paid > Fixed::from_int(74),
                    "the scroll's 75 mana is paid as the channel starts: {paid:?} paid"
                );
                assert_eq!(
                    scroll_cooldown(&spin.f.world, hero),
                    2400,
                    "eighty seconds from the read"
                );
            } else if channel_started.is_none() {
                assert!(
                    paid < Fixed::from_int(1),
                    "nothing is paid while he comes round: {paid:?} paid"
                );
            }
            let events = spin.f.world.advance_trusted(&[]);
            if landed_at.is_none() && spin.f.pos(hero) != start {
                // Counted as the channel's start is: from the state the tick before.
                landed_at = Some(tick + 1);
            }
            let blow = events.iter().any(|event| {
                matches!(
                    event,
                    crate::game::Event::Fact {
                        kind: EventKind::Damaged {
                            inflictor: Some(Inflictor::Ability(AbilityId::BLADE_FURY)),
                            ..
                        },
                        ..
                    }
                )
            });
            if blow && landed_at.is_none() {
                last_blow_at = tick;
            }
        }
        assert_eq!(
            channel_started,
            Some(started_at),
            "the fountain {degrees} degrees round: the tick the channel starts"
        );
        assert_eq!(
            landed_at.map(|tick| tick - started_at),
            Some(90),
            "he lands 90 ticks after the channel started"
        );
        assert!(
            last_blow_at + 6 >= 90,
            "the blades cut to the end of the channel: the last blow at {last_blow_at}"
        );
    }
}

/// Dota's server (`wsb_jugg2b`): a Town Portal Scroll is refused in Omnislash. No mana is paid,
/// the scroll does not cool down and he is not carried away: the slash runs its length out.
#[test]
fn a_town_portal_scroll_is_refused_during_omnislash_which_runs_on() {
    let mut spin = spin_with_scroll(Context::Omnislash);
    let hero = spin.f.hero;
    let mana_before = spin.f.world.mana.get(hero).expect("mana").mana;
    spin.f.world.advance_checked(&[Command {
        slot: SlotId(0),
        unit: None,
        order: read_scroll_order(),
        queue: false,
        seq: 0,
    }]);
    let refusals: Vec<RejectReason> = spin
        .f
        .world
        .refused
        .iter()
        .map(|refused| refused.reason)
        .collect();
    assert_eq!(
        refusals,
        vec![RejectReason::Disabled],
        "the order is refused"
    );
    for _ in 0..4 {
        spin.f.step(1);
    }
    let mana_after = spin.f.world.mana.get(hero).expect("mana").mana;
    assert!(
        mana_after >= mana_before,
        "no mana is paid: {mana_before:?} -> {mana_after:?}"
    );
    assert_eq!(
        scroll_cooldown(&spin.f.world, hero),
        0,
        "the scroll does not cool down"
    );
    assert!(!spin.f.world.is_channelling(hero), "nothing is read");
    assert!(spin.f.world.has_omnislash(hero), "the slash goes on");
}

/// Dota's server (`wsb_jugg2b`): a move, an attack, a stop or a hold ordered mid-Omnislash does
/// not end it; it runs its length out (98 ticks after the cast order), and then the order's
/// result shows: a move walks to its spot, the rest leave him where the slashes did.
#[test]
fn orders_during_omnislash_wait_for_it_to_end_and_then_take_effect() {
    for (what, ends_at) in [("move", -400), ("attack", 46), ("stop", 46), ("hold", 46)] {
        let mut f = jugg_arena(1200);
        set_jugg_skills(&mut f, 6, 1, 1, 0, 1);
        let creep = spin_creep(&mut f);
        spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(260, 80));
        f.cast(0, 4, Target::Unit(wire_id(creep)));
        f.step(20);
        let order = match what {
            "move" => Order::Move {
                target: Target::Pos(f.mid + Vec2::from_ints(-400, 0)),
            },
            "attack" => Order::Attack {
                target: Target::Unit(wire_id(creep)),
            },
            "stop" => Order::Move {
                target: Target::None,
            },
            _ => Order::Attack {
                target: Target::None,
            },
        };
        f.order(0, order);
        let mut ended = None;
        for tick in 21..=200u32 {
            f.step(1);
            if ended.is_none() && !f.world.has_omnislash(f.hero) {
                ended = Some(tick);
            }
        }
        assert_eq!(ended, Some(98), "{what}: the slash runs its length out");
        let offset = f.pos(f.hero).x.to_int() - f.mid.x.to_int();
        assert_eq!(offset, ends_at, "{what}: where he stands after it");
    }
}
