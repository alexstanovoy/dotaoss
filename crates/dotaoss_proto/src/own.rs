//! Accessors, zero-allocation `clone_from`, and single-line `own = None` fog redaction for
//! Protocol v2 view types.
//!
//! Keeping these implementations in their own module leaves [`view`](crate::view) free of
//! extra `impl` blocks.

use crate::{
    AbilityView, BackpackView, BuybackView, CastRates, CooldownView, CourierView, CreepScore,
    DeathRecap, DenyEligibility, Disassembly, EntityId, Fixed, HeroUpgrades, ItemSlot, ItemView,
    Kit, NeutralEquipmentView, NeutralOfferView, Order, OwnAbilityView, OwnItemView,
    OwnNeutralView, OwnPlayerView, OwnUnitView, PlayerView, RecapRow, StatPanelView, Ticks,
    UnitView,
};

/// Only retain bounded allocations, with room for ordinary geometric `Vec` growth.
#[must_use]
#[inline]
pub fn recyclable_buffer<T>(buffer: &Vec<T>, limit: usize) -> bool {
    buffer.len() <= limit
        && (core::mem::size_of::<T>() == 0 || buffer.capacity() <= limit.max(2).saturating_mul(2))
}

/// Exhaustive visibility classification for [`LaterFact`](crate::LaterFact) entries during
/// team-POV projection.
///
/// Every variant added to [`LaterFact`](crate::LaterFact) must map into this enum without a
/// wildcard `_`, forcing its fog-of-war audience to be declared at compile time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LaterFactAudience {
    /// Never delivered to any team view (reserved placeholder).
    Drop,
    /// Disclosed only in fogless spectator/replay snapshots; stripped from every team view.
    SpectatorOnly,
    /// Public to both teams regardless of fog.
    Public,
    /// Disclosed only to the named team.
    Team(crate::Team),
    /// Disclosed only to teams that see the named world point.
    Point(crate::Vec2),
    /// Disclosed only to teams that see the named unit and, when present, the secondary unit.
    Units(EntityId, Option<EntityId>),
}

impl crate::LaterFact {
    /// Visibility audience of this post-freeze fact. Matched without `_` so any newly appended
    /// variant must declare its fog-of-war audience before `dotaoss_proto` compiles.
    #[must_use]
    pub const fn audience(&self) -> LaterFactAudience {
        match *self {
            Self::Reserved => LaterFactAudience::Drop,
            Self::ChannelTotal {
                unit, resisted_by, ..
            } => LaterFactAudience::Units(unit, resisted_by),
            Self::AoeBonus { team, .. } => LaterFactAudience::Team(team),
            Self::ExtraTeleport(_) => LaterFactAudience::SpectatorOnly,
        }
    }
}

impl CastRates {
    /// Nominal 1.0x rates (10 000 basis points each).
    pub const NOMINAL: Self = Self {
        cooldown_bp: 10_000,
        item_cooldown_bp: 10_000,
        mana_cost_bp: 10_000,
    };

    #[must_use]
    #[inline]
    pub const fn is_nominal(self) -> bool {
        self.cooldown_bp == 10_000 && self.item_cooldown_bp == 10_000 && self.mana_cost_bp == 10_000
    }
}

impl Default for CastRates {
    #[inline]
    fn default() -> Self {
        Self::NOMINAL
    }
}

