//! Shadow Demon (`npc_dota_hero_shadow_demon`): Disruption, Disseminate,
//! Shadow Poison (+ Release), Demonic Cleanse (Aghanim's Shard),
//! Demonic Purge, and Menace innate.

use dotaoss_core::heroes::shadow_demon::data::SHADOW_DEMON_MENACE_V;
use dotaoss_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, TargetClass, kind_def, rules,
};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Inflictor, UnitKind};

use super::hitting::HitCx;
use super::modifiers::resisted_with_amp;
use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{Dispel, HeroBodyRole, Hit, IdleState, Modifier, Stats, World};

/// Bounded DoS cap on concurrent Disruption banishments.
pub const MAX_DISRUPTIONS: usize = 16;
/// Bounded DoS cap on concurrent Disseminate links.
pub const MAX_DISSEMINATES: usize = 16;
/// Bounded DoS cap on concurrent Shadow Poison stack tracks.
pub const MAX_POISON_TRACKS: usize = 64;
/// Bounded DoS cap on concurrent Demonic Purge / Cleanse instances.
pub const MAX_DEMONIC_PURGES: usize = 32;

/// Active Disruption banishment waiting to spawn 2 illusions on expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DisruptionEntry {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    pub active: bool,
}

/// Active Disseminate damage-sharing link on a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DisseminateLink {
    pub caster: Entity,
    pub target: Entity,
    pub reflect_pct: i32,
    pub radius: i32,
}

/// Active Shadow Poison stack state on a victim for exponential burst detonation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShadowPoisonTrack {
    pub caster: Entity,
    pub victim: Entity,
    pub stacks: u8,
    pub stack_damage: i32,
    pub bonus_stack_damage: i32,
    pub max_multiply_stacks: u8,
}

/// Active Demonic Purge (enemy) or Demonic Cleanse (ally) instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DemonicPurgeEntry {
    pub caster: Entity,
    pub target: Entity,
    pub is_cleanse: bool,
    pub total_ticks: u16,
    pub ticks_left: u16,
    pub end_amount: i32,
    pub max_slow: i16,
    pub min_slow: i16,
    pub applies_break: bool,
    pub apply_poison: bool,
}

impl DemonicPurgeEntry {
    pub fn effect(self) -> Ef {
        Ef::SHADOW_DEMON_PURGE_SLOW
    }

    pub fn ability(self) -> Ab {
        if self.is_cleanse {
            Ab::DEMONIC_CLEANSE
        } else {
            Ab::DEMONIC_PURGE
        }
    }

    pub fn dispel(self) -> Dispel {
        if self.is_cleanse {
            Dispel::Debuffs
        } else {
            Dispel::Buffs
        }
    }

    pub fn modifier(self, delta: StatDelta) -> dotaoss_core::DeltaModifier {
        Mk::stat_mod(
            self.effect(),
            delta,
            ModFlags::BROKEN.when(self.applies_break),
        )
    }
}

/// Match-scoped Shadow Demon runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x6c)]
pub struct ShadowDemonState {
    pub disruptions: Vec<DisruptionEntry>,
    pub disseminates: Vec<DisseminateLink>,
    pub poison_tracks: Vec<ShadowPoisonTrack>,
    pub purges: Vec<DemonicPurgeEntry>,
}

