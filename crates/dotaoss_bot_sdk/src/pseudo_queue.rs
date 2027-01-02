//! Tracks orders held behind a cast point, from a seat's own issued orders and snapshots.
//!
//! Exact for next-tick orders. Delayed input may meet a different cast; rejections and
//! subsequent observations reconcile the record. Shift queues are told by UnitView instead.

use dotaoss_core::admission::cast_def;
use dotaoss_core::{order_halts as is_halt, order_is_cast as is_cast, rules::MAX_QUEUED_ORDERS};
use dotaoss_proto::{
    AbilityId, ActionPhase, EntityId, Inflictor, ItemSlot, Order, StatusFlags, UnitActionView,
    UnitView,
};

use crate::reservations::order_mana_is_affordable;
use dotaoss_client_sdk::{ControlledUnit, IssuedOrder, neutral_as_item, upsert_bounded_body};

/// One order a body owes: its sequence, the order, and the cast point it shows once it is
/// taken up, if it shows one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owed {
    pub seq: u32,
    pub order: Order,
    /// Public mana, including orders ahead, covered its cost when it was issued.
    mana_affordable_at_issue: bool,
    /// The cast point taking it up shows: the cast ability, or `None` for an item's use.
    /// Absent for an order that shows none (a use or cast with no cast point, or no cast).
    shows: Option<Option<AbilityId>>,
}

impl Owed {
    /// Whether it is a cast or a use, which waits in turn behind other casts.
    pub const fn casts(&self) -> bool {
        is_cast(&self.order)
    }
}

/// What a cast point owes one body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwedOrders {
    /// The cast whose cast point the body stands in, when it is known from the seat's orders.
    pub in_hand: Option<Owed>,
    /// The orders waiting for the cast, the next first: casts only, or one other order.
    waiting: [Option<Owed>; MAX_QUEUED_ORDERS],
    length: usize,
}

impl OwedOrders {
    /// Orders waiting behind the current cast, in execution order.
    pub fn waiting(&self) -> impl Iterator<Item = &Owed> {
        self.waiting[..self.length].iter().flatten()
    }

    pub const fn len(&self) -> usize {
        self.length
    }
    pub const fn is_empty(&self) -> bool {
        self.length == 0
    }

    fn clear(&mut self) {
        self.waiting.fill(None);
        self.length = 0;
    }

    fn push(&mut self, owed: Owed) {
        if let Some(place) = self.waiting.get_mut(self.length) {
            *place = Some(owed);
            self.length += 1;
        }
    }

    fn retain(&mut self, keep: impl Fn(&Owed) -> bool) {
        let mut length = 0;
        for index in 0..self.length {
            if let Some(owed) = self.waiting[index].take().filter(&keep) {
                self.waiting[length] = Some(owed);
                length += 1;
            }
        }
        self.length = length;
    }

    /// The item slot the use in hand casts.
    pub fn item_in_hand(&self) -> Option<ItemSlot> {
        match self.in_hand.as_ref()?.order {
            Order::Use { slot, .. } => Some(slot),
            _ => None,
        }
    }

    /// Whether the orders waiting are casts only: a cast given now waits behind them, where it
    /// would replace any other order.
    pub fn casts_waiting(&self) -> bool {
        self.waiting().all(Owed::casts)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BodyRecord {
    /// The body the record is of; another body owes nothing of it.
    body: Option<EntityId>,
    /// The cast point the last snapshot showed.
    cast: Option<UnitActionView>,
    /// A cast or use carried out at once whose cast point has not been seen to begin.
    taken: Option<Owed>,
    owed: OwedOrders,
    /// The snapshot tick the body's last order to its body was given on, and the record as it
    /// stood before: the last order to a body on a tick replaces the earlier ones, unanswered.
    before: Option<(u32, Option<Owed>, OwedOrders)>,
}

static EMPTY_OWED: OwedOrders = OwedOrders {
    in_hand: None,
    waiting: [const { None }; MAX_QUEUED_ORDERS],
    length: 0,
};

/// The pseudo-queues of a seat's controlled bodies, keyed by wire selector.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PseudoQueue {
    bodies: Vec<(Option<EntityId>, BodyRecord)>,
    hero: Option<EntityId>,
    courier: Option<EntityId>,
}

impl PseudoQueue {
    fn normalize(&self, selector: Option<EntityId>) -> Option<EntityId> {
        selector.filter(|id| Some(*id) != self.hero)
    }

