//! Unified order admission: whether an order may be admitted from Dota's rules and an observed
//! snapshot.
//!
//! Pure rule primitives ([`cast_refusal`], [`effective_targeting`], [`admit_target`],
//! [`native_filter`], [`native_behavior`], [`recast_blocking_effect`]) are shared directly by
//! `dotaoss_world`, client sessions, replay analysis, and policy encoders.
//!
//! Full view-based admission runs through [`Facts`] + [`admit`] (or [`prepare`] -> [`Prepared`]
//! for amortized multi-target queries) with zero steady-state heap allocations.
//!
//! Admission is checked against the supplied snapshot in the server's own check order:
//! 1. seat/body ownership, life, and command control (`Battle Trance`, `Infest`, `Taunt`);
//! 2. control & resource readiness (learned, off cooldown, stun/fear/root/mute);
//! 3. shape & target filters (Dota's target flags + [`NativeFilter`]);
//! 4. mana (asked last for casts, and before item-control/scroll checks for items);
//! 5. Shift-queue capacity and in-flight [`PendingOrders`].

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::get_unwrap,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::cast_possible_truncation,
    clippy::unchecked_time_subtraction,
    clippy::panic_in_result_fn,
    clippy::allow_attributes_without_reason,
    clippy::disallowed_methods
)]
#![cfg_attr(
    test,
    allow(
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::string_slice,
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::cast_possible_truncation,
        clippy::unchecked_time_subtraction,
        clippy::panic_in_result_fn,
        clippy::disallowed_methods,
        reason = "tests assert by panicking",
    )
)]

mod batch;
mod inventory;
mod objective;
mod pending;
mod purchase;
mod readiness;
mod rules;
mod targeting;
#[cfg(test)]
mod tests;

use std::sync::OnceLock;

use dotaoss_proto::{
    AbilityId, AbilitySlot, AbilityView, Aim, Cheat, EffectId, EntityId, Fixed, HeroUpgrades,
    ItemId, ItemSlot, ItemView, LootView, MatchRules, NeutralOfferView, Order, PlayerView,
    QueueMode, RecordedOrder, RejectReason, RuneView, ScanView, SeatOrder, SlotId, StatusFlags,
    TalentSlot, Target, Ticks, UnitKind, UnitView, UpgradeKind, WorldView,
};

use crate::control::{Act, ActionControl, Admission, observed_control};
use crate::match_info::MatchGeometry;
use crate::projection::SpectatorRecord;
use crate::{
    AbilityDef, Catalogue, ItemTarget, MapDef, MapShop, ShopAccess, ability_aimed_right, item_def,
    kind_def, map_of, view_carrier_access,
};

pub use batch::{Prepared, TargetQuery, prepare};
pub use inventory::InventoryContext;
pub use pending::{MAX_PENDING_ORDERS, PendingOrder, PendingOrders};
pub use purchase::PreparedBuy;
pub(crate) use readiness::casts_through_stun;
pub use readiness::{
    CastDef, OwnerUpgrades, TargetingContext, ability_readiness, ability_resources,
    carries_scepter, carries_shard, cast_def, clone_body, item_in, item_in_with_neutral,
    item_readiness, item_resources, mana_affordability, mana_deficit, mana_for_costs,
    neutral_as_item,
};
pub use rules::{
    CastConditions, Native, NativeFilter, Need, TargetFacts, TargetSpec, admit_target,
    cast_refusal, effective_targeting, native_behavior, native_filter, recast_blocking_effect,
};

/// A proof about admission at the state described by the view.
///
/// Discriminant layout is pinned (`#[repr(u8)]`) alongside [`UnknownReason`].
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Verdict {
    Legal = 0,
    Illegal(RejectReason) = 1,
    Unknown(UnknownReason) = 2,
}

/// Why an observed snapshot cannot prove an order either legal or illegal.
///
/// Discriminants `0..=7` are stable ABI values consumed by action-masking policies:
/// `0..=3` cover transient/geometric/rounding ambiguities; `4..=7` cover queue, purchase-history,
/// withheld/hidden state, and malformed snapshots.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnknownReason {
    HostilitySight = 0,
    RootState = 1,
    DynamicGround = 2,
    RoundedMana = 3,
    QueueState = 4,
    PurchaseHistory = 5,
    HiddenState = 6,
    MalformedView = 7,
}

impl From<Result<(), RejectReason>> for Verdict {
    fn from(result: Result<(), RejectReason>) -> Self {
        match result {
            Ok(()) => Self::Legal,
            Err(reason) => Self::Illegal(reason),
        }
    }
}

impl Verdict {
    /// Whether admission is proven legal.
    #[must_use]
    pub const fn is_legal(self) -> bool {
        matches!(self, Self::Legal)
    }

    /// Whether refusal is proven. An exploratory caller can offer every order for
    /// which this is false, preserving choices whose legality is unknown.
    #[must_use]
    pub const fn is_illegal(self) -> bool {
        matches!(self, Self::Illegal(_))
    }

    /// The proven refusal reason, when the verdict is [`Self::Illegal`].
    #[must_use]
    pub const fn refusal(self) -> Option<RejectReason> {
        match self {
            Self::Illegal(reason) => Some(reason),
            Self::Legal | Self::Unknown(_) => None,
        }
    }

    /// Illegal when the fact refusing it holds, Unknown([`UnknownReason::HiddenState`]) when the
    /// fact is hidden.
    pub const fn unless(refused: Option<bool>, reason: RejectReason) -> Verdict {
        match refused {
            Some(false) => Verdict::Legal,
            Some(true) => Verdict::Illegal(reason),
            None => Verdict::Unknown(UnknownReason::HiddenState),
        }
    }

    /// Legal when `holds` is true, otherwise `Illegal(reason)`.
    pub const fn from_check(holds: bool, reason: RejectReason) -> Self {
        if holds {
            Self::Legal
        } else {
            Self::Illegal(reason)
        }
    }

    /// Both answers: an illegal one is certain whatever the other is; otherwise the first
    /// unknown reason is preserved.
    pub const fn and(self, next: Verdict) -> Verdict {
        match (self, next) {
            (Verdict::Illegal(_), _) => self,
            (_, Verdict::Illegal(_)) => next,
            (Verdict::Unknown(_), _) => self,
            (_, Verdict::Unknown(_)) => next,
            (Verdict::Legal, Verdict::Legal) => Verdict::Legal,
        }
    }
}

/// What observed Scan facts prove about admission of [`SeatOrder::Scan`] for a side:
/// it needs no body and no point (every point is clamped onto the map), only a charge and
/// fewer than [`dotaoss_proto::MAX_SCAN_RADARS`] active radars. Without the fact, admission is
/// [`UnknownReason::HiddenState`].
pub fn scan_legality(side: Option<&ScanView>) -> Verdict {
    let Some(side) = side else {
        return Verdict::Unknown(UnknownReason::HiddenState);
    };
    Verdict::from_check(
        side.charges > 0 && side.radars.len() < dotaoss_proto::MAX_SCAN_RADARS,
        RejectReason::NoScanCharge,
    )
}

/// What neutral crafting facts prove about admission of [`Order::CraftNeutral`], delegating to
/// the shared [`crate::craft_neutral_refusal`] rule.
pub fn craft_neutral_legality(
    enabled: bool,
    game_seconds: Option<u32>,
    offer: Option<&NeutralOfferView>,
    artifact: u8,
    enchantment: u8,
) -> Verdict {
    if !enabled {
        return Verdict::Illegal(RejectReason::NeutralItemsDisabled);
    }
    let Some(nc) = offer else {
        return Verdict::Unknown(UnknownReason::HiddenState);
    };
    crate::craft_neutral_refusal(
        enabled,
        game_seconds,
        nc.madstone,
        nc.crafted_tier,
        nc.recrafts,
        nc.artifacts.len(),
        nc.enchantments.len(),
        artifact,
        enchantment,
    )
    .into()
}

fn ally_block_verdict(body: &UnitView, mark: &UnitView) -> Verdict {
    if mark.team == body.team
        && mark.id != body.id
        && mark.statuses.bits & StatusFlags::UNTARGETABLE != 0
    {
        return Verdict::Illegal(RejectReason::WrongTargetKind);
    }
    if crate::ally_target_may_be_blocked(mark.team == body.team, mark.id == body.id, &mark.effects)
    {
        Verdict::Unknown(UnknownReason::HiddenState)
    } else {
        Verdict::Legal
    }
}

