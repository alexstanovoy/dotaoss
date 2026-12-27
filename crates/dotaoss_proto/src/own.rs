//! Accessors and whole-view helpers for view fields that belong to a unit's or
//! player's own side, action state, or derived presentation.
//!
//! Keeping these methods in their own module leaves [`view`](crate::view) free
//! of extra `impl` blocks while callers migrate away from direct field reads
//! and writes ahead of any wire-layout change.
//!
//! # Scrubbing vs. setters and mutators
//!
//! - `set_<field>` methods populate own-side fields during view construction or
//!   test setup. Opposing-side redaction must go through
//!   [`UnitView::scrub_enemy_fields`], [`AbilityView::clear_own`],
//!   [`ItemView::clear_own`], or [`NeutralEquipmentView::clear_own`] rather
//!   than writing `None` or default values field-by-field.
//! - `<field>_mut` methods return `Option<&mut _>` and do nothing when own-side
//!   state is absent, so post-redaction passes cannot reopen a closed unit or
//!   player view.
//! - `open_<field>_mut` methods (and [`UnitView::split_abilities_mut`]) return
//!   a direct `&mut` handle for view builders and test fixtures that populate
//!   own-side state.

use crate::{
    AbilityView, ActionPhaseView, BackpackView, BuybackView, CastView, ChannelView, CreepScore,
    DenyEligibility, Disassembly, EntityId, Fixed, HeroUpgrades, ItemSlot, ItemView, Kit,
    NeutralEquipmentView, NeutralOfferView, Order, PlayerView, Team, Ticks, UnitView,
};

/// Only retain bounded allocations, with room for ordinary geometric `Vec` growth:
/// a list that fits `limit` doubles to less than twice of it, from whatever capacity
/// it began with (`alloc::raw_vec::MIN_NON_ZERO_CAP` = 4 for small limits like `scans`).
#[must_use]
#[inline]
pub fn recyclable_buffer<T>(buffer: &Vec<T>, limit: usize) -> bool {
    buffer.len() <= limit && buffer.capacity() <= limit.max(2).saturating_mul(2)
}

impl AbilityView {
    /// Ticks remaining before this ability can be cast again.
    #[must_use]
    #[inline]
    pub const fn cooldown_left(&self) -> Ticks {
        self.cooldown_left
    }

    /// Sets [`Self::cooldown_left`].
    #[inline]
    pub fn set_cooldown_left(&mut self, value: Ticks) {
        self.cooldown_left = value;
    }

    /// Mana the next cast would cost at the current level, absent on the opposing side.
    #[must_use]
    #[inline]
    pub const fn mana_cost(&self) -> Option<i32> {
        self.mana_cost
    }

    /// Sets [`Self::mana_cost`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_mana_cost(&mut self, value: Option<i32>) {
        self.mana_cost = value;
    }

    /// Cast range in whole world units, absent on the opposing side.
    #[must_use]
    #[inline]
    pub const fn range(&self) -> Option<i32> {
        self.range
    }

    /// Sets [`Self::range`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_range(&mut self, value: Option<i32>) {
        self.range = value;
    }

    /// Whether a skill point could be spent on this ability right now.
    #[must_use]
    #[inline]
    pub const fn learnable(&self) -> Option<bool> {
        self.learnable
    }

    /// Sets [`Self::learnable`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_learnable(&mut self, value: Option<bool>) {
        self.learnable = value;
    }

    /// Current charges, zero for an uncharged ability or a foreign unit.
    #[must_use]
    #[inline]
    pub const fn charges(&self) -> u8 {
        self.charges
    }

    /// Sets [`Self::charges`].
    #[inline]
    pub fn set_charges(&mut self, value: u8) {
        self.charges = value;
    }

    /// Ticks until the next charge restores.
    #[must_use]
    #[inline]
    pub const fn charge_restore_left(&self) -> Ticks {
        self.charge_restore_left
    }

    /// Sets [`Self::charge_restore_left`].
    #[inline]
    pub fn set_charge_restore_left(&mut self, value: Ticks) {
        self.charge_restore_left = value;
    }

    /// Whether this ability button is currently shown on the unit's bar.
    #[must_use]
    #[inline]
    pub const fn visible(&self) -> bool {
        self.visible
    }

    /// Sets [`Self::visible`].
    #[inline]
    pub fn set_visible(&mut self, value: bool) {
        self.visible = value;
    }

    /// Whether this ability slot is currently enabled by the simulation's rules.
    #[must_use]
    #[inline]
    pub const fn enabled(&self) -> Option<bool> {
        self.enabled
    }

    /// Sets [`Self::enabled`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_enabled(&mut self, value: Option<bool>) {
        self.enabled = value;
    }

    /// Clears the own-side runtime fields of this ability for opposing-side disclosure.
    #[inline]
    pub fn clear_own(&mut self) {
        self.cooldown_left = Ticks::ZERO;
        self.learnable = None;
        self.mana_cost = None;
        self.range = None;
        self.charges = 0;
        self.charge_restore_left = Ticks::ZERO;
        self.enabled = None;
    }
}

