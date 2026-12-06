//! Omniknight (`npc_dota_hero_omniknight`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, Fixed, HeroId, ItemId, Order, SlotId,
    TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, Hit, Modifier, World, wire_id};

fn omni_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::OMNIKNIGHT, enemy_offset)
}

fn set_omni_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::PURIFICATION => q,
                    AbilityId::REPEL => w,
                    AbilityId::HAMMER_OF_PURITY => e,
                    AbilityId::GUARDIAN_ANGEL => r,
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

/// Health a caster restores to itself with one level-1 cast, with and without a Holy Locket.
fn self_heal_with_and_without_locket(
    hero: HeroId,
    cast: fn(&mut World, Entity, Target) -> bool,
) -> [i32; 2] {
    [false, true].map(|locket| {
        let mut f = HeroTestFixture::new(hero, 1500);
        if locket {
            give_item(&mut f.world, f.hero, SlotId(0), ItemId::HOLY_LOCKET);
        }
        f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(100);
        let before = f.hp(f.hero);
        assert!(cast(&mut f.world, f.hero, Target::Unit(wire_id(f.hero))));
        (f.hp(f.hero) - before).to_int()
    })
}

#[test]
fn holy_locket_amplifies_direct_spell_heals_by_ten_percent() {
    let purification = self_heal_with_and_without_locket(HeroId::OMNIKNIGHT, |w, c, t| {
        w.cast_purification(c, 0, t)
    });
    assert_eq!(purification, [90, 99]);
    // The Cookie heals only with Aghanim's Shard.
    let cookie = self_heal_with_and_without_locket(HeroId::SNAPFIRE, |w, c, t| {
        grant_shard(w, c);
        w.cast_firesnap_cookie(c, 0, t)
    });
    assert!(cookie[0] > 0);
    assert_eq!(cookie[1], cookie[0] + cookie[0] / 10);
}

#[test]
fn omniknight_l1_stats_match_742_replays() {
    let f = omni_arena(400);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.attributes.strength.to_int(), 22);
    assert_eq!(st.attributes.agility.to_int(), 15);
    assert_eq!(st.attributes.intelligence.to_int(), 18);
    assert_eq!(st.move_speed.to_int(), 310);
    assert_eq!(st.max_hp.to_int(), 640);
    assert_eq!(st.max_mana.to_int(), 291);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::DEGEN_AURA), 1);
}

#[test]
fn purification_friendly_only_bkb_pure_damage_shard_recast_and_talents() {
    let mut f = omni_arena(180);
    set_omni_skills(&mut f, 25, 4, 0, 0, 0);
    f.set_level_and_skills(f.foe, 10, [0, 0, 0, 0]);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Rooted, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give enemy BKB Debuff Immunity: Purification Pure damage pierces immunity per VPK 6989!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(300)),
    );
    f.world.refresh_stats();

    // Friendly-only check: casting Purification on an enemy must fail!
    assert!(
        !f.world
            .cast_purification(f.hero, 3, Target::Unit(wire_id(f.foe))),
        "Purification must reject enemy targets"
    );

    // L20L (`special_bonus_unique_omniknight_6`): -3s cooldown (12s -> 9s).
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::PURIFICATION, 4),
        360
    );
    grant_talent(&mut f.world, f.hero, 4);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::PURIFICATION, 4),
        270
    );
    // L25R (`special_bonus_unique_omniknight_1`): +160 heal/damage (300 -> 460).
    grant_talent(&mut f.world, f.hero, 7);

    // Hurt Omniknight so heal is observable.
    f.world.health.get_mut(f.hero).expect("hp").hp -= Fixed::from_int(600);
    let self_hp_before = f.hp(f.hero).to_int();
    let foe_hp_before = f.hp(f.foe).to_int();

    let q_slot = slot_of(&f.world, f.hero, AbilityId::PURIFICATION);
    f.cast(0, q_slot, Target::Unit(wire_id(f.hero)));
    f.step(10);

    assert!(
        f.hp(f.hero).to_int() - self_hp_before >= 450,
        "Purification L4 + L25R must heal ~460"
    );
    assert!(
        foe_hp_before - f.hp(f.foe).to_int() >= 450,
        "Purification Pure AoE damage must pierce BKB and deal ~460"
    );

    // Shard recast fires after 3.0s (90 ticks) at 65% effectiveness (~299 heal & Pure damage).
    f.step(80);
    let foe_hp_before_recast = f.hp(f.foe).to_int();
    f.step(15);
    assert!(
        foe_hp_before_recast - f.hp(f.foe).to_int() >= 290,
        "Shard Purification recast must deal 65% Pure damage after 3s"
    );
}

