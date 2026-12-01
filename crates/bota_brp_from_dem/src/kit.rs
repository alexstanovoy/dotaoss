//! Hero, courier, Spirit Bear, and controllable summon abilities, talents, items,
//! backpack/stash/TP/neutral slots, cast/channel state, and derived combat stats from Source 2
//! entity tables.

use bota_core::{CarriedItem, DisassembleRule, StatTalent, rules};
use bota_proto::limits::{
    BACKPACK_SLOTS, COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS, INVENTORY_SLOTS, MAX_ABILITY_SLOTS,
    STASH_SLOTS,
};
use bota_proto::{
    AbilityId, AbilityView, Attribute, Attributes, BackpackView, CastView, ChannelView,
    Disassembly, DispenserView, EffectId, EffectView, Fixed, HeroId, HeroUpgrades, ItemId,
    ItemView, RuneKind, SlotId, StoredRune, TalentSlot, TalentView, Talents,
};
use dotadem::{Entities, Entity, FieldPath, Handle, StringTables};
use rustc_hash::FxHashMap;

use crate::catalogue::catalogue;
use crate::fields::{
    aegis_expires_in, bottle_rune_ticks_left, deadline_to_ticks_left, disassembly_window_left,
    entity_name, f32_to_fixed, paths, read_bool, read_f32, read_i32, read_player_id, read_u32,
    secs_to_ticks,
};
use crate::modifiers::UnitModifierFlags;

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
    pub purchase_time: Option<FieldPath>,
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
            purchase_time,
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
                "m_flPurchaseTime",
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
            purchase_time,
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
    pub sellable_slots: u32,
    pub neutral: Option<NeutralSlotSnapshot>,
    pub talents: TalentView,
    pub backpack: Option<BackpackView>,
    pub active_cast: Option<CastView>,
    pub active_channel: Option<ChannelView>,
    pub ability_entity_to_slot: Vec<(u32, u8)>,
    pub item_entity_to_slot: Vec<(u32, u8, ItemId)>,
    pub items_mapped: u64,
    pub items_unmapped: u64,
    pub abilities_mapped: u64,
    pub abilities_unmapped: u64,
}

/// Extracted abilities and items for a courier or controllable non-hero unit (Spirit Bear,
/// summons, dominated neutrals).
pub(crate) struct UnitKitSnapshot {
    pub abilities: Vec<AbilityView>,
    pub items: Vec<Option<ItemView>>,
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
    bottle_rune_since: &mut FxHashMap<u32, (RuneKind, f32)>,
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
    let dispenser = if id == ItemId::WARD_DISPENSER {
        // In Source 2 `CDOTA_Item_Ward_Dispenser`, `m_iCurrentCharges` ALWAYS holds observer
        // count and `m_iSecondaryCharges` ALWAYS holds sentry count regardless of `m_bToggleState`.
        let observers = raw_charges.clamp(0, i32::from(u8::MAX)) as u8;
        let sentries = read_i32(item_entity, item_paths.secondary_charges.as_ref())
            .unwrap_or(0)
            .clamp(0, i32::from(u8::MAX)) as u8;
        let sentry_active =
            read_bool(item_entity, item_paths.toggle_state.as_ref()).unwrap_or(false);
        Some(DispenserView {
            observers,
            sentries,
            sentry_active,
        })
    } else {
        None
    };

    let has_charges = def.charges > 0
        || def.max_charges > 0
        || def.stack_limit > 0
        || def.cast_charges > 0
        || id == ItemId::BOTTLE
        || id == ItemId::WARD_DISPENSER
        || raw_charges > 0;
    let charges = if let Some(d) = dispenser {
        // Match `bota_server::game::config::item::item_view`: active ward kind's charges.
        Some(if d.sentry_active {
            d.sentries
        } else {
            d.observers
        })
    } else if has_charges {
        // Single-use consumables given synthetic `charges: 1` in `bota_core` (Iron Branch,
        // Roshan's Banner, Gris-Gris, Moon Shard) have `m_iCurrentCharges == 0` in Source 2.
        let synthetic_single_charge = raw_charges == 0
            && def.charges > 0
            && def.max_charges == 0
            && def.stack_limit == 0
            && def.cast_charges == 0
            && def.death_charge.is_none()
            && id != ItemId::BOTTLE;
        let count = if synthetic_single_charge {
            def.charges
        } else {
            raw_charges.clamp(0, i32::from(u8::MAX)) as u8
        };
        Some(count)
    } else {
        None
    };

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

    let rune = if id == ItemId::BOTTLE {
        if let Some(kind) =
            read_i32(item_entity, item_paths.stored_rune.as_ref()).and_then(rune_from_dota)
        {
            let ent_idx = item_entity.index();
            let stored_at = match bottle_rune_since.get(&ent_idx).copied() {
                Some((prev_kind, since)) if prev_kind == kind => since,
                _ => {
                    bottle_rune_since.insert(ent_idx, (kind, now_secs));
                    now_secs
                }
            };
            Some(StoredRune {
                kind,
                ticks_left: bottle_rune_ticks_left(stored_at, now_secs),
            })
        } else {
            bottle_rune_since.remove(&item_entity.index());
            None
        }
    } else {
        None
    };

    let owner = read_player_id(item_entity, item_paths.player_owner.as_ref())
        .and_then(player_id_to_slot)
        .unwrap_or(default_owner);
    let selling = Some(read_bool(item_entity, item_paths.mark_for_sell.as_ref()).unwrap_or(false));
    let locked = Some(read_bool(item_entity, item_paths.combine_locked.as_ref()).unwrap_or(false));

    let disassembly = compute_disassembly(item_entity, item_paths, def, now_secs);
    let expires_in = if id == ItemId::AEGIS {
        read_f32(item_entity, item_paths.purchase_time.as_ref())
            .and_then(|pt| aegis_expires_in(pt, now_secs))
    } else {
        None
    };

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
        expires_in,
        level,
    })
}

