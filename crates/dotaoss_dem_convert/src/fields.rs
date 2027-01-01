//! Source 2 field-path caches and numeric conversions into `dotaoss_proto` integer/fixed types.
//!
//! All floating-point arithmetic is confined strictly to this module's Source 2 decode boundary;
//! the rest of the converter operates on `dotaoss_proto::{Fixed, Vec2, Angle}` and integer ticks.

#![allow(
    clippy::float_arithmetic,
    reason = "converting Source 2 f32/f64 entity properties at the decode boundary into DotaOSS fixed-point types"
)]

use dotadem::{Entities, Entity, FieldPath, StringTables};
use dotaoss_core::rules;
use dotaoss_proto::{Angle, Fixed, Team, Vec2};

/// Offset from Source 2 centered map coordinates (`[-9216, +9216]`) to DotaOSS map coordinates
/// (`[0, 18432]`).
const MAP_ORIGIN_OFFSET: f64 = 9216.0;
const CELL_CENTER: f64 = 128.0;
const CELL_SIZE: f64 = 128.0;
const FIXED_SCALE: f64 = 65536.0;
const TICKS_PER_SECOND_F: f64 = 30.0;

pub(crate) fn source2_cell_coordinate(cell: u32, fraction: f32) -> f64 {
    (f64::from(cell) - CELL_CENTER) * CELL_SIZE + f64::from(fraction)
}

/// Maximum valid raw coordinate inside the 288-cell DotaOSS map (`18432 * 65536 - 1`).
const MAP_MAX_RAW: i32 = (rules::GRID_CELLS as i32 * rules::GRID_CELL_SIZE) * 65536 - 1;
/// Projectile margin outside the map edge (matches `dotaoss_client_sdk::limits::PROJECTILE_MAP_MARGIN`).
const PROJECTILE_MARGIN_RAW: i32 = 2_048 * 65536;

/// The largest whole number, and the longest time in ticks, a recording is believed: far past any
/// health, gold or clock of a match, and small enough that the rules may add such numbers up and
/// take percents of them. A recording may be forged, and its numbers are cut to this once, as they
/// are read.
pub(crate) const MOST: i32 = 10_000_000;

/// A whole number a recording tells, cut to what it is believed.
#[inline]
pub(crate) fn believed(told: i32) -> i32 {
    told.clamp(-MOST, MOST)
}

/// How much a line of the combat log tells of, cut to what it is believed.
#[inline]
pub(crate) fn told_amount(value: Option<u32>) -> i32 {
    value.map_or(0, |value| value.min(MOST as u32) as i32)
}

/// Converts a finite Source 2 `f32` to `dotaoss_proto::Fixed` (Q16.16), clamping safely.
#[inline]
pub(crate) fn f32_to_fixed(val: f32) -> Fixed {
    if !val.is_finite() {
        return Fixed::ZERO;
    }
    let scaled = (f64::from(val) * FIXED_SCALE).round();
    let clamped = scaled.clamp(f64::from(i32::MIN), f64::from(i32::MAX));
    Fixed {
        raw: clamped as i32,
    }
}

/// Converts a Source 2 percentage (`0.0..=100.0`) to a `Fixed` fraction (`0.0..=1.0`).
#[inline]
#[cfg(test)]
pub(crate) fn pct_to_fixed(pct: f32) -> Fixed {
    if !pct.is_finite() {
        return Fixed::ZERO;
    }
    f32_to_fixed(pct / 100.0)
}

/// Converts Source 2 world coordinates `(x, y)` (centered at `(0, 0)`) to DotaOSS `Vec2`
/// strictly clamped within the valid map bounds `[0, MAP_MAX_RAW]`.
#[inline]
pub(crate) fn source2_to_vec2(x: f64, y: f64) -> Vec2 {
    Vec2 {
        x: coord_to_fixed(x, 0, MAP_MAX_RAW),
        y: coord_to_fixed(y, 0, MAP_MAX_RAW),
    }
}