impl Clone for RecapRow {
    fn clone(&self) -> Self {
        let Self {
            attacker,
            attack,
            entries,
            total,
        } = self;
        Self {
            attacker: *attacker,
            attack: *attack,
            entries: entries.clone(),
            total: *total,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        let Self {
            attacker,
            attack,
            entries,
            total,
        } = source;
        self.attacker = *attacker;
        self.attack = *attack;
        self.entries.clone_from(entries);
        self.total = *total;
    }
}

impl Clone for DeathRecap {
    fn clone(&self) -> Self {
        let Self {
            fell_at,
            killer,
            rows,
            physical,
            magical,
            pure,
            total,
        } = self;
        Self {
            fell_at: *fell_at,
            killer: *killer,
            rows: rows.clone(),
            physical: *physical,
            magical: *magical,
            pure: *pure,
            total: *total,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        let Self {
            fell_at,
            killer,
            rows,
            physical,
            magical,
            pure,
            total,
        } = source;
        self.fell_at = *fell_at;
        self.killer = *killer;
        self.rows.clone_from(rows);
        self.physical = *physical;
        self.magical = *magical;
        self.pure = *pure;
        self.total = *total;
    }
}

impl Clone for Kit {
    fn clone(&self) -> Self {
        let Self {
            abilities,
            items,
            town_portal,
            sellable_slots,
            reincarnating,
            neutral,
            max_hp,
            max_mana,
            recap,
        } = self;
        Self {
            abilities: abilities.clone(),
            items: items.clone(),
            town_portal: *town_portal,
            sellable_slots: *sellable_slots,
            reincarnating: *reincarnating,
            neutral: *neutral,
            max_hp: *max_hp,
            max_mana: *max_mana,
            recap: recap.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        let Self {
            abilities,
            items,
            town_portal,
            sellable_slots,
            reincarnating,
            neutral,
            max_hp,
            max_mana,
            recap,
        } = source;
        self.abilities.clone_from(abilities);
        self.items.clone_from(items);
        self.town_portal = *town_portal;
        self.sellable_slots = *sellable_slots;
        self.reincarnating = *reincarnating;
        self.neutral = *neutral;
        self.max_hp = *max_hp;
        self.max_mana = *max_mana;
        self.recap.clone_from(recap);
    }
}

impl Clone for NeutralOfferView {
    fn clone(&self) -> Self {
        let Self {
            tier,
            madstone,
            madstone_cap,
            crafted_tier,
            recrafts,
            offer_tier,
            craft_cost,
            artifacts,
            enchantments,
            selected_artifact,
            selected_enchantment,
        } = self;
        Self {
            tier: *tier,
            madstone: *madstone,
            madstone_cap: *madstone_cap,
            crafted_tier: *crafted_tier,
            recrafts: *recrafts,
            offer_tier: *offer_tier,
            craft_cost: *craft_cost,
            artifacts: artifacts.clone(),
            enchantments: enchantments.clone(),
            selected_artifact: *selected_artifact,
            selected_enchantment: *selected_enchantment,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        let Self {
            tier,
            madstone,
            madstone_cap,
            crafted_tier,
            recrafts,
            offer_tier,
            craft_cost,
            artifacts,
            enchantments,
            selected_artifact,
            selected_enchantment,
        } = source;
        self.tier = *tier;
        self.madstone = *madstone;
        self.madstone_cap = *madstone_cap;
        self.crafted_tier = *crafted_tier;
        self.recrafts = *recrafts;
        self.offer_tier = *offer_tier;
        self.craft_cost = *craft_cost;
        self.artifacts.clone_from(artifacts);
        self.enchantments.clone_from(enchantments);
        self.selected_artifact = *selected_artifact;
        self.selected_enchantment = *selected_enchantment;
    }
}

impl Clone for OwnUnitView {
    fn clone(&self) -> Self {
        let Self {
            vision_radius,
            true_sight_radius,
            queue,
            hidden_abilities,
            ability_layout_epoch,
            active_item,
            controllable_by,
            deny,
            rates,
            panel,
            courier,
        } = self;
        Self {
            vision_radius: *vision_radius,
            true_sight_radius: *true_sight_radius,
            queue: queue.clone(),
            hidden_abilities: hidden_abilities.clone(),
            ability_layout_epoch: *ability_layout_epoch,
            active_item: *active_item,
            controllable_by: *controllable_by,
            deny: deny.clone(),
            rates: *rates,
            panel: *panel,
            courier: *courier,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        let Self {
            vision_radius,
            true_sight_radius,
            queue,
            hidden_abilities,
            ability_layout_epoch,
            active_item,
            controllable_by,
            deny,
            rates,
            panel,
            courier,
        } = source;
        self.vision_radius = *vision_radius;
        self.true_sight_radius = *true_sight_radius;
        self.queue.clone_from(queue);
        self.hidden_abilities.clone_from(hidden_abilities);
        self.ability_layout_epoch = *ability_layout_epoch;
        self.active_item = *active_item;
        self.controllable_by = *controllable_by;
        match (&mut self.deny, deny) {
            (Some(DenyEligibility::Only(dst)), Some(DenyEligibility::Only(src))) => {
                dst.clone_from(src);
            }
            (dst, src) => dst.clone_from(src),
        }
        self.rates = *rates;
        self.panel = *panel;
        self.courier = *courier;
    }
}

impl Clone for OwnPlayerView {
    fn clone(&self) -> Self {
        let Self {
            xp,
            gold,
            reliable_gold,
            net_worth,
            creep_score,
            buyback,
            backpack,
            upgrades,
            stash,
            kit,
            kit_mana,
            courier_bag,
            courier_respawn_left,
            neutral_offers,
        } = self;
        Self {
            xp: *xp,
            gold: *gold,
            reliable_gold: *reliable_gold,
            net_worth: *net_worth,
            creep_score: *creep_score,
            buyback: *buyback,
            backpack: *backpack,
            upgrades: *upgrades,
            stash: stash.clone(),
            kit: kit.clone(),
            kit_mana: *kit_mana,
            courier_bag: courier_bag.clone(),
            courier_respawn_left: *courier_respawn_left,
            neutral_offers: neutral_offers.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        let Self {
            xp,
            gold,
            reliable_gold,
            net_worth,
            creep_score,
            buyback,
            backpack,
            upgrades,
            stash,
            kit,
            kit_mana,
            courier_bag,
            courier_respawn_left,
            neutral_offers,
        } = source;
        self.xp = *xp;
        self.gold = *gold;
        self.reliable_gold = *reliable_gold;
        self.net_worth = *net_worth;
        self.creep_score = *creep_score;
        self.buyback = *buyback;
        self.backpack = *backpack;
        self.upgrades = *upgrades;
        match (&mut self.stash, stash) {
            (Some(dst), Some(src)) => dst.clone_from(src),
            (dst, src) => dst.clone_from(src),
        }
        self.kit.clone_from(kit);
        self.kit_mana = *kit_mana;
        match (&mut self.courier_bag, courier_bag) {
            (Some(dst), Some(src)) => dst.clone_from(src),
            (dst, src) => dst.clone_from(src),
        }
        self.courier_respawn_left = *courier_respawn_left;
        self.neutral_offers.clone_from(neutral_offers);
    }
}

impl AbilityView {
    #[inline]
    pub fn own_mut(&mut self) -> &mut OwnAbilityView {
        self.own.get_or_insert_default()
    }

