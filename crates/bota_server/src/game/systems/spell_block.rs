//! One absorption path for cast-time and projectile-impact spell blocks.
use super::applied::cooldown_after;
use crate::game::{AbilityBook, Entity, Modifiers, Stats, Table, World};
use bota_core::heroes::chaos_knight::data::CHAOS_KNIGHT_REALITY_RIFT_V as RIFT_V;
use bota_core::{NeutralAbility, ReflectPolicy, Spell, ability_cooldown, rules};
use bota_proto::{AbilityId, Target, Team};

#[derive(Clone, Copy, Debug)]
pub struct BlockActivation {
    pub unit: Entity,
    pub ability: AbilityId,
}

/// Called only for a living, non-invulnerable target and an eligible spell.
/// Allegiance belongs to the spell's launch, independently of the source's lifetime.
pub(crate) fn absorb(
    target: Entity,
    from: Team,
    abilities: &mut Table<AbilityBook>,
    stats: &Table<Stats>,
    modifiers: &Table<Modifiers>,
    teams: &Table<Team>,
    free: bool,
) -> Option<BlockActivation> {
    if teams.get(target).is_none_or(|side| *side == from) {
        return None;
    }
    let broken = modifiers.get(target).is_some_and(crate::game::has_break);
    let book = abilities.get_mut(target)?;
    for state in &mut book.slots {
        if state.level == 0 || state.cooldown > 0 {
            continue;
        }
        let Some(ability) = NeutralAbility::of(state.id) else {
            continue;
        };
        let Spell::Block { breakable, .. } = ability.spell() else {
            continue;
        };
        if *breakable && broken {
            continue;
        }
        let rate = stats
            .get(target)
            .map_or(rules::NOMINAL_BP, |s| s.cooldown_rate_bp);
        state.cooldown = if free {
            0
        } else {
            cooldown_after(ability_cooldown(state.id, state.level), rate)
        };
        return Some(BlockActivation {
            unit: target,
            ability: state.id,
        });
    }
    None
}

#[derive(Clone, Copy)]
pub(crate) struct SpellReflection {
    pub target: Entity,
    pub side: Team,
    pub counterspell: bool,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SpellShield {
    pub blocked: bool,
    pub reflection: Option<SpellReflection>,
}

impl World {
    pub(crate) fn spell_reflection(
        &self,
        caster: Entity,
        target: Entity,
        source_team: Team,
        policy: ReflectPolicy,
        reflected: bool,
    ) -> Option<SpellReflection> {
        let side = self
            .team
            .get(target)
            .copied()
            .filter(|&team| team != source_team)?;
        (policy == ReflectPolicy::Reflect
            && !reflected
            && !self.item_wave_c.reflecting
            && self.alive(caster)
            && self.alive(target)
            && self.has_echo_shell(target))
        .then(|| SpellReflection {
            target,
            side,
            counterspell: self.has_effect(target, bota_proto::EffectId::COUNTERSPELL),
        })
    }

    /// Resolves one hostile spell against the target's shields. The caller applies any return
    /// cast at its own cast or impact phase.
    pub(crate) fn resolve_spell_shield(
        &mut self,
        caster: Entity,
        target: Entity,
        source_team: Team,
        policy: ReflectPolicy,
        reflected: bool,
    ) -> SpellShield {
        let reflection = self.spell_reflection(caster, target, source_team, policy, reflected);
        let blocked = (policy == ReflectPolicy::BlockOnly
            && self
                .team
                .get(target)
                .is_some_and(|&team| team != source_team)
            && self.has_echo_shell(target))
            || self.try_spell_block(target, source_team);
        SpellShield {
            blocked,
            reflection,
        }
    }

    /// None means the target is no longer eligible at its cast point.
    pub(crate) fn block_cast_target(
        &mut self,
        caster: Entity,
        def: &bota_core::AbilityDef,
        target: Target,
    ) -> Option<SpellShield> {
        let ability = def.id;
        if !self.alive(caster) {
            return None;
        }
        let side = *self.team.get(caster)?;
        if matches!(ability, AbilityId::BOULDER_SMASH | AbilityId::PETRIFY) {
            return Some(
                self.earth_spirit_spell_block(caster, ability, target)?
                    .map_or_else(SpellShield::default, |on| {
                        self.resolve_spell_shield(caster, on, side, def.reflect, false)
                    }),
            );
        }
        let id = match target {
            Target::Unit(id) | Target::VectorUnit { unit: id, .. } => id,
            _ => {
                return bota_core::ability_aimed_right(def, &target)
                    .then_some(SpellShield::default());
            }
        };
        let on = self.of_wire(id)?;
        if self.rune.contains(on) && def.behavior.has(bota_core::Behavior::RUNE_TARGET) {
            return Some(SpellShield::default());
        }
        if !self.alive(on)
            || self.is_escape_boxed(on)
            || (ability == AbilityId::SUNDER && self.sunder_target_immune(on))
        {
            return None;
        }
        let own = self.team.get(on) == Some(&side);
        if self.can_swallow_ally(caster, ability, on)
            || self.can_frostbite_own_clone(caster, ability, on)
            || self.can_target_own_ice_spire(caster, ability, on)
            || self.can_target_nether_ward(caster, ability, on)
            || (own
                && ability == AbilityId::ENCHANT
                && self.enchant_target_eligible(
                    caster,
                    on,
                    usize::from(
                        self.carried_level(caster, AbilityId::ENCHANT)
                            .saturating_sub(1),
                    ),
                ))
            || (own && ability == AbilityId::DOOM && on == caster && self.has_scepter(caster))
            || (own
                && on != caster
                && matches!(
                    ability,
                    AbilityId::MANA_DRAIN
                        | AbilityId::PHANTOM_STRIKE
                        | AbilityId::PLANAR_POCKET
                        | AbilityId::LIFE_DRAIN
                        | AbilityId::SUNDER
                ))
            || (own
                && matches!(
                    ability,
                    AbilityId::SHADOW_WORD
                        | AbilityId::ION_SHELL
                        | AbilityId::FORTUNES_END
                        | AbilityId::FATES_EDICT
                        | AbilityId::PURIFYING_FLAMES
                        | AbilityId::NETHER_SWAP
                        | AbilityId::DECREPIFY
                        | AbilityId::ASTRAL_IMPRISONMENT
                ))
        {
            return Some(SpellShield::default());
        }
        if ability == AbilityId::REALITY_RIFT
            && self.lv_int(caster, &RIFT_V.pierces_immunity, 0) == 0
            && (self.is_debuff_immune(on) || self.stats.get(on).is_some_and(|s| s.spell_immune))
        {
            return None;
        }
        let cast = self.validate_unit_cast(caster, ability, target, None, false)?;
        Some(self.resolve_spell_shield(caster, cast.target, side, def.reflect, false))
    }

    pub(crate) fn tell_ability_triggered(&mut self, caster: Entity, ability: AbilityId) {
        let commit = self.cast_commit(caster, ability, Target::None);
        self.tell_cast(commit, Some(self.carried_level(caster, ability)));
    }
}
