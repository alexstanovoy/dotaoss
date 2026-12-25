//! Decoding `CDOTAUserMsg_SpectatorPlayerUnitOrders` into `dotaoss_proto::SlotOrder`.

use dotadem::Handle;
use dotadem::kinds::unit_orders;
use dotadem::message::dota::SpectatorUnitOrders;
use dotaoss_proto::limits::MAX_ORDERS_TOLD;
use dotaoss_proto::{
    AbilityId, AbilitySlot, Aim, AttackTarget, EntityId, HeroId, Inflictor, ItemId, ItemSlot,
    MapPos, NavTarget, Order, PutTarget, QueueMode, RecordedOrder, SeatOrder, SlotId, SlotOrder,
    TakeTarget, Target, Vec2,
};
use rustc_hash::FxHashMap;

use crate::catalogue::catalogue;
use crate::fields::pointed_spot;
use crate::kit::TRANSFER_TO_OTHER_PLAYER;
use crate::map_data::DotaMapData;
use crate::stats::OrderCoverage;

/// Hard bound on outstanding `VECTOR_TARGET_POSITION` staging entries against untrusted inputs.
const MAX_PENDING_VECTORS: usize = 64;
/// At the two-tick HLTV cadence this retains one second of sequenced dragging.
const MAX_PENDING_VECTOR_AGE: u8 = 15;
/// How many recorded ticks a purchase may come after the order it was asked for with: Dota carries
/// it out within a few packets, and a later one of the same item was asked for anew.
const PURCHASE_AGE: u8 = 5;
/// Keep a launch hint only through the next Source 2 packet interval.
const PROJECTILE_CAST_AGE: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProjectileAim {
    Linear,
    Tracking(EntityId),
}

struct ProjectileCast {
    inflictor: Inflictor,
    aim: ProjectileAim,
    age: u8,
}

/// Staged endpoint from `VECTOR_TARGET_POSITION` (opcode 30) waiting for its paired
/// `CAST_POSITION` (opcode 5) or `CAST_TARGET` (opcode 6).
#[derive(Clone, Copy, Debug)]
struct PendingVector {
    end: Vec2,
    ability_id: Option<i32>,
    seq: Option<i32>,
    age: u8,
}

/// A purchase order the replay told, until the purchase it asked for is logged.
struct OpenPurchase {
    seat: SlotId,
    item: ItemId,
    age: u8,
}

/// The orders of one tick, by seat and in the order they were given.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct TickOrders {
    pub(crate) told: Vec<SlotOrder>,
    /// The places in `told` of the orders worked out from what came of them, ascending.
    pub(crate) inferred: Vec<u16>,
}

impl TickOrders {
    fn sorted(mut orders: Vec<PendingOrder>) -> Self {
        orders.sort_by_key(|pending| pending.order.slot);
        orders.truncate(MAX_ORDERS_TOLD);
        let inferred = (0_u16..)
            .zip(&orders)
            .filter_map(|(at, pending)| pending.inferred.then_some(at))
            .collect();
        Self {
            told: orders.into_iter().map(|pending| pending.order).collect(),
            inferred,
        }
    }

    /// Adds an order worked out from what came of it, after the others of its seat.
    pub(crate) fn infer(&mut self, slot: SlotId, order: Order) {
        if self.told.len() >= MAX_ORDERS_TOLD {
            return;
        }
        let place = self.told.partition_point(|told| told.slot <= slot);
        self.told
            .insert(place, unit_order(slot, None, order, false));
        let place = place as u16;
        let first_after = self.inferred.partition_point(|&at| at < place);
        for at in &mut self.inferred[first_after..] {
            *at += 1;
        }
        self.inferred.insert(first_after, place);
    }
}

struct PendingOrder {
    order: SlotOrder,
    inferred: bool,
}

fn unit_order(slot: SlotId, unit: Option<EntityId>, order: Order, queue: bool) -> SlotOrder {
    SlotOrder {
        slot,
        order: RecordedOrder::Unit {
            unit,
            order,
            queue: if queue {
                QueueMode::Append
            } else {
                QueueMode::Now
            },
        },
    }
}

/// Lookup context supplied by the converter on the current tick for resolving order entity/slot
/// references.
pub(crate) struct OrderContext<'a> {
    pub slot_of_controller: &'a dyn Fn(i32) -> Option<SlotId>,
    pub is_non_roster_controller: &'a dyn Fn(i32) -> bool,
    pub is_opposing_actor: &'a dyn Fn(SlotId, u32) -> bool,
    pub is_dead_non_primary_actor: &'a dyn Fn(SlotId, u32) -> bool,
    pub is_non_networked_cosmetic_ability: &'a dyn Fn(SlotId, u32) -> bool,
    pub hero_of_slot: &'a dyn Fn(SlotId) -> Option<(u32, HeroId)>,
    pub entity_id_of_index: &'a dyn Fn(u32) -> Option<EntityId>,
    pub entity_pos_of_index: &'a dyn Fn(u32) -> Option<Vec2>,
    pub ability_slot_of_entity: &'a dyn Fn(SlotId, Option<u32>, u32) -> Option<(AbilitySlot, bool)>,
    pub ability_key_of_entity: &'a dyn Fn(u32) -> Option<&'a str>,
    pub item_slot_of_entity: &'a dyn Fn(SlotId, Option<u32>, u32) -> Option<(ItemSlot, ItemId)>,
    pub sale_mark: &'a SaleMarkLookup<'a>,
    pub secret_shop_pos: &'a dyn Fn(SlotId, bool) -> Vec2,
    pub planted_tree_pos: &'a dyn Fn(u32) -> Option<Vec2>,
    pub map: &'a DotaMapData,
}

type SaleMarkLookup<'a> = dyn Fn(SlotId, u32, u32) -> Option<(Handle, ItemSlot, bool)> + 'a;

/// A swap an earlier order of the active tick made. The converter resolves item entities against
/// the previous tick's snapshot, but the game carries the orders of a tick out one after another,
/// so every later order of the tick has to look for its item where the swap left it.
#[derive(Clone, Copy)]
struct SlotSwap {
    seat: SlotId,
    carrier: Option<u32>,
    from: ItemSlot,
    to: ItemSlot,
}

impl SlotSwap {
    fn moved(self, slot: ItemSlot) -> ItemSlot {
        match slot {
            slot if slot == self.from => self.to,
            slot if slot == self.to => self.from,
            slot => slot,
        }
    }
}

/// The converter's context as seen after the swaps the active tick has already made.
struct SwappedContext<'c, 'a> {
    context: &'c OrderContext<'a>,
    swaps: &'c [SlotSwap],
    hero: Option<u32>,
}

impl<'a> std::ops::Deref for SwappedContext<'_, 'a> {
    type Target = OrderContext<'a>;

    fn deref(&self) -> &Self::Target {
        self.context
    }
}

impl SwappedContext<'_, '_> {
    fn item_slot(
        &self,
        seat: SlotId,
        carrier: Option<u32>,
        item: u32,
    ) -> Option<(ItemSlot, ItemId)> {
        let (slot, id) = (self.context.item_slot_of_entity)(seat, carrier, item)?;
        Some((self.after_swaps(seat, carrier, slot), id))
    }

    /// Where the item that the previous tick's snapshot found in `slot` lies now.
    fn after_swaps(&self, seat: SlotId, carrier: Option<u32>, slot: ItemSlot) -> ItemSlot {
        let carrier = carrier.or(self.hero);
        self.swaps
            .iter()
            .filter(|swap| swap.seat == seat && swap.carrier == carrier)
            .fold(slot, |slot, swap| swap.moved(slot))
    }
}

/// Stateful order decoder handling two-step vector targeting (`VECTOR_TARGET_POSITION` followed by
/// `CAST_POSITION` / `CAST_TARGET`) and scan tracking for `WorldView::scans`.
#[derive(Default)]
pub(crate) struct OrderDecoder {
    pending_vector: FxHashMap<(SlotId, Option<u32>), PendingVector>,
    tick_orders: Vec<PendingOrder>,
    open_purchases: Vec<OpenPurchase>,
    tick_scans: Vec<(SlotId, Vec2)>,
    tick_swaps: Vec<SlotSwap>,
    pending_sale_marks: FxHashMap<Handle, bool>,
    recent_casts: FxHashMap<EntityId, ProjectileCast>,
}

impl OrderDecoder {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Drains any `RADAR` (Scan) orders issued during the active tick for `WorldView::scans`.
    pub(crate) fn drain_scans(&mut self) -> Vec<(SlotId, Vec2)> {
        std::mem::take(&mut self.tick_scans)
    }

    pub(crate) fn recent_inflictor(
        &self,
        actor: EntityId,
        aim: ProjectileAim,
    ) -> Option<Inflictor> {
        self.recent_casts
            .get(&actor)
            .filter(|cast| cast.aim == aim)
            .map(|cast| cast.inflictor)
    }

    /// A live cast point supplies the hint even when the cast order was in an older packet.
    pub(crate) fn note_linear_cast(&mut self, actor: EntityId, ability: AbilityId) {
        if linear_projectile_ability(ability) {
            self.recent_casts.insert(
                actor,
                ProjectileCast {
                    inflictor: Inflictor::Ability(ability),
                    aim: ProjectileAim::Linear,
                    age: 0,
                },
            );
        }
    }

    /// Clears buffered orders, scans, recent casts, and vector staging (e.g. on pregame swap).
    pub(crate) fn clear(&mut self) {
        self.pending_vector.clear();
        self.tick_orders.clear();
        self.open_purchases.clear();
        self.tick_scans.clear();
        self.tick_swaps.clear();
        self.pending_sale_marks.clear();
        self.recent_casts.clear();
    }

    /// Retains only pause-legal seat management orders (shop, learning, item management) across
    /// paused ticks while dropping movement/combat spam so `MAX_ORDERS_TOLD` never fills.
    pub(crate) fn retain_pause_legal(&mut self) {
        // The next paused tick's snapshot already shows what these swaps did.
        self.tick_swaps.clear();
        self.recent_casts.clear();
        self.pending_vector.clear();
        self.tick_orders.retain(|o| {
            matches!(
                o.order.order,
                RecordedOrder::Unit {
                    order: Order::Buy { .. }
                        | Order::Sell { .. }
                        | Order::Learn { .. }
                        | Order::LearnTalent { .. }
                        | Order::LearnAttributeBonus
                        | Order::Swap { .. }
                        | Order::Disassemble { .. }
                        | Order::SetCombineLock { .. }
                        | Order::CraftNeutral { .. }
                        | Order::SwitchWard { .. },
                    ..
                }
            )
        });
    }

    /// Consumes all orders accumulated during the current tick, sorted deterministically by
    /// `SlotId` (preserving per-slot issue order) and capped at [`MAX_ORDERS_TOLD`].
    /// Also ages out stale unconsumed vector-target staging entries and purchase orders nothing
    /// came of.
    pub(crate) fn drain_tick(&mut self) -> TickOrders {
        self.tick_swaps.clear();
        self.pending_sale_marks.clear();
        self.pending_vector.retain(|_, stage| {
            stage.age = stage.age.saturating_add(1);
            stage.age <= MAX_PENDING_VECTOR_AGE
        });
        self.recent_casts.retain(|_, cast| {
            cast.age += 1;
            cast.age <= PROJECTILE_CAST_AGE
        });
        self.open_purchases.retain_mut(|open| {
            open.age += 1;
            open.age <= PURCHASE_AGE
        });
        TickOrders::sorted(std::mem::take(&mut self.tick_orders))
    }

    /// Whether the replay told an order for a purchase it now logs. The order explains one only.
    pub(crate) fn explain_purchase(&mut self, seat: SlotId, item: ItemId) -> bool {
        let open = self
            .open_purchases
            .iter()
            .position(|open| open.seat == seat && open.item == item);
        if let Some(place) = open {
            self.open_purchases.remove(place);
        }
        open.is_some()
    }

