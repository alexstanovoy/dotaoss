//! Hero, courier, Spirit Bear, and controllable summon abilities, talents, items,
//! backpack/stash/TP/neutral slots, cast/channel state, and derived combat stats from Source 2
//! entity tables.

use dotadem::{Entities, Entity, FieldPath, Handle, StringTables};
use dotaoss_core::heroes::kez::data::KEZ_SWITCH_WEAPONS_V as KEZ_WEAPONS;
use dotaoss_core::{
    BreakPolicy, Buff, CarriedItem, DisassembleRule, ImmunityPolicy, Lv, MagicResist, ModFlags,
    ModifierKind, MoveFold, MoveRule, NeutralAbility, Odds, StackPolicy, Stat, StatDelta,
    StatTalent, UnitDef, percent_to_bp, rules,
};
#[cfg(test)]
use dotaoss_proto::EffectView;
use dotaoss_proto::limits::{
    BACKPACK_SLOTS, COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS, INVENTORY_SLOTS, MAX_ABILITY_SLOTS,
    MAX_HIDDEN_ABILITIES, STASH_SLOTS,
};
use dotaoss_proto::{
    AbilityId, AbilityView, Attribute, Attributes, BackpackView, CastView, ChannelView,
    Disassembly, DispenserView, EffectId, Fixed, HeroId, HeroUpgrades, ItemId, ItemSlot, ItemView,
    RuneKind, SlotId, StoredRune, TalentSlot, TalentView, Talents, Ticks, UnitKind,
};
use dotaoss_proto::{NeutralEnchantmentView, NeutralEquipmentView};
use rustc_hash::FxHashMap;

use crate::ability_bar::{self, Held};
use crate::attack_damage::DamageChange;
use crate::catalogue::catalogue;
use crate::fields::{
    aegis_expires_in, bottle_rune_ticks_left, deadline_to_ticks_left, disassembly_window_left,
    entity_name, entity_name_in, f32_to_fixed, paths, read_bool, read_f32, read_i32,
    read_player_id, read_u32, secs_to_ticks, ticks_since,
};
use crate::modifiers::{UnitModifierFlags, is_borne_by_its_giver};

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
    pub purchased_while_dead: Option<FieldPath>,
    pub sellable: Option<FieldPath>,
    pub force_unsellable: Option<FieldPath>,
    pub enable_time: Option<FieldPath>,
    pub mute_duration: Option<FieldPath>,
    pub player_owner: Option<FieldPath>,
    pub initial_charges: Option<FieldPath>,
    pub valueless_charges: Option<FieldPath>,
    pub purchased_price: Option<FieldPath>,
    pub in_phase: Option<FieldPath>,
    pub cast_start: Option<FieldPath>,
    pub channel_start: Option<FieldPath>,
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
            purchased_while_dead,
            sellable,
            force_unsellable,
            enable_time,
            mute_duration,
            player_owner,
            initial_charges,
            valueless_charges,
            purchased_price,
            in_phase,
            cast_start,
            channel_start,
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
                "m_bPurchasedWhileDead",
                "m_bSellable",
                "m_bForceUnsellable",
                "m_flEnableTime",
                "m_flAbilityMuteDuration",
                "m_iPlayerOwnerID",
                "m_iInitialCharges",
                "m_iValuelessCharges",
                "m_nPurchasedPrice",
                "m_bInAbilityPhase",
                "m_flCastStartTime",
                "m_flChannelStartTime",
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
            purchased_while_dead,
            sellable,
            force_unsellable,
            enable_time,
            mute_duration,
            player_owner,
            initial_charges,
            valueless_charges,
            purchased_price,
            in_phase,
            cast_start,
            channel_start,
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
    pub stolen: Option<FieldPath>,
    pub replicated: Option<FieldPath>,
    pub max_level_override: Option<FieldPath>,
    pub in_phase: Option<FieldPath>,
    pub cast_start: Option<FieldPath>,
    pub override_cast_point: Option<FieldPath>,
    pub channel_start: Option<FieldPath>,
    pub activated: Option<FieldPath>,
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
            stolen,
            replicated,
            max_level_override,
            in_phase,
            cast_start,
            override_cast_point,
            channel_start,
            activated,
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
                "m_bStolen",
                "m_bReplicated",
                "m_nMaxLevelOverride",
                "m_bInAbilityPhase",
                "m_flCastStartTime",
                "m_flOverrideCastPoint",
                "m_flChannelStartTime",
                "m_bActivated",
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
            stolen,
            replicated,
            max_level_override,
            in_phase,
            cast_start,
            override_cast_point,
            channel_start,
            activated,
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
    pub(crate) fn item_paths(&mut self, entities: &Entities, class_id: u32) -> &ItemPaths {
        self.items
            .entry(class_id)
            .or_insert_with(|| ItemPaths::resolve(entities, class_id))
    }

    pub(crate) fn ability_paths(&mut self, entities: &Entities, class_id: u32) -> &AbilityPaths {
        self.abilities
            .entry(class_id)
            .or_insert_with(|| AbilityPaths::resolve(entities, class_id))
    }
}

/// Everything extracted from a hero's ability and item slots on one tick.
pub(crate) struct HeroKitSnapshot {
    pub abilities: Vec<AbilityView>,
    pub hidden_abilities: Vec<AbilityView>,
    pub items: Vec<Option<ItemView>>,
    pub stash: Vec<Option<ItemView>>,
    pub town_portal: Option<ItemView>,
    pub sellable_slots: u32,
    pub neutral: Option<NeutralEquipmentView>,
    pub talents: TalentView,
    pub backpack: Option<BackpackView>,
    pub active_cast: Option<CastInProgress>,
    pub active_channel: Option<ChannelView>,
    pub active_item: Option<ItemSlot>,
    pub active_item_channel_elapsed: Option<u32>,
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
    pub hidden_abilities: Vec<AbilityView>,
    pub items: Vec<Option<ItemView>>,
    pub town_portal: Option<ItemView>,
    pub neutral: Option<NeutralEquipmentView>,
    pub ability_entity_to_slot: Vec<(u32, u8)>,
    pub item_entity_to_slot: Vec<(u32, u8, ItemId)>,
    pub active_cast: Option<CastInProgress>,
    pub active_channel: Option<ChannelView>,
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
    resolve_item_id_in(entity, paths, entities, tables.by_name("EntityNames"))
}

fn resolve_item_id_in(
    entity: &Entity,
    paths: &ItemPaths,
    entities: &Entities,
    entity_names: Option<&dotadem::string_tables::Table>,
) -> Option<ItemId> {
    let cat = catalogue();
    if let Some(name) = entity_name_in(entity, paths.name_idx.as_ref(), entity_names)
        && let Some(id) = cat.item_by_key(name)
    {
        return Some(id);
    }
    let class_name = entities.classes().get(entity.class_id())?.name();
    cat.item_by_name(class_name)
}

fn neutral_artifact_in(
    view: ItemView,
    entity: &Entity,
    paths: &ItemPaths,
    entity_names: Option<&dotadem::string_tables::Table>,
) -> NeutralEquipmentView {
    let key = entity_name_in(entity, paths.name_idx.as_ref(), entity_names);
    NeutralEquipmentView {
        artifact: view.id,
        enchantment: None,
        cooldown_left: view.cooldown_left,
        mana_cost: Some(view.mana_cost),
        active: key != Some("item_divine_regalia_broken"),
    }
}

/// Resolves an ability entity's internal key from `EntityNames`.
pub(crate) fn resolve_ability_key<'a>(
    entity: &Entity,
    paths: &AbilityPaths,
    tables: &'a StringTables,
) -> Option<&'a str> {
    entity_name(entity, paths.name_idx.as_ref(), tables)
}

#[inline]
fn resolve_ability_key_in<'a>(
    entity: &Entity,
    paths: &AbilityPaths,
    entity_names: Option<&'a dotadem::string_tables::Table>,
) -> Option<&'a str> {
    entity_name_in(entity, paths.name_idx.as_ref(), entity_names)
}

/// What the entity of an item or an ability alone does not tell.
#[derive(Default)]
pub(crate) struct KitHistory {
    /// The rune each Bottle, by its entity's index, was seen to hold and since when.
    pub(crate) runes_bottled: FxHashMap<u32, (RuneKind, f32)>,
    /// When the pregame began.
    pub(crate) pregame_since: f32,
    /// When a hero was first seen with each Aegis: Roshan holds it from his spawn, and its time
    /// starts with who takes it.
    aegis_taken: FxHashMap<Handle, f32>,
    /// Whether the abilities of a hero were drafted rather than its own.
    pub(crate) drafted: bool,
    countdowns: FxHashMap<(Handle, Counted), Countdown>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Counted {
    Cooldown,
    ChargeRestore,
}

/// A countdown as its entity told it: Dota takes a tenth of a second off every third tick, and a
/// replay shows every other tick, so the time told stands behind by up to two.
#[derive(Clone, Copy)]
struct Countdown {
    /// The ticks last told, and the tick that first told them.
    told: u32,
    since: u32,
    ends: u32,
}

/// How far behind the time told may stand.
const COUNTDOWN_LAG: u32 = 2;

/// Countdowns remembered before those that have stopped are forgotten.
const MAX_COUNTDOWNS: usize = 4_096;

impl KitHistory {
    fn aegis_taken_at(&mut self, aegis: Handle, now_secs: f32) -> f32 {
        *self.aegis_taken.entry(aegis).or_insert(now_secs)
    }

    /// The ticks a countdown of `entity` has left at `now`, of the seconds its entity tells.
    fn ticks_left(
        &mut self,
        entity: &Entity,
        counted: Counted,
        seconds: Option<&FieldPath>,
        now_secs: f32,
    ) -> u32 {
        let told = read_f32(entity, seconds).map_or(0, secs_to_ticks);
        self.run_down((entity.handle(), counted), told, secs_to_ticks(now_secs))
    }

    fn run_down(&mut self, key: (Handle, Counted), told: u32, now: u32) -> u32 {
        if told == 0 {
            self.countdowns.remove(&key);
            return 0;
        }
        if self.countdowns.len() >= MAX_COUNTDOWNS {
            self.countdowns
                .retain(|_, held| now.saturating_sub(held.since) <= COUNTDOWN_LAG);
        }
        let first = Countdown {
            told,
            since: now,
            ends: now + told,
        };
        let held = self.countdowns.entry(key).or_insert(first);
        if held.told != told {
            let goes_on = (held.ends..=held.ends + COUNTDOWN_LAG).contains(&first.ends);
            let ends = if goes_on { held.ends } else { first.ends };
            *held = Countdown { ends, ..first };
        } else if now.saturating_sub(held.since) > COUNTDOWN_LAG {
            // It stands still.
            return told;
        }
        held.ends.saturating_sub(now).clamp(1, told)
    }
}

/// Builds an [`ItemView`] from a Source 2 item entity.
#[allow(clippy::too_many_arguments)]
fn read_item_view_in(
    item_entity: &Entity,
    item_paths: &ItemPaths,
    entities: &Entities,
    entity_names: Option<&dotadem::string_tables::Table>,
    default_owner: SlotId,
    now_secs: f32,
    player_id_to_slot: &dyn Fn(i32) -> Option<SlotId>,
    history: &mut KitHistory,
) -> Option<ItemView> {
    let id = resolve_item_id_in(item_entity, item_paths, entities, entity_names)?;
    let def = dotaoss_core::item_def(id)?;
    let level = read_u32(item_entity, item_paths.level.as_ref())
        .unwrap_or(1)
        .clamp(1, u32::from(u8::MAX)) as u8;
    let cooldown = item_paths.cooldown.as_ref();
    let cooldown_left = history.ticks_left(item_entity, Counted::Cooldown, cooldown, now_secs);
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
        // Match `dotaoss_server::game::config::item::item_view`: active ward kind's charges.
        Some(if d.sentry_active {
            d.sentries
        } else {
            d.observers
        })
    } else if has_charges {
        // Single-use consumables given synthetic `charges: 1` in `dotaoss_core` (Iron Branch,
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
            let stored_at = match history.runes_bottled.get(&ent_idx).copied() {
                Some((prev_kind, since)) if prev_kind == kind => since,
                _ => {
                    history.runes_bottled.insert(ent_idx, (kind, now_secs));
                    now_secs
                }
            };
            Some(StoredRune {
                kind,
                ticks_left: Some(Ticks::new(bottle_rune_ticks_left(stored_at, now_secs))),
            })
        } else {
            history.runes_bottled.remove(&item_entity.index());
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
    let expires_in = (id == ItemId::AEGIS)
        .then(|| history.aegis_taken_at(item_entity.handle(), now_secs))
        .and_then(|taken| aegis_expires_in(taken, now_secs))
        .map(Ticks::new);

    let sell_price = compute_item_sell_price(
        item_entity,
        item_paths,
        def,
        dispenser,
        rune.is_some(),
        raw_charges,
        now_secs,
        history.pregame_since,
    );

    Some(ItemView {
        id,
        charges,
        cooldown_left: Ticks::new(cooldown_left),
        mute_left: Ticks::new(mute_left),
        mode,
        mana_cost,
        range: def.cast_range,
        aim: def.aim,
        owner,
        selling,
        dispenser,
        locked,
        disassembly,
        rune,
        expires_in,
        level,
        sell_price,
    })
}

/// Whether an item bought at `bought` still sells for its full price. One bought as the pregame
/// opens counts as bought when its free sales end: real matches refund a Tango bought in the
/// first 20 seconds at the 37th, and only half a Branch bought in the 32nd at the 42nd.
#[allow(
    clippy::float_arithmetic,
    reason = "comparing Source 2 item purchase timestamp against current game time for refund grace"
)]
fn refunds_in_full(bought: f32, now_secs: f32, pregame_since: f32) -> bool {
    let seconds = |ticks: u32| ticks as f32 / rules::TICKS_PER_SECOND as f32;
    let free_until = pregame_since + seconds(rules::PREGAME_SELL_REFUND_TICKS);
    bought > 0.0
        && now_secs >= bought
        && now_secs - bought.max(free_until) <= seconds(rules::SELL_REFUND_TICKS)
}

#[allow(clippy::too_many_arguments)]
fn compute_item_sell_price(
    item_entity: &Entity,
    item_paths: &ItemPaths,
    def: &dotaoss_core::ItemDef,
    dispenser: Option<DispenserView>,
    has_rune: bool,
    raw_charges: i32,
    now_secs: f32,
    pregame_since: f32,
) -> Option<i32> {
    if has_rune {
        return None;
    }
    if !read_bool(item_entity, item_paths.sellable.as_ref()).unwrap_or(true)
        || read_bool(item_entity, item_paths.force_unsellable.as_ref()).unwrap_or(false)
    {
        return None;
    }
    let valueless = read_i32(item_entity, item_paths.valueless_charges.as_ref())
        .unwrap_or(0)
        .max(0);
    if valueless > 0 && raw_charges <= valueless {
        return None;
    }
    let fresh = read_f32(item_entity, item_paths.purchase_time.as_ref())
        .is_some_and(|bought| refunds_in_full(bought, now_secs, pregame_since));
    if !dotaoss_core::sellable_now(def.limits, fresh) {
        return None;
    }
    let purchased_price = read_i32(item_entity, item_paths.purchased_price.as_ref())
        .unwrap_or(0)
        .max(0);
    let cost = if let Some(disp) = dispenser {
        let sentry_cost = dotaoss_core::item_def(ItemId::SENTRY_WARD).map_or(50, |d| d.cost);
        i32::from(disp.sentries).saturating_mul(sentry_cost)
    } else if raw_charges > 0
        && (def.stack_limit > 0 || (def.charges > 1 && def.max_charges == 0 && !def.kept_empty))
    {
        let paid_charges = raw_charges.saturating_sub(valueless);
        let initial_charges = read_i32(item_entity, item_paths.initial_charges.as_ref())
            .filter(|&c| c > 0)
            .unwrap_or_else(|| i32::from(def.charges).max(1));
        let price = if purchased_price > 0 && paid_charges <= initial_charges {
            purchased_price
        } else {
            def.cost
        };
        price.saturating_mul(paid_charges) / initial_charges.max(1)
    } else if purchased_price > 0 {
        purchased_price
    } else {
        def.cost
    };
    if cost <= 0 {
        return None;
    }
    Some(if fresh {
        cost
    } else {
        cost.saturating_mul(rules::SELL_PCT) / 100
    })
}

fn compute_disassembly(
    item_entity: &Entity,
    item_paths: &ItemPaths,
    def: &dotaoss_core::ItemDef,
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
    dotaoss_core::disassembly(def.id, window_left)
}

/// Converts Dota 2 `DOTA_RUNE_*` integer to `dotaoss_proto::RuneKind`.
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
pub(crate) fn is_internal_or_cosmetic_ability(key: &str) -> bool {
    matches!(
        key,
        "generic_hidden"
            | "dota_empty_ability"
            | "ability_base"
            | "ability_pluck_lotus"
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
            | "neutral_upgrade"
            | "neutral_spell_immunity"
            | "backdoor_protection"
            | "backdoor_protection_in_base"
            | "creep_siege"
            | "creep_irresolute"
            | "flagbearer_creep_aura_effect"
            | "undying_tombstone_zombie_deathstrike"
            | "broodmother_poison_sting"
            | "broodmother_spawn_spiderite"
            | "warlock_golem_flaming_fists"
            | "warlock_golem_permanent_immolation"
            | "necronomicon_archer_aoe"
            | "necronomicon_warrior_last_will"
            | "necronomicon_warrior_mana_burn"
            | "elder_titan_natural_order_spirit"
            | "techies_remote_mines_self_detonate"
            | "abyssal_underlord_portal_warp"
    ) || key.starts_with("seasonal_")
        || key.starts_with("plus_")
}

/// Returns whether an ability slot cannot be raised by spending a regular hero skill point
/// (matching `dotaoss_server`'s `AbilityBook::can_raise` + `is_non_learnable_extra_ability`).
fn is_non_learnable_sub_or_extra(id: AbilityId) -> bool {
    dotaoss_core::is_hero_innate(id)
        || dotaoss_core::NeutralAbility::of(id).is_some()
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
                | AbilityId::UNBURROW
                | AbilityId::LAUNCH_SNOWBALL
        )
}

/// Maps a hidden cancel / contextual replacement sub-ability back to its shared slot's parent
/// ability on the hero bar (matching `dotaoss_server`'s `contextual_ability` / `contextual_replacement`).
pub(crate) fn hidden_sub_ability_parent(id: AbilityId) -> Option<AbilityId> {
    if let Some((base, action)) = dotaoss_core::disclosure::own_side_ability_swap(id)
        && id == action
    {
        return Some(base);
    }
    let swaps = dotaoss_core::contextual_swap::CONTEXTUAL_SWAPS;
    if let Some(swap) = swaps.iter().find(|swap| swap.sub == id) {
        return Some(swap.primary);
    }
    match id {
        AbilityId::FREEZING_FIELD_STOP => Some(AbilityId::FREEZING_FIELD),
        AbilityId::NOTHL_PROJECTION_END => Some(AbilityId::NOTHL_PROJECTION),
        AbilityId::NIGHTMARE_END => Some(AbilityId::NIGHTMARE),
        AbilityId::ICE_BLAST_RELEASE => Some(AbilityId::ICE_BLAST),
        AbilityId::KUNKKA_RETURN => Some(AbilityId::X_MARKS_THE_SPOT),
        AbilityId::ONSLAUGHT_RELEASE => Some(AbilityId::ONSLAUGHT),
        AbilityId::CONVERGE => Some(AbilityId::CELESTIAL_HAMMER),
        AbilityId::TINY_TOSS_TREE => Some(AbilityId::TINY_TREE_GRAB),
        AbilityId::HOODWINK_SHARPSHOOTER_RELEASE => Some(AbilityId::HOODWINK_SHARPSHOOTER),
        AbilityId::REEL_IN_AD => Some(AbilityId::REEL_IN),
        AbilityId::SHODO_SAI_PARRY_CANCEL => Some(AbilityId::SHODO_SAI),
        AbilityId::TELEKINESIS_LAND | AbilityId::TELEKINESIS_LAND_SELF => {
            Some(AbilityId::TELEKINESIS)
        }
        AbilityId::FUNHOUSE_MIRROR
        | AbilityId::STRONGMAN_TONIC
        | AbilityId::WHOOPEE_CUSHION
        | AbilityId::SUMMON_UNICYCLE => Some(AbilityId::EMPTY_SOUVENIR),
        AbilityId::LAUNCH_FIRE_SPIRIT => Some(AbilityId::FIRE_SPIRITS),
        AbilityId::ICARUS_DIVE_STOP => Some(AbilityId::ICARUS_DIVE),
        AbilityId::SUN_RAY_STOP => Some(AbilityId::SUN_RAY),
        AbilityId::GYROSHELL_STOP => Some(AbilityId::GYROSHELL),
        AbilityId::ROLLUP_STOP => Some(AbilityId::ROLLUP),
        AbilityId::MORPH_REPLICATE => Some(AbilityId::MORPH),
        AbilityId::LAUNCH_SNOWBALL => Some(AbilityId::SNOWBALL),
        _ => None,
    }
}

/// The abilities a hero holds in the order they have at rest. While an action stands on the button
/// of its ability, Dota has the two trade places in the hero's list.
fn in_places_at_rest(held: impl Iterator<Item = AbilityId>) -> Vec<AbilityId> {
    let mut at_rest: Vec<AbilityId> = held.collect();
    for action in 0..at_rest.len() {
        let opened_by = hidden_sub_ability_parent(at_rest[action]);
        let ability = at_rest.iter().position(|id| Some(*id) == opened_by);
        if let Some(ability) = ability.filter(|&ability| ability > action) {
            at_rest.swap(action, ability);
        }
    }
    at_rest
}

/// Whether the bar of a hero may show an ability, which its layout then decides.
fn should_keep_hero_ability_in_raw_visible(
    hero_id: HeroId,
    ab_id: AbilityId,
    level: u8,
    s2_hidden: bool,
    in_expected: bool,
    is_stolen: bool,
    is_replicated: bool,
) -> bool {
    let held = Held {
        id: ab_id,
        level,
        hidden: s2_hidden,
    };
    let borrows = matches!(hero_id, HeroId::RUBICK | HeroId::MORPHLING) && !in_expected;
    let has_button = if is_stolen || is_replicated || borrows {
        !s2_hidden && hidden_sub_ability_parent(ab_id).is_none()
    } else {
        ability_bar::has_button_on(hero_id, held)
    };
    if has_button {
        return true;
    }
    if hero_id == HeroId::KEZ
        && (dotaoss_core::heroes::kez::KATANA.contains(&ab_id)
            || dotaoss_core::heroes::kez::SAI.contains(&ab_id))
    {
        return true;
    }
    // Keep Source 2 hidden stolen/copied parent spells so `layout_rubick_hud` /
    // `layout_morphling_hud` can still anchor an active contextual sub-ability (Return Chakram,
    // Converge, Onslaught Release, Reactive Tazer Stop, etc.) onto its parent slot.
    let is_borrowed_parent = is_stolen || is_replicated || (borrows && level > 0);
    is_borrowed_parent
        && hidden_sub_ability_parent(ab_id).is_none()
        && !matches!(
            ab_id,
            AbilityId::TINY_TOSS_TREE | AbilityId::HOODWINK_SHARPSHOOTER_RELEASE
        )
}

/// The abilities a unit holds that its bar does not show, as the live server tells them: each once,
/// and no order addresses one.
fn held_off_the_bar(held: &[AbilityView], shown: &[AbilityView]) -> Vec<AbilityView> {
    let mut hidden: Vec<AbilityView> = Vec::new();
    for ability in held {
        if shown
            .iter()
            .chain(&hidden)
            .all(|told| told.id != ability.id)
            && hidden.len() < MAX_HIDDEN_ABILITIES
        {
            hidden.push(AbilityView {
                visible: false,
                learnable: Some(false),
                ..*ability
            });
        }
    }
    hidden
}

/// Computes `AbilityView::learnable` matching `dotaoss_server::AbilityBook::can_raise`, resolving
/// stance/replacement counterparts (e.g. Kez Sai discipline, Tiny Toss Tree) through
/// `dotaoss_core::learn_group`.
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
    let learn_id = dotaoss_core::learn_group(ab_id);
    let Some(def) = dotaoss_core::ability_def(learn_id) else {
        return false;
    };
    // Eldwurm's Edda grants +1 free rank and raises `max_level` to `def.max_level + 1`, so the
    // hero level floor evaluates against skill points spent (`level - edda_bonus`), matching
    // `dotaoss_server::AbilityBook::can_raise_with_points`.
    let edda_bonus = max_level.saturating_sub(def.max_level);
    !def.hidden
        && def.granted_at.is_none()
        && !def.granted_by_shard
        && !def.granted_by_scepter
        && hero_level >= dotaoss_core::level_floor(def, level.saturating_sub(edda_bonus))
}

/// Computes `TalentView::may_learn` and `may_learn_attribute_bonus` matching `dotaoss_server`.
pub(crate) fn compute_talent_eligibility(
    hero_id: HeroId,
    learned: Talents,
    attribute_bonus: u8,
    hero_level: u8,
    ability_points: i32,
    can_learn_directly: bool,
) -> (Talents, bool) {
    let has_tree = dotaoss_core::hero_talent_keys(hero_id).is_some();
    if !can_learn_directly || !has_tree {
        return (Talents::default(), false);
    }
    // Since Dota 7.40+, talents spend their own talent points at levels 10/15/20/25/27/28/29/30
    // rather than `m_iAbilityPoints` (matching `dotaoss_server::World::can_learn_talent`).
    let mut may_learn = Talents::default();
    for ts in (0..TalentSlot::COUNT).filter_map(TalentSlot::new) {
        if !learned.has(ts)
            && hero_level >= dotaoss_core::talent_floor(ts, learned)
            && let Some(updated) = may_learn.with(ts)
        {
            may_learn = updated;
        }
    }
    let may_learn_attr = attribute_bonus < rules::ATTRIBUTE_BONUS_MAX_LEVEL
        && ability_points > 0
        && hero_level >= dotaoss_core::attribute_bonus_floor(attribute_bonus);
    (may_learn, may_learn_attr)
}

/// The items each hero has held in its bag, and when one that was new to it entered its backpack,
/// while it still lies there: only such an item has the backpack grace.
pub(crate) type BackpackHistory = FxHashMap<(SlotId, Handle), Option<f32>>;

fn observe_backpack_item(
    seen: &mut BackpackHistory,
    owner: SlotId,
    item: Handle,
    slot: usize,
    now_secs: f32,
) -> (bool, u8) {
    let key = (owner, item);
    if slot >= HERO_ITEM_SLOTS {
        // The stash is no part of the bag: what waits there may be new to its hero yet.
        let held = seen.get_mut(&key).map(|entered| *entered = None).is_some();
        return (held, 0);
    }
    let in_backpack = slot >= INVENTORY_SLOTS;
    if !seen.contains_key(&key) {
        // Bound memory by the number of Source 2 entity indices, even on a long replay.
        seen.retain(|&(seat, handle), _| seat != owner || handle.index() != item.index());
        seen.insert(key, in_backpack.then_some(now_secs));
    } else if !in_backpack {
        seen.insert(key, None);
    }
    let grace = seen[&key].map_or(0, |entry| {
        #[allow(clippy::float_arithmetic, reason = "Source 2 timestamps are binary32")]
        let elapsed = now_secs - entry;
        rules::BACKPACK_GRACE_TICKS.saturating_sub(secs_to_ticks(elapsed)) as u8
    });
    (true, grace)
}

/// What the keys of the talents begin with that Ability Draft puts in place of those about abilities a hero did not draft.
const DRAFTED_GOLD_TALENT: &str = "ad_special_bonus_gold_lvl";

/// The slot of the talent `key` in a hero's tree.
fn talent_slot(key: &str, tree: Option<&[&str; TalentSlot::COUNT as usize]>) -> Option<TalentSlot> {
    if let Some(place) = key.strip_prefix(DRAFTED_GOLD_TALENT) {
        let (level, side) = place.split_once('_')?;
        let tier = ["10", "15", "20", "25"]
            .iter()
            .position(|&tier| tier == level)?;
        // They are named after the order Dota lists a tier in, and it lists the right one first.
        let right = match side {
            "l" => 1,
            "r" => 0,
            _ => return None,
        };
        return TalentSlot::new(tier as u8 * 2 + right);
    }
    let index = tree?.iter().position(|&talent| talent == key)?;
    TalentSlot::new(u8::try_from(index).ok()?)
}

/// Reads a hero's complete ability list (aligned to `dotaoss_core::hero_def(hero_id).abilities`),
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
    history: &mut KitHistory,
    backpack_seen_items: &mut BackpackHistory,
) -> HeroKitSnapshot {
    let cat = catalogue();
    let expected_order = dotaoss_core::hero_def(hero_id).map_or(&[][..], |d| d.abilities);
    let talent_keys = dotaoss_core::hero_talent_keys(hero_id);
    let mut learned_talents = Talents::default();
    let mut attribute_bonus = 0u8;
    let mut raw_visible: Vec<(u32, bool, AbilityView)> = Vec::with_capacity(MAX_ABILITY_SLOTS + 8);
    let mut not_shown: Vec<(u32, bool, AbilityView)> = Vec::new();
    let mut hidden_sub_entities: Vec<(u32, bool, AbilityView, AbilityId)> = Vec::new();
    let mut held: Vec<AbilityView> = Vec::with_capacity(MAX_ABILITY_SLOTS + 8);
    let mut replicated_entities: Vec<u32> = Vec::new();
    let mut stolen_entities: Vec<u32> = Vec::new();
    let mut active_cast: Option<CastInProgress> = None;
    let mut active_channel: Option<ChannelView> = None;
    let mut active_item: Option<ItemSlot> = None;
    let mut active_item_channel_elapsed: Option<u32> = None;
    let mut ability_autocast: FxHashMap<AbilityId, bool> = FxHashMap::default();
    let mut abilities_mapped = 0u64;
    let mut abilities_unmapped = 0u64;
    let entity_names = tables.by_name("EntityNames");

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
        let Some(key) = resolve_ability_key_in(ab_ent, ab_paths, entity_names) else {
            continue;
        };
        let level = read_u32(ab_ent, ab_paths.level.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;

        if key == "special_bonus_attributes" {
            attribute_bonus = level.min(rules::ATTRIBUTE_BONUS_MAX_LEVEL);
            continue;
        }
        if key.starts_with("special_bonus_") || key.starts_with(DRAFTED_GOLD_TALENT) {
            if level > 0
                && let Some(slot) = talent_slot(key, talent_keys)
                && let Some(updated) = learned_talents.with(slot)
            {
                learned_talents = updated;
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
        let is_replicated = read_bool(ab_ent, ab_paths.replicated.as_ref()).unwrap_or(false);
        let is_stolen = read_bool(ab_ent, ab_paths.stolen.as_ref()).unwrap_or(false);
        if is_replicated {
            replicated_entities.push(ab_ent.index());
        }
        if is_stolen {
            stolen_entities.push(ab_ent.index());
        }
        let in_expected = expected_order.contains(&ab_id);
        let level = ability_bar::told_level(ab_id, level);
        let as_dota_holds = Held {
            id: ab_id,
            level,
            hidden: s2_hidden,
        };
        let shown_on_bar = if history.drafted {
            ability_bar::may_have_button_when_drafted(as_dota_holds, hero_id)
        } else {
            should_keep_hero_ability_in_raw_visible(
                hero_id,
                ab_id,
                level,
                s2_hidden,
                in_expected,
                is_stolen,
                is_replicated,
            )
        };
        let borrowed = is_stolen || is_replicated || !in_expected;
        let sub_parent = hidden_sub_ability_parent(ab_id)
            .filter(|_| !shown_on_bar && (borrowed || ability_bar::takes_anothers_button(ab_id)));
        let off_the_bar = !shown_on_bar && sub_parent.is_none();

        let ab_def = dotaoss_core::ability_def(ab_id);
        let base_max = ab_def.map_or(4, |d| d.max_level);
        // Eldwurm's Edda raises the targeted basic ability's max level to `base_max + 1` (5).
        let edda_boosted = mod_flags
            .edda_ability_handle
            .map(Handle::from_raw)
            .is_some_and(|h| h.is_valid() && h.index() == ab_ent.index());
        let max_level_override = read_i32(ab_ent, ab_paths.max_level_override.as_ref())
            .filter(|&v| v > 0 && v <= i32::from(u8::MAX))
            .map(|v| v as u8);
        let max_level = if edda_boosted {
            base_max.saturating_add(1)
        } else if let Some(ov) = max_level_override {
            ov.max(base_max)
        } else {
            base_max
        }
        .max(level);
        let cooldown = ab_paths.cooldown.as_ref();
        let cooldown_left = history.ticks_left(ab_ent, Counted::Cooldown, cooldown, now_secs);
        let mut mana_cost = read_i32(ab_ent, ab_paths.mana_cost.as_ref()).unwrap_or_else(|| {
            ab_def
                .and_then(|d| {
                    let idx = usize::from(level.saturating_sub(1));
                    d.mana.get(idx).or_else(|| d.mana.last()).copied()
                })
                .unwrap_or(0)
        });
        let range = ab_def.map_or(0, |d| d.range);
        let upgrades = dotaoss_proto::HeroUpgrades {
            scepter_blessing: mod_flags.scepter_active,
            ..mod_flags.upgrades
        };
        let aim = dotaoss_core::ability_aim(ab_id, upgrades);
        let passive = dotaoss_core::ability_passive(ab_id, upgrades);
        if ab_id == AbilityId::GRAVEKEEPERS_CLOAK && mod_flags.upgrades.shard && mana_cost == 0 {
            mana_cost = 125;
        }
        let autocast_on = read_bool(ab_ent, ab_paths.autocast_state.as_ref()).unwrap_or(false);
        ability_autocast.insert(ab_id, autocast_on);
        let on = read_bool(ab_ent, ab_paths.toggle_state.as_ref()).unwrap_or(false)
            || autocast_on
            || read_bool(ab_ent, ab_paths.altcast_state.as_ref()).unwrap_or(false)
            || runs_by_its_modifier(ab_id, mod_flags);
        let s2_activated = read_bool(ab_ent, ab_paths.activated.as_ref()).unwrap_or(true);
        let enabled = Some(
            level > 0
                && !passive
                && (!mod_flags.is_illusion || mod_flags.is_vengeance_illusion)
                && s2_activated
                && ability_bar::is_offered(as_dota_holds),
        );
        let charges = read_u32(ab_ent, ab_paths.charges.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;
        let restore = ab_paths.charge_restore.as_ref();
        let charge_restore_left =
            history.ticks_left(ab_ent, Counted::ChargeRestore, restore, now_secs);
        let learnable = Some(compute_ability_learnable(
            ab_id,
            level,
            max_level,
            hero_level,
            ability_points,
            can_learn_directly,
        ));

        // Check active cast point and channel strictly within ClientSession bounds.
        if !off_the_bar {
            active_cast =
                active_cast.or_else(|| cast_in_progress(ab_ent, ab_paths, ab_id, now_secs));
            active_channel =
                active_channel.or_else(|| channel_in_progress(ab_ent, ab_paths, ab_id, now_secs));
        }

        let view = AbilityView {
            enabled,
            visible: dotaoss_core::ability_visible(ab_id, mod_flags.scepter_active, |_| false),
            id: ab_id,
            level: Some(level),
            max_level,
            cooldown_left: Ticks::new(cooldown_left),
            mana_cost: Some(mana_cost),
            range: Some(range),
            aim,
            passive,
            on,
            learnable,
            charges,
            charge_restore_left: Ticks::new(charge_restore_left),
        };
        held.push(view);
        if let Some(parent) = sub_parent {
            hidden_sub_entities.push((ab_ent.index(), s2_hidden, view, parent));
        }
        if !shown_on_bar {
            not_shown.push((ab_ent.index(), s2_hidden, view));
            continue;
        }

        raw_visible.push((ab_ent.index(), s2_hidden, view));
    }

    // What an upgrade grants has a button while Dota shows it, and Dota hides it while an action
    // stands on that button.
    for &(_, action_is_hidden, action, parent) in &hidden_sub_entities {
        let is_offered = !action_is_hidden && action.level > Some(0);
        if is_offered && let Some(at) = not_shown.iter().position(|(.., held)| held.id == parent) {
            raw_visible.push(not_shown.swap_remove(at));
        }
    }

    // An action drafted without the ability that opens it has a button of its own.
    if !matches!(hero_id, HeroId::RUBICK | HeroId::MORPHLING) {
        for &(entity, hidden, view, parent) in &hidden_sub_entities {
            if !hidden && held.iter().all(|ability| ability.id != parent) {
                raw_visible.push((entity, hidden, view));
            }
        }
    }
    // In Ability Draft a hero can draft `WHIRLING_AXES_MELEE` standalone without
    // `WHIRLING_AXES_RANGED`; only suppress direct learnability when paired with Ranged.
    if !raw_visible
        .iter()
        .any(|(_, _, ab)| ab.id == AbilityId::WHIRLING_AXES_RANGED)
    {
        for (_, _, ab) in &mut raw_visible {
            if ab.id == AbilityId::WHIRLING_AXES_MELEE {
                ab.learnable = Some(compute_ability_learnable(
                    AbilityId::WHIRLING_AXES_RANGED,
                    ab.level.unwrap_or(0),
                    ab.max_level,
                    hero_level,
                    ability_points,
                    can_learn_directly,
                ));
            }
        }
    }

    // How a spell is aimed may hang on a talent, and Dota lists the talents last.
    let aimed_by = HeroUpgrades {
        scepter_blessing: mod_flags.scepter_active,
        ..mod_flags.upgrades
    };
    for (_, _, ability) in &mut raw_visible {
        if let Some(def) = dotaoss_core::ability_def(ability.id) {
            ability.aim = dotaoss_core::effective_targeting(def, aimed_by, ability.on, |key| {
                dotaoss_core::has_talent_key_of(hero_id, learned_talents, key)
            })
            .aim;
        }
    }

    let primal_spring_channeling = active_channel
        .as_ref()
        .is_some_and(|ch| ch.ability == AbilityId::PRIMAL_SPRING);

    let at_rest = in_places_at_rest(held.iter().map(|ability| ability.id));
    let mut raw_visible = in_order(&at_rest, raw_visible);
    let bar_order = if history.drafted {
        let offered: Vec<AbilityId> = raw_visible
            .iter()
            .map(|&(_, hidden, action)| (hidden, action.id))
            .chain(
                hidden_sub_entities
                    .iter()
                    .map(|&(_, hidden, action, _)| (hidden, action.id)),
            )
            .filter_map(|(hidden, action)| (!hidden).then_some(action))
            .collect();
        raw_visible.retain(|&(_, hidden, ability)| {
            let drafted = Held {
                id: ability.id,
                level: ability.level.unwrap_or(0),
                hidden,
            };
            let offers_an_action = offered.iter().any(|&action| {
                hidden_sub_ability_parent(action) == Some(ability.id)
                    || dotaoss_core::companion_actions(ability.id).contains(&action)
            });
            ability_bar::has_button_when_drafted(drafted, hero_id, offers_an_action)
        });
        ability_bar::order_when_drafted(hero_id, at_rest.iter().copied())
    } else {
        ability_bar::order_of(hero_id, held.iter().map(|ability| ability.id))
    };
    let (mut abilities, ability_entity_to_slot) = layout_hero_abilities_with_context(
        hero_id,
        &bar_order,
        raw_visible,
        &hidden_sub_entities,
        mod_flags.largo_rhapsody,
        primal_spring_channeling,
        &replicated_entities,
        &stolen_entities,
    );
    let _ = ability_autocast;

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
    let mut artifact = None;
    let mut enchantment = None;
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
        let Some(mut view) = read_item_view_in(
            item_ent,
            item_paths,
            entities,
            entity_names,
            slot,
            now_secs,
            player_id_to_slot,
            history,
        ) else {
            items_unmapped += 1;
            continue;
        };
        // Clockwerk's Armor Power innate allows consuming Chainmail on self (`Aim::Unit`).
        if hero_id == HeroId::RATTLETRAP
            && !mod_flags.is_illusion
            && view.id == ItemId::CHAINMAIL
            && slot_idx < HERO_ITEM_SLOTS
        {
            view.aim = Some(dotaoss_proto::Aim::Unit);
        }
        // Detect active item cast point / channel on usable slots (inventory, TP, neutral).
        let is_usable_slot = slot_idx < INVENTORY_SLOTS
            || slot_idx == rules::TOWN_PORTAL_SLOT
            || slot_idx == dotaoss_proto::NEUTRAL_SLOT;
        if is_usable_slot && dotaoss_core::valid_item_slot(slot_idx) {
            if active_item.is_none()
                && read_bool(item_ent, item_paths.in_phase.as_ref()).unwrap_or(false)
            {
                active_item = u8::try_from(slot_idx).ok().and_then(ItemSlot::new);
                if active_cast.is_none() {
                    let max_item_ms = dotaoss_core::ITEMS
                        .iter()
                        .map(|d| d.point)
                        .max()
                        .unwrap_or(0);
                    active_cast = Some(CastInProgress {
                        ability: None,
                        point_ms: dotaoss_core::item_def(view.id).map_or(0, |def| def.point),
                        elapsed: cast_elapsed(item_ent, item_paths.cast_start.as_ref(), now_secs),
                        longest: ticks_ceil_ms(max_item_ms),
                    });
                }
            }
            if active_item_channel_elapsed.is_none()
                && let Some(ch_start) = read_f32(item_ent, item_paths.channel_start.as_ref())
                && ch_start > 0.0
                && now_secs >= ch_start
            {
                #[allow(
                    clippy::float_arithmetic,
                    reason = "computing elapsed item channel ticks from Source 2 timestamps"
                )]
                let elapsed = secs_to_ticks(now_secs - ch_start);
                active_item = u8::try_from(slot_idx).ok().and_then(ItemSlot::new);
                active_item_channel_elapsed = Some(elapsed);
            }
        }
        items_mapped += 1;
        if slot_idx <= 16 {
            item_entity_to_slot.push((item_ent.index(), slot_idx as u8, view.id));
        }
        // Items bought while dead (authoritative `m_bPurchasedWhileDead` with `died_at_secs`
        // fallback) may be sold while dead unless marked unsellable.
        let item_sellable = read_bool(item_ent, item_paths.sellable.as_ref()).unwrap_or(true)
            && !read_bool(item_ent, item_paths.force_unsellable.as_ref()).unwrap_or(false);
        let bought_while_dead = read_bool(item_ent, item_paths.purchased_while_dead.as_ref())
            .unwrap_or_else(|| {
                let Some(died_at) = died_at_secs else {
                    return false;
                };
                let Some(pt) = read_f32(item_ent, item_paths.purchase_time.as_ref()) else {
                    return false;
                };
                #[allow(
                    clippy::float_arithmetic,
                    reason = "comparing Source 2 item purchase timestamp against hero death time"
                )]
                {
                    pt >= died_at - 0.1
                }
            });
        if died_at_secs.is_some()
            && bought_while_dead
            && item_sellable
            && slot_idx <= rules::TOWN_PORTAL_SLOT
            && view.owner == slot
            && view.rune.is_none()
            && dotaoss_core::item_def(view.id).is_some_and(|d| d.cost > 0)
        {
            sellable_slots |= 1u32 << slot_idx;
        }
        if can_learn_directly && slot_idx < rules::TOWN_PORTAL_SLOT {
            let (used, grace) =
                observe_backpack_item(backpack_seen_items, slot, handle, slot_idx, now_secs);
            if used {
                backpack_used_bits |= 1u16 << slot_idx;
            }
            if grace != 0 {
                backpack_grace[slot_idx - INVENTORY_SLOTS] = grace;
            }
        }
        match slot_idx {
            0..HERO_ITEM_SLOTS => items[slot_idx] = Some(view),
            HERO_ITEM_SLOTS..15 => stash[slot_idx - HERO_ITEM_SLOTS] = Some(view),
            15 => town_portal = Some(view),
            16 => {
                artifact = Some(neutral_artifact_in(
                    view,
                    item_ent,
                    item_paths,
                    entity_names,
                ))
            }
            17 => {
                enchantment = Some(NeutralEnchantmentView {
                    item: view.id,
                    level: view.level,
                })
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

    let neutral = artifact.map(|artifact| NeutralEquipmentView {
        enchantment,
        ..artifact
    });

    let cast_range_bonus = carried_stats(
        &items,
        neutral,
        false,
        mod_flags.is_illusion,
        mod_flags.bauble_rank,
    )
    .0
    .cast_range_bonus;
    project_cast_ranges(
        &mut abilities,
        talent_keys,
        learned_talents,
        hero_level,
        mod_flags,
        cast_range_bonus,
    );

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
        attribute_bonus,
        may_learn: Some(may_learn),
        may_learn_attribute_bonus: Some(may_learn_attr),
    };

    HeroKitSnapshot {
        hidden_abilities: {
            // The book of the live server has an entry for either the ability or its action.
            held.retain(|ability| {
                !ability_bar::relabels(ability.id) || abilities.iter().any(|it| it.id == ability.id)
            });
            held_off_the_bar(&held, &abilities)
        },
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
        active_item,
        active_item_channel_elapsed,
        ability_entity_to_slot,
        item_entity_to_slot,
        items_mapped,
        items_unmapped,
        abilities_mapped,
        abilities_unmapped,
    }
}

/// An ability the server gives every courier for good. Dota's couriers have lost the button that
/// only returns to base; without it here each button after it would stand a place too early.
fn what_every_courier_holds(id: AbilityId, visible: bool) -> AbilityView {
    let def = dotaoss_core::ability_def(id);
    AbilityView {
        enabled: Some(true),
        visible,
        id,
        level: Some(1),
        max_level: def.map_or(1, |def| def.max_level),
        cooldown_left: Ticks::ZERO,
        mana_cost: Some(0),
        range: Some(def.map_or(0, |def| def.range)),
        aim: def.map_or(dotaoss_proto::Aim::Own, |def| def.aim),
        passive: false,
        on: false,
        learnable: Some(false),
        charges: 0,
        charge_restore_left: Ticks::ZERO,
    }
}

/// Every button of `dotaoss_core::COURIER_ABILITIES` in its slot, and the slot of each entity of
/// Dota's that is `read` as one or does the same `also`.
fn lay_out_courier_bar(
    mut read: FxHashMap<AbilityId, (u32, AbilityView)>,
    also: Vec<(u32, AbilityId)>,
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    let mut abilities = Vec::with_capacity(dotaoss_core::COURIER_ABILITIES.len());
    let mut slot_of_entity = Vec::new();
    for (id, slot) in dotaoss_core::COURIER_ABILITIES.into_iter().zip(0u8..) {
        abilities.push(match read.remove(&id) {
            Some((entity, view)) => {
                slot_of_entity.push((entity, slot));
                view
            }
            None => what_every_courier_holds(id, true),
        });
        slot_of_entity.extend(
            also.iter()
                .filter(|(_, does)| *does == id)
                .map(|&(entity, _)| (entity, slot)),
        );
    }
    (abilities, slot_of_entity)
}

/// The courier ability that hands its cargo to another player's hero.
pub(crate) const TRANSFER_TO_OTHER_PLAYER: &str = "courier_transfer_items_to_other_player";

/// The button of `dotaoss_core::COURIER_ABILITIES` that does what one of Source's courier abilities does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CourierButton {
    /// The button of the same name.
    Own,
    /// A button of another name.
    Through(AbilityId),
    /// None: a DotaOSS courier cannot be told that.
    Missing,
}

fn courier_button(key: &str) -> CourierButton {
    match key {
        // Taking the stash already goes on to bring it, which is what the combined button is for.
        "courier_take_stash_and_transfer_items" => CourierButton::Through(AbilityId::TAKE_STASH),
        // The server reads a delivery aimed at another hero as this one.
        TRANSFER_TO_OTHER_PLAYER => CourierButton::Through(AbilityId::DELIVER),
        "courier_go_to_enemy_secretshop"
        | "courier_go_to_sideshop"
        | "courier_go_to_sideshop2"
        | "courier_morph"
        | "courier_queue_pickup_from_stash"
        | "courier_dequeue_pickup_from_stash" => CourierButton::Missing,
        _ => CourierButton::Own,
    }
}

/// Reads a courier's abilities (aligned to `dotaoss_core::COURIER_ABILITIES`) and 6 item slots,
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
    history: &mut KitHistory,
) -> UnitKitSnapshot {
    let cat = catalogue();
    let mut by_canonical: FxHashMap<AbilityId, (u32, AbilityView)> = FxHashMap::default();
    let mut extra_aliases: Vec<(u32, AbilityId)> = Vec::new();
    let mut abilities_mapped = 0u64;
    let mut abilities_unmapped = 0u64;
    let entity_names = tables.by_name("EntityNames");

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
        let Some(key) = resolve_ability_key_in(ab_ent, ab_paths, entity_names) else {
            continue;
        };
        if is_internal_or_cosmetic_ability(key) {
            continue;
        }
        let Some(ab_id) = (match courier_button(key) {
            CourierButton::Own => cat.ability_by_key(key),
            CourierButton::Through(button) => Some(button),
            CourierButton::Missing => continue,
        }) else {
            abilities_unmapped += 1;
            continue;
        };
        abilities_mapped += 1;
        if !dotaoss_core::COURIER_ABILITIES.contains(&ab_id) {
            continue;
        }

        let is_canonical_key = dotaoss_core::ability_def(ab_id).is_some_and(|d| d.key == key);
        if !is_canonical_key {
            extra_aliases.push((ab_ent.index(), ab_id));
            if by_canonical.contains_key(&ab_id) || key == TRANSFER_TO_OTHER_PLAYER {
                continue;
            }
        }

        let level = read_u32(ab_ent, ab_paths.level.as_ref())
            .unwrap_or(1)
            .clamp(0, u32::from(u8::MAX)) as u8;
        let ab_def = dotaoss_core::ability_def(ab_id);
        let max_level = ab_def.map_or(1, |d| d.max_level).max(level);
        let cooldown = ab_paths.cooldown.as_ref();
        let cooldown_left = history.ticks_left(ab_ent, Counted::Cooldown, cooldown, now_secs);
        let mana_cost = read_i32(ab_ent, ab_paths.mana_cost.as_ref()).unwrap_or(0);
        let range = ab_def.map_or(0, |d| d.range);
        let aim = ab_def.map_or(dotaoss_proto::Aim::Own, |d| d.aim);
        let passive = ab_def.is_some_and(|d| d.passive);
        let on = read_bool(ab_ent, ab_paths.toggle_state.as_ref()).unwrap_or(false);
        let s2_activated = read_bool(ab_ent, ab_paths.activated.as_ref()).unwrap_or(true);

        by_canonical.insert(
            ab_id,
            (
                ab_ent.index(),
                AbilityView {
                    enabled: Some(level > 0 && !passive && s2_activated),
                    visible: true,
                    id: ab_id,
                    level: Some(level),
                    max_level,
                    cooldown_left: Ticks::new(cooldown_left),
                    mana_cost: Some(mana_cost),
                    range: Some(range),
                    aim,
                    passive,
                    on,
                    learnable: Some(false),
                    charges: 0,
                    charge_restore_left: Ticks::ZERO,
                },
            ),
        );
    }

    let (abilities, ability_entity_to_slot) = lay_out_courier_bar(by_canonical, extra_aliases);

    // Source 2 couriers hold 9 slots (`0..6` active + `6..9` extra cargo), matching
    // `dotaoss_proto::COURIER_ITEM_SLOTS` (9) directly in Dota 7.42a.
    let mut raw_courier_slots: Vec<Option<(u32, ItemView)>> = vec![None; HERO_ITEM_SLOTS];
    let mut items_mapped = 0u64;
    let mut items_unmapped = 0u64;
    for (slot_idx, path_opt) in item_handle_paths.iter().take(HERO_ITEM_SLOTS).enumerate() {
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
        if let Some(view) = read_item_view_in(
            item_ent,
            item_paths,
            entities,
            entity_names,
            owner,
            now_secs,
            player_id_to_slot,
            history,
        ) {
            raw_courier_slots[slot_idx] = Some((item_ent.index(), view));
            items_mapped += 1;
        } else {
            items_unmapped += 1;
        }
    }
    let (items, item_entity_to_slot) = pack_courier_items(raw_courier_slots);

    UnitKitSnapshot {
        hidden_abilities: dotaoss_core::COURIER_HIDDEN_ABILITIES
            .into_iter()
            .chain([AbilityId::TWIN_GATE_WARP])
            .map(|id| what_every_courier_holds(id, false))
            .collect(),
        abilities,
        items,
        town_portal: None,
        neutral: None,
        ability_entity_to_slot,
        item_entity_to_slot,
        active_cast: None,
        active_channel: None,
        items_mapped,
        items_unmapped,
        abilities_mapped,
        abilities_unmapped,
    }
}

type PackedCourierItems = (Vec<Option<ItemView>>, Vec<(u32, u8, ItemId)>);

/// Maps up to 9 Source 2 courier item slots into the `COURIER_ITEM_SLOTS` (9) wire array,
/// preserving slots `0..COURIER_ITEM_SLOTS` in place (and packing any overflow into free slots).
fn pack_courier_items(raw_slots: Vec<Option<(u32, ItemView)>>) -> PackedCourierItems {
    let mut items = vec![None; COURIER_ITEM_SLOTS];
    let mut item_entity_to_slot = Vec::new();
    for (slot_idx, entry) in raw_slots.iter().take(COURIER_ITEM_SLOTS).enumerate() {
        if let Some((ent_idx, view)) = entry {
            items[slot_idx] = Some(*view);
            item_entity_to_slot.push((*ent_idx, slot_idx as u8, view.id));
        }
    }
    for entry in raw_slots.iter().skip(COURIER_ITEM_SLOTS) {
        let Some((ent_idx, view)) = entry else {
            continue;
        };
        if let Some(free_idx) = items.iter().position(Option::is_none) {
            items[free_idx] = Some(*view);
            item_entity_to_slot.push((*ent_idx, free_idx as u8, view.id));
        }
    }
    (items, item_entity_to_slot)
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
    history: &mut KitHistory,
) -> UnitKitSnapshot {
    let cat = catalogue();
    let mut abilities = Vec::new();
    let mut held = Vec::new();
    let mut active_cast = None;
    let mut active_channel = None;
    let mut ability_entity_to_slot = Vec::new();
    let mut abilities_mapped = 0u64;
    let mut abilities_unmapped = 0u64;
    let entity_names = tables.by_name("EntityNames");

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
        let Some(key) = resolve_ability_key_in(ab_ent, ab_paths, entity_names) else {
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
        let hidden = read_bool(ab_ent, ab_paths.hidden.as_ref()).unwrap_or(false);
        let level = read_u32(ab_ent, ab_paths.level.as_ref())
            .unwrap_or(1)
            .min(u32::from(u8::MAX)) as u8;
        let ab_def = dotaoss_core::ability_def(ab_id);
        let max_level = ab_def.map_or(4, |d| d.max_level).max(level);
        let cooldown = ab_paths.cooldown.as_ref();
        let cooldown_left = history.ticks_left(ab_ent, Counted::Cooldown, cooldown, now_secs);
        let mana_cost = read_i32(ab_ent, ab_paths.mana_cost.as_ref()).unwrap_or(0);
        let range = ab_def.map_or(0, |d| d.range);
        let unlisted = match key {
            "necronomicon_archer_purge" | "chen_martyrdom" | "lone_druid_spirit_bear_fetch" => {
                dotaoss_proto::Aim::Unit
            }
            _ => dotaoss_proto::Aim::Own,
        };
        let aim = ab_def.map_or(unlisted, |def| def.aim);
        let passive = ab_def.is_some_and(|d| d.passive);
        let on = read_bool(ab_ent, ab_paths.toggle_state.as_ref()).unwrap_or(false)
            || read_bool(ab_ent, ab_paths.autocast_state.as_ref()).unwrap_or(false);
        let charges = read_u32(ab_ent, ab_paths.charges.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;
        let restore = ab_paths.charge_restore.as_ref();
        let charge_restore_left =
            history.ticks_left(ab_ent, Counted::ChargeRestore, restore, now_secs);

        let s2_activated = read_bool(ab_ent, ab_paths.activated.as_ref()).unwrap_or(true);
        let view = AbilityView {
            enabled: Some(level > 0 && !passive && s2_activated),
            visible: true,
            id: ab_id,
            level: Some(level),
            max_level,
            cooldown_left: Ticks::new(cooldown_left),
            mana_cost: Some(mana_cost),
            range: Some(range),
            aim,
            passive,
            on,
            learnable: Some(false),
            charges,
            charge_restore_left: Ticks::new(charge_restore_left),
        };
        held.push(view);
        active_cast = active_cast.or_else(|| cast_in_progress(ab_ent, ab_paths, ab_id, now_secs));
        active_channel =
            active_channel.or_else(|| channel_in_progress(ab_ent, ab_paths, ab_id, now_secs));
        if !hidden {
            ability_entity_to_slot.push((ab_ent.index(), abilities.len() as u8));
            abilities.push(view);
        }
    }

    let mut items = Vec::new();
    let mut town_portal = None;
    let mut artifact = None;
    let mut enchantment = None;
    let mut item_entity_to_slot = Vec::new();
    let mut items_mapped = 0u64;
    let mut items_unmapped = 0u64;
    if read_items {
        items.resize(HERO_ITEM_SLOTS, None);
        let default_owner = owner.unwrap_or(SlotId::of::<0>());
        for (slot, path) in item_handle_paths.iter().enumerate() {
            if (HERO_ITEM_SLOTS..rules::TOWN_PORTAL_SLOT).contains(&slot) {
                continue;
            }
            let Some(entity) = path
                .as_ref()
                .and_then(|path| unit_entity.handle_at(path))
                .and_then(|handle| entities.by_handle(handle))
            else {
                continue;
            };
            let paths = cache.item_paths(entities, entity.class_id());
            let Some(view) = read_item_view_in(
                entity,
                paths,
                entities,
                entity_names,
                default_owner,
                now_secs,
                player_id_to_slot,
                history,
            ) else {
                items_unmapped += 1;
                continue;
            };
            items_mapped += 1;
            if slot <= 16 {
                item_entity_to_slot.push((entity.index(), slot as u8, view.id));
            }
            match slot {
                0..HERO_ITEM_SLOTS => items[slot] = Some(view),
                15 => town_portal = Some(view),
                16 => artifact = Some(neutral_artifact_in(view, entity, paths, entity_names)),
                17 => {
                    enchantment = Some(NeutralEnchantmentView {
                        item: view.id,
                        level: view.level,
                    })
                }
                _ => {}
            }
        }
    }
    let neutral = artifact.map(|artifact| NeutralEquipmentView {
        enchantment,
        ..artifact
    });

    let cast_range_bonus = carried_stats(&items, neutral, false, false, 0)
        .0
        .cast_range_bonus;
    project_cast_ranges(
        &mut abilities,
        None,
        Talents::default(),
        1,
        UnitModifierFlags::default(),
        cast_range_bonus,
    );

    UnitKitSnapshot {
        hidden_abilities: held_off_the_bar(&held, &abilities),
        abilities,
        items,
        town_portal,
        neutral,
        ability_entity_to_slot,
        item_entity_to_slot,
        active_cast,
        active_channel,
        items_mapped,
        items_unmapped,
        abilities_mapped,
        abilities_unmapped,
    }
}

fn project_cast_ranges(
    abilities: &mut [AbilityView],
    talent_keys: Option<&[&str; 8]>,
    talents: Talents,
    hero_level: u8,
    flags: UnitModifierFlags,
    item_bonus: i32,
) {
    let learned = |key: &str| {
        talent_keys.is_some_and(|keys| {
            keys.iter().enumerate().any(|(slot, &candidate)| {
                candidate == key
                    && u8::try_from(slot)
                        .ok()
                        .and_then(TalentSlot::new)
                        .is_some_and(|slot| talents.has(slot))
            })
        })
    };
    let talent_bonus = talent_keys
        .into_iter()
        .flatten()
        .filter(|key| learned(key))
        .filter_map(|key| match dotaoss_core::stat_talent(key) {
            Some(StatTalent::CastRange(bonus)) => Some(bonus),
            _ => None,
        })
        .sum::<i32>();
    let arcane_supremacy = abilities
        .iter()
        .find(|ability| ability.id == AbilityId::ARCANE_SUPREMACY)
        .and_then(|ability| ability.level)
        .filter(|&level| level > 0 && !flags.passives_disabled)
        .map_or(0, |level| {
            dotaoss_core::heroes::rubick::data::RUBICK_ARCANE_SUPREMACY_V
                .cast_range
                .at(usize::from(level - 1))
                .int()
        });
    let bonus = item_bonus + talent_bonus + arcane_supremacy;
    let upgrades = HeroUpgrades {
        scepter_blessing: flags.scepter_active,
        ..flags.upgrades
    };
    for ability in abilities {
        let Some(def) = dotaoss_core::ability_def(ability.id) else {
            continue;
        };
        let level = ability.level.unwrap_or(1).max(1);
        let rank = usize::from(level - 1);
        let base = match def.cast_range {
            dotaoss_core::CastRange::Base => {
                dotaoss_core::ability_range_for(ability.id, upgrades, false)
            }
            dotaoss_core::CastRange::Value(value) => {
                let at_rank = |rank| {
                    let value = value.held_at_hero_level(rank, hero_level, |grant| match grant {
                        dotaoss_core::BonusRef::Talent { key, .. } => learned(key),
                        dotaoss_core::BonusRef::Scepter => upgrades.scepter_blessing,
                        dotaoss_core::BonusRef::Shard => upgrades.shard,
                        _ => false,
                    });
                    i64::from(value.0)
                };
                dotaoss_core::Dec(dotaoss_core::edda_value(value.ranks(), rank, at_rank) as i32)
                    .trunc()
            }
            _ => dotaoss_core::ability_cast_range(ability.id, level),
        };
        ability.range = Some(dotaoss_core::lengthened_reach(base, bonus));
    }
}

const DIVINE_REGALIA: ItemId = ItemId(214);

fn carried_stats(
    items: &[Option<ItemView>],
    neutral: Option<NeutralEquipmentView>,
    is_ranged: bool,
    is_illusion: bool,
    bauble_rank: u8,
) -> (dotaoss_core::Carried, bool, Fixed) {
    let active_items = || {
        items
            .iter()
            .take(INVENTORY_SLOTS)
            .flatten()
            .filter(|item| item.mute_left.is_zero())
    };
    let has_active_gem =
        !is_illusion && active_items().any(|item| item.id == ItemId::GEM_OF_TRUE_SIGHT);
    let carried = active_items()
        .map(|item| CarriedItem {
            id: item.id,
            level: item.level,
            charges: item.charges.unwrap_or(0),
            // What an attack breaks is the item's cooldown, and no illusion ever has it whole.
            passive: item.cooldown_left.is_zero() && !is_illusion,
            mode: item.mode,
        })
        .chain(
            neutral
                .filter(|n| n.active || n.artifact != DIVINE_REGALIA)
                .map(|n| CarriedItem {
                    id: n.artifact,
                    level: 1,
                    charges: 0,
                    passive: true,
                    mode: None,
                }),
        )
        .chain(neutral.and_then(|n| {
            let ench = n
                .enchantment
                .filter(|ench| ench.level > 0 && ench.item != n.artifact)?;
            Some(CarriedItem {
                id: ench.item,
                level: ench.level,
                charges: 0,
                passive: true,
                mode: None,
            })
        }));
    let bauble = neutral
        .filter(|equipment| equipment.artifact == dotaoss_core::ENCHANTERS_BAUBLE && !is_illusion)
        .and_then(|equipment| equipment.enchantment)
        .filter(|enchantment| enchantment.level > 0);
    let multiplier = bauble.map_or(100, |_| {
        dotaoss_core::enchantment_multiplier(bauble_rank.max(1), 100)
    });
    let carried = dotaoss_core::carried_bonus_with(carried, is_ranged, |def, carried| {
        if bauble.is_some_and(|enchantment| enchantment.item == def.id) {
            dotaoss_core::amplify_enchantment(carried, multiplier)
        } else {
            carried
        }
    });
    let fractional_boots = bauble
        .and_then(|enchantment| {
            let def = dotaoss_core::item_def(enchantment.item)?;
            let speed = def.carried_at(is_ranged, enchantment.level).move_speed;
            Some(Fixed::from_ratio(speed * multiplier, 100))
        })
        .unwrap_or(Fixed::ZERO);
    let boots_speed = Fixed::from_int(carried.move_speed).max(fractional_boots);
    (carried, has_active_gem, boots_speed)
}

/// Effective unit stats reconstructed from the Source 2 base fields and live modifiers.
///
/// Source 2 replays network static base armor (`m_flPhysicalArmorValue`), static base magic
/// resistance (`m_flMagicalResistanceValue`), static base move speed (`m_iMoveSpeed`), and omit
/// attack speed, status resistance, and evasion altogether. Computing them from live Source 2
/// attributes, active inventory and neutral items, learned talents, consumed upgrades, and
/// active effects follows the inputs used by `dotaoss_server`.
pub(crate) struct DerivedStats {
    pub attack_range: Fixed,
    pub attributes: Attributes,
    pub armor: Fixed,
    pub attack_speed: i32,
    pub attack_speed_fraction: u16,
    pub attack_time: u32,
    pub attack_point: u32,
    pub magic_resist: Fixed,
    pub status_resist: Fixed,
    pub evasion: Fixed,
    pub move_speed: Fixed,
    pub pace: Pace,
    pub vision_radius: Fixed,
    pub true_sight_radius: Fixed,
    pub cast_rates: Option<(i32, i32)>,
    pub cast_speed: CastSpeed,
    pub slowed: bool,
    pub damage: DamageChange,
    /// The health and the mana a second that the effects it wears give it.
    pub regen_gained: (Fixed, Fixed),
}

/// What shortens the casts of a unit.
#[derive(Clone, Copy, Default)]
pub(crate) struct CastSpeed {
    pub speed_pct: i32,
    pub time_cut_pct: i32,
}

impl CastSpeed {
    /// What a cast point comes to, worked out as the live server does.
    fn hasten(self, point_ms: u32) -> u32 {
        let by_speed = self.speed_pct.max(0) * 100 / (100 + self.speed_pct.max(0));
        let cut = (self.time_cut_pct + by_speed).clamp(0, 99) as u32;
        point_ms.saturating_mul(100 - cut).div_ceil(100)
    }
}

/// A cast in its windup, of an ability or, with none, of an item.
#[derive(Clone, Copy)]
pub(crate) struct CastInProgress {
    pub ability: Option<AbilityId>,
    pub point_ms: u32,
    /// Ticks since it began, if the replay tells.
    pub elapsed: Option<u32>,
    /// The longest windup a view may tell of, in ticks.
    pub longest: u32,
}

impl CastInProgress {
    pub fn view(&self, speed: CastSpeed) -> CastView {
        let point = ticks_ceil_ms(speed.hasten(self.point_ms));
        let left = self
            .elapsed
            .map_or(1, |elapsed| point.saturating_sub(elapsed));
        CastView {
            ability: self.ability,
            goes_off_in: Ticks::new(left.clamp(1, self.longest.max(1))),
        }
    }
}

fn ticks_ceil_ms(ms: u32) -> u32 {
    let span = dotaoss_proto::GameSpan::from_millis(ms);
    dotaoss_proto::TickRate::DOTA.ticks_ceil(span).count()
}

/// A cast point the replay tells in seconds, unless it tells none.
#[allow(clippy::float_arithmetic, reason = "a Source 2 field in seconds")]
fn cast_point_ms(secs: f32) -> Option<u32> {
    (secs > 0.0).then_some((secs * 1000.0).round() as u32)
}

/// Whether a modifier tells that an ability is switched on: no illusion's ability tells it itself.
fn runs_by_its_modifier(ability: AbilityId, flags: UnitModifierFlags) -> bool {
    ability == AbilityId::SWITCH_STANCE && flags.troll_melee
}

/// The cast of an ability in its windup.
fn cast_in_progress(
    entity: &Entity,
    paths: &AbilityPaths,
    ability: AbilityId,
    now_secs: f32,
) -> Option<CastInProgress> {
    if read_bool(entity, paths.in_phase.as_ref()) != Some(true) {
        return None;
    }
    let told = read_f32(entity, paths.override_cast_point.as_ref());
    Some(CastInProgress {
        ability: Some(ability),
        point_ms: told
            .and_then(cast_point_ms)
            .or_else(|| dotaoss_core::ability_def(ability).map(|def| def.point))
            .unwrap_or(0),
        elapsed: cast_elapsed(entity, paths.cast_start.as_ref(), now_secs),
        longest: dotaoss_core::ability_cast_view_ticks(ability),
    })
}

/// An ability that is being channeled.
fn channel_in_progress(
    entity: &Entity,
    paths: &AbilityPaths,
    ability: AbilityId,
    now_secs: f32,
) -> Option<ChannelView> {
    let start = read_f32(entity, paths.channel_start.as_ref())?;
    if start <= 0.0 || now_secs < start {
        return None;
    }
    #[allow(
        clippy::float_arithmetic,
        reason = "computing elapsed channel ticks from Source 2 timestamps"
    )]
    let elapsed = secs_to_ticks(now_secs - start);
    let longest = dotaoss_core::max_channel_ticks(ability);
    (longest > 0 && elapsed <= longest).then_some(ChannelView {
        ability,
        elapsed: Ticks::new(elapsed),
    })
}

/// Ticks since the cast of an ability or an item began.
fn cast_elapsed(entity: &Entity, start: Option<&FieldPath>, now_secs: f32) -> Option<u32> {
    read_f32(entity, start)
        .filter(|&start| start > 0.0)
        .map(|start| ticks_since(start, now_secs))
}

/// All that a unit's speed comes of.
#[derive(Clone, Copy)]
pub(crate) struct Pace {
    base: Fixed,
    moves: bool,
    parts: MoveFold,
    share_pct: Option<i32>,
    most: Option<Fixed>,
    settled: Option<Fixed>,
}

impl Pace {
    fn speed(&self) -> Fixed {
        if !self.moves {
            return Fixed::ZERO;
        }
        if let Some(speed) = self.settled {
            return speed;
        }
        let speed = dotaoss_core::move_speed::fold(&self.parts);
        let speed = self.share_pct.map_or(speed, |share| speed.scale_pct(share));
        self.most.map_or(speed, |most| speed.min(most))
    }

    /// The speed of whoever holds another by a Tether: the other's in the place of his own with its
    /// flat bonuses, unless he starts out faster, and what hastes and slows him on it.
    pub(crate) fn tethered_to(&self, other: Fixed) -> Fixed {
        Self {
            parts: MoveFold {
                flat: other.max(self.base),
                ..self.parts
            },
            ..*self
        }
        .speed()
    }
}

pub(crate) enum DerivedUnit {
    Hero(HeroId),
    SpiritBear {
        level: u8,
        needs_attributes: bool,
    },
    Other {
        kind: UnitKind,
        def: Option<&'static UnitDef>,
    },
}

impl From<HeroId> for DerivedUnit {
    fn from(id: HeroId) -> Self {
        Self::Hero(id)
    }
}

/// The hero behind a modifier: what its values hang on besides their rank.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CasterFacts {
    pub hero: HeroId,
    pub talents: Talents,
    pub level: u8,
    pub scepter: bool,
    pub shard: bool,
}

impl CasterFacts {
    fn learned(&self, key: &str) -> bool {
        dotaoss_core::has_talent_key_of(self.hero, self.talents, key)
    }

    /// Whether the hero has what adds a bonus to a value.
    pub(crate) fn holds(&self, grantor: dotaoss_core::BonusRef) -> bool {
        match grantor {
            dotaoss_core::BonusRef::Talent { key, .. } => self.learned(key),
            dotaoss_core::BonusRef::Scepter => self.scepter,
            dotaoss_core::BonusRef::Shard => self.shard,
            _ => false,
        }
    }
}

/// Timing, rank and stack data from the live modifier table.
#[derive(Clone, Copy, Default)]
pub(crate) struct StatModifier<'a> {
    pub name: &'a str,
    pub level: u8,
    pub stacks: u32,
    pub source_damage: Option<i32>,
    /// Ticks since it was put on.
    pub elapsed: u32,
    pub ticks_left: Option<u32>,
    pub ticks_total: Option<u32>,
    pub inflictor: Option<dotaoss_proto::Inflictor>,
    pub source_tower_tier: Option<usize>,
    /// What the hero that put it on brings to its values.
    pub caster: Option<CasterFacts>,
    /// Whether a summon of that hero's put it on, and not the hero.
    pub laid_by_summon: bool,
    pub tether_caster: Option<dotaoss_proto::EntityId>,
    pub self_cast: bool,
    pub caster_ability_rank: Option<u8>,
    pub caster_team_is_enemy: bool,
    pub brew_stance: Option<i32>,
    /// The change of speed the modifier itself tells: in basis points, or in hundredths of a unit
    /// for the river's.
    pub told_pace: Option<i32>,
    /// How much of its own numbers it works with, in basis points, unless all of them.
    pub effectiveness: Option<i32>,
    /// The ticks the trap that laid it had charged for.
    pub charged: Option<u32>,
    /// Whether its wearer faces away from Axe, for a Battle Hunger.
    pub faces_away: bool,
    /// The levels of the caster's Quas, Wex and Exort, for what Invoker lays.
    pub orb_levels: Option<[u8; 3]>,
}

/// The effects whose attack damage Dota leaves out of the bonus an entity tells.
const TOLD_BY_NO_ENTITY: [EffectId; 1] = [EffectId::JINGU_MASTERY_BUFF];

/// The Source modifiers the hand list below still works out itself, not from an effect's stat
/// table: each needs state a stat table cannot give (a speed floor, an unbounded or an uncapped
/// speed, a base range), a number the replay holds otherwise than the table reads it, or has no
/// effect of its own to name.
const HAND_LISTED: &[&str] = &[
    "modifier_muerta_dead_shot_fear",
    "modifier_ringmaster_the_box_buff",
    "modifier_naga_siren_eelskin",
    "modifier_death_prophet_spirit_siphon",
    "modifier_death_prophet_spirit_siphon_slow",
    "modifier_queenofpain_shadow_strike_buff",
    "modifier_invisible",
    "modifier_chen_zealot_creep",
    "modifier_bloodseeker_thirst",
    "modifier_necronomicon_archer_aura",
    "modifier_gyrocopter_afterburner",
    "modifier_earthshaker_enchant_totem",
    "modifier_kunkka_ghost_ship_damage_absorb",
    "modifier_path_movespeed",
    "modifier_chaos_knight_armageddon_charge",
    "modifier_chaos_knight_armageddon_formation",
    "modifier_monkey_king_fur_army_soldier",
    "modifier_templar_assassin_refraction_damage",
    "modifier_silver_edge_debuff",
    "modifier_alchemist_corrosive_weaponry_debuff",
    "modifier_item_meteor_hammer_burn",
    "modifier_satyr_trickster_purge",
    "modifier_troll_warlord_berserkers_rage",
    "modifier_enchantress_enchant_intrinsic_aura",
    "modifier_hoodwink_hunters_mark",
    "modifier_drow_ranger_multishot",
    "modifier_treant_super_bloom",
    "modifier_phoenix_sun_ray",
    "modifier_pangolier_gyroshell",
    "modifier_primal_beast_onslaught_movement_adjustable",
    "modifier_razor_plasma_field_slow",
    "modifier_venomancer_noxious_plague_secondary",
    "modifier_life_stealer_open_wounds_attack_speed_bonus",
    "modifier_lion_mana_drain",
    "modifier_hexxed",
    "modifier_nevermore_presence",
    "modifier_ghost_state",
    "modifier_item_ethereal_blade_ethereal",
    "modifier_item_crellas_crozier_active",
    "modifier_necrolyte_ghost_shroud_active",
    "modifier_riki_smoke_screen",
    "modifier_razor_eye_of_the_storm_armor",
    "modifier_underlord_portal_warp_channel",
    "modifier_tidehunter_leviathans_catch_stacks",
    "modifier_slark_saltwater_shiv_effect",
    "modifier_neutral_upgrade",
    "modifier_elder_titan_ancestral_spirit_buff",
    "modifier_elder_titan_natural_order_armor",
    "modifier_elder_titan_natural_order_magic_resistance",
    "modifier_item_consecrated_wraps_speed_buff",
    "modifier_disperser_movespeed_buff",
    "modifier_item_disperser_movespeed_buff",
    "modifier_item_diffusal_blade_slow",
    "modifier_item_disperser_slow",
    "modifier_chaos_knight_armageddon",
    "modifier_night_stalker_hunter_in_the_night",
    "modifier_lina_fiery_soul",
    "dotaoss_lina_fiery_soul",
    "modifier_largo_song_speed_burst",
    "modifier_slark_shadow_dance_passive_regen",
    "modifier_nyx_assassin_scarab_metabolism",
    "modifier_death_prophet_witchcraft",
    "modifier_terrorblade_metamorphosis",
    "modifier_tower_armor_bonus",
    "modifier_tower_aura_bonus",
    "modifier_flagbearer_creep_aura_effect",
    "modifier_razor_unstable_current",
    "modifier_special_bonus_unique_beastmaster_5",
    "modifier_special_bonus_unique_beastmaster_5_aura",
    "modifier_courier_burst",
    "modifier_fountain_aura_buff",
    "modifier_rune_haste",
    "modifier_centaur_stampede",
    "modifier_rune_arcane",
    "modifier_dark_seer_surge",
    "modifier_windrunner_focusfire",
    "modifier_troll_warlord_switch_stance",
    "modifier_lycan_shapeshift",
    "modifier_lycan_wolf_bite",
    "modifier_lycan_shapeshift_speed",
    "modifier_kez_ravens_veil_blind",
    "modifier_bane_nightmare",
    "modifier_lion_voodoo",
    "modifier_shadow_shaman_voodoo",
    "modifier_item_polliwog_charm_buff",
    "modifier_underlord_portal_buff",
    "modifier_vengefulspirit_wave_of_terror_buff",
    "modifier_meepo_geomancy",
    "modifier_spirit_breaker_bull_rush_intrinsic",
];

struct ModifierContext<'a> {
    ranged: bool,
    kind: UnitKind,
    level: u8,
    is_night: bool,
    scepter: bool,
    shard: bool,
    broken: bool,
    debuff_immune: bool,
    brewed_up: bool,
    overclocked: bool,
    hides: bool,
    /// Whether something that makes it invisible once it has faded has done so, revealed or not.
    faded: bool,
    unseen: bool,
    in_water: bool,
    missing_health_pct: u16,
    out_of_mana: bool,
    learned: &'a dyn Fn(&str) -> bool,
    ability_rank: &'a dyn Fn(AbilityId) -> u8,
}

#[derive(Default)]
struct ActiveStats {
    damage: DamageChange,
    /// Health and mana a second, in hundredths.
    regen: (i32, i32),
    armor: Fixed,
    base_armor_cut: i32,
    total_armor_pct: i32,
    illusion: bool,
    attack_speed: i32,
    attack_speed_pct: i32,
    attack_range: i32,
    /// The range that what it swings gives it, however short its own.
    least_range: i32,
    /// The share of its attack range it goes without, in percent.
    range_cut_pct: i32,
    pace_flat: i32,
    /// The speed a spell sets, whatever else would change it.
    settled_pace: Option<Fixed>,
    pace_bonus: i32,
    pace_slow: i32,
    /// Percent changes finer than a basis point: what is left of a haste or a slow that fades.
    pace_bonus_fraction: Fixed,
    pace_slow_fraction: Fixed,
    move_rule: MoveRule,
    boots_speed: Fixed,
    attribute_pace: Fixed,
    beastmaster_speed: bool,
    cloak_speed: bool,
    slow_resist: i32,
    magic_resist: i32,
    base_magic_resist_cut: i32,
    /// How much more magic an ethereal unit takes, in percent.
    ethereal_pct: i32,
    status_resist: i32,
    cooldown_cut: i32,
    mana_cut: i32,
    evasion: Odds,
    vision: i32,
    floor: i32,
    cap: i32,
    pace_base: Option<i32>,
    pace_override: Option<i32>,
    /// The share of its speed it walks at after all else, in percent.
    pace_share: Option<i32>,
    /// The most it moves at, whatever hastens it.
    most_pace: Option<i32>,
    /// What the river gives or takes.
    stream: Fixed,
    base_range: Option<i32>,
    range_cap: Option<i32>,
    bat: Option<u32>,
    unslowable: bool,
    unbounded: bool,
    uncapped_attack_speed: bool,
    attack_speed_fraction: Fixed,
    /// What agility gives of attack speed, in percent of its usual.
    agility_speed_pct: Option<i32>,
    /// The effects whose change is in already, but for those that stack by being worn twice.
    applied: Vec<EffectId>,
    ravens_blind: bool,
    nightmare: bool,
}

/// What the values of a modifier hang on besides their rank: of the hero that put it on, or of the
/// wearer where the replay tells no such hero.
struct Grants<'a> {
    caster: Option<CasterFacts>,
    wearer: &'a dyn Fn(&str) -> bool,
    level: u8,
    scepter: bool,
    shard: bool,
}

impl Grants<'_> {
    fn learned(&self, key: &str) -> bool {
        self.caster
            .map_or_else(|| (self.wearer)(key), |caster| caster.learned(key))
    }
}

impl StatModifier<'_> {
    /// How much of an item's own numbers it works with.
    fn potency(&self) -> dotaoss_core::ItemPotency {
        self.effectiveness
            .and_then(|share| u16::try_from(share).ok())
            .map_or(
                dotaoss_core::ItemPotency::FULL,
                dotaoss_core::ItemPotency::from_bp,
            )
    }

    fn grants<'a>(&self, context: &ModifierContext<'a>) -> Grants<'a> {
        let (level, scepter, shard) = self
            .caster
            .map_or((context.level, context.scepter, context.shard), |caster| {
                (caster.level, caster.scepter, caster.shard)
            });
        Grants {
            caster: self.caster,
            wearer: context.learned,
            level,
            scepter,
            shard,
        }
    }
}

/// The effect whose stat change a Source modifier makes: the one it names, but for the few that
/// are one modifier in Dota and several effects here, or the other way round.
fn stat_effect(modifier: &StatModifier<'_>) -> Option<EffectId> {
    let name = match modifier.name {
        // Dota burns the enemies Scorched Earth reaches with the modifier that hastens Doom.
        "modifier_doom_bringer_scorched_earth_effect" if !modifier.self_cast => return None,
        "modifier_spectre_spectral_dagger_in_path" if modifier.self_cast => {
            "modifier_spectre_spectral_dagger_haste"
        }
        "modifier_bounty_hunter_wind_walk_ally" => "modifier_bounty_hunter_wind_walk",
        // Dota lays one modifier on friend and foe alike, and it slows the foe alone.
        "modifier_shadow_demon_purge_slow" if !modifier.caster_team_is_enemy => return None,
        "modifier_pugna_decrepify" if !modifier.caster_team_is_enemy => {
            "modifier_pugna_decrepify_ally"
        }
        // Whoever faces Medusa wears both, and is slowed by one of them.
        "modifier_medusa_stone_gaze_facing" => return None,
        "modifier_medusa_stone_gaze_slow" => "modifier_medusa_stone_gaze_facing",
        // The intrinsic one tells what all of its hastes come to.
        "modifier_spirit_breaker_bull_rush" => return None,
        // The orb learned, not one of those that circle him.
        "modifier_invoker_quas_intrinsic"
        | "modifier_invoker_wex_intrinsic"
        | "modifier_invoker_exort_intrinsic" => return None,
        // It counts the others, which slow one by one.
        "modifier_furion_curse_of_the_forest" => return None,
        "modifier_furion_curse_of_the_forest_instance" => "modifier_furion_curse_of_the_forest",
        // It hides him by a tree from its first stack on, and speeds him up with the second.
        "modifier_treant_natures_guise_tree_walking" if modifier.stacks < 2 => return None,
        name => name,
    };
    let shown = catalogue().effects_by_key.get(name);
    // No view tells of a hidden one, but what it does to its wearer shows.
    let effect = shown.or_else(|| catalogue().hidden_effects_by_key.get(name));
    effect
        .copied()
        .filter(|&effect| !(modifier.self_cast && is_borne_by_its_giver(effect)))
}

/// How far a Forged Spirit of this much health attacks. Its entity tells a range of none; both go by
/// the level of Quas it was made at.
pub(crate) fn forged_spirit_range(max_health: i32) -> Fixed {
    let made = dotaoss_core::heroes::FORGED_SPIRIT_UNITS.iter();
    let nearest = made
        .map(|by_exort| &by_exort[0])
        .min_by_key(|spirit| spirit.max_hp.abs_diff(max_health));
    nearest.map_or(Fixed::ZERO, |spirit| Fixed::from_int(spirit.attack_range))
}

/// Whether an effect is of one of Invoker's orbs. Dota has a modifier for each that circles him, and
/// DotaOSS one that counts them.
fn is_an_orb(effect: EffectId) -> bool {
    matches!(
        effect,
        EffectId::INVOKER_QUAS_INSTANCE
            | EffectId::INVOKER_WEX_INSTANCE
            | EffectId::INVOKER_EXORT_INSTANCE
    )
}

/// Whether a modifier lies on its wearer and does nothing: a passive's own while the wearer is
/// broken, or one its debuff immunity holds off.
fn held_back(
    row: &dotaoss_core::EffectDef,
    modifier: &StatModifier<'_>,
    context: &ModifierContext<'_>,
) -> bool {
    if context.broken && row.break_policy == BreakPolicy::SuppressEffect {
        return true;
    }
    context.debuff_immune
        && match row.immunity {
            ImmunityPolicy::Pierces | ImmunityPolicy::StatesHeldOff => false,
            ImmunityPolicy::HeldOff => true,
            ImmunityPolicy::AsInflictor => {
                row.harmful
                    && modifier.caster_team_is_enemy
                    && !matches!(
                        modifier.inflictor,
                        Some(dotaoss_proto::Inflictor::Ability(ability))
                            if dotaoss_core::ability_def(ability)
                                .is_some_and(|def| def.pierces != dotaoss_core::Pierces::No)
                    )
            }
        }
}

/// The laying in the form its effect is worn in, for an effect whose form the replay tells.
fn in_known_form<'a>(
    effect: EffectId,
    laying: dotaoss_core::Laying<'a>,
    modifier: &StatModifier<'_>,
    context: &ModifierContext<'_>,
) -> Option<dotaoss_core::Laying<'a>> {
    use dotaoss_core::heroes::{
        abaddon::stats::MistCoilForm,
        brewmaster::stats::{DrunkenBrawlerForm, LiquidCourageForm},
        centaur::stats::CartForm,
        clinkz::stats::StrafeForm,
        dawnbreaker::stats::{CelestialHammerForm, StarbreakerForm},
        dazzle::stats::WeaveForm,
        drow_ranger::stats::PrecisionAuraForm,
        furion::stats::CurseForm,
        lone_druid::stats::{SavageRoarForm, SpiritLinkForm},
        luna::stats::LunarBlessingForm,
        mirana::stats::MoonlightForm,
        obsidian_destroyer::stats::PrisonForm,
        ogre_magi::stats::BloodlustForm,
        oracle::stats::RainOfDestinyForm,
        rattletrap::stats::JetpackForm,
        snapfire::stats::ScatterblastForm,
        terrorblade::stats::DarkUnityForm,
        undying::stats::DeathlustForm,
        warlock::stats::ShadowWordForm,
        winter_wyvern::stats::ArcticBurnForm,
    };
    use dotaoss_core::item_stats::PhaseBootsForm;
    let own = modifier.self_cast;
    let ally = !modifier.caster_team_is_enemy;
    let hero = context.kind == UnitKind::Hero;
    // The number of the form that holds, of the two an effect has.
    let either = |holds: bool, form: dotaoss_core::Laying<'a>, other: dotaoss_core::Laying<'a>| {
        if holds { form } else { other }
    };
    let of_side = |allied, hostile| either(ally, allied, hostile);
    let of_wearer = |owners, others| either(own, owners, others);
    Some(match effect {
        EffectId::PHASE_BOOTS_ACTIVE | EffectId::UNHOLY_STRENGTH => either(
            context.ranged,
            laying.with_form(PhaseBootsForm::Ranged),
            laying.with_form(PhaseBootsForm::Melee),
        ),
        EffectId::CENTAUR_CART => either(
            context.ranged,
            laying.with_form(CartForm::RangedPassenger),
            laying.with_form(CartForm::MeleePassenger),
        ),
        EffectId::BLOODLUST => of_wearer(
            laying.with_form(BloodlustForm::Own),
            laying.with_form(BloodlustForm::Ally),
        ),
        EffectId::LUNAR_BLESSING => of_wearer(
            laying.with_form(LunarBlessingForm::Own),
            laying.with_form(LunarBlessingForm::Ally),
        ),
        EffectId::MOONLIGHT_SHADOW => of_wearer(
            laying.with_form(MoonlightForm::Own),
            laying.with_form(MoonlightForm::Ally),
        ),
        EffectId::PRECISION_AURA_BUFF => of_wearer(
            laying.with_form(PrecisionAuraForm::Owner),
            laying.with_form(PrecisionAuraForm::Ally),
        ),
        EffectId::TOMBSTONE_ZOMBIE_DEATHLUST => of_wearer(
            laying.with_form(DeathlustForm::Frenzy),
            laying.with_form(DeathlustForm::Chill),
        ),
        EffectId::MIST_COIL_EFFECT => of_side(
            laying.with_form(MistCoilForm::Ally),
            laying.with_form(MistCoilForm::Enemy),
        ),
        EffectId::CELESTIAL_HAMMER_BURN => of_side(
            laying.with_form(CelestialHammerForm::Ally),
            laying.with_form(CelestialHammerForm::Enemy),
        ),
        EffectId::INNATE_WEAVE_ARMOR => of_side(
            laying.with_form(WeaveForm::Ally),
            laying.with_form(WeaveForm::Enemy),
        ),
        EffectId::ASTRAL_IMPRISONMENT_PRISON => of_side(
            laying.with_form(PrisonForm::Ally),
            laying.with_form(PrisonForm::Enemy),
        ),
        EffectId::ORACLE_RAIN_OF_DESTINY => of_side(
            laying.with_form(RainOfDestinyForm::Ally),
            laying.with_form(RainOfDestinyForm::Enemy),
        ),
        EffectId::SHADOW_WORD => laying.with_form(ShadowWordForm::on(ally)),
        EffectId::ARCTIC_BURN_FLIGHT => {
            laying.with_form(ArcticBurnForm::of_scepter(modifier.grants(context).scepter))
        }
        EffectId::LONE_DRUID_SPIRIT_LINK_SPEED => either(
            hero,
            laying.with_form(SpiritLinkForm::Druid),
            laying.with_form(SpiritLinkForm::Bear),
        ),
        EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR => of_side(
            laying.with_form(SavageRoarForm::ShardHaste),
            either(
                modifier.laid_by_summon,
                laying.with_form(SavageRoarForm::BearFear),
                laying.with_form(SavageRoarForm::DruidFear),
            ),
        ),
        EffectId::CURSE_OF_THE_FOREST => either(
            modifier.laid_by_summon,
            laying.with_form(CurseForm::Treant),
            laying.with_form(CurseForm::Prophet),
        ),
        EffectId::CLINKZ_STRAFE => {
            let clinkz = laying.with_form(StrafeForm::Clinkz);
            let speed = dotaoss_core::effect_stat(effect, &clinkz)?
                .delta
                .attack_speed;
            either(
                hero,
                clinkz,
                laying
                    .with_form(StrafeForm::Archer)
                    .with_stacks(speed.max(0) as u16),
            )
        }
        EffectId::JETPACK => either(
            context.overclocked,
            laying.with_form(JetpackForm::Overclocked),
            laying.with_form(JetpackForm::Plain),
        ),
        // An illusion away from its caster lies dormant.
        EffectId::DARK_UNITY => laying.with_form(DarkUnityForm::Near),
        // How near the blast was, and whether the swing met its floor, the replay does not tell:
        // each is told in its lesser form.
        EffectId::SNAPFIRE_SCATTERBLAST_SLOW => laying.with_form(ScatterblastForm::Far),
        EffectId::STARBREAKER_CASTER => laying.with_form(StarbreakerForm::Slowed),
        EffectId::DRUNKEN_BRAWLER => laying.with_form(DrunkenBrawlerForm::stance(
            u8::try_from(modifier.brew_stance?).ok()?,
            context.brewed_up,
        )),
        // The other form differs in its regeneration alone, which the replay itself tells.
        EffectId::LIQUID_COURAGE => laying.with_form(LiquidCourageForm::Triggered),
        _ => return None,
    })
}

impl ActiveStats {
    fn add_delta(&mut self, delta: StatDelta) {
        let armor = if self.illusion {
            delta.armor_tenths.min(0)
        } else {
            delta.armor_tenths
        };
        self.armor += Fixed::from_ratio(i32::from(armor), 10);
        let total_armor = if self.illusion {
            delta.total_armor_pct.min(0)
        } else {
            delta.total_armor_pct
        };
        self.total_armor_pct += i32::from(total_armor);
        self.regen.0 = (self.regen.0).saturating_add(delta.hp_regen_hundredths);
        self.regen.1 = (self.regen.1).saturating_add(i32::from(delta.mana_regen_hundredths));
        let gained = i32::from(delta.damage);
        self.damage.whole.add(gained, delta.damage_bp);
        self.damage.outgoing_pct =
            (self.damage.outgoing_pct).saturating_add(i32::from(delta.outgoing_damage_pct));
        self.attack_speed += i32::from(delta.attack_speed);
        self.attack_range += i32::from(delta.attack_range);
        self.pace_flat += i32::from(delta.move_speed);
        let pace = delta.move_speed_bp;
        self.pace_bonus += pace.max(0);
        self.pace_slow += pace.min(0);
        let magic_resist = if self.illusion {
            delta.magic_resist_pct.min(0)
        } else {
            delta.magic_resist_pct
        };
        self.magic_resist =
            dotaoss_core::resist_both(self.magic_resist, i32::from(magic_resist) * 100);
        self.status_resist = dotaoss_core::diminishing_both(
            self.status_resist,
            i32::from(delta.status_resist_pct) * 100,
        );
        self.evasion = self
            .evasion
            .or(Odds::percent(delta.evasion_pct.clamp(0, 100) as u8));
    }

    fn add_buff(&mut self, buff: Buff, level: u8, hero: bool, timing: Option<(u32, u32)>) {
        let get = |stat| buff.get(stat, level);
        let mut pace = get(Stat::MovePct);
        if let Some((left, total)) = timing {
            pace = (i64::from(pace) * i64::from(left.min(total)) / i64::from(total.max(1))) as i32;
        }
        self.add_delta(StatDelta {
            armor_tenths: (get(Stat::Armor) * 10) as i16,
            attack_speed: get(Stat::AttackSpeed) as i16,
            attack_range: get(Stat::AttackRange) as i16,
            move_speed: get(Stat::MoveFlat) as i16,
            move_speed_bp: percent_to_bp(pace as i16),
            magic_resist_pct: {
                let creep_resist = get(Stat::MagicResistCreepPct);
                if hero || creep_resist == 0 {
                    get(Stat::MagicResistPct)
                } else {
                    creep_resist
                }
            } as i16,
            status_resist_pct: get(Stat::StatusResistPct) as i16,
            evasion_pct: get(Stat::EvasionPct) as i16,
            damage: get(Stat::Damage) as i16,
            damage_bp: get(Stat::DamagePct) * 100,
            outgoing_damage_pct: get(Stat::OutgoingAttackPct) as i16,
            ..StatDelta::ZERO
        });
        self.base_armor_cut -= get(Stat::BaseArmorPct);
        self.slow_resist =
            dotaoss_core::resist_both(self.slow_resist, get(Stat::SlowResistPct) * 100);
        self.cooldown_cut =
            dotaoss_core::diminishing_both(self.cooldown_cut, get(Stat::CooldownPct) * 100);
        self.vision += get(Stat::Vision);
    }

    fn movement_speed(
        &self,
        base: i32,
        carried: &dotaoss_core::Carried,
        talent: i32,
        slow_talent: i32,
        unbounded: bool,
    ) -> Pace {
        let bonus = carried.lace_speed + carried.flat_move_speed + talent + self.pace_flat;
        let flat = Fixed::from_int(self.pace_base.unwrap_or(base) + bonus)
            + self.boots_speed
            + self.attribute_pace;
        let resist = dotaoss_core::resist_both(
            dotaoss_core::resist_both(carried.slow_resist_bp, self.slow_resist),
            slow_talent * 100,
        );
        let kept = if self.unslowable {
            0
        } else {
            rules::NOMINAL_BP - resist
        };
        let slow = i64::from(self.pace_slow) * i64::from(kept) / i64::from(rules::NOMINAL_BP);
        let mut parts = MoveFold {
            pct_bp: carried.move_speed_pct * 100 + self.pace_bonus + slow as i32,
            fractional_pct: self.pace_bonus_fraction
                + self.pace_slow_fraction.mul_ratio(kept, rules::NOMINAL_BP),
            post_flat: self.stream,
            lowest: Fixed::from_int(rules::MIN_MOVE_SPEED)
                .mul_ratio(rules::NOMINAL_BP + resist, rules::NOMINAL_BP),
            highest: (!self.unbounded && !unbounded)
                .then(|| Fixed::from_int(rules::MAX_MOVE_SPEED.max(self.cap))),
            absolute: self.pace_override.map(Fixed::from_int),
            min: Fixed::from_int(self.floor),
            ..MoveFold::of(flat)
        };
        parts.add_rule(self.move_rule, rules::NOMINAL_BP);
        Pace {
            base: Fixed::from_int(base),
            moves: base != 0 || self.pace_override.is_some(),
            parts,
            share_pct: self.pace_share,
            most: self.most_pace.map(Fixed::from_int),
            settled: self.settled_pace,
        }
    }

    fn add_modifier(&mut self, modifier: StatModifier<'_>, context: &ModifierContext<'_>) {
        let hero = context.kind == UnitKind::Hero;
        if context.debuff_immune
            && modifier.caster_team_is_enemy
            && matches!(
                modifier.name,
                "modifier_ogre_seal_pup_disapproval"
                    | "modifier_visage_grave_chill_debuff"
                    | "modifier_mud_golem_rock_destroy"
                    | "modifier_elder_titan_natural_order_armor"
                    | "modifier_elder_titan_natural_order_magic_resistance"
            )
        {
            return;
        }
        let effect = stat_effect(&modifier);
        let row = effect.and_then(dotaoss_core::effect_def);
        let by_effect = row.and_then(|row| stat_modifier_catalogue().get(row.key));
        if let Some(row) = row
            && (by_effect.is_some() || row.stat.is_some())
        {
            let alone = !matches!(
                row.stack_policy(),
                StackPolicy::Multiple | StackPolicy::PerSource | StackPolicy::PerInflictor
            ) && !is_an_orb(row.id)
                // Dota lays one for each blow, where DotaOSS counts the blows.
                && row.id != EffectId::TOMBSTONE_ZOMBIE_DEATHLUST
                // The druid and his bear roar together, and each hastens whom it frightens.
                && row.id != EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR;
            if alone && self.applied.contains(&row.id) {
                return;
            }
            self.applied.push(row.id);
        }
        if let Some(candidates) = by_effect {
            let source_item = match modifier.inflictor {
                Some(dotaoss_proto::Inflictor::Item(item)) => Some(item),
                _ => None,
            };
            let source_ability = match modifier.inflictor {
                Some(dotaoss_proto::Inflictor::Ability(ability)) => NeutralAbility::of(ability),
                _ => None,
            };
            let mut fitting = candidates
                .iter()
                .filter(|candidate| candidate.is_for(modifier.self_cast));
            let choice = fitting
                .clone()
                .find(|candidate| match candidate {
                    CataloguedModifier::Item(item, _)
                    | CataloguedModifier::Hit(item)
                    | CataloguedModifier::MagicCut(item)
                    | CataloguedModifier::Active(item) => source_item == Some(*item),
                    CataloguedModifier::Neutral(ability) => source_ability == Some(*ability),
                })
                .or_else(|| fitting.next())
                .or_else(|| candidates.first());
            let choice = *choice.expect("catalogued modifier has a source");
            if context.debuff_immune && modifier.caster_team_is_enemy && !choice.pierces_immunity()
            {
                return;
            }
            match choice {
                CataloguedModifier::Item(item, index) => {
                    let kind = ModifierKind::ItemBuff {
                        item,
                        index,
                        amount: modifier.stacks.min(i16::MAX as u32) as i32,
                        since: 0,
                    };
                    let template = dotaoss_core::item_modifier(kind)
                        .expect("catalogued item modifier has a template");
                    let timing = modifier.ticks_left.zip(modifier.ticks_total);
                    self.unslowable |= template.flags.has(ModFlags::UNSLOWABLE)
                        || timing.is_some_and(|(left, total)| {
                            total.saturating_sub(left) < template.unslowable_ticks
                        });
                    self.unbounded |= template.flags.has(ModFlags::UNBOUNDED_SPEED);
                    if let Some(speed) = template.hex_movespeed {
                        self.pace_base = Some(speed);
                    }
                    if let Some(delta) = template.delta {
                        self.add_delta(delta);
                    }
                    if let Some((buff, level)) = kind.stat_buff_for(context.ranged) {
                        self.add_buff(
                            buff,
                            level,
                            hero,
                            timing.filter(|_| template.move_slow_fades()),
                        );
                    }
                }
                CataloguedModifier::Hit(item) => {
                    let hit = dotaoss_core::item_def(item)
                        .and_then(|def| def.on_attack)
                        .expect("catalogued attack debuff");
                    let potency = modifier.potency();
                    self.armor -= hit.armor.mul_ratio(
                        i32::from(potency.for_value(hit.armor_uses_potency).basis_points()),
                        rules::NOMINAL_BP,
                    );
                    let attack_slow = hit.attack_slow_at(context.ranged, potency);
                    // Eye of Skadi alone takes a share of the attack speed.
                    let share = item == ItemId::SKADI;
                    self.attack_speed_pct -= if share { attack_slow } else { 0 };
                    self.add_delta(StatDelta {
                        move_speed_bp: -hit.slow_bp_at(context.ranged, potency),
                        attack_speed: if share { 0 } else { -attack_slow as i16 },
                        ..StatDelta::ZERO
                    });
                }
                CataloguedModifier::MagicCut(item) => {
                    let hit = dotaoss_core::item_def(item)
                        .and_then(|def| def.on_attack)
                        .expect("catalogued attack debuff");
                    self.add_delta(StatDelta {
                        magic_resist_pct: -hit.magic_resist_cut_pct_at(modifier.potency()) as i16,
                        ..StatDelta::ZERO
                    });
                }
                CataloguedModifier::Active(item) => {
                    use dotaoss_core::UseSpec;
                    let speed = dotaoss_core::item_def(item).map_or(0, |def| match def.effect {
                        // Glimmer Cape's speed is flat, and comes once its wearer has faded.
                        UseSpec::Invisibility(spec)
                            if spec.effect == EffectId::GLIMMER_CAPE_FADE =>
                        {
                            if modifier.elapsed >= spec.fade_ticks {
                                self.pace_flat += spec.move_pct;
                            }
                            0
                        }
                        UseSpec::Invisibility(spec) => spec.move_pct,
                        UseSpec::Smoke { move_pct, .. } => {
                            modifier.told_pace.map_or(move_pct, |told| told / 100)
                        }
                        UseSpec::Blink {
                            on_land: Some(dotaoss_core::BlinkLand::Swift { move_pct, .. }),
                            ..
                        } => move_pct,
                        UseSpec::Phase {
                            pct, ranged_pct, ..
                        } => {
                            if context.ranged {
                                ranged_pct
                            } else {
                                pct
                            }
                        }
                        _ => 0,
                    });
                    self.add_delta(StatDelta {
                        move_speed_bp: percent_to_bp(speed as i16),
                        ..StatDelta::ZERO
                    });
                }
                CataloguedModifier::Neutral(ability) => {
                    if let Some(buff) = dotaoss_core::spell_buff(ability) {
                        self.add_buff(buff, modifier.level.max(1), hero, None);
                    }
                }
            }
        }
        if by_effect.is_none()
            && !HAND_LISTED.contains(&modifier.name)
            && self.add_tabled(modifier, context)
        {
            return;
        }
        self.add_scripted_modifier(modifier, context);
    }

    /// What a Source modifier does to its wearer, from the stat table of the effect it names:
    /// the one table the live server lays the effect with. Whether a table took the modifier.
    fn add_tabled(&mut self, modifier: StatModifier<'_>, context: &ModifierContext<'_>) -> bool {
        let Some(effect) = stat_effect(&modifier) else {
            return false;
        };
        let Some(row) = dotaoss_core::effect_def(effect).filter(|row| row.stat.is_some()) else {
            return false;
        };
        if held_back(row, &modifier, context) {
            return true;
        }
        match effect {
            EffectId::DUST_OF_APPEARANCE if !context.hides => return true,
            EffectId::BATTLE_HUNGER if !modifier.faces_away => return true,
            // The Surge that draws it reaches allies immune to magic, and its trail no enemy who is.
            EffectId::DARK_SEER_SURGE_TRAIL if context.debuff_immune => return true,
            _ => {}
        }
        let ability = match modifier.inflictor {
            Some(dotaoss_proto::Inflictor::Ability(ability)) => Some(ability),
            _ => None,
        };
        let rank = if modifier.level > 0 {
            modifier.level
        } else if let Some(rank) = modifier.caster_ability_rank {
            rank
        } else {
            ability.map_or(1, |ability| (context.ability_rank)(ability))
        };
        let grants = modifier.grants(context);
        let values = |value: &Lv, at: usize| {
            use dotaoss_core::heroes::invoker;
            // An invoked spell has no level of its own: each of its numbers goes by an orb's.
            let at = invoker::orb_of(value.value.level_key)
                .and_then(|orb| invoker::ORBS.iter().position(|&other| other == orb))
                .zip(modifier.orb_levels)
                .map_or(at, |(orb, levels)| usize::from(levels[orb].max(1) - 1));
            value.held_at_hero_level(at, grants.level, |grantor| match grantor {
                dotaoss_core::BonusRef::Talent { key, .. } => grants.learned(key),
                dotaoss_core::BonusRef::Scepter => grants.scepter,
                dotaoss_core::BonusRef::Shard => grants.shard,
                _ => false,
            })
        };
        let mut laying = dotaoss_core::Laying::new(usize::from(rank.max(1) - 1), &values)
            .with_stacks(modifier.stacks.clamp(1, u32::from(u16::MAX)) as u16)
            .with_on_caster(modifier.self_cast)
            .with_caster_level(i32::from(grants.level))
            .with_age(modifier.elapsed, modifier.ticks_total.unwrap_or(0));
        match effect {
            // It slows by the health its wearer misses.
            EffectId::CHAKRAM_DEBUFF => {
                laying = laying.with_stacks(context.missing_health_pct);
            }
            EffectId::PSIONIC_TRAP_SLOW => {
                let full =
                    &dotaoss_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_PSIONIC_TRAP_V
                        .trap_max_charge_duration;
                let full = laying.value(full).secs().ticks();
                laying = laying.with_age(modifier.charged.unwrap_or(0).min(full), full);
            }
            _ => {}
        }
        laying = match dotaoss_core::effect_source(effect) {
            Some(dotaoss_core::EffectSource::Item(item)) => laying.with_item(item, rank.max(1), 1),
            Some(dotaoss_core::EffectSource::Neutral(ability)) => {
                laying.with_neutral(ability, rank.max(1))
            }
            None => match modifier.inflictor {
                Some(dotaoss_proto::Inflictor::Item(item)) => {
                    laying.with_item(item, rank.max(1), 1)
                }
                _ => laying,
            },
        };
        let laying = match in_known_form(effect, laying, &modifier, context) {
            Some(laying) => laying,
            None if dotaoss_core::depends_on_form(effect, &laying) => return false,
            None => laying,
        };
        // A stack count of none is of an effect that does not stack, or of one waiting for its
        // first stack.
        if modifier.stacks == 0
            && !matches!(effect, EffectId::CLINKZ_STRAFE | EffectId::CHAKRAM_DEBUFF)
            && !is_an_orb(effect)
            && row.stack_policy() != StackPolicy::Multiple
            && dotaoss_core::effect_stat(effect, &laying)
                != dotaoss_core::effect_stat(effect, &laying.with_stacks(2))
        {
            return true;
        }
        let Some(mut stat) = dotaoss_core::effect_stat(effect, &laying) else {
            return false;
        };
        match effect {
            // Its table gives one stack's worth beside what is left of all of them.
            EffectId::TAILWIND => stat.delta.move_speed_bp = 0,
            EffectId::MOONLIGHT_SHADOW if !context.faded => stat.delta.move_speed_bp = 0,
            // Of Berserker's Sabatons an illusion gets no speed.
            EffectId::UNHOLY_STRENGTH if self.illusion => stat.delta.move_speed_bp = 0,
            // Its table gives the first step.
            EffectId::OPEN_WOUNDS => {
                use dotaoss_core::heroes::life_stealer::data::LIFE_STEALER_OPEN_WOUNDS_V as WOUNDS;
                let step = (modifier.elapsed / rules::TICKS_PER_SECOND) as usize;
                stat.delta.move_speed_bp = WOUNDS.slow_steps.at(step).int() * 100;
            }
            // Its aura lays it anew every moment, and it tells how much it has grown to.
            EffectId::UPHEAVAL => {
                stat.delta.move_speed_bp = modifier.source_damage.unwrap_or(0) * -100;
            }
            EffectId::UPHEAVAL_ALLY => {
                stat.delta.attack_speed = modifier.source_damage.unwrap_or(0) as i16;
            }
            // The passive lies on Brewmaster with no time of its own until damage triggers it.
            EffectId::LIQUID_COURAGE => {
                let Some(told) = modifier.told_pace.filter(|_| modifier.ticks_left.is_some())
                else {
                    return true;
                };
                stat.delta.move_speed_bp = told;
            }
            // It tells what the attacks on its wearer have added.
            EffectId::POISON_TOUCH => {
                stat.delta.move_speed_bp += modifier.told_pace.unwrap_or(0);
            }
            EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO => {
                use dotaoss_core::heroes::bristleback::data::BRISTLEBACK_VISCOUS_NASAL_GOO_V as GOO;
                stat.delta.move_speed_bp -= laying.int(&GOO.base_move_slow) * 100;
                stat.delta.armor_tenths -= (laying.int(&GOO.base_armor) * 10) as i16;
            }
            _ => {
                if let Some(told) = modifier.told_pace {
                    stat.delta.move_speed_bp = told;
                    stat.pace = Fixed::ZERO;
                }
            }
        }
        if TOLD_BY_NO_ENTITY.contains(&effect) {
            let gained = i32::from(stat.delta.damage);
            self.damage.untold.add(gained, stat.delta.damage_bp);
        }
        self.add_stat(stat);
        self.add_rules(effect, &laying, context);
        true
    }

    fn add_stat(&mut self, stat: dotaoss_core::EffectStat) {
        self.add_delta(stat.delta);
        self.attack_speed_fraction += stat.attack_speed;
        self.slow_resist = dotaoss_core::resist_both(self.slow_resist, stat.slow_resist_bp);
        self.armor += if self.illusion {
            stat.armor.min(Fixed::ZERO)
        } else {
            stat.armor
        };
        self.pace_bonus_fraction += stat.pace.max(Fixed::ZERO);
        self.pace_slow_fraction += stat.pace.min(Fixed::ZERO);
        if stat.magic_resist_bp != 0 && (!self.illusion || stat.magic_resist_bp < 0) {
            self.magic_resist = dotaoss_core::resist_both(self.magic_resist, stat.magic_resist_bp);
        }
    }

    /// What an effect with a stat table does beyond the numbers a table holds.
    fn add_rules(
        &mut self,
        effect: EffectId,
        laying: &dotaoss_core::Laying<'_>,
        context: &ModifierContext<'_>,
    ) {
        use dotaoss_core::heroes::{
            alchemist::data::ALCHEMIST_CHEMICAL_RAGE_V as CHEMICAL_RAGE,
            broodmother::data::BROODMOTHER_SPIN_WEB_V as SPIN_WEB,
            lycan::data::LYCAN_SUMMON_WOLVES_HIGHTAIL_V as HIGHTAIL,
            phantom_lancer::data::PHANTOM_LANCER_PHANTOM_EDGE_V as PHANTOM_RUSH,
            snapfire::data::SNAPFIRE_LIL_SHREDDER_V as LIL_SHREDDER,
            tinker::data::TINKER_WARP_GRENADE_V as WARP_GRENADE,
            weaver::data::WEAVER_SHUKUCHI_V as SHUKUCHI,
        };
        self.move_rule = self
            .move_rule
            .and(dotaoss_core::move_speed::effect_move_rule(effect));
        match effect {
            EffectId::SPIN_WEB => self.unbounded |= laying.int(&SPIN_WEB.break_move_cap) > 0,
            EffectId::CHARGE_OF_DARKNESS => self.unbounded = true,
            EffectId::WEAVER_SHUKUCHI => {
                self.unslowable = true;
                self.floor = self.floor.max(laying.int(&SHUKUCHI.min_movespeed_override));
            }
            EffectId::PHANTOM_RUSH_BOOST => {
                self.pace_override = Some(laying.int(&PHANTOM_RUSH.bonus_speed));
            }
            EffectId::LYCAN_WOLF_HIGHTAIL => {
                self.floor = self.floor.max(laying.int(&HIGHTAIL.min_movespeed));
            }
            EffectId::OVERPOWER | EffectId::MARCI_UNLEASH_FLURRY => {
                self.uncapped_attack_speed = true;
            }
            EffectId::LION_FINGER_PUNCH => {
                self.base_range = Some(rules::FINGER_PUNCH_ATTACK_RANGE);
            }
            EffectId::TINKER_WARP_GRENADE => {
                self.range_cut_pct = laying.int(&WARP_GRENADE.range_reduction).clamp(0, 100);
            }
            EffectId::CHEMICAL_RAGE => {
                self.bat = Some(laying.value(&CHEMICAL_RAGE.base_attack_time).secs().0);
            }
            EffectId::SNAPFIRE_LIL_SHREDDER_BUFF => {
                self.bat = Some(laying.value(&LIL_SHREDDER.base_attack_time).secs().0);
            }
            EffectId::LONE_DRUID_TRUE_FORM if !context.ranged => self.range_cap = Some(150),
            _ => {}
        }
    }

    fn apply_passives(
        &mut self,
        context: &ModifierContext<'_>,
        attributes: Attributes,
        source: &SourceStatFacts,
        wears: impl Fn(&str) -> bool,
    ) {
        use dotaoss_core::heroes::{
            obsidian_destroyer::data::OBSIDIAN_DESTROYER_EQUILIBRIUM_V as EQUILIBRIUM,
            phantom_assassin::data::PHANTOM_ASSASSIN_IMMATERIAL_V as IMMATERIAL,
            tiny::data::{TINY_GROW_V as GROW, TINY_INSURMOUNTABLE_V as INSURMOUNTABLE},
        };
        self.apply_range_passives(context, &wears);
        self.apply_slow_resistance_passives(context, attributes, source.health.1, &wears);
        self.apply_resistance_passives(context, &wears);
        if context.broken {
            return;
        }
        let grow_rank = (context.ability_rank)(AbilityId::TINY_GROW);
        if grow_rank > 0 {
            let rank = usize::from(grow_rank - 1);
            self.armor += Fixed::from_int(GROW.bonus_armor.value.at(rank).int());
            self.pace_flat += GROW.move_speed.value.at(rank).int();
            self.attack_speed_pct += GROW.attack_speed_reduction.first().int();
        }
        if !self.illusion
            && ((context.ability_rank)(AbilityId::TINY_INSURMOUNTABLE) > 0
                || wears("modifier_tiny_insurmountable"))
        {
            let strength = attributes.strength.to_int().max(0);
            let slow = strength * INSURMOUNTABLE.str_to_slow_resist_pct.first().int();
            let status = strength * INSURMOUNTABLE.str_to_status_resist_pct.first().int();
            self.slow_resist =
                dotaoss_core::resist_both(self.slow_resist, slow.min(rules::NOMINAL_BP));
            self.status_resist =
                dotaoss_core::diminishing_both(self.status_resist, status.min(rules::NOMINAL_BP));
        }
        let immaterial_rank = (context.ability_rank)(AbilityId::IMMATERIAL);
        if immaterial_rank > 0 {
            let evasion = IMMATERIAL
                .evasion
                .value
                .talented(usize::from(immaterial_rank - 1), context.learned)
                .int();
            self.evasion = self.evasion.or(Odds::percent(evasion.clamp(0, 100) as u8));
        }
        if !self.illusion {
            self.apply_attack_speed_passives(context, attributes, source.health, &wears);
        }
        if !self.illusion
            && ((context.ability_rank)(AbilityId::EQUILIBRIUM) > 0
                || wears("modifier_obsidian_destroyer_equilibrium"))
        {
            let mana_as_speed = EQUILIBRIUM.mana_as_ms.value.talented(0, context.learned).0;
            self.attribute_pace += source.current_mana.mul_ratio(mana_as_speed, 100_000);
        }
    }

    /// The attack range of passives whose modifiers tell nothing of it. Illusions have it too.
    fn apply_range_passives(
        &mut self,
        context: &ModifierContext<'_>,
        wears: &impl Fn(&str) -> bool,
    ) {
        use dotaoss_core::heroes::{
            templar_assassin::data::TEMPLAR_ASSASSIN_PSI_BLADES_V as PSI_BLADES,
            tiny::data::TINY_TREE_GRAB_V as TREE_GRAB,
        };
        if wears("modifier_tiny_tree_grab") && !context.ranged {
            self.least_range = TREE_GRAB.attack_range.first().int();
        }
        if context.broken || !context.ranged {
            return;
        }
        for (ability, range) in [
            (AbilityId::PSI_BLADES, PSI_BLADES.bonus_attack_range.value),
            (AbilityId::TAKE_AIM, rules::TAKE_AIM_PASSIVE_RANGE_VALUE),
        ] {
            let rank = (context.ability_rank)(ability);
            if rank > 0 {
                let range = range.talented(usize::from(rank - 1), context.learned);
                self.attack_range += range.trunc();
            }
        }
    }

    /// The slow resistance of passives whose modifiers tell nothing of it.
    fn apply_slow_resistance_passives(
        &mut self,
        context: &ModifierContext<'_>,
        attributes: Attributes,
        max_health: Fixed,
        wears: &impl Fn(&str) -> bool,
    ) {
        use dotaoss_core::heroes::{
            magnataur::data::MAGNATAUR_SOLID_CORE_V as SOLID_CORE,
            morphling::data::MORPHLING_EBB_AND_FLOW_V as EBB_AND_FLOW,
            primal_beast::data::PRIMAL_BEAST_COLOSSAL_V as COLOSSAL,
        };
        const MOST_BP: i32 = 9_900;
        if self.illusion {
            return;
        }
        let holds = |ability, name| (context.ability_rank)(ability) > 0 || wears(name);
        // Unlike the others, it goes on through Break.
        if holds(AbilityId::COLOSSAL, "modifier_primal_beast_colossal") {
            let steps = max_health.to_int() / COLOSSAL.hp_per_threshold.first().int().max(1);
            let milli = COLOSSAL.base_slow_resist.first().0
                + COLOSSAL.slow_resistance_per_threshold.first().0 * steps;
            let times = if wears("modifier_primal_beast_trample") {
                let more = COLOSSAL.trample_bonus.value.talented(0, context.learned);
                more.int().max(1)
            } else {
                1
            };
            let resist = (milli / 10 * times).clamp(0, MOST_BP);
            self.slow_resist = dotaoss_core::resist_both(self.slow_resist, resist);
        }
        if context.broken {
            return;
        }
        if holds(AbilityId::SOLID_CORE, "modifier_magnataur_solid_core") {
            let percent = SOLID_CORE.slow_resistance.first().int() + i32::from(context.level);
            let resist = (percent * 100).clamp(0, MOST_BP);
            self.slow_resist = dotaoss_core::resist_both(self.slow_resist, resist);
        }
        if holds(
            AbilityId::EBB_AND_FLOW,
            "modifier_morphling_ebb_and_flow_intrinsic",
        ) {
            let resist =
                attributes.strength.to_int() * EBB_AND_FLOW.slow_resist_per_str.first().int();
            let resist = resist.clamp(0, rules::NOMINAL_BP);
            self.slow_resist = dotaoss_core::resist_both(self.slow_resist, resist);
        }
    }

    /// The armor and the magic resistance of passives whose modifiers tell nothing of them.
    fn apply_resistance_passives(
        &mut self,
        context: &ModifierContext<'_>,
        wears: &impl Fn(&str) -> bool,
    ) {
        use dotaoss_core::heroes::{
            antimage::data::ANTIMAGE_COUNTERSPELL_V as COUNTERSPELL,
            dragon_knight::data::DRAGON_KNIGHT_DRAGON_BLOOD_V as DRAGON_BLOOD,
            viper::data::VIPER_CORROSIVE_SKIN_V as CORROSIVE_SKIN,
        };
        if context.broken || self.illusion {
            return;
        }
        if (context.ability_rank)(AbilityId::DRAGON_BLOOD) > 0 {
            let armor = at_hero_level(DRAGON_BLOOD.armor.value, context.level, context.learned);
            let more = &DRAGON_BLOOD.regen_and_armor_multiplier_during_dragon_form;
            let share = if wears("modifier_dragon_knight_dragon_form") {
                100 + more.value.talented(0, context.learned).trunc()
            } else {
                100
            };
            self.armor += Fixed::from_ratio(armor * share, 100_000);
        }
        for (ability, resist) in [
            (AbilityId::COUNTERSPELL, &COUNTERSPELL.magic_resistance),
            (
                AbilityId::CORROSIVE_SKIN,
                &CORROSIVE_SKIN.bonus_magic_resistance,
            ),
        ] {
            let rank = (context.ability_rank)(ability);
            if rank > 0 {
                let resist = resist
                    .value
                    .talented(usize::from(rank - 1), context.learned)
                    .trunc();
                self.magic_resist = dotaoss_core::resist_both(self.magic_resist, resist * 100);
            }
        }
    }

    /// The attack speed, and with it the magic resistance, of passives whose modifiers tell nothing
    /// of it.
    fn apply_attack_speed_passives(
        &mut self,
        context: &ModifierContext<'_>,
        attributes: Attributes,
        (health, max_health): (Fixed, Fixed),
        wears: &impl Fn(&str) -> bool,
    ) {
        use dotaoss_core::heroes::{
            dark_seer::data::DARK_SEER_AGGRANDIZE_V as AGGRANDIZE, huskar::stats::berserkers_blood,
            life_stealer::stats::ghoul_frenzy_attack_speed, void_spirit::stats::intrinsic_edge,
        };
        let rank = |ability| (context.ability_rank)(ability);
        if rank(AbilityId::GHOUL_FRENZY) > 0 || wears("modifier_life_stealer_ghoul_frenzy") {
            self.attack_speed += ghoul_frenzy_attack_speed(context.level);
        }
        let blood_rank = rank(AbilityId::BERSERKERS_BLOOD);
        if blood_rank > 0 && max_health > Fixed::ZERO {
            let blood = berserkers_blood(health, max_health, |value| {
                value
                    .value
                    .talented(usize::from(blood_rank - 1), context.learned)
            });
            self.attack_speed_fraction += blood.attack_speed;
            self.magic_resist = dotaoss_core::resist_both(self.magic_resist, blood.magic_resist_bp);
        }
        if rank(AbilityId::INTRINSIC_EDGE) > 0 || wears("modifier_void_spirit_intrinsic_edge") {
            self.agility_speed_pct = Some(intrinsic_edge().0);
        }
        if rank(AbilityId::AGGRANDIZE) > 0 || wears("modifier_dark_seer_aggrandize") {
            self.attack_speed_fraction += attributes
                .intelligence
                .mul_ratio(AGGRANDIZE.int_to_atkspd.first().0, 1_000)
                .max(Fixed::ZERO);
        }
    }

    // The Source 2 names identify scripted modifiers whose values live in the hero ability rows.
    fn add_scripted_modifier(&mut self, modifier: StatModifier<'_>, context: &ModifierContext<'_>) {
        use dotaoss_core::heroes::{
            alchemist::data::ALCHEMIST_CORROSIVE_WEAPONRY_V as CORROSION,
            bloodseeker::data::BLOODSEEKER_THIRST_V as THIRST,
            chaos_knight::data::CHAOS_KNIGHT_ARMAGEDDON_V as ARMAGEDDON,
            chen::data::CHEN_ZEALOT_V as ZEALOT,
            dark_seer::data::DARK_SEER_SURGE_V as SURGE,
            death_prophet::data::{
                DEATH_PROPHET_SPIRIT_SIPHON_V as SPIRIT_SIPHON,
                DEATH_PROPHET_WITCHCRAFT_V as WITCHCRAFT,
            },
            drow_ranger::data::DROW_RANGER_MULTISHOT_V as MULTISHOT,
            elder_titan::data::ELDER_TITAN_NATURAL_ORDER_V as NATURAL_ORDER,
            enchantress::data::ENCHANTRESS_ENCHANT_V as ENCHANT,
            hoodwink::data::HOODWINK_HUNTERS_BOOMERANG_V as BOOMERANG,
            largo::data::LARGO_SONG_DOUBLE_TIME_V as DOUBLE_TIME,
            life_stealer::data::LIFE_STEALER_OPEN_WOUNDS_V as OPEN_WOUNDS,
            lina::data::LINA_FIERY_SOUL_V as FIERY_SOUL,
            lion::data::LION_MANA_DRAIN_V as MANA_DRAIN,
            lycan::data::{LYCAN_SHAPESHIFT_V as SHAPESHIFT, LYCAN_WOLF_BITE_V as WOLF_BITE},
            monkey_king::data::MONKEY_KING_WUKONGS_COMMAND_V as WUKONGS_COMMAND,
            naga_siren::data::NAGA_SIREN_EELSKIN_V as EELSKIN,
            necrophos::data::NECROLYTE_GHOST_SHROUD_V as GHOST_SHROUD,
            night_stalker::data::NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V as HUNTER_IN_THE_NIGHT,
            nyx_assassin::data::NYX_ASSASSIN_SCARAB_METABOLISM_V as SCARAB_METABOLISM,
            queen_of_pain::data::QUEENOFPAIN_SHADOW_STRIKE_V as SHADOW_STRIKE,
            razor::data::{
                RAZOR_EYE_OF_THE_STORM_V as EYE, RAZOR_UNSTABLE_CURRENT_V as UNSTABLE_CURRENT,
            },
            riki::data::RIKI_SMOKE_SCREEN_V as SMOKE,
            shadow_fiend::data::NEVERMORE_DARK_LORD_V as DARK_LORD,
            shadow_shaman::data::SHADOW_SHAMAN_VOODOO_V as SHAMAN_VOODOO,
            slark::data::SLARK_SHADOW_DANCE_V as SHADOW_DANCE,
            templar_assassin::data::TEMPLAR_ASSASSIN_REFRACTION_V as REFRACTION,
            terrorblade::data::TERRORBLADE_METAMORPHOSIS_V as METAMORPHOSIS,
            treant::data::TREANT_OVERGROWTH_V as OVERGROWTH,
            troll_warlord::data::{
                TROLL_WARLORD_BERSERKERS_RAGE_V as BERSERKERS_RAGE,
                TROLL_WARLORD_SWITCH_STANCE_V as SWITCH_STANCE,
            },
            venomancer::data::VENOMANCER_NOXIOUS_PLAGUE_V as NOXIOUS_PLAGUE,
            windrunner::data::WINDRUNNER_FOCUSFIRE_V as FOCUS_FIRE,
        };
        let rank = |id| {
            usize::from(
                if modifier.level > 0 {
                    modifier.level
                } else if let Some(rank) = modifier.caster_ability_rank {
                    rank
                } else {
                    (context.ability_rank)(id)
                }
                .saturating_sub(1),
            )
        };
        let grants = modifier.grants(context);
        let grown = |key: &str| {
            grants.learned(key)
                || (key == "special_bonus_scepter" && grants.scepter)
                || (key == "special_bonus_shard" && grants.shard)
        };
        let value = |stat: &Lv, id| stat.value.talented(rank(id), grown);
        let hero_level_value = |stat: &Lv| at_hero_level(stat.value, grants.level, grown);
        let mut delta = StatDelta::ZERO;
        match modifier.name {
            "modifier_invisible"
                if modifier.self_cast
                    && context.unseen
                    && !context.broken
                    && !self.cloak_speed
                    && modifier.inflictor
                        == Some(dotaoss_proto::Inflictor::Ability(
                            AbilityId::CLOAK_AND_DAGGER,
                        )) =>
            {
                self.cloak_speed = true;
                let speed = dotaoss_core::heroes::riki::numbers::CLOAK_AND_DAGGER_INVIS_MS_VALUE;
                delta.move_speed_bp = speed
                    .talented(rank(AbilityId::CLOAK_AND_DAGGER), context.learned)
                    .0
                    / 10;
            }
            "modifier_chen_zealot_creep" => {
                let Some(level) = modifier.caster.map(|caster| caster.level) else {
                    return;
                };
                let speed = ZEALOT.movement_speed_bonus.value;
                let mut milli = speed.at(0).0;
                for &(_, bonus) in speed.bonuses {
                    if let dotaoss_core::Bonus::HeroLevels { add, every: 1 } = bonus {
                        milli += add.0 * i32::from(level);
                    }
                }
                delta.move_speed = (milli / 1_000) as i16;
            }
            "modifier_bloodseeker_thirst" if modifier.self_cast && !context.broken => {
                // Source stacks expose the summed missing HP percentage points.
                let max = value(&THIRST.bonus_movement_speed, AbilityId::THIRST).0;
                let span = THIRST.min_bonus_pct.first().int() - THIRST.max_bonus_pct.first().int();
                let pace = i64::from(max) * i64::from(modifier.stacks) / (10 * i64::from(span));
                delta.move_speed_bp = pace.clamp(0, i64::from(i16::MAX)) as i32;
                self.unbounded |= delta.move_speed_bp > 0;
            }
            "modifier_necronomicon_archer_aura" => {
                delta = dotaoss_core::necronomicon_archer_aura(
                    modifier.caster_ability_rank.unwrap_or(modifier.level),
                );
                // Heroes under it are seen to strike no faster.
                if context.kind == UnitKind::Hero {
                    delta.attack_speed = 0;
                }
            }
            "modifier_gyrocopter_afterburner" => self.pace_flat += modifier.stacks as i32,
            "modifier_earthshaker_enchant_totem" => {
                self.attack_range += rules::ENCHANT_TOTEM_BONUS_RANGE;
            }
            "modifier_tidehunter_leviathans_catch_stacks" => {
                let (_, range, _) = dotaoss_core::leviathans_catch_bonuses(modifier.stacks);
                self.attack_range += range;
            }
            // On Slark himself, what it has stolen.
            "modifier_slark_saltwater_shiv_effect" => {
                let level = usize::from(modifier.level.max(1) - 1);
                let steals = rules::SALTWATER_SHIV_MS_STEAL;
                let stolen = steals[level.min(steals.len() - 1)];
                self.pace_flat += if modifier.self_cast { stolen } else { -stolen };
            }
            "modifier_neutral_upgrade" if modifier.self_cast => {
                let steps = modifier.stacks.min(rules::NEUTRAL_UPGRADE_CAP as u32) as i32;
                self.armor += Fixed::from_ratio(rules::NEUTRAL_UPGRADE_ARMOR_HALVES * steps, 2);
                self.attack_speed += rules::NEUTRAL_UPGRADE_ATTACK_SPEED * steps;
            }
            "modifier_elder_titan_ancestral_spirit_buff"
                if modifier.self_cast
                    && modifier.inflictor
                        == Some(dotaoss_proto::Inflictor::Ability(
                            AbilityId::ANCESTRAL_SPIRIT,
                        )) =>
            {
                let level = rank(AbilityId::ANCESTRAL_SPIRIT);
                delta.move_speed_bp = modifier
                    .told_pace
                    .or_else(|| {
                        ancestral_spirit_speed_bonus(
                            modifier.source_damage?,
                            level,
                            context.learned,
                        )
                    })
                    .unwrap_or(0);
            }
            "modifier_elder_titan_natural_order_armor" => {
                self.base_armor_cut = self
                    .base_armor_cut
                    .max(value(&NATURAL_ORDER.armor_reduction_pct, AbilityId::NATURAL_ORDER).int());
            }
            "modifier_elder_titan_natural_order_magic_resistance" => {
                self.base_magic_resist_cut = self.base_magic_resist_cut.max(
                    value(
                        &NATURAL_ORDER.magic_resistance_pct,
                        AbilityId::NATURAL_ORDER,
                    )
                    .int(),
                );
            }
            "modifier_item_consecrated_wraps_speed_buff" => {
                delta.move_speed_bp = percent_to_bp(
                    dotaoss_core::item_def(ItemId::CONSECRATED_WRAPS)
                        .and_then(|item| item.charge_barrier)
                        .map_or(0, |barrier| i16::from(barrier.move_speed_pct)),
                );
            }
            "modifier_disperser_movespeed_buff"
            | "modifier_item_disperser_movespeed_buff"
            | "modifier_item_diffusal_blade_slow"
            | "modifier_item_disperser_slow" => {
                let Some(dotaoss_proto::Inflictor::Item(item)) = modifier.inflictor else {
                    return;
                };
                let Some(dotaoss_core::UseSpec::Purge(spec)) =
                    dotaoss_core::item_def(item).map(|item| item.effect)
                else {
                    return;
                };
                let allied = modifier.name.ends_with("_buff");
                let (amount, rate) = if allied {
                    (spec.ally_speed_pct, spec.ally_rate)
                } else if context.debuff_immune {
                    return;
                } else {
                    (-100, spec.enemy_rate)
                };
                delta.move_speed_bp = percent_to_bp(dotaoss_core::decaying_step_pct(
                    amount,
                    rate,
                    modifier.ticks_left,
                    modifier.ticks_total,
                ) as i16);
            }
            "modifier_chaos_knight_armageddon" if !context.broken => {
                // The live modifier's stack count is the current flat speed bonus.
                let cap = hero_level_value(&ARMAGEDDON.max_bonus_speed) / 1_000;
                delta.move_speed = modifier.stacks.min(cap.max(0) as u32) as i16;
            }
            "modifier_night_stalker_hunter_in_the_night" if context.is_night && !context.broken => {
                delta.move_speed_bp =
                    hero_level_value(&HUNTER_IN_THE_NIGHT.bonus_movement_speed_pct_night) / 10;
                delta.attack_speed =
                    (hero_level_value(&HUNTER_IN_THE_NIGHT.bonus_attack_speed_night) / 1_000)
                        as i16;
                delta.status_resist_pct =
                    (hero_level_value(&HUNTER_IN_THE_NIGHT.bonus_status_resist_night) / 1_000)
                        as i16;
            }
            "modifier_lina_fiery_soul" | "dotaoss_lina_fiery_soul" if !context.broken => {
                // Dota holds them to the cap of the moment, which Supercharged raises.
                let stacks = modifier.stacks.min(100);
                delta.move_speed_bp = value(
                    &FIERY_SOUL.fiery_soul_move_speed_bonus,
                    AbilityId::FIERY_SOUL,
                )
                .0 * stacks as i32
                    / 10;
                delta.attack_speed = (value(
                    &FIERY_SOUL.fiery_soul_attack_speed_bonus,
                    AbilityId::FIERY_SOUL,
                )
                .trunc()
                    * stacks as i32) as i16;
            }
            // With a Scepter she steals from each she siphons, one modifier a victim.
            "modifier_death_prophet_spirit_siphon" => {
                delta.attack_speed =
                    value(&SPIRIT_SIPHON.attack_slow, AbilityId::SPIRIT_SIPHON).trunc() as i16;
            }
            "modifier_death_prophet_spirit_siphon_slow" => {
                delta.attack_speed =
                    -value(&SPIRIT_SIPHON.attack_slow, AbilityId::SPIRIT_SIPHON).trunc() as i16;
            }
            "modifier_queenofpain_shadow_strike_buff" => {
                delta.attack_speed =
                    value(&SHADOW_STRIKE.attack_speed, AbilityId::SHADOW_STRIKE).trunc() as i16;
            }
            // Its table holds whole percents, and a talent makes this one a fraction.
            "modifier_largo_song_speed_burst" => {
                delta.move_speed_bp = value(
                    &DOUBLE_TIME.movespeed_bonus_burst,
                    AbilityId::LARGO_SONG_DOUBLE_TIME,
                )
                .0 / 10;
            }
            "modifier_slark_shadow_dance_passive_regen" => {
                delta.move_speed_bp =
                    value(&SHADOW_DANCE.bonus_movement_speed, AbilityId::SHADOW_DANCE).0 / 10;
            }
            "modifier_nyx_assassin_scarab_metabolism" if !context.broken => {
                let multiplier = SCARAB_METABOLISM
                    .multiplier
                    .value
                    .talented(0, context.learned)
                    .trunc();
                delta.move_speed = (hero_level_value(&SCARAB_METABOLISM.bonus_movement_speed)
                    / 1_000
                    * multiplier) as i16;
            }
            "modifier_death_prophet_witchcraft" if !context.broken => {
                delta.move_speed_bp = hero_level_value(&WITCHCRAFT.movement_speed_pct) / 10;
            }
            "modifier_terrorblade_metamorphosis" => {
                self.base_range = Some(
                    value(
                        &METAMORPHOSIS.tooltip_attack_range,
                        AbilityId::METAMORPHOSIS,
                    )
                    .trunc(),
                );
                self.bat =
                    Some(value(&METAMORPHOSIS.base_attack_time, AbilityId::METAMORPHOSIS).0 as u32);
            }
            "modifier_tower_armor_bonus" | "modifier_tower_aura_bonus" => {
                let tier = modifier
                    .source_tower_tier
                    .unwrap_or(0)
                    .min(rules::TOWER_AURA_ARMOR.len() - 1);
                delta.armor_tenths = rules::TOWER_AURA_ARMOR[tier] as i16 * 10;
            }
            "modifier_flagbearer_creep_aura_effect" => {
                let steps = modifier.stacks.min(rules::FLAGBEARER_AURA_MAGIC_RESIST_CAP);
                delta.magic_resist_pct =
                    (rules::FLAGBEARER_AURA_MAGIC_RESIST_PCT * steps as i32) as i16;
                delta.hp_regen_hundredths = rules::FLAGBEARER_AURA_REGEN;
            }
            "modifier_razor_unstable_current" if !context.broken => {
                delta.move_speed_bp = hero_level_value(&UNSTABLE_CURRENT.movespeed_pct) / 10;
            }
            "modifier_special_bonus_unique_beastmaster_5"
            | "modifier_special_bonus_unique_beastmaster_5_aura"
                if !self.beastmaster_speed =>
            {
                // The talent and its aura can both appear on the same body.
                self.beastmaster_speed = true;
                delta.move_speed = 15;
            }
            "modifier_courier_burst" if context.kind == UnitKind::Courier => {
                delta.move_speed_bp = percent_to_bp(rules::COURIER_BURST_PCT as i16)
            }
            "modifier_fountain_aura_buff" if context.kind == UnitKind::Courier => {
                self.floor = self.floor.max(rules::COURIER_FOUNTAIN_SPEED)
            }
            "modifier_muerta_dead_shot_fear" | "modifier_ringmaster_the_box_buff" => {
                self.unslowable = true;
            }
            // It counts her and those of her illusions that are near.
            "modifier_naga_siren_eelskin" if !context.broken => {
                let each = i64::from(hero_level_value(&EELSKIN.evasion_per_naga));
                let of_whole = i64::from(Odds::WHOLE) / 100_000;
                let parts = each.max(0) * i64::from(modifier.stacks) * of_whole;
                let evasion = Odds::parts(parts.min(i64::from(Odds::WHOLE)) as u32);
                self.evasion = self.evasion.or(evasion);
            }
            "modifier_rune_haste" | "modifier_centaur_stampede" => {
                self.floor = self.floor.max(dotaoss_core::HASTE_RUNE_SPEED);
                self.unslowable = true;
            }
            "modifier_rune_arcane" => {
                self.cooldown_cut = dotaoss_core::diminishing_both(
                    self.cooldown_cut,
                    dotaoss_core::ARCANE_COOLDOWN_CUT_BP,
                );
                self.mana_cut =
                    dotaoss_core::diminishing_both(self.mana_cut, dotaoss_core::ARCANE_MANA_CUT_BP);
            }
            "modifier_dark_seer_surge" => {
                self.floor = self
                    .floor
                    .max(value(&SURGE.speed_boost, AbilityId::SURGE).trunc());
                self.unslowable = true;
            }
            "modifier_windrunner_focusfire" => {
                delta.attack_speed =
                    value(&FOCUS_FIRE.bonus_attack_speed, AbilityId::FOCUSFIRE).trunc() as i16;
                self.uncapped_attack_speed = true;
            }
            "modifier_troll_warlord_switch_stance" if !context.ranged => {
                self.bat = Some(SWITCH_STANCE.base_attack_time.first().secs().0);
                self.base_range = Some(
                    dotaoss_core::heroes::troll_warlord::data::NPC_DOTA_HERO_TROLL_WARLORD
                        .attack_range
                        - SWITCH_STANCE.bonus_range.first().int(),
                );
            }
            "modifier_troll_warlord_berserkers_rage" if !context.ranged && !context.broken => {
                delta.move_speed = value(
                    &BERSERKERS_RAGE.bonus_move_speed,
                    AbilityId::BERSERKERS_RAGE,
                )
                .trunc() as i16;
            }
            // Dota leaves it out of the bonus the entity tells.
            "modifier_templar_assassin_refraction_damage" if modifier.stacks > 0 => {
                let gained = value(&REFRACTION.bonus_damage, AbilityId::REFRACTION).trunc();
                self.damage.whole.add(gained, 0);
                self.damage.untold.add(gained, 0);
            }
            "modifier_monkey_king_fur_army_soldier" => {
                let speed = &WUKONGS_COMMAND.move_speed;
                self.pace_override = Some(value(speed, AbilityId::WUKONGS_COMMAND).trunc());
            }
            "modifier_treant_super_bloom" => {
                let speed = OVERGROWTH
                    .movement_speed
                    .value
                    .talented(0, |bonus| bonus == "special_bonus_scepter");
                self.settled_pace = Some(Fixed::from_int(speed.trunc()));
            }
            // Each carries its hero along at a speed of its own.
            "modifier_phoenix_sun_ray" => self.settled_pace = Some(Fixed::ZERO),
            "modifier_pangolier_gyroshell"
            | "modifier_primal_beast_onslaught_movement_adjustable" => {
                self.settled_pace = Some(Fixed::from_ratio(1, 1_000));
            }
            "modifier_enchantress_enchant_intrinsic_aura" => {
                delta.attack_speed =
                    value(&ENCHANT.bonus_attackspeed, AbilityId::ENCHANT).trunc() as i16;
                delta.armor_tenths =
                    (value(&ENCHANT.bonus_armor, AbilityId::ENCHANT).trunc() * 10) as i16;
            }
            "modifier_hoodwink_hunters_mark" => {
                let slow = value(&BOOMERANG.slow_pct, AbilityId::HOODWINK_HUNTERS_BOOMERANG);
                delta.move_speed_bp = slow.trunc() * -100;
            }
            "modifier_drow_ranger_multishot" => {
                delta.move_speed_bp =
                    value(&MULTISHOT.multishot_movespeed, AbilityId::MULTISHOT).trunc() * -100;
            }
            "modifier_razor_plasma_field_slow" => {
                // How much it slows is what its ring told as it struck.
                delta.move_speed_bp = modifier.stacks.min(100) as i32 * -100;
            }
            "modifier_venomancer_noxious_plague_secondary" => {
                let slow = value(&NOXIOUS_PLAGUE.movement_slow, AbilityId::NOXIOUS_PLAGUE);
                delta.move_speed_bp = slow.trunc() * -100;
            }
            "modifier_lycan_shapeshift" | "modifier_lycan_wolf_bite" => {
                self.base_range = Some(WOLF_BITE.attack_range.first().int());
                self.floor = self
                    .floor
                    .max(value(&SHAPESHIFT.speed, AbilityId::SHAPESHIFT).trunc());
                if context.is_night {
                    self.vision +=
                        value(&SHAPESHIFT.bonus_night_vision, AbilityId::SHAPESHIFT).trunc();
                }
            }
            "modifier_lycan_shapeshift_speed" => {
                self.floor = self
                    .floor
                    .max(value(&SHAPESHIFT.speed, AbilityId::SHAPESHIFT).trunc());
            }
            "modifier_path_movespeed" => {
                self.stream = Fixed::from_ratio(modifier.told_pace.unwrap_or(0), 100);
            }
            // The illusions that charge in line with him go as fast as he does.
            "modifier_chaos_knight_armageddon_charge"
            | "modifier_chaos_knight_armageddon_formation" => {
                self.pace_override = modifier.told_pace.map(|told| told / 100);
            }
            "modifier_silver_edge_debuff" => {
                self.most_pace = dotaoss_core::item_def(ItemId::SILVER_EDGE)
                    .map(|edge| edge.value_int("max_movement_speed"));
            }
            "modifier_alchemist_corrosive_weaponry_debuff" if !context.debuff_immune => {
                let slow = value(&CORROSION.slow_per_stack, AbilityId::CORROSIVE_WEAPONRY);
                delta.move_speed_bp = -(slow.0 / 10 * modifier.stacks as i32);
            }
            "modifier_item_meteor_hammer_burn" => {
                let Some(dotaoss_proto::Inflictor::Item(item)) = modifier.inflictor else {
                    return;
                };
                let slow = dotaoss_core::item_def(item).map_or(0, |def| def.value_int("burn_slow"));
                delta.move_speed_bp = -slow * 100;
            }
            "modifier_satyr_trickster_purge" if !context.debuff_immune => {
                let dotaoss_core::Spell::Cast {
                    act:
                        dotaoss_core::Act::Purge {
                            start_pct, rate, ..
                        },
                    ..
                } = *NeutralAbility::Purge.spell()
                else {
                    return;
                };
                let slow = dotaoss_core::decaying_step_pct(
                    start_pct,
                    u8::try_from(rate).unwrap_or(1),
                    modifier.ticks_left,
                    modifier.ticks_total,
                );
                delta.move_speed_bp = -slow * 100;
            }
            "modifier_lion_mana_drain" => {
                let drawn = value(&MANA_DRAIN.movespeed, AbilityId::MANA_DRAIN).0 / 10;
                delta.move_speed_bp = if !modifier.caster_team_is_enemy {
                    drawn * MANA_DRAIN.ally_pct.first().int() / 100
                } else if context.debuff_immune {
                    0
                } else if context.out_of_mana {
                    -drawn - MANA_DRAIN.movespeed_bonus_when_empty_pct.first().int() * 100
                } else {
                    -drawn
                };
            }
            "modifier_life_stealer_open_wounds_attack_speed_bonus" => {
                let gained = value(&OPEN_WOUNDS.attack_speed_on_target, AbilityId::OPEN_WOUNDS);
                delta.attack_speed = gained.int() as i16;
            }
            // The hex of a Poison Touch. No script holds the number.
            "modifier_hexxed" => self.pace_base = Some(100),
            "modifier_nevermore_presence" => {
                let cut = |stat| value(stat, AbilityId::PRESENCE);
                self.armor += Fixed::from_ratio(cut(&DARK_LORD.presence_armor_reduction).0, 1_000);
                delta.magic_resist_pct =
                    cut(&DARK_LORD.presence_magic_resistance_reduction).int() as i16;
            }
            "modifier_ghost_state"
            | "modifier_item_ethereal_blade_ethereal"
            | "modifier_item_crellas_crozier_active"
            | "modifier_necrolyte_ghost_shroud_active"
                if !context.debuff_immune =>
            {
                let of_item = |item| {
                    let def = dotaoss_core::item_def(item);
                    ["extra_spell_damage_percent", "ethereal_damage_bonus"]
                        .into_iter()
                        .find_map(|key| Some(def?.value_int(key)).filter(|&pct| pct != 0))
                };
                let taken = match modifier.inflictor {
                    Some(dotaoss_proto::Inflictor::Item(item)) => of_item(item),
                    Some(dotaoss_proto::Inflictor::Ability(AbilityId::GHOST_SHROUD)) => {
                        Some(GHOST_SHROUD.bonus_damage.first().int())
                    }
                    _ => None,
                };
                self.ethereal_pct = self.ethereal_pct.max(-taken.unwrap_or(0));
            }
            "modifier_riki_smoke_screen" => {
                self.armor -= Fixed::from_ratio(hero_level_value(&SMOKE.armor_reduction), 1_000);
            }
            "modifier_razor_eye_of_the_storm_armor" => {
                let each = value(&EYE.armor_reduction, AbilityId::EYE_OF_THE_STORM).int();
                self.armor -= Fixed::from_int(each * modifier.stacks.min(1_000) as i32);
            }
            // While he walks to the gate. No script holds the number.
            "modifier_underlord_portal_warp_channel" => self.pace_share = Some(25),
            "modifier_kez_ravens_veil_blind" => self.ravens_blind = true,
            "modifier_bane_nightmare" => self.nightmare = true,
            "modifier_lion_voodoo" => {
                self.pace_base = Some(dotaoss_core::heroes::lion::numbers::HEX_MOVESPEED);
            }
            "modifier_shadow_shaman_voodoo" => {
                self.pace_base =
                    Some(value(&SHAMAN_VOODOO.movespeed, AbilityId::SHADOW_SHAMAN_VOODOO).trunc());
            }
            "modifier_item_polliwog_charm_buff" if context.in_water => {
                delta.move_speed_bp = dotaoss_core::item_by_key("item_polliwog_charm")
                    .and_then(dotaoss_core::item_def)
                    .map_or(0, |charm| charm.value_int("water_movespeed") * 100);
            }
            "modifier_underlord_portal_buff"
            | "modifier_vengefulspirit_wave_of_terror_buff"
            | "modifier_meepo_geomancy"
            | "modifier_kunkka_ghost_ship_damage_absorb"
            | "modifier_spirit_breaker_bull_rush_intrinsic" => {
                delta.move_speed_bp = modifier.told_pace.unwrap_or(0);
            }
            _ => return,
        }
        self.add_delta(delta);
    }
}

/// What a value comes to at a hero's level, in thousandths.
fn at_hero_level(
    value: &dotaoss_core::AbilityValue,
    level: u8,
    learned: impl Fn(&str) -> bool,
) -> i32 {
    let mut milli = value.talented(0, learned).0;
    for &(_, bonus) in value.bonuses {
        if let dotaoss_core::Bonus::HeroLevels { add, every } = bonus
            && every > 0
        {
            milli += add.0 * i32::from(level / every);
        }
    }
    milli
}

/// How much of its health a unit misses, in whole percents.
fn missing_health_pct((health, most): (Fixed, Fixed)) -> u16 {
    if most <= Fixed::ZERO {
        return 0;
    }
    let left = i64::from(health.raw.max(0)) * 100 / i64::from(most.raw);
    (100 - left).clamp(0, 100) as u16
}

fn ancestral_spirit_speed_bonus(
    damage: i32,
    rank: usize,
    learned: &dyn Fn(&str) -> bool,
) -> Option<i32> {
    use dotaoss_core::heroes::elder_titan::data::ELDER_TITAN_ANCESTRAL_SPIRIT_V as SPIRIT;
    let damage = i64::from(damage.max(0));
    let creep_damage = i64::from(SPIRIT.damage_creeps.value.at(rank).int());
    let hero_damage = i64::from(SPIRIT.damage_heroes.value.talented(rank, learned).int());
    let creep_speed = i64::from(SPIRIT.move_pct_creeps.first().0 / 10);
    let hero_speed = i64::from(SPIRIT.move_pct_heroes.value.talented(rank, learned).0 / 10);
    let cap = i64::from(SPIRIT.move_pct_cap.first().int()) * 100;
    // Above this damage, even the least movement per point reaches the cap. Below
    // it, only a small number of hero counts can yield the recorded damage.
    if damage * creep_speed >= cap * creep_damage && damage * hero_speed >= cap * hero_damage {
        return Some(cap as i32);
    }
    let mut known = None;
    for heroes in 0..=damage / hero_damage {
        let remaining = damage - heroes * hero_damage;
        if remaining % creep_damage != 0 {
            continue;
        }
        let speed = (heroes * hero_speed + (remaining / creep_damage) * creep_speed).min(cap);
        if known.is_some_and(|other| other != speed) {
            return None;
        }
        known = Some(speed);
    }
    known.map(|speed| speed as i32)
}

#[derive(Clone, Copy)]
enum CataloguedModifier {
    Item(ItemId, u8),
    Hit(ItemId),
    /// The cut of magic resistance an attack leaves, an effect apart from its slow.
    MagicCut(ItemId),
    Active(ItemId),
    Neutral(NeutralAbility),
}

impl CataloguedModifier {
    /// Whether the modifier is one its item lays on whoever used it, or else one it lays on the
    /// allies around: the two may differ.
    fn is_for(self, user: bool) -> bool {
        let Self::Item(item, index) = self else {
            return true;
        };
        let (grants, self_grants) = match dotaoss_core::item_def(item).map(|def| def.effect) {
            Some(dotaoss_core::UseSpec::Support(spec)) => (spec.grants, spec.self_grants),
            Some(dotaoss_core::UseSpec::TargetEffect(spec)) => (spec.ally_grants, spec.self_grants),
            _ => return true,
        };
        let (laid, spared) = if user && !self_grants.is_empty() {
            (self_grants, grants)
        } else {
            (grants, self_grants)
        };
        laid.contains(&index) || !spared.contains(&index)
    }

    /// Whether what it does to an enemy goes on while that enemy is immune to debuffs.
    fn pierces_immunity(self) -> bool {
        match self {
            Self::Item(item, index) => {
                dotaoss_core::ITEMS[usize::from(item.0)].modifiers[usize::from(index)]
                    .pierces_immunity
            }
            Self::Hit(item) | Self::MagicCut(item) => dotaoss_core::item_def(item)
                .and_then(|def| def.on_attack)
                .is_some_and(|hit| hit.pierces_immunity),
            Self::Active(_) => false,
            Self::Neutral(ability) => dotaoss_core::ability_def(ability.id())
                .is_some_and(|def| def.pierces != dotaoss_core::Pierces::No),
        }
    }
}

fn stat_modifier_catalogue() -> &'static FxHashMap<&'static str, Vec<CataloguedModifier>> {
    static CATALOGUE: std::sync::OnceLock<FxHashMap<&str, Vec<CataloguedModifier>>> =
        std::sync::OnceLock::new();
    CATALOGUE.get_or_init(|| {
        let mut modifiers = FxHashMap::<_, Vec<_>>::default();
        let mut insert = |effect, modifier| {
            if let Some(def) = dotaoss_core::effect_def(effect) {
                modifiers.entry(def.key).or_default().push(modifier);
            }
        };
        for item in &dotaoss_core::ITEMS {
            for (index, modifier) in item.modifiers.iter().enumerate() {
                insert(
                    modifier.effect,
                    CataloguedModifier::Item(item.id, index as u8),
                );
            }
            if let Some(hit) = item.on_attack {
                insert(hit.effect, CataloguedModifier::Hit(item.id));
                if let Some(cut) = hit.magic_resist_cut_effect {
                    insert(cut, CataloguedModifier::MagicCut(item.id));
                }
            }
            let effect = match item.effect {
                dotaoss_core::UseSpec::Invisibility(spec) => Some(spec.effect),
                dotaoss_core::UseSpec::Phase { .. } => Some(EffectId::PHASE_BOOTS_ACTIVE),
                dotaoss_core::UseSpec::Blink {
                    on_land: Some(dotaoss_core::BlinkLand::Swift { .. }),
                    ..
                } => Some(EffectId::SWIFT_BLINK),
                dotaoss_core::UseSpec::Smoke { .. } => Some(EffectId::RUNE_DISGUISE),
                _ => None,
            };
            if let Some(effect) = effect {
                insert(effect, CataloguedModifier::Active(item.id));
            }
        }
        for entry in dotaoss_core::NEUTRAL_ABILITIES {
            if let Some(ability) = NeutralAbility::of(entry.def.id)
                && let Some(effect) = dotaoss_core::spell_effect(ability)
            {
                insert(effect, CataloguedModifier::Neutral(ability));
            }
        }
        modifiers
    })
}

pub(crate) struct StatInputs<'a> {
    pub body: DerivedUnit,
    pub level: u8,
    pub is_ranged: bool,
    pub is_illusion: bool,
    pub is_night: bool,
    pub attributes: Attributes,
    pub base_armor_s2: Option<f32>,
    pub base_mr_pct_s2: Option<f32>,
    pub base_ms_s2: i32,
    pub base_range: Fixed,
    pub base_vision_s2: i32,
    pub base_true_sight: i32,
    pub bat_s2: Option<f32>,
    pub items: &'a [Option<ItemView>],
    pub neutral: Option<NeutralEquipmentView>,
    pub talents: Option<Talents>,
    pub abilities: &'a [AbilityView],
    /// Those it holds that its bar does not show, innate ones among them.
    pub hidden_abilities: &'a [AbilityView],
    pub mod_flags: UnitModifierFlags,
    pub source: SourceStatFacts,
}

#[derive(Default)]
pub(crate) struct SourceStatFacts {
    pub current_mana: Fixed,
    /// The health it holds, and its most.
    pub health: (Fixed, Fixed),
    pub debuff_immune: bool,
    /// Whether it is invisible, revealed or not.
    pub hides: bool,
    /// Whether it is invisible and nothing reveals it.
    pub unseen: bool,
    pub in_water: bool,
    pub roshan_stops: Option<u8>,
}

pub(crate) fn compute_derived_stats(
    inputs: StatInputs<'_>,
    modifiers: &[StatModifier<'_>],
) -> DerivedStats {
    let StatInputs {
        body,
        level,
        is_ranged,
        is_illusion,
        is_night,
        attributes,
        base_armor_s2,
        base_mr_pct_s2,
        base_ms_s2,
        base_range,
        base_vision_s2,
        base_true_sight,
        bat_s2,
        items,
        neutral,
        talents,
        abilities,
        hidden_abilities,
        mod_flags,
        source,
    } = inputs;
    let hero_id = match body {
        DerivedUnit::Hero(id) => Some(id),
        _ => None,
    };
    let talent_keys = match body {
        DerivedUnit::Hero(id) => dotaoss_core::hero_talent_keys(id),
        DerivedUnit::SpiritBear { .. } => {
            Some(&dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_TALENTS)
        }
        DerivedUnit::Other { .. } => None,
    };
    let learned = |key: &str| {
        talent_keys
            .zip(talents)
            .is_some_and(|(keys, learned)| dotaoss_core::has_talent_key_in(keys, learned, key))
    };
    let ability_rank = |id| {
        abilities
            .iter()
            .chain(hidden_abilities)
            .find(|ability| ability.id == id)
            .and_then(|a| a.level)
            .unwrap_or(0)
    };
    let kind = match body {
        DerivedUnit::Hero(_) => UnitKind::Hero,
        DerivedUnit::SpiritBear { .. } => UnitKind::CreepHero,
        DerivedUnit::Other { kind, .. } => kind,
    };
    let mut active = ActiveStats {
        illusion: is_illusion,
        ..ActiveStats::default()
    };
    if ability_rank(AbilityId::TAILWIND) > 0 {
        active.cap = dotaoss_core::heroes::windrunner::data::WINDRUNNER_TAILWIND_V
            .max_movespeed
            .value
            .talented(0, learned)
            .int();
    }
    let mut ranged = abilities
        .iter()
        .find(|ability| ability.id == AbilityId::SWITCH_STANCE)
        .map_or(is_ranged, |stance| !stance.on);
    for modifier in modifiers.iter().filter(|_| hero_id.is_some()) {
        match modifier.name {
            "modifier_lycan_shapeshift" | "modifier_lycan_wolf_bite" => ranged = false,
            "modifier_dragon_knight_dragon_form" | "modifier_terrorblade_metamorphosis" => {
                ranged = true
            }
            _ => {}
        }
    }
    let (mut carried, has_active_gem, boots_speed) = carried_stats(
        if kind == UnitKind::Courier {
            &[]
        } else {
            items
        },
        neutral,
        ranged,
        is_illusion,
        mod_flags.bauble_rank,
    );
    if let Some(neutral) = neutral.filter(|n| n.artifact == dotaoss_core::STONEFEATHER_SATCHEL) {
        let satchel = dotaoss_core::stonefeather_bonus(neutral.active, 100);
        carried.armor += satchel.armor;
        carried.flat_move_speed += satchel.flat_move_speed;
    }
    let shared = abilities
        .iter()
        .find(|ability| ability.id == AbilityId::DIVIDED_WE_STAND)
        .and_then(|ability| ability.level?.checked_sub(1));
    if let Some(rank) = shared.filter(|_| !is_illusion) {
        dotaoss_core::heroes::meepo::stats::apportion_items(&mut carried, usize::from(rank));
    }
    let context = ModifierContext {
        ranged,
        kind,
        level,
        is_night,
        scepter: mod_flags.scepter_active,
        shard: mod_flags.upgrades.shard,
        broken: mod_flags.passives_disabled,
        debuff_immune: source.debuff_immune,
        brewed_up: modifiers
            .iter()
            .any(|modifier| modifier.name == "modifier_brewmaster_drunken_brawler_brewed_up"),
        overclocked: modifiers
            .iter()
            .any(|modifier| modifier.name == "modifier_rattletrap_overclocking"),
        hides: source.hides,
        faded: modifiers
            .iter()
            .any(|modifier| modifier.name == "modifier_invisible"),
        unseen: source.unseen,
        in_water: source.in_water,
        missing_health_pct: missing_health_pct(source.health),
        out_of_mana: source.current_mana <= Fixed::ZERO,
        learned: &learned,
        ability_rank: &ability_rank,
    };
    for modifier in modifiers.iter().copied().filter(|modifier| {
        modifier.name != "modifier_razor_unstable_current"
                // It outlives the Vendetta it quickens.
                && (modifier.name != "modifier_nyx_assassin_vendetta_fast"
                    || modifiers
                        .iter()
                        .any(|other| other.name == "modifier_nyx_assassin_vendetta"))
    }) {
        active.add_modifier(modifier, &context);
    }
    if hero_id == Some(HeroId::RAZOR) && !mod_flags.passives_disabled {
        active.add_scripted_modifier(
            StatModifier {
                name: "modifier_razor_unstable_current",
                ..StatModifier::default()
            },
            &context,
        );
    }
    let upgrades = mod_flags.upgrades;
    let bear = &dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_UNIT;
    let (unit_def, attributes) = match body {
        DerivedUnit::Hero(id) => (dotaoss_core::hero_def(id).map(|d| d.unit), attributes),
        DerivedUnit::SpiritBear {
            level,
            needs_attributes,
        } => {
            let attrs = if needs_attributes {
                dotaoss_core::attributes_at_level(bear, level) + carried.attributes
            } else {
                attributes
            };
            (Some(bear), attrs)
        }
        DerivedUnit::Other { def, .. } => (def, attributes),
    };
    let wears = |name: &str| modifiers.iter().any(|modifier| modifier.name == name);
    active.apply_passives(&context, attributes, &source, wears);
    if let Some(stops) = source.roshan_stops {
        let migration = &dotaoss_core::ROSHAN_MIGRATION;
        active.pace_flat +=
            (i32::from(stops) * migration.speed_per_stop).min(migration.max_speed_bonus);
        active.slow_resist =
            dotaoss_core::resist_both(active.slow_resist, migration.slow_resist_pct * 100);
    }
    // Dota gives Vengeful Spirit the speed Power Treads give a melee hero.
    let treads = items.iter().take(INVENTORY_SLOTS).flatten().find(|item| {
        hero_id == Some(HeroId::VENGEFUL_SPIRIT)
            && item.id == ItemId::POWER_TREADS
            && item.mute_left.is_zero()
    });
    active.boots_speed = treads
        .and_then(|treads| dotaoss_core::item_def(treads.id))
        .map_or(boots_speed, |treads| {
            boots_speed.max(Fixed::from_int(treads.carried.move_speed))
        });
    if !mod_flags.passives_disabled {
        if ability_rank(AbilityId::HORSEPOWER) > 0 || wears("modifier_centaur_horsepower") {
            let data = &dotaoss_core::heroes::centaur::data::CENTAUR_HORSEPOWER_V;
            let fraction = Fixed::from_ratio(data.strength_to_movement_pct.first().int(), 100);
            active.boots_speed = active.boots_speed.max(attributes.strength * fraction);
            active.cap = active.cap.max(600);
        }
        if ability_rank(AbilityId::BRIGHT_SPEED) > 0
            || wears("modifier_keeper_of_the_light_bright_speed")
        {
            use dotaoss_core::heroes::keeper_of_the_light::data::KEEPER_OF_THE_LIGHT_SPIRIT_FORM_V as SPIRIT_FORM;
            use dotaoss_core::heroes::keeper_of_the_light::stats::bright_speed_pace;
            let pace = bright_speed_pace(attributes.intelligence);
            active.attribute_pace += if wears("modifier_keeper_of_the_light_spirit_form") {
                pace * Fixed::from_ratio(
                    100 + SPIRIT_FORM
                        .movement_speed
                        .value
                        .talented(0, learned)
                        .trunc(),
                    100,
                )
            } else {
                pace
            };
        }
    }

    // Sum learned generic stat talents (`special_bonus_*`).
    let mut tal_armor = 0i32;
    let mut tal_as = 0i32;
    let mut tal_range = 0i32;
    let mut tal_ms = 0i32;
    let mut tal_slow_resist = 0i32;
    let mut tal_mr_pct = 0i32;
    let mut tal_sr_pct = 0i32;
    let mut tal_evasion_pct = 0i32;
    let mut tal_night_vision = 0i32;
    let mut tal_cdr_pct = 0i32;
    let mut tal_mana_cut_pct = 0i32;
    if let (Some(learned), Some(keys)) = (talents, talent_keys) {
        for (idx, &key) in keys.iter().enumerate() {
            let Some(slot) = u8::try_from(idx).ok().and_then(TalentSlot::new) else {
                continue;
            };
            if !learned.has(slot) {
                continue;
            }
            if let Some(st) = dotaoss_core::stat_talent(key) {
                match st {
                    StatTalent::Armor(v) => tal_armor += v,
                    StatTalent::AttackSpeed(v) => tal_as += v,
                    StatTalent::AttackRange(v) => tal_range += v,
                    StatTalent::SlowResistance(v) => tal_slow_resist += v,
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

    // Elder Titan and Troll Warlord make armor of their speed and their attack speed.
    let courier_growth = if kind == UnitKind::Courier {
        i32::from(level.saturating_sub(1)) * rules::COURIER_MOVE_SPEED_PER_LEVEL
    } else {
        0
    };
    let base_ms = if hero_id.is_some() {
        base_ms_s2.max(unit_def.map_or(0, |unit| unit.move_speed))
    } else {
        base_ms_s2
    };
    let base_ms = base_ms.saturating_add(courier_growth);
    use dotaoss_core::heroes::morphling::data::MORPHLING_EBB_AND_FLOW_V as EBB_AND_FLOW;
    let ebbs_and_flows = !mod_flags.passives_disabled
        && (ability_rank(AbilityId::EBB_AND_FLOW) > 0
            || modifiers
                .iter()
                .any(|modifier| modifier.name == "modifier_morphling_ebb_and_flow_intrinsic"));
    if ebbs_and_flows {
        active.attribute_pace += attributes
            .agility
            .scale_pct(EBB_AND_FLOW.move_speed_per_agi.first().int());
    }
    let pace = active.movement_speed(
        base_ms,
        &carried,
        tal_ms,
        tal_slow_resist,
        unit_def.is_some_and(|unit| unit.unbounded_pace),
    );
    let move_speed = pace.speed();
    let momentum =
        ability_rank(AbilityId::MOMENTUM) > 0 && !mod_flags.passives_disabled && !is_illusion;
    let momentum = momentum.then(|| (move_speed - Fixed::from_int(base_ms)).max(Fixed::ZERO));
    if let Some(gained) = momentum {
        use dotaoss_core::heroes::elder_titan::data::ELDER_TITAN_MOMENTUM_V as MOMENTUM;
        let share = at_hero_level(MOMENTUM.armor_from_movespeed.value, level, learned);
        active.armor += gained.mul_ratio(share, 100_000);
        let share = MOMENTUM
            .attack_speed_from_movespeed
            .value
            .talented(0, learned);
        active.attack_speed_fraction += gained.scale_pct(share.trunc());
    }

    // 1. Armor: base + agility + items + talents + effects.
    let base_armor = base_armor_s2
        .map(f32_to_fixed)
        .unwrap_or_else(|| unit_def.map_or(Fixed::ZERO, |u| Fixed::from_int(u.armor)));
    let base_armor = base_armor + dotaoss_core::agility_armor(attributes);
    let bonus_armor = if is_illusion {
        carried.armor.min(Fixed::ZERO) + Fixed::from_int(tal_armor.min(0))
    } else {
        carried.armor + Fixed::from_int(tal_armor)
    };
    let armor = base_armor + bonus_armor + active.armor;
    let armor = (armor - base_armor * Fixed::from_ratio(active.base_armor_cut, 100))
        .scale_pct((100 + active.total_armor_pct).max(0));

    // 2. Attack Speed & Attack Timings (Q16.16 matching `dotaoss_server`).
    let base_as = unit_def.map_or(rules::BASE_ATTACK_SPEED, |u| u.attack_speed);
    let agi_as = dotaoss_core::agility_attack_speed(attributes)
        .scale_pct(active.agility_speed_pct.unwrap_or(100));
    let base_and_agi = Fixed::from_int(base_as) + agi_as;
    let base_pct_bonus = if carried.base_attack_speed_pct != 0 {
        Fixed {
            raw: (i64::from(base_and_agi.raw) * i64::from(carried.base_attack_speed_pct) / 100)
                as i32,
        }
    } else {
        Fixed::ZERO
    };
    let moon_as = if upgrades.moon_shard && !is_illusion {
        dotaoss_core::MOON_SHARD_CONSUMED_AS
    } else {
        0
    };
    let raw_as = base_and_agi
        + base_pct_bonus
        + Fixed::from_int(carried.attack_speed + moon_as + tal_as + active.attack_speed)
        + active.attack_speed_fraction;
    let max_as_cap = if active.uncapped_attack_speed {
        Fixed::from_int(1_000)
    } else {
        Fixed::from_int(rules::MAX_ATTACK_SPEED)
    };
    let minimum_as = (base_as + rules::MIN_IAS).max(rules::MIN_ATTACK_SPEED);
    let scaled_as = raw_as
        .max(Fixed::from_int(minimum_as))
        .scale_pct((100 + carried.attack_speed_pct + active.attack_speed_pct).max(0));
    let clamped_as = Fixed {
        raw: scaled_as
            .raw
            .clamp(Fixed::from_int(rules::MIN_ATTACK_SPEED).raw, max_as_cap.raw),
    };
    let armor = if ability_rank(AbilityId::SWITCH_STANCE) > 0 {
        use dotaoss_core::heroes::troll_warlord::data::TROLL_WARLORD_SWITCH_STANCE_V as STANCE;
        let gained = (clamped_as - Fixed::from_int(base_as)).max(Fixed::ZERO);
        let interval = STANCE.attack_speed_interval.first().int().max(1);
        armor + gained.mul_ratio(STANCE.armor_per_interval.first().int(), interval)
    } else {
        armor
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
    let worn = |name: &str| modifiers.iter().any(|modifier| modifier.name == name);
    // A drafted Kez has none of the abilities that would tell, and then wears one stance alone.
    // Another hero may draft an ability of the sai, and fights with his own weapon all the same.
    let sai = hero_id == Some(HeroId::KEZ)
        && (fights_with_sai(abilities)
            || (worn("modifier_kez_sai") && !worn("modifier_kez_katana")));
    let bat_ms = if sai {
        KEZ_WEAPONS.sai_base_attack_time.first().secs().0
    } else {
        bat_ms
    };
    let bat_ms =
        active.bat.unwrap_or(bat_ms) * (100 - carried.bat_reduce_pct).clamp(1, 200) as u32 / 100;
    let base_pt_ms = unit_def.map_or(350, |u| u.attack_point);
    let attack_time = dotaoss_core::attack_duration(bat_ms, clamped_as).max(1);
    let attack_point = dotaoss_core::attack_duration(base_pt_ms, clamped_as).clamp(1, attack_time);

    // 3. Magic Resist: (base + INT) * carried items * talents * effects.
    let base_mr_bp = base_mr_pct_s2
        .map(|p| f32_to_fixed(p).mul_ratio(100, 1).to_int())
        .unwrap_or_else(|| unit_def.map_or(0, |u| u.magic_resist_pct * 100))
        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
    let base_mr = MagicResist::basis_points(base_mr_bp)
        .plus(MagicResist::of_intelligence(attributes.intelligence))
        .scaled(100 - active.base_magic_resist_cut.clamp(0, 100));
    let kept = |bp: i32| if is_illusion { bp.min(0) } else { bp };
    let magic_resist = [
        kept(carried.magic_resist_bp),
        kept(tal_mr_pct * 100),
        active.magic_resist,
        -active.ethereal_pct * 100,
    ]
    .into_iter()
    .filter(|&bp| bp != 0)
    .map(|bp| bp.clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP))
    .fold(base_mr, |resist, bp| {
        resist.both(MagicResist::basis_points(bp))
    })
    .shown();

    // 4. Status Resist: diminishing stacking from items + talents + effects.
    let mut sr_bp = carried.status_resist_bp;
    if tal_sr_pct > 0 {
        sr_bp = dotaoss_core::diminishing_both(sr_bp, tal_sr_pct * 100);
    }
    if active.status_resist > 0 {
        sr_bp = dotaoss_core::diminishing_both(sr_bp, active.status_resist);
    }
    let status_resist = Fixed::from_ratio(sr_bp.clamp(0, rules::NOMINAL_BP), rules::NOMINAL_BP);

    // 5. Evasion: multiplicative stacking via `dotaoss_core::Odds::or`.
    let mut evasion_odds = carried.evasion.or(active.evasion);
    if tal_evasion_pct > 0 {
        evasion_odds = evasion_odds.or(dotaoss_core::Odds::percent(
            tal_evasion_pct.clamp(0, 100) as u8
        ));
    }
    let evasion = evasion_odds.fraction();

    let base_range = if sai {
        Fixed::from_int(KEZ_WEAPONS.sai_attack_range.first().int())
    } else {
        base_range
    };
    let base_range = active.base_range.map_or(base_range, Fixed::from_int);
    let base_range = active
        .range_cap
        .map_or(base_range, |cap| base_range.min(Fixed::from_int(cap)));
    let carried_range = if ranged {
        carried.ranged_range
    } else {
        carried.melee_range
    };
    let mut attack_range = (base_range
        + Fixed::from_int(carried_range + tal_range + active.attack_range))
    .max(Fixed::from_int(active.least_range))
    .scale_pct(100 - active.range_cut_pct);
    if ebbs_and_flows && ranged {
        attack_range += attributes
            .agility
            .scale_pct(EBB_AND_FLOW.attack_range_per_agi.first().int());
    }

    // 7. Vision & True Sight Radius.
    let night_bonus = if is_night {
        carried.night_vision
            + tal_night_vision
            + if upgrades.moon_shard && !is_illusion {
                dotaoss_core::MOON_SHARD_CONSUMED_NIGHT_VISION
            } else {
                0
            }
    } else {
        0
    };
    let mut vision_int = if is_illusion {
        if modifiers.iter().any(|modifier| {
            modifier.name == "modifier_illusion"
                && matches!(
                    modifier.inflictor,
                    Some(dotaoss_proto::Inflictor::Ability(
                        AbilityId::SHADOW_STEP | AbilityId::HAUNT
                    ))
                )
        }) {
            400
        } else {
            dotaoss_core::rules::standard_illusion_vision(is_night)
        }
    } else {
        base_vision_s2
            .saturating_add(night_bonus + active.vision)
            .max(0)
    };
    if carried.vision_reduce_pct != 0 {
        let keep = (100 - carried.vision_reduce_pct).clamp(0, 100);
        vision_int = (i64::from(vision_int) * i64::from(keep) / 100) as i32;
    }
    if mod_flags.ravens_veil_blind || active.ravens_blind {
        // Matches `dotaoss_server/src/game/systems/kez.rs::RAVENS_VEIL_VISION_PCT` (50%).
        vision_int = (i64::from(vision_int) * 50 / 100) as i32;
    }
    if mod_flags.nightmare_blind || active.nightmare {
        vision_int = vision_int.min(200);
    }
    if mod_flags.reflection_illusion {
        vision_int = 0;
    }
    let vision_radius = Fixed::from_int(vision_int.max(0));
    let true_sight_radius = Fixed::from_int(if has_active_gem { 900 } else { base_true_sight });

    // 8. Cast Rates `(cooldown_rate_bp, mana_cost_rate_bp)` when non-nominal.
    let mut cd_cut_bp = carried.cooldown_cut_bp;
    if tal_cdr_pct > 0 {
        cd_cut_bp = dotaoss_core::diminishing_both(cd_cut_bp, tal_cdr_pct * 100);
    }
    if active.cooldown_cut > 0 {
        cd_cut_bp = dotaoss_core::diminishing_both(cd_cut_bp, active.cooldown_cut);
    }
    let mut mana_cut_bp = carried.mana_cost_cut_bp;
    if tal_mana_cut_pct > 0 {
        mana_cut_bp = dotaoss_core::diminishing_both(mana_cut_bp, tal_mana_cut_pct * 100);
    }
    if active.mana_cut > 0 {
        mana_cut_bp = dotaoss_core::diminishing_both(mana_cut_bp, active.mana_cut);
    }
    let cd_rate_bp = rules::NOMINAL_BP
        .saturating_sub(cd_cut_bp)
        .clamp(2_500, 40_000);
    let mana_rate_bp = rules::NOMINAL_BP
        .saturating_sub(mana_cut_bp)
        .clamp(2_500, 40_000);
    let cast_rates = (cd_rate_bp != rules::NOMINAL_BP || mana_rate_bp != rules::NOMINAL_BP)
        .then_some((cd_rate_bp, mana_rate_bp));

    DerivedStats {
        attack_range,
        attributes,
        armor,
        attack_speed,
        attack_speed_fraction,
        attack_time,
        attack_point,
        magic_resist,
        status_resist,
        evasion,
        move_speed,
        pace,
        vision_radius,
        true_sight_radius,
        cast_rates,
        cast_speed: CastSpeed {
            speed_pct: carried.cast_speed_pct,
            time_cut_pct: carried.cast_time_reduction_pct,
        },
        slowed: active.pace_slow < 0 || mod_flags.has_slow,
        damage: active.damage,
        regen_gained: (
            Fixed::from_ratio(active.regen.0, 100),
            Fixed::from_ratio(active.regen.1, 100),
        ),
    }
}

/// Lays out a hero's projected HUD ability bar and builds the `(entity_index, hud_slot)` order map.
#[cfg_attr(not(test), allow(dead_code))]
fn layout_hero_abilities(
    hero_id: HeroId,
    expected_order: &[AbilityId],
    raw_visible: Vec<(u32, bool, AbilityView)>,
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
    rhapsody_modifier: bool,
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    layout_hero_abilities_with_context(
        hero_id,
        expected_order,
        raw_visible,
        hidden_sub_entities,
        rhapsody_modifier,
        false,
        &[],
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
fn layout_hero_abilities_with_context(
    hero_id: HeroId,
    expected_order: &[AbilityId],
    raw_visible: Vec<(u32, bool, AbilityView)>,
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
    rhapsody_modifier: bool,
    primal_spring_channeling: bool,
    replicated_entities: &[u32],
    stolen_entities: &[u32],
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    // The old modifier can stay live on the broadcast where Largo toggles off.
    let rhapsody_active = raw_visible
        .iter()
        .find_map(|(_, hidden, ab)| {
            (!hidden && ab.id == AbilityId::AMPHIBIAN_RHAPSODY).then_some(ab.on)
        })
        .unwrap_or(rhapsody_modifier);
    if hero_id == HeroId::KEZ
        && raw_visible
            .iter()
            .any(|(_, _, ab)| ab.id == AbilityId::SWITCH_DISCIPLINE)
        && raw_visible.iter().all(|(_, s2_hidden, ab)| {
            *s2_hidden
                || dotaoss_core::heroes::kez::KATANA.contains(&ab.id)
                || dotaoss_core::heroes::kez::SAI.contains(&ab.id)
                || matches!(
                    ab.id,
                    AbilityId::SWITCH_DISCIPLINE | AbilityId::SHODO_SAI_PARRY_CANCEL
                )
        })
    {
        let sub_pairs: Vec<(u32, AbilityId)> = hidden_sub_entities
            .iter()
            .map(|&(ent, _, _, parent)| (ent, parent))
            .collect();
        return layout_kez_hud(&raw_visible, &sub_pairs);
    }
    if hero_id == HeroId::INVOKER
        && raw_visible.iter().any(|(_, _, ab)| {
            ab.id == AbilityId::INVOKE || dotaoss_core::heroes::invoker::ORBS.contains(&ab.id)
        })
    {
        return layout_invoker_hud(&raw_visible, hidden_sub_entities);
    }
    if hero_id == HeroId::MORPHLING
        && (raw_visible
            .iter()
            .any(|(_, _, ab)| ab.id == AbilityId::MORPH)
            || hidden_sub_entities
                .iter()
                .any(|&(_, _, ab, _)| ab.id == AbilityId::MORPH_REPLICATE))
    {
        return layout_morphling_hud(
            expected_order,
            &raw_visible,
            hidden_sub_entities,
            replicated_entities,
        );
    }
    if hero_id == HeroId::RUBICK
        && raw_visible
            .iter()
            .any(|(_, _, ab)| ab.id == AbilityId::SPELL_STEAL)
    {
        return layout_rubick_hud(
            expected_order,
            &raw_visible,
            hidden_sub_entities,
            stolen_entities,
            rhapsody_active,
        );
    }
    let mut ordered = in_order(expected_order, raw_visible);
    let holds = |id: AbilityId| ordered.iter().any(|(_, _, ability)| ability.id == id);
    if holds(AbilityId::ATTRIBUTE_SHIFT_AGI) && holds(AbilityId::ATTRIBUTE_SHIFT_STR) {
        return layout_shift_hud(&ordered, hidden_sub_entities);
    }

    while ordered.len() > MAX_ABILITY_SLOTS {
        let first_to_go = (ordered.iter()).rposition(|(_, _, ability)| {
            ability_bar::gives_way(ability)
                && hidden_sub_entities
                    .iter()
                    .all(|&(_, _, _, parent)| parent != ability.id)
        });
        ordered.remove(first_to_go.unwrap_or(ordered.len() - 1));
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
    // songs, Return Chakram, Illuminate End, Song Cancel, Ringmaster souvenirs, etc.), preserving
    // parent `learnable` to match `dotaoss_server/src/game/project.rs::contextual_ability`.
    // Snapshot original slot IDs before swapping so multiple subs sharing one parent (e.g.
    // Ringmaster souvenirs under `EMPTY_SOUVENIR`) all bind to that slot even after one swaps in.
    let original_ids: Vec<AbilityId> = out_abilities.iter().map(|a| a.id).collect();
    // Dota shows the axes of both of Troll's stances, the live server those of the one he is in.
    let in_melee = out_abilities
        .iter()
        .any(|ability| ability.id == AbilityId::SWITCH_STANCE && ability.on);
    for &(sub_ent, sub_s2_hidden, sub_view, parent_id) in hidden_sub_entities {
        if let Some(parent_slot) = original_ids.iter().position(|&id| id == parent_id) {
            out_entity_to_slot.push((sub_ent, parent_slot as u8));
            let is_largo_song = matches!(
                sub_view.id,
                AbilityId::LARGO_SONG_FIGHT_SONG
                    | AbilityId::LARGO_SONG_DOUBLE_TIME
                    | AbilityId::LARGO_SONG_GOOD_VIBRATIONS
            );
            let active_swap = if sub_view.id == AbilityId::WHIRLING_AXES_MELEE {
                in_melee && sub_view.level.is_some_and(|level| level > 0)
            } else if is_largo_song {
                rhapsody_active || (!sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0))
            } else if sub_view.id == AbilityId::PRIMAL_SPRING_EARLY {
                primal_spring_channeling
                    || (!sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0))
            } else {
                !sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0)
            };
            if active_swap {
                let parent_learnable = out_abilities[parent_slot].learnable;
                out_abilities[parent_slot] = AbilityView {
                    learnable: parent_learnable,
                    level: Some(sub_view.level.unwrap_or(0).max(1)),
                    ..sub_view
                };
            }
        }
    }
    (out_abilities, out_entity_to_slot)
}

/// Where the bar of Rubick has the other of a stolen spell and its action.
const COMPANION_PLACE: usize = 7;

/// One ability of a hero: its entity, whether Dota hides it, and its view.
type HeldView = (u32, bool, AbilityView);

/// A bar with a fixed place for each of its buttons, and what each entity is on it.
#[derive(Default)]
struct FixedBar {
    buttons: [Option<AbilityView>; MAX_ABILITY_SLOTS],
    places: Vec<(u32, u8)>,
}

impl FixedBar {
    fn put(&mut self, place: usize, (entity, _, view): HeldView) {
        self.buttons[place] = Some(view);
        self.places.push((entity, place as u8));
    }

    /// The buttons up to the last one, and at least as far as `ultimate`.
    fn finish(self, ultimate: usize) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
        let last = self.buttons.iter().rposition(Option::is_some);
        let count = last.map_or(0, |last| last + 1).max(ultimate + 1);
        let buttons = self.buttons[..count].iter();
        let abilities = buttons.map(|button| button.unwrap_or_else(empty_ability_view));
        (abilities.collect(), self.places)
    }
}

/// The abilities in the `order` of their buttons. What is not in it, such as a creep's ability that
/// Doom devoured, goes last.
fn in_order(order: &[AbilityId], mut held: Vec<HeldView>) -> Vec<HeldView> {
    held.sort_by_key(|(_, _, ability)| {
        let at = order.iter().position(|&id| id == ability.id);
        at.unwrap_or(usize::MAX)
    });
    held
}

/// The bar of who can shift its attributes: the two shifts stand at 3 and 4 and the ultimate, on
/// Morphling the toggle of his form once he has one, at 5.
fn layout_shift_hud(
    raw_visible: &[HeldView],
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    use dotaoss_core::heroes::morphling::{MORPH_HUD, SHIFT_HUD};
    let [agility, strength, ultimate] = [SHIFT_HUD[0], SHIFT_HUD[1], MORPH_HUD].map(usize::from);
    let mut bar = FixedBar::default();
    let mut others = [0, 1, 2, 6, 7].into_iter();
    for &held in raw_visible {
        let id = held.2.id;
        let place = match id {
            AbilityId::ATTRIBUTE_SHIFT_AGI => Some(agility),
            AbilityId::ATTRIBUTE_SHIFT_STR => Some(strength),
            _ if dotaoss_core::ability_def(id).is_some_and(|def| def.ultimate) => Some(ultimate),
            _ => others.next(),
        };
        if let Some(place) = place {
            bar.put(place, held);
        }
    }
    for &(entity, hidden, view, _) in hidden_sub_entities {
        if view.id != AbilityId::MORPH_REPLICATE {
            continue;
        }
        if hidden || view.level.unwrap_or(0) == 0 {
            bar.places.push((entity, MORPH_HUD));
            continue;
        }
        let learnable = bar.buttons[ultimate].and_then(|morph| morph.learnable);
        bar.put(
            ultimate,
            (entity, hidden, AbilityView { learnable, ..view }),
        );
    }
    bar.finish(ultimate)
}

/// Whether an ability is an action that another of `held` offers.
fn is_action_of(id: AbilityId, held: &[HeldView]) -> bool {
    held.iter()
        .any(|(_, _, other)| dotaoss_core::companion_actions(other.id).contains(&id))
}

/// The bar of a Morphling in the form of another hero: that hero's three basic abilities, the
/// actions they offer, usable or not, around the toggle at 5. The innate that comes along is hidden.
fn layout_morphed_hud(
    copied: &[HeldView],
    toggle: Option<HeldView>,
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    let ultimate = usize::from(dotaoss_core::heroes::morphling::MORPH_HUD);
    let mut bar = FixedBar::default();
    let (actions, spells): (Vec<HeldView>, Vec<HeldView>) = copied
        .iter()
        .partition(|(_, _, held)| is_action_of(held.id, copied));
    let gave_place = |spell: AbilityId| {
        let own = dotaoss_core::companion_actions(spell);
        actions
            .iter()
            .any(|(_, hidden, action)| !hidden && own.contains(&action.id))
    };
    let spells = spells
        .into_iter()
        .filter(|(_, hidden, spell)| !hidden || gave_place(spell.id))
        .filter(|(_, _, spell)| !dotaoss_core::is_hero_innate(spell.id));
    for (place, spell) in (0..3).zip(spells) {
        bar.put(place, spell);
    }
    for (place, action) in [3, 4, 6, 7].into_iter().zip(actions) {
        bar.put(place, action);
    }
    if let Some((entity, hidden, view)) = toggle {
        let level = Some(view.level.unwrap_or(0).max(1));
        bar.put(ultimate, (entity, hidden, AbilityView { level, ..view }));
    }
    bar.finish(ultimate)
}

/// Lays out the bar of Morphling, in the form he wears.
fn layout_morphling_hud(
    expected_order: &[AbilityId],
    raw_visible: &[HeldView],
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
    replicated_entities: &[u32],
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    let is_copied = |(entity, _, ability): &HeldView| {
        replicated_entities.contains(entity) || !expected_order.contains(&ability.id)
    };
    let actions = hidden_sub_entities
        .iter()
        .map(|&(entity, hidden, view, _)| (entity, hidden, view));
    let (toggles, actions): (Vec<HeldView>, Vec<HeldView>) =
        actions.partition(|(_, _, view)| view.id == AbilityId::MORPH_REPLICATE);
    let copied: Vec<HeldView> = (raw_visible.iter().copied().filter(is_copied))
        .chain(actions)
        .collect();
    if copied.iter().any(|(_, hidden, _)| !hidden) {
        let mut bar = layout_morphed_hud(&copied, toggles.first().copied());
        let morph = raw_visible
            .iter()
            .find(|(_, _, ability)| ability.id == AbilityId::MORPH);
        bar.1.extend(
            morph.map(|&(entity, _, _)| (entity, dotaoss_core::heroes::morphling::MORPH_HUD)),
        );
        return bar;
    }
    let own = raw_visible.iter().copied();
    let own = own.filter(|held| !is_copied(held)).collect();
    layout_shift_hud(&in_order(expected_order, own), hidden_sub_entities)
}

/// Projects Rubick's HUD matching Dota 7.42a and `dotaoss_server/src/game/systems/rubick_steal.rs`:
/// - `0`: `TELEKINESIS` (replaced by `TELEKINESIS_LAND` / `TELEKINESIS_LAND_SELF` while active)
/// - `1`: `FADE_BOLT`
/// - `2`: `ARCANE_SUPREMACY`
/// - `3`: first stolen spell, or the action of it that can be used (or `EMPTY`)
/// - `4`: second stolen spell with Scepter, likewise (or `EMPTY`)
/// - `5`: `SPELL_STEAL`
/// - `6`: `CURIOSITY` (innate)
/// - `7`: the other of such a pair: the spell while an action of it has its place, else its action
fn layout_rubick_hud(
    expected_order: &[AbilityId],
    raw_visible: &[(u32, bool, AbilityView)],
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
    stolen_entities: &[u32],
    rhapsody_active: bool,
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    let mut hud_slots: [Option<AbilityView>; MAX_ABILITY_SLOTS] = [None; MAX_ABILITY_SLOTS];
    let mut map = Vec::with_capacity(raw_visible.len() + hidden_sub_entities.len());
    let mut used = vec![false; raw_visible.len()];

    for (slot_idx, native_id) in [
        (0usize, AbilityId::TELEKINESIS),
        (1usize, AbilityId::FADE_BOLT),
        (2usize, AbilityId::ARCANE_SUPREMACY),
        (5usize, AbilityId::SPELL_STEAL),
        (6usize, AbilityId::CURIOSITY),
    ] {
        if let Some(pos) = raw_visible
            .iter()
            .enumerate()
            .position(|(i, &(_, _, ab))| !used[i] && ab.id == native_id)
        {
            used[pos] = true;
            let (ent, _, view) = raw_visible[pos];
            hud_slots[slot_idx] = Some(view);
            map.push((ent, slot_idx as u8));
        }
    }

    let stolen: Vec<HeldView> = raw_visible
        .iter()
        .zip(&used)
        .filter(|&(&(entity, _, view), &used)| {
            !used && (stolen_entities.contains(&entity) || !expected_order.contains(&view.id))
        })
        .map(|(&held, _)| held)
        .chain(
            hidden_sub_entities
                .iter()
                .map(|&(entity, hidden, view, _)| (entity, hidden, view)),
        )
        .collect();
    // The songs of a stolen Rhapsody take the places of his own basic abilities below.
    let actions_of = |spell: AbilityId| {
        let own = match spell {
            AbilityId::AMPHIBIAN_RHAPSODY => &[][..],
            _ => dotaoss_core::companion_actions(spell),
        };
        stolen
            .iter()
            .filter(move |(_, _, action)| own.contains(&action.id))
            .copied()
    };
    let can_act = |&(_, hidden, view): &HeldView| !hidden && view.level.unwrap_or(0) > 0;
    let spells = raw_visible.iter().zip(&used).filter(|&(held, &used)| {
        !used
            && stolen.iter().any(|(entity, _, _)| *entity == held.0)
            && !is_action_of(held.2.id, &stolen)
            && (!held.1 || actions_of(held.2.id).any(|action| can_act(&action)))
    });
    // The other of each pair, and whether an action has the place of its spell.
    let mut others: [Option<(HeldView, bool)>; 2] = [None; 2];
    for ((&spell, _), place) in spells.zip([3usize, 4]) {
        let acting = actions_of(spell.2.id).find(can_act);
        let (entity, _, view) = acting.unwrap_or(spell);
        hud_slots[place] = Some(view);
        map.push((entity, place as u8));
        let other = match acting {
            Some(_) => Some(spell),
            None => actions_of(spell.2.id).next(),
        };
        others[place - 3] = other.map(|other| (other, acting.is_some()));
    }
    let [first, second] = others;
    let beside = match (first, second) {
        (Some((_, false)), Some((other, true))) | (None, Some((other, _))) => Some(other),
        (first, _) => first.map(|(other, _)| other),
    };
    if let Some((entity, _, view)) = beside {
        hud_slots[COMPANION_PLACE] = Some(view);
        map.push((entity, COMPANION_PLACE as u8));
    }

    let last_occupied = hud_slots
        .iter()
        .rposition(Option::is_some)
        .unwrap_or(5)
        .max(5);
    let mut abilities: Vec<AbilityView> = hud_slots[..=last_occupied]
        .iter()
        .map(|s| s.unwrap_or_else(empty_ability_view))
        .collect();

    // Bind hidden contextual sub-abilities (Telekinesis Land / Land Self, cancel subs of stolen
    // spells, stolen Amphibian Rhapsody songs replacing slots 0/1/2, and standalone stolen
    // contextual actions such as Ringmaster souvenirs).
    let original_ids: Vec<AbilityId> = abilities.iter().map(|a| a.id).collect();
    for &(sub_ent, sub_s2_hidden, sub_view, parent_id) in hidden_sub_entities {
        if map.iter().any(|&(entity, _)| entity == sub_ent) {
            continue;
        }
        let largo_song_slot = match sub_view.id {
            AbilityId::LARGO_SONG_FIGHT_SONG => Some(0usize),
            AbilityId::LARGO_SONG_DOUBLE_TIME => Some(1usize),
            AbilityId::LARGO_SONG_GOOD_VIBRATIONS => Some(2usize),
            _ => None,
        };
        let target_slot = original_ids
            .iter()
            .position(|&id| id == parent_id)
            .or(largo_song_slot);
        if let Some(parent_slot) = target_slot
            && parent_slot < abilities.len()
        {
            map.push((sub_ent, parent_slot as u8));
            let active_swap = if largo_song_slot.is_some() {
                rhapsody_active || (!sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0))
            } else {
                !sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0)
            };
            if active_swap {
                let parent_learnable = abilities[parent_slot].learnable;
                abilities[parent_slot] = AbilityView {
                    learnable: parent_learnable,
                    level: Some(sub_view.level.unwrap_or(0).max(1)),
                    ..sub_view
                };
            }
        } else if !sub_s2_hidden
            && !matches!(
                sub_view.id,
                AbilityId::TELEKINESIS_LAND
                    | AbilityId::TELEKINESIS_LAND_SELF
                    | AbilityId::MORPH_REPLICATE
            )
            && let Some(open_slot) = [3usize, 4, 7].into_iter().find(|&s| {
                abilities
                    .get(s)
                    .map_or(s < MAX_ABILITY_SLOTS, |a| a.id == AbilityId::EMPTY)
            })
        {
            while abilities.len() <= open_slot {
                abilities.push(empty_ability_view());
            }
            abilities[open_slot] = AbilityView {
                level: Some(sub_view.level.unwrap_or(0).max(1)),
                ..sub_view
            };
            map.push((sub_ent, open_slot as u8));
        }
    }
    (abilities, map)
}

const fn empty_ability_view() -> AbilityView {
    AbilityView {
        enabled: Some(false),
        visible: false,
        id: AbilityId::EMPTY,
        level: Some(0),
        max_level: 0,
        cooldown_left: Ticks::ZERO,
        mana_cost: Some(0),
        range: Some(0),
        aim: dotaoss_proto::Aim::Own,
        passive: true,
        on: false,
        learnable: Some(false),
        charges: 0,
        charge_restore_left: Ticks::ZERO,
    }
}

/// Projects Invoker's HUD (`[QUAS, WEX, EXORT, invoked_0/EMPTY, invoked_1/EMPTY, INVOKE]`)
/// matching `dotaoss_server/src/game/systems/invoker.rs` (`INVOKED_HUD = [3, 4]`, `INVOKE_HUD = 5`).
fn layout_invoker_hud(
    raw_visible: &[(u32, bool, AbilityView)],
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    use dotaoss_core::heroes::invoker::{INVOKED_SPELLS, ORBS};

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

/// Whether these are the abilities of a Kez who holds his sai: the replay tells the range and the
/// attack time of his katana whichever he fights with.
pub(crate) fn fights_with_sai(abilities: &[AbilityView]) -> bool {
    abilities
        .iter()
        .any(|ability| dotaoss_core::heroes::kez::SAI.contains(&ability.id))
}

/// Projects Kez's 6-slot discipline HUD (`[Q, W, E, SWITCH_DISCIPLINE, EMPTY, R]`) matching
/// `dotaoss_server`, including replacing slot 2 (`SHODO_SAI`) with `SHODO_SAI_PARRY_CANCEL` while
/// Shodo Sai Parry is active.
fn layout_kez_hud(
    raw_visible: &[(u32, bool, AbilityView)],
    hidden_sub_entities: &[(u32, AbilityId)],
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    use dotaoss_core::heroes::kez::{DISCIPLINE_HUD, KATANA, SAI, SWITCH_HUD};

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

    let abilities: Vec<AbilityView> = hud_slots
        .into_iter()
        .map(|s| s.unwrap_or_else(empty_ability_view))
        .collect();
    for &(sub_ent, parent_id) in hidden_sub_entities {
        if let Some(parent_slot) = abilities.iter().position(|a| {
            a.id == parent_id
                || dotaoss_core::learn_group(a.id) == dotaoss_core::learn_group(parent_id)
        }) {
            ability_entity_to_slot.push((sub_ent, parent_slot as u8));
        }
    }
    (abilities, ability_entity_to_slot)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_hero_derived_stats(
    body: impl Into<DerivedUnit>,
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
    neutral: Option<NeutralEquipmentView>,
    talents: Option<Talents>,
    upgrades: HeroUpgrades,
    mut mod_flags: UnitModifierFlags,
    effects: &[EffectView],
) -> DerivedStats {
    mod_flags.upgrades = upgrades;
    let modifiers: Vec<_> = effects
        .iter()
        .filter_map(|effect| {
            Some(StatModifier {
                name: dotaoss_core::effect_def(effect.id)?.key,
                stacks: effect.stacks.unwrap_or(0),
                // An effect without a time has been on for a while.
                elapsed: effect
                    .ticks_total
                    .zip(effect.ticks_left)
                    .map_or(3_000, |(total, left)| total.count() - left.count()),
                ticks_left: effect.ticks_left.map(Ticks::count),
                ticks_total: effect.ticks_total.map(Ticks::count),
                ..StatModifier::default()
            })
        })
        .collect();
    compute_derived_stats(
        StatInputs {
            body: body.into(),
            level: 1,
            is_ranged,
            is_illusion,
            is_night,
            attributes,
            base_armor_s2,
            base_mr_pct_s2,
            base_ms_s2,
            base_range: Fixed::ZERO,
            base_vision_s2,
            base_true_sight: 0,
            bat_s2,
            items,
            neutral,
            talents,
            abilities: &[],
            hidden_abilities: &[],
            mod_flags,
            source: SourceStatFacts::default(),
        },
        &modifiers,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn talent_named(hero: HeroId, key: &str) -> Talents {
        let keys = dotaoss_core::hero_talent_keys(hero).expect("a hero with talents");
        let slot = keys.iter().position(|&held| held == key).expect("its own");
        let slot = TalentSlot::new(slot as u8).expect("a talent slot");
        Talents::default()
            .with(slot)
            .expect("the first of its tier")
    }

    /// The Source names the arms of the hand list match.
    fn hand_arm_names() -> Vec<String> {
        let source = include_str!("kit.rs");
        let from = source
            .find("fn add_scripted_modifier")
            .expect("the hand list");
        let to = source
            .find("fn ancestral_spirit_speed_bonus")
            .expect("its end");
        let list = &source[from..to];
        let arms = &list[list.find("match modifier.name {").expect("its match")..];
        let mut names = Vec::new();
        for line in arms.lines() {
            let indent = line.len() - line.trim_start().len();
            if indent == 12
                && (line.trim_start().starts_with('"') || line.trim_start().starts_with("| \""))
            {
                let pattern = line.split("=>").next().unwrap_or(line);
                let pattern = pattern.split(" if ").next().unwrap_or(pattern);
                names.extend(pattern.split('"').skip(1).step_by(2).map(str::to_owned));
            }
        }
        names
    }

    #[test]
    fn every_arm_of_the_hand_list_is_listed_and_every_listed_name_has_an_arm() {
        let arms = hand_arm_names();
        for name in &arms {
            assert!(
                HAND_LISTED.contains(&name.as_str()),
                "{name} has an arm but is not in HAND_LISTED: a stat table would take it first"
            );
        }
        for name in HAND_LISTED {
            assert!(
                arms.iter().any(|arm| arm == name),
                "{name} is in HAND_LISTED but has no arm"
            );
        }
    }

    #[test]
    fn gem_passive_works_while_active_reveal_is_on_cooldown() {
        let item = ItemView {
            id: ItemId::GEM_OF_TRUE_SIGHT,
            charges: None,
            cooldown_left: Ticks::new(35),
            mute_left: Ticks::ZERO,
            mode: None,
            mana_cost: 0,
            range: 0,
            aim: None,
            owner: SlotId::of::<0>(),
            selling: None,
            dispenser: None,
            locked: None,
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        };
        assert!(carried_stats(&[Some(item)], None, false, false, 0).1);
        assert!(!carried_stats(&[Some(item)], None, false, true, 0).1);
    }

    #[test]
    fn a_bauble_strengthens_all_that_the_enchantment_gives() {
        let worn = |artifact: &str, enchantment: &str| {
            let item = |key| dotaoss_core::item_by_key(key).expect("a known item");
            let neutral = NeutralEquipmentView {
                artifact: item(artifact),
                enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
                    item: item(enchantment),
                    level: 3,
                }),
                cooldown_left: Ticks::ZERO,
                mana_cost: None,
                active: true,
            };
            carried_stats(&[], Some(neutral), true, false, 1).0
        };
        let mystical = |artifact| worn(artifact, "item_enhancement_mystical").mana_cost_cut_bp;
        assert_eq!(mystical("item_harmonizer"), 1_500);
        assert_eq!(mystical("item_enchanters_bauble"), 1_650);
        let alert = worn("item_enchanters_bauble", "item_enhancement_alert");
        assert_eq!(alert.ranged_range, 88);
    }

    #[test]
    fn upgraded_bauble_preserves_fractional_fleetfooted_movement_speed() {
        let enchanted = NeutralEquipmentView {
            artifact: dotaoss_core::ENCHANTERS_BAUBLE,
            enchantment: Some(dotaoss_proto::NeutralEnchantmentView {
                item: ItemId(224),
                level: 1,
            }),
            cooldown_left: Ticks::ZERO,
            mana_cost: Some(0),
            active: true,
        };
        let (_, _, speed) = carried_stats(&[], Some(enchanted), false, false, 2);
        assert_eq!(speed, Fixed::from_ratio(667, 4));
    }

    #[test]
    fn broken_regalia_does_not_contribute_carried_damage() {
        let mut neutral = NeutralEquipmentView {
            artifact: ItemId(214),
            enchantment: None,
            cooldown_left: Ticks::ZERO,
            mana_cost: Some(0),
            active: false,
        };
        assert_eq!(
            carried_stats(&[], Some(neutral), false, false, 0)
                .0
                .outgoing_damage_pct,
            0
        );
        neutral.active = true;
        // item_divine_regalia: outgoing_damage 25 (%).
        assert_eq!(
            carried_stats(&[], Some(neutral), false, false, 0)
                .0
                .outgoing_damage_pct,
            25
        );
    }

    #[test]
    fn backpack_grace_uses_first_entry_instead_of_item_mute() {
        let mut seen = FxHashMap::default();
        let seat = SlotId::of::<0>();
        let item = Handle::new(5, 3);
        let pack = INVENTORY_SLOTS;
        assert_eq!(
            observe_backpack_item(&mut seen, seat, item, pack, 100.0),
            (true, rules::BACKPACK_GRACE_TICKS as u8)
        );
        assert_eq!(
            observe_backpack_item(&mut seen, seat, item, pack + 1, 102.0),
            (true, 90)
        );
        assert_eq!(
            observe_backpack_item(&mut seen, seat, item, 0, 103.0),
            (true, 0)
        );
        assert_eq!(
            observe_backpack_item(&mut seen, seat, item, pack, 104.0),
            (true, 0)
        );
    }

    #[test]
    fn item_put_away_from_the_inventory_has_no_backpack_grace() {
        let mut seen = FxHashMap::default();
        let seat = SlotId::of::<0>();
        let item = Handle::new(5, 3);
        assert_eq!(
            observe_backpack_item(&mut seen, seat, item, 0, 100.0),
            (true, 0)
        );
        assert_eq!(
            observe_backpack_item(&mut seen, seat, item, INVENTORY_SLOTS, 101.0),
            (true, 0)
        );
    }

    #[test]
    fn item_waiting_in_the_stash_keeps_its_backpack_grace() {
        let mut seen = FxHashMap::default();
        let seat = SlotId::of::<0>();
        let item = Handle::new(5, 3);
        assert_eq!(
            observe_backpack_item(&mut seen, seat, item, HERO_ITEM_SLOTS, 100.0),
            (false, 0)
        );
        assert_eq!(
            observe_backpack_item(&mut seen, seat, item, INVENTORY_SLOTS, 101.0),
            (true, rules::BACKPACK_GRACE_TICKS as u8)
        );
    }

    #[test]
    fn recycled_item_index_does_not_inherit_backpack_history() {
        let mut seen = FxHashMap::default();
        let seat = SlotId::of::<0>();
        let old = Handle::new(5, 3);
        let new = Handle::new(5, 4);
        observe_backpack_item(&mut seen, seat, old, INVENTORY_SLOTS, 100.0);
        assert_eq!(
            observe_backpack_item(&mut seen, seat, new, INVENTORY_SLOTS, 101.0),
            (true, rules::BACKPACK_GRACE_TICKS as u8)
        );
    }

    #[test]
    fn what_a_unit_holds_off_its_bar_is_told_once_and_as_not_shown() {
        let shown = [stub_ability(AbilityId::ECHO_SLASH)];
        let held = [
            stub_ability(AbilityId::ECHO_SLASH),
            stub_ability(AbilityId::FALCON_RUSH),
            stub_ability(AbilityId::FALCON_RUSH),
        ];
        let hidden = held_off_the_bar(&held, &shown);
        assert_eq!(
            hidden
                .iter()
                .map(|ability| (ability.id, ability.visible, ability.learnable))
                .collect::<Vec<_>>(),
            [(AbilityId::FALCON_RUSH, false, Some(false))]
        );
        let many: Vec<_> = (1..=MAX_HIDDEN_ABILITIES as u16 + 9)
            .map(|id| stub_ability(AbilityId(id)))
            .collect();
        assert_eq!(held_off_the_bar(&many, &[]).len(), MAX_HIDDEN_ABILITIES);
    }

    #[test]
    fn the_time_of_an_aegis_starts_with_who_takes_it() {
        let mut history = KitHistory::default();
        let (first, second) = (Handle::new(300, 1), Handle::new(301, 1));
        assert_eq!(history.aegis_taken_at(first, 1_200.0), 1_200.0);
        assert_eq!(history.aegis_taken_at(first, 1_260.0), 1_200.0);
        assert_eq!(history.aegis_taken_at(second, 1_260.0), 1_260.0);
    }

    #[test]
    fn empty_hero_and_kez_ability_slots_are_never_learnable() {
        assert_eq!(empty_ability_view().learnable, Some(false));
        let (abilities, _) = layout_kez_hud(&[], &[]);
        assert!(!abilities.is_empty());
        assert!(
            abilities
                .iter()
                .all(|a| a.id == AbilityId::EMPTY && a.learnable == Some(false))
        );
    }

    pub(crate) fn stub_ability(id: AbilityId) -> AbilityView {
        AbilityView {
            enabled: None,
            visible: true,
            id,
            level: Some(1),
            max_level: 4,
            cooldown_left: Ticks::ZERO,
            mana_cost: Some(0),
            range: Some(0),
            aim: dotaoss_proto::Aim::Own,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: Ticks::ZERO,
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
        let expected = dotaoss_core::hero_def(HeroId::INVOKER).unwrap().abilities;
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
    fn largo_restores_native_hud_when_the_toggle_ends_before_the_modifier() {
        let native = [
            AbilityId::CATCHY_LICK,
            AbilityId::FROGSTOMP,
            AbilityId::CROAK_OF_GENIUS,
        ];
        let songs = [
            AbilityId::LARGO_SONG_FIGHT_SONG,
            AbilityId::LARGO_SONG_DOUBLE_TIME,
            AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
        ];
        for (on, expected) in [(false, native), (true, songs)] {
            let mut rhapsody = stub_ability(AbilityId::AMPHIBIAN_RHAPSODY);
            rhapsody.on = on;
            let mut raw = native
                .into_iter()
                .enumerate()
                .map(|(slot, id)| (slot as u32 + 1, false, stub_ability(id)))
                .collect::<Vec<_>>();
            raw.push((4, false, rhapsody));
            let hidden = native
                .into_iter()
                .zip(songs)
                .enumerate()
                .map(|(slot, (parent, song))| (slot as u32 + 5, true, stub_ability(song), parent))
                .collect::<Vec<_>>();
            let order = dotaoss_core::hero_def(HeroId::LARGO).unwrap().abilities;
            let (hud, _) = layout_hero_abilities(HeroId::LARGO, order, raw, &hidden, true);
            assert_eq!(
                hud[..3].iter().map(|ab| ab.id).collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[test]
    fn largo_rhapsody_and_contextual_subs_replace_parent_slot_view() {
        let largo_expected = dotaoss_core::hero_def(HeroId::LARGO).unwrap().abilities;
        let mut catchy = stub_ability(AbilityId::CATCHY_LICK);
        catchy.aim = dotaoss_proto::Aim::Unit;
        catchy.learnable = Some(true);
        let mut frog = stub_ability(AbilityId::FROGSTOMP);
        frog.aim = dotaoss_proto::Aim::Point;
        let mut croak = stub_ability(AbilityId::CROAK_OF_GENIUS);
        croak.aim = dotaoss_proto::Aim::Unit;
        let rhapsody = stub_ability(AbilityId::AMPHIBIAN_RHAPSODY);
        let raw_largo = vec![
            (10, false, catchy),
            (11, false, frog),
            (12, false, croak),
            (13, false, rhapsody),
        ];
        let mut s1 = stub_ability(AbilityId::LARGO_SONG_FIGHT_SONG);
        s1.aim = dotaoss_proto::Aim::Own;
        let mut s2 = stub_ability(AbilityId::LARGO_SONG_DOUBLE_TIME);
        s2.aim = dotaoss_proto::Aim::Own;
        let mut s3 = stub_ability(AbilityId::LARGO_SONG_GOOD_VIBRATIONS);
        s3.aim = dotaoss_proto::Aim::Own;
        let subs = vec![
            (20, false, s1, AbilityId::CATCHY_LICK),
            (21, false, s2, AbilityId::FROGSTOMP),
            (22, false, s3, AbilityId::CROAK_OF_GENIUS),
        ];
        let (hud, map) =
            layout_hero_abilities(HeroId::LARGO, largo_expected, raw_largo, &subs, true);
        assert_eq!(hud[0].id, AbilityId::LARGO_SONG_FIGHT_SONG);
        assert_eq!(hud[0].aim, dotaoss_proto::Aim::Own);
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
        let timber_expected = dotaoss_core::hero_def(HeroId::SHREDDER).unwrap().abilities;
        let mut chakram = stub_ability(AbilityId::CHAKRAM);
        chakram.aim = dotaoss_proto::Aim::Point;
        let mut ret = stub_ability(AbilityId::RETURN_CHAKRAM);
        ret.aim = dotaoss_proto::Aim::Own;
        let (thud, _) = layout_hero_abilities(
            HeroId::SHREDDER,
            timber_expected,
            vec![(30, false, chakram)],
            &[(31, false, ret, AbilityId::CHAKRAM)],
            false,
        );
        assert_eq!(thud[0].id, AbilityId::RETURN_CHAKRAM);
        assert_eq!(thud[0].aim, dotaoss_proto::Aim::Own);
    }

    #[test]
    fn a2_free_talents_do_not_require_ability_points() {
        // Since Dota 7.40+, talents spend their own talent points at levels 10/15/20/25/27/28/29/30
        // rather than `m_iAbilityPoints` (matching `dotaoss_server::World::can_learn_talent`), while
        // manual Attribute Bonus still requires `ability_points > 0`.
        let (may_learn_zero, may_attr_zero) =
            compute_talent_eligibility(HeroId::PUDGE, Talents::default(), 0, 15, 0, true);
        assert!(
            may_learn_zero.has(TalentSlot::of::<0>())
                && may_learn_zero.has(TalentSlot::of::<1>())
                && may_learn_zero.has(TalentSlot::of::<2>())
                && may_learn_zero.has(TalentSlot::of::<3>())
                && !may_learn_zero.has(TalentSlot::of::<4>()),
            "tiers 10 and 15 must be learnable at level 15 even when ability_points == 0, got {may_learn_zero:?}"
        );
        assert!(
            !may_attr_zero,
            "manual Attribute Bonus must still require ability_points > 0"
        );

        let (may_learn_one, may_attr_one) =
            compute_talent_eligibility(HeroId::PUDGE, Talents::default(), 0, 15, 1, true);
        assert_eq!(may_learn_one, may_learn_zero);
        assert!(may_attr_one);

        // At level 27 with one talent taken in each tier, the second tier-1 talent opens with 0 pts.
        let one_per_tier = Talents::default()
            .with(TalentSlot::of::<0>())
            .expect("valid talent slot")
            .with(TalentSlot::of::<2>())
            .expect("valid talent slot")
            .with(TalentSlot::of::<4>())
            .expect("valid talent slot")
            .with(TalentSlot::of::<6>())
            .expect("valid talent slot");
        let (may_learn_27, _) =
            compute_talent_eligibility(HeroId::PUDGE, one_per_tier, 7, 27, 0, true);
        assert!(
            may_learn_27.has(TalentSlot::of::<1>()) && !may_learn_27.has(TalentSlot::of::<3>()),
            "level 27 opens the second tier-1 talent even with 0 ability_points"
        );

        let (blocked_talents, blocked_attr) =
            compute_talent_eligibility(HeroId::PUDGE, Talents::default(), 0, 15, 1, false);
        assert_eq!(blocked_talents, Talents::default());
        assert!(!blocked_attr);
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

    fn stat_inputs<'a>(body: DerivedUnit) -> StatInputs<'a> {
        StatInputs {
            body,
            level: 1,
            is_ranged: false,
            is_illusion: false,
            is_night: false,
            attributes: Attributes::ZERO,
            base_armor_s2: Some(0.0),
            base_mr_pct_s2: Some(0.0),
            base_ms_s2: 325,
            base_range: Fixed::ZERO,
            base_vision_s2: 1800,
            base_true_sight: 0,
            bat_s2: Some(1.7),
            items: &[],
            neutral: None,
            talents: None,
            abilities: &[],
            hidden_abilities: &[],
            mod_flags: UnitModifierFlags::default(),
            source: SourceStatFacts::default(),
        }
    }

    #[test]
    fn lane_creep_under_kobold_speed_aura_gains_twelve_percent_movement_speed() {
        let inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepMelee,
            def: Some(&dotaoss_core::MELEE_CREEP),
        });
        let aura = StatModifier {
            name: "modifier_kobold_taskmaster_speed_aura_bonus",
            level: 1,
            ..StatModifier::default()
        };
        let derived = compute_derived_stats(inputs, &[aura]);
        assert_eq!(derived.move_speed, Fixed::from_int(364));
    }

    #[test]
    fn mud_golem_death_passive_does_not_slow_its_wearer() {
        let mut inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepNeutral,
            def: None,
        });
        inputs.base_ms_s2 = 370;
        let passive = StatModifier {
            name: "modifier_mud_golem_rock_destroy",
            self_cast: true,
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(inputs, &[passive]).move_speed,
            Fixed::from_int(370)
        );
    }

    #[test]
    fn a_boar_is_not_slowed_by_the_poison_it_gives() {
        let speed = |poison| {
            let mut inputs = stat_inputs(DerivedUnit::Other {
                kind: UnitKind::Summon,
                def: None,
            });
            inputs.base_ms_s2 = 320;
            compute_derived_stats(inputs, &[poison]).move_speed
        };
        let mut poison = StatModifier {
            name: "modifier_beastmaster_boar_poison",
            self_cast: true,
            ..StatModifier::default()
        };
        assert_eq!(speed(poison), Fixed::from_int(320));
        poison.name = "modifier_beastmaster_boar_poison_effect";
        poison.self_cast = false;
        assert_eq!(speed(poison), Fixed::from_int(288));
    }

    #[test]
    fn a_forged_spirit_attacks_as_far_as_the_quas_it_was_made_of() {
        let units = &dotaoss_core::heroes::FORGED_SPIRIT_UNITS;
        for by_exort in units {
            let range = Fixed::from_int(by_exort[3].attack_range);
            assert_eq!(forged_spirit_range(by_exort[3].max_hp), range);
        }
        assert!(forged_spirit_range(units[0][0].max_hp) > Fixed::from_int(200));
        assert_ne!(units[0][0].attack_range, units[6][0].attack_range);
    }

    #[test]
    fn roshan_shrugs_off_a_quarter_of_a_slow() {
        let mut inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::Roshan,
            def: None,
        });
        inputs.base_ms_s2 = 270;
        let devotion = StatModifier {
            name: "modifier_roshan_devotion_aura",
            self_cast: true,
            level: 1,
            ..StatModifier::default()
        };
        let slow = StatModifier {
            name: "modifier_item_witch_blade_slow",
            inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::WITCH_BLADE)),
            caster_team_is_enemy: true,
            level: 1,
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(inputs, &[devotion, slow]).move_speed,
            Fixed::from_ratio(3510, 16),
        );
    }

    #[test]
    fn enemy_mud_golem_burst_slows_a_living_golem() {
        let inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepNeutral,
            def: None,
        });
        let slow = StatModifier {
            name: "modifier_mud_golem_rock_destroy",
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(inputs, &[slow]).move_speed,
            Fixed::from_ratio(975, 4),
        );
    }

    #[test]
    fn zealot_uses_the_persuaders_level_for_any_recipient() {
        let creep = || {
            stat_inputs(DerivedUnit::Other {
                kind: UnitKind::CreepNeutral,
                def: None,
            })
        };
        let zealot = StatModifier {
            name: "modifier_chen_zealot_creep",
            caster: Some(CasterFacts {
                hero: HeroId::CHEN,
                talents: Talents::default(),
                level: 12,
                scepter: false,
                shard: false,
            }),
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(creep(), &[]).move_speed,
            Fixed::from_int(325)
        );
        assert_eq!(
            compute_derived_stats(creep(), &[zealot]).move_speed,
            Fixed::from_int(354)
        );
    }

    #[test]
    fn an_immune_unit_keeps_disapproval_in_the_source_without_its_slow() {
        let slow = StatModifier {
            name: "modifier_ogre_seal_pup_disapproval",
            level: 3,
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        let base = stat_inputs(HeroId::TINY.into());
        let immune = StatInputs {
            source: SourceStatFacts {
                debuff_immune: true,
                ..SourceStatFacts::default()
            },
            ..stat_inputs(HeroId::TINY.into())
        };
        assert_eq!(
            compute_derived_stats(base, &[slow]).move_speed,
            Fixed::from_int(325).scale_pct(81)
        );
        assert_eq!(
            compute_derived_stats(immune, &[slow]).move_speed,
            Fixed::from_int(325)
        );
    }

    #[test]
    fn brewed_up_storm_stance_uses_the_replicated_stance() {
        let inputs = || stat_inputs(HeroId::BREWMASTER.into());
        let storm = StatModifier {
            name: "modifier_brewmaster_drunken_brawler_passive",
            level: 4,
            self_cast: true,
            brew_stance: Some(1),
            ..StatModifier::default()
        };
        let brewed = StatModifier {
            name: "modifier_brewmaster_drunken_brawler_brewed_up",
            self_cast: true,
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(inputs(), &[brewed]).move_speed,
            Fixed::from_int(325)
        );
        assert_eq!(
            compute_derived_stats(inputs(), &[storm]).move_speed,
            Fixed::from_ratio(715, 2)
        );
        assert_eq!(
            compute_derived_stats(inputs(), &[storm, brewed]).move_speed,
            Fixed::from_ratio(1625, 4)
        );
    }

    #[test]
    fn liquid_courage_changes_speed_only_once_triggered_and_by_what_it_tells() {
        let speed = |told, ticks_left| {
            let courage = StatModifier {
                name: "modifier_brewmaster_liquid_courage_passive",
                level: 1,
                self_cast: true,
                told_pace: Some(told * 100),
                ticks_left,
                ticks_total: ticks_left.map(|_| 150),
                ..StatModifier::default()
            };
            compute_derived_stats(stat_inputs(HeroId::BREWMASTER.into()), &[courage]).move_speed
        };
        assert_eq!(speed(0, None), Fixed::from_int(325), "the passive waits");
        assert_eq!(speed(30, Some(140)), Fixed::from_ratio(845, 2));
        assert_eq!(speed(-10, Some(110)), Fixed::from_ratio(585, 2));
    }

    /// The speed of an Axe of 325 under one modifier, invisible or in the river or neither.
    fn speed_under(modifier: StatModifier<'_>, source: SourceStatFacts) -> Fixed {
        let inputs = StatInputs {
            source,
            ..stat_inputs(HeroId::AXE.into())
        };
        compute_derived_stats(inputs, &[modifier]).move_speed
    }

    #[test]
    fn a_modifier_that_tells_its_speed_change_changes_it_by_that() {
        for (name, told, speed) in [
            ("modifier_smoke_of_deceit", 25, Fixed::from_ratio(1625, 4)),
            ("modifier_smoke_of_deceit", 0, Fixed::from_int(325)),
            (
                "modifier_monkey_king_spring_slow",
                -40,
                Fixed::from_int(195),
            ),
            ("modifier_underlord_portal_buff", 12, Fixed::from_int(364)),
        ] {
            let modifier = StatModifier {
                name,
                level: 1,
                told_pace: Some(told * 100),
                caster_team_is_enemy: told < 0,
                ..StatModifier::default()
            };
            assert_eq!(
                speed_under(modifier, SourceStatFacts::default()),
                speed,
                "{name} at {told}%"
            );
        }
    }

    /// How fast a hero of 325 moves under `modifier`, laid on it by an enemy, and at what armor.
    fn under_an_enemys(modifier: StatModifier<'_>) -> DerivedStats {
        let modifier = StatModifier {
            level: modifier.level.max(1),
            caster_team_is_enemy: true,
            ..modifier
        };
        compute_derived_stats(stat_inputs(HeroId::AXE.into()), &[modifier])
    }

    #[test]
    fn an_illusions_skadi_slows_by_the_share_it_works_with() {
        let slow = |effectiveness| {
            under_an_enemys(StatModifier {
                name: "modifier_item_skadi_slow",
                inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::SKADI)),
                effectiveness,
                ..StatModifier::default()
            })
        };
        let (none, whole, fifth) = (
            under_an_enemys(StatModifier::default()),
            slow(None),
            slow(Some(2_000)),
        );
        let lost = |stats: &DerivedStats| none.move_speed.raw - stats.move_speed.raw;
        assert!(lost(&whole) > 0);
        assert_eq!(lost(&fifth), lost(&whole) / 5);
        let lost = |stats: &DerivedStats| none.attack_speed - stats.attack_speed;
        assert_eq!(lost(&whole), 25);
        assert_eq!(lost(&fifth), 5);
    }

    #[test]
    fn a_slow_that_tells_its_own_strength_slows_by_that() {
        for (name, told, speed) in [
            ("modifier_windrunner_powershot_slow", -2_890, 7_110),
            ("modifier_keeper_of_the_light_radiant_bind", -3_800, 6_200),
            // Thirteen percent of its own at the first rank, and what attacks have added.
            ("modifier_dazzle_poison_touch", -1_250, 7_450),
            // A haste, and with an enemy's name on it only here.
            ("modifier_kunkka_ghost_ship_damage_absorb", 2_450, 12_450),
        ] {
            let slowed = under_an_enemys(StatModifier {
                name,
                told_pace: Some(told),
                ..StatModifier::default()
            });
            assert_eq!(
                slowed.move_speed,
                Fixed::from_int(325).mul_ratio(speed, 10_000),
                "{name}"
            );
        }
    }

    #[test]
    fn the_river_carries_by_as_much_as_its_modifier_tells() {
        let river = StatModifier {
            name: "modifier_path_movespeed",
            told_pace: Some(4_436),
            self_cast: true,
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(stat_inputs(HeroId::AXE.into()), &[river]).move_speed,
            Fixed::from_int(325) + Fixed::from_ratio(4_436, 100)
        );
    }

    #[test]
    fn silver_edge_holds_whoever_it_struck_to_two_hundred() {
        let struck = StatModifier {
            name: "modifier_silver_edge_debuff",
            level: 1,
            ..StatModifier::default()
        };
        let haste = StatModifier {
            name: "modifier_rune_haste",
            ..StatModifier::default()
        };
        let speed = |modifiers: &[StatModifier<'_>]| {
            compute_derived_stats(stat_inputs(HeroId::AXE.into()), modifiers).move_speed
        };
        assert_eq!(speed(&[struck]), Fixed::from_int(200));
        assert_eq!(speed(&[struck, haste]), Fixed::from_int(200));
    }

    #[test]
    fn corrosive_weaponry_slows_by_a_share_a_stack() {
        let slowed = under_an_enemys(StatModifier {
            name: "modifier_alchemist_corrosive_weaponry_debuff",
            level: 2,
            stacks: 10,
            ..StatModifier::default()
        });
        assert_eq!(slowed.move_speed, Fixed::from_int(325).scale_pct(70));
    }

    #[test]
    fn nasal_goo_slows_and_strips_armor_by_its_base_and_by_a_share_a_stack() {
        let none = under_an_enemys(StatModifier::default());
        let slowed = under_an_enemys(StatModifier {
            name: "modifier_bristleback_viscous_nasal_goo",
            level: 4,
            stacks: 2,
            ..StatModifier::default()
        });
        assert_eq!(
            slowed.move_speed,
            Fixed::from_int(325).scale_pct(100 - 12 - 2 * 12)
        );
        assert_eq!(slowed.armor, none.armor - Fixed::from_int(4 + 2 * 4));
    }

    #[test]
    fn a_chakram_slows_more_the_more_health_its_victim_misses() {
        let speed = |health| {
            let inputs = StatInputs {
                source: SourceStatFacts {
                    health: (Fixed::from_int(health), Fixed::from_int(1_000)),
                    ..SourceStatFacts::default()
                },
                ..stat_inputs(HeroId::AXE.into())
            };
            let chakram = StatModifier {
                name: "modifier_shredder_chakram_debuff",
                level: 1,
                caster_team_is_enemy: true,
                ..StatModifier::default()
            };
            compute_derived_stats(inputs, &[chakram]).move_speed
        };
        assert_eq!(speed(1_000), Fixed::from_int(325).scale_pct(95));
        assert_eq!(speed(880), Fixed::from_int(325).scale_pct(85));
    }

    #[test]
    fn a_psionic_trap_slows_by_how_long_it_had_charged_and_not_by_how_long_ago_it_went_off() {
        let speed = |charged, elapsed| {
            under_an_enemys(StatModifier {
                name: "modifier_templar_assassin_trap_slow",
                charged: Some(charged),
                elapsed,
                ticks_left: Some(150 - elapsed),
                ticks_total: Some(150),
                ..StatModifier::default()
            })
            .move_speed
        };
        assert_eq!(speed(0, 100), Fixed::from_int(325).scale_pct(80));
        assert_eq!(speed(105, 0), Fixed::from_int(325).scale_pct(50));
        assert_eq!(speed(105, 100), speed(105, 0));
    }

    #[test]
    fn a_trickster_satyrs_purge_wears_off_by_steps() {
        let speed = |left| {
            under_an_enemys(StatModifier {
                name: "modifier_satyr_trickster_purge",
                ticks_left: Some(left),
                ticks_total: Some(120),
                ..StatModifier::default()
            })
            .move_speed
        };
        for (left, slow) in [(100, 80), (90, 64), (60, 48), (30, 32), (10, 16)] {
            let slowed = Fixed::from_int(325).scale_pct(100 - slow);
            assert_eq!(speed(left), slowed.max(Fixed::from_int(100)));
        }
    }

    #[test]
    fn a_meteor_burns_and_slows_by_its_items_number() {
        let slowed = under_an_enemys(StatModifier {
            name: "modifier_item_meteor_hammer_burn",
            inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::METEOR_HAMMER)),
            ..StatModifier::default()
        });
        assert_eq!(slowed.move_speed, Fixed::from_int(325).scale_pct(85));
    }

    #[test]
    fn a_charge_out_of_a_rift_goes_at_the_speed_it_tells() {
        for name in [
            "modifier_chaos_knight_armageddon_charge",
            "modifier_chaos_knight_armageddon_formation",
        ] {
            let charge = StatModifier {
                name,
                level: 1,
                self_cast: true,
                told_pace: Some(84_600),
                ..StatModifier::default()
            };
            assert_eq!(
                stats_wearing(HeroId::CHAOS_KNIGHT, &[charge]).move_speed,
                Fixed::from_int(846),
                "{name}"
            );
        }
    }

    #[test]
    fn a_refraction_and_a_jingu_mastery_strike_for_more_than_the_entity_tells() {
        let untold = |hero, name, stacks| {
            let stats = stats_wearing(hero, &[worn_by_itself(name, 4, stacks)]);
            assert_eq!(stats.damage.untold, stats.damage.whole);
            stats.damage.untold.points
        };
        let refraction = "modifier_templar_assassin_refraction_damage";
        assert_eq!(untold(HeroId::TEMPLAR_ASSASSIN, refraction, 3), 60);
        assert_eq!(untold(HeroId::TEMPLAR_ASSASSIN, refraction, 0), 0);
        let jingu = "modifier_monkey_king_quadruple_tap_bonuses";
        assert!(untold(HeroId::MONKEY_KING, jingu, 4) > 100);
    }

    #[test]
    fn what_the_entity_tells_of_a_heros_damage_is_not_counted_twice() {
        let empowered = worn_by_itself("modifier_magnataur_empower", 4, 0);
        let damage = stats_wearing(HeroId::MAGNATAUR, &[empowered]).damage;
        assert!(damage.whole.base_bp > 0);
        assert_eq!(damage.untold, crate::attack_damage::DamageGain::default());
    }

    #[test]
    fn a_soldier_of_wukong_runs_to_its_place_at_a_pace_of_its_own() {
        let soldier = worn_by_itself("modifier_monkey_king_fur_army_soldier", 1, 0);
        let slowed = worn_by_itself("modifier_drow_ranger_multishot", 1, 0);
        let stats = stats_wearing(HeroId::MONKEY_KING, &[soldier, slowed]);
        assert_eq!(stats.move_speed, Fixed::from_int(700));
    }

    /// How much faster a modifier makes a hero, and an illusion of his.
    fn hastened(hero: HeroId, modifier: StatModifier<'_>) -> [Fixed; 2] {
        [false, true].map(|is_illusion| {
            let speed = |modifiers: &[_]| {
                let inputs = StatInputs {
                    is_illusion,
                    ..stat_inputs(hero.into())
                };
                compute_derived_stats(inputs, modifiers).move_speed
            };
            speed(&[modifier]) - speed(&[])
        })
    }

    #[test]
    fn an_illusion_of_nyx_runs_as_fast_as_he_does() {
        let scarab = worn_by_itself("modifier_nyx_assassin_scarab_metabolism", 1, 0);
        let [hero, illusion] = hastened(HeroId::NYX_ASSASSIN, scarab);
        assert!(hero > Fixed::ZERO);
        assert_eq!(illusion, hero);
    }

    #[test]
    fn berserkers_sabatons_hasten_a_hero_and_no_illusion_of_his() {
        let active = StatModifier {
            inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::BERSERKERS_SABATONS)),
            ..worn_by_itself("modifier_item_berserkers_sabatons_active", 1, 0)
        };
        let [hero, illusion] = hastened(HeroId::CHAOS_KNIGHT, active);
        assert!(hero > Fixed::ZERO);
        assert_eq!(illusion, Fixed::ZERO);
    }

    #[test]
    fn an_illusion_of_troll_fights_in_melee_when_its_modifier_says_so() {
        let flags = |troll_melee| UnitModifierFlags {
            troll_melee,
            ..UnitModifierFlags::default()
        };
        assert!(runs_by_its_modifier(AbilityId::SWITCH_STANCE, flags(true)));
        assert!(!runs_by_its_modifier(
            AbilityId::SWITCH_STANCE,
            flags(false)
        ));
        assert!(!runs_by_its_modifier(AbilityId::FERVOR, flags(true)));
    }

    #[test]
    fn marcis_flurry_attacks_faster_than_any_other_can() {
        let flurry = StatModifier {
            name: "modifier_marci_unleash_flurry",
            level: 1,
            self_cast: true,
            stacks: 5,
            ..StatModifier::default()
        };
        let stats = compute_derived_stats(stat_inputs(HeroId::MARCI.into()), &[flurry]);
        assert!(
            stats.attack_speed > rules::MAX_ATTACK_SPEED,
            "{}",
            stats.attack_speed
        );
    }

    /// A hero that holds `ability`, at rank `level`.
    fn holding<'a>(hero: HeroId, held: &'a [AbilityView; 1]) -> StatInputs<'a> {
        StatInputs {
            abilities: held,
            ..stat_inputs(hero.into())
        }
    }

    #[test]
    fn slow_resistance_of_a_passive_takes_its_share_off_a_slow() {
        let slow = StatModifier {
            name: "modifier_item_meteor_hammer_burn",
            inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::METEOR_HAMMER)),
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        let kept = |hero, ability, level, broken| {
            let held = [AbilityView {
                level: Some(1),
                ..stub_ability(ability)
            }];
            let inputs = StatInputs {
                level,
                source: SourceStatFacts {
                    health: (Fixed::from_int(500), Fixed::from_int(2_050)),
                    ..SourceStatFacts::default()
                },
                attributes: Attributes {
                    strength: Fixed::from_int(50),
                    agility: Fixed::ZERO,
                    intelligence: Fixed::ZERO,
                },
                mod_flags: UnitModifierFlags {
                    passives_disabled: broken,
                    ..UnitModifierFlags::default()
                },
                ..holding(hero, &held)
            };
            let speed = compute_derived_stats(inputs, &[slow]).move_speed;
            // Of the fifteen percent of the slow, in hundredths of a percent.
            let lost = i64::from(Fixed::from_int(325).raw - speed.raw) * 10_000;
            (lost + lost.signum()) / i64::from(Fixed::from_int(325).raw)
        };
        // A quarter less, and one more each level.
        assert_eq!(
            kept(HeroId::MAGNATAUR, AbilityId::SOLID_CORE, 6, false),
            1_050
        );
        assert_eq!(
            kept(HeroId::MAGNATAUR, AbilityId::SOLID_CORE, 6, true),
            1_500
        );
        // A tenth, and three quarters of a percent for each hundred of its health.
        for broken in [false, true] {
            let kept = kept(HeroId::PRIMAL_BEAST, AbilityId::COLOSSAL, 6, broken);
            assert_eq!(kept, 1_125);
        }
    }

    #[test]
    fn passives_that_reach_further_lengthen_the_range() {
        let range = |hero, ability, ranged| {
            let held = [AbilityView {
                level: Some(4),
                ..stub_ability(ability)
            }];
            let inputs = StatInputs {
                is_ranged: ranged,
                base_range: Fixed::from_int(500),
                ..holding(hero, &held)
            };
            compute_derived_stats(inputs, &[]).attack_range.to_int() - 500
        };
        use dotaoss_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_PSI_BLADES_V as PSI;
        assert_eq!(
            range(HeroId::TEMPLAR_ASSASSIN, AbilityId::PSI_BLADES, true),
            PSI.bonus_attack_range.at(3).int()
        );
        assert_eq!(
            range(HeroId::TEMPLAR_ASSASSIN, AbilityId::PSI_BLADES, false),
            0
        );
        assert!(range(HeroId::SNIPER, AbilityId::TAKE_AIM, true) > 0);
    }

    #[test]
    fn what_a_hero_swings_or_eats_lengthens_its_range_and_a_flare_cuts_it() {
        let range = |name, stacks| {
            let modifier = StatModifier {
                name,
                level: 1,
                stacks,
                ..StatModifier::default()
            };
            let inputs = StatInputs {
                base_range: Fixed::from_int(150),
                ..stat_inputs(HeroId::AXE.into())
            };
            compute_derived_stats(inputs, &[modifier]).attack_range
        };
        assert_eq!(range("modifier_item_boots", 0), Fixed::from_int(150));
        assert_eq!(
            range("modifier_tiny_tree_grab", 5).to_int(),
            dotaoss_core::heroes::tiny::data::TINY_TREE_GRAB_V
                .attack_range
                .first()
                .int()
        );
        assert_eq!(
            range("modifier_earthshaker_enchant_totem", 0).to_int(),
            150 + rules::ENCHANT_TOTEM_BONUS_RANGE
        );
        assert_eq!(
            range("modifier_tidehunter_leviathans_catch_stacks", 7),
            Fixed::from_int(164)
        );
        assert_eq!(
            range("modifier_tinker_warp_grenade", 0),
            Fixed::from_int(90)
        );
    }

    #[test]
    fn talents_hasten_attacks_inside_a_chronosphere_and_on_an_open_wound() {
        for (hero, name, talent, more) in [
            (
                HeroId::FACELESS_VOID,
                "modifier_faceless_void_chronosphere_speed",
                "special_bonus_unique_faceless_void",
                80,
            ),
            (
                HeroId::LIFE_STEALER,
                "modifier_life_stealer_open_wounds_attack_speed_bonus",
                "special_bonus_unique_lifestealer_4",
                50,
            ),
        ] {
            let speed = |talents| {
                let inputs = StatInputs {
                    talents: Some(talents),
                    ..stat_inputs(hero.into())
                };
                let modifier = StatModifier {
                    name,
                    level: 1,
                    self_cast: true,
                    ..StatModifier::default()
                };
                compute_derived_stats(inputs, &[modifier]).attack_speed
            };
            let learned = talent_named(hero, talent);
            assert_eq!(speed(learned) - speed(Talents::default()), more, "{name}");
        }
    }

    #[test]
    fn what_lets_magic_through_lowers_the_magic_resistance_told() {
        let base = under_an_enemys(StatModifier::default()).magic_resist;
        let item = |key| dotaoss_core::item_by_key(key).map(dotaoss_proto::Inflictor::Item);
        for (name, inflictor, effectiveness, more) in [
            ("modifier_nevermore_presence", None, None, 110),
            ("modifier_ghost_state", item("item_ghost"), None, 130),
            (
                "modifier_item_ethereal_blade_ethereal",
                item("item_ethereal_blade"),
                None,
                130,
            ),
            (
                "modifier_necrolyte_ghost_shroud_active",
                Some(dotaoss_proto::Inflictor::Ability(AbilityId::GHOST_SHROUD)),
                None,
                120,
            ),
            (
                "modifier_devastator_debuff",
                item("item_devastator"),
                None,
                115,
            ),
            (
                "modifier_devastator_debuff",
                item("item_devastator"),
                Some(2_000),
                103,
            ),
        ] {
            let laid = under_an_enemys(StatModifier {
                name,
                level: 4,
                inflictor,
                effectiveness,
                ..StatModifier::default()
            });
            let taken = |resist: Fixed| i64::from((Fixed::ONE - resist).raw);
            let ratio = taken(laid.magic_resist) * 1_000 / taken(base);
            assert!((ratio - more * 10).abs() <= 1, "{name}: {ratio}");
        }
    }

    #[test]
    fn shadow_fiends_presence_takes_armor_by_its_rank() {
        let armor = |level| {
            under_an_enemys(StatModifier {
                name: "modifier_nevermore_presence",
                level,
                ..StatModifier::default()
            })
            .armor
        };
        let own = under_an_enemys(StatModifier::default()).armor;
        assert_eq!(own - armor(1), Fixed::from_ratio(5, 2));
        assert_eq!(own - armor(4), Fixed::from_int(7));
    }

    #[test]
    fn vengeful_spirit_gets_the_speed_treads_give_a_melee_hero() {
        let treads = [Some(equipped_stat_item(ItemId::POWER_TREADS))];
        let gained = |hero: HeroId| {
            let speed = |items| {
                let inputs = StatInputs {
                    items,
                    is_ranged: true,
                    ..stat_inputs(hero.into())
                };
                compute_derived_stats(inputs, &[]).move_speed
            };
            speed(&treads) - speed(&[])
        };
        assert_eq!(gained(HeroId::LUNA), Fixed::from_int(45));
        assert_eq!(gained(HeroId::VENGEFUL_SPIRIT), Fixed::from_int(55));
    }

    #[test]
    fn underlord_walks_to_his_gate_at_a_quarter_of_his_speed() {
        let channel = StatModifier {
            name: "modifier_underlord_portal_warp_channel",
            level: 1,
            self_cast: true,
            ..StatModifier::default()
        };
        // Below the least any slow leaves.
        assert_eq!(
            speed_under(channel, SourceStatFacts::default()),
            Fixed::from_ratio(325, 4)
        );
    }

    #[test]
    fn immunity_to_debuffs_holds_a_surges_trail_off() {
        let speed = |debuff_immune| {
            speed_under(
                StatModifier {
                    name: "modifier_dark_seer_surge_trail",
                    level: 4,
                    inflictor: Some(dotaoss_proto::Inflictor::Ability(AbilityId::SURGE)),
                    caster_team_is_enemy: true,
                    caster: Some(CasterFacts {
                        hero: HeroId::DARK_SEER,
                        talents: Talents::default(),
                        level: 15,
                        scepter: false,
                        shard: true,
                    }),
                    ..StatModifier::default()
                },
                SourceStatFacts {
                    debuff_immune,
                    ..SourceStatFacts::default()
                },
            )
        };
        assert_eq!(speed(false), Fixed::from_int(325).scale_pct(65));
        assert_eq!(speed(true), Fixed::from_int(325));
    }

    /// The stats of a hero of level 20 that holds `ability` at rank `rank`, under `modifiers`.
    fn passive_of(
        hero: HeroId,
        ability: AbilityId,
        rank: u8,
        broken: bool,
        modifiers: &[StatModifier<'_>],
    ) -> DerivedStats {
        let held = [AbilityView {
            level: Some(rank),
            ..stub_ability(ability)
        }];
        let inputs = StatInputs {
            level: 20,
            mod_flags: UnitModifierFlags {
                passives_disabled: broken,
                ..UnitModifierFlags::default()
            },
            ..holding(hero, &held)
        };
        compute_derived_stats(inputs, modifiers)
    }

    #[test]
    fn dragon_blood_armors_by_level_and_half_again_in_the_form_of_a_dragon() {
        let armor = |rank, broken, modifiers: &[StatModifier<'_>]| {
            let (hero, ability) = (HeroId::DRAGON_KNIGHT, AbilityId::DRAGON_BLOOD);
            passive_of(hero, ability, rank, broken, modifiers).armor
        };
        let form = StatModifier {
            name: "modifier_dragon_knight_dragon_form",
            level: 1,
            self_cast: true,
            ..StatModifier::default()
        };
        let none = armor(0, false, &[]);
        assert_eq!(armor(1, false, &[]) - none, Fixed::from_int(12));
        let in_form = armor(1, false, &[form]) - armor(0, false, &[form]);
        assert_eq!(in_form, Fixed::from_int(18));
        assert_eq!(armor(1, true, &[]), none);
    }

    #[test]
    fn momentum_makes_armor_of_the_speed_elder_titan_gains() {
        let armor = |rank, modifiers: &[StatModifier<'_>]| {
            let (hero, ability) = (HeroId::ELDER_TITAN, AbilityId::MOMENTUM);
            passive_of(hero, ability, rank, false, modifiers).armor
        };
        let hastened = StatModifier {
            name: "modifier_smoke_of_deceit",
            told_pace: Some(2_000),
            level: 1,
            ..StatModifier::default()
        };
        assert_eq!(armor(1, &[]), armor(0, &[]));
        // A fifth more than 325, at 7% and half a percent a level.
        assert_eq!(
            armor(1, &[hastened]) - armor(0, &[hastened]),
            Fixed::from_int(65).mul_ratio(17, 100)
        );
    }

    #[test]
    fn troll_warlord_makes_armor_of_his_attack_speed() {
        let armor = |rank, modifiers: &[StatModifier<'_>]| {
            let (hero, ability) = (HeroId::TROLL_WARLORD, AbilityId::SWITCH_STANCE);
            passive_of(hero, ability, rank, false, modifiers).armor
        };
        let quick = StatModifier {
            name: "modifier_item_assault_positive",
            level: 1,
            ..StatModifier::default()
        };
        let gained = |rank| armor(rank, &[quick]) - armor(rank, &[]);
        assert_eq!(gained(1) - gained(0), Fixed::from_int(1));
    }

    #[test]
    fn counterspell_and_corrosive_skin_resist_magic_by_rank() {
        for (hero, ability, percent) in [
            (HeroId::ANTIMAGE, AbilityId::COUNTERSPELL, 35),
            (HeroId::VIPER, AbilityId::CORROSIVE_SKIN, 25),
        ] {
            let taken = |rank, broken| {
                let stats = passive_of(hero, ability, rank, broken, &[]);
                i64::from((Fixed::ONE - stats.magic_resist).raw)
            };
            let share = taken(4, false) * 1_000 / taken(0, false);
            assert!((share - (1_000 - percent * 10)).abs() <= 1, "{share}");
            assert_eq!(taken(4, true), taken(0, false));
        }
    }

    #[test]
    fn a_storm_and_a_shards_smoke_take_armor() {
        let own = under_an_enemys(StatModifier::default()).armor;
        let storm = under_an_enemys(StatModifier {
            name: "modifier_razor_eye_of_the_storm_armor",
            stacks: 6,
            ..StatModifier::default()
        });
        assert_eq!(own - storm.armor, Fixed::from_int(6));
        let smoke = |shard| {
            let caster = CasterFacts {
                hero: HeroId::RIKI,
                talents: Talents::default(),
                level: 15,
                scepter: false,
                shard,
            };
            under_an_enemys(StatModifier {
                name: "modifier_riki_smoke_screen",
                caster: Some(caster),
                ..StatModifier::default()
            })
            .armor
        };
        assert_eq!(own - smoke(false), Fixed::ZERO);
        assert_eq!(own - smoke(true), Fixed::from_int(5));
    }

    #[test]
    fn a_mana_drain_slows_an_enemy_and_hastens_an_ally() {
        let speed = |of_an_enemy, mana| {
            let inputs = StatInputs {
                source: SourceStatFacts {
                    current_mana: Fixed::from_int(mana),
                    ..SourceStatFacts::default()
                },
                ..stat_inputs(HeroId::AXE.into())
            };
            let drain = StatModifier {
                name: "modifier_lion_mana_drain",
                level: 1,
                caster_team_is_enemy: of_an_enemy,
                ..StatModifier::default()
            };
            compute_derived_stats(inputs, &[drain]).move_speed
        };
        let base = Fixed::from_int(325);
        assert_eq!(speed(true, 100), base.scale_pct(85));
        assert_eq!(speed(true, 0), base.scale_pct(70));
        assert_eq!(speed(false, 100), base.mul_ratio(1_075, 1_000));
    }

    #[test]
    fn what_a_spell_leaves_on_its_own_caster_does_not_slow_him() {
        for name in [
            "modifier_undying_bite",
            "modifier_treant_natures_grasp_damage",
        ] {
            let speed = |self_cast| {
                speed_under(
                    StatModifier {
                        name,
                        level: 1,
                        self_cast,
                        caster_team_is_enemy: !self_cast,
                        ..StatModifier::default()
                    },
                    SourceStatFacts::default(),
                )
            };
            assert_eq!(speed(true), Fixed::from_int(325), "{name}");
            assert!(speed(false) < Fixed::from_int(325), "{name}");
        }
    }

    #[test]
    fn stone_gaze_slows_by_one_of_its_two_modifiers() {
        let speed = |name| {
            let gaze = StatModifier {
                name,
                level: 3,
                caster_team_is_enemy: true,
                ..StatModifier::default()
            };
            speed_under(gaze, SourceStatFacts::default())
        };
        assert_eq!(
            speed("modifier_medusa_stone_gaze_facing"),
            Fixed::from_int(325)
        );
        assert!(speed("modifier_medusa_stone_gaze_slow") < Fixed::from_int(325));
    }

    #[test]
    fn bull_rush_hastens_by_what_its_intrinsic_modifier_tells_in_all() {
        let rush = |name, told_pace| StatModifier {
            name,
            level: 1,
            self_cast: true,
            stacks: 2,
            told_pace,
            ..StatModifier::default()
        };
        let one = rush("modifier_spirit_breaker_bull_rush", None);
        let all = rush("modifier_spirit_breaker_bull_rush_intrinsic", Some(600));
        let speed = |modifiers: &[StatModifier<'_>]| {
            compute_derived_stats(stat_inputs(HeroId::AXE.into()), modifiers).move_speed
        };
        assert_eq!(speed(&[one, one]), Fixed::from_int(325));
        assert_eq!(speed(&[all, one, one]), Fixed::from_int(325).scale_pct(106));
    }

    #[test]
    fn take_aim_slows_sniper_and_lends_him_range() {
        let aim = StatModifier {
            name: "modifier_sniper_take_aim_bonus",
            level: 4,
            self_cast: true,
            ..StatModifier::default()
        };
        let still = compute_derived_stats(stat_inputs(HeroId::SNIPER.into()), &[]);
        let aiming = compute_derived_stats(stat_inputs(HeroId::SNIPER.into()), &[aim]);
        assert_eq!(aiming.move_speed, still.move_speed.scale_pct(35));
        assert!(aiming.attack_range > still.attack_range);
    }

    #[test]
    fn shrapnel_slows_whoever_stands_in_it() {
        let shrapnel = StatModifier {
            name: "modifier_sniper_shrapnel_slow",
            level: 4,
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        assert_eq!(
            speed_under(shrapnel, SourceStatFacts::default()),
            Fixed::from_int(325).scale_pct(75)
        );
    }

    #[test]
    fn a_kez_with_his_sai_strikes_sooner_and_nearer() {
        let with = |ability| {
            let mut inputs = stat_inputs(HeroId::KEZ.into());
            let held = [stub_ability(ability)];
            inputs.abilities = &held;
            inputs.bat_s2 = Some(1.9);
            inputs.base_range = Fixed::from_int(225);
            let stats = compute_derived_stats(inputs, &[]);
            (stats.attack_time, stats.attack_range)
        };
        let (katana_time, katana_range) = with(AbilityId::ECHO_SLASH);
        let (sai_time, sai_range) = with(AbilityId::FALCON_RUSH);
        assert_eq!(katana_range - sai_range, Fixed::from_int(75));
        assert_eq!(sai_time * 19 / 15, katana_time);
    }

    #[test]
    fn a_meepo_with_clones_gets_his_share_of_what_the_items_give() {
        let hyperstone = dotaoss_core::item_by_key("item_hyperstone").expect("an item");
        let hyperstone = [Some(equipped_stat_item(hyperstone))];
        let attack_speed = |rank: u8, items: &[Option<ItemView>]| {
            let together = [AbilityView {
                level: Some(rank),
                ..stub_ability(AbilityId::DIVIDED_WE_STAND)
            }];
            let inputs = StatInputs {
                abilities: &together,
                items,
                ..stat_inputs(HeroId::MEEPO.into())
            };
            compute_derived_stats(inputs, &[]).attack_speed
        };
        let quickened = |rank| attack_speed(rank, &hyperstone) - attack_speed(rank, &[]);
        assert_eq!(quickened(0), 60);
        assert_eq!(quickened(1), 30);
        assert_eq!(quickened(3), 15);
    }

    #[test]
    fn dust_slows_only_whom_it_reveals() {
        let dust = StatModifier {
            name: "modifier_item_dustofappearance",
            level: 1,
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        let speed = |hides| {
            let source = SourceStatFacts {
                hides,
                ..SourceStatFacts::default()
            };
            speed_under(dust, source)
        };
        assert_eq!(speed(false), Fixed::from_int(325));
        assert_eq!(speed(true), Fixed::from_int(260));
    }

    #[test]
    fn battle_hunger_slows_only_who_turns_from_axe() {
        let speed = |faces_away| {
            let hunger = StatModifier {
                name: "modifier_axe_battle_hunger",
                level: 1,
                caster_team_is_enemy: true,
                faces_away,
                ..StatModifier::default()
            };
            speed_under(hunger, SourceStatFacts::default())
        };
        assert_eq!(speed(false), Fixed::from_int(325));
        assert_eq!(speed(true), Fixed::from_int(325).scale_pct(84));
    }

    #[test]
    fn glimmer_cape_adds_its_flat_speed_once_faded() {
        let cape = dotaoss_core::item_by_key("item_glimmer_cape").expect("the cape");
        let Some(dotaoss_core::UseSpec::Invisibility(spec)) =
            dotaoss_core::item_def(cape).map(|def| def.effect)
        else {
            panic!("the cape hides its target");
        };
        let speed = |elapsed| {
            let glimmer = StatModifier {
                name: "modifier_item_glimmer_cape_fade",
                level: 1,
                inflictor: Some(dotaoss_proto::Inflictor::Item(cape)),
                elapsed,
                ..StatModifier::default()
            };
            speed_under(glimmer, SourceStatFacts::default())
        };
        assert_eq!(speed(0), Fixed::from_int(325));
        assert_eq!(speed(spec.fade_ticks), Fixed::from_int(345));
    }

    #[test]
    fn the_ash_legion_shield_slows_its_user_and_not_the_allies_it_shields() {
        let speed = |self_cast| {
            let shield = StatModifier {
                name: "modifier_item_ash_legion_shield",
                level: 1,
                self_cast,
                ..StatModifier::default()
            };
            speed_under(shield, SourceStatFacts::default())
        };
        assert_eq!(speed(false), Fixed::from_int(325));
        assert_eq!(speed(true), Fixed::from_int(305));
    }

    #[test]
    fn the_polliwog_charm_hastens_in_water_alone() {
        let speed = |in_water| {
            let charm = StatModifier {
                name: "modifier_item_polliwog_charm_buff",
                level: 1,
                ..StatModifier::default()
            };
            let source = SourceStatFacts {
                in_water,
                ..SourceStatFacts::default()
            };
            speed_under(charm, source)
        };
        assert_eq!(speed(false), Fixed::from_int(325));
        assert_eq!(speed(true), Fixed::from_ratio(715, 2));
    }

    #[test]
    fn a_hexed_hero_walks_as_slow_as_what_it_was_turned_into() {
        for (name, speed) in [
            ("modifier_lion_voodoo", 120),
            ("modifier_shadow_shaman_voodoo", 100),
        ] {
            let hex = StatModifier {
                name,
                level: 4,
                caster_team_is_enemy: true,
                ..StatModifier::default()
            };
            assert_eq!(
                speed_under(hex, SourceStatFacts::default()),
                Fixed::from_int(speed),
                "{name}"
            );
        }
    }

    #[test]
    fn fervor_quickens_attacks_by_its_stacks() {
        let attack_speed = |stacks| {
            let fervor = StatModifier {
                name: "modifier_troll_warlord_fervor",
                level: 4,
                stacks,
                self_cast: true,
                ..StatModifier::default()
            };
            compute_derived_stats(stat_inputs(HeroId::TROLL_WARLORD.into()), &[fervor]).attack_speed
        };
        let idle = attack_speed(0);
        assert_eq!(attack_speed(1) - idle, 30);
        assert_eq!(attack_speed(10) - idle, 300);
    }

    #[test]
    fn strafe_quickens_clinkz_and_his_archers_by_a_share_of_it() {
        let strafe = StatModifier {
            name: "modifier_clinkz_strafe",
            level: 4,
            ..StatModifier::default()
        };
        let quickened = |inputs: fn() -> StatInputs<'static>| {
            compute_derived_stats(inputs(), &[strafe]).attack_speed
                - compute_derived_stats(inputs(), &[]).attack_speed
        };
        let clinkz = quickened(|| stat_inputs(HeroId::CLINKZ.into()));
        let archer = quickened(|| {
            stat_inputs(DerivedUnit::Other {
                kind: UnitKind::Summon,
                def: Some(&dotaoss_core::RANGED_CREEP),
            })
        });
        assert!(archer > 0);
        assert!(archer < clinkz, "{archer} is a share of {clinkz}");
    }

    #[test]
    fn switching_to_the_sai_hastens_kez() {
        let speed = |talent: Option<&str>| {
            let mut inputs = stat_inputs(HeroId::KEZ.into());
            inputs.talents = talent.map(|key| talent_named(HeroId::KEZ, key));
            let flutter = StatModifier {
                name: "modifier_kez_switch_weapons_flutter_sai",
                level: 1,
                self_cast: true,
                ..StatModifier::default()
            };
            compute_derived_stats(inputs, &[flutter]).move_speed
        };
        assert_eq!(speed(None), Fixed::from_int(364));
        assert_eq!(
            speed(Some("special_bonus_unique_kez_switch_weapons_swap_bonus")),
            Fixed::from_ratio(767, 2)
        );
    }

    #[test]
    fn stonefeather_satchel_gives_speed_as_feathers_and_armor_as_stones() {
        let worn = |feathers| {
            let mut inputs = stat_inputs(HeroId::KEZ.into());
            inputs.neutral = Some(NeutralEquipmentView {
                artifact: dotaoss_core::STONEFEATHER_SATCHEL,
                enchantment: None,
                cooldown_left: Ticks::ZERO,
                mana_cost: None,
                active: feathers,
            });
            let stats = compute_derived_stats(inputs, &[]);
            (stats.move_speed, stats.armor)
        };
        let (fast, soft) = worn(true);
        let (slow, hard) = worn(false);
        assert_eq!(fast - slow, Fixed::from_int(15));
        assert_eq!(hard - soft, Fixed::from_int(5));
    }

    #[test]
    fn an_effect_of_two_sides_helps_an_ally_and_hinders_an_enemy() {
        for name in [
            "modifier_warlock_shadow_word",
            "modifier_abaddon_mist_coil_effect",
        ] {
            let speed = |caster_team_is_enemy| {
                let laid = StatModifier {
                    name,
                    level: 4,
                    caster_team_is_enemy,
                    caster: Some(CasterFacts {
                        hero: HeroId::WARLOCK,
                        talents: talent_named(HeroId::WARLOCK, "special_bonus_unique_warlock_7"),
                        level: 12,
                        scepter: false,
                        shard: false,
                    }),
                    ..StatModifier::default()
                };
                compute_derived_stats(stat_inputs(HeroId::AXE.into()), &[laid]).move_speed
            };
            assert!(speed(true) < Fixed::from_int(325), "{name} slows an enemy");
            assert!(
                speed(false) > Fixed::from_int(325),
                "{name} hastens an ally"
            );
        }
    }

    #[test]
    fn rank_three_archer_aura_contributes_both_speed_stats() {
        let creep = || {
            stat_inputs(DerivedUnit::Other {
                kind: UnitKind::CreepMelee,
                def: Some(&dotaoss_core::MELEE_CREEP),
            })
        };
        let aura = StatModifier {
            name: "modifier_necronomicon_archer_aura",
            caster_ability_rank: Some(3),
            ..StatModifier::default()
        };
        let control = compute_derived_stats(creep(), &[]);
        let affected = compute_derived_stats(creep(), &[aura]);
        assert_eq!(affected.move_speed, Fixed::from_ratio(1417, 4));
        assert_eq!(affected.attack_speed, control.attack_speed + 20);
    }

    #[test]
    fn spirit_bear_uses_its_own_movement_and_armor_talents() {
        let inputs = || {
            stat_inputs(DerivedUnit::SpiritBear {
                level: 1,
                needs_attributes: false,
            })
        };
        let control = compute_derived_stats(inputs(), &[]);
        let trained = compute_derived_stats(
            StatInputs {
                talents: Some(
                    Talents::default()
                        .with(TalentSlot::of::<1>())
                        .expect("valid talent slot")
                        .with(TalentSlot::of::<2>())
                        .expect("valid talent slot"),
                ),
                ..inputs()
            },
            &[],
        );
        assert_eq!(trained.move_speed, control.move_speed + Fixed::from_int(15));
        assert_eq!(trained.armor, control.armor + Fixed::from_int(4));
    }

    #[test]
    fn assault_aura_adds_armor_and_attack_speed_to_lane_creeps() {
        let mut inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepMelee,
            def: Some(&dotaoss_core::MELEE_CREEP),
        });
        inputs.base_armor_s2 = Some(2.0);
        let aura = StatModifier {
            name: "modifier_item_assault_positive_armor",
            ..StatModifier::default()
        };
        let stats = compute_derived_stats(inputs, &[aura]);
        assert_eq!(stats.armor, Fixed::from_int(7));
        assert_eq!(stats.attack_speed, 130);
    }

    #[test]
    fn pipe_aura_multiplies_lane_creep_magic_damage_taken() {
        let mut inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepMelee,
            def: Some(&dotaoss_core::MELEE_CREEP),
        });
        inputs.base_mr_pct_s2 = Some(25.0);
        let aura = StatModifier {
            name: "modifier_item_pipe_aura",
            ..StatModifier::default()
        };
        let stats = compute_derived_stats(inputs, &[aura]);
        assert_eq!(stats.magic_resist, Fixed::from_ratio(31, 100));
    }

    /// The stats of a level 1 hero who wears these.
    fn stats_wearing(hero: HeroId, modifiers: &[StatModifier<'_>]) -> DerivedStats {
        compute_derived_stats(stat_inputs(hero.into()), modifiers)
    }

    fn worn_by_itself(name: &str, level: u8, stacks: u32) -> StatModifier<'_> {
        StatModifier {
            name,
            level,
            stacks,
            self_cast: true,
            ..StatModifier::default()
        }
    }

    #[test]
    fn natures_guise_speeds_treant_up_once_and_only_by_a_tree() {
        let learned = worn_by_itself("modifier_treant_natures_guise", 1, 0);
        let walking =
            |stacks| worn_by_itself("modifier_treant_natures_guise_tree_walking", 1, stacks);
        let speed = |modifiers: &[_]| stats_wearing(HeroId::TREANT, modifiers).move_speed;
        let bare = speed(&[]);
        assert_eq!(speed(&[learned]), bare);
        assert_eq!(speed(&[learned, walking(1)]), bare);
        assert_eq!(speed(&[learned, walking(2)]), bare.scale_pct(110));
    }

    #[test]
    fn moonlight_shadow_speeds_up_who_has_faded_revealed_or_not() {
        let shadow = worn_by_itself("modifier_mirana_moonlight_shadow", 2, 0);
        let faded = StatModifier {
            inflictor: Some(dotaoss_proto::Inflictor::Ability(
                AbilityId::MOONLIGHT_SHADOW,
            )),
            ..worn_by_itself("modifier_invisible", 1, 0)
        };
        let speed = |modifiers: &[_]| stats_wearing(HeroId::MIRANA, modifiers).move_speed;
        assert_eq!(speed(&[shadow]), speed(&[]));
        assert_eq!(speed(&[shadow, faded]), speed(&[]).scale_pct(112));
    }

    #[test]
    fn cloak_and_dagger_speeds_up_only_who_is_unseen() {
        let speed = |hero: HeroId, unseen, modifier| {
            let inputs = StatInputs {
                talents: Some(Talents { bits: 1 }),
                source: SourceStatFacts {
                    hides: true,
                    unseen,
                    ..SourceStatFacts::default()
                },
                ..stat_inputs(hero.into())
            };
            compute_derived_stats(inputs, &[modifier]).move_speed
        };
        let base = Fixed::from_int(325);
        let cloak = StatModifier {
            inflictor: Some(dotaoss_proto::Inflictor::Ability(
                AbilityId::CLOAK_AND_DAGGER,
            )),
            ..worn_by_itself("modifier_invisible", 1, 0)
        };
        assert_eq!(speed(HeroId::RIKI, true, cloak), base.scale_pct(110));
        assert_eq!(speed(HeroId::RIKI, false, cloak), base);
    }

    #[test]
    fn a_nyx_out_of_vendetta_keeps_none_of_the_shards_speed() {
        let nyx = StatModifier {
            caster: Some(CasterFacts {
                hero: HeroId::NYX_ASSASSIN,
                talents: Talents { bits: 0 },
                level: 18,
                scepter: false,
                shard: true,
            }),
            ..worn_by_itself("modifier_nyx_assassin_vendetta_fast", 2, 0)
        };
        let vendetta = StatModifier {
            name: "modifier_nyx_assassin_vendetta",
            ..nyx
        };
        let speed = |modifiers: &[_]| stats_wearing(HeroId::NYX_ASSASSIN, modifiers).move_speed;
        assert_eq!(speed(&[nyx]), speed(&[]));
        assert_eq!(
            speed(&[vendetta, nyx]),
            Fixed::from_int(rules::MAX_MOVE_SPEED)
        );
    }

    /// The share of its speed an Axe keeps under what an enemy laid, or a friend.
    fn pace_kept(friend: bool, modifiers: &[StatModifier<'_>]) -> i32 {
        let laid: Vec<_> = modifiers
            .iter()
            .map(|modifier| StatModifier {
                self_cast: false,
                caster_team_is_enemy: !friend,
                ..*modifier
            })
            .collect();
        let speed = |modifiers: &[_]| stats_wearing(HeroId::AXE, modifiers).move_speed.raw;
        (i64::from(speed(&laid)) * 1_000 / i64::from(speed(&[]))) as i32
    }

    #[test]
    fn decrepify_and_demonic_purge_slow_no_friend() {
        let decrepify = worn_by_itself("modifier_pugna_decrepify", 1, 0);
        assert_eq!(pace_kept(false, &[decrepify]), 550);
        assert_eq!(pace_kept(true, &[decrepify]), 1_000);
        let purge = StatModifier {
            ticks_left: Some(75),
            ticks_total: Some(150),
            elapsed: 75,
            ..worn_by_itself("modifier_shadow_demon_purge_slow", 1, 0)
        };
        assert_eq!(pace_kept(false, &[purge]), 400);
        assert_eq!(pace_kept(true, &[purge]), 1_000);
    }

    #[test]
    fn open_wounds_ebb_step_by_step() {
        let after = |seconds: u32| {
            let wounds = StatModifier {
                elapsed: seconds * 30 + 1,
                ticks_total: Some(210),
                ticks_left: Some(209 - seconds * 30),
                ..worn_by_itself("modifier_life_stealer_open_wounds", 1, 0)
            };
            pace_kept(false, &[wounds])
        };
        let kept: Vec<i32> = (0..7).map(after).collect();
        assert_eq!(kept, [500, 500, 600, 700, 800, 900, 900]);
    }

    #[test]
    fn plasma_field_upheaval_a_plague_and_a_hunters_mark_slow_as_they_tell() {
        let plasma = worn_by_itself("modifier_razor_plasma_field_slow", 4, 24);
        assert_eq!(pace_kept(false, &[plasma]), 760);
        let upheaval = StatModifier {
            source_damage: Some(42),
            ..worn_by_itself("modifier_warlock_upheaval", 4, 0)
        };
        assert_eq!(pace_kept(false, &[upheaval]), 580);
        let plague = worn_by_itself("modifier_venomancer_noxious_plague_secondary", 1, 0);
        assert_eq!(pace_kept(false, &[plague]), 500);
        let marked = worn_by_itself("modifier_hoodwink_hunters_mark", 1, 0);
        assert_eq!(pace_kept(false, &[marked]), 750);
    }

    #[test]
    fn each_blow_of_a_tombstone_zombie_slows_and_so_does_a_bite() {
        let blow = worn_by_itself("modifier_undying_tombstone_zombie_deathstrike_slow", 2, 0);
        assert_eq!(pace_kept(false, &[blow]), 950);
        assert_eq!(pace_kept(false, &[blow; 3]), 850);
        let bitten = worn_by_itself("modifier_undying_bite_zombie", 1, 0);
        assert_eq!(pace_kept(false, &[bitten]), 750);
    }

    #[test]
    fn drow_ranger_walks_slower_while_she_shoots_a_multishot() {
        let shooting = worn_by_itself("modifier_drow_ranger_multishot", 1, 0);
        let speed = |modifiers: &[_]| stats_wearing(HeroId::DROW_RANGER, modifiers).move_speed;
        assert_eq!(speed(&[shooting]), speed(&[]).scale_pct(65));
    }

    #[test]
    fn whoever_drafts_berserkers_rage_runs_faster_with_a_melee_weapon() {
        let rage = worn_by_itself("modifier_troll_warlord_berserkers_rage", 4, 0);
        let gained = |is_ranged| {
            let speed = |modifiers: &[_]| {
                let inputs = StatInputs {
                    is_ranged,
                    ..stat_inputs(HeroId::PUDGE.into())
                };
                compute_derived_stats(inputs, modifiers).move_speed
            };
            speed(&[rage]) - speed(&[])
        };
        assert_eq!(gained(false), Fixed::from_int(30));
        assert_eq!(gained(true), Fixed::ZERO);
    }

    #[test]
    fn ebb_and_flow_speed_grows_and_stops_with_the_rest_of_the_speed() {
        let morphling = |modifiers: &[_]| {
            let inputs = StatInputs {
                attributes: Attributes {
                    agility: Fixed::from_int(200),
                    ..Attributes::ZERO
                },
                ..stat_inputs(HeroId::MORPHLING.into())
            };
            compute_derived_stats(inputs, modifiers).move_speed
        };
        let flow = worn_by_itself("modifier_morphling_ebb_and_flow_intrinsic", 1, 0);
        let gained = morphling(&[flow]) - morphling(&[]);
        assert!(gained > Fixed::ZERO);
        let smoke = StatModifier {
            told_pace: Some(2_500),
            ..worn_by_itself("modifier_smoke_of_deceit", 1, 0)
        };
        assert_eq!(
            morphling(&[flow, smoke]) - morphling(&[smoke]),
            gained.scale_pct(125)
        );
        let haste = worn_by_itself("modifier_rune_haste", 1, 0);
        assert_eq!(morphling(&[flow, haste]), morphling(&[haste]));
    }

    #[test]
    fn whoever_holds_a_tether_moves_at_the_others_speed_quickened_by_his_own_hastes() {
        let haste = StatModifier {
            told_pace: Some(1_500),
            ..worn_by_itself("modifier_smoke_of_deceit", 1, 0)
        };
        let hold = |speed, modifiers: &[_]| {
            let pace = stats_wearing(HeroId::WISP, modifiers).pace;
            pace.tethered_to(Fixed::from_int(speed))
        };
        assert_eq!(hold(400, &[]), Fixed::from_int(400));
        // Not slower than he is without a boot on.
        assert_eq!(hold(200, &[]), Fixed::from_int(325));
        assert_eq!(hold(400, &[haste]), Fixed::from_int(460));
        assert_eq!(hold(520, &[haste]), Fixed::from_int(rules::MAX_MOVE_SPEED));
    }

    #[test]
    fn some_spells_set_a_speed_whatever_else_would_change_it() {
        let haste = StatModifier {
            told_pace: Some(2_500),
            ..worn_by_itself("modifier_smoke_of_deceit", 1, 0)
        };
        for (name, speed) in [
            ("modifier_treant_super_bloom", Fixed::from_int(345)),
            ("modifier_phoenix_sun_ray", Fixed::ZERO),
            ("modifier_pangolier_gyroshell", Fixed::from_ratio(1, 1_000)),
            (
                "modifier_primal_beast_onslaught_movement_adjustable",
                Fixed::from_ratio(1, 1_000),
            ),
        ] {
            let spell = worn_by_itself(name, 1, 0);
            let told = stats_wearing(HeroId::TREANT, &[haste, spell]).move_speed;
            assert_eq!(told, speed, "{name}");
        }
    }

    #[test]
    fn a_solar_crest_does_half_as_much_for_who_used_it() {
        let crest = |self_cast| StatModifier {
            name: "modifier_item_solar_crest_armor_addition",
            inflictor: Some(dotaoss_proto::Inflictor::Item(
                dotaoss_core::item_by_key("item_solar_crest").expect("the item"),
            )),
            self_cast,
            ..StatModifier::default()
        };
        let bare = stats_wearing(HeroId::LION, &[]);
        let on = |self_cast| {
            let stats = stats_wearing(HeroId::LION, &[crest(self_cast)]);
            (
                stats.move_speed,
                stats.attack_speed - bare.attack_speed,
                stats.armor - bare.armor,
            )
        };
        let speed = |tenths| bare.move_speed.mul_ratio(tenths, 1_000);
        assert_eq!(on(false), (speed(1_150), 60, Fixed::from_int(5)));
        assert_eq!(on(true), (speed(1_075), 30, Fixed::from_ratio(5, 2)));
    }

    #[test]
    fn corrosive_weaponry_does_not_slow_who_is_immune() {
        let speed = |debuff_immune| {
            let inputs = StatInputs {
                source: SourceStatFacts {
                    debuff_immune,
                    ..SourceStatFacts::default()
                },
                ..stat_inputs(HeroId::AXE.into())
            };
            let corroded = StatModifier {
                caster_team_is_enemy: true,
                self_cast: false,
                ..worn_by_itself("modifier_alchemist_corrosive_weaponry_debuff", 4, 2)
            };
            compute_derived_stats(inputs, &[corroded]).move_speed
        };
        assert!(speed(false) < Fixed::from_int(325));
        assert_eq!(speed(true), Fixed::from_int(325));
    }

    #[test]
    fn skadi_takes_a_share_of_attack_speed() {
        let quick = |modifiers: &[_]| {
            let inputs = StatInputs {
                attributes: Attributes {
                    agility: Fixed::from_int(300),
                    ..Attributes::ZERO
                },
                ..stat_inputs(HeroId::LUNA.into())
            };
            compute_derived_stats(inputs, modifiers).attack_speed
        };
        let skadi = StatModifier {
            name: "modifier_item_skadi_slow",
            inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::SKADI)),
            caster_team_is_enemy: true,
            ..StatModifier::default()
        };
        assert_eq!(quick(&[skadi]), quick(&[]) * 3 / 4);
        let of_an_illusion = StatModifier {
            effectiveness: Some(5_000),
            ..skadi
        };
        assert_eq!(quick(&[of_an_illusion]), quick(&[]) * 88 / 100);
    }

    #[test]
    fn upheaval_quickens_allies_by_what_it_tells() {
        let upheaval = StatModifier {
            source_damage: Some(48),
            self_cast: false,
            ..worn_by_itself("modifier_warlock_upheaval_ally", 4, 0)
        };
        let attack_speed = |modifiers: &[_]| stats_wearing(HeroId::SLARK, modifiers).attack_speed;
        assert_eq!(attack_speed(&[upheaval]) - attack_speed(&[]), 48);
    }

    #[test]
    fn enchantress_and_hers_attack_quicker_with_her_talent() {
        let aura = |learned| StatModifier {
            caster: Some(CasterFacts {
                hero: HeroId::ENCHANTRESS,
                talents: if learned {
                    talent_named(
                        HeroId::ENCHANTRESS,
                        "special_bonus_unique_enchantress_enchant_attackspeed",
                    )
                } else {
                    Talents { bits: 0 }
                },
                level: 15,
                scepter: false,
                shard: false,
            }),
            ..worn_by_itself("modifier_enchantress_enchant_intrinsic_aura", 1, 0)
        };
        let attack_speed =
            |learned| stats_wearing(HeroId::ENCHANTRESS, &[aura(learned)]).attack_speed;
        assert_eq!(attack_speed(true) - attack_speed(false), 30);
    }

    #[test]
    fn afterburner_adds_a_point_of_speed_for_each_stack() {
        let speed = |stacks| {
            let afterburner = worn_by_itself("modifier_gyrocopter_afterburner", 1, stacks);
            stats_wearing(HeroId::GYROCOPTER, &[afterburner]).move_speed
        };
        assert_eq!(speed(17), speed(0) + Fixed::from_int(17));
    }

    #[test]
    fn saltwater_shiv_takes_from_its_victim_what_it_gives_slark() {
        let shiv = |self_cast| StatModifier {
            self_cast,
            ..worn_by_itself("modifier_slark_saltwater_shiv_effect", 4, 0)
        };
        let speed = |modifiers: &[_]| stats_wearing(HeroId::SLARK, modifiers).move_speed;
        let bare = speed(&[]);
        assert_eq!(speed(&[shiv(true)]), bare + Fixed::from_int(16));
        assert_eq!(speed(&[shiv(false)]), bare - Fixed::from_int(16));
    }

    #[test]
    fn each_wex_orb_quickens_invoker_and_the_learned_orb_itself_does_not() {
        let orb = worn_by_itself("modifier_invoker_wex_instance", 7, 0);
        let learned = worn_by_itself("modifier_invoker_wex_intrinsic", 7, 0);
        let attack_speed = |modifiers: &[_]| stats_wearing(HeroId::INVOKER, modifiers).attack_speed;
        let bare = attack_speed(&[]);
        assert_eq!(attack_speed(&[learned]), bare);
        let one = attack_speed(&[learned, orb]) - bare;
        assert!(one > 0);
        assert_eq!(attack_speed(&[learned, orb, orb, orb]) - bare, 3 * one);
    }

    #[test]
    fn alacrity_is_as_strong_as_the_wex_it_was_invoked_with() {
        let gain = |wex| {
            let alacrity = StatModifier {
                orb_levels: Some([1, wex, 1]),
                ..worn_by_itself("modifier_invoker_alacrity", 1, 0)
            };
            stats_wearing(HeroId::INVOKER, &[alacrity]).attack_speed
                - stats_wearing(HeroId::INVOKER, &[]).attack_speed
        };
        assert_eq!(gain(1), 10);
        assert_eq!(gain(4), 46);
    }

    #[test]
    fn crude_shortens_the_time_between_attacks() {
        let crude = crate::catalogue::catalogue()
            .item_by_key("item_enhancement_crude")
            .expect("Crude is an enhancement");
        let time = |enchantment| {
            let mut inputs = stat_inputs(HeroId::SVEN.into());
            inputs.neutral = Some(NeutralEquipmentView {
                artifact: dotaoss_core::STONEFEATHER_SATCHEL,
                enchantment,
                cooldown_left: Ticks::ZERO,
                mana_cost: None,
                active: false,
            });
            compute_derived_stats(inputs, &[]).attack_time
        };
        let crude = dotaoss_proto::NeutralEnchantmentView {
            item: crude,
            level: 1,
        };
        let attack_speed = stats_wearing(HeroId::SVEN, &[]).attack_speed;
        let at_base = |ms| dotaoss_core::attack_duration(ms, Fixed::from_int(attack_speed));
        assert_eq!(time(None), at_base(1_700));
        assert_eq!(time(Some(crude)), at_base(1_581));
    }

    #[test]
    fn a_hero_that_drafts_an_ability_of_the_sai_keeps_his_own_attack_time_and_range() {
        let falcon_rush = [stub_ability(AbilityId::FALCON_RUSH)];
        let stance = StatModifier {
            name: "modifier_kez_sai",
            ..StatModifier::default()
        };
        let stats = |abilities, modifiers: &[StatModifier<'_>]| {
            let inputs = StatInputs {
                abilities,
                bat_s2: Some(1.8),
                base_range: Fixed::from_int(425),
                is_ranged: true,
                ..stat_inputs(HeroId::WEAVER.into())
            };
            let stats = compute_derived_stats(inputs, modifiers);
            (stats.attack_time, stats.attack_range)
        };
        let own = stats(&[], &[]);
        assert_eq!(stats(&falcon_rush, &[]), own);
        assert_eq!(stats(&[], &[stance]), own);
    }

    #[test]
    fn a_drafted_kez_in_his_sai_alone_attacks_at_their_pace() {
        let stance = |name| stats_wearing(HeroId::KEZ, &[worn_by_itself(name, 1, 0)]).attack_time;
        assert!(stance("modifier_kez_sai") < stance("modifier_kez_katana"));
    }

    #[test]
    fn an_innate_off_the_bar_still_lifts_windrangers_speed_limit() {
        let tailwind = AbilityView {
            level: Some(1),
            ..stub_ability(AbilityId::TAILWIND)
        };
        let mut inputs = stat_inputs(HeroId::WINDRUNNER.into());
        inputs.base_ms_s2 = 900;
        inputs.hidden_abilities = std::slice::from_ref(&tailwind);
        assert_eq!(
            compute_derived_stats(inputs, &[]).move_speed,
            Fixed::from_int(600)
        );
    }

    #[test]
    fn intelligence_adds_to_the_base_magic_resistance_that_others_multiply() {
        let resist_under = |auras: &[StatModifier<'_>]| {
            let mut inputs = stat_inputs(HeroId::PUCK.into());
            inputs.base_mr_pct_s2 = Some(25.0);
            inputs.attributes.intelligence = Fixed::from_int(80);
            compute_derived_stats(inputs, auras).magic_resist
        };
        assert_eq!(resist_under(&[]), Fixed::from_ratio(35, 100));
        let pipe = StatModifier {
            name: "modifier_item_pipe_aura",
            ..StatModifier::default()
        };
        // 1 - (1 - 0.35) * (1 - 0.08)
        assert_eq!(resist_under(&[pipe]), Fixed::from_ratio(402, 1000));
    }

    #[test]
    fn drafted_gold_talents_take_the_slots_of_the_talents_they_replace() {
        // Dota lists Snapfire's tree from its level 10 talents up, the right one of each tier first.
        let tree = dotaoss_core::hero_talent_keys(HeroId::SNAPFIRE);
        for (gold, replaced) in [
            ("10_l", "special_bonus_unique_snapfire_7"),
            ("10_r", "special_bonus_unique_snapfire_5"),
            ("15_l", "special_bonus_unique_snapfire_2"),
            (
                "20_r",
                "special_bonus_unique_snapfire_scatterblast_knockback",
            ),
            ("25_r", "special_bonus_unique_snapfire_1"),
        ] {
            let slot = talent_slot(&format!("{DRAFTED_GOLD_TALENT}{gold}"), tree);
            assert!(slot.is_some(), "{gold}");
            assert_eq!(slot, talent_slot(replaced, tree), "{gold}");
        }
        assert_eq!(talent_slot("ad_special_bonus_gold_lvl30_l", tree), None);
        assert_eq!(talent_slot("special_bonus_unique_axe", tree), None);
    }

    #[test]
    fn every_courier_button_does_what_the_source_ability_did() {
        use dotaoss_proto::CourierAbilityRole as Role;
        for (key, role) in [
            ("courier_return_to_base", Role::ReturnToBase),
            ("courier_go_to_secretshop", Role::GoToSecretShop),
            ("courier_return_stash_items", Role::ReturnStash),
            ("courier_take_stash_items", Role::TakeStash),
            ("courier_take_stash_and_transfer_items", Role::TakeStash),
            ("courier_transfer_items", Role::Deliver),
            (TRANSFER_TO_OTHER_PLAYER, Role::Deliver),
            ("courier_burst", Role::SpeedBurst),
            ("courier_shield", Role::Shield),
            ("courier_autodeliver", Role::AutoDeliver),
        ] {
            let button = match courier_button(key) {
                CourierButton::Own => catalogue().ability_by_key(key),
                CourierButton::Through(button) => Some(button),
                CourierButton::Missing => None,
            }
            .unwrap_or_else(|| panic!("{key} has a button"));
            assert!(
                dotaoss_core::COURIER_ABILITIES.contains(&button),
                "{key} is on the courier's bar"
            );
            assert_eq!(
                dotaoss_core::courier_ability_role(button),
                Some(role),
                "{key}"
            );
        }
    }

    #[test]
    fn a_courier_keeps_each_button_in_its_place_without_the_one_dota_lost() {
        let burst = AbilityView {
            level: Some(0),
            enabled: Some(false),
            ..what_every_courier_holds(AbilityId::BURST, true)
        };
        let deliver = what_every_courier_holds(AbilityId::DELIVER, true);
        let read = FxHashMap::from_iter([
            (AbilityId::BURST, (303, burst)),
            (AbilityId::DELIVER, (304, deliver)),
        ]);
        let (bar, slot_of_entity) = lay_out_courier_bar(read, vec![(308, AbilityId::DELIVER)]);
        assert_eq!(
            bar.iter().map(|button| button.id).collect::<Vec<_>>(),
            dotaoss_core::COURIER_ABILITIES
        );
        assert_eq!(bar[1].level, Some(1), "it can still be told to return");
        assert_eq!(bar[2], burst);
        assert_eq!(slot_of_entity, [(303, 2), (304, 3), (308, 3)]);
    }

    #[test]
    fn courier_at_level_five_moves_at_330() {
        let mut inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::Courier,
            def: Some(&dotaoss_core::COURIER),
        });
        inputs.base_ms_s2 = 290;
        inputs.level = 5;
        let derived = compute_derived_stats(inputs, &[]);
        assert_eq!(derived.move_speed, Fixed::from_int(330));
    }

    #[test]
    fn lina_fiery_soul_stacks_apply_fractional_speed_and_attack_speed() {
        let mut inputs = stat_inputs(HeroId::LINA.into());
        inputs.base_ms_s2 = 290;
        let fiery_soul = StatModifier {
            name: "modifier_lina_fiery_soul",
            level: 2,
            stacks: 7,
            ..StatModifier::default()
        };
        let derived = compute_derived_stats(inputs, &[fiery_soul]);
        assert_eq!(derived.move_speed, Fixed::from_ratio(32_045, 100));
        assert_eq!(derived.attack_speed, 198);
    }

    /// The attack speed a hero gains from one modifier that `caster` laid.
    fn attack_speed_gained(name: &str, caster: CasterFacts) -> i32 {
        let modifier = StatModifier {
            name,
            level: 4,
            caster: Some(caster),
            ..StatModifier::default()
        };
        let speed = |modifiers: &[StatModifier<'_>]| {
            compute_derived_stats(stat_inputs(HeroId::LINA.into()), modifiers).attack_speed
        };
        speed(&[modifier]) - speed(&[])
    }

    #[test]
    fn a_siphon_of_a_death_prophet_with_a_scepter_steals_attack_speed() {
        let death_prophet = |scepter| CasterFacts {
            hero: HeroId::DEATH_PROPHET,
            talents: Talents::default(),
            level: 25,
            scepter,
            shard: false,
        };
        let own = "modifier_death_prophet_spirit_siphon";
        assert_eq!(attack_speed_gained(own, death_prophet(true)), 120);
        assert_eq!(attack_speed_gained(own, death_prophet(false)), 0);
        // Its victim loses as much, down to the least an attack speed may be.
        let slow = "modifier_death_prophet_spirit_siphon_slow";
        assert!(attack_speed_gained(slow, death_prophet(true)) <= -80);
        assert_eq!(attack_speed_gained(slow, death_prophet(false)), 0);
    }

    #[test]
    fn a_shadow_strike_hastens_the_attacks_of_a_queen_with_the_talent() {
        let queen = |talents| CasterFacts {
            hero: HeroId::QUEEN_OF_PAIN,
            talents,
            level: 25,
            scepter: false,
            shard: false,
        };
        let buff = "modifier_queenofpain_shadow_strike_buff";
        let talent = "special_bonus_unique_queen_of_pain_1";
        let talents = talent_named(HeroId::QUEEN_OF_PAIN, talent);
        assert_eq!(attack_speed_gained(buff, queen(talents)), 35);
        assert_eq!(attack_speed_gained(buff, queen(Talents::default())), 0);
    }

    #[test]
    fn a_cast_goes_off_after_the_cast_point_of_its_own_spell() {
        let fissure = |elapsed, speed| {
            let point_ms = dotaoss_core::ability_def(AbilityId::FISSURE).unwrap().point;
            let cast = CastInProgress {
                ability: Some(AbilityId::FISSURE),
                point_ms,
                elapsed,
                longest: dotaoss_core::ability_cast_view_ticks(AbilityId::FISSURE),
            };
            cast.view(speed).goes_off_in.count()
        };
        // 0.69 seconds.
        let usual = CastSpeed::default();
        assert_eq!(fissure(Some(0), usual), 21);
        assert_eq!(fissure(Some(2), usual), 19);
        assert_eq!(fissure(Some(30), usual), 1);
        assert_eq!(fissure(None, usual), 1);
        // Yasha and Kaya take a fifth off, and Manic another.
        let hastened = |time_cut_pct| CastSpeed {
            speed_pct: 25,
            time_cut_pct,
        };
        assert_eq!(fissure(Some(0), hastened(0)), 17);
        assert_eq!(fissure(Some(0), hastened(20)), 13);
    }

    /// The speed of a hero of 300 with these modifiers on it.
    fn move_speed_under(modifiers: &[StatModifier<'_>]) -> i32 {
        let mut inputs = stat_inputs(HeroId::LINA.into());
        inputs.base_ms_s2 = 300;
        compute_derived_stats(inputs, modifiers).move_speed.to_int()
    }

    /// One modifier a hero laid, or a summon of that hero's.
    fn laid_by(hero: HeroId, summon: bool, name: &'static str) -> StatModifier<'static> {
        StatModifier {
            name,
            level: 1,
            caster: Some(CasterFacts {
                hero,
                talents: Talents::default(),
                level: 25,
                scepter: false,
                shard: true,
            }),
            laid_by_summon: summon,
            ..StatModifier::default()
        }
    }

    #[test]
    fn a_curse_of_the_forest_slows_once_for_each_that_lays_it() {
        let of = |summon, name| laid_by(HeroId::FURION, summon, name);
        // Dota also lays one modifier that counts the others, whoever laid them.
        let count = of(false, "modifier_furion_curse_of_the_forest");
        let prophets = of(false, "modifier_furion_curse_of_the_forest_instance");
        let treants = of(true, "modifier_furion_curse_of_the_forest_instance");
        assert_eq!(move_speed_under(&[count]), 300);
        assert_eq!(move_speed_under(&[count, prophets]), 270);
        assert_eq!(move_speed_under(&[count, treants]), 285);
        assert_eq!(move_speed_under(&[count, treants, treants, prophets]), 240);
    }

    #[test]
    fn the_roars_of_a_druid_and_his_bear_add_up_on_whom_they_frighten() {
        let roar = |summon| {
            let name = "modifier_lone_druid_savage_roar";
            StatModifier {
                caster_team_is_enemy: true,
                ..laid_by(HeroId::LONE_DRUID, summon, name)
            }
        };
        assert_eq!(move_speed_under(&[roar(false)]), 360);
        assert_eq!(move_speed_under(&[roar(true)]), 360);
        assert_eq!(move_speed_under(&[roar(false), roar(true)]), 420);
    }

    #[test]
    fn nothing_slows_whom_a_dead_shot_frightens_nor_whom_a_box_holds() {
        let by_muerta = |name| laid_by(HeroId::MUERTA, false, name);
        let slow = by_muerta("modifier_muerta_the_calling_aura_slow");
        let fear = by_muerta("modifier_muerta_dead_shot_fear");
        let boxed = laid_by(
            HeroId::RINGMASTER,
            false,
            "modifier_ringmaster_the_box_buff",
        );
        assert!(move_speed_under(&[slow]) < 300);
        assert_eq!(move_speed_under(&[slow, fear]), 300);
        assert_eq!(move_speed_under(&[slow, boxed]), 300);
    }

    #[test]
    fn an_archer_aura_hastens_the_steps_of_a_hero_and_not_its_attacks() {
        let aura = StatModifier {
            name: "modifier_necronomicon_archer_aura",
            caster_ability_rank: Some(3),
            ..StatModifier::default()
        };
        let speeds = |modifiers: &[StatModifier<'_>]| {
            let stats = compute_derived_stats(stat_inputs(HeroId::LINA.into()), modifiers);
            (stats.move_speed, stats.attack_speed)
        };
        let (bare, hastened) = (speeds(&[]), speeds(&[aura]));
        assert!(hastened.0 > bare.0);
        assert_eq!(hastened.1, bare.1);
    }

    #[test]
    fn a_supercharged_lina_gains_from_every_stack_of_fiery_soul() {
        let gained = |stacks| {
            let fiery_soul = StatModifier {
                name: "modifier_lina_fiery_soul",
                level: 4,
                stacks,
                ..StatModifier::default()
            };
            let bare = compute_derived_stats(stat_inputs(HeroId::LINA.into()), &[]);
            let fiery = compute_derived_stats(stat_inputs(HeroId::LINA.into()), &[fiery_soul]);
            fiery.attack_speed - bare.attack_speed
        };
        // Supercharged lets her hold 12, five more than she may without.
        assert_eq!(gained(12) * 7, gained(7) * 12);
        assert!(gained(7) > 0);
    }

    #[test]
    fn largo_speed_talent_applies_fractional_percentage_to_allies() {
        let inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepMelee,
            def: Some(&dotaoss_core::MELEE_CREEP),
        });
        let modifier = StatModifier {
            name: "modifier_largo_song_speed_burst",
            level: 1,
            caster: Some(CasterFacts {
                hero: HeroId::LARGO,
                talents: talent_named(HeroId::LARGO, "special_bonus_unique_largo_7"),
                level: 25,
                scepter: false,
                shard: false,
            }),
            ..StatModifier::default()
        };
        let stats = compute_derived_stats(inputs, &[modifier]);
        assert_eq!(stats.move_speed, Fixed::from_ratio(3926, 10));
    }

    #[test]
    fn level_four_tether_haste_applies_to_a_dominated_neutral() {
        let mut inputs = stat_inputs(DerivedUnit::Other {
            kind: UnitKind::CreepNeutral,
            def: None,
        });
        inputs.base_ms_s2 = 370;
        let modifier = StatModifier {
            name: "modifier_wisp_tether_haste",
            level: 4,
            ..StatModifier::default()
        };
        let stats = compute_derived_stats(inputs, &[modifier]);
        assert_eq!(stats.move_speed, Fixed::from_ratio(2072, 5));
    }

    #[test]
    fn morphling_agility_adds_speed_and_ranged_attack_range() {
        let mut inputs = stat_inputs(HeroId::MORPHLING.into());
        inputs.attributes.agility = Fixed::from_int(80);
        inputs.base_ms_s2 = 285;
        inputs.base_range = Fixed::from_int(350);
        inputs.is_ranged = true;
        let innate = StatModifier {
            name: "modifier_morphling_ebb_and_flow_intrinsic",
            ..StatModifier::default()
        };
        let stats = compute_derived_stats(inputs, &[innate]);
        assert_eq!(stats.move_speed, Fixed::from_int(297));
        assert_eq!(stats.attack_range, Fixed::from_int(370));
    }

    #[test]
    fn a_countdown_told_every_third_tick_runs_down_by_every_tick() {
        let mut history = KitHistory::default();
        let key = (Handle::new(40, 1), Counted::Cooldown);
        // Refreshed at 3, 6, 9…: at 8 the entity still tells what it told at 6.
        let told = [450, 450, 447, 444, 444, 441, 438];
        let left: Vec<u32> = (0..)
            .step_by(2)
            .zip(told)
            .map(|(now, told)| history.run_down(key, told, now))
            .collect();
        assert_eq!(left, [450, 448, 446, 444, 442, 440, 438]);

        assert_eq!(history.run_down(key, 300, 14), 300, "cut short");
        assert_eq!(history.run_down(key, 450, 16), 450, "cast anew");
        assert_eq!(history.run_down(key, 0, 18), 0);
    }

    #[test]
    fn a_countdown_that_stands_still_is_told_as_it_stands() {
        let mut history = KitHistory::default();
        let key = (Handle::new(40, 1), Counted::ChargeRestore);
        history.run_down(key, 90, 10);
        for now in [14, 16, 200] {
            assert_eq!(history.run_down(key, 90, now), 90);
        }
        assert_eq!(history.run_down(key, 1, 300), 1);
        assert_eq!(history.run_down(key, 1, 302), 1, "not over before it is");
    }

    #[test]
    fn what_the_first_pregame_seconds_bought_refunds_in_full_until_the_fortieth() {
        let pregame = 177.5;
        for (bought, sold, full) in [
            (0.1, 36.8, true),
            (18.5, 40.0, true),
            (18.5, 40.1, false),
            (31.7, 41.7, true),
            (31.7, 42.4, false),
            (600.0, 610.0, true),
            (600.0, 610.1, false),
        ] {
            assert_eq!(
                refunds_in_full(pregame + bought, pregame + sold, pregame),
                full,
                "bought at {bought}, sold at {sold}"
            );
        }
        assert!(!refunds_in_full(0.0, pregame, pregame));
    }

    pub(crate) fn equipped_stat_item(id: ItemId) -> ItemView {
        ItemView {
            id,
            charges: None,
            cooldown_left: Ticks::ZERO,
            mute_left: Ticks::ZERO,
            mode: None,
            mana_cost: 0,
            range: 0,
            aim: None,
            owner: SlotId::of::<0>(),
            selling: None,
            dispenser: None,
            locked: None,
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        }
    }

    #[test]
    fn chaos_knight_armageddon_stacks_carry_the_recorded_speed_bonus() {
        let inputs = stat_inputs(HeroId::CHAOS_KNIGHT.into());
        let modifier = StatModifier {
            name: "modifier_chaos_knight_armageddon",
            stacks: 22,
            ..StatModifier::default()
        };
        let stats = compute_derived_stats(inputs, &[modifier]);
        assert_eq!(stats.move_speed, Fixed::from_int(347));
    }

    #[test]
    fn centaur_horsepower_replaces_the_boots_bonus_when_stronger() {
        let mut inputs = stat_inputs(HeroId::CENTAUR.into());
        let boots = [Some(equipped_stat_item(ItemId::BOOTS))];
        inputs.items = &boots;
        inputs.attributes.strength = Fixed::from_int(200);
        inputs.base_ms_s2 = 295;
        let innate = StatModifier {
            name: "modifier_centaur_horsepower",
            ..StatModifier::default()
        };
        let stats = compute_derived_stats(inputs, &[innate]);
        assert_eq!(
            stats.move_speed,
            Fixed::from_int(295) + Fixed::from_int(200) * Fixed::from_ratio(40, 100)
        );
    }

    #[test]
    fn carried_dragon_lance_adds_build_6997_ranged_attack_range() {
        let mut inputs = stat_inputs(HeroId::DROW_RANGER.into());
        let items = [Some(equipped_stat_item(ItemId::DRAGON_LANCE))];
        inputs.is_ranged = true;
        inputs.base_range = Fixed::from_int(625);
        inputs.items = &items;
        let derived = compute_derived_stats(inputs, &[]);
        assert_eq!(derived.attack_range, Fixed::from_int(755));
    }

    #[test]
    fn learned_drow_attack_range_talent_adds_seventy_five_range() {
        let mut inputs = stat_inputs(HeroId::DROW_RANGER.into());
        let keys = dotaoss_core::hero_talent_keys(HeroId::DROW_RANGER).unwrap();
        let index = keys
            .iter()
            .position(|key| *key == "special_bonus_attack_range_75")
            .unwrap();
        inputs.talents = Some(
            Talents::default()
                .with(TalentSlot::new(index as u8).expect("valid talent slot"))
                .expect("valid talent slot"),
        );
        inputs.is_ranged = true;
        inputs.base_range = Fixed::from_int(625);
        let derived = compute_derived_stats(inputs, &[]);
        assert_eq!(derived.attack_range, Fixed::from_int(700));
    }

    #[test]
    fn troll_melee_stance_uses_melee_range_and_base_attack_time() {
        let mut inputs = stat_inputs(HeroId::TROLL_WARLORD.into());
        let stance = [AbilityView {
            on: true,
            ..stub_ability(AbilityId::SWITCH_STANCE)
        }];
        inputs.abilities = &stance;
        inputs.is_ranged = true;
        inputs.base_range = Fixed::from_int(500);
        let modifier = StatModifier {
            name: "modifier_troll_warlord_switch_stance",
            ..StatModifier::default()
        };
        let derived = compute_derived_stats(inputs, &[modifier]);
        assert_eq!(derived.attack_range, Fixed::from_int(150));
        assert_eq!(derived.attack_time, 1400);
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
    fn source_disperser_buff_reaches_the_speed_cap_at_application() {
        let inputs = stat_inputs(HeroId::RIKI.into());
        let suppress = StatModifier {
            name: "modifier_disperser_movespeed_buff",
            ticks_left: Some(120),
            ticks_total: Some(120),
            inflictor: Some(dotaoss_proto::Inflictor::Item(ItemId::DISPERSER)),
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(inputs, &[suppress]).move_speed,
            Fixed::from_int(rules::MAX_MOVE_SPEED)
        );
    }

    #[test]
    fn cloak_speed_requires_rikis_own_invisibility_and_applies_once() {
        let inputs = || StatInputs {
            source: SourceStatFacts {
                unseen: true,
                ..SourceStatFacts::default()
            },
            talents: Some(Talents { bits: 1 }),
            ..stat_inputs(HeroId::RIKI.into())
        };
        let cloak = StatModifier {
            name: "modifier_invisible",
            self_cast: true,
            inflictor: Some(dotaoss_proto::Inflictor::Ability(
                AbilityId::CLOAK_AND_DAGGER,
            )),
            ..StatModifier::default()
        };
        let other = StatModifier {
            inflictor: None,
            ..cloak
        };
        assert_eq!(
            compute_derived_stats(inputs(), &[other]).move_speed,
            Fixed::from_int(325)
        );
        assert_eq!(
            compute_derived_stats(inputs(), &[cloak, cloak]).move_speed,
            Fixed::from_ratio(715, 2)
        );
    }

    #[test]
    fn ancestral_spirit_buff_uses_only_movement_bonuses_determined_by_source_damage() {
        let damage = |amount| ancestral_spirit_speed_bonus(amount, 3, &|_| false);
        assert_eq!(damage(80), Some(700));
        assert_eq!(damage(160), Some(1_400));
        assert_eq!(damage(240), None);
        assert_eq!(damage(560), Some(4_000));
        assert_eq!(damage(83), None);
    }

    #[test]
    fn demon_zeal_stats_come_from_the_recipient_buff() {
        let inputs = || stat_inputs(HeroId::TERRORBLADE.into());
        let buff = StatModifier {
            name: "modifier_terrorblade_demon_zeal",
            inflictor: Some(dotaoss_proto::Inflictor::Ability(AbilityId::DEMON_ZEAL)),
            ..StatModifier::default()
        };
        let carrier = StatModifier {
            name: "modifier_terrorblade_demon_zeal_aura",
            ..buff
        };
        let before = compute_derived_stats(inputs(), &[carrier]);
        let during = compute_derived_stats(inputs(), &[carrier, buff]);
        assert_eq!(before.move_speed, Fixed::from_int(325));
        assert_eq!(during.move_speed, before.move_speed + Fixed::from_int(60));
        assert_eq!(during.attack_speed, before.attack_speed + 90);
    }

    #[test]
    fn mischief_increases_monkey_kings_walk_speed_by_eight_percent() {
        let mut inputs = stat_inputs(HeroId::MONKEY_KING.into());
        inputs.base_ms_s2 = 300;
        let disguise = StatModifier {
            name: "modifier_monkey_king_transform",
            self_cast: true,
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(inputs, &[disguise]).move_speed,
            Fixed::from_int(324)
        );
    }

    #[test]
    fn immaterial_grants_thirty_percent_evasion_at_rank_two() {
        let mut inputs = stat_inputs(HeroId::PHANTOM_ASSASSIN.into());
        let abilities = [AbilityView {
            level: Some(2),
            ..stub_ability(AbilityId::IMMATERIAL)
        }];
        inputs.abilities = &abilities;
        let derived = compute_derived_stats(inputs, &[]);
        assert_eq!(derived.evasion, Odds::percent(30).fraction());
    }

    #[test]
    fn a_naga_evades_the_more_the_more_of_her_stand_near() {
        let evasion = |nagas, key: Option<&str>| {
            let eelskin = StatModifier {
                name: "modifier_naga_siren_eelskin",
                level: 1,
                // Dota counts her and the illusions near her.
                stacks: nagas,
                caster: Some(CasterFacts {
                    hero: HeroId::NAGA_SIREN,
                    talents: key.map_or_else(Talents::default, |key| {
                        talent_named(HeroId::NAGA_SIREN, key)
                    }),
                    level: 20,
                    scepter: false,
                    shard: false,
                }),
                ..StatModifier::default()
            };
            let inputs = stat_inputs(HeroId::NAGA_SIREN.into());
            compute_derived_stats(inputs, &[eelskin]).evasion
        };
        // Each is worth 5%, and a tenth of one more for a level of hers.
        assert_eq!(evasion(1, None), Odds::percent(7).fraction());
        assert_eq!(evasion(4, None), Odds::percent(28).fraction());
        let talent = "special_bonus_unique_naga_siren_eelskin_evasion";
        assert_eq!(evasion(4, Some(talent)), Odds::percent(40).fraction());
    }

    #[test]
    fn hidden_equilibrium_uses_the_mana_talent_while_its_carrier_is_present() {
        let inputs = || StatInputs {
            talents: Some(
                Talents::default()
                    .with(TalentSlot::of::<2>())
                    .expect("valid talent slot"),
            ),
            source: SourceStatFacts {
                current_mana: Fixed::from_int(3_456),
                ..SourceStatFacts::default()
            },
            ..stat_inputs(HeroId::OBSIDIAN_DESTROYER.into())
        };
        let carrier = StatModifier {
            name: "modifier_obsidian_destroyer_equilibrium",
            self_cast: true,
            ..StatModifier::default()
        };
        assert_eq!(
            compute_derived_stats(inputs(), &[]).move_speed,
            Fixed::from_int(325)
        );
        assert_eq!(
            compute_derived_stats(inputs(), &[carrier]).move_speed,
            Fixed::from_int(325) + Fixed::from_ratio(3_456 * 8, 1_000)
        );
    }

    #[test]
    fn insurmountable_converts_strength_to_status_resistance() {
        let mut inputs = stat_inputs(HeroId::TINY.into());
        inputs.attributes.strength = Fixed::from_int(60);
        let abilities = [stub_ability(AbilityId::TINY_INSURMOUNTABLE)];
        inputs.abilities = &abilities;
        let derived = compute_derived_stats(inputs, &[]);
        assert_eq!(derived.status_resist, Fixed::from_ratio(6, 100));
    }

    #[test]
    fn grow_adds_movement_and_armor_and_reduces_attack_speed_at_rank_two() {
        let mut inputs = stat_inputs(HeroId::TINY.into());
        let abilities = [AbilityView {
            level: Some(2),
            ..stub_ability(AbilityId::TINY_GROW)
        }];
        inputs.abilities = &abilities;
        let before = compute_derived_stats(stat_inputs(HeroId::TINY.into()), &[]);
        let after = compute_derived_stats(inputs, &[]);
        assert_eq!(
            (after.move_speed, after.armor, after.attack_speed),
            (
                before.move_speed + Fixed::from_int(20),
                before.armor + Fixed::from_int(10),
                before.attack_speed * 65 / 100
            )
        );
    }

    #[test]
    fn a_regular_illusion_has_eight_hundred_day_vision_and_four_hundred_night_vision() {
        let hero = HeroId::VOID_SPIRIT;
        let day = compute_derived_stats(
            StatInputs {
                is_illusion: true,
                base_vision_s2: 1800,
                ..stat_inputs(hero.into())
            },
            &[],
        );
        let night = compute_derived_stats(
            StatInputs {
                is_illusion: true,
                is_night: true,
                base_vision_s2: 800,
                ..stat_inputs(hero.into())
            },
            &[],
        );
        assert_eq!(
            (day.vision_radius, night.vision_radius),
            (Fixed::from_int(800), Fixed::from_int(400))
        );
    }

    #[test]
    fn vision_radius_applies_carried_reduction_and_blind_effects() {
        let blind_effect = EffectView {
            effective_controls: 0,
            id: EffectId::RAVENS_VEIL_BLIND,
            ticks_left: Some(Ticks::new(90)),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(Ticks::new(90)),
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
            Some(NeutralEquipmentView {
                artifact: manic_id,
                enchantment: Some(NeutralEnchantmentView {
                    item: manic_id,
                    level: 1,
                }),
                cooldown_left: Ticks::ZERO,
                mana_cost: Some(0),
                active: false,
            }),
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[],
        );
        // item_enhancement_manic: vision_reduce 20 (%).
        assert_eq!(
            manic.vision_radius,
            Fixed::from_int(1440),
            "carried vision_reduce_pct (Manic) cuts 1800 vision by 20%"
        );
    }

    #[test]
    fn the_axes_of_both_stances_of_troll_warlord_share_a_button() {
        let expected = dotaoss_core::hero_def(HeroId::TROLL_WARLORD)
            .unwrap()
            .abilities;
        // The axes of the stance he fights in have the button of the two, though Dota shows both.
        for (in_melee, axes) in [
            (false, AbilityId::WHIRLING_AXES_RANGED),
            (true, AbilityId::WHIRLING_AXES_MELEE),
        ] {
            let mut stance = stub_ability(AbilityId::SWITCH_STANCE);
            stance.on = in_melee;
            let raw = vec![
                (10, false, stance),
                (11, false, stub_ability(AbilityId::WHIRLING_AXES_RANGED)),
                (13, false, stub_ability(AbilityId::FERVOR)),
                (14, false, stub_ability(AbilityId::BERSERKERS_RAGE)),
                (15, false, stub_ability(AbilityId::BATTLE_TRANCE)),
            ];
            let melee = (
                12,
                false,
                stub_ability(AbilityId::WHIRLING_AXES_MELEE),
                hidden_sub_ability_parent(AbilityId::WHIRLING_AXES_MELEE)
                    .expect("the melee axes take a button"),
            );
            let (hud, map) =
                layout_hero_abilities(HeroId::TROLL_WARLORD, expected, raw, &[melee], false);
            let ids: Vec<AbilityId> = hud.iter().map(|a| a.id).collect();
            assert_eq!(
                ids,
                vec![
                    AbilityId::SWITCH_STANCE,
                    axes,
                    AbilityId::FERVOR,
                    AbilityId::BERSERKERS_RAGE,
                    AbilityId::BATTLE_TRANCE,
                ]
            );
            assert!(map.contains(&(11, 1)));
            assert!(map.contains(&(12, 1)));
        }
    }

    #[test]
    fn ringmaster_active_souvenir_replaces_empty_souvenir_in_slot_3() {
        assert!(
            ability_bar::takes_anothers_button(AbilityId::STRONGMAN_TONIC),
            "active souvenir must replace EMPTY_SOUVENIR instead of taking a duplicate slot"
        );
        assert_eq!(
            hidden_sub_ability_parent(AbilityId::STRONGMAN_TONIC),
            Some(AbilityId::EMPTY_SOUVENIR)
        );
        let expected = dotaoss_core::hero_def(HeroId::RINGMASTER)
            .unwrap()
            .abilities;
        let raw = vec![
            (10, false, stub_ability(AbilityId::TAME_THE_BEASTS)),
            (11, false, stub_ability(AbilityId::ESCAPE_ACT)),
            (12, false, stub_ability(AbilityId::IMPALEMENT_ARTS)),
            (13, true, stub_ability(AbilityId::EMPTY_SOUVENIR)),
            (14, false, stub_ability(AbilityId::WHEEL_OF_WONDER)),
        ];
        let subs = vec![(
            20,
            false,
            stub_ability(AbilityId::STRONGMAN_TONIC),
            AbilityId::EMPTY_SOUVENIR,
        )];
        let (hud, map) = layout_hero_abilities(HeroId::RINGMASTER, expected, raw, &subs, false);
        let ids: Vec<AbilityId> = hud.iter().map(|a| a.id).collect();
        assert_eq!(
            ids,
            vec![
                AbilityId::TAME_THE_BEASTS,
                AbilityId::ESCAPE_ACT,
                AbilityId::IMPALEMENT_ARTS,
                AbilityId::STRONGMAN_TONIC,
                AbilityId::WHEEL_OF_WONDER,
            ]
        );
        assert!(map.contains(&(20, 3)));
    }

    #[test]
    fn a_stop_or_a_return_stands_beside_its_ability_and_a_landing_in_its_place() {
        let offered = |id: AbilityId, hidden: bool| {
            let held = Held {
                id,
                level: 1,
                hidden,
            };
            let owner = dotaoss_core::HEROES
                .iter()
                .find(|hero| hero.abilities.contains(&id))
                .expect("a hero has it");
            ability_bar::has_button_on(owner.id, held)
        };
        for beside in [
            AbilityId::NIGHTMARE_END,
            AbilityId::FREEZING_FIELD_STOP,
            AbilityId::NOTHL_PROJECTION_END,
            AbilityId::ICE_BLAST_RELEASE,
            AbilityId::KUNKKA_RETURN,
            AbilityId::ONSLAUGHT_RELEASE,
            AbilityId::CONVERGE,
        ] {
            assert!(offered(beside, false), "{beside:?} has a button of its own");
            assert!(
                !offered(beside, true),
                "{beside:?} only while it is offered"
            );
        }
        for within in [
            AbilityId::TELEKINESIS_LAND,
            AbilityId::TELEKINESIS_LAND_SELF,
        ] {
            assert!(!offered(within, false), "{within:?} takes a button");
            assert_eq!(
                hidden_sub_ability_parent(within),
                Some(AbilityId::TELEKINESIS)
            );
        }
    }

    #[test]
    fn phase_boots_not_double_counted_and_slows_and_uncapped_haste_apply() {
        let phase_eff = EffectView {
            effective_controls: 0,
            id: EffectId::PHASE_BOOTS_ACTIVE,
            ticks_left: Some(Ticks::new(90)),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(Ticks::new(90)),
        };
        let flags = UnitModifierFlags {
            phase_active: true,
            ..UnitModifierFlags::default()
        };
        let phased = compute_hero_derived_stats(
            HeroId::AXE,
            false,
            false,
            false,
            Attributes::ZERO,
            None,
            None,
            315,
            1800,
            None,
            &[],
            None,
            None,
            HeroUpgrades::default(),
            flags,
            &[phase_eff],
        );
        // Axe base MS is 315: 315 * 1.20 = 378 (not 315 * 1.40 = 441).
        assert_eq!(
            phased.move_speed,
            Fixed::from_int(378),
            "Phase Boots active must apply +20% once, not double-count to +40%"
        );

        let gale_eff = EffectView {
            effective_controls: 0,
            id: EffectId::VENOMANCER_VENOMOUS_GALE,
            ticks_left: Some(Ticks::new(225)),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: Some(Ticks::new(450)),
        };
        let slowed = compute_hero_derived_stats(
            HeroId::AXE,
            false,
            false,
            false,
            Attributes::ZERO,
            None,
            None,
            310,
            1800,
            None,
            &[],
            None,
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[gale_eff],
        );
        assert!(
            slowed.move_speed < Fixed::from_int(275),
            "Venomous Gale must slow hero below 275 MS, got {:?}",
            slowed.move_speed
        );

        let charge_eff = EffectView {
            effective_controls: 0,
            id: EffectId::CHARGE_OF_DARKNESS,
            ticks_left: None,
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: None,
        };
        let charging = compute_hero_derived_stats(
            HeroId::SPIRIT_BREAKER,
            false,
            false,
            false,
            Attributes::ZERO,
            None,
            None,
            295,
            1800,
            None,
            &[],
            None,
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[charge_eff],
        );
        assert!(
            charging.move_speed > Fixed::from_int(550),
            "Charge of Darkness must exceed the 550 MS normal cap, got {:?}",
            charging.move_speed
        );
    }

    #[test]
    fn morphling_morphed_rubick_stolen_and_courier_pack_match_server_layout() {
        // 1. Morphling morphed into QoP: copied Q/W/E in 0..2, MORPH_REPLICATE in slot 5.
        let morph_expected = dotaoss_core::hero_def(HeroId::MORPHLING).unwrap().abilities;
        let morph_raw = vec![
            (10, true, stub_ability(AbilityId::WAVEFORM)),
            (11, true, stub_ability(AbilityId::ADAPTIVE_STRIKE)),
            (12, true, stub_ability(AbilityId::ATTRIBUTE_SHIFT_AGI)),
            (13, true, stub_ability(AbilityId::ATTRIBUTE_SHIFT_STR)),
            (14, true, stub_ability(AbilityId::MORPH)),
            (15, true, stub_ability(AbilityId::EBB_AND_FLOW)),
            (20, false, stub_ability(AbilityId::SHADOW_STRIKE)),
            (21, false, stub_ability(AbilityId::QOP_BLINK)),
            (22, false, stub_ability(AbilityId::SCREAM_OF_PAIN)),
        ];
        let morph_subs = vec![(
            16,
            false,
            stub_ability(AbilityId::MORPH_REPLICATE),
            AbilityId::MORPH,
        )];
        let (mhud, mmap) = layout_hero_abilities_with_context(
            HeroId::MORPHLING,
            morph_expected,
            morph_raw,
            &morph_subs,
            false,
            false,
            &[20, 21, 22],
            &[],
        );
        assert_eq!(mhud[0].id, AbilityId::SHADOW_STRIKE);
        assert_eq!(mhud[1].id, AbilityId::QOP_BLINK);
        assert_eq!(mhud[2].id, AbilityId::SCREAM_OF_PAIN);
        assert_eq!(mhud[5].id, AbilityId::MORPH_REPLICATE);
        assert!(mmap.contains(&(16, 5)));

        // 2. Rubick with 2 stolen spells: Q/W/E in 0..2, stolen in 3..4, Spell Steal in 5, Curiosity in 6.
        let rubick_expected = dotaoss_core::hero_def(HeroId::RUBICK).unwrap().abilities;
        let rubick_raw = vec![
            (10, false, stub_ability(AbilityId::TELEKINESIS)),
            (11, false, stub_ability(AbilityId::FADE_BOLT)),
            (12, false, stub_ability(AbilityId::ARCANE_SUPREMACY)),
            (13, false, stub_ability(AbilityId::SPELL_STEAL)),
            (14, false, stub_ability(AbilityId::CURIOSITY)),
            (30, false, stub_ability(AbilityId::SHADOW_STRIKE)),
            (31, false, stub_ability(AbilityId::SCREAM_OF_PAIN)),
        ];
        let rubick_subs = vec![
            (
                15,
                true,
                stub_ability(AbilityId::TELEKINESIS_LAND),
                AbilityId::TELEKINESIS,
            ),
            (
                16,
                true,
                stub_ability(AbilityId::TELEKINESIS_LAND_SELF),
                AbilityId::TELEKINESIS,
            ),
        ];
        let (rhud, rmap) = layout_hero_abilities_with_context(
            HeroId::RUBICK,
            rubick_expected,
            rubick_raw,
            &rubick_subs,
            false,
            false,
            &[],
            &[30, 31],
        );
        assert_eq!(
            rhud.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![
                AbilityId::TELEKINESIS,
                AbilityId::FADE_BOLT,
                AbilityId::ARCANE_SUPREMACY,
                AbilityId::SHADOW_STRIKE,
                AbilityId::SCREAM_OF_PAIN,
                AbilityId::SPELL_STEAL,
                AbilityId::CURIOSITY,
            ]
        );
        assert!(rmap.contains(&(15, 0)));
        assert!(rmap.contains(&(30, 3)));
        assert!(rmap.contains(&(31, 4)));

        // 3. Courier 9-slot packing recovers items in slots 6..8 into empty slots of 0..6.
        let item = |id: ItemId| ItemView {
            id,
            charges: Some(1),
            cooldown_left: Ticks::ZERO,
            mute_left: Ticks::ZERO,
            mode: None,
            mana_cost: 0,
            range: 0,
            aim: None,
            owner: SlotId::of::<0>(),
            selling: None,
            dispenser: None,
            locked: None,
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        };
        let mut raw_slots = vec![None; HERO_ITEM_SLOTS];
        raw_slots[0] = Some((100, item(ItemId::MAGIC_STICK)));
        raw_slots[6] = Some((106, item(ItemId::IRON_BRANCH)));
        raw_slots[7] = Some((107, item(ItemId::TANGO)));
        let (packed, pmap) = pack_courier_items(raw_slots);
        assert_eq!(packed.len(), COURIER_ITEM_SLOTS);
        assert_eq!(packed[0].map(|i| i.id), Some(ItemId::MAGIC_STICK));
        assert_eq!(packed[6].map(|i| i.id), Some(ItemId::IRON_BRANCH));
        assert_eq!(packed[7].map(|i| i.id), Some(ItemId::TANGO));
        assert!(pmap.contains(&(106, 6, ItemId::IRON_BRANCH)));
        assert!(pmap.contains(&(107, 7, ItemId::TANGO)));
    }

    #[test]
    fn a10_unenchanted_neutral_artifact_does_not_add_boots_move_speed() {
        let base = compute_hero_derived_stats(
            HeroId::LEGION_COMMANDER,
            false,
            false,
            false,
            Attributes::ZERO,
            Some(0.0),
            Some(25.0),
            330,
            1800,
            Some(1.7),
            &[],
            None,
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[],
        );
        let unenchanted = NeutralEquipmentView {
            artifact: ItemId(214), // item_divine_regalia (+25% damage, +0 MS)
            enchantment: None,
            cooldown_left: Ticks::ZERO,
            mana_cost: Some(0),
            active: false,
        };
        let with_neutral = compute_hero_derived_stats(
            HeroId::LEGION_COMMANDER,
            false,
            false,
            false,
            Attributes::ZERO,
            Some(0.0),
            Some(25.0),
            330,
            1800,
            Some(1.7),
            &[],
            Some(unenchanted),
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[],
        );
        assert_eq!(
            with_neutral.move_speed, base.move_speed,
            "unenchanted neutral artifact must NOT fabricate ItemId(0) (item_boots, +45 MS)"
        );
    }

    #[test]
    fn a11_largo_slowres_not_penalized_as_slow() {
        let base = compute_hero_derived_stats(
            HeroId::ANTIMAGE,
            false,
            false,
            false,
            Attributes::ZERO,
            Some(0.0),
            Some(25.0),
            310,
            1800,
            Some(1.4),
            &[],
            None,
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[],
        );
        let slowres = EffectView {
            effective_controls: 0,
            id: EffectId::LARGO_DOUBLE_TIME_SLOWRES,
            ticks_left: Some(Ticks::new(60)),
            ticks_total: Some(Ticks::new(60)),
            stacks: None,
            caster: None,
            inflictor: None,
        };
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
            Some(1.4),
            &[],
            None,
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[slowres],
        );
        assert_eq!(
            derived.move_speed, base.move_speed,
            "modifier_largo_song_speed_burst_slowres must NOT apply a -20% slow penalty"
        );
        assert!(
            !derived.slowed,
            "modifier_largo_song_speed_burst_slowres must NOT set slowed"
        );

        let frost = EffectView {
            effective_controls: 0,
            id: EffectId::FROST,
            ticks_left: Some(Ticks::new(60)),
            ticks_total: Some(Ticks::new(60)),
            stacks: None,
            caster: None,
            inflictor: None,
        };
        let frosted = compute_hero_derived_stats(
            HeroId::ANTIMAGE,
            false,
            false,
            false,
            Attributes::ZERO,
            Some(0.0),
            Some(25.0),
            310,
            1800,
            Some(1.4),
            &[],
            None,
            None,
            HeroUpgrades::default(),
            UnitModifierFlags::default(),
            &[frost],
        );
        assert!(
            frosted.move_speed < Fixed::from_int(310),
            "Orb of Frost must slow movement speed"
        );
        assert!(
            frosted.slowed,
            "Orb of Frost must set derived.slowed so StatusFlags::SLOWED is propagated"
        );
    }

    #[test]
    fn intrinsic_non_hud_summon_passives_are_filtered_as_internal() {
        for key in [
            "broodmother_poison_sting",
            "broodmother_spawn_spiderite",
            "warlock_golem_flaming_fists",
            "warlock_golem_permanent_immolation",
            "necronomicon_archer_aoe",
            "necronomicon_warrior_last_will",
            "necronomicon_warrior_mana_burn",
            "elder_titan_natural_order_spirit",
            "techies_remote_mines_self_detonate",
        ] {
            assert!(
                is_internal_or_cosmetic_ability(key),
                "{key} must be classified as a non-HUD intrinsic summon passive"
            );
        }
    }

    #[test]
    fn phoenix_and_pangolier_swap_sub_abilities_share_parent_slot() {
        for (sub, parent) in [
            (AbilityId::LAUNCH_FIRE_SPIRIT, AbilityId::FIRE_SPIRITS),
            (AbilityId::ICARUS_DIVE_STOP, AbilityId::ICARUS_DIVE),
            (AbilityId::SUN_RAY_STOP, AbilityId::SUN_RAY),
            (AbilityId::GYROSHELL_STOP, AbilityId::GYROSHELL),
            (AbilityId::ROLLUP_STOP, AbilityId::ROLLUP),
        ] {
            assert!(
                ability_bar::takes_anothers_button(sub),
                "{sub:?} must share its parent slot rather than taking an extra slot"
            );
            assert_eq!(hidden_sub_ability_parent(sub), Some(parent));
        }

        let expected = dotaoss_core::hero_def(HeroId::PHOENIX).unwrap().abilities;
        let raw = vec![
            (10, false, stub_ability(AbilityId::ICARUS_DIVE)),
            (11, true, stub_ability(AbilityId::FIRE_SPIRITS)),
            (12, false, stub_ability(AbilityId::SUN_RAY)),
            (13, false, stub_ability(AbilityId::SUN_RAY_TOGGLE_MOVE)),
            (14, false, stub_ability(AbilityId::SUPERNOVA)),
            (15, true, stub_ability(AbilityId::DYING_LIGHT)),
        ];
        let subs = vec![(
            20,
            false,
            stub_ability(AbilityId::LAUNCH_FIRE_SPIRIT),
            AbilityId::FIRE_SPIRITS,
        )];
        let (hud, map) = layout_hero_abilities(HeroId::PHOENIX, expected, raw, &subs, false);
        assert_eq!(hud[1].id, AbilityId::LAUNCH_FIRE_SPIRIT);
        assert!(map.contains(&(20, 1)));
    }

    #[test]
    fn rubick_stolen_hidden_parents_rhapsody_songs_and_souvenirs_map_cleanly() {
        let rubick_expected = dotaoss_core::hero_def(HeroId::RUBICK).unwrap().abilities;
        // Stolen parent hidden while contextual sub-ability is active.
        assert!(should_keep_hero_ability_in_raw_visible(
            HeroId::RUBICK,
            AbilityId::CHAKRAM,
            1,
            true,
            false,
            true,
            false,
        ));
        let raw = vec![
            (10, false, stub_ability(AbilityId::TELEKINESIS)),
            (11, false, stub_ability(AbilityId::FADE_BOLT)),
            (12, false, stub_ability(AbilityId::ARCANE_SUPREMACY)),
            (13, false, stub_ability(AbilityId::SPELL_STEAL)),
            (14, false, stub_ability(AbilityId::CURIOSITY)),
            (30, true, stub_ability(AbilityId::CHAKRAM)),
            (31, true, stub_ability(AbilityId::CELESTIAL_HAMMER)),
        ];
        let subs = vec![
            (
                40,
                false,
                stub_ability(AbilityId::RETURN_CHAKRAM),
                AbilityId::CHAKRAM,
            ),
            (
                41,
                false,
                stub_ability(AbilityId::CONVERGE),
                AbilityId::CELESTIAL_HAMMER,
            ),
        ];
        let (hud, map) = layout_hero_abilities_with_context(
            HeroId::RUBICK,
            rubick_expected,
            raw,
            &subs,
            false,
            false,
            &[],
            &[30, 31],
        );
        assert_eq!(hud[3].id, AbilityId::RETURN_CHAKRAM);
        assert_eq!(hud[4].id, AbilityId::CONVERGE);
        assert!(map.contains(&(40, 3)));
        assert!(map.contains(&(41, 4)));

        // Stolen Amphibian Rhapsody replaces slots 0, 1, 2 with Largo songs while active.
        let mut rhapsody = stub_ability(AbilityId::AMPHIBIAN_RHAPSODY);
        rhapsody.on = true;
        let raw_rhapsody = vec![
            (10, true, stub_ability(AbilityId::TELEKINESIS)),
            (11, true, stub_ability(AbilityId::FADE_BOLT)),
            (12, true, stub_ability(AbilityId::ARCANE_SUPREMACY)),
            (13, false, stub_ability(AbilityId::SPELL_STEAL)),
            (14, false, stub_ability(AbilityId::CURIOSITY)),
            (35, false, rhapsody),
        ];
        let song_subs = vec![
            (
                50,
                false,
                stub_ability(AbilityId::LARGO_SONG_FIGHT_SONG),
                AbilityId::CATCHY_LICK,
            ),
            (
                51,
                false,
                stub_ability(AbilityId::LARGO_SONG_DOUBLE_TIME),
                AbilityId::FROGSTOMP,
            ),
            (
                52,
                false,
                stub_ability(AbilityId::LARGO_SONG_GOOD_VIBRATIONS),
                AbilityId::CROAK_OF_GENIUS,
            ),
        ];
        let (rhud, rmap) = layout_hero_abilities_with_context(
            HeroId::RUBICK,
            rubick_expected,
            raw_rhapsody,
            &song_subs,
            true,
            false,
            &[],
            &[35],
        );
        assert_eq!(rhud[0].id, AbilityId::LARGO_SONG_FIGHT_SONG);
        assert_eq!(rhud[1].id, AbilityId::LARGO_SONG_DOUBLE_TIME);
        assert_eq!(rhud[2].id, AbilityId::LARGO_SONG_GOOD_VIBRATIONS);
        assert!(rmap.contains(&(50, 0)));
        assert!(rmap.contains(&(51, 1)));
        assert!(rmap.contains(&(52, 2)));

        // Stolen orphan contextual sub-ability (e.g. Ringmaster souvenir without EMPTY_SOUVENIR).
        let raw_souvenir = vec![
            (10, false, stub_ability(AbilityId::TELEKINESIS)),
            (11, false, stub_ability(AbilityId::FADE_BOLT)),
            (12, false, stub_ability(AbilityId::ARCANE_SUPREMACY)),
            (13, false, stub_ability(AbilityId::SPELL_STEAL)),
            (14, false, stub_ability(AbilityId::CURIOSITY)),
        ];
        let souvenir_subs = vec![(
            60,
            false,
            stub_ability(AbilityId::WHOOPEE_CUSHION),
            AbilityId::EMPTY_SOUVENIR,
        )];
        let (shud, smap) = layout_hero_abilities_with_context(
            HeroId::RUBICK,
            rubick_expected,
            raw_souvenir,
            &souvenir_subs,
            false,
            false,
            &[],
            &[],
        );
        assert_eq!(shud[3].id, AbilityId::WHOOPEE_CUSHION);
        assert!(smap.contains(&(60, 3)));
    }

    #[test]
    fn morphling_copied_hidden_parent_keeps_slot_beside_its_active_sub_ability() {
        let morph_expected = dotaoss_core::hero_def(HeroId::MORPHLING).unwrap().abilities;
        let morph_raw = vec![
            (10, true, stub_ability(AbilityId::WAVEFORM)),
            (11, true, stub_ability(AbilityId::ADAPTIVE_STRIKE)),
            (12, true, stub_ability(AbilityId::ATTRIBUTE_SHIFT_AGI)),
            (13, true, stub_ability(AbilityId::ATTRIBUTE_SHIFT_STR)),
            (14, true, stub_ability(AbilityId::MORPH)),
            (15, true, stub_ability(AbilityId::EBB_AND_FLOW)),
            (20, true, stub_ability(AbilityId::ONSLAUGHT)),
            (21, false, stub_ability(AbilityId::TRAMPLE)),
            (22, false, stub_ability(AbilityId::UPROAR)),
        ];
        let morph_subs = vec![
            (
                16,
                false,
                stub_ability(AbilityId::MORPH_REPLICATE),
                AbilityId::MORPH,
            ),
            (
                25,
                false,
                stub_ability(AbilityId::ONSLAUGHT_RELEASE),
                AbilityId::ONSLAUGHT,
            ),
        ];
        let (mhud, mmap) = layout_hero_abilities_with_context(
            HeroId::MORPHLING,
            morph_expected,
            morph_raw,
            &morph_subs,
            false,
            false,
            &[20, 21, 22],
            &[],
        );
        assert_eq!(mhud[0].id, AbilityId::ONSLAUGHT);
        assert_eq!(mhud[1].id, AbilityId::TRAMPLE);
        assert_eq!(mhud[3].id, AbilityId::ONSLAUGHT_RELEASE);
        assert!(mmap.contains(&(20, 0)));
        assert!(mmap.contains(&(25, 3)));
    }

    #[test]
    fn kez_hidden_sai_counterparts_are_kept_for_stance_slot_binding() {
        assert!(should_keep_hero_ability_in_raw_visible(
            HeroId::KEZ,
            AbilityId::TALON_TOSS,
            2,
            true,
            false,
            false,
            false,
        ));
        assert!(should_keep_hero_ability_in_raw_visible(
            HeroId::KEZ,
            AbilityId::GRAPPLING_CLAW,
            2,
            true,
            true,
            false,
            false,
        ));
    }

    #[test]
    fn hero_bar_trim_preserves_hidden_parent_of_contextual_sub_ability() {
        let expected = dotaoss_core::hero_def(HeroId::MONKEY_KING)
            .unwrap()
            .abilities;
        // Simulate 9 visible entries where WUKONGS_COMMAND is the last s2_hidden entry (because
        // TRANSFIGURATION is active) while an earlier slot is also s2_hidden.
        let raw = vec![
            (10, false, stub_ability(AbilityId::BOUNDLESS_STRIKE)),
            (11, false, stub_ability(AbilityId::TREE_DANCE)),
            (12, false, stub_ability(AbilityId::PRIMAL_SPRING)),
            (13, false, stub_ability(AbilityId::JINGU_MASTERY)),
            (14, true, stub_ability(AbilityId::MISCHIEF)),
            (15, true, stub_ability(AbilityId::WUKONGS_COMMAND)),
            (16, false, stub_ability(AbilityId::SHADOW_STRIKE)),
            (17, false, stub_ability(AbilityId::SCREAM_OF_PAIN)),
            (18, false, stub_ability(AbilityId::QOP_BLINK)),
        ];
        let subs = vec![(
            25,
            false,
            stub_ability(AbilityId::TRANSFIGURATION),
            AbilityId::WUKONGS_COMMAND,
        )];
        let (hud, map) = layout_hero_abilities(HeroId::MONKEY_KING, expected, raw, &subs, false);
        let slot = hud
            .iter()
            .position(|a| a.id == AbilityId::TRANSFIGURATION)
            .expect("TRANSFIGURATION must replace preserved WUKONGS_COMMAND slot");
        assert!(map.contains(&(25, slot as u8)));
    }

    #[test]
    fn multiple_contextual_subs_sharing_parent_all_bind_after_first_swaps_in() {
        // Ringmaster holds active FUNHOUSE_MIRROR (slot 3) plus hidden WHOOPEE_CUSHION and
        // STRONGMAN_TONIC, all sharing parent EMPTY_SOUVENIR. Swapping FUNHOUSE_MIRROR into slot 3
        // must NOT prevent WHOOPEE_CUSHION / STRONGMAN_TONIC from binding to slot 3.
        let expected = dotaoss_core::hero_def(HeroId::RINGMASTER)
            .unwrap()
            .abilities;
        let raw = vec![
            (10, false, stub_ability(AbilityId::TAME_THE_BEASTS)),
            (11, false, stub_ability(AbilityId::ESCAPE_ACT)),
            (12, false, stub_ability(AbilityId::IMPALEMENT_ARTS)),
            (13, true, stub_ability(AbilityId::EMPTY_SOUVENIR)),
            (14, false, stub_ability(AbilityId::WHEEL_OF_WONDER)),
        ];
        let subs = vec![
            (
                20,
                false,
                stub_ability(AbilityId::FUNHOUSE_MIRROR),
                AbilityId::EMPTY_SOUVENIR,
            ),
            (
                21,
                true,
                stub_ability(AbilityId::WHOOPEE_CUSHION),
                AbilityId::EMPTY_SOUVENIR,
            ),
            (
                22,
                true,
                stub_ability(AbilityId::STRONGMAN_TONIC),
                AbilityId::EMPTY_SOUVENIR,
            ),
        ];
        let (hud, map) = layout_hero_abilities(HeroId::RINGMASTER, expected, raw, &subs, false);
        assert_eq!(hud[3].id, AbilityId::FUNHOUSE_MIRROR);
        assert!(map.contains(&(20, 3)));
        assert!(
            map.contains(&(21, 3)),
            "WHOOPEE_CUSHION must still bind to slot 3 after FUNHOUSE_MIRROR swapped in"
        );
        assert!(
            map.contains(&(22, 3)),
            "STRONGMAN_TONIC must still bind to slot 3 after FUNHOUSE_MIRROR swapped in"
        );

        // Same invariant on Rubick: active TELEKINESIS_LAND in slot 0 must not unbind TELEKINESIS_LAND_SELF.
        let rubick_expected = dotaoss_core::hero_def(HeroId::RUBICK).unwrap().abilities;
        let r_raw = vec![
            (10, true, stub_ability(AbilityId::TELEKINESIS)),
            (11, false, stub_ability(AbilityId::FADE_BOLT)),
            (12, false, stub_ability(AbilityId::ARCANE_SUPREMACY)),
            (13, false, stub_ability(AbilityId::SPELL_STEAL)),
            (14, false, stub_ability(AbilityId::CURIOSITY)),
        ];
        let r_subs = vec![
            (
                30,
                false,
                stub_ability(AbilityId::TELEKINESIS_LAND),
                AbilityId::TELEKINESIS,
            ),
            (
                31,
                true,
                stub_ability(AbilityId::TELEKINESIS_LAND_SELF),
                AbilityId::TELEKINESIS,
            ),
        ];
        let (rhud, rmap) = layout_hero_abilities_with_context(
            HeroId::RUBICK,
            rubick_expected,
            r_raw,
            &r_subs,
            false,
            false,
            &[],
            &[],
        );
        assert_eq!(rhud[0].id, AbilityId::TELEKINESIS_LAND);
        assert!(rmap.contains(&(30, 0)));
        assert!(
            rmap.contains(&(31, 0)),
            "TELEKINESIS_LAND_SELF must still bind to slot 0 after TELEKINESIS_LAND swapped in"
        );
    }

    #[test]
    fn a_running_action_moves_no_other_button_though_it_trades_places_with_its_ability() {
        let at_rest = [
            AbilityId::WISP_TETHER,
            AbilityId::THUNDER_STRIKE,
            AbilityId::WISP_OVERCHARGE,
            AbilityId::SONIC_WAVE,
            AbilityId::DEFILEMENT,
            AbilityId::WISP_TETHER_BREAK,
        ];
        let mut tethered = at_rest;
        tethered.swap(0, 5);
        assert_eq!(in_places_at_rest(at_rest.into_iter()), at_rest);
        assert_eq!(in_places_at_rest(tethered.into_iter()), at_rest);
    }

    #[test]
    fn unburrow_and_launch_snowball_bind_and_swap_on_owner_and_rubick() {
        assert_eq!(
            hidden_sub_ability_parent(AbilityId::UNBURROW),
            Some(AbilityId::BURROW)
        );
        assert_eq!(
            hidden_sub_ability_parent(AbilityId::LAUNCH_SNOWBALL),
            Some(AbilityId::SNOWBALL)
        );
        assert!(ability_bar::takes_anothers_button(AbilityId::UNBURROW));
        assert!(!ability_bar::takes_anothers_button(
            AbilityId::LAUNCH_SNOWBALL
        ));
        assert!(is_non_learnable_sub_or_extra(AbilityId::UNBURROW));
        assert!(is_non_learnable_sub_or_extra(AbilityId::LAUNCH_SNOWBALL));

        // Rubick with stolen Burrow while burrowed (BURROW hidden, UNBURROW active) and unburrowed.
        let rubick_expected = dotaoss_core::hero_def(HeroId::RUBICK).unwrap().abilities;
        let rubick_base = || {
            vec![
                (10, false, stub_ability(AbilityId::TELEKINESIS)),
                (11, false, stub_ability(AbilityId::FADE_BOLT)),
                (12, false, stub_ability(AbilityId::ARCANE_SUPREMACY)),
                (13, false, stub_ability(AbilityId::SPELL_STEAL)),
                (14, false, stub_ability(AbilityId::CURIOSITY)),
            ]
        };

        let mut r_burrowed = rubick_base();
        r_burrowed.push((20, true, stub_ability(AbilityId::BURROW)));
        let r_unburrow_active = vec![(
            21,
            false,
            stub_ability(AbilityId::UNBURROW),
            AbilityId::BURROW,
        )];
        let (hud, map) = layout_hero_abilities_with_context(
            HeroId::RUBICK,
            rubick_expected,
            r_burrowed,
            &r_unburrow_active,
            false,
            false,
            &[],
            &[20, 21],
        );
        assert_eq!(hud[3].id, AbilityId::UNBURROW);
        assert_eq!(hud[7].id, AbilityId::BURROW);
        assert!(map.contains(&(20, 7)));
        assert!(map.contains(&(21, 3)));

        let mut r_snowball_rolling = rubick_base();
        r_snowball_rolling.push((30, true, stub_ability(AbilityId::SNOWBALL)));
        let r_launch_active = vec![(
            31,
            false,
            stub_ability(AbilityId::LAUNCH_SNOWBALL),
            AbilityId::SNOWBALL,
        )];
        let (hud2, map2) = layout_hero_abilities_with_context(
            HeroId::RUBICK,
            rubick_expected,
            r_snowball_rolling,
            &r_launch_active,
            false,
            false,
            &[],
            &[30, 31],
        );
        assert_eq!(hud2[3].id, AbilityId::LAUNCH_SNOWBALL);
        assert_eq!(hud2[7].id, AbilityId::SNOWBALL);
        assert!(map2.contains(&(30, 7)));
        assert!(map2.contains(&(31, 3)));

        let mut r_snowball_idle = rubick_base();
        r_snowball_idle.push((30, false, stub_ability(AbilityId::SNOWBALL)));
        let r_launch_hidden = vec![(
            31,
            true,
            stub_ability(AbilityId::LAUNCH_SNOWBALL),
            AbilityId::SNOWBALL,
        )];
        let (hud3, map3) = layout_hero_abilities_with_context(
            HeroId::RUBICK,
            rubick_expected,
            r_snowball_idle,
            &r_launch_hidden,
            false,
            false,
            &[],
            &[30, 31],
        );
        assert_eq!(hud3[3].id, AbilityId::SNOWBALL);
        assert_eq!(hud3[7].id, AbilityId::LAUNCH_SNOWBALL);
        assert!(map3.contains(&(30, 3)));
        assert!(map3.contains(&(31, 7)));
    }
}
