//! End-to-end simulation tests for Silencer (`npc_dota_hero_silencer`, Dota 7.42).

use bota_core::{ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, Cheat, DamageKind, EffectId, EventKind, Fixed, HeroId,
    Inflictor, Order, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item_key, give_spell_block, grant_scepter, grant_shard, spawn_creep,
    stats_of,
};
use crate::game::{Entity, Hit, HitEffect, Modifier, RemovalReason, wire_id};

#[test]
fn silencer_l1_stats_and_brain_drain_permanent_steal_and_suffer_in_silence() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    let st = stats_of(&f.world, f.hero);

    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(19));
    assert_eq!(st.attributes.agility, Fixed::from_int(22));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(25));
    assert_eq!(st.move_speed, Fixed::from_int(300));
    assert_eq!(st.attack_range, Fixed::from_int(600));
    assert_eq!(st.attack_time, 1600);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::BRAIN_DRAIN), 1);

    let before = [intelligence(&f, f.hero), intelligence(&f, f.foe)];
    assert_eq!(f.world.brain_drain_damage_bp(f.hero), 550);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    assert_eq!(f.world.brain_drain_damage_bp(f.hero), 0);

    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::Control {
                control: bota_core::Control::Silence,
                effect: EffectId::SILENCED,
            },
            Some(f.hero),
            None,
            Some(120),
        ),
    );
    f.world.kill_by_hp_removal(f.hero, f.foe);
    assert!(!f.world.alive(f.foe));
    f.world.kill_by_hp_removal(f.foe, f.hero);
    assert!(!f.world.alive(f.hero));
    f.step(1 + f.world.seats.iter().map(|s| s.respawn_left).max().unwrap());
    assert!(f.world.alive(f.hero) && f.world.alive(f.foe));
    assert_eq!(
        [intelligence(&f, f.hero), intelligence(&f, f.foe)],
        [before[0] + 2, before[1] - 2]
    );

    for (slot, unit, killer) in [(0, f.hero, f.foe), (1, f.foe, f.hero)] {
        give_item_key(&mut f.world, unit, 0, "item_aegis");
        f.world
            .remove_modifiers_where(unit, RemovalReason::Consumed, |held| {
                held.kind == ModifierKind::FountainInvulnerable
            });
        f.world.kill_by_hp_removal(killer, unit);
        assert!(f.world.seats[slot].reincarnating_at.is_some());
        f.step(1 + f.world.seats[slot].respawn_left);
        assert!(f.world.alive(unit));
    }
    assert_eq!(
        [intelligence(&f, f.hero), intelligence(&f, f.foe)],
        [before[0] + 2, before[1] - 2]
    );

    f.world.cheats = true;
    for slot in [0, 1] {
        f.order(
            slot,
            Order::Cheat {
                cheat: Cheat::ResetHero,
            },
        );
    }
    assert_eq!([intelligence(&f, f.hero), intelligence(&f, f.foe)], before);
}

fn intelligence(f: &HeroTestFixture, unit: Entity) -> i32 {
    stats_of(&f.world, unit).attributes.intelligence.to_int()
}