#[test]
fn repel_friendly_only_basic_dispel_debuff_immunity_and_l10r_range() {
    let mut f = omni_arena(300);
    set_omni_skills(&mut f, 10, 0, 4, 0, 0);

    // Friendly-only check: casting Repel on an enemy must fail!
    assert!(
        !f.world.cast_repel(f.hero, 3, Target::Unit(wire_id(f.foe))),
        "Repel must reject enemy targets"
    );

    // L10R (`special_bonus_unique_omniknight_2`): +200 cast range (700 -> 900).
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::REPEL, 4, true),
        700
    );
    grant_talent(&mut f.world, f.hero, 1);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::REPEL, 4, true),
        900
    );

    // Apply a basic-dispellable debuff on Omniknight before Repel.
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::LINA_SLOW_BURN,
                stackable: false,
                delta: bota_core::StatDelta::ZERO,
                flags: bota_core::ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(150),
        ),
    );
    f.world.refresh_stats();
    assert!(f.world.has_effect(f.hero, EffectId::LINA_SLOW_BURN));

    let mr_before = stats_of(&f.world, f.hero).magic_resist_bp;
    let w_slot = slot_of(&f.world, f.hero, AbilityId::REPEL);
    f.cast(0, w_slot, Target::Unit(wire_id(f.hero)));
    f.step(12);

    assert!(
        f.world.has_effect(f.hero, EffectId::LINA_SLOW_BURN),
        "7.42a: Repel must NOT Basic Dispel existing debuffs"
    );
    assert!(f.world.has_effect(f.hero, EffectId::OMNIKNIGHT_MARTYR));
    assert!(
        f.world.is_debuff_immune(f.hero),
        "Repel must grant Debuff Immunity"
    );
    assert!(
        stats_of(&f.world, f.hero).magic_resist_bp > mr_before,
        "Repel must grant +60% Magic Resistance"
    );
}

