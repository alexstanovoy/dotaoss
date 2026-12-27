//! Exact bidirectional mapping between `dotaoss_core` / `dotaoss_proto` types and Dota 7.42a VScript
//! names, coordinates, facings, status predicates, and modifiers.
//!
//! All 128 heroes, items, abilities, and neutral creeps are resolved directly from `dotaoss_core`
//! data tables — zero duplicated hero/item/ability lookup tables.

use std::f64::consts::PI;

use dotaoss_core::{
    ABILITIES, EFFECTS, HEROES, ITEMS, NEUTRALS, NeutralKind, ability_def, effect_def, hero_by_key,
    hero_def, hero_talent_keys, item_by_key, item_def, rules,
};
use dotaoss_proto::{
    AbilityId, Angle, ControlKind, CreepTier, DamageKind, DemoUnit, EffectId, HeroId, ItemId,
    StatusFlags, TalentSlot, Team, UnitKind,
};

use super::ir::{
    ControlKindIr, CreepTierIr, DamageKindIr, LaneCreepKindIr, Pos2, SpawnUnitKindIr,
    StatusFlagKind, TeamIr,
};

/// Exact shift between Dota 2 coordinates (`-9216..+9216`) and `DotaOSS` coordinates (`0..18432`).
pub const MAP_HALF: f64 = (rules::MAP_SIZE / 2) as f64;

/// Converts a `DotaOSS` world position into Dota 2's world coordinate frame.
#[must_use]
#[allow(clippy::float_arithmetic, reason = "dotaoss-to-Dota coordinate shift")]
pub fn dotaoss_to_dota_xy(pos: Pos2) -> (f64, f64) {
    (pos.x - MAP_HALF, pos.y - MAP_HALF)
}

/// Converts a Dota 2 world position back into `DotaOSS`'s coordinate frame.
#[must_use]
#[allow(clippy::float_arithmetic, reason = "Dota-to-DotaOSS coordinate shift")]
pub fn dota_to_dotaoss_pos(x: f64, y: f64) -> Pos2 {
    Pos2::new(x + MAP_HALF, y + MAP_HALF)
}

/// Converts `DotaOSS` [`Angle::brads`] (`0..65536`, `0 = +X`, CCW) to degrees `[0, 360)`.
#[must_use]
#[allow(clippy::float_arithmetic, reason = "angle conversion for IR/VScript")]
pub fn angle_to_deg(angle: Angle) -> f64 {
    f64::from(angle.brads) * 360.0 / 65_536.0
}

/// Converts degrees `[0, 360)` (`0 = +X`, CCW) into a unit 2D forward vector `(cos, sin)`.
#[must_use]
#[allow(
    clippy::float_arithmetic,
    reason = "trig conversion for VScript forward vector"
)]
pub fn deg_to_forward_xy(deg: f64) -> (f64, f64) {
    let rad = deg * PI / 180.0;
    (rad.cos(), rad.sin())
}

/// Resolves a [`HeroId`] to its canonical Dota 7.42a unit key (`"npc_dota_hero_..."`).
#[must_use]
pub fn hero_key(id: HeroId) -> Option<&'static str> {
    hero_def(id).map(|d| d.key)
}

/// Resolves a Dota 7.42a hero key (`"npc_dota_hero_..."`) to its [`HeroId`].
#[must_use]
pub fn resolve_hero_key(key: &str) -> Option<HeroId> {
    hero_by_key(key)
}

/// Resolves an [`ItemId`] to its canonical Dota 7.42a item key (`"item_..."`).
#[must_use]
pub fn item_key(id: ItemId) -> Option<&'static str> {
    item_def(id).map(|d| d.key)
}

/// Resolves a Dota 7.42a item key (`"item_..."`) to its [`ItemId`].
#[must_use]
pub fn resolve_item_key(key: &str) -> Option<ItemId> {
    item_by_key(key)
}

/// Resolves an [`AbilityId`] to its canonical Dota 7.42a ability key.
#[must_use]
pub fn ability_key(id: AbilityId) -> Option<&'static str> {
    ability_def(id).map(|d| d.key)
}

