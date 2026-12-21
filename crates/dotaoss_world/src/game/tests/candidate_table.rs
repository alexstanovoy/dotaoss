//! Candidate orders at one authorized seat snapshot.
//!
//! Indices refer to this table's snapshot. A slot's verdict describes its included target.
//! Use [`SeatCandidateTable::resolve`] for another target or a queued order.
#![allow(dead_code)]

use dotaoss_core::descriptors::{SHOP_BANK, descriptor_digest, shop_bank_item, shop_bank_items};
use dotaoss_proto::{
    AbilityId, AbilitySlot, AbilityView, Aim, EffectId, EntityId, Fixed, Inflictor, ItemId,
    ItemSlot, ItemView, NeutralEnchantmentView, Order, RejectReason, SlotId, StatusFlags,
    TalentSlot, Target, Team, UnitKind, UnitView, Vec2,
};

use dotaoss_client::{ClientSession, IssuedOrder, neutral_as_item};
pub use dotaoss_core::admission::Verdict as OrderLegality;
use dotaoss_core::admission::{Facts, UnknownReason, admit, item_readiness};

pub const CANDIDATE_SCHEMA_VERSION: u32 = 1;
/// Allow a fallen hero in addition to all bodies the snapshot can carry.
pub const MAX_CONTROLLED_BODIES: usize = dotaoss_proto::limits::MAX_VIEW_UNITS + 1;