    fn take_matching_vector_for_actors(
        &mut self,
        slot: SlotId,
        actors: &[Option<u32>],
        ability_id: Option<i32>,
        seq: Option<i32>,
    ) -> Option<Vec2> {
        let matches_stage = |stage: &PendingVector| {
            let ab_ok = match (stage.ability_id, ability_id) {
                (Some(a), Some(b)) => a == b,
                _ => stage.age <= 2,
            };
            let seq_ok = match (stage.seq, seq) {
                (Some(s1), Some(s2)) => s1.wrapping_add(1) == s2,
                _ => stage.age <= 2,
            };
            ab_ok && seq_ok
        };
        for &actor in actors {
            let key = (slot, actor);
            if let Some(stage) = self.pending_vector.get(&key)
                && matches_stage(stage)
            {
                return self.pending_vector.remove(&key).map(|s| s.end);
            }
        }
        let fallback_key = (slot, None);
        if let Some(stage) = self.pending_vector.get(&fallback_key)
            && matches_stage(stage)
        {
            return self.pending_vector.remove(&fallback_key).map(|s| s.end);
        }
        None
    }

    /// Appends a synthesized seat order (e.g., `Order::LearnTalent` / `Order::LearnAttributeBonus`
    /// detected from exact entity level transitions). Attribute levels can rise by more than one
    /// in one observed packet, and each point needs its own order.
    pub(crate) fn push_synthetic(&mut self, slot: SlotId, order: Order) {
        if order != Order::LearnAttributeBonus
            && self.tick_orders.iter().any(|PendingOrder { order: told, .. }| {
                told.slot == slot
                    && matches!(&told.order, RecordedOrder::Unit { order: existing, .. } if existing == &order)
            })
        {
            return;
        }
        self.push_order(unit_order(slot, None, order, false), true);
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
            .and_then(|v| pointed_spot(v.x?, v.y?));
        let target_entity = msg
            .target_index
            .and_then(|t| u32::try_from(t).ok())
            .and_then(|idx| (ctx.entity_id_of_index)(idx));
        let target_entity_pos = msg
            .target_index
            .and_then(|t| u32::try_from(t).ok())
            .and_then(|idx| (ctx.entity_pos_of_index)(idx));

        // Handle vector-targeting prefix & cancellation before emitting concrete orders.
        // In Source 2 Dota 2, `VECTOR_TARGET_POSITION` (opcode 30) carries the drag ENDPOINT
        // (`end`), while the following `CAST_POSITION` (opcode 5) carries the cast START (`start`)
        // and `CAST_TARGET` (opcode 6) carries the anchor unit (`unit`) with `position == None`.
        if opcode == unit_orders::VECTOR_TARGET_POSITION {
            if let Some(end) = pos {
                let unit_key = units.first().copied();
                let key = (slot, unit_key);
                if self.pending_vector.len() < MAX_PENDING_VECTORS
                    || self.pending_vector.contains_key(&key)
                {
                    self.pending_vector.insert(
                        key,
                        PendingVector {
                            end,
                            ability_id: msg.ability_id,
                            seq: msg.sequence_number,
                            age: 0,
                        },
                    );
                }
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
                    if self.open_purchases.len() < MAX_ORDERS_TOLD {
                        self.open_purchases.push(OpenPurchase {
                            seat: slot,
                            item,
                            age: 0,
                        });
                    }
                    coverage.record_mapped("PURCHASE_ITEM");
                } else {
                    coverage.record_unmapped("PURCHASE_ITEM:unmapped_item");
                }
                return;
            }
            unit_orders::EJECT_ITEM_FROM_STASH => {
                let prior = SwappedContext {
                    context: ctx,
                    swaps: &self.tick_swaps,
                    hero: hero_src_idx,
                };
                let item_slot = msg
                    .ability_id
                    .and_then(|id| u32::try_from(id).ok())
                    .and_then(|item| prior.item_slot(slot, hero_src_idx, item))
                    .map(|(slot, _)| slot);
                let name = opcode_name(opcode);
                match item_slot {
                    Some(item_slot) => {
                        if let Some(stash_slot) =
                            dotaoss_proto::StashSlot::from_item_slot(item_slot)
                        {
                            self.push_seat(slot, SeatOrder::EjectFromStash { slot: stash_slot });
                            coverage.record_mapped(name);
                        } else {
                            coverage.record_ignored(name);
                        }
                    }
                    None => coverage
                        .record_unmapped_detail(name, unmapped_detail(opcode, msg, true, ctx)),
                }
                return;
            }
            unit_orders::BUYBACK => {
                self.push_seat(slot, SeatOrder::Buyback);
                coverage.record_mapped("BUYBACK");
                return;
            }
            unit_orders::GLYPH => {
                self.push_seat(slot, SeatOrder::Glyph);
                coverage.record_mapped("GLYPH");
                return;
            }
            unit_orders::RADAR => {
                if let Some(at) = pos {
                    self.push_seat(
                        slot,
                        SeatOrder::Scan {
                            at: MapPos::clamped(at),
                        },
                    );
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

        // Resolve any staged `VECTOR_TARGET_POSITION` once for the entire unit group so multi-unit
        // vector orders preserve `end` for every selected unit.
        let shared_pending_end = if matches!(
            opcode,
            unit_orders::CAST_POSITION | unit_orders::CAST_TARGET
        ) {
            self.take_matching_vector_for_actors(slot, &actors, msg.ability_id, msg.sequence_number)
        } else {
            None
        };

        let swaps = self.tick_swaps.clone();
        let ctx = &SwappedContext {
            context: ctx,
            swaps: &swaps,
            hero: hero_src_idx,
        };
        let first_actor = actors.first().copied().flatten();
        let mut emitted_any = false;
        let mut ignored_helper_ability = false;
        for actor_src in actors {
            if opcode != unit_orders::TRAIN_ABILITY
                && actor_src.is_some_and(|idx| (ctx.is_dead_non_primary_actor)(slot, idx))
            {
                ignored_helper_ability = true;
                continue;
            }
            let actor_ent_idx = actor_src.or(hero_src_idx);
            let dotaoss_unit = match actor_src {
                None => None,
                Some(_) if opcode == unit_orders::TRAIN_ABILITY => None,
                Some(idx) if Some(idx) == hero_src_idx => None,
                Some(idx) => match (ctx.entity_id_of_index)(idx) {
                    Some(eid) => Some(eid),
                    None => continue,
                },
            };

            let maybe_order = match opcode {
                unit_orders::MOVE_TO_POSITION => pos.map(|p| Order::Move {
                    target: NavTarget::Pos(p),
                }),
                unit_orders::MOVE_TO_TARGET => target_entity
                    .map(|id| Order::Move {
                        target: NavTarget::Unit(id),
                    })
                    // Shops and the neutral stash are entities without a unit in the match, so
                    // walking to one is walking to where it stands.
                    .or_else(|| {
                        pos.or(target_entity_pos).map(|p| Order::Move {
                            target: NavTarget::Pos(p),
                        })
                    }),
                unit_orders::ATTACK_MOVE => pos.map(|p| Order::Attack {
                    target: AttackTarget::Pos(p),
                }),
                unit_orders::PATROL => pos.map(|to| Order::Patrol { to }),
                unit_orders::ATTACK_TARGET => target_entity
                    .map(|id| Order::Attack {
                        target: AttackTarget::Unit(id),
                    })
                    .or_else(|| {
                        pos.map(|p| Order::Attack {
                            target: AttackTarget::Pos(p),
                        })
                    }),
                unit_orders::HOLD_POSITION => Some(Order::Attack {
                    target: AttackTarget::None,
                }),
                unit_orders::STOP => Some(Order::Move {
                    target: NavTarget::None,
                }),
                unit_orders::MOVE_TO_DIRECTION | unit_orders::MOVE_RELATIVE => {
                    pos.map(|toward| Order::MoveDirection { toward })
                }
                unit_orders::CAST_POSITION => {
                    let target = match (pos, shared_pending_end) {
                        (Some(start), Some(end)) => Target::Vector { start, end },
                        (Some(p), None) => Target::Pos(p),
                        _ => Target::None,
                    };
                    resolve_cast_or_use(msg.ability_id, slot, actor_src, target, pos, false, ctx)
                }
                unit_orders::CAST_TARGET => {
                    if msg
                        .ability_id
                        .and_then(|a| u32::try_from(a).ok())
                        .and_then(ctx.ability_key_of_entity)
                        == Some(TRANSFER_TO_OTHER_PLAYER)
                    {
                        let button = msg
                            .ability_id
                            .and_then(|a| u32::try_from(a).ok())
                            .and_then(|idx| (ctx.ability_slot_of_entity)(slot, actor_src, idx));
                        ignored_helper_ability = button.is_none();
                        button.map(|(slot, _)| Order::Cast {
                            slot,
                            target: target_entity.map_or(Target::None, Target::Unit),
                        })
                    } else {
                        let target_unit_pos = target_entity_pos.or(pos);
                        let target = match (target_entity, shared_pending_end, pos) {
                            (Some(unit), Some(end), _) => Target::VectorUnit { unit, end },
                            (Some(unit), None, _) => Target::Unit(unit),
                            (None, Some(end), Some(start)) => Target::Vector { start, end },
                            (None, None, Some(p)) => Target::Pos(p),
                            _ => Target::None,
                        };
                        resolve_cast_or_use(
                            msg.ability_id,
                            slot,
                            actor_src,
                            target,
                            target_unit_pos,
                            false,
                            ctx,
                        )
                    }
                }
                unit_orders::CAST_TARGET_TREE => {
                    let tree_pos = msg
                        .target_index
                        .and_then(|t| usize::try_from(t).ok())
                        .and_then(|t| {
                            ctx.map.tree_position(t).or_else(|| {
                                let ent_idx = t.checked_sub(ctx.map.tree_count())?;
                                u32::try_from(ent_idx)
                                    .ok()
                                    .and_then(|idx| (ctx.planted_tree_pos)(idx))
                            })
                        })
                        .or(pos);
                    let target = tree_pos.map_or(Target::None, Target::Pos);
                    resolve_cast_or_use(
                        msg.ability_id,
                        slot,
                        actor_src,
                        target,
                        tree_pos,
                        false,
                        ctx,
                    )
                }
                unit_orders::CAST_NO_TARGET | unit_orders::CAST_RUNE => {
                    if let Some(idx) = msg.ability_id.and_then(|a| u32::try_from(a).ok())
                        && let Some(key) = (ctx.ability_key_of_entity)(idx)
                    {
                        match key {
                            "courier_go_to_secretshop" | "courier_autodeliver"
                                if (ctx.ability_slot_of_entity)(slot, actor_src, idx).is_some() =>
                            {
                                resolve_cast_or_use(
                                    msg.ability_id,
                                    slot,
                                    actor_src,
                                    Target::None,
                                    None,
                                    false,
                                    ctx,
                                )
                            }
                            "courier_go_to_secretshop" => Some(Order::Move {
                                target: NavTarget::Pos((ctx.secret_shop_pos)(slot, false)),
                            }),
                            "courier_go_to_enemy_secretshop" => Some(Order::Move {
                                target: NavTarget::Pos((ctx.secret_shop_pos)(slot, true)),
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
                                None,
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
                            None,
                            false,
                            ctx,
                        )
                    }
                }
                unit_orders::CAST_TOGGLE => resolve_cast_or_use(
                    msg.ability_id,
                    slot,
                    actor_src,
                    Target::None,
                    None,
                    true,
                    ctx,
                ),
                unit_orders::CAST_TOGGLE_AUTO | unit_orders::CAST_TOGGLE_ALT => {
                    let ab_ent = msg.ability_id.and_then(|a| u32::try_from(a).ok());
                    ab_ent.and_then(|idx| {
                        if let Some((ab_slot, _)) =
                            (ctx.ability_slot_of_entity)(slot, actor_src, idx)
                        {
                            // Only emit `Order::ToggleAuto` when `dotaoss_core` defines the ability
                            // as autocastable / alt-castable; ignore non-autocast right-clicks
                            // and unmodeled 7.42a facet alt-casts cleanly.
                            let supported = (ctx.ability_key_of_entity)(idx)
                                .and_then(|k| catalogue().ability_by_key(k))
                                .and_then(dotaoss_core::ability_def)
                                .is_some_and(|def| {
                                    dotaoss_core::ability_alt_cast(def, None) != Some(false)
                                        || matches!(
                                            def.id,
                                            AbilityId::ENSNARE | AbilityId::SHADOW_POISON
                                        )
                                });
                            if supported {
                                Some(Order::ToggleAuto { slot: ab_slot })
                            } else {
                                ignored_helper_ability = true;
                                None
                            }
                        } else if let Some((item_slot, item_id)) =
                            ctx.item_slot(slot, actor_src, idx)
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
                                    | "courier_go_to_secretshop"
                                    | "courier_go_to_enemy_secretshop"
                                    | TRANSFER_TO_OTHER_PLAYER
                                    | "plus_high_five"
                                    | "plus_guild_banner"
                            ) || crate::kit::is_internal_or_cosmetic_ability(k)
                                || catalogue()
                                    .ability_by_key(k)
                                    .and_then(dotaoss_core::ability_def)
                                    .is_some_and(|def| {
                                        !def.alt_cast
                                            && !matches!(
                                                def.id,
                                                AbilityId::ENSNARE | AbilityId::SHADOW_POISON
                                            )
                                    })
                        }) {
                            ignored_helper_ability = true;
                            None
                        } else {
                            None
                        }
                    })
                }
                unit_orders::TRAIN_ABILITY => {
                    let ability = msg.ability_id.and_then(|id| u32::try_from(id).ok());
                    if ability
                        .and_then(ctx.ability_key_of_entity)
                        .is_some_and(|key| key.starts_with("special_bonus_"))
                    {
                        // A raw click is only a request. The talent and attribute deltas
                        // identify the requests that were accepted by the game.
                        ignored_helper_ability = true;
                        None
                    } else {
                        // `Order::Learn` always applies to this seat's own primary hero
                        // (`unit: None`). When `actor_src` is a different entity (e.g. an allied
                        // hero viewed/shared-controlled or a dead clone), look up `ability` only
                        // against this seat's own primary hero entity map (`actor = None`), never
                        // another unit's slots. A click on a clone names the clone's copy, which is
                        // on no map of the hero's, but is an ability the hero has.
                        let trained = ability
                            .and_then(ctx.ability_key_of_entity)
                            .and_then(|key| catalogue().ability_by_key(key));
                        let is_the_heros = hero_info
                            .and_then(|(_, hero)| dotaoss_core::hero_def(hero))
                            .zip(trained)
                            .is_some_and(|(def, id)| def.abilities.contains(&id));
                        let own_actor =
                            if actor_src.is_some() && actor_src != hero_src_idx && !is_the_heros {
                                None
                            } else {
                                hero_src_idx
                            };
                        if let Some(slot) = ability
                            .and_then(|id| (ctx.ability_slot_of_entity)(slot, own_actor, id))
                            .map(|(slot, _)| slot)
                        {
                            Some(Order::Learn { slot })
                        } else if actor_src.is_some() && actor_src != hero_src_idx {
                            ignored_helper_ability = true;
                            None
                        } else {
                            None
                        }
                    }
                }
                unit_orders::DROP_ITEM | unit_orders::DROP_ITEM_AT_FOUNTAIN => {
                    let item_slot = msg
                        .ability_id
                        .and_then(|a| u32::try_from(a).ok())
                        .and_then(|idx| ctx.item_slot(slot, actor_src, idx))
                        .map(|(s, _)| s);
                    item_slot.map(|s| Order::Put {
                        slot: s,
                        target: pos.map_or(PutTarget::None, PutTarget::Pos),
                    })
                }
                unit_orders::GIVE_ITEM => {
                    let item_slot = msg
                        .ability_id
                        .and_then(|a| u32::try_from(a).ok())
                        .and_then(|idx| ctx.item_slot(slot, actor_src, idx))
                        .map(|(s, _)| s);
                    item_slot.map(|s| Order::Put {
                        slot: s,
                        target: target_entity
                            .map(PutTarget::Unit)
                            .or_else(|| pos.map(PutTarget::Pos))
                            .unwrap_or(PutTarget::None),
                    })
                }
                unit_orders::PICKUP_ITEM | unit_orders::PICKUP_RUNE => {
                    target_entity.map(|id| Order::Take {
                        target: TakeTarget(id),
                    })
                }
                unit_orders::SELL_ITEM => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| ctx.item_slot(slot, actor_src, idx))
                    .map(|(s, _)| Order::Sell { slot: s }),
                unit_orders::SET_ITEM_MARK_FOR_SELL => {
                    ignored_helper_ability = true;
                    actor_ent_idx.and_then(|actor| self.sale_mark_order(msg, ctx, slot, actor))
                }
                unit_orders::DISASSEMBLE_ITEM => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| ctx.item_slot(slot, actor_src, idx))
                    .map(|(s, _)| Order::Disassemble { slot: s }),
                unit_orders::MOVE_ITEM => {
                    let from = msg
                        .ability_id
                        .and_then(|a| u32::try_from(a).ok())
                        .and_then(|idx| ctx.item_slot(slot, actor_src, idx))
                        .map(|(s, _)| s);
                    // In proto3, target_index == 0 (first inventory slot) is omitted as `None`.
                    let to = u8::try_from(msg.target_index.unwrap_or(0))
                        .ok()
                        .filter(|&s| dotaoss_core::valid_item_slot(usize::from(s)))
                        .and_then(ItemSlot::new);
                    match from.zip(to) {
                        Some((from, to))
                            if from == to || from.index() >= 15 || to.index() >= 15 =>
                        {
                            // Ignore self-swaps and TP/neutral-slot swaps (`>= 15`), which
                            // `Order::Swap` does not permit.
                            ignored_helper_ability = true;
                            None
                        }
                        Some((from, to)) => Some(Order::Swap { from, to }),
                        None => None,
                    }
                }
                unit_orders::SET_ITEM_COMBINE_LOCK => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| ctx.item_slot(slot, actor_src, idx))
                    .map(|(s, _)| Order::SetCombineLock {
                        slot: s,
                        // Proto3 omits `target_index == 0` (unlock) as `None`.
                        locked: msg.target_index.unwrap_or(0) != 0,
                    }),
                unit_orders::CONSUME_ITEM => msg
                    .ability_id
                    .and_then(|a| u32::try_from(a).ok())
                    .and_then(|idx| ctx.item_slot(slot, actor_src, idx))
                    .map(|(s, item_id)| {
                        if item_id == ItemId::ELDWURMS_EDDA {
                            let target_slot = msg
                                .target_index
                                .and_then(|t| u32::try_from(t).ok())
                                .and_then(|t| {
                                    (ctx.ability_slot_of_entity)(slot, actor_src, t)
                                        .map(|(ab_s, _)| ab_s)
                                        .or_else(|| AbilitySlot::new(u8::try_from(t).ok()?))
                                })
                                .unwrap_or(AbilitySlot::of::<0>());
                            Order::ConsumeEdda { slot: target_slot }
                        } else {
                            Order::Use {
                                slot: s,
                                target: Target::None,
                            }
                        }
                    }),
                unit_orders::INTERACT => target_entity
                    .map(|id| Order::Move {
                        target: NavTarget::Unit(id),
                    })
                    .or_else(|| {
                        pos.map(|p| Order::Move {
                            target: NavTarget::Pos(p),
                        })
                    }),
                _ => None,
            };

