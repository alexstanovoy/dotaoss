//! Buyback: a seat pays to have its dead hero stand up at once, then waits
//! out a cooldown, and the hero's next death lasts longer.

use dotaoss_core::{buyback_cost, buyback_refusal, rules};
use dotaoss_proto::{BuybackView, EventKind, RejectReason, SlotId};

use crate::game::{Drift, Event, EventVisibility, Seat, World};

/// The leave a seat has to buy its hero back now, and what it pays. Only [`World::buyback_permit`] gives one.
#[must_use = "a permit changes nothing until it is used"]
#[derive(Debug)]
pub(crate) struct BuybackPermit {
    /// The place of the seat in the match.
    seat: usize,
    cost: i32,
}

impl World {
    /// Whether a seat may buy its hero back now.
    pub fn check_buyback(&self, slot: SlotId) -> Result<(), RejectReason> {
        self.buyback_permit(slot).map(drop)
    }

    pub(crate) fn buyback_permit(&self, slot: SlotId) -> Result<BuybackPermit, RejectReason> {
        let (index, seat) = self
            .seats
            .iter()
            .enumerate()
            .find(|(_, seat)| seat.slot == slot)
            .ok_or(RejectReason::HeroDead)?;
        let cost = self.buyback_cost_of(seat);
        buyback_refusal(
            seat.dead(),
            seat.gold,
            cost,
            self.tick,
            seat.buyback.ready_at,
            seat.reincarnating_at.is_some() || self.has_ceaseless_dirge_pending(seat),
        )?;
        Ok(BuybackPermit { seat: index, cost })
    }

    /// Buys a seat's hero back: the seat pays, the hero stands up
    /// where a respawn stands it (its fountain, or where it fell on a map that
    /// raises heroes so), the cooldown starts and the hero's next death owes
    /// its penalty. Everyone is told.
    pub(crate) fn buy_back(
        &mut self,
        permit: BuybackPermit,
        events: &mut Vec<Event>,
    ) -> Result<(), Drift> {
        let BuybackPermit { seat: index, cost } = permit;
        let now = self.tick;
        let slot = self.seats[index].slot;
        self.seats[index].spend_gold(cost)?;
        self.respawn(index);
        let ledger = &mut self.seats[index].buyback;
        ledger.ready_at = now + rules::BUYBACK_COOLDOWN_TICKS;
        ledger.respawn_penalty = rules::BUYBACK_RESPAWN_PENALTY_TICKS;
        ledger.last = Some(now);
        events.push(Event::Fact {
            kind: EventKind::BoughtBack { slot },
            visible_to: EventVisibility::Everyone,
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
        Ok(())
    }

    /// What a buyback costs a seat now.
    pub fn buyback_cost_of(&self, seat: &Seat) -> i32 {
        buyback_cost(self.owned_net_worth(seat))
    }

    /// A seat's buyback as its own side is told it.
    pub(crate) fn buyback_view(&self, seat: &Seat) -> BuybackView {
        BuybackView {
            cost: self.buyback_cost_of(seat),
            ready_at: dotaoss_proto::Tick::new(seat.buyback.ready_at),
            respawn_penalty: dotaoss_proto::Ticks::new(seat.buyback.respawn_penalty),
        }
    }
}
