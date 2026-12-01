//! One absorption path for cast-time and projectile-impact spell blocks.
use super::applied::cooldown_after;
use crate::game::{
    AbilityBook, Entity, Event, EventVisibility, Modifiers, Stats, Table, World, wire_id,
};
use bota_core::heroes::chaos_knight::data::CHAOS_KNIGHT_REALITY_RIFT_V as RIFT_V;
use bota_core::{NeutralAbility, Spell, ability_cooldown, ability_def, rules};
use bota_proto::{AbilityId, EventKind, Target, Team};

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

impl World {
    /// None means the target is no longer eligible at its cast point.
    pub(crate) fn block_cast_target(
        &mut self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> Option<bool> {
        if !self.alive(caster) {
            return None;
        }
        if ability == AbilityId::VOID && self.has_shard(caster) {
            return Some(false);
        }
        if ability == AbilityId::ELECTRIC_VORTEX && self.has_scepter(caster) {
            return matches!(target, Target::None | Target::Unit(_)).then_some(false);
        }
        if matches!(ability, AbilityId::BOULDER_SMASH | AbilityId::PETRIFY) {
            let on = self.earth_spirit_spell_block(caster, ability, target)?;
            let side = *self.team.get(caster)?;
            return Some(on.is_some_and(|unit| self.try_spell_block(unit, side)));
        }
        let def = ability_def(ability)?;
        let id = match target {
            Target::Unit(id) => id,
            Target::VectorUnit { unit, .. } if def.aim == bota_proto::Aim::Vector => unit,
            _ => {
                return ((matches!(target, Target::Pos(_)) && def.point_or_unit)
                    || (ability == AbilityId::SINISTER_GAZE && self.has_scepter(caster))
                    || (ability == AbilityId::COLD_FEET
                        && matches!(target, Target::Pos(_))
                        && self.lv_int(
                            caster,
                            &bota_core::heroes::ancient_apparition::data::ANCIENT_APPARITION_COLD_FEET_V
                                .area_of_effect,
                            0,
                        ) > 0))
                .then_some(false);
            }
        };
        let on = self.of_wire(id)?;
        if ability == AbilityId::CATCHY_LICK {
            if self.rune.contains(on) {
                return self.lick_rune_target(caster, target).map(|_| false);
            }
            if self.team.get(on) == self.team.get(caster) {
                return self
                    .validate_unit_cast(caster, ability, target, None, false)
                    .map(|_| false);
            }
        }
        if !self.alive(on)
            || self.is_escape_boxed(on)
            || (ability == AbilityId::SUNDER && self.sunder_target_immune(on))
        {
            return None;
        }
        if matches!(
            ability,
            AbilityId::MARCI_DISPOSE
                | AbilityId::PHANTOMS_EMBRACE
                | AbilityId::DARK_PORTRAIT
                | AbilityId::SOULBIND
        ) {
            let cast = self.validate_unit_cast(caster, ability, target, None, false)?;
            return Some(self.try_spell_block(cast.target, cast.side));
        }
        let (Some(side), Some(kind)) = (self.team.get(caster).copied(), self.kind.get(on).copied())
        else {
            return None;
        };
        let own = self.team.get(on) == Some(&side);
        if own && ability == AbilityId::NIGHTMARE {
            return self
                .validate_unit_cast(caster, ability, target, None, false)
                .map(|_| false);
        }
        if self.can_swallow_ally(caster, ability, on)
            || self.can_frostbite_own_clone(caster, ability, on)
            || self.can_target_own_ice_spire(caster, ability, on)
            || (own && ability == AbilityId::NETHER_SWAP)
            || self.can_target_nether_ward(caster, ability, on)
            || (own && ability == AbilityId::DECREPIFY)
            || (ability == AbilityId::DOOM && on == caster && self.has_scepter(caster))
            || (own && ability == AbilityId::ASTRAL_IMPRISONMENT)
            || (own
                && matches!(
                    ability,
                    AbilityId::MANA_DRAIN
                        | AbilityId::PHANTOM_STRIKE
                        | AbilityId::PLANAR_POCKET
                        | AbilityId::LIFE_DRAIN
                        | AbilityId::SUNDER
                )
                && on != caster)
            || (own
                && matches!(
                    ability,
                    AbilityId::SHADOW_WORD
                        | AbilityId::ION_SHELL
                        | AbilityId::FORTUNES_END
                        | AbilityId::FATES_EDICT
                        | AbilityId::PURIFYING_FLAMES
                ))
        {
            return Some(false);
        }
        let range =
            self.ability_cast_range(caster, ability, self.carried_level(caster, ability), own);
        let rift_pierces = ability == AbilityId::REALITY_RIFT
            && self.lv_int(caster, &RIFT_V.pierces_immunity, 0) > 0;
        let rift_blocked_by_bkb = ability == AbilityId::REALITY_RIFT
            && !rift_pierces
            && (self.is_debuff_immune(on) || self.stats.get(on).is_some_and(|s| s.spell_immune));
        if (def.at_an_enemy && own)
            || (own && on != caster && self.blocks_ally_targeting(on))
            || !self.valid_disruption_target(caster, ability, on)
            || (self.is_untargetable(on) && !self.can_target_disrupted(ability, on))
            || (!self.grimstroke.duplicating_soulbind
                && !self.can_see_of(caster, on)
                && !self.knows_disrupted_target(caster, ability, on))
            || !def.targets.takes(kind, own)
            || (!rift_pierces && !self.spell_reaches(ability, on))
            || rift_blocked_by_bkb
            || self.stats.get(on).is_none_or(|s| {
                !self.can_target_disrupted(ability, on)
                    && (s.out_of_world
                        || bota_core::ability_blocked_by_invulnerability(
                            ability,
                            s.invulnerable,
                            s.song_sleep_only,
                        ))
            })
            || (!self.grimstroke.duplicating_soulbind
                && !self.within_reach(
                    caster,
                    on,
                    rules::units(self.reach_of(caster, range) + rules::CAST_RANGE_MOTION_BUFFER),
                ))
        {
            return None;
        }
        Some(!own && self.try_spell_block(on, side))
    }

    pub(crate) fn tell_ability_triggered(&mut self, caster: Entity, ability: AbilityId) {
        self.events.push(Event::Fact {
            kind: EventKind::AbilityCast {
                caster: wire_id(caster),
                ability,
            },
            visible_to: self.who_may_know(caster, None),
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
    }
}