            if maybe_order.is_none()
                && matches!(
                    opcode,
                    unit_orders::CAST_NO_TARGET
                        | unit_orders::CAST_POSITION
                        | unit_orders::CAST_TARGET
                )
                && let Some(ab_idx) = msg.ability_id.and_then(|a| u32::try_from(a).ok())
                && (ctx.is_non_networked_cosmetic_ability)(slot, ab_idx)
            {
                ignored_helper_ability = true;
            }

            if let Some(order) = maybe_order {
                if matches!(
                    order,
                    Order::Move { .. }
                        | Order::Attack { .. }
                        | Order::Patrol { .. }
                        | Order::MoveDirection { .. }
                ) && actor_src.is_some_and(|actor| (ctx.is_opposing_actor)(slot, actor))
                {
                    ignored_helper_ability = true;
                    continue;
                }
                if !queue
                    && matches!(
                        opcode,
                        unit_orders::CAST_POSITION
                            | unit_orders::CAST_TARGET
                            | unit_orders::CAST_NO_TARGET
                            | unit_orders::CAST_TARGET_TREE
                    )
                    && let Some(actor) = actor_ent_idx.and_then(ctx.entity_id_of_index)
                    && let Some(ent_idx) = msg.ability_id.and_then(|a| u32::try_from(a).ok())
                {
                    if let Order::Use {
                        target: Target::Unit(target),
                        ..
                    } = order
                        && let Some((_, item)) = ctx.item_slot(slot, actor_src, ent_idx)
                        && dotaoss_core::item_casts_tracking_projectile(item)
                    {
                        self.recent_casts.insert(
                            actor,
                            ProjectileCast {
                                inflictor: Inflictor::Item(item),
                                aim: ProjectileAim::Tracking(target),
                                age: 0,
                            },
                        );
                    } else if matches!(order, Order::Cast { .. })
                        && let Some(ability) = (ctx.ability_key_of_entity)(ent_idx)
                            .and_then(|k| catalogue().ability_by_key(k))
                    {
                        let aim = if linear_projectile_ability(ability) {
                            Some(ProjectileAim::Linear)
                        } else if let Order::Cast {
                            target: Target::Unit(target),
                            ..
                        } = order
                            && tracking_projectile_ability(ability)
                        {
                            Some(ProjectileAim::Tracking(target))
                        } else {
                            None
                        };
                        if let Some(aim) = aim {
                            self.recent_casts.insert(
                                actor,
                                ProjectileCast {
                                    inflictor: Inflictor::Ability(ability),
                                    aim,
                                    age: 0,
                                },
                            );
                        }
                    }
                }
                let is_learn = matches!(
                    order,
                    Order::Learn { .. } | Order::LearnTalent { .. } | Order::LearnAttributeBonus
                );
                // Learning always applies to the seat's primary hero (`unit: None`) even when
                // issued while a Meepo clone or multi-unit group is selected.
                let order_unit = if is_learn { None } else { dotaoss_unit };
                let swap_pair = match order {
                    Order::Swap { from, to } => Some((from, to)),
                    _ => None,
                };
                self.push(
                    slot,
                    order_unit,
                    order,
                    queue && opcode != unit_orders::SET_ITEM_MARK_FOR_SELL,
                );
                emitted_any = true;
                if let Some((from, to)) = swap_pair
                    && self.tick_swaps.len() < MAX_ORDERS_TOLD
                {
                    self.tick_swaps.push(SlotSwap {
                        seat: slot,
                        carrier: actor_ent_idx,
                        from,
                        to,
                    });
                }
                if is_learn || opcode == unit_orders::SET_ITEM_COMBINE_LOCK {
                    break;
                }
            }
        }

        if emitted_any {
            coverage.record_mapped(opcode_name(opcode));
        } else if ignored_helper_ability {
            coverage.record_ignored(opcode_name(opcode));
        } else {
            coverage.record_unmapped_detail(
                opcode_name(opcode),
                unmapped_detail(
                    opcode,
                    msg,
                    first_actor.is_none_or(|actor| Some(actor) == hero_src_idx),
                    ctx,
                ),
            );
        }
    }

    fn sale_mark_order(
        &mut self,
        message: &SpectatorUnitOrders<'_>,
        context: &SwappedContext<'_, '_>,
        seat: SlotId,
        actor: u32,
    ) -> Option<Order> {
        let requested = match message.target_index.unwrap_or_default() {
            0 => false,
            1 => true,
            _ => return None,
        };
        let index = u32::try_from(message.ability_id?).ok()?;
        let (item, slot, previous) = (context.sale_mark)(seat, actor, index)?;
        let mark = self.pending_sale_marks.entry(item).or_insert(previous);
        if *mark == requested {
            return None;
        }
        *mark = requested;
        Some(Order::Sell {
            slot: context.after_swaps(seat, Some(actor), slot),
        })
    }

    fn push(&mut self, slot: SlotId, unit: Option<EntityId>, order: Order, queue: bool) {
        self.push_order(unit_order(slot, unit, order, queue), false);
    }

    fn push_seat(&mut self, slot: SlotId, order: SeatOrder) {
        let order = RecordedOrder::Seat(order);
        self.push_order(SlotOrder { slot, order }, false);
    }

    fn push_order(&mut self, order: SlotOrder, inferred: bool) {
        if self.tick_orders.len() < MAX_ORDERS_TOLD {
            self.tick_orders.push(PendingOrder { order, inferred });
        }
    }
}

