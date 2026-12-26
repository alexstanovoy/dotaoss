//! Orders for explicitly named units in the current observation.
use dotaoss_proto::{EntityId, MAX_ORDERS_PER_TICK, Order, QueueMode, UnitView};

use crate::{ClientSession, IssuedOrder};

/// Living bodies controlled by this seat, in snapshot order.
pub fn driven(session: &ClientSession) -> impl Iterator<Item = &UnitView> {
    session.admission_facts().into_iter().flat_map(|facts| {
        facts
            .view()
            .units
            .iter()
            .filter(move |unit| unit.hp > 0 && facts.controls(unit))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionError {
    TooManyUnits,
}

/// One order per distinct unit, in first-occurrence order. The input is bounded
/// by the number of orders a seat can give in one tick.
pub fn group(
    units: &[EntityId],
    order: Order,
    queue: QueueMode,
) -> Result<Vec<IssuedOrder>, SelectionError> {
    if units.len() > MAX_ORDERS_PER_TICK {
        return Err(SelectionError::TooManyUnits);
    }
    Ok(units
        .iter()
        .enumerate()
        .filter(|(at, id)| !units[..*at].contains(id))
        .map(|(_, &id)| IssuedOrder::Unit {
            unit: Some(id),
            order,
            queue,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{test_match_info, unit_row, view_at};
    use crate::{MatchStatic, SessionOptions};
    use dotaoss_proto::{AttackTarget, SlotId, Team, UnitKind};

    #[test]
    fn driven_uses_the_current_control_mask_and_observers_drive_nothing() {
        let statics = MatchStatic::new(&test_match_info()).unwrap();
        let mut seat = ClientSession::seat(
            statics.clone(),
            SlotId::of::<0>(),
            None,
            SessionOptions::default(),
        )
        .unwrap();
        let mut spectator = ClientSession::spectator(statics, SessionOptions::default());
        let hero = unit_row(1, UnitKind::Hero, 600);
        let courier = unit_row(2, UnitKind::Courier, 100);
        let mut shared = unit_row(3, UnitKind::Summon, 100);
        shared.owner = None;
        shared.set_controllable_by(Some(1));
        let mut withheld = unit_row(4, UnitKind::Summon, 100);
        withheld.set_controllable_by(Some(0));
        let mut enemy = unit_row(5, UnitKind::Summon, 100);
        enemy.team = Team::Dire;
        enemy.owner = None;
        enemy.set_vision_radius(None);
        enemy.set_true_sight_radius(None);
        let expected = [hero.id, courier.id, shared.id];
        let view = view_at(1, vec![hero, courier, shared, withheld, enemy]);
        let record = crate::session::tests::side_record(view);
        seat.ingest_tick(record.clone(), &mut ()).unwrap();
        spectator.ingest_tick(record, &mut ()).unwrap();
        assert_eq!(
            driven(&seat).map(|unit| unit.id).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(driven(&spectator).count(), 0);
    }

    #[test]
    fn group_orders_keep_the_first_occurrence_of_each_handle_and_queue_flag() {
        let a = EntityId::new(1, 2);
        let b = EntityId::new(1, 3);
        let order = Order::Attack {
            target: AttackTarget::None,
        };
        let issued = group(&[b, a, b], order, QueueMode::Append).unwrap();
        assert_eq!(
            issued,
            [b, a].map(|id| IssuedOrder::Unit {
                unit: Some(id),
                order,
                queue: QueueMode::Append
            })
        );
        let too_many = vec![a; MAX_ORDERS_PER_TICK + 1];
        assert_eq!(
            group(&too_many, order, QueueMode::Now),
            Err(SelectionError::TooManyUnits)
        );
    }
}
