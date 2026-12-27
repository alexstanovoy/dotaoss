//! Internal ability-book slot and world-command representations.
//!
//! Wire [`AbilitySlot`] values are bounded HUD indices (`0..8`), whereas `dotaoss_world`'s
//! internal ability book holds up to 32 entries plus the Fiend's Gate interaction sentinel.
//! [`BookSlot`], [`ResolvedOrder`], and [`WorldOrder`] keep internal book coordinates cleanly
//! separate from wire protocol types.

use core::num::NonZeroU8;

use crate::engine::{Fnv, StateHash};
use dotaoss_core::control::Act;
use dotaoss_proto::{
    AbilitySlot, ArtifactIndex, AttackTarget, Cheat, EnchantmentIndex, EntityId, ItemId, ItemSlot,
    NavTarget, Order, PutTarget, QueueMode, RecordedOrder, SeatOrder, TakeTarget, TalentSlot,
    Target, UpgradeKind, Vec2,
};

/// Internal ability-book slot index (`0..32`), or [`BookSlot::FIENDS_GATE`] (`u8::MAX`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BookSlot(pub u8);

impl BookSlot {
    /// Sentinel book slot for Underlord's Fiend's Gate map interaction.
    pub const FIENDS_GATE: Self = Self(u8::MAX);

    #[inline]
    pub const fn new(index: u8) -> Self {
        Self(index)
    }

    #[inline]
    pub const fn from_hud(slot: AbilitySlot) -> Self {
        Self(slot.index())
    }

    #[inline]
    pub const fn index(self) -> u8 {
        self.0
    }

    #[inline]
    pub const fn as_hud(self) -> Option<AbilitySlot> {
        AbilitySlot::new(self.0)
    }
}

impl From<AbilitySlot> for BookSlot {
    #[inline]
    fn from(slot: AbilitySlot) -> Self {
        Self::from_hud(slot)
    }
}

impl StateHash for BookSlot {
    #[inline]
    fn state_hash(&self, fnv: &mut Fnv) {
        self.0.state_hash(fnv);
    }
}

#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for BookSlot {
    fn low() -> Self {
        Self(0)
    }

    fn high() -> Self {
        Self(7)
    }
}

/// A unit order whose ability-slot references are resolved to internal [`BookSlot`] indices.
///
/// Variant order matches [`dotaoss_proto::Order`] so [`StateHash`] serialization stays compact
/// and identical for all queued body orders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResolvedOrder {
    Move {
        target: NavTarget,
    },
    Attack {
        target: AttackTarget,
    },
    Cast {
        slot: BookSlot,
        target: Target,
    },
    Use {
        slot: ItemSlot,
        target: Target,
    },
    Put {
        slot: ItemSlot,
        target: PutTarget,
    },
    Take {
        target: TakeTarget,
    },
    Buy {
        item: ItemId,
    },
    Sell {
        slot: ItemSlot,
    },
    Swap {
        from: ItemSlot,
        to: ItemSlot,
    },
    Learn {
        slot: BookSlot,
    },
    LearnTalent {
        talent: TalentSlot,
    },
    LearnAttributeBonus,
    SwitchWard {
        slot: ItemSlot,
    },
    MoveDirection {
        toward: Vec2,
    },
    Disassemble {
        slot: ItemSlot,
    },
    SetCombineLock {
        slot: ItemSlot,
        locked: bool,
    },
    CraftNeutral {
        artifact: ArtifactIndex,
        enchantment: EnchantmentIndex,
    },
    ToggleAuto {
        slot: BookSlot,
    },
    ConsumeEdda {
        slot: BookSlot,
    },
    Patrol {
        to: Vec2,
    },
    ChooseUpgrade {
        upgrade: UpgradeKind,
        option: NonZeroU8,
    },
}