    /// What a cast point owes `unit`.
    pub fn owed(&self, unit: ControlledUnit) -> &OwedOrders {
        match unit {
            ControlledUnit::Hero => self.owed_for(None),
            ControlledUnit::Courier => self
                .courier
                .map_or(&EMPTY_OWED, |id| self.owed_for(Some(id))),
            ControlledUnit::Unit(id) => self.owed_for(Some(id)),
        }
    }

    /// What a cast point owes the body addressed by `selector` (`None` for hero).
    pub fn owed_for(&self, selector: Option<EntityId>) -> &OwedOrders {
        let selector = self.normalize(selector);
        self.bodies
            .iter()
            .find(|(key, _)| *key == selector)
            .map_or(&EMPTY_OWED, |(_, record)| &record.owed)
    }

    /// Whether the order `seq` waits for a cast point.
    pub fn waits(&self, seq: u32) -> bool {
        self.bodies
            .iter()
            .any(|(_, body)| body.owed.waiting().any(|owed| owed.seq == seq))
    }

    pub fn waiting_mana_was_affordable(&self, seq: u32) -> bool {
        self.bodies.iter().any(|(_, body)| {
            body.owed
                .waiting()
                .any(|owed| owed.seq == seq && owed.mana_affordable_at_issue)
        })
    }

    /// Records the order `seq` given to `body` on the snapshot of `tick`, as the body stands in
    /// it. Orders to the unit's Shift queue are read from its view, not recorded here.
    pub fn give(&mut self, seq: u32, issued: IssuedOrder, tick: u32, body: &UnitView) {
        let neutral = body
            .neutral
            .zip(body.owner)
            .and_then(|(equipment, owner)| neutral_as_item(equipment, owner));
        let IssuedOrder::Unit { unit, order, queue } = issued else {
            return;
        };
        if queue != dotaoss_proto::QueueMode::Now || !dotaoss_core::order_queues(&order) {
            return;
        }
        if unit.is_none() {
            self.hero = Some(body.id);
        }
        let selector = self.normalize(unit.map(|_| body.id));
        if selector.is_some() && body.kind == dotaoss_proto::UnitKind::Courier {
            self.courier = Some(body.id);
        }
        let record = self.record_mut(selector);
        record.follow(body.id);
        match &record.before {
            Some((given, taken, owed)) if *given == tick => {
                record.taken = taken.clone();
                record.owed = owed.clone();
            }
            _ => record.before = Some((tick, record.taken.clone(), record.owed.clone())),
        }
        let cast = cast_def(body, neutral.as_ref().map(|item| item.id), &order);
        if cast.is_some_and(|def| def.immediate) {
            return;
        }
        let halt = is_halt(&order);
        let owed = Owed {
            seq,
            order,
            mana_affordable_at_issue: order_mana_is_affordable(body, &record.owed, order),
            shows: cast.filter(|def| def.point > 0).map(|def| def.ability),
        };
        if halt {
            record.taken = None;
            record.owed = OwedOrders::default();
        } else if unit_cast_action(body).is_some() {
            record.owed.wait(owed);
        } else {
            if !has_status(body, StatusFlags::CHANNELLING)
                || !cast.is_some_and(|def| def.ignores_channel)
            {
                record.owed.clear();
            }
            record.taken = owed.casts().then_some(owed);
        }
    }

    /// Forgets the refused order `seq`.
    pub fn reject(&mut self, seq: u32) {
        for (_, record) in &mut self.bodies {
            record.owed.retain(|owed| owed.seq != seq);
            if record.taken.as_ref().is_some_and(|taken| taken.seq == seq) {
                record.taken = None;
            }
        }
    }