impl ItemView {
    /// Ticks remaining before this item can be used again.
    #[must_use]
    #[inline]
    pub const fn cooldown_left(&self) -> Ticks {
        self.cooldown_left
    }

    /// Sets [`Self::cooldown_left`].
    #[inline]
    pub fn set_cooldown_left(&mut self, value: Ticks) {
        self.cooldown_left = value;
    }

    /// Ticks this item stays inert after leaving the backpack.
    #[must_use]
    #[inline]
    pub const fn mute_left(&self) -> Ticks {
        self.mute_left
    }

    /// Sets [`Self::mute_left`].
    #[inline]
    pub fn set_mute_left(&mut self, value: Ticks) {
        self.mute_left = value;
    }

    /// Mana one use of this item would cost.
    #[must_use]
    #[inline]
    pub const fn mana_cost(&self) -> i32 {
        self.mana_cost
    }

    /// Sets [`Self::mana_cost`].
    #[inline]
    pub fn set_mana_cost(&mut self, value: i32) {
        self.mana_cost = value;
    }

    /// Cast range of one use in whole world units.
    #[must_use]
    #[inline]
    pub const fn range(&self) -> i32 {
        self.range
    }

    /// Sets [`Self::range`].
    #[inline]
    pub fn set_range(&mut self, value: i32) {
        self.range = value;
    }

    /// Whether this item is marked to be sold when it next reaches the shop.
    #[must_use]
    #[inline]
    pub const fn selling(&self) -> Option<bool> {
        self.selling
    }

    /// Sets [`Self::selling`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_selling(&mut self, value: Option<bool>) {
        self.selling = value;
    }

    /// Whether this item is locked against combining.
    #[must_use]
    #[inline]
    pub const fn locked(&self) -> Option<bool> {
        self.locked
    }

    /// Sets [`Self::locked`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_locked(&mut self, value: Option<bool>) {
        self.locked = value;
    }

    /// Whether and until when disassembling this item is allowed.
    #[must_use]
    #[inline]
    pub const fn disassembly(&self) -> Option<Disassembly> {
        self.disassembly
    }

    /// Sets [`Self::disassembly`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_disassembly(&mut self, value: Option<Disassembly>) {
        self.disassembly = value;
    }

    /// Gold a sale of this item would pay right now, absent on opposing units.
    #[must_use]
    #[inline]
    pub const fn sell_price(&self) -> Option<i32> {
        self.sell_price
    }

    /// Sets [`Self::sell_price`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_sell_price(&mut self, value: Option<i32>) {
        self.sell_price = value;
    }

    /// Clears the own-side runtime fields of this item for opposing-side disclosure.
    ///
    /// Intentionally preserves [`Self::mana_cost`] and [`Self::range`] to match
    /// pre-existing opposing-side item redaction parity (unlike
    /// [`AbilityView::clear_own`] and [`NeutralEquipmentView::clear_own`], which
    /// clear `mana_cost`).
    #[inline]
    pub fn clear_own(&mut self) {
        self.cooldown_left = Ticks::ZERO;
        self.mute_left = Ticks::ZERO;
        self.selling = None;
        self.locked = None;
        self.disassembly = None;
        self.sell_price = None;
        if let Some(rune) = &mut self.rune {
            rune.ticks_left = None;
        }
    }
}