#[test]
fn hammer_of_purity_pure_damage_slow_heal_break_and_talents() {
    let mut f = omni_arena(150);
    set_omni_skills(&mut f, 25, 0, 0, 4, 0);
    // L10L (`special_bonus_attack_base_damage_30`): +30 base damage
    grant_talent(&mut f.world, f.hero, 0);
    // L15R (`special_bonus_unique_omniknight_3`): -0.5s Hammer CD (4.0s -> 3.5s = 105 ticks)
    grant_talent(&mut f.world, f.hero, 3);
    // L25L (`special_bonus_unique_omniknight_4`): +75% Hammer base damage (90% -> 165%)
    grant_talent(&mut f.world, f.hero, 6);
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::HAMMER_OF_PURITY, 4),
        105
    );

    // Hurt Omniknight so Hammer heal-over-time is observable.
    f.world.health.get_mut(f.hero).expect("hp").hp -= Fixed::from_int(300);
    let hp_before = f.hp(f.foe).to_int();
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(180)),
    );
    let stats = stats_of(&f.world, f.hero);
    let mut rng = f.world.rng.clone();
    let roll = (0..stats.roll_count.max(1))
        .map(|_| {
            rng.global(crate::game::Purpose::DamageRoll)
                .below((stats.damage_spread + 1) as u32) as i32
        })
        .max()
        .expect("an attack damage roll");
    let physical = stats.damage + roll;
    // Rank-four KV grants 85 flat pure plus 90% of white damage, and the
    // selected talent adds 75% (165% total). The 40% heal reports once a second for 4s.
    let pure = 85 + stats.base_attack_damage * (90 + 75) / 100;
    let per_pulse = (pure + physical) * 40 / (100 * 4);
    let e_slot = slot_of(&f.world, f.hero, AbilityId::HAMMER_OF_PURITY);
    f.cast(0, e_slot, Target::Unit(wire_id(f.foe)));
    assert_eq!(super::support::swinging(&f.world, f.hero), Some(f.foe));
    for _ in 0..20 {
        if f.world.has_effect(f.hero, EffectId::HAMMER_OF_PURITY_HEAL) {
            break;
        }
        f.step(1);
    }

    assert!(
        hp_before - f.hp(f.foe).to_int() >= 200,
        "Hammer of Purity must deal attack + Pure bonus damage"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::HAMMER_OF_PURITY_SLOW),
        "Hammer of Purity must slow target"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::HAMMER_OF_PURITY_HEAL),
        "Hammer of Purity must grant periodic heal buff"
    );

    let hero = wire_id(f.hero);
    let inflictor = Some(bota_proto::Inflictor::Ability(AbilityId::HAMMER_OF_PURITY));
    let heals: Vec<_> = (0..125)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .filter_map(|event| match event {
            crate::game::Event::Fact {
                kind:
                    bota_proto::EventKind::Healed {
                        target,
                        amount,
                        inflictor: cause,
                        ..
                    },
                ..
            } if target == hero && cause == inflictor => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(heals, [per_pulse; 4]);

    // Break suppresses Hammer of Purity manual cast (returns false, no cooldown consumed) and autocast.
    let mut f2 = omni_arena(120);
    set_omni_skills(&mut f2, 10, 0, 0, 4, 0);
    let e2 = slot_of(&f2.world, f2.hero, AbilityId::HAMMER_OF_PURITY);
    f2.world.abilities.get_mut(f2.hero).expect("book").slots[usize::from(e2)].auto_cast = true;
    f2.world.put_modifier(
        f2.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    f2.world.refresh_stats();
    assert!(
        !f2.world
            .cast_hammer_of_purity(f2.hero, 3, Target::Unit(wire_id(f2.foe))),
        "Broken Omniknight must not cast Hammer of Purity"
    );
    assert_eq!(
        f2.world.abilities.get(f2.hero).expect("book").slots[usize::from(e2)].cooldown,
        0,
        "Rejected Broken cast must not consume cooldown"
    );
    assert!(matches!(
        f2.world.maybe_consume_hammer_of_purity(f2.hero, f2.foe),
        crate::game::HitEffect::None
    ));
}

#[test]
fn degen_aura_scales_with_level_respects_break_bkb_and_l20r_radius() {
    let mut f = omni_arena(250);
    set_omni_skills(&mut f, 10, 0, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Rooted, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    let foe_base_ms = stats_of(&f.world, f.foe).move_speed.to_int();

    f.step(3);
    assert!(
        f.world.has_effect(f.foe, EffectId::DEGEN_AURA_EFFECT),
        "Degen Aura must affect enemy within 325 radius"
    );
    let slowed_ms = stats_of(&f.world, f.foe).move_speed.to_int();
    assert!(
        slowed_ms < foe_base_ms,
        "Degen Aura must slow enemy movement speed"
    );

    // Move enemy to 420u (outside 325, inside 325+150=475 with L20R talent).
    let hero_pos = f.pos(f.hero);
    f.world.transform.get_mut(f.foe).expect("tf").pos = Vec2 {
        x: hero_pos.x + Fixed::from_int(420),
        y: hero_pos.y,
    };
    f.step(35); // Wait out 1.0s linger
    assert!(
        !f.world.has_effect(f.foe, EffectId::DEGEN_AURA_EFFECT),
        "Enemy at 420u must lose Degen Aura without L20R talent"
    );
    grant_talent(&mut f.world, f.hero, 5); // L20R: +150 Degen Aura radius
    f.step(3);
    assert!(
        f.world.has_effect(f.foe, EffectId::DEGEN_AURA_EFFECT),
        "L20R talent must extend Degen Aura to 475u"
    );
}

#[test]
fn guardian_angel_leaves_caster_and_allies_in_the_world() {
    let mut f = omni_arena(300);
    set_omni_skills(&mut f, 18, 4, 0, 0, 3);
    let hero_pos = f.pos(f.hero);
    let ally = spawn_creep(
        &mut f.world,
        Team::Radiant,
        hero_pos + Vec2::from_ints(150, 0),
    );
    let r_slot = slot_of(&f.world, f.hero, AbilityId::GUARDIAN_ANGEL);
    f.cast(0, r_slot, Target::None);
    f.step(15);
    assert!(f.world.has_effect(f.hero, EffectId::GUARDIAN_ANGEL));
    assert!(f.world.has_effect(ally, EffectId::GUARDIAN_ANGEL));
    assert!(
        !f.world.is_out_of_world(f.hero) && !f.world.is_out_of_world(ally),
        "Guardian Angel physical immunity must never set ModFlags::OUT_OF_WORLD"
    );
}

#[test]
fn guardian_angel_physical_immunity_scepter_global_and_l15l_cooldown() {
    let mut f = omni_arena(300);
    f.world.cheats = true;
    set_omni_skills(&mut f, 18, 4, 0, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Rooted, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // L15L (`special_bonus_unique_omniknight_7`): -20s Guardian Angel cooldown (80s -> 60s).
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::GUARDIAN_ANGEL, 3),
        2400
    );
    grant_talent(&mut f.world, f.hero, 2);
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::GUARDIAN_ANGEL, 3),
        1800
    );

    // Spawn a far-away ally creep (2000u away) to test Scepter global reach.
    let far_pos = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(2000),
        y: f.pos(f.hero).y,
    };
    let far_ally = spawn_creep(&mut f.world, Team::Radiant, far_pos);

    let r_slot = slot_of(&f.world, f.hero, AbilityId::GUARDIAN_ANGEL);
    f.cast(0, r_slot, Target::None);
    f.step(15); // Cast point 0.4s (12 ticks) completes

    assert!(f.world.has_effect(f.hero, EffectId::GUARDIAN_ANGEL));
    assert!(
        !f.world.has_effect(far_ally, EffectId::GUARDIAN_ANGEL),
        "Without Scepter, Guardian Angel must not reach 2000u away"
    );

    // Physical damage passes by (0 damage); Magical damage still lands!
    check_guardian_angel_damage(&mut f);

    // With Scepter: global reach + +50% heal/regen amp!
    grant_scepter(&mut f.world, f.hero);
    f.step(2);
    assert!(
        f.world.has_effect(far_ally, EffectId::GUARDIAN_ANGEL),
        "Scepter Guardian Angel must protect allies globally"
    );
    assert!(
        stats_of(&f.world, f.hero).restoration_bp > 10_000,
        "Scepter Guardian Angel must grant +50% heal/regen amp"
    );
}