/// The spot a player pointed at, brought onto the map if it lies in the void just past its edge.
/// Nothing for a point no camera shows: a click that hit nothing is sent as the largest number.
pub(crate) fn pointed_spot(x: f32, y: f32) -> Option<Vec2> {
    let reach = f64::from((MAP_MAX_RAW / 2 + PROJECTILE_MARGIN_RAW) / 65536);
    let near = |coordinate: f32| f64::from(coordinate).abs() <= reach;
    (near(x) && near(y)).then(|| source2_to_vec2(f64::from(x), f64::from(y)))
}

/// Converts Source 2 world coordinates `(x, y)` to a projectile `Vec2` clamped within the
/// extended projectile flight bounds.
#[inline]
pub(crate) fn source2_to_projectile_vec2(x: f64, y: f64) -> Vec2 {
    Vec2 {
        x: coord_to_fixed(
            x,
            -PROJECTILE_MARGIN_RAW,
            MAP_MAX_RAW.saturating_add(PROJECTILE_MARGIN_RAW),
        ),
        y: coord_to_fixed(
            y,
            -PROJECTILE_MARGIN_RAW,
            MAP_MAX_RAW.saturating_add(PROJECTILE_MARGIN_RAW),
        ),
    }
}

#[inline]
fn coord_to_fixed(source2: f64, min_raw: i32, max_raw: i32) -> Fixed {
    if !source2.is_finite() {
        return Fixed::ZERO;
    }
    let dotaoss = source2 + MAP_ORIGIN_OFFSET;
    let raw = (dotaoss * FIXED_SCALE).round();
    Fixed {
        raw: raw.clamp(f64::from(min_raw), f64::from(max_raw)) as i32,
    }
}

/// Converts Source 2 yaw degrees to `dotaoss_proto::Angle` (`0..65536` brads).
#[inline]
pub(crate) fn yaw_deg_to_angle(yaw: f32) -> Angle {
    if !yaw.is_finite() {
        return Angle { brads: 0 };
    }
    let norm = f64::from(yaw).rem_euclid(360.0);
    let brads = ((norm / 360.0) * 65536.0).round() as i64;
    Angle {
        brads: (brads.rem_euclid(65536)) as u16,
    }
}

/// Computes `Angle` from a 2D direction vector `(dx, dy)`.
#[inline]
pub(crate) fn dir_to_angle(dx: f64, dy: f64) -> Angle {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return Angle { brads: 0 };
    }
    let rad = dy.atan2(dx);
    let deg = rad.to_degrees();
    yaw_deg_to_angle(deg as f32)
}

/// Converts a 30 Hz effective tick count to seconds (`GameTime_t` equivalent).
#[inline]
pub(crate) fn tick_to_secs(tick: u32) -> f32 {
    tick as f32 / 30.0
}

/// Computes elapsed seconds between `prev_secs` and `now_secs`, defaulting to one 30 Hz tick.
#[inline]
pub(crate) fn delta_secs(now_secs: f32, prev_secs: Option<f32>) -> f64 {
    prev_secs.map_or(1.0 / 30.0, |prev| f64::from((now_secs - prev).max(0.0)))
}

/// Converts a positive duration in seconds to 30 Hz ticks (rounded), up to [`MOST`].
#[inline]
pub(crate) fn secs_to_ticks(secs: f32) -> u32 {
    if !secs.is_finite() || secs <= 0.0 {
        return 0;
    }
    let ticks = (f64::from(secs) * TICKS_PER_SECOND_F).round();
    ticks.clamp(0.0, f64::from(MOST)) as u32
}

