//! Hero & courier abilities, talents, items, backpack/stash/TP/neutral slots, and cast/channel
//! state extraction from Source 2 entity tables.

use bota_core::rules;
use bota_proto::limits::{COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS, MAX_ABILITY_SLOTS, STASH_SLOTS};
use bota_proto::{
    AbilityView, Attribute, CastView, ChannelView, Disassembly, DispenserView, HeroId, ItemId,
    ItemView, RuneKind, SlotId, StoredRune, TalentSlot, TalentView, Talents,
};
use dotadem::{Entities, Entity, FieldPath, StringTables};
use rustc_hash::FxHashMap;

use crate::catalogue::catalogue;
use crate::fields::{
    deadline_to_ticks_left, entity_name, paths, read_bool, read_f32, read_i32, read_player_id,
    read_u32, secs_to_ticks,
};

/// Cached field paths for an item entity class (`CDOTA_Item_*`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ItemPaths {
    pub name_idx: Option<FieldPath>,
    pub level: Option<FieldPath>,
    pub cooldown: Option<FieldPath>,
    pub mana_cost: Option<FieldPath>,
    pub current_charges: Option<FieldPath>,
    pub secondary_charges: Option<FieldPath>,
    pub toggle_state: Option<FieldPath>,
    pub treads_stat: Option<FieldPath>,
    pub stored_rune: Option<FieldPath>,
    pub combine_locked: Option<FieldPath>,
    pub mark_for_sell: Option<FieldPath>,
    pub disassemblable: Option<FieldPath>,
    pub never_disassemble: Option<FieldPath>,
    pub assembled_time: Option<FieldPath>,
    pub enable_time: Option<FieldPath>,
    pub mute_duration: Option<FieldPath>,
    pub player_owner: Option<FieldPath>,
}

impl ItemPaths {
    pub(crate) fn resolve(entities: &Entities, class_id: u32) -> Self {
        let [
            name_idx,
            level,
            cooldown,
            mana_cost,
            current_charges,
            secondary_charges,
            toggle_state,
            treads_stat,
            stored_rune,
            combine_locked,
            mark_for_sell,
            disassemblable,
            never_disassemble,
            assembled_time,
            enable_time,
            mute_duration,
            player_owner,
        ] = paths(
            entities,
            class_id,
            [
                "m_pEntity.m_nameStringTableIndex",
                "m_iLevel",
                "m_fCooldown",
                "m_iManaCost",
                "m_iCurrentCharges",
                "m_iSecondaryCharges",
                "m_bToggleState",
                "m_iStat",
                "m_iStoredRuneType",
                "m_bCombineLocked",
                "m_bMarkForSell",
                "m_bDisassemblable",
                "m_bNeverDisassemble",
                "m_flAssembledTime",
                "m_flEnableTime",
                "m_flAbilityMuteDuration",
                "m_iPlayerOwnerID",
            ],
        );
        Self {
            name_idx,
            level,
            cooldown,
            mana_cost,
            current_charges,
            secondary_charges,
            toggle_state,
            treads_stat,
            stored_rune,
            combine_locked,
            mark_for_sell,
            disassemblable,
            never_disassemble,
            assembled_time,
            enable_time,
            mute_duration,
            player_owner,
        }
    }
}

/// Cached field paths for an ability entity class (`CDOTA_Ability_*` / `CDOTABaseAbility`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AbilityPaths {
    pub name_idx: Option<FieldPath>,
    pub level: Option<FieldPath>,
    pub cooldown: Option<FieldPath>,
    pub mana_cost: Option<FieldPath>,
    pub toggle_state: Option<FieldPath>,
    pub autocast_state: Option<FieldPath>,
    pub altcast_state: Option<FieldPath>,
    pub charges: Option<FieldPath>,
    pub charge_restore: Option<FieldPath>,
    pub hidden: Option<FieldPath>,
    pub in_phase: Option<FieldPath>,
    pub cast_start: Option<FieldPath>,
    pub override_cast_point: Option<FieldPath>,
    pub channel_start: Option<FieldPath>,
}

