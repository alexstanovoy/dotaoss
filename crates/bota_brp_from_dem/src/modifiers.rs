//! Live modifier tracking from Source 2's `ActiveModifiers` string table.
//!
//! Tracks active buff/debuff entries per parent entity for:
//! - side-bound true-sight / reveal grants used in `seen_by`,
//! - `UnitView::effects` (`EffectView` entries validated against visible casters),
//! - hero consumed upgrades (Aghanim's Shard, Scepter Blessing, Moon Shard) and illusion/reincarnation flags.

use std::collections::BTreeMap;

use bota_proto::game_limits::MAX_RELOCATE_WARNINGS;
use bota_proto::limits::MAX_EFFECTS_PER_UNIT;
use bota_proto::{
    AbilityId, EffectId, EffectView, EntityId, GroundZoneView, HeroUpgrades, Inflictor,
    RelocateWarning, Team,
};
use dotadem::modifiers::{ModifierEntry, ModifierEntryType};
use dotadem::string_tables::Table;
use dotadem::{Handle, StringTables};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::catalogue::catalogue;
use crate::fields::{deadline_to_ticks_left, modifier_ticks, source2_to_vec2};

/// Hard bound on `ActiveModifiers` string-table slots to guard against malicious inputs.
const MAX_ACTIVE_MODIFIER_SLOTS: usize = 32_768;

/// Stored metadata for one active modifier slot.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LiveModifier {
    pub parent_index: u32,
    pub parent_handle: u32,
    pub mod_index: i32,
    pub serial_num: i32,
    pub modifier_class: Option<i32>,
    pub ability_level: i32,
    pub stack_count: i32,
    pub damage: Option<i32>,
    pub move_slow: Option<f32>,
    pub creation_time: f32,
    pub duration: f32,
    pub channel_time: f32,
    pub caster_handle: Option<u32>,
    pub aura_owner_handle: Option<u32>,
    pub aura: bool,
    pub ability_handle: Option<u32>,
    pub custom_entity_handle: Option<u32>,
    pub v_end: Option<(f64, f64)>,
    pub subtle: bool,
    pub stats_only: bool,
}

/// Extracted live `modifier_teleporting` record for `WorldView::teleports`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ActiveTeleportMod {
    pub parent_handle: u32,
    pub destination_s2: (f64, f64),
    pub creation_time: f32,
    pub duration: f32,
    pub custom_entity_handle: Option<u32>,
}

#[derive(Clone, Copy)]
pub(crate) struct IllusionOrigin {
    pub created_at: u32,
    pub caster: u32,
    pub inflictor: Inflictor,
}

fn select_illusion_birth<'a>(
    parent: Handle,
    now_secs: f32,
    modifiers: impl Iterator<Item = (&'a str, &'a LiveModifier)>,
    resolve_inflictor: impl Fn(u32) -> Option<Inflictor>,
) -> Option<(u32, Option<IllusionOrigin>)> {
    let mut generic_birth = None;
    let mut origin = None;
    for (name, modifier) in modifiers {
        if !matches!(
            name,
            "modifier_illusion" | "modifier_terrorblade_conjureimage" | "modifier_manta"
        ) || modifier.is_expired(now_secs)
            || !modifier.creation_time.is_finite()
            || modifier.creation_time <= 0.0
        {
            continue;
        }
        let created_at = modifier.creation_time.to_bits();
        if name == "modifier_illusion" {
            generic_birth = generic_birth.max(Some(created_at));
            continue;
        }
        let inflictor = if name == "modifier_manta" {
            Inflictor::Item(bota_proto::ItemId::MANTA)
        } else {
            Inflictor::Ability(AbilityId::CONJURE_IMAGE)
        };
        if let Some(caster) = modifier.caster_handle
            && caster != parent.raw()
            && Handle::from_raw(caster).is_valid()
            && modifier.ability_handle.and_then(&resolve_inflictor) == Some(inflictor)
            && origin.is_none_or(|old: IllusionOrigin| {
                created_at > old.created_at
                    || (created_at == old.created_at && matches!(inflictor, Inflictor::Item(_)))
            })
        {
            origin = Some(IllusionOrigin {
                created_at,
                caster,
                inflictor,
            });
        }
    }
    let created_at = generic_birth.or(origin.map(|origin| origin.created_at))?;
    Some((
        created_at,
        origin.filter(|origin| origin.created_at == created_at),
    ))
}

pub(crate) fn attribute_terrorblade_illusion(
    effects: &mut [EffectView],
    origin: Option<IllusionOrigin>,
    resolve_caster: impl Fn(u32) -> Option<EntityId>,
) {
    for illusion in effects
        .iter_mut()
        .filter(|effect| effect.id == EffectId::ILLUSION)
    {
        if let Some(origin) = origin {
            illusion.inflictor = Some(origin.inflictor);
            illusion.caster = resolve_caster(origin.caster);
        } else if illusion.inflictor == Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE)) {
            // The generic modifier can name a spell used by the original hero.
            // Only the creating modifier makes this body's origin public.
            illusion.inflictor = None;
            illusion.caster = None;
        }
    }
}

impl LiveModifier {
    fn projected_stacks(&self, effect: EffectId, now_secs: f32) -> Option<u32> {
        if effect == EffectId::UNHOLY_STRENGTH && self.creation_time.is_finite() {
            #[allow(clippy::float_arithmetic, reason = "Source 2 timestamps are binary32")]
            let age = crate::fields::secs_to_ticks(now_secs - self.creation_time);
            return Some(age.min(u32::from(bota_core::UNHOLY_RAMP_TICKS)));
        }
        (self.stack_count > 0).then_some(self.stack_count as u32)
    }

    /// Resolves the modifier name from `"ModifierNames"`.
    pub(crate) fn name<'a>(&self, tables: &'a StringTables) -> Option<&'a str> {
        let idx = usize::try_from(self.modifier_class?).ok()?;
        let bytes = tables.by_name("ModifierNames")?.get(idx)?.key;
        std::str::from_utf8(bytes).ok()
    }

    pub(crate) fn contributes_stats(&self, now_secs: f32) -> bool {
        // The recorded duration of an aura is its linger after leaving. The
        // live table removes the effect when the linger ends.
        self.aura || !self.is_expired(now_secs)
    }

    /// Whether this modifier has expired according to `now_secs`.
    ///
    /// Aura modifiers (`self.aura == true`) store their post-exit linger duration (typically 0.5 s)
    /// in `duration` and stay live in `ActiveModifiers` for the entire time the unit remains inside
    /// the aura, so only `ModifierEntryType::REMOVED` ends them.
    pub(crate) fn is_expired(&self, now_secs: f32) -> bool {
        if self.aura {
            return false;
        }
        #[allow(
            clippy::float_arithmetic,
            reason = "checking Source 2 GameTime_t modifier expiry"
        )]
        {
            self.duration.is_finite()
                && self.duration > 0.0
                && self.creation_time.is_finite()
                && now_secs.is_finite()
                && now_secs > self.creation_time + self.duration + 0.1
        }
    }
}