#[test]
fn arcane_curse_deals_application_and_dot_pauses_while_silenced_and_extends_on_cast() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let foe_hp_before = f.hp(f.foe);

    // Cast L4 Arcane Curse (slot 0): 80 application damage + 40 DPS for 6s (180 ticks).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    f.step(2);
    assert!(f.has_effect(f.foe, EffectId::ARCANE_CURSE));
    assert!(
        f.hp(f.foe) < foe_hp_before - Fixed::from_int(40),
        "Arcane Curse must deal instant application Magical damage"
    );

    // While Silenced, Arcane Curse timer pauses.
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::Control {
                control: bota_core::Control::Silence,
                effect: EffectId::SILENCED,
            },
            Some(f.hero),
            None,
            Some(60),
        ),
    );
    let left_before_pause = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::ARCANE_CURSE)
                .and_then(|h| h.ticks_left)
        })
        .expect("curse ticks_left");
    f.step(20);
    let left_after_pause = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::ARCANE_CURSE)
                .and_then(|h| h.ticks_left)
        })
        .expect("curse ticks_left");
    assert_eq!(
        left_after_pause, left_before_pause,
        "Arcane Curse timer must pause while target is Silenced"
    );

    // Spell cast by affected enemy extends Arcane Curse by `penalty_duration` (2s = 60 ticks).
    f.world.extend_arcane_curse_on_cast(f.foe);
    let left_after_cast = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::ARCANE_CURSE)
                .and_then(|h| h.ticks_left)
        })
        .expect("curse ticks_left");
    assert_eq!(
        left_after_cast,
        left_after_pause + 60,
        "Enemy spell cast must extend Arcane Curse by 2s (60 ticks)"
    );
}

#[test]
fn glaives_of_wisdom_obeys_attack_cooldown_steals_int_deals_magical_bonus_and_shard_bounces() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1]);
    grant_shard(&mut f.world, f.hero);
    let extra = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(500, 80));

    let silencer_int_before = stats_of(&f.world, f.hero).attributes.intelligence.to_int();
    let foe_int_before = stats_of(&f.world, f.foe).attributes.intelligence.to_int();
    let extra_hp_before = f.hp(extra);

    let target = Target::Unit(wire_id(f.foe));
    f.cast(0, 1, target);
    f.step(4);
    assert!(
        f.world.view_full().projectiles.is_empty(),
        "windup must precede launch"
    );
    let glaives_damage = (0..35)
        .flat_map(|_| f.world.step())
        .find_map(|event| match event.kind() {
            EventKind::Damaged {
                target,
                kind,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::GLAIVES_OF_WISDOM)),
                ..
            } if target == wire_id(f.foe) => Some((kind, amount)),
            _ => None,
        })
        .expect("Glaives damage after the attack point and projectile travel");
    let target_stats = stats_of(&f.world, f.foe);
    let raw = (silencer_int_before + 7) * 80 / 100;
    assert_eq!(
        glaives_damage,
        (
            DamageKind::Magical,
            super::hero_harness::reported_damage(
                raw,
                DamageKind::Magical,
                target_stats.armor,
                target_stats.magic_resist_bp,
            )
        )
    );
    assert!(glaives_damage.1 < raw);
    assert!(
        !f.world.begin_ability(f.hero, AbilitySlot(1), target),
        "the windup spends part of the attack period"
    );
    f.step(15);
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.intelligence.to_int(),
        silencer_int_before + 7,
        "L4 + Shard Glaives must temporarily steal 7 INT"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).attributes.intelligence.to_int(),
        foe_int_before - 7
    );
    assert!(
        f.hp(extra) < extra_hp_before,
        "Shard Glaives must bounce to a nearby enemy within 450 range"
    );

    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].auto_cast = true;
    }
    let fx = f.world.maybe_consume_glaives_of_wisdom(f.hero, f.foe);
    assert!(matches!(
        fx,
        HitEffect::GlaivesOfWisdom {
            level: 3,
            bounce_left: 1
        }
    ));
}

