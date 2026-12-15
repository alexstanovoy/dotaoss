//! Tracks orders held behind a cast point, from a seat's own issued orders and snapshots.
//!
//! Exact for next-tick orders. Delayed input may meet a different cast; rejections and
//! subsequent observations reconcile the record. Shift queues are told by UnitView instead.

use dotaoss_core::admission::{Facts, UnknownReason, Verdict, admit, cast_def};
use dotaoss_core::{order_halts as is_halt, order_is_cast as is_cast, rules::MAX_QUEUED_ORDERS};
use dotaoss_proto::{
    AbilityId, CastView, EntityId, ItemSlot, ItemView, Order, RejectReason, StatusFlags, UnitView,
};

use crate::reservations::order_mana_is_affordable_with_neutral;
use dotaoss_client::{ControlledUnit, IssuedOrder, neutral_as_item, upsert_bounded_body};

/// Adds complete, next-tick issued-order evidence for the selected body's pseudo-queue.
/// Do not supply a ledger if input delay or another controller could make it incomplete.
pub fn check_with_ledger(
    facts: &Facts<'_>,
    unit: Option<EntityId>,
    order: Order,
    queue: bool,
    owed: &OwedOrders,
) -> Verdict {
    let verdict = admit(facts, unit, order, queue);
    if verdict != Verdict::Unknown(UnknownReason::QueueState) {
        return verdict;
    }
    if !queue && is_cast(order) && owed.casts_waiting() && owed.len() >= MAX_QUEUED_ORDERS {
        Verdict::Illegal(RejectReason::QueueFull)
    } else {
        verdict
    }
}

/// One order a body owes: its sequence, the order, and the cast point it shows once it is
/// taken up, if it shows one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owed {
    pub seq: u32,
    pub order: Order,
    /// Public mana, including orders ahead, covered its cost when it was issued.
    mana_affordable_at_issue: bool,
    /// The cast point taking it up shows: [`CastView::ability`], absent for an item's use.
    /// Absent for an order that shows none (a use or cast with no cast point, or no cast).
    shows: Option<Option<AbilityId>>,
}

