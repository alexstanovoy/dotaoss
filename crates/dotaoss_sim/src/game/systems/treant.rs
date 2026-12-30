//! Treant Protector (`npc_dota_hero_treant`):
//! - Q — Nature's Grasp (`treant_natures_grasp`)
//! - W — Leech Seed (`treant_leech_seed`)
//! - E — Living Armor (`treant_living_armor`)
//! - D (Shard) — Eyes in the Forest (`treant_eyes_in_the_forest`)
//! - Innate — Nature's Guise (`treant_natures_guise`)
//! - R — Overgrowth (`treant_overgrowth`)

use dotaoss_proto::{EffectId as Ef, Fixed, Period, Team, UnitKind, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{IdleState, Tree, World};

pub const MAX_VINE_CASTS: usize = 512;
pub const MAX_VINE_NEXT_HITS: usize = MAX_VINE_CASTS;
pub const MAX_VINE_PER_CAST: usize = 10;
pub const MAX_ENCHANTED_TREES: usize = 16;
pub const MAX_LIVING_ARMORS: usize = 32;
pub const MAX_LEECH_PULSES: usize = 512;
/// Enchanted tree Eye unit (`npc_dota_treant_eyes`): HP comes from
/// `treant_eyes_in_the_forest.hits_to_kill` (`2` hero attacks = `8` quarter-pips); `collision` is
/// zeroed because the host tree already occupies ground collision, while VPK `bound` (`16`) is
/// preserved directly from `TREANT_EYES_DEF`.
pub const FOREST_EYE: dotaoss_core::UnitDef = dotaoss_core::unit_data::TREANT_EYES_DEF
    .with_facing_class(Some(dotaoss_core::UnitFacingClass::ObserverWard))
    .with_neutral_ward_target(true)
    .with_kind(UnitKind::Ward)
    .with_max_hp(
        dotaoss_core::heroes::treant::data::TREANT_EYES_IN_THE_FOREST_V
            .hits_to_kill
            .first()
            .int()
            * dotaoss_core::QUARTERS_A_PIP,
    )
    .with_hit_count(Some(dotaoss_core::HitCount::pips(false)))
    .with_vision(0, 0)
    .with_collision(0)
    .with_hides(true);

const _: () = assert!(FOREST_EYE.bound == dotaoss_core::unit_data::TREANT_EYES_DEF.bound);

/// One cast's vine positions and snapshot of the spell values.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct VineCast {
    pub owner: Entity,
    pub team: Team,
    pub centers: Vec<Vec2>,
    pub radius: Fixed,
    pub vision: i32,
    pub damage: Fixed,
    pub slow_pct: i16,
    pub started: u32,
    pub creation: u32,
    pub latch: u32,
    pub duration: u32,
}

impl VineCast {
    pub fn alive_at(&self, age: u32, index: usize) -> bool {
        let created = index as u32 * self.creation;
        age >= created && age < created + self.duration
    }
}

/// One tree enchanted by Eyes in the Forest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct EnchantedTree {
    pub owner: Entity,
    pub team: Team,
    pub tree: Tree,
    pub at: Vec2,
    pub vision_radius: i32,
    pub unit: Entity,
}

impl StateHash for EnchantedTree {
    fn state_hash(&self, h: &mut Fnv) {
        self.owner.state_hash(h);
        self.team.state_hash(h);
        match self.tree {
            Tree::Rooted(i) => {
                h.u8(1);
                (i as u32).state_hash(h);
            }
            Tree::Planted(i) => {
                h.u8(2);
                i.state_hash(h);
            }
        }
        self.at.state_hash(h);
        self.vision_radius.state_hash(h);
        self.unit.state_hash(h);
    }
}

/// Active decaying damage block from Living Armor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LivingArmorBlock {
    pub source: Entity,
    pub unit: Entity,
    pub block_left: i32,
    pub block_loss: i32,
    pub threshold: i32,
}

