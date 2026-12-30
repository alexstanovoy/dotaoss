//! Muerta (`npc_dota_hero_muerta`) abilities: Dead Shot, The Calling, Gunslinger,
//! Spectral Slug (Shard), Pierce the Veil, and Supernatural (innate).

use dotaoss_core::ModFlags;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_CALLING_ZONES: usize = 16;
pub const MAX_RICOCHETS: usize = 16;
pub const MAX_RICOCHET_HITS: usize = 32;
pub const MAX_REVENANT_COOLDOWNS: usize = 32;
pub const REVENANT_HIT_COOLDOWN_TICKS: u16 = 45; // 1.5s per revenant per target

/// Active tree-targeted Dead Shot projectile flying toward a standing tree before ricocheting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadShotTreeShot {
    pub owner: Entity,
    pub team: Team,
    pub from: Vec2,
    pub at: Vec2,
    pub tree_pos: Vec2,
    pub aim_dir: Option<Vec2>,
    pub speed_per_tick: Fixed,
    pub level: u8,
    pub damage: i32,
    /// Creation-time projectile identity for stable `ProjectileView::id` (projection-only).
    #[state_hash(skip = "projection-only projectile identity")]
    pub wire_id: u32,
}

/// Active Dead Shot ricochet wave travelling after primary impact.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadShotRicochet {
    pub owner: Entity,
    pub team: Team,
    pub primary: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub total_distance: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    pub damage: i32,
    pub fear_ticks: u32,
    pub pierces_heroes: bool,
    pub hit: Vec<Entity>,
}

/// Per-(revenant_idx, target) remaining hit immunity ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RevenantHitCd {
    pub rev: u8,
    pub unit: Entity,
    pub ticks: u16,
}

/// Active The Calling zone with orbiting silencing revenants.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CallingZone {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub orbit_radius: i32,
    pub hit_radius: i32,
    pub num_revenants: u8,
    pub damage: i32,
    pub slow_pct: i16,
    pub silence_ticks: u32,
    pub remaining_ticks: u32,
    /// Current orbit angle in brads (0..65536).
    pub angle_brads: u16,
    /// Current angular speed in brads per 1000 ticks.
    pub omega_milli_brads: i32,
    /// Max angular speed in brads per 1000 ticks.
    pub omega_max_milli_brads: i32,
    /// Angular acceleration in brads per 1000 ticks per tick.
    pub accel_milli_brads: i32,
    /// Per-(revenant_idx, target) remaining hit immunity ticks.
    pub hit_cd: Vec<RevenantHitCd>,
    /// Creation-time zone identity for stable `GroundZoneView::id` (projection-only).
    #[state_hash(skip = "projection-only zone identity")]
    pub zone_id: u32,
}

/// Recorded cast level for an in-flight Dead Shot projectile (preserved across Lotus Orb reflection).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadShotCastLevel {
    pub missile: Entity,
    pub level: u8,
    pub direction: Option<Vec2>,
}

/// Recorded flee direction (milli-unit vector along the Dead Shot ricochet ray) for a feared hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadShotFear {
    pub victim: Entity,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
}

/// Pending Pierce the Veil transform whose stun clears once `formed_at` is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingVeilTransform {
    pub caster: Entity,
    /// When she is done changing form, which stuns her until then.
    pub formed_at: u32,
}

/// Match-scoped Muerta runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
#[state_hash(ext = 0x80)]
pub struct MuertaState {
    pub tree_shots: Vec<DeadShotTreeShot>,
    pub ricochets: Vec<DeadShotRicochet>,
    pub calling_zones: Vec<CallingZone>,
    pub dead_shot_levels: Vec<DeadShotCastLevel>,
    pub fears: Vec<DeadShotFear>,
    pub in_gunslinger: bool,
    pub veil_casters: Vec<PendingVeilTransform>,
}

/// What Pierce the Veil makes of its bearer once she has changed form.
pub const VEIL_STATES: ModFlags = ModFlags::ETHEREAL.and(ModFlags::PHASED);

