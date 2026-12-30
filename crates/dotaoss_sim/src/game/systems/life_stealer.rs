//! Lifestealer (`npc_dota_hero_life_stealer`) abilities: Rage, Open Wounds, Feast,
//! Ghoul Frenzy (innate), Infest, and Consume.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, SlotId, Team, UnitKind, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, LaneAi, March, NeutralAi, World};
use dotaoss_core::heroes::life_stealer::data::{LIFE_STEALER_FEAST_V, LIFE_STEALER_OPEN_WOUNDS_V};

pub const MAX_INFESTS: usize = 16;

pub fn is_creep_unit(kind: UnitKind) -> bool {
    matches!(
        kind,
        UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege
            | UnitKind::CreepNeutral
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct InfestHostControl {
    pub controller: SlotId,
    pub team: Team,
    pub original_team: Team,
    pub original_owner: Option<SlotId>,
    pub march: Option<March>,
    pub lane_ai: Option<LaneAi>,
    pub neutral_ai: Option<NeutralAi>,
    pub explicit_hud: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct InfestLink {
    pub caster: Entity,
    pub host: Entity,
    pub entry_pos: Vec2,
    pub level: u8,
    pub is_enemy_hero: bool,
    pub remaining_ticks: u16,
    pub attack_timer: u8,
    pub attack_interval: u8,
    /// The tick Lifestealer went in, which the drain of a creep counts its beats from.
    pub since: u32,
    #[state_hash(ext = 0xD8)]
    pub control: Option<InfestHostControl>,
}

/// Match-scoped Lifestealer runtime state; contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x87)]
pub struct LifeStealerState {
    pub infests: Vec<InfestLink>,
}

impl World {
    /// Whether `unit` is currently hidden inside an Infest host.
    pub fn is_infesting(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::INFEST))
    }
    pub fn infest_controls_host(&self, host: Entity) -> bool {
        self.infest_host_original_team(host).is_some()
    }
    pub fn control_host_of(&self, rider: Entity) -> Option<Entity> {
        self.life_stealer
            .infests
            .iter()
            .find(|link| link.caster == rider && link.control.is_some())
            .map(|link| link.host)
    }
    pub fn infest_host_original_team(&self, host: Entity) -> Option<Team> {
        self.life_stealer
            .infests
            .iter()
            .find(|link| link.host == host)?
            .control
            .map(|control| control.original_team)
    }
    /// Returns the allied Open Wounds caster and cast rank index on `target`.
    pub fn allied_open_wounds_source(
        &self,
        attacker: Entity,
        target: Entity,
    ) -> Option<(Entity, usize)> {
        if self.is_debuff_immune(target) {
            return None;
        }
        let team = self.team.get(attacker)?;
        let held = self
            .modifiers
            .get(target)?
            .active()
            .find(|held| held.kind.effect_id() == Ef::OPEN_WOUNDS)?;
        let caster = held
            .source
            .filter(|&caster| self.team.get(caster) == Some(team))?;
        let level = self
            .modifiers
            .cached_radius(held)
            .and_then(|r| usize::try_from(r).ok())
            .unwrap_or_else(|| {
                dotaoss_core::Rank::learned(self.carried_level(caster, Ab::OPEN_WOUNDS))
                    .map_or(0, dotaoss_core::Rank::index)
            });
        Some((caster, level))
    }
    /// Bonus attack speed granted by L15L when attacking a target afflicted with Open Wounds.
    pub fn open_wounds_attack_speed_bonus(&self, attacker: Entity, target: Entity) -> i32 {
        let Some((ow_caster, lvl)) = self.allied_open_wounds_source(attacker, target) else {
            return 0;
        };
        self.lv_int(
            ow_caster,
            &LIFE_STEALER_OPEN_WOUNDS_V.attack_speed_on_target,
            lvl,
        )
    }
    pub fn feast_creep_deny_percent(&self, attacker: Entity) -> Option<i32> {
        let level = self.active_feast_level(attacker)?;
        Some(self.lv_int(attacker, &LIFE_STEALER_FEAST_V.creep_deny_percent, level))
    }
    /// E — Feast bonus physical attack damage (`hp_damage_percent`% of target's max HP).
    pub fn feast_bonus_damage(&self, attacker: Entity, target: Entity) -> i32 {
        let Some(lvl) = self
            .active_feast_level(attacker)
            .filter(|_| self.feast_attack_target(attacker, target))
        else {
            return 0;
        };
        let max_hp = self.stats.get(target).map_or(0, |s| s.max_hp.to_int());
        if max_hp <= 0 {
            return 0;
        }
        let pct_milli = self
            .lv(attacker, &LIFE_STEALER_FEAST_V.hp_damage_percent, lvl)
            .0;
        ((i64::from(max_hp) * i64::from(pct_milli)) / 100_000).max(0) as i32
    }
}
