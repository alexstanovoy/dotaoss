//! Troll Warlord (`npc_dota_hero_troll_warlord`) abilities: Switch Stance (innate),
//! Whirling Axes (Ranged fan and Melee spin), Fervor, Berserker's Rage,
//! and Battle Trance.

use dotaoss_core::{StatDelta, point_ahead};
use dotaoss_proto::{AbilityId, Angle, EffectId, Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, Modifier, World};
use dotaoss_core::heroes::troll_warlord::data::{
    TROLL_WARLORD_BATTLE_TRANCE_V, TROLL_WARLORD_SWITCH_STANCE_V,
};

/// Bounded caps for Troll Warlord runtime state.
pub const MAX_FERVOR_TRACKERS: usize = 32;
pub const MAX_AXE_CASTS: usize = 32;
pub const MAX_AXE_HITS: usize = dotaoss_proto::game_limits::MAX_VIEW_UNITS;
pub const MAX_TRANCE_UNITS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FervorTarget {
    pub owner: Entity,
    pub target: Entity,
}

#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
pub struct WhirlingAxes {
    pub owner: Entity,
    pub team: Team,
    pub ability: AbilityId,
    pub origin: Vec2,
    pub heading: u16,
    pub age: u16,
    pub duration: u16,
    pub distance: Fixed,
    pub spread: i32,
    pub width: i32,
    pub speed: Fixed,
    pub damage: i32,
    pub debuff: Modifier,
    pub debuff_delta: StatDelta,
    pub dispel_enemy: bool,
    pub hit: Vec<Entity>,
}

impl crate::engine::StateHash for WhirlingAxes {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        let Self {
            owner,
            team,
            ability,
            origin,
            heading,
            age,
            duration,
            distance,
            spread,
            width,
            speed,
            damage,
            debuff,
            debuff_delta,
            dispel_enemy,
            hit,
        } = self;
        owner.state_hash(fnv);
        team.state_hash(fnv);
        ability.state_hash(fnv);
        origin.state_hash(fnv);
        heading.state_hash(fnv);
        age.state_hash(fnv);
        duration.state_hash(fnv);
        distance.state_hash(fnv);
        spread.state_hash(fnv);
        width.state_hash(fnv);
        speed.state_hash(fnv);
        damage.state_hash(fnv);
        debuff.hash_with_delta(debuff_delta, fnv);
        dispel_enemy.state_hash(fnv);
        hit.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BattleTranceLock {
    pub unit: Entity,
    pub target: Option<Entity>,
}

/// Match-scoped Troll Warlord runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x3d)]
pub struct TrollWarlordState {
    pub fervor_targets: Vec<FervorTarget>,
    pub axes: Vec<WhirlingAxes>,
    pub trance_units: Vec<BattleTranceLock>,
    /// Who fell in melee stance and is to rise in it.
    pub fallen_in_melee: Vec<Entity>,
}

/// Troll Warlord's Battle Stance innate: continuous `+1` armor per `30` bonus attack speed
/// in both Ranged and Melee stances (not breakable in Dota 7.42a).
pub fn battle_stance_armor(
    book: Option<&crate::game::AbilityBook>,
    attack_speed: Fixed,
    base_as: Fixed,
) -> Fixed {
    let has_stance = book.is_some_and(|b| {
        b.slots
            .iter()
            .any(|slot| slot.id == AbilityId::SWITCH_STANCE && slot.level > 0)
    });
    if !has_stance {
        return Fixed::ZERO;
    }
    let interval = TROLL_WARLORD_SWITCH_STANCE_V
        .attack_speed_interval
        .first()
        .int()
        .max(1);
    let per = TROLL_WARLORD_SWITCH_STANCE_V
        .armor_per_interval
        .first()
        .int()
        .max(0);
    let bonus_as = (attack_speed - base_as).max(Fixed::ZERO);
    if bonus_as <= Fixed::ZERO || per <= 0 {
        return Fixed::ZERO;
    }
    Fixed {
        raw: (i64::from(bonus_as.raw) * i64::from(per) / i64::from(interval))
            .clamp(0, i64::from(i32::MAX)) as i32,
    }
}

pub fn whirling_trajectories(cast: &WhirlingAxes, origin: Vec2, melee: bool) -> Vec<(Vec2, Vec2)> {
    let (before, after) = (cast.age - 1, cast.age);
    if !melee {
        let point = |tick, heading| {
            let travel = (cast.speed * Fixed::from_int(i32::from(tick))).min(cast.distance);
            point_ahead(origin, Angle { brads: heading }, travel)
        };
        return (-2..=2)
            .map(|index| {
                let offset = (index * cast.spread * 65_536 / (4 * 360)) as u16;
                let heading = cast.heading.wrapping_add(offset);
                (point(before, heading), point(after, heading))
            })
            .collect();
    }
    let point = |tick: u16, center, offset| {
        let radial_step = cast.speed * Fixed::from_int(i32::from(tick.min(cast.duration - tick)));
        let travel = radial_step.min(cast.distance);
        let arc = i64::from(cast.speed.raw) * i64::from(tick) * 10_430;
        let swept = (arc / i64::from(cast.distance.raw.max(1))) as u16;
        let heading = cast.heading.wrapping_add(offset).wrapping_add(swept);
        point_ahead(center, Angle { brads: heading }, travel)
    };
    [0, 32_768]
        .into_iter()
        .map(|offset| {
            (
                point(before, cast.origin, offset),
                point(after, origin, offset),
            )
        })
        .collect()
}

impl World {
    pub fn is_troll_melee(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::TROLL_MELEE_STANCE)
    }
    pub fn can_cast_battle_trance_while_stunned(&self, unit: Entity) -> bool {
        self.lv_int(unit, &TROLL_WARLORD_BATTLE_TRANCE_V.strong_dispel, 0) > 0
    }
    pub fn trance_reveals(&self, team: Team, target: Entity) -> bool {
        !self.is_out_of_world(target)
            && self.troll_warlord.trance_units.iter().any(|lock| {
                lock.target == Some(target)
                    && self.team.get(lock.unit) == Some(&team)
                    && self.alive(lock.unit)
                    && self.has_effect(lock.unit, EffectId::BATTLE_TRANCE)
            })
    }
    pub fn locks_trance_commands(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::BATTLE_TRANCE)
            && self
                .troll_warlord
                .trance_units
                .iter()
                .any(|lock| lock.unit == unit && lock.target.is_some())
    }
}