impl NeutralEquipmentView {
    /// Ticks remaining before this neutral artifact can be used again.
    #[must_use]
    #[inline]
    pub const fn cooldown_left(&self) -> Ticks {
        self.cooldown_left
    }

    /// Sets [`Self::cooldown_left`].
    #[inline]
    pub fn set_cooldown_left(&mut self, value: Ticks) {
        self.cooldown_left = value;
    }

    /// Effective mana cost, absent on the opposing side.
    #[must_use]
    #[inline]
    pub const fn mana_cost(&self) -> Option<i32> {
        self.mana_cost
    }

    /// Sets [`Self::mana_cost`].
    ///
    /// For opposing-side redaction, use [`Self::clear_own`] or
    /// [`UnitView::scrub_enemy_fields`] rather than passing `None`.
    #[inline]
    pub fn set_mana_cost(&mut self, value: Option<i32>) {
        self.mana_cost = value;
    }

    /// Whether the artifact's toggle is enabled.
    #[must_use]
    #[inline]
    pub const fn active(&self) -> bool {
        self.active
    }

    /// Sets [`Self::active`].
    #[inline]
    pub fn set_active(&mut self, value: bool) {
        self.active = value;
    }

    /// Clears the own-side runtime fields of this neutral artifact for opposing-side disclosure.
    #[inline]
    pub fn clear_own(&mut self) {
        self.cooldown_left = Ticks::ZERO;
        self.mana_cost = None;
        self.active = false;
    }
}

impl UnitView {
    /// Current fog-clearing vision radius, absent on the opposing side.
    #[must_use]
    #[inline]
    pub const fn vision_radius(&self) -> Option<Fixed> {
        self.vision_radius
    }

    /// Sets [`Self::vision_radius`].
    ///
    /// For opposing-side redaction, use [`Self::scrub_enemy_fields`] rather than
    /// passing `None`.
    #[inline]
    pub fn set_vision_radius(&mut self, value: Option<Fixed>) {
        self.vision_radius = value;
    }

    /// Current True Sight radius, absent on the opposing side.
    #[must_use]
    #[inline]
    pub const fn true_sight_radius(&self) -> Option<Fixed> {
        self.true_sight_radius
    }

    /// Sets [`Self::true_sight_radius`].
    ///
    /// For opposing-side redaction, use [`Self::scrub_enemy_fields`] rather than
    /// passing `None`.
    #[inline]
    pub fn set_true_sight_radius(&mut self, value: Option<Fixed>) {
        self.true_sight_radius = value;
    }

    /// Active cast point, if any.
    #[must_use]
    #[inline]
    pub const fn cast(&self) -> Option<CastView> {
        self.cast
    }

    /// Sets [`Self::cast`].
    #[inline]
    pub fn set_cast(&mut self, value: Option<CastView>) {
        self.cast = value;
    }

    /// Queued orders waiting on this unit.
    #[must_use]
    #[inline]
    pub fn queue(&self) -> &[Order] {
        self.queue.as_slice()
    }

    /// Sets [`Self::queue`].
    #[inline]
    pub fn set_queue(&mut self, value: Vec<Order>) {
        self.queue = value;
    }

    /// Non-opening mutable access to [`Self::queue`], returning `None` when
    /// own-side state is absent.
    #[inline]
    pub fn queue_mut(&mut self) -> Option<&mut Vec<Order>> {
        Some(&mut self.queue)
    }

