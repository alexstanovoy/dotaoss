//! What becomes of the flight a courier is on when its owner casts one of its abilities.
use super::local::mid_config;
use crate::game::{Entity, Modifier, OrderDelay, UnitOrder};
use crate::local::LocalMatch;
use dotaoss_core::ModifierKind;
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, NavTarget, Order, OutgoingOrder, QueueMode, ServerMsg, SlotId,
    Target, Tick, UnitKind, UnitView, Vec2,
};

/// The seat's courier in a match under way, with every ability of its level.
struct Flight {
    game: LocalMatch,
    courier: Entity,
    /// The courier as the seat was told of it last.
    told: UnitView,
    sent: u32,
}

impl Flight {
    fn new() -> Self {
        let mut config = mid_config();
        config.cheats = true;
        let (mut game, _) =
            LocalMatch::new_with(&crate::KITS, &config, &[OrderDelay::NONE]).expect("a match");
        let courier = game.world().seats[0].courier.expect("a courier");
        let seen = Tick::new(game.tick());
        let levels = OutgoingOrder::cheat(1, None, Cheat::Levels { count: 24 }, seen);
        let told = step(&mut game, &[levels]);
        Self {
            game,
            courier,
            told,
            sent: 1,
        }
    }

    fn order(&mut self, order: Order) {
        self.sent += 1;
        let (unit, seen) = (Some(self.told.id), Tick::new(self.game.tick()));
        let given = OutgoingOrder::unit(self.sent, unit, order, seen, QueueMode::Now);
        self.told = step(&mut self.game, &[given]);
    }

    fn fly_to(&mut self, pos: Vec2) -> UnitOrder {
        let target = NavTarget::Pos(pos);
        self.order(Order::Move { target });
        let flight = UnitOrder::Move { pos };
        assert_eq!(self.standing(), flight);
        flight
    }

    fn cast(&mut self, ability: AbilityId) {
        let slot = self
            .told
            .abilities
            .iter()
            .position(|told| told.id == ability);
        let slot = slot.and_then(|at| AbilitySlot::new(at as u8));
        let slot = slot.unwrap_or_else(|| panic!("no {ability:?}"));
        let target = Target::None;
        self.order(Order::Cast { slot, target });
    }

    fn standing(&self) -> UnitOrder {
        let orders = self.game.world().orders.get(self.courier);
        orders.expect("a body with orders").current
    }

    fn pos(&self) -> Vec2 {
        self.game.world().pos(self.courier).expect("a place")
    }
}

/// A tick on which the first seat gives these orders, and the server takes them. Answers with the seat's courier.
fn step(game: &mut LocalMatch, orders: &[OutgoingOrder]) -> UnitView {
    let mut streams = game.step(&[orders, &[]]).expect("a tick");
    let mut courier = None;
    for msg in streams.remove(0) {
        match msg {
            ServerMsg::Tick(record) => {
                let mut units = record.view.units.into_iter();
                courier = units.find(|unit| {
                    unit.kind == UnitKind::Courier && unit.owner == Some(SlotId::of::<0>())
                });
            }
            ServerMsg::OrderRejected { reason, .. } => panic!("refused: {reason:?}"),
            _ => {}
        }
    }
    courier.expect("a seat sees its courier")
}

/// Held to its spot, the courier is still at home when the recall is carried out. There is no way to go then, and no
/// order home that could take the place of the flight.
#[test]
fn a_courier_recalled_before_it_left_home_stays_there() {
    let mut flight = Flight::new();
    let home = flight.pos();
    let courier = flight.courier;
    let rooted = Modifier::new(ModifierKind::Rooted, None, None, Some(10));
    flight.game.world_mut().put_modifier(courier, rooted);
    let secret_shop = flight.game.world().map.secret_shops[0].pos;
    flight.fly_to(secret_shop);
    flight.cast(AbilityId::COURIER_RETURN_STASH);
    for _ in 0..60 {
        step(&mut flight.game, &[]);
    }
    assert_eq!(flight.pos(), home);
}

#[test]
fn a_courier_flies_on_exactly_when_its_client_believes_so() {
    assert!(dotaoss_core::cast_ends_standing_order(Some(
        AbilityId::RETURN_ITEMS
    )));
    for (ability, flies_on) in [
        (AbilityId::TAKE_STASH, false),
        (AbilityId::DELIVER, false),
        (AbilityId::COURIER_RETURN_STASH, false),
        (AbilityId::COURIER_GO_TO_SECRET_SHOP, false),
        (AbilityId::BURST, true),
        (AbilityId::SHIELD, true),
        (AbilityId::COURIER_AUTODELIVER, true),
    ] {
        let mut flight = Flight::new();
        let away = flight.pos() + Vec2::from_ints(3000, 3000);
        let away = flight.fly_to(away);
        flight.cast(ability);
        // An errand finds its way within two ticks.
        for _ in 0..2 {
            step(&mut flight.game, &[]);
        }
        assert_eq!(flight.standing() == away, flies_on, "{ability:?}");
        let ends = dotaoss_core::cast_ends_standing_order(Some(ability));
        assert_eq!(ends, !flies_on, "{ability:?}");
    }
}

/// Scripts tell a courier the same again and again while it is on its way.
#[test]
fn a_courier_told_the_same_again_on_its_way_loses_no_ground() {
    let flown = |ability, every: u32| {
        let mut flight = Flight::new();
        let place = flight.pos() + Vec2::from_ints(6000, 3000);
        let world = flight.game.world_mut();
        let courier = world.transform.get_mut(flight.courier);
        courier.expect("a place").pos = place;
        for tick in 0..60 {
            if tick % every == 0 {
                flight.cast(ability);
            } else {
                step(&mut flight.game, &[]);
            }
        }
        assert_ne!(flight.pos(), place, "{ability:?}");
        flight.pos()
    };
    for (ability, every) in [
        (AbilityId::COURIER_RETURN_STASH, 3),
        (AbilityId::DELIVER, 3),
        (AbilityId::COURIER_GO_TO_SECRET_SHOP, 1),
    ] {
        assert_eq!(flown(ability, every), flown(ability, 60), "{ability:?}");
    }
}