    /// Follows each body into the snapshot it now stands in: a cast point that begins takes up
    /// the cast given at once, or else the first waiting one it can be (those before it went
    /// off without a cast point of their own); one that is over leaves nothing in hand, and a
    /// move, an attack or the like waiting for it runs.
    pub fn observe(&mut self, hero: Option<&UnitView>, courier: Option<&UnitView>) {
        self.hero = hero.map(|body| body.id);
        self.observe_unit(None, hero);
        match courier {
            Some(body) => {
                if let Some(previous) = self.courier.replace(body.id)
                    && previous != body.id
                {
                    self.observe_unit(Some(previous), None);
                }
                self.observe_unit(Some(body.id), Some(body));
            }
            None => {
                if let Some(previous) = self.courier.take() {
                    self.observe_unit(Some(previous), None);
                }
            }
        }
    }

    /// Advances one controlled body's cast-point record against `body` in the new snapshot.
    pub fn observe_unit(&mut self, selector: Option<EntityId>, body: Option<&UnitView>) {
        if selector.is_none() {
            self.hero = body.map(|unit| unit.id);
        }
        let selector = self.normalize(selector);
        let Some(body) = body.filter(|body| body.hp > 0) else {
            self.bodies.retain(|(key, _)| *key != selector);
            return;
        };
        let record = self.record_mut(selector);
        record.follow(body.id);
        let now_cast = unit_cast_action(body);
        let began = match (record.cast, now_cast) {
            (was, None) => {
                record.owed.in_hand = None;
                let taken_up =
                    was.is_some() && !has_status(body, StatusFlags::STUNNED | StatusFlags::FEARED);
                if taken_up && !record.owed.casts_waiting() {
                    record.owed.clear();
                }
                None
            }
            (None, Some(now)) => Some(now),
            (Some(was), Some(now)) => (now.began != was.began
                || now.phase_zero != was.phase_zero
                || now.inflictor != was.inflictor)
                .then_some(now),
        };
        if let Some(cast) = began {
            record.begin(cast);
        }
        record.cast = now_cast;
    }

    fn record_mut(&mut self, selector: Option<EntityId>) -> &mut BodyRecord {
        let selector = self.normalize(selector);
        upsert_bounded_body(&mut self.bodies, selector, |rec| {
            rec.taken.is_none() && rec.owed.is_empty()
        })
    }
}

impl BodyRecord {
    /// Forgets what another body owed.
    fn follow(&mut self, body: EntityId) {
        if self.body != Some(body) {
            *self = Self {
                body: Some(body),
                ..Self::default()
            };
        }
    }