    /// Builder/fixture mutable access to [`Self::queue`], initializing own-side
    /// state if absent.
    ///
    /// Post-redaction passes must use [`Self::queue_mut`] or
    /// [`Self::truncate_own_buffers`] instead.
    #[inline]
    pub fn open_queue_mut(&mut self) -> &mut Vec<Order> {
        &mut self.queue
    }

    /// Effective cooldown and mana-cost rate pair in basis points, when non-nominal.
    #[must_use]
    #[inline]
    pub const fn cast_rates(&self) -> Option<(i32, i32)> {
        self.cast_rates
    }

    /// Sets [`Self::cast_rates`].
    #[inline]
    pub fn set_cast_rates(&mut self, value: Option<(i32, i32)>) {
        self.cast_rates = value;
    }

    /// Active ability channel, if any.
    #[must_use]
    #[inline]
    pub const fn channel(&self) -> Option<ChannelView> {
        self.channel
    }

    /// Sets [`Self::channel`].
    #[inline]
    pub fn set_channel(&mut self, value: Option<ChannelView>) {
        self.channel = value;
    }

    /// Active body action phase, if any.
    #[must_use]
    #[inline]
    pub const fn action_phase(&self) -> Option<ActionPhaseView> {
        self.action_phase
    }

    /// Sets [`Self::action_phase`].
    #[inline]
    pub fn set_action_phase(&mut self, value: Option<ActionPhaseView>) {
        self.action_phase = value;
    }

    /// Revision counter of the unit's ability layout.
    #[must_use]
    #[inline]
    pub const fn ability_layout_epoch(&self) -> u32 {
        self.ability_layout_epoch
    }

    /// Sets [`Self::ability_layout_epoch`].
    #[inline]
    pub fn set_ability_layout_epoch(&mut self, value: u32) {
        self.ability_layout_epoch = value;
    }

    /// Item slot currently in its cast point or channel, if any.
    #[must_use]
    #[inline]
    pub const fn active_item(&self) -> Option<ItemSlot> {
        self.active_item
    }

    /// Sets [`Self::active_item`].
    #[inline]
    pub fn set_active_item(&mut self, value: Option<ItemSlot>) {
        self.active_item = value;
    }

    /// Explicit seat-control bitmask, when control differs from owner-only.
    #[must_use]
    #[inline]
    pub const fn controllable_by(&self) -> Option<u16> {
        self.controllable_by
    }

    /// Sets [`Self::controllable_by`].
    ///
    /// For opposing-side redaction, use [`Self::scrub_enemy_fields`] rather than
    /// passing `None`.
    #[inline]
    pub fn set_controllable_by(&mut self, value: Option<u16>) {
        self.controllable_by = value;
    }

    /// Visible host driven by this hidden body's controller during occupancy.
    #[must_use]
    #[inline]
    pub const fn control_host(&self) -> Option<EntityId> {
        self.control_host
    }

    /// Sets [`Self::control_host`].
    ///
    /// For opposing-side redaction, use [`Self::scrub_enemy_fields`] rather than
    /// passing `None`.
    #[inline]
    pub fn set_control_host(&mut self, value: Option<EntityId>) {
        self.control_host = value;
    }

    /// Non-opening mutable access to the active [`Self::control_host`], returning
    /// `None` when unset or when own-side state is absent.
    #[inline]
    pub fn control_host_mut(&mut self) -> Option<&mut EntityId> {
        self.control_host.as_mut()
    }

    /// Who on this unit's own side may currently deny it.
    #[must_use]
    #[inline]
    pub const fn deny(&self) -> Option<&DenyEligibility> {
        self.deny.as_ref()
    }

    /// Sets [`Self::deny`].
    ///
    /// For opposing-side redaction, use [`Self::scrub_enemy_fields`] rather than
    /// passing `None`.
    #[inline]
    pub fn set_deny(&mut self, value: Option<DenyEligibility>) {
        self.deny = value;
    }

