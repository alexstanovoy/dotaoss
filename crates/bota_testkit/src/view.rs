//! Wire-truthful fluent view and causal event query wrappers (zero edits to `bota_proto`).

use std::ops::Deref;
use std::time::Duration;

use bota_core::{NeutralKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, AbilityView, BarrierKind, DamageKind, EffectId, EffectView, EntityId,
    EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, ItemView, LootView, PlayerView,
    RuneKind, RuneView, SlotId, StatusFlags, StockView, Talents, Team, UnitKind, UnitView, Vec2,
    WorldView,
};

use crate::actor::SeatHandle;
use crate::diag::format_duration;
use crate::server::TestServer;
use crate::{Checkpoint, EventSeq, IntoItem, IntoTalent, dist, ticks_to_duration};

const DEFAULT_TICK_RATE: u16 = rules::TICKS_PER_SECOND as u16;

/// One wire event recorded with its monotonic causal sequence number and simulation timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveredEvent {
    pub seq: EventSeq,
    pub time: Duration,
    pub kind: EventKind,
}

/// Borrowed fluent wrapper over any visible [`UnitView`].
///
/// Implements [`Deref<Target = UnitView>`] so all wire fields (`pos`, `hp`, `mana`, `armor`,
/// `attributes`, `effects`, `queue`, `cast`, `channel`, `neutral`, etc.) are accessed directly.
#[derive(Clone, Copy)]
pub struct UnitSnap<'a> {
    raw: &'a UnitView,
}

impl<'a> UnitSnap<'a> {
    pub(crate) const fn new(raw: &'a UnitView) -> Self {
        Self { raw }
    }

