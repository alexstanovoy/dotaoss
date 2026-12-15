//! Persistent Workshop action queues, bound to the bodies a seat controls.
use crate::bot_actions::BotActions;
use crate::memory::{KnownUnit, Snapshot};
use dotaoss_client::{ClientSession, IssuedOrder};
use dotaoss_proto::{EntityId, SlotId, UnitKind, limits::MAX_ORDERS_PER_TICK};

/// Action controllers of a bot: its hero, its courier, and the other units it owns and
/// controls (summons, illusions, dominated creeps), up to [`MINION_BODIES`] of them at once.
pub const CONTROLLED_BODIES: usize = 2 + MINION_BODIES;
/// Minions a bot may drive through persistent actions at once; covers Broodmother spiderlings,
/// Phantom Lancer illusions, and multi-summon zoo lineups without overflowing controllers.
pub const MINION_BODIES: usize = 32;
const FIRST_MINION_BODY: usize = 2;

#[derive(Clone, Copy)]
pub struct Controllers([BotActions; CONTROLLED_BODIES]);

impl Default for Controllers {
    fn default() -> Self {
        Self(std::array::from_fn(|_| BotActions::default()))
    }
}
impl std::ops::Index<usize> for Controllers {
    type Output = BotActions;
    fn index(&self, index: usize) -> &BotActions {
        &self.0[index]
    }
}
impl std::ops::IndexMut<usize> for Controllers {
    fn index_mut(&mut self, index: usize) -> &mut BotActions {
        &mut self.0[index]
    }
}

impl Snapshot {
    fn hero_id(&self, slot: SlotId) -> Option<EntityId> {
        self.players.iter().find(|player| player.slot == slot)?.unit
    }

    fn drives(&self, slot: SlotId, known: &KnownUnit) -> bool {
        known.visible
            && known.unit.owner == Some(slot)
            && known.unit.team == self.team
            && known.unit.hp > 0
            && Some(known.unit.id) != self.hero_id(slot)
    }
}

impl Controllers {
    pub fn for_unit(&self, id: EntityId) -> Option<&BotActions> {
        self.0.iter().find(|action| action.owner() == Some(id))
    }

    pub fn body(&self, view: &Snapshot, slot: SlotId, id: EntityId) -> Option<usize> {
        if view.hero_id(slot) == Some(id) {
            return Some(0);
        }
        let known = view.known_unit(id)?;
        if !view.drives(slot, known) {
            return None;
        }
        if known.unit.kind == UnitKind::Courier {
            return Some(1);
        }
        (FIRST_MINION_BODY..CONTROLLED_BODIES).find(|&body| self[body].owner() == Some(id))
    }

    /// Workshop handles couriers separately. Only pass minions with a live controller.
    pub fn driven_units(&self, view: &Snapshot, slot: SlotId, workshop: bool) -> Vec<EntityId> {
        let mut units: Vec<_> = view
            .units
            .iter()
            .filter(|known| view.drives(slot, known))
            .filter(|known| {
                if known.unit.kind == UnitKind::Courier {
                    !workshop
                } else {
                    self.0[FIRST_MINION_BODY..]
                        .iter()
                        .any(|c| c.owner() == Some(known.unit.id))
                }
            })
            .map(|known| (known.unit.kind != UnitKind::Courier, known.unit.id))
            .collect();
        units.sort_unstable();
        units.into_iter().map(|(_, id)| id).collect()
    }

    /// Publications still owed if the caller replaces one body's action.
    pub fn pending(&self, replacing: Option<usize>) -> usize {
        self.0
            .iter()
            .enumerate()
            .filter(|(at, controller)| Some(*at) != replacing && controller.needs_start())
            .count()
    }

    /// Keeps each minion controller on the unit it drives while that unit stays driven, and
    /// gives free controllers to newly driven units, so no queue moves to another body.
    fn bind_minion_controllers(&mut self, view: &Snapshot, slot: SlotId) {
        let minions: Vec<_> = view
            .units
            .iter()
            .filter(|known| {
                known.unit.kind != dotaoss_proto::UnitKind::Courier && view.drives(slot, known)
            })
            .map(|known| known.unit.id)
            .collect();
        let controllers = &mut self.0[FIRST_MINION_BODY..];
        for controller in controllers.iter_mut() {
            if controller
                .owner()
                .is_some_and(|owner| !minions.contains(&owner))
            {
                controller.bind(None);
            }
        }
        for minion in minions {
            if controllers
                .iter()
                .any(|controller| controller.owner() == Some(minion))
            {
                continue;
            }
            if let Some(free) = controllers
                .iter_mut()
                .find(|controller| controller.owner().is_none())
            {
                free.bind(Some(minion));
            }
        }
    }

    pub fn flush(
        &mut self,
        snapshot: &Snapshot,
        slot: SlotId,
        observe: bool,
        orders: &mut Vec<IssuedOrder>,
    ) {
        self.bind_minion_controllers(snapshot, slot);
        let hero = snapshot.hero_id(slot);
        let courier = snapshot
            .units
            .iter()
            .find(|known| {
                known.visible
                    && known.unit.kind == dotaoss_proto::UnitKind::Courier
                    && known.unit.owner == Some(slot)
            })
            .map(|known| known.unit.id);
        let mut sources = [None; CONTROLLED_BODIES];
        sources[0] = hero;
        sources[1] = courier;
        for (body, source) in sources.iter_mut().enumerate().skip(FIRST_MINION_BODY) {
            *source = self.0[body].owner();
        }
        for (body, source) in sources.into_iter().enumerate() {
            let controller = &mut self.0[body];
            controller.bind(source);
            let order = if observe {
                controller.update(snapshot)
            } else {
                controller.start_ready(snapshot)
            };
            if let Some(order) = order {
                assert!(
                    orders.len() < MAX_ORDERS_PER_TICK,
                    "controller publication reserved at request time"
                );
                orders.push(IssuedOrder {
                    unit: if body == 0 { None } else { source },
                    order,
                    queue: controller
                        .running()
                        .is_some_and(|running| running.behind_cast),
                });
            }
        }
    }
}

/// What a seat does with an order its script issued. Every host filters through this one rule, so a live match, its
/// re-feed and a local arena keep the same request ledger and predictions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Send,
    /// The order needs the seat's hero, which the seat does not have now.
    Bodiless,
    /// The ledger already holds this request, so sending it again changes nothing.
    Repeat,
}

pub fn delivery(session: &ClientSession, order: IssuedOrder) -> Delivery {
    let retained_body = session
        .own_player()
        .is_some_and(|player| player.unit.is_some());
    if session.own_hero().is_none()
        && order.unit.is_none()
        && dotaoss_core::order_waits_for_hero(order.order, retained_body)
    {
        Delivery::Bodiless
    } else if session.ledger().repeats(order) {
        Delivery::Repeat
    } else {
        Delivery::Send
    }
}
