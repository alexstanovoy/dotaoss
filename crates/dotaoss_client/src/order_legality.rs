//! What the current public view proves about server admission of an order.
//!
//! Admission is checked against this snapshot, before input delay, regeneration or other
//! orders change it. It neither promises eventual execution nor chooses useful actions.
//! Range, damage and deny thresholds commonly affect execution without barring admission.
//! Orders held behind a cast point return Unknown(QueueState): admission now does not
//! prove acceptance when the server validates them again on take-up. A ledger can prove
//! a full queue, but cannot prove that a held item or target will still exist.
//! [`Reservations`] separately tracks conservative future resource budgets.
//!
//! For a living carrier, a charged Town Portal Scroll illustrates why Unknown matters: the starting scroll's
//! free charges cannot be sold, but bought charges can. ItemView omits that provenance,
//! so an otherwise eligible sale is Unknown(PurchaseHistory). A caller that must preserve
//! every potentially legal choice should offer both Legal and Unknown orders, letting
//! the server decide. Unknown must not be relabeled Legal merely to make that choice.
//!
//! ```
//! use dotaoss_client::order_legality::{OrderContext, UnknownReason, Verdict};
//! use dotaoss_core::{Catalogue, DOTA_ID, map_of, rules_for};
//! use dotaoss_proto::{GlyphView, HeroId, Order, PlayerView, RejectReason, RulePreset, SlotId, Team, WorldView};
//! # let player = PlayerView {
//! #     slot: SlotId(0), team: Team::Radiant, hero: HeroId::PUDGE, unit: None,
//! #     level: 1, xp: 0, gold: Some(0), stash: Some(vec![None; 6]), kit: None,
//! #     kills: 0, deaths: 0, assists: 0, respawn_left: 0, abandoned: false, reliable_gold: Some(0),
//! #     creep_score: None, seen_at: Some(1), backpack: None, bought_back_at: None, buyback: None, upgrades: None, scepter_active: None, current_net_worth: None, courier_bag: None, courier_respawn_left: None, death_cost: None, death_time: None,
//! # };
//! # let mut view = WorldView {
//! #     tick: 1, viewer: Some(Team::Radiant), players: vec![player.clone()],
//! #     glyphs: vec![GlyphView { team: Team::Radiant, active_for: 0, ready_after: Some(0), charges: Some(1) }],
//! #     ..Default::default()
//! # };
//! // Use the seat's received view and the match's public map/rules/catalogue parameters.
//! let check = |view: &WorldView| {
//!     OrderContext::new(
//!         view,
//!         &player,
//!         map_of(DOTA_ID),
//!         rules_for(DOTA_ID, RulePreset::SoloMid),
//!         Catalogue::FULL,
//!         false,
//!     )
//!     .check(None, Order::Glyph, false)
//! };
//! assert_eq!(check(&view), Verdict::Legal);
//! view.glyphs[0].ready_after = Some(1);
//! assert_eq!(check(&view), Verdict::Illegal(RejectReason::OnCooldown));
//! // Withheld cooldown evidence cannot establish either result.
//! view.glyphs[0].ready_after = None;
//! assert_eq!(check(&view), Verdict::Unknown(UnknownReason::HiddenState));
//! ```

mod batch;
mod inventory;
mod objective;
mod purchase;
mod readiness;
pub use batch::{PreparedTargetQuery, TargetQuery};
pub use inventory::InventoryContext;
pub(crate) use readiness::{carries_scepter, clone_body};
pub mod pseudo_queue;
mod reservations;
mod targeting;
pub use readiness::{
    ability_readiness, ability_resources, item_readiness, item_resources, mana_affordability,
    mana_deficit,
};
pub use reservations::{
    Reservations, item_in, item_in_with_neutral, order_mana_is_affordable,
    order_mana_is_affordable_with_neutral,
};

use dotaoss_core::control::{Act, ActionControl, Admission, observed_control};
use dotaoss_core::{Catalogue, ItemTarget, MapDef, ability_aimed_right, item_def, kind_def};
use dotaoss_proto::*;
use std::sync::OnceLock;

/// A proof about admission at the state described by the view. An Illegal reason names
/// a failed constraint; the server may report another refusal first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Verdict {
    Legal,
    Illegal(RejectReason),
    Unknown(UnknownReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnknownReason {
    RoundedMana,
    RootState,
    HiddenState,
    DynamicGround,
    QueueState,
    HostilitySight,
    PurchaseHistory,
    MalformedView,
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
    pub const fn is_legal(self) -> bool {
        matches!(self, Self::Legal)
    }
    /// Whether refusal is proven. An exploratory caller can offer every order for
    /// which this is false, preserving choices whose legality is unknown.
    pub const fn is_illegal(self) -> bool {
        matches!(self, Self::Illegal(_))
    }
    /// The proven refusal reason, when the verdict is [`Self::Illegal`].
    pub const fn refusal(self) -> Option<RejectReason> {
        match self {
            Self::Illegal(reason) => Some(reason),
            Self::Legal | Self::Unknown(_) => None,
        }
    }
    pub(super) const fn from_check(holds: bool, reason: RejectReason) -> Self {
        if holds {
            Self::Legal
        } else {
            Self::Illegal(reason)
        }
    }
    pub(super) fn and(self, next: Self) -> Self {
        match (self, next) {
            (Self::Illegal(reason), _) | (_, Self::Illegal(reason)) => Self::Illegal(reason),
            (Self::Unknown(reason), _) | (_, Self::Unknown(reason)) => Self::Unknown(reason),
            _ => Self::Legal,
        }
    }
}

/// What the Scan facts a stream told prove about admission of a [`Scan`](Order::Scan) of the
/// seat's side now: it needs no body and no point (every point is kept on the map), only a
/// charge, and no more scans of the side looking than one side may have. Without the fact
/// (nothing told yet) the order's admission is unknown.
pub fn scan_legality(side: Option<&crate::ScanSide>) -> Verdict {
    let Some(side) = side else {
        return Verdict::Unknown(UnknownReason::HiddenState);
    };
    Verdict::from_check(
        side.ledger.charges > 0 && side.radars.len() < dotaoss_proto::MAX_SCAN_RADARS,
        RejectReason::NoScanCharge,
    )
}

/// What the neutral crafting facts a stream told prove about admission of
/// [`Order::CraftNeutral`], delegating to the shared [`dotaoss_core::craft_neutral_refusal`] rule.
pub fn craft_neutral_legality(
    enabled: bool,
    game_seconds: Option<u32>,
    crafting: Option<&NeutralCraftingView>,
    artifact: u8,
    enchantment: u8,
) -> Verdict {
    if !enabled {
        return Verdict::Illegal(RejectReason::NeutralItemsDisabled);
    }
    let Some(nc) = crafting else {
        return Verdict::Unknown(UnknownReason::HiddenState);
    };
    dotaoss_core::craft_neutral_refusal(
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
    if dotaoss_core::ally_target_may_be_blocked(
        mark.team == body.team,
        mark.id == body.id,
        &mark.effects,
    ) {
        Verdict::Unknown(UnknownReason::HiddenState)
    } else {
        Verdict::Legal
    }
}

fn ally_supernova_target(ready: Verdict, allied: bool, target: &UnitView) -> Verdict {
    if allied && target.kind == UnitKind::Hero && target.hp > 0 {
        ready.and(Verdict::Unknown(UnknownReason::HiddenState))
    } else {
        Verdict::Illegal(RejectReason::WrongTargetKind)
    }
}

fn is_astral_spirit_candidate(body: &UnitView) -> bool {
    matches!(body.kind, UnitKind::CreepNeutral | UnitKind::Summon)
        && body.statuses.bits & StatusFlags::INVULNERABLE != 0
}

fn command_control(body: &UnitView, order: Order) -> Verdict {
    if matches!(
        order,
        Order::Move { .. } | Order::MoveDirection { .. } | Order::Attack { .. }
    ) && readiness::has_effect(body, EffectId::BATTLE_TRANCE)
    {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    let action = Act::of(&order);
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
                        .get(usize::from(slot.0))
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
    // The server lets a taunt, of every control, bar an order to the body: a cast alone has
    // exceptions (Overwhelming Odds in a Duel), which its readiness decides.
    if !matches!(order, Order::Cast { .. }) {
        let taunt = |taunted| ActionControl {
            taunted,
            ..ActionControl::default()
        };
        let known = taunt(observed_control(body).taunted);
        // The effect can outlast a taunter that has died or become untargetable.
        let possible = taunt(readiness::possible_control(
            body,
            dotaoss_core::ModFlags::TAUNTED,
        ));
        match known.admission(possible, action) {
            Admission::Barred => return Verdict::Illegal(RejectReason::Disabled),
            Admission::Undecided => {
                verdict = verdict.and(Verdict::Unknown(UnknownReason::HiddenState))
            }
            Admission::Allowed => {}
        }
    }
    verdict
}

/// A seat's filtered snapshot and the match's public rules. Structural bounds and handle
/// ordering are checked once in [`Self::new`]. Entity lookups binary-search sorted slices,
/// and the first purchase query prepares the hero and courier's shop access for reuse.
/// All slot reads are checked, and no query allocates. Use coherent snapshots from a
/// [`crate::ClientSession`]; malformed or withheld information yields Unknown.
pub struct OrderContext<'a> {
    pub view: &'a WorldView,
    pub player: &'a PlayerView,
    pub map: &'a MapDef,
    pub rules: dotaoss_proto::MatchRules,
    pub catalogue: Catalogue,
    pub cheats: bool,
    prepared_for: (
        &'a WorldView,
        &'a PlayerView,
        &'a MapDef,
        dotaoss_proto::MatchRules,
    ),
    bounded: bool,
    body: Option<&'a UnitView>,
    neutral_items: Option<bool>,
    neutral_crafting: Option<&'a NeutralCraftingView>,
    purchase: OnceLock<purchase::PreparedBuy<'a>>,
    hero_shop_access: OnceLock<dotaoss_core::ShopAccess>,
    hero_copied_bag: OnceLock<bool>,
}

impl<'a> OrderContext<'a> {
    /// Builds an order legality context, validating snapshot bounds and handle ordering once.
    pub fn new(
        view: &'a WorldView,
        player: &'a PlayerView,
        map: &'a MapDef,
        rules: dotaoss_proto::MatchRules,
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
            prepared_for: (view, player, map, rules),
            bounded,
            body,
            neutral_items: None,
            neutral_crafting: None,
            purchase: OnceLock::new(),
            hero_shop_access: OnceLock::new(),
            hero_copied_bag: OnceLock::new(),
        }
    }

    /// Attaches the session's neutral-item rule flag and latest per-seat crafting state so
    /// [`Order::CraftNeutral`] evaluates observable constraints instead of always `Unknown`.
    #[must_use]
    pub fn with_neutral(
        mut self,
        enabled: bool,
        crafting: Option<&'a NeutralCraftingView>,
    ) -> Self {
        self.neutral_items = Some(enabled);
        self.neutral_crafting = crafting;
        self
    }

    pub(super) fn shop(&self) -> dotaoss_core::MapShop<'a> {
        dotaoss_core::MapShop::new(self.map, &self.rules)
    }

    fn prepared_shop(&self) -> bool {
        self.prepared_snapshot()
            && std::ptr::eq(self.map, self.prepared_for.2)
            && self.rules == self.prepared_for.3
    }

    pub(super) fn shop_access_for(&self, body: &UnitView) -> dotaoss_core::ShopAccess {
        let compute = || crate::shop::carrier_access(body, &self.shop());
        if self.prepared_shop() && self.body.is_some_and(|hero| std::ptr::eq(hero, body)) {
            *self.hero_shop_access.get_or_init(compute)
        } else {
            compute()
        }
    }

    pub(super) fn copied_bag_for(&self, body: &UnitView) -> bool {
        if self.prepared_snapshot() && self.body.is_some_and(|hero| std::ptr::eq(hero, body)) {
            *self
                .hero_copied_bag
                .get_or_init(|| readiness::copied_bag(self.view, body))
        } else {
            readiness::copied_bag(self.view, body)
        }
    }
}