impl AbilityPaths {
    pub(crate) fn resolve(entities: &Entities, class_id: u32) -> Self {
        let [
            name_idx,
            level,
            cooldown,
            mana_cost,
            toggle_state,
            autocast_state,
            altcast_state,
            charges,
            charge_restore,
            hidden,
            in_phase,
            cast_start,
            override_cast_point,
            channel_start,
        ] = paths(
            entities,
            class_id,
            [
                "m_pEntity.m_nameStringTableIndex",
                "m_iLevel",
                "m_fCooldown",
                "m_iManaCost",
                "m_bToggleState",
                "m_bAutoCastState",
                "m_bAltCastState",
                "m_nAbilityCurrentCharges",
                "m_fAbilityChargeRestoreTimeRemaining",
                "m_bHidden",
                "m_bInAbilityPhase",
                "m_flCastStartTime",
                "m_flOverrideCastPoint",
                "m_flChannelStartTime",
            ],
        );
        Self {
            name_idx,
            level,
            cooldown,
            mana_cost,
            toggle_state,
            autocast_state,
            altcast_state,
            charges,
            charge_restore,
            hidden,
            in_phase,
            cast_start,
            override_cast_point,
            channel_start,
        }
    }
}

/// Cache of resolved `ItemPaths` and `AbilityPaths` keyed by Source 2 class ID.
#[derive(Default)]
pub(crate) struct KitFieldCache {
    items: FxHashMap<u32, ItemPaths>,
    abilities: FxHashMap<u32, AbilityPaths>,
}

impl KitFieldCache {
    pub(crate) fn item_paths(&mut self, entities: &Entities, class_id: u32) -> ItemPaths {
        *self
            .items
            .entry(class_id)
            .or_insert_with(|| ItemPaths::resolve(entities, class_id))
    }

    pub(crate) fn ability_paths(&mut self, entities: &Entities, class_id: u32) -> AbilityPaths {
        *self
            .abilities
            .entry(class_id)
            .or_insert_with(|| AbilityPaths::resolve(entities, class_id))
    }
}

/// Extracted neutral slot state from Source 2 slots 16 (artifact) and 17 (enchantment).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NeutralSlotSnapshot {
    pub artifact: ItemId,
    pub enchantment: ItemId,
    pub enchantment_level: u8,
    pub tier: u8,
    pub cooldown_left: u32,
    pub mana_cost: i32,
    pub active: bool,
}

/// Everything extracted from a hero's ability and item slots on one tick.
pub(crate) struct HeroKitSnapshot {
    pub abilities: Vec<AbilityView>,
    pub items: Vec<Option<ItemView>>,
    pub stash: Vec<Option<ItemView>>,
    pub town_portal: Option<ItemView>,
    pub neutral: Option<NeutralSlotSnapshot>,
    pub talents: TalentView,
    pub active_cast: Option<CastView>,
    pub active_channel: Option<ChannelView>,
    pub ability_entity_to_slot: Vec<(u32, u8)>,
    pub item_entity_to_slot: Vec<(u32, u8, ItemId)>,
    pub items_mapped: u64,
    pub items_unmapped: u64,
    pub abilities_mapped: u64,
    pub abilities_unmapped: u64,
}

/// Resolves an item entity's `ItemId` via `EntityNames` or fallback class name.
pub(crate) fn resolve_item_id(
    entity: &Entity,
    paths: &ItemPaths,
    entities: &Entities,
    tables: &StringTables,
) -> Option<ItemId> {
    let cat = catalogue();
    if let Some(name) = entity_name(entity, paths.name_idx.as_ref(), tables)
        && let Some(id) = cat.item_by_key(name)
    {
        return Some(id);
    }
    let class_name = entities.classes().get(entity.class_id())?.name();
    cat.item_by_name(class_name)
}

/// Resolves an ability entity's internal key from `EntityNames`.
pub(crate) fn resolve_ability_key<'a>(
    entity: &Entity,
    paths: &AbilityPaths,
    tables: &'a StringTables,
) -> Option<&'a str> {
    entity_name(entity, paths.name_idx.as_ref(), tables)
}

