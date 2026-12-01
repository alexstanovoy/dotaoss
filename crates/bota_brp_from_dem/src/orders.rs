//! Decoding `CDOTAUserMsg_SpectatorPlayerUnitOrders` into `bota_proto::SlotOrder`.

use bota_proto::limits::MAX_ORDERS_TOLD;
use bota_proto::{
    AbilitySlot, EntityId, HeroId, ItemId, ItemSlot, Order, SlotId, SlotOrder, TalentSlot, Target,
    Vec2,
};
use dotadem::kinds::unit_orders;
use dotadem::message::dota::SpectatorUnitOrders;
use rustc_hash::FxHashMap;

use crate::catalogue::catalogue;
use crate::fields::source2_to_vec2;
use crate::map_data::trm_tree_pos;
use crate::stats::OrderCoverage;

/// Lookup context supplied by the converter on the current tick for resolving order entity/slot
/// references.
pub(crate) struct OrderContext<'a> {
    pub slot_of_controller: &'a dyn Fn(i32) -> Option<SlotId>,
    pub is_non_roster_controller: &'a dyn Fn(i32) -> bool,
    pub hero_of_slot: &'a dyn Fn(SlotId) -> Option<(u32, HeroId)>,
    pub entity_id_of_index: &'a dyn Fn(u32) -> Option<EntityId>,
    pub ability_slot_of_entity: &'a dyn Fn(SlotId, Option<u32>, u32) -> Option<(AbilitySlot, bool)>,
    pub ability_key_of_entity: &'a dyn Fn(u32) -> Option<&'a str>,
    pub item_slot_of_entity: &'a dyn Fn(SlotId, Option<u32>, u32) -> Option<(ItemSlot, ItemId)>,
    pub secret_shop_pos: &'a dyn Fn(SlotId, bool) -> Vec2,
}

/// Stateful order decoder handling two-step vector targeting (`VECTOR_TARGET_POSITION` followed by
/// `CAST_POSITION` / `CAST_TARGET`) and scan tracking for `EventKind::Scan`.
#[derive(Default)]
pub(crate) struct OrderDecoder {
    pending_vector: FxHashMap<(SlotId, Option<u32>), Vec2>,
    tick_orders: Vec<SlotOrder>,
    tick_scans: Vec<(SlotId, Vec2)>,
}