    /// Non-opening mutable access to [`Self::deny`], returning `None` when unset
    /// or when own-side state is absent.
    #[inline]
    pub fn deny_mut(&mut self) -> Option<&mut DenyEligibility> {
        self.deny.as_mut()
    }

    /// Removes and returns [`Self::deny`] without initializing own-side state if
    /// absent.
    #[inline]
    pub fn take_deny(&mut self) -> Option<DenyEligibility> {
        self.deny.take()
    }

    /// Keeps only deny issuers matching `keep`, clearing [`Self::deny`] if an
    /// [`DenyEligibility::Only`] list becomes empty.
    ///
    /// Does nothing when own-side state is absent.
    #[inline]
    pub fn retain_deny_issuers(&mut self, mut keep: impl FnMut(EntityId) -> bool) {
        if let Some(DenyEligibility::Only(issuers)) = &mut self.deny {
            issuers.retain(|&id| keep(id));
            if issuers.is_empty() {
                self.deny = None;
            }
        }
    }

    /// Hidden abilities in the unit's book, disclosed to its own side and full views.
    #[must_use]
    #[inline]
    pub fn hidden_abilities(&self) -> &[AbilityView] {
        self.hidden_abilities.as_slice()
    }

    /// Sets [`Self::hidden_abilities`].
    #[inline]
    pub fn set_hidden_abilities(&mut self, value: Vec<AbilityView>) {
        self.hidden_abilities = value;
    }

    /// Non-opening mutable access to [`Self::hidden_abilities`], returning `None`
    /// when own-side state is absent.
    #[inline]
    pub fn hidden_abilities_mut(&mut self) -> Option<&mut Vec<AbilityView>> {
        Some(&mut self.hidden_abilities)
    }

    /// Builder/fixture mutable access to [`Self::hidden_abilities`], initializing
    /// own-side state if absent.
    ///
    /// Post-redaction passes must use [`Self::hidden_abilities_mut`] or
    /// [`Self::truncate_own_buffers`] instead.
    #[inline]
    pub fn open_hidden_abilities_mut(&mut self) -> &mut Vec<AbilityView> {
        &mut self.hidden_abilities
    }

    /// Builder-only opening borrow of the visible abilities slice alongside a
    /// mutable handle to [`Self::hidden_abilities`].
    #[inline]
    pub fn split_abilities_mut(&mut self) -> (&[AbilityView], &mut Vec<AbilityView>) {
        (&self.abilities, &mut self.hidden_abilities)
    }

    /// Truncates own-side variable-length buffers ([`Self::hidden_abilities`] and
    /// [`Self::queue`]) to their protocol wire limits without initializing
    /// own-side state if absent.
    #[inline]
    pub fn truncate_own_buffers(&mut self) {
        use crate::game_limits::{MAX_HIDDEN_ABILITIES, MAX_QUEUED_ORDERS};
        self.hidden_abilities.truncate(MAX_HIDDEN_ABILITIES);
        self.queue.truncate(MAX_QUEUED_ORDERS);
    }

    /// Returns whether every owned buffer on this unit fits its wire limit and
    /// retains only ordinary geometric capacity for recycling.
    #[must_use]
    pub fn buffers_fit(&self) -> bool {
        use crate::game_limits::*;
        recyclable_buffer(&self.abilities, MAX_ABILITY_SLOTS)
            && recyclable_buffer(&self.hidden_abilities, MAX_HIDDEN_ABILITIES)
            && recyclable_buffer(&self.items, HERO_ITEM_SLOTS)
            && recyclable_buffer(&self.effects, MAX_EFFECTS_PER_UNIT)
            && recyclable_buffer(&self.barriers, MAX_BARRIERS_PER_UNIT)
            && recyclable_buffer(&self.queue, MAX_QUEUED_ORDERS)
            && match &self.deny {
                Some(DenyEligibility::Only(issuers)) => {
                    recyclable_buffer(issuers, crate::limits::MAX_DENY_ISSUERS)
                }
                _ => true,
            }
    }