impl OrderContext<'_> {
    /// Checks an order against the current snapshot, independently of pseudo-queue
    /// reservations. Known cast-point deferral yields Unknown(QueueState), even with a
    /// complete ledger: admission now cannot prove acceptance at take-up. A named unit
    /// must belong to this seat. Glyph, a buyback and Scan need no body. The snapshot carries no
    /// charges of Scan, so its verdict here is always Unknown(HiddenState): the restated fact
    /// does ([`scan_legality`]).
    pub fn check(&self, unit: Option<EntityId>, order: Order, queue: bool) -> Verdict {
        self.check_prepared(unit, order, queue)
    }

    /// Checks the same admission rules as [`Self::check`]. Keep this context across
    /// queries on the same snapshot to reuse its validation and shop lookups.
    pub fn check_prepared(&self, unit: Option<EntityId>, order: Order, queue: bool) -> Verdict {
        if !self.bounded() {
            return Verdict::Unknown(UnknownReason::MalformedView);
        }
        self.check_bounded(unit, order, queue)
    }

    pub(super) fn resolve_body(&self, unit: Option<EntityId>) -> Option<&UnitView> {
        if unit.is_none_or(|named| self.player.unit == Some(named)) && self.prepared_snapshot() {
            self.body
        } else {
            unit.or(self.player.unit).and_then(|id| self.unit(id))
        }
    }

    /// Whether the seat drives `body`: its own, or one it is told it shares, which may stand on
    /// the other side only in a cheat match, where it is a hero a cheat created.
    pub fn controls(&self, body: &UnitView) -> bool {
        body.controllable_by.map_or(
            body.team == self.player.team && body.owner == Some(self.player.slot),
            |mask| {
                mask & (1u16 << self.player.slot.0) != 0
                    && (body.team == self.player.team || self.cheats)
            },
        )
    }

    pub(super) fn check_bounded(
        &self,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
    ) -> Verdict {
        if self
            .view
            .viewer
            .is_some_and(|side| side != self.player.team)
        {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        if order == Order::Glyph {
            return self.glyph();
        }
        if order == Order::Buyback {
            return self.buyback(unit);
        }
        if order == Order::DebugPause {
            return Verdict::from_check(unit.is_none() && !queue, RejectReason::WrongTargetKind);
        }
        if let Order::EjectFromStash { slot } = order {
            return self.stash_ejection(unit, slot);
        }
        if matches!(order, Order::Scan { .. }) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        if let Order::CraftNeutral {
            artifact,
            enchantment,
        } = order
        {
            return self.craft_neutral(artifact, enchantment);
        }
        let body = self.resolve_body(unit);
        if self.player.respawn_left > 0 && unit.is_none_or(|named| self.player.unit == Some(named))
        {
            return self.dead(order);
        }
        let Some(body) = body else {
            return Verdict::Unknown(UnknownReason::HiddenState);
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
        if queue
            && dotaoss_core::order_queues(order)
            && body.queue.len() >= dotaoss_core::rules::MAX_QUEUED_ORDERS
        {
            return Verdict::Illegal(RejectReason::QueueFull);
        }
        let verdict = if let Some(owner) = body.owner.and_then(|slot| self.view.player(slot))
            && owner.slot != self.player.slot
            && !matches!(order, Order::Cheat { .. })
        {
            Self::new(
                self.view,
                owner,
                self.map,
                self.rules,
                self.catalogue,
                self.cheats,
            )
            .body_order(body, order)
        } else {
            self.body_order(body, order)
        };
        if body.cast.is_some()
            && (queue && dotaoss_core::order_queues(order) || self.waits_for_cast(body, order))
        {
            Verdict::Unknown(UnknownReason::QueueState).and(verdict)
        } else {
            verdict
        }
    }

    /// Adds complete, next-tick issued-order evidence for the selected body's pseudo-queue.
    /// Do not supply a ledger if input delay or another controller could make it incomplete.
    pub fn check_with_ledger(
        &self,
        unit: Option<EntityId>,
        order: Order,
        queue: bool,
        owed: &pseudo_queue::OwedOrders,
    ) -> Verdict {
        let verdict = self.check(unit, order, queue);
        if verdict != Verdict::Unknown(UnknownReason::QueueState) {
            return verdict;
        }
        if !queue
            && dotaoss_core::order_is_cast(order)
            && owed.casts_waiting()
            && owed.len() >= dotaoss_core::rules::MAX_QUEUED_ORDERS
        {
            Verdict::Illegal(RejectReason::QueueFull)
        } else {
            verdict
        }
    }

    pub(super) fn waits_for_cast(&self, body: &UnitView, order: Order) -> bool {
        if dotaoss_core::order_halts(order) {
            return false;
        }
        match order {
            Order::Cast { .. } | Order::Use { .. } => {
                pseudo_queue::cast_def(body, body.neutral.map(|item| item.artifact), order)
                    .is_some_and(|def| !def.immediate)
            }
            _ => dotaoss_core::order_queues(order),
        }
    }

    pub(super) fn bounded(&self) -> bool {
        if self.prepared_snapshot() {
            self.bounded
        } else {
            check_bounded(self.view, self.player)
        }
    }

    fn prepared_snapshot(&self) -> bool {
        // The public input fields can be reassigned by existing callers.
        std::ptr::eq(self.view, self.prepared_for.0)
            && std::ptr::eq(self.player, self.prepared_for.1)
    }

    pub(super) fn unit(&self, id: EntityId) -> Option<&UnitView> {
        self.view.unit(id)
    }

    pub(super) fn loot(&self, id: EntityId) -> Option<&LootView> {
        let index = self
            .view
            .loot
            .binary_search_by_key(&id, |loot| loot.id)
            .ok()?;
        self.view.loot.get(index)
    }

    pub(super) fn rune(&self, id: EntityId) -> Option<&RuneView> {
        let index = self
            .view
            .runes
            .binary_search_by_key(&id, |rune| rune.id)
            .ok()?;
        self.view.runes.get(index)
    }

    pub(super) fn seen(&self, id: EntityId) -> bool {
        self.unit(id).is_some() || self.loot(id).is_some() || self.rune(id).is_some()
    }

    fn craft_neutral(&self, artifact: u8, enchantment: u8) -> Verdict {
        let game_seconds = dotaoss_core::neutral_game_seconds(
            self.view.game_tick(),
            dotaoss_core::rules::Schedule::of(self.rules.pregame_ticks),
        );
        if let Some(reason) =
            dotaoss_core::craft_neutral_observable(self.neutral_items, game_seconds)
        {
            return Verdict::Illegal(reason);
        }
        match self.neutral_items {
            Some(enabled) => craft_neutral_legality(
                enabled,
                game_seconds,
                self.neutral_crafting,
                artifact,
                enchantment,
            ),
            None => Verdict::Unknown(UnknownReason::HiddenState),
        }
    }

    fn learn_in_abilities(abilities: &[AbilityView], slot: AbilitySlot) -> Verdict {
        let Some(ability) = abilities.get(usize::from(slot.0)) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        if ability.id == AbilityId::EMPTY {
            return Verdict::Illegal(RejectReason::EmptySlot);
        }
        match ability.learnable {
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

    fn body_order(&self, body: &UnitView, order: Order) -> Verdict {
        let verdict = match order {
            Order::Move { target } => self.navigation(body, target, false),
            Order::Attack { target } => self.navigation(body, target, true),
            Order::MoveDirection { .. } | Order::Patrol { .. } => Verdict::Legal,
            Order::Learn { slot } => self.learn(body, slot),
            Order::Cast { slot, target } => self.cast(body, slot, target),
            Order::Use { slot, target } => self.use_item(body, slot, target),
            Order::Put { slot, target } => self.put(body, slot, target),
            Order::Take { target } => self.take(body, target),
            Order::Buy { item } => self.buy(item),
            Order::Sell { slot } => self.inventory(body).sell(slot),
            Order::EjectFromStash { slot } => self.stash_ejection(Some(body.id), slot),
            Order::Swap { from, to } => self.inventory(body).swap(from, to),
            Order::SwitchWard { slot } => {
                self.inventory(body).switch(slot).and(Verdict::from_check(
                    observed_control(body).allows(Act::Item),
                    RejectReason::Disabled,
                ))
            }
            Order::ToggleAuto { slot } => {
                targeting::toggle_auto(body, slot, self.upgrades_for(body))
            }
            Order::Disassemble { slot } => self.inventory(body).disassemble(slot),
            Order::SetCombineLock { slot, .. } => self.inventory(body).lock(slot),
            Order::ConsumeEdda { slot } => self.consume_edda(body, slot),
            Order::LearnTalent { talent } => self.talent(body, talent),
            Order::LearnAttributeBonus => self.attribute_bonus(body),
            Order::ChooseUpgrade { upgrade, option } => self.upgrade_choice(body, upgrade, option),
            Order::Cheat { cheat } => self.cheat(cheat, true),
            Order::Glyph => self.glyph(),
            Order::Buyback => self.buyback(Some(body.id)),
            Order::DebugPause => unreachable!("debug pause has no body"),
            Order::Scan { .. } => Verdict::Unknown(UnknownReason::HiddenState),
            Order::CraftNeutral {
                artifact,
                enchantment,
            } => self.craft_neutral(artifact, enchantment),
        };
        command_control(body, order).and(verdict)
    }

    fn consume_edda(&self, body: &UnitView, slot: AbilitySlot) -> Verdict {
        let Some(ability) = body.abilities.get(usize::from(slot.0)) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        if body.kind != UnitKind::Hero
            || readiness::copied_bag(self.view, body)
            || !dotaoss_core::heroes::winter_wyvern::edda_can_upgrade(ability.id)
            || body.abilities.iter().any(|ab| {
                dotaoss_core::heroes::winter_wyvern::edda_can_upgrade(ab.id) && ab.max_level > 4
            })
        {
            return Verdict::Illegal(RejectReason::NotCastable);
        }
        let edda = body
            .items
            .iter()
            .take(dotaoss_core::rules::INVENTORY_SLOTS)
            .flatten()
            .find(|item| {
                item.id == dotaoss_proto::ItemId::ELDWURMS_EDDA
                    && (item.owner == SlotId(u8::MAX)
                        || body.owner.is_none_or(|holder| holder == item.owner))
            });
        let Some(edda) = edda else {
            return Verdict::Illegal(RejectReason::NotCastable);
        };
        if edda.cooldown_left > 0 {
            return Verdict::Illegal(RejectReason::OnCooldown);
        }
        readiness::item_control(body)
    }

    fn navigation(&self, body: &UnitView, target: Target, attack: bool) -> Verdict {
        if matches!(target, Target::Vector { .. } | Target::VectorUnit { .. }) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let Target::Unit(id) = target else {
            return Verdict::Legal;
        };
        if !self.seen(id) {
            return Verdict::Illegal(RejectReason::UnknownTarget);
        }
        match self.unit(id) {
            Some(mark) => self.objective_navigation(body, mark),
            None if attack && self.loot(id).is_some() => self.attack_on_loot(body),
            None => Verdict::Legal,
        }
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
        let Some(ability) = body.abilities.get(usize::from(slot.0)) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        let Some(ready) = self.cast_readiness(body, slot, ability) else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let target =
            dotaoss_core::ability_cast_target(ability.id, ability.aim == Aim::Own, body.id, target);
        self.cast_target(body, ability, target, ready)
    }

    pub(super) fn cast_readiness(
        &self,
        body: &UnitView,
        slot: AbilitySlot,
        ability: &AbilityView,
    ) -> Option<Verdict> {
        if targeting::uncertain_book_slot(body, slot, ability.id) {
            return None;
        }
        let upgrades = self.upgrades_for(body);
        let blessed = upgrades.is_some_and(|upgrades| upgrades.scepter_blessing);
        let owner = crate::OwnerUpgrades {
            upgrades,
            ..crate::OwnerUpgrades::of(body, &self.view.players, &self.view.talents)
        };
        Some(targeting::cast_readiness(body, ability, blessed, owner))
    }

    fn cast_target(
        &self,
        body: &UnitView,
        ability: &AbilityView,
        target: Target,
        ready: Verdict,
    ) -> Verdict {
        let self_target = target == Target::Unit(body.id);
        if matches!(ability.id, AbilityId::REINCARNATION) {
            return if self_target || target == Target::None {
                ready
            } else {
                Verdict::Illegal(RejectReason::WrongTargetKind)
            };
        }
        if (ability.id == AbilityId::DARK_PORTAL && self_target)
            || (ability.id == AbilityId::STATIC_REMNANT && (self_target || target == Target::None))
        {
            return ready;
        }
        if ability.id == AbilityId::ENCHANT_TOTEM
            && ability.aim == Aim::Point
            && matches!(target, Target::Unit(_))
        {
            return if self_target {
                ready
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
        let Some(def) = dotaoss_core::ability_def(effective_id) else {
            return ready;
        };
        if dotaoss_core::relocate_fountain_target(ability.id, &target, body.id) {
            return ready;
        }
        if ability.id == dotaoss_proto::AbilityId::KEEN_TELEPORT {
            return self.keen_conveyance(body, ability.level.unwrap_or(0), target, ready);
        }
        if matches!(
            ability.id,
            AbilityId::DEAD_SHOT | AbilityId::TREE_DANCE | AbilityId::GRAPPLING_CLAW
        ) && matches!(target, Target::Pos(_))
        {
            return ready.and(Verdict::Unknown(UnknownReason::DynamicGround));
        }
        let facts = crate::AbilityEvalContext::observed_for_targeting(body, self.view);
        let def = facts.targeting(def, ability.on);
        let ally_nova = ability.id == AbilityId::SUPERNOVA && matches!(target, Target::Unit(_));
        let familiar_alt = ability.id == AbilityId::STONE_FORM_SELF_CAST
            && ability.on
            && matches!(target, Target::Unit(_) | Target::Pos(_));
        if !familiar_alt && !ability_aimed_right(&def, &target) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let (Target::Unit(id) | Target::VectorUnit { unit: id, .. }) = target else {
            return ready;
        };
        if !self.seen(id) {
            return Verdict::Illegal(RejectReason::UnknownTarget);
        }
        if self.rune(id).is_some() {
            return ready.and(Verdict::from_check(
                def.behavior.has(dotaoss_core::Behavior::RUNE_TARGET),
                RejectReason::WrongTargetKind,
            ));
        }
        let Some(mark) = self.unit(id) else {
            return ready.and(Verdict::Unknown(UnknownReason::HiddenState));
        };
        self.cast_unit_target(body, mark, &def, ally_nova, familiar_alt, ready)
    }

    pub(super) fn cast_unit_target(
        &self,
        body: &UnitView,
        mark: &UnitView,
        def: &dotaoss_core::AbilityDef,
        ally_nova: bool,
        familiar_alt: bool,
        ready: Verdict,
    ) -> Verdict {
        let ready = ready.and(ally_block_verdict(body, mark));
        let allied = mark.team == body.team;
        if ally_nova {
            return ally_supernova_target(ready, allied, mark);
        }
        if familiar_alt {
            return ready;
        }
        if let Some(verdict) = self.cast_special_unit_target(body, mark, def, allied, ready) {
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
        let blocked = dotaoss_core::ability_blocked_by_invulnerability(
            def.id,
            mark.statuses.bits & StatusFlags::INVULNERABLE != 0,
            mark.statuses.bits & StatusFlags::SONG_SLEEP_ONLY != 0,
        );
        let public_target = targeting::unit_target(body, mark, def, scepter, upgrades, blocked);
        if public_target.is_illegal() {
            return public_target;
        }
        if def.at_an_enemy
            && !dotaoss_core::hostile_body(Some(body.team), Some(mark.team), mark.hp > 0, blocked)
        {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let kind_verdict = if dotaoss_core::ability_target_kind(def, Some(mark.kind), allied) {
            Verdict::Legal
        } else if def.id == AbilityId::POISON_ATTACK
            && !allied
            && dotaoss_core::kind_def(mark.kind).structure
        {
            // Aghanim's Shard allows Viper's Poison Attack to target enemy structures
            // (matching `dotaoss_server::World::valid_orb`).
            upgrades.map_or(Verdict::Unknown(UnknownReason::HiddenState), |u| {
                Verdict::from_check(u.shard, RejectReason::WrongTargetKind)
            })
        } else {
            Verdict::Illegal(RejectReason::WrongTargetKind)
        };
        if kind_verdict.is_illegal() {
            return kind_verdict;
        }
        let ready = ready.and(public_target).and(kind_verdict);
        // Addressability uses shows(), but hostile spells also require can_see().
        // A unit moved after the sight pass can be shown by the former while the
        // cached latter still excludes it. The snapshot does not carry that cache.
        if def.at_an_enemy {
            return ready.and(Verdict::Unknown(UnknownReason::HostilitySight));
        }
        ready
    }

    fn upgrades_for(&self, body: &UnitView) -> Option<HeroUpgrades> {
        if self.player.unit == Some(body.id)
            || readiness::has_effect(body, EffectId::VENGEANCE_HYBRID)
        {
            self.player.upgrades
        } else {
            Some(HeroUpgrades::default())
        }
    }

    fn keen_conveyance(
        &self,
        body: &UnitView,
        rank: u8,
        target: Target,
        ready: Verdict,
    ) -> Verdict {
        let id = match target {
            Target::Pos(_) => return ready.and(Verdict::Unknown(UnknownReason::HiddenState)),
            Target::Unit(id) if self.seen(id) => id,
            Target::Unit(_) => return Verdict::Illegal(RejectReason::UnknownTarget),
            Target::None | Target::Vector { .. } | Target::VectorUnit { .. } => {
                return Verdict::Illegal(RejectReason::WrongTargetKind);
            }
        };
        let Some(mark) = self.unit(id) else {
            return ready.and(Verdict::Unknown(UnknownReason::HiddenState));
        };
        if mark.id == body.id
            || mark.team != body.team
            || mark.hp <= 0
            || !dotaoss_core::heroes::tinker::keen_destination_kind(mark.kind, rank)
        {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        ready.and(Verdict::Unknown(UnknownReason::HiddenState))
    }

    fn cast_special_unit_target(
        &self,
        body: &UnitView,
        mark: &UnitView,
        def: &dotaoss_core::AbilityDef,
        allied: bool,
        ready: Verdict,
    ) -> Option<Verdict> {
        if def.id == dotaoss_proto::AbilityId::REACTIVE_TAZER
            && allied
            && readiness::spirit_bear(mark)
        {
            return Some(ready);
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
            return Some(ready.and(shard));
        }
        if def.id == dotaoss_proto::AbilityId::ENCHANT && allied {
            return Some(
                if mark.owner.is_some()
                    && mark.owner == body.owner
                    && mark
                        .effects
                        .iter()
                        .any(|effect| effect.id == EffectId::ENCHANT_DOMINATE)
                {
                    ready
                } else {
                    Verdict::Illegal(RejectReason::WrongTargetKind)
                },
            );
        }
        if def.id == dotaoss_proto::AbilityId::DEATH_PACT {
            if allied {
                return Some(
                    if mark
                        .effects
                        .iter()
                        .any(|effect| effect.id == EffectId::CLINKZ_BURNING_ARMY)
                    {
                        ready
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
        if def.id == dotaoss_proto::AbilityId::DISMEMBER && allied {
            let illusion = readiness::illusion(mark);
            let Some(upgrades) = self.player.upgrades else {
                return Some(ready.and(Verdict::Unknown(UnknownReason::HiddenState)));
            };
            return Some(
                if dotaoss_core::shard_ally_dismember(
                    def.id,
                    upgrades.shard,
                    dotaoss_core::AllySwallowTarget {
                        allied,
                        self_target: mark.id == body.id,
                        kind: mark.kind,
                        alive: mark.hp > 0,
                        illusion,
                        invulnerable: mark.statuses.bits & StatusFlags::INVULNERABLE != 0,
                    },
                ) {
                    ready
                } else {
                    Verdict::Illegal(RejectReason::WrongTargetKind)
                },
            );
        }
        None
    }

    /// Checks the acting body's equipped neutral artifact from the current snapshot.
    pub fn check_use_neutral(
        &self,
        enabled: bool,
        unit: Option<EntityId>,
        target: Target,
        queue: bool,
    ) -> Verdict {
        if !enabled {
            return Verdict::Illegal(RejectReason::NeutralItemsDisabled);
        }
        self.check(
            unit,
            Order::Use {
                slot: ItemSlot::NEUTRAL,
                target,
            },
            queue,
        )
    }

    fn use_item(&self, body: &UnitView, slot: ItemSlot, target: Target) -> Verdict {
        let at = usize::from(slot.0);
        if !dotaoss_core::valid_item_slot(at) || dotaoss_core::in_stash(at) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        if slot == ItemSlot::NEUTRAL {
            if self.neutral_items == Some(false) {
                return Verdict::Illegal(RejectReason::NeutralItemsDisabled);
            }
            let Some(neutral) = body.neutral else {
                return Verdict::Illegal(RejectReason::EmptySlot);
            };
            if neutral.mana_cost.is_none() {
                return Verdict::Unknown(UnknownReason::HiddenState);
            }
            let Some(item) =
                crate::session::neutral_as_item(neutral, body.owner.unwrap_or(self.player.slot))
            else {
                return Verdict::Unknown(UnknownReason::HiddenState);
            };
            return self.use_item_view(body, slot, &item, target);
        }
        let Some(item) = item_in(body, slot) else {
            return Verdict::Illegal(RejectReason::EmptySlot);
        };
        if item.id == dotaoss_core::SCEPTER_ITEM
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
        if !dotaoss_core::in_inventory(usize::from(slot.0)) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        if self.item_muted_by_owner(body, item) {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        if !self.seen(id) {
            return Verdict::Illegal(RejectReason::UnknownTarget);
        }
        let Some(ally) = self.unit(id) else {
            return Verdict::Illegal(RejectReason::NotCastable);
        };
        if !readiness::knows_ability_or_innate(body, AbilityId::GOBLINS_GREED)
            || readiness::has_effect(body, EffectId::BROKEN)
            || readiness::copied_bag(self.view, body)
            || readiness::copied_bag(self.view, ally)
            || ally.id == body.id
            || ally.kind != UnitKind::Hero
            || ally.team != body.team
            || ally.hp <= 0
            || ally.statuses.bits & StatusFlags::UNTARGETABLE != 0
        {
            return Verdict::Illegal(RejectReason::NotCastable);
        }
        let ally_block = ally_block_verdict(body, ally);
        let control = readiness::item_control(body);
        if !control.is_legal() {
            return control;
        }
        match self
            .view
            .players
            .iter()
            .find(|player| player.unit == Some(id))
            .and_then(|player| player.upgrades)
        {
            Some(upgrades) => ally_block.and(Verdict::from_check(
                !upgrades.scepter_blessing,
                RejectReason::NotCastable,
            )),
            None => ally_block.and(Verdict::Unknown(UnknownReason::HiddenState)),
        }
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
        if dotaoss_core::can_use_item_slot(usize::from(slot.0), def)
            && self.item_muted_by_owner(body, item)
        {
            return Verdict::Illegal(RejectReason::ItemRestricted);
        }
        let ally = def
            .ally
            .filter(|_| matches!(target, Target::Unit(id) if id != body.id));
        let gives = matches!(ally, Some(dotaoss_core::AllyUse::Give { .. }));
        let ready = readiness::item_ready(body, slot, item, gives);
        let Some(aim) = item.aim else {
            return ready;
        };
        if item.id == ItemId::CHAINMAIL && target != Target::Unit(body.id) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        if let Target::Unit(id) = target
            && !self.seen(id)
        {
            return Verdict::Illegal(RejectReason::UnknownTarget);
        }
        let mark = match target {
            Target::Unit(id) => self.unit(id),
            _ => None,
        };
        let fits = match dotaoss_core::item_target(def, ally) {
            ItemTarget::AlliedCombatant => mark.is_some_and(|mark| {
                mark.team == body.team && mark.hp > 0 && dotaoss_core::is_mendable_unit(mark.kind)
            }),
            ItemTarget::Ally(ally) => mark.is_some_and(|mark| {
                mark.id != body.id
                    && mark.team == body.team
                    && mark.hp > 0
                    && dotaoss_core::takes_ally_use(ally, mark.kind, readiness::has_bag(mark))
            }),
            ItemTarget::OwnPools => target == Target::None || target == Target::Unit(body.id),
            ItemTarget::Shape => {
                dotaoss_core::item_aimed_right(def, aim, &target)
                    && mark.is_none_or(|mark| dotaoss_core::item_reaches_kind(def.id, mark.kind))
            }
        };
        if !fits {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let ready = mark.map_or(ready, |mark| {
            ready
                .and(ally_block_verdict(body, mark))
                .and(targeting::item_unit_target(body, mark, def, gives))
        });
        let ready = if def.mana_deficit {
            let receiver = match target {
                Target::Unit(id) if id != body.id => self.unit(id),
                _ => Some(body),
            };
            ready.and(receiver.map_or(
                Verdict::Unknown(UnknownReason::HiddenState),
                readiness::mana_deficit,
            ))
        } else {
            ready
        };
        if aim == Aim::Building {
            let destination = if def.scroll().is_some() {
                self.scroll_target(body, target)
            } else {
                Verdict::Illegal(RejectReason::WrongTargetKind)
            };
            return ready.and(destination);
        }
        ready
    }

    pub(super) fn item_muted_by_owner(&self, body: &UnitView, item: &ItemView) -> bool {
        dotaoss_core::item_muted_by_owner(
            item.id,
            item.owner,
            body.owner,
            Some(body.team),
            |owner| {
                self.view
                    .players
                    .iter()
                    .find(|player| player.slot == owner)
                    .map(|player| player.team)
            },
        )
    }

    pub(super) fn scroll_target(&self, body: &UnitView, target: Target) -> Verdict {
        let fits = match target {
            Target::Unit(id) => self.unit(id).is_some_and(|mark| {
                if dotaoss_core::scroll_target_kind(mark.kind, mark.team == body.team, mark.hp > 0)
                {
                    return true;
                }
                let tier = readiness::active_items(body)
                    .map(|item| dotaoss_core::travel_boots_level(item.id))
                    .max()
                    .unwrap_or(0);
                mark.id != body.id
                    && mark.team == body.team
                    && mark.hp > 0
                    && dotaoss_core::travel_boots_target_kind(tier, mark.kind)
            }),
            Target::None => dotaoss_core::may_scroll_to_fountain(
                body.pos,
                dotaoss_core::fountain_pos(self.map, body.team),
            ),
            Target::Pos(_) => true,
            Target::Vector { .. } | Target::VectorUnit { .. } => false,
        };
        if !fits {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        Verdict::Unknown(UnknownReason::DynamicGround)
    }

    fn glyph(&self) -> Verdict {
        if self.player.team == Team::Neutral {
            return Verdict::Illegal(RejectReason::NotYourUnit);
        }
        self.view
            .glyphs
            .iter()
            .take(dotaoss_proto::limits::MAX_SEATS)
            .find(|glyph| glyph.team == self.player.team)
            .and_then(|glyph| glyph.ready_after)
            .map_or(Verdict::Unknown(UnknownReason::HiddenState), |left| {
                dotaoss_core::glyph_refusal(self.player.team, left).into()
            })
    }

    /// A buyback by what the seat's own row tells: whether the hero lies
    /// dead, its gold, the cost, the cooldown, and from what the dead hero
    /// left whether it is rising by a reincarnation.
    fn buyback(&self, named: Option<EntityId>) -> Verdict {
        if let Some(named) = named.filter(|named| self.player.unit != Some(*named)) {
            return match self.unit(named).map(|unit| unit.owner) {
                Some(owner) if owner == Some(self.player.slot) => {
                    Verdict::Illegal(RejectReason::NotAHero)
                }
                Some(_) => Verdict::Illegal(RejectReason::NotYourUnit),
                None => Verdict::Unknown(UnknownReason::HiddenState),
            };
        }
        let (Some(gold), Some(buyback)) = (self.player.gold, self.player.buyback) else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let dead = self.player.respawn_left > 0;
        let reincarnating = self.player.kit.as_ref().map(|kit| kit.reincarnating);
        let told = |reincarnating| {
            dotaoss_core::buyback_refusal(
                dead,
                gold,
                buyback.cost,
                self.view.tick,
                buyback.ready_at,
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
                dotaoss_core::learning_refusal(slot.0 < TalentSlot::COUNT && slots.has(slot)).into()
            })
    }

    fn upgrade_choice(&self, body: &UnitView, upgrade: UpgradeKind, option: u8) -> Verdict {
        if readiness::copied_bag(self.view, body) {
            return Verdict::Illegal(RejectReason::NotAHero);
        }
        if self.player.unit != Some(body.id) {
            return Verdict::Unknown(UnknownReason::HiddenState);
        }
        let Some(upgrades) = self.player.upgrades else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let (held, chosen) = match upgrade {
            UpgradeKind::Scepter => (
                upgrades.scepter_blessing || readiness::carries_scepter(body),
                upgrades.scepter_option,
            ),
            UpgradeKind::Shard => (
                upgrades.shard || readiness::carries_shard(body),
                upgrades.shard_option,
            ),
        };
        let offered = dotaoss_core::numbered_upgrade_options_among(
            body.abilities
                .iter()
                .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
                .map(|ability| ability.id),
        );
        dotaoss_core::upgrade_choice_refusal(held, offered, chosen, option).into()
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
                dotaoss_core::learning_refusal(ready).into()
            })
    }

    fn cheat(&self, cheat: Cheat, has_body: bool) -> Verdict {
        if let Err(reason) = dotaoss_core::cheat_refusal(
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

    pub(super) fn dead(&self, order: Order) -> Verdict {
        if let Order::Buy { item } = order {
            return self.buy(item);
        }
        if let Order::Cheat { cheat } = order {
            return self.cheat(cheat, false);
        }
        if !(ActionControl {
            dead: true,
            ..ActionControl::default()
        })
        .allows(Act::of(&order))
        {
            return Verdict::Illegal(RejectReason::HeroDead);
        }
        if Act::of(&order) == Act::Learn {
            return self.learn_while_dead(order);
        }
        let Some(kit) = self.player.kit.as_ref() else {
            return Verdict::Unknown(UnknownReason::HiddenState);
        };
        let inventory =
            InventoryContext::fallen(kit, self.player.stash.as_deref(), self.player.slot);
        match order {
            Order::Sell { slot } => inventory.sell(slot),
            Order::Swap { from, to } => inventory.swap(from, to),
            Order::Disassemble { slot } => inventory.disassemble(slot),
            Order::SetCombineLock { slot, .. } => inventory.lock(slot),
            _ => Verdict::Illegal(RejectReason::HeroDead),
        }
    }
    fn learn_while_dead(&self, order: Order) -> Verdict {
        match order {
            Order::LearnTalent { talent } => self.talent_in_seat(talent),
            Order::LearnAttributeBonus => self.attribute_bonus_in_seat(),
            Order::Learn { slot } => self
                .player
                .kit
                .as_ref()
                .map_or(Verdict::Unknown(UnknownReason::HiddenState), |kit| {
                    Self::learn_in_abilities(&kit.abilities, slot)
                }),
            _ => unreachable!("only learning orders reach this check"),
        }
    }
}

fn check_bounded(view: &WorldView, player: &PlayerView) -> bool {
    use dotaoss_proto::limits::*;
    usize::from(player.slot.0) < MAX_SEATS
        && view.units.len() <= MAX_VIEW_UNITS
        && view.players.len() <= MAX_SEATS
        && view.loot.len() <= MAX_SNAPSHOT_LOOT
        && view.runes.len() <= MAX_SNAPSHOT_RUNES
        && view.glyphs.len() <= MAX_SEATS
        && view.talents.len() <= MAX_SEATS
        && view.stock.len() <= MAX_VIEW_STOCK
        && player
            .stash
            .as_ref()
            .is_none_or(|stash| stash.len() <= STASH_SLOTS)
        && player.kit.as_ref().is_none_or(|kit| {
            kit.items.len() <= HERO_ITEM_SLOTS && kit.abilities.len() <= MAX_ABILITY_SLOTS
        })
        && player
            .courier_bag
            .as_ref()
            .is_none_or(|bag| bag.len() <= COURIER_ITEM_SLOTS)
        && view.units.windows(2).all(|pair| pair[0].id < pair[1].id)
        && view.loot.windows(2).all(|pair| pair[0].id < pair[1].id)
        && view.runes.windows(2).all(|pair| pair[0].id < pair[1].id)
        && view.units.iter().all(|unit| {
            unit.abilities.len() <= MAX_ABILITY_SLOTS
                && unit.items.len() <= HERO_ITEM_SLOTS
                && unit.effects.len() <= MAX_EFFECTS_PER_UNIT
                && unit.queue.len() <= MAX_QUEUED_ORDERS
                && [unit.pos.x.raw, unit.pos.y.raw, unit.bound.raw]
                    .into_iter()
                    .all(|raw| {
                        (0..=Fixed::from_int(dotaoss_core::rules::MAP_SIZE).raw).contains(&raw)
                    })
        })
}

#[cfg(test)]
mod prepared_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::order_legality::pseudo_queue::tests::dummy_body;

    #[test]
    fn order_legality_a_proven_refusal_wins_over_uncertainty_in_either_order() {
        let unknown = Verdict::Unknown(UnknownReason::QueueState);
        let illegal = Verdict::Illegal(RejectReason::WrongTargetKind);
        assert_eq!(unknown.and(illegal), illegal);
        assert_eq!(illegal.and(unknown), illegal);
        assert_eq!(unknown.and(Verdict::Legal), unknown);
        assert_eq!(Verdict::Legal.and(unknown), unknown);
    }

    pub(super) fn sample_ability_slot(
        id: AbilityId,
        level: u8,
        max_level: u8,
        passive: bool,
        learnable: Option<bool>,
    ) -> AbilityView {
        AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id,
            level: Some(level),
            max_level,
            cooldown_left: 0,
            mana_cost: Some(50),
            range: Some(200),
            aim: Aim::Own,
            passive,
            on: false,
            learnable,
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        }
    }

    pub(super) fn sample_learn_player(unit: EntityId) -> PlayerView {
        PlayerView {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::SHADOW_FIEND,
            unit: Some(unit),
            level: 1,
            xp: 0,
            gold: Some(600),
            stash: Some(vec![None; 6]),
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: Some(1),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: None,
            current_net_worth: None,
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_cost: None,
            death_time: None,
        }
    }

    #[test]
    fn learn_order_validates_slot_bounds_and_learnable_state() {
        let mut hero = dummy_body(300, false);
        hero.abilities = vec![
            sample_ability_slot(AbilityId::RAZE_NEAR, 0, 4, false, Some(true)),
            sample_ability_slot(AbilityId::NECROMASTERY, 4, 4, true, Some(false)),
            sample_ability_slot(AbilityId::REQUIEM, 0, 3, false, None),
            sample_ability_slot(AbilityId::EMPTY, 0, 0, true, None),
        ];
        let player = sample_learn_player(hero.id);
        let view = WorldView {
            tick: 1,
            viewer: Some(Team::Radiant),
            units: vec![hero],
            players: vec![player.clone()],
            ..Default::default()
        };
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let ctx = OrderContext::new(
            &view,
            &player,
            map,
            dotaoss_core::solo_mid_rules(map),
            Catalogue::FULL,
            false,
        );
        let check = |slot| {
            ctx.check(
                None,
                Order::Learn {
                    slot: AbilitySlot(slot),
                },
                false,
            )
        };
        assert_eq!(check(0), Verdict::Legal);
        assert_eq!(check(1), Verdict::Illegal(RejectReason::CannotLearn));
        assert_eq!(check(2), Verdict::Unknown(UnknownReason::HiddenState));
        assert_eq!(check(3), Verdict::Illegal(RejectReason::EmptySlot));
        assert_eq!(check(5), Verdict::Illegal(RejectReason::EmptySlot));
    }

    #[test]
    fn grisgris_in_the_neutral_slot_can_be_consumed_under_wire_v2() {
        let mut hero = dummy_body(300, false);
        hero.neutral = Some(dotaoss_proto::NeutralEquipmentView {
            artifact: ItemId::GRISGRIS,
            enchantment: None,
            cooldown_left: 0,
            mana_cost: Some(0),
            active: false,
        });
        let player = sample_learn_player(hero.id);
        let view = WorldView {
            tick: 1,
            viewer: Some(Team::Radiant),
            units: vec![hero],
            players: vec![player.clone()],
            ..WorldView::default()
        };
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let ctx = OrderContext::new(
            &view,
            &player,
            map,
            dotaoss_core::solo_mid_rules(map),
            Catalogue::FULL,
            false,
        );
        assert_eq!(
            ctx.check(
                None,
                Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    target: Target::None
                },
                false
            ),
            Verdict::Legal
        );
    }

    #[test]
    fn ability_readiness_checks_root_only_for_root_sensitive_casts() {
        let root_blocked = dotaoss_core::ABILITIES
            .iter()
            .find(|def| def.root_disables() && !def.passive && !def.hidden)
            .expect("root-disabled ability");
        let unblocked = dotaoss_core::ABILITIES
            .iter()
            .find(|def| {
                !def.root_disables() && !def.passive && !def.hidden && !def.hidden_caster_control()
            })
            .expect("non-root-disabled ability");
        let mut unit = dummy_body(500, false);
        let ability = AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id: root_blocked.id,
            level: Some(1),
            max_level: root_blocked.max_level,
            cooldown_left: 0,
            mana_cost: Some(50),
            range: Some(1000),
            aim: root_blocked.aim,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        };
        let mut free_ability = ability;
        free_ability.id = unblocked.id;
        assert_eq!(ability_readiness(&unit, &ability), Verdict::Legal);
        unit.statuses.bits |= StatusFlags::ROOTED;
        assert_eq!(ability_readiness(&unit, &free_ability), Verdict::Legal);
        assert_eq!(
            ability_readiness(&unit, &ability),
            Verdict::Illegal(RejectReason::Disabled)
        );
    }

    #[test]
    fn ability_readiness_allows_castable_hidden_abilities_in_active_hud_slots() {
        let unit = dummy_body(500, false);
        let mk_view = |id: AbilityId| {
            let def = dotaoss_core::ability_def(id);
            AbilityView {
                alternate_action: None,
                enabled: None,
                visible: true,
                id,
                level: Some(1),
                max_level: def.map_or(1, |d| d.max_level),
                cooldown_left: 0,
                mana_cost: Some(50),
                range: Some(def.map_or(0, |d| d.range)),
                aim: def.map_or(Aim::Own, |d| d.aim),
                passive: false,
                on: false,
                learnable: Some(false),
                charges: 0,
                charge_restore_left: 0,
                courier_role: None,
            }
        };
        // Kez Sai stance, Invoker invoked spells, Morphling Attribute Shift Str, and Meepo Dig
        // all carry `def.hidden == true` in Dota VDF, yet are actively cast from HUD slots.
        for castable_hidden in [
            AbilityId::FALCON_RUSH,
            AbilityId::COLD_SNAP,
            AbilityId::ATTRIBUTE_SHIFT_STR,
            AbilityId::MEEPO_PETRIFY,
        ] {
            assert!(
                dotaoss_core::ability_def(castable_hidden).is_some_and(|d| d.hidden),
                "{castable_hidden:?} expected hidden in dotaoss_core"
            );
            assert_eq!(
                ability_readiness(&unit, &mk_view(castable_hidden)),
                Verdict::Legal,
                "{castable_hidden:?} in an active HUD slot must be castable"
            );
        }
        // Empty slots and universal map-interaction abilities (`every_unit`) remain EmptySlot.
        assert_eq!(
            ability_readiness(&unit, &mk_view(AbilityId::EMPTY)),
            Verdict::Illegal(RejectReason::EmptySlot)
        );
        assert_eq!(
            ability_readiness(&unit, &mk_view(AbilityId::CAPTURE)),
            Verdict::Illegal(RejectReason::EmptySlot)
        );
    }

    #[test]
    fn check_use_neutral_and_consume_edda_enforce_control_slot_and_unit_kind() {
        let mut hero = dummy_body(500, false);
        hero.owner = Some(SlotId(0));
        hero.team = Team::Radiant;
        let mut courier = dummy_body(500, false);
        courier.id = EntityId {
            idx: 2,
            generation: 1,
        };
        courier.kind = UnitKind::Courier;
        courier.hero = None;
        courier.owner = Some(SlotId(0));
        courier.team = Team::Radiant;

        let mut player = PlayerView {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
            unit: Some(hero.id),
            level: 6,
            xp: 0,
            gold: Some(600),
            stash: Some(vec![None; 6]),
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: Some(1),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: None,
            current_net_worth: None,
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_cost: None,
            death_time: None,
        };

        let neutral_item = ItemView {
            alternate_action: None,
            id: ItemId::BLINK_DAGGER,
            charges: None,
            cooldown_left: 0,
            mute_left: 0,
            mode: None,
            mana_cost: 0,
            range: 1200,
            aim: Some(Aim::Point),
            owner: SlotId(0),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        };

        // 1. Courier must NOT be allowed to use ItemSlot::NEUTRAL.
        let view_courier = WorldView {
            tick: 10,
            viewer: Some(Team::Radiant),
            players: vec![player.clone()],
            units: vec![hero.clone(), courier.clone()],
            ..Default::default()
        };
        let ctx = OrderContext::new(
            &view_courier,
            &player,
            dotaoss_core::map_of(dotaoss_core::DOTA_ID),
            dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
            Catalogue::FULL,
            false,
        );
        assert_eq!(
            ctx.check_use_neutral(
                true,
                Some(courier.id),
                Target::Pos(Vec2::from_ints(500, 500)),
                false,
            ),
            Verdict::Illegal(RejectReason::EmptySlot),
            "courier cannot use hero neutral slot"
        );

        // 2. Hero under Infest cannot use neutral item (command_control).
        let mut infested_hero = hero.clone();
        infested_hero.neutral = Some(dotaoss_proto::NeutralEquipmentView {
            artifact: neutral_item.id,
            enchantment: None,
            cooldown_left: 0,
            mana_cost: Some(neutral_item.mana_cost),
            active: true,
        });
        infested_hero.effects.push(EffectView {
            effective_controls: 0,
            id: EffectId::INFEST,
            ticks_left: None,
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: None,
        });
        let view_infest = WorldView {
            tick: 10,
            viewer: Some(Team::Radiant),
            players: vec![player.clone()],
            units: vec![infested_hero],
            ..Default::default()
        };
        let ctx_inf = OrderContext::new(
            &view_infest,
            &player,
            dotaoss_core::map_of(dotaoss_core::DOTA_ID),
            dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
            Catalogue::FULL,
            false,
        );
        assert_eq!(
            ctx_inf.check_use_neutral(true, None, Target::Pos(Vec2::from_ints(500, 500)), false,),
            Verdict::Illegal(RejectReason::Disabled),
            "check_use_neutral must enforce command_control (Infest)"
        );

        // 3. ConsumeEdda must ignore backpack slots (slots 6..9) and foreign owners!
        let mut edda_hero = hero.clone();
        edda_hero.abilities = vec![AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id: AbilityId::MEAT_HOOK,
            level: Some(4),
            max_level: 4,
            cooldown_left: 0,
            mana_cost: Some(110),
            range: Some(1300),
            aim: Aim::Point,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        }];
        let mut edda_item = neutral_item;
        edda_item.id = ItemId::ELDWURMS_EDDA;
        edda_item.aim = None;
        edda_hero.items = vec![None, None, None, None, None, None, Some(edda_item)];
        player.unit = Some(edda_hero.id);
        let view_edda = WorldView {
            tick: 10,
            viewer: Some(Team::Radiant),
            players: vec![player.clone()],
            units: vec![edda_hero],
            ..Default::default()
        };
        let ctx_edda = OrderContext::new(
            &view_edda,
            &player,
            dotaoss_core::map_of(dotaoss_core::DOTA_ID),
            dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
            Catalogue::FULL,
            false,
        );
        assert_eq!(
            ctx_edda.check(
                None,
                Order::ConsumeEdda {
                    slot: AbilitySlot(0)
                },
                false
            ),
            Verdict::Illegal(RejectReason::NotCastable),
            "ConsumeEdda must not search backpack slots"
        );
    }

    #[test]
    fn a17_shard_poison_attack_allows_enemy_structures() {
        let mut viper = dummy_body(500, false);
        viper.id = EntityId {
            idx: 1,
            generation: 0,
        };
        viper.team = Team::Radiant;
        viper.owner = Some(SlotId(0));
        viper.hero = Some(HeroId::VIPER);
        viper.abilities = vec![AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id: AbilityId::POISON_ATTACK,
            level: Some(4),
            max_level: 4,
            cooldown_left: 0,
            mana_cost: Some(24),
            range: Some(600),
            aim: Aim::Unit,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        }];
        let mut enemy_tower = dummy_body(0, false);
        enemy_tower.id = EntityId {
            idx: 2,
            generation: 0,
        };
        enemy_tower.kind = UnitKind::Tower;
        enemy_tower.hero = None;
        enemy_tower.team = Team::Dire;
        let mut invuln_tower = enemy_tower.clone();
        invuln_tower.id = EntityId {
            idx: 3,
            generation: 0,
        };
        invuln_tower.statuses.bits |= StatusFlags::INVULNERABLE;
        let mut allied_tower = enemy_tower.clone();
        allied_tower.id = EntityId {
            idx: 4,
            generation: 0,
        };
        allied_tower.team = Team::Radiant;
        let check_for = |upgrades: Option<HeroUpgrades>, target: EntityId| {
            let player = PlayerView {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::VIPER,
                unit: Some(viper.id),
                level: 15,
                xp: 0,
                gold: Some(600),
                stash: Some(vec![None; 6]),
                kit: None,
                kills: 0,
                deaths: 0,
                assists: 0,
                respawn_left: 0,
                creep_score: None,
                seen_at: Some(1),
                backpack: None,
                bought_back_at: None,
                buyback: None,
                upgrades,
                scepter_active: None,
                current_net_worth: None,
                courier_bag: None,
                courier_respawn_left: None,
                reliable_gold: None,
                abandoned: false,
                death_cost: None,
                death_time: None,
            };
            let view = WorldView {
                tick: 100,
                viewer: Some(Team::Radiant),
                players: vec![player.clone()],
                units: vec![
                    viper.clone(),
                    enemy_tower.clone(),
                    invuln_tower.clone(),
                    allied_tower.clone(),
                ],
                ..Default::default()
            };
            let ctx = OrderContext::new(
                &view,
                &player,
                dotaoss_core::map_of(dotaoss_core::DOTA_ID),
                dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
                Catalogue::FULL,
                false,
            );
            ctx.check(
                None,
                Order::Cast {
                    slot: AbilitySlot(0),
                    target: Target::Unit(target),
                },
                false,
            )
        };
        // Without Shard: enemy tower is rejected.
        assert_eq!(
            check_for(Some(HeroUpgrades::default()), enemy_tower.id),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        // With Shard: enemy tower is allowed (only HostilitySight unknown, matching enemy heroes).
        assert_eq!(
            check_for(
                Some(HeroUpgrades {
                    shard: true,
                    ..Default::default()
                }),
                enemy_tower.id
            ),
            Verdict::Unknown(UnknownReason::HostilitySight),
            "Shard Poison Attack must be accepted on enemy structures"
        );
        // With Shard: invulnerable or allied tower stays rejected.
        assert_eq!(
            check_for(
                Some(HeroUpgrades {
                    shard: true,
                    ..Default::default()
                }),
                invuln_tower.id
            ),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        assert_eq!(
            check_for(
                Some(HeroUpgrades {
                    shard: true,
                    ..Default::default()
                }),
                allied_tower.id
            ),
            Verdict::Illegal(RejectReason::WrongTargetKind)
        );
        // Hidden upgrades: Unknown (not Illegal).
        assert!(
            matches!(check_for(None, enemy_tower.id), Verdict::Unknown(_)),
            "unknown shard state on enemy structure must not be Illegal"
        );
    }

    #[test]
    fn riki_smoke_screen_marks_ally_ability_and_item_targeting_unknown_while_self_stays_legal() {
        let mut caster = dummy_body(500, false);
        caster.id = EntityId {
            idx: 1,
            generation: 0,
        };
        caster.team = Team::Radiant;
        caster.owner = Some(SlotId(0));
        caster.hero = Some(HeroId::ABADDON);
        caster.abilities = vec![AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id: AbilityId::APHOTIC_SHIELD,
            level: Some(1),
            max_level: 4,
            cooldown_left: 0,
            mana_cost: Some(95),
            range: Some(500),
            aim: Aim::Unit,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        }];
        let smoke = EffectView {
            effective_controls: 0,
            id: EffectId::RIKI_SMOKE_SCREEN,
            ticks_left: Some(30),
            stacks: None,
            caster: None,
            inflictor: None,
            ticks_total: None,
        };
        caster.effects = vec![smoke];
        let force_staff = dotaoss_core::item_by_key("item_force_staff").expect("Force Staff");
        caster.items = vec![None; 9];
        caster.items[0] = Some(ItemView {
            alternate_action: None,
            id: force_staff,
            charges: None,
            cooldown_left: 0,
            mute_left: 0,
            mode: None,
            mana_cost: 150,
            range: 550,
            aim: Some(Aim::Unit),
            owner: SlotId(0),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        });

        let mut ally = dummy_body(500, false);
        ally.id = EntityId {
            idx: 2,
            generation: 0,
        };
        ally.team = Team::Radiant;
        ally.owner = Some(SlotId(1));
        ally.hero = Some(HeroId::AXE);
        ally.effects = vec![smoke];

        let player = PlayerView {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::ABADDON,
            unit: Some(caster.id),
            level: 6,
            xp: 0,
            gold: Some(600),
            stash: Some(vec![None; 6]),
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: Some(1),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: Some(HeroUpgrades::default()),
            scepter_active: None,
            current_net_worth: None,
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_cost: None,
            death_time: None,
        };
        let view = WorldView {
            tick: 100,
            viewer: Some(Team::Radiant),
            players: vec![player.clone()],
            units: vec![caster.clone(), ally.clone()],
            ..Default::default()
        };
        let ctx = OrderContext::new(
            &view,
            &player,
            dotaoss_core::map_of(dotaoss_core::DOTA_ID),
            dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
            Catalogue::FULL,
            false,
        );

        // Self-cast inside Smoke Screen stays Legal.
        assert_eq!(
            ctx.check(
                None,
                Order::Cast {
                    slot: AbilitySlot(0),
                    target: Target::Unit(caster.id),
                },
                false,
            ),
            Verdict::Legal
        );
        assert_eq!(
            ctx.check(
                None,
                Order::Use {
                    slot: ItemSlot(0),
                    target: Target::Unit(caster.id),
                },
                false,
            ),
            Verdict::Legal
        );
        // Ally inside Smoke Screen must yield Unknown(HiddenState), never Legal.
        assert_eq!(
            ctx.check(
                None,
                Order::Cast {
                    slot: AbilitySlot(0),
                    target: Target::Unit(ally.id),
                },
                false,
            ),
            Verdict::Unknown(UnknownReason::HiddenState)
        );
        assert_eq!(
            ctx.check(
                None,
                Order::Use {
                    slot: ItemSlot(0),
                    target: Target::Unit(ally.id),
                },
                false,
            ),
            Verdict::Unknown(UnknownReason::HiddenState)
        );
    }

    #[test]
    fn v10_cheats_reject_unbounded_dead_and_no_cheats_consistently() {
        let dead_player = PlayerView {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::PUDGE,
            unit: None,
            level: 1,
            xp: 0,
            gold: Some(600),
            stash: None,
            kit: None,
            kills: 0,
            deaths: 1,
            assists: 0,
            respawn_left: 60,
            creep_score: None,
            seen_at: None,
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: None,
            current_net_worth: None,
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_cost: None,
            death_time: None,
        };
        let view = WorldView::default();
        let ctx_on = OrderContext::new(
            &view,
            &dead_player,
            dotaoss_core::map_of(dotaoss_core::DOTA_ID),
            dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
            Catalogue::FULL,
            true,
        );
        // Unbounded cheat fails with BadCheat before body check.
        assert_eq!(
            ctx_on.check(
                None,
                Order::Cheat {
                    cheat: Cheat::Hit {
                        target: Target::None,
                        amount: 0,
                        kind: DamageKind::Pure,
                        attributed: true,
                    },
                },
                false,
            ),
            Verdict::Illegal(RejectReason::BadCheat)
        );
        // Living-body cheats fail with HeroDead when hero has no body.
        for cheat in [
            Cheat::SetVitals {
                target: Target::None,
                hp: Some(100),
                mana: None,
            },
            Cheat::SetFacing {
                target: Target::None,
                toward: Vec2::from_ints(100, 100),
            },
            Cheat::Dispel {
                target: Target::None,
                strong: false,
                buffs: false,
            },
            Cheat::Hit {
                target: Target::None,
                amount: 100,
                kind: DamageKind::Pure,
                attributed: true,
            },
        ] {
            assert_eq!(
                ctx_on.check(None, Order::Cheat { cheat }, false),
                Verdict::Illegal(RejectReason::HeroDead),
                "{cheat:?}"
            );
        }
        // Cheats disabled fails with NoCheats.
        let ctx_off = OrderContext::new(
            &view,
            &dead_player,
            dotaoss_core::map_of(dotaoss_core::DOTA_ID),
            dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid),
            Catalogue::FULL,
            false,
        );
        assert_eq!(
            ctx_off.check(
                None,
                Order::Cheat {
                    cheat: Cheat::ReliableGold { amount: 100 },
                },
                false,
            ),
            Verdict::Illegal(RejectReason::NoCheats)
        );
    }
}