impl ResolvedOrder {
    /// Lift a wire [`Order`] into a [`ResolvedOrder`] with its HUD slot index preserved before
    /// book resolution.
    pub fn from_hud(order: Order) -> Self {
        match order {
            Order::Move { target } => Self::Move { target },
            Order::Attack { target } => Self::Attack { target },
            Order::Cast { slot, target } => Self::Cast {
                slot: BookSlot::from_hud(slot),
                target,
            },
            Order::Use { slot, target } => Self::Use { slot, target },
            Order::Put { slot, target } => Self::Put { slot, target },
            Order::Take { target } => Self::Take { target },
            Order::Buy { item } => Self::Buy { item },
            Order::Sell { slot } => Self::Sell { slot },
            Order::Swap { from, to } => Self::Swap { from, to },
            Order::Learn { slot } => Self::Learn {
                slot: BookSlot::from_hud(slot),
            },
            Order::LearnTalent { talent } => Self::LearnTalent { talent },
            Order::LearnAttributeBonus => Self::LearnAttributeBonus,
            Order::SwitchWard { slot } => Self::SwitchWard { slot },
            Order::MoveDirection { toward } => Self::MoveDirection { toward },
            Order::Disassemble { slot } => Self::Disassemble { slot },
            Order::SetCombineLock { slot, locked } => Self::SetCombineLock { slot, locked },
            Order::CraftNeutral {
                artifact,
                enchantment,
            } => Self::CraftNeutral {
                artifact,
                enchantment,
            },
            Order::ToggleAuto { slot } => Self::ToggleAuto {
                slot: BookSlot::from_hud(slot),
            },
            Order::ConsumeEdda { slot } => Self::ConsumeEdda {
                slot: BookSlot::from_hud(slot),
            },
            Order::Patrol { to } => Self::Patrol { to },
            Order::ChooseUpgrade { upgrade, option } => Self::ChooseUpgrade { upgrade, option },
        }
    }

    /// Convert back to a wire [`Order`] when any carried [`BookSlot`] lies in the HUD range `0..8`.
    pub fn try_into_hud(self) -> Option<Order> {
        Some(match self {
            Self::Move { target } => Order::Move { target },
            Self::Attack { target } => Order::Attack { target },
            Self::Cast { slot, target } => Order::Cast {
                slot: slot.as_hud()?,
                target,
            },
            Self::Use { slot, target } => Order::Use { slot, target },
            Self::Put { slot, target } => Order::Put { slot, target },
            Self::Take { target } => Order::Take { target },
            Self::Buy { item } => Order::Buy { item },
            Self::Sell { slot } => Order::Sell { slot },
            Self::Swap { from, to } => Order::Swap { from, to },
            Self::Learn { slot } => Order::Learn {
                slot: slot.as_hud()?,
            },
            Self::LearnTalent { talent } => Order::LearnTalent { talent },
            Self::LearnAttributeBonus => Order::LearnAttributeBonus,
            Self::SwitchWard { slot } => Order::SwitchWard { slot },
            Self::MoveDirection { toward } => Order::MoveDirection { toward },
            Self::Disassemble { slot } => Order::Disassemble { slot },
            Self::SetCombineLock { slot, locked } => Order::SetCombineLock { slot, locked },
            Self::CraftNeutral {
                artifact,
                enchantment,
            } => Order::CraftNeutral {
                artifact,
                enchantment,
            },
            Self::ToggleAuto { slot } => Order::ToggleAuto {
                slot: slot.as_hud()?,
            },
            Self::ConsumeEdda { slot } => Order::ConsumeEdda {
                slot: slot.as_hud()?,
            },
            Self::Patrol { to } => Order::Patrol { to },
            Self::ChooseUpgrade { upgrade, option } => Order::ChooseUpgrade { upgrade, option },
        })
    }