fn compute_disassembly(
    item_entity: &Entity,
    item_paths: &ItemPaths,
    def: &bota_core::ItemDef,
    now_secs: f32,
) -> Option<Disassembly> {
    if def.components.is_empty() || def.disassemble == DisassembleRule::Never {
        return None;
    }
    if read_bool(item_entity, item_paths.never_disassemble.as_ref()).unwrap_or(false) {
        return None;
    }
    if !read_bool(item_entity, item_paths.disassemblable.as_ref()).unwrap_or(false) {
        return None;
    }
    let window_left = read_f32(item_entity, item_paths.assembled_time.as_ref())
        .map_or(0, |assembled| disassembly_window_left(assembled, now_secs));
    bota_core::disassembly(def.id, window_left)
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

/// Whether an internal Source 2 ability key is a non-HUD placeholder, cosmetic, or hidden map
/// interaction ability that never belongs in `UnitView::abilities`.
fn is_internal_or_cosmetic_ability(key: &str) -> bool {
    matches!(
        key,
        "generic_hidden"
            | "dota_empty_ability"
            | "ability_base"
            | "ability_lamp_use"
            | "ability_capture"
            | "ability_pluck_lotus"
            | "twin_gate_portal_warp"
            | "plus_high_five"
            | "plus_guild_banner"
            | "invoker_empty1"
            | "invoker_empty2"
            | "rubick_empty1"
            | "rubick_empty2"
            | "rubick_hidden1"
            | "rubick_hidden2"
            | "rubick_hidden3"
            | "rubick_hidden4"
            | "rubick_hidden5"
            | "doom_bringer_empty1"
            | "doom_bringer_empty2"
            | "skeleton_king_bone_guard_damage_tracker"
            | "gyrocopter_side_gunner"
            | "miniboss_inherent_buffs"
            | "neutral_spell_immunity"
            | "backdoor_protection"
            | "backdoor_protection_in_base"
            | "creep_siege"
            | "creep_irresolute"
            | "flagbearer_creep_aura_effect"
            | "undying_tombstone_zombie_deathstrike"
            | "abyssal_underlord_portal_warp"
    ) || key.starts_with("seasonal_")
        || key.starts_with("plus_")
}

/// Returns whether an ability slot cannot be raised by spending a regular hero skill point
/// (matching `bota_server`'s `AbilityBook::can_raise` + `is_non_learnable_extra_ability`).
fn is_non_learnable_sub_or_extra(id: AbilityId) -> bool {
    bota_core::is_hero_innate(id)
        || bota_core::NeutralAbility::of(id).is_some()
        || matches!(
            id,
            AbilityId::ATTRIBUTE_SHIFT_STR
                | AbilityId::SONG_OF_THE_SIREN_CANCEL
                | AbilityId::FREEZING_FIELD_STOP
                | AbilityId::NOTHL_PROJECTION_END
                | AbilityId::ICE_BLAST_RELEASE
                | AbilityId::KUNKKA_RETURN
                | AbilityId::RETURN_CHAKRAM
                | AbilityId::NIGHTMARE_END
                | AbilityId::HOODWINK_SHARPSHOOTER_RELEASE
                | AbilityId::PRIMAL_SPRING_EARLY
                | AbilityId::UNTRANSFORM
                | AbilityId::TRANSFIGURATION
                | AbilityId::WHIRLING_AXES_MELEE
                | AbilityId::REEL_IN_AD
                | AbilityId::REACTIVE_TAZER_STOP
                | AbilityId::FOCUSED_DETONATE
                | AbilityId::ILLUMINATE_END
                | AbilityId::SOLAR_BIND
                | AbilityId::MOVE_SPIRIT
                | AbilityId::RETURN_SPIRIT
                | AbilityId::TAME_THE_BEASTS_CRACK
                | AbilityId::LARGO_SONG_FIGHT_SONG
                | AbilityId::LARGO_SONG_DOUBLE_TIME
                | AbilityId::LARGO_SONG_GOOD_VIBRATIONS
                | AbilityId::WISP_TETHER_BREAK
                | AbilityId::SIDE_GUNNER
                | AbilityId::ONSLAUGHT_RELEASE
                | AbilityId::CONVERGE
                | AbilityId::SPIT_CREEP
        )
}

/// Maps a hidden cancel / contextual replacement sub-ability back to its shared slot's parent
/// ability on the hero bar (matching `bota_server`'s `contextual_ability` / `contextual_replacement`).
fn hidden_sub_ability_parent(id: AbilityId) -> Option<AbilityId> {
    match id {
        AbilityId::RETURN_CHAKRAM => Some(AbilityId::CHAKRAM),
        AbilityId::SONG_OF_THE_SIREN_CANCEL => Some(AbilityId::SONG_OF_THE_SIREN),
        AbilityId::FREEZING_FIELD_STOP => Some(AbilityId::FREEZING_FIELD),
        AbilityId::NOTHL_PROJECTION_END => Some(AbilityId::NOTHL_PROJECTION),
        AbilityId::NIGHTMARE_END => Some(AbilityId::NIGHTMARE),
        AbilityId::ICE_BLAST_RELEASE => Some(AbilityId::ICE_BLAST),
        AbilityId::KUNKKA_RETURN => Some(AbilityId::X_MARKS_THE_SPOT),
        AbilityId::ILLUMINATE_END => Some(AbilityId::ILLUMINATE),
        AbilityId::PRIMAL_SPRING_EARLY => Some(AbilityId::PRIMAL_SPRING),
        AbilityId::UNTRANSFORM => Some(AbilityId::MISCHIEF),
        AbilityId::TRANSFIGURATION => Some(AbilityId::WUKONGS_COMMAND),
        AbilityId::WHIRLING_AXES_MELEE => Some(AbilityId::WHIRLING_AXES_RANGED),
        AbilityId::REACTIVE_TAZER_STOP => Some(AbilityId::REACTIVE_TAZER),
        AbilityId::FOCUSED_DETONATE => Some(AbilityId::MUTUALLY_ASSURED_DESTRUCTION),
        AbilityId::RETURN_SPIRIT => Some(AbilityId::ANCESTRAL_SPIRIT),
        AbilityId::TAME_THE_BEASTS_CRACK => Some(AbilityId::TAME_THE_BEASTS),
        AbilityId::LARGO_SONG_FIGHT_SONG => Some(AbilityId::CATCHY_LICK),
        AbilityId::LARGO_SONG_DOUBLE_TIME => Some(AbilityId::FROGSTOMP),
        AbilityId::LARGO_SONG_GOOD_VIBRATIONS => Some(AbilityId::CROAK_OF_GENIUS),
        AbilityId::WISP_TETHER_BREAK => Some(AbilityId::WISP_TETHER),
        AbilityId::ONSLAUGHT_RELEASE => Some(AbilityId::ONSLAUGHT),
        AbilityId::CONVERGE => Some(AbilityId::CELESTIAL_HAMMER),
        AbilityId::TINY_TOSS_TREE => Some(AbilityId::TINY_TREE_GRAB),
        AbilityId::HOODWINK_SHARPSHOOTER_RELEASE => Some(AbilityId::HOODWINK_SHARPSHOOTER),
        AbilityId::REEL_IN_AD => Some(AbilityId::REEL_IN),
        AbilityId::SHODO_SAI_PARRY_CANCEL => Some(AbilityId::SHODO_SAI),
        _ => None,
    }
}

/// Whether `bota_server` displays this ability slot on a hero's ability bar (`slot_shown_for_mode`
/// + `explicit_hud` for stance/toggle/stolen-spell heroes).
fn bota_server_shows_hero_slot(
    ab_id: AbilityId,
    level: u8,
    s2_hidden: bool,
    in_expected: bool,
) -> bool {
    // Pure contextual-replacement sub-abilities share their parent ability's slot in `bota_server`.
    if matches!(
        ab_id,
        AbilityId::RETURN_CHAKRAM
            | AbilityId::SONG_OF_THE_SIREN_CANCEL
            | AbilityId::REEL_IN_AD
            | AbilityId::PRIMAL_SPRING_EARLY
            | AbilityId::UNTRANSFORM
            | AbilityId::WHIRLING_AXES_MELEE
            | AbilityId::TRANSFIGURATION
            | AbilityId::REACTIVE_TAZER_STOP
            | AbilityId::FOCUSED_DETONATE
            | AbilityId::ILLUMINATE_END
            | AbilityId::RETURN_SPIRIT
            | AbilityId::TAME_THE_BEASTS_CRACK
            | AbilityId::LARGO_SONG_FIGHT_SONG
            | AbilityId::LARGO_SONG_DOUBLE_TIME
            | AbilityId::LARGO_SONG_GOOD_VIBRATIONS
            | AbilityId::WISP_TETHER_BREAK
    ) {
        return false;
    }
    if matches!(
        ab_id,
        AbilityId::TINY_TOSS_TREE | AbilityId::HOODWINK_SHARPSHOOTER_RELEASE
    ) {
        return !s2_hidden && level > 0;
    }
    if ab_id == AbilityId::SPOTLIGHT && level == 0 {
        return false;
    }
    // Any ability actively shown on Source 2's HUD (`!s2_hidden`) is kept (covering explicit-HUD
    // abilities like Morphling `ATTRIBUTE_SHIFT_STR`, Invoker invoked spells, Rubick stolen spells,
    // Kez active stance, etc.).
    if !s2_hidden {
        return true;
    }
    // For Source 2 `m_bHidden` abilities, keep canonical hero-bar slots that `bota_server` shows
    // (innates and ungranted Shard/Scepter slots) so `AbilitySlot(k)` aligns 1:1 with `bota_server`.
    in_expected && bota_core::ability_def(ab_id).is_none_or(|d| !d.hidden)
}

/// Computes `AbilityView::learnable` matching `bota_server::AbilityBook::can_raise`, resolving
/// stance/replacement counterparts (e.g. Kez Sai discipline, Tiny Toss Tree) through
/// `bota_core::learn_group`.
pub(crate) fn compute_ability_learnable(
    ab_id: AbilityId,
    level: u8,
    max_level: u8,
    hero_level: u8,
    ability_points: i32,
    can_learn_directly: bool,
) -> bool {
    if !can_learn_directly || ability_points <= 0 || level >= max_level {
        return false;
    }
    if is_non_learnable_sub_or_extra(ab_id) {
        return false;
    }
    let learn_id = bota_core::learn_group(ab_id);
    let Some(def) = bota_core::ability_def(learn_id) else {
        return false;
    };
    // Eldwurm's Edda grants +1 free rank and raises `max_level` to `def.max_level + 1`, so the
    // hero level floor evaluates against skill points spent (`level - edda_bonus`), matching
    // `bota_server::AbilityBook::can_raise_with_points`.
    let edda_bonus = max_level.saturating_sub(def.max_level);
    !def.hidden
        && def.granted_at.is_none()
        && !def.granted_by_shard
        && !def.granted_by_scepter
        && hero_level >= bota_core::level_floor(def, level.saturating_sub(edda_bonus))
}

/// Computes `TalentView::may_learn` and `may_learn_attribute_bonus` matching `bota_server`.
pub(crate) fn compute_talent_eligibility(
    hero_id: HeroId,
    learned: Talents,
    attribute_bonus: u8,
    hero_level: u8,
    ability_points: i32,
    can_learn_directly: bool,
) -> (Talents, bool) {
    let has_tree = bota_core::hero_talent_keys(hero_id).is_some();
    if !can_learn_directly || !has_tree {
        return (Talents::default(), false);
    }
    let mut may_learn = Talents::default();
    if ability_points > 0 {
        for idx in 0..TalentSlot::COUNT {
            let ts = TalentSlot(idx);
            if !learned.has(ts) && hero_level >= bota_core::talent_floor(ts, learned) {
                may_learn = may_learn.with(ts);
            }
        }
    }
    let may_learn_attr = attribute_bonus < rules::ATTRIBUTE_BONUS_MAX_LEVEL
        && ability_points > 0
        && hero_level >= bota_core::attribute_bonus_floor(attribute_bonus);
    (may_learn, may_learn_attr)
}

/// Reads a hero's complete ability list (aligned to `bota_core::hero_def(hero_id).abilities`),
/// talent tree, inventory, backpack, stash, TP, and neutral item state.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_hero_kit(
    hero_entity: &Entity,
    hero_id: HeroId,
    slot: SlotId,
    hero_level: u8,
    ability_points: i32,
    can_learn_directly: bool,
    died_at_secs: Option<f32>,
    mod_flags: UnitModifierFlags,
    ability_handle_paths: &[Option<FieldPath>],
    item_handle_paths: &[Option<FieldPath>],
    entities: &Entities,
    tables: &StringTables,
    cache: &mut KitFieldCache,
    now_secs: f32,
    player_id_to_slot: &dyn Fn(i32) -> Option<SlotId>,
    bottle_rune_since: &mut FxHashMap<u32, (RuneKind, f32)>,
    backpack_seen_items: &mut FxHashMap<(SlotId, u32), bool>,
) -> HeroKitSnapshot {
    let cat = catalogue();
    let expected_order = bota_core::hero_def(hero_id).map_or(&[][..], |d| d.abilities);
    let talent_keys = bota_core::hero_talent_keys(hero_id);
    let mut learned_talents = Talents::default();
    let mut attribute_bonus = 0u8;
    let mut raw_visible: Vec<(u32, bool, AbilityView)> = Vec::with_capacity(MAX_ABILITY_SLOTS + 8);
    let mut hidden_sub_entities: Vec<(u32, bool, AbilityView, AbilityId)> = Vec::new();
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
        let Some(ab_ent) = entities.by_handle(handle) else {
            continue;
        };
        let ab_paths = cache.ability_paths(entities, ab_ent.class_id());
        let Some(key) = resolve_ability_key(ab_ent, &ab_paths, tables) else {
            continue;
        };
        let level = read_u32(ab_ent, ab_paths.level.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;

        if key == "special_bonus_attributes" {
            attribute_bonus = level.min(rules::ATTRIBUTE_BONUS_MAX_LEVEL);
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

        if is_internal_or_cosmetic_ability(key) {
            continue;
        }

        let Some(ab_id) = cat.ability_by_key(key) else {
            abilities_unmapped += 1;
            continue;
        };
        abilities_mapped += 1;

        let s2_hidden = read_bool(ab_ent, ab_paths.hidden.as_ref()).unwrap_or(false);
        let in_expected = expected_order.contains(&ab_id);
        let shown_on_bar = bota_server_shows_hero_slot(ab_id, level, s2_hidden, in_expected);
        let sub_parent = if shown_on_bar {
            None
        } else {
            let Some(parent) = hidden_sub_ability_parent(ab_id) else {
                continue;
            };
            Some(parent)
        };

        let ab_def = bota_core::ability_def(ab_id);
        let base_max = ab_def.map_or(4, |d| d.max_level);
        // Eldwurm's Edda raises the targeted basic ability's max level to `base_max + 1` (5).
        let edda_boosted = mod_flags
            .edda_ability_handle
            .map(Handle::from_raw)
            .is_some_and(|h| h.is_valid() && h.index() == ab_ent.index());
        let max_level = if edda_boosted {
            base_max.saturating_add(1)
        } else {
            base_max
        }
        .max(level);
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
        // Match `bota_server/src/game/project.rs` Scepter/Shard aim and passive overrides.
        let aim = if ab_id == AbilityId::SUPERNOVA && mod_flags.scepter_active {
            bota_proto::Aim::Unit
        } else if ab_id == AbilityId::ELECTRIC_VORTEX && mod_flags.scepter_active {
            bota_proto::Aim::Own
        } else {
            ab_def.map_or(bota_proto::Aim::Own, |d| d.aim)
        };
        let passive = (ab_def.is_some_and(|d| d.passive)
            && !(ab_id == AbilityId::OVERLOAD && mod_flags.upgrades.shard))
            || (ab_id == AbilityId::BRISTLEBACK && !mod_flags.scepter_active)
            || (ab_id == AbilityId::MUTUALLY_ASSURED_DESTRUCTION && !mod_flags.upgrades.shard);
        let on = read_bool(ab_ent, ab_paths.toggle_state.as_ref()).unwrap_or(false)
            || read_bool(ab_ent, ab_paths.autocast_state.as_ref()).unwrap_or(false)
            || read_bool(ab_ent, ab_paths.altcast_state.as_ref()).unwrap_or(false);
        let charges = read_u32(ab_ent, ab_paths.charges.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;
        let charge_restore_left =
            read_f32(ab_ent, ab_paths.charge_restore.as_ref()).map_or(0, secs_to_ticks);
        let learnable = Some(compute_ability_learnable(
            ab_id,
            level,
            max_level,
            hero_level,
            ability_points,
            can_learn_directly,
        ));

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

        let view = AbilityView {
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
        };
        if let Some(parent) = sub_parent {
            hidden_sub_entities.push((ab_ent.index(), s2_hidden, view, parent));
            continue;
        }

        raw_visible.push((ab_ent.index(), s2_hidden, view));
    }

    let (abilities, ability_entity_to_slot) = layout_hero_abilities(
        hero_id,
        expected_order,
        raw_visible,
        &hidden_sub_entities,
        mod_flags.largo_rhapsody,
    );

    // Read item slots 0..18:
    //   0..6   -> active inventory (6)
    //   6..9   -> backpack (3)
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
    let mut backpack_used_bits = 0u16;
    let mut backpack_grace = [0u8; BACKPACK_SLOTS];
    let mut sellable_slots = 0u32;

    for (slot_idx, path_opt) in item_handle_paths.iter().enumerate() {
        let Some(path) = path_opt.as_ref() else {
            continue;
        };
        let Some(handle) = hero_entity.handle_at(path).filter(|h| h.is_valid()) else {
            continue;
        };
        let Some(item_ent) = entities.by_handle(handle) else {
            continue;
        };
        let item_paths = cache.item_paths(entities, item_ent.class_id());
        let Some(view) = read_item_view(
            item_ent,
            &item_paths,
            entities,
            tables,
            slot,
            now_secs,
            player_id_to_slot,
            bottle_rune_since,
        ) else {
            items_unmapped += 1;
            continue;
        };
        items_mapped += 1;
        if slot_idx <= 16 {
            item_entity_to_slot.push((item_ent.index(), slot_idx as u8, view.id));
        }
        // Items bought after the hero fell (in bag, stash, or TP slot) may be sold while dead.
        if let Some(died_at) = died_at_secs
            && slot_idx <= rules::TOWN_PORTAL_SLOT
            && view.owner == slot
            && view.rune.is_none()
            && bota_core::item_def(view.id).is_some_and(|d| d.cost > 0)
            && let Some(pt) = read_f32(item_ent, item_paths.purchase_time.as_ref())
        {
            #[allow(
                clippy::float_arithmetic,
                reason = "comparing Source 2 item purchase timestamp against hero death time"
            )]
            if pt >= died_at - 0.1 {
                sellable_slots |= 1u32 << slot_idx;
            }
        }
        if (INVENTORY_SLOTS..HERO_ITEM_SLOTS).contains(&slot_idx) {
            backpack_seen_items.insert((slot, item_ent.index()), true);
            let bp_idx = slot_idx - INVENTORY_SLOTS;
            if view.mute_left > 0 {
                backpack_grace[bp_idx] = view.mute_left.min(u32::from(u8::MAX)) as u8;
            }
        }
        if slot_idx < rules::TOWN_PORTAL_SLOT
            && backpack_seen_items
                .get(&(slot, item_ent.index()))
                .copied()
                .unwrap_or(false)
        {
            backpack_used_bits |= 1u16 << slot_idx;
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

    let backpack = (backpack_used_bits != 0 || backpack_grace.iter().any(|&g| g > 0)).then_some(
        BackpackView {
            used: backpack_used_bits,
            grace_left: backpack_grace,
        },
    );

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

    let (may_learn, may_learn_attr) = compute_talent_eligibility(
        hero_id,
        learned_talents,
        attribute_bonus,
        hero_level,
        ability_points,
        can_learn_directly,
    );

    let talents = TalentView {
        slot,
        learned: learned_talents,
        learnable: Talents::default(),
        attribute_bonus,
        attribute_bonus_learnable: false,
        may_learn: Some(may_learn),
        may_learn_attribute_bonus: Some(may_learn_attr),
    };

    HeroKitSnapshot {
        abilities,
        items,
        stash,
        town_portal,
        sellable_slots,
        neutral,
        talents,
        backpack,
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

/// Reads a courier's abilities (aligned to `bota_core::COURIER_ABILITIES`) and 6 item slots,
/// returning entity-to-slot mappings so courier orders resolve accurately.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_courier_kit(
    courier_entity: &Entity,
    owner: SlotId,
    ability_handle_paths: &[Option<FieldPath>],
    item_handle_paths: &[Option<FieldPath>],
    entities: &Entities,
    tables: &StringTables,
    cache: &mut KitFieldCache,
    now_secs: f32,
    player_id_to_slot: &dyn Fn(i32) -> Option<SlotId>,
    bottle_rune_since: &mut FxHashMap<u32, (RuneKind, f32)>,
) -> UnitKitSnapshot {
    let cat = catalogue();
    let mut by_canonical: FxHashMap<AbilityId, (u32, AbilityView)> = FxHashMap::default();
    let mut extra_aliases: Vec<(u32, AbilityId)> = Vec::new();
    let mut abilities_mapped = 0u64;
    let mut abilities_unmapped = 0u64;

    for path_opt in ability_handle_paths {
        let Some(path) = path_opt.as_ref() else {
            continue;
        };
        let Some(handle) = courier_entity.handle_at(path).filter(|h| h.is_valid()) else {
            continue;
        };
        let Some(ab_ent) = entities.by_handle(handle) else {
            continue;
        };
        let ab_paths = cache.ability_paths(entities, ab_ent.class_id());
        let Some(key) = resolve_ability_key(ab_ent, &ab_paths, tables) else {
            continue;
        };
        if matches!(
            key,
            "courier_go_to_secretshop"
                | "courier_go_to_enemy_secretshop"
                | "courier_autodeliver"
                | "courier_go_to_sideshop"
                | "courier_go_to_sideshop2"
                | "courier_morph"
                | "courier_queue_pickup_from_stash"
                | "courier_dequeue_pickup_from_stash"
                | "courier_transfer_items_to_other_player"
        ) || is_internal_or_cosmetic_ability(key)
        {
            continue;
        }
        let Some(ab_id) = cat.ability_by_key(key) else {
            abilities_unmapped += 1;
            continue;
        };
        abilities_mapped += 1;
        if !bota_core::COURIER_ABILITIES.contains(&ab_id) {
            continue;
        }

        // Alias entities (e.g. `courier_take_stash_and_transfer_items` -> `DELIVER`,
        // `courier_return_stash_items` -> `RETURN_ITEMS`) bind to the canonical courier slot.
        let is_canonical_key = bota_core::ability_def(ab_id).is_some_and(|d| d.key == key);
        if !is_canonical_key {
            extra_aliases.push((ab_ent.index(), ab_id));
            if by_canonical.contains_key(&ab_id) {
                continue;
            }
        }

        let level = read_u32(ab_ent, ab_paths.level.as_ref())
            .unwrap_or(1)
            .clamp(0, u32::from(u8::MAX)) as u8;
        let ab_def = bota_core::ability_def(ab_id);
        let max_level = ab_def.map_or(1, |d| d.max_level).max(level);
        let cooldown_left = read_f32(ab_ent, ab_paths.cooldown.as_ref()).map_or(0, secs_to_ticks);
        let mana_cost = read_i32(ab_ent, ab_paths.mana_cost.as_ref()).unwrap_or(0);
        let range = ab_def.map_or(0, |d| d.range);
        let aim = ab_def.map_or(bota_proto::Aim::Own, |d| d.aim);
        let passive = ab_def.is_some_and(|d| d.passive);
        let on = read_bool(ab_ent, ab_paths.toggle_state.as_ref()).unwrap_or(false);

        by_canonical.insert(
            ab_id,
            (
                ab_ent.index(),
                AbilityView {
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
                    learnable: Some(false),
                    charges: 0,
                    charge_restore_left: 0,
                },
            ),
        );
    }

    let mut abilities = Vec::with_capacity(bota_core::COURIER_ABILITIES.len());
    let mut ability_entity_to_slot = Vec::new();
    let mut slot_of_canonical: FxHashMap<AbilityId, u8> = FxHashMap::default();
    for &cid in &bota_core::COURIER_ABILITIES {
        if let Some((ent_idx, view)) = by_canonical.remove(&cid) {
            let slot_idx = abilities.len() as u8;
            slot_of_canonical.insert(cid, slot_idx);
            ability_entity_to_slot.push((ent_idx, slot_idx));
            abilities.push(view);
        }
    }
    for (ent_idx, cid) in extra_aliases {
        if let Some(&slot_idx) = slot_of_canonical.get(&cid) {
            ability_entity_to_slot.push((ent_idx, slot_idx));
        }
    }

    let mut items = vec![None; COURIER_ITEM_SLOTS];
    let mut item_entity_to_slot = Vec::new();
    let mut items_mapped = 0u64;
    let mut items_unmapped = 0u64;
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
        let Some(item_ent) = entities.by_handle(handle) else {
            continue;
        };
        let item_paths = cache.item_paths(entities, item_ent.class_id());
        if let Some(view) = read_item_view(
            item_ent,
            &item_paths,
            entities,
            tables,
            owner,
            now_secs,
            player_id_to_slot,
            bottle_rune_since,
        ) {
            item_entity_to_slot.push((item_ent.index(), slot_idx as u8, view.id));
            items[slot_idx] = Some(view);
            items_mapped += 1;
        } else {
            items_unmapped += 1;
        }
    }

    UnitKitSnapshot {
        abilities,
        items,
        ability_entity_to_slot,
        item_entity_to_slot,
        items_mapped,
        items_unmapped,
        abilities_mapped,
        abilities_unmapped,
    }
}

/// Reads abilities (and optionally hero-grade 9-slot inventory, e.g. Spirit Bear) for controllable
/// non-hero units (Spirit Bear, Visage Familiars, Brewmaster Primal Spirits, Warlock Golems,
/// dominated neutral creeps, etc.).
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_controllable_unit_kit(
    unit_entity: &Entity,
    owner: Option<SlotId>,
    read_items: bool,
    ability_handle_paths: &[Option<FieldPath>],
    item_handle_paths: &[Option<FieldPath>],
    entities: &Entities,
    tables: &StringTables,
    cache: &mut KitFieldCache,
    now_secs: f32,
    player_id_to_slot: &dyn Fn(i32) -> Option<SlotId>,
    bottle_rune_since: &mut FxHashMap<u32, (RuneKind, f32)>,
) -> UnitKitSnapshot {
    let cat = catalogue();
    let mut abilities = Vec::new();
    let mut ability_entity_to_slot = Vec::new();
    let mut abilities_mapped = 0u64;
    let mut abilities_unmapped = 0u64;

    for path_opt in ability_handle_paths {
        if abilities.len() >= MAX_ABILITY_SLOTS {
            break;
        }
        let Some(path) = path_opt.as_ref() else {
            continue;
        };
        let Some(handle) = unit_entity.handle_at(path).filter(|h| h.is_valid()) else {
            continue;
        };
        let Some(ab_ent) = entities.by_handle(handle) else {
            continue;
        };
        let ab_paths = cache.ability_paths(entities, ab_ent.class_id());
        let Some(key) = resolve_ability_key(ab_ent, &ab_paths, tables) else {
            continue;
        };
        if key.starts_with("special_bonus_") || is_internal_or_cosmetic_ability(key) {
            continue;
        }
        let Some(ab_id) = cat.ability_by_key(key) else {
            abilities_unmapped += 1;
            continue;
        };
        abilities_mapped += 1;
        if read_bool(ab_ent, ab_paths.hidden.as_ref()).unwrap_or(false) {
            continue;
        }
        let level = read_u32(ab_ent, ab_paths.level.as_ref())
            .unwrap_or(1)
            .min(u32::from(u8::MAX)) as u8;
        let ab_def = bota_core::ability_def(ab_id);
        let max_level = ab_def.map_or(4, |d| d.max_level).max(level);
        let cooldown_left = read_f32(ab_ent, ab_paths.cooldown.as_ref()).map_or(0, secs_to_ticks);
        let mana_cost = read_i32(ab_ent, ab_paths.mana_cost.as_ref()).unwrap_or(0);
        let range = ab_def.map_or(0, |d| d.range);
        let aim = ab_def.map_or(bota_proto::Aim::Own, |d| d.aim);
        let passive = ab_def.is_some_and(|d| d.passive);
        let on = read_bool(ab_ent, ab_paths.toggle_state.as_ref()).unwrap_or(false)
            || read_bool(ab_ent, ab_paths.autocast_state.as_ref()).unwrap_or(false);
        let charges = read_u32(ab_ent, ab_paths.charges.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;
        let charge_restore_left =
            read_f32(ab_ent, ab_paths.charge_restore.as_ref()).map_or(0, secs_to_ticks);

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
            learnable: Some(false),
            charges,
            charge_restore_left,
        });
    }

    let mut items = Vec::new();
    let mut item_entity_to_slot = Vec::new();
    let mut items_mapped = 0u64;
    let mut items_unmapped = 0u64;
    if read_items {
        items.resize(HERO_ITEM_SLOTS, None);
        let default_owner = owner.unwrap_or(SlotId(0));
        for (slot_idx, path_opt) in item_handle_paths.iter().take(HERO_ITEM_SLOTS).enumerate() {
            let Some(path) = path_opt.as_ref() else {
                continue;
            };
            let Some(handle) = unit_entity.handle_at(path).filter(|h| h.is_valid()) else {
                continue;
            };
            let Some(item_ent) = entities.by_handle(handle) else {
                continue;
            };
            let item_paths = cache.item_paths(entities, item_ent.class_id());
            if let Some(view) = read_item_view(
                item_ent,
                &item_paths,
                entities,
                tables,
                default_owner,
                now_secs,
                player_id_to_slot,
                bottle_rune_since,
            ) {
                item_entity_to_slot.push((item_ent.index(), slot_idx as u8, view.id));
                items[slot_idx] = Some(view);
                items_mapped += 1;
            } else {
                items_unmapped += 1;
            }
        }
    }

    UnitKitSnapshot {
        abilities,
        items,
        ability_entity_to_slot,
        item_entity_to_slot,
        items_mapped,
        items_unmapped,
        abilities_mapped,
        abilities_unmapped,
    }
}

/// Derived hero combat stats aligned with `bota_core` / `bota_server` formulas.
///
/// Source 2 replays network static base armor (`m_flPhysicalArmorValue`), static base magic
/// resistance (`m_flMagicalResistanceValue`), static base move speed (`m_iMoveSpeed`), and omit
/// attack speed, status resistance, and evasion altogether. Computing them from live Source 2
/// attributes, active inventory + neutral items, learned stat talents, consumed Moon Shard, and
/// active effects eliminates train/serve skew against `bota_server`.
pub(crate) struct DerivedHeroStats {
    pub armor: Fixed,
    pub attack_speed: i32,
    pub attack_speed_fraction: u16,
    pub attack_time: u32,
    pub attack_point: u32,
    pub magic_resist: Fixed,
    pub status_resist: Fixed,
    pub evasion: Fixed,
    pub move_speed: Fixed,
    pub vision_radius: Fixed,
    pub true_sight_radius: Fixed,
    pub cast_rates: Option<(i32, i32)>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_hero_derived_stats(
    hero_id: HeroId,
    is_ranged: bool,
    is_illusion: bool,
    is_night: bool,
    attributes: Attributes,
    base_armor_s2: Option<f32>,
    base_mr_pct_s2: Option<f32>,
    base_ms_s2: i32,
    base_vision_s2: i32,
    bat_s2: Option<f32>,
    items: &[Option<ItemView>],
    neutral: Option<NeutralSlotSnapshot>,
    talents: Option<Talents>,
    upgrades: HeroUpgrades,
    mod_flags: UnitModifierFlags,
    effects: &[EffectView],
) -> DerivedHeroStats {
    let hero_def = bota_core::hero_def(hero_id);
    let unit_def = hero_def.map(|d| d.unit);

    // Collect active non-muted inventory slots (0..6) plus neutral artifact & enchantment.
    let mut carried_vec: Vec<CarriedItem> = Vec::with_capacity(INVENTORY_SLOTS + 2);
    let mut has_active_gem = false;
    for item in items.iter().take(INVENTORY_SLOTS).flatten() {
        if item.mute_left > 0 {
            continue;
        }
        if item.id == ItemId::GEM_OF_TRUE_SIGHT && !is_illusion && item.cooldown_left == 0 {
            has_active_gem = true;
        }
        carried_vec.push(CarriedItem {
            id: item.id,
            level: item.level,
            charges: item.charges.unwrap_or(0),
            passive: true,
            mode: item.mode,
        });
    }
    if let Some(n) = neutral {
        carried_vec.push(CarriedItem {
            id: n.artifact,
            level: 1,
            charges: 0,
            passive: true,
            mode: None,
        });
        if n.enchantment != n.artifact {
            carried_vec.push(CarriedItem {
                id: n.enchantment,
                level: n.enchantment_level.max(1),
                charges: 0,
                passive: true,
                mode: None,
            });
        }
    }
    let carried = bota_core::carried_bonus(carried_vec.into_iter(), is_ranged);

    // Sum learned generic stat talents (`special_bonus_*`).
    let mut tal_armor = 0i32;
    let mut tal_as = 0i32;
    let mut tal_ms = 0i32;
    let mut tal_mr_pct = 0i32;
    let mut tal_sr_pct = 0i32;
    let mut tal_evasion_pct = 0i32;
    let mut tal_night_vision = 0i32;
    let mut tal_cdr_pct = 0i32;
    let mut tal_mana_cut_pct = 0i32;
    if let (Some(learned), Some(keys)) = (talents, bota_core::hero_talent_keys(hero_id)) {
        for (idx, &key) in keys.iter().enumerate() {
            if !learned.has(TalentSlot(idx as u8)) {
                continue;
            }
            if let Some(st) = bota_core::stat_talent(key) {
                match st {
                    StatTalent::Armor(v) => tal_armor += v,
                    StatTalent::AttackSpeed(v) => tal_as += v,
                    StatTalent::MovementSpeed(v) => tal_ms += v,
                    StatTalent::MagicResistance(v) => tal_mr_pct += v,
                    StatTalent::StatusResistance(v) => tal_sr_pct += v,
                    StatTalent::Evasion(v) => tal_evasion_pct += v,
                    StatTalent::NightVision(v) => tal_night_vision += v,
                    StatTalent::CooldownReduction(v) => tal_cdr_pct += v,
                    StatTalent::ManaReduction(v) => tal_mana_cut_pct += v,
                    _ => {}
                }
            }
        }
    }

    // Active effect contributions (auras & common combat buffs/debuffs).
    let mut eff_armor = Fixed::ZERO;
    let mut eff_as = 0i32;
    let mut eff_ms_pct = 0i32;
    let mut eff_mr_bp = 0i32;
    let mut eff_sr_bp = 0i32;
    let mut eff_evasion = bota_core::Odds::NEVER;
    let mut eff_cdr_bp = 0i32;
    let mut eff_mana_cut_bp = 0i32;
    let mut uncapped_as = false;

    for e in effects {
        match bota_core::effect_def(e.id).map(|d| d.key) {
            Some("modifier_tower_armor_bonus") => eff_armor += Fixed::from_int(3),
            Some("modifier_item_buckler_effect") => eff_armor += Fixed::from_int(2),
            Some("modifier_item_assault_positive_armor") => {
                eff_armor += Fixed::from_int(5);
                eff_as += 30;
            }
            Some("modifier_item_assault_negative_armor") => eff_armor -= Fixed::from_int(5),
            Some("modifier_item_vladmir_aura") => eff_armor += Fixed::from_int(3),
            Some("modifier_item_pipe_aura") => {
                eff_mr_bp = bota_core::resist_both(eff_mr_bp, 1_000);
            }
            Some(
                "modifier_item_ancient_janggo_active" | "modifier_item_boots_of_bearing_active",
            ) => {
                eff_as += 45;
                eff_ms_pct += 13;
            }
            Some("modifier_item_phase_boots_active") => {
                eff_ms_pct += if is_ranged { 10 } else { 20 }
            }
            Some("modifier_rune_arcane") => {
                eff_cdr_bp =
                    bota_core::diminishing_both(eff_cdr_bp, bota_core::ARCANE_COOLDOWN_CUT_BP);
                eff_mana_cut_bp =
                    bota_core::diminishing_both(eff_mana_cut_bp, bota_core::ARCANE_MANA_CUT_BP);
            }
            Some("modifier_smoke_of_deceit") => eff_ms_pct += 15,
            Some("modifier_item_crimson_guard_extra") => eff_armor += Fixed::from_int(2),
            Some("modifier_item_solar_crest_armor_addition") => eff_armor += Fixed::from_int(7),
            Some("modifier_desolator_buff") => eff_armor -= Fixed::from_int(6),
            Some("modifier_blight_stone_buff") => eff_armor -= Fixed::from_int(2),
            _ => {}
        }
    }
    if mod_flags.phase_active && !effects.iter().any(|e| e.id == EffectId::PHASED) {
        eff_ms_pct += if is_ranged { 10 } else { 20 };
    }
    if mod_flags.windwalk_active {
        eff_ms_pct += 20;
    }
    if mod_flags.mom_berserk {
        eff_as += 110;
        eff_armor -= Fixed::from_int(8);
        eff_ms_pct += 12;
    }
    if mod_flags.overpower {
        eff_as += 400;
        uncapped_as = true;
    }
    if mod_flags.focus_fire {
        eff_as += 400;
        uncapped_as = true;
    }
    if mod_flags.ursa_enrage {
        eff_sr_bp = bota_core::diminishing_both(eff_sr_bp, 5_000);
    }
    if mod_flags.sb_bulldoze {
        eff_sr_bp = bota_core::diminishing_both(eff_sr_bp, 5_000);
        eff_ms_pct += 20;
    }
    if mod_flags.windrun {
        eff_evasion = eff_evasion.or(bota_core::Odds::percent(100));
        eff_ms_pct += 60;
    }
    if mod_flags.pa_blur {
        eff_evasion = eff_evasion.or(bota_core::Odds::percent(50));
    }

    // 1. Armor: base + agility + items + talents + effects.
    let base_armor = base_armor_s2
        .map(f32_to_fixed)
        .unwrap_or_else(|| unit_def.map_or(Fixed::ZERO, |u| Fixed::from_int(u.armor)));
    let armor = base_armor
        + bota_core::agility_armor(attributes)
        + carried.armor
        + Fixed::from_int(tal_armor)
        + eff_armor;

    // 2. Attack Speed & Attack Timings (Q16.16 matching `bota_server`).
    let base_as = unit_def.map_or(rules::BASE_ATTACK_SPEED, |u| u.attack_speed);
    let agi_as = bota_core::agility_attack_speed(attributes);
    let base_and_agi = Fixed::from_int(base_as) + agi_as;
    let base_pct_bonus = if carried.base_attack_speed_pct != 0 {
        Fixed {
            raw: (i64::from(base_and_agi.raw) * i64::from(carried.base_attack_speed_pct) / 100)
                as i32,
        }
    } else {
        Fixed::ZERO
    };
    let moon_as = if upgrades.moon_shard {
        bota_core::MOON_SHARD_CONSUMED_AS
    } else {
        0
    };
    let raw_as = base_and_agi
        + base_pct_bonus
        + Fixed::from_int(carried.attack_speed + moon_as + tal_as + eff_as);
    let max_as_cap = if uncapped_as {
        Fixed::from_int(1_000)
    } else {
        Fixed::from_int(rules::MAX_ATTACK_SPEED)
    };
    let clamped_as = Fixed {
        raw: raw_as
            .raw
            .clamp(Fixed::from_int(rules::MIN_ATTACK_SPEED).raw, max_as_cap.raw),
    };
    let attack_speed = clamped_as.to_int();
    let attack_speed_fraction = (clamped_as.raw & 0xffff) as u16;
    let bat_ms = bat_s2
        .filter(|v| v.is_finite() && *v > 0.05)
        .map(|v| {
            #[allow(
                clippy::float_arithmetic,
                reason = "converting Source 2 base attack time seconds directly to milliseconds"
            )]
            let ms = (f64::from(v) * 1000.0).round() as u32;
            ms
        })
        .filter(|&ms| ms >= 100)
        .unwrap_or_else(|| unit_def.map_or(1_700, |u| u.attack_time));
    let base_pt_ms = unit_def.map_or(350, |u| u.attack_point);
    let attack_time = bota_core::attack_duration(bat_ms, clamped_as);
    let attack_point = bota_core::attack_duration(base_pt_ms, clamped_as).clamp(1, attack_time);

    // 3. Magic Resist: base * INT * carried items * talents * effects.
    let base_mr_bp = base_mr_pct_s2
        .map(|p| f32_to_fixed(p).to_int().saturating_mul(100))
        .unwrap_or_else(|| unit_def.map_or(2_500, |u| u.magic_resist_pct * 100))
        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
    let int_mr_bp = bota_core::intelligence_magic_resist_bp(attributes).clamp(0, rules::NOMINAL_BP);
    let mut mr_bp = bota_core::resist_both(base_mr_bp, int_mr_bp);
    if carried.magic_resist_bp != 0 {
        mr_bp = bota_core::resist_both(
            mr_bp,
            carried
                .magic_resist_bp
                .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP),
        );
    }
    if tal_mr_pct != 0 {
        mr_bp = bota_core::resist_both(
            mr_bp,
            (tal_mr_pct * 100).clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP),
        );
    }
    if eff_mr_bp != 0 {
        mr_bp = bota_core::resist_both(
            mr_bp,
            eff_mr_bp.clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP),
        );
    }
    let magic_resist = Fixed::from_ratio(mr_bp, rules::NOMINAL_BP);

    // 4. Status Resist: diminishing stacking from items + talents + effects.
    let mut sr_bp = carried.status_resist_bp;
    if tal_sr_pct > 0 {
        sr_bp = bota_core::diminishing_both(sr_bp, tal_sr_pct * 100);
    }
    if eff_sr_bp > 0 {
        sr_bp = bota_core::diminishing_both(sr_bp, eff_sr_bp);
    }
    let status_resist = Fixed::from_ratio(sr_bp.clamp(0, rules::NOMINAL_BP), rules::NOMINAL_BP);

    // 5. Evasion: multiplicative stacking via `bota_core::Odds::or`.
    let mut evasion_odds = carried.evasion.or(eff_evasion);
    if tal_evasion_pct > 0 {
        evasion_odds =
            evasion_odds.or(bota_core::Odds::percent(tal_evasion_pct.clamp(0, 100) as u8));
    }
    let evasion = evasion_odds.fraction();

    // 6. Move Speed: base + boots + lace + flat + talent, scaled by % bonuses, clamped.
    let ms_flat = base_ms_s2
        .max(unit_def.map_or(280, |u| u.move_speed))
        .saturating_add(carried.move_speed)
        .saturating_add(carried.lace_speed)
        .saturating_add(carried.flat_move_speed)
        .saturating_add(tal_ms);
    let total_ms_pct = carried.move_speed_pct.saturating_add(eff_ms_pct);
    let scaled_ms = (i64::from(ms_flat) * i64::from(100 + total_ms_pct) / 100) as i32;
    let final_ms = if mod_flags.haste_rune {
        scaled_ms.max(rules::MAX_MOVE_SPEED)
    } else {
        scaled_ms.clamp(rules::MIN_MOVE_SPEED, rules::MAX_MOVE_SPEED)
    };
    let move_speed = Fixed::from_int(final_ms);

    // 7. Vision & True Sight Radius.
    let night_bonus = if is_night {
        carried.night_vision
            + tal_night_vision
            + if upgrades.moon_shard {
                bota_core::MOON_SHARD_CONSUMED_NIGHT_VISION
            } else {
                0
            }
    } else {
        0
    };
    let mut vision_int = base_vision_s2.saturating_add(night_bonus).max(0);
    if carried.vision_reduce_pct != 0 {
        let keep = (100 - carried.vision_reduce_pct).clamp(0, 100);
        vision_int = (i64::from(vision_int) * i64::from(keep) / 100) as i32;
    }
    if mod_flags.ravens_veil_blind || effects.iter().any(|e| e.id == EffectId::RAVENS_VEIL_BLIND) {
        // Matches `bota_server/src/game/systems/kez.rs::RAVENS_VEIL_VISION_PCT` (50%).
        vision_int = (i64::from(vision_int) * 50 / 100) as i32;
    }
    if mod_flags.nightmare_blind || effects.iter().any(|e| e.id == EffectId::BANE_NIGHTMARE) {
        vision_int = vision_int.min(200);
    }
    if mod_flags.reflection_illusion {
        vision_int = 0;
    }
    let vision_radius = Fixed::from_int(vision_int.max(0));
    let true_sight_radius = Fixed::from_int(if has_active_gem { 900 } else { 0 });

    // 8. Cast Rates `(cooldown_rate_bp, mana_cost_rate_bp)` when non-nominal.
    let mut cd_cut_bp = carried.cooldown_cut_bp;
    if tal_cdr_pct > 0 {
        cd_cut_bp = bota_core::diminishing_both(cd_cut_bp, tal_cdr_pct * 100);
    }
    if eff_cdr_bp > 0 {
        cd_cut_bp = bota_core::diminishing_both(cd_cut_bp, eff_cdr_bp);
    }
    let mut mana_cut_bp = carried.mana_cost_cut_bp;
    if tal_mana_cut_pct > 0 {
        mana_cut_bp = bota_core::diminishing_both(mana_cut_bp, tal_mana_cut_pct * 100);
    }
    if eff_mana_cut_bp > 0 {
        mana_cut_bp = bota_core::diminishing_both(mana_cut_bp, eff_mana_cut_bp);
    }
    let cd_rate_bp = rules::NOMINAL_BP
        .saturating_sub(cd_cut_bp)
        .clamp(2_500, 40_000);
    let mana_rate_bp = rules::NOMINAL_BP
        .saturating_sub(mana_cut_bp)
        .clamp(2_500, 40_000);
    let cast_rates = (cd_rate_bp != rules::NOMINAL_BP || mana_rate_bp != rules::NOMINAL_BP)
        .then_some((cd_rate_bp, mana_rate_bp));

    DerivedHeroStats {
        armor,
        attack_speed,
        attack_speed_fraction,
        attack_time,
        attack_point,
        magic_resist,
        status_resist,
        evasion,
        move_speed,
        vision_radius,
        true_sight_radius,
        cast_rates,
    }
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

