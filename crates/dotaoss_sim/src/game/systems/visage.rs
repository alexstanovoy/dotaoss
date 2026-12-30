//! Visage (`npc_dota_hero_visage`) abilities: Grave Chill, Soul Assumption, Gravekeeper's Cloak,
//! Stone Form (Shard self-cast), Silent as the Grave (innate / Scepter), Summon Familiars, and
//! Familiar Stone Form.

use dotaoss_core::clamp_to_map;
use dotaoss_proto::{AbilityId, EffectId, Target, Vec2};

use crate::engine::Entity;
use crate::game::World;
use dotaoss_core::heroes::visage::data::VISAGE_GRAVEKEEPERS_CLOAK_V;

impl World {
    /// Mana cost of Visage's Shard Gravekeeper's Cloak active when held.
    pub fn visage_cloak_shard_mana(id: AbilityId, shard: bool) -> Option<i32> {
        (id == AbilityId::GRAVEKEEPERS_CLOAK && shard)
            .then(|| VISAGE_GRAVEKEEPERS_CLOAK_V.shard_manacost.at(0).int())
    }
    /// Returns all currently alive Visage Familiars owned by `owner`.
    pub fn visage_familiars_of(&self, owner: Entity) -> Vec<Entity> {
        self.timed_summons
            .0
            .iter()
            .filter(|s| {
                s.owner == owner && s.ability == AbilityId::SUMMON_FAMILIARS && self.alive(s.entity)
            })
            .map(|s| s.entity)
            .collect()
    }
    /// The effect a Stone Form of `ability` wears: Visage's own, or a familiar's.
    pub fn stone_form_effect(ability: AbilityId) -> EffectId {
        if ability == AbilityId::CLOAK_STONE_FORM {
            EffectId::VISAGE_STONE_FORM
        } else {
            EffectId::FAMILIAR_STONE_FORM
        }
    }
    pub fn familiar_stone_form_aim(&self, caster: Entity, target: Target) -> Option<Vec2> {
        if target == Target::None {
            return self.pos(caster);
        }
        if !self.ability_auto_cast(caster, AbilityId::STONE_FORM_SELF_CAST) {
            return None;
        }
        match target {
            Target::Pos(at) => Some(clamp_to_map(at)),
            Target::Unit(id) => self
                .of_wire(id)
                .filter(|&unit| self.alive(unit) && self.can_see_of(caster, unit))
                .and_then(|unit| self.pos(unit)),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => None,
        }
    }
    pub fn familiar_recall_cooldown(&self, owner: Entity) -> u32 {
        self.visage_familiars_of(owner)
            .into_iter()
            .filter_map(|unit| {
                let book = self.abilities.get(unit)?;
                book.slots
                    .iter()
                    .find(|slot| slot.id == AbilityId::SUMMON_FAMILIARS_RECALL)
                    .map(|slot| slot.cooldown)
            })
            .min()
            .unwrap_or(0)
    }
}

/// Whether `effect` is Visage's own Gravekeeper's Cloak (whose DR is gated at hit time by
/// `minimum_damage`, rather than folded unconditionally into `damage_taken_bp`).
pub(crate) fn is_gravekeepers_cloak(effect: EffectId) -> bool {
    effect == EffectId::GRAVEKEEPERS_CLOAK
}

/// Incoming damage reduction (in basis points) from Visage's Gravekeeper's Cloak, applied only
/// when the post-resist blow reaches the cloak's `minimum_damage` threshold.
pub(crate) fn gravekeepers_cloak_bp(
    blow: crate::game::Hit,
    on_it: Option<&crate::game::Modifiers>,
    modifiers: &crate::game::ModifierTable,
    packet: dotaoss_core::Packet,
    defender: dotaoss_core::Defender,
    effects: &dotaoss_core::Effects,
) -> i32 {
    if blow.removal
        || blow
            .flags()
            .contains(dotaoss_core::DamageFlags::IGNORE_INCOMING_AMP)
    {
        return 0;
    }
    let Some(held) = on_it.and_then(|mods| {
        mods.active()
            .find(|held| held.kind.effect_id() == EffectId::GRAVEKEEPERS_CLOAK)
    }) else {
        return 0;
    };
    let stacks = held.kind.stacks().unwrap_or(0);
    if stacks == 0 {
        return 0;
    }
    let min_dmg = VISAGE_GRAVEKEEPERS_CLOAK_V.minimum_damage.first().int();
    if packet.before(dotaoss_core::Stage::Barrier, defender, effects)
        < dotaoss_core::Damage::whole(min_dmg)
    {
        return 0;
    }
    modifiers
        .delta(held)
        .incoming_damage_bp
        .saturating_mul(stacks as i32)
}