/// Resolves the authoritative 0:00 horn `GameTime_t` across both `DOTA_STATE_PRE_GAME` (4) and
/// `DOTA_STATE_GAME_IN_PROGRESS` (5).
///
/// During pregame, Source 2 leaves `m_flGameStartTime` at `0.0` until the horn approaches while
/// `m_flStateTransitionTime` (and `m_flPreGameStartTime + pregame_secs`) already hold the exact
/// horn timestamp from the very first pregame tick.
#[inline]
pub(crate) fn resolve_horn_time(
    game_start_time: f32,
    state_transition_time: f32,
    pregame_start_time: f32,
    game_state: i32,
    pregame_ticks: u32,
) -> f32 {
    if game_start_time.is_finite() && game_start_time > 0.0 {
        game_start_time
    } else if game_state == 4 && state_transition_time.is_finite() && state_transition_time > 0.0 {
        state_transition_time
    } else if pregame_start_time.is_finite() && pregame_start_time > 0.0 {
        pregame_start_time + (pregame_ticks as f32 / 30.0)
    } else {
        0.0
    }
}

/// Computes remaining 10-second disassembly window ticks from `m_flAssembledTime`.
#[inline]
pub(crate) fn disassembly_window_left(assembled_time: f32, now_secs: f32) -> u32 {
    if !assembled_time.is_finite() || assembled_time <= 0.0 {
        return 0;
    }
    deadline_to_ticks_left(assembled_time + 10.0, now_secs)
}

/// Computes remaining ticks until an Aegis of the Immortal expires (5 minutes / 300 s from pickup).
#[inline]
pub(crate) fn aegis_expires_in(taken_at: f32, now_secs: f32) -> Option<u32> {
    if !taken_at.is_finite() || taken_at <= 0.0 || !now_secs.is_finite() {
        return None;
    }
    let left = deadline_to_ticks_left(taken_at + 300.0, now_secs);
    (left > 0).then_some(left)
}

/// Computes remaining ticks for a Bottle stored rune (90 seconds from bottling time).
#[inline]
pub(crate) fn bottle_rune_ticks_left(stored_at_secs: f32, now_secs: f32) -> u32 {
    let max_ticks = 90 * rules::TICKS_PER_SECOND;
    if !stored_at_secs.is_finite() || !now_secs.is_finite() {
        return max_ticks;
    }
    deadline_to_ticks_left(stored_at_secs + 90.0, now_secs).clamp(1, max_ticks)
}

/// Converts Source 2 `m_fGameTime` and `horn_time` to a DotaOSS game tick, where
/// `pregame_ticks` (2700 = 90s) is the 0:00 horn.
#[inline]
pub(crate) fn game_time_to_tick(game_time: f32, horn_time: f32, pregame_ticks: u32) -> u32 {
    if !game_time.is_finite() {
        return 0;
    }
    let rel_secs = if horn_time.is_finite() && horn_time > 0.0 {
        f64::from(game_time) - f64::from(horn_time)
    } else {
        // Fallback before horn time is set: assume pregame started at game_time.
        -f64::from(pregame_ticks) / TICKS_PER_SECOND_F
    };
    let tick = (rel_secs * TICKS_PER_SECOND_F).round() + f64::from(pregame_ticks);
    tick.clamp(0.0, f64::from(MOST)) as u32
}

/// Whole ticks since a Source 2 `GameTime_t`. A strike due between two ticks falls on the later.
#[inline]
pub(crate) fn ticks_since(then_secs: f32, now_secs: f32) -> u32 {
    // A game time is a multiple of a tick only to within an `f32`'s rounding.
    const ROUNDING: f64 = 0.05;
    let ticks = (f64::from(now_secs) - f64::from(then_secs)) * TICKS_PER_SECOND_F;
    (ticks + ROUNDING).clamp(0.0, f64::from(MOST)) as u32
}

/// Converts a Source 2 `GameTime_t` deadline into remaining ticks relative to `now_secs`.
#[inline]
pub(crate) fn deadline_to_ticks_left(deadline: f32, now_secs: f32) -> u32 {
    if !deadline.is_finite() || !now_secs.is_finite() || deadline <= now_secs {
        return 0;
    }
    secs_to_ticks(deadline - now_secs)
}