/// Lays out a hero's projected HUD ability bar and builds the `(entity_index, hud_slot)` order map.
fn layout_hero_abilities(
    hero_id: HeroId,
    expected_order: &[AbilityId],
    raw_visible: Vec<(u32, bool, AbilityView)>,
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
    rhapsody_active: bool,
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    if hero_id == HeroId::KEZ {
        let sub_pairs: Vec<(u32, AbilityId)> = hidden_sub_entities
            .iter()
            .map(|&(ent, _, _, parent)| (ent, parent))
            .collect();
        return layout_kez_hud(&raw_visible, &sub_pairs);
    }
    if hero_id == HeroId::INVOKER {
        return layout_invoker_hud(&raw_visible, hidden_sub_entities);
    }
    // Align visible abilities strictly to `bota_core::hero_def(hero_id).abilities` order first
    // so slot indices match `bota_server` across all 127 heroes (putting Q/W/E/R, innates, and
    // Shard/Scepter slots in canonical order and appending stolen/invoked/morphed extras after).
    let mut used = vec![false; raw_visible.len()];
    let mut ordered: Vec<(u32, bool, AbilityView)> = Vec::with_capacity(raw_visible.len());

    for &exp_id in expected_order {
        if let Some(pos) = raw_visible
            .iter()
            .enumerate()
            .position(|(i, (_, _, ab))| !used[i] && ab.id == exp_id)
        {
            used[pos] = true;
            ordered.push(raw_visible[pos]);
        }
    }
    for (i, entry) in raw_visible.into_iter().enumerate() {
        if !used[i] {
            ordered.push(entry);
        }
    }

    // When a hero has more than `MAX_ABILITY_SLOTS` (8) abilities (e.g. Rubick stolen spells),
    // trim Source 2 `m_bHidden` inactive/ungranted slots first, then passive innates, before ever
    // dropping an actively shown ability!
    while ordered.len() > MAX_ABILITY_SLOTS {
        if let Some(pos) = ordered.iter().rposition(|&(_, s2_hidden, _)| s2_hidden) {
            ordered.remove(pos);
        } else if let Some(pos) = ordered
            .iter()
            .rposition(|&(_, _, ab)| bota_core::is_hero_innate(ab.id) && ab.passive)
        {
            ordered.remove(pos);
        } else {
            ordered.pop();
        }
    }

    let mut out_abilities = Vec::with_capacity(ordered.len());
    let mut out_entity_to_slot = Vec::with_capacity(ordered.len() + hidden_sub_entities.len());
    for (ent_idx, _, view) in ordered {
        let slot_idx = out_abilities.len() as u8;
        out_entity_to_slot.push((ent_idx, slot_idx));
        out_abilities.push(view);
    }
    // Bind hidden cancel/contextual sub-ability entities to their parent ability slot AND swap
    // the slot's `AbilityView` when the sub-ability is active on HUD (Largo Amphibian Rhapsody
    // songs, Return Chakram, Illuminate End, Song Cancel, etc.), preserving parent `learnable`
    // to match `bota_server/src/game/project.rs::contextual_ability`.
    for &(sub_ent, sub_s2_hidden, sub_view, parent_id) in hidden_sub_entities {
        if let Some(parent_slot) = out_abilities.iter().position(|a| a.id == parent_id) {
            out_entity_to_slot.push((sub_ent, parent_slot as u8));
            let is_largo_song = matches!(
                sub_view.id,
                AbilityId::LARGO_SONG_FIGHT_SONG
                    | AbilityId::LARGO_SONG_DOUBLE_TIME
                    | AbilityId::LARGO_SONG_GOOD_VIBRATIONS
            );
            let active_swap = if is_largo_song {
                rhapsody_active || (!sub_s2_hidden && sub_view.level > 0)
            } else {
                !sub_s2_hidden && sub_view.level > 0
            };
            if active_swap {
                let parent_learnable = out_abilities[parent_slot].learnable;
                out_abilities[parent_slot] = AbilityView {
                    learnable: parent_learnable,
                    level: sub_view.level.max(1),
                    ..sub_view
                };
            }
        }
    }
    (out_abilities, out_entity_to_slot)
}