    #[must_use]
    pub const fn as_view(self) -> &'a UnitView {
        self.raw
    }

    #[must_use]
    pub const fn has_status(&self, flag_bit: u32) -> bool {
        self.raw.statuses.bits & flag_bit != 0
    }

    #[must_use]
    pub const fn is_stunned(&self) -> bool {
        self.has_status(StatusFlags::STUNNED)
    }

    #[must_use]
    pub const fn is_taunted(&self) -> bool {
        self.has_status(StatusFlags::TAUNTED)
    }

    #[must_use]
    pub const fn is_silenced(&self) -> bool {
        self.has_status(StatusFlags::SILENCED)
    }

    #[must_use]
    pub const fn is_rooted(&self) -> bool {
        self.has_status(StatusFlags::ROOTED)
    }

    #[must_use]
    pub const fn is_disarmed(&self) -> bool {
        self.has_status(StatusFlags::DISARMED)
    }

    #[must_use]
    pub const fn is_muted(&self) -> bool {
        self.has_status(StatusFlags::MUTED)
    }

    #[must_use]
    pub const fn is_hexed(&self) -> bool {
        self.has_status(StatusFlags::HEXED)
    }

    #[must_use]
    pub const fn is_broken(&self) -> bool {
        self.has_status(StatusFlags::BROKEN)
    }

    #[must_use]
    pub const fn is_invisible(&self) -> bool {
        self.has_status(StatusFlags::INVISIBLE)
    }

    #[must_use]
    pub const fn is_invulnerable(&self) -> bool {
        self.has_status(StatusFlags::INVULNERABLE)
    }

    #[must_use]
    pub const fn is_ethereal(&self) -> bool {
        self.has_status(StatusFlags::ETHEREAL)
    }

    #[must_use]
    pub const fn is_debuff_immune(&self) -> bool {
        self.has_status(StatusFlags::DEBUFF_IMMUNE)
    }

    #[must_use]
    pub const fn is_magic_immune(&self) -> bool {
        self.has_status(StatusFlags::MAGIC_IMMUNE)
    }

    #[must_use]
    pub const fn is_channeling(&self) -> bool {
        self.has_status(StatusFlags::CHANNELLING)
    }

    #[must_use]
    pub const fn is_casting(&self) -> bool {
        self.has_status(StatusFlags::CASTING)
    }

    #[must_use]
    pub const fn is_feared(&self) -> bool {
        self.has_status(StatusFlags::FEARED)
    }

    #[must_use]
    pub const fn is_leashed(&self) -> bool {
        self.has_status(StatusFlags::LEASHED)
    }

    #[must_use]
    pub const fn is_phased(&self) -> bool {
        self.has_status(StatusFlags::PHASED)
    }

    #[must_use]
    pub const fn is_out_of_game(&self) -> bool {
        self.has_status(StatusFlags::OUT_OF_GAME)
    }

    #[must_use]
    pub const fn is_untargetable(&self) -> bool {
        self.has_status(StatusFlags::UNTARGETABLE)
    }

    #[must_use]
    pub fn has_effect(&self, effect: EffectId) -> bool {
        self.raw.effects.iter().any(|e| e.id == effect)
    }

    #[must_use]
    pub fn effect(&self, effect: EffectId) -> Option<EffectView> {
        self.raw.effects.iter().find(|e| e.id == effect).copied()
    }

    #[must_use]
    pub fn effect_stacks(&self, effect: EffectId) -> Option<u32> {
        self.effect(effect).and_then(|e| e.stacks)
    }

    #[must_use]
    pub fn has_effect_from(&self, inflictor: Inflictor) -> bool {
        self.effect_from(inflictor).is_some()
    }

    #[must_use]
    pub fn effect_from(&self, inflictor: Inflictor) -> Option<EffectView> {
        self.raw
            .effects
            .iter()
            .find(|e| e.inflictor == Some(inflictor))
            .copied()
    }

    #[must_use]
    pub fn try_ability(&self, ability: AbilityId) -> Option<&'a AbilityView> {
        self.raw.abilities.iter().find(|row| row.id == ability)
    }

    #[track_caller]
    #[must_use]
    pub fn ability(&self, ability: AbilityId) -> &'a AbilityView {
        self.try_ability(ability)
            .unwrap_or_else(|| panic!("unit {:?} lacks ability {ability:?}", self.raw.id))
    }

    #[must_use]
    pub fn ability_level(&self, ability: AbilityId) -> Option<u8> {
        self.try_ability(ability).and_then(|ab| ab.level)
    }

    #[must_use]
    pub fn ability_ready(&self, ability: AbilityId) -> bool {
        self.try_ability(ability)
            .is_some_and(|ab| ab.cooldown_left == 0)
    }

    #[must_use]
    pub fn ability_bar(&self) -> Vec<AbilityId> {
        self.raw.abilities.iter().map(|row| row.id).collect()
    }

    /// Searches inventory, backpack, and the dedicated town portal slot for `item`.
    /// (Neutral artifacts live on `self.neutral` as `NeutralEquipmentView`; [`Self::has_item`]
    /// checks inventory, backpack, town portal, AND neutral slots.)
    #[must_use]
    pub fn try_item(&self, item: impl IntoItem) -> Option<&'a ItemView> {
        let id = item.resolve_item();
        self.raw
            .items
            .iter()
            .flatten()
            .find(|held| held.id == id)
            .or_else(|| self.raw.town_portal.as_ref().filter(|tp| tp.id == id))
    }

    /// Returns true if `item` is held in inventory, backpack, town portal, or neutral artifact slot.
    #[must_use]
    pub fn has_item(&self, item: impl IntoItem) -> bool {
        let id = item.resolve_item();
        self.try_item(id).is_some()
            || self
                .raw
                .neutral
                .is_some_and(|neutral| neutral.artifact == id)
    }

    #[must_use]
    pub fn item_ready(&self, item: impl IntoItem) -> bool {
        let id = item.resolve_item();
        if let Some(held) = self.try_item(id) {
            return held.cooldown_left == 0 && held.mute_left == 0;
        }
        self.raw
            .neutral
            .is_some_and(|n| n.artifact == id && n.cooldown_left == 0)
    }

    #[track_caller]
    #[must_use]
    pub fn item(&self, item: impl IntoItem) -> &'a ItemView {
        let id = item.resolve_item();
        self.try_item(id)
            .unwrap_or_else(|| panic!("unit {:?} lacks item {id:?}", self.raw.id))
    }

    /// Total configured duration of the first matching `effect`.
    #[must_use]
    pub fn effect_duration(&self, effect: EffectId) -> Option<Duration> {
        self.effect(effect)
            .and_then(|e| e.ticks_total)
            .map(|t| ticks_to_duration(t, DEFAULT_TICK_RATE))
    }

    /// Remaining duration of the first matching `effect`.
    #[must_use]
    pub fn effect_remaining(&self, effect: EffectId) -> Option<Duration> {
        self.effect(effect)
            .and_then(|e| e.ticks_left)
            .map(|t| ticks_to_duration(t, DEFAULT_TICK_RATE))
    }

    /// First timed effect's remaining [`Duration`] that is at least `min`.
    #[must_use]
    pub fn effect_remaining_at_least(&self, min: Duration) -> Option<Duration> {
        self.raw
            .effects
            .iter()
            .filter_map(|e| {
                e.ticks_left
                    .map(|t| ticks_to_duration(t, DEFAULT_TICK_RATE))
            })
            .find(|&d| d >= min)
    }

    /// Number of active modifier instances carrying `effect`.
    #[must_use]
    pub fn effect_count(&self, effect: EffectId) -> usize {
        self.raw.effects.iter().filter(|e| e.id == effect).count()
    }

    /// Remaining durations of every active modifier instance carrying `effect`.
    #[must_use]
    pub fn effect_remainings(&self, effect: EffectId) -> Vec<Duration> {
        self.raw
            .effects
            .iter()
            .filter(|e| e.id == effect)
            .filter_map(|e| {
                e.ticks_left
                    .map(|t| ticks_to_duration(t, DEFAULT_TICK_RATE))
            })
            .collect()
    }

    /// Sum of stacks across all active modifier instances carrying `effect` (unstacked counts as 1).
    #[must_use]
    pub fn effect_stack_count(&self, effect: EffectId) -> u32 {
        self.raw
            .effects
            .iter()
            .filter(|e| e.id == effect)
            .map(|e| e.stacks.unwrap_or(1))
            .sum()
    }

    /// Remaining cooldown on `ability` (zero when ready or absent).
    #[must_use]
    pub fn ability_cooldown_remaining(&self, ability: AbilityId) -> Duration {
        let ticks = self.try_ability(ability).map_or(0, |a| a.cooldown_left);
        ticks_to_duration(ticks, DEFAULT_TICK_RATE)
    }

    /// Remaining cooldown on `item` across inventory, backpack, town portal, and neutral slots.
    #[track_caller]
    #[must_use]
    pub fn item_cooldown(&self, item: impl IntoItem) -> Duration {
        let id = item.resolve_item();
        let ticks = self
            .try_item(id)
            .map(|i| i.cooldown_left)
            .or_else(|| {
                self.raw
                    .neutral
                    .filter(|n| n.artifact == id)
                    .map(|n| n.cooldown_left)
            })
            .unwrap_or(0);
        ticks_to_duration(ticks, DEFAULT_TICK_RATE)
    }

    /// Remaining cooldown on the equipped neutral artifact (zero when none or ready).
    #[must_use]
    pub fn neutral_cooldown_remaining(&self) -> Duration {
        ticks_to_duration(
            self.raw.neutral.map_or(0, |n| n.cooldown_left),
            DEFAULT_TICK_RATE,
        )
    }

    /// Remaining backpack mute duration on `item`.
    #[must_use]
    pub fn item_mute(&self, item: impl IntoItem) -> Duration {
        let ticks = self.try_item(item).map_or(0, |v| v.mute_left);
        ticks_to_duration(ticks, DEFAULT_TICK_RATE)
    }

    /// Remaining charge-restore duration on `ability` (zero when not recharging or absent).
    #[must_use]
    pub fn ability_charge_restore_remaining(&self, ability: AbilityId) -> Duration {
        let ticks = self
            .try_ability(ability)
            .map_or(0, |a| a.charge_restore_left);
        ticks_to_duration(ticks, DEFAULT_TICK_RATE)
    }

    /// Current available charges on `ability` (0 if absent).
    #[must_use]
    pub fn ability_charges(&self, ability: AbilityId) -> u8 {
        self.try_ability(ability).map_or(0, |a| a.charges)
    }

    /// Current charges on `item` (`0` if absent or chargeless).
    #[must_use]
    pub fn item_charges(&self, item: impl IntoItem) -> u8 {
        self.try_item(item).and_then(|v| v.charges).unwrap_or(0)
    }

    /// HUD [`AbilitySlot`] holding `ability`, if present.
    #[must_use]
    pub fn try_ability_slot(&self, ability: AbilityId) -> Option<AbilitySlot> {
        self.raw
            .abilities
            .iter()
            .position(|a| a.id == ability)
            .map(|idx| AbilitySlot(u8::try_from(idx).expect("ability slot fits u8")))
    }

    /// HUD [`AbilitySlot`] holding `ability` (panics if absent).
    #[track_caller]
    #[must_use]
    pub fn ability_slot(&self, ability: AbilityId) -> AbilitySlot {
        self.try_ability_slot(ability)
            .unwrap_or_else(|| panic!("unit {:?} lacks ability {ability:?}", self.raw.id))
    }

    /// First [`ItemSlot`] (inventory `0..6`, backpack `6..9`, TP slot, or neutral slot) holding `item`.
    #[track_caller]
    #[must_use]
    pub fn slot_of(&self, item: impl IntoItem) -> Option<ItemSlot> {
        let want = item.resolve_item();
        if let Some(pos) = self
            .raw
            .items
            .iter()
            .position(|slot| slot.is_some_and(|v| v.id == want))
        {
            return Some(ItemSlot(u8::try_from(pos).expect("item slot fits u8")));
        }
        if self.raw.town_portal.is_some_and(|tp| tp.id == want) {
            return Some(ItemSlot::TOWN_PORTAL);
        }
        if self.raw.neutral.is_some_and(|n| n.artifact == want) {
            return Some(ItemSlot::NEUTRAL);
        }
        None
    }

    /// [`ItemSlot`] holding `item` (panics if absent).
    #[track_caller]
    #[must_use]
    pub fn item_slot(&self, item: impl IntoItem) -> ItemSlot {
        let id = item.resolve_item();
        self.slot_of(id)
            .unwrap_or_else(|| panic!("unit {:?} lacks item {id:?}", self.raw.id))
    }

    /// Wire [`ItemView`] at `slot` (inventory/backpack `0..9` or TP slot).
    #[must_use]
    pub fn item_in(&self, slot: ItemSlot) -> Option<&'a ItemView> {
        if slot == ItemSlot::TOWN_PORTAL {
            return self.raw.town_portal.as_ref();
        }
        self.raw
            .items
            .get(usize::from(slot.0))
            .and_then(Option::as_ref)
    }

    /// All item IDs currently in the 6 main inventory slots (`0..6`).
    #[must_use]
    pub fn bag_item_ids(&self) -> Vec<ItemId> {
        self.raw
            .items
            .iter()
            .take(bota_proto::INVENTORY_SLOTS)
            .flatten()
            .map(|v| v.id)
            .collect()
    }

    /// All item IDs currently in the 3 backpack slots (`6..9`).
    #[must_use]
    pub fn backpack_item_ids(&self) -> Vec<ItemId> {
        self.raw
            .items
            .iter()
            .skip(bota_proto::INVENTORY_SLOTS)
            .take(bota_proto::BACKPACK_SLOTS)
            .flatten()
            .map(|v| v.id)
            .collect()
    }

    /// Total count of stacks of `item` across bag + backpack + TP slot.
    #[must_use]
    pub fn count_item(&self, item: impl IntoItem) -> usize {
        let want = item.resolve_item();
        self.raw
            .items
            .iter()
            .flatten()
            .filter(|v| v.id == want)
            .count()
            + usize::from(self.raw.town_portal.is_some_and(|tp| tp.id == want))
    }

    /// Current mana cost of `ability`, if visible on this view.
    #[must_use]
    pub fn try_ability_mana_cost(&self, ability: AbilityId) -> Option<i32> {
        self.try_ability(ability).and_then(|a| a.mana_cost)
    }

    /// Current mana cost of `ability` (panics if hidden or absent).
    #[track_caller]
    #[must_use]
    pub fn ability_mana_cost(&self, ability: AbilityId) -> i32 {
        self.try_ability_mana_cost(ability)
            .unwrap_or_else(|| panic!("mana cost of {ability:?} missing on unit {:?}", self.raw.id))
    }

    /// Current cast range of `ability`, if visible on this view.
    #[must_use]
    pub fn try_ability_range(&self, ability: AbilityId) -> Option<i32> {
        self.try_ability(ability).and_then(|a| a.range)
    }

    /// Current cast range of `ability` (panics if hidden or absent).
    #[track_caller]
    #[must_use]
    pub fn ability_range(&self, ability: AbilityId) -> i32 {
        self.try_ability_range(ability).unwrap_or_else(|| {
            panic!(
                "cast range of {ability:?} missing on unit {:?}",
                self.raw.id
            )
        })
    }

    /// Whether toggle/autocast `ability` is currently switched on.
    #[must_use]
    pub fn ability_on(&self, ability: AbilityId) -> bool {
        self.try_ability(ability).is_some_and(|a| a.on)
    }

    /// Remaining damage absorption across active barriers tagged with `effect`.
    #[must_use]
    pub fn barrier_remaining(&self, effect: EffectId) -> u32 {
        self.raw
            .barriers
            .iter()
            .filter(|b| b.effect == Some(effect))
            .map(|b| b.remaining)
            .sum()
    }

    /// Remaining damage absorption across active barriers of `kind`.
    #[must_use]
    pub fn barrier_of_kind(&self, kind: BarrierKind) -> u32 {
        self.raw
            .barriers
            .iter()
            .filter(|b| b.kind == kind)
            .map(|b| b.remaining)
            .sum()
    }

    /// Remaining damage absorption across all active barriers.
    #[must_use]
    pub fn barrier_total(&self) -> u32 {
        self.raw.barriers.iter().map(|b| b.remaining).sum()
    }

    /// Magic resistance in basis points (`10_000` = 100%), rounded to the nearest bp.
    #[must_use]
    pub fn magic_resist_bp(&self) -> i32 {
        let one = i64::from(Fixed::ONE.raw);
        let half = one / 2;
        let scaled = i64::from(self.raw.magic_resist.raw) * 10_000;
        let rounded = if scaled >= 0 {
            scaled + half
        } else {
            scaled - half
        };
        (rounded / one) as i32
    }

    /// Euclidean distance from this unit's position to `other` in game units.
    #[must_use]
    pub fn dist_to(&self, other: Vec2) -> f64 {
        dist(self.raw.pos, other)
    }

    /// Current movement speed as `f64`.
    #[must_use]
    pub fn move_speed_f64(&self) -> f64 {
        f64::from(self.raw.move_speed.to_f32())
    }

    /// Whether this unit is currently undergoing forced movement.
    #[must_use]
    pub fn is_forced_moving(&self) -> bool {
        self.raw.forced.is_some()
    }
}

