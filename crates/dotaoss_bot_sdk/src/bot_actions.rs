//! Controller intent belongs to the client that issues it, independently of unit animation.
use dotaoss_proto::{
    AbilityId, EntityId, EventKind, Fixed, Inflictor, ItemId, Order, StatusFlags, Target,
    UnitActionPhase, UnitView,
};

/// Maximum waiting entries per controlled body.
pub const BOT_ACTION_CAPACITY: usize = dotaoss_core::rules::MAX_QUEUED_ORDERS;
/// Safety bound for an action whose effect cannot be identified from the received sheet.
pub const UNKNOWN_EFFECT_TIMEOUT_TICKS: u32 = 5 * dotaoss_core::rules::TICKS_PER_SECOND;
/// Safety bound for an item request with no observed application or refusal.
pub const ITEM_ACTION_TIMEOUT_TICKS: u32 = 5 * dotaoss_core::rules::TICKS_PER_SECOND;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotActionType {
    Idle,
    MoveTo,
    MoveToWaypoint,
    MoveDirectly,
    Attack,
    AttackMove,
    UseAbility,
    PickUpRune,
    PickUpItem,
    DropItem,
    Delay,
}
impl BotActionType {
    fn reported(self) -> Self {
        match self {
            Self::MoveToWaypoint => Self::MoveTo,
            kind => kind,
        }
    }
}

/// Whether a unit stands in an item's channel, such as a Town Portal read. A spell's channel shows a
/// [`ChannelView`](dotaoss_proto::ChannelView); an item's does not.
fn reads_item_channel(unit: &UnitView) -> bool {
    unit.channel.is_none()
        && unit
            .action_phase
            .is_some_and(|action| action.phase == UnitActionPhase::Channel)
}

/// Whether `unit` is actively casting or channeling the exact ability or item in `effect`.
fn action_cast_active(unit: &UnitView, effect: Option<BotActionEffect>) -> bool {
    match effect {
        Some(BotActionEffect::Ability(ability)) => {
            unit.cast.is_some_and(|cast| cast.ability == Some(ability))
                || unit
                    .channel
                    .is_some_and(|channel| channel.ability == ability)
        }
        Some(BotActionEffect::Item(_)) => {
            unit.cast.is_some_and(|cast| cast.ability.is_none()) || reads_item_channel(unit)
        }
        Some(BotActionEffect::DelayTicks(_)) => false,
        None => unit.cast.is_some() || unit.channel.is_some(),
    }
}

