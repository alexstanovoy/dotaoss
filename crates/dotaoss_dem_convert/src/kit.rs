//! Hero, courier, Spirit Bear, and controllable summon abilities, talents, items,
//! backpack/stash/TP/neutral slots, and cast/channel state from Source 2 entity tables.

use std::cell::RefCell;
use std::collections::VecDeque;

use dotadem::{Entities, Entity, FieldPath, Handle, StringTables};
use dotaoss_core::{DisassembleRule, StatTalent, rules};
use dotaoss_proto::limits::{
    BACKPACK_SLOTS, COURIER_ITEM_SLOTS, HERO_ITEM_SLOTS, INVENTORY_SLOTS, MAX_ABILITY_SLOTS,
    MAX_HIDDEN_ABILITIES, STASH_SLOTS,
};
use dotaoss_proto::{
    AbilityId, AbilityView, ActionPhase, Attribute, BackpackView, Beat, CooldownView, Disassembly,
    DispenserView, EffectId, HeroId, HeroUpgrades, Inflictor, ItemId, ItemSlot, ItemView,
    NeutralEnchantmentView, NeutralEquipmentView, OwnAbilityView, OwnItemView, OwnNeutralView,
    RuneKind, SlotId, StatusFlags, TalentSlot, TalentView, Talents, Tick, Ticks, UnitActionView,
    UnitKind, UnitView, WorldView,
};
use rustc_hash::FxHashMap;

use crate::ability_bar::{self, Held};
use crate::catalogue::catalogue;
#[cfg(test)]
use crate::derived_stats::CastSpeed;
use crate::derived_stats::carried_stats;
use crate::fields::{
    aegis_expires_in, bottle_rune_ticks_left, deadline_to_ticks_left, disassembly_window_left,
    entity_name, entity_name_in, paths, read_bool, read_f32, read_i32, read_player_id, read_u32,
    secs_to_ticks, ticks_since,
};
use crate::modifiers::{ModifierTracker, UnitModifierFlags};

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
    ability_levels: RefCell<FxHashMap<u32, Option<FieldPath>>>,
    reincarnating: RefCell<FxHashMap<u32, Option<FieldPath>>>,
    strength_total: RefCell<FxHashMap<u32, Option<FieldPath>>>,
    agility_total: RefCell<FxHashMap<u32, Option<FieldPath>>>,
    attack_range: RefCell<FxHashMap<u32, Option<FieldPath>>>,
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

    /// The level an ability's entity tells, for whoever wants nothing else of it.
    pub(crate) fn ability_level(&self, entities: &Entities, ability: &Entity) -> Option<u32> {
        let class = ability.class_id();
        let mut levels = self.ability_levels.borrow_mut();
        let path = levels
            .entry(class)
            .or_insert_with(|| entities.path(class, "m_iLevel").ok());
        read_u32(ability, path.as_ref())
    }

    /// Whether a hero entity's Source 2 `m_bReincarnating` field is currently set.
    fn hero_reincarnating(&self, entities: &Entities, hero: &Entity) -> Option<bool> {
        let class = hero.class_id();
        let mut paths_by_class = self.reincarnating.borrow_mut();
        let path = paths_by_class
            .entry(class)
            .or_insert_with(|| entities.path(class, "m_bReincarnating").ok());
        read_bool(hero, path.as_ref())
    }

    fn hero_strength_total(&self, entities: &Entities, hero: &Entity) -> Option<f32> {
        let class = hero.class_id();
        let mut paths_by_class = self.strength_total.borrow_mut();
        let path = paths_by_class
            .entry(class)
            .or_insert_with(|| entities.path(class, "m_flStrengthTotal").ok());
        read_f32(hero, path.as_ref())
    }

    fn hero_agility_total(&self, entities: &Entities, hero: &Entity) -> Option<f32> {
        let class = hero.class_id();
        let mut paths_by_class = self.agility_total.borrow_mut();
        let path = paths_by_class
            .entry(class)
            .or_insert_with(|| entities.path(class, "m_flAgilityTotal").ok());
        read_f32(hero, path.as_ref())
    }

    fn hero_attack_range(&self, entities: &Entities, hero: &Entity) -> Option<i32> {
        let class = hero.class_id();
        let mut paths_by_class = self.attack_range.borrow_mut();
        let path = paths_by_class
            .entry(class)
            .or_insert_with(|| entities.path(class, "m_iAttackRange").ok());
        read_i32(hero, path.as_ref())
    }
}

/// An ability channel read from Source 2 entity fields before unified `UnitActionView` projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChannelInProgress {
    pub ability: AbilityId,
    pub elapsed: Ticks,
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
    pub active_channel: Option<ChannelInProgress>,
    pub active_item: Option<ItemSlot>,
    pub active_item_channel_elapsed: Option<u32>,
    pub ability_entity_to_slot: Vec<(u32, u8)>,
    pub item_entity_to_slot: Vec<(u32, u8, ItemId)>,
    pub items_mapped: u64,
    pub items_unmapped: u64,
    pub abilities_mapped: u64,
    pub abilities_unmapped: u64,
    pub hero_level: u8,
    pub can_learn_directly: bool,
}

/// Extracted abilities and items for a courier or controllable non-hero unit (Spirit Bear,
/// summons, dominated neutrals).
#[derive(Clone)]
pub(crate) struct UnitKitSnapshot {
    pub abilities: Vec<AbilityView>,
    pub hidden_abilities: Vec<AbilityView>,
    pub items: Vec<Option<ItemView>>,
    pub town_portal: Option<ItemView>,
    pub neutral: Option<NeutralEquipmentView>,
    pub ability_entity_to_slot: Vec<(u32, u8)>,
    pub item_entity_to_slot: Vec<(u32, u8, ItemId)>,
    pub active_cast: Option<CastInProgress>,
    pub active_channel: Option<ChannelInProgress>,
    pub items_mapped: u64,
    pub items_unmapped: u64,
    pub abilities_mapped: u64,
    pub abilities_unmapped: u64,
    /// Whether nothing of it runs on time: it stays the same until one of its entities changes.
    pub at_rest: bool,
}

/// The kits of the units that are at rest, as a camp of the jungle is for most of a match, each
/// until an event tells that the unit or an ability of its changed.
#[derive(Default)]
pub(crate) struct RestingKits {
    kits: FxHashMap<u32, (Handle, UnitKitSnapshot)>,
    /// Which unit holds each ability, by the indices of their entities.
    holders: FxHashMap<u32, u32>,
}

impl RestingKits {
    pub(crate) fn get(&self, unit: Handle) -> Option<&UnitKitSnapshot> {
        let (handle, kit) = self.kits.get(&unit.index())?;
        (*handle == unit).then_some(kit)
    }

    /// Remembers a kit that is at rest. An entity out of the recorder's sight may change without
    /// an event, so a kit with one is read anew every time.
    pub(crate) fn keep(
        &mut self,
        entities: &Entities,
        unit: &Entity,
        abilities: &[Handle],
        kit: &UnitKitSnapshot,
    ) {
        let index = unit.index();
        let is_told_of = |&ability: &Handle| {
            entities.by_handle(ability).is_some_and(Entity::is_active)
                && *self.holders.get(&ability.index()).unwrap_or(&index) == index
        };
        if !kit.at_rest || !unit.is_active() || !abilities.iter().all(is_told_of) {
            return;
        }
        let held = abilities.iter().map(|ability| (ability.index(), index));
        self.holders.extend(held);
        self.kits.insert(index, (unit.handle(), kit.clone()));
    }

    /// Forgets what a changed entity had a part in.
    pub(crate) fn entity_changed(&mut self, index: u32) {
        self.kits.remove(&index);
        if let Some(holder) = self.holders.remove(&index) {
            self.kits.remove(&holder);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.kits.clear();
        self.holders.clear();
    }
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
        artifact: Some(view.id),
        enchantment: None,
        own: Some(OwnNeutralView {
            cooldown: view.cooldown(),
            mana_cost: view.mana_cost(),
            range: view.range(),
            on: Some(key != Some("item_divine_regalia_broken")),
            crafted_tier: None,
        }),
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
    /// When a timed consumable without a valid purchase timestamp was first seen.
    timed_item_seen: FxHashMap<Handle, f32>,
    /// Per-item-entity refund-end and carrier-fall state, bounded by `MAX_ITEM_WINDOWS`.
    item_windows: FxHashMap<Handle, ItemWindowState>,
    /// Insertion-order eviction queue `(handle, expires_at)` mirroring keys in `item_windows`.
    item_window_order: VecDeque<(Handle, f32)>,
    /// Last observed alive state per hero seat, used to detect the exact fall transition.
    hero_was_alive: FxHashMap<SlotId, bool>,
    /// Whether the abilities of a hero were drafted rather than its own.
    pub(crate) drafted: bool,
    countdowns: FxHashMap<(Handle, Counted), Countdown>,
    /// Current-tick courier ability channels (unit entity index -> active channel).
    courier_channels: FxHashMap<u32, ChannelInProgress>,
    /// Current-tick controllable-unit item channels (unit entity index -> slot/item/elapsed).
    unit_item_channels: FxHashMap<u32, (ItemSlot, ItemId, u32)>,
    /// Current-tick boosted neutral artifact potency (entity index -> potency pct, only when != 100).
    artifact_potency: FxHashMap<u32, i32>,
    /// Current-tick fallen hero range metadata keyed by seat slot for `PlayerView::kit` parity.
    dead_heroes: FxHashMap<SlotId, DeadHeroRangeState>,
}

/// Range metadata recorded while reading a dead hero's kit so `PlayerView::kit` gets the same
/// cast-range reconciliations as living hero units.
#[derive(Clone, Copy, Debug)]
struct DeadHeroRangeState {
    entity_idx: u32,
    hero_id: HeroId,
    broken: bool,
    strength: i32,
    attack_range: i32,
    has_ebb_and_flow: bool,
}

/// Persistent per-item-entity refund-end and body-fall state.
#[derive(Clone, Copy, Debug)]
struct ItemWindowState {
    last_purchase_time: f32,
    refund_ended: bool,
    died_on_body: bool,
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

/// Maximum item entities tracked for refund-end and fall-window state before O(1) FIFO eviction.
const MAX_ITEM_WINDOWS: usize = 4_096;

/// Aegises remembered before the one taken first is forgotten: far more than Roshan ever leaves.
const MAX_AEGISES: usize = 256;

impl KitHistory {
    pub(crate) fn begin_tick(&mut self) {
        self.courier_channels.clear();
        self.unit_item_channels.clear();
        self.artifact_potency.clear();
        self.dead_heroes.clear();
    }

    pub(crate) fn reconcile_tick_view(
        &self,
        modifiers: &ModifierTracker,
        entities: &Entities,
        tables: &StringTables,
        dotaoss_tick: u32,
        now_secs: f32,
        view: &mut WorldView,
    ) {
        self.reconcile_unit_channels(dotaoss_tick, view);
        reconcile_visage_familiar_recall_cooldowns(view);
        for unit in &mut view.units {
            if unit.kind == UnitKind::Courier
                || (unit.abilities.is_empty() && unit.hidden_abilities().is_empty())
            {
                continue;
            }
            let ent = entities.get(unit.id.index());
            let potency = self
                .artifact_potency
                .get(&unit.id.index())
                .copied()
                .unwrap_or(100);
            reconcile_unit_abilities(
                unit,
                ent,
                potency,
                self.drafted,
                modifiers,
                tables,
                now_secs,
            );
        }
        if !self.dead_heroes.is_empty() {
            self.reconcile_dead_hero_kits(modifiers, entities, tables, now_secs, view);
        }
    }