fn check_guardian_angel_damage(f: &mut HeroTestFixture) {
    let hp_before_phys = f.hp(f.hero).to_int();
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        DamageKind::Physical,
        10_000,
    ));
    f.step(1);
    assert_eq!(
        f.hp(f.hero).to_int(),
        hp_before_phys,
        "Guardian Angel must grant Physical Damage Immunity"
    );
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        DamageKind::Magical,
        10_000,
    ));
    f.step(1);
    assert!(
        f.hp(f.hero).to_int() < hp_before_phys,
        "Guardian Angel must NOT block Magical damage"
    );
}

#[test]
fn resetting_omniknight_clears_the_pending_shard_purification() {
    let mut f = omni_arena(400);
    f.world.cheats = true;
    set_omni_skills(&mut f, 7, 4, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);
    let q_slot = AbilitySlot(slot_of(&f.world, f.hero, AbilityId::PURIFICATION));
    assert!(
        f.world
            .begin_ability(f.hero, q_slot, Target::Unit(wire_id(f.hero)))
    );
    assert!(!f.world.omniknight.pending_purifications.is_empty());
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(1);
    assert!(
        f.world.omniknight.pending_purifications.is_empty(),
        "ResetHero must clear pending Shard Purification recasts"
    );
}

#[test]
fn omniknight_projected_view_slot_indices_learn_and_cast_guardian_angel() {
    let mut f = omni_arena(300);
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
        .expect("omni view");
    let ult_view_idx = uview
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::GUARDIAN_ANGEL)
        .expect("Guardian Angel in view") as u8;
    assert_eq!(
        ult_view_idx,
        slot_of(&f.world, f.hero, AbilityId::GUARDIAN_ANGEL),
        "projected view index must match AbilityBook slot 1-to-1"
    );

    f.order(
        0,
        Order::Learn {
            slot: AbilitySlot(ult_view_idx),
        },
    );
    f.step(1);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::GUARDIAN_ANGEL), 1);

    f.cast(0, ult_view_idx, Target::None);
    f.step(15);
    assert!(
        f.world.has_effect(f.hero, EffectId::GUARDIAN_ANGEL),
        "casting Guardian Angel via projected view index must apply buff"
    );
}

