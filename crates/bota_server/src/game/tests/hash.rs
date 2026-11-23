//! The world fingerprint and the match randomness it covers.

use crate::game::{MatchRng, PseudoRandom, Purpose, World};
use bota_proto::{Fixed, Team, Vec2};

use super::support::*;

#[test]
fn global_random_streams_advance_between_draws() {
    let mut rng = MatchRng::new(&[7; 32], 11);
    let first = rng.global(Purpose::Wave).next_u32();
    let second = rng.global(Purpose::Wave).next_u32();

    assert_ne!(
        first, second,
        "a global stream must not restart for every draw"
    );
}

#[test]
fn world_hash_changes_when_hidden_random_state_advances() {
    let mut world = World::new();
    let before = world.hash();

    world.rng.global(Purpose::Wave).next_u32();

    assert_ne!(world.hash(), before);
}

#[test]
fn world_hash_changes_when_an_evasion_sequence_advances() {
    let mut world = World::new();
    let entity = world.spawn();
    let stream = world
        .rng
        .for_unit(Purpose::Evasion, crate::game::wire_id(entity), 1);
    world.prd.insert(
        entity,
        crate::game::PrdBank {
            evasion: Some(PseudoRandom::new(stream)),
            ..Default::default()
        },
    );
    let before = world.hash();

    world
        .prd
        .get_mut(entity)
        .and_then(|bank| bank.evasion.as_mut())
        .expect("sequence")
        .roll(bota_core::rules::UPHILL_MISS);

    assert_ne!(world.hash(), before);
}

#[test]
fn world_hash_includes_projectile_uphill_state() {
    let level = world_with_projectile_uphill_state(1, true);
    let higher_launch = world_with_projectile_uphill_state(2, true);
    let cannot_miss = world_with_projectile_uphill_state(1, false);

    assert_ne!(level.hash(), higher_launch.hash());
    assert_ne!(level.hash(), cannot_miss.hash());
}

#[test]
fn the_fingerprint_moves_when_the_world_does() {
    let mut world = World::for_match(&config(), config().rng());
    let before = world.hash();
    world.step();
    assert_ne!(before, world.hash(), "a tick is a change");
    let creep = a_creep_at(&mut world, Team::Dire, Vec2::from_ints(9000, 9216));
    let with = world.hash();
    if let Some(health) = world.health.get_mut(creep) {
        health.hp -= Fixed::ONE;
    }
    assert_ne!(with, world.hash(), "so is a point of health");
}