    /// Overwrites `self` with `source`, reusing every top-level `Vec` allocation
    /// on `self` (`abilities`, `hidden_abilities`, `items`, `effects`, `barriers`,
    /// `queue`). [`DenyEligibility::Only`] derives [`Clone`] and therefore clones
    /// its inner issuer `Vec`.
    ///
    /// Struct update syntax copies every `Copy` field so adding a new field
    /// that owns memory produces a compile error here.
    pub fn copy_from(&mut self, source: &Self) {
        let mut abilities = core::mem::take(&mut self.abilities);
        let mut items = core::mem::take(&mut self.items);
        let mut effects = core::mem::take(&mut self.effects);
        let mut barriers = core::mem::take(&mut self.barriers);
        let mut queue = core::mem::take(&mut self.queue);
        let mut hidden_abilities = core::mem::take(&mut self.hidden_abilities);
        let mut deny = core::mem::take(&mut self.deny);
        abilities.clone_from(&source.abilities);
        hidden_abilities.clone_from(&source.hidden_abilities);
        items.clone_from(&source.items);
        effects.clone_from(&source.effects);
        barriers.clone_from(&source.barriers);
        queue.clone_from(&source.queue);
        deny.clone_from(&source.deny);
        *self = Self {
            abilities,
            hidden_abilities,
            items,
            effects,
            barriers,
            queue,
            deny,
            ..*source
        };
    }

    /// Scrubs the fields that only a unit's own side is told for opposing-side
    /// disclosure, delegating rule-dependent ability redaction to `redact_ability`.
    pub fn scrub_enemy_fields(&mut self, mut redact_ability: impl FnMut(&mut AbilityView)) {
        let Self {
            id: _,
            kind: _,
            team,
            pos: _,
            facing: _,
            hp: _,
            max_hp: _,
            mana: _,
            max_mana: _,
            move_speed: _,
            attack_damage: _,
            attack_range: _,
            attack_time: _,
            attack_point: _,
            attack_speed: _,
            armor: _,
            magic_resist: _,
            collision: _,
            bound: _,
            vision_radius,
            true_sight_radius,
            statuses: _,
            attributes: _,
            primary: _,
            hero: _,
            owner: _,
            level: _,
            abilities,
            items,
            effects: _,
            attack_damage_min: _,
            attack_damage_max: _,
            hp_regen: _,
            mana_regen: _,
            town_portal,
            neutral_creep: _,
            cast,
            queue,
            status_resist: _,
            evasion: _,
            seen_by: _,
            hit_health: _,
            vision_grant: _,
            cast_rates: _,
            gathering: _,
            lit_for: _,
            forced: _,
            channel: _,
            creep_tier: _,
            action_phase: _,
            attack_speed_fraction: _,
            ability_layout_epoch,
            active_item,
            controllable_by,
            neutral,
            is_illusion: _,
            model_team_override: _,
            barriers,
            activity: _,
            control_host,
            summoned_by: _,
            template: _,
            objective_ready: _,
            deny,
            hidden_abilities,
        } = self;
        *deny = None;
        hidden_abilities.clear();
        barriers.retain(|barrier| barrier.effect.is_some());
        *vision_radius = None;
        *true_sight_radius = None;
        *controllable_by = None;
        *control_host = None;
        if let Some(neutral) = neutral {
            neutral.clear_own();
        }
        *ability_layout_epoch = 0;
        *active_item = None;
        queue.clear();
        if *team != Team::Neutral {
            *cast = None;
        }
        for ability in abilities {
            redact_ability(ability);
        }
        for item in items.iter_mut().flatten().chain(town_portal) {
            item.clear_own();
        }
    }
}

impl PlayerView {
    /// Experience gathered over the whole match.
    #[must_use]
    #[inline]
    pub const fn xp(&self) -> i32 {
        self.xp
    }

    /// Sets [`Self::xp`].
    #[inline]
    pub fn set_xp(&mut self, value: i32) {
        self.xp = value;
    }

