//! Enchantress (`npc_dota_hero_enchantress`):
//! - Q — Impetus (`enchantress_impetus`)
//! - W — Enchant (`enchantress_enchant`)
//! - E — Nature's Attendants (`enchantress_natures_attendants`)
//! - D (Shard) — Sproink (`enchantress_bunny_hop`)
//! - F (Scepter) — Little Friends (`enchantress_little_friends`)
//! - R — Untouchable (`enchantress_untouchable`)
//! - Innate — Rabble-Rouser (`enchantress_rabblerouser`)

use dotaoss_core::rules as r;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Team, UnitKind, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};
use dotaoss_core::heroes::enchantress::data::{ENCHANTRESS_ENCHANT_V, ENCHANTRESS_RABBLEROUSER_V};

/// Bounded caps for Enchantress runtime state.
pub const MAX_ENCHANTED_CREEPS: usize = 32;
pub const MAX_ATTENDANTS_CLOUDS: usize = 16;
pub const MAX_LITTLE_FRIENDS: usize = 64;

/// One creep currently dominated by Enchant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EnchantedCreep {
    pub owner: Entity,
    pub creep: Entity,
    pub bonus_hp: i32,
}

/// Active Nature's Attendants wisp cloud orbiting its caster. Each cast has its own, which heals to
/// its last pulse whatever becomes of the caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AttendantsCloud {
    pub owner: Entity,
    /// Where the caster is, or fell.
    pub at: Vec2,
    pub level: u8,
    pub next_tick: u32,
    pub pulses_left: u16,
}

/// An attack on a bearer of Untouchable that still winds up: broken off, it takes the slow along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct UntouchableWindup {
    pub attacker: Entity,
    pub target: Entity,
}

/// Active Little Friends forced-attack creep order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LittleFriendOrder {
    pub owner: Entity,
    pub creep: Entity,
    pub target: Entity,
    pub until_tick: u32,
    pub last_seen: Option<Vec2>,
}

/// Match-scoped Enchantress runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x2a)]
pub struct EnchantressState {
    pub enchanted: Vec<EnchantedCreep>,
    pub attendants: Vec<AttendantsCloud>,
    pub little_friends: Vec<LittleFriendOrder>,
    pub untouchable_windups: Vec<UntouchableWindup>,
}

pub struct RabbleRouser {
    pub hero: Entity,
    pub slot: dotaoss_proto::SlotId,
    pub team: Team,
    pub amp_bp: i32,
}

pub fn rabblerouser_damage_amp(
    holders: &[RabbleRouser],
    attacker: Entity,
    (target, target_is_hero): (Entity, bool),
    kind: &crate::game::Table<UnitKind>,
    team: &crate::game::Table<Team>,
    owner: &crate::game::Table<dotaoss_proto::SlotId>,
) -> i32 {
    if holders.is_empty() || !target_is_hero {
        return 0;
    }
    let (Some(&attacker_kind), Some(&attacker_team), Some(&target_team)) =
        (kind.get(attacker), team.get(attacker), team.get(target))
    else {
        return 0;
    };
    if attacker_team == target_team
        || matches!(attacker_kind, UnitKind::Roshan | UnitKind::Tormentor)
    {
        return 0;
    }
    let wild = attacker_kind == UnitKind::CreepNeutral && attacker_team == Team::Neutral;
    let controller = owner.get(attacker).copied();
    holders
        .iter()
        .filter_map(|holder| {
            let eligible = wild || (holder.hero != attacker && controller == Some(holder.slot));
            (eligible && holder.team != target_team).then_some(holder.amp_bp)
        })
        .max()
        .unwrap_or(0)
}

impl World {
    pub fn little_friend(&self, unit: Entity) -> Option<LittleFriendOrder> {
        self.enchantress
            .little_friends
            .iter()
            .find(|o| o.creep == unit)
            .copied()
    }
    /// Bonus attack range for Enchantress and her enchanted creeps against an Enchant-slowed hero.
    pub fn enchant_bonus_attack_range(&self, attacker: Entity, target: Entity) -> Fixed {
        let Some(mods) = self.modifiers.get(target) else {
            return Fixed::ZERO;
        };
        let immune = self.is_debuff_immune(target);
        mods.active()
            .filter_map(|held| {
                if held.kind.effect_id() != Ef::ENCHANT_SLOW
                    || crate::game::modifier_suppressed_by_immunity(held, immune)
                {
                    return None;
                }
                let source = held.source?;
                let eligible = attacker == source
                    || self
                        .enchantress
                        .enchanted
                        .iter()
                        .any(|e| e.owner == source && e.creep == attacker);
                let lvl = self.carried_level(source, Ab::ENCHANT);
                (eligible && lvl > 0).then(|| {
                    r::units(self.lv_int(
                        source,
                        &ENCHANTRESS_ENCHANT_V.attack_range_bonus,
                        usize::from(lvl - 1),
                    ))
                })
            })
            .max()
            .unwrap_or(Fixed::ZERO)
    }
    pub fn rabblerousers(&self) -> Vec<RabbleRouser> {
        if !self
            .active_heroes
            .may_have(dotaoss_core::heroes::enchantress::HERO.kit_mask())
            && !self.drafted_kits.enabled
        {
            return Vec::new();
        }
        self.seats
            .iter()
            .filter_map(|seat| {
                // Her death takes it from nobody.
                let hero = seat.unit?;
                if !self.passive_active(hero, Ab::RABBLEROUSER)
                    || !self.has_ability_or_innate(hero, Ab::RABBLEROUSER)
                {
                    return None;
                }
                Some(RabbleRouser {
                    hero,
                    slot: seat.slot,
                    team: seat.team,
                    amp_bp: self
                        .lv_int(hero, &ENCHANTRESS_RABBLEROUSER_V.damage_amp, 0)
                        .max(0)
                        * 100,
                })
            })
            .collect()
    }
}