#[test]
fn modifier_kind_hash_tags_do_not_collide() {
    use std::collections::HashSet;

    use bota_core::{Control, ItemPotency, ModifierKind, NeutralAbility};
    use bota_proto::{DamageKind, EffectId, ItemId};

    let all = [
        ModifierKind::Mending {
            per_tick: Fixed::ZERO,
            breaks: false,
        },
        ModifierKind::Clarity {
            per_tick: Fixed::ZERO,
            breaks: false,
        },
        ModifierKind::Fountain {
            hp_pct: 0,
            mana_pct: 0,
        },
        ModifierKind::Stunned,
        ModifierKind::Slowed { pct: 0 },
        ModifierKind::Burning {
            amount: 0,
            kind: DamageKind::Magical,
            lethal: false,
        },
        ModifierKind::Hastened { pct: 0 },
        ModifierKind::Shielded,
        ModifierKind::Phased,
        ModifierKind::ArmorBroken {
            armor: Fixed::ZERO,
            magic_pct: 0,
        },
        ModifierKind::Shadowraze {
            stacks: 0,
            slow_pct: 0,
        },
        ModifierKind::Guarded {
            armor: 0,
            hp_per_second: 0,
        },
        ModifierKind::Inspired {
            hp_per_second: 0,
            magic_resist_pct: 0,
        },
        ModifierKind::Rot { level: 0, since: 0 },
        ModifierKind::Feared,
        ModifierKind::MagicBroken { pct: 0 },
        ModifierKind::BloodGrenade { since: 0 },
        ModifierKind::Rooted,
        ModifierKind::Disarmed,
        ModifierKind::Broken,
        ModifierKind::Spell {
            ability: NeutralAbility::TimeWarpAura,
            level: 1,
            amount: 0,
        },
        ModifierKind::Dismembered {
            level: 1,
            bites: 1,
            channel_ms: 0,
        },
        ModifierKind::MeatShield { amount: 0 },
        ModifierKind::BackdoorProtection,
        ModifierKind::Fortified,
        ModifierKind::FleshHeap { count: 0 },
        ModifierKind::Souls { count: 0 },
        ModifierKind::Feasting { level: 1, souls: 0 },
        ModifierKind::FeastLinger { souls: 0 },
        ModifierKind::TimedLife,
        ModifierKind::NeutralUpgrade { count: 0 },
        ModifierKind::Rotting {
            level: 1,
            slow_pct: 0,
            regen_cut_pct: 0,
            since: 0,
        },
        ModifierKind::Illusion,
        ModifierKind::Haste { pct: 0 },
        ModifierKind::Flying,
        ModifierKind::FountainInvulnerable,
        ModifierKind::FountainPassive,
        ModifierKind::FountainDamage { stacks: 0 },
        ModifierKind::VisionGrant {
            side: Team::Radiant,
            day: 0,
            night: 0,
        },
        ModifierKind::LampOff,
        ModifierKind::CaptureGuard,
        ModifierKind::ShrineReady,
        ModifierKind::RuneHaste,
        ModifierKind::RuneAmplifyDamage,
        ModifierKind::RuneArcane,
        ModifierKind::RuneRegeneration { damped: 0 },
        ModifierKind::RuneInvisibility,
        ModifierKind::RuneShield { left: 0 },
        ModifierKind::BottleRegeneration {
            hp_per_tick: 0,
            mana_per_tick: 0,
        },
        ModifierKind::Laid {
            item: ItemId(1),
            since: 2,
            potency: ItemPotency::FULL,
        },
        ModifierKind::Ethereal { pct: 40 },
        ModifierKind::Control {
            control: Control::Stun,
            effect: EffectId(0),
        },
        ModifierKind::DelayedSpell {
            ability: NeutralAbility::TimeWarpAura,
            level: 1,
        },
        ModifierKind::AuraEmitter {
            ability: NeutralAbility::TimeWarpAura,
            level: 1,
        },
        ModifierKind::Journey {
            ability: NeutralAbility::TimeWarpAura,
            stops: 0,
            throws: 0,
        },
        ModifierKind::HookFollowthrough,
        ModifierKind::TwinGateActive,
        ModifierKind::BonusArmor {
            armor: Fixed::ZERO,
            effect: EffectId(0),
        },
        ModifierKind::Recovery {
            health_pct: 1,
            mana_pct: 2,
        },
        ModifierKind::ItemBuff {
            item: ItemId(1),
            index: 0,
            amount: 0,
            since: 0,
        },
        ModifierKind::SpellImmunity,
        ModifierKind::RuneDisguise,
        ModifierKind::Swallowed { lock_ticks: 0 },
    ];
    let mut tags = HashSet::new();
    for kind in &all {
        // Exhaustive match (no `_`) guarantees any new ModifierKind variant is added to `all`.
        match kind {
            ModifierKind::Mending { .. }
            | ModifierKind::Clarity { .. }
            | ModifierKind::Fountain { .. }
            | ModifierKind::Stunned
            | ModifierKind::Slowed { .. }
            | ModifierKind::Burning { .. }
            | ModifierKind::Hastened { .. }
            | ModifierKind::Shielded
            | ModifierKind::Phased
            | ModifierKind::ArmorBroken { .. }
            | ModifierKind::Shadowraze { .. }
            | ModifierKind::Guarded { .. }
            | ModifierKind::Inspired { .. }
            | ModifierKind::Rot { .. }
            | ModifierKind::Feared
            | ModifierKind::MagicBroken { .. }
            | ModifierKind::BloodGrenade { .. }
            | ModifierKind::Rooted
            | ModifierKind::Disarmed
            | ModifierKind::Broken
            | ModifierKind::Spell { .. }
            | ModifierKind::Dismembered { .. }
            | ModifierKind::MeatShield { .. }
            | ModifierKind::BackdoorProtection
            | ModifierKind::Fortified
            | ModifierKind::FleshHeap { .. }
            | ModifierKind::Souls { .. }
            | ModifierKind::Feasting { .. }
            | ModifierKind::FeastLinger { .. }
            | ModifierKind::TimedLife
            | ModifierKind::NeutralUpgrade { .. }
            | ModifierKind::Rotting { .. }
            | ModifierKind::Illusion
            | ModifierKind::Haste { .. }
            | ModifierKind::Flying
            | ModifierKind::FountainInvulnerable
            | ModifierKind::FountainPassive
            | ModifierKind::FountainDamage { .. }
            | ModifierKind::VisionGrant { .. }
            | ModifierKind::LampOff
            | ModifierKind::CaptureGuard
            | ModifierKind::ShrineReady
            | ModifierKind::RuneHaste
            | ModifierKind::RuneAmplifyDamage
            | ModifierKind::RuneArcane
            | ModifierKind::RuneRegeneration { .. }
            | ModifierKind::RuneInvisibility
            | ModifierKind::RuneShield { .. }
            | ModifierKind::BottleRegeneration { .. }
            | ModifierKind::Laid { .. }
            | ModifierKind::Ethereal { .. }
            | ModifierKind::Control { .. }
            | ModifierKind::DelayedSpell { .. }
            | ModifierKind::AuraEmitter { .. }
            | ModifierKind::Journey { .. }
            | ModifierKind::HookFollowthrough
            | ModifierKind::TwinGateActive
            | ModifierKind::BonusArmor { .. }
            | ModifierKind::Recovery { .. }
            | ModifierKind::ItemBuff { .. }
            | ModifierKind::SpellImmunity
            | ModifierKind::RuneDisguise
            | ModifierKind::Swallowed { .. } => {}
        }
        let tag = crate::game::hash::modifier_hash_tag(kind);
        assert!(
            tags.insert(tag),
            "duplicate ModifierKind hash tag {tag} for {kind:?}"
        );
    }
    assert_eq!(tags.len(), all.len());
}