/// Pre-classified metadata for one `"ModifierNames"` string-table index.
#[derive(Clone, Debug)]
struct CachedModClass {
    name: Box<str>,
    effect: Option<EffectId>,
    is_reveal: bool,
    is_teleport: bool,
    is_relocate: bool,
    is_acorn: bool,
    ground_zone: Option<(AbilityId, i32)>,
    tactical_thinker: bool,
    flag_tag: ModFlagTag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModFlagTag {
    None,
    Illusion,
    Bauble,
    CloneModifier,
    TruesightImmune,
    LargoRhapsody,
    FlyingVision,
    RavensVeilBlind,
    NightmareBlind,
    ReflectionIllusion,
    Edda,
    Shard,
    ScepterConsumed,
    ScepterActive,
    MoonShardConsumed,
    Reincarnating,
    SongSleep,
    HasteRune,
    PhaseActive,
    WindwalkActive,
    Smoked,
    MomBerserk,
    Overpower,
    FocusFire,
    UrsaEnrage,
    SbBulldoze,
    Windrun,
    PaBlur,
    BanishNodrawExempt,
    SlowOnly,
    DotOnly,
    SlowAndDot,
}

impl CachedModClass {
    fn from_name(name: &str) -> Self {
        let flag_tag = match name {
            "modifier_illusion" => ModFlagTag::Illusion,
            "modifier_item_enchanters_bauble" => ModFlagTag::Bauble,
            "modifier_arc_warden_tempest_double"
            | "modifier_dazzle_nothl_projection_soul_clone" => ModFlagTag::CloneModifier,
            "modifier_slark_shadow_dance"
            | "modifier_slark_depth_shroud"
            | "modifier_invisible_truesight_immune" => ModFlagTag::TruesightImmune,
            "modifier_largo_amphibian_rhapsody_self" => ModFlagTag::LargoRhapsody,
            "modifier_night_stalker_darkness"
            | "modifier_batrider_firefly"
            | "modifier_winter_wyvern_arctic_burn_flight" => ModFlagTag::FlyingVision,
            "modifier_kez_ravens_veil_blind" => ModFlagTag::RavensVeilBlind,
            "modifier_bane_nightmare" => ModFlagTag::NightmareBlind,
            "modifier_terrorblade_reflection_invulnerability" => ModFlagTag::ReflectionIllusion,
            "modifier_winter_wyvern_eldwurms_edda" | "modifier_item_eldwurms_edda" => {
                ModFlagTag::Edda
            }
            "modifier_item_aghanims_shard" => ModFlagTag::Shard,
            "modifier_item_ultimate_scepter_consumed" => ModFlagTag::ScepterConsumed,
            "modifier_item_ultimate_scepter" => ModFlagTag::ScepterActive,
            "modifier_item_moon_shard_consumed" => ModFlagTag::MoonShardConsumed,
            "modifier_aegis_regen" | "modifier_skeleton_king_reincarnation_scepter_active" => {
                ModFlagTag::Reincarnating
            }
            "modifier_naga_siren_song_of_the_siren" => ModFlagTag::SongSleep,
            "modifier_rune_haste" => ModFlagTag::HasteRune,
            "modifier_item_phase_boots_active" => ModFlagTag::PhaseActive,
            "modifier_item_silver_edge_windwalk" | "modifier_item_invisibility_edge_windwalk" => {
                ModFlagTag::WindwalkActive
            }
            "modifier_smoke_of_deceit" => ModFlagTag::Smoked,
            "modifier_item_mask_of_madness_berserk" => ModFlagTag::MomBerserk,
            "modifier_ursa_overpower" => ModFlagTag::Overpower,
            "modifier_windrunner_focusfire" => ModFlagTag::FocusFire,
            "modifier_ursa_enrage" => ModFlagTag::UrsaEnrage,
            "modifier_spirit_breaker_bulldoze" => ModFlagTag::SbBulldoze,
            "modifier_windrunner_windrun" => ModFlagTag::Windrun,
            "modifier_phantom_assassin_blur_active" | "modifier_phantom_assassin_blur" => {
                ModFlagTag::PaBlur
            }
            "modifier_morphling_waveform"
            | "modifier_shadow_demon_disruption"
            | "modifier_void_spirit_dissimilate_phase"
            | "modifier_obsidian_destroyer_astral_imprisonment_prison"
            | "modifier_puck_phase_shift"
            | "modifier_phoenix_supernova_hiding"
            | "modifier_tusk_snowball_movement"
            | "modifier_tusk_snowball_movement_friendly"
            | "modifier_brewmaster_primal_split"
            | "modifier_ember_spirit_sleight_of_fist_caster"
            | "modifier_ember_spirit_sleight_of_fist_caster_invulnerability"
            | "modifier_juggernaut_omnislash"
            | "modifier_phantom_lancer_doppelwalk_phase"
            | "modifier_phantomlancer_dopplewalk_phase"
            | "modifier_riki_tricks_of_the_trade_phase"
            | "modifier_storm_spirit_ball_lightning" => ModFlagTag::BanishNodrawExempt,
            _ => {
                let slow = is_slow_modifier_name(name);
                let dot =
                    name.contains("burn") || name.contains("poison") || name.contains("venom");
                match (slow, dot) {
                    (true, true) => ModFlagTag::SlowAndDot,
                    (true, false) => ModFlagTag::SlowOnly,
                    (false, true) => ModFlagTag::DotOnly,
                    (false, false) => ModFlagTag::None,
                }
            }
        };
        Self {
            name: name.into(),
            effect: catalogue().effect_by_key(name),
            is_reveal: is_reveal_modifier(name),
            is_teleport: name == "modifier_teleporting",
            is_relocate: name == "modifier_wisp_relocate_thinker",
            is_acorn: matches!(
                name,
                "modifer_hoodwink_acorn_shot_tree_thinker"
                    | "modifier_hoodwink_acorn_shot_tree_thinker"
            ),
            ground_zone: ground_zone_spec(name),
            tactical_thinker: is_tactical_thinker(name),
            flag_tag,
        }
    }
}

/// Tracks all live modifiers indexed by `ActiveModifiers` slot and grouped by parent entity index.
#[derive(Default)]
pub(crate) struct ModifierTracker {
    slots: Vec<Option<LiveModifier>>,
    by_parent: FxHashMap<u32, Vec<usize>>,
    class_cache: Vec<Option<CachedModClass>>,
}

impl ModifierTracker {
    pub(crate) fn new() -> Self {
        Self {
            slots: Vec::new(),
            by_parent: FxHashMap::default(),
            class_cache: Vec::new(),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.slots.clear();
        self.by_parent.clear();
        self.class_cache.clear();
    }

    #[inline]
    fn cached_class(&self, modifier_class: Option<i32>) -> Option<&CachedModClass> {
        let idx = usize::try_from(modifier_class?).ok()?;
        self.class_cache.get(idx)?.as_ref()
    }

    /// Resolves a modifier's name via the O(1) `"ModifierNames"` cache, falling back to `tables`.
    #[inline]
    pub(crate) fn modifier_name<'a>(
        &'a self,
        m: &LiveModifier,
        tables: &'a StringTables,
    ) -> Option<&'a str> {
        if let Some(cached) = self.cached_class(m.modifier_class) {
            return Some(&cached.name);
        }
        m.name(tables)
    }

    /// Observes one write to any string table; tracks `"ActiveModifiers"` and caches `"ModifierNames"`.
    pub(crate) fn observe(&mut self, table: &Table, index: usize) {
        if table.name() == "ModifierNames" {
            if index >= MAX_ACTIVE_MODIFIER_SLOTS {
                return;
            }
            if index >= self.class_cache.len() {
                self.class_cache.resize(index + 1, None);
            }
            self.class_cache[index] = table
                .get(index)
                .and_then(|entry| std::str::from_utf8(entry.key).ok())
                .map(CachedModClass::from_name);
            return;
        }
        if table.name() != "ActiveModifiers" || index >= MAX_ACTIVE_MODIFIER_SLOTS {
            return;
        }
        let Some(write) = table.get(index) else {
            return;
        };
        let Some(bytes) = write.value else {
            self.remove_slot(index);
            return;
        };
        let Ok(entry) = ModifierEntry::decode(bytes) else {
            return;
        };
        match entry.entry_type.unwrap_or(ModifierEntryType::ACTIVE) {
            ModifierEntryType::ACTIVE => {
                // Mischief's self modifier carries stats with the display-active bit clear.
                // Stat consumers verify its name and inflictor before using it.
                let stats_only = entry.active == Some(false);
                let key = entry.key();
                if stats_only
                    && (key.is_none()
                        || entry.caster != entry.parent
                        || entry.ability.is_none()
                        || entry.movement_speed.is_none())
                {
                    self.remove_slot(index);
                    return;
                }
                let Some(key) = key else {
                    return;
                };
                let parent_raw = key.parent_handle;
                let parent_handle = Handle::from_raw(parent_raw);
                if !parent_handle.is_valid() {
                    self.remove_slot(index);
                    return;
                }
                let parent_index = parent_handle.index();
                self.remove_slot(index);
                if index >= self.slots.len() {
                    self.slots.resize(index + 1, None);
                }
                let v_end = entry
                    .v_end()
                    .ok()
                    .flatten()
                    .and_then(|v| Some((f64::from(v.x?), f64::from(v.y?))))
                    .filter(|&(x, y)| x.is_finite() && y.is_finite());
                let live = LiveModifier {
                    parent_index,
                    parent_handle: parent_raw,
                    mod_index: key.index,
                    serial_num: key.serial_num,
                    modifier_class: entry.modifier_class,
                    ability_level: entry.ability_level.unwrap_or(0),
                    stack_count: entry.stack_count.unwrap_or(0),
                    damage: entry.damage,
                    move_slow: entry.move_slow,
                    creation_time: entry.creation_time.unwrap_or(0.0),
                    duration: entry.duration.unwrap_or(-1.0),
                    channel_time: entry.channel_time.unwrap_or(0.0),
                    caster_handle: entry.caster,
                    aura_owner_handle: entry.aura_owner,
                    aura: entry.aura == Some(true),
                    ability_handle: entry.ability,
                    custom_entity_handle: entry.custom_entity,
                    v_end,
                    subtle: entry.subtle.unwrap_or(false),
                    stats_only,
                };
                self.slots[index] = Some(live);
                self.by_parent.entry(parent_index).or_default().push(index);
            }
            ModifierEntryType::REMOVED => {
                self.remove_slot(index);
            }
            _ => {}
        }
    }