/// Resolves a Dota 7.42a ability key to its [`AbilityId`].
#[must_use]
pub fn resolve_ability_key(key: &str) -> Option<AbilityId> {
    ABILITIES.iter().find(|d| d.key == key).map(|d| d.id)
}

/// Resolves a hero's [`TalentSlot`] to its Dota 7.42a `"special_bonus_..."` ability key.
#[must_use]
pub fn talent_key(hero: HeroId, slot: TalentSlot) -> Option<&'static str> {
    if let Some(keys) = hero_talent_keys(hero)
        && let Some(&k) = keys.get(usize::from(slot.index()))
    {
        return Some(k);
    }
    hero_def(hero)?
        .talents?
        .get(usize::from(slot.index()))
        .map(|t| t.key())
}

/// Resolves a neutral unit key (`"npc_dota_neutral_..."`) to its [`NeutralKind`].
#[must_use]
pub fn resolve_neutral_key(key: &str) -> Option<NeutralKind> {
    NEUTRALS.iter().find(|n| n.unit == key).map(|n| n.kind)
}

/// Returns all registered heroes directly from `dotaoss_core::HEROES`.
#[must_use]
pub fn all_heroes() -> &'static [dotaoss_core::HeroDef] {
    &HEROES
}

/// Returns all registered items directly from `dotaoss_core::ITEMS`.
#[must_use]
pub fn all_items() -> &'static [dotaoss_core::ItemDef] {
    &ITEMS
}

/// Converts [`Team`] into [`TeamIr`].
#[must_use]
pub const fn team_to_ir(team: Team) -> TeamIr {
    match team {
        Team::Radiant => TeamIr::Radiant,
        Team::Dire => TeamIr::Dire,
        Team::Neutral | Team::Demo => TeamIr::Neutral,
    }
}

/// Converts [`TeamIr`] into [`Team`].
#[must_use]
pub const fn ir_to_team(team: TeamIr) -> Team {
    match team {
        TeamIr::Radiant => Team::Radiant,
        TeamIr::Dire => Team::Dire,
        TeamIr::Neutral => Team::Neutral,
    }
}

/// Dota 7.42a VScript team constant name for [`TeamIr`].
#[must_use]
pub const fn dota_team_const(team: TeamIr) -> &'static str {
    match team {
        TeamIr::Radiant => "DOTA_TEAM_GOODGUYS",
        TeamIr::Dire => "DOTA_TEAM_BADGUYS",
        TeamIr::Neutral => "DOTA_TEAM_NEUTRALS",
    }
}

/// Returns the Dota 7.42a modifier key (`"modifier_..."`) for a wire [`EffectId`].
#[must_use]
pub fn effect_key(id: EffectId) -> Option<&'static str> {
    effect_def(id).map(|def| def.key)
}

/// Resolves a Dota 7.42a modifier key (`"modifier_..."`) into its wire [`EffectId`].
#[must_use]
pub fn resolve_effect_key(key: &str) -> Option<EffectId> {
    EFFECTS
        .iter()
        .find(|def| !def.retired && def.key == key)
        .map(|def| def.id)
}

/// Converts [`DamageKind`] into [`DamageKindIr`].
#[must_use]
pub const fn damage_kind_to_ir(kind: DamageKind) -> DamageKindIr {
    match kind {
        DamageKind::Physical => DamageKindIr::Physical,
        DamageKind::Magical => DamageKindIr::Magical,
        DamageKind::Pure => DamageKindIr::Pure,
    }
}

/// Converts [`DamageKindIr`] into [`DamageKind`].
#[must_use]
pub const fn ir_to_damage_kind(kind: DamageKindIr) -> DamageKind {
    match kind {
        DamageKindIr::Physical => DamageKind::Physical,
        DamageKindIr::Magical => DamageKind::Magical,
        DamageKindIr::Pure => DamageKind::Pure,
    }
}

/// Dota 7.42a VScript damage type constant for [`DamageKindIr`].
#[must_use]
pub const fn dota_damage_type_const(kind: DamageKindIr) -> &'static str {
    match kind {
        DamageKindIr::Physical => "DAMAGE_TYPE_PHYSICAL",
        DamageKindIr::Magical => "DAMAGE_TYPE_MAGICAL",
        DamageKindIr::Pure => "DAMAGE_TYPE_PURE",
    }
}