impl Deref for UnitSnap<'_> {
    type Target = UnitView;

    fn deref(&self) -> &Self::Target {
        self.raw
    }
}

/// Borrowed fluent wrapper over a seated hero's own [`UnitView`] plus its team snapshot.
#[derive(Clone, Copy)]
pub struct HeroSnap<'a> {
    unit: UnitSnap<'a>,
    world: &'a WorldView,
    seat: SeatHandle,
}

impl<'a> HeroSnap<'a> {
    pub(crate) const fn new(raw: &'a UnitView, world: &'a WorldView, seat: SeatHandle) -> Self {
        Self {
            unit: UnitSnap::new(raw),
            world,
            seat,
        }
    }

    /// Every allied illusion of `hero` (`u.is_illusion == true`, excluding real clones/doubles).
    pub fn allied_illusions_of(&self, hero: HeroId) -> impl Iterator<Item = UnitSnap<'a>> {
        let (own_id, own_team) = (self.unit.id, self.seat.team);
        self.world
            .units
            .iter()
            .filter(move |u| {
                u.id != own_id && u.team == own_team && u.is_illusion && u.hero == Some(hero)
            })
            .map(UnitSnap::new)
    }

    /// Every allied summon whose `summoned_by == Some(inflictor)`.
    pub fn allied_summons_by(&self, inflictor: Inflictor) -> impl Iterator<Item = UnitSnap<'a>> {
        let (own_id, own_team) = (self.unit.id, self.seat.team);
        self.world
            .units
            .iter()
            .filter(move |u| {
                u.id != own_id && u.team == own_team && u.summoned_by == Some(inflictor)
            })
            .map(UnitSnap::new)
    }

    /// Every allied unit (excluding this hero) matching `pred`.
    pub fn allied_units_matching(
        &self,
        pred: impl Fn(&UnitView) -> bool + 'a,
    ) -> impl Iterator<Item = UnitSnap<'a>> {
        let (own_id, own_team) = (self.unit.id, self.seat.team);
        self.world
            .units
            .iter()
            .filter(move |u| u.id != own_id && u.team == own_team && pred(u))
            .map(UnitSnap::new)
    }
}

impl<'a> Deref for HeroSnap<'a> {
    type Target = UnitSnap<'a>;

    fn deref(&self) -> &Self::Target {
        &self.unit
    }
}