    fn begin(&mut self, cast: UnitActionView) {
        let shown = Some(match cast.inflictor {
            Some(Inflictor::Ability(id)) => Some(id),
            _ => None,
        });
        let mut rest = OwedOrders::default();
        let mut in_hand = None;
        for owed in self
            .taken
            .take()
            .into_iter()
            .chain(self.owed.waiting().cloned())
        {
            if in_hand.is_some() {
                rest.push(owed);
            } else if owed.shows == shown {
                in_hand = Some(owed);
            }
        }
        rest.in_hand = in_hand;
        self.owed = rest;
    }
}

impl OwedOrders {
    /// An order given in a cast point: a cast waits behind the casts waiting, anything else
    /// replaces what waits; a cast that finds the queue full is refused.
    fn wait(&mut self, owed: Owed) {
        if !(owed.casts() && self.casts_waiting()) {
            self.clear();
        }
        if self.length < MAX_QUEUED_ORDERS {
            self.push(owed);
        }
    }
}

const fn unit_cast_action(unit: &UnitView) -> Option<UnitActionView> {
    match unit.action {
        Some(action) if matches!(action.phase, ActionPhase::CastPoint) => Some(action),
        _ => None,
    }
}

const fn has_status(unit: &UnitView, flag: u32) -> bool {
    unit.statuses.bits & flag != 0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::reservations::{Reservations, order_mana_is_affordable};
    use dotaoss_core::admission::item_in_with_neutral;
    use dotaoss_proto::{
        AbilitySlot, AbilityView, Aim, Fixed, GameSpan, HeroId, ItemSlot, SlotId, Target, UnitKind,
        Vec2,
    };

    pub(crate) fn dummy_body(mana: i32, casting: bool) -> UnitView {
        let mut unit = crate::session::tests::unit_row(1, UnitKind::Hero, 500);
        unit.max_hp = 500;
        unit.mana = mana;
        unit.max_mana = 500;
        unit.move_speed = Fixed::from_int(300);
        unit.attack_damage = 50;
        unit.attack_damage_min = 50;
        unit.attack_damage_max = 50;
        unit.attack_range = Fixed::from_int(500);
        unit.attack_time = GameSpan::from_millis(1700);
        unit.attack_point = GameSpan::from_millis(500);
        unit.armor = Fixed::from_int(2);
        unit.magic_resist = Fixed::from_ratio(25, 100);
        unit.collision = Fixed::from_int(27);
        unit.bound = Fixed::from_int(24);
        unit.hero = Some(HeroId::SHADOW_FIEND);
        unit.owner = Some(SlotId::of::<0>());
        unit.items = vec![None; 9];
        unit.action = casting.then_some(UnitActionView {
            began: dotaoss_proto::Tick::new(0),
            phase: ActionPhase::CastPoint,
            phase_zero: dotaoss_proto::Beat::ZERO,
            inflictor: Some(Inflictor::Ability(AbilityId::RAZE_NEAR)),
        });
        unit
    }

    fn neutral_view(key: &str) -> dotaoss_proto::ItemView {
        let id = dotaoss_core::item_by_key(key).expect("neutral item");
        let def = dotaoss_core::item_def(id).expect("def");
        dotaoss_proto::ItemView {
            id,
            level: 1,
            charges: None,
            mode: None,
            aim: def.aim,
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: Some(dotaoss_proto::OwnItemView {
                mana_cost: def.mana_cost,
                range: Some(def.cast_range),
                ..Default::default()
            }),
        }
    }

    fn neutral_equipment(key: &str) -> dotaoss_proto::NeutralEquipmentView {
        let id = dotaoss_core::item_by_key(key).expect(key);
        let def = dotaoss_core::item_def(id).expect("def");
        dotaoss_proto::NeutralEquipmentView {
            artifact: Some(id),
            enchantment: None,
            own: Some(dotaoss_proto::OwnNeutralView {
                mana_cost: def.mana_cost,
                range: Some(def.cast_range),
                ..Default::default()
            }),
        }
    }

    #[test]
    fn pseudo_queue_treats_immediate_neutral_as_immediate_and_queues_non_immediate() {
        let mut body = dummy_body(200, true);
        let cup = neutral_view("item_kobold_cup");
        let charm = neutral_view("item_polliwog_charm");
        assert!(dotaoss_core::item_def(cup.id).expect("cup").immediate);
        assert!(!dotaoss_core::item_def(charm.id).expect("charm").immediate);

        // Immediate neutral item (Kobold Cup) issued during a cast point must NOT wait in owed.
        body.neutral = Some(neutral_equipment("item_kobold_cup"));
        let mut ledger = PseudoQueue::default();
        ledger.give(
            1,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            }),
            10,
            &body,
        );
        assert!(
            ledger.owed(ControlledUnit::Hero).is_empty(),
            "immediate neutral item must not be queued behind a cast point"
        );
        assert!(!ledger.waits(1));