/// Computes `(ticks_left, ticks_total)` from modifier `creation_time`, `duration`, and `now_secs`.
#[inline]
pub(crate) fn modifier_ticks(
    creation_time: f32,
    duration: f32,
    now_secs: f32,
) -> Option<(u32, u32)> {
    if !duration.is_finite() || duration <= 0.0 || !creation_time.is_finite() {
        return None;
    }
    let total = secs_to_ticks(duration);
    if total == 0 {
        return None;
    }
    let end = creation_time + duration;
    let left = deadline_to_ticks_left(end, now_secs).min(total);
    Some((left, total))
}

/// Advances a projectile position by `dt_secs` toward `target` at `speed`, returning
/// `(new_x, new_y, arrived)`.
#[inline]
pub(crate) fn step_tracking_pos(
    cur_x: f64,
    cur_y: f64,
    target_x: f64,
    target_y: f64,
    speed: f64,
    dt_secs: f64,
) -> (f64, f64, bool) {
    let dx = target_x - cur_x;
    let dy = target_y - cur_y;
    let dist = (dx * dx + dy * dy).sqrt();
    let step = speed.max(0.0) * dt_secs.max(0.0);
    if !dist.is_finite() || dist <= step || dist < 1.0 {
        (target_x, target_y, true)
    } else {
        let ratio = step / dist;
        (cur_x + dx * ratio, cur_y + dy * ratio, false)
    }
}

/// Advances a linear projectile position by `dt_secs` with velocity `(vx, vy)`.
#[inline]
pub(crate) fn step_linear_pos(
    cur_x: f64,
    cur_y: f64,
    vx: f64,
    vy: f64,
    dt_secs: f64,
) -> (f64, f64, f64) {
    let dx = vx * dt_secs;
    let dy = vy * dt_secs;
    let traveled = (dx * dx + dy * dy).sqrt();
    (cur_x + dx, cur_y + dy, traveled)
}

/// Converts Dota 2 `m_iTeamNum` (`2` = Radiant, `3` = Dire, `4` = Neutral) to `dotaoss_proto::Team`.
#[inline]
pub(crate) fn team_from_dota(team_num: i32) -> Option<Team> {
    match team_num {
        2 => Some(Team::Radiant),
        3 => Some(Team::Dire),
        4 | 5 => Some(Team::Neutral),
        _ => None,
    }
}

/// Resolves an array of field paths for a single entity class, returning `None` for fields absent
/// on that serializer.
pub(crate) fn paths<const N: usize>(
    entities: &Entities,
    class_id: u32,
    names: [&str; N],
) -> [Option<FieldPath>; N] {
    names.map(|name| entities.path(class_id, name).ok())
}

/// Resolves indexed field paths `prefix.0000` .. `prefix.{N-1:04}` (with optional `.suffix`).
pub(crate) fn indexed<const N: usize>(
    entities: &Entities,
    class_id: u32,
    prefix: &str,
    suffix: &str,
) -> [Option<FieldPath>; N] {
    std::array::from_fn(|i| {
        let name = if suffix.is_empty() {
            format!("{prefix}.{i:04}")
        } else {
            format!("{prefix}.{i:04}.{suffix}")
        };
        entities.path(class_id, &name).ok()
    })
}

/// Cached Source 2 position + rotation paths (`CBodyComponent.*`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PosPaths {
    pub cell_x: Option<FieldPath>,
    pub cell_y: Option<FieldPath>,
    pub vec_x: Option<FieldPath>,
    pub vec_y: Option<FieldPath>,
    pub ang_rot: Option<FieldPath>,
    pub holder: Option<FieldPath>,
}

impl PosPaths {
    pub(crate) fn resolve(entities: &Entities, class_id: u32) -> Self {
        let [cell_x, cell_y, vec_x, vec_y, ang_rot, holder] = paths(
            entities,
            class_id,
            [
                "CBodyComponent.m_cellX",
                "CBodyComponent.m_cellY",
                "CBodyComponent.m_vecX",
                "CBodyComponent.m_vecY",
                "CBodyComponent.m_angRotation",
                "CBodyComponent.m_hParent",
            ],
        );
        Self {
            cell_x,
            cell_y,
            vec_x,
            vec_y,
            ang_rot,
            holder,
        }
    }