    fn remove_slot(&mut self, index: usize) {
        if let Some(prev) = self.slots.get_mut(index).and_then(Option::take)
            && let Some(list) = self.by_parent.get_mut(&prev.parent_index)
        {
            list.retain(|&s| s != index);
            if list.is_empty() {
                self.by_parent.remove(&prev.parent_index);
            }
        }
    }

    /// Iterates live modifiers attached to `parent_index` matching `parent_handle`.
    pub(crate) fn for_entity(
        &self,
        parent_index: u32,
        parent_handle: u32,
    ) -> impl Iterator<Item = &LiveModifier> {
        self.for_entity_stats(parent_index, parent_handle)
            .filter(|modifier| !modifier.stats_only)
    }

    pub(crate) fn for_entity_stats(
        &self,
        parent_index: u32,
        parent_handle: u32,
    ) -> impl Iterator<Item = &LiveModifier> {
        self.by_parent
            .get(&parent_index)
            .into_iter()
            .flat_map(move |slots| {
                slots.iter().filter_map(move |&idx| {
                    self.slots
                        .get(idx)
                        .and_then(|s| s.as_ref())
                        .filter(|m| m.parent_handle == parent_handle)
                })
            })
    }

    /// The generic modifier identifies the lifetime even if its creator is unknown.
    pub(crate) fn illusion_birth(
        &self,
        parent: Handle,
        now_secs: f32,
        tables: &StringTables,
        resolve_inflictor: impl Fn(u32) -> Option<Inflictor>,
    ) -> Option<(u32, Option<IllusionOrigin>)> {
        select_illusion_birth(
            parent,
            now_secs,
            self.for_entity(parent.index(), parent.raw())
                .filter_map(|modifier| Some((self.modifier_name(modifier, tables)?, modifier))),
            resolve_inflictor,
        )
    }

    /// Checks whether `observer` has an active reveal / true-sight grant on `parent`.
    pub(crate) fn is_revealed_to(
        &self,
        parent_index: u32,
        parent_handle: u32,
        observer: Team,
        now_secs: f32,
        tables: &StringTables,
        team_of_handle: impl Fn(u32) -> Option<Team>,
    ) -> bool {
        for m in self.for_entity(parent_index, parent_handle) {
            if m.is_expired(now_secs) {
                continue;
            }
            if let Some(cached) = self.cached_class(m.modifier_class) {
                if !cached.is_reveal {
                    continue;
                }
            } else {
                let Some(name) = m.name(tables) else {
                    continue;
                };
                if !is_reveal_modifier(name) {
                    continue;
                }
            }
            let caster_team = m
                .caster_handle
                .and_then(&team_of_handle)
                .or_else(|| m.aura_owner_handle.and_then(&team_of_handle));
            if caster_team == Some(observer) {
                return true;
            }
        }
        false
    }

    /// Collects all active `modifier_teleporting` instances across live units.
    pub(crate) fn active_teleports(
        &self,
        now_secs: f32,
        tables: &StringTables,
    ) -> Vec<ActiveTeleportMod> {
        let mut out = Vec::new();
        for m in self
            .slots
            .iter()
            .flatten()
            .filter(|modifier| !modifier.stats_only)
        {
            if m.is_expired(now_secs) {
                continue;
            }
            if let Some(cached) = self.cached_class(m.modifier_class) {
                if !cached.is_teleport {
                    continue;
                }
            } else if m.name(tables) != Some("modifier_teleporting") {
                continue;
            }
            let Some(dest) = m.v_end else {
                continue;
            };
            let dur = if m.duration.is_finite() && m.duration > 0.0 {
                m.duration
            } else if m.channel_time.is_finite() && m.channel_time > 0.0 {
                m.channel_time
            } else {
                3.0
            };
            out.push(ActiveTeleportMod {
                parent_handle: m.parent_handle,
                destination_s2: dest,
                creation_time: m.creation_time,
                duration: dur,
                custom_entity_handle: m.custom_entity_handle,
            });
        }
        out
    }