/// Converts [`ControlKind`] into [`ControlKindIr`].
#[must_use]
pub const fn control_kind_to_ir(kind: ControlKind) -> ControlKindIr {
    match kind {
        ControlKind::Stun => ControlKindIr::Stun,
        ControlKind::Root => ControlKindIr::Root,
        ControlKind::Disarm => ControlKindIr::Disarm,
        ControlKind::Silence => ControlKindIr::Silence,
        ControlKind::Break => ControlKindIr::Break,
        ControlKind::Mute => ControlKindIr::Mute,
        ControlKind::Hex => ControlKindIr::Hex,
        ControlKind::Ethereal => ControlKindIr::Ethereal,
    }
}

/// Converts [`ControlKindIr`] into [`ControlKind`].
#[must_use]
pub const fn ir_to_control_kind(kind: ControlKindIr) -> ControlKind {
    match kind {
        ControlKindIr::Stun => ControlKind::Stun,
        ControlKindIr::Root => ControlKind::Root,
        ControlKindIr::Disarm => ControlKind::Disarm,
        ControlKindIr::Silence => ControlKind::Silence,
        ControlKindIr::Break | ControlKindIr::SilverEdgeBreak => ControlKind::Break,
        ControlKindIr::Mute => ControlKind::Mute,
        ControlKindIr::Hex => ControlKind::Hex,
        ControlKindIr::Ethereal => ControlKind::Ethereal,
    }
}

/// Built-in Dota 7.42a modifier name for [`ControlKindIr`].
///
/// Generic [`ControlKindIr::Break`] applies `modifier_silver_edge_debuff` with `ability = nil`
/// (disabling passives without Silver Edge's 200 move-speed cap), whereas
/// [`ControlKindIr::SilverEdgeBreak`] backs it with `item_silver_edge` via
/// [`dota_control_backing_item`].
#[must_use]
pub const fn dota_control_modifier(kind: ControlKindIr) -> &'static str {
    match kind {
        ControlKindIr::Stun => "modifier_stunned",
        ControlKindIr::Root => "modifier_rooted",
        ControlKindIr::Disarm => "modifier_disarmed",
        ControlKindIr::Silence => "modifier_silence",
        ControlKindIr::Break | ControlKindIr::SilverEdgeBreak => "modifier_silver_edge_debuff",
        ControlKindIr::Mute => "modifier_muted",
        ControlKindIr::Hex => "modifier_sheepstick_debuff",
        ControlKindIr::Ethereal => "modifier_ghost_state",
    }
}

/// Optional backing item key required for real item-parameterized modifiers in Dota 7.42a.
///
/// Generic [`ControlKindIr::Break`] deliberately returns `None` so it never applies Silver Edge's
/// `max_movement_speed = 200` cap.
#[must_use]
pub const fn dota_control_backing_item(kind: ControlKindIr) -> Option<&'static str> {
    match kind {
        ControlKindIr::Hex => Some("item_sheepstick"),
        ControlKindIr::Ethereal => Some("item_ghost"),
        ControlKindIr::SilverEdgeBreak => Some("item_silver_edge"),
        ControlKindIr::Stun
        | ControlKindIr::Root
        | ControlKindIr::Disarm
        | ControlKindIr::Silence
        | ControlKindIr::Break
        | ControlKindIr::Mute => None,
    }
}

/// Converts [`StatusFlagKind`] into its [`StatusFlags`] bit mask in `dotaoss_proto`.
#[must_use]
pub const fn status_flag_bit(flag: StatusFlagKind) -> u32 {
    match flag {
        StatusFlagKind::Stunned => StatusFlags::STUNNED,
        StatusFlagKind::Silenced => StatusFlags::SILENCED,
        StatusFlagKind::Rooted => StatusFlags::ROOTED,
        StatusFlagKind::Muted => StatusFlags::MUTED,
        StatusFlagKind::Hexed => StatusFlags::HEXED,
        StatusFlagKind::Disarmed => StatusFlags::DISARMED,
        StatusFlagKind::Ethereal => StatusFlags::ETHEREAL,
        StatusFlagKind::DebuffImmune => StatusFlags::DEBUFF_IMMUNE | StatusFlags::MAGIC_IMMUNE,
        StatusFlagKind::Invulnerable => StatusFlags::INVULNERABLE,
        StatusFlagKind::Invisible => StatusFlags::INVISIBLE,
        StatusFlagKind::Broken => StatusFlags::BROKEN,
        StatusFlagKind::Taunted => StatusFlags::TAUNTED,
        StatusFlagKind::Phased => StatusFlags::PHASED,
    }
}