impl World {
    pub fn blocked_from_attacking_structures(&self, attacker: Entity) -> bool {
        self.has_effect(attacker, Ef::PIERCE_THE_VEIL)
    }
    pub fn attack_form_allows_target(&self, attacker: Entity, on: Entity) -> bool {
        (!self.attack_immune(on) || self.can_attack_ethereal(attacker))
            && !(self.structure(on) && self.blocked_from_attacking_structures(attacker))
    }
    /// Whether `attacker` can target and hit Ethereal units (active or learned Pierce the Veil).
    pub fn can_attack_ethereal(&self, attacker: Entity) -> bool {
        self.has_effect(attacker, Ef::PIERCE_THE_VEIL)
            || (self.carried_level(attacker, Ab::PIERCE_THE_VEIL) > 0
                && self.passive_active(attacker, Ab::PIERCE_THE_VEIL))
    }
    /// Whether `attacker`'s attack against `target` is converted to Magical by Pierce the Veil
    /// (active buff or passive ethereal targeting) and therefore converts physical lifesteal.
    pub fn pierce_the_veil_magical_attack(&self, attacker: Entity, target: Entity) -> bool {
        if self.structure(target) {
            return false;
        }
        self.has_effect(attacker, Ef::PIERCE_THE_VEIL)
            || ((self.attack_immune(target) || self.attack_immune(attacker))
                && self.can_attack_ethereal(attacker))
    }
    /// Whether `attacker`'s attack against `target` deals Magical damage instead of Physical.
    /// Structures always take Physical damage.
    pub fn attack_deals_magical(&self, attacker: Entity, target: Entity) -> bool {
        if self.structure(target) {
            return false;
        }
        self.has_effect(attacker, Ef::BEX_COSMIC_HORROR_BEHAVIOR)
            || self.pierce_the_veil_magical_attack(attacker, target)
    }
    /// Destination a hero feared by Dead Shot's ricochet runs toward (one `FLEE_LOOKAHEAD` step
    /// along the ricochet ray, matching [`World::flee`]).
    pub fn dead_shot_flee_pos(&self, entity: Entity) -> Option<Vec2> {
        let immune = self.is_debuff_immune(entity);
        let active = self.modifiers.get(entity)?.active().any(|h| {
            h.kind.effect_id() == Ef::DEAD_SHOT_FEAR
                && !crate::game::modifier_suppressed_by_immunity(h, immune)
        });
        if !active {
            return None;
        }
        let here = self.pos(entity)?;
        let fear = self
            .muerta
            .fears
            .iter()
            .rev()
            .find(|f| f.victim == entity)?;
        let lookahead =
            i64::from(dotaoss_core::rules::units(dotaoss_core::rules::FLEE_LOOKAHEAD).raw);
        Some(dotaoss_core::clamp_to_map(Vec2 {
            x: Fixed {
                raw: here
                    .x
                    .raw
                    .saturating_add((lookahead * i64::from(fear.dir_x_milli) / 1000) as i32),
            },
            y: Fixed {
                raw: here
                    .y
                    .raw
                    .saturating_add((lookahead * i64::from(fear.dir_y_milli) / 1000) as i32),
            },
        }))
    }
    /// Projects active tree-targeted Dead Shot projectiles visible to their own side or any
    /// opponent with sight of the projectile's position.
    pub fn project_muerta_tree_shots(
        &self,
        viewer: Option<Team>,
        id_base: u32,
        out: &mut Vec<dotaoss_proto::ProjectileView>,
    ) {
        if self.muerta.tree_shots.is_empty() {
            return;
        }
        let start = out.len();
        for shot in &self.muerta.tree_shots {
            let sees = |side: Team| side == shot.team || self.can_see_point(side, shot.at);
            if let Some(side) = viewer
                && !sees(side)
            {
                continue;
            }
            let facing = if shot.at == shot.tree_pos {
                dotaoss_core::facing_towards(shot.from, shot.tree_pos)
            } else {
                dotaoss_core::facing_towards(shot.at, shot.tree_pos)
            };
            let source = self
                .carried(viewer, shot.owner)
                .then_some(crate::game::wire_id(shot.owner));
            let id = dotaoss_proto::EntityId::new(id_base | (shot.wire_id & 0x3fff_ffff), 1);
            out.push(dotaoss_proto::ProjectileView {
                id,
                pos: shot.at,
                facing,
                team: shot.team,
                source,
                target: None,
                inflictor: Some(dotaoss_proto::Inflictor::Ability(Ab::DEAD_SHOT)),
                seen_by: viewer.is_none().then(|| dotaoss_proto::SeenBy {
                    radiant: sees(Team::Radiant),
                    dire: sees(Team::Dire),
                }),
                model: None,
                disjointable: false,
                homing: false,
            });
        }
        out[start..].sort_by_key(|shot| shot.id);
    }
    /// Projects active Muerta The Calling zones into `views` with standard fog visibility.
    pub fn project_calling_zones(
        &self,
        viewer: Option<Team>,
        views: &mut Vec<dotaoss_proto::GroundZoneView>,
    ) {
        for calling in &self.muerta.calling_zones {
            let radius = self
                .ability_reach(calling.owner, Ab::THE_CALLING, calling.orbit_radius)
                .to_int()
                .saturating_add(
                    self.ability_reach(calling.owner, Ab::THE_CALLING, calling.hit_radius)
                        .to_int(),
                );
            let zone = dotaoss_proto::GroundZoneView {
                id: calling.zone_id,
                inflictor: dotaoss_proto::Inflictor::Ability(Ab::THE_CALLING),
                team: calling.team,
                at: calling.center,
                shape: dotaoss_proto::ZoneShape::Circle { radius },
                host: None,
                remaining: dotaoss_proto::Ticks::new(calling.remaining_ticks),
                formation: dotaoss_proto::Ticks::ZERO,
            };
            self.emit_projected_zone(viewer, zone, views);
        }
    }
}