    /// Collects active Io Relocate arrival warnings (`modifier_wisp_relocate_thinker`) for
    /// `WorldView::relocate_warnings`.
    pub(crate) fn active_relocate_warnings(
        &self,
        now_secs: f32,
        tables: &StringTables,
        pos_of_entity: impl Fn(u32) -> Option<(f64, f64)>,
    ) -> Vec<RelocateWarning> {
        let mut out = Vec::new();
        for m in self
            .slots
            .iter()
            .flatten()
            .filter(|modifier| !modifier.stats_only)
        {
            if out.len() >= MAX_RELOCATE_WARNINGS {
                break;
            }
            if m.is_expired(now_secs) {
                continue;
            }
            if let Some(cached) = self.cached_class(m.modifier_class) {
                if !cached.is_relocate {
                    continue;
                }
            } else if m.name(tables) != Some("modifier_wisp_relocate_thinker") {
                continue;
            }
            let Some((x, y)) = m.v_end.or_else(|| pos_of_entity(m.parent_index)) else {
                continue;
            };
            let dur = if m.duration.is_finite() && m.duration > 0.0 {
                m.duration
            } else {
                3.5
            };
            #[allow(
                clippy::float_arithmetic,
                reason = "computing Relocate arrival countdown from Source 2 GameTime_t"
            )]
            let ticks_left = deadline_to_ticks_left(m.creation_time + dur, now_secs);
            if ticks_left == 0 {
                continue;
            }
            out.push(RelocateWarning {
                destination: source2_to_vec2(x, y),
                ticks_left,
            });
        }
        out
    }

    /// Collects active area-of-effect ground zones backed by Source 2 thinker modifiers for
    /// `WorldView::ground_zones`.
    pub(crate) fn active_ground_zones(
        &self,
        now_secs: f32,
        tables: &StringTables,
        position: impl Fn(Handle, bool) -> Option<(f64, f64)>,
        team_of_handle: impl Fn(u32) -> Option<Team>,
    ) -> Vec<GroundZoneView> {
        let mut out = Vec::new();
        let mut seen = FxHashSet::default();
        for m in self
            .slots
            .iter()
            .flatten()
            .filter(|modifier| !modifier.stats_only)
        {
            if m.is_expired(now_secs) {
                continue;
            }
            let (ability, radius, tactical) =
                if let Some(cached) = self.cached_class(m.modifier_class) {
                    let Some((ability, radius)) = cached.ground_zone else {
                        continue;
                    };
                    (ability, radius, cached.tactical_thinker)
                } else {
                    let Some(name) = m.name(tables) else {
                        continue;
                    };
                    let Some((ability, radius)) = ground_zone_spec(name) else {
                        continue;
                    };
                    (ability, radius, is_tactical_thinker(name))
                };
            let Some((x, y)) = position(Handle::from_raw(m.parent_handle), tactical) else {
                continue;
            };
            let team = m
                .caster_handle
                .and_then(&team_of_handle)
                .or_else(|| m.aura_owner_handle.and_then(&team_of_handle))
                .or_else(|| team_of_handle(m.parent_handle))
                .unwrap_or(Team::Neutral);
            let remaining_ticks = if !m.aura && m.duration.is_finite() && m.duration > 0.0 {
                #[allow(
                    clippy::float_arithmetic,
                    reason = "computing ground zone remaining ticks from Source 2 GameTime_t"
                )]
                deadline_to_ticks_left(m.creation_time + m.duration, now_secs)
            } else {
                30
            };
            if remaining_ticks == 0 {
                continue;
            }
            if !seen.insert((m.parent_handle, ability, radius)) {
                continue;
            }
            let formation_ticks =
                ground_zone_formation_ticks(ability, m.creation_time, now_secs, remaining_ticks);
            out.push(GroundZoneView {
                id: 0,
                ability,
                team,
                center: source2_to_vec2(x, y),
                radius,
                remaining_ticks,
                formation_ticks,
            });
        }
        bota_core::visibility::finalize_ground_zones(None, &mut out);
        out
    }

    pub(crate) fn acorn_sites(
        &self,
        now_secs: f32,
        tables: &StringTables,
        position: impl Fn(Handle) -> Option<bota_proto::Vec2>,
    ) -> Vec<bota_proto::Vec2> {
        self.slots
            .iter()
            .flatten()
            .filter(|m| {
                !m.is_expired(now_secs)
                    && if let Some(cached) = self.cached_class(m.modifier_class) {
                        cached.is_acorn
                    } else {
                        matches!(
                            m.name(tables),
                            Some(
                                "modifer_hoodwink_acorn_shot_tree_thinker"
                                    | "modifier_hoodwink_acorn_shot_tree_thinker"
                            )
                        )
                    }
            })
            .filter_map(|m| position(Handle::from_raw(m.parent_handle)))
            .take(bota_proto::limits::MAX_PLANTED_TREES)
            .collect()
    }

    /// Checks if the unit carries `modifier_illusion` or `modifier_reincarnating` and extracts
    /// consumed permanent upgrades (`HeroUpgrades`).
    pub(crate) fn unit_flags(
        &self,
        parent_index: u32,
        parent_handle: u32,
        now_secs: f32,
        tables: &StringTables,
    ) -> UnitModifierFlags {
        let mut flags = UnitModifierFlags::default();
        for m in self.for_entity(parent_index, parent_handle) {
            if m.is_expired(now_secs) {
                continue;
            }
            let tag = if let Some(cached) = self.cached_class(m.modifier_class) {
                cached.flag_tag
            } else {
                let Some(name) = m.name(tables) else {
                    continue;
                };
                CachedModClass::from_name(name).flag_tag
            };
            match tag {
                ModFlagTag::None => {}
                ModFlagTag::Illusion => flags.is_illusion = true,
                ModFlagTag::Bauble if m.caster_handle == Some(parent_handle) => {
                    flags.bauble_rank = m.stack_count.clamp(0, i32::from(u8::MAX - 1)) as u8 + 1;
                }
                ModFlagTag::Bauble => {}
                ModFlagTag::CloneModifier => flags.is_clone_modifier = true,
                ModFlagTag::TruesightImmune => flags.truesight_immune = true,
                ModFlagTag::LargoRhapsody => flags.largo_rhapsody = true,
                ModFlagTag::FlyingVision => flags.flying_vision = true,
                ModFlagTag::RavensVeilBlind => flags.ravens_veil_blind = true,
                ModFlagTag::NightmareBlind => flags.nightmare_blind = true,
                ModFlagTag::ReflectionIllusion => flags.reflection_illusion = true,
                ModFlagTag::Edda => {
                    if m.ability_handle.is_some() {
                        flags.edda_ability_handle = m.ability_handle;
                    }
                }
                ModFlagTag::Shard => flags.upgrades.shard = true,
                ModFlagTag::ScepterConsumed => {
                    flags.upgrades.scepter_blessing = true;
                    flags.scepter_active = true;
                }
                ModFlagTag::ScepterActive => flags.scepter_active = true,
                ModFlagTag::MoonShardConsumed => flags.upgrades.moon_shard = true,
                ModFlagTag::Reincarnating => flags.reincarnating = true,
                ModFlagTag::SongSleep => flags.song_sleep = true,
                ModFlagTag::HasteRune => flags.haste_rune = true,
                ModFlagTag::PhaseActive => flags.phase_active = true,
                ModFlagTag::WindwalkActive => flags.windwalk_active = true,
                ModFlagTag::Smoked => flags.smoked = true,
                ModFlagTag::MomBerserk => flags.mom_berserk = true,
                ModFlagTag::Overpower => flags.overpower = true,
                ModFlagTag::FocusFire => flags.focus_fire = true,
                ModFlagTag::UrsaEnrage => flags.ursa_enrage = true,
                ModFlagTag::SbBulldoze => flags.sb_bulldoze = true,
                ModFlagTag::Windrun => flags.windrun = true,
                ModFlagTag::PaBlur => {
                    flags.pa_blur = true;
                    flags.pa_blur_level =
                        flags.pa_blur_level.max(m.ability_level.clamp(0, 4) as u8);
                }
                ModFlagTag::BanishNodrawExempt => flags.banish_nodraw_exempt = true,
                ModFlagTag::SlowOnly => flags.has_slow = true,
                ModFlagTag::DotOnly => flags.has_dot = true,
                ModFlagTag::SlowAndDot => {
                    flags.has_slow = true;
                    flags.has_dot = true;
                }
            }
        }
        flags
    }

    /// Projects visible `bota_core::EFFECTS` onto a deterministic `Vec<EffectView>`,
    /// returning `(effects, mapped_count, unmapped_count)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn project_effects(
        &self,
        parent_index: u32,
        parent_handle: u32,
        now_secs: f32,
        tables: &StringTables,
        resolve_caster: impl Fn(u32) -> Option<EntityId>,
        resolve_inflictor: impl Fn(u32) -> Option<Inflictor>,
        force_illusion: bool,
    ) -> (Vec<EffectView>, u64, u64) {
        let cat = catalogue();
        let mut mapped = 0u64;
        let mut unmapped = 0u64;
        // Deduplicate & sort deterministically by (EffectId, mod_index, serial_num).
        let mut ordered: BTreeMap<(u16, i32, i32), EffectView> = BTreeMap::new();

        for m in self.for_entity_stats(parent_index, parent_handle) {
            if m.is_expired(now_secs) {
                continue;
            }
            let effect_opt = if let Some(cached) = self.cached_class(m.modifier_class) {
                cached.effect
            } else {
                let Some(name) = m.name(tables) else {
                    continue;
                };
                cat.effect_by_key(name)
            };
            let Some(effect_id) = effect_opt else {
                if !m.stats_only && !m.subtle {
                    unmapped += 1;
                }
                continue;
            };
            let inflictor = m.ability_handle.and_then(&resolve_inflictor).or_else(|| {
                use bota_proto::MapRuleSource;
                match effect_id {
                    EffectId::FOUNTAIN => Some(Inflictor::MapRule(MapRuleSource::FountainAura)),
                    EffectId::GUARDED => Some(Inflictor::MapRule(MapRuleSource::TowerGuard)),
                    EffectId::BACKDOOR_PROTECTION => {
                        Some(Inflictor::MapRule(MapRuleSource::BackdoorProtection))
                    }
                    EffectId::FORTIFIED => Some(Inflictor::MapRule(MapRuleSource::Fortified)),
                    EffectId::CAPTURE_GUARD => {
                        Some(Inflictor::MapRule(MapRuleSource::OutpostGuard))
                    }
                    _ => None,
                }
            });
            if m.stats_only
                && (effect_id != EffectId::MISCHIEF_TRANSFORM
                    || inflictor.is_some_and(|inf| inf != Inflictor::Ability(AbilityId::MISCHIEF)))
            {
                continue;
            }
            mapped += 1;
            let (ticks_left, ticks_total) = if m.aura {
                (None, None)
            } else {
                match modifier_ticks(m.creation_time, m.duration, now_secs) {
                    Some((left, total)) => (Some(left), Some(total)),
                    None => (None, None),
                }
            };
            let stacks = m.projected_stacks(effect_id, now_secs);
            let caster = m.caster_handle.and_then(&resolve_caster);
            ordered.insert(
                (effect_id.0, m.mod_index, m.serial_num),
                EffectView {
                    effective_controls: 0,
                    id: effect_id,
                    ticks_left,
                    stacks,
                    caster,
                    inflictor,
                    ticks_total,
                },
            );
        }

        let mut out: Vec<EffectView> = ordered.into_values().take(MAX_EFFECTS_PER_UNIT).collect();

        // Ensure illusion bodies always carry `EffectId::ILLUSION` (even if the real modifier was
        // truncated past `MAX_EFFECTS_PER_UNIT`) so client validation distinguishes them from the
        // real hero body (`AmbiguousOwnHero`).
        if force_illusion && !out.iter().any(|e| e.id == EffectId::ILLUSION) {
            if out.len() >= MAX_EFFECTS_PER_UNIT {
                out.pop();
            }
            out.push(EffectView {
                effective_controls: 0,
                id: EffectId::ILLUSION,
                ticks_left: None,
                stacks: None,
                caster: None,
                inflictor: None,
                ticks_total: None,
            });
        }

        (out, mapped, unmapped)
    }
}

/// Summary flags derived from a unit's active modifiers.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct UnitModifierFlags {
    pub is_illusion: bool,
    pub bauble_rank: u8,
    pub is_clone_modifier: bool,
    pub truesight_immune: bool,
    pub largo_rhapsody: bool,
    pub flying_vision: bool,
    pub ravens_veil_blind: bool,
    pub nightmare_blind: bool,
    pub reflection_illusion: bool,
    pub edda_ability_handle: Option<u32>,
    pub reincarnating: bool,
    pub upgrades: HeroUpgrades,
    pub scepter_active: bool,
    pub song_sleep: bool,
    pub has_slow: bool,
    pub has_dot: bool,
    pub haste_rune: bool,
    pub phase_active: bool,
    pub windwalk_active: bool,
    pub smoked: bool,
    pub mom_berserk: bool,
    pub overpower: bool,
    pub focus_fire: bool,
    pub ursa_enrage: bool,
    pub sb_bulldoze: bool,
    pub windrun: bool,
    pub pa_blur: bool,
    pub pa_blur_level: u8,
    pub passives_disabled: bool,
    /// Active banish / phase / dash ability that sets Source 2 `EF_NODRAW` on a visible hero
    /// (Waveform, Disruption, Dissimilate, Astral Imprisonment, Phase Shift, Sleight of Fist, etc.).
    pub banish_nodraw_exempt: bool,
}