#[test]
fn last_word_triggers_on_spell_cast_or_expiry_and_l20_aoe_talent() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    f.set_level_and_skills(f.hero, 20, [1, 1, 4, 1, 1]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(4)));
    let extra = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(500, 60));

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(f.pos(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::LAST_WORD));
    assert!(
        f.has_effect(extra, EffectId::LAST_WORD),
        "L20L talent must apply Last Word in 250 AoE around primary target"
    );

    let foe_hp_before = f.hp(f.foe);
    f.world.trigger_last_word_on_cast(f.foe);
    f.step(2);
    assert!(!f.has_effect(f.foe, EffectId::LAST_WORD));
    assert!(f.has_effect(f.foe, EffectId::LAST_WORD_SILENCE));
    assert!(f.world.silenced(f.foe));
    assert!(f.hp(f.foe) < foe_hp_before - Fixed::from_int(100));

    let extra_hp_before = f.hp(extra);
    let damaged_by_expiry = (0..125)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .any(|event| {
            matches!(
                event.kind(),
                bota_proto::EventKind::Damaged {
                    target,
                    inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::LAST_WORD)),
                    amount,
                    ..
                } if target == wire_id(extra) && amount > 100
            )
        });
    assert!(
        !f.has_effect(extra, EffectId::LAST_WORD),
        "Last Word must expire after 4s"
    );
    assert!(
        damaged_by_expiry
            && (!f.world.alive(extra) || f.hp(extra) < extra_hp_before - Fixed::from_int(100)),
        "Expired Last Word must deal Magical damage"
    );
}

#[test]
fn global_silence_skips_astral_and_hits_cyclone_and_debuff_immunity() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 1]);
    let cyclone = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (450, 0));
    let od = f.spawn_seated(3, Team::Dire, HeroId::OBSIDIAN_DESTROYER, (500, 0));
    f.set_level_and_skills(od, 7, [0, 4, 0, 0]);
    let banished = Target::Unit(wire_id(f.foe));
    assert!(f.world.begin_ability(od, AbilitySlot(1), banished));
    f.world.put_modifier(
        cyclone,
        Modifier::new(
            ModifierKind::Cyclone {
                effect: EffectId::CYCLONE,
                drop_damage: 0,
                movable_speed: 0,
                damage_amp_bp: 10_000,
            },
            Some(cyclone),
            None,
            Some(75),
        ),
    );
    f.world.put_modifier(
        od,
        Modifier::new(ModifierKind::SpellImmunity, Some(od), None, Some(75)),
    );
    f.world.refresh_stats();
    assert!(stats_of(&f.world, f.foe).out_of_world);
    assert!(stats_of(&f.world, cyclone).cyclone);
    let slot = f
        .world
        .abilities
        .get(f.hero)
        .unwrap()
        .slots
        .iter()
        .position(|s| s.id == AbilityId::GLOBAL_SILENCE)
        .unwrap();
    f.world.abilities.get_mut(f.hero).unwrap().slots[slot].level = 1;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(slot as u8), Target::None)
    );
    assert!(!f.has_effect(f.foe, EffectId::GLOBAL_SILENCE));
    assert!(f.has_effect(cyclone, EffectId::GLOBAL_SILENCE));
    assert!(f.has_effect(od, EffectId::GLOBAL_SILENCE));
}

#[test]
fn global_silence_pierces_bkb_and_scepter_applies_arcane_curse() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 800);
    f.set_level_and_skills(f.hero, 18, [4, 1, 1, 1, 3]);
    grant_scepter(&mut f.world, f.hero);
    f.world.fill_pools(f.hero);

    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(180)),
    );
    assert!(f.world.is_debuff_immune(f.foe));

    assert!(f.world.begin_ability(f.hero, AbilitySlot(4), Target::None));
    assert!(
        f.has_effect(f.foe, EffectId::GLOBAL_SILENCE),
        "Global Silence must apply to enemy hero globally"
    );
    assert!(
        f.world.silenced(f.foe),
        "Global Silence must pierce Debuff Immunity (BKB)"
    );
    assert!(
        f.has_effect(f.foe, EffectId::ARCANE_CURSE),
        "Scepter Global Silence must also apply Arcane Curse to enemy heroes"
    );
}