#[test]
fn hammer_of_purity_obeys_attack_cooldown_and_cannot_proc_on_miss() {
    // 1. Obeys attack cooldown: cannot double-cast on the same tick.
    let mut f = omni_arena(150);
    set_omni_skills(&mut f, 10, 0, 0, 4, 0);
    assert!(
        f.world
            .cast_hammer_of_purity(f.hero, 3, Target::Unit(wire_id(f.foe)))
    );
    assert!(
        !f.world
            .cast_hammer_of_purity(f.hero, 3, Target::Unit(wire_id(f.foe))),
        "manual Hammer of Purity must obey attack cooldown"
    );

    // 2. Miss safety: 100% evasion prevents Hammer of Purity Pure damage, slow, and heal!
    let mut f2 = omni_arena(150);
    set_omni_skills(&mut f2, 10, 0, 0, 4, 0);
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::GUARDIAN_ANGEL_SELF,
                stackable: false,
                delta: StatDelta {
                    evasion_pct: 100,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f2.world.refresh_stats();
    let hp_before = f2.hp(f2.foe).to_int();
    assert!(
        f2.world
            .cast_hammer_of_purity(f2.hero, 3, Target::Unit(wire_id(f2.foe)))
    );
    f2.step(2);
    assert_eq!(
        f2.hp(f2.foe).to_int(),
        hp_before,
        "missed Hammer of Purity swing must deal 0 Pure damage"
    );
    assert!(
        !f2.world.has_effect(f2.foe, EffectId::HAMMER_OF_PURITY_SLOW),
        "missed Hammer of Purity swing must not apply slow"
    );
    assert!(
        !f2.world
            .has_effect(f2.hero, EffectId::HAMMER_OF_PURITY_HEAL),
        "missed Hammer of Purity swing must not grant heal"
    );
}

#[test]
fn hammer_of_purity_pure_damage_scales_with_white_damage_only() {
    let mut f = omni_arena(150);
    set_omni_skills(&mut f, 10, 0, 0, 4, 0);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::OVERWHELMING_ODDS,
                stackable: false,
                delta: StatDelta {
                    damage: 200,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::UNDISPELLABLE,
            },
            None,
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    let slot = AbilitySlot(slot_of(&f.world, f.hero, AbilityId::HAMMER_OF_PURITY));
    assert!(
        f.world
            .begin_ability(f.hero, slot, Target::Unit(wire_id(f.foe)))
    );
    let pure_dealt = f
        .world
        .step()
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                amount,
                target,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::HAMMER_OF_PURITY)),
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        })
        .sum::<i32>();
    // L10 Omni white dmg = 31 + 22 + 9*3.1 = 80 -> Pure = 90 + 80*85% = 158.
    // If green +200 were included, Pure would be 90 + 280*85% = 328!
    assert!(
        (140..=180).contains(&pure_dealt),
        "Hammer of Purity must scale only off white base damage, got Pure={pure_dealt}"
    );
}

#[test]
fn hammer_of_purity_pays_universal_attribute_damage_on_a_drafted_universal_hero() {
    use bota_core::heroes::omniknight::data::OMNIKNIGHT_HAMMER_OF_PURITY_V as HAMMER;

    let mut f = HeroTestFixture::draft(
        HeroId::DAZZLE,
        [
            AbilityId::PURIFICATION,
            AbilityId::REPEL,
            AbilityId::HAMMER_OF_PURITY,
        ],
        AbilityId::GUARDIAN_ANGEL,
    );
    let slot = slot_of(&f.world, f.hero, AbilityId::HAMMER_OF_PURITY);
    f.world.abilities.get_mut(f.hero).expect("book").slots[usize::from(slot)].level = 1;
    f.world.transform.get_mut(f.foe).expect("foe").pos = f.mid + Vec2::from_ints(150, 0);
    f.world.refresh_stats();
    let stats = stats_of(&f.world, f.hero);
    assert_eq!(stats.primary, None);
    let white = f.world.def.get(f.hero).expect("def").0.damage
        + bota_core::primary_damage(stats.attributes, None);
    let expected = HAMMER.bonus_damage.at(0).int() + white * HAMMER.base_damage.at(0).int() / 100;

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(slot), Target::Unit(wire_id(f.foe)))
    );
    let mut pure_hits = Vec::new();
    for _ in 0..30 {
        pure_hits.extend(f.world.step().iter().filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                amount,
                target,
                inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::HAMMER_OF_PURITY)),
                ..
            } if target == wire_id(f.foe) => Some(amount),
            _ => None,
        }));
    }
    assert_eq!(pure_hits, [expected]);
}