/// Builds an [`ItemView`] from a Source 2 item entity.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_item_view(
    item_entity: &Entity,
    item_paths: &ItemPaths,
    entities: &Entities,
    tables: &StringTables,
    default_owner: SlotId,
    now_secs: f32,
    player_id_to_slot: &dyn Fn(i32) -> Option<SlotId>,
) -> Option<ItemView> {
    let id = resolve_item_id(item_entity, item_paths, entities, tables)?;
    let def = bota_core::item_def(id)?;
    let level = read_u32(item_entity, item_paths.level.as_ref())
        .unwrap_or(1)
        .clamp(1, u32::from(u8::MAX)) as u8;
    let cooldown_left =
        read_f32(item_entity, item_paths.cooldown.as_ref()).map_or(0, secs_to_ticks);
    let enable_mute = read_f32(item_entity, item_paths.enable_time.as_ref())
        .map_or(0, |t| deadline_to_ticks_left(t, now_secs));
    let explicit_mute =
        read_f32(item_entity, item_paths.mute_duration.as_ref()).map_or(0, secs_to_ticks);
    let mute_left = enable_mute.max(explicit_mute);
    let mana_cost = read_i32(item_entity, item_paths.mana_cost.as_ref()).unwrap_or(def.mana_cost);

    let raw_charges = read_i32(item_entity, item_paths.current_charges.as_ref()).unwrap_or(0);
    let has_charges = def.charges > 0
        || def.max_charges > 0
        || def.stack_limit > 0
        || def.cast_charges > 0
        || id == ItemId::BOTTLE
        || id == ItemId::WARD_DISPENSER
        || raw_charges > 0;
    let charges = has_charges.then_some(raw_charges.clamp(0, i32::from(u8::MAX)) as u8);

    let mode = if id == ItemId::POWER_TREADS {
        match read_i32(item_entity, item_paths.treads_stat.as_ref()).unwrap_or(0) {
            0 => Some(Attribute::Strength),
            1 => Some(Attribute::Intelligence),
            2 => Some(Attribute::Agility),
            _ => Some(Attribute::Strength),
        }
    } else {
        def.mode
    };

    let dispenser = if id == ItemId::WARD_DISPENSER {
        let primary = raw_charges.clamp(0, i32::from(u8::MAX)) as u8;
        let secondary = read_i32(item_entity, item_paths.secondary_charges.as_ref())
            .unwrap_or(0)
            .clamp(0, i32::from(u8::MAX)) as u8;
        let sentry_active =
            read_bool(item_entity, item_paths.toggle_state.as_ref()).unwrap_or(false);
        let (observers, sentries) = if sentry_active {
            (secondary, primary)
        } else {
            (primary, secondary)
        };
        Some(DispenserView {
            observers,
            sentries,
            sentry_active,
        })
    } else {
        None
    };

    let rune = if id == ItemId::BOTTLE {
        read_i32(item_entity, item_paths.stored_rune.as_ref())
            .and_then(rune_from_dota)
            .map(|kind| StoredRune {
                kind,
                // Dota 7.42 bottled rune duration is 90 seconds (2700 ticks at 30 Hz).
                ticks_left: 90 * rules::TICKS_PER_SECOND,
            })
    } else {
        None
    };

    let owner = read_player_id(item_entity, item_paths.player_owner.as_ref())
        .and_then(player_id_to_slot)
        .unwrap_or(default_owner);
    let selling = Some(read_bool(item_entity, item_paths.mark_for_sell.as_ref()).unwrap_or(false));
    let locked = Some(read_bool(item_entity, item_paths.combine_locked.as_ref()).unwrap_or(false));

    let disassembly = compute_disassembly(item_entity, item_paths, def, now_secs);

    Some(ItemView {
        id,
        charges,
        cooldown_left,
        mute_left,
        mode,
        mana_cost,
        range: def.cast_range,
        aim: def.aim,
        for_sale: false,
        owner,
        selling,
        dispenser,
        locked,
        disassembly,
        rune,
        expires_in: None,
        level,
    })
}