    /// Reads raw Source 2 `(x, y)` coordinates if present. Those of a body that another one holds, as
    /// Primal Beast and Roshan do, count from a hand that the recording does not show: it is where
    /// its holder is.
    pub(crate) fn read_source2(&self, entities: &Entities, entity: &Entity) -> Option<(f64, f64)> {
        let holder = self.holder.as_ref().and_then(|path| entity.handle_at(path));
        match holder.and_then(|handle| entities.by_handle(handle)) {
            Some(holder) => Self::resolve(entities, holder.class_id()).read_own_source2(holder),
            None => self.read_own_source2(entity),
        }
    }

    /// The coordinates as the recording has them.
    fn read_own_source2(&self, entity: &Entity) -> Option<(f64, f64)> {
        let cx = entity.u32(self.cell_x.as_ref()?)?;
        let cy = entity.u32(self.cell_y.as_ref()?)?;
        let vx = entity.f32(self.vec_x.as_ref()?)?;
        let vy = entity.f32(self.vec_y.as_ref()?)?;
        let x = source2_cell_coordinate(cx, vx);
        let y = source2_cell_coordinate(cy, vy);
        if x.is_finite() && y.is_finite() {
            Some((x, y))
        } else {
            None
        }
    }

    /// Reads DotaOSS clamped `Vec2` position.
    pub(crate) fn read_vec2(&self, entities: &Entities, entity: &Entity) -> Option<Vec2> {
        let (x, y) = self.read_source2(entities, entity)?;
        Some(source2_to_vec2(x, y))
    }

    /// Reads entity yaw facing angle.
    pub(crate) fn read_facing(&self, entity: &Entity) -> Angle {
        self.ang_rot
            .as_ref()
            .and_then(|p| entity.vector3(p))
            .map_or(Angle { brads: 0 }, |rot| yaw_deg_to_angle(rot[1]))
    }
}

/// Resolves an entity's `m_pEntity.m_nameStringTableIndex` against the `"EntityNames"` string table.
pub(crate) fn entity_name<'a>(
    entity: &Entity,
    path: Option<&FieldPath>,
    tables: &'a StringTables,
) -> Option<&'a str> {
    entity_name_in(entity, path, tables.by_name("EntityNames"))
}

#[inline]
pub(crate) fn entity_name_in<'a>(
    entity: &Entity,
    path: Option<&FieldPath>,
    entity_names: Option<&'a dotadem::string_tables::Table>,
) -> Option<&'a str> {
    let idx = entity.i32(path?)?;
    if idx < 0 {
        return None;
    }
    let entry = entity_names?.get(idx as usize)?;
    std::str::from_utf8(entry.key).ok()
}

/// Resolves a unit's NPC template name (`npc_dota_neutral_*`, `npc_dota_creep_*`, etc.) from
/// `"UnitNames"` via `m_iUnitNameStringTableIndex`, falling back to `"EntityNames"`.
pub(crate) fn unit_name<'a>(
    entity: &Entity,
    unit_st_path: Option<&FieldPath>,
    ent_name_path: Option<&FieldPath>,
    tables: &'a StringTables,
) -> Option<&'a str> {
    unit_name_in(
        entity,
        unit_st_path,
        ent_name_path,
        tables.by_name("UnitNames"),
        tables.by_name("EntityNames"),
    )
}

#[inline]
pub(crate) fn unit_name_in<'a>(
    entity: &Entity,
    unit_st_path: Option<&FieldPath>,
    ent_name_path: Option<&FieldPath>,
    unit_names: Option<&'a dotadem::string_tables::Table>,
    entity_names: Option<&'a dotadem::string_tables::Table>,
) -> Option<&'a str> {
    if let Some(table) = unit_names
        && let Some(p) = unit_st_path
        && let Some(idx) = entity.i32(p)
        && idx >= 0
        && let Some(entry) = table.get(idx as usize)
        && let Ok(s) = std::str::from_utf8(entry.key)
        && !s.is_empty()
    {
        return Some(s);
    }
    entity_name_in(entity, ent_name_path, entity_names)
}