/// Converts a single [`StatusFlags`] bit into [`StatusFlagKind`], if supported.
#[must_use]
pub const fn status_flag_from_bit(bit: u32) -> Option<StatusFlagKind> {
    match bit {
        StatusFlags::STUNNED => Some(StatusFlagKind::Stunned),
        StatusFlags::SILENCED => Some(StatusFlagKind::Silenced),
        StatusFlags::ROOTED => Some(StatusFlagKind::Rooted),
        StatusFlags::MUTED => Some(StatusFlagKind::Muted),
        StatusFlags::HEXED => Some(StatusFlagKind::Hexed),
        StatusFlags::DISARMED => Some(StatusFlagKind::Disarmed),
        StatusFlags::ETHEREAL => Some(StatusFlagKind::Ethereal),
        StatusFlags::DEBUFF_IMMUNE | StatusFlags::MAGIC_IMMUNE => {
            Some(StatusFlagKind::DebuffImmune)
        }
        StatusFlags::INVULNERABLE => Some(StatusFlagKind::Invulnerable),
        StatusFlags::INVISIBLE => Some(StatusFlagKind::Invisible),
        StatusFlags::BROKEN => Some(StatusFlagKind::Broken),
        StatusFlags::TAUNTED => Some(StatusFlagKind::Taunted),
        StatusFlags::PHASED => Some(StatusFlagKind::Phased),
        _ => None,
    }
}

/// Dota 7.42a VScript Lua predicate expression evaluating a [`StatusFlagKind`] on unit `u`.
///
/// Note:
/// - In Dota 7.42a, BKB sets `u:IsDebuffImmune()` (`IsMagicImmune()` returns `false`), so
///   `DebuffImmune` checks both `IsDebuffImmune` and `IsMagicImmune`.
/// - `Ethereal` checks the explicit Dota 7.42a ethereal modifier list via `is_ethereal(u)` rather
///   than `u:IsAttackImmune()`, because invulnerability (fountain, banish, untargetability) also
///   sets `IsAttackImmune()` without making the unit ethereal.
#[must_use]
pub const fn dota_status_expr(flag: StatusFlagKind) -> &'static str {
    match flag {
        StatusFlagKind::Stunned => "u:IsStunned()",
        StatusFlagKind::Silenced => "u:IsSilenced()",
        StatusFlagKind::Rooted => "u:IsRooted()",
        StatusFlagKind::Muted => "u:IsMuted()",
        StatusFlagKind::Hexed => "u:IsHexed()",
        StatusFlagKind::Disarmed => "u:IsDisarmed()",
        StatusFlagKind::Ethereal => "is_ethereal(u)",
        StatusFlagKind::DebuffImmune => {
            "((u.IsDebuffImmune and u:IsDebuffImmune()) or u:IsMagicImmune())"
        }
        StatusFlagKind::Invulnerable => "u:IsInvulnerable()",
        StatusFlagKind::Invisible => "u:IsInvisible()",
        StatusFlagKind::Broken => "u:PassivesDisabled()",
        StatusFlagKind::Taunted => "(u.IsTaunted and u:IsTaunted() or false)",
        StatusFlagKind::Phased => {
            "((u.IsPhased and u:IsPhased()) or (u.HasNoCollision and u:HasNoCollision()) or u:HasModifier(\"modifier_phased\") or false)"
        }
    }
}