#[test]
fn silencer_brain_drain_suffer_in_silence_and_lotus_reflection_on_last_word() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    f.set_level_and_skills(f.hero, 10, [1, 1, 4, 1, 1]);
    // Learn L10L talent (`special_bonus_unique_silencer_brain_drain_damage` = slot 0 -> +7% damage_pct).
    assert!(f.world.learn_talent(f.hero, TalentSlot(0)));
    // At L10: 5 + 0.5*10 + 7 = 17% bonus damage vs silenced, 17% damage reduction from silenced.
    assert_eq!(f.world.brain_drain_damage_bp(f.hero), 1700);

    // Put Echo Shell (Lotus Orb) on `f.foe` and cast Last Word -> reflected onto Silencer!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::EchoShell, Some(f.foe), None, Some(180)),
    );
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::LAST_WORD));
    assert!(
        f.has_effect(f.hero, EffectId::LAST_WORD),
        "Echo Shell must reflect Last Word onto Silencer"
    );
}

#[test]
fn arcane_curse_damage_reaches_debuff_immunity_and_slow_activates_afterward() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 300);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 1, 0]);
    let pace = stats_of(&f.world, f.foe).move_speed;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(8)),
    );
    f.world.settle();
    let before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(f.pos(f.foe)))
    );
    f.step(1);
    assert!(f.hp(f.foe) < before);
    assert!(f.has_effect(f.foe, EffectId::ARCANE_CURSE));
    assert_eq!(stats_of(&f.world, f.foe).move_speed, pace);
    f.step(8);
    // Level 4 Arcane Curse `movespeed` -25.
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        pace.mul_ratio(75, 100)
    );
}

#[test]
fn scepter_curse_expires_with_global_silence_and_overlap_only_ticks_once_in_either_order() {
    for global_first in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::SILENCER, 300);
        f.set_level_and_skills(f.foe, 18, [0, 0, 0, 0, 1]);
        f.set_level_and_skills(f.hero, 18, [4, 0, 0, 1, 3]);
        grant_scepter(&mut f.world, f.hero);
        f.world.fill_pools(f.hero);
        let direct = (AbilitySlot(0), Target::Pos(f.pos(f.foe)));
        let global = (AbilitySlot(4), Target::None);
        let (first, second) = if global_first {
            (global, direct)
        } else {
            (direct, global)
        };
        assert!(f.world.begin_ability(f.hero, first.0, first.1));
        f.step(5);
        assert!(f.world.begin_ability(f.hero, second.0, second.1));
        let periodic = (0..60)
            .flat_map(|_| f.world.step())
            .filter(|event| {
                matches!(event.kind(), EventKind::Damaged {
                target, inflictor: Some(Inflictor::Ability(AbilityId::ARCANE_CURSE)), ..
            } if target == wire_id(f.foe))
            })
            .count();
        assert_eq!(periodic, 3, "the second application and two periodic beats");
        let until_global_ends = if global_first { 115 } else { 120 };
        f.step(until_global_ends);
        assert!(!f.world.silenced(f.foe));
        assert!(!f.has_modifier(f.foe, |held| held.kind.effect_id()
            == EffectId::ARCANE_CURSE
            && held.inflictor == Some(Inflictor::Ability(AbilityId::GLOBAL_SILENCE))));
        assert!(
            f.has_effect(f.foe, EffectId::ARCANE_CURSE),
            "the direct curse survives"
        );
    }
}

#[test]
fn last_word_triggers_when_dismember_finishes() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 120);
    f.set_level_and_skills(f.hero, 7, [0, 0, 1, 1, 0]);
    f.set_level_and_skills(f.foe, 6, [0, 0, 0, 1, 1]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    f.cast(1, 3, Target::Unit(wire_id(f.hero)));
    for _ in 0..30 {
        if f.world.is_channelling(f.foe) {
            break;
        }
        f.step(1);
    }
    assert!(f.world.is_channelling(f.foe));
    assert!(f.has_effect(f.foe, EffectId::LAST_WORD));
    assert!(!f.has_effect(f.foe, EffectId::LAST_WORD_SILENCE));
    for _ in 0..100 {
        if !f.world.is_channelling(f.foe) {
            break;
        }
        f.step(1);
    }
    assert!(!f.world.is_channelling(f.foe));
    assert!(!f.has_effect(f.foe, EffectId::LAST_WORD));
    assert!(f.has_effect(f.foe, EffectId::LAST_WORD_SILENCE));
}