/// Borrowed fluent wrapper over a seat's [`PlayerView`].
///
/// Implements [`Deref<Target = PlayerView>`] for direct access to `level`, `xp`, `kills`,
/// `deaths`, `respawn_left`, `stash`, `kit`, `buyback`, `upgrades`, etc.
#[derive(Clone, Copy)]
pub struct PlayerSnap<'a> {
    raw: &'a PlayerView,
    current_tick: u32,
    tick_rate: u16,
}

impl<'a> PlayerSnap<'a> {
    pub(crate) const fn new(raw: &'a PlayerView, current_tick: u32, tick_rate: u16) -> Self {
        Self {
            raw,
            current_tick,
            tick_rate,
        }
    }

    #[must_use]
    pub const fn as_view(self) -> &'a PlayerView {
        self.raw
    }

    #[track_caller]
    #[must_use]
    pub fn gold(&self) -> i32 {
        self.raw.gold.expect("player gold hidden")
    }

    #[must_use]
    pub fn has_scepter_blessing(&self) -> bool {
        self.raw.upgrades.is_some_and(|u| u.scepter_blessing)
    }

    #[must_use]
    pub fn has_shard(&self) -> bool {
        self.raw.upgrades.is_some_and(|u| u.shard)
    }

    #[must_use]
    pub fn is_reincarnating(&self) -> bool {
        self.raw.kit.as_ref().is_some_and(|k| k.reincarnating)
    }

    #[must_use]
    pub fn buyback_cost(&self) -> Option<i32> {
        self.raw.buyback.map(|b| b.cost)
    }

    #[must_use]
    pub fn is_buyback_ready(&self) -> bool {
        self.raw
            .buyback
            .is_some_and(|b| b.ready_at <= self.current_tick)
    }

    #[must_use]
    pub fn buyback_cooldown_remaining(&self) -> Duration {
        let left = self
            .raw
            .buyback
            .map_or(0, |b| b.ready_at.saturating_sub(self.current_tick));
        ticks_to_duration(left, self.tick_rate)
    }

    #[must_use]
    pub fn respawn_remaining(&self) -> Duration {
        ticks_to_duration(self.raw.respawn_left, self.tick_rate)
    }

    #[must_use]
    pub fn death_time(&self) -> Option<Duration> {
        self.raw
            .death_time
            .map(|t| ticks_to_duration(t, self.tick_rate))
    }

    /// Reliable gold pool (panics if hidden).
    #[track_caller]
    #[must_use]
    pub fn reliable_gold(&self) -> i32 {
        self.raw.reliable_gold.expect("player reliable_gold hidden")
    }

    /// All item IDs currently sitting in the seat's 6 stash slots.
    #[must_use]
    pub fn stash_item_ids(&self) -> Vec<ItemId> {
        self.raw
            .stash
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .flatten()
            .map(|v| v.id)
            .collect()
    }

    /// Wire [`ItemView`] at stash index `0..6`.
    #[must_use]
    pub fn stash_slot(&self, idx: usize) -> Option<&'a ItemView> {
        self.raw
            .stash
            .as_deref()
            .and_then(|s| s.get(idx))
            .and_then(Option::as_ref)
    }

    /// Wire [`ItemSlot`] for the first stash entry holding `item`.
    #[must_use]
    pub fn stash_slot_of(&self, item: impl IntoItem) -> Option<ItemSlot> {
        let want = item.resolve_item();
        let pos = self
            .raw
            .stash
            .as_deref()?
            .iter()
            .position(|slot| slot.is_some_and(|v| v.id == want))?;
        let raw_idx = bota_proto::HERO_ITEM_SLOTS + pos;
        Some(ItemSlot(u8::try_from(raw_idx).expect("stash slot fits u8")))
    }

    /// Remaining backpack grace duration for backpack index `0..3`.
    #[must_use]
    pub fn backpack_grace_left(&self, bp_idx: usize) -> Duration {
        let ticks = self
            .raw
            .backpack
            .and_then(|bp| bp.grace_left.get(bp_idx).copied())
            .map_or(0, u32::from);
        ticks_to_duration(ticks, self.tick_rate)
    }

    /// Remaining respawn duration of this seat's dead courier (`Duration::ZERO` when standing).
    #[must_use]
    pub fn courier_respawn(&self) -> Duration {
        let ticks = self.raw.courier_respawn_left.unwrap_or(0);
        ticks_to_duration(ticks, self.tick_rate)
    }

    /// Item IDs carried by a dead courier (`courier_bag`).
    #[must_use]
    pub fn dead_courier_item_ids(&self) -> Vec<ItemId> {
        self.raw
            .courier_bag
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .flatten()
            .map(|v| v.id)
            .collect()
    }

    /// Whether `slot` is marked sellable in the dead hero's [`bota_proto::Kit::sellable_slots`].
    #[must_use]
    pub fn dead_slot_sellable(&self, slot: ItemSlot) -> bool {
        let bit = 1u32.checked_shl(u32::from(slot.0)).unwrap_or(0);
        self.raw
            .kit
            .as_ref()
            .is_some_and(|kit| kit.sellable_slots & bit != 0)
    }
}

impl Deref for PlayerSnap<'_> {
    type Target = PlayerView;

    fn deref(&self) -> &Self::Target {
        self.raw
    }
}

/// Fog-filtered team perspective wrapper for live and replayed snapshots.
///
/// Implements [`Deref<Target = WorldView>`] for direct access to `projectiles`, `ground_zones`,
/// `planted_trees`, `felled_trees`, `aggro`, `stock`, `glyphs`, `runes`, `pools`, `lairs`, etc.
#[derive(Clone, Copy)]
pub struct TeamView<'a> {
    raw: &'a WorldView,
    tick_rate: u16,
}

impl<'a> TeamView<'a> {
    #[must_use]
    pub const fn new(raw: &'a WorldView) -> Self {
        Self {
            raw,
            tick_rate: rules::TICKS_PER_SECOND as u16,
        }
    }

    pub(crate) const fn with_rate(raw: &'a WorldView, tick_rate: u16) -> Self {
        Self { raw, tick_rate }
    }