impl OrderDecoder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Whether no orders are currently buffered for the active tick.
    pub(crate) fn is_empty(&self) -> bool {
        self.tick_orders.is_empty()
    }

    /// Drains any `RADAR` (Scan) orders issued during the active tick for `EventKind::Scan`.
    pub(crate) fn drain_scans(&mut self) -> Vec<(SlotId, Vec2)> {
        std::mem::take(&mut self.tick_scans)
    }

    /// Consumes all orders accumulated during the current tick, sorted deterministically by
    /// `SlotId` (preserving per-slot issue order) and capped at [`MAX_ORDERS_TOLD`].
    pub(crate) fn drain_tick(&mut self) -> Vec<SlotOrder> {
        if self.tick_orders.is_empty() {
            return Vec::new();
        }
        let mut out = std::mem::take(&mut self.tick_orders);
        out.sort_by_key(|o| o.slot);
        out.truncate(MAX_ORDERS_TOLD);
        out
    }

    /// Appends a synthesized seat order (e.g., `Order::LearnTalent` / `Order::LearnAttributeBonus`
    /// detected from exact entity level transitions) if an identical order was not already decoded
    /// on this tick.
    pub(crate) fn push_synthetic(&mut self, slot: SlotId, order: Order) {
        if self
            .tick_orders
            .iter()
            .any(|o| o.slot == slot && o.order == order)
        {
            return;
        }
        self.push(slot, None, order, false);
    }

    /// Decodes one `CDOTAUserMsg_SpectatorPlayerUnitOrders` message and records coverage counts.
    pub(crate) fn on_message(
        &mut self,
        msg: &SpectatorUnitOrders<'_>,
        ctx: &OrderContext<'_>,
        coverage: &mut OrderCoverage,
    ) {
        coverage.total_messages += 1;
        let Some(opcode) = msg.order_type else {
            coverage.record_unmapped("missing_opcode");
            return;
        };
        let Some(entindex) = msg.entindex else {
            coverage.record_unmapped("missing_controller");
            return;
        };
        let Some(slot) = (ctx.slot_of_controller)(entindex) else {
            if (ctx.is_non_roster_controller)(entindex) {
                coverage.record_ignored("NON_ROSTER_CONTROLLER");
            } else {
                coverage.record_unmapped("unknown_controller_slot");
            }
            return;
        };

        let queue = msg.queue.unwrap_or(false);
        let hero_info = (ctx.hero_of_slot)(slot);
        let hero_src_idx = hero_info.map(|(idx, _)| idx);

        let units: Vec<u32> = msg
            .units()
            .filter_map(|r| r.ok())
            .filter_map(|u| u32::try_from(u).ok())
            .collect();

        let pos = msg
            .position()
            .ok()
            .flatten()
            .and_then(|v| Some(source2_to_vec2(f64::from(v.x?), f64::from(v.y?))));
        let target_entity = msg
            .target_index
            .and_then(|t| u32::try_from(t).ok())
            .and_then(|idx| (ctx.entity_id_of_index)(idx));

        // Handle vector-targeting prefix & cancellation before emitting concrete orders.
        if opcode == unit_orders::VECTOR_TARGET_POSITION {
            if let Some(start) = pos {
                let unit_key = units.first().copied();
                self.pending_vector.insert((slot, unit_key), start);
                coverage.record_mapped("VECTOR_TARGET_POSITION");
            } else {
                coverage.record_unmapped("VECTOR_TARGET_POSITION:no_pos");
            }
            return;
        }
        if opcode == unit_orders::VECTOR_TARGET_CANCELED {
            let unit_key = units.first().copied();
            self.pending_vector.remove(&(slot, unit_key));
            coverage.record_mapped("VECTOR_TARGET_CANCELED");
            return;
        }

        // Seat-wide orders that require no per-unit fan-out.
        match opcode {
            unit_orders::PURCHASE_ITEM => {
                let Some(valve_id) = msg.ability_id.and_then(|v| u32::try_from(v).ok()) else {
                    coverage.record_unmapped("PURCHASE_ITEM:bad_id");
                    return;
                };
                if let Some(item) = catalogue().item_by_valve_id(valve_id) {
                    self.push(slot, None, Order::Buy { item }, queue);
                    coverage.record_mapped("PURCHASE_ITEM");
                } else {
                    coverage.record_unmapped("PURCHASE_ITEM:unmapped_item");
                }
                return;
            }
            unit_orders::BUYBACK => {
                self.push(slot, None, Order::Buyback, false);
                coverage.record_mapped("BUYBACK");
                return;
            }
            unit_orders::GLYPH => {
                self.push(slot, None, Order::Glyph, false);
                coverage.record_mapped("GLYPH");
                return;
            }
            unit_orders::RADAR => {
                if let Some(at) = pos {
                    self.push(slot, None, Order::Scan { at }, false);
                    self.tick_scans.push((slot, at));
                    coverage.record_mapped("RADAR");
                } else {
                    coverage.record_unmapped("RADAR:no_pos");
                }
                return;
            }
            unit_orders::CONTINUE
            | unit_orders::PING_ABILITY
            | unit_orders::TAUNT
            | unit_orders::CAST_RIVER_PAINT
            | unit_orders::PREGAME_ADJUST_ITEM_ASSIGNMENT => {
                coverage.record_ignored(opcode_name(opcode));
                return;
            }
            _ => {}
        }

        // Resolve actor unit list: default to the seat's own hero (`None`).
        let actors: Vec<Option<u32>> = if units.is_empty() {
            vec![None]
        } else {
            units.into_iter().map(Some).collect()
        };

        let mut emitted_any = false;
        let mut ignored_helper_ability = false;
        for actor_src in actors {
            let bota_unit = match actor_src {
                None => None,
                Some(idx) if Some(idx) == hero_src_idx => None,
                Some(idx) => match (ctx.entity_id_of_index)(idx) {
                    Some(eid) => Some(eid),
                    None => continue,
                },
            };

            let maybe_order = match opcode {
                unit_orders::MOVE_TO_POSITION => pos.map(|p| Order::Move {
                    target: Target::Pos(p),
                }),
                unit_orders::MOVE_TO_TARGET => target_entity
                    .map(|id| Order::Move {
                        target: Target::Unit(id),
                    })
                    .or_else(|| {
                        pos.map(|p| Order::Move {
                            target: Target::Pos(p),
                        })
                    }),
                unit_orders::ATTACK_MOVE | unit_orders::PATROL => pos.map(|p| Order::Attack {
                    target: Target::Pos(p),
                }),
                unit_orders::ATTACK_TARGET => target_entity
                    .map(|id| Order::Attack {
                        target: Target::Unit(id),
                    })
                    .or_else(|| {
                        pos.map(|p| Order::Attack {
                            target: Target::Pos(p),
                        })
                    }),
                unit_orders::HOLD_POSITION => Some(Order::Attack {
                    target: Target::None,
                }),
                unit_orders::STOP => Some(Order::Move {
                    target: Target::None,
                }),
                unit_orders::MOVE_TO_DIRECTION | unit_orders::MOVE_RELATIVE => {
                    pos.map(|toward| Order::MoveDirection { toward })
                }
                unit_orders::CAST_POSITION => {
                    let pending = self
                        .pending_vector
                        .remove(&(slot, actor_src))
                        .or_else(|| self.pending_vector.remove(&(slot, None)));
                    let target = match (pending, pos) {
                        (Some(start), Some(end)) => Target::Vector { start, end },
                        (None, Some(p)) => Target::Pos(p),
                        _ => Target::None,
                    };
                    resolve_cast_or_use(msg.ability_id, slot, actor_src, target, false, ctx)
                }
                unit_orders::CAST_TARGET => {
                    let pending = self
                        .pending_vector
                        .remove(&(slot, actor_src))
                        .or_else(|| self.pending_vector.remove(&(slot, None)));
                    let target = match (target_entity, pending, pos) {
                        (Some(unit), Some(_), Some(end)) => Target::VectorUnit { unit, end },
                        (Some(unit), _, _) => Target::Unit(unit),
                        (None, Some(start), Some(end)) => Target::Vector { start, end },
                        (None, None, Some(p)) => Target::Pos(p),
                        _ => Target::None,
                    };
                    resolve_cast_or_use(msg.ability_id, slot, actor_src, target, false, ctx)
                }
                unit_orders::CAST_TARGET_TREE => {
                    let tree_pos = msg
                        .target_index
                        .and_then(|t| usize::try_from(t).ok())
                        .and_then(trm_tree_pos)
                        .or(pos);
                    let target = tree_pos.map_or(Target::None, Target::Pos);
                    resolve_cast_or_use(msg.ability_id, slot, actor_src, target, false, ctx)
                }
                unit_orders::CAST_NO_TARGET | unit_orders::CAST_RUNE => {
                    if let Some(idx) = msg.ability_id.and_then(|a| u32::try_from(a).ok())
                        && let Some(key) = (ctx.ability_key_of_entity)(idx)
                    {
                        match key {
                            "courier_go_to_secretshop" => Some(Order::Move {
                                target: Target::Pos((ctx.secret_shop_pos)(slot, false)),
                            }),
                            "courier_go_to_enemy_secretshop" => Some(Order::Move {
                                target: Target::Pos((ctx.secret_shop_pos)(slot, true)),
                            }),
                            "plus_high_five"
                            | "plus_guild_banner"
                            | "courier_autodeliver"
                            | "courier_queue_pickup_from_stash"
                            | "courier_dequeue_pickup_from_stash" => {
                                ignored_helper_ability = true;
                                None
                            }
                            _ => resolve_cast_or_use(
                                msg.ability_id,
                                slot,
                                actor_src,
                                Target::None,
                                false,
                                ctx,
                            ),
                        }
                    } else {
                        resolve_cast_or_use(
                            msg.ability_id,
                            slot,
                            actor_src,
                            Target::None,
                            false,
                            ctx,
                        )
                    }
                }
                unit_orders::CAST_TOGGLE => {
                    resolve_cast_or_use(msg.ability_id, slot, actor_src, Target::None, true, ctx)
                }
                unit_orders::CAST_TOGGLE_AUTO | unit_orders::CAST_TOGGLE_ALT => {
                    let ab_ent = msg.ability_id.and_then(|a| u32::try_from(a).ok());
                    ab_ent.and_then(|idx| {
                        if let Some((ab_slot, _)) =
                            (ctx.ability_slot_of_entity)(slot, actor_src, idx)
                        {
                            Some(Order::ToggleAuto { slot: ab_slot })
                        } else if let Some((item_slot, item_id)) =
                            (ctx.item_slot_of_entity)(slot, actor_src, idx)
                        {
                            if item_id == ItemId::WARD_DISPENSER {
                                Some(Order::SwitchWard { slot: item_slot })
                            } else {
                                Some(Order::Use {
                                    slot: item_slot,
                                    target: Target::None,
                                })
                            }
                        } else if (ctx.ability_key_of_entity)(idx).is_some_and(|k| {
                            matches!(
                                k,
                                "courier_autodeliver"
                                    | "courier_transfer_items_to_other_player"
                                    | "plus_high_five"
                                    | "plus_guild_banner"
                            )
                        }) {
                            ignored_helper_ability = true;
                            None
                        } else {
                            None
                        }
                    })
                }
                unit_orders::TRAIN_ABILITY => resolve_train(
                    msg.ability_id,
                    slot,
                    actor_src,
                    hero_info.map(|(_, h)| h),
                    ctx,
                ),
                unit_orders::DROP_ITEM | unit_orders::DROP_ITEM_AT_FOUNTAIN => {
                    let item_slot = msg
                        .ability_id
                        .and_then(|a| u32::try_from(a).ok())
                        .and_then(|idx| (ctx.item_slot_of_entity)(slot, actor_src, idx))
                        .map(|(s, _)| s);
                    item_slot.map(|s| Order::Put {
                        slot: s,
                        target: pos.map_or(Target::None, Target::Pos),
                    })
                }
                unit_orders::GIVE_ITEM => {
                    let item_slot = msg
                        .ability_id
                        .and_then(|a| u32::try_from(a).ok())
                        .and_then(|idx| (ctx.item_slot_of_entity)(slot, actor_src, idx))
                        .map(|(s, _)| s);
                    item_slot.map(|s| Order::Put {
                        slot: s,
                        target: target_entity
                            .map(Target::Unit)
                            .or_else(|| pos.map(Target::Pos))
                            .unwrap_or(Target::None),
                    })
                }
                unit_orders::PICKUP_ITEM | unit_orders::PICKUP_RUNE => {
                    target_entity.map(|id| Order::Take {
                        target: Target::Unit(id),
                    })
                }
                unit_orders::SELL_ITEM | unit_orders::SET_ITEM_MARK_FOR_SELL => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| (ctx.item_slot_of_entity)(slot, actor_src, idx))
                    .map(|(s, _)| Order::Sell { slot: s }),
                unit_orders::DISASSEMBLE_ITEM => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| (ctx.item_slot_of_entity)(slot, actor_src, idx))
                    .map(|(s, _)| Order::Disassemble { slot: s }),
                unit_orders::MOVE_ITEM => {
                    let from = msg
                        .ability_id
                        .and_then(|a| u32::try_from(a).ok())
                        .and_then(|idx| (ctx.item_slot_of_entity)(slot, actor_src, idx))
                        .map(|(s, _)| s);
                    // In proto3, target_index == 0 (first inventory slot) is omitted as `None`.
                    let to = u8::try_from(msg.target_index.unwrap_or(0))
                        .ok()
                        .filter(|&s| bota_core::valid_item_slot(usize::from(s)))
                        .map(ItemSlot);
                    from.zip(to).map(|(from, to)| Order::Swap { from, to })
                }
                unit_orders::SET_ITEM_COMBINE_LOCK => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| (ctx.item_slot_of_entity)(slot, actor_src, idx))
                    .map(|(s, _)| Order::SetCombineLock {
                        slot: s,
                        locked: msg.target_index.unwrap_or(1) != 0,
                    }),
                unit_orders::EJECT_ITEM_FROM_STASH => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| (ctx.item_slot_of_entity)(slot, actor_src, idx))
                    .map(|(s, _)| Order::Put {
                        slot: s,
                        target: Target::None,
                    }),
                unit_orders::CONSUME_ITEM => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| (ctx.item_slot_of_entity)(slot, actor_src, idx))
                    .map(|(s, _)| Order::Use {
                        slot: s,
                        target: Target::None,
                    }),
                unit_orders::INTERACT => target_entity
                    .map(|id| Order::Move {
                        target: Target::Unit(id),
                    })
                    .or_else(|| {
                        pos.map(|p| Order::Move {
                            target: Target::Pos(p),
                        })
                    }),
                _ => None,
            };

            if let Some(order) = maybe_order {
                self.push(slot, bota_unit, order, queue);
                emitted_any = true;
            }
        }

        if emitted_any {
            coverage.record_mapped(opcode_name(opcode));
        } else if ignored_helper_ability {
            coverage.record_ignored(opcode_name(opcode));
        } else {
            coverage.record_unmapped(opcode_name(opcode));
        }
    }

    fn push(&mut self, slot: SlotId, unit: Option<EntityId>, order: Order, queue: bool) {
        if self.tick_orders.len() < MAX_ORDERS_TOLD {
            self.tick_orders.push(SlotOrder {
                slot,
                unit,
                order,
                queue,
            });
        }
    }
}

