//! Persistent Workshop action queues, bound to the bodies a seat controls.
use crate::bot_actions::BotActions;
use crate::memory::{KnownUnit, Snapshot};
use crate::session::BotSession;
use dotaoss_client::{ClientSession, IssuedOrder, OrderLedger, body_alive};
use dotaoss_proto::{EntityId, Order, SlotId, UnitKind, UnitView, limits::MAX_ORDERS_PER_TICK};

/// Action controllers of a bot: its hero, its courier, and the other units it owns and
/// controls (summons, illusions, dominated creeps), up to [`MINION_BODIES`] of them at once.
pub const CONTROLLED_BODIES: usize = 2 + MINION_BODIES;
/// Minions a bot may drive through persistent actions at once; covers Broodmother spiderlings,
/// Phantom Lancer illusions, and multi-summon zoo lineups without overflowing controllers.
pub const MINION_BODIES: usize = 32;
const FIRST_MINION_BODY: usize = 2;

#[derive(Clone)]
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
                orders.push(IssuedOrder::Unit {
                    unit: if body == 0 { None } else { source },
                    order,
                    queue: if controller
                        .running()
                        .is_some_and(|running| running.behind_cast)
                    {
                        dotaoss_proto::QueueMode::Append
                    } else {
                        dotaoss_proto::QueueMode::Now
                    },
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
    let own_hero_id = session.own_player().and_then(|player| player.unit);
    let retained_body = own_hero_id.is_some();
    let bodiless = match &order {
        IssuedOrder::Unit { unit, order, .. } => {
            session.own_hero().is_none()
                && (unit.is_none() || *unit == own_hero_id)
                && dotaoss_core::order_waits_for_hero(order, retained_body)
        }
        IssuedOrder::Seat(_) | IssuedOrder::Cheat { .. } => false,
    };
    if bodiless {
        Delivery::Bodiless
    } else if session.ledger().repeats(order) {
        Delivery::Repeat
    } else {
        Delivery::Send
    }
}

/// The ledger as the bot session's view and entity tracks now hold it: orders of a dead or lost
/// body dropped, and standing moves/attacks targeting a unit no longer in sight turned to the
/// place it was last seen (or dropped when a death or visibility gap invalidated that position).
pub fn reconcile_ledger(session: &BotSession) -> OrderLedger {
    session
        .ledger()
        .map_standing(|order| reconcile_directive(session, order))
}

/// A standing order as the bot session's view and entity tracks now hold it: dropped when its
/// body is dead, and when it follows or attacks a unit no longer in sight turned to the place
/// the unit was last seen there, or dropped if that is not known to be its latest place.
pub fn reconcile_directive(session: &BotSession, mut issued: IssuedOrder) -> Option<IssuedOrder> {
    let IssuedOrder::Unit {
        unit,
        ref mut order,
        ..
    } = issued
    else {
        return Some(issued);
    };
    if !body_alive(session, unit) {
        return None;
    }
    let target = match *order {
        Order::Move {
            target: dotaoss_proto::NavTarget::Unit(target),
        }
        | Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(target),
        } => target,
        _ => return Some(issued),
    };
    let current = session.current()?;
    if current.unit(target).is_some_and(unit_alive)
        || current
            .loot
            .binary_search_by_key(&target, |loot| loot.id)
            .is_ok()
        || current
            .runes
            .binary_search_by_key(&target, |rune| rune.id)
            .is_ok()
    {
        return Some(issued);
    }
    if current.unit(target).is_some() {
        return None;
    }
    let observed = session.entity(target)?;
    // Gaps and same-tick deaths can hide a newer server last-seen position.
    if observed.last_seen_tick.checked_add(1) != Some(current.tick.index())
        || observed
            .last_death
            .is_some_and(|death| death.tick >= observed.last_seen_tick)
    {
        return None;
    }
    match order {
        Order::Move { target } => *target = dotaoss_proto::NavTarget::Pos(observed.unit.pos),
        Order::Attack { target } => *target = dotaoss_proto::AttackTarget::Pos(observed.unit.pos),
        _ => {}
    }
    Some(issued)
}

