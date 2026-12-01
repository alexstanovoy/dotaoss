//! Live modifier tracking from Source 2's `ActiveModifiers` string table.
//!
//! Tracks active buff/debuff entries per parent entity for:
//! - side-bound true-sight / reveal grants used in `seen_by`,
//! - `UnitView::effects` (`EffectView` entries validated against visible casters),
//! - hero consumed upgrades (Aghanim's Shard, Scepter Blessing, Moon Shard) and illusion/reincarnation flags.

use std::collections::BTreeMap;

use bota_proto::limits::MAX_EFFECTS_PER_UNIT;
use bota_proto::{EffectId, EffectView, EntityId, HeroUpgrades, Inflictor, Team};
use dotadem::modifiers::{ModifierEntry, ModifierEntryType};
use dotadem::string_tables::Table;
use dotadem::{Handle, StringTables};
use rustc_hash::FxHashMap;

use crate::catalogue::catalogue;
use crate::fields::modifier_ticks;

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
    pub stack_count: i32,
    pub creation_time: f32,
    pub duration: f32,
    pub caster_handle: Option<u32>,
    pub ability_handle: Option<u32>,
    pub subtle: bool,
    pub has_shard: bool,
}

impl LiveModifier {
    /// Resolves the modifier name from `"ModifierNames"`.
    pub(crate) fn name<'a>(&self, tables: &'a StringTables) -> Option<&'a str> {
        let idx = usize::try_from(self.modifier_class?).ok()?;
        let bytes = tables.by_name("ModifierNames")?.get(idx)?.key;
        std::str::from_utf8(bytes).ok()
    }

    /// Whether this modifier has expired according to `now_secs`.
    pub(crate) fn is_expired(&self, now_secs: f32) -> bool {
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

/// Tracks all live modifiers indexed by `ActiveModifiers` slot and grouped by parent entity index.
#[derive(Default)]
pub(crate) struct ModifierTracker {
    slots: Vec<Option<LiveModifier>>,
    by_parent: FxHashMap<u32, Vec<usize>>,
}

impl ModifierTracker {
    pub(crate) fn new() -> Self {
        Self {
            slots: Vec::new(),
            by_parent: FxHashMap::default(),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.slots.clear();
        self.by_parent.clear();
    }

    /// Observes one write to any string table; ignores tables other than `"ActiveModifiers"`.
    pub(crate) fn observe(&mut self, table: &Table, index: usize) {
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
        match entry.entry_type {
            Some(ModifierEntryType::ACTIVE) => {
                let (Some(parent_raw), Some(mod_idx), Some(serial)) =
                    (entry.parent, entry.index, entry.serial_num)
                else {
                    return;
                };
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
                let live = LiveModifier {
                    parent_index,
                    parent_handle: parent_raw,
                    mod_index: mod_idx,
                    serial_num: serial,
                    modifier_class: entry.modifier_class,
                    stack_count: entry.stack_count.unwrap_or(0),
                    creation_time: entry.creation_time.unwrap_or(0.0),
                    duration: entry.duration.unwrap_or(-1.0),
                    caster_handle: entry.caster,
                    ability_handle: entry.ability,
                    subtle: entry.subtle.unwrap_or(false),
                    has_shard: entry.has_shard.unwrap_or(false),
                };
                self.slots[index] = Some(live);
                self.by_parent.entry(parent_index).or_default().push(index);
            }
            Some(ModifierEntryType::REMOVED) => {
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
            let Some(name) = m.name(tables) else {
                continue;
            };
            if !is_reveal_modifier(name) {
                continue;
            }
            let caster_team = m.caster_handle.and_then(&team_of_handle);
            // If caster team is known, require it to match the observing side; if the reveal
            // comes from an unnamed world aura (e.g. fountain/tower truesight without caster),
            // allow only if caster handle is absent or resolved to observer.
            if caster_team == Some(observer) {
                return true;
            }
        }
        false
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
            if m.has_shard {
                flags.upgrades.shard = true;
            }
            let Some(name) = m.name(tables) else {
                continue;
            };
            match name {
                "modifier_illusion" => flags.is_illusion = true,
                "modifier_item_aghanims_shard" => flags.upgrades.shard = true,
                "modifier_item_ultimate_scepter_consumed" => {
                    flags.upgrades.scepter_blessing = true;
                    flags.scepter_active = true;
                }
                "modifier_item_ultimate_scepter" => flags.scepter_active = true,
                "modifier_item_moon_shard_consumed" => flags.upgrades.moon_shard = true,
                "modifier_aegis_regen" | "modifier_skeleton_king_reincarnation_scepter_active" => {
                    flags.reincarnating = true;
                }
                "modifier_naga_siren_song_of_the_siren" => flags.song_sleep = true,
                _ => {
                    if name.contains("slow") && !name.contains("unslow") {
                        flags.has_slow = true;
                    }
                    if name.contains("burn") || name.contains("poison") || name.contains("venom") {
                        flags.has_dot = true;
                    }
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
        let mut has_illusion = false;

        for m in self.for_entity(parent_index, parent_handle) {
            if m.is_expired(now_secs) {
                continue;
            }
            let Some(name) = m.name(tables) else {
                continue;
            };
            let Some(effect_id) = cat.effect_by_key(name) else {
                if !m.subtle {
                    unmapped += 1;
                }
                continue;
            };
            mapped += 1;
            if effect_id == EffectId::ILLUSION {
                has_illusion = true;
            }
            let (ticks_left, ticks_total) =
                match modifier_ticks(m.creation_time, m.duration, now_secs) {
                    Some((left, total)) => (Some(left), Some(total)),
                    None => (None, None),
                };
            let stacks = (m.stack_count > 0).then_some(m.stack_count as u32);
            let caster = m.caster_handle.and_then(&resolve_caster);
            let inflictor = m.ability_handle.and_then(&resolve_inflictor);
            ordered.insert(
                (effect_id.0, m.mod_index, m.serial_num),
                EffectView {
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

        // Ensure illusion bodies always carry `EffectId::ILLUSION` so client validation
        // distinguishes them from the real hero body (`AmbiguousOwnHero`).
        if force_illusion && !has_illusion {
            if out.len() >= MAX_EFFECTS_PER_UNIT {
                out.pop();
            }
            out.push(EffectView {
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
    pub reincarnating: bool,
    pub upgrades: HeroUpgrades,
    pub scepter_active: bool,
    pub song_sleep: bool,
    pub has_slow: bool,
    pub has_dot: bool,
}

/// Side-bound reveal / true-sight modifier names verified on Dota 7.42a replays.
fn is_reveal_modifier(name: &str) -> bool {
    matches!(
        name,
        "modifier_truesight"
            | "modifier_item_dustofappearance"
            | "modifier_slardar_amplify_damage"
            | "modifier_bounty_hunter_track"
            | "modifier_gem_active_truesight"
            | "modifier_tower_truesight_aura"
            | "modifier_fountain_truesight_aura"
            | "modifier_item_seer_stone_truesight"
            | "modifier_bloodseeker_thirst_vision"
            | "modifier_spirit_breaker_charge_of_darkness_vision"
            | "modifier_zeus_thundergods_wrath_vision"
    )
}