    fn reconcile_dead_hero_kits(
        &self,
        modifiers: &ModifierTracker,
        entities: &Entities,
        tables: &StringTables,
        now_secs: f32,
        view: &mut WorldView,
    ) {
        for player in &mut view.players {
            let Some(meta) = self.dead_heroes.get(&player.slot).copied() else {
                continue;
            };
            let Some(kit) = player.own.as_mut().and_then(|own| own.kit.as_mut()) else {
                continue;
            };
            if kit.abilities.is_empty() {
                continue;
            }
            let ent = entities.get(meta.entity_idx);
            let potency = self
                .artifact_potency
                .get(&meta.entity_idx)
                .copied()
                .unwrap_or(100);
            let ebb_bonus = if !meta.broken && meta.has_ebb_and_flow {
                ebb_and_flow_cast_range_bonus(meta.strength)
            } else {
                0
            };
            let has_hivemind = kit
                .neutral
                .is_some_and(|n| n.artifact == Some(dotaoss_core::HELM_OF_THE_HIVEMIND));
            let hivemind_bonus = if has_hivemind {
                hivemind_cast_range_bonus(ent, potency, modifiers, tables, now_secs)
            } else {
                0
            };
            let edf_bonus = if (meta.hero_id == HeroId::DRAGON_KNIGHT
                || kit
                    .abilities
                    .iter()
                    .any(|a| a.id == AbilityId::ELDER_DRAGON_FORM))
                && ent.is_some_and(|e| {
                    modifiers.for_entity(e.index(), e.handle().raw()).any(|m| {
                        m.holds(now_secs)
                            && modifiers.modifier_name(m, tables)
                                == Some("modifier_dragon_knight_dragon_form")
                    })
                }) {
                dotaoss_core::heroes::dragon_knight::data::DRAGON_KNIGHT_ELDER_DRAGON_FORM_V
                    .bonus_ability_cast_range
                    .first()
                    .int()
            } else {
                0
            };
            let range_adj = UnitCastRangeAdjustments {
                flat_bonus: ebb_bonus + hivemind_bonus + edf_bonus,
                enfeeble_cut_pct: 0,
                warp_cut_pct: 0,
            };
            apply_ability_range_adjustments(
                &mut kit.abilities,
                meta.attack_range,
                self.drafted,
                range_adj,
            );
        }
    }

    fn reconcile_unit_channels(&self, dotaoss_tick: u32, view: &mut WorldView) {
        if self.courier_channels.is_empty() && self.unit_item_channels.is_empty() {
            return;
        }
        for unit in &mut view.units {
            if unit.kind == UnitKind::Courier
                && let Some(&ch) = self.courier_channels.get(&unit.id.index())
            {
                let began = Tick::new(dotaoss_tick.saturating_sub(ch.elapsed.count()));
                unit.action = Some(UnitActionView {
                    began,
                    phase: ActionPhase::Channel,
                    phase_zero: Beat::at(began),
                    inflictor: Some(Inflictor::Ability(ch.ability)),
                });
                unit.statuses.bits |= StatusFlags::CHANNELLING;
            } else if let Some(&(slot, item_id, elapsed)) =
                self.unit_item_channels.get(&unit.id.index())
            {
                if let Some(own) = unit.own.as_mut() {
                    own.active_item = Some(slot);
                }
                if unit.action.is_none() {
                    let began = Tick::new(dotaoss_tick.saturating_sub(elapsed));
                    unit.action = Some(UnitActionView {
                        began,
                        phase: ActionPhase::Channel,
                        phase_zero: Beat::at(began),
                        inflictor: Some(Inflictor::Item(item_id)),
                    });
                }
                unit.statuses.bits |= StatusFlags::CHANNELLING;
            }
        }
    }

    /// Records a real hero's alive state and returns `true` on the exact snapshot of a real fall
    /// (alive to dead without reincarnation).
    fn observe_hero_fall(&mut self, slot: SlotId, is_alive: bool, reincarnating: bool) -> bool {
        let was_alive = self.hero_was_alive.insert(slot, is_alive).unwrap_or(false);
        was_alive && !is_alive && !reincarnating
    }

    /// Tracks an item entity's refund-end signal and body-fall state in O(1) amortized time
    /// and bounded memory (`<= MAX_ITEM_WINDOWS`).
    ///
    /// Source 2 signals that an item's refund has ended (activation, passive proc, spent charge,
    /// or carrier death) by pushing `m_flPurchaseTime` backward to 10 seconds ago (or 40 seconds
    /// ago during pregame). Latching that backward jump handles both the pregame grace period and
    /// the exact transition snapshot without misclassifying inherited cooldowns or items moved
    /// from stash while dead.
    #[allow(
        clippy::float_arithmetic,
        reason = "comparing Source 2 purchase timestamps and computing window expiry in seconds"
    )]
    fn observe_item_window(
        &mut self,
        handle: Handle,
        purchase_time: Option<f32>,
        now_secs: f32,
        fell_on_body_now: bool,
    ) -> (bool, bool) {
        let seconds = |ticks: u32| ticks as f32 / rules::TICKS_PER_SECOND as f32;
        let refund_secs = seconds(rules::SELL_REFUND_TICKS);
        let pregame_span = seconds(rules::PREGAME_SELL_REFUND_TICKS + rules::SELL_REFUND_TICKS);
        let bought = purchase_time.unwrap_or(0.0);

        if let Some(state) = self.item_windows.get_mut(&handle) {
            if state.last_purchase_time > 0.0
                && (bought <= 0.0
                    || (bought < state.last_purchase_time - 0.02
                        && now_secs - bought >= refund_secs - 0.1))
            {
                state.refund_ended = true;
            }
            if bought > 0.0 {
                state.last_purchase_time = bought;
            }
            if fell_on_body_now {
                state.died_on_body = true;
            }
            return (state.refund_ended, state.died_on_body);
        }

        let could_refund = bought > 0.0 && refunds_in_full(bought, now_secs, self.pregame_since);
        if !could_refund && !fell_on_body_now {
            return (false, false);
        }

        while self
            .item_window_order
            .front()
            .is_some_and(|&(_, expires_at)| expires_at <= now_secs)
        {
            if let Some((evicted, _)) = self.item_window_order.pop_front() {
                self.item_windows.remove(&evicted);
            }
        }
        while self.item_windows.len() >= MAX_ITEM_WINDOWS {
            if let Some((evicted, _)) = self.item_window_order.pop_front() {
                self.item_windows.remove(&evicted);
            } else {
                break;
            }
        }

        let expires_at = (self.pregame_since + pregame_span).max(now_secs + refund_secs) + 1.0;
        let state = ItemWindowState {
            last_purchase_time: bought,
            refund_ended: false,
            died_on_body: fell_on_body_now,
        };
        self.item_windows.insert(handle, state);
        self.item_window_order.push_back((handle, expires_at));
        (state.refund_ended, state.died_on_body)
    }

    fn record_first_seen(map: &mut FxHashMap<Handle, f32>, item: Handle, now_secs: f32) -> f32 {
        if map.len() >= MAX_AEGISES && !map.contains_key(&item) {
            let first = map.iter().min_by(|one, other| {
                let by_time = one.1.total_cmp(other.1);
                by_time.then_with(|| one.0.raw().cmp(&other.0.raw()))
            });
            if let Some(first) = first.map(|(&taken, _)| taken) {
                map.remove(&first);
            }
        }
        *map.entry(item).or_insert(now_secs)
    }

    fn aegis_taken_at(&mut self, aegis: Handle, now_secs: f32) -> f32 {
        Self::record_first_seen(&mut self.aegis_taken, aegis, now_secs)
    }

    fn timed_item_seen_at(&mut self, item: Handle, now_secs: f32) -> f32 {
        Self::record_first_seen(&mut self.timed_item_seen, item, now_secs)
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
            ends: now.saturating_add(told),
        };
        let held = self.countdowns.entry(key).or_insert(first);
        if held.told != told {
            let latest = held.ends.saturating_add(COUNTDOWN_LAG);
            let goes_on = (held.ends..=latest).contains(&first.ends);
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
    fell_on_body_now: bool,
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

    let has_charges = def.tracks_charges()
        || def.max_charges > 0
        || def.stack_limit > 0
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

    let (rune, rune_left) = if id == ItemId::BOTTLE {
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
            (
                Some(kind),
                Some(Ticks::new(bottle_rune_ticks_left(stored_at, now_secs))),
            )
        } else {
            history.runes_bottled.remove(&item_entity.index());
            (None, None)
        }
    } else {
        (None, None)
    };

    let owner = read_player_id(item_entity, item_paths.player_owner.as_ref())
        .and_then(player_id_to_slot)
        .unwrap_or(default_owner);
    let selling = read_bool(item_entity, item_paths.mark_for_sell.as_ref()).unwrap_or(false);
    let locked = read_bool(item_entity, item_paths.combine_locked.as_ref()).unwrap_or(false);

    let purchase_time = read_f32(item_entity, item_paths.purchase_time.as_ref());
    let (refund_ended, died_on_body) = history.observe_item_window(
        item_entity.handle(),
        purchase_time,
        now_secs,
        fell_on_body_now,
    );

    let disassembly = compute_disassembly(item_entity, item_paths, def, now_secs, died_on_body);
    let expires_in = if id == ItemId::AEGIS {
        let taken = history.aegis_taken_at(item_entity.handle(), now_secs);
        aegis_expires_in(taken, now_secs).map(Ticks::new)
    } else if def.lifetime > 0 {
        let started = purchase_time
            .filter(|&t| t > 0.0)
            .unwrap_or_else(|| history.timed_item_seen_at(item_entity.handle(), now_secs));
        #[allow(
            clippy::float_arithmetic,
            reason = "computing timed consumable deadline from Source 2 timestamp and core lifetime ticks"
        )]
        let deadline = started + def.lifetime as f32 / rules::TICKS_PER_SECOND as f32;
        let left = deadline_to_ticks_left(deadline, now_secs).min(def.lifetime);
        (left > 0).then_some(Ticks::new(left))
    } else {
        None
    };

    let sell_price = compute_item_sell_price(
        item_entity,
        item_paths,
        def,
        dispenser,
        rune.is_some(),
        raw_charges,
        refund_ended,
        now_secs,
        history.pregame_since,
    );

    Some(ItemView {
        id,
        charges,
        mode,
        on: None,
        aim: def.aim,
        owner,
        dispenser,
        rune,
        expires_in,
        level,
        own: Some(OwnItemView {
            cooldown: (cooldown_left > 0).then_some(CooldownView {
                left: Ticks::new(cooldown_left),
                total: Ticks::new(cooldown_left),
            }),
            recharge_left: Ticks::ZERO,
            mute_left: Ticks::new(mute_left),
            mana_cost,
            range: Some(def.cast_range),
            selling,
            locked,
            disassembly,
            sell_price,
            rune_left,
        }),
    })
}

/// Whether an item bought at `bought` still sells for its full price. One bought as the pregame
/// opens counts as bought when its free sales end: real matches refund a Tango bought in the
/// first 20 seconds at the 37th, and only half a Branch bought in the 32nd at the 42nd.
///
/// When Source 2 ends a refund during pregame, it pushes `m_flPurchaseTime` back by the full
/// 40-second pregame window, so any timestamp at or past that span no longer gets pregame grace.
#[allow(
    clippy::float_arithmetic,
    reason = "comparing Source 2 item purchase timestamp against current game time for refund grace"
)]
fn refunds_in_full(bought: f32, now_secs: f32, pregame_since: f32) -> bool {
    let seconds = |ticks: u32| ticks as f32 / rules::TICKS_PER_SECOND as f32;
    let free_until = pregame_since + seconds(rules::PREGAME_SELL_REFUND_TICKS);
    let refund_secs = seconds(rules::SELL_REFUND_TICKS);
    let pregame_span = seconds(rules::PREGAME_SELL_REFUND_TICKS + rules::SELL_REFUND_TICKS);
    bought > 0.0
        && now_secs >= bought
        && now_secs - bought < pregame_span - 0.01
        && now_secs - bought.max(free_until) <= refund_secs
}