fn linear_projectile_ability(ability: AbilityId) -> bool {
    dotaoss_core::ability_def(ability).is_some_and(|def| {
        !def.passive
            && matches!(
                def.key,
                "death_prophet_carrion_swarm"
                    | "dragon_knight_breathe_fire"
                    | "grimstroke_dark_artistry"
                    | "hoodwink_sharpshooter"
                    | "hoodwink_sharpshooter_release"
                    | "invoker_deafening_blast"
                    | "jakiro_dual_breath"
                    | "lina_dragon_slave"
                    | "magnataur_shockwave"
                    | "mars_spear"
                    | "mirana_arrow"
                    | "puck_illusory_orb"
                    | "pudge_meat_hook"
                    | "queenofpain_sonic_wave"
                    | "shredder_chakram"
                    | "shredder_timber_chain"
                    | "vengefulspirit_wave_of_terror"
                    | "venomancer_venomous_gale"
                    | "windrunner_powershot"
            )
    })
}

fn tracking_projectile_ability(ability: AbilityId) -> bool {
    dotaoss_core::ability_def(ability).is_some_and(|def| {
        !def.passive
            && matches!(
                def.key,
                "gyrocopter_homing_missile"
                    | "lich_chain_frost"
                    | "medusa_mystic_snake"
                    | "phantom_assassin_stifling_dagger"
                    | "queenofpain_shadow_strike"
                    | "sven_storm_bolt"
                    | "tidehunter_gush"
                    | "vengefulspirit_magic_missile"
                    | "viper_viper_strike"
                    | "windrunner_shackleshot"
                    | "winter_wyvern_splinter_blast"
                    | "witch_doctor_paralyzing_cask"
            )
    })
}

fn resolve_cast_or_use(
    ability_ent: Option<i32>,
    slot: SlotId,
    actor_src: Option<u32>,
    target: Target,
    target_pos: Option<Vec2>,
    is_toggle: bool,
    ctx: &SwappedContext<'_, '_>,
) -> Option<Order> {
    let idx = u32::try_from(ability_ent?).ok()?;
    if let Some((item_slot, item_id)) = ctx.item_slot(slot, actor_src, idx) {
        if item_id == ItemId::WARD_DISPENSER && (is_toggle || matches!(target, Target::None)) {
            return Some(Order::SwitchWard { slot: item_slot });
        }
        let projected = if let Target::Unit(tid) = target
            && let Some(def) = dotaoss_core::item_def(item_id)
            && def.aim == Some(Aim::Point)
            && !def.ally_target
            && !def.behavior.has(dotaoss_core::Behavior::UNIT_TARGET)
        {
            let actor_eid = actor_src
                .or_else(|| (ctx.hero_of_slot)(slot).map(|(h, _)| h))
                .and_then(ctx.entity_id_of_index);
            // Point-aimed items (Observer/Sentry Wards clicked on self, Iron Branch clicked on
            // a unit) resolve to the target unit's world position in Dota 2, whereas ally-sharing
            // (`def.ally.is_some()` on another unit) keeps `Target::Unit`.
            if def.ally.is_none() || actor_eid == Some(tid) {
                target_pos.map_or(target, Target::Pos)
            } else {
                target
            }
        } else {
            target
        };
        return Some(Order::Use {
            slot: item_slot,
            target: projected,
        });
    }
    let (ab_slot, force_no_target) = (ctx.ability_slot_of_entity)(slot, actor_src, idx)?;
    let projected = if force_no_target {
        Target::None
    } else if let Some(def) = (ctx.ability_key_of_entity)(idx)
        .and_then(|k| catalogue().ability_by_key(k))
        .and_then(dotaoss_core::ability_def)
    {
        if dotaoss_core::ability_aimed_right(def, &target) {
            target
        } else {
            match target {
                // In Dota 2 a player may click directly on a unit (`CAST_TARGET`) with a
                // point-only spell; the engine resolves the target unit's world position.
                Target::Unit(_) if def.aim == Aim::Point && !def.point_or_unit => {
                    target_pos.map_or(target, Target::Pos)
                }
                // Vector variants of point-only base abilities project to the cast origin.
                Target::Vector { start, .. }
                    if dotaoss_core::ability_aimed_right(def, &Target::Pos(start)) =>
                {
                    Target::Pos(start)
                }
                // Vector variants of unit-only base abilities project to their anchor unit.
                Target::VectorUnit { unit, .. }
                    if dotaoss_core::ability_aimed_right(def, &Target::Unit(unit)) =>
                {
                    Target::Unit(unit)
                }
                // Techies Reactive Tazer is self-cast (`CAST_NO_TARGET`) without Aghanim's Shard
                // in Dota 7.42a, while `dotaoss_core` models it uniformly as `Aim::Unit` (self-cast
                // represented as `Target::Unit(caster)`).
                Target::None if def.id == AbilityId::REACTIVE_TAZER => actor_src
                    .or_else(|| (ctx.hero_of_slot)(slot).map(|(h, _)| h))
                    .and_then(ctx.entity_id_of_index)
                    .map_or(target, Target::Unit),
                _ => target,
            }
        }
    } else {
        target
    };
    Some(Order::Cast {
        slot: ab_slot,
        target: projected,
    })
}