    /// The kind of order it is, as logs and counters name it.
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Move { .. } => "move",
            Self::Attack { .. } => "attack",
            Self::Cast { .. } => "cast",
            Self::Use { .. } => "use",
            Self::Put { .. } => "put",
            Self::Take { .. } => "take",
            Self::Buy { .. } => "buy",
            Self::Sell { .. } => "sell",
            Self::Swap { .. } => "swap",
            Self::Learn { .. } => "learn",
            Self::LearnTalent { .. } => "learn_talent",
            Self::LearnAttributeBonus => "learn_attribute_bonus",
            Self::SwitchWard { .. } => "switch_ward",
            Self::MoveDirection { .. } => "move_direction",
            Self::Disassemble { .. } => "disassemble",
            Self::SetCombineLock { .. } => "set_combine_lock",
            Self::CraftNeutral { .. } => "craft_neutral",
            Self::ToggleAuto { .. } => "toggle_auto",
            Self::ConsumeEdda { .. } => "consume_edda",
            Self::Patrol { .. } => "patrol",
            Self::ChooseUpgrade { .. } => "choose_upgrade",
        }
    }

    pub const fn act(&self) -> Act {
        match self {
            Self::Move { .. } | Self::MoveDirection { .. } | Self::Patrol { .. } => Act::Walk,
            Self::Attack { .. } => Act::Attack,
            Self::Cast { .. } => Act::Cast,
            Self::Use { .. } | Self::SwitchWard { .. } | Self::ConsumeEdda { .. } => Act::Item,
            Self::ToggleAuto { .. } => Act::Toggle,
            Self::Put { .. } | Self::Take { .. } => Act::Transfer,
            Self::Learn { .. } | Self::LearnTalent { .. } | Self::LearnAttributeBonus => Act::Learn,
            Self::Buy { .. }
            | Self::Sell { .. }
            | Self::ChooseUpgrade { .. }
            | Self::Swap { .. }
            | Self::Disassemble { .. }
            | Self::SetCombineLock { .. }
            | Self::CraftNeutral { .. } => Act::SeatOrder,
        }
    }

    pub const fn queues(&self) -> bool {
        matches!(
            self,
            Self::Move { .. }
                | Self::Attack { .. }
                | Self::Cast { .. }
                | Self::Use { .. }
                | Self::Put { .. }
                | Self::Take { .. }
                | Self::MoveDirection { .. }
                | Self::Patrol { .. }
        )
    }

    pub const fn halts(&self) -> bool {
        matches!(
            self,
            Self::Move {
                target: NavTarget::None
            } | Self::Attack {
                target: AttackTarget::None
            }
        )
    }

    pub const fn is_cast(&self) -> bool {
        matches!(self, Self::Cast { .. } | Self::Use { .. })
    }

    pub const fn ability_slot(&self) -> Option<BookSlot> {
        match *self {
            Self::Cast { slot, .. }
            | Self::Learn { slot }
            | Self::ToggleAuto { slot }
            | Self::ConsumeEdda { slot } => Some(slot),
            _ => None,
        }
    }

    pub fn ability_slot_mut(&mut self) -> Option<&mut BookSlot> {
        match self {
            Self::Cast { slot, .. }
            | Self::Learn { slot }
            | Self::ToggleAuto { slot }
            | Self::ConsumeEdda { slot } => Some(slot),
            _ => None,
        }
    }

    pub fn visit_spots(&mut self, visit: &mut dyn FnMut(&mut Vec2)) {
        match self {
            Self::Move {
                target: NavTarget::Pos(spot),
            }
            | Self::Attack {
                target: AttackTarget::Pos(spot),
            }
            | Self::Put {
                target: PutTarget::Pos(spot),
                ..
            }
            | Self::MoveDirection { toward: spot }
            | Self::Patrol { to: spot } => visit(spot),
            Self::Cast { target, .. } | Self::Use { target, .. } => match target {
                Target::Pos(spot) => visit(spot),
                Target::Vector { start, end } => {
                    visit(start);
                    visit(end);
                }
                Target::VectorUnit { end, .. } => visit(end),
                Target::None | Target::Unit(_) => {}
            },
            _ => {}
        }
    }

    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        match self {
            Self::Move {
                target: NavTarget::Unit(id),
            }
            | Self::Attack {
                target: AttackTarget::Unit(id),
            }
            | Self::Put {
                target: PutTarget::Unit(id),
                ..
            }
            | Self::Take {
                target: TakeTarget(id),
            } => visit(id),
            Self::Cast { target, .. } | Self::Use { target, .. } => {
                if let Target::Unit(id) | Target::VectorUnit { unit: id, .. } = target {
                    visit(id);
                }
            }
            _ => {}
        }
    }

    pub fn on_map(mut self) -> Self {
        self.visit_spots(&mut |spot| *spot = dotaoss_core::clamp_to_map(*spot));
        self
    }

    /// [`dotaoss_core::ends_standing_order`] for an order that names its slot in the book.
    pub fn ends_standing_order(
        &self,
        ability: Option<dotaoss_proto::AbilityId>,
        item: Option<ItemId>,
    ) -> bool {
        match self {
            Self::Cast { .. } => dotaoss_core::cast_ends_standing_order(ability),
            Self::Use { .. } => dotaoss_core::use_ends_standing_order(item),
            Self::Put { .. } | Self::Take { .. } => true,
            _ => false,
        }
    }
}