/// Scheduled AoE healing pulses from Leech Seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LeechPulse {
    pub owner: Entity,
    pub target: Entity,
    pub pos: Vec2,
    pub radius: i32,
    pub heal_per_pulse: Fixed,
    /// The percent of the damage dealt that each pulse heals on top.
    pub leech_pct: i32,
    pub max_units: u8,
    pub pulses_left: u8,
    pub period: Period,
    pub next_pulse_in: u16,
}

/// A Leech Seed heal on its way to an ally.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LeechHeal {
    pub owner: Entity,
    pub body: Entity,
    pub ally: Entity,
    pub at: Vec2,
    pub speed_per_tick: Fixed,
    pub amount: Fixed,
}

/// Grace-time tracker for Nature's Guise after leaving tree proximity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GuiseGrace {
    pub unit: Entity,
    pub ticks_left: u16,
    pub invisible: bool,
    pub walking: bool,
}

/// Match-scoped runtime state for Treant Protector; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
pub struct TreantState {
    #[state_hash(ext = 0x23)]
    pub vine_casts: Vec<VineCast>,
    #[state_hash(ext = 0x2A)]
    pub vine_next_hits: Vec<(Entity, Entity, u32)>,
    #[state_hash(ext = 0x24)]
    pub eyes: Vec<EnchantedTree>,
    #[state_hash(ext = 0x26)]
    pub living_armor_blocks: Vec<LivingArmorBlock>,
    #[state_hash(ext = 0x27)]
    pub leech_pulses: Vec<LeechPulse>,
    #[state_hash(ext = 0x29)]
    pub leech_heals: Vec<LeechHeal>,
    #[state_hash(ext = 0x28)]
    pub guise_grace: Vec<GuiseGrace>,
}

impl World {
    pub fn vine_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.treant.vine_casts.iter().flat_map(|cast| {
            let age = self.tick.saturating_sub(cast.started);
            cast.centers
                .iter()
                .enumerate()
                .filter(move |&(index, _)| cast.alive_at(age, index))
                .map(move |(_, &at)| (cast.team, at, cast.vision, false))
        })
    }
    pub fn soak_living_armor(
        blocks: &mut [LivingArmorBlock],
        modifiers: Option<&mut crate::game::Modifiers>,
        unit: Entity,
        taken: dotaoss_core::Damage,
    ) -> dotaoss_core::Damage {
        let Some(entry) = blocks
            .iter_mut()
            .find(|b| b.unit == unit && b.block_left > 0)
        else {
            return taken;
        };
        let Some(buff) = modifiers.and_then(|mods| {
            mods.iter_mut().find(|held| {
                held.kind.effect_id() == Ef::LIVING_ARMOR && held.ticks_left != Some(0)
            })
        }) else {
            return taken;
        };
        if taken == dotaoss_core::Damage::ZERO
            || taken < dotaoss_core::Damage::whole(entry.threshold)
        {
            return taken;
        }
        let blocked = taken.min(dotaoss_core::Damage::whole(entry.block_left));
        entry.block_left = (entry.block_left - entry.block_loss).max(0);
        if let dotaoss_core::ModifierKind::Counter { count, .. } = &mut buff.kind {
            *count = entry.block_left as u32;
        }
        if entry.block_left == 0 {
            buff.ticks_left = crate::game::OptTicks::some(0);
        }
        taken.subtract(blocked)
    }
    pub fn remove_eyes_where(&mut self, pred: impl Fn(&Self, &EnchantedTree) -> bool) -> bool {
        let mut eyes = std::mem::take(&mut self.treant.eyes);
        let original = eyes.len();
        eyes.retain(|eye| {
            if pred(self, eye) {
                if self.entities.contains(eye.unit) {
                    self.despawn(eye.unit);
                }
                false
            } else {
                true
            }
        });
        let removed = eyes.len() != original;
        self.treant.eyes = eyes;
        removed
    }
}
