//! Retained refusal facts for the seat's two controlled bodies. What an item did is an observation of
//! the unit that used it, kept on its track beside everyone else's.
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{EntityId, Order, RejectReason};

/// A received refusal, correlated with the locally numbered request it rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemUseRefusal {
    pub sequence: u32,
    pub source: EntityId,
    pub issued_at: u32,
    pub order: Order,
    pub reason: RejectReason,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    sequence: u32,
    source: EntityId,
    issued_at: u32,
    order: Order,
}
/// Fixed storage; replacing a body clears its history.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ItemUses {
    bodies: [Option<EntityId>; 2],
    requests: [Option<Request>; 2],
    refused: [Option<ItemUseRefusal>; 2],
}
impl ItemUses {
    pub fn bind(&mut self, bodies: [Option<EntityId>; 2]) {
        for (index, body) in bodies.into_iter().enumerate() {
            if self.bodies[index] != body {
                self.bodies[index] = body;
                self.requests[index] = None;
                self.refused[index] = None;
            }
        }
    }
    pub fn record(&mut self, sequence: u32, seen: u32, issued: IssuedOrder, source: EntityId) {
        let IssuedOrder::Unit { order, .. } = issued else {
            return;
        };
        let Some(index) = self.bodies.iter().position(|&body| body == Some(source)) else {
            return;
        };
        self.requests[index] = Some(Request {
            sequence,
            source,
            issued_at: seen,
            order,
        });
        self.refused[index] = None;
    }
    pub fn reject(&mut self, sequence: u32, reason: RejectReason) {
        for (index, request) in self.requests.iter().enumerate() {
            if let Some(request) = request
                && request.sequence == sequence
                && self.refused[index].is_none()
            {
                self.refused[index] = Some(ItemUseRefusal {
                    sequence,
                    source: request.source,
                    issued_at: request.issued_at,
                    order: request.order,
                    reason,
                });
            }
        }
    }
    pub fn refusals(&self) -> [Option<ItemUseRefusal>; 2] {
        self.refused.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{ItemSlot, Target};
    fn source(index: u32) -> EntityId {
        EntityId::new(index, 0)
    }
    fn issued(unit: Option<EntityId>) -> IssuedOrder {
        IssuedOrder::unit(
            unit,
            Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::None,
            },
        )
    }
    #[test]
    fn only_the_correlated_request_can_be_refused_and_a_new_body_replaces_old_facts() {
        let mut uses = ItemUses::default();
        let hero = source(7);
        let courier = source(8);
        uses.bind([Some(hero), Some(courier)]);
        uses.record(10, 20, issued(None), hero);
        uses.record(11, 20, issued(Some(courier)), courier);
        uses.reject(9, RejectReason::Disabled);
        assert_eq!(uses.refusals(), [None, None]);
        uses.reject(10, RejectReason::OnCooldown);
        assert_eq!(
            uses.refusals()[0].as_ref().unwrap().reason,
            RejectReason::OnCooldown
        );
        assert_eq!(uses.refusals()[1], None);
        uses.record(12, 21, issued(None), hero);
        uses.reject(10, RejectReason::EmptySlot);
        assert_eq!(uses.refusals(), [None, None]);
        uses.reject(11, RejectReason::Disabled);
        assert_eq!(uses.refusals()[1].as_ref().unwrap().source, courier);
        let replacement = EntityId::new(courier.index(), 1);
        uses.bind([Some(hero), Some(replacement)]);
        uses.record(13, 21, issued(Some(replacement)), replacement);
        uses.reject(11, RejectReason::Disabled);
        assert_eq!(uses.refusals(), [None, None]);
    }
}