    #[must_use]
    #[inline]
    pub const fn cooldown(&self) -> Option<CooldownView> {
        match self.own {
            Some(own) => own.cooldown,
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn cooldown_left(&self) -> Ticks {
        match self.cooldown() {
            Some(cd) => cd.left,
            None => Ticks::ZERO,
        }
    }

    #[inline]
    pub fn set_cooldown(&mut self, value: Option<CooldownView>) {
        self.own_mut().cooldown = value;
    }

    #[inline]
    pub fn set_cooldown_left(&mut self, value: Ticks) {
        let own = self.own_mut();
        own.cooldown = if value.is_zero() {
            None
        } else {
            let total = own
                .cooldown
                .map_or(value, |cd| Ticks::new(cd.total.count().max(value.count())));
            Some(CooldownView { left: value, total })
        };
    }

    #[must_use]
    #[inline]
    pub const fn mana_cost(&self) -> Option<i32> {
        match self.own {
            Some(own) => Some(own.mana_cost),
            None => None,
        }
    }

    #[inline]
    pub fn set_mana_cost(&mut self, value: Option<i32>) {
        if let Some(cost) = value {
            self.own_mut().mana_cost = cost;
        } else if let Some(own) = &mut self.own {
            own.mana_cost = 0;
        }
    }

    /// Effective cast reach in whole world units (`Some(0)` for global / no-target abilities),
    /// or `None` when `self.own` is withheld on an opposing unit.
    #[must_use]
    #[inline]
    pub const fn range(&self) -> Option<i32> {
        match self.own {
            Some(own) => own.range,
            None => None,
        }
    }

    #[inline]
    pub fn set_range(&mut self, value: Option<i32>) {
        self.own_mut().range = value;
    }

    #[must_use]
    #[inline]
    pub const fn learnable(&self) -> Option<bool> {
        match self.own {
            Some(own) => Some(own.learnable),
            None => None,
        }
    }

    #[inline]
    pub fn set_learnable(&mut self, value: Option<bool>) {
        if let Some(v) = value {
            self.own_mut().learnable = v;
        } else if let Some(own) = &mut self.own {
            own.learnable = false;
        }
    }

    #[must_use]
    #[inline]
    pub const fn charges(&self) -> u8 {
        match self.own {
            Some(own) => own.charges,
            None => 0,
        }
    }

    #[inline]
    pub fn set_charges(&mut self, value: u8) {
        self.own_mut().charges = value;
    }

    #[must_use]
    #[inline]
    pub const fn charge_restore(&self) -> Option<CooldownView> {
        match self.own {
            Some(own) => own.charge_restore,
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn charge_restore_left(&self) -> Ticks {
        match self.charge_restore() {
            Some(cd) => cd.left,
            None => Ticks::ZERO,
        }
    }

    #[inline]
    pub fn set_charge_restore_left(&mut self, value: Ticks) {
        let own = self.own_mut();
        own.charge_restore = if value.is_zero() {
            None
        } else {
            let total = own
                .charge_restore
                .map_or(value, |cd| Ticks::new(cd.total.count().max(value.count())));
            Some(CooldownView { left: value, total })
        };
    }

    #[must_use]
    #[inline]
    pub const fn enabled(&self) -> Option<bool> {
        match self.own {
            Some(own) => Some(own.enabled),
            None => None,
        }
    }

    #[inline]
    pub fn set_enabled(&mut self, value: Option<bool>) {
        if let Some(v) = value {
            self.own_mut().enabled = v;
        } else if let Some(own) = &mut self.own {
            own.enabled = false;
        }
    }
}

impl ItemView {
    #[inline]
    pub fn own_mut(&mut self) -> &mut OwnItemView {
        self.own.get_or_insert_default()
    }

    #[must_use]
    #[inline]
    pub const fn cooldown(&self) -> Option<CooldownView> {
        match self.own {
            Some(own) => own.cooldown,
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn cooldown_left(&self) -> Ticks {
        match self.cooldown() {
            Some(cd) => cd.left,
            None => Ticks::ZERO,
        }
    }

    #[inline]
    pub fn set_cooldown(&mut self, value: Option<CooldownView>) {
        self.own_mut().cooldown = value;
    }

    #[inline]
    pub fn set_cooldown_left(&mut self, value: Ticks) {
        let own = self.own_mut();
        own.cooldown = if value.is_zero() {
            None
        } else {
            let total = own
                .cooldown
                .map_or(value, |cd| Ticks::new(cd.total.count().max(value.count())));
            Some(CooldownView { left: value, total })
        };
    }

    #[must_use]
    #[inline]
    pub const fn mute_left(&self) -> Ticks {
        match self.own {
            Some(own) => own.mute_left,
            None => Ticks::ZERO,
        }
    }

    #[inline]
    pub fn set_mute_left(&mut self, value: Ticks) {
        self.own_mut().mute_left = value;
    }

    #[must_use]
    #[inline]
    pub const fn mana_cost(&self) -> i32 {
        match self.own {
            Some(own) => own.mana_cost,
            None => 0,
        }
    }

    #[inline]
    pub fn set_mana_cost(&mut self, value: i32) {
        self.own_mut().mana_cost = value;
    }

    /// Effective cast reach in whole world units (`Some(0)` for global / no-target items),
    /// or `None` when `self.own` is withheld on an opposing unit.
    #[must_use]
    #[inline]
    pub const fn range(&self) -> Option<i32> {
        match self.own {
            Some(own) => own.range,
            None => None,
        }
    }

    #[inline]
    pub fn set_range(&mut self, value: Option<i32>) {
        self.own_mut().range = value;
    }

    #[must_use]
    #[inline]
    pub const fn recharge_left(&self) -> Ticks {
        match self.own {
            Some(own) => own.recharge_left,
            None => Ticks::ZERO,
        }
    }

    #[inline]
    pub fn set_recharge_left(&mut self, value: Ticks) {
        self.own_mut().recharge_left = value;
    }

    #[must_use]
    #[inline]
    pub const fn selling(&self) -> Option<bool> {
        match self.own {
            Some(own) => Some(own.selling),
            None => None,
        }
    }

    #[inline]
    pub fn set_selling(&mut self, value: Option<bool>) {
        if let Some(v) = value {
            self.own_mut().selling = v;
        } else if let Some(own) = &mut self.own {
            own.selling = false;
        }
    }

    #[must_use]
    #[inline]
    pub const fn locked(&self) -> Option<bool> {
        match self.own {
            Some(own) => Some(own.locked),
            None => None,
        }
    }

    #[inline]
    pub fn set_locked(&mut self, value: Option<bool>) {
        if let Some(v) = value {
            self.own_mut().locked = v;
        } else if let Some(own) = &mut self.own {
            own.locked = false;
        }
    }

    #[must_use]
    #[inline]
    pub const fn disassembly(&self) -> Option<Disassembly> {
        match self.own {
            Some(own) => own.disassembly,
            None => None,
        }
    }

    #[inline]
    pub fn set_disassembly(&mut self, value: Option<Disassembly>) {
        if let Some(own) = &mut self.own {
            own.disassembly = value;
        } else if value.is_some() {
            self.own_mut().disassembly = value;
        }
    }

    #[must_use]
    #[inline]
    pub const fn sell_price(&self) -> Option<i32> {
        match self.own {
            Some(own) => own.sell_price,
            None => None,
        }
    }

    #[inline]
    pub fn set_sell_price(&mut self, value: Option<i32>) {
        if let Some(own) = &mut self.own {
            own.sell_price = value;
        } else if value.is_some() {
            self.own_mut().sell_price = value;
        }
    }

    #[must_use]
    #[inline]
    pub const fn rune_left(&self) -> Option<Ticks> {
        match self.own {
            Some(own) => own.rune_left,
            None => None,
        }
    }
}

impl NeutralEquipmentView {
    #[inline]
    pub fn own_mut(&mut self) -> &mut OwnNeutralView {
        self.own.get_or_insert_default()
    }

    #[must_use]
    #[inline]
    pub const fn cooldown(&self) -> Option<CooldownView> {
        match self.own {
            Some(own) => own.cooldown,
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn cooldown_left(&self) -> Ticks {
        match self.cooldown() {
            Some(cd) => cd.left,
            None => Ticks::ZERO,
        }
    }

    #[inline]
    pub fn set_cooldown(&mut self, value: Option<CooldownView>) {
        self.own_mut().cooldown = value;
    }

    #[inline]
    pub fn set_cooldown_left(&mut self, value: Ticks) {
        let own = self.own_mut();
        own.cooldown = if value.is_zero() {
            None
        } else {
            let total = own
                .cooldown
                .map_or(value, |cd| Ticks::new(cd.total.count().max(value.count())));
            Some(CooldownView { left: value, total })
        };
    }

    #[must_use]
    #[inline]
    pub const fn mana_cost(&self) -> Option<i32> {
        match self.own {
            Some(own) => Some(own.mana_cost),
            None => None,
        }
    }

    #[inline]
    pub fn set_mana_cost(&mut self, value: Option<i32>) {
        if let Some(v) = value {
            self.own_mut().mana_cost = v;
        } else if let Some(own) = &mut self.own {
            own.mana_cost = 0;
        }
    }

    #[must_use]
    #[inline]
    pub const fn range(&self) -> Option<i32> {
        match self.own {
            Some(own) => own.range,
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn on(&self) -> Option<bool> {
        match self.own {
            Some(own) => own.on,
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn active(&self) -> bool {
        matches!(self.on(), Some(true))
    }

    #[inline]
    pub fn set_active(&mut self, value: bool) {
        self.own_mut().on = Some(value);
    }

    #[must_use]
    #[inline]
    pub const fn crafted_tier(&self) -> Option<u8> {
        match self.own {
            Some(own) => own.crafted_tier,
            None => None,
        }
    }
}

impl Clone for UnitView {
    fn clone(&self) -> Self {
        Self {
            abilities: self.abilities.clone(),
            items: self.items.clone(),
            effects: self.effects.clone(),
            barriers: self.barriers.clone(),
            own: self.own.clone(),
            ..*self
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.copy_from(source);
    }
}

impl Clone for PlayerView {
    fn clone(&self) -> Self {
        Self {
            own: self.own.clone(),
            ..*self
        }
    }

    fn clone_from(&mut self, source: &Self) {
        let mut own = core::mem::take(&mut self.own);
        match (&mut own, &source.own) {
            (Some(dst), Some(src)) => dst.clone_from(src),
            (dst, src) => dst.clone_from(src),
        }
        *self = Self { own, ..*source };
    }
}

impl UnitView {
    /// Opens and returns a mutable reference to own-side unit state.
    #[inline]
    pub fn own_mut(&mut self) -> &mut OwnUnitView {
        self.own.get_or_insert_default()
    }

    #[must_use]
    #[inline]
    pub const fn vision_radius(&self) -> Option<Fixed> {
        match &self.own {
            Some(own) => Some(own.vision_radius),
            None => None,
        }
    }

    #[inline]
    pub fn set_vision_radius(&mut self, value: Option<Fixed>) {
        if let Some(v) = value {
            self.own_mut().vision_radius = v;
        } else if let Some(own) = &mut self.own {
            own.vision_radius = Fixed::ZERO;
        }
    }

    #[must_use]
    #[inline]
    pub const fn true_sight_radius(&self) -> Option<Fixed> {
        match &self.own {
            Some(own) => Some(own.true_sight_radius),
            None => None,
        }
    }

    #[inline]
    pub fn set_true_sight_radius(&mut self, value: Option<Fixed>) {
        if let Some(v) = value {
            self.own_mut().true_sight_radius = v;
        } else if let Some(own) = &mut self.own {
            own.true_sight_radius = Fixed::ZERO;
        }
    }

    #[must_use]
    #[inline]
    pub fn queue(&self) -> &[Order] {
        match &self.own {
            Some(own) => own.queue.as_slice(),
            None => &[],
        }
    }

    #[inline]
    pub fn set_queue(&mut self, value: Vec<Order>) {
        if let Some(own) = &mut self.own {
            own.queue = value;
        } else if !value.is_empty() {
            self.own_mut().queue = value;
        }
    }

    #[inline]
    pub fn queue_mut(&mut self) -> Option<&mut Vec<Order>> {
        self.own.as_mut().map(|own| &mut own.queue)
    }

    #[inline]
    pub fn open_queue_mut(&mut self) -> &mut Vec<Order> {
        &mut self.own_mut().queue
    }

    #[must_use]
    #[inline]
    pub const fn rates(&self) -> Option<CastRates> {
        match &self.own {
            Some(own) => Some(own.rates),
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn cast_rates(&self) -> Option<(i32, i32)> {
        match &self.own {
            Some(own) if !own.rates.is_nominal() => {
                Some((own.rates.cooldown_bp, own.rates.mana_cost_bp))
            }
            _ => None,
        }
    }

    #[inline]
    pub fn set_rates(&mut self, value: CastRates) {
        self.own_mut().rates = value;
    }

    #[must_use]
    #[inline]
    pub const fn panel(&self) -> Option<&StatPanelView> {
        match &self.own {
            Some(own) => own.panel.as_ref(),
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn courier(&self) -> Option<CourierView> {
        match &self.own {
            Some(own) => own.courier,
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn ability_layout_epoch(&self) -> u32 {
        match &self.own {
            Some(own) => own.ability_layout_epoch,
            None => 0,
        }
    }

    #[inline]
    pub fn set_ability_layout_epoch(&mut self, value: u32) {
        if let Some(own) = &mut self.own {
            own.ability_layout_epoch = value;
        } else if value != 0 {
            self.own_mut().ability_layout_epoch = value;
        }
    }

    #[must_use]
    #[inline]
    pub const fn active_item(&self) -> Option<ItemSlot> {
        match &self.own {
            Some(own) => own.active_item,
            None => None,
        }
    }

    #[inline]
    pub fn set_active_item(&mut self, value: Option<ItemSlot>) {
        if let Some(own) = &mut self.own {
            own.active_item = value;
        } else if value.is_some() {
            self.own_mut().active_item = value;
        }
    }

    #[must_use]
    #[inline]
    pub const fn controllable_by(&self) -> Option<u16> {
        match &self.own {
            Some(own) => own.controllable_by,
            None => None,
        }
    }

    #[inline]
    pub fn set_controllable_by(&mut self, value: Option<u16>) {
        if let Some(own) = &mut self.own {
            own.controllable_by = value;
        } else if value.is_some() {
            self.own_mut().controllable_by = value;
        }
    }

    #[must_use]
    #[inline]
    pub const fn deny(&self) -> Option<&DenyEligibility> {
        match &self.own {
            Some(own) => own.deny.as_ref(),
            None => None,
        }
    }

    #[inline]
    pub fn set_deny(&mut self, value: Option<DenyEligibility>) {
        if let Some(own) = &mut self.own {
            own.deny = value;
        } else if value.is_some() {
            self.own_mut().deny = value;
        }
    }

    #[inline]
    pub fn deny_mut(&mut self) -> Option<&mut DenyEligibility> {
        self.own.as_mut().and_then(|own| own.deny.as_mut())
    }

    #[inline]
    pub fn take_deny(&mut self) -> Option<DenyEligibility> {
        self.own.as_mut().and_then(|own| own.deny.take())
    }

    #[inline]
    pub fn retain_deny_issuers(&mut self, mut keep: impl FnMut(EntityId) -> bool) {
        if let Some(own) = &mut self.own
            && let Some(DenyEligibility::Only(issuers)) = &mut own.deny
        {
            issuers.retain(|&id| keep(id));
            if issuers.is_empty() {
                own.deny = None;
            }
        }
    }

    #[must_use]
    #[inline]
    pub fn hidden_abilities(&self) -> &[AbilityView] {
        match &self.own {
            Some(own) => own.hidden_abilities.as_slice(),
            None => &[],
        }
    }

    #[inline]
    pub fn set_hidden_abilities(&mut self, value: Vec<AbilityView>) {
        if let Some(own) = &mut self.own {
            own.hidden_abilities = value;
        } else if !value.is_empty() {
            self.own_mut().hidden_abilities = value;
        }
    }

    #[inline]
    pub fn hidden_abilities_mut(&mut self) -> Option<&mut Vec<AbilityView>> {
        self.own.as_mut().map(|own| &mut own.hidden_abilities)
    }

    #[inline]
    pub fn open_hidden_abilities_mut(&mut self) -> &mut Vec<AbilityView> {
        &mut self.own_mut().hidden_abilities
    }

    #[inline]
    pub fn split_abilities_mut(&mut self) -> (&[AbilityView], &mut Vec<AbilityView>) {
        let own = self.own.get_or_insert_default();
        (&self.abilities, &mut own.hidden_abilities)
    }

    #[inline]
    pub fn truncate_own_buffers(&mut self) {
        use crate::game_limits::{MAX_HIDDEN_ABILITIES, MAX_QUEUED_ORDERS};
        if let Some(own) = &mut self.own {
            own.hidden_abilities.truncate(MAX_HIDDEN_ABILITIES);
            own.queue.truncate(MAX_QUEUED_ORDERS);
        }
    }

    #[must_use]
    pub fn buffers_fit(&self) -> bool {
        use crate::game_limits::*;
        recyclable_buffer(&self.abilities, MAX_ABILITY_SLOTS)
            && recyclable_buffer(&self.items, HERO_ITEM_SLOTS)
            && recyclable_buffer(&self.effects, MAX_EFFECTS_PER_UNIT)
            && recyclable_buffer(&self.barriers, MAX_BARRIERS_PER_UNIT)
            && self.own.as_ref().is_none_or(|own| {
                recyclable_buffer(&own.hidden_abilities, MAX_HIDDEN_ABILITIES)
                    && recyclable_buffer(&own.queue, MAX_QUEUED_ORDERS)
                    && match &own.deny {
                        Some(DenyEligibility::Only(issuers)) => {
                            recyclable_buffer(issuers, crate::limits::MAX_DENY_ISSUERS)
                        }
                        _ => true,
                    }
            })
    }

    /// Overwrites `self` with `source`, reusing every owned `Vec` allocation on `self`
    /// (including `queue`, `hidden_abilities`, and `deny` inside `own`).
    pub fn copy_from(&mut self, source: &Self) {
        let mut abilities = core::mem::take(&mut self.abilities);
        let mut items = core::mem::take(&mut self.items);
        let mut effects = core::mem::take(&mut self.effects);
        let mut barriers = core::mem::take(&mut self.barriers);
        let mut own = core::mem::take(&mut self.own);
        abilities.clone_from(&source.abilities);
        items.clone_from(&source.items);
        effects.clone_from(&source.effects);
        barriers.clone_from(&source.barriers);
        match (&mut own, &source.own) {
            (Some(dst), Some(src)) => dst.clone_from(src),
            (dst, src) => dst.clone_from(src),
        }
        *self = Self {
            abilities,
            items,
            effects,
            barriers,
            own,
            ..*source
        };
    }

    /// Single-line `own = None` fog redaction for opposing-side units, plus public-bar ability
    /// scrubbing (`level = None`, non-public toggles off) and barrier filtering.
    pub fn scrub_enemy_fields(&mut self, mut redact_ability: impl FnMut(&mut AbilityView)) {
        self.own = None;
        self.barriers.retain(|barrier| barrier.effect.is_some());
        if let Some(neutral) = &mut self.neutral {
            neutral.own = None;
        }
        for ability in &mut self.abilities {
            ability.own = None;
            redact_ability(ability);
        }
        for item in self.items.iter_mut().flatten().chain(&mut self.town_portal) {
            item.own = None;
        }
    }
}

impl PlayerView {
    #[inline]
    pub fn own_mut(&mut self) -> &mut OwnPlayerView {
        self.own.get_or_insert_default()
    }

    #[must_use]
    #[inline]
    pub const fn xp(&self) -> i32 {
        match &self.own {
            Some(own) => own.xp,
            None => 0,
        }
    }

    #[inline]
    pub fn set_xp(&mut self, value: i32) {
        self.own_mut().xp = value;
    }

    #[must_use]
    #[inline]
    pub const fn gold(&self) -> Option<i32> {
        match &self.own {
            Some(own) => Some(own.gold),
            None => None,
        }
    }

    #[inline]
    pub fn set_gold(&mut self, value: Option<i32>) {
        if let Some(v) = value {
            self.own_mut().gold = v;
        } else if let Some(own) = &mut self.own {
            own.gold = 0;
        }
    }

    #[must_use]
    #[inline]
    pub fn stash(&self) -> Option<&[Option<ItemView>]> {
        self.own.as_ref().and_then(|own| own.stash.as_deref())
    }

    #[inline]
    pub fn set_stash(&mut self, value: Option<Vec<Option<ItemView>>>) {
        if let Some(own) = &mut self.own {
            own.stash = value;
        } else if value.is_some() {
            self.own_mut().stash = value;
        }
    }

    #[inline]
    pub fn stash_mut(&mut self) -> Option<&mut Vec<Option<ItemView>>> {
        self.own.as_mut().and_then(|own| own.stash.as_mut())
    }

    #[inline]
    pub fn take_stash(&mut self) -> Option<Vec<Option<ItemView>>> {
        self.own.as_mut().and_then(|own| own.stash.take())
    }

    #[must_use]
    #[inline]
    pub const fn kit(&self) -> Option<&Kit> {
        match &self.own {
            Some(own) => own.kit.as_ref(),
            None => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn kit_mana(&self) -> Option<i32> {
        match &self.own {
            Some(own) => own.kit_mana,
            None => None,
        }
    }

    #[inline]
    pub fn set_kit(&mut self, value: Option<Kit>) {
        if let Some(own) = &mut self.own {
            own.kit = value;
        } else if value.is_some() {
            self.own_mut().kit = value;
        }
    }

    #[inline]
    pub fn kit_mut(&mut self) -> Option<&mut Kit> {
        self.own.as_mut().and_then(|own| own.kit.as_mut())
    }

    #[must_use]
    #[inline]
    pub const fn creep_score(&self) -> Option<CreepScore> {
        match &self.own {
            Some(own) => Some(own.creep_score),
            None => None,
        }
    }

    #[inline]
    pub fn set_creep_score(&mut self, value: Option<CreepScore>) {
        if let Some(v) = value {
            self.own_mut().creep_score = v;
        } else if let Some(own) = &mut self.own {
            own.creep_score = CreepScore::default();
        }
    }

    #[must_use]
    #[inline]
    pub const fn backpack(&self) -> Option<BackpackView> {
        match &self.own {
            Some(own) => Some(own.backpack),
            None => None,
        }
    }

    #[inline]
    pub fn set_backpack(&mut self, value: Option<BackpackView>) {
        if let Some(v) = value {
            self.own_mut().backpack = v;
        } else if let Some(own) = &mut self.own {
            own.backpack = BackpackView::default();
        }
    }

    #[must_use]
    #[inline]
    pub const fn buyback(&self) -> Option<BuybackView> {
        match &self.own {
            Some(own) => Some(own.buyback),
            None => None,
        }
    }

    #[inline]
    pub fn set_buyback(&mut self, value: Option<BuybackView>) {
        if let Some(v) = value {
            self.own_mut().buyback = v;
        } else if let Some(own) = &mut self.own {
            own.buyback = BuybackView::default();
        }
    }

    #[must_use]
    #[inline]
    pub const fn upgrades(&self) -> Option<HeroUpgrades> {
        match &self.own {
            Some(own) => Some(own.upgrades),
            None => None,
        }
    }

    #[inline]
    pub fn set_upgrades(&mut self, value: Option<HeroUpgrades>) {
        if let Some(v) = value {
            self.own_mut().upgrades = v;
        } else if let Some(own) = &mut self.own {
            own.upgrades = HeroUpgrades::default();
        }
    }

    #[must_use]
    #[inline]
    pub const fn current_net_worth(&self) -> Option<i32> {
        match &self.own {
            Some(own) => Some(own.net_worth),
            None => None,
        }
    }

    #[inline]
    pub fn set_current_net_worth(&mut self, value: Option<i32>) {
        if let Some(v) = value {
            self.own_mut().net_worth = v;
        } else if let Some(own) = &mut self.own {
            own.net_worth = 0;
        }
    }

    #[must_use]
    #[inline]
    pub fn courier_bag(&self) -> Option<&[Option<ItemView>]> {
        self.own.as_ref().and_then(|own| own.courier_bag.as_deref())
    }

    #[inline]
    pub fn set_courier_bag(&mut self, value: Option<Vec<Option<ItemView>>>) {
        if let Some(own) = &mut self.own {
            own.courier_bag = value;
        } else if value.is_some() {
            self.own_mut().courier_bag = value;
        }
    }

    #[inline]
    pub fn courier_bag_mut(&mut self) -> Option<&mut Vec<Option<ItemView>>> {
        self.own.as_mut().and_then(|own| own.courier_bag.as_mut())
    }

    #[must_use]
    #[inline]
    pub const fn courier_respawn_left(&self) -> Option<Ticks> {
        match &self.own {
            Some(own) => own.courier_respawn_left,
            None => None,
        }
    }

    #[inline]
    pub fn set_courier_respawn_left(&mut self, value: Option<Ticks>) {
        if let Some(own) = &mut self.own {
            own.courier_respawn_left = value;
        } else if value.is_some() {
            self.own_mut().courier_respawn_left = value;
        }
    }

    #[must_use]
    #[inline]
    pub const fn reliable_gold(&self) -> Option<i32> {
        match &self.own {
            Some(own) => Some(own.reliable_gold),
            None => None,
        }
    }

    #[inline]
    pub fn set_reliable_gold(&mut self, value: Option<i32>) {
        if let Some(v) = value {
            self.own_mut().reliable_gold = v;
        } else if let Some(own) = &mut self.own {
            own.reliable_gold = 0;
        }
    }

    /// All rolled neutral offer tiers for this seat (empty when disabled or opposing).
    #[must_use]
    #[inline]
    pub fn neutral_offers(&self) -> &[NeutralOfferView] {
        match &self.own {
            Some(own) => own.neutral_offers.as_slice(),
            None => &[],
        }
    }

    /// The active neutral offer row (matching `offer_tier`, or the first row when no offer is open).
    #[must_use]
    #[inline]
    pub fn neutral_offer(&self) -> Option<&NeutralOfferView> {
        let offers = self.neutral_offers();
        offers
            .iter()
            .find(|offer| offer.offer_tier == Some(offer.tier))
            .or_else(|| offers.first())
    }

    #[inline]
    pub fn take_neutral_offers(&mut self) -> Vec<NeutralOfferView> {
        self.own
            .as_mut()
            .map_or_else(Vec::new, |own| core::mem::take(&mut own.neutral_offers))
    }

    /// Returns whether every owned buffer on this player fits its wire limit and
    /// retains only ordinary geometric capacity for recycling.
    #[must_use]
    pub fn buffers_fit(&self) -> bool {
        use crate::game_limits::*;
        self.own.as_ref().is_none_or(|own| {
            own.stash
                .as_ref()
                .is_none_or(|stash| recyclable_buffer(stash, STASH_SLOTS))
                && own
                    .courier_bag
                    .as_ref()
                    .is_none_or(|bag| recyclable_buffer(bag, COURIER_ITEM_SLOTS))
                && own.kit.as_ref().is_none_or(|kit| {
                    recyclable_buffer(&kit.abilities, MAX_ABILITY_SLOTS)
                        && recyclable_buffer(&kit.items, HERO_ITEM_SLOTS)
                })
                && recyclable_buffer(&own.neutral_offers, MAX_NEUTRAL_TIERS)
                && own.neutral_offers.iter().all(|offer| {
                    recyclable_buffer(&offer.artifacts, MAX_NEUTRAL_ARTIFACTS)
                        && recyclable_buffer(&offer.enchantments, MAX_NEUTRAL_ENCHANTMENTS)
                })
        })
    }
}