        // Non-immediate neutral item (Polliwog Charm) issued during a cast point MUST wait.
        body.neutral = Some(neutral_equipment("item_polliwog_charm"));
        ledger.give(
            2,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::Unit(body.id),
            }),
            11,
            &body,
        );
        assert!(
            ledger.waits(2),
            "non-immediate neutral item must wait behind an active cast point"
        );
    }

    #[test]
    fn reservations_and_item_in_with_neutral_resolve_neutral_slot() {
        let mut body = dummy_body(100, true);
        body.abilities.push(AbilityView {
            id: AbilityId::RAZE_NEAR,
            level: Some(1),
            max_level: 4,
            aim: Aim::Own,
            passive: false,
            on: false,
            own: Some(dotaoss_proto::OwnAbilityView {
                mana_cost: 75,
                range: Some(200),
                enabled: true,
                ..Default::default()
            }),
        });
        let cup = neutral_view("item_kobold_cup");
        assert_eq!(
            item_in_with_neutral(&body, ItemSlot::NEUTRAL, Some(&cup)).map(|v| v.id),
            Some(cup.id)
        );
        assert!(item_in_with_neutral(&body, ItemSlot::NEUTRAL, None).is_none());

        // With 100 mana and a 75-mana Shadowraze in hand, 25 mana remains:
        // Kobold Cup costs 40 mana -> immediate reservation must say unaffordable.
        body.neutral = Some(neutral_equipment("item_kobold_cup"));
        let owed = OwedOrders::default();
        let use_cup = Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        };
        assert!(
            !order_mana_is_affordable(&body, &owed, use_cup),
            "40-mana Kobold Cup cannot be afforded while 75 mana is reserved for cast in hand"
        );
        body.mana = 120;
        assert!(
            order_mana_is_affordable(&body, &owed, use_cup),
            "120 - 75 = 45 >= 40 mana affords immediate Kobold Cup"
        );
        let owing = Reservations::of(&body, &owed);
        assert!(owing.allows_use(body.mana, ItemSlot::NEUTRAL, &cup));
    }

    #[test]
    fn pseudo_queue_tracks_summons_without_clobbering_courier() {
        let mut courier = dummy_body(0, true);
        courier.id = EntityId::new(2, 1);
        courier.kind = UnitKind::Courier;

        let mut summon = dummy_body(200, true);
        summon.id = EntityId::new(3, 1);
        summon.kind = UnitKind::CreepNeutral;

        let mut queue = PseudoQueue::default();
        queue.give(
            10,
            IssuedOrder::courier(
                courier.id,
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(100, 100)),
                },
            ),
            1,
            &courier,
        );
        queue.give(
            11,
            IssuedOrder::unit(
                Some(summon.id),
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(200, 200)),
                },
            ),
            1,
            &summon,
        );

        assert!(queue.waits(10), "courier order still waiting behind cast");
        assert!(queue.waits(11), "summon order tracked independently");
        assert_eq!(queue.owed(ControlledUnit::Courier).len(), 1);
        assert_eq!(queue.owed(ControlledUnit::Unit(summon.id)).len(), 1);
    }

    #[test]
    fn ledger_replaces_same_tick_orders_and_forgets_rejections() {
        let mut unit = crate::session::tests::unit_row(1, UnitKind::Hero, 600);
        unit.abilities.push(AbilityView {
            id: AbilityId::MEAT_HOOK,
            level: Some(1),
            max_level: 4,
            aim: Aim::Own,
            passive: false,
            on: false,
            own: Some(dotaoss_proto::OwnAbilityView {
                mana_cost: 50,
                range: Some(200),
                enabled: true,
                ..Default::default()
            }),
        });
        unit.action = Some(UnitActionView {
            began: dotaoss_proto::Tick::new(0),
            phase: ActionPhase::CastPoint,
            phase_zero: dotaoss_proto::Beat::ZERO,
            inflictor: Some(Inflictor::Ability(AbilityId::MEAT_HOOK)),
        });
        let cast = IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Pos(unit.pos),
        });
        let mut ledger = PseudoQueue::default();
        ledger.observe(Some(&unit), None);
        ledger.give(1, cast.clone(), 10, &unit);
        ledger.give(2, cast.clone(), 10, &unit);
        assert!(
            !ledger.waits(1),
            "same-tick replacement must roll back the earlier issue"
        );
        assert!(ledger.waits(2));
        assert_eq!(ledger.owed(ControlledUnit::Hero).len(), 1);
        ledger.reject(2);
        assert!(ledger.owed(ControlledUnit::Hero).is_empty());
        ledger.give(3, cast, 11, &unit);
        unit.hp = 0;
        ledger.observe(Some(&unit), None);
        assert!(!ledger.waits(3), "death clears the previous body's debt");
    }
}