fn compute_disassembly(
    item_entity: &Entity,
    item_paths: &ItemPaths,
    def: &bota_core::ItemDef,
    now_secs: f32,
) -> Option<Disassembly> {
    if def.components.is_empty() {
        return None;
    }
    if read_bool(item_entity, item_paths.never_disassemble.as_ref()).unwrap_or(false) {
        return None;
    }
    if !read_bool(item_entity, item_paths.disassemblable.as_ref()).unwrap_or(false) {
        return None;
    }
    if let Some(assembled) = read_f32(item_entity, item_paths.assembled_time.as_ref())
        && assembled > 0.0
    {
        #[allow(
            clippy::float_arithmetic,
            reason = "computing 10-second disassembly window deadline"
        )]
        let deadline = assembled + 10.0;
        let left = deadline_to_ticks_left(deadline, now_secs);
        if left > 0 {
            return Some(Disassembly::Window { ticks_left: left });
        }
    }
    Some(Disassembly::Always)
}

/// Converts Dota 2 `DOTA_RUNE_*` integer to `bota_proto::RuneKind`.
pub(crate) fn rune_from_dota(raw: i32) -> Option<RuneKind> {
    match raw {
        0 => Some(RuneKind::AmplifyDamage),
        1 => Some(RuneKind::Haste),
        2 => Some(RuneKind::Illusion),
        3 => Some(RuneKind::Invisibility),
        4 => Some(RuneKind::Regeneration),
        5 => Some(RuneKind::Bounty),
        6 => Some(RuneKind::Arcane),
        7 => Some(RuneKind::Water),
        9 => Some(RuneKind::Shield),
        _ => None,
    }
}