/// The item ID and remaining backpack mute ticks in `slot`, covering bag, scroll, and neutral slots.
fn unit_item_in_slot(unit: &UnitView, slot: dotaoss_proto::ItemSlot) -> Option<(ItemId, u32)> {
    if slot == dotaoss_proto::ItemSlot::NEUTRAL {
        unit.neutral.map(|eq| (eq.artifact, 0))
    } else if slot == dotaoss_proto::ItemSlot::TOWN_PORTAL {
        unit.town_portal
            .map(|item| (item.id, item.mute_left.count()))
    } else {
        unit.items
            .get(usize::from(slot.index()))
            .and_then(Option::as_ref)
            .map(|item| (item.id, item.mute_left.count()))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotActionMode {
    Replace,
    Queue,
    Push,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotAction {
    pub kind: BotActionType,
    pub order: Order,
    pub once: bool,
    pub effect: Option<BotActionEffect>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningBotAction {
    pub action: BotAction,
    pub started_at: u32,
    pub cast_observed: bool,
    /// Handed to its unit behind a cast or channel the unit is still in, as Dota hands a queued action
    /// on: the unit takes it up when that ends, where an ordinary order would break it off.
    pub behind_cast: bool,
}
/// A waiting action and the mode it was requested in: only a queued action waits for a busy unit.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    action: BotAction,
    mode: BotActionMode,
    /// Already transmitted to the server with `queue: dotaoss_proto::QueueMode::Append`; track queue/current state without re-sending.
    server_queued: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotActionQueueFull;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ItemActionEnd {
    Applied,
    Failed,
}

/// A bounded waiting FIFO and one current action. A pending entry becomes current
/// in the same controller step, after the callback finishes.
/// All mutation is O(capacity), independent of world size; no allocation after construction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotActions {
    owner: Option<EntityId>,
    waiting: [Option<Waiting>; BOT_ACTION_CAPACITY],
    len: usize,
    current: Option<RunningBotAction>,
    deaths: Option<u16>,
    /// The order of an action that started while the unit read an item channel. The read is
    /// not broken by it: the unit takes the order up when the read ends, and a later one given
    /// meanwhile stands in its place, as in Dota.
    held: Option<Order>,
}
impl Default for BotActions {
    fn default() -> Self {
        Self {
            owner: None,
            waiting: [const { None }; BOT_ACTION_CAPACITY],
            len: 0,
            current: None,
            deaths: None,
            held: None,
        }
    }
}
impl BotActions {
    /// Replacing a generational body clears its old controller, including queued intentions.
    pub fn bind(&mut self, owner: Option<EntityId>) {
        if self.owner != owner {
            *self = Self {
                owner,
                ..Self::default()
            };
        }
    }
    pub const fn owner(&self) -> Option<EntityId> {
        self.owner
    }
    pub fn running(&self) -> Option<RunningBotAction> {
        self.current.clone()
    }
    /// O(1). Effective current includes the first waiting entry before the controller steps.
    pub fn current_type(&self) -> BotActionType {
        self.current
            .as_ref()
            .map(|current| current.action.kind)
            .or_else(|| self.waiting[0].as_ref().map(|waiting| waiting.action.kind))
            .unwrap_or(BotActionType::Idle)
            .reported()
    }
    /// Waiting entries only, excluding the running action.
    pub const fn queued_len(&self) -> usize {
        self.len
    }
    pub fn queued_type(&self, index: usize) -> Option<BotActionType> {
        self.waiting
            .get(index)
            .and_then(Option::as_ref)
            .map(|waiting| waiting.action.kind.reported())
    }
    /// A same-target Action_AttackUnit is a complete no-op, including when its attack-once option changes.
    /// Overflow is rejected before any entry changes. Returns whether it changed the controller.
    pub fn request(
        &mut self,
        action: BotAction,
        mode: BotActionMode,
    ) -> Result<bool, BotActionQueueFull> {
        if mode == BotActionMode::Replace && action.kind == BotActionType::Attack {
            let effective = self
                .current
                .as_ref()
                .map(|entry| &entry.action)
                .or_else(|| self.waiting[0].as_ref().map(|waiting| &waiting.action));
            if effective
                .is_some_and(|old| old.kind == BotActionType::Attack && old.order == action.order)
            {
                return Ok(false);
            }
        }
        let needed = 1 + usize::from(mode == BotActionMode::Push && self.current.is_some());
        if mode != BotActionMode::Replace && self.len + needed > BOT_ACTION_CAPACITY {
            return Err(BotActionQueueFull);
        }
        match mode {
            BotActionMode::Replace => {
                self.clear(false);
                self.waiting[0] = Some(Waiting {
                    action,
                    mode,
                    server_queued: false,
                });
                self.len = 1;
            }
            BotActionMode::Queue => {
                self.waiting[self.len] = Some(Waiting {
                    action,
                    mode,
                    server_queued: false,
                });
                self.len += 1;
            }
            BotActionMode::Push => {
                self.held = None;
                if let Some(current) = self.current.take() {
                    self.push_front(current.action, mode);
                }
                self.push_front(action, mode);
            }
        }
        Ok(true)
    }
    /// Record an order already emitted to the server's queue (e.g. `ActionQueue_PickUpRune`)
    /// so `NumQueuedActions()` / `GetQueuedActionType()` observe it without re-transmitting.
    pub fn record_server_queued(&mut self, action: BotAction) -> Result<(), BotActionQueueFull> {
        if self.len >= BOT_ACTION_CAPACITY {
            return Err(BotActionQueueFull);
        }
        self.waiting[self.len] = Some(Waiting {
            action,
            mode: BotActionMode::Queue,
            server_queued: true,
        });
        self.len += 1;
        Ok(())
    }
    fn push_front(&mut self, action: BotAction, mode: BotActionMode) {
        for i in (0..self.len).rev() {
            self.waiting[i + 1] = self.waiting[i].take();
        }
        self.waiting[0] = Some(Waiting {
            action,
            mode,
            server_queued: false,
        });
        self.len += 1;
    }
    /// O(capacity). Clearing never manufactures a stop unless explicitly requested.
    pub fn clear(&mut self, stop: bool) -> Option<Order> {
        self.waiting.fill(None);
        self.len = 0;
        self.current = None;
        self.held = None;
        stop.then_some(Order::Move {
            target: dotaoss_proto::NavTarget::None,
        })
    }
    /// Start the waiting head once; the caller transmits the returned ordinary order.
    /// Timed [`BotActionType::Delay`] entries occupy the controller without emitting an order.
    pub fn start(&mut self, tick: u32) -> Option<Order> {
        if self.current.is_some() || self.len == 0 {
            return None;
        }
        let Waiting { action, .. } = self.waiting[0].take()?;
        for i in 1..self.len {
            self.waiting[i - 1] = self.waiting[i].take();
        }
        self.len -= 1;
        self.waiting[self.len] = None;
        let emit = (action.kind != BotActionType::Delay).then_some(action.order);
        self.current = Some(RunningBotAction {
            action,
            started_at: tick,
            cast_observed: false,
            behind_cast: false,
        });
        emit
    }
    /// Completion is fed by observed facts, never inferred from a script-writable table.
    pub fn complete(&mut self) {
        self.current = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotActionEffect {
    Ability(AbilityId),
    Item(ItemId),
    /// Timed wait in simulation ticks for [`BotActionType::Delay`].
    DelayTicks(u32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotActionImpact {
    pub tick: u32,
    pub source: EntityId,
    pub effect: BotActionEffect,
}
impl BotActionImpact {
    pub fn observed(tick: u32, event: &EventKind) -> Option<Self> {
        let (source, effect) = match event {
            EventKind::Damaged {
                source: Some(source),
                inflictor: Some(inflictor),
                removal: false,
                ..
            } => {
                let effect = match inflictor {
                    Inflictor::Ability(id) => BotActionEffect::Ability(*id),
                    Inflictor::Item(id) => BotActionEffect::Item(*id),
                    Inflictor::MapRule(_) => return None,
                };
                (*source, effect)
            }
            EventKind::ItemUsed {
                caster: Some(source),
                item,
                ..
            } => (*source, BotActionEffect::Item(*item)),
            _ => return None,
        };
        Some(Self {
            tick,
            source,
            effect,
        })
    }
}
/// Only received observations enter completion queries. Unit lookup must exclude fog memory.
pub trait BotActionView {
    fn tick(&self) -> u32;
    fn visible_unit(&self, id: EntityId) -> Option<&UnitView>;
    fn damage_dealt_at(&self, id: EntityId) -> Option<u32>;
    fn impacts(&self) -> impl Iterator<Item = BotActionImpact>;
    fn item_use_observation(&self, _id: EntityId) -> Option<crate::ItemUseObservation> {
        None
    }
    fn item_use_refusal(&self, _id: EntityId) -> Option<crate::ItemUseRefusal> {
        None
    }
    fn deaths(&self, _id: EntityId) -> Option<u16> {
        None
    }
    fn visible_loot(&self, _id: EntityId) -> bool {
        false
    }
    fn visible_rune(&self, _id: EntityId) -> bool {
        false
    }
}
impl BotActionView for crate::BotSession {
    fn visible_loot(&self, id: EntityId) -> bool {
        self.current().is_some_and(|view| {
            view.loot
                .iter()
                .any(|loot| loot.id == id && loot.seen_by.is_none_or(|seen| seen.by(self.team())))
        })
    }
    fn visible_rune(&self, id: EntityId) -> bool {
        self.current().is_some_and(|view| {
            view.runes
                .iter()
                .any(|rune| rune.id == id && rune.seen_by.is_none_or(|seen| seen.by(self.team())))
        })
    }
    fn item_use_refusal(&self, id: EntityId) -> Option<crate::ItemUseRefusal> {
        self.item_use_refusals()
            .into_iter()
            .flatten()
            .find(|fact| fact.source == id)
    }
    fn item_use_observation(&self, id: EntityId) -> Option<crate::ItemUseObservation> {
        self.entity(id)?.last_item_use
    }
    fn deaths(&self, id: EntityId) -> Option<u16> {
        let unit = self.current()?.unit(id)?;
        if unit.kind != dotaoss_proto::UnitKind::Hero {
            return None;
        }
        self.current()?
            .player(unit.owner?)
            .map(|player| player.deaths)
    }
    fn tick(&self) -> u32 {
        self.current().map_or(0, |view| view.tick.index())
    }
    fn visible_unit(&self, id: EntityId) -> Option<&UnitView> {
        self.current()?.unit(id)
    }
    fn damage_dealt_at(&self, id: EntityId) -> Option<u32> {
        let index = self
            .entities()
            .binary_search_by_key(&id, |track| track.id)
            .ok()?;
        self.entities()[index]
            .last_damage_dealt
            .map(|damage| damage.tick)
    }
    fn impacts(&self) -> impl Iterator<Item = BotActionImpact> {
        self.recent_events()
            .iter()
            .filter_map(|event| BotActionImpact::observed(event.tick.index(), &event.kind))
    }
}
impl BotActions {
    /// O(visible-unit lookup + received impacts + capacity). Advance the current action.
    /// When a MoveTo hands off to another MoveTo, leave that head visible in the waiting
    /// queue until the caller runs `start_ready` after the callback.
    /// Some engine-specific endings and bot waypoint planning remain unsupported.
    pub fn update(&mut self, view: &impl BotActionView) -> Option<Order> {
        let source = self.owner?;
        if view.visible_unit(source).is_none_or(|unit| unit.hp <= 0) {
            self.clear(false);
            return None;
        }
        let deaths = view.deaths(source);
        if self.deaths.is_some() && deaths.is_some() && self.deaths != deaths {
            self.clear(false);
        }
        self.deaths = deaths;
        if let Some(current) = &mut self.current
            && self.held.is_none()
            && current.action.kind == BotActionType::UseAbility
            && view
                .visible_unit(source)
                .is_some_and(|unit| action_cast_active(unit, current.action.effect))
        {
            current.cast_observed = true;
        }
        let mut stop = false;
        if let Some(current) = self.current.as_ref() {
            if self.held.is_some() {
                // The order waits for an active item channel and has not been transmitted yet;
                // do not time it out or emit a Stop that would break the channel.
                if self.invalid_target(view, &current.action) {
                    self.held = None;
                    self.complete();
                }
            } else {
                let item_end = self.item_ending(view, source, current);
                if item_end.is_some() || self.finished(view, source, current) {
                    let kind = current.action.kind;
                    let once = current.action.once;
                    stop = (kind == BotActionType::Attack && once)
                        || item_end == Some(ItemActionEnd::Failed);
                    self.complete();
                    if kind == BotActionType::MoveTo
                        && self.waiting[0]
                            .as_ref()
                            .is_some_and(|next| next.action.kind == BotActionType::MoveTo)
                    {
                        return None;
                    }
                }
            }
        }
        self.start_ready(view).or_else(|| {
            stop.then_some(Order::Move {
                target: dotaoss_proto::NavTarget::None,
            })
        })
    }
    /// O(capacity * unit lookup). Start newly requested work after a callback, without
    /// consuming the same received completion evidence a second time.
    pub fn start_ready(&mut self, view: &impl BotActionView) -> Option<Order> {
        if let Some(order) = self.release_held(view) {
            return Some(order);
        }
        if self.current.is_some() || self.len == 0 {
            return None;
        }
        let source = self.owner?;
        if view.visible_unit(source).is_none_or(|unit| unit.hp <= 0) {
            self.clear(false);
            return None;
        }
        for _ in 0..BOT_ACTION_CAPACITY {
            let next = self.waiting[0].clone()?;
            let order = self.start(view.tick());
            if next.action.kind == BotActionType::Delay || next.server_queued {
                return None;
            }
            let order = order?;
            if self.invalid_target(view, &next.action) {
                self.complete();
                continue;
            }
            let unit = view.visible_unit(source);
            // Dota hands an action given during an item's channel (a Town Portal read) to the unit without
            // breaking the channel, and the unit takes it up once the channel is over. The server breaks
            // every channel an unqueued order meets, so the order waits here until the channel ends.
            if next.mode != BotActionMode::Queue && unit.is_some_and(reads_item_channel) {
                self.held = Some(order);
                return None;
            }
            self.held = None;
            let busy = unit.is_some_and(|unit| {
                unit.cast.is_some()
                    || unit.channel.is_some()
                    || reads_item_channel(unit)
                    || unit.statuses.bits & (StatusFlags::CASTING | StatusFlags::CHANNELLING) != 0
            });
            if let Some(current) = &mut self.current {
                current.behind_cast = busy && next.mode == BotActionMode::Queue;
            }
            return Some(order);
        }
        None
    }
    /// The order held behind an item channel, once the unit no longer stands in one.
    fn release_held(&mut self, view: &impl BotActionView) -> Option<Order> {
        let held = self.held?;
        let unit = view.visible_unit(self.owner?)?;
        if unit.hp <= 0 || reads_item_channel(unit) {
            return None;
        }
        self.held = None;
        if let Some(current) = &self.current {
            if self.invalid_target(view, &current.action) {
                self.current = None;
                return None;
            }
            if let Some(running) = &mut self.current {
                running.started_at = view.tick();
            }
        }
        Some(held)
    }
    fn invalid_target(&self, view: &impl BotActionView, action: &BotAction) -> bool {
        match action.order {
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(target),
            }
            | Order::Cast {
                target: Target::Unit(target) | Target::VectorUnit { unit: target, .. },
                ..
            }
            | Order::Use {
                target: Target::Unit(target),
                ..
            } => view.visible_unit(target).is_none_or(|unit| unit.hp <= 0),
            Order::Take {
                target: dotaoss_proto::TakeTarget(target),
            } => {
                if action.kind == BotActionType::PickUpRune {
                    !view.visible_rune(target)
                } else {
                    !view.visible_loot(target)
                }
            }
            _ => false,
        }
    }
    /// Application and failed prerequisites both release the head, but only failures cancel body work.
    fn item_ending(
        &self,
        view: &impl BotActionView,
        source: EntityId,
        current: &RunningBotAction,
    ) -> Option<ItemActionEnd> {
        let Order::Use { slot, .. } = current.action.order else {
            return None;
        };
        if let Some(ending) = Self::observed_item_ending(view, source, current) {
            return Some(ending);
        }
        let unit = view.visible_unit(source)?;
        if self.invalid_target(view, &current.action)
            || unit.statuses.bits & StatusFlags::STUNNED != 0
            || view.tick().saturating_sub(current.started_at) >= ITEM_ACTION_TIMEOUT_TICKS
        {
            return Some(ItemActionEnd::Failed);
        }
        if let Some(BotActionEffect::Item(expected)) = current.action.effect
            && unit_item_in_slot(unit, slot)
                .is_none_or(|(id, mute_left)| id != expected || mute_left > 0)
        {
            return Some(ItemActionEnd::Failed);
        }
        None
    }
    fn observed_item_ending(
        view: &impl BotActionView,
        source: EntityId,
        current: &RunningBotAction,
    ) -> Option<ItemActionEnd> {
        if let Some(fact) = view.item_use_refusal(source)
            && fact.source == source
            && fact.order == current.action.order
            && fact.issued_at >= current.started_at
        {
            return Some(ItemActionEnd::Failed);
        }
        if let Some(fact) = view.item_use_observation(source)
            && fact.tick > current.started_at
            && matches!(current.action.effect,Some(BotActionEffect::Item(item)) if item==fact.item)
        {
            return Some(ItemActionEnd::Applied);
        }
        None
    }
    fn finished(
        &self,
        view: &impl BotActionView,
        source: EntityId,
        current: &RunningBotAction,
    ) -> bool {
        if matches!(current.action.order, Order::Use { .. }) {
            return false;
        }
        if self.invalid_target(view, &current.action) {
            return true;
        }
        let Some(unit) = view.visible_unit(source) else {
            return true;
        };
        match current.action.kind {
            BotActionType::MoveTo => view.tick() > current.started_at,
            BotActionType::MoveToWaypoint
            | BotActionType::MoveDirectly
            | BotActionType::AttackMove => {
                let (Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(point),
                }
                | Order::Attack {
                    target: dotaoss_proto::AttackTarget::Pos(point),
                }) = current.action.order
                else {
                    return false;
                };
                unit.pos.within(
                    point,
                    Fixed::from_int(if current.action.kind == BotActionType::MoveDirectly {
                        10
                    } else {
                        25
                    }),
                )
            }
            BotActionType::Attack => {
                current.action.once
                    && view
                        .damage_dealt_at(source)
                        .is_some_and(|tick| tick > current.started_at)
            }
            BotActionType::UseAbility => {
                let Some(effect) = current.action.effect else {
                    return view.tick().saturating_sub(current.started_at)
                        >= UNKNOWN_EFFECT_TIMEOUT_TICKS;
                };
                if view.impacts().any(|impact| {
                    impact.source == source
                        && impact.effect == effect
                        && impact.tick > current.started_at
                }) {
                    return true;
                }
                if matches!(effect, BotActionEffect::Ability(_))
                    && unit.statuses.bits & (StatusFlags::SILENCED | StatusFlags::STUNNED) != 0
                {
                    return true;
                }
                if view.tick() <= current.started_at || !current.cast_observed {
                    return false;
                }
                // A never-started spell may be walking into range; an absent cast phase
                // alone does not prove an ending.
                !action_cast_active(unit, Some(effect))
            }
            BotActionType::PickUpRune => {
                let Order::Take {
                    target: dotaoss_proto::TakeTarget(rune),
                } = current.action.order
                else {
                    return true;
                };
                !view.visible_rune(rune)
            }
            BotActionType::PickUpItem => {
                let Order::Take {
                    target: dotaoss_proto::TakeTarget(loot),
                } = current.action.order
                else {
                    return true;
                };
                !view.visible_loot(loot)
            }
            BotActionType::DropItem => {
                let Order::Put { slot, .. } = current.action.order else {
                    return true;
                };
                match current.action.effect {
                    Some(BotActionEffect::Item(expected)) => {
                        unit_item_in_slot(unit, slot).is_none_or(|(id, _)| id != expected)
                    }
                    _ => unit_item_in_slot(unit, slot).is_none(),
                }
            }
            BotActionType::Delay => {
                let ticks = match current.action.effect {
                    Some(BotActionEffect::DelayTicks(ticks)) => ticks,
                    _ => 0,
                };
                view.tick().saturating_sub(current.started_at) >= ticks
            }
            BotActionType::Idle => false,
        }
    }
}

impl BotAction {
    /// A timed wait in server ticks that holds queued actions without issuing a server order.
    pub const fn delay(ticks: u32) -> Self {
        Self {
            kind: BotActionType::Delay,
            order: Order::Move {
                target: dotaoss_proto::NavTarget::None,
            },
            once: false,
            effect: Some(BotActionEffect::DelayTicks(ticks)),
        }
    }

    /// Classify an ordinary client-issued body order using its received equipment sheet.
    pub fn ordinary(order: Order, unit: &UnitView) -> Option<Self> {
        let (kind, effect) = match order {
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(_),
            } => (BotActionType::MoveTo, None),
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(_),
            } => (BotActionType::Attack, None),
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(_),
            } => (BotActionType::AttackMove, None),
            Order::Take { .. } => (BotActionType::PickUpItem, None),
            Order::Put { slot, .. } => (
                BotActionType::DropItem,
                unit_item_in_slot(unit, slot).map(|(id, _)| BotActionEffect::Item(id)),
            ),
            Order::Cast { slot, .. } => (
                BotActionType::UseAbility,
                unit.abilities
                    .get(usize::from(slot.index()))
                    .map(|ability| BotActionEffect::Ability(ability.id)),
            ),
            Order::Use { slot, .. } => (
                BotActionType::UseAbility,
                unit_item_in_slot(unit, slot).map(|(id, _)| BotActionEffect::Item(id)),
            ),
            _ => return None,
        };
        Some(Self {
            kind,
            order,
            once: false,
            effect,
        })
    }
}
impl BotActions {
    /// The embedder's native policy can adopt an already-published ordinary order.
    pub fn adopt(&mut self, action: BotAction, tick: u32) {
        self.clear(false);
        self.current = Some(RunningBotAction {
            action,
            started_at: tick,
            cast_observed: false,
            behind_cast: false,
        });
    }
    pub fn needs_start(&self) -> bool {
        (self.current.is_none() && self.len > 0) || self.held.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn attack(once: bool) -> BotAction {
        BotAction {
            kind: BotActionType::Attack,
            order: Order::Attack {
                target: dotaoss_proto::AttackTarget::Unit(EntityId::new(7, 1)),
            },
            once,
            effect: None,
        }
    }
    #[test]
    fn effective_current_and_waiting_queries_follow_controller_boundaries() {
        let mut state = BotActions::default();
        assert_eq!(state.current_type(), BotActionType::Idle);
        state
            .request(attack(false), BotActionMode::Replace)
            .unwrap();
        assert_eq!(state.current_type(), BotActionType::Attack);
        assert_eq!(state.queued_len(), 1);
        assert_eq!(state.start(1), Some(attack(false).order));
        assert_eq!(state.queued_len(), 0);
        assert!(!state.request(attack(true), BotActionMode::Replace).unwrap());
        assert_eq!(state.running().unwrap().started_at, 1);
        state.request(attack(true), BotActionMode::Queue).unwrap();
        assert_eq!(state.queued_type(0), Some(BotActionType::Attack));
        assert_eq!(state.start(2), None);
        state.complete();
        assert_eq!(state.start(3), Some(attack(true).order));
        assert!(state.running().unwrap().action.once);
    }
    #[test]
    fn overflow_is_atomic_and_a_replaced_body_cannot_keep_queued_orders() {
        let mut state = BotActions::default();
        state.bind(Some(EntityId::new(1, 1)));
        for _ in 0..BOT_ACTION_CAPACITY {
            state.request(attack(true), BotActionMode::Queue).unwrap();
        }
        let before = state.clone();
        assert_eq!(
            state.request(attack(true), BotActionMode::Push),
            Err(BotActionQueueFull)
        );
        assert_eq!(state, before);
        state.bind(Some(EntityId::new(1, 2)));
        assert_eq!(state.current_type(), BotActionType::Idle);
        assert_eq!(state.queued_len(), 0);
    }
}

#[cfg(test)]
mod r7_action_tests {
    use super::*;
    use dotaoss_proto::{Fixed, GameSpan, ItemSlot, ItemView, SlotId, Ticks, UnitKind, Vec2};

    fn a_unit() -> UnitView {
        UnitView {
            pos: Vec2::from_ints(5000, 5000),
            max_hp: 620,
            attack_damage: 55,
            attack_damage_min: 55,
            attack_damage_max: 55,
            attack_range: Fixed::from_int(600),
            attack_point: GameSpan::from_millis(500),
            armor: Fixed::from_int(3),
            magic_resist: Fixed::from_ratio(25, 100),
            collision: Fixed::from_int(27),
            level: 4,
            items: vec![None; 9],
            ..crate::session::tests::unit_row(3, UnitKind::Hero, 600)
        }
    }

    struct StubView {
        tick: u32,
        unit: UnitView,
        loot: Option<EntityId>,
    }
    impl BotActionView for StubView {
        fn tick(&self) -> u32 {
            self.tick
        }
        fn visible_unit(&self, id: EntityId) -> Option<&UnitView> {
            (self.unit.id == id).then_some(&self.unit)
        }
        fn damage_dealt_at(&self, _id: EntityId) -> Option<u32> {
            None
        }
        fn impacts(&self) -> impl Iterator<Item = BotActionImpact> {
            std::iter::empty()
        }
        fn visible_loot(&self, id: EntityId) -> bool {
            self.loot == Some(id)
        }
    }

    fn unit_with_item(item: Option<ItemId>) -> UnitView {
        let mut unit = a_unit();
        unit.items = vec![item.map(|id| ItemView {
            id,
            charges: None,
            cooldown_left: Ticks::ZERO,
            mute_left: Ticks::ZERO,
            mode: None,
            mana_cost: 0,
            range: 0,
            aim: None,
            owner: SlotId::of::<0>(),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        })];
        unit
    }

    #[test]
    fn delay_holds_queued_order_without_emitting_until_ticks_elapse() {
        let unit = unit_with_item(None);
        let hero = unit.id;
        let move_order = Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(1000, 1000)),
        };
        let mut state = BotActions::default();
        state.bind(Some(hero));
        state
            .request(BotAction::delay(3), BotActionMode::Replace)
            .unwrap();
        state
            .request(
                BotAction::ordinary(move_order, &unit).unwrap(),
                BotActionMode::Queue,
            )
            .unwrap();
        let mut view = StubView {
            tick: 10,
            unit,
            loot: None,
        };
        assert_eq!(state.start_ready(&view), None);
        assert_eq!(state.current_type(), BotActionType::Delay);
        assert_eq!(state.queued_type(0), Some(BotActionType::MoveTo));
        view.tick = 12;
        assert_eq!(state.update(&view), None);
        assert_eq!(state.current_type(), BotActionType::Delay);
        view.tick = 13;
        assert_eq!(state.update(&view), Some(move_order));
        assert_eq!(state.current_type(), BotActionType::MoveTo);
    }

    #[test]
    fn drop_and_pickup_actions_track_slot_and_visible_loot_completion() {
        let carrying = unit_with_item(Some(ItemId::IRON_BRANCH));
        let hero = carrying.id;
        let loot = EntityId::new(42, 1);
        let drop_order = Order::Put {
            slot: ItemSlot::of::<0>(),
            target: dotaoss_proto::PutTarget::Pos(Vec2::from_ints(500, 500)),
        };
        let pickup_order = Order::Take {
            target: dotaoss_proto::TakeTarget(loot),
        };
        let mut state = BotActions::default();
        state.bind(Some(hero));
        state
            .request(
                BotAction::ordinary(drop_order, &carrying).unwrap(),
                BotActionMode::Replace,
            )
            .unwrap();
        let mut view = StubView {
            tick: 20,
            unit: carrying,
            loot: None,
        };
        assert_eq!(state.start_ready(&view), Some(drop_order));
        assert_eq!(state.current_type(), BotActionType::DropItem);
        view.tick = 21;
        assert_eq!(state.update(&view), None);
        assert_eq!(state.current_type(), BotActionType::DropItem);
        view.unit = unit_with_item(None);
        view.loot = Some(loot);
        view.tick = 22;
        assert_eq!(state.update(&view), None);
        assert_eq!(state.current_type(), BotActionType::Idle);

        state
            .request(
                BotAction::ordinary(pickup_order, &view.unit).unwrap(),
                BotActionMode::Replace,
            )
            .unwrap();
        assert_eq!(state.start_ready(&view), Some(pickup_order));
        assert_eq!(state.current_type(), BotActionType::PickUpItem);
        view.tick = 23;
        assert_eq!(state.update(&view), None);
        assert_eq!(state.current_type(), BotActionType::PickUpItem);
        view.loot = None;
        view.tick = 24;
        assert_eq!(state.update(&view), None);
        assert_eq!(state.current_type(), BotActionType::Idle);
    }
}