    /// Unspent gold including the reliable share, absent for the opposing team.
    #[must_use]
    #[inline]
    pub const fn gold(&self) -> Option<i32> {
        self.gold
    }

    /// Sets [`Self::gold`].
    #[inline]
    pub fn set_gold(&mut self, value: Option<i32>) {
        self.gold = value;
    }

    /// Six stash slots at the home shop, absent for the opposing team.
    #[must_use]
    #[inline]
    pub fn stash(&self) -> Option<&[Option<ItemView>]> {
        self.stash.as_deref()
    }

    /// Sets [`Self::stash`].
    #[inline]
    pub fn set_stash(&mut self, value: Option<Vec<Option<ItemView>>>) {
        self.stash = value;
    }

    /// Non-opening mutable access to [`Self::stash`], returning `None` when unset
    /// or when own-side state is absent.
    #[inline]
    pub fn stash_mut(&mut self) -> Option<&mut Vec<Option<ItemView>>> {
        self.stash.as_mut()
    }

    /// Removes and returns [`Self::stash`] without initializing own-side state if
    /// absent.
    #[inline]
    pub fn take_stash(&mut self) -> Option<Vec<Option<ItemView>>> {
        self.stash.take()
    }

    /// Fallen hero kit and kill cam, absent while alive or for the opposing team.
    #[must_use]
    #[inline]
    pub const fn kit(&self) -> Option<&Kit> {
        self.kit.as_ref()
    }

    /// Sets [`Self::kit`].
    #[inline]
    pub fn set_kit(&mut self, value: Option<Kit>) {
        self.kit = value;
    }

    /// Non-opening mutable access to [`Self::kit`], returning `None` when unset
    /// or when own-side state is absent.
    #[inline]
    pub fn kit_mut(&mut self) -> Option<&mut Kit> {
        self.kit.as_mut()
    }

    /// Last hits and denies, absent for the opposing team.
    #[must_use]
    #[inline]
    pub const fn creep_score(&self) -> Option<CreepScore> {
        self.creep_score
    }

    /// Sets [`Self::creep_score`].
    #[inline]
    pub fn set_creep_score(&mut self, value: Option<CreepScore>) {
        self.creep_score = value;
    }

    /// Backpack grace history, absent for the opposing team.
    #[must_use]
    #[inline]
    pub const fn backpack(&self) -> Option<BackpackView> {
        self.backpack
    }

    /// Sets [`Self::backpack`].
    #[inline]
    pub fn set_backpack(&mut self, value: Option<BackpackView>) {
        self.backpack = value;
    }

    /// Buyback cost, readiness, and penalty, absent for the opposing team.
    #[must_use]
    #[inline]
    pub const fn buyback(&self) -> Option<BuybackView> {
        self.buyback
    }

    /// Sets [`Self::buyback`].
    #[inline]
    pub fn set_buyback(&mut self, value: Option<BuybackView>) {
        self.buyback = value;
    }

    /// Consumed hero upgrades, absent for the opposing team.
    #[must_use]
    #[inline]
    pub const fn upgrades(&self) -> Option<HeroUpgrades> {
        self.upgrades
    }

    /// Sets [`Self::upgrades`].
    #[inline]
    pub fn set_upgrades(&mut self, value: Option<HeroUpgrades>) {
        self.upgrades = value;
    }

    /// Effective Scepter upgrade flag, absent for the opposing team.
    #[must_use]
    #[inline]
    pub const fn scepter_active(&self) -> Option<bool> {
        self.scepter_active
    }

    /// Sets [`Self::scepter_active`].
    #[inline]
    pub fn set_scepter_active(&mut self, value: Option<bool>) {
        self.scepter_active = value;
    }

    /// Current net worth, absent for the opposing team.
    #[must_use]
    #[inline]
    pub const fn current_net_worth(&self) -> Option<i32> {
        self.current_net_worth
    }

    /// Sets [`Self::current_net_worth`].
    #[inline]
    pub fn set_current_net_worth(&mut self, value: Option<i32>) {
        self.current_net_worth = value;
    }