/// Reads a hero's complete ability list, talent tree, inventory, backpack, stash, TP, and neutral
/// item state.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_hero_kit(
    hero_entity: &Entity,
    hero_id: HeroId,
    slot: SlotId,
    ability_points: i32,
    ability_handle_paths: &[Option<FieldPath>],
    item_handle_paths: &[Option<FieldPath>],
    entities: &Entities,
    tables: &StringTables,
    cache: &mut KitFieldCache,
    now_secs: f32,
    player_id_to_slot: &dyn Fn(i32) -> Option<SlotId>,
) -> HeroKitSnapshot {
    let cat = catalogue();
    let talent_keys = bota_core::hero_talent_keys(hero_id);
    let mut learned_talents = Talents::default();
    let mut attribute_bonus = 0u8;
    let mut abilities = Vec::with_capacity(MAX_ABILITY_SLOTS);
    let mut ability_entity_to_slot = Vec::new();
    let mut active_cast: Option<CastView> = None;
    let mut active_channel: Option<ChannelView> = None;
    let mut abilities_mapped = 0u64;
    let mut abilities_unmapped = 0u64;

    for path_opt in ability_handle_paths {
        let Some(path) = path_opt.as_ref() else {
            continue;
        };
        let Some(handle) = hero_entity.handle_at(path).filter(|h| h.is_valid()) else {
            continue;
        };
        let Some(ab_ent) = entities.get(handle.index()) else {
            continue;
        };
        if ab_ent.handle() != handle {
            continue;
        }
        let ab_paths = cache.ability_paths(entities, ab_ent.class_id());
        let Some(key) = resolve_ability_key(ab_ent, &ab_paths, tables) else {
            continue;
        };
        let level = read_u32(ab_ent, ab_paths.level.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;

        if key == "special_bonus_attributes" {
            attribute_bonus = level.min(7);
            continue;
        }
        if key.starts_with("special_bonus_") {
            if level > 0
                && let Some(keys) = talent_keys
                && let Some(idx) = keys.iter().position(|&tk| tk == key)
            {
                learned_talents = learned_talents.with(TalentSlot(idx as u8));
            }
            continue;
        }

        // Skip internal/placeholder abilities.
        if key == "generic_hidden"
            || key == "dota_empty_ability"
            || key == "ability_base"
            || key.starts_with("seasonal_")
            || key == "plus_high_five"
            || key == "plus_guild_banner"
        {
            continue;
        }

        let Some(ab_id) = cat.ability_by_key(key) else {
            abilities_unmapped += 1;
            continue;
        };
        abilities_mapped += 1;
        if abilities.len() >= MAX_ABILITY_SLOTS {
            continue;
        }
        let hidden = read_bool(ab_ent, ab_paths.hidden.as_ref()).unwrap_or(false);
        if hidden && level == 0 {
            continue;
        }

        let ab_def = bota_core::ability_def(ab_id);
        let max_level = ab_def.map_or(4, |d| d.max_level);
        let cooldown_left = read_f32(ab_ent, ab_paths.cooldown.as_ref()).map_or(0, secs_to_ticks);
        let mana_cost = read_i32(ab_ent, ab_paths.mana_cost.as_ref()).unwrap_or_else(|| {
            ab_def
                .and_then(|d| {
                    let idx = usize::from(level.saturating_sub(1));
                    d.mana.get(idx).or_else(|| d.mana.last()).copied()
                })
                .unwrap_or(0)
        });
        let range = ab_def.map_or(0, |d| d.range);
        let aim = ab_def.map_or(bota_proto::Aim::Own, |d| d.aim);
        let passive = ab_def.is_some_and(|d| d.passive);
        let on = read_bool(ab_ent, ab_paths.toggle_state.as_ref()).unwrap_or(false)
            || read_bool(ab_ent, ab_paths.autocast_state.as_ref()).unwrap_or(false)
            || read_bool(ab_ent, ab_paths.altcast_state.as_ref()).unwrap_or(false);
        let charges = read_u32(ab_ent, ab_paths.charges.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;
        let charge_restore_left =
            read_f32(ab_ent, ab_paths.charge_restore.as_ref()).map_or(0, secs_to_ticks);
        let learnable = Some(ability_points > 0 && level < max_level && !passive);

        // Check active cast point and channel strictly within ClientSession bounds.
        if active_cast.is_none() && read_bool(ab_ent, ab_paths.in_phase.as_ref()).unwrap_or(false) {
            let max_view_ticks = bota_core::ability_cast_view_ticks(ab_id).max(1);
            let goes_off_in = read_f32(ab_ent, ab_paths.cast_start.as_ref())
                .and_then(|start| {
                    let pt = read_f32(ab_ent, ab_paths.override_cast_point.as_ref())
                        .filter(|&v| v > 0.0)
                        .unwrap_or(0.3);
                    #[allow(
                        clippy::float_arithmetic,
                        reason = "computing remaining cast point ticks from Source 2 timestamps"
                    )]
                    let left = deadline_to_ticks_left(start + pt, now_secs);
                    (left > 0).then_some(left)
                })
                .unwrap_or(1)
                .clamp(1, max_view_ticks);
            active_cast = Some(CastView {
                ability: Some(ab_id),
                goes_off_in,
            });
        }

        if active_channel.is_none()
            && let Some(ch_start) = read_f32(ab_ent, ab_paths.channel_start.as_ref())
            && ch_start > 0.0
        {
            let max_ch = bota_core::max_channel_ticks(ab_id);
            if max_ch > 0 {
                #[allow(
                    clippy::float_arithmetic,
                    reason = "computing elapsed channel ticks from Source 2 timestamps"
                )]
                let elapsed = secs_to_ticks(now_secs - ch_start);
                if elapsed <= max_ch {
                    active_channel = Some(ChannelView {
                        ability: ab_id,
                        elapsed,
                    });
                }
            }
        }

        let slot_idx = abilities.len() as u8;
        ability_entity_to_slot.push((ab_ent.index(), slot_idx));
        abilities.push(AbilityView {
            id: ab_id,
            level,
            max_level,
            cooldown_left,
            mana_cost,
            range,
            aim,
            passive,
            on,
            can_level: false,
            learnable,
            charges,
            charge_restore_left,
        });
    }

    // Read item slots 0..18:
    //   0..9   -> inventory (6) + backpack (3)
    //   9..15  -> stash (6)
    //   15     -> town_portal
    //   16     -> neutral artifact
    //   17     -> neutral enchantment
    let mut items = vec![None; HERO_ITEM_SLOTS];
    let mut stash = vec![None; STASH_SLOTS];
    let mut town_portal = None;
    let mut neutral_artifact: Option<(ItemId, u32, i32, bool)> = None;
    let mut neutral_enchant: Option<(ItemId, u8)> = None;
    let mut item_entity_to_slot = Vec::new();
    let mut items_mapped = 0u64;
    let mut items_unmapped = 0u64;

    for (slot_idx, path_opt) in item_handle_paths.iter().enumerate() {
        let Some(path) = path_opt.as_ref() else {
            continue;
        };
        let Some(handle) = hero_entity.handle_at(path).filter(|h| h.is_valid()) else {
            continue;
        };
        let Some(item_ent) = entities.get(handle.index()) else {
            continue;
        };
        if item_ent.handle() != handle {
            continue;
        }
        let item_paths = cache.item_paths(entities, item_ent.class_id());
        let Some(view) = read_item_view(
            item_ent,
            &item_paths,
            entities,
            tables,
            slot,
            now_secs,
            player_id_to_slot,
        ) else {
            items_unmapped += 1;
            continue;
        };
        items_mapped += 1;
        if slot_idx <= 16 {
            item_entity_to_slot.push((item_ent.index(), slot_idx as u8, view.id));
        }
        match slot_idx {
            0..HERO_ITEM_SLOTS => items[slot_idx] = Some(view),
            HERO_ITEM_SLOTS..15 => stash[slot_idx - HERO_ITEM_SLOTS] = Some(view),
            15 => town_portal = Some(view),
            16 => {
                let active = read_bool(item_ent, item_paths.toggle_state.as_ref()).unwrap_or(false);
                neutral_artifact = Some((view.id, view.cooldown_left, view.mana_cost, active));
            }
            17 => {
                neutral_enchant = Some((view.id, view.level));
            }
            _ => {}
        }
    }

    let neutral = neutral_artifact.map(|(artifact, cooldown_left, mana_cost, active)| {
        let (enchantment, enchantment_level) = neutral_enchant.unwrap_or((artifact, 1));
        let tier = neutral_tier_of(artifact).unwrap_or(1);
        NeutralSlotSnapshot {
            artifact,
            enchantment,
            enchantment_level,
            tier,
            cooldown_left,
            mana_cost,
            active,
        }
    });

    let talents = TalentView {
        slot,
        learned: learned_talents,
        learnable: Talents::default(),
        attribute_bonus,
        attribute_bonus_learnable: false,
        may_learn: Some(Talents::default()),
        may_learn_attribute_bonus: Some(false),
    };

    HeroKitSnapshot {
        abilities,
        items,
        stash,
        town_portal,
        neutral,
        talents,
        active_cast,
        active_channel,
        ability_entity_to_slot,
        item_entity_to_slot,
        items_mapped,
        items_unmapped,
        abilities_mapped,
        abilities_unmapped,
    }
}

