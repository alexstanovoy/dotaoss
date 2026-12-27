//! Clinkz (`npc_dota_hero_clinkz`):
//! - Q — Strafe (`clinkz_strafe`)
//! - W — Searing Arrows (`clinkz_searing_arrows`)
//! - E — Death Pact (`clinkz_death_pact`)
//! - D (Shard) — Burning Barrage (`clinkz_burning_barrage`)
//! - F (Scepter) — Burning Army (`clinkz_burning_army`)
//! - R — Skeleton Walk (`clinkz_wind_walk`)
//! - Innate — Infernal Shred (`clinkz_infernal_shred`)

use dotaoss_core::ModifierKind as Mk;
use dotaoss_core::heroes::clinkz::SKELETON_ARCHER_UNIT;
use dotaoss_core::passive_policy::is_breakable;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Team, UnitKind, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{
    AbilityBook, Def, Hit, IdleState, ModifierTable, Modifiers, Table, TimedSummons, World,
};
use dotaoss_core::heroes::clinkz::data::{
    CLINKZ_DEATH_PACT_V, CLINKZ_INFERNAL_SHRED_V, CLINKZ_SEARING_ARROWS_V, CLINKZ_WIND_WALK_V,
};

pub const MAX_SKELETON_ARCHERS: usize = 12;
pub const MAX_BARRAGE_WAVES: usize = 128;
pub const MAX_BURNING_ARMIES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeathPactHp {
    pub unit: Entity,
    pub bonus_hp: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BarrageChannel {
    pub caster: Entity,
    pub dir: Vec2,
    pub waves_left: u8,
    pub next_wave_in: u16,
    pub interval: u16,
    pub range: i32,
    pub width: i32,
    pub damage_pct: u16,
    pub searing_bonus: i32,
}
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BarrageWave {
    pub channel: BarrageChannel,
    pub origin: Vec2,
    pub position: Vec2,
    pub end: Vec2,
    pub hit: Vec<Entity>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BurningArmySpawn {
    pub owner: Entity,
    pub origin: Vec2,
    pub dir: Vec2,
    pub spawned: u8,
    pub total: u8,
    pub range: i32,
    pub next_in: u16,
    pub interval: u16,
    pub duration: u32,
    pub hits: u16,
}
/// Runtime state for Clinkz; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
#[state_hash(ext = 0x7c)]
pub struct ClinkzState {
    pub walk_fades: Vec<(Entity, u32)>,
    pub waves: Vec<BarrageWave>,
    pub death_pact_hp: Vec<DeathPactHp>,
    pub barrages: Vec<BarrageChannel>,
    pub armies: Vec<BurningArmySpawn>,
}

/// The Infernal Shred an attack pierces armor by: what its target holds of the same Clinkz, and
/// what the attack adds, which Dota lays before the damage and not after it.
#[derive(Clone, Copy)]
pub struct ArmorShred {
    pub clinkz: Entity,
    pub added: u16,
}

impl ArmorShred {
    pub fn of(
        blow: &Hit,
        summons: &TimedSummons,
        teams: &Table<Team>,
        books: &Table<AbilityBook>,
        modifiers: &ModifierTable,
    ) -> Option<Self> {
        let by = blow.source.filter(|_| blow.attack)?;
        let owner = summons
            .iter()
            .find(|summon| summon.entity == by && summon.ability == Ab::SKELETON_WALK)
            .map(|summon| summon.owner);
        let clinkz = owner.unwrap_or(by);
        let broken = modifiers.get(clinkz).is_some_and(crate::game::has_break);
        let works = !(broken && is_breakable(Ab::INFERNAL_SHRED))
            && teams.get(clinkz) != teams.get(blow.target)
            && books.get(clinkz).is_some_and(|book| {
                book.active_entries()
                    .any(|(_, slot)| slot.id == Ab::INFERNAL_SHRED && slot.level > 0)
            });
        let stacks = if owner.is_some() {
            &CLINKZ_INFERNAL_SHRED_V.skeleton_stacks
        } else {
            &CLINKZ_INFERNAL_SHRED_V.hero_stacks
        };
        Some(Self {
            clinkz,
            added: if works {
                stacks.first().int() as u16
            } else {
                0
            },
        })
    }

    /// The percentage of the target's armor the attack ignores.
    pub fn percent(self, on_target: Option<&Modifiers>) -> u16 {
        let held = on_target
            .into_iter()
            .flat_map(Modifiers::active)
            .filter(|held| held.source == Some(self.clinkz))
            .filter_map(|held| match held.kind {
                Mk::Stacks {
                    effect: Ef::CLINKZ_INFERNAL_SHRED,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        let most = CLINKZ_INFERNAL_SHRED_V.max_armor_piercing_pct.first().int() as u16;
        held.saturating_add(self.added).min(most)
    }
}

impl World {
    /// Whether `entity` is a Clinkz Skeleton Archer summon.
    pub fn is_skeleton_archer(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d, _)| core::ptr::eq(*d, &SKELETON_ARCHER_UNIT))
    }
    pub fn skeleton_archer_owner(&self, archer: Entity) -> Option<Entity> {
        self.timed_summons
            .iter()
            .find(|s| s.entity == archer && s.ability == Ab::SKELETON_WALK)
            .map(|s| s.owner)
    }
    pub fn valid_death_pact_target(&self, caster: Entity, target: Entity, level: usize) -> bool {
        let friendly = self.team.get(caster) == self.team.get(target);
        if friendly {
            return self.is_skeleton_archer(target);
        }
        let cap = self.lv_int(caster, &CLINKZ_DEATH_PACT_V.creep_level, level);
        self.def.get(target).is_some_and(|Def(unit, _)| {
            dotaoss_core::kind_def(unit.kind).creep
                && !self.is_ancient_or_creep_hero(target)
                && !matches!(unit.kind, UnitKind::Roshan | UnitKind::Tormentor)
                && i32::from(
                    self.level
                        .get(target)
                        .map_or(unit.base_level, |level| level.0),
                ) <= cap
        })
    }
    pub fn skeleton_attack_damage(&self, by: Entity, on: Entity, damage: i32) -> i32 {
        let Some(owner) = self.skeleton_archer_owner(by) else {
            return damage;
        };
        let bonus = self
            .carried_level(owner, Ab::SEARING_ARROWS)
            .checked_sub(1)
            .map_or(0, |level| {
                let level = usize::from(level);
                let data = &CLINKZ_SEARING_ARROWS_V;
                self.lv_int(owner, &data.damage_bonus, level)
                    * self.lv_int(owner, &data.skeleton_damage_pct, level)
                    / 100
            });
        let building = self
            .kind
            .get(on)
            .is_some_and(|&kind| dotaoss_core::kind_def(kind).structure);
        let reduction = if building {
            self.lv_int(
                owner,
                &CLINKZ_WIND_WALK_V.skeleton_building_damage_reduction,
                0,
            )
        } else {
            0
        };
        (damage + bonus) * (100 - reduction) / 100
    }
}
