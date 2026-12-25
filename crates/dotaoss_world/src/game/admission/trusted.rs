//! Commands of whoever runs the world, taken without asking whether a seat may give them: for tests, benchmarks and outside
//! harnesses. A released server has none of this.

use std::borrow::Cow;

use dotaoss_proto::{
    AttackTarget, Cheat, EntityId, NavTarget, PutTarget, QueueMode, RejectReason, SlotId,
    TakeTarget,
};

use super::checks::Asked;
use super::token::{BodyCommand, Occasion, OwnedBody, Resolved, Revalidated, VisibleTarget};
use crate::game::{Command, Event, ResolvedOrder, World, WorldOrder};

/// A command that is no player's request. A body does as it is told, whatever a seat could see or a control forbids; what
/// needs a leave (a purchase, a skill point, the Glyph, a cheat) still needs it, for without one there is nothing to carry
/// out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedCommand(Command);

impl From<Command> for TrustedCommand {
    fn from(cmd: Command) -> Self {
        Self(cmd)
    }
}

impl World {
    /// One tick of the match: every command taken in the order given, then
    /// [`World::step`]. Commands are trusted simulation inputs, not player
    /// requests: use [`DelayLine`](crate::game::DelayLine) for untrusted orders. A completed
    /// Map2 ignores commands and advances no further.
    pub fn advance_trusted(&mut self, cmds: &[TrustedCommand]) -> Vec<Event> {
        let mut events = Vec::new();
        if !self.begin_commands(&mut events) {
            return events;
        }
        for TrustedCommand(cmd) in cmds {
            if let Ok(cmd) = self.cheat_from_view(cmd)
                && let Some(order) = self.trust(&cmd)
            {
                self.carry_out(order, &mut events);
            }
            self.settle_after(&cmd.order);
        }
        self.tick_world_into(&mut events);
        events
    }

    /// What a trusted command comes to; nothing when there is nobody or nothing to carry it out with.
    fn trust<'o>(&self, cmd: &'o Command) -> Option<Revalidated<'o>> {
        let seat = self.acting_seat(cmd.slot, cmd.unit, &cmd.order);
        let order = match &cmd.order {
            WorldOrder::Seat(order) => Resolved::Seat(self.check_seat_order(seat, *order).ok()?),
            WorldOrder::Cheat(cheat) => Resolved::Cheat {
                seat,
                target: self.check_cheat_order(seat, cmd.unit, cheat).ok()?,
                cheat,
            },
            WorldOrder::Unit(order) => self.trust_unit_order(seat, cmd.unit, order, cmd.queue)?,
        };
        Some(self.admitted(cmd.slot, cmd.seq, cmd.order.label(), order))
    }

    fn trust_unit_order(
        &self,
        slot: SlotId,
        named: Option<EntityId>,
        order: &ResolvedOrder,
        queue: QueueMode,
    ) -> Option<Resolved<'static>> {
        let seat = self.seat(slot)?;
        if self.for_dead_hero(slot, named) {
            let order = self.unit_order_while_down(seat, order, true).ok()?;
            let deed = self.check_unit_while_down(seat, &order).ok()?;
            return Some(Resolved::Deed(deed));
        }
        let unit = self.driven_by(slot, named)?;
        let order = self.map_resolved_ability_order(unit, *order, true)?;
        if !order.queues() {
            return match self.check_act(unit, seat, &order) {
                Ok(Asked::Deed(deed)) => Some(Resolved::Deed(deed)),
                Ok(Asked::Command(_)) | Err(_) => None,
            };
        }
        let mark = match order {
            ResolvedOrder::Move {
                target: NavTarget::Unit(mark),
            }
            | ResolvedOrder::Attack {
                target: AttackTarget::Unit(mark),
            }
            | ResolvedOrder::Take {
                target: TakeTarget(mark),
            }
            | ResolvedOrder::Put {
                target: PutTarget::Unit(mark),
                ..
            } => self.of_wire(mark).map(VisibleTarget),
            _ => None,
        };
        Some(Resolved::Body {
            seat: slot,
            body: OwnedBody(unit),
            command: BodyCommand { order, mark },
            occasion: Occasion::Given(queue),
        })
    }

    /// A command whose cheat names an ability by its place on the bar its hero is shown, naming it by its place in the book:
    /// refused when the bar has no such place. Any other command is as it was.
    pub(in crate::game) fn cheat_from_view<'c>(
        &self,
        cmd: &'c Command,
    ) -> Result<Cow<'c, Command>, RejectReason> {
        let WorldOrder::Cheat(cheat) = &cmd.order else {
            return Ok(Cow::Borrowed(cmd));
        };
        let seat = self.acting_seat(cmd.slot, cmd.unit, &cmd.order);
        let learns = matches!(**cheat, Cheat::LearnAbility { .. });
        if !learns || self.for_dead_hero(seat, cmd.unit) {
            return Ok(Cow::Borrowed(cmd));
        }
        let Some(unit) = self.driven_by(seat, cmd.unit) else {
            return Ok(Cow::Borrowed(cmd));
        };
        let order = self
            .map_world_ability_order(unit, cmd.order.clone(), true)
            .ok_or(RejectReason::EmptySlot)?;
        Ok(Cow::Owned(Command {
            order,
            ..cmd.clone()
        }))
    }
}