const fn empty_ability_view() -> AbilityView {
    AbilityView {
        id: AbilityId::EMPTY,
        level: 0,
        max_level: 0,
        cooldown_left: 0,
        mana_cost: 0,
        range: 0,
        aim: bota_proto::Aim::Own,
        passive: true,
        on: false,
        can_level: false,
        learnable: None,
        charges: 0,
        charge_restore_left: 0,
    }
}

/// Projects Invoker's HUD (`[QUAS, WEX, EXORT, invoked_0/EMPTY, invoked_1/EMPTY, INVOKE]`)
/// matching `bota_server/src/game/systems/invoker.rs` (`INVOKED_HUD = [3, 4]`, `INVOKE_HUD = 5`).
fn layout_invoker_hud(
    raw_visible: &[(u32, bool, AbilityView)],
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    use bota_core::heroes::invoker::{INVOKED_SPELLS, ORBS};

    let mut hud_slots: [Option<AbilityView>; 6] = [None; 6];
    let mut ability_entity_to_slot = Vec::with_capacity(12);
    let mut used = vec![false; raw_visible.len()];

    // Slots 0, 1, 2: Quas, Wex, Exort.
    for (slot_idx, &orb_id) in ORBS.iter().enumerate() {
        if let Some(pos) = raw_visible
            .iter()
            .enumerate()
            .position(|(i, &(_, _, ab))| !used[i] && ab.id == orb_id)
        {
            used[pos] = true;
            let (ent_idx, _, view) = raw_visible[pos];
            hud_slots[slot_idx] = Some(view);
            ability_entity_to_slot.push((ent_idx, slot_idx as u8));
        }
    }

    // Slots 3, 4: up to 2 actively invoked spells (`!s2_hidden`), preserving Source 2 HUD order.
    let mut invoked_slot = 3usize;
    for (i, &(ent_idx, s2_hidden, view)) in raw_visible.iter().enumerate() {
        if used[i] || s2_hidden || !INVOKED_SPELLS.contains(&view.id) {
            continue;
        }
        if invoked_slot <= 4 {
            used[i] = true;
            hud_slots[invoked_slot] = Some(view);
            ability_entity_to_slot.push((ent_idx, invoked_slot as u8));
            invoked_slot += 1;
        }
    }

    // Slot 5: Invoke.
    if let Some(pos) = raw_visible
        .iter()
        .enumerate()
        .position(|(i, &(_, _, ab))| !used[i] && ab.id == AbilityId::INVOKE)
    {
        used[pos] = true;
        let (ent_idx, _, view) = raw_visible[pos];
        hud_slots[5] = Some(view);
        ability_entity_to_slot.push((ent_idx, 5));
    }

    let mut abilities: Vec<AbilityView> = hud_slots
        .into_iter()
        .map(|s| s.unwrap_or_else(empty_ability_view))
        .collect();

    // Append any non-invoked active extras (slots 6..8, e.g. active innates or drafted spells).
    for (i, &(ent_idx, s2_hidden, view)) in raw_visible.iter().enumerate() {
        if used[i] || s2_hidden || INVOKED_SPELLS.contains(&view.id) {
            continue;
        }
        if abilities.len() < MAX_ABILITY_SLOTS {
            let slot_idx = abilities.len() as u8;
            abilities.push(view);
            ability_entity_to_slot.push((ent_idx, slot_idx));
        }
    }

    for &(sub_ent, _, _, parent_id) in hidden_sub_entities {
        if let Some(parent_slot) = abilities.iter().position(|a| a.id == parent_id) {
            ability_entity_to_slot.push((sub_ent, parent_slot as u8));
        }
    }
    (abilities, ability_entity_to_slot)
}

