//! The world fingerprint and the match randomness it covers.

use crate::game::{MatchRng, PseudoRandom, Purpose, World};
use bota_proto::{Fixed, Team};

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
        ModifierKind::Warcry {
            armor: 5,
            move_pct: 6,
            undispellable: false,
        },
        ModifierKind::WarcryBarrier { left: 350 },
        ModifierKind::GodsStrength {
            damage_pct: 110,
            slow_resist_pct: 40,
        },
        ModifierKind::WrathOfGod,
        ModifierKind::StormboltHide,
        ModifierKind::Hexed {
            movespeed: 120,
            effect: EffectId::LION_VOODOO,
        },
        ModifierKind::EarthSpikeStun {
            damage: 80,
            damage_amp_bp: 10_000,
            land_at: 15,
        },
        ModifierKind::ManaDrain {
            move_pct: 20,
            ally: false,
        },
        ModifierKind::ManaDrainImmunity {
            magic_resist_pct: 60,
        },
        ModifierKind::FingerOfDeathDelay {
            damage: 570,
            damage_amp_bp: 10_000,
            splash_radius: 0,
            grace_ticks: 90,
        },
        ModifierKind::FingerOfDeathGrace,
        ModifierKind::FingerOfDeathKillCounter { count: 1 },
        ModifierKind::FingerPunch {
            level: 0,
            cleave_pct: 25,
        },
        ModifierKind::ToHellAndBackBuff { debuff_amp_pct: 20 },
        ModifierKind::ToHellAndBackRespawnBuff { spell_amp_pct: 15 },
        ModifierKind::ShadowStrike {
            slow_pct: 25,
            tick_damage: 25,
            interval_ticks: 90,
            since: 1,
            scepter_scream: false,
            damage_amp_bp: 10_000,
        },
        ModifierKind::SonicWaveDamage {
            total_damage: 325,
            tick_rate_ticks: 3,
            total_beats: 14,
            beats_done: 0,
            since: 1,
            damage_amp_bp: 10_000,
        },
        ModifierKind::SonicWaveKnockback {
            dir_x_milli: 1000,
            dir_y_milli: 0,
            distance: 350,
            total_ticks: 42,
            step_done: 0,
        },
        ModifierKind::Succubus,
        ModifierKind::Taunted {
            effect: bota_proto::EffectId::BERSERKERS_CALL,
        },
        ModifierKind::BerserkersCallArmor { armor: 12 },
        ModifierKind::BattleHunger {
            tick_damage: 6,
            slow_pct: 16,
            since: 1,
            damage_amp_bp: 10_000,
            facing_away: false,
            stacks_independently: false,
        },
        ModifierKind::BattleHungerSelfMoveSpeed { pct: 8 },
        ModifierKind::CounterHelix {
            count: 1,
            ready_tick: 0,
        },
        ModifierKind::CounterHelixDamageReduction { stacks: 1 },
        ModifierKind::CullingBladeBoost {
            armor: 10,
            move_pct: 25,
        },
        ModifierKind::CullingBladePermanent { count: 1 },
        ModifierKind::OneManArmy { linger_ticks: 90 },
        ModifierKind::VoodooRestorationAura { level: 0, since: 1 },
        ModifierKind::VoodooRestorationHeal,
        ModifierKind::Maledict {
            dps: 18,
            burst_pct: 16,
            start_hp: 600,
            burst_interval: 120,
            bursts_done: 0,
            total_bursts: 3,
            since: 1,
            damage_amp_bp: 10_000,
            spread_on_death: false,
            spread_pct: 0,
            spread_radius: 0,
        },
        ModifierKind::VoodooSwitcheroo,
        ModifierKind::GrisGrisCounter { gold: 5, since: 1 },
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
            | ModifierKind::Swallowed { .. }
            | ModifierKind::Warcry { .. }
            | ModifierKind::WarcryBarrier { .. }
            | ModifierKind::GodsStrength { .. }
            | ModifierKind::WrathOfGod
            | ModifierKind::StormboltHide
            | ModifierKind::Hexed { .. }
            | ModifierKind::EarthSpikeStun { .. }
            | ModifierKind::ManaDrain { .. }
            | ModifierKind::ManaDrainImmunity { .. }
            | ModifierKind::FingerOfDeathDelay { .. }
            | ModifierKind::FingerOfDeathGrace
            | ModifierKind::FingerOfDeathKillCounter { .. }
            | ModifierKind::FingerPunch { .. }
            | ModifierKind::ToHellAndBackBuff { .. }
            | ModifierKind::ToHellAndBackRespawnBuff { .. }
            | ModifierKind::ShadowStrike { .. }
            | ModifierKind::SonicWaveDamage { .. }
            | ModifierKind::SonicWaveKnockback { .. }
            | ModifierKind::Succubus
            | ModifierKind::Taunted { .. }
            | ModifierKind::BerserkersCallArmor { .. }
            | ModifierKind::BattleHunger { .. }
            | ModifierKind::BattleHungerSelfMoveSpeed { .. }
            | ModifierKind::CounterHelix { .. }
            | ModifierKind::CounterHelixDamageReduction { .. }
            | ModifierKind::CullingBladeBoost { .. }
            | ModifierKind::CullingBladePermanent { .. }
            | ModifierKind::OneManArmy { .. }
            | ModifierKind::VoodooRestorationAura { .. }
            | ModifierKind::VoodooRestorationHeal
            | ModifierKind::Maledict { .. }
            | ModifierKind::VoodooSwitcheroo
            | ModifierKind::GrisGrisCounter { .. } => {}
        }
        let tag = crate::game::hash::modifier_hash_tag(kind);
        assert!(
            tags.insert(tag),
            "duplicate ModifierKind hash tag {tag} for {kind:?}"
        );
    }
    assert_eq!(tags.len(), all.len());
}