#[test]
fn reflected_last_word_checks_spell_block_and_preserves_the_applied_level() {
    for spell_block in [true, false] {
        let mut f = HeroTestFixture::new(HeroId::SILENCER, 350);
        f.set_level_and_skills(f.hero, 7, [0, 0, 4, 1, 0]);
        f.world.put_modifier(
            f.foe,
            Modifier::new(ModifierKind::EchoShell, Some(f.foe), None, Some(120)),
        );
        if spell_block {
            give_spell_block(&mut f.world, f.hero);
        }
        assert!(
            f.world
                .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
        );
        assert!(f.has_effect(f.foe, EffectId::LAST_WORD));
        assert_eq!(f.has_effect(f.hero, EffectId::LAST_WORD), !spell_block);
        if spell_block {
            assert!(
                f.world
                    .abilities
                    .get(f.hero)
                    .unwrap()
                    .slots
                    .last()
                    .unwrap()
                    .cooldown
                    > 0
            );
        } else {
            assert_eq!(f.world.carried_level(f.foe, AbilityId::LAST_WORD), 0);
            f.world.trigger_last_word_on_cast(f.hero);
            assert!(f.has_modifier(f.hero, |held| held.kind.effect_id()
                == EffectId::LAST_WORD_SILENCE
                && held.ticks_total == Some(rules::TICKS_PER_SECOND * 6)));
        }
    }
}

#[test]
fn last_word_vision_follows_the_enchantment_without_revealing_invisibility() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 350);
    f.set_level_and_skills(f.hero, 7, [0, 0, 4, 1, 0]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    f.world.all_vision = false;
    let remote = f.mid + Vec2::from_ints(3100, 0);
    f.world.transform.get_mut(f.foe).unwrap().pos = remote;
    f.world.refresh_sight();
    assert!(f.world.can_see_point(Team::Radiant, remote));
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SHADOW_BLADE_INVIS,
                delta: StatDelta::ZERO,
                flags: ModFlags::INVISIBLE,
                stackable: false,
            },
            None,
            None,
            None,
        ),
    );
    f.world.settle();
    assert!(!f.world.shows(Team::Radiant, f.foe));
    f.world.dispel(
        f.foe,
        crate::game::Dispel::Debuffs,
        crate::game::DispelPower::Basic,
    );
    f.world.settle();
    assert!(!f.world.can_see_point(Team::Radiant, remote));
}

fn queue_glaive(f: &mut HeroTestFixture, damage: i32, bounce_left: u8) {
    let mut hit = Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        damage,
        DamageKind::Physical,
        rules::NOMINAL_BP,
    );
    hit.attack = true;
    hit.spell = false;
    hit.effect = HitEffect::GlaivesOfWisdom {
        level: 0,
        bounce_left,
    };
    f.world.hits.push_back(hit);
}

#[test]
fn glaives_bounce_from_lethal_hits_and_requires_the_bounce_to_land() {
    for (evasion, ethereal) in [(0, false), (100, false), (0, true)] {
        let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
        grant_shard(&mut f.world, f.hero);
        let extra = f.spawn_seated(2, Team::Dire, HeroId::LION, (500, 0));
        let extra_int = intelligence(&f, extra);
        f.world.put_modifier(
            extra,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::GLAIVES_INT_BUFF,
                    delta: StatDelta {
                        evasion_pct: evasion,
                        ..StatDelta::ZERO
                    },
                    flags: if ethereal {
                        ModFlags::ETHEREAL
                    } else {
                        ModFlags::NONE
                    },
                    stackable: false,
                },
                None,
                None,
                None,
            ),
        );
        f.world.settle();
        queue_glaive(&mut f, 10_000, 1);
        f.step(1);
        assert!(!f.world.alive(f.foe));
        let caster_int = intelligence(&f, f.hero);
        assert!(!f.has_effect(f.hero, EffectId::GLAIVES_INT_BUFF));
        assert_eq!(
            f.world.view_full().projectiles.len(),
            usize::from(!ethereal)
        );
        let events: Vec<_> = (0..10).flat_map(|_| f.world.step()).collect();
        if evasion > 0 {
            assert!(events.iter().any(
                |e| matches!(e.kind(), EventKind::Missed { target, .. } if target == wire_id(extra))
            ));
        }
        let transferred = if evasion > 0 || ethereal { 0 } else { 4 };
        assert_eq!(intelligence(&f, extra), extra_int - transferred);
        assert_eq!(intelligence(&f, f.hero), caster_int + transferred);
    }
}