/// Which entity and which kind of unit made an order the importer could not express, so that the
/// next fix can address a whole class.
fn unmapped_detail(
    opcode: i32,
    msg: &SpectatorUnitOrders<'_>,
    from_hero: bool,
    ctx: &OrderContext<'_>,
) -> String {
    let key = msg
        .ability_id
        .and_then(|id| u32::try_from(id).ok())
        .and_then(ctx.ability_key_of_entity)
        .unwrap_or("entity_unknown");
    let issuer = if from_hero { "hero" } else { "other_unit" };
    let name = opcode_name(opcode);
    if opcode == unit_orders::MOVE_ITEM {
        let to = msg.target_index.unwrap_or(0);
        format!("{name}:{key}:{issuer}:to_{to}")
    } else {
        format!("{name}:{key}:{issuer}")
    }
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
    use crate::fields::source2_to_vec2;
    use dotadem::message::dota::SpectatorUnitOrders;
    use dotaoss_proto::TalentSlot;

    fn unresolved_cast_context<'a>() -> OrderContext<'a> {
        OrderContext {
            slot_of_controller: &|_| Some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((42, HeroId::MIRANA)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|idx| (idx == 900).then_some("courier_burst"),
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        }
    }

    #[test]
    fn an_unmapped_order_names_its_entity_key_and_whether_the_hero_issued_it() {
        let context = unresolved_cast_context();
        let mut decoder = OrderDecoder::new();
        let mut coverage = OrderCoverage::default();
        let mut cast = |units: &[u8], ability: i32, opcode| {
            let mut order = SpectatorUnitOrders::decode(units).expect("order");
            order.entindex = Some(2);
            order.order_type = Some(opcode);
            order.ability_id = Some(ability);
            decoder.on_message(&order, &context, &mut coverage);
        };
        cast(&[], 900, unit_orders::CAST_NO_TARGET);
        cast(&[0x18, 77], 900, unit_orders::CAST_NO_TARGET);
        cast(&[0x18, 42], 901, unit_orders::CAST_NO_TARGET);
        cast(&[], 901, unit_orders::MOVE_ITEM);
        let mut without_controller = SpectatorUnitOrders::decode(&[]).expect("order");
        without_controller.order_type = Some(unit_orders::CAST_NO_TARGET);
        decoder.on_message(&without_controller, &context, &mut coverage);
        assert_eq!(coverage.unmapped_total, 5);
        assert_eq!(
            coverage.unmapped_detail,
            std::collections::BTreeMap::from([
                ("CAST_NO_TARGET:courier_burst:hero".to_owned(), 1),
                ("CAST_NO_TARGET:courier_burst:other_unit".to_owned(), 1),
                ("CAST_NO_TARGET:entity_unknown:hero".to_owned(), 1),
                ("MOVE_ITEM:entity_unknown:hero:to_0".to_owned(), 1),
                ("missing_controller".to_owned(), 1),
            ])
        );
        assert_eq!(
            coverage.unmapped_detail.values().sum::<u64>(),
            coverage.unmapped_total,
            "the detail splits the same orders the reasons count"
        );
        assert!(decoder.drain_tick().told.is_empty());
    }

    #[test]
    fn using_bottle_does_not_supply_a_projectile_inflictor() {
        let context = OrderContext {
            slot_of_controller: &|_| Some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((42, HeroId::MIRANA)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|_| None,
            item_slot_of_entity: &|_, _, _| Some((ItemSlot::of::<0>(), ItemId::BOTTLE)),
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        let mut order = SpectatorUnitOrders::decode(&[]).expect("default order");
        order.entindex = Some(2);
        order.order_type = Some(unit_orders::CAST_NO_TARGET);
        order.ability_id = Some(248);
        let mut decoder = OrderDecoder::new();
        decoder.on_message(&order, &context, &mut OrderCoverage::default());
        let actor = EntityId::new(42, 1);
        assert_eq!(decoder.recent_inflictor(actor, ProjectileAim::Linear), None);
        assert!(matches!(
            decoder.drain_tick().told[0].order,
            RecordedOrder::Unit {
                order: Order::Use { .. },
                ..
            }
        ));
    }

    #[test]
    fn a_purchase_order_explains_one_purchase_and_only_for_a_while() {
        let mut decoder = OrderDecoder::new();
        let seat = SlotId::of::<0>();
        let item = catalogue().item_by_key("item_tango").expect("Tango");
        let mut order = SpectatorUnitOrders::decode(&[]).expect("empty order");
        order.entindex = Some(1);
        order.order_type = Some(unit_orders::PURCHASE_ITEM);
        order.ability_id = Some(44);
        let buy = |decoder: &mut OrderDecoder| {
            let mut coverage = OrderCoverage::default();
            decoder.on_message(&order, &unresolved_cast_context(), &mut coverage);
        };
        buy(&mut decoder);
        assert!(decoder.drain_tick().inferred.is_empty());
        assert!(!decoder.explain_purchase(SlotId::of::<1>(), item));
        assert!(decoder.explain_purchase(seat, item));
        assert!(
            !decoder.explain_purchase(seat, item),
            "one order, one purchase"
        );
        buy(&mut decoder);
        for _ in 0..=PURCHASE_AGE {
            decoder.drain_tick();
        }
        assert!(
            !decoder.explain_purchase(seat, item),
            "the order came to nothing"
        );
    }

    #[test]
    fn an_inferred_order_joins_its_seat_and_moves_the_later_places() {
        let mut decoder = OrderDecoder::new();
        let [first, second] = [SlotId::of::<0>(), SlotId::of::<1>()];
        let slot = AbilitySlot::of::<0>();
        decoder.push_synthetic(second, Order::LearnAttributeBonus);
        decoder.push(first, None, Order::Learn { slot }, false);
        let mut orders = decoder.drain_tick();
        assert_eq!(orders.inferred, [1]);
        let item = ItemId::TANGO;
        orders.infer(first, Order::Buy { item });
        let told: Vec<_> = orders
            .told
            .iter()
            .map(|told| match &told.order {
                RecordedOrder::Unit { order, .. } => (told.slot, *order),
                other => panic!("unexpected order {other:?}"),
            })
            .collect();
        assert_eq!(
            told,
            [
                (first, Order::Learn { slot }),
                (first, Order::Buy { item }),
                (second, Order::LearnAttributeBonus),
            ]
        );
        assert_eq!(orders.inferred, [1, 2]);
    }

    #[test]
    fn sale_mark_toggles_only_the_selected_bag_away_from_shops() {
        let mut decoder = OrderDecoder::new();
        let mut coverage = OrderCoverage::default();
        let actor = EntityId::new(42, 1);
        let item_slot = ItemSlot::of::<2>();
        let at_shop = std::cell::Cell::new(false);
        let context = OrderContext {
            slot_of_controller: &|controller| (controller == 2).then_some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((100, HeroId::AXE)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|_| None,
            item_slot_of_entity: &|_, selected, item| {
                (selected == Some(42) && item == 248).then_some((item_slot, ItemId::IRON_BRANCH))
            },
            sale_mark: &|slot, carrier, item| {
                (slot == SlotId::of::<0>() && carrier == 42 && item == 248 && !at_shop.get())
                    .then(|| (Handle::new(248, 1), item_slot, false))
            },
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        let mut mark = SpectatorUnitOrders::decode(&[0x18, 42]).expect("selected carrier");
        mark.entindex = Some(2);
        mark.order_type = Some(unit_orders::SET_ITEM_MARK_FOR_SELL);
        mark.ability_id = Some(248);
        mark.target_index = Some(1);
        decoder.on_message(&mark, &context, &mut coverage);
        decoder.on_message(&mark, &context, &mut coverage);
        mark.target_index = None; // Proto default is an explicit unmark request.
        decoder.on_message(&mark, &context, &mut coverage);
        decoder.on_message(&mark, &context, &mut coverage);
        let toggle = SlotOrder {
            slot: SlotId::of::<0>(),
            order: RecordedOrder::Unit {
                unit: Some(actor),
                order: Order::Sell { slot: item_slot },
                queue: dotaoss_proto::QueueMode::Now,
            },
        };
        assert_eq!(decoder.drain_tick().told, [toggle.clone(), toggle]);

        at_shop.set(true);
        mark.target_index = Some(1);
        decoder.on_message(&mark, &context, &mut coverage);
        assert!(
            decoder.drain_tick().told.is_empty(),
            "Sell would immediately sell at the shop"
        );
        at_shop.set(false);
        mark.ability_id = Some(249);
        decoder.on_message(&mark, &context, &mut coverage);
        assert!(
            decoder.drain_tick().told.is_empty(),
            "unknown item must not toggle any slot"
        );
    }

    #[test]
    fn an_order_to_nowhere_is_not_told_as_one_to_a_corner_of_the_map() {
        let mut decoder = OrderDecoder::new();
        let mut coverage = OrderCoverage::default();
        let context = unresolved_cast_context();
        let mut attack_move = |x: f32, y: f32| {
            let position = encode_vector_pos(x, y);
            let mut message = SpectatorUnitOrders::decode(&position).expect("a click decodes");
            message.entindex = Some(1);
            message.order_type = Some(unit_orders::ATTACK_MOVE);
            decoder.on_message(&message, &context, &mut coverage);
            decoder.drain_tick().told
        };
        assert_eq!(attack_move(f32::MAX, f32::MAX), []);
        assert_eq!(attack_move(f32::NAN, 0.0), []);
        assert_eq!(attack_move(100.0, 200.0).len(), 1);
        // A click into the void beside the map still means its edge.
        assert_eq!(attack_move(9_400.0, 0.0).len(), 1);
    }

    #[test]
    fn patrol_opcode_preserves_the_destination() {
        let mut decoder = OrderDecoder::new();
        let mut coverage = OrderCoverage::default();
        let context = OrderContext {
            slot_of_controller: &|controller| (controller == 2).then_some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((100, HeroId::AXE)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|_| None,
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        let position = encode_vector_pos(100.0, 200.0);
        let mut message = SpectatorUnitOrders::decode(&position).expect("patrol position");
        message.entindex = Some(2);
        message.order_type = Some(unit_orders::PATROL);
        decoder.on_message(&message, &context, &mut coverage);
        let orders = decoder.drain_tick().told;
        assert_eq!(orders.len(), 1);
        assert_eq!(
            orders[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Patrol {
                    to: source2_to_vec2(100.0, 200.0)
                },
                queue: QueueMode::Now,
            }
        );
        assert_eq!(coverage.unmapped_total, 0);
    }

    #[test]
    fn move_to_a_shop_entity_walks_to_the_shop() {
        // A right-click on a shop or the neutral stash names an entity that is not a unit.
        let shop = 77;
        let mut decoder = OrderDecoder::new();
        let mut coverage = OrderCoverage::default();
        let context = OrderContext {
            slot_of_controller: &|controller| (controller == 2).then_some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((100, HeroId::AXE)),
            entity_id_of_index: &|idx| (idx != shop).then_some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|idx| (idx == shop).then(|| Vec2::from_ints(4000, 9000)),
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|_| None,
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        let mut message = SpectatorUnitOrders::decode(&[]).expect("empty order");
        message.entindex = Some(2);
        message.order_type = Some(unit_orders::MOVE_TO_TARGET);
        message.target_index = Some(shop as i32);
        decoder.on_message(&message, &context, &mut coverage);
        assert_eq!(
            coverage.unmapped_total, 0,
            "{:?}",
            coverage.unmapped_by_reason
        );
        let orders = decoder.drain_tick().told;
        assert_eq!(orders.len(), 1);
        assert_eq!(
            orders[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Move {
                    target: NavTarget::Pos(Vec2::from_ints(4000, 9000))
                },
                queue: QueueMode::Now,
            }
        );
    }

    #[test]
    fn move_item_proto3_default_target_zero_maps_to_slot_zero() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::AXE));
        let eid_of = |idx: u32| Some(EntityId::new(idx, 1));
        let ab_slot = |_: SlotId, _: Option<u32>, _: u32| None;
        let ab_key = |_: u32| None;
        let it_slot = |_: SlotId, _: Option<u32>, ent: u32| {
            (ent == 500).then_some((ItemSlot::of::<6>(), ItemId::BLINK_DAGGER))
        };
        let secret_fn = |_: SlotId, _: bool| secret;
        let planted_fn = |_: u32| None;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &secret_fn,
            planted_tree_pos: &planted_fn,
            map: DotaMapData::latest(),
        };

        let mut msg = SpectatorUnitOrders::decode(&[]).expect("empty proto");
        msg.entindex = Some(2);
        msg.order_type = Some(unit_orders::MOVE_ITEM);
        msg.ability_id = Some(500);
        // Proto3 omits target_index == 0 as `None` on the wire!
        msg.target_index = None;
        dec.on_message(&msg, &ctx, &mut cov);

        let out = dec.drain_tick().told;
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Swap {
                    from: ItemSlot::of::<6>(),
                    to: ItemSlot::of::<0>()
                },
                queue: QueueMode::Now,
            }
        );
        assert_eq!(cov.unmapped_total, 0);
    }

    /// One inventory order of a test packet: the item entity, then its target slot (omitted on the
    /// wire when it is slot 0) or a sale.
    #[derive(Clone, Copy)]
    enum Inventory {
        Move(i32, i32),
        Sell(i32),
        MarkForSale(i32),
    }

    /// The converter hands the decoder the slots of the previous tick's snapshot (entity 500 in
    /// slot 0, entity 501 in slot 8), while the game carries out the orders of one packet one
    /// after another. Returns the orders of every packet.
    fn orders_of_packets(packets: &[&[Inventory]]) -> (Vec<Vec<Order>>, OrderCoverage) {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let it_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            500 => Some((ItemSlot::of::<0>(), ItemId::BOTTLE)),
            501 => Some((ItemSlot::of::<8>(), ItemId::BLINK_DAGGER)),
            _ => None,
        };
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((100, HeroId::AXE)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|_| None,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, item| {
                (item == 500).then_some((Handle::new(500, 1), ItemSlot::of::<0>(), false))
            },
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        let mut drained = Vec::new();
        for packet in packets {
            for &order in *packet {
                let mut msg = SpectatorUnitOrders::decode(&[]).expect("empty proto");
                msg.entindex = Some(2);
                match order {
                    Inventory::Move(item, to) => {
                        msg.order_type = Some(unit_orders::MOVE_ITEM);
                        msg.ability_id = Some(item);
                        msg.target_index = (to != 0).then_some(to);
                    }
                    Inventory::Sell(item) => {
                        msg.order_type = Some(unit_orders::SELL_ITEM);
                        msg.ability_id = Some(item);
                    }
                    Inventory::MarkForSale(item) => {
                        msg.order_type = Some(unit_orders::SET_ITEM_MARK_FOR_SELL);
                        msg.ability_id = Some(item);
                        msg.target_index = Some(1);
                    }
                }
                dec.on_message(&msg, &ctx, &mut cov);
            }
            drained.push(
                dec.drain_tick()
                    .told
                    .into_iter()
                    .filter_map(|o| match o.order {
                        RecordedOrder::Unit { order, .. } => Some(order),
                        _ => None,
                    })
                    .collect(),
            );
        }
        (drained, cov)
    }

    #[test]
    fn an_item_moved_to_the_backpack_and_back_in_one_packet_is_two_swaps() {
        let (packets, cov) =
            orders_of_packets(&[&[Inventory::Move(500, 8), Inventory::Move(500, 0)]]);
        assert_eq!(
            packets[0],
            [
                Order::Swap {
                    from: ItemSlot::of::<0>(),
                    to: ItemSlot::of::<8>()
                },
                Order::Swap {
                    from: ItemSlot::of::<8>(),
                    to: ItemSlot::of::<0>()
                },
            ]
        );
        assert_eq!(cov.ignored_total, 0, "the second move is not a self swap");
    }

    #[test]
    fn an_item_displaced_by_an_earlier_swap_of_the_packet_is_found_where_it_went() {
        let (packets, _) = orders_of_packets(&[&[
            Inventory::Move(500, 8),
            Inventory::Move(501, 3),
            Inventory::Sell(501),
        ]]);
        assert_eq!(
            packets[0],
            [
                Order::Swap {
                    from: ItemSlot::of::<0>(),
                    to: ItemSlot::of::<8>()
                },
                Order::Swap {
                    from: ItemSlot::of::<0>(),
                    to: ItemSlot::of::<3>()
                },
                Order::Sell {
                    slot: ItemSlot::of::<3>()
                },
            ]
        );
    }

    #[test]
    fn a_sale_mark_after_a_swap_of_the_packet_names_the_slot_the_item_moved_to() {
        let (packets, _) =
            orders_of_packets(&[&[Inventory::Move(500, 8), Inventory::MarkForSale(500)]]);
        assert_eq!(
            packets[0],
            [
                Order::Swap {
                    from: ItemSlot::of::<0>(),
                    to: ItemSlot::of::<8>()
                },
                Order::Sell {
                    slot: ItemSlot::of::<8>()
                },
            ]
        );
    }

    #[test]
    fn slots_of_a_new_packet_come_from_its_own_snapshot_not_from_earlier_swaps() {
        let (packets, _) =
            orders_of_packets(&[&[Inventory::Move(500, 8)], &[Inventory::Move(500, 4)]]);
        assert_eq!(
            packets[1],
            [Order::Swap {
                from: ItemSlot::of::<0>(),
                to: ItemSlot::of::<4>()
            }]
        );
    }

    #[test]
    fn courier_deliver_and_secret_shop_and_synthetic_talent_orders_map_cleanly() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::AXE));
        let eid_of = |idx: u32| Some(EntityId::new(idx, 1));
        let ab_slot = |_: SlotId, actor: Option<u32>, ent: u32| {
            (actor == Some(200) && ent == 600).then_some((AbilitySlot::of::<2>(), true))
        };
        let ab_key = |ent: u32| match ent {
            601 => Some("courier_go_to_secretshop"),
            _ => None,
        };
        let it_slot = |_: SlotId, _: Option<u32>, ent: u32| {
            (ent == 700).then_some((ItemSlot::of::<1>(), ItemId::WARD_DISPENSER))
        };
        let secret_fn = |_: SlotId, _: bool| secret;
        let planted_fn = |_: u32| None;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &secret_fn,
            planted_tree_pos: &planted_fn,
            map: DotaMapData::latest(),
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
            SlotId::of::<0>(),
            Order::LearnTalent {
                talent: TalentSlot::of::<0>(),
            },
        );
        dec.push_synthetic(
            SlotId::of::<0>(),
            Order::LearnTalent {
                talent: TalentSlot::of::<0>(),
            },
        );

        let out = dec.drain_tick().told;
        assert_eq!(out.len(), 3);
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Move {
                    target: NavTarget::Pos(secret)
                },
                queue: QueueMode::Now,
            }
        );
        assert_eq!(
            out[1].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::SwitchWard {
                    slot: ItemSlot::of::<1>()
                },
                queue: QueueMode::Now,
            }
        );
        assert_eq!(
            out[2].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::LearnTalent {
                    talent: TalentSlot::of::<0>()
                },
                queue: QueueMode::Now,
            }
        );
    }

    fn encode_vector_pos(x: f32, y: f32) -> Vec<u8> {
        let mut inner = Vec::new();
        // field 1: float x (wire type 5 -> tag 0x0d)
        inner.push(0x0d);
        inner.extend_from_slice(&x.to_le_bytes());
        // field 2: float y (wire type 5 -> tag 0x15)
        inner.push(0x15);
        inner.extend_from_slice(&y.to_le_bytes());
        // SpectatorUnitOrders field 6: embedded message `position` (wire type 2 -> tag 0x32)
        let mut msg = vec![0x32, inner.len() as u8];
        msg.extend_from_slice(&inner);
        msg
    }

    #[test]
    fn vector_target_position_carries_endpoint_for_vector_and_vector_unit_and_expires() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::DARK_SEER));
        let eid_of = |idx: u32| Some(EntityId::new(idx, 1));
        let ab_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            600 => Some((AbilitySlot::of::<3>(), false)),
            601 => Some((AbilitySlot::of::<1>(), false)),
            _ => None,
        };
        let ab_key = |_: u32| None;
        let it_slot = |_: SlotId, _: Option<u32>, _: u32| None;
        let secret_fn = |_: SlotId, _: bool| secret;
        let planted_fn = |_: u32| None;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &secret_fn,
            planted_tree_pos: &planted_fn,
            map: DotaMapData::latest(),
        };

        // 1. VECTOR_TARGET_POSITION (end) followed by CAST_POSITION (start) -> Target::Vector { start, end }.
        let end_bytes = encode_vector_pos(500.0, 600.0);
        let mut msg_vec = SpectatorUnitOrders::decode(&end_bytes).expect("decode vec");
        msg_vec.entindex = Some(2);
        msg_vec.order_type = Some(unit_orders::VECTOR_TARGET_POSITION);
        msg_vec.ability_id = Some(600);
        msg_vec.sequence_number = Some(10);
        dec.on_message(&msg_vec, &ctx, &mut cov);
        // A vector drag may span several HLTV packets before the release.
        for _ in 0..5 {
            assert!(dec.drain_tick().told.is_empty());
        }

        let start_bytes = encode_vector_pos(100.0, 200.0);
        let mut msg_cast = SpectatorUnitOrders::decode(&start_bytes).expect("decode cast");
        msg_cast.entindex = Some(2);
        msg_cast.order_type = Some(unit_orders::CAST_POSITION);
        msg_cast.ability_id = Some(600);
        msg_cast.sequence_number = Some(11);
        dec.on_message(&msg_cast, &ctx, &mut cov);

        // 2. VECTOR_TARGET_POSITION (end) followed by CAST_TARGET (unit, pos=None) -> Target::VectorUnit { unit, end }.
        let mut msg_vec2 = SpectatorUnitOrders::decode(&end_bytes).expect("decode vec2");
        msg_vec2.entindex = Some(2);
        msg_vec2.order_type = Some(unit_orders::VECTOR_TARGET_POSITION);
        msg_vec2.ability_id = Some(601);
        msg_vec2.sequence_number = Some(20);
        dec.on_message(&msg_vec2, &ctx, &mut cov);

        let mut msg_tgt = SpectatorUnitOrders::decode(&[]).expect("decode tgt");
        msg_tgt.entindex = Some(2);
        msg_tgt.order_type = Some(unit_orders::CAST_TARGET);
        msg_tgt.ability_id = Some(601);
        msg_tgt.target_index = Some(777);
        msg_tgt.sequence_number = Some(21);
        dec.on_message(&msg_tgt, &ctx, &mut cov);

        let out = dec.drain_tick().told;
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Cast {
                    slot: AbilitySlot::of::<3>(),
                    target: Target::Vector {
                        start: source2_to_vec2(100.0, 200.0),
                        end: source2_to_vec2(500.0, 600.0),
                    },
                },
                queue: QueueMode::Now,
            }
        );
        assert_eq!(
            out[1].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Cast {
                    slot: AbilitySlot::of::<1>(),
                    target: Target::VectorUnit {
                        unit: EntityId::new(777, 1),
                        end: source2_to_vec2(500.0, 600.0),
                    },
                },
                queue: QueueMode::Now,
            }
        );

        // 3. Abandoned VECTOR_TARGET_POSITION expires after MAX_PENDING_VECTOR_AGE ticks.
        let mut stale = SpectatorUnitOrders::decode(&end_bytes).expect("decode stale");
        stale.entindex = Some(2);
        stale.order_type = Some(unit_orders::VECTOR_TARGET_POSITION);
        stale.ability_id = Some(600);
        dec.on_message(&stale, &ctx, &mut cov);
        for _ in 0..=MAX_PENDING_VECTOR_AGE {
            let _ = dec.drain_tick().told;
        }
        let mut later = SpectatorUnitOrders::decode(&start_bytes).expect("decode later");
        later.entindex = Some(2);
        later.order_type = Some(unit_orders::CAST_POSITION);
        later.ability_id = Some(600);
        dec.on_message(&later, &ctx, &mut cov);
        let out_later = dec.drain_tick().told;
        assert_eq!(
            out_later[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Cast {
                    slot: AbilitySlot::of::<3>(),
                    target: Target::Pos(source2_to_vec2(100.0, 200.0)),
                },
                queue: QueueMode::Now,
            }
        );
    }

    #[test]
    fn combine_unlock_planted_tree_self_swap_and_stash_eject_behave_accurately() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let planted_pos = Vec2::from_ints(9500, 9600);
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::AXE));
        let eid_of = |idx: u32| Some(EntityId::new(idx, 1));
        let ab_slot = |_: SlotId, _: Option<u32>, _: u32| None;
        let ab_key = |_: u32| None;
        let it_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            500 => Some((ItemSlot::of::<0>(), ItemId::TANGO)),
            501 => Some((ItemSlot::of::<10>(), ItemId::IRON_BRANCH)),
            _ => None,
        };
        let secret_fn = |_: SlotId, _: bool| secret;
        let planted_fn = |ent_idx: u32| (ent_idx == 2349).then_some(planted_pos);
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &secret_fn,
            planted_tree_pos: &planted_fn,
            map: DotaMapData::latest(),
        };

        // Proto3 omits target_index == 0 on unlock!
        let mut unlock = SpectatorUnitOrders::decode(&[]).expect("empty");
        unlock.entindex = Some(2);
        unlock.order_type = Some(unit_orders::SET_ITEM_COMBINE_LOCK);
        unlock.ability_id = Some(500);
        unlock.target_index = None;
        dec.on_message(&unlock, &ctx, &mut cov);

        let mut lock = SpectatorUnitOrders::decode(&[0x18, 100, 0x18, 101, 0x18, 102])
            .expect("hero and two box-selected summons");
        lock.entindex = Some(2);
        lock.order_type = Some(unit_orders::SET_ITEM_COMBINE_LOCK);
        lock.ability_id = Some(500);
        lock.target_index = Some(1);
        dec.on_message(&lock, &ctx, &mut cov);

        // CAST_TARGET_TREE on planted CDOTA_TempTree (WORLD_TREE_COUNT + 2349 = 4743).
        let mut eat_planted = SpectatorUnitOrders::decode(&[]).expect("empty");
        eat_planted.entindex = Some(2);
        eat_planted.order_type = Some(unit_orders::CAST_TARGET_TREE);
        eat_planted.ability_id = Some(500);
        eat_planted.target_index = Some((DotaMapData::latest().tree_count() + 2349) as i32);
        dec.on_message(&eat_planted, &ctx, &mut cov);

        // MOVE_ITEM with from == to (0 -> 0) is ignored rather than emitting illegal self-Swap.
        let mut self_swap = SpectatorUnitOrders::decode(&[]).expect("empty");
        self_swap.entindex = Some(2);
        self_swap.order_type = Some(unit_orders::MOVE_ITEM);
        self_swap.ability_id = Some(500);
        self_swap.target_index = None;
        dec.on_message(&self_swap, &ctx, &mut cov);

        // Ejection applies to the primary stash even with a queued multi-unit selection.
        let mut eject =
            SpectatorUnitOrders::decode(&[0x18, 101, 0x18, 100]).expect("selected group");
        eject.entindex = Some(2);
        eject.order_type = Some(unit_orders::EJECT_ITEM_FROM_STASH);
        eject.ability_id = Some(501);
        eject.queue = Some(true);
        dec.on_message(&eject, &ctx, &mut cov);

        let out = dec.drain_tick().told;
        assert_eq!(out.len(), 4);
        assert_eq!(
            out[3].order,
            RecordedOrder::Seat(SeatOrder::EjectFromStash {
                slot: dotaoss_proto::StashSlot::of::<10>(),
            })
        );
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::SetCombineLock {
                    slot: ItemSlot::of::<0>(),
                    locked: false
                },
                queue: QueueMode::Now,
            }
        );
        assert_eq!(
            out[1].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::SetCombineLock {
                    slot: ItemSlot::of::<0>(),
                    locked: true
                },
                queue: QueueMode::Now,
            },
            "combine locking belongs to the hero's bag"
        );
        assert_eq!(
            out[2].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Use {
                    slot: ItemSlot::of::<0>(),
                    target: Target::Pos(planted_pos)
                },
                queue: QueueMode::Now,
            }
        );
    }

    #[test]
    fn cast_targets_preserve_supported_vectors_and_fall_back_to_base_aim() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::EARTHSHAKER));
        let eid_of = |idx: u32| Some(EntityId::new(idx, 1));
        let ab_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            600 => Some((AbilitySlot::of::<0>(), false)), // earthshaker_fissure (Aim::Point only)
            601 => Some((AbilitySlot::of::<3>(), false)), // dark_seer_wall_of_replica (ground vector)
            602 => Some((AbilitySlot::of::<0>(), false)), // muerta_dead_shot (unit vector)
            603 => Some((AbilitySlot::of::<1>(), false)), // lion_voodoo (unit only)
            _ => None,
        };
        let ab_key = |ent: u32| match ent {
            600 => Some("earthshaker_fissure"),
            601 => Some("dark_seer_wall_of_replica"),
            602 => Some("muerta_dead_shot"),
            603 => Some("lion_voodoo"),
            _ => None,
        };
        let it_slot = |_: SlotId, _: Option<u32>, _: u32| None;
        let secret_fn = |_: SlotId, _: bool| secret;
        let planted_fn = |_: u32| None;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &secret_fn,
            planted_tree_pos: &planted_fn,
            map: DotaMapData::latest(),
        };

        // 1. CAST_TARGET on point-only ability (Fissure) with target position -> Target::Pos.
        let tgt_pos_bytes = encode_vector_pos(250.0, 350.0);
        let mut fiss = SpectatorUnitOrders::decode(&tgt_pos_bytes).expect("decode fiss");
        fiss.entindex = Some(2);
        fiss.order_type = Some(unit_orders::CAST_TARGET);
        fiss.ability_id = Some(600);
        fiss.target_index = Some(888);
        dec.on_message(&fiss, &ctx, &mut cov);

        let end_bytes = encode_vector_pos(500.0, 600.0);
        let start_bytes = encode_vector_pos(100.0, 200.0);
        let start = source2_to_vec2(100.0, 200.0);
        let end = source2_to_vec2(500.0, 600.0);
        let unit = EntityId::new(999, 1);
        let cases = [
            (601, 3, false, Target::Vector { start, end }),
            (602, 0, true, Target::VectorUnit { unit, end }),
            (600, 0, false, Target::Pos(start)),
            (603, 1, true, Target::Unit(unit)),
        ];
        for (index, (ability, _, unit_anchor, _)) in cases.into_iter().enumerate() {
            let sequence = 2 * index as i32 + 1;
            let mut vector = SpectatorUnitOrders::decode(&end_bytes).expect("vector end");
            vector.entindex = Some(2);
            vector.order_type = Some(unit_orders::VECTOR_TARGET_POSITION);
            vector.ability_id = Some(ability);
            vector.sequence_number = Some(sequence);
            dec.on_message(&vector, &ctx, &mut cov);

            let mut cast =
                SpectatorUnitOrders::decode(if unit_anchor { &[] } else { &start_bytes })
                    .expect("vector anchor");
            cast.entindex = Some(2);
            cast.ability_id = Some(ability);
            cast.sequence_number = Some(sequence + 1);
            if unit_anchor {
                cast.order_type = Some(unit_orders::CAST_TARGET);
                cast.target_index = Some(unit.index() as i32);
            } else {
                cast.order_type = Some(unit_orders::CAST_POSITION);
            }
            dec.on_message(&cast, &ctx, &mut cov);
        }

        let out = dec.drain_tick().told;
        assert_eq!(out.len(), 1 + cases.len());
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(source2_to_vec2(250.0, 350.0)),
                },
                queue: QueueMode::Now,
            }
        );
        for (out, (ability, slot, _, target)) in out[1..].iter().zip(cases) {
            assert_eq!(
                out.order,
                RecordedOrder::Unit {
                    unit: None,
                    order: Order::Cast {
                        slot: AbilitySlot::new(slot).expect("slot"),
                        target
                    },
                    queue: QueueMode::Now,
                },
                "ability {ability}"
            );
        }
    }

    #[test]
    fn cast_toggle_alt_non_autocast_mark_for_sell_consume_edda_neutral_swap_and_multi_unit_vector()
    {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::WINTER_WYVERN));
        let eid_of = |idx: u32| Some(EntityId::new(idx, 1));
        let ab_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            600 => Some((AbilitySlot::of::<0>(), false)), // hoodwink_acorn_shot (alt-cast, not ToggleAuto)
            601 => Some((AbilitySlot::of::<1>(), false)), // pangolier_swashbuckle (Aim::Vector)
            602 => Some((AbilitySlot::of::<2>(), false)), // drow_ranger_frost_arrows (autocast)
            _ => None,
        };
        let ab_key = |ent: u32| match ent {
            600 => Some("storm_spirit_static_remnant"),
            601 => Some("pangolier_swashbuckle"),
            602 => Some("drow_ranger_frost_arrows"),
            _ => None,
        };
        let it_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            700 => Some((ItemSlot::of::<0>(), ItemId::IRON_BRANCH)),
            701 => Some((ItemSlot::of::<1>(), ItemId::ELDWURMS_EDDA)),
            702 => Some((ItemSlot::of::<16>(), ItemId::IRON_BRANCH)),
            _ => None,
        };
        let secret_fn = |_: SlotId, _: bool| secret;
        let planted_fn = |_: u32| None;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &secret_fn,
            planted_tree_pos: &planted_fn,
            map: DotaMapData::latest(),
        };

        // 1. CAST_TOGGLE_ALT on non-autocast ability (`hoodwink_acorn_shot`) must be ignored, not ToggleAuto.
        let mut alt_cast = SpectatorUnitOrders::decode(&[]).expect("empty");
        alt_cast.entindex = Some(2);
        alt_cast.order_type = Some(unit_orders::CAST_TOGGLE_ALT);
        alt_cast.ability_id = Some(600);
        dec.on_message(&alt_cast, &ctx, &mut cov);

        // 2. SET_ITEM_MARK_FOR_SELL must NOT emit an immediate Order::Sell.
        let mut mark_sell = SpectatorUnitOrders::decode(&[]).expect("empty");
        mark_sell.entindex = Some(2);
        mark_sell.order_type = Some(unit_orders::SET_ITEM_MARK_FOR_SELL);
        mark_sell.ability_id = Some(700);
        dec.on_message(&mark_sell, &ctx, &mut cov);

        // 3. CONSUME_ITEM on Eldwurm's Edda must emit Order::ConsumeEdda { slot: AbilitySlot::of::<0>() }.
        let mut edda = SpectatorUnitOrders::decode(&[]).expect("empty");
        edda.entindex = Some(2);
        edda.order_type = Some(unit_orders::CONSUME_ITEM);
        edda.ability_id = Some(701);
        edda.target_index = None; // proto3 default 0 -> AbilitySlot::of::<0>()
        dec.on_message(&edda, &ctx, &mut cov);

        // 4. MOVE_ITEM from neutral slot 16 -> 2 must be ignored, not emit illegal Swap.
        let mut neutral_swap = SpectatorUnitOrders::decode(&[]).expect("empty");
        neutral_swap.entindex = Some(2);
        neutral_swap.order_type = Some(unit_orders::MOVE_ITEM);
        neutral_swap.ability_id = Some(702);
        neutral_swap.target_index = Some(2);
        dec.on_message(&neutral_swap, &ctx, &mut cov);

        // 5. Multi-unit VECTOR_TARGET_POSITION + CAST_POSITION must preserve `end` for BOTH units.
        // Encode units = [100, 101] (field 3, varint each: tag 0x18).
        let mut vec_bytes = encode_vector_pos(500.0, 600.0);
        vec_bytes.extend_from_slice(&[0x18, 100, 0x18, 101]);
        let mut multi_vec = SpectatorUnitOrders::decode(&vec_bytes).expect("decode multi_vec");
        multi_vec.entindex = Some(2);
        multi_vec.order_type = Some(unit_orders::VECTOR_TARGET_POSITION);
        multi_vec.ability_id = Some(601);
        multi_vec.sequence_number = Some(50);
        dec.on_message(&multi_vec, &ctx, &mut cov);

        let mut cast_bytes = encode_vector_pos(100.0, 200.0);
        cast_bytes.extend_from_slice(&[0x18, 100, 0x18, 101]);
        let mut multi_cast = SpectatorUnitOrders::decode(&cast_bytes).expect("decode multi_cast");
        multi_cast.entindex = Some(2);
        multi_cast.order_type = Some(unit_orders::CAST_POSITION);
        multi_cast.ability_id = Some(601);
        multi_cast.sequence_number = Some(51);
        dec.on_message(&multi_cast, &ctx, &mut cov);

        let out = dec.drain_tick().told;
        assert_eq!(
            out.len(),
            3,
            "expected ConsumeEdda + 2 vector casts (alt-cast, mark-for-sell, neutral swap ignored), got {out:?}"
        );
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::ConsumeEdda {
                    slot: AbilitySlot::of::<0>()
                },
                queue: QueueMode::Now,
            }
        );
        let expected_vec = Order::Cast {
            slot: AbilitySlot::of::<1>(),
            target: Target::Vector {
                start: source2_to_vec2(100.0, 200.0),
                end: source2_to_vec2(500.0, 600.0),
            },
        };
        assert!(matches!(
            &out[1].order,
            RecordedOrder::Unit { order, .. } if *order == expected_vec
        ));
        assert!(matches!(
            &out[2].order,
            RecordedOrder::Unit { order, .. } if *order == expected_vec
        ));
    }

    #[test]
    fn cast_toggle_auto_non_autocast_and_reactive_tazer_self_cast() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::TECHIES));
        let eid_of = |idx: u32| Some(EntityId::new(idx, 1));
        let ab_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            600 => Some((AbilitySlot::of::<0>(), false)), // abaddon_aphotic_shield (not autocast)
            601 => Some((AbilitySlot::of::<1>(), false)), // techies_reactive_tazer (Aim::Unit, self-castable)
            602 => Some((AbilitySlot::of::<2>(), false)), // drow_ranger_frost_arrows (autocast)
            _ => None,
        };
        let ab_key = |ent: u32| match ent {
            600 => Some("abaddon_aphotic_shield"),
            601 => Some("techies_reactive_tazer"),
            602 => Some("drow_ranger_frost_arrows"),
            _ => None,
        };
        let it_slot = |_: SlotId, _: Option<u32>, _: u32| None;
        let secret_fn = |_: SlotId, _: bool| secret;
        let planted_fn = |_: u32| None;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &secret_fn,
            planted_tree_pos: &planted_fn,
            map: DotaMapData::latest(),
        };

        // 1. CAST_TOGGLE_AUTO on non-autocast ability must be ignored, not ToggleAuto.
        let mut bad_auto = SpectatorUnitOrders::decode(&[]).expect("empty");
        bad_auto.entindex = Some(2);
        bad_auto.order_type = Some(unit_orders::CAST_TOGGLE_AUTO);
        bad_auto.ability_id = Some(600);
        dec.on_message(&bad_auto, &ctx, &mut cov);

        // 2. CAST_TOGGLE_AUTO on genuine autocast ability must emit Order::ToggleAuto.
        let mut ok_auto = SpectatorUnitOrders::decode(&[]).expect("empty");
        ok_auto.entindex = Some(2);
        ok_auto.order_type = Some(unit_orders::CAST_TOGGLE_AUTO);
        ok_auto.ability_id = Some(602);
        dec.on_message(&ok_auto, &ctx, &mut cov);

        // 3. CAST_NO_TARGET on techies_reactive_tazer must project to Target::Unit(self).
        let mut tazer = SpectatorUnitOrders::decode(&[]).expect("empty");
        tazer.entindex = Some(2);
        tazer.order_type = Some(unit_orders::CAST_NO_TARGET);
        tazer.ability_id = Some(601);
        dec.on_message(&tazer, &ctx, &mut cov);

        let out = dec.drain_tick().told;
        assert_eq!(
            out.len(),
            2,
            "expected ToggleAuto + self-target Tazer, got {out:?}"
        );
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::ToggleAuto {
                    slot: AbilitySlot::of::<2>()
                },
                queue: QueueMode::Now,
            }
        );
        assert_eq!(
            out[1].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Cast {
                    slot: AbilitySlot::of::<1>(),
                    target: Target::Unit(EntityId::new(100, 1)),
                },
                queue: QueueMode::Now,
            }
        );
    }

    #[test]
    fn a_level_taken_on_a_clone_is_told_and_one_taken_for_an_ally_is_not() {
        const HERO: u32 = 100;
        const CLONE: u32 = 101;
        const CLONES_POOF: u32 = 601;
        const ALLY: u32 = 200;
        const ALLYS_STRIKE: u32 = 602;
        let slot_of = |controller: i32| (controller == 2).then_some(SlotId::of::<0>());
        let hero_of = |_: SlotId| Some((HERO, HeroId::MEEPO));
        // Only the hero's own bar holds its Poof, whichever body's copy is asked for.
        let ability_slot = |_: SlotId, actor: Option<u32>, ability: u32| {
            (actor == Some(HERO) && ability == CLONES_POOF)
                .then_some((AbilitySlot::of::<1>(), false))
        };
        let ability_key = |ability: u32| match ability {
            CLONES_POOF => Some("meepo_poof"),
            ALLYS_STRIKE => Some("viper_viper_strike"),
            _ => None,
        };
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &|index| Some(EntityId::new(index, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &ability_slot,
            ability_key_of_entity: &ability_key,
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::from_ints(0, 0),
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        let told = |body: u32, ability: u32| {
            let mut raw = vec![0x08, 2, 0x10, unit_orders::TRAIN_ABILITY as u8];
            raw.extend([0x1a, 2]);
            raw.extend([(body & 0x7f) as u8 | 0x80, (body >> 7) as u8]);
            raw.extend([0x28, (ability & 0x7f) as u8 | 0x80, (ability >> 7) as u8]);
            let train = SpectatorUnitOrders::decode(&raw).expect("a click on a level");
            let (mut decoder, mut coverage) = (OrderDecoder::new(), OrderCoverage::default());
            decoder.on_message(&train, &ctx, &mut coverage);
            assert_eq!(coverage.unmapped_total, 0, "{:?}", coverage.unmapped_detail);
            let orders = decoder.drain_tick().told.into_iter();
            orders.map(|told| told.order).collect::<Vec<_>>()
        };
        assert_eq!(
            told(CLONE, CLONES_POOF),
            [RecordedOrder::Unit {
                unit: None,
                order: Order::Learn {
                    slot: AbilitySlot::of::<1>()
                },
                queue: QueueMode::Now,
            }]
        );
        assert_eq!(told(ALLY, ALLYS_STRIKE), []);
    }

    #[test]
    fn a17_meepo_clone_train_courier_alt_and_ward_self_target() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let secret = Vec2::from_ints(4136, 11164);
        let hero_pos = Vec2::from_ints(2000, 3000);
        let ally_pos = Vec2::from_ints(2200, 3100);
        let slot_of = |c: i32| (c == 2).then_some(SlotId::of::<0>());
        let non_roster = |_: i32| false;
        let hero_of = |_: SlotId| Some((100, HeroId::MEEPO));
        let eid_of = |idx: u32| Some(EntityId::new(idx, 1));
        let pos_of = |idx: u32| match idx {
            100 => Some(hero_pos),
            200 => Some(ally_pos),
            _ => None,
        };
        let ab_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            600 => Some((AbilitySlot::of::<1>(), false)), // meepo_poof
            _ => None,
        };
        let ab_key = |ent: u32| match ent {
            600 => Some("meepo_poof"),
            610 => Some("courier_go_to_secretshop"),
            _ => None,
        };
        let it_slot = |_: SlotId, _: Option<u32>, ent: u32| match ent {
            700 => Some((ItemSlot::of::<0>(), ItemId::OBSERVER_WARD)),
            701 => Some((ItemSlot::of::<1>(), ItemId::IRON_BRANCH)),
            _ => None,
        };
        let secret_fn = |_: SlotId, _: bool| secret;
        let planted_fn = |_: u32| None;
        let ctx = OrderContext {
            slot_of_controller: &slot_of,
            is_non_roster_controller: &non_roster,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &hero_of,
            entity_id_of_index: &eid_of,
            entity_pos_of_index: &pos_of,
            ability_slot_of_entity: &ab_slot,
            ability_key_of_entity: &ab_key,
            item_slot_of_entity: &it_slot,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &secret_fn,
            planted_tree_pos: &planted_fn,
            map: DotaMapData::latest(),
        };

        // 1. TRAIN_ABILITY with Meepo clones [101, 102] selected -> single Order::Learn with unit: None.
        let mut raw_train = Vec::new();
        raw_train.extend_from_slice(&[0x08, 2]); // entindex = 2
        raw_train.extend_from_slice(&[0x10, unit_orders::TRAIN_ABILITY as u8]); // order_type
        raw_train.extend_from_slice(&[0x1a, 2, 101, 102]); // units = [101, 102]
        raw_train.extend_from_slice(&[0x28, 0xd8, 0x04]); // ability_id = 600
        let train_msg = SpectatorUnitOrders::decode(&raw_train).expect("decode train");
        dec.on_message(&train_msg, &ctx, &mut cov);

        // 2. CAST_TOGGLE_ALT on courier_go_to_secretshop -> ignored, NOT unmapped.
        let mut alt = SpectatorUnitOrders::decode(&[]).expect("empty");
        alt.entindex = Some(2);
        alt.order_type = Some(unit_orders::CAST_TOGGLE_ALT);
        alt.ability_id = Some(610);
        dec.on_message(&alt, &ctx, &mut cov);

        // 3. CAST_TARGET Observer Ward on SELF (100) -> Target::Pos(hero_pos).
        let mut ward_self = SpectatorUnitOrders::decode(&[]).expect("empty");
        ward_self.entindex = Some(2);
        ward_self.order_type = Some(unit_orders::CAST_TARGET);
        ward_self.ability_id = Some(700);
        ward_self.target_index = Some(100);
        dec.on_message(&ward_self, &ctx, &mut cov);

        // 4. CAST_TARGET Observer Ward on ALLY (200) -> keeps Target::Unit(ally) for sharing.
        let mut ward_ally = SpectatorUnitOrders::decode(&[]).expect("empty");
        ward_ally.entindex = Some(2);
        ward_ally.order_type = Some(unit_orders::CAST_TARGET);
        ward_ally.ability_id = Some(700);
        ward_ally.target_index = Some(200);
        dec.on_message(&ward_ally, &ctx, &mut cov);

        // 5. CAST_TARGET Iron Branch on unit (200) -> Target::Pos(ally_pos).
        let mut branch_unit = SpectatorUnitOrders::decode(&[]).expect("empty");
        branch_unit.entindex = Some(2);
        branch_unit.order_type = Some(unit_orders::CAST_TARGET);
        branch_unit.ability_id = Some(701);
        branch_unit.target_index = Some(200);
        dec.on_message(&branch_unit, &ctx, &mut cov);

        let out = dec.drain_tick().told;
        assert_eq!(out.len(), 4, "expected 4 orders, got {out:?}");
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Learn {
                    slot: AbilitySlot::of::<1>()
                },
                queue: QueueMode::Now,
            },
            "TRAIN_ABILITY must target main hero (None)"
        );
        assert_eq!(
            cov.unmapped_total, 0,
            "courier_go_to_secretshop alt-cast must be ignored, not unmapped: {:?}",
            cov.unmapped_by_reason
        );
        assert_eq!(
            out[1].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Use {
                    slot: ItemSlot::of::<0>(),
                    target: Target::Pos(hero_pos),
                },
                queue: QueueMode::Now,
            },
            "ward self-target must project to Pos(hero_pos)"
        );
        assert_eq!(
            out[2].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Use {
                    slot: ItemSlot::of::<0>(),
                    target: Target::Unit(EntityId::new(200, 1)),
                },
                queue: QueueMode::Now,
            },
            "ward ally-target must remain Target::Unit for sharing"
        );
        assert_eq!(
            out[3].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Use {
                    slot: ItemSlot::of::<1>(),
                    target: Target::Pos(ally_pos),
                },
                queue: QueueMode::Now,
            },
            "Iron Branch unit click must project to Pos(unit_pos)"
        );
    }

    #[test]
    fn dead_non_primary_actor_orders_are_ignored_while_train_still_targets_hero() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let ctx = OrderContext {
            slot_of_controller: &|_| Some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, actor| actor == 77,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((42, HeroId::MEEPO)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, idx| {
                (idx == 100).then_some((AbilitySlot::of::<1>(), false))
            },
            ability_key_of_entity: &|idx| (idx == 900).then_some("meepo_petrify"),
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        // Cast order issued to dead/dying clone #77 -> ignored, not unmapped and not emitted.
        let mut dead_cast = SpectatorUnitOrders::decode(&[0x18, 77]).expect("order");
        dead_cast.entindex = Some(2);
        dead_cast.order_type = Some(unit_orders::CAST_NO_TARGET);
        dead_cast.ability_id = Some(900);
        dec.on_message(&dead_cast, &ctx, &mut cov);

        // Move order issued to dead/dying clone #77 -> ignored, never emits dead unit EntityId.
        let mut dead_move = SpectatorUnitOrders::decode(&[0x18, 77]).expect("order");
        dead_move.entindex = Some(2);
        dead_move.order_type = Some(unit_orders::MOVE_TO_POSITION);
        dec.on_message(&dead_move, &ctx, &mut cov);

        // TRAIN_ABILITY while dead clone #77 is selected still learns on primary hero (`unit: None`).
        let mut train = SpectatorUnitOrders::decode(&[0x18, 77]).expect("order");
        train.entindex = Some(2);
        train.order_type = Some(unit_orders::TRAIN_ABILITY);
        train.ability_id = Some(100);
        dec.on_message(&train, &ctx, &mut cov);

        let out = dec.drain_tick().told;
        assert_eq!(out.len(), 1, "only TRAIN_ABILITY should emit, got {out:?}");
        assert_eq!(
            out[0].order,
            RecordedOrder::Unit {
                unit: None,
                order: Order::Learn {
                    slot: AbilitySlot::of::<1>()
                },
                queue: QueueMode::Now,
            }
        );
        assert_eq!(
            cov.unmapped_total, 0,
            "dead non-primary unit orders must be ignored: {:?}",
            cov.unmapped_detail
        );
        assert_eq!(cov.ignored_total, 2);
    }

    #[test]
    fn non_networked_post_talent_cosmetic_ability_casts_are_ignored() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let ctx = OrderContext {
            slot_of_controller: &|_| Some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, idx| matches!(idx, 500..=502),
            hero_of_slot: &|_| Some((42, HeroId::AXE)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|_| None,
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        for (op, ab) in [
            (unit_orders::CAST_NO_TARGET, 500),
            (unit_orders::CAST_POSITION, 501),
            (unit_orders::CAST_TARGET, 502),
        ] {
            let mut order = SpectatorUnitOrders::decode(&[0x18, 42]).expect("order");
            order.entindex = Some(2);
            order.order_type = Some(op);
            order.ability_id = Some(ab);
            dec.on_message(&order, &ctx, &mut cov);
        }
        // Genuine unknown entity (not a post-talent cosmetic handle) still counts as unmapped.
        let mut unknown = SpectatorUnitOrders::decode(&[0x18, 42]).expect("order");
        unknown.entindex = Some(2);
        unknown.order_type = Some(unit_orders::CAST_NO_TARGET);
        unknown.ability_id = Some(999);
        dec.on_message(&unknown, &ctx, &mut cov);

        assert!(dec.drain_tick().told.is_empty());
        assert_eq!(cov.ignored_total, 3);
        assert_eq!(cov.unmapped_total, 1);
    }

    #[test]
    fn courier_buttons_on_its_bar_are_pressed_rather_than_played_out() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let ctx = OrderContext {
            slot_of_controller: &|_| Some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((42, HeroId::AXE)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, idx| match idx {
                300 => Some((AbilitySlot::of::<5>(), true)),
                301 => Some((AbilitySlot::of::<6>(), true)),
                302 => Some((AbilitySlot::of::<3>(), true)),
                _ => None,
            },
            ability_key_of_entity: &|idx| match idx {
                300 => Some("courier_go_to_secretshop"),
                301 => Some("courier_autodeliver"),
                302 => Some(TRANSFER_TO_OTHER_PLAYER),
                _ => None,
            },
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        for (order, ability, target) in [
            (unit_orders::CAST_NO_TARGET, 300, None),
            (unit_orders::CAST_NO_TARGET, 301, None),
            (unit_orders::CAST_TARGET, 302, Some(55)),
        ] {
            let mut press = SpectatorUnitOrders::decode(&[0x18, 99]).expect("order");
            press.entindex = Some(2);
            press.order_type = Some(order);
            press.ability_id = Some(ability);
            press.target_index = target;
            dec.on_message(&press, &ctx, &mut cov);
        }
        let casts: Vec<_> = dec
            .drain_tick()
            .told
            .into_iter()
            .map(|order| match order.order {
                RecordedOrder::Unit { order, .. } => order,
                other => panic!("a unit order, got {other:?}"),
            })
            .collect();
        assert_eq!(
            casts,
            [
                Order::Cast {
                    slot: AbilitySlot::of::<5>(),
                    target: Target::None
                },
                Order::Cast {
                    slot: AbilitySlot::of::<6>(),
                    target: Target::None
                },
                Order::Cast {
                    slot: AbilitySlot::of::<3>(),
                    target: Target::Unit(EntityId::new(55, 1))
                },
            ]
        );
    }

    #[test]
    fn courier_transfer_to_other_player_and_hidden_innate_toggle_auto_are_ignored() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let ctx = OrderContext {
            slot_of_controller: &|_| Some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((42, HeroId::VOID_SPIRIT)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|idx| match idx {
                307 => Some("courier_transfer_items_to_other_player"),
                450 => Some("void_spirit_intrinsic_edge"),
                _ => None,
            },
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        let mut transfer = SpectatorUnitOrders::decode(&[0x18, 99]).expect("order");
        transfer.entindex = Some(2);
        transfer.order_type = Some(unit_orders::CAST_TARGET);
        transfer.ability_id = Some(307);
        transfer.target_index = Some(55);
        dec.on_message(&transfer, &ctx, &mut cov);

        let mut toggle = SpectatorUnitOrders::decode(&[0x18, 42]).expect("order");
        toggle.entindex = Some(2);
        toggle.order_type = Some(unit_orders::CAST_TOGGLE_AUTO);
        toggle.ability_id = Some(450);
        dec.on_message(&toggle, &ctx, &mut cov);

        assert!(dec.drain_tick().told.is_empty());
        assert_eq!(cov.ignored_total, 2);
        assert_eq!(
            cov.unmapped_total, 0,
            "expected 0 unmapped, got {:?}",
            cov.unmapped_detail
        );
    }

    #[test]
    fn toggle_auto_on_empty_and_internal_ability_slots_is_ignored() {
        let mut dec = OrderDecoder::new();
        let mut cov = OrderCoverage::default();
        let ctx = OrderContext {
            slot_of_controller: &|_| Some(SlotId::of::<0>()),
            is_non_roster_controller: &|_| false,
            is_opposing_actor: &|_, _| false,
            is_dead_non_primary_actor: &|_, _| false,
            is_non_networked_cosmetic_ability: &|_, _| false,
            hero_of_slot: &|_| Some((42, HeroId::RUBICK)),
            entity_id_of_index: &|idx| Some(EntityId::new(idx, 1)),
            entity_pos_of_index: &|_| None,
            ability_slot_of_entity: &|_, _, _| None,
            ability_key_of_entity: &|idx| match idx {
                601 => Some("rubick_empty1"),
                602 => Some("doom_bringer_empty2"),
                603 => Some("broodmother_poison_sting"),
                _ => None,
            },
            item_slot_of_entity: &|_, _, _| None,
            sale_mark: &|_, _, _| None,
            secret_shop_pos: &|_, _| Vec2::ZERO,
            planted_tree_pos: &|_| None,
            map: DotaMapData::latest(),
        };
        for ab in [601, 602, 603] {
            let mut toggle = SpectatorUnitOrders::decode(&[0x18, 42]).expect("order");
            toggle.entindex = Some(2);
            toggle.order_type = Some(unit_orders::CAST_TOGGLE_AUTO);
            toggle.ability_id = Some(ab);
            dec.on_message(&toggle, &ctx, &mut cov);
        }
        assert!(dec.drain_tick().told.is_empty());
        assert_eq!(cov.ignored_total, 3);
        assert_eq!(
            cov.unmapped_total, 0,
            "expected 0 unmapped, got {:?}",
            cov.unmapped_detail
        );
    }
}