/// Reads the player of a field: nobody is -1.
#[inline]
pub(crate) fn read_player_id(entity: &Entity, path: Option<&FieldPath>) -> Option<i32> {
    entity.i32(path?).filter(|&player| player >= 0)
}

/// Reads the ability or item of a field: none is -1 or 0.
#[inline]
pub(crate) fn read_ability_id(entity: &Entity, path: Option<&FieldPath>) -> Option<u32> {
    read_u32(entity, path).filter(|&ability| ability > 0)
}

/// Reads an unsigned integer stored as `u32`, `u64`, `i32`, or `i64`.
#[inline]
pub(crate) fn read_u32(entity: &Entity, path: Option<&FieldPath>) -> Option<u32> {
    u32::try_from(entity.get(path?)?.as_u64()?).ok()
}

/// Reads a signed integer stored as `i32`, `u32`, or `i64`, as far as it is [`believed`].
#[inline]
pub(crate) fn read_i32(entity: &Entity, path: Option<&FieldPath>) -> Option<i32> {
    let told = i32::try_from(entity.get(path?)?.as_i64()?).ok()?;
    Some(believed(told))
}

/// Reads the level of a unit, which none has more of than a hero may.
#[inline]
pub(crate) fn read_unit_level(entity: &Entity, path: Option<&FieldPath>) -> Option<u8> {
    let level = read_u32(entity, path)?;
    Some(level.min(u32::from(rules::HERO_MAX_LEVEL)) as u8)
}

/// Reads a `f32` value if present and finite.
#[inline]
pub(crate) fn read_f32(entity: &Entity, path: Option<&FieldPath>) -> Option<f32> {
    entity.f32(path?).filter(|v| v.is_finite())
}

/// Reads a boolean value (supporting bool or non-zero integer fields).
#[inline]
pub(crate) fn read_bool(entity: &Entity, path: Option<&FieldPath>) -> Option<bool> {
    let value = entity.get(path?)?;
    value
        .as_bool()
        .or_else(|| value.as_u32().map(|v| v != 0))
        .or_else(|| value.as_i32().map(|v| v != 0))
}

/// Dota 2 `modifierstate` bit positions verified against Dota 7.42a (`m_nUnitState64`).
pub(crate) mod unit_state {
    pub const ROOTED: u64 = 1 << 0;
    pub const DISARMED: u64 = 1 << 1;
    pub const ATTACK_IMMUNE: u64 = 1 << 2;
    pub const SILENCED: u64 = 1 << 3;
    pub const MUTED: u64 = 1 << 4;
    pub const STUNNED: u64 = 1 << 5;
    pub const HEXED: u64 = 1 << 6;
    pub const INVISIBLE: u64 = 1 << 7;
    pub const INVULNERABLE: u64 = 1 << 8;
    pub const MAGIC_IMMUNE: u64 = 1 << 9;
    pub const FLYING: u64 = 1 << 26;
    pub const NO_UNIT_COLLISION: u64 = 1 << 27;
    pub const PASSIVES_DISABLED: u64 = 1 << 30;
    pub const OUT_OF_GAME: u64 = 1 << 33;
    pub const FLYING_FOR_PATHING: u64 = 1 << 35;
    pub const TRUESIGHT_IMMUNE: u64 = 1 << 36;
    pub const UNTARGETABLE: u64 = 1 << 37;
    pub const UNTARGETABLE_ENEMY: u64 = 1 << 39;
    pub const TETHERED: u64 = 1 << 45;
    pub const FEARED: u64 = 1 << 47;
    pub const TAUNTED: u64 = 1 << 48;
    pub const FORCED_FLYING_VISION: u64 = 1 << 50;
    pub const DEBUFF_IMMUNE: u64 = 1 << 56;

    /// Source 2 `EF_NODRAW` bit in `m_fEffects`.
    pub const EF_NODRAW: u32 = 1 << 5;
}