fn unit_alive(unit: &UnitView) -> bool {
    unit.hp > 0
}

#[cfg(test)]
mod reconcile_tests {
    use super::*;
    use dotaoss_client::{MatchStatic, SessionOptions, test_fixtures};
    use dotaoss_proto::{EventKind, Team, Ticks, Vec2};

    #[test]
    fn reconcile_directive_turns_fogged_target_into_pos_and_drops_dead_target() {
        let statics = MatchStatic::new(&test_fixtures::test_match_info()).unwrap();
        let mut session =
            BotSession::seat(statics, SlotId::of::<0>(), None, SessionOptions::default()).unwrap();
        let hero = test_fixtures::unit_row(1, UnitKind::Hero, 600);
        let mut enemy = test_fixtures::unit_row(2, UnitKind::CreepMelee, 400);
        enemy.team = Team::Dire;
        enemy.owner = None;
        enemy.vision_radius = None;
        enemy.true_sight_radius = None;
        enemy.pos = Vec2::from_ints(900, 700);
        let enemy_id = enemy.id;
        let order = IssuedOrder::hero(Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(enemy_id),
        });

        session
            .ingest_tick(
                test_fixtures::side_record(test_fixtures::view_at(
                    1,
                    vec![hero.clone(), enemy.clone()],
                )),
                &mut (),
            )
            .unwrap();
        assert_eq!(
            reconcile_directive(&session, order.clone()),
            Some(order.clone())
        );

        // Enemy walks into fog on tick 2: standing attack turns into last-seen position.
        session
            .ingest_tick(
                test_fixtures::side_record(test_fixtures::view_at(2, vec![hero.clone()])),
                &mut (),
            )
            .unwrap();
        assert_eq!(
            reconcile_directive(&session, order.clone()),
            Some(IssuedOrder::hero(Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(enemy.pos),
            }))
        );

        // Enemy reappears on tick 3, dies on tick 3, disappears on tick 4: directive drops.
        session
            .ingest_tick(
                test_fixtures::side_record_with_events(
                    test_fixtures::view_at(3, vec![hero.clone(), enemy]),
                    vec![EventKind::Died {
                        unit: enemy_id,
                        killer: Some(hero.id),
                        denied: false,
                        gold: 0,
                        bounty: None,
                        assists: 0,
                        awards: None,
                        credited_hero: None,
                        bounty_gross: None,
                    }],
                ),
                &mut (),
            )
            .unwrap();
        session
            .ingest_tick(
                test_fixtures::side_record(test_fixtures::view_at(4, vec![hero])),
                &mut (),
            )
            .unwrap();
        assert_eq!(reconcile_directive(&session, order), None);
    }

    #[test]
    fn delivery_holds_back_dead_hero_orders_whether_implicit_or_named_by_id() {
        let statics = MatchStatic::new(&test_fixtures::test_match_info()).unwrap();
        let mut session =
            BotSession::seat(statics, SlotId::of::<0>(), None, SessionOptions::default()).unwrap();
        let hero_id = EntityId::new(1, 1);
        let mut view = test_fixtures::view_at(1, vec![]);
        view.players[0].unit = Some(hero_id);
        view.players[0].respawn_left = Ticks::new(10);
        session
            .ingest_tick(test_fixtures::side_record(view), &mut ())
            .unwrap();
        assert!(session.own_hero().is_none());

        let move_order = Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(200, 200)),
        };
        assert_eq!(
            delivery(&session, IssuedOrder::hero(move_order)),
            Delivery::Bodiless
        );
        assert_eq!(
            delivery(&session, IssuedOrder::unit(Some(hero_id), move_order)),
            Delivery::Bodiless
        );
    }
}