impl HitCx<'_> {
    fn menace_owner(
        &self,
        blow: Hit,
        foe: bool,
        target_kind: Option<UnitKind>,
    ) -> Option<(Entity, Entity)> {
        if !blow.attack
            || blow.reflected
            || !foe
            || blow.inflictor() == Some(Inflictor::Ability(Ab::HEADSHOT))
        {
            return None;
        }
        let by = blow.source?;
        let target_ok = self
            .health
            .get(blow.target)
            .is_some_and(|h| h.hp > Fixed::ZERO)
            && target_kind.is_some_and(|k| {
                let d = kind_def(k);
                !d.structure && d.target_class != TargetClass::Ward
            });
        let source_ok = self.health.get(by).is_some_and(|h| h.hp > Fixed::ZERO)
            && !self.modifiers.get(by).is_some_and(crate::game::has_break);
        if !target_ok || !source_ok {
            return None;
        }
        let is_illusion = self.illusion.contains(by)
            || self
                .modifiers
                .get(by)
                .is_some_and(super::econ::wears_illusion);
        if is_illusion {
            let from_disruption = matches!(
                self.hero_body_role.get(by),
                Some(HeroBodyRole::Illusion {
                    source_ability: Ab::DISRUPTION,
                    ..
                })
            ) || self.modifiers.get(by).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.kind == Mk::Illusion
                        && held.inflictor == Some(Inflictor::Ability(Ab::DISRUPTION))
                })
            });
            if !from_disruption {
                return None;
            }
        }
        let owner = self.illusion.get(by).map_or(by, |il| il.owner());
        let has_menace = self.abilities.get(owner).is_some_and(|book| {
            book.active_entries()
                .any(|(_, slot)| slot.id == Ab::SHADOW_DEMON_MENACE && slot.level > 0)
        });
        has_menace.then_some((by, owner))
    }

    /// Applies Shadow Demon's Menace innate stack BEFORE the attacking hit resolves so even the
    /// first hit is amplified by its own stack.
    pub fn apply_shadow_demon_menace(
        &mut self,
        blow: Hit,
        stat: &mut Stats,
        foe: bool,
        target_kind: Option<UnitKind>,
        attacker_amp: i32,
    ) {
        let Some((by, owner)) = self.menace_owner(blow, foe, target_kind) else {
            return;
        };
        let hero_level = self.level.get(owner).map_or(1, |lvl| lvl.0);
        let values = |value: &dotaoss_core::Lv, rank: usize| {
            value.held_at_hero_level(rank, hero_level, |_| false)
        };
        let per_stack = World::effect_stat(
            Ef::SHADOW_DEMON_MENACE,
            &dotaoss_core::Laying::new(0, &values),
        )
        .delta;
        let per_stack_bp = per_stack.incoming_damage_bp;
        let dur = SHADOW_DEMON_MENACE_V.duration.at(0).secs().ticks().max(1);
        let Some(held) = self.modifiers.get(blow.target) else {
            return;
        };
        let old_stacks = held
            .active()
            .find_map(|m| match m.kind {
                Mk::Stacks { effect, stacks, .. } if effect == Ef::SHADOW_DEMON_MENACE => {
                    Some(stacks)
                }
                _ => None,
            })
            .unwrap_or(0);
        let new_stacks = old_stacks.saturating_add(1).min(255);
        let active = new_stacks > old_stacks && !crate::game::has_debuff_immunity(held);
        let menace = Mk::stacks_mod(
            Ef::SHADOW_DEMON_MENACE,
            CoreDispel::Unstated,
            new_stacks,
            255,
            per_stack,
        );
        let ticks = resisted_with_amp(Some(stat), menace.kind, dur, attacker_amp);
        self.modifiers.put_raw(
            blow.target,
            Modifier::from_delta(
                menace,
                Some(by),
                Some(Inflictor::Ability(Ab::SHADOW_DEMON_MENACE)),
                Some(ticks),
            ),
        );
        if active && per_stack_bp != 0 {
            let add_bp = self.illusion.get(blow.target).map_or(per_stack_bp, |il| {
                (i64::from(per_stack_bp) * i64::from(il.taken_bp) / i64::from(rules::NOMINAL_BP))
                    as i32
            });
            stat.damage_taken_bp = stat.damage_taken_bp.saturating_add(add_bp);
            if let Some(live) = self.stats.get_mut(blow.target) {
                live.damage_taken_bp = live.damage_taken_bp.saturating_add(add_bp);
            }
        }
    }
}

impl World {
    pub fn can_target_disrupted(&self, ability: Ab, target: Entity) -> bool {
        matches!(ability, Ab::DEMONIC_PURGE | Ab::DEMONIC_CLEANSE)
            && self.stats.get(target).is_some_and(|stats| stats.disrupted)
    }
    pub fn knows_disrupted_target(&self, caster: Entity, ability: Ab, target: Entity) -> bool {
        self.can_target_disrupted(ability, target)
            && self
                .shadow_demon
                .disruptions
                .iter()
                .any(|entry| entry.active && entry.caster == caster && entry.target == target)
    }
}