/// Projects Kez's 6-slot discipline HUD (`[Q, W, E, SWITCH_DISCIPLINE, EMPTY, R]`) matching
/// `bota_server`, including replacing slot 2 (`SHODO_SAI`) with `SHODO_SAI_PARRY_CANCEL` while
/// Shodo Sai Parry is active.
fn layout_kez_hud(
    raw_visible: &[(u32, bool, AbilityView)],
    hidden_sub_entities: &[(u32, AbilityId)],
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    use bota_core::heroes::kez::{DISCIPLINE_HUD, KATANA, SAI, SWITCH_HUD};

    let sai_active = raw_visible.iter().any(|&(_, s2_hidden, ab)| {
        !s2_hidden && (SAI.contains(&ab.id) || ab.id == AbilityId::SHODO_SAI_PARRY_CANCEL)
    });
    let active_set = if sai_active { SAI } else { KATANA };
    let other_set = if sai_active { KATANA } else { SAI };
    let mut hud_slots: [Option<AbilityView>; 6] = [None; 6];
    let mut ability_entity_to_slot = Vec::with_capacity(10);

    for (i, &hud_pos) in DISCIPLINE_HUD.iter().enumerate() {
        let active_id = active_set[i];
        let other_id = other_set[i];
        if let Some(&(ent_idx, _, view)) =
            raw_visible.iter().find(|&&(_, _, ab)| ab.id == active_id)
        {
            hud_slots[usize::from(hud_pos)] = Some(view);
            ability_entity_to_slot.push((ent_idx, hud_pos));
        }
        if let Some(&(ent_idx, _, _)) = raw_visible.iter().find(|&&(_, _, ab)| ab.id == other_id) {
            ability_entity_to_slot.push((ent_idx, hud_pos));
        }
    }
    if let Some(&(ent_idx, _, view)) = raw_visible
        .iter()
        .find(|&&(_, _, ab)| ab.id == AbilityId::SWITCH_DISCIPLINE)
    {
        hud_slots[usize::from(SWITCH_HUD)] = Some(view);
        ability_entity_to_slot.push((ent_idx, SWITCH_HUD));
    }
    if let Some(&(ent_idx, s2_hidden, view)) = raw_visible
        .iter()
        .find(|&&(_, _, ab)| ab.id == AbilityId::SHODO_SAI_PARRY_CANCEL)
    {
        let parry_slot = DISCIPLINE_HUD[2];
        if sai_active && (!s2_hidden || hud_slots[usize::from(parry_slot)].is_none()) {
            hud_slots[usize::from(parry_slot)] = Some(view);
        }
        ability_entity_to_slot.push((ent_idx, parry_slot));
    }

    let empty_view = AbilityView {
        id: AbilityId::EMPTY,
        level: 0,
        max_level: 0,
        cooldown_left: 0,
        mana_cost: 0,
        range: 0,
        aim: bota_proto::Aim::Own,
        passive: true,
        on: false,
        can_level: false,
        learnable: None,
        charges: 0,
        charge_restore_left: 0,
    };
    let abilities: Vec<AbilityView> = hud_slots
        .into_iter()
        .map(|s| s.unwrap_or(empty_view))
        .collect();
    for &(sub_ent, parent_id) in hidden_sub_entities {
        if let Some(parent_slot) = abilities.iter().position(|a| {
            a.id == parent_id || bota_core::learn_group(a.id) == bota_core::learn_group(parent_id)
        }) {
            ability_entity_to_slot.push((sub_ent, parent_slot as u8));
        }
    }
    (abilities, ability_entity_to_slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_ability(id: AbilityId) -> AbilityView {
        AbilityView {
            id,
            level: 1,
            max_level: 4,
            cooldown_left: 0,
            mana_cost: 0,
            range: 0,
            aim: bota_proto::Aim::Own,
            passive: false,
            on: false,
            can_level: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
        }
    }

    #[test]
    fn kez_hud_projects_shodo_sai_parry_cancel_in_slot_2_during_active_parry() {
        // Active Shodo Sai Parry in Source 2 hides `SHODO_SAI` and unhides `SHODO_SAI_PARRY_CANCEL`.
        let raw_parry = vec![
            (10, true, stub_ability(AbilityId::ECHO_SLASH)),
            (11, true, stub_ability(AbilityId::GRAPPLING_CLAW)),
            (12, true, stub_ability(AbilityId::KAZURAI_KATANA)),
            (13, false, stub_ability(AbilityId::SWITCH_DISCIPLINE)),
            (14, true, stub_ability(AbilityId::RAPTOR_DANCE)),
            (15, false, stub_ability(AbilityId::FALCON_RUSH)),
            (16, false, stub_ability(AbilityId::TALON_TOSS)),
            (17, false, stub_ability(AbilityId::SHODO_SAI_PARRY_CANCEL)),
            (18, false, stub_ability(AbilityId::RAVENS_VEIL)),
        ];
        let (hud, map) = layout_kez_hud(&raw_parry, &[]);
        let ids: Vec<AbilityId> = hud.iter().map(|a| a.id).collect();
        assert_eq!(
            ids,
            vec![
                AbilityId::FALCON_RUSH,
                AbilityId::TALON_TOSS,
                AbilityId::SHODO_SAI_PARRY_CANCEL,
                AbilityId::SWITCH_DISCIPLINE,
                AbilityId::EMPTY,
                AbilityId::RAVENS_VEIL,
            ]
        );
        assert!(
            map.contains(&(17, 2)),
            "SHODO_SAI_PARRY_CANCEL entity must bind to HUD slot 2"
        );
        assert!(
            map.contains(&(12, 2)),
            "Katana counterpart must remain bound to HUD slot 2"
        );

        // Once parry ends, `SHODO_SAI` returns to slot 2 and `SHODO_SAI_PARRY_CANCEL` is hidden.
        let raw_sai = vec![
            (10, true, stub_ability(AbilityId::ECHO_SLASH)),
            (11, true, stub_ability(AbilityId::GRAPPLING_CLAW)),
            (12, true, stub_ability(AbilityId::KAZURAI_KATANA)),
            (13, false, stub_ability(AbilityId::SWITCH_DISCIPLINE)),
            (14, true, stub_ability(AbilityId::RAPTOR_DANCE)),
            (15, false, stub_ability(AbilityId::FALCON_RUSH)),
            (16, false, stub_ability(AbilityId::TALON_TOSS)),
            (19, false, stub_ability(AbilityId::SHODO_SAI)),
            (18, false, stub_ability(AbilityId::RAVENS_VEIL)),
        ];
        let (hud_after, map_after) = layout_kez_hud(&raw_sai, &[(17, AbilityId::SHODO_SAI)]);
        let ids_after: Vec<AbilityId> = hud_after.iter().map(|a| a.id).collect();
        assert_eq!(
            ids_after,
            vec![
                AbilityId::FALCON_RUSH,
                AbilityId::TALON_TOSS,
                AbilityId::SHODO_SAI,
                AbilityId::SWITCH_DISCIPLINE,
                AbilityId::EMPTY,
                AbilityId::RAVENS_VEIL,
            ]
        );
        assert!(map_after.contains(&(19, 2)));
        assert!(map_after.contains(&(17, 2)));
    }

    #[test]
    fn invoker_hud_places_invoked_spells_in_slots_3_4_and_invoke_in_slot_5() {
        let expected = bota_core::hero_def(HeroId::INVOKER).unwrap().abilities;
        // 0 invoked spells: [QUAS, WEX, EXORT, EMPTY, EMPTY, INVOKE].
        let raw_none = vec![
            (10, false, stub_ability(AbilityId::QUAS)),
            (11, false, stub_ability(AbilityId::WEX)),
            (12, false, stub_ability(AbilityId::EXORT)),
            (15, false, stub_ability(AbilityId::INVOKE)),
        ];
        let (hud0, map0) = layout_hero_abilities(HeroId::INVOKER, expected, raw_none, &[], false);
        assert_eq!(
            hud0.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![
                AbilityId::QUAS,
                AbilityId::WEX,
                AbilityId::EXORT,
                AbilityId::EMPTY,
                AbilityId::EMPTY,
                AbilityId::INVOKE,
            ]
        );
        assert!(map0.contains(&(15, 5)), "INVOKE must bind to HUD slot 5");

        // 2 invoked spells in Source 2 order (SUN_STRIKE in slot 3, TORNADO in slot 4).
        let raw_two = vec![
            (10, false, stub_ability(AbilityId::QUAS)),
            (11, false, stub_ability(AbilityId::WEX)),
            (12, false, stub_ability(AbilityId::EXORT)),
            (21, false, stub_ability(AbilityId::SUN_STRIKE)),
            (22, false, stub_ability(AbilityId::TORNADO)),
            (15, false, stub_ability(AbilityId::INVOKE)),
            (23, true, stub_ability(AbilityId::COLD_SNAP)),
        ];
        let (hud2, map2) = layout_hero_abilities(HeroId::INVOKER, expected, raw_two, &[], false);
        assert_eq!(
            hud2.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![
                AbilityId::QUAS,
                AbilityId::WEX,
                AbilityId::EXORT,
                AbilityId::SUN_STRIKE,
                AbilityId::TORNADO,
                AbilityId::INVOKE,
            ]
        );
        assert!(map2.contains(&(21, 3)));
        assert!(map2.contains(&(22, 4)));
        assert!(map2.contains(&(15, 5)));
    }

    #[test]
    fn largo_rhapsody_and_contextual_subs_replace_parent_slot_view() {
        let largo_expected = bota_core::hero_def(HeroId::LARGO).unwrap().abilities;
        let mut catchy = stub_ability(AbilityId::CATCHY_LICK);
        catchy.aim = bota_proto::Aim::Unit;
        catchy.learnable = Some(true);
        let mut frog = stub_ability(AbilityId::FROGSTOMP);
        frog.aim = bota_proto::Aim::Point;
        let mut croak = stub_ability(AbilityId::CROAK_OF_GENIUS);
        croak.aim = bota_proto::Aim::Unit;
        let rhapsody = stub_ability(AbilityId::AMPHIBIAN_RHAPSODY);
        let raw_largo = vec![
            (10, false, catchy),
            (11, false, frog),
            (12, false, croak),
            (13, false, rhapsody),
        ];
        let mut s1 = stub_ability(AbilityId::LARGO_SONG_FIGHT_SONG);
        s1.aim = bota_proto::Aim::Own;
        let mut s2 = stub_ability(AbilityId::LARGO_SONG_DOUBLE_TIME);
        s2.aim = bota_proto::Aim::Own;
        let mut s3 = stub_ability(AbilityId::LARGO_SONG_GOOD_VIBRATIONS);
        s3.aim = bota_proto::Aim::Own;
        let subs = vec![
            (20, false, s1, AbilityId::CATCHY_LICK),
            (21, false, s2, AbilityId::FROGSTOMP),
            (22, false, s3, AbilityId::CROAK_OF_GENIUS),
        ];
        let (hud, map) =
            layout_hero_abilities(HeroId::LARGO, largo_expected, raw_largo, &subs, true);
        assert_eq!(hud[0].id, AbilityId::LARGO_SONG_FIGHT_SONG);
        assert_eq!(hud[0].aim, bota_proto::Aim::Own);
        assert_eq!(
            hud[0].learnable,
            Some(true),
            "parent learnable must be preserved during contextual swap"
        );
        assert_eq!(hud[1].id, AbilityId::LARGO_SONG_DOUBLE_TIME);
        assert_eq!(hud[2].id, AbilityId::LARGO_SONG_GOOD_VIBRATIONS);
        assert!(map.contains(&(20, 0)));
        assert!(map.contains(&(21, 1)));
        assert!(map.contains(&(22, 2)));

        // Active RETURN_CHAKRAM (!s2_hidden && level > 0) swaps into CHAKRAM's slot.
        let timber_expected = bota_core::hero_def(HeroId::SHREDDER).unwrap().abilities;
        let mut chakram = stub_ability(AbilityId::CHAKRAM);
        chakram.aim = bota_proto::Aim::Point;
        let mut ret = stub_ability(AbilityId::RETURN_CHAKRAM);
        ret.aim = bota_proto::Aim::Own;
        let (thud, _) = layout_hero_abilities(
            HeroId::SHREDDER,
            timber_expected,
            vec![(30, false, chakram)],
            &[(31, false, ret, AbilityId::CHAKRAM)],
            false,
        );
        assert_eq!(thud[0].id, AbilityId::RETURN_CHAKRAM);
        assert_eq!(thud[0].aim, bota_proto::Aim::Own);
    }

    #[test]
    fn talent_may_learn_is_empty_when_ability_points_is_zero() {
        let (may_learn_zero, may_attr_zero) =
            compute_talent_eligibility(HeroId::PUDGE, Talents::default(), 0, 15, 0, true);
        assert_eq!(
            may_learn_zero,
            Talents::default(),
            "TalentView::may_learn must be empty when ability_points == 0"
        );
        assert!(!may_attr_zero);

        let (may_learn_one, _) =
            compute_talent_eligibility(HeroId::PUDGE, Talents::default(), 0, 15, 1, true);
        assert!(
            may_learn_one.has(TalentSlot(0)) && may_learn_one.has(TalentSlot(1)),
            "tier-1 talents must be learnable at level 15 with 1 unspent ability point"
        );
    }

    #[test]
    fn winter_wyvern_edda_fifth_rank_is_learnable_at_hero_level_7() {
        // With Eldwurm's Edda granting +1 free rank (max_level == 5), a hero at level 7 with
        // current rank 4 has spent 3 skill points and can learn the 5th rank (`level_floor(3) == 7`).
        assert!(
            compute_ability_learnable(AbilityId::SPLINTER_BLAST, 4, 5, 7, 1, true),
            "Edda-enhanced 5th rank must be learnable at hero level 7"
        );
        assert!(
            !compute_ability_learnable(AbilityId::SPLINTER_BLAST, 4, 5, 6, 1, true),
            "Edda-enhanced 5th rank must wait until hero level 7"
        );
    }

    #[test]
    fn bat_ms_preserves_exact_milliseconds_without_30hz_quantization() {
        let derived = compute_hero_derived_stats(
            HeroId::ANTIMAGE,
            false,
            false,
            false,
            Attributes::ZERO,
            Some(0.0),
            Some(25.0),
            310,
            1800,
            Some(1.45),
            &[],
            None,
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[],
        );
        assert_eq!(
            derived.attack_time, 1450,
            "1.45s BAT at 100 AS must yield 1450ms, not 30Hz-quantized 1466ms"
        );
    }

    #[test]
    fn vision_radius_applies_carried_reduction_and_blind_effects() {
        let blind_effect = EffectView {
            id: EffectId::RAVENS_VEIL_BLIND,
            ticks_left: Some(90),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(90),
        };
        let blinded = compute_hero_derived_stats(
            HeroId::PUDGE,
            false,
            false,
            false,
            Attributes::ZERO,
            None,
            None,
            280,
            1800,
            None,
            &[],
            None,
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[blind_effect],
        );
        assert_eq!(
            blinded.vision_radius,
            Fixed::from_int(900),
            "Raven's Veil blind must halve vision radius (1800 -> 900)"
        );

        let manic_id = catalogue()
            .item_by_key("item_enhancement_manic")
            .expect("item_enhancement_manic");
        let manic = compute_hero_derived_stats(
            HeroId::PUDGE,
            false,
            false,
            false,
            Attributes::ZERO,
            None,
            None,
            280,
            1800,
            None,
            &[],
            Some(NeutralSlotSnapshot {
                artifact: manic_id,
                enchantment: manic_id,
                enchantment_level: 1,
                tier: 5,
                cooldown_left: 0,
                mana_cost: 0,
                active: false,
            }),
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[],
        );
        assert!(
            manic.vision_radius < Fixed::from_int(1800),
            "carried vision_reduce_pct (Manic) must reduce vision radius, got {:?}",
            manic.vision_radius
        );
    }
}