fn resolve_cast_or_use(
    ability_ent: Option<i32>,
    slot: SlotId,
    actor_src: Option<u32>,
    target: Target,
    is_toggle: bool,
    ctx: &OrderContext<'_>,
) -> Option<Order> {
    let idx = u32::try_from(ability_ent?).ok()?;
    if let Some((item_slot, item_id)) = (ctx.item_slot_of_entity)(slot, actor_src, idx) {
        if item_id == ItemId::WARD_DISPENSER && (is_toggle || matches!(target, Target::None)) {
            return Some(Order::SwitchWard { slot: item_slot });
        }
        return Some(Order::Use {
            slot: item_slot,
            target,
        });
    }
    let (ab_slot, force_no_target) = (ctx.ability_slot_of_entity)(slot, actor_src, idx)?;
    Some(Order::Cast {
        slot: ab_slot,
        target: if force_no_target {
            Target::None
        } else {
            target
        },
    })
}

fn resolve_train(
    ability_ent: Option<i32>,
    slot: SlotId,
    actor_src: Option<u32>,
    hero: Option<HeroId>,
    ctx: &OrderContext<'_>,
) -> Option<Order> {
    let idx = u32::try_from(ability_ent?).ok()?;
    if let Some(key) = (ctx.ability_key_of_entity)(idx) {
        if key == "special_bonus_attributes" {
            return Some(Order::LearnAttributeBonus);
        }
        if key.starts_with("special_bonus_") {
            if let Some(hero_id) = hero
                && let Some(keys) = bota_core::hero_talent_keys(hero_id)
                && let Some(t_idx) = keys.iter().position(|&tk| tk == key)
            {
                return Some(Order::LearnTalent {
                    talent: TalentSlot(t_idx as u8),
                });
            }
            return None;
        }
    }
    let (ab_slot, _) = (ctx.ability_slot_of_entity)(slot, actor_src, idx)?;
    Some(Order::Learn { slot: ab_slot })
}