fn ally_supernova_target(
    blocked: Verdict,
    mana: Verdict,
    allied: bool,
    target: &UnitView,
) -> Verdict {
    if allied && target.kind == UnitKind::Hero && target.hp > 0 {
        blocked
            .and(Verdict::Unknown(UnknownReason::HiddenState))
            .and(mana)
    } else {
        Verdict::Illegal(RejectReason::WrongTargetKind)
    }
}

fn is_astral_spirit_candidate(body: &UnitView) -> bool {
    matches!(body.kind, UnitKind::CreepNeutral | UnitKind::Summon)
        && body.statuses.bits & StatusFlags::INVULNERABLE != 0
}

fn may_ignore_taunt(body: &UnitView, order: &Order) -> bool {
    let &Order::Cast { slot, .. } = order else {
        return false;
    };
    body.abilities
        .get(usize::from(slot.index()))
        .is_some_and(|ab| {
            crate::ability_def(ab.id).is_some_and(|def| def.cast_while_stunned)
                || matches!(
                    ab.id,
                    AbilityId::OVERWHELMING_ODDS
                        | AbilityId::URSA_ENRAGE
                        | AbilityId::REFRACTION
                        | AbilityId::BATTLE_TRANCE
                )
                || targeting::uncertain_book_slot(body, slot, ab.id)
        })
}

fn command_control(body: &UnitView, order: &Order) -> Verdict {
    if matches!(
        order,
        Order::Move { .. }
            | Order::MoveDirection { .. }
            | Order::Patrol { .. }
            | Order::Attack { .. }
    ) && readiness::has_effect(body, EffectId::BATTLE_TRANCE)
    {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    let action = Act::of(order);
    let mut verdict = Verdict::Legal;
    if matches!(
        action,
        Act::Walk | Act::Attack | Act::Cast | Act::Item | Act::Transfer
    ) {
        if readiness::has_effect(body, EffectId::INFEST) {
            let consume = matches!(
                order,
                Order::Cast { slot, .. }
                    if body
                        .abilities
                        .get(usize::from(slot.index()))
                        .is_some_and(|a| a.id == AbilityId::CONSUME)
            );
            if !consume {
                return Verdict::Illegal(RejectReason::Disabled);
            }
        }
        if readiness::has_effect(body, EffectId::PUDGE_SWALLOW_HIDE)
            || is_astral_spirit_candidate(body)
        {
            verdict = verdict.and(Verdict::Unknown(UnknownReason::HiddenState));
        }
    }
    // The server checks taunt in `check_body_command` before every order, with narrow exceptions
    // for casts that can ignore disable/taunt (`Overwhelming Odds` in Duel, `cast_while_stunned`,
    // Scepter Enrage, Shard Refraction, L25 Battle Trance).
    if !may_ignore_taunt(body, order) {
        let taunt = |taunted| ActionControl {
            taunted,
            ..ActionControl::default()
        };
        let known = taunt(observed_control(body).taunted);
        // The effect can outlast a taunter that has died or become untargetable.
        let possible = taunt(readiness::possible_control(body, crate::ModFlags::TAUNTED));
        match known.admission(possible, action) {
            Admission::Barred => return Verdict::Illegal(RejectReason::Disabled),
            Admission::Undecided => {
                verdict = verdict.and(Verdict::Unknown(UnknownReason::HiddenState));
            }
            Admission::Allowed => {}
        }
    }
    verdict
}

/// Pure view/state adapter for order admission against one snapshot.
///
/// Structural bounds and handle ordering are checked once in [`Facts::new`]. Entity lookups
/// binary-search sorted slices, and the first purchase query prepares the hero and courier's
/// shop access inline with zero steady-state heap allocations.
pub struct Facts<'a> {
    view: &'a WorldView,
    player: &'a PlayerView,
    map: &'a MapDef,
    rules: MatchRules,
    catalogue: Catalogue,
    cheats: bool,
    pending: &'a PendingOrders,
    neutral_items: Option<bool>,
    bounded: bool,
    body: Option<&'a UnitView>,
    purchase: OnceLock<purchase::PreparedBuy<'a>>,
    hero_shop_access: OnceLock<ShopAccess>,
    hero_copied_bag: OnceLock<bool>,
}

impl<'a> Facts<'a> {
    /// Builds an admission adapter, validating snapshot bounds and handle ordering once.
    #[must_use]
    pub fn new(
        view: &'a WorldView,
        player: &'a PlayerView,
        map: &'a MapDef,
        rules: MatchRules,
        catalogue: Catalogue,
        cheats: bool,
    ) -> Self {
        let bounded = check_bounded(view, player);
        let body = if bounded {
            player.unit.and_then(|id| view.unit(id))
        } else {
            None
        };
        Self {
            view,
            player,
            map,
            rules,
            catalogue,
            cheats,
            pending: PendingOrders::empty(),
            neutral_items: None,
            bounded,
            body,
            purchase: OnceLock::new(),
            hero_shop_access: OnceLock::new(),
            hero_copied_bag: OnceLock::new(),
        }
    }

    /// Builds an admission adapter for `seat` from a snapshot and validated [`MatchGeometry`].
    #[must_use]
    pub fn for_seat(
        view: &'a WorldView,
        seat: SlotId,
        geometry: &'a MatchGeometry,
    ) -> Option<Self> {
        let player = view.player(seat)?;
        let mut facts = Self::new(
            view,
            player,
            map_of(geometry.map()),
            *geometry.rules(),
            geometry.catalogue(),
            geometry.cheats(),
        );
        facts.neutral_items = Some(geometry.neutral_items());
        Some(facts)
    }

    /// Builds an admission adapter for `seat` directly from an omniscient [`SpectatorRecord`].
    /// Scan and neutral-crafting state are carried directly on `record.view`.
    ///
    /// # Privileged Oracle Warning
    ///
    /// A [`SpectatorRecord`] carries `viewer == None` (omniscient state), so verdicts produced
    /// from this constructor may depend on hidden facts such as enemy illusion flags, dead-body
    /// existence, and full scoreboard state. **Never** feed verdicts from `from_spectator` to a
    /// fog-of-war seat policy as an action mask; use [`Facts::for_seat`] on a team-projected
    /// `WorldView` instead.
    #[must_use]
    pub fn from_spectator(
        record: &'a SpectatorRecord,
        seat: SlotId,
        geometry: &'a MatchGeometry,
    ) -> Option<Self> {
        Self::for_seat(&record.view, seat, geometry)
    }

    /// Attaches in-flight unconfirmed orders for this seat.
    #[must_use]
    pub fn with_pending(mut self, pending: &'a PendingOrders) -> Self {
        self.pending = pending;
        self
    }

    /// Attaches the neutral-item rule flag so [`Order::CraftNeutral`] and [`ItemSlot::NEUTRAL`]
    /// evaluate observable constraints directly against [`PlayerView::neutral_offer`].
    #[must_use]
    pub fn with_neutral_items(mut self, enabled: bool) -> Self {
        self.neutral_items = Some(enabled);
        self
    }