pub type ShopMask = [u8; SHOP_BANK / 8];
const _: () = assert!(SHOP_BANK.is_multiple_of(8));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyCandidate {
    pub id: EntityId,
    pub kind: UnitKind,
    pub position: Option<Vec2>,
    pub alive: bool,
    pub abilities: Vec<AbilitySlotCandidate>,
    pub items: Vec<ItemSlotCandidate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilitySlotCandidate {
    pub slot: AbilitySlot,
    pub descriptor_id: AbilityId,
    pub aim: Aim,
    pub range: i32,
    pub target: CandidateTarget,
    /// Readiness at this tick before a target is chosen.
    pub readiness: OrderLegality,
    pub legality: OrderLegality,
    pub alternate: OrderLegality,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemSlotCandidate {
    pub slot: ItemSlot,
    pub descriptor_id: ItemId,
    pub aim: Option<Aim>,
    pub range: i32,
    pub target: CandidateTarget,
    /// Readiness at this tick before a target is chosen.
    pub readiness: OrderLegality,
    pub legality: OrderLegality,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityCandidate {
    pub id: EntityId,
    pub team: Team,
    pub kind: UnitKind,
    pub position: Vec2,
    pub hp: i32,
    pub max_hp: i32,
    pub mana: i32,
    pub max_mana: i32,
    pub alive: bool,
    pub statuses: StatusFlags,
    pub debuff_immune_item: bool,
    /// The projected stun, fear, silence, root and disarm bits.
    pub disables: StatusFlags,
    pub broken: bool,
    /// Centre-to-centre distance in world units.
    pub distance: Option<Fixed>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LearnChoice {
    Ability(AbilitySlot),
    Talent(TalentSlot),
    AttributeBonus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LearnCandidate {
    pub choice: LearnChoice,
    /// Admission of the order on this tick.
    pub legality: OrderLegality,
    /// The ability slot's projected ability to spend a point, when reported.
    pub learnable: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralCraftCandidate {
    pub artifact_index: u8,
    pub enchantment_index: u8,
    pub artifact: ItemId,
    pub enchantment: NeutralEnchantmentView,
    pub legality: OrderLegality,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatActions {
    pub buyback: OrderLegality,
    pub glyph: OrderLegality,
    pub scan: OrderLegality,
    pub neutral_craft: Vec<NeutralCraftCandidate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandidateTarget {
    None,
    Entity(usize),
    Loot(usize),
    Rune(usize),
    Point(Vec2),
    Vector { start: Vec2, end: Vec2 },
    VectorUnit { entity: usize, end: Vec2 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyVerb {
    Move(CandidateTarget),
    Attack(CandidateTarget),
    MoveDirection(Vec2),
    Cast(usize, CandidateTarget),
    ToggleAuto(usize),
    ConsumeEdda(usize),
    Use(usize, CandidateTarget),
    Put(ItemSlot, CandidateTarget),
    Take(CandidateTarget),
    Sell(ItemSlot),
    Swap { from: ItemSlot, to: ItemSlot },
    SwitchWard(ItemSlot),
    Disassemble(ItemSlot),
    SetCombineLock { slot: ItemSlot, locked: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandidateOrder {
    Body { body: usize, verb: BodyVerb },
    Buy(u16),
    Learn(usize),
    Buyback,
    Glyph,
    Scan(Vec2),
    CraftNeutral(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedCandidate {
    pub issued: IssuedOrder,
    pub legality: OrderLegality,
}

pub struct SeatCandidateTable<'a> {
    context: Facts<'a>,
    schema_version: u32,
    descriptor_digest: u64,
    seat: SlotId,
    tick: u32,
    active_body: Option<usize>,
    controlled_bodies: Vec<BodyCandidate>,
    visible_entities: Vec<EntityCandidate>,
    shop_legal_mask: ShopMask,
    shop_unknown_mask: ShopMask,
    learn_candidates: Vec<LearnCandidate>,
    seat_actions: SeatActions,
}

impl<'a> SeatCandidateTable<'a> {
    /// Build after the seat has folded the snapshot and its events.
    /// The main hero is the distance origin, with the first standing body as a fallback.
    pub fn from_session(session: &'a ClientSession) -> Option<Self> {
        Self::from_session_with_active_body(session, None)
    }

    /// Use the requested standing body as the distance origin.
    pub fn from_session_with_active_body(
        session: &'a ClientSession,
        active: Option<EntityId>,
    ) -> Option<Self> {
        let view = session.current()?;
        let seat = session.slot()?;
        let player = session.own_player()?;
        if view.viewer != Some(session.team())
            || player.team != session.team()
            || session.ended().is_some()
            || session.last_event_tick() != Some(view.tick)
        {
            return None;
        }
        let context = session.admission_facts()?;
        if !context.bounded() {
            return None;
        }
        let controlled_bodies = bodies(&context, session.own_courier());
        assert!(controlled_bodies.len() <= MAX_CONTROLLED_BODIES);
        let active_body = match active {
            Some(id) => Some(
                controlled_bodies
                    .iter()
                    .position(|body| body.id == id && body.alive)?,
            ),
            None => controlled_bodies.iter().position(|body| body.alive),
        };
        let origin = active_body.and_then(|index| controlled_bodies[index].position);
        let visible_entities = view.units.iter().map(|unit| entity(unit, origin)).collect();
        let (shop_legal_mask, shop_unknown_mask) = shop_masks(&context);
        let learn_candidates = learning(&context, controlled_bodies.first());
        let seat_actions = seat_actions(session, &context);
        Some(Self {
            context,
            schema_version: CANDIDATE_SCHEMA_VERSION,
            descriptor_digest: descriptor_digest(),
            seat,
            tick: view.tick.index(),
            active_body,
            controlled_bodies,
            visible_entities,
            shop_legal_mask,
            shop_unknown_mask,
            learn_candidates,
            seat_actions,
        })
    }

    pub const fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub const fn descriptor_digest(&self) -> u64 {
        self.descriptor_digest
    }

    pub const fn seat(&self) -> SlotId {
        self.seat
    }

    pub const fn tick(&self) -> u32 {
        self.tick
    }

    pub const fn active_body(&self) -> Option<usize> {
        self.active_body
    }

    /// The hero, courier and other controlled bodies in ascending handle order.
    pub fn controlled_bodies(&self) -> &[BodyCandidate] {
        &self.controlled_bodies
    }

    /// Current projected units in ascending handle order.
    pub fn visible_entities(&self) -> &[EntityCandidate] {
        &self.visible_entities
    }

    /// Shop index zero occupies the low bit of byte zero.
    pub const fn shop_legal_mask(&self) -> &ShopMask {
        &self.shop_legal_mask
    }

    /// Shares the legal mask's indexing. Unused bank slots have both bits clear.
    pub const fn shop_unknown_mask(&self) -> &ShopMask {
        &self.shop_unknown_mask
    }

    pub fn learn_candidates(&self) -> &[LearnCandidate] {
        &self.learn_candidates
    }

    pub const fn seat_actions(&self) -> &SeatActions {
        &self.seat_actions
    }

    /// Decode snapshot indices to an order and its unit selector. For target-dependent and
    /// queued actions, [`Self::resolve`] also checks the decoded order.
    pub fn decode(
        &self,
        candidate: CandidateOrder,
        queue: dotaoss_proto::QueueMode,
    ) -> Option<IssuedOrder> {
        Some(match candidate {
            CandidateOrder::Body { body, verb } => {
                let body = self.controlled_bodies.get(body)?;
                let unit = (Some(body.id) != self.context.player().unit).then_some(body.id);
                IssuedOrder::Unit {
                    unit,
                    order: self.body_order(body, verb)?,
                    queue,
                }
            }
            CandidateOrder::Buy(index) => IssuedOrder::Unit {
                unit: None,
                order: Order::Buy {
                    item: shop_bank_item(index)?,
                },
                queue,
            },
            CandidateOrder::Learn(index) => IssuedOrder::Unit {
                unit: None,
                order: learn_order(self.learn_candidates.get(index)?.choice),
                queue,
            },
            CandidateOrder::Buyback => IssuedOrder::Seat(dotaoss_proto::SeatOrder::Buyback),
            CandidateOrder::Glyph => IssuedOrder::Seat(dotaoss_proto::SeatOrder::Glyph),
            CandidateOrder::Scan(point) => IssuedOrder::Seat(dotaoss_proto::SeatOrder::Scan {
                at: dotaoss_proto::MapPos::clamped(point),
            }),
            CandidateOrder::CraftNeutral(index) => {
                let choice = self.seat_actions.neutral_craft.get(index)?;
                IssuedOrder::Unit {
                    unit: None,
                    order: Order::CraftNeutral {
                        artifact: dotaoss_proto::ArtifactIndex::new(choice.artifact_index)?,
                        enchantment: dotaoss_proto::EnchantmentIndex::new(
                            choice.enchantment_index,
                        )?,
                    },
                    queue,
                }
            }
        })
    }

    pub fn resolve(
        &self,
        candidate: CandidateOrder,
        queue: dotaoss_proto::QueueMode,
    ) -> Option<ResolvedCandidate> {
        let issued = self.decode(candidate, queue)?;
        let legality = match candidate {
            CandidateOrder::Learn(index) => self.learn_candidates[index].legality,
            CandidateOrder::Buyback => self.seat_actions.buyback,
            CandidateOrder::Glyph => self.seat_actions.glyph,
            CandidateOrder::Scan(_) => self.seat_actions.scan,
            CandidateOrder::CraftNeutral(index) => self.seat_actions.neutral_craft[index].legality,
            _ => check(&self.context, issued.clone()),
        };
        Some(ResolvedCandidate { issued, legality })
    }

    pub fn loot_targets(&self) -> &[dotaoss_proto::LootView] {
        &self.context.view().loot
    }

    pub fn rune_targets(&self) -> &[dotaoss_proto::RuneView] {
        &self.context.view().runes
    }

    fn target(&self, key: CandidateTarget) -> Option<Target> {
        Some(match key {
            CandidateTarget::None => Target::None,
            CandidateTarget::Entity(index) => Target::Unit(self.visible_entities.get(index)?.id),
            CandidateTarget::Loot(index) => Target::Unit(self.loot_targets().get(index)?.id),
            CandidateTarget::Rune(index) => Target::Unit(self.rune_targets().get(index)?.id),
            CandidateTarget::Point(point) => Target::Pos(point),
            CandidateTarget::Vector { start, end } => Target::Vector { start, end },
            CandidateTarget::VectorUnit { entity, end } => Target::VectorUnit {
                unit: self.visible_entities.get(entity)?.id,
                end,
            },
        })
    }

    fn body_order(&self, body: &BodyCandidate, verb: BodyVerb) -> Option<Order> {
        Some(match verb {
            BodyVerb::Move(key) => Order::Move {
                target: match self.target(key)? {
                    Target::None => dotaoss_proto::NavTarget::None,
                    Target::Pos(p) => dotaoss_proto::NavTarget::Pos(p),
                    Target::Unit(id) => dotaoss_proto::NavTarget::Unit(id),
                    Target::Vector { .. } | Target::VectorUnit { .. } => return None,
                },
            },
            BodyVerb::Attack(key) => Order::Attack {
                target: match self.target(key)? {
                    Target::None => dotaoss_proto::AttackTarget::None,
                    Target::Pos(p) => dotaoss_proto::AttackTarget::Pos(p),
                    Target::Unit(id) => dotaoss_proto::AttackTarget::Unit(id),
                    Target::Vector { .. } | Target::VectorUnit { .. } => return None,
                },
            },
            BodyVerb::MoveDirection(toward) => Order::MoveDirection { toward },
            BodyVerb::Cast(index, key) => Order::Cast {
                slot: body.abilities.get(index)?.slot,
                target: self.target(key)?,
            },
            BodyVerb::ToggleAuto(index) => Order::ToggleAuto {
                slot: body.abilities.get(index)?.slot,
            },
            BodyVerb::ConsumeEdda(index) => Order::ConsumeEdda {
                slot: body.abilities.get(index)?.slot,
            },
            BodyVerb::Use(index, key) => Order::Use {
                slot: body.items.get(index)?.slot,
                target: self.target(key)?,
            },
            BodyVerb::Put(slot, key) => Order::Put {
                slot,
                target: match self.target(key)? {
                    Target::None => dotaoss_proto::PutTarget::None,
                    Target::Pos(p) => dotaoss_proto::PutTarget::Pos(p),
                    Target::Unit(id) => dotaoss_proto::PutTarget::Unit(id),
                    Target::Vector { .. } | Target::VectorUnit { .. } => return None,
                },
            },
            BodyVerb::Take(key) => Order::Take {
                target: match self.target(key)? {
                    Target::Unit(id) => dotaoss_proto::TakeTarget(id),
                    _ => return None,
                },
            },
            BodyVerb::Sell(slot) => Order::Sell { slot },
            BodyVerb::Swap { from, to } => Order::Swap { from, to },
            BodyVerb::SwitchWard(slot) => Order::SwitchWard { slot },
            BodyVerb::Disassemble(slot) => Order::Disassemble { slot },
            BodyVerb::SetCombineLock { slot, locked } => Order::SetCombineLock { slot, locked },
        })
    }
}

fn entity(unit: &UnitView, origin: Option<Vec2>) -> EntityCandidate {
    EntityCandidate {
        id: unit.id,
        team: unit.team,
        kind: unit.kind,
        position: unit.pos,
        hp: unit.hp,
        max_hp: unit.max_hp,
        mana: unit.mana,
        max_mana: unit.max_mana,
        alive: unit.hp > 0,
        statuses: unit.statuses,
        debuff_immune_item: unit.effects.iter().any(|effect| {
            dotaoss_core::projected_order_controls(effect.id)
                .has(dotaoss_core::ModFlags::DEBUFF_IMMUNE)
        }),
        disables: StatusFlags {
            bits: unit.statuses.bits
                & (StatusFlags::STUNNED
                    | StatusFlags::FEARED
                    | StatusFlags::SILENCED
                    | StatusFlags::ROOTED
                    | StatusFlags::DISARMED),
        },
        broken: has_effect(unit, EffectId::BROKEN),
        distance: origin.map(|pos| Fixed {
            raw: pos
                .distance_squared(unit.pos)
                .isqrt()
                .min(i64::from(i32::MAX)) as i32,
        }),
    }
}

fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
    unit.effects.iter().any(|row| row.id == effect)
}

fn bodies(context: &Facts<'_>, courier: Option<&UnitView>) -> Vec<BodyCandidate> {
    let main = context.player().unit;
    let mut bodies = Vec::new();
    if let Some(id) = main {
        if let Some(hero) = context.view().unit(id) {
            bodies.push(live_body(context, hero));
        } else if let Some(kit) = &context.player().kit {
            let neutral = kit
                .neutral
                .and_then(|eq| neutral_as_item(eq, context.player().slot));
            bodies.push(body_row(
                context,
                None,
                BodyKit {
                    id,
                    kind: UnitKind::Hero,
                    position: None,
                    alive: false,
                    abilities: &kit.abilities,
                    items: &kit.items,
                    scroll: kit.town_portal.as_ref(),
                    neutral: neutral.as_ref(),
                },
            ));
        }
    }
    let courier_id = courier.map(|unit| unit.id);
    let owned = |unit: &&UnitView| {
        context.controls(unit) && Some(unit.id) != main && !scripted_illusion(unit)
    };
    if let Some(unit) = courier.filter(owned) {
        bodies.push(live_body(context, unit));
    }
    bodies.extend(
        context
            .view()
            .units
            .iter()
            .filter(owned)
            .filter(|unit| Some(unit.id) != courier_id)
            .map(|unit| live_body(context, unit)),
    );
    bodies
}

fn scripted_illusion(unit: &UnitView) -> bool {
    unit.effects.iter().any(|effect| {
        effect.id == EffectId::ILLUSION
            && matches!(
                effect.inflictor,
                Some(Inflictor::Ability(
                    AbilityId::HAUNT | AbilityId::SHADOW_STEP | AbilityId::FIENDS_GRIP
                ))
            )
    })
}

struct BodyKit<'a> {
    id: EntityId,
    kind: UnitKind,
    position: Option<Vec2>,
    alive: bool,
    abilities: &'a [AbilityView],
    items: &'a [Option<ItemView>],
    scroll: Option<&'a ItemView>,
    neutral: Option<&'a ItemView>,
}

impl<'a> BodyKit<'a> {
    fn item_slots(&self) -> impl Iterator<Item = (ItemSlot, &'a ItemView)> {
        self.items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| Some((ItemSlot::new(index as u8)?, item.as_ref()?)))
            .chain(self.scroll.map(|item| (ItemSlot::TOWN_PORTAL, item)))
            .chain(self.neutral.map(|item| (ItemSlot::NEUTRAL, item)))
    }
}

fn live_body(context: &Facts<'_>, unit: &UnitView) -> BodyCandidate {
    let named = (Some(unit.id) != context.player().unit).then_some(unit.id);
    let neutral = unit
        .neutral
        .and_then(|eq| neutral_as_item(eq, unit.owner.unwrap_or(context.player().slot)));
    body_row(
        context,
        named,
        BodyKit {
            id: unit.id,
            kind: unit.kind,
            position: Some(unit.pos),
            alive: unit.hp > 0,
            abilities: &unit.abilities,
            items: &unit.items,
            scroll: unit.town_portal.as_ref(),
            neutral: neutral.as_ref(),
        },
    )
}

fn body_row(context: &Facts<'_>, unit: Option<EntityId>, kit: BodyKit<'_>) -> BodyCandidate {
    let index = context
        .view()
        .units
        .binary_search_by_key(&kit.id, |unit| unit.id)
        .ok();
    let body = index.map(|index| &context.view().units[index]);
    let target_of = |aim| {
        default_target(
            aim,
            kit.position.unwrap_or(Vec2::ZERO),
            index.map(|i| (i, kit.id)),
        )
    };
    let check_order = |order| check(context, IssuedOrder::unit(unit, order));
    let abilities = kit
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(index, ability)| {
            let slot = AbilitySlot::new(index as u8)?;
            let ready = body.map_or(OrderLegality::Illegal(RejectReason::HeroDead), |body| {
                context
                    .cast_readiness(body, slot, ability)
                    .unwrap_or(OrderLegality::Unknown(UnknownReason::HiddenState))
            });
            Some(ability_candidate(
                slot,
                ability,
                ready,
                target_of(Some(ability.aim)),
                check_order,
            ))
        })
        .collect();
    let items = kit
        .item_slots()
        .map(|(slot, item)| {
            let ready = body.map_or(OrderLegality::Illegal(RejectReason::HeroDead), |body| {
                item_readiness(body, slot, item)
            });
            item_candidate(slot, item, ready, target_of(item.aim), check_order)
        })
        .collect();
    BodyCandidate {
        id: kit.id,
        kind: kit.kind,
        position: kit.position,
        alive: kit.alive,
        abilities,
        items,
    }
}

fn ability_candidate(
    slot: AbilitySlot,
    ability: &AbilityView,
    readiness: OrderLegality,
    (target, aimed): (CandidateTarget, Target),
    check: impl Fn(Order) -> OrderLegality,
) -> AbilitySlotCandidate {
    AbilitySlotCandidate {
        slot,
        descriptor_id: ability.id,
        aim: ability.aim,
        range: ability.range.unwrap_or(0),
        target,
        readiness,
        legality: check(Order::Cast {
            slot,
            target: aimed,
        }),
        alternate: check(Order::ToggleAuto { slot }),
    }
}

fn item_candidate(
    slot: ItemSlot,
    item: &ItemView,
    readiness: OrderLegality,
    (target, aimed): (CandidateTarget, Target),
    check: impl Fn(Order) -> OrderLegality,
) -> ItemSlotCandidate {
    ItemSlotCandidate {
        slot,
        descriptor_id: item.id,
        aim: item.aim,
        range: item.range,
        target,
        readiness,
        legality: check(Order::Use {
            slot,
            target: aimed,
        }),
    }
}

fn default_target(
    aim: Option<Aim>,
    point: Vec2,
    entity: Option<(usize, EntityId)>,
) -> (CandidateTarget, Target) {
    match (aim, entity) {
        (Some(Aim::Unit), Some((index, id))) => (CandidateTarget::Entity(index), Target::Unit(id)),
        (Some(Aim::Point | Aim::Tree), _) => (CandidateTarget::Point(point), Target::Pos(point)),
        (Some(Aim::Vector), _) => {
            let end = Vec2 {
                x: point.x + Fixed::ONE,
                y: point.y,
            };
            (
                CandidateTarget::Vector { start: point, end },
                Target::Vector { start: point, end },
            )
        }
        _ => (CandidateTarget::None, Target::None),
    }
}

fn check(context: &Facts<'_>, issued: IssuedOrder) -> OrderLegality {
    dotaoss_core::admission::admit_recorded(context, &issued.to_recorded())
}

fn shop_masks(context: &Facts<'_>) -> (ShopMask, ShopMask) {
    let mut legal = [0; SHOP_BANK / 8];
    let mut unknown = [0; SHOP_BANK / 8];
    // Root recipes and quickbuy components use the same Buy order.
    for (index, &item) in shop_bank_items().iter().enumerate() {
        match admit(
            context,
            None,
            Order::Buy { item },
            dotaoss_proto::QueueMode::Now,
        ) {
            OrderLegality::Legal => legal[index / 8] |= 1 << (index % 8),
            OrderLegality::Unknown(_) => unknown[index / 8] |= 1 << (index % 8),
            OrderLegality::Illegal(_) => (),
        }
    }
    (legal, unknown)
}

fn learn_order(choice: LearnChoice) -> Order {
    match choice {
        LearnChoice::Ability(slot) => Order::Learn { slot },
        LearnChoice::Talent(talent) => Order::LearnTalent { talent },
        LearnChoice::AttributeBonus => Order::LearnAttributeBonus,
    }
}

fn learning(context: &Facts<'_>, main: Option<&BodyCandidate>) -> Vec<LearnCandidate> {
    let mut rows = Vec::new();
    let check = |choice| {
        admit(
            context,
            None,
            learn_order(choice),
            dotaoss_proto::QueueMode::Now,
        )
    };
    if let Some(body) = main.filter(|body| Some(body.id) == context.player().unit) {
        let projected = context
            .view()
            .unit(body.id)
            .map(|unit| unit.abilities.as_slice())
            .or_else(|| {
                context
                    .player()
                    .kit
                    .as_ref()
                    .map(|kit| kit.abilities.as_slice())
            });
        for ability in &body.abilities {
            let choice = LearnChoice::Ability(ability.slot);
            let learnable =
                projected.and_then(|slots| slots[usize::from(ability.slot.index())].learnable);
            let mut legality = check(choice);
            // Normal play admits a no-op Learn, while Ability Draft refuses an unavailable
            // rank. The mode is absent from MatchInfo, so a closed rank cannot prove admission.
            if legality.is_legal() && learnable != Some(true) {
                legality = OrderLegality::Unknown(UnknownReason::HiddenState);
            }
            rows.push(LearnCandidate {
                choice,
                legality,
                learnable,
            });
        }
    }
    for choice in (0..TalentSlot::COUNT)
        .filter_map(TalentSlot::new)
        .map(LearnChoice::Talent)
        .chain([LearnChoice::AttributeBonus])
    {
        rows.push(LearnCandidate {
            choice,
            legality: check(choice),
            learnable: None,
        });
    }
    rows
}

fn seat_actions(session: &ClientSession, context: &Facts<'_>) -> SeatActions {
    let mut neutral_craft = Vec::new();
    if let Some((_, artifacts, enchantments)) = session.my_neutral_offer() {
        for (artifact_index, &artifact) in artifacts.iter().enumerate() {
            for (enchantment_index, &enchantment) in enchantments.iter().enumerate() {
                neutral_craft.push(NeutralCraftCandidate {
                    artifact_index: artifact_index as u8,
                    enchantment_index: enchantment_index as u8,
                    artifact,
                    enchantment,
                    legality: admit(
                        context,
                        None,
                        Order::CraftNeutral {
                            artifact: dotaoss_proto::ArtifactIndex::new(artifact_index as u8)
                                .expect("artifact index within protocol bound"),
                            enchantment: dotaoss_proto::EnchantmentIndex::new(
                                enchantment_index as u8,
                            )
                            .expect("enchantment index within protocol bound"),
                        },
                        dotaoss_proto::QueueMode::Now,
                    ),
                });
            }
        }
    }
    SeatActions {
        buyback: dotaoss_core::admission::admit_seat(context, dotaoss_proto::SeatOrder::Buyback),
        glyph: dotaoss_core::admission::admit_seat(context, dotaoss_proto::SeatOrder::Glyph),
        scan: dotaoss_core::admission::admit_seat(
            context,
            dotaoss_proto::SeatOrder::Scan {
                at: dotaoss_proto::MapPos::clamped(Vec2::ZERO),
            },
        ),
        neutral_craft,
    }
}