impl StateHash for ResolvedOrder {
    fn state_hash(&self, fnv: &mut Fnv) {
        if let Some(hud) = (*self).try_into_hud() {
            let mut bytes = Vec::new();
            dotaoss_proto::encode_frame(&hud, &mut bytes).expect("a resolved order always encodes");
            bytes.state_hash(fnv);
            return;
        }
        // Fallback for non-HUD internal book slots (`>= 8`, including `BookSlot::FIENDS_GATE`).
        0xFEu8.state_hash(fnv);
        match self {
            Self::Cast { slot, target } => {
                2u8.state_hash(fnv);
                slot.state_hash(fnv);
                let mut bytes = Vec::new();
                dotaoss_proto::encode_frame(target, &mut bytes).expect("a target always encodes");
                bytes.state_hash(fnv);
            }
            Self::Learn { slot } => {
                9u8.state_hash(fnv);
                slot.state_hash(fnv);
            }
            Self::ToggleAuto { slot } => {
                17u8.state_hash(fnv);
                slot.state_hash(fnv);
            }
            Self::ConsumeEdda { slot } => {
                18u8.state_hash(fnv);
                slot.state_hash(fnv);
            }
            _ => unreachable!("only ability-slot variants can exceed HUD bounds"),
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl crate::engine::Specimen for ResolvedOrder {
    fn low() -> Self {
        Self::Move {
            target: NavTarget::None,
        }
    }

    fn high() -> Self {
        Self::Attack {
            target: AttackTarget::Unit(EntityId::new(1, 1)),
        }
    }
}

/// Internal order payload carried through [`crate::game::Command`] and [`crate::game::DelayLine`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorldOrder {
    Unit(ResolvedOrder),
    Seat(SeatOrder),
    Cheat(Box<Cheat>),
}

impl WorldOrder {
    pub fn from_hud(order: Order) -> Self {
        Self::Unit(ResolvedOrder::from_hud(order))
    }

    pub fn from_recorded(order: RecordedOrder) -> (Option<EntityId>, Self, QueueMode) {
        match order {
            RecordedOrder::Unit { unit, order, queue } => {
                (unit, Self::Unit(ResolvedOrder::from_hud(order)), queue)
            }
            RecordedOrder::Seat(order) => (None, Self::Seat(order), QueueMode::Now),
            RecordedOrder::Cheat { unit, cheat } => (unit, Self::Cheat(cheat), QueueMode::Now),
        }
    }

    pub fn try_into_recorded(
        self,
        unit: Option<EntityId>,
        queue: QueueMode,
    ) -> Option<RecordedOrder> {
        Some(match self {
            Self::Unit(order) => RecordedOrder::Unit {
                unit,
                order: order.try_into_hud()?,
                queue,
            },
            Self::Seat(order) => RecordedOrder::Seat(order),
            Self::Cheat(cheat) => RecordedOrder::Cheat { unit, cheat },
        })
    }

    /// The kind of order it is, as logs and counters name it.
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Unit(order) => order.label(),
            Self::Seat(SeatOrder::Glyph) => "glyph",
            Self::Seat(SeatOrder::Buyback) => "buyback",
            Self::Seat(SeatOrder::Scan { .. }) => "scan",
            Self::Seat(SeatOrder::EjectFromStash { .. }) => "eject_from_stash",
            Self::Cheat(_) => "cheat",
        }
    }

    pub const fn queues(&self) -> bool {
        match self {
            Self::Unit(order) => order.queues(),
            Self::Seat(_) | Self::Cheat(_) => false,
        }
    }

    pub fn visit_spots(&mut self, visit: &mut dyn FnMut(&mut Vec2)) {
        match self {
            Self::Unit(order) => order.visit_spots(visit),
            Self::Seat(_) => {}
            Self::Cheat(cheat) => cheat.visit_spots(visit),
        }
    }

    pub fn on_map(mut self) -> Self {
        self.visit_spots(&mut |spot| *spot = dotaoss_core::clamp_to_map(*spot));
        self
    }
}