#[test]
fn glaives_intelligence_activates_as_a_pair_and_each_hit_expires_independently() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 300);
    let before = [intelligence(&f, f.hero), intelligence(&f, f.foe)];
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(30)),
    );
    queue_glaive(&mut f, 1, 0);
    f.step(1);
    assert_eq!([intelligence(&f, f.hero), intelligence(&f, f.foe)], before);
    f.step(29);
    assert_eq!(
        [intelligence(&f, f.hero), intelligence(&f, f.foe)],
        [before[0] + 2, before[1] - 2]
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(8)),
    );
    f.world.ensure_stats(f.foe);
    assert_eq!([intelligence(&f, f.hero), intelligence(&f, f.foe)], before);
    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Consumed, |held| {
            held.kind == ModifierKind::SpellImmunity
        });
    f.world.ensure_stats(f.foe);
    assert_eq!(
        [intelligence(&f, f.hero), intelligence(&f, f.foe)],
        [before[0] + 2, before[1] - 2]
    );

    queue_glaive(&mut f, 1, 0);
    f.step(1);
    assert_eq!(
        [intelligence(&f, f.hero), intelligence(&f, f.foe)],
        [before[0] + 4, before[1] - 4]
    );
    f.step(270);
    assert_eq!(
        [intelligence(&f, f.hero), intelligence(&f, f.foe)],
        [before[0] + 2, before[1] - 2]
    );
    f.world.kill_by_hp_removal(f.hero, f.foe);
    // This real kill awards one permanent INT. Neither side keeps the remaining temporary transfer.
    assert_eq!(
        [intelligence(&f, f.hero), intelligence(&f, f.foe)],
        [before[0] + 1, before[1] - 1]
    );
    assert!(!f.has_effect(f.hero, EffectId::GLAIVES_INT_BUFF));
}

fn activate_black_king_bar(f: &mut HeroTestFixture, target: Entity) {
    give_item_key(&mut f.world, target, 0, "item_black_king_bar");
    f.world.fill_pools(target);
    assert!(f.world.begin_item(target, 0, Target::None));
    f.world.ensure_stats(target);
    assert!(f.world.is_debuff_immune(target));
}

fn assert_last_word_damage_through_bkb(
    f: &HeroTestFixture,
    target: Entity,
    events: &[crate::game::Event],
) {
    let stats = stats_of(&f.world, target);
    let diff = (intelligence(f, f.hero) - intelligence(f, target)).max(0);
    let raw = 240 + diff * 5 / 2;
    let reduced = super::hero_harness::reported_damage(
        raw,
        DamageKind::Magical,
        stats.armor,
        stats.magic_resist_bp,
    );
    assert!(reduced > 0 && reduced < raw);
    let hits: Vec<_> = events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: victim,
                kind,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::LAST_WORD)),
                ..
            } if victim == wire_id(target) => Some((kind, amount)),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [(DamageKind::Magical, reduced)]);
    assert!(f.world.is_debuff_immune(target));
    assert!(f.has_effect(target, EffectId::LAST_WORD_SILENCE));
    assert!(!f.world.silenced(target));
}