    /// Dead courier's carried items, absent while alive, without a courier, or for opponents.
    #[must_use]
    #[inline]
    pub fn courier_bag(&self) -> Option<&[Option<ItemView>]> {
        self.courier_bag.as_deref()
    }

    /// Sets [`Self::courier_bag`].
    #[inline]
    pub fn set_courier_bag(&mut self, value: Option<Vec<Option<ItemView>>>) {
        self.courier_bag = value;
    }

    /// Non-opening mutable access to [`Self::courier_bag`], returning `None` when
    /// unset or when own-side state is absent.
    #[inline]
    pub fn courier_bag_mut(&mut self) -> Option<&mut Vec<Option<ItemView>>> {
        self.courier_bag.as_mut()
    }

    /// Ticks remaining before the seat's dead courier respawns.
    #[must_use]
    #[inline]
    pub const fn courier_respawn_left(&self) -> Option<Ticks> {
        self.courier_respawn_left
    }

    /// Sets [`Self::courier_respawn_left`].
    #[inline]
    pub fn set_courier_respawn_left(&mut self, value: Option<Ticks>) {
        self.courier_respawn_left = value;
    }

    /// Reliable share of [`Self::gold`], absent on the opposing side.
    #[must_use]
    #[inline]
    pub const fn reliable_gold(&self) -> Option<i32> {
        self.reliable_gold
    }

    /// Sets [`Self::reliable_gold`].
    #[inline]
    pub fn set_reliable_gold(&mut self, value: Option<i32>) {
        self.reliable_gold = value;
    }

    /// Projected respawn wait on a hero death right now, absent for opponents.
    #[must_use]
    #[inline]
    pub const fn death_time(&self) -> Option<Ticks> {
        self.death_time
    }

    /// Sets [`Self::death_time`].
    #[inline]
    pub fn set_death_time(&mut self, value: Option<Ticks>) {
        self.death_time = value;
    }

    /// Private Madstone balance and current neutral crafting offer.
    #[must_use]
    #[inline]
    pub const fn neutral_offer(&self) -> Option<&NeutralOfferView> {
        self.neutral_offer.as_ref()
    }

    /// Sets [`Self::neutral_offer`].
    #[inline]
    pub fn set_neutral_offer(&mut self, value: Option<NeutralOfferView>) {
        self.neutral_offer = value;
    }

    /// Non-opening mutable access to [`Self::neutral_offer`], returning `None`
    /// when unset or when own-side state is absent.
    #[inline]
    pub fn neutral_offer_mut(&mut self) -> Option<&mut NeutralOfferView> {
        self.neutral_offer.as_mut()
    }

    /// Removes and returns [`Self::neutral_offer`] without initializing own-side
    /// state if absent.
    #[inline]
    pub fn take_neutral_offer(&mut self) -> Option<NeutralOfferView> {
        self.neutral_offer.take()
    }

    /// Returns whether every owned buffer on this player fits its wire limit and
    /// retains only ordinary geometric capacity for recycling.
    #[must_use]
    pub fn buffers_fit(&self) -> bool {
        use crate::game_limits::*;
        self.stash
            .as_ref()
            .is_none_or(|stash| recyclable_buffer(stash, STASH_SLOTS))
            && self
                .courier_bag
                .as_ref()
                .is_none_or(|bag| recyclable_buffer(bag, COURIER_ITEM_SLOTS))
            && self.kit.as_ref().is_none_or(|kit| {
                recyclable_buffer(&kit.abilities, MAX_ABILITY_SLOTS)
                    && recyclable_buffer(&kit.items, HERO_ITEM_SLOTS)
            })
            && self.neutral_offer.as_ref().is_none_or(|offer| {
                recyclable_buffer(&offer.artifacts, MAX_NEUTRAL_ARTIFACTS)
                    && recyclable_buffer(&offer.enchantments, MAX_NEUTRAL_ENCHANTMENTS)
            })
    }
}