/// Converts [`DemoUnit`] into [`SpawnUnitKindIr`].
#[must_use]
pub fn demo_unit_to_ir(unit: DemoUnit) -> Option<SpawnUnitKindIr> {
    match unit {
        DemoUnit::LaneCreep { kind, tier } => {
            let creep = match kind.kind() {
                UnitKind::CreepMelee => LaneCreepKindIr::Melee,
                UnitKind::CreepRanged => LaneCreepKindIr::Ranged,
                UnitKind::CreepSiege => LaneCreepKindIr::Siege,
                UnitKind::CreepFlagbearer => LaneCreepKindIr::Flagbearer,
                _ => return None,
            };
            let tier = match tier {
                CreepTier::Normal => CreepTierIr::Normal,
                CreepTier::Super => CreepTierIr::Super,
                CreepTier::Mega => CreepTierIr::Mega,
            };
            Some(SpawnUnitKindIr::LaneCreep { creep, tier })
        }
        DemoUnit::Neutral { id } => {
            let kind = NeutralKind::of(id)?;
            Some(SpawnUnitKindIr::Neutral {
                unit_key: kind.neutral().unit.to_string(),
            })
        }
    }
}

/// Converts [`SpawnUnitKindIr`] into a Dota 7.42a `CreateUnitByName` unit name.
#[must_use]
pub fn dota_spawn_unit_name(unit: &SpawnUnitKindIr, team: TeamIr) -> String {
    match unit {
        SpawnUnitKindIr::LaneCreep { creep, tier } => {
            let side = match team {
                TeamIr::Dire => "badguys",
                TeamIr::Radiant | TeamIr::Neutral => "goodguys",
            };
            let prefix = match tier {
                CreepTierIr::Normal => "",
                CreepTierIr::Super => "_upgraded",
                CreepTierIr::Mega => "_upgraded_mega",
            };
            match creep {
                LaneCreepKindIr::Melee => format!("npc_dota_creep_{side}_melee{prefix}"),
                LaneCreepKindIr::Ranged => format!("npc_dota_creep_{side}_ranged{prefix}"),
                LaneCreepKindIr::Flagbearer => format!("npc_dota_creep_{side}_flagbearer{prefix}"),
                LaneCreepKindIr::Siege => format!("npc_dota_{side}_siege{prefix}"),
            }
        }
        SpawnUnitKindIr::Neutral { unit_key } => unit_key.clone(),
        SpawnUnitKindIr::TargetDummy => "npc_dota_hero_target_dummy".to_string(),
    }
}

/// Converts [`SpawnUnitKindIr`] back to [`DemoUnit`] for `DotaOSS` execution (`None` for TargetDummy).
#[must_use]
pub fn ir_to_demo_unit(unit: &SpawnUnitKindIr) -> Option<DemoUnit> {
    match unit {
        SpawnUnitKindIr::LaneCreep { creep, tier } => {
            let kind = match creep {
                LaneCreepKindIr::Melee => dotaoss_proto::LaneCreepKind::MELEE,
                LaneCreepKindIr::Ranged => dotaoss_proto::LaneCreepKind::RANGED,
                LaneCreepKindIr::Siege => dotaoss_proto::LaneCreepKind::SIEGE,
                LaneCreepKindIr::Flagbearer => dotaoss_proto::LaneCreepKind::FLAGBEARER,
            };
            let tier = match tier {
                CreepTierIr::Normal => CreepTier::Normal,
                CreepTierIr::Super => CreepTier::Super,
                CreepTierIr::Mega => CreepTier::Mega,
            };
            Some(DemoUnit::LaneCreep { kind, tier })
        }
        SpawnUnitKindIr::Neutral { unit_key } => {
            let kind = resolve_neutral_key(unit_key)?;
            Some(DemoUnit::Neutral { id: kind.id() })
        }
        SpawnUnitKindIr::TargetDummy => None,
    }
}

/// Returns `true` when `item_key` is a toggleable item in Dota 7.42a (`Behavior::TOGGLE`, e.g.
/// `item_armlet`, `item_berserkers_sabatons`, `item_radiance`, `item_rapier`), which requires
/// `DOTA_UNIT_ORDER_CAST_TOGGLE` rather than `DOTA_UNIT_ORDER_CAST_NO_TARGET`.
#[must_use]
pub(crate) fn is_toggle_item(item_key: &str) -> bool {
    super::order_encode::is_toggle_item(item_key)
}
