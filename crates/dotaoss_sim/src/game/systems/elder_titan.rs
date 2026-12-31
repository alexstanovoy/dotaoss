//! Elder Titan (`npc_dota_hero_elder_titan`) abilities:
//! Echo Stomp, Astral Spirit / Move Spirit / Return Spirit,
//! Natural Order, Earth Splitter, and Momentum (innate).

use dotaoss_core::Lv;
use dotaoss_core::heroes::elder_titan::ELDER_TITAN_ECHO_STOMP_SPIRIT_V;
use dotaoss_proto::{
    AbilityId, Fixed, GroundZoneView, Inflictor, Period, Team, Ticks, Vec2, ZoneShape,
};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::elder_titan::data::ELDER_TITAN_ECHO_STOMP_V;

pub const MAX_ET_RECORDS: usize = 32;
pub const MAX_SPIRIT_TOUCHED: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AstralSpirit {
    pub caster: Entity,
    pub unit: Entity,
    pub level: u8,
    pub ticks_left: u16,
    pub returning: bool,
    pub stomping: bool,
    pub return_step: Fixed,
    pub return_ticks: u16,
    pub radius: i32,
    pub pass_damage: i32,
    pub creeps_hit: u16,
    pub heroes_hit: u16,
    pub touched: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EarthSplitterCrack {
    pub caster: Entity,
    pub side: Team,
    pub vision_step: Vec2,
    pub start: Vec2,
    pub end: Vec2,
    pub elapsed: u16,
    pub ticks_left: u16,
    pub vision_steps: u16,
    pub vision_total_steps: u16,
    pub vision_interval: Period,
    pub vision_ticks: u32,
    pub vision_radius: i32,
    pub width: i32,
    pub damage_pct: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    /// Creation-time zone identity for stable `GroundZoneView::id` (projection-only).
    #[state_hash(skip = "projection-only zone identity")]
    pub zone_id: u32,
}

/// Match-scoped Elder Titan runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x59)]
pub struct ElderTitanState {
    pub spirits: Vec<AstralSpirit>,
    pub splitters: Vec<EarthSplitterCrack>,
}

/// Projects onto a finite segment in fixed-point coordinates.
pub fn closest_point_on_segment(p: Vec2, start: Vec2, end: Vec2) -> Vec2 {
    let dx = i128::from(end.x.raw) - i128::from(start.x.raw);
    let dy = i128::from(end.y.raw) - i128::from(start.y.raw);
    let squared = dx * dx + dy * dy;
    if squared == 0 {
        return start;
    }
    let x = i128::from(p.x.raw) - i128::from(start.x.raw);
    let y = i128::from(p.y.raw) - i128::from(start.y.raw);
    let along = (x * dx + y * dy).clamp(0, squared);
    Vec2 {
        x: Fixed {
            raw: (i128::from(start.x.raw) + dx * along / squared) as i32,
        },
        y: Fixed {
            raw: (i128::from(start.y.raw) + dy * along / squared) as i32,
        },
    }
}

/// What an Echo Stomp reads: the hero's own and the Astral Spirit's carry the same numbers
/// under different rows.
pub struct EchoStompNumbers {
    pub radius: &'static Lv,
    pub stomp_damage: &'static Lv,
    pub sleep_duration: &'static Lv,
    pub wake_damage_limit: &'static Lv,
}

impl EchoStompNumbers {
    pub const fn physical() -> Self {
        Self {
            radius: &ELDER_TITAN_ECHO_STOMP_V.radius,
            stomp_damage: &ELDER_TITAN_ECHO_STOMP_V.stomp_damage,
            sleep_duration: &ELDER_TITAN_ECHO_STOMP_V.sleep_duration,
            wake_damage_limit: &ELDER_TITAN_ECHO_STOMP_V.wake_damage_limit,
        }
    }

    pub const fn spirit() -> Self {
        Self {
            radius: &ELDER_TITAN_ECHO_STOMP_SPIRIT_V.radius,
            stomp_damage: &ELDER_TITAN_ECHO_STOMP_SPIRIT_V.stomp_damage,
            sleep_duration: &ELDER_TITAN_ECHO_STOMP_SPIRIT_V.sleep_duration,
            wake_damage_limit: &ELDER_TITAN_ECHO_STOMP_SPIRIT_V.wake_damage_limit,
        }
    }
}

impl World {
    /// Projects active Elder Titan Earth Splitter cracks as `ZoneShape::Wall` ground zones.
    pub(crate) fn project_earth_splitter_zones(
        &self,
        viewer: Option<Team>,
        views: &mut Vec<GroundZoneView>,
    ) {
        for crack in &self.elder_titan.splitters {
            if crack.ticks_left == 0 {
                continue;
            }
            let left = Ticks::new(u32::from(crack.ticks_left));
            let zone = GroundZoneView {
                id: crack.zone_id,
                inflictor: Inflictor::Ability(AbilityId::EARTH_SPLITTER),
                team: crack.side,
                at: crack.start,
                shape: ZoneShape::Wall {
                    end: crack.end,
                    half_width: crack.width,
                },
                host: None,
                remaining: left,
                formation: left,
            };
            self.emit_projected_zone(viewer, zone, views);
        }
    }

    /// Whether `unit` currently has an active Astral Spirit out on the map.
    pub fn has_active_astral_spirit(&self, unit: Entity) -> bool {
        self.elder_titan.spirits.iter().any(|s| s.caster == unit)
    }
    pub fn astral_spirit_can_command(&self, entity: Entity) -> bool {
        self.elder_titan
            .spirits
            .iter()
            .any(|spirit| (spirit.caster == entity || spirit.unit == entity) && !spirit.returning)
    }
    pub fn can_move_astral_spirit(&self, controller: Entity) -> bool {
        self.astral_spirit_to_move(controller).is_some()
    }
    pub fn astral_spirit_busy(&self, unit: Entity) -> bool {
        self.elder_titan
            .spirits
            .iter()
            .any(|spirit| spirit.unit == unit && (spirit.returning || spirit.stomping))
    }
}