/// Maps well-known Source 2 ground-zone thinker modifiers to `(AbilityId, radius)`.
fn ground_zone_spec(name: &str) -> Option<(AbilityId, i32)> {
    use AbilityId as A;
    match name {
        "modifier_faceless_void_chronosphere" => Some((AbilityId::CHRONOSPHERE, 500)),
        "modifier_enigma_black_hole_thinker" => Some((AbilityId::BLACK_HOLE, 420)),
        "modifier_enigma_midnight_pulse_thinker" => Some((AbilityId::MIDNIGHT_PULSE, 550)),
        "modifier_jakiro_macropyre_thinker" => Some((AbilityId::MACROPYRE, 260)),
        "modifier_warlock_upheaval" => Some((AbilityId::UPHEAVAL, 575)),
        "modifier_sandking_sand_storm" => Some((AbilityId::SAND_STORM, 525)),
        "modifier_sniper_shrapnel_thinker" => Some((AbilityId::SHRAPNEL, 450)),
        "modifier_mars_arena_of_blood" => Some((AbilityId::ARENA_OF_BLOOD, 550)),
        "modifier_disruptor_static_storm_thinker" => Some((AbilityId::STATIC_STORM, 500)),
        "modifier_riki_smoke_screen_thinker" => Some((AbilityId::SMOKE_SCREEN, 375)),
        "modifier_abyssal_underlord_pit_of_malice_thinker" => Some((AbilityId::PIT_OF_MALICE, 400)),
        "modifier_alchemist_acid_spray_thinker" => Some((AbilityId::ACID_SPRAY, 550)),
        "modifier_ancient_apparition_ice_vortex_thinker" => Some((AbilityId::ICE_VORTEX, 300)),
        "modifier_kunkka_torrent_thinker" => Some((AbilityId::TORRENT, 225)),
        "modifier_ringmaster_spotlight_thinker" => Some((AbilityId::SPOTLIGHT, 275)),
        "modifier_skywrath_mage_mystic_flare_thinker" => Some((AbilityId::MYSTIC_FLARE, 170)),
        "modifier_crystal_maiden_freezing_field" => Some((AbilityId::FREEZING_FIELD, 810)),
        "modifier_muerta_the_calling_aura" => Some((AbilityId::THE_CALLING, 500)),
        "modifier_pudge_rot" => Some((AbilityId::ROT, 250)),
        "modifier_largo_frogstomp_treeshake" | "modifier_largo_frogstomp_thinker" => {
            Some((A::FROGSTOMP, 350))
        }
        "modifier_tinker_march_thinker" => Some((A::MARCH_OF_THE_MACHINES, 900)),
        "modifier_dark_willow_bramble_maze_thinker" => Some((A::BRAMBLE_MAZE, 90)),
        "modifier_dark_willow_bramble_maze_creation_thinker" => Some((A::BRAMBLE_MAZE, 500)),
        "modifier_rattletrap_rocket_flare" | "modifier_clockwerk_rocket_flare_thinker" => {
            Some((A::ROCKET_FLARE, 600))
        }
        "modifier_item_dustofappearance_thinker" => Some((A::ITEM_DUST, 1050)),
        "modifier_slardar_puddle_thinker" => Some((A::SLITHEREEN_CRUSH, 325)),
        "modifier_void_spirit_aether_remnant_watch_thinker" => Some((A::AETHER_REMNANT, 130)),
        "modifer_hoodwink_acorn_shot_tree_thinker"
        | "modifier_hoodwink_acorn_shot_tree_thinker" => Some((A::HOODWINK_ACORN_SHOT, 0)),
        "modifier_zuus_lightningbolt_vision_thinker" => Some((A::LIGHTNING_BOLT, 600)),
        "modifier_arc_warden_spark_wraith_thinker" => Some((A::SPARK_WRAITH, 375)),
        "modifier_arc_warden_magnetic_field_thinker_attack_speed"
        | "modifier_arc_warden_magnetic_field_thinker_evasion" => Some((A::MAGNETIC_FIELD, 300)),
        "modifier_arc_warden_magnetic_field_thinker_rune_magnet" => Some((A::MAGNETIC_FIELD, 800)),
        "modifier_treant_natures_grasp_latch_thinker" => Some((A::NATURES_GRASP, 135)),
        "modifier_treant_natures_grasp_creation_thinker" => Some((A::NATURES_GRASP, 135)),
        "modifier_rattletrap_cog_thinker" | "modifier_rattletrap_cog_thinker_self_bonuses" => {
            Some((A::POWER_COGS, 185))
        }
        "modifier_earthshaker_fissure_shard" => Some((A::FISSURE, 225)),
        "modifier_item_seeds_of_serenity_active_aura" => Some((A::ITEM_SEEDS_OF_SERENITY, 400)),
        "modifier_razor_plasma_field_thinker" => Some((A::PLASMA_FIELD, 700)),
        "modifier_zuus_thundergodswrath_vision_thinker" => Some((A::THUNDERGODS_WRATH, 600)),
        "modifier_keeper_of_the_light_illuminate" => Some((A::ILLUMINATE, 400)),
        "modifier_item_essence_distiller_thinker"
        | "modifier_item_essence_distiller_thinker_vfx" => Some((A::ITEM_ESSENCE_DISTILLER, 450)),
        "modifier_invoker_sun_strike" => Some((A::SUN_STRIKE, 175)),
        "modifier_mars_arena_of_blood_animation_aura" | "modifier_mars_arena_of_blood_thinker" => {
            Some((A::ARENA_OF_BLOOD, 550))
        }
        "modifier_sandking_sand_storm_slow_aura_thinker" => Some((A::SAND_STORM, 475)),
        "modifier_shredder_chakram_thinker" => Some((A::CHAKRAM, 200)),
        "modifier_celestial_hammer_thinker" => Some((A::CELESTIAL_HAMMER, 200)),
        "modifier_monkey_king_spring_thinker" => Some((A::PRIMAL_SPRING, 375)),
        "modifier_gem_active_truesight" => Some((A::ITEM_GEM, 300)),
        "modifier_windrunner_gale_force_aura" => Some((A::GALE_FORCE, 900)),
        "modifier_abyssal_underlord_firestorm_thinker" => Some((A::FIRESTORM, 425)),
        "modifier_miniboss_alleviation_active_aura" => Some((A::MINIBOSS_ALLEVIATION, 900)),
        "modifier_slark_depth_shroud_thinker" => Some((A::DEPTH_SHROUD, 225)),
        "modifier_faceless_void_chronosphere_freeze"
        | "modifier_faceless_void_chronosphere_selfbuff" => Some((A::CHRONOSPHERE, 500)),
        "modifier_dream_coil_thinker" => Some((A::DREAM_COIL, 375)),
        "modifier_item_meteor_hammer_land" => Some((A::ITEM_METEOR_HAMMER, 400)),
        "modifier_warlock_imp_explode_thinker" => Some((A::IMP_EXPLODE, 400)),
        "modifier_dawnbreaker_solar_guardian_thinker" => Some((A::SOLAR_GUARDIAN, 500)),
        "modifier_wisp_relocate_thinker" => Some((A::WISP_RELOCATE, 0)),
        "modifier_kunkka_ghost_ship_fire_cannons" => Some((A::GHOSTSHIP, 450)),
        "modifier_oracle_rain_of_destiny_aura" => Some((A::RAIN_OF_DESTINY, 650)),
        "modifier_leshrac_split_earth_thinker" => Some((
            A::SPLIT_EARTH,
            bota_core::heroes::leshrac::data::LESHRAC_SPLIT_EARTH_V
                .radius
                .first()
                .int(),
        )),
        _ => None,
    }
}

fn ground_zone_formation_ticks(
    ability: AbilityId,
    creation_time: f32,
    now_secs: f32,
    remaining_ticks: u32,
) -> u32 {
    if ability == AbilityId::ARENA_OF_BLOOD && creation_time.is_finite() {
        #[allow(
            clippy::float_arithmetic,
            reason = "computing Arena of Blood formation countdown from Source 2 GameTime_t"
        )]
        let formation_secs = bota_core::heroes::mars::data::MARS_ARENA_OF_BLOOD_V
            .formation_time
            .first()
            .secs()
            .0 as f32
            / 1000.0;
        #[allow(
            clippy::float_arithmetic,
            reason = "computing Arena of Blood formation deadline from Source 2 GameTime_t"
        )]
        return deadline_to_ticks_left(creation_time + formation_secs, now_secs)
            .min(remaining_ticks);
    }
    0
}

fn is_tactical_thinker(name: &str) -> bool {
    // Valve uses these names both on a ground thinker and on affected units.
    matches!(
        name,
        "modifier_rattletrap_rocket_flare"
            | "modifier_keeper_of_the_light_illuminate"
            | "modifier_gem_active_truesight"
            | "modifier_faceless_void_chronosphere_freeze"
            | "modifier_faceless_void_chronosphere_selfbuff"
    )
}