    #[must_use]
    pub const fn view(&self) -> &'a WorldView {
        self.view
    }

    #[must_use]
    pub const fn player(&self) -> &'a PlayerView {
        self.player
    }

    #[must_use]
    pub const fn map(&self) -> &'a MapDef {
        self.map
    }

    #[must_use]
    pub const fn rules(&self) -> MatchRules {
        self.rules
    }

    #[must_use]
    pub const fn catalogue(&self) -> Catalogue {
        self.catalogue
    }

    #[must_use]
    pub const fn cheats(&self) -> bool {
        self.cheats
    }

    #[must_use]
    pub const fn pending(&self) -> &'a PendingOrders {
        self.pending
    }

    #[must_use]
    pub fn scan_view(&self) -> Option<&'a ScanView> {
        self.view.scan(self.player.team)
    }

    #[must_use]
    pub const fn neutral_items(&self) -> Option<bool> {
        self.neutral_items
    }

    #[must_use]
    pub fn neutral_offer(&self) -> Option<&'a NeutralOfferView> {
        self.player.neutral_offer()
    }

    /// Checks one unit order against these facts (shorthand for [`admit`]).
    pub fn admit(&self, unit: Option<EntityId>, order: Order, queue: QueueMode) -> Verdict {
        admit(self, unit, order, queue)
    }

    /// Checks one seat-level order against these facts (shorthand for [`admit_seat`]).
    pub fn admit_seat(&self, order: SeatOrder) -> Verdict {
        admit_seat(self, order)
    }

    /// Checks one cheat command against these facts (shorthand for [`admit_cheat`]).
    pub fn admit_cheat(&self, unit: Option<EntityId>, cheat: &Cheat) -> Verdict {
        admit_cheat(self, unit, cheat)
    }

    /// Checks a [`RecordedOrder`] (unit order, seat order, or cheat) against these facts.
    pub fn admit_recorded(&self, order: &RecordedOrder) -> Verdict {
        admit_recorded(self, order)
    }

    /// Checks the acting body's equipped neutral artifact from the current snapshot, honoring
    /// [`Facts::neutral_items`].
    pub fn check_use_neutral(
        &self,
        unit: Option<EntityId>,
        target: Target,
        queue: QueueMode,
    ) -> Verdict {
        self.admit(
            unit,
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target,
            },
            queue,
        )
    }

    /// Whether snapshot bounds and handle ordering passed validation.
    #[must_use]
    pub const fn bounded(&self) -> bool {
        self.bounded
    }

    /// Whether the seat drives `body`: its own, or one it is told it shares, which may stand on
    /// the other side only in a cheat match, where it is a hero a cheat created.
    #[must_use]
    pub fn controls(&self, body: &UnitView) -> bool {
        body.controllable_by().map_or(
            body.team == self.player.team && body.owner == Some(self.player.slot),
            |mask| {
                1u16.checked_shl(u32::from(self.player.slot.index()))
                    .is_some_and(|bit| mask & bit != 0)
                    && (body.team == self.player.team || self.cheats)
            },
        )
    }

    #[inline]
    pub(super) fn is_omniscient(&self) -> bool {
        self.view.viewer.is_none()
    }

    pub(super) fn shop(&self) -> MapShop<'a> {
        MapShop::new(self.map, &self.rules)
    }

    pub(super) fn shop_access_for(&self, body: &UnitView) -> ShopAccess {
        let compute = || view_carrier_access(body, &self.shop());
        if self.body.is_some_and(|hero| core::ptr::eq(hero, body)) {
            *self.hero_shop_access.get_or_init(compute)
        } else {
            compute()
        }
    }

    pub(super) fn copied_bag_for(&self, body: &UnitView) -> bool {
        if self.body.is_some_and(|hero| core::ptr::eq(hero, body)) {
            *self
                .hero_copied_bag
                .get_or_init(|| readiness::copied_bag(self.view, body))
        } else {
            readiness::copied_bag(self.view, body)
        }
    }

    /// Lightweight delegation adapter for a shared-control owner row on the already-validated view.
    fn delegate(&self, owner: &'a PlayerView) -> Self {
        let bounded = self.bounded && check_player_bounded(owner);
        let body = if bounded {
            owner.unit.and_then(|id| self.view.unit(id))
        } else {
            None
        };
        Self {
            view: self.view,
            player: owner,
            map: self.map,
            rules: self.rules,
            catalogue: self.catalogue,
            cheats: self.cheats,
            pending: PendingOrders::empty(),
            neutral_items: self.neutral_items,
            bounded,
            body,
            purchase: OnceLock::new(),
            hero_shop_access: OnceLock::new(),
            hero_copied_bag: OnceLock::new(),
        }
    }

    pub(super) fn resolve_body(&self, unit: Option<EntityId>) -> Option<&UnitView> {
        if unit.is_none_or(|named| self.player.unit == Some(named)) {
            self.body
        } else {
            unit.or(self.player.unit).and_then(|id| self.view.unit(id))
        }
    }

    pub(super) fn missing_body_verdict(&self, unit: Option<EntityId>) -> Verdict {
        if self.is_omniscient() {
            match unit {
                Some(named) if self.player.unit != Some(named) => {
                    return Verdict::Illegal(RejectReason::NotYourUnit);
                }
                None if self.player.unit.is_none() => {
                    return Verdict::Illegal(RejectReason::HeroDead);
                }
                _ => {}
            }
        }
        Verdict::Unknown(UnknownReason::HiddenState)
    }

    #[inline]
    pub(super) fn unit_visible_to_seat(&self, unit: &UnitView) -> bool {
        unit.seen_by.is_none_or(|seen| seen.by(self.player.team))
    }

    pub(super) fn seen_unit(&self, id: EntityId) -> Option<&UnitView> {
        self.view
            .unit(id)
            .filter(|unit| self.unit_visible_to_seat(unit))
    }

    pub(super) fn seen_loot(&self, id: EntityId) -> Option<&LootView> {
        let index = self
            .view
            .loot
            .binary_search_by_key(&id, |loot| loot.id)
            .ok()?;
        self.view
            .loot
            .get(index)
            .filter(|loot| loot.seen_by.is_none_or(|seen| seen.by(self.player.team)))
    }

    pub(super) fn seen_rune(&self, id: EntityId) -> Option<&RuneView> {
        let index = self
            .view
            .runes
            .binary_search_by_key(&id, |rune| rune.id)
            .ok()?;
        self.view
            .runes
            .get(index)
            .filter(|rune| rune.seen_by.is_none_or(|seen| seen.by(self.player.team)))
    }

    pub(super) fn seen(&self, id: EntityId) -> bool {
        self.seen_unit(id).is_some() || self.seen_loot(id).is_some() || self.seen_rune(id).is_some()
    }

    pub(super) fn waits_for_cast(&self, body: &UnitView, order: &Order) -> bool {
        if crate::order_halts(order) {
            return false;
        }
        match order {
            Order::Cast { .. } | Order::Use { .. } => {
                readiness::cast_def(body, body.neutral.and_then(|item| item.artifact), order)
                    .is_some_and(|def| !def.immediate)
            }
            _ => crate::order_queues(order),
        }
    }

    /// What every order of this seat is answered, whatever it says, if there is such an answer: a view of the other side
    /// tells nothing of the seat, and the host takes no order in a pause.
    pub(super) fn same_for_every_order(&self) -> Option<Verdict> {
        if self
            .view
            .viewer
            .is_some_and(|side| side != self.player.team)
        {
            return Some(Verdict::Unknown(UnknownReason::HiddenState));
        }
        self.view
            .pause
            .is_some()
            .then_some(Verdict::Illegal(RejectReason::NotReady))
    }

    pub(super) fn admit_seat_bounded(&self, order: SeatOrder) -> Verdict {
        if let Some(verdict) = self.same_for_every_order() {
            return verdict;
        }
        match order {
            SeatOrder::Glyph => self.glyph().and(self.pending.pending_glyph()),
            SeatOrder::Buyback => self.buyback().and(self.pending.pending_buyback()),
            SeatOrder::EjectFromStash { slot } => self.stash_ejection(slot),
            SeatOrder::Scan { .. } => self.scan().and(self.pending.pending_scan(self.scan_view())),
        }
    }

    pub(super) fn admit_cheat_bounded(&self, unit: Option<EntityId>, cheat: &Cheat) -> Verdict {
        if let Some(verdict) = self.same_for_every_order() {
            return verdict;
        }
        let body = self.resolve_body(unit);
        if self.player.respawn_left > Ticks::ZERO
            && unit.is_none_or(|named| self.player.unit == Some(named))
        {
            return self.cheat(*cheat, false);
        }
        let Some(body) = body else {
            return self.missing_body_verdict(unit);
        };
        if !self.controls(body) {
            if self.cheats && body.team != self.player.team && body.owner.is_some() {
                return Verdict::Unknown(UnknownReason::HiddenState);
            }
            return Verdict::Illegal(RejectReason::NotYourUnit);
        }
        if body.hp <= 0 {
            return Verdict::Illegal(RejectReason::HeroDead);
        }
        self.cheat(*cheat, true)
    }

    pub(super) fn admit_bounded(
        &self,
        unit: Option<EntityId>,
        order: &Order,
        queue: QueueMode,
    ) -> Verdict {
        if let Some(verdict) = self.same_for_every_order() {
            return verdict;
        }
        let body = self.resolve_body(unit);
        if self.player.respawn_left > Ticks::ZERO
            && unit.is_none_or(|named| self.player.unit == Some(named))
        {
            return self.dead(order);
        }
        let Some(body) = body else {
            return self.missing_body_verdict(unit);
        };
        if !self.controls(body) {
            if self.cheats && body.team != self.player.team && body.owner.is_some() {
                return Verdict::Unknown(UnknownReason::HiddenState);
            }
            return Verdict::Illegal(RejectReason::NotYourUnit);
        }
        if body.hp <= 0 {
            return Verdict::Illegal(RejectReason::HeroDead);
        }
        let mut verdict = if let Some(owner) = body.owner.and_then(|slot| self.view.player(slot))
            && owner.slot != self.player.slot
        {
            let delegated = self.delegate(owner);
            if !delegated.bounded() {
                return Verdict::Unknown(UnknownReason::MalformedView);
            }
            delegated.body_order(body, order)
        } else {
            self.body_order(body, order)
        };
        // Server checks body validation before queue capacity (`check_order_inner`).
        // Only promote to `QueueFull` when validation is proven `Legal`; an earlier `Unknown`
        // (such as `DynamicGround`) may refuse before reaching the queue capacity check.
        if verdict.is_legal()
            && queue == QueueMode::Append
            && crate::order_queues(order)
            && body.queue().len() >= crate::rules::MAX_QUEUED_ORDERS
        {
            return Verdict::Illegal(RejectReason::QueueFull);
        }
        if body
            .action
            .is_some_and(|action| action.phase == dotaoss_proto::ActionPhase::CastPoint)
            && ((queue != QueueMode::Now && crate::order_queues(order))
                || self.waits_for_cast(body, order))
        {
            verdict = Verdict::Unknown(UnknownReason::QueueState).and(verdict);
        }
        verdict.and(
            self.pending
                .pending_for_body(body, self.player.unit, order, queue),
        )
    }

    fn scan(&self) -> Verdict {
        if crate::side_index(self.player.team).is_none() {
            return Verdict::Illegal(RejectReason::NotYourUnit);
        }
        scan_legality(self.scan_view())
    }

    fn craft_neutral(
        &self,
        artifact: dotaoss_proto::ArtifactIndex,
        enchantment: dotaoss_proto::EnchantmentIndex,
    ) -> Verdict {
        if self.neutral_items == Some(false) {
            return Verdict::Illegal(RejectReason::NeutralItemsDisabled);
        }
        if self.player.respawn_left == Ticks::ZERO && self.player.unit.is_none() {
            return if self.is_omniscient() {
                Verdict::Illegal(RejectReason::HeroDead)
            } else {
                Verdict::Unknown(UnknownReason::HiddenState)
            };
        }
        let game_seconds = crate::neutral_game_seconds(
            self.view.game_tick(self.rules.pregame_ticks).index(),
            crate::rules::Schedule::of(self.rules.pregame_ticks.count()),
        );
        if let Some(reason) = crate::craft_neutral_observable(self.neutral_items, game_seconds) {
            return Verdict::Illegal(reason);
        }
        match self.neutral_items {
            Some(enabled) => craft_neutral_legality(
                enabled,
                game_seconds,
                self.player.neutral_offer(),
                artifact.index(),
                enchantment.index(),
            ),
            None => Verdict::Unknown(UnknownReason::HiddenState),
        }
    }

    fn learn_in_abilities(abilities: &[AbilityView], slot: AbilitySlot) -> Verdict {
        let Some(ability) = abilities.get(usize::from(slot.index())) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        if ability.id == AbilityId::EMPTY {
            return Verdict::Illegal(RejectReason::EmptySlot);
        }
        match ability.learnable() {
            Some(true) => Verdict::Legal,
            Some(false) => Verdict::Illegal(RejectReason::CannotLearn),
            None => Verdict::Unknown(UnknownReason::HiddenState),
        }
    }

    fn learn(&self, body: &UnitView, slot: AbilitySlot) -> Verdict {
        if readiness::copied_bag(self.view, body) {
            return Verdict::Illegal(RejectReason::NotAHero);
        }
        Self::learn_in_abilities(&body.abilities, slot)
    }

    fn body_order(&self, body: &UnitView, order: &Order) -> Verdict {
        // Explicit HUD placeholders (`AbilityId::EMPTY`) fail `map_ability_order` with `EmptySlot`
        // before `check_body_command` runs on the server.
        if let &Order::Cast { slot, .. }
        | &Order::Learn { slot }
        | &Order::ToggleAuto { slot }
        | &Order::ConsumeEdda { slot } = order
            && body
                .abilities
                .get(usize::from(slot.index()))
                .is_some_and(|ability| ability.id == AbilityId::EMPTY)
        {
            return Verdict::Illegal(RejectReason::EmptySlot);
        }
        let ctrl = command_control(body, order);
        if ctrl.is_illegal() {
            return ctrl;
        }
        let verdict = match order {
            &Order::Move { target } => self.navigation(body, target.to_target(), false),
            &Order::Attack { target } => self.navigation(body, target.to_target(), true),
            Order::MoveDirection { .. } | Order::Patrol { .. } => Verdict::Legal,
            &Order::Learn { slot } => self.learn(body, slot),
            &Order::Cast { slot, target } => self.cast(body, slot, target),
            &Order::Use { slot, target } => self.use_item(body, slot, target),
            &Order::Put { slot, target } => self.put(body, slot, target),
            &Order::Take { target } => self.take(body, target),
            &Order::Buy { item } => self.buy(item),
            &Order::Sell { slot } => self.inventory(body).sell(slot),
            &Order::Swap { from, to } => self.inventory(body).swap(from, to),
            &Order::SwitchWard { slot } => {
                self.inventory(body).switch(slot).and(Verdict::from_check(
                    observed_control(body).allows(Act::Item),
                    RejectReason::Disabled,
                ))
            }
            &Order::ToggleAuto { slot } => {
                targeting::toggle_auto(body, slot, self.upgrades_for(body))
            }
            &Order::Disassemble { slot } => self.inventory(body).disassemble(slot),
            &Order::SetCombineLock { slot, .. } => self.inventory(body).lock(slot),
            &Order::ConsumeEdda { slot } => self.consume_edda(body, slot),
            &Order::LearnTalent { talent } => self.talent(body, talent),
            Order::LearnAttributeBonus => self.attribute_bonus(body),
            &Order::ChooseUpgrade { upgrade, option } => self.upgrade_choice(body, upgrade, option),
            &Order::CraftNeutral {
                artifact,
                enchantment,
            } => self.craft_neutral(artifact, enchantment),
        };
        ctrl.and(verdict)
    }

    fn consume_edda(&self, body: &UnitView, slot: AbilitySlot) -> Verdict {
        let index = usize::from(slot.index());
        let Some(ability) = body.abilities.get(index) else {
            return if body.abilities.is_empty() || index >= dotaoss_proto::limits::MAX_ABILITY_SLOTS
            {
                Verdict::Illegal(RejectReason::EmptySlot)
            } else {
                Verdict::Unknown(UnknownReason::HiddenState)
            };
        };
        if body.kind != UnitKind::Hero
            || readiness::copied_bag(self.view, body)
            || !crate::heroes::winter_wyvern::edda_can_upgrade(ability.id)
            || body
                .abilities
                .iter()
                .any(|ab| crate::heroes::winter_wyvern::edda_can_upgrade(ab.id) && ab.max_level > 4)
        {
            return Verdict::Illegal(RejectReason::NotCastable);
        }
        if let Some(neutral) = body
            .neutral
            .filter(|neutral| neutral.artifact == Some(ItemId::ELDWURMS_EDDA))
        {
            if neutral.cooldown_left() > Ticks::ZERO {
                return Verdict::Illegal(RejectReason::OnCooldown);
            }
            return readiness::item_handling_control(body);
        }
        let edda = body
            .items
            .iter()
            .take(crate::rules::INVENTORY_SLOTS)
            .flatten()
            .find(|item| {
                item.id == ItemId::ELDWURMS_EDDA
                    && (item.owner.is_unowned()
                        || body.owner.is_none_or(|holder| holder == item.owner))
            });
        let Some(edda) = edda else {
            return Verdict::Illegal(RejectReason::NotCastable);
        };
        if edda.cooldown_left() > Ticks::ZERO {
            return Verdict::Illegal(RejectReason::OnCooldown);
        }
        readiness::item_handling_control(body)
    }

    fn navigation(&self, body: &UnitView, target: Target, attack: bool) -> Verdict {
        if matches!(target, Target::Vector { .. } | Target::VectorUnit { .. }) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let Target::Unit(id) = target else {
            return Verdict::Legal;
        };
        self.navigation_id_target(body, id, attack, || self.attack_on_loot(body))
    }

    pub(super) fn navigation_id_target(
        &self,
        body: &UnitView,
        id: EntityId,
        attack: bool,
        attack_loot: impl FnOnce() -> Verdict,
    ) -> Verdict {
        if let Some(mark) = self.seen_unit(id) {
            return self.objective_navigation(body, mark);
        }
        if self.seen_loot(id).is_some() {
            return if attack {
                attack_loot()
            } else {
                Verdict::Legal
            };
        }
        if self.seen_rune(id).is_some() {
            return Verdict::Legal;
        }
        Verdict::Illegal(RejectReason::UnknownTarget)
    }

    /// The server refuses an attack on a ground item that another seat of the attacker's side
    /// dropped. The view does not say whose a ground item is, so only a side with no other
    /// seat proves the attack admitted.
    pub(super) fn attack_on_loot(&self, body: &UnitView) -> Verdict {
        let teammates = self
            .view
            .players
            .iter()
            .any(|seat| seat.team == body.team && body.owner != Some(seat.slot));
        if teammates {
            Verdict::Unknown(UnknownReason::HiddenState)
        } else {
            Verdict::Legal
        }
    }

    fn cast(&self, body: &UnitView, slot: AbilitySlot, target: Target) -> Verdict {
        let Some(ability) = body.abilities.get(usize::from(slot.index())) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        let Some((blocked, mana)) = self.cast_blocked_and_mana(body, slot, ability) else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        if !blocked.is_legal() {
            return blocked;
        }
        let target =
            crate::ability_cast_target(ability.id, ability.aim == Aim::Own, body.id, target);
        self.cast_target(body, ability, target, blocked, mana)
    }

    /// Target-independent cast readiness for one projected ability slot on `body`.
    /// Returns `None` when the projected slot index may not map deterministically to the book.
    pub fn cast_readiness(
        &self,
        body: &UnitView,
        slot: AbilitySlot,
        ability: &AbilityView,
    ) -> Option<Verdict> {
        let (blocked, mana) = self.cast_blocked_and_mana(body, slot, ability)?;
        Some(if blocked.is_legal() { mana } else { blocked })
    }

    pub(super) fn cast_blocked_and_mana(
        &self,
        body: &UnitView,
        slot: AbilitySlot,
        ability: &AbilityView,
    ) -> Option<(Verdict, Verdict)> {
        if targeting::uncertain_book_slot(body, slot, ability.id) {
            return None;
        }
        let upgrades = self.upgrades_for(body);
        let blessed = upgrades.is_some_and(|upgrades| upgrades.scepter_blessing);
        let owner = OwnerUpgrades {
            upgrades,
            ..OwnerUpgrades::of(body, &self.view.players, &self.view.talents)
        };
        Some(targeting::cast_blocked_and_mana(
            body, ability, blessed, owner,
        ))
    }

    fn cast_target(
        &self,
        body: &UnitView,
        ability: &AbilityView,
        target: Target,
        blocked: Verdict,
        mana: Verdict,
    ) -> Verdict {
        let self_target = target == Target::Unit(body.id);
        if matches!(ability.id, AbilityId::REINCARNATION) {
            return if self_target || target == Target::None {
                blocked.and(mana)
            } else {
                Verdict::Illegal(RejectReason::WrongTargetKind)
            };
        }
        if (ability.id == AbilityId::DARK_PORTAL && self_target)
            || (ability.id == AbilityId::STATIC_REMNANT && (self_target || target == Target::None))
        {
            return blocked.and(mana);
        }
        if ability.id == AbilityId::ENCHANT_TOTEM
            && ability.aim == Aim::Point
            && matches!(target, Target::Unit(_))
        {
            return if self_target {
                blocked.and(mana)
            } else {
                Verdict::Illegal(RejectReason::WrongTargetKind)
            };
        }
        let effective_id = if ability.id == AbilityId::DELIVER && matches!(target, Target::Unit(_))
        {
            AbilityId::COURIER_TRANSFER_TO_OTHER
        } else {
            ability.id
        };
        let Some(def) = crate::ability_def(effective_id) else {
            return blocked.and(mana);
        };
        if crate::relocate_fountain_target(ability.id, &target, body.id) {
            return blocked.and(mana);
        }
        if ability.id == AbilityId::KEEN_TELEPORT {
            return self.keen_conveyance(body, ability.level.unwrap_or(0), target, blocked, mana);
        }
        if matches!(
            ability.id,
            AbilityId::DEAD_SHOT | AbilityId::TREE_DANCE | AbilityId::GRAPPLING_CLAW
        ) && matches!(target, Target::Pos(_))
        {
            return blocked
                .and(Verdict::Unknown(UnknownReason::DynamicGround))
                .and(mana);
        }
        let eval = readiness::TargetingContext::observed(body, self.view);
        let def = eval.targeting(def, ability.on);
        let ally_nova = ability.id == AbilityId::SUPERNOVA && matches!(target, Target::Unit(_));
        let familiar_alt = ability.id == AbilityId::STONE_FORM_SELF_CAST
            && ability.on
            && matches!(target, Target::Unit(_) | Target::Pos(_));
        if !familiar_alt && !ability_aimed_right(&def, &target) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let (Target::Unit(id) | Target::VectorUnit { unit: id, .. }) = target else {
            return blocked.and(mana);
        };
        self.cast_id_target(body, id, &def, ally_nova, familiar_alt, blocked, mana)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared cast-target dispatch forwards precomputed readiness/upgrade verdicts without heap allocation"
    )]
    pub(super) fn cast_id_target(
        &self,
        body: &UnitView,
        id: EntityId,
        def: &AbilityDef,
        ally_nova: bool,
        familiar_alt: bool,
        blocked: Verdict,
        mana: Verdict,
    ) -> Verdict {
        if let Some(mark) = self.seen_unit(id) {
            return self.cast_unit_target(body, mark, def, ally_nova, familiar_alt, blocked, mana);
        }
        if self.seen_rune(id).is_some() {
            return blocked
                .and(Verdict::from_check(
                    def.behavior.has(crate::Behavior::RUNE_TARGET),
                    RejectReason::WrongTargetKind,
                ))
                .and(mana);
        }
        if self.seen_loot(id).is_some() {
            return blocked
                .and(Verdict::Unknown(UnknownReason::HiddenState))
                .and(mana);
        }
        Verdict::Illegal(RejectReason::UnknownTarget)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared cast-target dispatch forwards precomputed readiness/upgrade verdicts without heap allocation"
    )]
    pub(super) fn cast_unit_target(
        &self,
        body: &UnitView,
        mark: &UnitView,
        def: &AbilityDef,
        ally_nova: bool,
        familiar_alt: bool,
        blocked: Verdict,
        mana: Verdict,
    ) -> Verdict {
        let ready = blocked.and(ally_block_verdict(body, mark));
        if ready.is_illegal() {
            return ready;
        }
        let allied = mark.team == body.team;
        if ally_nova {
            return ally_supernova_target(ready, mana, allied, mark);
        }
        if familiar_alt {
            return ready.and(mana);
        }
        if let Some(verdict) = self.cast_special_unit_target(body, mark, def, allied, ready, mana) {
            return verdict;
        }
        let upgrades = self.upgrades_for(body);
        let scepter = || {
            if carries_scepter(body) {
                Some(true)
            } else {
                upgrades.map(|upgrades| upgrades.scepter_blessing)
            }
        };
        let invuln_blocked = crate::ability_blocked_by_invulnerability(
            def.id,
            mark.statuses.bits & StatusFlags::INVULNERABLE != 0,
            mark.statuses.bits & StatusFlags::SONG_SLEEP_ONLY != 0,
        );
        let public_target = targeting::unit_target(
            body,
            mark,
            def,
            scepter,
            self.is_omniscient(),
            invuln_blocked,
        );
        if public_target.is_illegal() {
            return public_target;
        }
        if def.at_an_enemy
            && !crate::hostile_body(
                Some(body.team),
                Some(mark.team),
                mark.hp > 0,
                invuln_blocked,
            )
        {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let kind_verdict = if crate::ability_target_kind(def, Some(mark.kind), allied) {
            Verdict::Legal
        } else if def.id == AbilityId::POISON_ATTACK && !allied && kind_def(mark.kind).structure {
            // Aghanim's Shard allows Viper's Poison Attack to target enemy structures
            // (matching `World::valid_orb`).
            upgrades.map_or(Verdict::Unknown(UnknownReason::HiddenState), |u| {
                Verdict::from_check(u.shard, RejectReason::WrongTargetKind)
            })
        } else {
            Verdict::Illegal(RejectReason::WrongTargetKind)
        };
        if kind_verdict.is_illegal() {
            return kind_verdict;
        }
        let combined = ready.and(public_target).and(kind_verdict).and(mana);
        // Addressability uses shows(), but hostile spells also require can_see().
        // A unit moved after the sight pass can be shown by the former while the
        // cached latter still excludes it. The snapshot does not carry that cache.
        if def.at_an_enemy {
            return combined.and(Verdict::Unknown(UnknownReason::HostilitySight));
        }
        combined
    }

    fn upgrades_for(&self, body: &UnitView) -> Option<HeroUpgrades> {
        if self.player.unit == Some(body.id)
            || readiness::has_effect(body, EffectId::VENGEANCE_HYBRID)
        {
            self.player.upgrades()
        } else {
            Some(HeroUpgrades::default())
        }
    }

    fn keen_conveyance(
        &self,
        body: &UnitView,
        rank: u8,
        target: Target,
        blocked: Verdict,
        mana: Verdict,
    ) -> Verdict {
        let id = match target {
            Target::Pos(_) => {
                return blocked
                    .and(Verdict::Unknown(UnknownReason::HiddenState))
                    .and(mana);
            }
            Target::Unit(id) if self.seen(id) => id,
            Target::Unit(_) => return Verdict::Illegal(RejectReason::UnknownTarget),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => {
                return Verdict::Illegal(RejectReason::WrongTargetKind);
            }
        };
        let Some(mark) = self.seen_unit(id) else {
            return blocked
                .and(Verdict::Unknown(UnknownReason::HiddenState))
                .and(mana);
        };
        if mark.id == body.id
            || mark.team != body.team
            || mark.hp <= 0
            || !crate::heroes::tinker::keen_destination_kind(mark.kind, rank)
        {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        blocked
            .and(Verdict::Unknown(UnknownReason::HiddenState))
            .and(mana)
    }

    fn cast_special_unit_target(
        &self,
        body: &UnitView,
        mark: &UnitView,
        def: &AbilityDef,
        allied: bool,
        ready: Verdict,
        mana: Verdict,
    ) -> Option<Verdict> {
        if def.id == AbilityId::TRICKS_OF_THE_TRADE && mark.id == body.id {
            return Some(Verdict::Illegal(RejectReason::WrongTargetKind));
        }
        if def.id == AbilityId::REACTIVE_TAZER && allied && readiness::spirit_bear(mark) {
            return Some(ready.and(mana));
        }
        // The Scepter that lets Shackles take an ally lets it take a Serpent Ward as well.
        if def.id == AbilityId::SHACKLES
            && allied
            && def.target_team == Some(crate::TargetTeam::Both)
            && readiness::has_effect(mark, EffectId::SERPENT_WARD)
        {
            return Some(ready.and(mana));
        }
        if def.id == AbilityId::TELEKINESIS && allied {
            let kind = kind_def(mark.kind);
            if mark.hp <= 0 || kind.structure || !kind.selectable {
                return Some(Verdict::Illegal(RejectReason::WrongTargetKind));
            }
            let shard = self
                .upgrades_for(body)
                .map_or(Verdict::Unknown(UnknownReason::HiddenState), |upgrades| {
                    Verdict::from_check(upgrades.shard, RejectReason::WrongTargetKind)
                });
            return Some(ready.and(shard).and(mana));
        }
        if def.id == AbilityId::ENCHANT && allied {
            return Some(
                if mark.owner.is_some()
                    && mark.owner == body.owner
                    && mark
                        .effects
                        .iter()
                        .any(|effect| effect.id == EffectId::ENCHANT_DOMINATE)
                {
                    ready.and(mana)
                } else {
                    Verdict::Illegal(RejectReason::WrongTargetKind)
                },
            );
        }
        if def.id == AbilityId::DEATH_PACT {
            if allied {
                return Some(
                    if mark
                        .effects
                        .iter()
                        .any(|effect| effect.id == EffectId::CLINKZ_BURNING_ARMY)
                    {
                        ready.and(mana)
                    } else {
                        Verdict::Illegal(RejectReason::WrongTargetKind)
                    },
                );
            }
            if !kind_def(mark.kind).creep
                || matches!(mark.kind, UnitKind::Roshan | UnitKind::Tormentor)
            {
                return Some(Verdict::Illegal(RejectReason::WrongTargetKind));
            }
        }
        if def.id == AbilityId::DISMEMBER && allied {
            let illusion = readiness::illusion(mark);
            let Some(upgrades) = self.player.upgrades() else {
                return Some(
                    ready
                        .and(Verdict::Unknown(UnknownReason::HiddenState))
                        .and(mana),
                );
            };
            return Some(
                if crate::shard_ally_dismember(
                    def.id,
                    upgrades.shard,
                    crate::AllySwallowTarget {
                        allied,
                        self_target: mark.id == body.id,
                        kind: mark.kind,
                        alive: mark.hp > 0,
                        illusion,
                        invulnerable: mark.statuses.bits & StatusFlags::INVULNERABLE != 0,
                    },
                ) {
                    ready.and(mana)
                } else {
                    Verdict::Illegal(RejectReason::WrongTargetKind)
                },
            );
        }
        None
    }

    fn use_item(&self, body: &UnitView, slot: ItemSlot, target: Target) -> Verdict {
        let at = usize::from(slot.index());
        if !crate::valid_item_slot(at) || crate::in_stash(at) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        if slot == ItemSlot::NEUTRAL {
            if self.neutral_items == Some(false) {
                return Verdict::Illegal(RejectReason::NeutralItemsDisabled);
            }
            let Some(neutral) = body.neutral else {
                return Verdict::Illegal(RejectReason::EmptySlot);
            };
            if neutral.mana_cost().is_none() {
                return Verdict::Unknown(UnknownReason::HiddenState);
            }
            let Some(item) = neutral_as_item(neutral, body.owner.unwrap_or(self.player.slot))
            else {
                return Verdict::Unknown(UnknownReason::HiddenState);
            };
            return self.use_item_view(body, slot, &item, target);
        }
        let Some(item) = item_in(body, slot) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        if item.id == crate::SCEPTER_ITEM
            && let Target::Unit(id) = target
        {
            return self.gift_scepter(body, slot, item, id);
        }
        self.use_item_view(body, slot, item, target)
    }

    fn gift_scepter(
        &self,
        body: &UnitView,
        slot: ItemSlot,
        item: &ItemView,
        id: EntityId,
    ) -> Verdict {
        if !crate::in_inventory(usize::from(slot.index())) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        if self.item_muted_by_owner(body, item) {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        let (pre, _, _) = readiness::item_stages(body, slot, item, false);
        if pre.is_illegal() {
            return pre;
        }
        if !self.seen(id) {
            return Verdict::Illegal(RejectReason::UnknownTarget);
        }
        let Some(ally) = self.seen_unit(id) else {
            return Verdict::Illegal(RejectReason::NotCastable);
        };
        if readiness::copied_bag(self.view, ally)
            || ally.kind != UnitKind::Hero
            || ally.team != body.team
            || ally.hp <= 0
            || (ally.id != body.id && ally.statuses.bits & StatusFlags::UNTARGETABLE != 0)
        {
            return Verdict::Illegal(RejectReason::NotCastable);
        }
        let ally_block = ally_block_verdict(body, ally);
        let target = match self
            .view
            .players
            .iter()
            .find(|player| player.unit == Some(id))
            .and_then(|player| player.upgrades())
        {
            Some(upgrades) => ally_block.and(Verdict::from_check(
                !upgrades.scepter_blessing,
                RejectReason::NotCastable,
            )),
            None => ally_block.and(Verdict::Unknown(UnknownReason::HiddenState)),
        };
        if !target.is_legal() {
            return target;
        }
        pre.and(readiness::item_use_control(body))
    }

    fn use_item_view(
        &self,
        body: &UnitView,
        slot: ItemSlot,
        item: &ItemView,
        target: Target,
    ) -> Verdict {
        let Some(def) = item_def(item.id) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        if !crate::can_use_item_slot(usize::from(slot.index()), def) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        if self.item_muted_by_owner(body, item) {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        let ally = def
            .ally
            .filter(|_| matches!(target, Target::Unit(id) if id != body.id));
        let gives = matches!(ally, Some(crate::AllyUse::Give { .. }));
        let (pre, mana, ctrl) = readiness::item_stages(body, slot, item, gives);
        if pre.is_illegal() {
            return pre;
        }
        let Some(aim) = item.aim else {
            return pre.and(mana).and(ctrl);
        };
        self.use_target(body, item, def, aim, target, None, ally, pre, mana, ctrl)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared item-target dispatch forwards precomputed readiness/mana/control verdicts without heap allocation"
    )]
    pub(super) fn use_target(
        &self,
        body: &UnitView,
        item: &ItemView,
        def: &crate::ItemDef,
        aim: Aim,
        target: Target,
        resolved_mark: Option<&UnitView>,
        ally: Option<crate::AllyUse>,
        pre: Verdict,
        mana: Verdict,
        ctrl: Verdict,
    ) -> Verdict {
        if (ally.is_some() || def.is_allied_unit_mend())
            && resolved_mark.is_none()
            && let Target::Unit(id) = target
            && !self.seen(id)
        {
            return Verdict::Illegal(RejectReason::UnknownTarget);
        }
        if item.id == ItemId::CHAINMAIL && target != Target::Unit(body.id) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let mark = match (resolved_mark, target) {
            (Some(mark), _) => Some(mark),
            (None, Target::Unit(id)) => self.seen_unit(id),
            (None, _) => None,
        };
        if !item_target_fits(body, def, aim, target, ally, mark) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        if resolved_mark.is_none()
            && let Target::Unit(id) | Target::VectorUnit { unit: id, .. } = target
            && !self.seen(id)
        {
            return Verdict::Illegal(RejectReason::UnknownTarget);
        }
        let gives = matches!(ally, Some(crate::AllyUse::Give { .. }));
        let omniscient = self.is_omniscient();
        let mut verdict = mark.map_or(pre, |mark| {
            pre.and(ally_block_verdict(body, mark))
                .and(targeting::item_unit_target(
                    body, mark, def, gives, omniscient,
                ))
        });
        if verdict.is_illegal() {
            return verdict;
        }
        verdict = verdict.and(mana).and(ctrl);
        if verdict.is_illegal() {
            return verdict;
        }
        if def.mana_deficit {
            let receiver = match target {
                Target::Unit(id) if id != body.id => mark,
                _ => Some(body),
            };
            verdict = verdict.and(receiver.map_or(
                Verdict::Unknown(UnknownReason::HiddenState),
                readiness::mana_deficit,
            ));
        }
        if aim == Aim::Building {
            let destination = if def.scroll().is_some() {
                self.scroll_target(body, target)
            } else {
                Verdict::Illegal(RejectReason::WrongTargetKind)
            };
            verdict = verdict.and(destination);
        }
        verdict
    }

    pub(super) fn item_muted_by_owner(&self, body: &UnitView, item: &ItemView) -> bool {
        crate::item_muted_by_owner(item.id, item.owner, body.owner, Some(body.team), |owner| {
            self.view
                .players
                .iter()
                .find(|player| player.slot == owner)
                .map(|player| player.team)
        })
    }

    pub(super) fn scroll_target(&self, body: &UnitView, target: Target) -> Verdict {
        let fits = match target {
            Target::Unit(id) => self.seen_unit(id).is_some_and(|mark| {
                if crate::scroll_target_kind(mark.kind, mark.team == body.team, mark.hp > 0) {
                    return true;
                }
                let tier = readiness::active_items(body)
                    .map(|item| crate::travel_boots_level(item.id))
                    .max()
                    .unwrap_or(0);
                mark.id != body.id
                    && mark.team == body.team
                    && mark.hp > 0
                    && crate::travel_boots_target_kind(tier, mark.kind)
            }),
            Target::None => {
                crate::may_scroll_to_fountain(body.pos, crate::fountain_pos(self.map, body.team))
            }
            Target::Pos(_) => true,
            Target::Vector { .. } | Target::VectorUnit { .. } => false,
        };
        if !fits {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        Verdict::Unknown(UnknownReason::DynamicGround)
    }

    fn glyph(&self) -> Verdict {
        if crate::side_index(self.player.team).is_none() {
            return Verdict::Illegal(RejectReason::NotYourUnit);
        }
        self.view
            .glyphs
            .iter()
            .take(dotaoss_proto::limits::MAX_SEATS)
            .find(|glyph| glyph.team == self.player.team)
            .and_then(|glyph| glyph.ready_after)
            .map_or(Verdict::Unknown(UnknownReason::HiddenState), |left| {
                crate::glyph_refusal(self.player.team, left.count()).into()
            })
    }

    /// A buyback by what the seat's own row tells: whether the hero lies
    /// dead, its gold, the cost, the cooldown, and from what the dead hero
    /// left whether it is rising by a reincarnation.
    fn buyback(&self) -> Verdict {
        let (Some(gold), Some(buyback), Some(net_worth)) = (
            self.player.gold(),
            self.player.buyback(),
            self.player.current_net_worth(),
        ) else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let cost = crate::buyback_cost(net_worth);
        let dead = self.player.respawn_left > Ticks::ZERO;
        let reincarnating = self.player.kit().map(|kit| kit.reincarnating);
        let told = |reincarnating| {
            crate::buyback_refusal(
                dead,
                gold,
                cost,
                self.view.tick.index(),
                buyback.ready_at.index(),
                reincarnating,
            )
        };
        match (reincarnating, told(reincarnating.unwrap_or(false))) {
            (_, Err(reason)) => Verdict::Illegal(reason),
            (Some(_), Ok(())) => Verdict::Legal,
            (None, Ok(())) => Verdict::Unknown(UnknownReason::HiddenState),
        }
    }

    fn talent(&self, body: &UnitView, slot: TalentSlot) -> Verdict {
        if readiness::copied_bag(self.view, body) {
            return Verdict::Illegal(RejectReason::NotAHero);
        }
        if self.player.unit != Some(body.id) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        self.talent_in_seat(slot)
    }

    fn talent_in_seat(&self, slot: TalentSlot) -> Verdict {
        self.view
            .talents
            .iter()
            .take(dotaoss_proto::limits::MAX_SEATS)
            .find(|talent| talent.slot == self.player.slot)
            .and_then(|talent| talent.may_learn)
            .map_or(Verdict::Unknown(UnknownReason::HiddenState), |slots| {
                crate::learning_refusal(slot.index() < TalentSlot::COUNT && slots.has(slot)).into()
            })
    }

    fn upgrade_choice(
        &self,
        body: &UnitView,
        upgrade: UpgradeKind,
        option: core::num::NonZeroU8,
    ) -> Verdict {
        if readiness::copied_bag(self.view, body) {
            return Verdict::Illegal(RejectReason::NotAHero);
        }
        if self.player.unit != Some(body.id) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        let Some(upgrades) = self.player.upgrades() else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let (held, chosen) = match upgrade {
            UpgradeKind::Scepter => (
                upgrades.scepter_blessing || carries_scepter(body),
                upgrades.scepter_option,
            ),
            UpgradeKind::Shard => (upgrades.shard || carries_shard(body), upgrades.shard_option),
        };
        let offered = crate::numbered_upgrade_options_among(
            body.abilities
                .iter()
                .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
                .map(|ability| ability.id),
        );
        crate::upgrade_choice_refusal(held, offered, chosen, option).into()
    }

    fn attribute_bonus(&self, body: &UnitView) -> Verdict {
        if readiness::copied_bag(self.view, body) {
            return Verdict::Illegal(RejectReason::NotAHero);
        }
        if self.player.unit != Some(body.id) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        self.attribute_bonus_in_seat()
    }

    fn attribute_bonus_in_seat(&self) -> Verdict {
        self.view
            .talents
            .iter()
            .take(dotaoss_proto::limits::MAX_SEATS)
            .find(|talent| talent.slot == self.player.slot)
            .and_then(|talent| talent.may_learn_attribute_bonus)
            .map_or(Verdict::Unknown(UnknownReason::HiddenState), |ready| {
                crate::learning_refusal(ready).into()
            })
    }

    fn cheat(&self, cheat: Cheat, has_body: bool) -> Verdict {
        if let Err(reason) = crate::cheat_refusal(
            self.cheats,
            cheat,
            self.catalogue,
            !self.map.rune_spots.is_empty(),
        ) {
            return Verdict::Illegal(reason);
        }
        if !has_body
            && matches!(
                cheat,
                Cheat::ApplyModifier { .. }
                    | Cheat::Stun { .. }
                    | Cheat::Control { .. }
                    | Cheat::ClearModifiers { .. }
                    | Cheat::Teleport { .. }
                    | Cheat::RemoveHero
                    | Cheat::MaxAbilities
                    | Cheat::UnlearnAbilities
                    | Cheat::LearnAbility { .. }
                    | Cheat::ToggleUpgrade { .. }
                    | Cheat::RefreshHero { .. }
                    | Cheat::Restore { .. }
                    | Cheat::SetVitals { .. }
                    | Cheat::SetFacing { .. }
                    | Cheat::Dispel { .. }
                    | Cheat::Hit { .. }
            )
        {
            return Verdict::Illegal(RejectReason::HeroDead);
        }
        // Whether this seat was created by a cheat is not in the scoreboard.
        Verdict::Unknown(UnknownReason::HiddenState)
    }

    pub(super) fn dead(&self, order: &Order) -> Verdict {
        if let &Order::Buy { item } = order {
            return self.buy(item);
        }
        if let &Order::CraftNeutral {
            artifact,
            enchantment,
        } = order
        {
            return self
                .craft_neutral(artifact, enchantment)
                .and(self.pending.pending_craft_neutral());
        }
        if !(ActionControl {
            dead: true,
            ..ActionControl::default()
        })
        .allows(Act::of(order))
        {
            return Verdict::Illegal(RejectReason::HeroDead);
        }
        if Act::of(order) == Act::Learn {
            return self.learn_while_dead(order);
        }
        let Some(kit) = self.player.kit() else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let inventory = InventoryContext::fallen(kit, self.player.stash(), self.player.slot);
        match *order {
            Order::Sell { slot } => inventory.sell(slot),
            Order::Swap { from, to } => inventory.swap(from, to),
            Order::Disassemble { slot } => inventory.disassemble(slot),
            Order::SetCombineLock { slot, .. } => inventory.lock(slot),
            _ => Verdict::Illegal(RejectReason::HeroDead),
        }
    }

    fn learn_while_dead(&self, order: &Order) -> Verdict {
        match *order {
            Order::LearnTalent { talent } => self.talent_in_seat(talent),
            Order::LearnAttributeBonus => self.attribute_bonus_in_seat(),
            Order::Learn { slot } => self
                .player
                .kit()
                .map_or(Verdict::Unknown(UnknownReason::HiddenState), |kit| {
                    Self::learn_in_abilities(&kit.abilities, slot)
                }),
            _ => Verdict::Unknown(UnknownReason::HiddenState),
        }
    }
}

fn item_target_fits(
    body: &UnitView,
    def: &crate::ItemDef,
    aim: Aim,
    target: Target,
    ally: Option<crate::AllyUse>,
    mark: Option<&UnitView>,
) -> bool {
    match crate::item_target(def, ally) {
        ItemTarget::AlliedCombatant => mark.is_some_and(|mark| {
            mark.team == body.team && mark.hp > 0 && crate::is_mendable_unit(mark.kind)
        }),
        ItemTarget::Ally(ally) => mark.is_some_and(|mark| {
            mark.id != body.id
                && mark.team == body.team
                && mark.hp > 0
                && crate::takes_ally_use(ally, mark.kind, readiness::has_bag(mark))
        }),
        ItemTarget::OwnPools => target == Target::None || target == Target::Unit(body.id),
        ItemTarget::Shape => {
            crate::item_aimed_right(def, aim, &target)
                && mark.is_none_or(|mark| crate::item_reaches_kind(def.id, mark.kind))
        }
    }
}

/// Checks one unit order against `facts`, validating bounds and consulting [`Facts::pending`]
/// with zero steady-state heap allocations.
pub fn admit(facts: &Facts<'_>, unit: Option<EntityId>, order: Order, queue: QueueMode) -> Verdict {
    if !facts.bounded() {
        return Verdict::Unknown(UnknownReason::MalformedView);
    }
    facts.admit_bounded(unit, &order, queue)
}

/// Checks one seat-level order against `facts`.
pub fn admit_seat(facts: &Facts<'_>, order: SeatOrder) -> Verdict {
    if !facts.bounded() {
        return Verdict::Unknown(UnknownReason::MalformedView);
    }
    facts.admit_seat_bounded(order)
}

/// Checks one cheat command against `facts`.
pub fn admit_cheat(facts: &Facts<'_>, unit: Option<EntityId>, cheat: &Cheat) -> Verdict {
    if !facts.bounded() {
        return Verdict::Unknown(UnknownReason::MalformedView);
    }
    facts.admit_cheat_bounded(unit, cheat)
}

/// Checks a [`RecordedOrder`] (unit order, seat order, or cheat) against `facts`.
pub fn admit_recorded(facts: &Facts<'_>, order: &RecordedOrder) -> Verdict {
    match order {
        RecordedOrder::Unit { unit, order, queue } => admit(facts, *unit, *order, *queue),
        RecordedOrder::Seat(order) => admit_seat(facts, *order),
        RecordedOrder::Cheat { unit, cheat } => admit_cheat(facts, *unit, cheat),
    }
}

fn check_player_bounded(player: &PlayerView) -> bool {
    use dotaoss_proto::limits::*;
    usize::from(player.slot.index()) < MAX_SEATS
        && player
            .stash()
            .is_none_or(|stash| stash.len() <= STASH_SLOTS)
        && player.kit().is_none_or(|kit| {
            kit.items.len() <= HERO_ITEM_SLOTS && kit.abilities.len() <= MAX_ABILITY_SLOTS
        })
        && player
            .courier_bag()
            .is_none_or(|bag| bag.len() <= COURIER_ITEM_SLOTS)
        && player.neutral_offer().is_none_or(|offer| {
            offer.artifacts.len() <= dotaoss_proto::MAX_NEUTRAL_ARTIFACTS
                && offer.enchantments.len() <= dotaoss_proto::MAX_NEUTRAL_ENCHANTMENTS
        })
}

#[expect(
    clippy::indexing_slicing,
    reason = "slice::windows(2) always yields exact 2-element slices so pair[0] and pair[1] cannot panic"
)]
fn check_bounded(view: &WorldView, player: &PlayerView) -> bool {
    use dotaoss_proto::limits::*;
    check_player_bounded(player)
        && view.units.len() <= MAX_VIEW_UNITS
        && view.players.len() <= MAX_SEATS
        && view.loot.len() <= MAX_SNAPSHOT_LOOT
        && view.runes.len() <= MAX_SNAPSHOT_RUNES
        && view.glyphs.len() <= MAX_SEATS
        && view.talents.len() <= MAX_SEATS
        && view.stock.len() <= MAX_VIEW_STOCK
        && view.scans.len() <= 2
        && view
            .scans
            .iter()
            .all(|scan| scan.radars.len() <= dotaoss_proto::MAX_SCAN_RADARS)
        && view.units.windows(2).all(|pair| pair[0].id < pair[1].id)
        && view.loot.windows(2).all(|pair| pair[0].id < pair[1].id)
        && view.runes.windows(2).all(|pair| pair[0].id < pair[1].id)
        && view.units.iter().all(|unit| {
            unit.abilities.len() <= MAX_ABILITY_SLOTS
                && unit.hidden_abilities().len() <= MAX_HIDDEN_ABILITIES
                && unit.items.len() <= HERO_ITEM_SLOTS
                && unit.effects.len() <= MAX_EFFECTS_PER_UNIT
                && unit.queue().len() <= MAX_QUEUED_ORDERS
                && [unit.pos.x.raw, unit.pos.y.raw, unit.bound.raw]
                    .into_iter()
                    .all(|raw| (0..=Fixed::from_int(crate::rules::MAP_SIZE).raw).contains(&raw))
        })
}