impl Owed {
    /// Whether it is a cast or a use, which waits in turn behind other casts.
    pub const fn casts(&self) -> bool {
        is_cast(self.order)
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
        match self.in_hand?.order {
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
    cast: Option<CastView>,
    /// A cast or use carried out at once whose cast point has not been seen to begin.
    taken: Option<Owed>,
    owed: OwedOrders,
    /// The snapshot tick the body's last order to its body was given on, and the record as it
    /// stood before: the last order to a body on a tick replaces the earlier ones, unanswered.
    before: Option<(u32, Option<Owed>, OwedOrders)>,
}

const EMPTY_OWED: OwedOrders = OwedOrders {
    in_hand: None,
    waiting: [None; MAX_QUEUED_ORDERS],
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
        self.give_with_neutral(seq, issued, tick, body, neutral.as_ref());
    }

    /// Like [`Self::give`], also resolving [`ItemSlot::NEUTRAL`] against `neutral` so immediate
    /// neutral items are not queued behind a cast point and non-immediate ones reserve mana.
    pub fn give_with_neutral(
        &mut self,
        seq: u32,
        issued: IssuedOrder,
        tick: u32,
        body: &UnitView,
        neutral: Option<&ItemView>,
    ) {
        if issued.queue || !dotaoss_core::order_queues(issued.order) {
            return;
        }
        if issued.unit.is_none() {
            self.hero = Some(body.id);
        }
        let selector = self.normalize(issued.unit.map(|_| body.id));
        if selector.is_some() && body.kind == dotaoss_proto::UnitKind::Courier {
            self.courier = Some(body.id);
        }
        let record = self.record_mut(selector);
        record.follow(body.id);
        match &record.before {
            Some((given, taken, owed)) if *given == tick => {
                record.taken = *taken;
                record.owed = owed.clone();
            }
            _ => record.before = Some((tick, record.taken, record.owed.clone())),
        }
        let cast = cast_def(body, neutral.map(|item| item.id), issued.order);
        if cast.is_some_and(|def| def.immediate) {
            return;
        }
        let owed = Owed {
            seq,
            order: issued.order,
            mana_affordable_at_issue: order_mana_is_affordable_with_neutral(
                body,
                &record.owed,
                neutral,
                issued.order,
            ),
            shows: cast.filter(|def| def.point > 0).map(|def| def.ability),
        };
        if is_halt(issued.order) {
            record.taken = None;
            record.owed = OwedOrders::default();
        } else if body.cast.is_some() {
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
            if record.taken.is_some_and(|taken| taken.seq == seq) {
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
        let began = match (record.cast, body.cast) {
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
            (Some(was), Some(now)) => (now.goes_off_in > was.goes_off_in).then_some(now),
        };
        if let Some(cast) = began {
            record.begin(cast);
        }
        record.cast = body.cast;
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

    fn begin(&mut self, cast: CastView) {
        let shown = Some(cast.ability);
        let mut rest = OwedOrders::default();
        let mut in_hand = None;
        for owed in self
            .taken
            .take()
            .into_iter()
            .chain(self.owed.waiting().copied())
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

const fn has_status(unit: &UnitView, flag: u32) -> bool {
    unit.statuses.bits & flag != 0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::reservations::{Reservations, order_mana_is_affordable_with_neutral};
    use dotaoss_core::admission::item_in_with_neutral;
    use dotaoss_proto::{
        AbilitySlot, AbilityView, Aim, Angle, Attributes, Fixed, HeroId, ItemSlot, SlotId, Target,
        Team, UnitKind, Vec2,
    };

    pub(crate) fn dummy_body(mana: i32, casting: bool) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id: EntityId {
                idx: 1,
                generation: 1,
            },
            kind: UnitKind::Hero,
            team: Team::Radiant,
            pos: Vec2::ZERO,
            facing: Angle::default(),
            hp: 500,
            max_hp: 500,
            mana,
            max_mana: 500,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            town_portal: None,
            neutral_creep: None,
            cast: casting.then_some(CastView {
                ability: Some(AbilityId::RAZE_NEAR),
                goes_off_in: 5,
            }),
            queue: Vec::new(),
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            seen_by: None,
            attack_range: Fixed::from_int(500),
            attack_time: 1700,
            attack_point: 500,
            attack_speed: 100,
            attack_speed_fraction: 0,
            ability_layout_epoch: 0,
            active_item: None,
            armor: Fixed::from_int(2),
            magic_resist: Fixed::from_ratio(25, 100),
            collision: Fixed::from_int(27),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(1800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::SHADOW_FIEND),
            owner: Some(SlotId(0)),
            level: 1,
            abilities: Vec::new(),
            items: vec![None; 9],
            effects: Vec::new(),
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        }
    }

    fn neutral_view(key: &str) -> ItemView {
        let id = dotaoss_core::item_by_key(key).expect("neutral item");
        let def = dotaoss_core::item_def(id).expect("def");
        ItemView {
            alternate_action: None,
            id,
            charges: None,
            cooldown_left: 0,
            mute_left: 0,
            mode: None,
            mana_cost: def.mana_cost,
            range: def.cast_range,
            aim: def.aim,
            owner: SlotId(0),
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        }
    }

    #[test]
    fn pseudo_queue_treats_immediate_neutral_as_immediate_and_queues_non_immediate() {
        let body = dummy_body(200, true);
        let cup = neutral_view("item_kobold_cup");
        let charm = neutral_view("item_polliwog_charm");
        assert!(dotaoss_core::item_def(cup.id).expect("cup").immediate);
        assert!(!dotaoss_core::item_def(charm.id).expect("charm").immediate);

        // Immediate neutral item (Kobold Cup) issued during a cast point must NOT wait in owed.
        let mut ledger = PseudoQueue::default();
        ledger.give_with_neutral(
            1,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::None,
            }),
            10,
            &body,
            Some(&cup),
        );
        assert!(
            ledger.owed(ControlledUnit::Hero).is_empty(),
            "immediate neutral item must not be queued behind a cast point"
        );
        assert!(!ledger.waits(1));

        // Non-immediate neutral item (Polliwog Charm) issued during a cast point MUST wait.
        ledger.give_with_neutral(
            2,
            IssuedOrder::hero(Order::Use {
                slot: ItemSlot::NEUTRAL,
                target: Target::Unit(body.id),
            }),
            11,
            &body,
            Some(&charm),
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
            alternate_action: None,
            enabled: None,
            visible: true,
            id: AbilityId::RAZE_NEAR,
            level: Some(1),
            max_level: 4,
            cooldown_left: 0,
            mana_cost: Some(75),
            range: Some(200),
            aim: Aim::Own,
            passive: false,
            on: false,
            learnable: Some(false),
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        });
        let cup = neutral_view("item_kobold_cup");
        assert_eq!(
            item_in_with_neutral(&body, ItemSlot::NEUTRAL, Some(&cup)).map(|v| v.id),
            Some(cup.id)
        );
        assert!(item_in_with_neutral(&body, ItemSlot::NEUTRAL, None).is_none());

        // With 100 mana and a 75-mana Shadowraze in hand, 25 mana remains:
        // Kobold Cup costs 40 mana -> immediate reservation must say unaffordable.
        let owed = OwedOrders::default();
        let use_cup = Order::Use {
            slot: ItemSlot::NEUTRAL,
            target: Target::None,
        };
        assert!(
            !order_mana_is_affordable_with_neutral(&body, &owed, Some(&cup), use_cup),
            "40-mana Kobold Cup cannot be afforded while 75 mana is reserved for cast in hand"
        );
        body.mana = 120;
        assert!(
            order_mana_is_affordable_with_neutral(&body, &owed, Some(&cup), use_cup),
            "120 - 75 = 45 >= 40 mana affords immediate Kobold Cup"
        );
        let owing = Reservations::of_with_neutral(&body, &owed, Some(&cup));
        assert!(owing.allows_use(body.mana, ItemSlot::NEUTRAL, &cup));
    }

    #[test]
    fn pseudo_queue_tracks_summons_without_clobbering_courier() {
        let mut courier = dummy_body(0, true);
        courier.id = EntityId {
            idx: 2,
            generation: 1,
        };
        courier.kind = UnitKind::Courier;

        let mut summon = dummy_body(200, true);
        summon.id = EntityId {
            idx: 3,
            generation: 1,
        };
        summon.kind = UnitKind::CreepNeutral;

        let mut queue = PseudoQueue::default();
        queue.give(
            10,
            IssuedOrder::courier(
                courier.id,
                Order::Move {
                    target: Target::Pos(Vec2::from_ints(100, 100)),
                },
            ),
            1,
            &courier,
        );
        queue.give(
            11,
            IssuedOrder {
                unit: Some(summon.id),
                order: Order::Move {
                    target: Target::Pos(Vec2::from_ints(200, 200)),
                },
                queue: false,
            },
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
            alternate_action: None,
            enabled: None,
            visible: true,
            id: AbilityId::MEAT_HOOK,
            level: Some(1),
            max_level: 4,
            cooldown_left: 0,
            mana_cost: Some(50),
            range: Some(200),
            aim: Aim::Own,
            passive: false,
            on: false,
            learnable: None,
            charges: 0,
            charge_restore_left: 0,
            courier_role: None,
        });
        unit.cast = Some(CastView {
            ability: Some(AbilityId::MEAT_HOOK),
            goes_off_in: 10,
        });
        let cast = IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Pos(unit.pos),
        });
        let mut ledger = PseudoQueue::default();
        ledger.observe(Some(&unit), None);
        ledger.give(1, cast, 10, &unit);
        ledger.give(2, cast, 10, &unit);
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