    #[must_use]
    pub const fn as_view(self) -> &'a WorldView {
        self.raw
    }

    pub fn units(&self) -> impl Iterator<Item = UnitSnap<'a>> {
        self.raw.units.iter().map(UnitSnap::new)
    }

    #[must_use]
    pub fn unit(&self, id: EntityId) -> Option<UnitSnap<'a>> {
        self.raw.unit(id).map(UnitSnap::new)
    }

    /// Finds the first visible non-illusion hero matching `hero`.
    #[must_use]
    pub fn hero(&self, hero: HeroId) -> Option<UnitSnap<'a>> {
        self.raw
            .units
            .iter()
            .find(|u| u.hero == Some(hero) && !u.is_illusion)
            .map(UnitSnap::new)
    }

    /// Finds the primary standing hero unit of `seat` in this view, if visible.
    #[must_use]
    pub fn seat_hero(&self, seat: SeatHandle) -> Option<UnitSnap<'a>> {
        let id = self.raw.player(SlotId(seat.seat))?.unit?;
        self.unit(id)
    }

    #[must_use]
    pub fn player(&self, slot: SlotId) -> Option<PlayerSnap<'a>> {
        self.raw
            .player(slot)
            .map(|p| PlayerSnap::new(p, self.raw.tick, self.tick_rate))
    }

    #[must_use]
    pub fn seat_player(&self, seat: SeatHandle) -> Option<PlayerSnap<'a>> {
        self.player(SlotId(seat.seat))
    }

    pub fn units_of_hero(&self, hero: HeroId) -> impl Iterator<Item = UnitSnap<'a>> {
        self.raw
            .units
            .iter()
            .filter(move |u| u.hero == Some(hero))
            .map(UnitSnap::new)
    }

    #[must_use]
    pub fn hero_ability_bar(&self, hero: HeroId) -> Option<Vec<AbilityId>> {
        self.hero(hero).map(|u| u.ability_bar())
    }

    #[must_use]
    pub fn talents_of(&self, seat: SeatHandle) -> Option<Talents> {
        self.raw
            .talents
            .iter()
            .find(|t| t.slot == SlotId(seat.seat))
            .map(|t| t.learned)
    }

    #[track_caller]
    #[must_use]
    pub fn has_talent(&self, seat: SeatHandle, talent: impl IntoTalent) -> bool {
        let slot = talent.resolve_talent(seat.hero);
        self.talents_of(seat)
            .is_some_and(|learned| learned.has(slot))
    }

    pub fn neutral_creeps(&self, kind: NeutralKind) -> impl Iterator<Item = UnitSnap<'a>> {
        let target_id = kind.id();
        self.raw
            .units
            .iter()
            .filter(move |u| u.neutral_creep == Some(target_id))
            .map(UnitSnap::new)
    }

    #[must_use]
    pub fn rune_of_kind(&self, kind: RuneKind) -> Option<&'a RuneView> {
        self.raw.runes.iter().find(|r| r.kind == kind)
    }

    /// Shop stock row for `team` and `item`.
    #[must_use]
    pub fn stock_of(&self, team: Team, item: impl IntoItem) -> Option<&'a StockView> {
        let want = item.resolve_item();
        self.raw
            .stock
            .iter()
            .find(|s| s.team == team && s.item == want)
    }

    /// First ground loot entity matching `item`.
    #[must_use]
    pub fn loot_of(&self, item: impl IntoItem) -> Option<&'a LootView> {
        let want = item.resolve_item();
        self.raw.loot.iter().find(|l| l.item == want)
    }

    /// First visible building/unit of `team` and `kind`.
    #[must_use]
    pub fn building_of(&self, team: Team, kind: UnitKind) -> Option<UnitSnap<'a>> {
        self.units().find(|u| u.team == team && u.kind == kind)
    }
}

impl Deref for TeamView<'_> {
    type Target = WorldView;

    fn deref(&self) -> &Self::Target {
        self.raw
    }
}

/// Filter over wire entity sets (all handles observed for a seat, or a single explicit handle).
#[derive(Clone, Copy)]
enum EntityFilter<'a> {
    Any,
    One(EntityId),
    Set(&'a [EntityId]),
}

impl EntityFilter<'_> {
    fn matches(self, id: EntityId) -> bool {
        match self {
            Self::Any => true,
            Self::One(want) => id == want,
            Self::Set(ids) => ids.contains(&id),
        }
    }
}

/// Typed causal event-log query wrapper for one seat's delivered wire events.
#[derive(Clone, Copy)]
pub struct EventLog<'a> {
    server: &'a TestServer,
    seat: SeatHandle,
    since_seq: EventSeq,
}

impl<'a> EventLog<'a> {
    pub(crate) const fn new(server: &'a TestServer, seat: SeatHandle) -> Self {
        Self {
            server,
            seat,
            since_seq: EventSeq(0),
        }
    }

    /// Narrows this log and all derived queries to events delivered at or after `mark`.
    #[must_use]
    pub fn since(mut self, mark: Checkpoint) -> Self {
        self.since_seq = self.since_seq.max(mark.seq);
        self
    }