#[test]
fn last_word_aoe_enchants_bkb_targets_and_deals_magical_damage_on_expiry() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    f.set_level_and_skills(f.hero, 20, [0, 0, 4, 1, 0]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(4)));
    let secondary = f.spawn_seated(2, Team::Dire, HeroId::LION, (450, 160));
    activate_black_king_bar(&mut f, secondary);

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(secondary, EffectId::LAST_WORD));
    assert_eq!(stats_of(&f.world, secondary).vision_grant, None);
    let events: Vec<_> = (0..4 * rules::TICKS_PER_SECOND)
        .flat_map(|_| f.world.step())
        .collect();
    assert!(!f.has_effect(secondary, EffectId::LAST_WORD));
    assert_last_word_damage_through_bkb(&f, secondary, &events);

    f.step(5 * rules::TICKS_PER_SECOND);
    assert!(
        f.world.silenced(secondary),
        "the remaining silence activates once BKB ends"
    );
}

#[test]
fn last_word_consumed_by_a_spell_cast_deals_magical_damage_through_bkb() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    f.set_level_and_skills(f.hero, 7, [0, 0, 4, 1, 0]);
    f.set_level_and_skills(f.foe, 7, [1, 0, 0, 0, 1]);
    let foe = f.foe;
    activate_black_king_bar(&mut f, foe);

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(foe)))
    );
    assert!(f.has_effect(foe, EffectId::LAST_WORD));
    let aim = f.pos(foe) + Vec2::from_ints(0, 400);
    assert!(f.world.begin_ability(foe, AbilitySlot(0), Target::Pos(aim)));
    assert!(!f.has_effect(foe, EffectId::LAST_WORD));
    let events = f.world.step();
    assert_last_word_damage_through_bkb(&f, foe, &events);
}

#[test]
fn global_silence_silences_cyclone_bkb_and_fog_while_skipping_out_of_world() {
    let mut f = HeroTestFixture::new(HeroId::SILENCER, 400);
    f.world.all_vision = false;
    f.set_level_and_skills(f.hero, 18, [4, 1, 1, 1, 3]);
    grant_scepter(&mut f.world, f.hero);
    f.world.fill_pools(f.hero);

    give_item_key(&mut f.world, f.hero, 0, "item_cyclone");
    assert!(f.world.begin_item(f.hero, 0, Target::Unit(wire_id(f.foe))));
    assert!(f.world.is_cycloned(f.foe));
    assert!(stats_of(&f.world, f.foe).invulnerable);
    assert!(!f.world.is_out_of_world(f.foe));

    let bkb_foe = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 0));
    activate_black_king_bar(&mut f, bkb_foe);

    let fog_foe = f.spawn_seated(3, Team::Dire, HeroId::AXE, (3000, 0));
    f.world.refresh_sight();
    assert!(!f.world.shows(Team::Radiant, fog_foe));

    let void = f.spawn_seated(4, Team::Dire, HeroId::VOID_SPIRIT, (480, 0));
    assert!(f.world.cast_dissimilate(void, 0));
    assert!(f.world.is_out_of_world(void));

    let puck = f.spawn_seated(5, Team::Dire, HeroId::PUCK, (500, 0));
    f.set_level_and_skills(puck, 6, [1, 1, 4, 1]);
    assert!(f.world.begin_ability(puck, AbilitySlot(2), Target::None));
    assert!(f.world.is_out_of_world(puck));

    let od = f.spawn_seated(6, Team::Radiant, HeroId::OBSIDIAN_DESTROYER, (200, 0));
    f.set_level_and_skills(od, 6, [1, 4, 1, 1]);
    let astral_foe = f.spawn_seated(7, Team::Dire, HeroId::LINA, (520, 0));
    f.world.refresh_sight();
    assert!(
        f.world
            .cast_astral_imprisonment(od, 0, Target::Unit(wire_id(astral_foe)))
    );
    assert!(f.world.is_out_of_world(astral_foe));

    assert!(f.world.begin_ability(f.hero, AbilitySlot(4), Target::None));
    for silenced in [f.foe, bkb_foe, fog_foe] {
        assert!(f.has_effect(silenced, EffectId::GLOBAL_SILENCE));
    }
    for banished in [void, puck, astral_foe] {
        assert!(!f.has_effect(banished, EffectId::GLOBAL_SILENCE));
        assert!(!f.has_effect(banished, EffectId::ARCANE_CURSE));
    }

    f.step(130);
    assert!(f.has_effect(f.foe, EffectId::GLOBAL_SILENCE));
    for banished in [void, puck, astral_foe] {
        assert!(!f.has_effect(banished, EffectId::GLOBAL_SILENCE));
    }
}