/// Side-bound reveal / true-sight modifier names verified on Dota 7.42a replays.
fn is_reveal_modifier(name: &str) -> bool {
    matches!(
        name,
        "modifier_truesight"
            | "modifier_truesight_f"
            | "modifier_truesight_fow"
            | "modifier_truesight_all"
            | "modifier_truesight_aura"
            | "modifier_item_dustofappearance"
            | "modifier_item_dustofappearance_thinker"
            | "modifier_item_ward_true_sight"
            | "modifier_slardar_amplify_damage"
            | "modifier_bounty_hunter_track"
            | "modifier_gem_active_truesight"
            | "modifier_tower_truesight_aura"
            | "modifier_fountain_truesight_aura"
            | "modifier_item_seer_stone_truesight"
            | "modifier_seer_stone_truesight"
            | "modifier_crystal_ball_truesight_aura"
            | "modifier_ringmaster_crystal_ball_truesight"
            | "modifier_bloodseeker_thirst_vision"
            | "modifier_spirit_breaker_charge_of_darkness_vision"
            | "modifier_spirit_breaker_nether_strike_vision"
            | "modifier_void_spirit_aether_remnant_unit_truesight"
            | "modifier_zeus_thundergods_wrath_vision"
            | "modifier_zuus_thundergodswrath_vision_thinker"
            | "modifier_zuus_cloud_truesight"
            | "modifier_zuus_lightning_bolt_vision_thinker"
            | "modifier_zuus_lightningbolt_vision_thinker"
            | "modifier_beastmaster_hawk_reveal"
            | "modifier_phantom_assassin_blur_revealed"
            | "modifier_pudge_meat_hook_reveal"
            | "modifier_orb_of_revelations_reveal"
            | "modifier_faceless_void_chronosphere_freeze"
            | "modifier_naga_siren_ensnare"
            | "modifier_meepo_earthbind"
            | "modifier_treant_overgrowth"
            | "modifier_crystal_maiden_frostbite"
            | "modifier_ember_spirit_searing_chains"
            | "modifier_rod_of_atos_debuff"
            | "modifier_gungnir_debuff"
            | "modifier_ringmaster_spotlight_debuff"
            | "modifier_doom_bringer_doom"
            | "modifier_legion_commander_duel"
    )
}