    /// Slice of delivered events within this log's causal window.
    #[must_use]
    pub fn raw(&self) -> &'a [DeliveredEvent] {
        let log = &self.server.events[self.seat.index()];
        let start = log.partition_point(|ev| ev.seq < self.since_seq);
        &log[start..]
    }

    /// Iterator over delivered events within this log's causal window.
    pub fn all(&self) -> impl Iterator<Item = &'a DeliveredEvent> {
        self.raw().iter()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.raw().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.raw().is_empty()
    }

    #[must_use]
    pub fn find(&self, pred: impl Fn(&EventKind) -> bool) -> Option<&'a DeliveredEvent> {
        self.raw().iter().find(|ev| pred(&ev.kind))
    }

    #[must_use]
    pub fn find_last(&self, pred: impl Fn(&EventKind) -> bool) -> Option<&'a DeliveredEvent> {
        self.raw().iter().rev().find(|ev| pred(&ev.kind))
    }

    /// Asserts that an event matching `first_pred` occurred strictly before (`first.seq < second.seq`)
    /// an event matching `second_pred`.
    #[track_caller]
    pub fn assert_happens_before(
        &self,
        first_desc: &str,
        first_pred: impl Fn(&EventKind) -> bool,
        second_desc: &str,
        second_pred: impl Fn(&EventKind) -> bool,
    ) {
        let first = self.find(first_pred).unwrap_or_else(|| {
            panic!(
                "bota_testkit: assert_happens_before failed — missing first event '{first_desc}'\n{}",
                self.server.format_causal_trace(self.seat, self.since_seq)
            )
        });
        let second = self.find(second_pred).unwrap_or_else(|| {
            panic!(
                "bota_testkit: assert_happens_before failed — missing second event '{second_desc}'\n{}",
                self.server.format_causal_trace(self.seat, self.since_seq)
            )
        });
        assert!(
            first.seq < second.seq,
            "bota_testkit: expected '{first_desc}' ({} at t={}) to happen strictly before \
             '{second_desc}' ({} at t={})\n{}",
            first.seq,
            format_duration(first.time),
            second.seq,
            format_duration(second.time),
            self.server.format_causal_trace(self.seat, self.since_seq)
        );
    }

    /// Asserts that an event matching `first_pred` did not occur after (`first.seq <= second.seq`)
    /// an event matching `second_pred`.
    #[track_caller]
    pub fn assert_not_after(
        &self,
        first_desc: &str,
        first_pred: impl Fn(&EventKind) -> bool,
        second_desc: &str,
        second_pred: impl Fn(&EventKind) -> bool,
    ) {
        let first = self.find(first_pred).unwrap_or_else(|| {
            panic!(
                "bota_testkit: assert_not_after failed — missing first event '{first_desc}'\n{}",
                self.server.format_causal_trace(self.seat, self.since_seq)
            )
        });
        let second = self.find(second_pred).unwrap_or_else(|| {
            panic!(
                "bota_testkit: assert_not_after failed — missing second event '{second_desc}'\n{}",
                self.server.format_causal_trace(self.seat, self.since_seq)
            )
        });
        assert!(
            first.seq <= second.seq,
            "bota_testkit: expected '{first_desc}' ({} at t={}) not to occur after \
             '{second_desc}' ({} at t={})\n{}",
            first.seq,
            format_duration(first.time),
            second.seq,
            format_duration(second.time),
            self.server.format_causal_trace(self.seat, self.since_seq)
        );
    }

    /// Asserts that no event in this causal window matches `pred`.
    #[track_caller]
    pub fn assert_never(&self, desc: &str, pred: impl Fn(&EventKind) -> bool) {
        if let Some(ev) = self.find(pred) {
            panic!(
                "bota_testkit: expected event '{desc}' never to occur, but observed [{} t={}] {:?}\n{}",
                ev.seq,
                format_duration(ev.time),
                ev.kind,
                self.server.format_causal_trace(self.seat, self.since_seq)
            );
        }
    }

    /// Measures the elapsed simulation [`Duration`] between the first event matching `first_pred`
    /// and the first event matching `second_pred` (asserting `first.seq <= second.seq`).
    #[track_caller]
    #[must_use]
    pub fn elapsed_between(
        &self,
        first_desc: &str,
        first_pred: impl Fn(&EventKind) -> bool,
        second_desc: &str,
        second_pred: impl Fn(&EventKind) -> bool,
    ) -> Duration {
        let first = self.find(first_pred).unwrap_or_else(|| {
            panic!(
                "bota_testkit: elapsed_between failed — missing first event '{first_desc}'\n{}",
                self.server.format_causal_trace(self.seat, self.since_seq)
            )
        });
        let second = self.find(second_pred).unwrap_or_else(|| {
            panic!(
                "bota_testkit: elapsed_between failed — missing second event '{second_desc}'\n{}",
                self.server.format_causal_trace(self.seat, self.since_seq)
            )
        });
        assert!(
            first.seq <= second.seq,
            "bota_testkit: elapsed_between expected '{first_desc}' ({} at t={}) before \
             '{second_desc}' ({} at t={})\n{}",
            first.seq,
            format_duration(first.time),
            second.seq,
            format_duration(second.time),
            self.server.format_causal_trace(self.seat, self.since_seq)
        );
        second.time.saturating_sub(first.time)
    }

    #[track_caller]
    fn seat_entities(&self, target: SeatHandle) -> &'a [EntityId] {
        let ids = self
            .server
            .known_entities_of_seat(self.seat.index(), target);
        assert!(
            !ids.is_empty(),
            "bota_testkit: seat {} has never observed seat {} ({:?}) in wire views \
             (query events_for(victim) or enable vision)",
            self.seat.seat,
            target.seat,
            target.hero
        );
        ids
    }

    /// Queries `EventKind::Damaged` events targeting `victim` across every wire entity ID observed
    /// for `victim` (surviving hero death and illusion handle remaps). Panics if this viewer has
    /// never observed `victim`.
    #[track_caller]
    #[must_use]
    pub fn damaged(&self, victim: SeatHandle) -> DamageQuery<'a> {
        DamageQuery {
            events: self.raw(),
            server: self.server,
            viewer: self.seat,
            target: EntityFilter::Set(self.seat_entities(victim)),
            source: EntityFilter::Any,
            inflictor: None,
            require_auto_attack: false,
            positive_only: false,
            kind: None,
            removal: None,
            since_seq: self.since_seq,
        }
    }

    #[must_use]
    pub fn damaged_unit(&self, target: EntityId) -> DamageQuery<'a> {
        DamageQuery {
            events: self.raw(),
            server: self.server,
            viewer: self.seat,
            target: EntityFilter::One(target),
            source: EntityFilter::Any,
            inflictor: None,
            require_auto_attack: false,
            positive_only: false,
            kind: None,
            removal: None,
            since_seq: self.since_seq,
        }
    }

    #[must_use]
    pub fn damaged_any(&self) -> DamageQuery<'a> {
        DamageQuery {
            events: self.raw(),
            server: self.server,
            viewer: self.seat,
            target: EntityFilter::Any,
            source: EntityFilter::Any,
            inflictor: None,
            require_auto_attack: false,
            positive_only: false,
            kind: None,
            removal: None,
            since_seq: self.since_seq,
        }
    }

    /// Queries `EventKind::AbilityCast` events delivered to this seat.
    #[must_use]
    pub fn casts(&self) -> CastQuery<'a> {
        CastQuery {
            events: self.raw(),
            server: self.server,
            viewer: self.seat,
            caster: EntityFilter::Any,
            ability: None,
            since_seq: self.since_seq,
        }
    }

    /// Queries `EventKind::ItemUsed` events delivered to this seat.
    #[must_use]
    pub fn item_uses(&self) -> ItemUseQuery<'a> {
        ItemUseQuery {
            events: self.raw(),
            server: self.server,
            viewer: self.seat,
            caster: EntityFilter::Any,
            item: None,
            since_seq: self.since_seq,
        }
    }

    /// Queries `EventKind::Died` events delivered to this seat.
    #[must_use]
    pub fn deaths(&self) -> DeathQuery<'a> {
        DeathQuery {
            events: self.raw(),
            server: self.server,
            viewer: self.seat,
            unit: EntityFilter::Any,
            killer: EntityFilter::Any,
            denied: None,
            since_seq: self.since_seq,
        }
    }
}

/// Filtered query over `EventKind::Damaged` events delivered to a seat.
#[derive(Clone, Copy)]
pub struct DamageQuery<'a> {
    events: &'a [DeliveredEvent],
    server: &'a TestServer,
    viewer: SeatHandle,
    target: EntityFilter<'a>,
    source: EntityFilter<'a>,
    inflictor: Option<Inflictor>,
    require_auto_attack: bool,
    positive_only: bool,
    kind: Option<DamageKind>,
    removal: Option<bool>,
    since_seq: EventSeq,
}

impl<'a> DamageQuery<'a> {
    #[must_use]
    pub const fn by(mut self, inflictor: Inflictor) -> Self {
        self.inflictor = Some(inflictor);
        self.require_auto_attack = false;
        self
    }

    /// Filters damage events inflicted by `ability`.
    #[must_use]
    pub const fn by_ability(self, ability: AbilityId) -> Self {
        self.by(Inflictor::Ability(ability))
    }

    /// Filters damage events inflicted by `item`.
    #[track_caller]
    #[must_use]
    pub fn by_item(self, item: impl IntoItem) -> Self {
        self.by(Inflictor::Item(item.resolve_item()))
    }

    #[must_use]
    pub const fn by_attack(mut self) -> Self {
        self.inflictor = None;
        self.require_auto_attack = true;
        self
    }

    #[must_use]
    pub const fn by_source(mut self, source: EntityId) -> Self {
        self.source = EntityFilter::One(source);
        self
    }

    #[track_caller]
    #[must_use]
    pub fn by_source_seat(mut self, source: SeatHandle) -> Self {
        let ids = self
            .server
            .known_entities_of_seat(self.viewer.index(), source);
        assert!(
            !ids.is_empty(),
            "bota_testkit: seat {} has never observed source seat {}",
            self.viewer.seat,
            source.seat
        );
        self.source = EntityFilter::Set(ids);
        self
    }

    #[must_use]
    pub const fn positive(mut self) -> Self {
        self.positive_only = true;
        self
    }