/// A Silencer that has just put an Arcane Curse on a Pudge, on open ground of a two-seat match.
fn a_cursed_pudge() -> (crate::game::World, crate::game::MatchConfig, Entity) {
    let mut config = super::support::config_on(bota_proto::MapId(1));
    config.picks = [
        (0, Team::Radiant, HeroId::SILENCER),
        (1, Team::Dire, HeroId::PUDGE),
    ]
    .map(|(slot, team, hero)| bota_proto::Pick {
        slot: bota_proto::SlotId(slot),
        team,
        hero,
    })
    .to_vec();
    let mut world = crate::game::World::for_match(&config, config.rng());
    let silencer = world.seats[0].unit.expect("Silencer stood up");
    let foe = world.seats[1].unit.expect("Pudge stood up");
    let spot = super::support::an_empty_spot(&world);
    let at = spot + Vec2::from_ints(400, 0);
    world.transform.get_mut(silencer).expect("a body").pos = spot;
    world.transform.get_mut(foe).expect("a body").pos = at;
    super::hero_harness::set_level_and_skills(&mut world, silencer, 7, [4, 1, 1, 1, 1]);
    world.settle();
    assert!(world.begin_ability(silencer, AbilitySlot(0), Target::Pos(at)));
    super::support::run(&mut world, 2);
    (world, config, foe)
}

fn arcane_curse_on(world: &crate::game::World, foe: Entity) -> Modifier {
    world
        .modifiers
        .get(foe)
        .and_then(|m| {
            m.active()
                .find(|h| h.kind.effect_id() == EffectId::ARCANE_CURSE)
                .copied()
        })
        .expect("Pudge is cursed")
}

/// An Arcane Curse its target lengthens by casting reports a full length that grew with it, so a
/// client keeps accepting the views that show it (a curse with more time left than its full length
/// once ended every client session watching it).
#[test]
fn an_arcane_curse_its_target_lengthens_stays_within_its_full_length_for_clients() {
    let (mut world, config, foe) = a_cursed_pudge();
    let applied = arcane_curse_on(&world, foe);
    world.extend_arcane_curse_on_cast(foe);
    world.extend_arcane_curse_on_cast(foe);
    let lengthened = arcane_curse_on(&world, foe);
    assert_eq!(
        lengthened.ticks_left,
        applied.ticks_left.map(|left| left + 120)
    );
    assert_eq!(
        lengthened.ticks_total,
        applied.ticks_total.map(|total| total + 120)
    );
    let statics = bota_client_core::MatchStatic::new(&config.info()).expect("match metadata");
    let mut client = bota_client_core::ClientSession::spectator(
        statics,
        bota_client_core::SessionOptions {
            ack: bota_client_core::AckPolicy::Never,
            ..bota_client_core::SessionOptions::default()
        },
    );
    for _ in 0..3 {
        let view = world.view_full();
        let shown = view
            .unit(wire_id(foe))
            .and_then(|unit| unit.effects.iter().find(|e| e.id == EffectId::ARCANE_CURSE))
            .expect("the curse is shown");
        assert!(
            shown.ticks_left > Some(180),
            "the curse outlasts its first length"
        );
        assert!(shown.ticks_left <= shown.ticks_total);
        client
            .ingest_snapshot(view, &mut ())
            .expect("a client accepts the lengthened curse");
        world.step();
    }
}