fn item_base_sell_cost(
    item_entity: &Entity,
    item_paths: &ItemPaths,
    def: &dotaoss_core::ItemDef,
    dispenser: Option<DispenserView>,
    raw_charges: i32,
) -> i32 {
    let purchased_price = read_i32(item_entity, item_paths.purchased_price.as_ref())
        .unwrap_or(0)
        .max(0);
    if let Some(disp) = dispenser {
        let sentry_cost = dotaoss_core::item_def(ItemId::SENTRY_WARD).map_or(50, |d| d.cost);
        i32::from(disp.sentries).saturating_mul(sentry_cost)
    } else if raw_charges > 0
        && (def.stack_limit > 0 || (def.charges > 1 && def.max_charges == 0 && !def.kept_empty))
    {
        let initial_charges = read_i32(item_entity, item_paths.initial_charges.as_ref())
            .filter(|&c| c > 0)
            .unwrap_or_else(|| i32::from(def.charges).max(1));
        let price = if purchased_price > 0 && raw_charges <= initial_charges {
            purchased_price
        } else {
            def.cost
        };
        price.saturating_mul(raw_charges) / initial_charges.max(1)
    } else if purchased_price > 0 {
        purchased_price
    } else {
        def.cost
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_item_sell_price(
    item_entity: &Entity,
    item_paths: &ItemPaths,
    def: &dotaoss_core::ItemDef,
    dispenser: Option<DispenserView>,
    has_rune: bool,
    raw_charges: i32,
    refund_ended: bool,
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
    // The server buys no stack that holds a free charge, whatever the others cost.
    if read_i32(item_entity, item_paths.valueless_charges.as_ref()).is_some_and(|free| free > 0) {
        return None;
    }
    let fresh = !refund_ended
        && read_f32(item_entity, item_paths.purchase_time.as_ref())
            .is_some_and(|bought| refunds_in_full(bought, now_secs, pregame_since));
    if !dotaoss_core::sellable_now(def.limits, fresh) {
        return None;
    }
    let cost = item_base_sell_cost(item_entity, item_paths, def, dispenser, raw_charges);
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
    died_on_body: bool,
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
    let window_left = if died_on_body {
        0
    } else {
        read_f32(item_entity, item_paths.assembled_time.as_ref())
            .map_or(0, |assembled| disassembly_window_left(assembled, now_secs))
    };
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
            | "templar_assassin_meditation_end"
            | "antimage_counterspell_ally"
    ) || key.starts_with("seasonal_")
        || key.starts_with("plus_")
}

/// Returns whether an ability slot cannot be raised by spending a regular hero skill point
/// (matching `dotaoss_server`'s `AbilityBook::can_raise` + `is_non_learnable_extra_ability`).
fn is_non_learnable_sub_or_extra(id: AbilityId) -> bool {
    dotaoss_core::is_hero_innate(id)
        || dotaoss_core::NeutralAbility::of(id).is_some()
        || (dotaoss_core::is_linked_sub_ability(id)
            && !matches!(
                id,
                AbilityId::RAZE_MID | AbilityId::RAZE_FAR | AbilityId::TINY_TOSS_TREE
            ))
        || matches!(
            id,
            AbilityId::ATTRIBUTE_SHIFT_STR
                | AbilityId::SIDE_GUNNER
                | AbilityId::SPIT_CREEP
                | AbilityId::UNBURROW
                | AbilityId::LAUNCH_SNOWBALL
                | AbilityId::UNTRANSFORM
                | AbilityId::TRANSFIGURATION
                | AbilityId::REEL_IN_AD
                | AbilityId::WHIRLING_AXES_MELEE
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
    match id {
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
        AbilityId::JETPACK_TOGGLE => Some(AbilityId::JETPACK),
        AbilityId::SPIT_CREEP => Some(AbilityId::GOBBLE_UP),
        AbilityId::TIME_WALK_REVERSE => Some(AbilityId::TIME_WALK),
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
            let mut off_bar = *ability;
            off_bar.set_learnable(Some(false));
            hidden.push(off_bar);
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
    compute_ability_learnable_with_invoke(
        ab_id,
        level,
        max_level,
        hero_level,
        ability_points,
        can_learn_directly,
        false,
    )
}

/// Computes `AbilityView::learnable`, accounting for Invoker's bonus ability points at hero levels
/// 6, 12, and 18 when the hero holds `AbilityId::INVOKE`.
pub(crate) fn compute_ability_learnable_with_invoke(
    ab_id: AbilityId,
    level: u8,
    max_level: u8,
    hero_level: u8,
    ability_points: i32,
    can_learn_directly: bool,
    has_invoke: bool,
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
    let floor_level =
        if has_invoke && matches!(ab_id, AbilityId::QUAS | AbilityId::WEX | AbilityId::EXORT) {
            let bonus = dotaoss_core::INVOKE_BONUS_ABILITY_POINT_LEVELS
                .iter()
                .filter(|&&at| hero_level >= at)
                .count() as u8;
            hero_level.saturating_add(bonus)
        } else {
            hero_level
        };
    // Eldwurm's Edda grants +1 free rank and raises `max_level` to `def.max_level + 1`, so the
    // hero level floor evaluates against skill points spent (`level - edda_bonus`), matching
    // `dotaoss_server::AbilityBook::can_raise_with_points`.
    let edda_bonus = max_level.saturating_sub(def.max_level);
    !def.hidden
        && def.granted_at.is_none()
        && !def.granted_by_shard
        && !def.granted_by_scepter
        && floor_level >= dotaoss_core::level_floor(def, level.saturating_sub(edda_bonus))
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

/// Whether a hero that holds these abilities has an Attribute Bonus, as the server's
/// `AbilityBook::can_learn_attribute_bonus` tells it: one with Invoke has none.
fn has_attribute_bonus(held: &[AbilityView]) -> bool {
    held.iter().all(|ability| ability.id != AbilityId::INVOKE)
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
    is_alive: bool,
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
    let mut active_channel: Option<ChannelInProgress> = None;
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
        let ad_contextual_sub = history.drafted
            && matches!(
                ab_id,
                AbilityId::SPIT_CREEP | AbilityId::TIME_WALK_REVERSE | AbilityId::JETPACK_TOGGLE
            );
        let shown_on_bar = if history.drafted {
            !ad_contextual_sub && ability_bar::may_have_button_when_drafted(as_dota_holds, hero_id)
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
        let sub_parent = hidden_sub_ability_parent(ab_id).filter(|_| {
            !shown_on_bar
                && (borrowed || ad_contextual_sub || ability_bar::takes_anothers_button(ab_id))
        });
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
        let learn_max_level = if edda_boosted {
            base_max.saturating_add(1)
        } else if let Some(ov) = max_level_override {
            ov.max(base_max)
        } else {
            base_max
        };
        // Source 2 already includes Scepter's +1 bonus level in `m_iLevel` (e.g. Primal Split and
        // Elder Dragon Form), so keep `level` as reported, raise only `max_level`, and evaluate
        // learnability against `paid_level = level - scepter_levels`.
        let scepter_levels = scepter_ability_bonus_levels(ab_id, mod_flags.scepter_active);
        let paid_level = level.saturating_sub(scepter_levels);
        let max_level = learn_max_level
            .max(base_max.saturating_add(scepter_levels))
            .max(level);
        let cooldown = ab_paths.cooldown.as_ref();
        let cooldown_left = history.ticks_left(ab_ent, Counted::Cooldown, cooldown, now_secs);
        let raw_mana_cost = read_i32(ab_ent, ab_paths.mana_cost.as_ref()).unwrap_or_else(|| {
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
        let mana_cost = upgrade_activation_mana_cost(ab_id, level, upgrades, raw_mana_cost);
        let autocast_on = read_bool(ab_ent, ab_paths.autocast_state.as_ref()).unwrap_or(false);
        let altcast_on = read_bool(ab_ent, ab_paths.altcast_state.as_ref()).unwrap_or(false);
        ability_autocast.insert(ab_id, autocast_on || altcast_on);
        let on = read_bool(ab_ent, ab_paths.toggle_state.as_ref()).unwrap_or(false)
            || autocast_on
            || altcast_on
            || runs_by_its_modifier(ab_id, mod_flags);
        let s2_activated = read_bool(ab_ent, ab_paths.activated.as_ref()).unwrap_or(true);
        let enabled = level > 0
            && !passive
            && (!mod_flags.is_illusion || mod_flags.is_vengeance_illusion)
            && s2_activated
            && ability_bar::is_offered(as_dota_holds);
        let charges = read_u32(ab_ent, ab_paths.charges.as_ref())
            .unwrap_or(0)
            .min(u32::from(u8::MAX)) as u8;
        let restore = ab_paths.charge_restore.as_ref();
        let charge_restore_left =
            history.ticks_left(ab_ent, Counted::ChargeRestore, restore, now_secs);
        let learnable = !is_stolen
            && !is_replicated
            && compute_ability_learnable(
                ab_id,
                paid_level,
                learn_max_level,
                hero_level,
                ability_points,
                can_learn_directly,
            );

        // Check active cast point and channel strictly within ClientSession bounds.
        if !off_the_bar {
            active_cast =
                active_cast.or_else(|| cast_in_progress(ab_ent, ab_paths, ab_id, now_secs));
        }
        active_channel =
            active_channel.or_else(|| channel_in_progress(ab_ent, ab_paths, ab_id, now_secs));

        let view = AbilityView {
            id: ab_id,
            level: Some(level),
            max_level,
            aim,
            passive,
            on,
            own: Some(OwnAbilityView {
                cooldown: (cooldown_left > 0).then_some(CooldownView {
                    left: Ticks::new(cooldown_left),
                    total: Ticks::new(cooldown_left),
                }),
                mana_cost,
                range: Some(range),
                learnable,
                enabled,
                charges,
                charge_restore: (charge_restore_left > 0).then_some(CooldownView {
                    left: Ticks::new(charge_restore_left),
                    total: Ticks::new(charge_restore_left),
                }),
            }),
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
    // Largo songs are opened by Amphibian Rhapsody rather than only Largo's native basic spells.
    let has_rhapsody = held.iter().any(|ab| ab.id == AbilityId::AMPHIBIAN_RHAPSODY);
    if !matches!(hero_id, HeroId::RUBICK | HeroId::MORPHLING) {
        for &(entity, hidden, view, parent) in &hidden_sub_entities {
            if has_rhapsody && is_largo_song(view.id) {
                continue;
            }
            if !hidden && held.iter().all(|ability| ability.id != parent) {
                raw_visible.push((entity, hidden, view));
            }
        }
    }
    // In Ability Draft, Whirling Axes (Ranged) paired with Whirling Axes (Melee) without
    // Berserker's Rage shares a single slot that swaps via alt-cast / auto-cast.
    if history.drafted
        && raw_visible
            .iter()
            .any(|(_, _, ab)| ab.id == AbilityId::WHIRLING_AXES_RANGED)
        && !raw_visible
            .iter()
            .any(|(_, _, ab)| ab.id == AbilityId::SWITCH_STANCE)
        && let Some(pos) = raw_visible
            .iter()
            .position(|(_, _, ab)| ab.id == AbilityId::WHIRLING_AXES_MELEE)
    {
        let (ent, hidden, view) = raw_visible.remove(pos);
        hidden_sub_entities.push((ent, hidden, view, AbilityId::WHIRLING_AXES_RANGED));
    }
    // In Ability Draft a hero can draft `WHIRLING_AXES_MELEE` standalone without
    // `WHIRLING_AXES_RANGED`; only suppress direct learnability when paired with Ranged.
    if !raw_visible
        .iter()
        .any(|(_, _, ab)| ab.id == AbilityId::WHIRLING_AXES_RANGED)
    {
        for (ent, _, ab) in &mut raw_visible {
            if ab.id == AbilityId::WHIRLING_AXES_MELEE
                && !stolen_entities.contains(ent)
                && !replicated_entities.contains(ent)
            {
                ab.set_learnable(Some(compute_ability_learnable(
                    AbilityId::WHIRLING_AXES_RANGED,
                    ab.level.unwrap_or(0),
                    ab.max_level,
                    hero_level,
                    ability_points,
                    can_learn_directly,
                )));
            }
        }
    }
    // Invoker's orbs use total ability points earned (including bonus points at 6/12/18) when
    // the hero holds `INVOKE`.
    if held.iter().any(|ab| ab.id == AbilityId::INVOKE) {
        for (ent, _, ab) in &mut raw_visible {
            if matches!(ab.id, AbilityId::QUAS | AbilityId::WEX | AbilityId::EXORT)
                && !stolen_entities.contains(ent)
                && !replicated_entities.contains(ent)
            {
                ab.set_learnable(Some(compute_ability_learnable_with_invoke(
                    ab.id,
                    ab.level.unwrap_or(0),
                    ab.max_level,
                    hero_level,
                    ability_points,
                    can_learn_directly,
                    true,
                )));
            }
        }
    }

    // Naga Siren's Ensnare reflects paired Reel In alt-cast / auto-cast state (`ensnare_reel_in_slot`).
    if ability_autocast
        .get(&AbilityId::REEL_IN_AD)
        .copied()
        .unwrap_or(false)
    {
        for (_, _, ab) in &mut raw_visible {
            if ab.id == AbilityId::ENSNARE {
                ab.on = true;
            }
        }
        for ab in &mut held {
            if ab.id == AbilityId::ENSNARE {
                ab.on = true;
            }
        }
    }

    // How a spell is aimed may hang on a talent or alt-cast toggle, for both bar and hidden abilities.
    let aimed_by = HeroUpgrades {
        scepter_blessing: mod_flags.scepter_active,
        ..mod_flags.upgrades
    };
    for (_, _, ability) in &mut raw_visible {
        update_ability_targeting(ability, hero_id, aimed_by, learned_talents);
    }
    for ability in &mut held {
        update_ability_targeting(ability, hero_id, aimed_by, learned_talents);
    }
    for (_, _, ability, _) in &mut hidden_sub_entities {
        update_ability_targeting(ability, hero_id, aimed_by, learned_talents);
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

    // Reincarnation (Aegis or Wraith King Reincarnation) is not a death; mark body items only
    // at the exact fall transition so items moved from stash or courier while dead keep their
    // disassembly window.
    let reincarnating = mod_flags.reincarnating
        || cache
            .hero_reincarnating(entities, hero_entity)
            .unwrap_or(false);
    let just_fell = can_learn_directly && history.observe_hero_fall(slot, is_alive, reincarnating);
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
        let fell_on_body_now = just_fell
            && (slot_idx < HERO_ITEM_SLOTS || slot_idx == rules::TOWN_PORTAL_SLOT)
            && !read_bool(item_ent, item_paths.purchased_while_dead.as_ref()).unwrap_or(false);
        let Some(mut view) = read_item_view_in(
            item_ent,
            item_paths,
            entities,
            entity_names,
            slot,
            now_secs,
            fell_on_body_now,
            player_id_to_slot,
            history,
        ) else {
            items_unmapped += 1;
            continue;
        };
        // Clockwerk's Armor Power innate allows consuming Chainmail on self (`Aim::Unit`).
        if view.id == ItemId::CHAINMAIL
            && slot_idx < HERO_ITEM_SLOTS
            && can_consume_chainmail_in_kit(
                hero_id,
                history.drafted,
                is_alive,
                can_learn_directly,
                mod_flags,
                &held,
            )
        {
            view.aim = Some(dotaoss_proto::Aim::Unit);
        }
        // Alchemist's Greevil's Greed innate allows gifting Aghanim's Scepter to allies (`Aim::Unit`).
        if view.id == dotaoss_core::SCEPTER_ITEM
            && slot_idx < HERO_ITEM_SLOTS
            && can_synth_scepter_in_kit(
                hero_id,
                history.drafted,
                is_alive,
                can_learn_directly,
                mod_flags,
                &held,
            )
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
                && let Some(elapsed) =
                    item_channel_in_progress(item_ent, item_paths, view.id, now_secs)
            {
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
            && view.sell_price().is_some()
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
                if !mod_flags.is_illusion && view.level > 1 {
                    history
                        .artifact_potency
                        .insert(hero_entity.index(), crate::derived_stats::curio_potency());
                }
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

    let potency = history
        .artifact_potency
        .get(&hero_entity.index())
        .copied()
        .unwrap_or(100);
    let cast_range_bonus = if is_alive {
        // Living heroes receive Dormant Curio potency and foreign-item cast-range reconciliation
        // relative to baseline `carried_stats` in Pass 3.
        carried_stats(
            &items,
            neutral,
            false,
            mod_flags.is_illusion,
            mod_flags.bauble_rank,
        )
        .0
        .cast_range_bonus
    } else {
        let carried = crate::derived_stats::carried_stats_for_holder(
            &items,
            neutral,
            false,
            mod_flags.is_illusion,
            mod_flags.bauble_rank,
            Some(slot),
            None,
            &[None; dotaoss_proto::MAX_SEATS],
            potency,
        )
        .0;
        if can_learn_directly {
            let state = dead_hero_range_state(
                hero_entity,
                hero_id,
                mod_flags.passives_disabled,
                &held,
                talent_keys,
                learned_talents,
                carried.melee_range,
                carried.ranged_range,
                entities,
                cache,
            );
            history.dead_heroes.insert(slot, state);
        }
        carried.cast_range_bonus
    };
    // The book of the live server has an entry for either the ability or its action.
    held.retain(|ability| {
        !ability_bar::relabels(ability.id) || abilities.iter().any(|it| it.id == ability.id)
    });
    let mut hidden_abilities = held_off_the_bar(&held, &abilities);
    project_cast_ranges(
        &mut abilities,
        &mut hidden_abilities,
        talent_keys,
        learned_talents,
        hero_level,
        mod_flags,
        cast_range_bonus,
        history.drafted,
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
        may_learn_attribute_bonus: Some(may_learn_attr && has_attribute_bonus(&held)),
    };

    HeroKitSnapshot {
        hidden_abilities,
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
        hero_level,
        can_learn_directly,
    }
}

/// An ability that the server gives a unit for good, whatever Dota's holds.
pub(crate) fn held_for_good(id: AbilityId, _visible: bool) -> AbilityView {
    let def = dotaoss_core::ability_def(id);
    AbilityView {
        id,
        level: Some(1),
        max_level: def.map_or(1, |def| def.max_level),
        aim: def.map_or(dotaoss_proto::Aim::Own, |def| def.aim),
        passive: false,
        on: false,
        own: Some(OwnAbilityView {
            cooldown: None,
            mana_cost: 0,
            range: Some(def.map_or(0, |def| def.range)),
            learnable: false,
            enabled: true,
            charges: 0,
            charge_restore: None,
        }),
    }
}

/// Every button of `dotaoss_core::COURIER_ABILITIES` in its slot, and the slot of each entity of
/// Dota's that is `read` as one or routed through one via `also` (such as legacy return-to-base
/// aliases mapped onto `COURIER_RETURN_STASH`).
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
            None => held_for_good(id, true),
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
        // Legacy base-return button maps onto the current return-stash button.
        "courier_return_to_base" => CourierButton::Through(AbilityId::COURIER_RETURN_STASH),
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
    let mut active_channel: Option<ChannelInProgress> = None;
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
        active_channel =
            active_channel.or_else(|| channel_in_progress(ab_ent, ab_paths, ab_id, now_secs));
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
                    id: ab_id,
                    level: Some(level),
                    max_level,
                    aim,
                    passive,
                    on,
                    own: Some(OwnAbilityView {
                        cooldown: (cooldown_left > 0).then_some(CooldownView {
                            left: Ticks::new(cooldown_left),
                            total: Ticks::new(cooldown_left),
                        }),
                        mana_cost,
                        range: Some(range),
                        learnable: false,
                        enabled: level > 0 && !passive && s2_activated,
                        charges: 0,
                        charge_restore: None,
                    }),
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
            false,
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
    if let Some(ch) = active_channel {
        history.courier_channels.insert(courier_entity.index(), ch);
    }

    UnitKitSnapshot {
        at_rest: false,
        hidden_abilities: dotaoss_core::COURIER_HIDDEN_ABILITIES
            .into_iter()
            .chain([AbilityId::TWIN_GATE_WARP])
            .map(|id| held_for_good(id, false))
            .collect(),
        abilities,
        items,
        town_portal: None,
        neutral: None,
        ability_entity_to_slot,
        item_entity_to_slot,
        active_cast: None,
        active_channel,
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
    ability_handles: &[Handle],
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
    let mut at_rest = !read_items;

    for &handle in ability_handles {
        if abilities.len() >= MAX_ABILITY_SLOTS {
            break;
        }
        let Some(ab_ent) = entities.by_handle(handle) else {
            continue;
        };
        let ab_paths = cache.ability_paths(entities, ab_ent.class_id());
        let Some(key) = resolve_ability_key_in(ab_ent, ab_paths, entity_names) else {
            continue;
        };
        if key.starts_with("special_bonus_")
            || key.starts_with(DRAFTED_GOLD_TALENT)
            || is_internal_or_cosmetic_ability(key)
        {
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
            id: ab_id,
            level: Some(level),
            max_level,
            aim,
            passive,
            on,
            own: Some(OwnAbilityView {
                cooldown: (cooldown_left > 0).then_some(CooldownView {
                    left: Ticks::new(cooldown_left),
                    total: Ticks::new(cooldown_left),
                }),
                mana_cost,
                range: Some(range),
                learnable: false,
                enabled: level > 0 && !passive && s2_activated,
                charges,
                charge_restore: (charge_restore_left > 0).then_some(CooldownView {
                    left: Ticks::new(charge_restore_left),
                    total: Ticks::new(charge_restore_left),
                }),
            }),
        };
        held.push(view);
        active_cast = active_cast.or_else(|| cast_in_progress(ab_ent, ab_paths, ab_id, now_secs));
        active_channel =
            active_channel.or_else(|| channel_in_progress(ab_ent, ab_paths, ab_id, now_secs));
        let channels_from = read_f32(ab_ent, ab_paths.channel_start.as_ref());
        at_rest &= cooldown_left == 0
            && charge_restore_left == 0
            && channels_from.is_none_or(|start| start <= now_secs);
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
            let is_usable_slot = slot < INVENTORY_SLOTS
                || slot == rules::TOWN_PORTAL_SLOT
                || slot == dotaoss_proto::NEUTRAL_SLOT;
            let Some(view) = read_item_view_in(
                entity,
                paths,
                entities,
                entity_names,
                default_owner,
                now_secs,
                false,
                player_id_to_slot,
                history,
            ) else {
                items_unmapped += 1;
                continue;
            };
            if is_usable_slot
                && dotaoss_core::valid_item_slot(slot)
                && !history
                    .unit_item_channels
                    .contains_key(&unit_entity.index())
                && let Some(elapsed) = item_channel_in_progress(entity, paths, view.id, now_secs)
                && let Some(item_slot) = u8::try_from(slot).ok().and_then(ItemSlot::new)
            {
                history
                    .unit_item_channels
                    .insert(unit_entity.index(), (item_slot, view.id, elapsed));
            }
            items_mapped += 1;
            if slot <= 16 {
                item_entity_to_slot.push((entity.index(), slot as u8, view.id));
            }
            match slot {
                0..HERO_ITEM_SLOTS => items[slot] = Some(view),
                15 => town_portal = Some(view),
                16 => {
                    if view.level > 1 {
                        history
                            .artifact_potency
                            .insert(unit_entity.index(), crate::derived_stats::curio_potency());
                    }
                    artifact = Some(neutral_artifact_in(view, entity, paths, entity_names));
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
    }
    let neutral = artifact.map(|artifact| NeutralEquipmentView {
        enchantment,
        ..artifact
    });

    let cast_range_bonus = carried_stats(&items, neutral, false, false, 0)
        .0
        .cast_range_bonus;
    let mut hidden_abilities = held_off_the_bar(&held, &abilities);
    project_cast_ranges(
        &mut abilities,
        &mut hidden_abilities,
        None,
        Talents::default(),
        1,
        UnitModifierFlags::default(),
        cast_range_bonus,
        history.drafted,
    );

    UnitKitSnapshot {
        hidden_abilities,
        abilities,
        items,
        town_portal,
        neutral,
        ability_entity_to_slot,
        item_entity_to_slot,
        at_rest: at_rest && active_cast.is_none() && active_channel.is_none(),
        active_cast,
        active_channel,
        items_mapped,
        items_unmapped,
        abilities_mapped,
        abilities_unmapped,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "projects both visible and hidden ability cast ranges with talent, upgrade, and mode context"
)]
fn project_cast_ranges(
    abilities: &mut [AbilityView],
    hidden_abilities: &mut [AbilityView],
    talent_keys: Option<&[&str; 8]>,
    talents: Talents,
    hero_level: u8,
    flags: UnitModifierFlags,
    item_bonus: i32,
    drafted: bool,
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
    let arcane_supremacy = (!flags.is_illusion && !flags.passives_disabled)
        .then(|| {
            abilities
                .iter()
                .chain(hidden_abilities.iter())
                .find(|ability| ability.id == AbilityId::ARCANE_SUPREMACY)
                .and_then(|ability| ability.level)
                .filter(|&level| level > 0)
                .map(|level| {
                    let cr =
                        &dotaoss_core::heroes::rubick::data::RUBICK_ARCANE_SUPREMACY_V.cast_range;
                    dotaoss_core::Dec::edda_at(cr.ranks(), usize::from(level - 1), |r| cr.at(r))
                        .trunc()
                })
        })
        .flatten()
        .unwrap_or(0);
    let bonus = item_bonus + talent_bonus + arcane_supremacy;
    let upgrades = HeroUpgrades {
        scepter_blessing: flags.scepter_active,
        ..flags.upgrades
    };
    for ability in abilities.iter_mut().chain(hidden_abilities.iter_mut()) {
        if drafted && ability.id == AbilityId::POOF {
            ability.set_range(Some(dotaoss_core::AD_POOF_RANGE));
            continue;
        }
        let Some(def) = dotaoss_core::ability_def(ability.id) else {
            continue;
        };
        let level = ability.level.unwrap_or(1).max(1);
        let rank = usize::from(level - 1);
        let base = base_ability_cast_range(ability.id, def, rank, hero_level, upgrades, &learned);
        let is_attack = dotaoss_core::ability_data(def.key)
            .is_some_and(|data| data.behavior.has(dotaoss_core::Behavior::ATTACK));
        let range = if is_attack {
            base
        } else {
            dotaoss_core::lengthened_reach(base, bonus)
        };
        ability.set_range(Some(range));
    }
}

fn eval_talented_range(
    value: &dotaoss_core::Lv,
    rank: usize,
    hero_level: u8,
    upgrades: HeroUpgrades,
    learned: &impl Fn(&str) -> bool,
) -> i32 {
    let at_rank = |r| {
        value.held_at_hero_level(r, hero_level, |grant| match grant {
            dotaoss_core::BonusRef::Talent { key, .. } => learned(key),
            dotaoss_core::BonusRef::Scepter => upgrades.scepter_blessing,
            dotaoss_core::BonusRef::Shard => upgrades.shard,
            _ => false,
        })
    };
    dotaoss_core::Dec::edda_at(value.ranks(), rank, at_rank).trunc()
}

fn base_ability_cast_range(
    id: AbilityId,
    def: &dotaoss_core::AbilityDef,
    rank: usize,
    hero_level: u8,
    upgrades: HeroUpgrades,
    learned: &impl Fn(&str) -> bool,
) -> i32 {
    use AbilityId as Ab;
    use dotaoss_core::heroes as h;
    if id == Ab::ENCHANT_TOTEM {
        return if upgrades.scepter_blessing {
            rules::ENCHANT_TOTEM_SCEPTER_DISTANCE
        } else {
            0
        };
    }
    if id == Ab::LIFE_BREAK {
        let bonus = eval_talented_range(
            &h::huskar::data::HUSKAR_LIFE_BREAK_V.cast_range_bonus,
            rank,
            hero_level,
            upgrades,
            learned,
        );
        return def.range + bonus;
    }
    if id == Ab::TREE_DANCE {
        return eval_talented_range(
            &h::monkey_king::data::MONKEY_KING_TREE_DANCE_V.ground_jump_distance,
            rank,
            hero_level,
            upgrades,
            learned,
        );
    }
    match def.cast_range {
        dotaoss_core::CastRange::Value(value) => {
            eval_talented_range(value, rank, hero_level, upgrades, learned)
        }
        dotaoss_core::CastRange::Levels(ranges) => ranges[rank.min(ranges.len() - 1)],
        dotaoss_core::CastRange::EddaLevels(ranges) => {
            dotaoss_core::ability_rank_value(ranges, rank)
        }
        dotaoss_core::CastRange::Base => {
            if let Some(wave) = wave_ability_cast_range(id, rank, hero_level, upgrades, learned) {
                return wave;
            }
            let base = dotaoss_core::ability_range_for(id, upgrades, false);
            if rank == 4
                && let Some(data) = dotaoss_core::ability_data(def.key)
            {
                let ranges = data.cast_range;
                let read_range = |r: usize| {
                    ranges
                        .get(r)
                        .or_else(|| ranges.last())
                        .copied()
                        .unwrap_or(0)
                };
                return base + dotaoss_core::ability_rank_value(ranges, rank) - read_range(3);
            }
            base
        }
    }
}

fn wave_ability_cast_range(
    id: AbilityId,
    rank: usize,
    hero_level: u8,
    upgrades: HeroUpgrades,
    learned: &impl Fn(&str) -> bool,
) -> Option<i32> {
    use AbilityId as Ab;
    use dotaoss_core::heroes as h;
    let (value, eval_rank) = match id {
        Ab::FIRE_REMNANT if upgrades.scepter_blessing => (
            &h::ember_spirit::data::EMBER_SPIRIT_FIRE_REMNANT_V.scepter_range,
            rank,
        ),
        Ab::ASTRAL_STEP => (
            &h::void_spirit::data::VOID_SPIRIT_ASTRAL_STEP_V.max_travel_distance,
            rank,
        ),
        Ab::SWASHBUCKLE => (
            &h::pangolier::data::PANGOLIER_SWASHBUCKLE_V.dash_range,
            rank,
        ),
        Ab::PRIMAL_ROAR => (
            &h::beastmaster::data::BEASTMASTER_PRIMAL_ROAR_V.ability_cast_range,
            rank,
        ),
        Ab::MUTUALLY_ASSURED_DESTRUCTION => (
            &h::techies::data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION_V.ability_cast_range,
            0,
        ),
        _ => return None,
    };
    Some(eval_talented_range(
        value, eval_rank, hero_level, upgrades, learned,
    ))
}

fn scepter_ability_bonus_levels(id: AbilityId, scepter_active: bool) -> u8 {
    if !scepter_active {
        return 0;
    }
    let raw = match id {
        AbilityId::ELDER_DRAGON_FORM => {
            dotaoss_core::heroes::dragon_knight::data::DRAGON_KNIGHT_ELDER_DRAGON_FORM_V
                .scepter_bonus_levels
                .first()
                .int()
        }
        AbilityId::PRIMAL_SPLIT => {
            dotaoss_core::heroes::brewmaster::data::BREWMASTER_PRIMAL_SPLIT_V
                .scepter_bonus_levels
                .first()
                .int()
        }
        _ => return 0,
    };
    u8::try_from(raw.max(0)).unwrap_or(0)
}

fn upgrade_activation_mana_cost(
    id: AbilityId,
    level: u8,
    upgrades: HeroUpgrades,
    current: i32,
) -> i32 {
    if current != 0 {
        return current;
    }
    let rank = usize::from(level.max(1) - 1);
    match id {
        AbilityId::GRAVEKEEPERS_CLOAK if upgrades.shard => 125,
        AbilityId::BRISTLEBACK if upgrades.scepter_blessing => {
            dotaoss_core::heroes::bristleback::data::BRISTLEBACK_BRISTLEBACK_V
                .activation_manacost
                .at(rank)
                .int()
        }
        AbilityId::DISPERSION if upgrades.shard => {
            dotaoss_core::heroes::spectre::data::SPECTRE_DISPERSION_V
                .activation_manacost
                .at(rank)
                .int()
        }
        _ => current,
    }
}

fn update_ability_targeting(
    ability: &mut AbilityView,
    hero_id: HeroId,
    aimed_by: HeroUpgrades,
    learned_talents: Talents,
) {
    if let Some(def) = dotaoss_core::ability_def(ability.id) {
        ability.aim = dotaoss_core::effective_targeting(def, aimed_by, ability.on, |key| {
            dotaoss_core::has_talent_key_of(hero_id, learned_talents, key)
        })
        .aim;
    }
    if ability.id == AbilityId::STONE_FORM_SELF_CAST && ability.on {
        ability.aim = dotaoss_proto::Aim::Point;
    }
}

fn reconcile_visage_familiar_recall_cooldowns(view: &mut WorldView) {
    let any_alt_cast = view.units.iter().any(|unit| {
        unit.kind == UnitKind::Hero
            && unit
                .abilities
                .iter()
                .chain(unit.hidden_abilities())
                .any(|ab| ab.id == AbilityId::SUMMON_FAMILIARS && ab.on)
    });
    if !any_alt_cast {
        return;
    }
    let mut min_recall: FxHashMap<SlotId, u32> = FxHashMap::default();
    for unit in &view.units {
        let Some(owner) = unit.owner.filter(|_| unit.hp > 0) else {
            continue;
        };
        let recall = unit
            .abilities
            .iter()
            .chain(unit.hidden_abilities())
            .find(|ab| ab.id == AbilityId::SUMMON_FAMILIARS_RECALL);
        if let Some(ab) = recall {
            let cd = ab.cooldown_left().count();
            min_recall
                .entry(owner)
                .and_modify(|best| *best = (*best).min(cd))
                .or_insert(cd);
        }
    }
    for unit in &mut view.units {
        if unit.kind != UnitKind::Hero {
            continue;
        }
        let Some(owner) = unit.owner else {
            continue;
        };
        let recall_cd = min_recall.get(&owner).copied().unwrap_or(0);
        let hidden = unit.own.as_mut().map(|o| &mut o.hidden_abilities);
        for ab in unit
            .abilities
            .iter_mut()
            .chain(hidden.into_iter().flatten())
        {
            if ab.id == AbilityId::SUMMON_FAMILIARS && ab.on {
                ab.set_cooldown_left(Ticks::new(recall_cd));
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "computes fallen hero strength and attack range from entity fields, carried items, and talents"
)]
fn dead_hero_range_state(
    hero_entity: &Entity,
    hero_id: HeroId,
    broken: bool,
    held: &[AbilityView],
    talent_keys: Option<&[&str; 8]>,
    learned_talents: Talents,
    carried_melee_range: i32,
    carried_ranged_range: i32,
    entities: &Entities,
    cache: &KitFieldCache,
) -> DeadHeroRangeState {
    let unit_def = dotaoss_core::hero_def(hero_id).map(|d| d.unit);
    let strength = cache
        .hero_strength_total(entities, hero_entity)
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map_or_else(
            || unit_def.map_or(0, |u| u.attributes.strength.to_int()),
            |s| s as i32,
        );
    let agility = cache
        .hero_agility_total(entities, hero_entity)
        .filter(|a| a.is_finite() && *a >= 0.0)
        .map_or_else(
            || unit_def.map_or(0, |u| u.attributes.agility.to_int()),
            |a| a as i32,
        );
    let base_range = cache
        .hero_attack_range(entities, hero_entity)
        .filter(|&r| r > 0)
        .unwrap_or_else(|| unit_def.map_or(150, |u| u.attack_range));
    let ranged = unit_def.is_some_and(|u| u.projectile_speed.is_some());
    let carried_range = if ranged {
        carried_ranged_range
    } else {
        carried_melee_range
    };
    let tal_range: i32 = talent_keys
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|&(idx, _)| {
            u8::try_from(idx)
                .ok()
                .and_then(TalentSlot::new)
                .is_some_and(|slot| learned_talents.has(slot))
        })
        .filter_map(|(_, key)| match dotaoss_core::stat_talent(key) {
            Some(StatTalent::AttackRange(bonus)) => Some(bonus),
            _ => None,
        })
        .sum();
    let has_ebb_and_flow = held
        .iter()
        .any(|ab| ab.id == AbilityId::EBB_AND_FLOW && ab.level.unwrap_or(0) > 0);
    let ebb_agi_range = if !broken && ranged && has_ebb_and_flow {
        let per_agi = dotaoss_core::heroes::morphling::data::MORPHLING_EBB_AND_FLOW_V
            .attack_range_per_agi
            .first()
            .int();
        agility * per_agi / 100
    } else {
        0
    };
    DeadHeroRangeState {
        entity_idx: hero_entity.index(),
        hero_id,
        broken,
        strength,
        attack_range: base_range + carried_range + tal_range + ebb_agi_range,
        has_ebb_and_flow,
    }
}

fn dynamic_attack_range_for(id: AbilityId, level: u8, attack_range: i32) -> Option<i32> {
    use AbilityId as Ab;
    let rank = usize::from(level.max(1) - 1);
    match id {
        Ab::ARCANE_ORB | Ab::GEMINATE_ATTACK | Ab::FROST_ARROWS | Ab::GLAIVES_OF_WISDOM => {
            Some(attack_range)
        }
        Ab::SALTWATER_SHIV | Ab::TIDEBRINGER => {
            Some(attack_range + rules::SALTWATER_SHIV_MELEE_BUFFER)
        }
        Ab::HAMMER_OF_PURITY => {
            let bonus = dotaoss_core::heroes::omniknight::data::OMNIKNIGHT_HAMMER_OF_PURITY_V
                .attack_range_bonus
                .at(rank)
                .int();
            Some(attack_range + bonus)
        }
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct UnitCastRangeAdjustments {
    flat_bonus: i32,
    enfeeble_cut_pct: i32,
    warp_cut_pct: i32,
}

fn ebb_and_flow_cast_range_bonus(strength: i32) -> i32 {
    let per_str = dotaoss_core::heroes::morphling::data::MORPHLING_EBB_AND_FLOW_V
        .cast_range_per_str
        .first()
        .int();
    strength * per_str / 100
}

fn hivemind_cast_range_bonus(
    ent: Option<&Entity>,
    artifact_potency: i32,
    modifiers: &ModifierTracker,
    tables: &StringTables,
    now_secs: f32,
) -> i32 {
    let stacks: i32 = ent
        .map(|e| {
            modifiers
                .for_entity(e.index(), e.handle().raw())
                .filter(|m| {
                    m.holds(now_secs)
                        && modifiers.modifier_name(m, tables)
                            == Some("modifier_item_helm_of_the_hivemind")
                })
                .map(|m| m.stack_count.max(1))
                .sum()
        })
        .unwrap_or(0);
    if stacks == 0 {
        return 0;
    }
    let per_stack = dotaoss_core::item_def(dotaoss_core::HELM_OF_THE_HIVEMIND)
        .map_or(0, |d| d.value_int("bonus_cast_range"));
    let scaled_per_stack = per_stack.saturating_mul(artifact_potency) / 100;
    stacks.saturating_mul(scaled_per_stack)
}

fn unit_has_ebb_and_flow(
    unit: &UnitView,
    ent: Option<&Entity>,
    modifiers: &ModifierTracker,
    tables: &StringTables,
    now_secs: f32,
) -> bool {
    if unit.is_illusion {
        return false;
    }
    let has_ability = unit
        .abilities
        .iter()
        .chain(unit.hidden_abilities())
        .any(|ab| ab.id == AbilityId::EBB_AND_FLOW && ab.level.unwrap_or(0) > 0);
    if !has_ability && unit.hero != Some(HeroId::MORPHLING) {
        return false;
    }
    let broken = unit.statuses.bits & StatusFlags::BROKEN != 0
        || ent.is_some_and(|e| {
            modifiers
                .unit_flags(e.index(), e.handle().raw(), now_secs, tables)
                .passives_disabled
        });
    if broken {
        return false;
    }
    has_ability
        || ent.is_some_and(|e| {
            modifiers.for_entity(e.index(), e.handle().raw()).any(|m| {
                m.holds(now_secs)
                    && modifiers.modifier_name(m, tables) == Some("modifier_morphling_ebb_and_flow")
            })
        })
}

fn unit_cast_range_adjustments(
    unit: &UnitView,
    ent: Option<&Entity>,
    artifact_potency: i32,
    modifiers: &ModifierTracker,
    tables: &StringTables,
    now_secs: f32,
) -> UnitCastRangeAdjustments {
    let mut has_nyx_burrow = false;
    let mut has_edf = false;
    let mut has_enfeeble = false;
    let mut has_warp = false;
    let mut has_hivemind_effect = false;
    for effect in &unit.effects {
        match effect.id {
            EffectId::NYX_BURROW => has_nyx_burrow = true,
            EffectId::ELDER_DRAGON_FORM => has_edf = true,
            EffectId::BANE_ENFEEBLE => has_enfeeble = true,
            EffectId::TINKER_WARP_GRENADE => has_warp = true,
            id if id == EffectId::HELM_OF_THE_HIVEMIND => has_hivemind_effect = true,
            _ => {}
        }
    }
    let nyx_burrow_bonus = if has_nyx_burrow {
        dotaoss_core::heroes::nyx_assassin::data::NYX_ASSASSIN_BURROW_V
            .cast_range
            .first()
            .int()
    } else {
        0
    };
    let ebb_and_flow_bonus = if unit_has_ebb_and_flow(unit, ent, modifiers, tables, now_secs) {
        ebb_and_flow_cast_range_bonus(unit.attributes.strength.to_int())
    } else {
        0
    };
    let may_have_hivemind = !unit.is_illusion
        && (has_hivemind_effect
            || unit
                .neutral
                .is_some_and(|n| n.artifact == Some(dotaoss_core::HELM_OF_THE_HIVEMIND)));
    let hivemind_bonus = if may_have_hivemind {
        hivemind_cast_range_bonus(ent, artifact_potency, modifiers, tables, now_secs)
    } else {
        0
    };
    let edf_bonus = if has_edf {
        dotaoss_core::heroes::dragon_knight::data::DRAGON_KNIGHT_ELDER_DRAGON_FORM_V
            .bonus_ability_cast_range
            .first()
            .int()
    } else {
        0
    };
    let debuff_immune =
        unit.statuses.bits & (StatusFlags::MAGIC_IMMUNE | StatusFlags::DEBUFF_IMMUNE) != 0;
    let enfeeble_cut_pct = if has_enfeeble && !debuff_immune {
        dotaoss_core::heroes::bane::data::BANE_ENFEEBLE_V
            .cast_reduction
            .first()
            .int()
            .clamp(0, 95)
    } else {
        0
    };
    let warp_cut_pct = if has_warp && !debuff_immune {
        dotaoss_core::heroes::tinker::data::TINKER_WARP_GRENADE_V
            .range_reduction
            .first()
            .int()
            .clamp(0, 100)
    } else {
        0
    };
    UnitCastRangeAdjustments {
        flat_bonus: nyx_burrow_bonus + ebb_and_flow_bonus + hivemind_bonus + edf_bonus,
        enfeeble_cut_pct,
        warp_cut_pct,
    }
}

fn apply_ability_range_adjustments(
    abilities: &mut [AbilityView],
    attack_range: i32,
    drafted: bool,
    range_adj: UnitCastRangeAdjustments,
) {
    for ab in abilities {
        if drafted && ab.id == AbilityId::POOF {
            continue;
        }
        let is_attack = dotaoss_core::ability_def(ab.id)
            .and_then(|d| dotaoss_core::ability_data(d.key))
            .is_some_and(|data| data.behavior.has(dotaoss_core::Behavior::ATTACK));
        if let Some(dyn_range) =
            dynamic_attack_range_for(ab.id, ab.level.unwrap_or(1), attack_range)
        {
            ab.set_range(Some(dyn_range));
        } else if is_attack {
            if let Some(r) = ab.range() {
                ab.set_range(Some(r.max(attack_range)));
            }
        } else if let Some(mut range) = ab.range()
            && range > 0
            && (range_adj.flat_bonus != 0
                || range_adj.enfeeble_cut_pct > 0
                || range_adj.warp_cut_pct > 0)
        {
            range = range.saturating_add(range_adj.flat_bonus);
            if range_adj.enfeeble_cut_pct > 0 && range > 0 {
                range =
                    (i64::from(range) * i64::from(100 - range_adj.enfeeble_cut_pct) / 100) as i32;
            }
            if range_adj.warp_cut_pct > 0 && range > 0 {
                range = (i64::from(range) * i64::from(100 - range_adj.warp_cut_pct) / 100) as i32;
            }
            ab.set_range(Some(range));
        }
    }
}

fn reconcile_unit_abilities(
    unit: &mut UnitView,
    ent: Option<&Entity>,
    artifact_potency: i32,
    drafted: bool,
    modifiers: &ModifierTracker,
    tables: &StringTables,
    now_secs: f32,
) {
    let mut howling_mass = false;
    let mut ball_lightning = false;
    for effect in &unit.effects {
        if effect.id == EffectId::BEX_HOWLING_MASS {
            howling_mass = true;
        } else if effect.id == EffectId::BALL_LIGHTNING {
            ball_lightning = true;
        }
    }
    let range_adj =
        unit_cast_range_adjustments(unit, ent, artifact_potency, modifiers, tables, now_secs);
    let attack_range = unit.attack_range.to_int();
    let effects = &unit.effects;
    if howling_mass || ball_lightning || !effects.is_empty() {
        let hidden = unit.own.as_mut().map(|o| &mut o.hidden_abilities);
        for ab in unit
            .abilities
            .iter_mut()
            .chain(hidden.into_iter().flatten())
        {
            if howling_mass && ab.id == AbilityId::BEX_SHRIEK {
                ab.aim = dotaoss_proto::Aim::Own;
            }
            let recast_blocked = (ab.id == AbilityId::BALL_LIGHTNING && ball_lightning)
                || dotaoss_core::admission::recast_blocking_effect(ab.id)
                    .is_some_and(|ef| effects.iter().any(|e| e.id == ef));
            if recast_blocked {
                ab.set_enabled(Some(false));
            }
        }
    }
    apply_ability_range_adjustments(&mut unit.abilities, attack_range, drafted, range_adj);
    if let Some(own) = unit.own.as_mut() {
        apply_ability_range_adjustments(
            &mut own.hidden_abilities,
            attack_range,
            drafted,
            range_adj,
        );
    }
}

/// A cast in its windup, of an ability or, with none, of an item.
#[derive(Clone, Copy)]
pub(crate) struct CastInProgress {
    pub ability: Option<AbilityId>,
    #[cfg_attr(not(test), allow(dead_code, reason = "read by cast-timing unit tests"))]
    pub point_ms: u32,
    /// Ticks since it began, if the replay tells.
    pub elapsed: Option<u32>,
    /// The longest windup a view may tell of, in ticks.
    #[cfg_attr(not(test), allow(dead_code, reason = "read by cast-timing unit tests"))]
    pub longest: u32,
}

#[cfg(test)]
impl CastInProgress {
    pub fn goes_off_in(&self, speed: CastSpeed) -> Ticks {
        let point = ticks_ceil_ms(speed.hasten(self.point_ms));
        let left = self
            .elapsed
            .map_or(1, |elapsed| point.saturating_sub(elapsed));
        Ticks::new(left.clamp(1, self.longest.max(1)))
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
) -> Option<ChannelInProgress> {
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
    (longest > 0 && elapsed <= longest).then_some(ChannelInProgress {
        ability,
        elapsed: Ticks::new(elapsed),
    })
}

/// Upper bound on legal channel ticks for `id`, covering TP scroll Outpost/multi-TP extensions.
fn max_item_channel_ticks(id: ItemId) -> u32 {
    match id {
        ItemId::TOWN_PORTAL_SCROLL => {
            let base = dotaoss_core::item_channel_time(id)
                .map_or(0, |ms| ticks_ceil_ms(ms.0))
                .max(rules::TELEPORT_OUTPOST_TICKS);
            base.saturating_add(rules::TELEPORT_MULTI_FIRST_PENALTY_TICKS)
                .saturating_add(rules::TELEPORT_MULTI_EXTRA_PENALTY_TICKS.saturating_mul(3))
        }
        ItemId::TRAVEL_BOOTS | ItemId::TRAVEL_BOOTS_2 => dotaoss_core::item_def(id)
            .map_or(0, |d| d.value_ticks("tp_channel_time"))
            .max(dotaoss_core::item_channel_time(id).map_or(0, |ms| ticks_ceil_ms(ms.0)))
            .saturating_add(rules::TICKS_PER_SECOND),
        _ => dotaoss_core::item_channel_time(id).map_or(0, |ms| ticks_ceil_ms(ms.0)),
    }
}

/// An item channel that is still within the item's legal channel window.
fn item_channel_in_progress(
    entity: &Entity,
    paths: &ItemPaths,
    id: ItemId,
    now_secs: f32,
) -> Option<u32> {
    let start = read_f32(entity, paths.channel_start.as_ref())?;
    if start <= 0.0 || now_secs < start {
        return None;
    }
    #[allow(
        clippy::float_arithmetic,
        reason = "computing elapsed item channel ticks from Source 2 timestamps"
    )]
    let elapsed = secs_to_ticks(now_secs - start);
    let longest = max_item_channel_ticks(id);
    (longest > 0 && elapsed <= longest).then_some(elapsed)
}

/// Ticks since the cast of an ability or an item began.
fn cast_elapsed(entity: &Entity, start: Option<&FieldPath>, now_secs: f32) -> Option<u32> {
    read_f32(entity, start)
        .filter(|&start| start > 0.0)
        .map(|start| ticks_since(start, now_secs))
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
        return layout_kez_hud(&raw_visible, hidden_sub_entities);
    }
    if hero_id == HeroId::INVOKER
        && raw_visible
            .iter()
            .any(|(_, _, ab)| ab.id == AbilityId::INVOKE)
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
    let has_switch_stance = original_ids.contains(&AbilityId::SWITCH_STANCE);
    let has_rhapsody = original_ids.contains(&AbilityId::AMPHIBIAN_RHAPSODY);
    for &(sub_ent, sub_s2_hidden, sub_view, parent_id) in hidden_sub_entities {
        let song_slot = largo_song_slot(sub_view.id);
        let target_slot = original_ids
            .iter()
            .position(|&id| id == parent_id)
            .or_else(|| {
                song_slot.filter(|&slot| {
                    has_rhapsody
                        && slot < original_ids.len()
                        && original_ids[slot] != AbilityId::AMPHIBIAN_RHAPSODY
                })
            });
        if let Some(parent_slot) = target_slot {
            out_entity_to_slot.push((sub_ent, parent_slot as u8));
            let active_swap = if sub_view.id == AbilityId::WHIRLING_AXES_MELEE {
                let melee_mode = in_melee || (!has_switch_stance && out_abilities[parent_slot].on);
                melee_mode && sub_view.level.is_some_and(|level| level > 0)
            } else if song_slot.is_some() {
                rhapsody_active || (!sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0))
            } else if sub_view.id == AbilityId::PRIMAL_SPRING_EARLY {
                primal_spring_channeling
                    || (!sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0))
            } else {
                !sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0)
            };
            if active_swap {
                let parent_learnable = out_abilities[parent_slot].learnable();
                let mut swapped = AbilityView {
                    level: Some(sub_view.level.unwrap_or(0).max(1)),
                    ..sub_view
                };
                swapped.set_learnable(parent_learnable);
                out_abilities[parent_slot] = swapped;
            }
        }
    }
    (out_abilities, out_entity_to_slot)
}

fn is_largo_song(id: AbilityId) -> bool {
    largo_song_slot(id).is_some()
}

fn largo_song_slot(id: AbilityId) -> Option<usize> {
    match id {
        AbilityId::LARGO_SONG_FIGHT_SONG => Some(0),
        AbilityId::LARGO_SONG_DOUBLE_TIME => Some(1),
        AbilityId::LARGO_SONG_GOOD_VIBRATIONS => Some(2),
        _ => None,
    }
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
    let original_ids: [Option<AbilityId>; MAX_ABILITY_SLOTS] =
        bar.buttons.map(|button| button.map(|view| view.id));
    let has_rhapsody = original_ids.contains(&Some(AbilityId::AMPHIBIAN_RHAPSODY));
    for &(entity, hidden, view, parent_id) in hidden_sub_entities {
        if view.id == AbilityId::MORPH_REPLICATE {
            if hidden || view.level.unwrap_or(0) == 0 {
                bar.places.push((entity, MORPH_HUD));
                continue;
            }
            let learnable = bar.buttons[ultimate].and_then(|morph| morph.learnable());
            let mut swapped = view;
            swapped.set_learnable(learnable);
            bar.put(ultimate, (entity, hidden, swapped));
            continue;
        }
        let target_slot = original_ids
            .iter()
            .position(|&id| id == Some(parent_id))
            .or_else(|| {
                largo_song_slot(view.id).filter(|&slot| {
                    has_rhapsody
                        && original_ids[slot].is_some()
                        && original_ids[slot] != Some(AbilityId::AMPHIBIAN_RHAPSODY)
                })
            });
        if let Some(parent_slot) = target_slot {
            bar.places.push((entity, parent_slot as u8));
            if !hidden && view.level.is_some_and(|level| level > 0) {
                let learnable = bar.buttons[parent_slot].and_then(|p| p.learnable());
                let mut swapped = AbilityView {
                    level: Some(view.level.unwrap_or(0).max(1)),
                    ..view
                };
                swapped.set_learnable(learnable);
                bar.buttons[parent_slot] = Some(swapped);
            }
        }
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
    relabel_subs: &[(u32, bool, AbilityView, AbilityId)],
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
            || relabel_subs.iter().any(|&(_, hidden, view, parent)| {
                parent == spell && !hidden && view.level.is_some_and(|level| level > 0)
            })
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
    let original_ids: [Option<AbilityId>; 3] = [
        bar.buttons[0].map(|v| v.id),
        bar.buttons[1].map(|v| v.id),
        bar.buttons[2].map(|v| v.id),
    ];
    for &(sub_ent, sub_hidden, sub_view, parent_id) in relabel_subs {
        if let Some(parent_slot) = original_ids.iter().position(|&id| id == Some(parent_id)) {
            bar.places.push((sub_ent, parent_slot as u8));
            if !sub_hidden && sub_view.level.is_some_and(|level| level > 0) {
                let learnable = bar.buttons[parent_slot].and_then(|p| p.learnable());
                let mut swapped = AbilityView {
                    level: Some(sub_view.level.unwrap_or(0).max(1)),
                    ..sub_view
                };
                swapped.set_learnable(learnable);
                bar.buttons[parent_slot] = Some(swapped);
            }
        }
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
    let copied_spells: Vec<HeldView> = raw_visible.iter().copied().filter(is_copied).collect();
    let mut toggles: Vec<HeldView> = Vec::new();
    let mut companion_subs: Vec<HeldView> = Vec::new();
    let mut relabel_subs: Vec<(u32, bool, AbilityView, AbilityId)> = Vec::new();
    for &(entity, hidden, view, parent) in hidden_sub_entities {
        if view.id == AbilityId::MORPH_REPLICATE {
            toggles.push((entity, hidden, view));
        } else if is_action_of(view.id, &copied_spells) {
            companion_subs.push((entity, hidden, view));
        } else {
            relabel_subs.push((entity, hidden, view, parent));
        }
    }
    let copied: Vec<HeldView> = copied_spells.into_iter().chain(companion_subs).collect();
    let morphed_active = copied.iter().any(|(_, hidden, _)| !hidden)
        || relabel_subs.iter().any(|&(_, hidden, _, parent)| {
            copied.iter().any(|(_, _, s)| s.id == parent) && !hidden
        });
    if morphed_active {
        let mut bar = layout_morphed_hud(&copied, &relabel_subs, toggles.first().copied());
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

    // In Ability Draft, fill unoccupied basic slots `0..3` with non-stolen drafted basic spells.
    let mut drafted_basics: Vec<usize> = raw_visible
        .iter()
        .enumerate()
        .filter(|&(i, &(entity, _, view))| {
            !used[i]
                && !stolen_entities.contains(&entity)
                && expected_order.contains(&view.id)
                && !dotaoss_core::is_hero_innate(view.id)
                && !dotaoss_core::is_linked_sub_ability(view.id)
        })
        .map(|(i, _)| i)
        .collect();
    drafted_basics.sort_by_key(|&i| {
        expected_order
            .iter()
            .position(|&id| id == raw_visible[i].2.id)
            .unwrap_or(usize::MAX)
    });
    let mut basics = drafted_basics.into_iter();
    for (slot_idx, slot) in hud_slots.iter_mut().enumerate().take(3) {
        if slot.is_none()
            && let Some(pos) = basics.next()
        {
            used[pos] = true;
            let (ent, _, view) = raw_visible[pos];
            *slot = Some(view);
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
                let parent_learnable = abilities[parent_slot].learnable();
                let mut swapped = AbilityView {
                    level: Some(sub_view.level.unwrap_or(0).max(1)),
                    ..sub_view
                };
                swapped.set_learnable(parent_learnable);
                abilities[parent_slot] = swapped;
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
        id: AbilityId::EMPTY,
        level: Some(0),
        max_level: 0,
        aim: dotaoss_proto::Aim::Own,
        passive: true,
        on: false,
        own: Some(OwnAbilityView {
            cooldown: None,
            mana_cost: 0,
            range: Some(0),
            learnable: false,
            enabled: false,
            charges: 0,
            charge_restore: None,
        }),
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

    // Append any non-invoked active extras (slots 6..8, e.g. active innates or drafted spells),
    // retaining hidden parents whose contextual sub-ability is currently active.
    let has_active_sub = |parent: AbilityId| {
        hidden_sub_entities
            .iter()
            .any(|&(_, sub_hidden, sub_view, sub_parent)| {
                sub_parent == parent && !sub_hidden && sub_view.level.is_some_and(|l| l > 0)
            })
    };
    for (i, &(ent_idx, s2_hidden, view)) in raw_visible.iter().enumerate() {
        if used[i] || INVOKED_SPELLS.contains(&view.id) || (s2_hidden && !has_active_sub(view.id)) {
            continue;
        }
        if abilities.len() < MAX_ABILITY_SLOTS {
            let slot_idx = abilities.len() as u8;
            abilities.push(view);
            ability_entity_to_slot.push((ent_idx, slot_idx));
        }
    }

    let original_ids: Vec<AbilityId> = abilities.iter().map(|a| a.id).collect();
    for &(sub_ent, sub_s2_hidden, sub_view, parent_id) in hidden_sub_entities {
        if let Some(parent_slot) = original_ids.iter().position(|&id| id == parent_id) {
            ability_entity_to_slot.push((sub_ent, parent_slot as u8));
            if !sub_s2_hidden && sub_view.level.is_some_and(|level| level > 0) {
                let parent_learnable = abilities[parent_slot].learnable();
                let mut swapped = AbilityView {
                    level: Some(sub_view.level.unwrap_or(0).max(1)),
                    ..sub_view
                };
                swapped.set_learnable(parent_learnable);
                abilities[parent_slot] = swapped;
            }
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
    hidden_sub_entities: &[(u32, bool, AbilityView, AbilityId)],
) -> (Vec<AbilityView>, Vec<(u32, u8)>) {
    use dotaoss_core::heroes::kez::{DISCIPLINE_HUD, KATANA, SAI, SWITCH_HUD};

    let parry_cancel = raw_visible
        .iter()
        .copied()
        .find(|&(_, _, ab)| ab.id == AbilityId::SHODO_SAI_PARRY_CANCEL)
        .or_else(|| {
            hidden_sub_entities
                .iter()
                .find_map(|&(ent, hidden, view, _)| {
                    (view.id == AbilityId::SHODO_SAI_PARRY_CANCEL).then_some((ent, hidden, view))
                })
        });
    let sai_active = raw_visible.iter().any(|&(_, s2_hidden, ab)| {
        !s2_hidden && (SAI.contains(&ab.id) || ab.id == AbilityId::SHODO_SAI_PARRY_CANCEL)
    }) || parry_cancel.is_some_and(|(_, hidden, _)| !hidden);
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
    if let Some((ent_idx, s2_hidden, view)) = parry_cancel {
        let parry_slot = DISCIPLINE_HUD[2];
        if sai_active && (!s2_hidden || hud_slots[usize::from(parry_slot)].is_none()) {
            let parent_learnable = hud_slots[usize::from(parry_slot)].and_then(|p| p.learnable());
            let mut swapped = view;
            if let Some(learnable) = parent_learnable {
                swapped.set_learnable(Some(learnable));
            }
            hud_slots[usize::from(parry_slot)] = Some(swapped);
        }
        ability_entity_to_slot.push((ent_idx, parry_slot));
    }

    let abilities: Vec<AbilityView> = hud_slots
        .into_iter()
        .map(|s| s.unwrap_or_else(empty_ability_view))
        .collect();
    for &(sub_ent, _, sub_view, parent_id) in hidden_sub_entities {
        if sub_view.id == AbilityId::SHODO_SAI_PARRY_CANCEL
            && ability_entity_to_slot.iter().any(|&(e, _)| e == sub_ent)
        {
            continue;
        }
        if let Some(parent_slot) = abilities.iter().position(|a| {
            a.id == parent_id
                || dotaoss_core::learn_group(a.id) == dotaoss_core::learn_group(parent_id)
        }) {
            ability_entity_to_slot.push((sub_ent, parent_slot as u8));
        }
    }
    (abilities, ability_entity_to_slot)
}

/// Matches `World::can_consume_chainmail`: an alive non-illusion holder with a physical inventory
/// carrying `ARMOR_POWER` may consume Chainmail on self (`Aim::Unit`).
fn can_consume_chainmail_in_kit(
    hero_id: HeroId,
    drafted: bool,
    is_alive: bool,
    can_learn_directly: bool,
    mod_flags: UnitModifierFlags,
    held: &[AbilityView],
) -> bool {
    if !is_alive || !can_learn_directly || mod_flags.is_illusion || mod_flags.is_clone_modifier {
        return false;
    }
    match held.iter().find(|ab| ab.id == AbilityId::ARMOR_POWER) {
        Some(ab) => ab.level.unwrap_or(0) > 0,
        None => hero_id == HeroId::RATTLETRAP && !drafted,
    }
}

/// Matches `World::can_synth_scepter`: an alive holder with a physical inventory and unbroken
/// Greevil's Greed may target Aghanim's Scepter onto allied heroes (`Aim::Unit`).
fn can_synth_scepter_in_kit(
    hero_id: HeroId,
    drafted: bool,
    is_alive: bool,
    can_learn_directly: bool,
    mod_flags: UnitModifierFlags,
    held: &[AbilityView],
) -> bool {
    if !is_alive
        || !can_learn_directly
        || mod_flags.is_illusion
        || mod_flags.is_clone_modifier
        || (dotaoss_core::passive_policy::is_breakable(AbilityId::GOBLINS_GREED)
            && mod_flags.passives_disabled)
    {
        return false;
    }
    match held.iter().find(|ab| ab.id == AbilityId::GOBLINS_GREED) {
        Some(ab) => ab.level.unwrap_or(0) > 0,
        None => hero_id == HeroId::ALCHEMIST && !drafted,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
                .map(|ability| (ability.id, ability.learnable()))
                .collect::<Vec<_>>(),
            [(AbilityId::FALCON_RUSH, Some(false))]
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
    fn however_many_aegises_come_and_go_only_so_many_are_remembered() {
        let mut history = KitHistory::default();
        for serial in 0..MAX_AEGISES as u32 * 4 {
            let now = 1_000.0 + serial as f32;
            assert_eq!(history.aegis_taken_at(Handle::new(9, serial), now), now);
            assert!(history.aegis_taken.len() <= MAX_AEGISES);
        }
        // Of those the last is among them still.
        let last = Handle::new(9, MAX_AEGISES as u32 * 4 - 1);
        let taken = 1_000.0 + (MAX_AEGISES * 4 - 1) as f32;
        assert_eq!(history.aegis_taken_at(last, 9_000.0), taken);
    }

    #[test]
    fn empty_hero_and_kez_ability_slots_are_never_learnable() {
        assert_eq!(empty_ability_view().learnable(), Some(false));
        let (abilities, _) = layout_kez_hud(&[], &[]);
        assert!(!abilities.is_empty());
        assert!(
            abilities
                .iter()
                .all(|a| a.id == AbilityId::EMPTY && a.learnable() == Some(false))
        );
    }

    pub(crate) fn stub_ability(id: AbilityId) -> AbilityView {
        AbilityView {
            id,
            level: Some(1),
            max_level: 4,
            aim: dotaoss_proto::Aim::Own,
            passive: false,
            on: false,
            own: Some(OwnAbilityView {
                cooldown: None,
                mana_cost: 0,
                range: Some(0),
                learnable: false,
                enabled: false,
                charges: 0,
                charge_restore: None,
            }),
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
        let (hud_after, map_after) = layout_kez_hud(
            &raw_sai,
            &[(
                17,
                true,
                stub_ability(AbilityId::SHODO_SAI_PARRY_CANCEL),
                AbilityId::SHODO_SAI,
            )],
        );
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
        catchy.set_learnable(Some(true));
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
            hud[0].learnable(),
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
        use dotaoss_core::CourierAbilityRole as Role;
        for (key, role) in [
            ("courier_return_to_base", Role::ReturnStash),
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
        let mut burst = held_for_good(AbilityId::BURST, true);
        burst.level = Some(0);
        burst.set_enabled(Some(false));
        let deliver = held_for_good(AbilityId::DELIVER, true);
        let read = FxHashMap::from_iter([
            (AbilityId::BURST, (303, burst)),
            (AbilityId::DELIVER, (304, deliver)),
        ]);
        let (bar, slot_of_entity) = lay_out_courier_bar(read, vec![(308, AbilityId::DELIVER)]);
        assert_eq!(
            bar.iter().map(|button| button.id).collect::<Vec<_>>(),
            dotaoss_core::COURIER_ABILITIES
        );
        assert_eq!(bar[2].level, Some(1), "it can still be told to return");
        assert_eq!(bar[3], burst);
        assert_eq!(slot_of_entity, [(303, 3), (304, 4), (308, 4)]);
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
            cast.goes_off_in(speed).count()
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
    fn a_countdown_of_any_length_told_at_any_time_runs_down() {
        let mut history = KitHistory::default();
        let key = (Handle::new(7, 1), Counted::Cooldown);
        for now in [0, u32::MAX - 1, u32::MAX] {
            for told in [u32::MAX, u32::MAX - 1, 1] {
                assert!((1..=told).contains(&history.run_down(key, told, now)));
            }
        }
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
        assert!(
            !refunds_in_full(pregame + 15.0 - 40.0, pregame + 15.0, pregame),
            "pregame 40-second purchase-time pushback must immediately end full refund"
        );
    }

    #[test]
    fn item_window_tracking_stays_bounded_under_high_churn() {
        let mut history = KitHistory::default();
        for i in 1u32..=15_000 {
            let handle = Handle::new(i, 1);
            #[allow(
                clippy::float_arithmetic,
                reason = "synthesizing monotonically advancing timestamps within a short window"
            )]
            let now = 100.0 + (i as f32) * 0.0001;
            let (refund_ended, died) = history.observe_item_window(handle, Some(now), now, false);
            assert!(!refund_ended && !died);
            #[allow(
                clippy::float_arithmetic,
                reason = "simulating Source 2 10-second purchase-time pushback"
            )]
            let pushed_back = now - 10.0;
            let (refund_ended, died) =
                history.observe_item_window(handle, Some(pushed_back), now, true);
            assert!(refund_ended && died);
            assert!(
                history.item_windows.len() <= MAX_ITEM_WINDOWS,
                "item_windows exceeded cap: {}",
                history.item_windows.len()
            );
            assert_eq!(history.item_window_order.len(), history.item_windows.len());
        }

        // Advancing time past the window drains expired entries in O(1) amortized on the next insert.
        let fresh = Handle::new(20_000, 1);
        let (refund_ended, died) = history.observe_item_window(fresh, Some(200.0), 200.0, false);
        assert!(!refund_ended && !died);
        assert_eq!(history.item_windows.len(), 1);
        assert_eq!(history.item_window_order.len(), 1);
    }

    pub(crate) fn equipped_stat_item(id: ItemId) -> ItemView {
        ItemView {
            id,
            charges: None,
            mode: None,
            on: None,
            aim: None,
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            level: 1,
            own: Some(OwnItemView::default()),
        }
    }

    #[test]
    fn the_axes_of_both_stances_of_troll_warlord_share_a_button() {
        let expected = dotaoss_core::hero_def(HeroId::TROLL_WARLORD)
            .unwrap()
            .abilities;
        // Troll Warlord keeps both Whirling Axes buttons on the bar in either stance.
        assert_eq!(
            hidden_sub_ability_parent(AbilityId::WHIRLING_AXES_MELEE),
            None
        );
        for in_melee in [false, true] {
            let mut stance = stub_ability(AbilityId::SWITCH_STANCE);
            stance.on = in_melee;
            let raw = vec![
                (10, false, stance),
                (11, false, stub_ability(AbilityId::WHIRLING_AXES_RANGED)),
                (12, false, stub_ability(AbilityId::WHIRLING_AXES_MELEE)),
                (13, false, stub_ability(AbilityId::FERVOR)),
                (14, false, stub_ability(AbilityId::BERSERKERS_RAGE)),
                (15, false, stub_ability(AbilityId::BATTLE_TRANCE)),
            ];
            let (hud, map) =
                layout_hero_abilities(HeroId::TROLL_WARLORD, expected, raw, &[], false);
            let ids: Vec<AbilityId> = hud.iter().map(|a| a.id).collect();
            assert_eq!(
                ids,
                vec![
                    AbilityId::SWITCH_STANCE,
                    AbilityId::WHIRLING_AXES_RANGED,
                    AbilityId::WHIRLING_AXES_MELEE,
                    AbilityId::FERVOR,
                    AbilityId::BERSERKERS_RAGE,
                    AbilityId::BATTLE_TRANCE,
                ]
            );
            assert!(map.contains(&(11, 1)));
            assert!(map.contains(&(12, 2)));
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
            AbilityId::SOLAR_BIND,
            AbilityId::MOVE_SPIRIT,
            AbilityId::WISP_SPIRITS_IN,
            AbilityId::WISP_SPIRITS_OUT,
        ] {
            assert!(offered(beside, false), "{beside:?} has a button of its own");
            assert!(
                !offered(beside, true),
                "{beside:?} only while it is offered"
            );
        }
        for (within, parent) in [
            (AbilityId::NIGHTMARE_END, AbilityId::NIGHTMARE),
            (AbilityId::FREEZING_FIELD_STOP, AbilityId::FREEZING_FIELD),
            (AbilityId::NOTHL_PROJECTION_END, AbilityId::NOTHL_PROJECTION),
            (AbilityId::ICE_BLAST_RELEASE, AbilityId::ICE_BLAST),
            (AbilityId::KUNKKA_RETURN, AbilityId::X_MARKS_THE_SPOT),
            (AbilityId::ONSLAUGHT_RELEASE, AbilityId::ONSLAUGHT),
            (AbilityId::CONVERGE, AbilityId::CELESTIAL_HAMMER),
            (AbilityId::TELEKINESIS_LAND, AbilityId::TELEKINESIS),
            (AbilityId::TELEKINESIS_LAND_SELF, AbilityId::TELEKINESIS),
        ] {
            assert!(!offered(within, false), "{within:?} takes a button");
            assert_eq!(hidden_sub_ability_parent(within), Some(parent));
        }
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
            mode: None,
            on: None,
            aim: None,
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            level: 1,
            own: Some(OwnItemView::default()),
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
    fn lane_creep_passive_abilities_are_preserved_by_converter() {
        for (key, expected) in [
            ("creep_irresolute", AbilityId::CREEP_IRRESOLUTE),
            ("creep_siege", AbilityId::CREEP_SIEGE),
            (
                "flagbearer_creep_aura_effect",
                AbilityId::FLAGBEARER_CREEP_AURA_EFFECT,
            ),
            (
                "creep_piercing",
                dotaoss_core::NeutralAbility::Piercing.id(),
            ),
        ] {
            assert!(
                !is_internal_or_cosmetic_ability(key),
                "{key} must be kept in converted lane-creep ability books"
            );
            assert_eq!(
                catalogue().ability_by_key(key),
                Some(expected),
                "{key} must resolve to its registered AbilityId"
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
        assert!(ability_bar::takes_anothers_button(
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
    fn alchemist_scepter_aim_matches_can_synth_scepter_rules() {
        let normal = UnitModifierFlags::default();
        let greed = vec![stub_ability(AbilityId::GOBLINS_GREED)];
        let mut greed_lvl0 = stub_ability(AbilityId::GOBLINS_GREED);
        greed_lvl0.level = Some(0);

        // Alive Alchemist (explicit innate or non-drafted default) can synth Scepter.
        assert!(can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            false,
            true,
            true,
            normal,
            &greed,
        ));
        assert!(can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            false,
            true,
            true,
            normal,
            &[],
        ));

        // Ability Draft follows actual carried Greevil's Greed rather than hero identity alone.
        assert!(can_synth_scepter_in_kit(
            HeroId::LINA,
            true,
            true,
            true,
            normal,
            &greed,
        ));
        assert!(!can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            true,
            true,
            true,
            normal,
            &[],
        ));
        assert!(!can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            false,
            true,
            true,
            normal,
            &[greed_lvl0],
        ));

        // Non-Alchemist without Greevil's Greed cannot synth Scepter.
        assert!(!can_synth_scepter_in_kit(
            HeroId::LINA,
            false,
            true,
            true,
            normal,
            &[],
        ));

        // Dead, illusion, clone, and broken holders cannot synth Scepter.
        assert!(!can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            false,
            false,
            true,
            normal,
            &greed,
        ));
        assert!(!can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            false,
            true,
            false,
            normal,
            &greed,
        ));
        assert!(!can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            false,
            true,
            true,
            UnitModifierFlags {
                is_illusion: true,
                ..normal
            },
            &greed,
        ));
        assert!(!can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            false,
            true,
            true,
            UnitModifierFlags {
                is_clone_modifier: true,
                ..normal
            },
            &greed,
        ));
        assert!(!can_synth_scepter_in_kit(
            HeroId::ALCHEMIST,
            false,
            true,
            true,
            UnitModifierFlags {
                passives_disabled: true,
                ..normal
            },
            &greed,
        ));
    }
}