    #[must_use]
    pub const fn kind(mut self, kind: DamageKind) -> Self {
        self.kind = Some(kind);
        self
    }

    #[must_use]
    pub const fn removal(mut self, is_removal: bool) -> Self {
        self.removal = Some(is_removal);
        self
    }

    #[must_use]
    pub fn since(mut self, mark: Checkpoint) -> Self {
        self.since_seq = self.since_seq.max(mark.seq);
        self
    }

    fn matches(&self, ev: &DeliveredEvent) -> Option<i32> {
        if ev.seq < self.since_seq {
            return None;
        }
        match ev.kind {
            EventKind::Damaged {
                source,
                target,
                amount,
                kind,
                inflictor,
                removal,
                ..
            } => {
                if !self.target.matches(target) {
                    return None;
                }
                match self.source {
                    EntityFilter::Any => {}
                    filter => {
                        let src = source?;
                        if !filter.matches(src) {
                            return None;
                        }
                    }
                }
                if self.require_auto_attack && inflictor.is_some() {
                    return None;
                }
                if let Some(want) = self.inflictor
                    && inflictor != Some(want)
                {
                    return None;
                }
                if self.positive_only && amount <= 0 {
                    return None;
                }
                if let Some(want_kind) = self.kind
                    && kind != want_kind
                {
                    return None;
                }
                if let Some(want_removal) = self.removal
                    && removal != want_removal
                {
                    return None;
                }
                Some(amount)
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn any(&self) -> bool {
        self.events.iter().any(|ev| self.matches(ev).is_some())
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.events
            .iter()
            .filter(|ev| self.matches(ev).is_some())
            .count()
    }

    #[must_use]
    pub fn total(&self) -> i32 {
        self.events.iter().filter_map(|ev| self.matches(ev)).sum()
    }

    #[must_use]
    pub fn amounts(&self) -> Vec<i32> {
        self.events
            .iter()
            .filter_map(|ev| self.matches(ev))
            .collect()
    }

    #[must_use]
    pub fn times(&self) -> Vec<Duration> {
        self.events
            .iter()
            .filter_map(|ev| self.matches(ev).map(|_| ev.time))
            .collect()
    }

    #[must_use]
    pub fn first_seq(&self) -> Option<EventSeq> {
        self.events
            .iter()
            .find(|ev| self.matches(ev).is_some())
            .map(|ev| ev.seq)
    }

    #[must_use]
    pub fn last_seq(&self) -> Option<EventSeq> {
        self.events
            .iter()
            .rev()
            .find(|ev| self.matches(ev).is_some())
            .map(|ev| ev.seq)
    }

    #[must_use]
    pub fn first_time(&self) -> Option<Duration> {
        self.events
            .iter()
            .find(|ev| self.matches(ev).is_some())
            .map(|ev| ev.time)
    }

    #[must_use]
    pub fn last_time(&self) -> Option<Duration> {
        self.events
            .iter()
            .rev()
            .find(|ev| self.matches(ev).is_some())
            .map(|ev| ev.time)
    }

    #[track_caller]
    pub fn assert_any(&self) {
        assert!(
            self.any(),
            "bota_testkit: expected at least one matching Damaged event (inflictor={:?}, kind={:?}, positive={})\n{}",
            self.inflictor,
            self.kind,
            self.positive_only,
            self.server.format_causal_trace(self.viewer, self.since_seq)
        );
    }

    #[track_caller]
    pub fn assert_none(&self) {
        if let Some(ev) = self.events.iter().find(|ev| self.matches(ev).is_some()) {
            panic!(
                "bota_testkit: expected no matching Damaged events, but found [{} t={}] {:?}\n{}",
                ev.seq,
                format_duration(ev.time),
                ev.kind,
                self.server.format_causal_trace(self.viewer, self.since_seq)
            );
        }
    }
}

/// Filtered query over `EventKind::AbilityCast` events delivered to a seat.
#[derive(Clone, Copy)]
pub struct CastQuery<'a> {
    events: &'a [DeliveredEvent],
    server: &'a TestServer,
    viewer: SeatHandle,
    caster: EntityFilter<'a>,
    ability: Option<AbilityId>,
    since_seq: EventSeq,
}

impl<'a> CastQuery<'a> {
    #[track_caller]
    #[must_use]
    pub fn by_seat(mut self, seat: SeatHandle) -> Self {
        let ids = self
            .server
            .known_entities_of_seat(self.viewer.index(), seat);
        assert!(
            !ids.is_empty(),
            "bota_testkit: seat {} has never observed seat {}",
            self.viewer.seat,
            seat.seat
        );
        self.caster = EntityFilter::Set(ids);
        self
    }

    #[must_use]
    pub const fn by_unit(mut self, unit: EntityId) -> Self {
        self.caster = EntityFilter::One(unit);
        self
    }

    #[must_use]
    pub const fn ability(mut self, ability: AbilityId) -> Self {
        self.ability = Some(ability);
        self
    }

    #[must_use]
    pub fn since(mut self, mark: Checkpoint) -> Self {
        self.since_seq = self.since_seq.max(mark.seq);
        self
    }

    fn matches(&self, ev: &DeliveredEvent) -> bool {
        if ev.seq < self.since_seq {
            return false;
        }
        matches!(
            ev.kind,
            EventKind::AbilityCast { caster, ability, .. }
                if self.caster.matches(caster)
                    && self.ability.is_none_or(|want| want == ability)
        )
    }

    #[must_use]
    pub fn any(&self) -> bool {
        self.events.iter().any(|ev| self.matches(ev))
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.events.iter().filter(|ev| self.matches(ev)).count()
    }

    #[must_use]
    pub fn times(&self) -> Vec<Duration> {
        self.events
            .iter()
            .filter_map(|ev| self.matches(ev).then_some(ev.time))
            .collect()
    }

    #[must_use]
    pub fn first_seq(&self) -> Option<EventSeq> {
        self.events
            .iter()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.seq)
    }

    #[must_use]
    pub fn last_seq(&self) -> Option<EventSeq> {
        self.events
            .iter()
            .rev()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.seq)
    }

    #[must_use]
    pub fn first_time(&self) -> Option<Duration> {
        self.events
            .iter()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.time)
    }

    #[must_use]
    pub fn last_time(&self) -> Option<Duration> {
        self.events
            .iter()
            .rev()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.time)
    }

    #[track_caller]
    pub fn assert_any(&self) {
        assert!(
            self.any(),
            "bota_testkit: expected at least one matching AbilityCast event (ability={:?})\n{}",
            self.ability,
            self.server.format_causal_trace(self.viewer, self.since_seq)
        );
    }

    #[track_caller]
    pub fn assert_none(&self) {
        if let Some(ev) = self.events.iter().find(|ev| self.matches(ev)) {
            panic!(
                "bota_testkit: expected no matching AbilityCast events, but found [{} t={}] {:?}\n{}",
                ev.seq,
                format_duration(ev.time),
                ev.kind,
                self.server.format_causal_trace(self.viewer, self.since_seq)
            );
        }
    }
}