fn opcode_name(opcode: i32) -> &'static str {
    match opcode {
        unit_orders::NONE => "NONE",
        unit_orders::MOVE_TO_POSITION => "MOVE_TO_POSITION",
        unit_orders::MOVE_TO_TARGET => "MOVE_TO_TARGET",
        unit_orders::ATTACK_MOVE => "ATTACK_MOVE",
        unit_orders::ATTACK_TARGET => "ATTACK_TARGET",
        unit_orders::CAST_POSITION => "CAST_POSITION",
        unit_orders::CAST_TARGET => "CAST_TARGET",
        unit_orders::CAST_TARGET_TREE => "CAST_TARGET_TREE",
        unit_orders::CAST_NO_TARGET => "CAST_NO_TARGET",
        unit_orders::CAST_TOGGLE => "CAST_TOGGLE",
        unit_orders::HOLD_POSITION => "HOLD_POSITION",
        unit_orders::TRAIN_ABILITY => "TRAIN_ABILITY",
        unit_orders::DROP_ITEM => "DROP_ITEM",
        unit_orders::GIVE_ITEM => "GIVE_ITEM",
        unit_orders::PICKUP_ITEM => "PICKUP_ITEM",
        unit_orders::PICKUP_RUNE => "PICKUP_RUNE",
        unit_orders::PURCHASE_ITEM => "PURCHASE_ITEM",
        unit_orders::SELL_ITEM => "SELL_ITEM",
        unit_orders::DISASSEMBLE_ITEM => "DISASSEMBLE_ITEM",
        unit_orders::MOVE_ITEM => "MOVE_ITEM",
        unit_orders::CAST_TOGGLE_AUTO => "CAST_TOGGLE_AUTO",
        unit_orders::STOP => "STOP",
        unit_orders::TAUNT => "TAUNT",
        unit_orders::BUYBACK => "BUYBACK",
        unit_orders::GLYPH => "GLYPH",
        unit_orders::EJECT_ITEM_FROM_STASH => "EJECT_ITEM_FROM_STASH",
        unit_orders::CAST_TOGGLE_ALT => "CAST_TOGGLE_ALT",
        unit_orders::CAST_RUNE => "CAST_RUNE",
        unit_orders::MOVE_TO_DIRECTION => "MOVE_TO_DIRECTION",
        unit_orders::PATROL => "PATROL",
        unit_orders::VECTOR_TARGET_POSITION => "VECTOR_TARGET_POSITION",
        unit_orders::RADAR => "RADAR",
        unit_orders::SET_ITEM_COMBINE_LOCK => "SET_ITEM_COMBINE_LOCK",
        unit_orders::CONTINUE => "CONTINUE",
        unit_orders::VECTOR_TARGET_CANCELED => "VECTOR_TARGET_CANCELED",
        unit_orders::CAST_RIVER_PAINT => "CAST_RIVER_PAINT",
        unit_orders::PREGAME_ADJUST_ITEM_ASSIGNMENT => "PREGAME_ADJUST_ITEM_ASSIGNMENT",
        unit_orders::DROP_ITEM_AT_FOUNTAIN => "DROP_ITEM_AT_FOUNTAIN",
        unit_orders::CONSUME_ITEM => "CONSUME_ITEM",
        unit_orders::SET_ITEM_MARK_FOR_SELL => "SET_ITEM_MARK_FOR_SELL",
        unit_orders::PING_ABILITY => "PING_ABILITY",
        unit_orders::INTERACT => "INTERACT",
        unit_orders::MOVE_RELATIVE => "MOVE_RELATIVE",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotadem::message::dota::SpectatorUnitOrders;

    #[test]
    fn move_item_proto3_default_target_zero_maps_to_slot_zero() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let slot_of = |c: i32| (c == 2).then_some(SlotId(0));
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::AXE));
        let eid_of = |idx: u32| Some(EntityId { idx, generation: 1 });
        let ab_slot = |_: SlotId, _: Option<u32>, _: u32| None;
        let ab_key = |_: u32| None;
        let it_slot = |_: SlotId, _: Option<u32>, ent: u32| {
            (ent == 500).then_some((ItemSlot(6), ItemId::BLINK_DAGGER))
        };
        let secret_fn = |_: SlotId, _: bool| secret;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            secret_shop_pos: &secret_fn,
        };

        let mut msg = SpectatorUnitOrders::decode(&[]).expect("empty proto");
        msg.entindex = Some(2);
        msg.order_type = Some(unit_orders::MOVE_ITEM);
        msg.ability_id = Some(500);
        // Proto3 omits target_index == 0 as `None` on the wire!
        msg.target_index = None;
        dec.on_message(&msg, &ctx, &mut cov);

        let out = dec.drain_tick();
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].order,
            Order::Swap {
                from: ItemSlot(6),
                to: ItemSlot(0)
            }
        );
        assert_eq!(cov.unmapped_total, 0);
    }

    #[test]
    fn courier_deliver_and_secret_shop_and_synthetic_talent_orders_map_cleanly() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let slot_of = |c: i32| (c == 2).then_some(SlotId(0));
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::AXE));
        let eid_of = |idx: u32| Some(EntityId { idx, generation: 1 });
        let ab_slot = |_: SlotId, actor: Option<u32>, ent: u32| {
            (actor == Some(200) && ent == 600).then_some((AbilitySlot(2), true))
        };
        let ab_key = |ent: u32| match ent {
            601 => Some("courier_go_to_secretshop"),
            _ => None,
        };
        let it_slot = |_: SlotId, _: Option<u32>, ent: u32| {
            (ent == 700).then_some((ItemSlot(1), ItemId::WARD_DISPENSER))
        };
        let secret_fn = |_: SlotId, _: bool| secret;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            secret_shop_pos: &secret_fn,
        };

        // `courier_go_to_secretshop` -> `Order::Move` to secret shop position.
        let mut msg_shop = SpectatorUnitOrders::decode(&[]).expect("empty proto");
        msg_shop.entindex = Some(2);
        msg_shop.order_type = Some(unit_orders::CAST_NO_TARGET);
        msg_shop.ability_id = Some(601);
        dec.on_message(&msg_shop, &ctx, &mut cov);

        // `CAST_TOGGLE_ALT` on Ward Dispenser -> `Order::SwitchWard`.
        let mut msg_ward = SpectatorUnitOrders::decode(&[]).expect("empty proto");
        msg_ward.entindex = Some(2);
        msg_ward.order_type = Some(unit_orders::CAST_TOGGLE_ALT);
        msg_ward.ability_id = Some(700);
        dec.on_message(&msg_ward, &ctx, &mut cov);

        // Synthetic talent order dedupes cleanly.
        dec.push_synthetic(
            SlotId(0),
            Order::LearnTalent {
                talent: TalentSlot(0),
            },
        );
        dec.push_synthetic(
            SlotId(0),
            Order::LearnTalent {
                talent: TalentSlot(0),
            },
        );

        let out = dec.drain_tick();
        assert_eq!(out.len(), 3);
        assert_eq!(
            out[0].order,
            Order::Move {
                target: Target::Pos(secret)
            }
        );
        assert_eq!(out[1].order, Order::SwitchWard { slot: ItemSlot(1) });
        assert_eq!(
            out[2].order,
            Order::LearnTalent {
                talent: TalentSlot(0)
            }
        );
    }
}