/// Reads a courier's 6 item slots (`m_hItems.0000..0005`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_courier_items(
    courier_entity: &Entity,
    owner: SlotId,
    item_handle_paths: &[Option<FieldPath>],
    entities: &Entities,
    tables: &StringTables,
    cache: &mut KitFieldCache,
    now_secs: f32,
    player_id_to_slot: &dyn Fn(i32) -> Option<SlotId>,
) -> (Vec<Option<ItemView>>, u64, u64) {
    let mut items = vec![None; COURIER_ITEM_SLOTS];
    let mut mapped = 0u64;
    let mut unmapped = 0u64;
    for (slot_idx, path_opt) in item_handle_paths
        .iter()
        .take(COURIER_ITEM_SLOTS)
        .enumerate()
    {
        let Some(path) = path_opt.as_ref() else {
            continue;
        };
        let Some(handle) = courier_entity.handle_at(path).filter(|h| h.is_valid()) else {
            continue;
        };
        let Some(item_ent) = entities.get(handle.index()) else {
            continue;
        };
        if item_ent.handle() != handle {
            continue;
        }
        let item_paths = cache.item_paths(entities, item_ent.class_id());
        if let Some(view) = read_item_view(
            item_ent,
            &item_paths,
            entities,
            tables,
            owner,
            now_secs,
            player_id_to_slot,
        ) {
            items[slot_idx] = Some(view);
            mapped += 1;
        } else {
            unmapped += 1;
        }
    }
    (items, mapped, unmapped)
}

fn neutral_tier_of(artifact: ItemId) -> Option<u8> {
    for (idx, tier) in bota_core::NEUTRAL_CRAFTING.tiers.iter().enumerate() {
        for pool in tier.artifact_pools {
            if pool.artifacts.iter().any(|a| a.item == artifact) {
                return Some((idx + 1) as u8);
            }
        }
    }
    None
}