/// Filtered query over `EventKind::ItemUsed` events delivered to a seat.
#[derive(Clone, Copy)]
pub struct ItemUseQuery<'a> {
    events: &'a [DeliveredEvent],
    server: &'a TestServer,
    viewer: SeatHandle,
    caster: EntityFilter<'a>,
    item: Option<ItemId>,
    since_seq: EventSeq,
}

impl<'a> ItemUseQuery<'a> {
    #[track_caller]
    #[must_use]
    pub fn by_seat(mut self, seat: SeatHandle) -> Self {
        let ids = self
            .server
            .known_entities_of_seat(self.viewer.index(), seat);
        assert!(
            !ids.is_empty(),
            "bota_testkit: seat {} has never observed seat {}",
            self.viewer.seat,
            seat.seat
        );
        self.caster = EntityFilter::Set(ids);
        self
    }

    #[must_use]
    pub const fn by_unit(mut self, unit: EntityId) -> Self {
        self.caster = EntityFilter::One(unit);
        self
    }

    #[track_caller]
    #[must_use]
    pub fn item(mut self, item: impl IntoItem) -> Self {
        self.item = Some(item.resolve_item());
        self
    }

    #[must_use]
    pub fn since(mut self, mark: Checkpoint) -> Self {
        self.since_seq = self.since_seq.max(mark.seq);
        self
    }

    fn matches(&self, ev: &DeliveredEvent) -> bool {
        if ev.seq < self.since_seq {
            return false;
        }
        let EventKind::ItemUsed { caster, item, .. } = ev.kind else {
            return false;
        };
        if let Some(want) = self.item
            && item != want
        {
            return false;
        }
        match self.caster {
            EntityFilter::Any => true,
            filter => caster.is_some_and(|id| filter.matches(id)),
        }
    }

    #[must_use]
    pub fn any(&self) -> bool {
        self.events.iter().any(|ev| self.matches(ev))
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.events.iter().filter(|ev| self.matches(ev)).count()
    }

    #[must_use]
    pub fn times(&self) -> Vec<Duration> {
        self.events
            .iter()
            .filter_map(|ev| self.matches(ev).then_some(ev.time))
            .collect()
    }

    #[must_use]
    pub fn first_seq(&self) -> Option<EventSeq> {
        self.events
            .iter()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.seq)
    }

    #[must_use]
    pub fn last_seq(&self) -> Option<EventSeq> {
        self.events
            .iter()
            .rev()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.seq)
    }

    #[must_use]
    pub fn first_time(&self) -> Option<Duration> {
        self.events
            .iter()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.time)
    }

    #[must_use]
    pub fn last_time(&self) -> Option<Duration> {
        self.events
            .iter()
            .rev()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.time)
    }

    #[track_caller]
    pub fn assert_any(&self) {
        assert!(
            self.any(),
            "bota_testkit: expected at least one matching ItemUsed event (item={:?})\n{}",
            self.item,
            self.server.format_causal_trace(self.viewer, self.since_seq)
        );
    }

    #[track_caller]
    pub fn assert_none(&self) {
        if let Some(ev) = self.events.iter().find(|ev| self.matches(ev)) {
            panic!(
                "bota_testkit: expected no matching ItemUsed events, but found [{} t={}] {:?}\n{}",
                ev.seq,
                format_duration(ev.time),
                ev.kind,
                self.server.format_causal_trace(self.viewer, self.since_seq)
            );
        }
    }
}

/// Filtered query over `EventKind::Died` events delivered to a seat.
#[derive(Clone, Copy)]
pub struct DeathQuery<'a> {
    events: &'a [DeliveredEvent],
    server: &'a TestServer,
    viewer: SeatHandle,
    unit: EntityFilter<'a>,
    killer: EntityFilter<'a>,
    denied: Option<bool>,
    since_seq: EventSeq,
}

impl<'a> DeathQuery<'a> {
    #[track_caller]
    #[must_use]
    pub fn of_seat(mut self, seat: SeatHandle) -> Self {
        let ids = self
            .server
            .known_entities_of_seat(self.viewer.index(), seat);
        assert!(
            !ids.is_empty(),
            "bota_testkit: seat {} has never observed seat {}",
            self.viewer.seat,
            seat.seat
        );
        self.unit = EntityFilter::Set(ids);
        self
    }

    #[must_use]
    pub const fn of_unit(mut self, unit: EntityId) -> Self {
        self.unit = EntityFilter::One(unit);
        self
    }

    #[track_caller]
    #[must_use]
    pub fn by_killer_seat(mut self, seat: SeatHandle) -> Self {
        let ids = self
            .server
            .known_entities_of_seat(self.viewer.index(), seat);
        assert!(
            !ids.is_empty(),
            "bota_testkit: seat {} has never observed killer seat {}",
            self.viewer.seat,
            seat.seat
        );
        self.killer = EntityFilter::Set(ids);
        self
    }

    #[must_use]
    pub const fn denied(mut self, is_denied: bool) -> Self {
        self.denied = Some(is_denied);
        self
    }

    #[must_use]
    pub fn since(mut self, mark: Checkpoint) -> Self {
        self.since_seq = self.since_seq.max(mark.seq);
        self
    }

    fn matches(&self, ev: &DeliveredEvent) -> bool {
        if ev.seq < self.since_seq {
            return false;
        }
        let EventKind::Died {
            unit,
            killer,
            denied,
            ..
        } = ev.kind
        else {
            return false;
        };
        if !self.unit.matches(unit) {
            return false;
        }
        if let Some(want_denied) = self.denied
            && denied != want_denied
        {
            return false;
        }
        match self.killer {
            EntityFilter::Any => true,
            filter => killer.is_some_and(|id| filter.matches(id)),
        }
    }

    #[must_use]
    pub fn any(&self) -> bool {
        self.events.iter().any(|ev| self.matches(ev))
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.events.iter().filter(|ev| self.matches(ev)).count()
    }

    #[must_use]
    pub fn times(&self) -> Vec<Duration> {
        self.events
            .iter()
            .filter_map(|ev| self.matches(ev).then_some(ev.time))
            .collect()
    }

    #[must_use]
    pub fn first_seq(&self) -> Option<EventSeq> {
        self.events
            .iter()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.seq)
    }

    #[must_use]
    pub fn last_seq(&self) -> Option<EventSeq> {
        self.events
            .iter()
            .rev()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.seq)
    }

    #[must_use]
    pub fn first_time(&self) -> Option<Duration> {
        self.events
            .iter()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.time)
    }

    #[must_use]
    pub fn last_time(&self) -> Option<Duration> {
        self.events
            .iter()
            .rev()
            .find(|ev| self.matches(ev))
            .map(|ev| ev.time)
    }

    #[track_caller]
    pub fn assert_any(&self) {
        assert!(
            self.any(),
            "bota_testkit: expected at least one matching Died event\n{}",
            self.server.format_causal_trace(self.viewer, self.since_seq)
        );
    }

    #[track_caller]
    pub fn assert_none(&self) {
        if let Some(ev) = self.events.iter().find(|ev| self.matches(ev)) {
            panic!(
                "bota_testkit: expected no matching Died events, but found [{} t={}] {:?}\n{}",
                ev.seq,
                format_duration(ev.time),
                ev.kind,
                self.server.format_causal_trace(self.viewer, self.since_seq)
            );
        }
    }
}