/// Whether a Source 2 modifier name represents a movement slow debuff rather than a
/// slow-resistance/immunity buff (such as `modifier_largo_song_speed_burst_slowres`).
pub(crate) fn is_slow_modifier_name(name: &str) -> bool {
    (name.contains("slow")
        && !name.contains("unslow")
        && !name.contains("slowres")
        && !name.contains("slow_res")
        && !name.contains("slow_immun"))
        || matches!(
            name,
            "modifier_orb_of_frost_debuff"
                | "modifier_item_orb_of_corrosion_debuff"
                | "modifier_item_blood_grenade_debuff"
                | "modifier_axe_battle_hunger"
                | "modifier_batrider_sticky_napalm"
                | "modifier_sandking_caustic_finale_orb"
                | "modifier_phoenix_icarus_dive_burn"
                | "modifier_ringmaster_impalement_arts_bleed"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn march_thinker_projects_a_ground_zone() {
        assert!(matches!(
            ground_zone_spec("modifier_tinker_march_thinker"),
            Some((AbilityId::MARCH_OF_THE_MACHINES, _))
        ));
    }

    #[test]
    fn unholy_strength_stacks_measure_the_visible_ramp() {
        let modifier = LiveModifier {
            parent_index: 10,
            parent_handle: 10,
            modifier_class: Some(0),
            ability_level: 1,
            creation_time: 100.0,
            duration: -1.0,
            stack_count: 0,
            damage: None,
            move_slow: None,
            caster_handle: None,
            ability_handle: None,
            aura_owner_handle: None,
            aura: false,
            custom_entity_handle: None,
            v_end: None,
            channel_time: 0.0,
            mod_index: 1,
            serial_num: 1,
            subtle: false,
            stats_only: false,
        };
        assert_eq!(
            modifier.projected_stacks(EffectId::UNHOLY_STRENGTH, 100.3),
            Some(9)
        );
        assert_eq!(
            modifier.projected_stacks(EffectId::UNHOLY_STRENGTH, 101.0),
            Some(u32::from(bota_core::UNHOLY_RAMP_TICKS))
        );
    }

    #[test]
    fn live_aura_contributes_after_its_linger_duration() {
        let aura = LiveModifier {
            parent_index: 10,
            parent_handle: 10,
            mod_index: 1,
            serial_num: 1,
            modifier_class: None,
            ability_level: 1,
            stack_count: 0,
            damage: None,
            move_slow: None,
            creation_time: 100.0,
            duration: 3.0,
            channel_time: 0.0,
            caster_handle: None,
            aura_owner_handle: None,
            aura: true,
            ability_handle: None,
            custom_entity_handle: None,
            v_end: None,
            subtle: false,
            stats_only: false,
        };
        assert!(aura.contributes_stats(200.0));
        assert!(
            !LiveModifier {
                aura: false,
                ..aura
            }
            .contributes_stats(200.0)
        );
    }

    #[test]
    fn newer_generic_illusion_never_inherits_a_stale_conjure_image_modifier() {
        let parent = Handle::new(42, 10);
        let conjure = LiveModifier {
            parent_index: parent.index(),
            parent_handle: parent.raw(),
            mod_index: 1,
            serial_num: 1,
            modifier_class: None,
            ability_level: 1,
            stack_count: 0,
            damage: None,
            move_slow: None,
            creation_time: 100.0,
            duration: 34.0,
            channel_time: 0.0,
            caster_handle: Some(Handle::new(50, 2).raw()),
            aura_owner_handle: None,
            aura: false,
            ability_handle: Some(1234),
            custom_entity_handle: None,
            v_end: None,
            subtle: false,
            stats_only: false,
        };
        let rune = LiveModifier {
            mod_index: 2,
            creation_time: 102.0,
            ability_handle: None,
            ..conjure
        };
        let modifiers = [
            ("modifier_terrorblade_conjureimage", &conjure),
            ("modifier_illusion", &rune),
        ];
        let (created_at, origin) =
            select_illusion_birth(parent, 103.0, modifiers.into_iter(), |_| {
                Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE))
            })
            .expect("the generic modifier identifies the new body");
        assert_eq!(created_at, 102.0f32.to_bits());
        assert!(origin.is_none());
    }

    #[test]
    fn terrorblade_illusion_needs_creation_evidence_to_keep_conjure_image_inflictor() {
        let mut effects = [EffectView {
            effective_controls: 0,
            id: EffectId::ILLUSION,
            ticks_left: Some(30),
            stacks: None,
            caster: None,
            inflictor: Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE)),
            ticks_total: Some(30),
        }];
        attribute_terrorblade_illusion(&mut effects, None, |_| None);
        assert_eq!(effects[0].inflictor, None);
    }

    #[test]
    fn has_shard_flag_on_enemy_debuff_never_marks_victim_as_shard_owner() {
        let mut tracker = ModifierTracker::new();
        // Insert a regular debuff on entity 10 — even if the Source 2 modifier packet carries
        // `has_shard = true` (indicating the caster's ability was shard-upgraded), `unit_flags`
        // must only set `upgrades.shard` from `modifier_item_aghanims_shard`.
        tracker.slots.push(Some(LiveModifier {
            parent_index: 10,
            parent_handle: 10,
            modifier_class: Some(0),
            ability_level: 0,
            creation_time: 100.0,
            duration: 5.0,
            stack_count: 0,
            damage: None,
            move_slow: None,
            caster_handle: Some(20),
            ability_handle: None,
            aura_owner_handle: None,
            aura: false,
            custom_entity_handle: None,
            v_end: None,
            channel_time: 0.0,
            mod_index: 1,
            serial_num: 1,
            subtle: false,
            stats_only: false,
        }));
        // Active `modifier_item_aghanims_shard` on entity 20.
        tracker.slots.push(Some(LiveModifier {
            parent_index: 20,
            parent_handle: 20,
            modifier_class: Some(1),
            ability_level: 0,
            creation_time: 90.0,
            duration: -1.0,
            stack_count: 0,
            damage: None,
            move_slow: None,
            caster_handle: Some(20),
            ability_handle: None,
            aura_owner_handle: None,
            aura: false,
            custom_entity_handle: None,
            v_end: None,
            channel_time: 0.0,
            mod_index: 2,
            serial_num: 2,
            subtle: false,
            stats_only: false,
        }));
        tracker.by_parent.insert(10, vec![0]);
        tracker.by_parent.insert(20, vec![1]);

        assert!(is_reveal_modifier("modifier_truesight"));
        assert!(is_reveal_modifier("modifier_tower_truesight_aura"));
        assert!(!is_reveal_modifier("modifier_item_aghanims_shard"));
        assert!(!tracker.slots[0].as_ref().unwrap().is_expired(102.0));
        assert!(tracker.slots[0].as_ref().unwrap().is_expired(106.0));
        assert!(!tracker.slots[1].as_ref().unwrap().is_expired(999.0));
    }

    #[test]
    fn reveal_modifiers_cover_fow_and_ward_truesight() {
        assert!(is_reveal_modifier("modifier_truesight_fow"));
        assert!(is_reveal_modifier("modifier_item_ward_true_sight"));
        assert!(is_reveal_modifier(
            "modifier_spirit_breaker_nether_strike_vision"
        ));
        assert!(is_reveal_modifier(
            "modifier_void_spirit_aether_remnant_unit_truesight"
        ));
    }

    #[test]
    fn reveal_modifiers_cover_chronosphere_roots_and_spotlight() {
        for key in [
            "modifier_faceless_void_chronosphere_freeze",
            "modifier_naga_siren_ensnare",
            "modifier_meepo_earthbind",
            "modifier_crystal_maiden_frostbite",
            "modifier_ember_spirit_searing_chains",
            "modifier_ringmaster_spotlight_debuff",
            "modifier_zuus_cloud_truesight",
        ] {
            assert!(
                is_reveal_modifier(key),
                "{key} must count as an enemy reveal modifier"
            );
        }
    }

    #[test]
    fn inactive_stat_carrier_is_retained_for_its_full_handle_outside_display_effects() {
        use dotadem::{Limits, StringTables};

        // Construct an ActiveModifiers table entry whose protobuf payload has
        // entry_type = ACTIVE (1), parent = 0x0000_4005 (valid handle, idx=5),
        // index = 0, serial_num = 1, active = false (field 32 = 0).
        fn varint(mut v: u64, out: &mut Vec<u8>) {
            loop {
                let mut b = (v & 0x7f) as u8;
                v >>= 7;
                if v != 0 {
                    b |= 0x80;
                }
                out.push(b);
                if v == 0 {
                    break;
                }
            }
        }
        fn field_varint(f: u32, v: u64, out: &mut Vec<u8>) {
            varint(u64::from(f) << 3, out);
            varint(v, out);
        }
        fn field_bytes(f: u32, b: &[u8], out: &mut Vec<u8>) {
            varint((u64::from(f) << 3) | 2, out);
            varint(b.len() as u64, out);
            out.extend_from_slice(b);
        }

        let mut mod_payload = Vec::new();
        field_varint(1, 1, &mut mod_payload); // entry_type = ACTIVE (1)
        field_varint(2, 0x0000_4005, &mut mod_payload); // parent handle (idx=5, serial=1)
        field_varint(3, 0, &mut mod_payload); // index = 0
        field_varint(4, 1, &mut mod_payload); // serial_num = 1
        field_varint(10, 0x0000_4005, &mut mod_payload); // self-cast stat carrier
        field_varint(11, 0x0000_4020, &mut mod_payload); // ability handle
        field_varint(22, 8, &mut mod_payload); // movement-speed payload
        field_varint(30, 0, &mut mod_payload); // active = false

        // Sanity-check that dotadem decodes active == Some(false).
        let decoded = ModifierEntry::decode(&mod_payload).expect("decode modifier");
        assert_eq!(decoded.active, Some(false));

        // Build uncompressed CreateStringTable for "ActiveModifiers" with 1 entry holding `mod_payload`.
        let mut bits: Vec<bool> = Vec::new();
        let push_bits = |bits: &mut Vec<bool>, val: u32, count: u32| {
            for i in 0..count {
                bits.push(((val >> i) & 1) != 0);
            }
        };
        bits.push(true); // incremental index (0)
        bits.push(true); // has key
        bits.push(false); // no history reuse
        push_bits(&mut bits, b'0' as u32, 8);
        push_bits(&mut bits, 0, 8);
        bits.push(true); // has value
        push_bits(&mut bits, mod_payload.len() as u32, 17); // variable value byte len (17 bits in S2)
        for &b in &mod_payload {
            push_bits(&mut bits, u32::from(b), 8);
        }
        let mut raw = Vec::new();
        let mut cur = 0u8;
        let total_bits = bits.len();
        for (i, bit) in bits.into_iter().enumerate() {
            if bit {
                cur |= 1 << (i % 8);
            }
            if i % 8 == 7 {
                raw.push(cur);
                cur = 0;
            }
        }
        if !total_bits.is_multiple_of(8) || raw.is_empty() {
            raw.push(cur);
        }
        let mut st_proto = Vec::new();
        field_bytes(1, b"ActiveModifiers", &mut st_proto);
        field_varint(2, 1, &mut st_proto); // num_entries
        field_varint(3, 0, &mut st_proto); // user_data_fixed_size = false
        field_varint(4, 0, &mut st_proto);
        field_varint(5, 0, &mut st_proto);
        field_varint(6, 0, &mut st_proto);
        field_bytes(7, &raw, &mut st_proto);
        field_varint(8, 0, &mut st_proto);

        let mut tables = StringTables::new(Limits::default());
        let msg = dotadem::Message::CreateStringTable(
            dotadem::message::net::CreateStringTable::decode(&st_proto).expect("decode table"),
        );
        let mut tracker = ModifierTracker::new();
        tables
            .apply_message(&msg, |tbl, idx| tracker.observe(tbl, idx))
            .expect("apply table");

        assert_eq!(
            tracker.for_entity(5, 0x0000_4005).count(),
            0,
            "A stat-only carrier must stay out of the projected modifiers"
        );
        assert_eq!(tracker.for_entity_stats(5, 0x0000_4005).count(), 1);
        assert_eq!(tracker.for_entity_stats(5, 0x0000_8005).count(), 0);
    }

    #[test]
    fn a11_slow_modifier_name_excludes_slow_resistance_buffs() {
        for buff in [
            "modifier_largo_song_speed_burst_slowres",
            "modifier_slow_resist_buff",
            "modifier_slow_resistance",
            "modifier_slow_immunity",
            "modifier_unslowable",
        ] {
            assert!(
                !is_slow_modifier_name(buff),
                "{buff} must NOT classify as a movement slow"
            );
        }
        for debuff in [
            "modifier_viper_poison_attack_slow",
            "modifier_crystal_maiden_crystal_nova_slow",
            "modifier_orb_of_frost_debuff",
            "modifier_item_orb_of_corrosion_debuff",
        ] {
            assert!(
                is_slow_modifier_name(debuff),
                "{debuff} must classify as a movement slow"
            );
        }
    }

    fn modifier_names_tables(names: &[&str]) -> StringTables {
        use dotadem::{Limits, StringTables};
        fn varint(mut v: u64, out: &mut Vec<u8>) {
            loop {
                let mut b = (v & 0x7f) as u8;
                v >>= 7;
                if v != 0 {
                    b |= 0x80;
                }
                out.push(b);
                if v == 0 {
                    break;
                }
            }
        }
        fn field_varint(f: u32, v: u64, out: &mut Vec<u8>) {
            varint(u64::from(f) << 3, out);
            varint(v, out);
        }
        fn field_bytes(f: u32, b: &[u8], out: &mut Vec<u8>) {
            varint((u64::from(f) << 3) | 2, out);
            varint(b.len() as u64, out);
            out.extend_from_slice(b);
        }
        let mut bits: Vec<bool> = Vec::new();
        let push_byte = |bits: &mut Vec<bool>, val: u8| {
            for i in 0..8 {
                bits.push(((val >> i) & 1) != 0);
            }
        };
        for name in names {
            bits.push(true); // incremental index
            bits.push(true); // has key
            bits.push(false); // no history reuse
            for &b in name.as_bytes() {
                push_byte(&mut bits, b);
            }
            push_byte(&mut bits, 0); // null terminator
            bits.push(false); // no value
        }
        let mut raw = Vec::new();
        let mut cur = 0u8;
        let total_bits = bits.len();
        for (i, bit) in bits.into_iter().enumerate() {
            if bit {
                cur |= 1 << (i % 8);
            }
            if i % 8 == 7 {
                raw.push(cur);
                cur = 0;
            }
        }
        if !total_bits.is_multiple_of(8) || raw.is_empty() {
            raw.push(cur);
        }
        let mut st_proto = Vec::new();
        field_bytes(1, b"ModifierNames", &mut st_proto);
        field_varint(2, names.len() as u64, &mut st_proto);
        field_varint(3, 0, &mut st_proto);
        field_varint(4, 0, &mut st_proto);
        field_varint(5, 0, &mut st_proto);
        field_varint(6, 0, &mut st_proto);
        field_bytes(7, &raw, &mut st_proto);
        field_varint(8, 0, &mut st_proto);

        let mut tables = StringTables::new(Limits::default());
        let msg = dotadem::Message::CreateStringTable(
            dotadem::message::net::CreateStringTable::decode(&st_proto).expect("decode table"),
        );
        tables.apply_message(&msg, |_, _| {}).expect("apply table");
        for (i, name) in names.iter().enumerate() {
            assert_eq!(
                tables.by_name("ModifierNames").unwrap().get(i).unwrap().key,
                name.as_bytes()
            );
        }
        tables
    }

    #[test]
    fn active_ground_zones_prioritizes_public_zones_and_sets_arena_formation_ticks() {
        let tables = modifier_names_tables(&[
            "modifier_alchemist_acid_spray_thinker",
            "modifier_mars_arena_of_blood",
            "modifier_leshrac_split_earth_thinker",
        ]);
        let mut tracker = ModifierTracker::new();
        let push_mod = |tracker: &mut ModifierTracker, idx: u32, class_idx: i32, dur: f32| {
            let h = Handle::new(100 + idx, 1);
            tracker.slots.push(Some(LiveModifier {
                parent_index: h.index(),
                parent_handle: h.raw(),
                mod_index: 0,
                serial_num: idx as i32 + 1,
                modifier_class: Some(class_idx),
                ability_level: 1,
                stack_count: 0,
                damage: None,
                move_slow: None,
                creation_time: 100.0,
                duration: dur,
                channel_time: 0.0,
                caster_handle: Some(h.raw()),
                aura_owner_handle: None,
                aura: false,
                ability_handle: None,
                custom_entity_handle: None,
                v_end: None,
                subtle: false,
                stats_only: false,
            }));
        };
        // Fill past MAX_GROUND_ZONES_VIEW with Acid Spray first, then Arena and Split Earth.
        for i in 0..bota_proto::limits::MAX_GROUND_ZONES_VIEW as u32 {
            push_mod(&mut tracker, i, 0, 10.0);
        }
        let arena_idx = bota_proto::limits::MAX_GROUND_ZONES_VIEW as u32;
        let split_idx = arena_idx + 1;
        push_mod(&mut tracker, arena_idx, 1, 20.0);
        push_mod(&mut tracker, split_idx, 2, 0.35);

        let zones = tracker.active_ground_zones(
            100.03,
            &tables,
            |h, _| Some((f64::from(h.index()) * 10.0, 0.0)),
            |_| Some(Team::Radiant),
        );
        assert_eq!(zones.len(), bota_proto::limits::MAX_GROUND_ZONES_VIEW);
        let split = zones
            .iter()
            .find(|z| z.ability == AbilityId::SPLIT_EARTH)
            .expect("public Split Earth zone must survive MAX_GROUND_ZONES_VIEW cap");
        let arena = zones
            .iter()
            .find(|z| z.ability == AbilityId::ARENA_OF_BLOOD)
            .expect("Arena of Blood must be emitted");
        assert!(
            split.id < arena.id,
            "public Split Earth must sort before non-public Arena of Blood"
        );
        assert!(
            arena.formation_ticks > 0,
            "Arena of Blood must report remaining formation ticks during wind-up"
        );
    }

    #[test]
    fn project_effects_retains_stats_only_mischief_transform_only() {
        let tables = modifier_names_tables(&[
            "modifier_monkey_king_transform",
            "modifier_item_aghanims_shard",
        ]);
        let mut tracker = ModifierTracker::new();
        let parent = Handle::new(12, 1);
        for (slot, class_idx) in [(0usize, 0i32), (1, 1)] {
            tracker.slots.push(Some(LiveModifier {
                parent_index: parent.index(),
                parent_handle: parent.raw(),
                mod_index: slot as i32,
                serial_num: slot as i32 + 1,
                modifier_class: Some(class_idx),
                ability_level: 1,
                stack_count: 0,
                damage: None,
                move_slow: None,
                creation_time: 100.0,
                duration: 0.0,
                channel_time: 0.0,
                caster_handle: Some(parent.raw()),
                aura_owner_handle: None,
                aura: false,
                ability_handle: None,
                custom_entity_handle: None,
                v_end: None,
                subtle: false,
                stats_only: true,
            }));
            tracker
                .by_parent
                .entry(parent.index())
                .or_default()
                .push(slot);
        }

        // `for_entity` keeps stat-only modifiers out of general display queries...
        assert_eq!(tracker.for_entity(parent.index(), parent.raw()).count(), 0);
        // ...while `project_effects` retains `MISCHIEF_TRANSFORM` and skips other stat-only rows.
        let (effects, _, _) = tracker.project_effects(
            parent.index(),
            parent.raw(),
            101.0,
            &tables,
            |_| None,
            |_| None,
            false,
        );
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].id, EffectId::MISCHIEF_TRANSFORM);
    }

    #[test]
    fn aura_truesight_linger_does_not_expire_while_present_in_active_modifiers() {
        let tables = modifier_names_tables(&["modifier_truesight"]);
        let mut tracker = ModifierTracker::new();
        let ward = Handle::new(40, 1);
        let sentry = Handle::new(41, 1);
        tracker.slots.push(Some(LiveModifier {
            parent_index: ward.index(),
            parent_handle: ward.raw(),
            mod_index: 0,
            serial_num: 1,
            modifier_class: Some(0),
            ability_level: 1,
            stack_count: 0,
            damage: None,
            move_slow: None,
            creation_time: 100.0,
            duration: 0.5,
            channel_time: 0.0,
            caster_handle: Some(sentry.raw()),
            aura_owner_handle: Some(sentry.raw()),
            aura: true,
            ability_handle: None,
            custom_entity_handle: None,
            v_end: None,
            subtle: false,
            stats_only: false,
        }));
        tracker.by_parent.insert(ward.index(), vec![0]);

        let team_of = |h: u32| (h == sentry.raw()).then_some(Team::Radiant);
        // 30 seconds after entering the Sentry aura, `modifier_truesight` is still present in
        // `ActiveModifiers`; its 0.5s `duration` is the aura linger, not total lifetime.
        assert!(tracker.is_revealed_to(
            ward.index(),
            ward.raw(),
            Team::Radiant,
            130.0,
            &tables,
            team_of
        ));
        assert!(!tracker.is_revealed_to(
            ward.index(),
            ward.raw(),
            Team::Dire,
            130.0,
            &tables,
            team_of
        ));
    }

    #[test]
    fn aura_effects_and_flags_persist_past_linger_without_linger_clock() {
        let tables =
            modifier_names_tables(&["modifier_fountain_aura_buff", "modifier_slark_depth_shroud"]);
        let mut tracker = ModifierTracker::new();
        let hero = Handle::new(50, 1);
        for (slot, class_idx) in [(0usize, 0i32), (1, 1)] {
            tracker.slots.push(Some(LiveModifier {
                parent_index: hero.index(),
                parent_handle: hero.raw(),
                mod_index: slot as i32,
                serial_num: slot as i32 + 1,
                modifier_class: Some(class_idx),
                ability_level: 1,
                stack_count: 0,
                damage: None,
                move_slow: None,
                creation_time: 100.0,
                duration: 0.5,
                channel_time: 0.0,
                caster_handle: Some(hero.raw()),
                aura_owner_handle: Some(hero.raw()),
                aura: true,
                ability_handle: None,
                custom_entity_handle: None,
                v_end: None,
                subtle: false,
                stats_only: false,
            }));
            tracker
                .by_parent
                .entry(hero.index())
                .or_default()
                .push(slot);
        }

        let flags = tracker.unit_flags(hero.index(), hero.raw(), 115.0, &tables);
        assert!(flags.truesight_immune);

        let (effects, _, _) = tracker.project_effects(
            hero.index(),
            hero.raw(),
            115.0,
            &tables,
            |_| None,
            |_| None,
            false,
        );
        let fountain = effects
            .iter()
            .find(|e| e.id == EffectId::FOUNTAIN)
            .expect("fountain aura effect must persist past 0.5s linger");
        assert_eq!(fountain.ticks_left, None);
        assert_eq!(fountain.ticks_total, None);
        let shroud = effects
            .iter()
            .find(|e| e.id == EffectId::SHADOW_DANCE)
            .expect("depth shroud aura effect must persist past 0.5s linger");
        assert_eq!(shroud.ticks_left, None);
        assert_eq!(shroud.ticks_total, None);
    }

    #[test]
    fn reveal_modifiers_cover_742a_zuus_and_truesight_variants() {
        for key in [
            "modifier_zuus_thundergodswrath_vision_thinker",
            "modifier_zuus_lightningbolt_vision_thinker",
            "modifier_truesight_all",
            "modifier_truesight_aura",
            "modifier_crystal_ball_truesight_aura",
            "modifier_ringmaster_crystal_ball_truesight",
            "modifier_seer_stone_truesight",
            "modifier_phantom_assassin_blur_revealed",
            "modifier_pudge_meat_hook_reveal",
            "modifier_orb_of_revelations_reveal",
        ] {
            assert!(
                is_reveal_modifier(key),
                "{key} must count as an enemy reveal modifier"
            );
        }
    }
}
