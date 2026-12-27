//! Bidirectional order codec between Dota 7.42a `dotaunitorder_t` orders and
//! `dotaoss_proto::{Order, SeatOrder, QueueMode}`.

use core::fmt;

use dotaoss_data::Behavior;
use dotaoss_proto::{
    AbilitySlot, AttackTarget, EntityId, ItemId, ItemSlot, MapPos, NavTarget, Order, PutTarget,
    QueueMode, SeatOrder, StashSlot, TakeTarget, TalentSlot, Target, Vec2,
};

/// Dota's own numeric entity identifier: an `ehandle` / `entindex` in a live match, or an entity
/// index in a Source 2 replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Handle(pub u32);

/// Error returned when converting an integer outside `0..=43` into [`Code`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InvalidOrderCode(pub i32);

impl fmt::Display for InvalidOrderCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid dotaunitorder_t value: {}", self.0)
    }
}

impl std::error::Error for InvalidOrderCode {}

/// Every `dotaunitorder_t` opcode in Dota 7.42a (build 7029), `0..=43`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Code {
    None = 0,
    MoveToPosition = 1,
    MoveToTarget = 2,
    AttackMove = 3,
    AttackTarget = 4,
    CastPosition = 5,
    CastTarget = 6,
    CastTargetTree = 7,
    CastNoTarget = 8,
    CastToggle = 9,
    HoldPosition = 10,
    TrainAbility = 11,
    DropItem = 12,
    GiveItem = 13,
    PickupItem = 14,
    PickupRune = 15,
    PurchaseItem = 16,
    SellItem = 17,
    DisassembleItem = 18,
    MoveItem = 19,
    CastToggleAuto = 20,
    Stop = 21,
    Taunt = 22,
    Buyback = 23,
    Glyph = 24,
    EjectItemFromStash = 25,
    CastRune = 26,
    PingAbility = 27,
    MoveToDirection = 28,
    Patrol = 29,
    VectorTargetPosition = 30,
    Radar = 31,
    SetItemCombineLock = 32,
    Continue = 33,
    VectorTargetCanceled = 34,
    CastRiverPaint = 35,
    PregameAdjustItemAssignment = 36,
    DropItemAtFountain = 37,
    TakeItemFromNeutralItemStash = 38,
    MoveRelative = 39,
    CastToggleAlt = 40,
    ConsumeItem = 41,
    SetItemMarkForSell = 42,
    /// Observed in replays for lanterns, Twin Gates, and outposts.
    Interact = 43,
}

const _: () = assert!(Code::Interact as u8 == 43);

impl Code {
    /// All 44 `dotaunitorder_t` codes in numeric order `0..=43`.
    pub const ALL: [Self; 44] = [
        Self::None,
        Self::MoveToPosition,
        Self::MoveToTarget,
        Self::AttackMove,
        Self::AttackTarget,
        Self::CastPosition,
        Self::CastTarget,
        Self::CastTargetTree,
        Self::CastNoTarget,
        Self::CastToggle,
        Self::HoldPosition,
        Self::TrainAbility,
        Self::DropItem,
        Self::GiveItem,
        Self::PickupItem,
        Self::PickupRune,
        Self::PurchaseItem,
        Self::SellItem,
        Self::DisassembleItem,
        Self::MoveItem,
        Self::CastToggleAuto,
        Self::Stop,
        Self::Taunt,
        Self::Buyback,
        Self::Glyph,
        Self::EjectItemFromStash,
        Self::CastRune,
        Self::PingAbility,
        Self::MoveToDirection,
        Self::Patrol,
        Self::VectorTargetPosition,
        Self::Radar,
        Self::SetItemCombineLock,
        Self::Continue,
        Self::VectorTargetCanceled,
        Self::CastRiverPaint,
        Self::PregameAdjustItemAssignment,
        Self::DropItemAtFountain,
        Self::TakeItemFromNeutralItemStash,
        Self::MoveRelative,
        Self::CastToggleAlt,
        Self::ConsumeItem,
        Self::SetItemMarkForSell,
        Self::Interact,
    ];

    /// Converts a raw `u8` opcode (`0..=43`) into a [`Code`].
    #[must_use]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::MoveToPosition),
            2 => Some(Self::MoveToTarget),
            3 => Some(Self::AttackMove),
            4 => Some(Self::AttackTarget),
            5 => Some(Self::CastPosition),
            6 => Some(Self::CastTarget),
            7 => Some(Self::CastTargetTree),
            8 => Some(Self::CastNoTarget),
            9 => Some(Self::CastToggle),
            10 => Some(Self::HoldPosition),
            11 => Some(Self::TrainAbility),
            12 => Some(Self::DropItem),
            13 => Some(Self::GiveItem),
            14 => Some(Self::PickupItem),
            15 => Some(Self::PickupRune),
            16 => Some(Self::PurchaseItem),
            17 => Some(Self::SellItem),
            18 => Some(Self::DisassembleItem),
            19 => Some(Self::MoveItem),
            20 => Some(Self::CastToggleAuto),
            21 => Some(Self::Stop),
            22 => Some(Self::Taunt),
            23 => Some(Self::Buyback),
            24 => Some(Self::Glyph),
            25 => Some(Self::EjectItemFromStash),
            26 => Some(Self::CastRune),
            27 => Some(Self::PingAbility),
            28 => Some(Self::MoveToDirection),
            29 => Some(Self::Patrol),
            30 => Some(Self::VectorTargetPosition),
            31 => Some(Self::Radar),
            32 => Some(Self::SetItemCombineLock),
            33 => Some(Self::Continue),
            34 => Some(Self::VectorTargetCanceled),
            35 => Some(Self::CastRiverPaint),
            36 => Some(Self::PregameAdjustItemAssignment),
            37 => Some(Self::DropItemAtFountain),
            38 => Some(Self::TakeItemFromNeutralItemStash),
            39 => Some(Self::MoveRelative),
            40 => Some(Self::CastToggleAlt),
            41 => Some(Self::ConsumeItem),
            42 => Some(Self::SetItemMarkForSell),
            43 => Some(Self::Interact),
            _ => None,
        }
    }

    /// Converts a raw `i32` protobuf/VScript `dotaunitorder_t` value into a [`Code`].
    #[must_use]
    pub const fn from_i32(raw: i32) -> Option<Self> {
        if raw >= 0 && raw <= Self::Interact as i32 {
            Self::from_u8(raw as u8)
        } else {
            None
        }
    }

    /// Numeric `dotaunitorder_t` discriminant as `u8`.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Numeric `dotaunitorder_t` discriminant as `i32`.
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }

    /// Canonical short name without the `DOTA_UNIT_ORDER_` prefix (e.g. `"MOVE_TO_POSITION"`).
    #[must_use]
    pub const fn dota_name(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::MoveToPosition => "MOVE_TO_POSITION",
            Self::MoveToTarget => "MOVE_TO_TARGET",
            Self::AttackMove => "ATTACK_MOVE",
            Self::AttackTarget => "ATTACK_TARGET",
            Self::CastPosition => "CAST_POSITION",
            Self::CastTarget => "CAST_TARGET",
            Self::CastTargetTree => "CAST_TARGET_TREE",
            Self::CastNoTarget => "CAST_NO_TARGET",
            Self::CastToggle => "CAST_TOGGLE",
            Self::HoldPosition => "HOLD_POSITION",
            Self::TrainAbility => "TRAIN_ABILITY",
            Self::DropItem => "DROP_ITEM",
            Self::GiveItem => "GIVE_ITEM",
            Self::PickupItem => "PICKUP_ITEM",
            Self::PickupRune => "PICKUP_RUNE",
            Self::PurchaseItem => "PURCHASE_ITEM",
            Self::SellItem => "SELL_ITEM",
            Self::DisassembleItem => "DISASSEMBLE_ITEM",
            Self::MoveItem => "MOVE_ITEM",
            Self::CastToggleAuto => "CAST_TOGGLE_AUTO",
            Self::Stop => "STOP",
            Self::Taunt => "TAUNT",
            Self::Buyback => "BUYBACK",
            Self::Glyph => "GLYPH",
            Self::EjectItemFromStash => "EJECT_ITEM_FROM_STASH",
            Self::CastRune => "CAST_RUNE",
            Self::PingAbility => "PING_ABILITY",
            Self::MoveToDirection => "MOVE_TO_DIRECTION",
            Self::Patrol => "PATROL",
            Self::VectorTargetPosition => "VECTOR_TARGET_POSITION",
            Self::Radar => "RADAR",
            Self::SetItemCombineLock => "SET_ITEM_COMBINE_LOCK",
            Self::Continue => "CONTINUE",
            Self::VectorTargetCanceled => "VECTOR_TARGET_CANCELED",
            Self::CastRiverPaint => "CAST_RIVER_PAINT",
            Self::PregameAdjustItemAssignment => "PREGAME_ADJUST_ITEM_ASSIGNMENT",
            Self::DropItemAtFountain => "DROP_ITEM_AT_FOUNTAIN",
            Self::TakeItemFromNeutralItemStash => "TAKE_ITEM_FROM_NEUTRAL_ITEM_STASH",
            Self::MoveRelative => "MOVE_RELATIVE",
            Self::CastToggleAlt => "CAST_TOGGLE_ALT",
            Self::ConsumeItem => "CONSUME_ITEM",
            Self::SetItemMarkForSell => "SET_ITEM_MARK_FOR_SELL",
            Self::Interact => "INTERACT",
        }
    }

    /// Full Dota 7.42a VScript enum constant name (e.g. `"DOTA_UNIT_ORDER_MOVE_TO_POSITION"`).
    #[must_use]
    pub const fn vscript_const(self) -> &'static str {
        match self {
            Self::None => "DOTA_UNIT_ORDER_NONE",
            Self::MoveToPosition => "DOTA_UNIT_ORDER_MOVE_TO_POSITION",
            Self::MoveToTarget => "DOTA_UNIT_ORDER_MOVE_TO_TARGET",
            Self::AttackMove => "DOTA_UNIT_ORDER_ATTACK_MOVE",
            Self::AttackTarget => "DOTA_UNIT_ORDER_ATTACK_TARGET",
            Self::CastPosition => "DOTA_UNIT_ORDER_CAST_POSITION",
            Self::CastTarget => "DOTA_UNIT_ORDER_CAST_TARGET",
            Self::CastTargetTree => "DOTA_UNIT_ORDER_CAST_TARGET_TREE",
            Self::CastNoTarget => "DOTA_UNIT_ORDER_CAST_NO_TARGET",
            Self::CastToggle => "DOTA_UNIT_ORDER_CAST_TOGGLE",
            Self::HoldPosition => "DOTA_UNIT_ORDER_HOLD_POSITION",
            Self::TrainAbility => "DOTA_UNIT_ORDER_TRAIN_ABILITY",
            Self::DropItem => "DOTA_UNIT_ORDER_DROP_ITEM",
            Self::GiveItem => "DOTA_UNIT_ORDER_GIVE_ITEM",
            Self::PickupItem => "DOTA_UNIT_ORDER_PICKUP_ITEM",
            Self::PickupRune => "DOTA_UNIT_ORDER_PICKUP_RUNE",
            Self::PurchaseItem => "DOTA_UNIT_ORDER_PURCHASE_ITEM",
            Self::SellItem => "DOTA_UNIT_ORDER_SELL_ITEM",
            Self::DisassembleItem => "DOTA_UNIT_ORDER_DISASSEMBLE_ITEM",
            Self::MoveItem => "DOTA_UNIT_ORDER_MOVE_ITEM",
            Self::CastToggleAuto => "DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO",
            Self::Stop => "DOTA_UNIT_ORDER_STOP",
            Self::Taunt => "DOTA_UNIT_ORDER_TAUNT",
            Self::Buyback => "DOTA_UNIT_ORDER_BUYBACK",
            Self::Glyph => "DOTA_UNIT_ORDER_GLYPH",
            Self::EjectItemFromStash => "DOTA_UNIT_ORDER_EJECT_ITEM_FROM_STASH",
            Self::CastRune => "DOTA_UNIT_ORDER_CAST_RUNE",
            Self::PingAbility => "DOTA_UNIT_ORDER_PING_ABILITY",
            Self::MoveToDirection => "DOTA_UNIT_ORDER_MOVE_TO_DIRECTION",
            Self::Patrol => "DOTA_UNIT_ORDER_PATROL",
            Self::VectorTargetPosition => "DOTA_UNIT_ORDER_VECTOR_TARGET_POSITION",
            Self::Radar => "DOTA_UNIT_ORDER_RADAR",
            Self::SetItemCombineLock => "DOTA_UNIT_ORDER_SET_ITEM_COMBINE_LOCK",
            Self::Continue => "DOTA_UNIT_ORDER_CONTINUE",
            Self::VectorTargetCanceled => "DOTA_UNIT_ORDER_VECTOR_TARGET_CANCELED",
            Self::CastRiverPaint => "DOTA_UNIT_ORDER_CAST_RIVER_PAINT",
            Self::PregameAdjustItemAssignment => "DOTA_UNIT_ORDER_PREGAME_ADJUST_ITEM_ASSIGNMENT",
            Self::DropItemAtFountain => "DOTA_UNIT_ORDER_DROP_ITEM_AT_FOUNTAIN",
            Self::TakeItemFromNeutralItemStash => {
                "DOTA_UNIT_ORDER_TAKE_ITEM_FROM_NEUTRAL_ITEM_STASH"
            }
            Self::MoveRelative => "DOTA_UNIT_ORDER_MOVE_RELATIVE",
            Self::CastToggleAlt => "DOTA_UNIT_ORDER_CAST_TOGGLE_ALT",
            Self::ConsumeItem => "DOTA_UNIT_ORDER_CONSUME_ITEM",
            Self::SetItemMarkForSell => "DOTA_UNIT_ORDER_SET_ITEM_MARK_FOR_SELL",
            Self::Interact => "DOTA_UNIT_ORDER_INTERACT",
        }
    }
}

impl TryFrom<u8> for Code {
    type Error = InvalidOrderCode;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::from_u8(value).ok_or(InvalidOrderCode(i32::from(value)))
    }
}

impl TryFrom<i32> for Code {
    type Error = InvalidOrderCode;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        Self::from_i32(value).ok_or(InvalidOrderCode(value))
    }
}

impl From<Code> for u8 {
    fn from(code: Code) -> Self {
        code.as_u8()
    }
}

impl From<Code> for i32 {
    fn from(code: Code) -> Self {
        code.as_i32()
    }
}

/// Target payload carried by a [`DotaOrder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Aimed {
    Nothing,
    At(Vec2),
    Unit(Handle),
    Tree(u32),
    Number(u8),
}

/// Neutral wire representation of a Dota 7.42a unit or seat order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DotaOrder {
    pub code: Code,
    pub aim: Aimed,
    pub what: Option<Handle>,
    pub item_id: Option<i32>,
    pub queue: bool,
}

/// Logical HUD button mapped to a Dota ability/item/talent entity handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Ability(AbilitySlot),
    Item(ItemSlot),
    Talent(TalentSlot),
    Attributes,
}

/// How an untargeted (`Target::None`) button is pressed in Dota 7.42a.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Press {
    Cast,
    Toggle,
}

/// Returns whether an ability with `behavior` uses `Code::CastToggleAlt` rather than
/// `Code::CastToggleAuto` when toggling its alternate/autocast state.
///
/// `Behavior::AUTOCAST` is checked strictly before `Behavior::ALT_CASTABLE` so auto-cast attack
/// modifiers (such as `slark_saltwater_shiv` and `viper_poison_attack`) emit
/// [`Code::CastToggleAuto`], while true alt-cast abilities (such as `hoodwink_acorn_shot` and
/// Shard `elder_titan_echo_stomp`) emit [`Code::CastToggleAlt`].
#[must_use]
pub const fn is_alt_cast_behavior(behavior: Behavior) -> bool {
    if behavior.has(Behavior::AUTOCAST) {
        false
    } else {
        behavior.has(Behavior::ALT_CASTABLE)
    }
}

/// Returns [`Press::Toggle`] when `behavior` carries `Behavior::TOGGLE`, else [`Press::Cast`].
#[must_use]
pub const fn press_for_behavior(behavior: Behavior) -> Press {
    if behavior.has(Behavior::TOGGLE) {
        Press::Toggle
    } else {
        Press::Cast
    }
}

/// Bidirectional lookup table supplied by a live match, replay decoder, or test harness.
pub trait Names {
    fn handle(&self, id: EntityId) -> Option<Handle>;
    fn id(&self, unit: Handle) -> Option<EntityId>;
    fn button(&self, button: Button) -> Option<Handle>;
    fn pressed(&self, what: Handle) -> Option<Button>;
    /// Whether `button` can target trees via [`Code::CastTargetTree`] (e.g., Quelling Blade,
    /// Tango, Tiny Tree Grab, Monkey King Tree Dance). Point-only abilities and items (such as
    /// Timber Chain) must return `false` so casting at a tree's coordinates emits
    /// [`Code::CastPosition`], never [`Code::CastTargetTree`].
    fn targets_trees(&self, button: Button) -> bool;
    fn tree_at(&self, at: Vec2) -> Option<u32>;
    fn tree(&self, tree: u32) -> Option<Vec2>;
    fn sold_as(&self, item: ItemId) -> Option<i32>;
    fn sold(&self, valve: i32) -> Option<ItemId>;
    /// Whether pressing `button` with `Target::None` emits `CastToggle` or `CastNoTarget`.
    fn press(&self, button: Button) -> Press;
    /// Whether `Order::ToggleAuto { slot }` emits `CastToggleAlt` (`true`) instead of
    /// `CastToggleAuto` (`false`). Implementations must check `AUTOCAST` before `ALT_CASTABLE`
    /// (see [`is_alt_cast_behavior`]).
    fn alternates(&self, slot: AbilitySlot) -> bool;
    /// Whether `slot` holds a Ward Dispenser (`item_ward_dispenser`).
    fn dispenses(&self, slot: ItemSlot) -> bool;
    /// Whether `id` is a ground rune entity (`PickupRune` vs `PickupItem`).
    fn is_rune(&self, id: EntityId) -> bool;
    /// Item slot currently holding Eldwurm's Edda, if any.
    fn edda(&self) -> Option<ItemSlot>;
}

/// Explicit reason an order cannot be translated cleanly to the other side.
///
/// Unmappable orders are always reported by name and never silently downgraded or dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unmapped {
    /// Entity handle could not be resolved to the other side.
    MissingHandle,
    /// Ability, item, talent, or attribute-bonus button could not be resolved.
    MissingButton,
    /// Shop item ID or Eldwurm's Edda slot could not be resolved.
    MissingItem,
    /// Tree ID or tree world position could not be resolved.
    MissingTree,
    /// Script-issued vector casts ignore their target endpoint in Dota 7029 (always aiming at map origin).
    VectorCast,
    /// Dota has a single queue bit (`Now` vs `Append`); `QueueMode::ReplaceQueued` has no wire equivalent.
    ReplaceQueued,
    /// Panorama UI-only neutral crafting (`Order::CraftNeutral`) has no `dotaunitorder_t` code.
    NeutralCraft,
    /// Panorama UI-only Aghanim's upgrade choice (`Order::ChooseUpgrade`) has no `dotaunitorder_t` code.
    UpgradeChoice,
    /// `Order::Put { target: PutTarget::None, .. }` ("underfoot") has no single Dota order that
    /// works away from fountain (`DropItemAtFountain` is ignored elsewhere); pass `PutTarget::Pos`.
    DropUnderfoot,
    /// `Order::SwitchWard` requires a Ward Dispenser slot (`Names::dispenses`); sending
    /// `CastToggle` on any other item would toggle that item instead.
    NotWardDispenser,
    /// `Order::Use { target: Target::None, .. }` on a Ward Dispenser cannot be distinguished from
    /// `Order::SwitchWard` on the wire; send `Order::SwitchWard` or supply a ground/unit target.
    UntargetedWardDispenser,
    /// A valid `dotaunitorder_t` code with no unit-order (or seat-order) counterpart here.
    UnsupportedDotaOrder(Code),
    /// A `dotaunitorder_t` code whose target/payload shape is missing or incompatible.
    MalformedDotaOrder(Code),
}

impl fmt::Display for Unmapped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHandle => f.write_str("unmapped entity handle"),
            Self::MissingButton => f.write_str("unmapped ability/item/talent button"),
            Self::MissingItem => f.write_str("unmapped item id or Edda slot"),
            Self::MissingTree => f.write_str("unmapped tree id or tree position"),
            Self::VectorCast => {
                f.write_str("vector cast cannot be encoded to a single Dota script order")
            }
            Self::ReplaceQueued => f.write_str("QueueMode::ReplaceQueued has no Dota wire bit"),
            Self::NeutralCraft => f.write_str("Order::CraftNeutral is a Panorama UI-only action"),
            Self::UpgradeChoice => f.write_str("Order::ChooseUpgrade is a Panorama UI-only action"),
            Self::DropUnderfoot => f.write_str(
                "Order::Put with PutTarget::None has no standalone Dota order away from fountain",
            ),
            Self::NotWardDispenser => {
                f.write_str("Order::SwitchWard requires a slot holding a Ward Dispenser")
            }
            Self::UntargetedWardDispenser => f.write_str(
                "Order::Use with Target::None on a Ward Dispenser is ambiguous with SwitchWard",
            ),
            Self::UnsupportedDotaOrder(code) => {
                write!(f, "unsupported dotaunitorder_t code: {}", code.dota_name())
            }
            Self::MalformedDotaOrder(code) => {
                write!(
                    f,
                    "malformed payload for dotaunitorder_t code: {}",
                    code.dota_name()
                )
            }
        }
    }
}

impl std::error::Error for Unmapped {}

/// Encodes a `dotaoss_proto::Order` + `QueueMode` into a Dota 7.42a [`DotaOrder`].
pub fn encode(order: &Order, queue: QueueMode, by: &impl Names) -> Result<DotaOrder, Unmapped> {
    use Unmapped::{
        DropUnderfoot, MissingButton, MissingHandle, MissingItem, NeutralCraft, NotWardDispenser,
        ReplaceQueued, UntargetedWardDispenser, UpgradeChoice, VectorCast,
    };

    let queue = match queue {
        QueueMode::Now => false,
        QueueMode::Append => true,
        QueueMode::ReplaceQueued => return Err(ReplaceQueued),
    };
    let plain = |code, aim, what| DotaOrder {
        code,
        aim,
        what,
        item_id: None,
        queue,
    };
    let unit = |id| by.handle(id).map(Aimed::Unit).ok_or(MissingHandle);
    let press = |button| by.button(button).map(Some).ok_or(MissingButton);
    let cast = |button: Button, target: Target| -> Result<DotaOrder, Unmapped> {
        let what = press(button)?;
        Ok(match target {
            Target::None => plain(
                match by.press(button) {
                    Press::Toggle => Code::CastToggle,
                    Press::Cast => Code::CastNoTarget,
                },
                Aimed::Nothing,
                what,
            ),
            Target::Pos(at) => {
                if by.targets_trees(button)
                    && let Some(tree) = by.tree_at(at)
                {
                    plain(Code::CastTargetTree, Aimed::Tree(tree), what)
                } else {
                    plain(Code::CastPosition, Aimed::At(at), what)
                }
            }
            Target::Unit(id) => plain(Code::CastTarget, unit(id)?, what),
            Target::Vector { .. } | Target::VectorUnit { .. } => return Err(VectorCast),
        })
    };
    let item = |slot| press(Button::Item(slot));
    let ability = |slot| press(Button::Ability(slot));

    Ok(match *order {
        Order::Move {
            target: NavTarget::None,
        } => plain(Code::Stop, Aimed::Nothing, None),
        Order::Move {
            target: NavTarget::Pos(at),
        } => plain(Code::MoveToPosition, Aimed::At(at), None),
        Order::Move {
            target: NavTarget::Unit(id),
        } => plain(Code::MoveToTarget, unit(id)?, None),
        Order::Attack {
            target: AttackTarget::None,
        } => plain(Code::HoldPosition, Aimed::Nothing, None),
        Order::Attack {
            target: AttackTarget::Pos(at),
        } => plain(Code::AttackMove, Aimed::At(at), None),
        Order::Attack {
            target: AttackTarget::Unit(id),
        } => plain(Code::AttackTarget, unit(id)?, None),
        Order::Cast { slot, target } => cast(Button::Ability(slot), target)?,
        Order::Use { slot, target } => {
            if target == Target::None && by.dispenses(slot) {
                return Err(UntargetedWardDispenser);
            }
            cast(Button::Item(slot), target)?
        }
        Order::Put {
            slot,
            target: PutTarget::Pos(at),
        } => plain(Code::DropItem, Aimed::At(at), item(slot)?),
        Order::Put {
            slot,
            target: PutTarget::Unit(id),
        } => plain(Code::GiveItem, unit(id)?, item(slot)?),
        Order::Put {
            target: PutTarget::None,
            ..
        } => return Err(DropUnderfoot),
        Order::Take { target } => plain(
            if by.is_rune(target.entity()) {
                Code::PickupRune
            } else {
                Code::PickupItem
            },
            unit(target.entity())?,
            None,
        ),
        Order::Buy { item } => DotaOrder {
            item_id: Some(by.sold_as(item).ok_or(MissingItem)?),
            ..plain(Code::PurchaseItem, Aimed::Nothing, None)
        },
        Order::Sell { slot } => plain(Code::SellItem, Aimed::Nothing, item(slot)?),
        Order::Swap { from, to } => plain(Code::MoveItem, Aimed::Number(to.index()), item(from)?),
        Order::Learn { slot } => plain(Code::TrainAbility, Aimed::Nothing, ability(slot)?),
        Order::LearnTalent { talent } => plain(
            Code::TrainAbility,
            Aimed::Nothing,
            press(Button::Talent(talent))?,
        ),
        Order::LearnAttributeBonus => plain(
            Code::TrainAbility,
            Aimed::Nothing,
            press(Button::Attributes)?,
        ),
        Order::SwitchWard { slot } => {
            if !by.dispenses(slot) {
                return Err(NotWardDispenser);
            }
            plain(Code::CastToggle, Aimed::Nothing, item(slot)?)
        }
        Order::MoveDirection { toward } => plain(Code::MoveToDirection, Aimed::At(toward), None),
        Order::Disassemble { slot } => plain(Code::DisassembleItem, Aimed::Nothing, item(slot)?),
        Order::SetCombineLock { slot, locked } => plain(
            Code::SetItemCombineLock,
            Aimed::Number(u8::from(locked)),
            item(slot)?,
        ),
        Order::ToggleAuto { slot } => plain(
            if by.alternates(slot) {
                Code::CastToggleAlt
            } else {
                Code::CastToggleAuto
            },
            Aimed::Nothing,
            ability(slot)?,
        ),
        Order::ConsumeEdda { slot } => plain(
            Code::ConsumeItem,
            Aimed::Unit(by.button(Button::Ability(slot)).ok_or(MissingButton)?),
            item(by.edda().ok_or(MissingItem)?)?,
        ),
        Order::Patrol { to } => plain(Code::Patrol, Aimed::At(to), None),
        Order::CraftNeutral { .. } => return Err(NeutralCraft),
        Order::ChooseUpgrade { .. } => return Err(UpgradeChoice),
    })
}

/// Decodes a Dota 7.42a [`DotaOrder`] into a `dotaoss_proto::Order` + `QueueMode`.
///
/// `end` is the staged endpoint from a preceding `Code::VectorTargetPosition` packet paired by
/// the caller (such as a replay stream reader).
pub fn decode(
    order: &DotaOrder,
    end: Option<Vec2>,
    by: &impl Names,
) -> Result<(Order, QueueMode), Unmapped> {
    use Unmapped::{
        MalformedDotaOrder, MissingButton, MissingHandle, MissingItem, MissingTree,
        UnsupportedDotaOrder,
    };

    let unit = || match order.aim {
        Aimed::Unit(handle) => by.id(handle).ok_or(MissingHandle),
        _ => Err(MalformedDotaOrder(order.code)),
    };
    let spot = || match order.aim {
        Aimed::At(at) => Ok(at),
        _ => Err(MalformedDotaOrder(order.code)),
    };
    let button = || {
        order
            .what
            .and_then(|what| by.pressed(what))
            .ok_or(MissingButton)
    };
    let item = || match button()? {
        Button::Item(slot) => Ok(slot),
        Button::Ability(_) | Button::Talent(_) | Button::Attributes => Err(MissingButton),
    };
    let cast = |target| -> Result<Order, Unmapped> {
        Ok(match button()? {
            Button::Item(slot) if target == Target::None && by.dispenses(slot) => {
                Order::SwitchWard { slot }
            }
            Button::Item(slot) => Order::Use { slot, target },
            Button::Ability(slot) => Order::Cast { slot, target },
            Button::Talent(_) | Button::Attributes => return Err(MissingButton),
        })
    };

    let ours = match order.code {
        Code::Stop => Order::Move {
            target: NavTarget::None,
        },
        Code::MoveToPosition => Order::Move {
            target: NavTarget::Pos(spot()?),
        },
        Code::MoveToTarget | Code::Interact => Order::Move {
            target: NavTarget::Unit(unit()?),
        },
        Code::HoldPosition => Order::Attack {
            target: AttackTarget::None,
        },
        Code::AttackMove => Order::Attack {
            target: AttackTarget::Pos(spot()?),
        },
        Code::AttackTarget => Order::Attack {
            target: AttackTarget::Unit(unit()?),
        },
        Code::CastPosition => {
            let start = spot()?;
            cast(end.map_or(Target::Pos(start), |end| Target::Vector { start, end }))?
        }
        Code::CastTarget => {
            let unit = unit()?;
            cast(end.map_or(Target::Unit(unit), |end| Target::VectorUnit { unit, end }))?
        }
        Code::CastTargetTree => match order.aim {
            Aimed::Tree(tree) => cast(Target::Pos(by.tree(tree).ok_or(MissingTree)?))?,
            _ => return Err(MalformedDotaOrder(Code::CastTargetTree)),
        },
        Code::CastNoTarget | Code::CastRune | Code::CastToggle => cast(Target::None)?,
        Code::CastToggleAuto | Code::CastToggleAlt => match button()? {
            Button::Ability(slot) => Order::ToggleAuto { slot },
            Button::Item(slot) if by.dispenses(slot) => Order::SwitchWard { slot },
            Button::Item(slot) => Order::Use {
                slot,
                target: Target::None,
            },
            Button::Talent(_) | Button::Attributes => return Err(MissingButton),
        },
        Code::TrainAbility => match button()? {
            Button::Ability(slot) => Order::Learn { slot },
            Button::Talent(talent) => Order::LearnTalent { talent },
            Button::Attributes => Order::LearnAttributeBonus,
            Button::Item(_) => return Err(MissingButton),
        },
        Code::DropItem | Code::DropItemAtFountain => {
            let target = match order.aim {
                Aimed::Nothing => PutTarget::None,
                Aimed::At(at) => PutTarget::Pos(at),
                Aimed::Unit(_) | Aimed::Tree(_) | Aimed::Number(_) => {
                    return Err(MalformedDotaOrder(order.code));
                }
            };
            Order::Put {
                slot: item()?,
                target,
            }
        }
        Code::GiveItem => Order::Put {
            slot: item()?,
            target: PutTarget::Unit(unit()?),
        },
        Code::PickupItem | Code::PickupRune => Order::Take {
            target: TakeTarget::unit(unit()?),
        },
        Code::PurchaseItem => {
            let valve_id = order
                .item_id
                .ok_or(MalformedDotaOrder(Code::PurchaseItem))?;
            Order::Buy {
                item: by.sold(valve_id).ok_or(MissingItem)?,
            }
        }
        Code::SellItem => Order::Sell { slot: item()? },
        Code::DisassembleItem => Order::Disassemble { slot: item()? },
        Code::MoveItem => match order.aim {
            Aimed::Number(to) => Order::Swap {
                from: item()?,
                to: ItemSlot::new(to).ok_or(MissingButton)?,
            },
            _ => return Err(MalformedDotaOrder(Code::MoveItem)),
        },
        Code::SetItemCombineLock => match order.aim {
            Aimed::Number(on) => Order::SetCombineLock {
                slot: item()?,
                locked: on != 0,
            },
            _ => return Err(MalformedDotaOrder(Code::SetItemCombineLock)),
        },
        Code::ConsumeItem => {
            let consumed_slot = item()?;
            if Some(consumed_slot) == by.edda() {
                match order.aim {
                    Aimed::Unit(eaten) => match by.pressed(eaten) {
                        Some(Button::Ability(slot)) => Order::ConsumeEdda { slot },
                        _ => return Err(MissingButton),
                    },
                    Aimed::Number(index) => Order::ConsumeEdda {
                        slot: AbilitySlot::new(index).ok_or(MissingButton)?,
                    },
                    Aimed::Nothing | Aimed::At(_) | Aimed::Tree(_) => {
                        return Err(MalformedDotaOrder(Code::ConsumeItem));
                    }
                }
            } else {
                Order::Use {
                    slot: consumed_slot,
                    target: Target::None,
                }
            }
        }
        Code::MoveToDirection | Code::MoveRelative => Order::MoveDirection { toward: spot()? },
        Code::Patrol => Order::Patrol { to: spot()? },
        code @ (Code::None
        | Code::Taunt
        | Code::Buyback
        | Code::Glyph
        | Code::EjectItemFromStash
        | Code::PingAbility
        | Code::VectorTargetPosition
        | Code::Radar
        | Code::Continue
        | Code::VectorTargetCanceled
        | Code::CastRiverPaint
        | Code::PregameAdjustItemAssignment
        | Code::TakeItemFromNeutralItemStash
        | Code::SetItemMarkForSell) => return Err(UnsupportedDotaOrder(code)),
    };

    let queue = if order.queue {
        QueueMode::Append
    } else {
        QueueMode::Now
    };
    Ok((ours, queue))
}

/// Encodes a seat-level [`SeatOrder`] (`Glyph`, `Buyback`, `Scan`, `EjectFromStash`) into a
/// Dota 7.42a [`DotaOrder`].
pub fn encode_seat(order: &SeatOrder, by: &impl Names) -> Result<DotaOrder, Unmapped> {
    let plain = |code, aim, what| DotaOrder {
        code,
        aim,
        what,
        item_id: None,
        queue: false,
    };
    Ok(match *order {
        SeatOrder::Glyph => plain(Code::Glyph, Aimed::Nothing, None),
        SeatOrder::Buyback => plain(Code::Buyback, Aimed::Nothing, None),
        SeatOrder::Scan { at } => plain(Code::Radar, Aimed::At(Vec2::from(at)), None),
        SeatOrder::EjectFromStash { slot } => plain(
            Code::EjectItemFromStash,
            Aimed::Nothing,
            Some(
                by.button(Button::Item(slot.item_slot()))
                    .ok_or(Unmapped::MissingButton)?,
            ),
        ),
    })
}

/// Decodes a seat-level [`DotaOrder`] (`Glyph`, `Buyback`, `Radar`, `EjectItemFromStash`) into a
/// [`SeatOrder`].
pub fn decode_seat(order: &DotaOrder, by: &impl Names) -> Result<SeatOrder, Unmapped> {
    use Unmapped::{MalformedDotaOrder, MissingButton, UnsupportedDotaOrder};

    Ok(match order.code {
        Code::Glyph => SeatOrder::Glyph,
        Code::Buyback => SeatOrder::Buyback,
        Code::Radar => match order.aim {
            Aimed::At(at) => SeatOrder::Scan {
                at: MapPos::clamped(at),
            },
            _ => return Err(MalformedDotaOrder(Code::Radar)),
        },
        Code::EjectItemFromStash => match order.what.and_then(|what| by.pressed(what)) {
            Some(Button::Item(slot)) => SeatOrder::EjectFromStash {
                slot: StashSlot::from_item_slot(slot).ok_or(MissingButton)?,
            },
            _ => return Err(MissingButton),
        },
        code @ (Code::None
        | Code::MoveToPosition
        | Code::MoveToTarget
        | Code::AttackMove
        | Code::AttackTarget
        | Code::CastPosition
        | Code::CastTarget
        | Code::CastTargetTree
        | Code::CastNoTarget
        | Code::CastToggle
        | Code::HoldPosition
        | Code::TrainAbility
        | Code::DropItem
        | Code::GiveItem
        | Code::PickupItem
        | Code::PickupRune
        | Code::PurchaseItem
        | Code::SellItem
        | Code::DisassembleItem
        | Code::MoveItem
        | Code::CastToggleAuto
        | Code::Stop
        | Code::Taunt
        | Code::CastRune
        | Code::PingAbility
        | Code::MoveToDirection
        | Code::Patrol
        | Code::VectorTargetPosition
        | Code::SetItemCombineLock
        | Code::Continue
        | Code::VectorTargetCanceled
        | Code::CastRiverPaint
        | Code::PregameAdjustItemAssignment
        | Code::DropItemAtFountain
        | Code::TakeItemFromNeutralItemStash
        | Code::MoveRelative
        | Code::CastToggleAlt
        | Code::ConsumeItem
        | Code::SetItemMarkForSell
        | Code::Interact) => return Err(UnsupportedDotaOrder(code)),
    })
}

#[cfg(test)]
mod tests {
    use core::num::NonZeroU8;
    use std::collections::BTreeSet;

    use dotaoss_proto::{ArtifactIndex, EnchantmentIndex, UpgradeKind};

    use super::*;

    /// Deterministic test arena with a tree at `(64, 64)`, a rune entity, a tree-targeting
    /// ability/item, a Ward Dispenser in slot 4, an Eldwurm's Edda in slot 5, toggleable
    /// abilities/items, and an alt-cast slot.
    struct Field;

    const DISPENSER: ItemSlot = ItemSlot::of::<4>();
    const EDDA: ItemSlot = ItemSlot::of::<5>();
    const TREE_ABILITY: AbilitySlot = AbilitySlot::of::<1>();
    const TREE_ITEM: ItemSlot = ItemSlot::of::<2>();
    const RUNE_INDEX: u32 = 3;
    const TREE_ID: u32 = 7;

    fn tree_pos() -> Vec2 {
        Vec2::from_ints(64, 64)
    }

    fn number(id: EntityId) -> u32 {
        (id.index() << 8) | (id.generation() & 0xff)
    }

    impl Names for Field {
        fn handle(&self, id: EntityId) -> Option<Handle> {
            Some(Handle(number(id)))
        }

        fn id(&self, unit: Handle) -> Option<EntityId> {
            units().find(|id| number(*id) == unit.0)
        }

        fn button(&self, button: Button) -> Option<Handle> {
            Some(Handle(match button {
                Button::Ability(slot) => 1_000_000 + u32::from(slot.index()),
                Button::Item(slot) => 2_000_000 + u32::from(slot.index()),
                Button::Talent(slot) => 3_000_000 + u32::from(slot.index()),
                Button::Attributes => 4_000_000,
            }))
        }

        fn pressed(&self, what: Handle) -> Option<Button> {
            let at = u8::try_from(what.0 % 1_000_000).ok()?;
            match what.0 / 1_000_000 {
                1 => AbilitySlot::new(at).map(Button::Ability),
                2 => ItemSlot::new(at).map(Button::Item),
                3 => TalentSlot::new(at).map(Button::Talent),
                4 => (at == 0).then_some(Button::Attributes),
                _ => None,
            }
        }

        fn targets_trees(&self, button: Button) -> bool {
            matches!(
                button,
                Button::Ability(TREE_ABILITY) | Button::Item(TREE_ITEM)
            )
        }

        fn tree_at(&self, at: Vec2) -> Option<u32> {
            (at == tree_pos()).then_some(TREE_ID)
        }

        fn tree(&self, tree: u32) -> Option<Vec2> {
            (tree == TREE_ID).then(tree_pos)
        }

        fn sold_as(&self, item: ItemId) -> Option<i32> {
            (item.0 < 900).then(|| i32::from(item.0) + 10)
        }

        fn sold(&self, valve: i32) -> Option<ItemId> {
            u16::try_from(valve - 10)
                .ok()
                .filter(|&raw| raw < 900)
                .map(ItemId)
        }

        fn press(&self, button: Button) -> Press {
            match button {
                Button::Ability(slot) if slot.index() % 3 == 0 => Press::Toggle,
                Button::Item(slot) if slot.index() % 2 == 1 => Press::Toggle,
                _ => Press::Cast,
            }
        }

        fn alternates(&self, slot: AbilitySlot) -> bool {
            slot.index() == 2
        }

        fn dispenses(&self, slot: ItemSlot) -> bool {
            slot == DISPENSER
        }

        fn is_rune(&self, id: EntityId) -> bool {
            id.index() == RUNE_INDEX
        }

        fn edda(&self) -> Option<ItemSlot> {
            Some(EDDA)
        }
    }

    fn units() -> impl Iterator<Item = EntityId> {
        (1..6).flat_map(|index| [EntityId::new(index, 1), EntityId::new(index, 2)])
    }

    fn abilities() -> impl Iterator<Item = AbilitySlot> {
        (0..u8::MAX).map_while(AbilitySlot::new)
    }

    fn items() -> impl Iterator<Item = ItemSlot> {
        (0..u8::MAX).map_while(ItemSlot::new)
    }

    fn spots() -> [Vec2; 4] {
        [
            Vec2::from_ints(0, 0),
            tree_pos(),
            Vec2::from_ints(8_000, 12_000),
            Vec2::from_ints(16_384, 1),
        ]
    }

    fn targets() -> Vec<Target> {
        let mut all = vec![Target::None];
        all.extend(spots().map(Target::Pos));
        all.extend(units().map(Target::Unit));
        all
    }

    /// Every `Order` variant across every slot, every target kind, and 900 shop items — with zero
    /// silent filters hiding unencodable combinations.
    fn all_orders() -> Vec<Order> {
        let mut all = vec![
            Order::Move {
                target: NavTarget::None,
            },
            Order::Attack {
                target: AttackTarget::None,
            },
            Order::LearnAttributeBonus,
            Order::CraftNeutral {
                artifact: ArtifactIndex::new(0).expect("artifact"),
                enchantment: EnchantmentIndex::new(0).expect("enchantment"),
            },
            Order::ChooseUpgrade {
                upgrade: UpgradeKind::Scepter,
                option: NonZeroU8::MIN,
            },
        ];
        for at in spots() {
            all.extend([
                Order::Move {
                    target: NavTarget::Pos(at),
                },
                Order::Attack {
                    target: AttackTarget::Pos(at),
                },
                Order::MoveDirection { toward: at },
                Order::Patrol { to: at },
            ]);
        }
        for id in units() {
            all.extend([
                Order::Move {
                    target: NavTarget::Unit(id),
                },
                Order::Attack {
                    target: AttackTarget::Unit(id),
                },
                Order::Take {
                    target: TakeTarget::unit(id),
                },
            ]);
        }
        for slot in abilities() {
            all.extend(
                targets()
                    .into_iter()
                    .map(|target| Order::Cast { slot, target }),
            );
            all.extend([
                Order::Learn { slot },
                Order::ToggleAuto { slot },
                Order::ConsumeEdda { slot },
            ]);
        }
        for slot in items() {
            all.extend(
                targets()
                    .into_iter()
                    .map(|target| Order::Use { slot, target }),
            );
            all.extend(spots().map(|at| Order::Put {
                slot,
                target: PutTarget::Pos(at),
            }));
            all.extend(units().map(|id| Order::Put {
                slot,
                target: PutTarget::Unit(id),
            }));
            all.extend(items().map(|to| Order::Swap { from: slot, to }));
            all.extend([
                Order::Put {
                    slot,
                    target: PutTarget::None,
                },
                Order::Sell { slot },
                Order::Disassemble { slot },
                Order::SwitchWard { slot },
            ]);
            all.extend([true, false].map(|locked| Order::SetCombineLock { slot, locked }));
        }
        all.extend(
            (0..TalentSlot::COUNT)
                .filter_map(TalentSlot::new)
                .map(|talent| Order::LearnTalent { talent }),
        );
        all.extend((0..900).map(|item| Order::Buy { item: ItemId(item) }));
        all
    }

    const ALL_ORDER_TAGS: [&str; 21] = [
        "Move",
        "Attack",
        "Cast",
        "Use",
        "Put",
        "Take",
        "Buy",
        "Sell",
        "Swap",
        "Learn",
        "LearnTalent",
        "LearnAttributeBonus",
        "SwitchWard",
        "MoveDirection",
        "Disassemble",
        "SetCombineLock",
        "ToggleAuto",
        "ConsumeEdda",
        "Patrol",
        "CraftNeutral",
        "ChooseUpgrade",
    ];

    /// Exhaustive compile-time + runtime guard: adding a new `Order` variant fails to compile here,
    /// and omitting it from `all_orders()` fails the `ALL_ORDER_TAGS` set assertion.
    fn order_tag(order: &Order) -> &'static str {
        match order {
            Order::Move { .. } => "Move",
            Order::Attack { .. } => "Attack",
            Order::Cast { .. } => "Cast",
            Order::Use { .. } => "Use",
            Order::Put { .. } => "Put",
            Order::Take { .. } => "Take",
            Order::Buy { .. } => "Buy",
            Order::Sell { .. } => "Sell",
            Order::Swap { .. } => "Swap",
            Order::Learn { .. } => "Learn",
            Order::LearnTalent { .. } => "LearnTalent",
            Order::LearnAttributeBonus => "LearnAttributeBonus",
            Order::SwitchWard { .. } => "SwitchWard",
            Order::MoveDirection { .. } => "MoveDirection",
            Order::Disassemble { .. } => "Disassemble",
            Order::SetCombineLock { .. } => "SetCombineLock",
            Order::ToggleAuto { .. } => "ToggleAuto",
            Order::ConsumeEdda { .. } => "ConsumeEdda",
            Order::Patrol { .. } => "Patrol",
            Order::CraftNeutral { .. } => "CraftNeutral",
            Order::ChooseUpgrade { .. } => "ChooseUpgrade",
        }
    }

    fn expected_unmapped(order: &Order) -> Option<Unmapped> {
        match *order {
            Order::Put {
                target: PutTarget::None,
                ..
            } => Some(Unmapped::DropUnderfoot),
            Order::SwitchWard { slot } if slot != DISPENSER => Some(Unmapped::NotWardDispenser),
            Order::Use {
                slot: DISPENSER,
                target: Target::None,
            } => Some(Unmapped::UntargetedWardDispenser),
            Order::Cast {
                target: Target::Vector { .. } | Target::VectorUnit { .. },
                ..
            }
            | Order::Use {
                target: Target::Vector { .. } | Target::VectorUnit { .. },
                ..
            } => Some(Unmapped::VectorCast),
            Order::CraftNeutral { .. } => Some(Unmapped::NeutralCraft),
            Order::ChooseUpgrade { .. } => Some(Unmapped::UpgradeChoice),
            _ => None,
        }
    }

    #[test]
    fn code_table_covers_all_44_dotaunitorder_values_bijectively() {
        assert_eq!(Code::ALL.len(), 44);
        for (expected, &code) in Code::ALL.iter().enumerate() {
            assert_eq!(usize::from(code.as_u8()), expected);
            assert_eq!(code.as_i32(), expected as i32);
            assert_eq!(Code::from_u8(expected as u8), Some(code));
            assert_eq!(Code::from_i32(expected as i32), Some(code));
            assert_eq!(Code::try_from(expected as u8), Ok(code));
            assert_eq!(Code::try_from(expected as i32), Ok(code));
            assert_eq!(u8::from(code), expected as u8);
            assert_eq!(i32::from(code), expected as i32);
            assert_eq!(
                code.vscript_const(),
                format!("DOTA_UNIT_ORDER_{}", code.dota_name()),
                "{code:?}"
            );
        }
        for raw in 44u8..=u8::MAX {
            assert_eq!(Code::from_u8(raw), None);
            assert_eq!(Code::try_from(raw), Err(InvalidOrderCode(i32::from(raw))));
        }
        for raw in [-1, 44, 100, i32::MIN, i32::MAX] {
            assert_eq!(Code::from_i32(raw), None);
            assert_eq!(Code::try_from(raw), Err(InvalidOrderCode(raw)));
        }
    }

    #[test]
    fn exhaustive_order_round_trip_and_explicit_unmapped_contract() {
        let all = all_orders();
        let observed_tags: BTreeSet<&str> = all.iter().map(order_tag).collect();
        let expected_tags: BTreeSet<&str> = ALL_ORDER_TAGS.into_iter().collect();
        assert_eq!(
            observed_tags, expected_tags,
            "every Order variant must be exercised in all_orders()"
        );

        let mut round_trips = 0usize;
        let mut rejected = 0usize;
        for order in &all {
            for queue in [QueueMode::Now, QueueMode::Append] {
                if let Some(err) = expected_unmapped(order) {
                    assert_eq!(
                        encode(order, queue, &Field),
                        Err(err),
                        "expected {err:?} for {order:?} ({queue:?})"
                    );
                    rejected += 1;
                    continue;
                }
                let encoded = encode(order, queue, &Field)
                    .unwrap_or_else(|why| panic!("encode({order:?}, {queue:?}) failed: {why}"));
                match *order {
                    Order::Cast {
                        slot,
                        target: Target::Pos(at),
                    } if at == tree_pos() => {
                        if Field.targets_trees(Button::Ability(slot)) {
                            assert_eq!(encoded.code, Code::CastTargetTree);
                            assert_eq!(encoded.aim, Aimed::Tree(TREE_ID));
                        } else {
                            assert_eq!(encoded.code, Code::CastPosition);
                            assert_eq!(encoded.aim, Aimed::At(at));
                        }
                    }
                    Order::Use {
                        slot,
                        target: Target::Pos(at),
                    } if at == tree_pos() => {
                        if Field.targets_trees(Button::Item(slot)) {
                            assert_eq!(encoded.code, Code::CastTargetTree);
                            assert_eq!(encoded.aim, Aimed::Tree(TREE_ID));
                        } else {
                            assert_eq!(encoded.code, Code::CastPosition);
                            assert_eq!(encoded.aim, Aimed::At(at));
                        }
                    }
                    _ => {}
                }
                let decoded = decode(&encoded, None, &Field);
                assert_eq!(
                    decoded,
                    Ok((*order, queue)),
                    "round-trip mismatch for {order:?} ({queue:?}) -> {encoded:?}"
                );
                round_trips += 1;
            }
        }
        assert_eq!(round_trips, 3_902);
        assert_eq!(rejected, 72);
    }

    #[test]
    fn p1_tree_targeting_drop_underfoot_and_ward_dispenser_guards() {
        let open_pos = Vec2::from_ints(8_000, 12_000);

        // 1. Point-only spell/item cast at a tree's position emits CastPosition, never CastTargetTree.
        let point_spell = encode(
            &Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::Pos(tree_pos()),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("point-only spell");
        assert_eq!(point_spell.code, Code::CastPosition);
        assert_eq!(point_spell.aim, Aimed::At(tree_pos()));

        let point_item = encode(
            &Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::Pos(tree_pos()),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("point-only item");
        assert_eq!(point_item.code, Code::CastPosition);
        assert_eq!(point_item.aim, Aimed::At(tree_pos()));

        // Tree-targeting spell/item emits CastTargetTree when a tree stands at Pos, else CastPosition.
        let tree_spell = encode(
            &Order::Cast {
                slot: TREE_ABILITY,
                target: Target::Pos(tree_pos()),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("tree spell on tree");
        assert_eq!(tree_spell.code, Code::CastTargetTree);
        assert_eq!(tree_spell.aim, Aimed::Tree(TREE_ID));

        let tree_spell_open = encode(
            &Order::Cast {
                slot: TREE_ABILITY,
                target: Target::Pos(open_pos),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("tree spell on open ground");
        assert_eq!(tree_spell_open.code, Code::CastPosition);
        assert_eq!(tree_spell_open.aim, Aimed::At(open_pos));

        let tree_item = encode(
            &Order::Use {
                slot: TREE_ITEM,
                target: Target::Pos(tree_pos()),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("tree item on tree");
        assert_eq!(tree_item.code, Code::CastTargetTree);
        assert_eq!(tree_item.aim, Aimed::Tree(TREE_ID));

        // 2. Put { target: None } ("underfoot") returns DropUnderfoot instead of DropItemAtFountain.
        assert_eq!(
            encode(
                &Order::Put {
                    slot: ItemSlot::of::<0>(),
                    target: PutTarget::None,
                },
                QueueMode::Now,
                &Field,
            ),
            Err(Unmapped::DropUnderfoot)
        );

        // 3. SwitchWard on any non-dispenser slot (including a toggleable item like Armlet) fails.
        for slot in items() {
            let res = encode(&Order::SwitchWard { slot }, QueueMode::Now, &Field);
            if slot == DISPENSER {
                let encoded = res.expect("dispenser switches wards");
                assert_eq!(encoded.code, Code::CastToggle);
                assert_eq!(encoded.aim, Aimed::Nothing);
                assert_eq!(encoded.what, Field.button(Button::Item(DISPENSER)));
            } else {
                assert_eq!(res, Err(Unmapped::NotWardDispenser), "slot {slot:?}");
            }
        }

        // 4. Use { slot: DISPENSER, target: None } fails instead of masquerading as SwitchWard,
        //    while targeted ward placement/sharing still encodes cleanly.
        assert_eq!(
            encode(
                &Order::Use {
                    slot: DISPENSER,
                    target: Target::None,
                },
                QueueMode::Now,
                &Field,
            ),
            Err(Unmapped::UntargetedWardDispenser)
        );
        let place_ward = encode(
            &Order::Use {
                slot: DISPENSER,
                target: Target::Pos(tree_pos()),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("ward placement");
        assert_eq!(place_ward.code, Code::CastPosition);
        assert_eq!(place_ward.aim, Aimed::At(tree_pos()));
    }

    #[test]
    fn every_seat_order_round_trips_exactly() {
        let scan = SeatOrder::Scan {
            at: MapPos::from_ints(5_000, 6_000).expect("valid map pos"),
        };
        let stash = (0..u8::MAX)
            .filter_map(StashSlot::new)
            .map(|slot| SeatOrder::EjectFromStash { slot });
        let all: Vec<SeatOrder> = [SeatOrder::Glyph, SeatOrder::Buyback, scan]
            .into_iter()
            .chain(stash)
            .collect();
        assert_eq!(all.len(), 9);
        for order in all {
            let encoded = encode_seat(&order, &Field).expect("seat order encodes");
            assert_eq!(decode_seat(&encoded, &Field), Ok(order), "{encoded:?}");
        }
    }

    #[test]
    fn specific_dota_wire_encodings_match_7029_semantics() {
        // 1. Item combine lock vs unlock.
        let lock = encode(
            &Order::SetCombineLock {
                slot: ItemSlot::of::<2>(),
                locked: true,
            },
            QueueMode::Now,
            &Field,
        )
        .expect("lock");
        assert_eq!(lock.code, Code::SetItemCombineLock);
        assert_eq!(lock.aim, Aimed::Number(1));

        let unlock = encode(
            &Order::SetCombineLock {
                slot: ItemSlot::of::<2>(),
                locked: false,
            },
            QueueMode::Now,
            &Field,
        )
        .expect("unlock");
        assert_eq!(unlock.code, Code::SetItemCombineLock);
        assert_eq!(unlock.aim, Aimed::Number(0));

        // 2. Talent slot & attribute bonus.
        let talent = encode(
            &Order::LearnTalent {
                talent: TalentSlot::of::<5>(),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("talent");
        assert_eq!(talent.code, Code::TrainAbility);
        assert_eq!(
            talent.what,
            Field.button(Button::Talent(TalentSlot::of::<5>()))
        );

        let attrs = encode(&Order::LearnAttributeBonus, QueueMode::Now, &Field).expect("attrs");
        assert_eq!(attrs.code, Code::TrainAbility);
        assert_eq!(attrs.what, Field.button(Button::Attributes));

        // 3. Eldwurm's Edda consumption (both handle-aimed round-trip and replay slot-index decode).
        let edda = encode(
            &Order::ConsumeEdda {
                slot: AbilitySlot::of::<2>(),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("edda");
        assert_eq!(edda.code, Code::ConsumeItem);
        assert_eq!(edda.what, Field.button(Button::Item(EDDA)));
        assert_eq!(
            edda.aim,
            Aimed::Unit(
                Field
                    .button(Button::Ability(AbilitySlot::of::<2>()))
                    .expect("ability button")
            )
        );
        let replay_edda = DotaOrder {
            code: Code::ConsumeItem,
            aim: Aimed::Number(1),
            what: Field.button(Button::Item(EDDA)),
            item_id: None,
            queue: false,
        };
        assert_eq!(
            decode(&replay_edda, None, &Field),
            Ok((
                Order::ConsumeEdda {
                    slot: AbilitySlot::of::<1>()
                },
                QueueMode::Now
            ))
        );
        // Non-Edda ConsumeItem decodes as Order::Use { target: None }.
        let consume_other = DotaOrder {
            code: Code::ConsumeItem,
            aim: Aimed::Nothing,
            what: Field.button(Button::Item(ItemSlot::of::<0>())),
            item_id: None,
            queue: false,
        };
        assert_eq!(
            decode(&consume_other, None, &Field),
            Ok((
                Order::Use {
                    slot: ItemSlot::of::<0>(),
                    target: Target::None,
                },
                QueueMode::Now
            ))
        );

        // 4. Scan preserves map position.
        let pos = MapPos::from_ints(7_200, 9_100).expect("map pos");
        let scan = encode_seat(&SeatOrder::Scan { at: pos }, &Field).expect("scan");
        assert_eq!(scan.code, Code::Radar);
        assert_eq!(scan.aim, Aimed::At(Vec2::from(pos)));

        // 5. Toggleable item (Armlet) emits CastToggle vs regular item emitting CastNoTarget.
        let toggle_item = encode(
            &Order::Use {
                slot: ItemSlot::of::<1>(),
                target: Target::None,
            },
            QueueMode::Now,
            &Field,
        )
        .expect("toggle item");
        assert_eq!(toggle_item.code, Code::CastToggle);
        let cast_item = encode(
            &Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::None,
            },
            QueueMode::Now,
            &Field,
        )
        .expect("cast item");
        assert_eq!(cast_item.code, Code::CastNoTarget);

        // 6. Auto-cast vs alt-cast.
        let autocast = encode(
            &Order::ToggleAuto {
                slot: AbilitySlot::of::<0>(),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("autocast");
        assert_eq!(autocast.code, Code::CastToggleAuto);
        let altcast = encode(
            &Order::ToggleAuto {
                slot: AbilitySlot::of::<2>(),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("altcast");
        assert_eq!(altcast.code, Code::CastToggleAlt);

        // 7. Rune pickup vs ground item pickup.
        let rune = encode(
            &Order::Take {
                target: TakeTarget::unit(EntityId::new(RUNE_INDEX, 1)),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("rune");
        assert_eq!(rune.code, Code::PickupRune);
        let ground = encode(
            &Order::Take {
                target: TakeTarget::unit(EntityId::new(1, 1)),
            },
            QueueMode::Now,
            &Field,
        )
        .expect("ground item");
        assert_eq!(ground.code, Code::PickupItem);

        // 8. Code::Interact decodes as Move { target: NavTarget::Unit(_) }.
        let interact = DotaOrder {
            code: Code::Interact,
            aim: Aimed::Unit(Field.handle(EntityId::new(2, 1)).expect("handle")),
            what: None,
            item_id: None,
            queue: false,
        };
        assert_eq!(
            decode(&interact, None, &Field),
            Ok((
                Order::Move {
                    target: NavTarget::Unit(EntityId::new(2, 1))
                },
                QueueMode::Now
            ))
        );
    }

    #[test]
    fn autocast_takes_precedence_over_alt_castable_behavior_flag() {
        assert!(!is_alt_cast_behavior(Behavior::AUTOCAST));
        assert!(!is_alt_cast_behavior(
            Behavior::AUTOCAST.and(Behavior::ALT_CASTABLE)
        ));
        assert!(is_alt_cast_behavior(Behavior::ALT_CASTABLE));
        assert!(!is_alt_cast_behavior(Behavior::NO_TARGET));
        assert_eq!(press_for_behavior(Behavior::TOGGLE), Press::Toggle);
        assert_eq!(press_for_behavior(Behavior::NO_TARGET), Press::Cast);
    }

    #[test]
    fn unmappable_orders_and_codes_return_exact_named_errors() {
        let (a, b) = (Vec2::from_ints(0, 0), Vec2::from_ints(9, 9));
        let vec_pos = Order::Cast {
            slot: AbilitySlot::of::<3>(),
            target: Target::Vector { start: a, end: b },
        };
        let vec_unit = Order::Cast {
            slot: AbilitySlot::of::<3>(),
            target: Target::VectorUnit {
                unit: EntityId::new(1, 1),
                end: b,
            },
        };
        let craft = Order::CraftNeutral {
            artifact: ArtifactIndex::new(0).expect("artifact"),
            enchantment: EnchantmentIndex::new(0).expect("enchantment"),
        };
        let choice = Order::ChooseUpgrade {
            upgrade: UpgradeKind::Scepter,
            option: NonZeroU8::MIN,
        };
        for (order, queue, expected) in [
            (&vec_pos, QueueMode::Now, Unmapped::VectorCast),
            (&vec_unit, QueueMode::Now, Unmapped::VectorCast),
            (&craft, QueueMode::Now, Unmapped::NeutralCraft),
            (&choice, QueueMode::Now, Unmapped::UpgradeChoice),
            (
                &Order::LearnAttributeBonus,
                QueueMode::ReplaceQueued,
                Unmapped::ReplaceQueued,
            ),
            (
                &Order::Buy { item: ItemId(901) },
                QueueMode::Now,
                Unmapped::MissingItem,
            ),
        ] {
            assert_eq!(encode(order, queue, &Field), Err(expected));
        }

        // Unsupported Dota codes in unit decode.
        for code in [
            Code::None,
            Code::Taunt,
            Code::Buyback,
            Code::Glyph,
            Code::EjectItemFromStash,
            Code::PingAbility,
            Code::VectorTargetPosition,
            Code::Radar,
            Code::Continue,
            Code::VectorTargetCanceled,
            Code::CastRiverPaint,
            Code::PregameAdjustItemAssignment,
            Code::TakeItemFromNeutralItemStash,
            Code::SetItemMarkForSell,
        ] {
            let msg = DotaOrder {
                code,
                aim: Aimed::Nothing,
                what: None,
                item_id: None,
                queue: false,
            };
            assert_eq!(
                decode(&msg, None, &Field),
                Err(Unmapped::UnsupportedDotaOrder(code))
            );
        }

        // Malformed payloads report MalformedDotaOrder rather than UnsupportedDotaOrder.
        for code in [
            Code::MoveToPosition,
            Code::MoveToTarget,
            Code::AttackMove,
            Code::AttackTarget,
            Code::CastPosition,
            Code::CastTarget,
            Code::CastTargetTree,
            Code::GiveItem,
            Code::PickupItem,
            Code::PurchaseItem,
            Code::MoveItem,
            Code::SetItemCombineLock,
            Code::MoveToDirection,
            Code::Patrol,
        ] {
            let msg = DotaOrder {
                code,
                aim: Aimed::Nothing,
                what: Field.button(Button::Item(ItemSlot::of::<0>())),
                item_id: None,
                queue: false,
            };
            assert_eq!(
                decode(&msg, None, &Field),
                Err(Unmapped::MalformedDotaOrder(code)),
                "{code:?}"
            );
        }

        // Malformed Radar seat order & non-seat code.
        let bad_radar = DotaOrder {
            code: Code::Radar,
            aim: Aimed::Nothing,
            what: None,
            item_id: None,
            queue: false,
        };
        assert_eq!(
            decode_seat(&bad_radar, &Field),
            Err(Unmapped::MalformedDotaOrder(Code::Radar))
        );
        let non_seat = DotaOrder {
            code: Code::Stop,
            aim: Aimed::Nothing,
            what: None,
            item_id: None,
            queue: false,
        };
        assert_eq!(
            decode_seat(&non_seat, &Field),
            Err(Unmapped::UnsupportedDotaOrder(Code::Stop))
        );
    }

    #[test]
    fn replay_vector_target_endpoint_pairs_with_cast_position_and_cast_target() {
        let what = Field.button(Button::Ability(AbilitySlot::of::<3>()));
        let (start, end) = (Vec2::from_ints(1, 2), Vec2::from_ints(30, 40));

        let pos_cast = DotaOrder {
            code: Code::CastPosition,
            aim: Aimed::At(start),
            what,
            item_id: None,
            queue: false,
        };
        assert_eq!(
            decode(&pos_cast, Some(end), &Field),
            Ok((
                Order::Cast {
                    slot: AbilitySlot::of::<3>(),
                    target: Target::Vector { start, end },
                },
                QueueMode::Now
            ))
        );

        let target_unit = EntityId::new(2, 1);
        let unit_cast = DotaOrder {
            code: Code::CastTarget,
            aim: Aimed::Unit(Field.handle(target_unit).expect("handle")),
            what,
            item_id: None,
            queue: true,
        };
        assert_eq!(
            decode(&unit_cast, Some(end), &Field),
            Ok((
                Order::Cast {
                    slot: AbilitySlot::of::<3>(),
                    target: Target::VectorUnit {
                        unit: target_unit,
                        end,
                    },
                },
                QueueMode::Append
            ))
        );
    }

    #[test]
    fn missing_names_fail_with_specific_missing_variants() {
        struct Empty;
        impl Names for Empty {
            fn handle(&self, _: EntityId) -> Option<Handle> {
                None
            }
            fn id(&self, _: Handle) -> Option<EntityId> {
                None
            }
            fn button(&self, _: Button) -> Option<Handle> {
                None
            }
            fn pressed(&self, _: Handle) -> Option<Button> {
                None
            }
            fn targets_trees(&self, _: Button) -> bool {
                false
            }
            fn tree_at(&self, _: Vec2) -> Option<u32> {
                None
            }
            fn tree(&self, _: u32) -> Option<Vec2> {
                None
            }
            fn sold_as(&self, _: ItemId) -> Option<i32> {
                None
            }
            fn sold(&self, _: i32) -> Option<ItemId> {
                None
            }
            fn press(&self, _: Button) -> Press {
                Press::Cast
            }
            fn alternates(&self, _: AbilitySlot) -> bool {
                false
            }
            fn dispenses(&self, _: ItemSlot) -> bool {
                false
            }
            fn is_rune(&self, _: EntityId) -> bool {
                false
            }
            fn edda(&self) -> Option<ItemSlot> {
                None
            }
        }

        assert_eq!(
            encode(
                &Order::Move {
                    target: NavTarget::Unit(EntityId::new(1, 1))
                },
                QueueMode::Now,
                &Empty
            ),
            Err(Unmapped::MissingHandle)
        );
        assert_eq!(
            encode(
                &Order::Learn {
                    slot: AbilitySlot::of::<0>()
                },
                QueueMode::Now,
                &Empty
            ),
            Err(Unmapped::MissingButton)
        );
        assert_eq!(
            encode(
                &Order::ConsumeEdda {
                    slot: AbilitySlot::of::<0>()
                },
                QueueMode::Now,
                &Empty
            ),
            Err(Unmapped::MissingButton)
        );
        assert_eq!(
            decode(
                &DotaOrder {
                    code: Code::CastTargetTree,
                    aim: Aimed::Tree(99),
                    what: Some(Handle(1)),
                    item_id: None,
                    queue: false,
                },
                None,
                &Empty
            ),
            Err(Unmapped::MissingTree)
        );

        // ConsumeEdda with a valid ability button but no Edda slot returns MissingItem.
        struct NoEdda;
        impl Names for NoEdda {
            fn handle(&self, id: EntityId) -> Option<Handle> {
                Field.handle(id)
            }
            fn id(&self, unit: Handle) -> Option<EntityId> {
                Field.id(unit)
            }
            fn button(&self, button: Button) -> Option<Handle> {
                Field.button(button)
            }
            fn pressed(&self, what: Handle) -> Option<Button> {
                Field.pressed(what)
            }
            fn targets_trees(&self, button: Button) -> bool {
                Field.targets_trees(button)
            }
            fn tree_at(&self, at: Vec2) -> Option<u32> {
                Field.tree_at(at)
            }
            fn tree(&self, tree: u32) -> Option<Vec2> {
                Field.tree(tree)
            }
            fn sold_as(&self, item: ItemId) -> Option<i32> {
                Field.sold_as(item)
            }
            fn sold(&self, valve: i32) -> Option<ItemId> {
                Field.sold(valve)
            }
            fn press(&self, button: Button) -> Press {
                Field.press(button)
            }
            fn alternates(&self, slot: AbilitySlot) -> bool {
                Field.alternates(slot)
            }
            fn dispenses(&self, slot: ItemSlot) -> bool {
                Field.dispenses(slot)
            }
            fn is_rune(&self, id: EntityId) -> bool {
                Field.is_rune(id)
            }
            fn edda(&self) -> Option<ItemSlot> {
                None
            }
        }
        assert_eq!(
            encode(
                &Order::ConsumeEdda {
                    slot: AbilitySlot::of::<0>()
                },
                QueueMode::Now,
                &NoEdda
            ),
            Err(Unmapped::MissingItem)
        );
    }

    #[test]
    fn decode_only_codes_and_error_kinds_match_exact_contract() {
        let ab0 = Field.button(Button::Ability(AbilitySlot::of::<0>()));
        let ab2 = Field.button(Button::Ability(AbilitySlot::of::<2>()));
        let it0 = Field.button(Button::Item(ItemSlot::of::<0>()));
        let it1 = Field.button(Button::Item(ItemSlot::of::<1>()));
        let disp = Field.button(Button::Item(DISPENSER));
        let edda = Field.button(Button::Item(EDDA));
        let tal0 = Field.button(Button::Talent(TalentSlot::of::<0>()));
        let attrs = Field.button(Button::Attributes);
        let pos = Vec2::from_ints(1_234, 5_678);
        let unknown_handle = Handle(999_999);
        let msg = |code, aim, what, item_id, queue| DotaOrder {
            code,
            aim,
            what,
            item_id,
            queue,
        };

        // 1. Decode-only codes and item arms of CastToggleAuto/Alt + DropItem without position.
        for (input, expected) in [
            (
                msg(Code::CastRune, Aimed::Nothing, ab0, None, false),
                Ok((
                    Order::Cast {
                        slot: AbilitySlot::of::<0>(),
                        target: Target::None,
                    },
                    QueueMode::Now,
                )),
            ),
            (
                msg(Code::CastRune, Aimed::Nothing, it0, None, true),
                Ok((
                    Order::Use {
                        slot: ItemSlot::of::<0>(),
                        target: Target::None,
                    },
                    QueueMode::Append,
                )),
            ),
            (
                msg(Code::CastRune, Aimed::Nothing, disp, None, false),
                Ok((Order::SwitchWard { slot: DISPENSER }, QueueMode::Now)),
            ),
            (
                msg(Code::MoveRelative, Aimed::At(pos), None, None, false),
                Ok((Order::MoveDirection { toward: pos }, QueueMode::Now)),
            ),
            (
                msg(Code::MoveRelative, Aimed::Nothing, None, None, false),
                Err(Unmapped::MalformedDotaOrder(Code::MoveRelative)),
            ),
            (
                msg(Code::CastToggleAuto, Aimed::Nothing, ab0, None, false),
                Ok((
                    Order::ToggleAuto {
                        slot: AbilitySlot::of::<0>(),
                    },
                    QueueMode::Now,
                )),
            ),
            (
                msg(Code::CastToggleAuto, Aimed::Nothing, disp, None, false),
                Ok((Order::SwitchWard { slot: DISPENSER }, QueueMode::Now)),
            ),
            (
                msg(Code::CastToggleAuto, Aimed::Nothing, it0, None, true),
                Ok((
                    Order::Use {
                        slot: ItemSlot::of::<0>(),
                        target: Target::None,
                    },
                    QueueMode::Append,
                )),
            ),
            (
                msg(Code::CastToggleAuto, Aimed::Nothing, tal0, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::CastToggleAuto, Aimed::Nothing, attrs, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::CastToggleAlt, Aimed::Nothing, ab2, None, true),
                Ok((
                    Order::ToggleAuto {
                        slot: AbilitySlot::of::<2>(),
                    },
                    QueueMode::Append,
                )),
            ),
            (
                msg(Code::CastToggleAlt, Aimed::Nothing, disp, None, false),
                Ok((Order::SwitchWard { slot: DISPENSER }, QueueMode::Now)),
            ),
            (
                msg(Code::CastToggleAlt, Aimed::Nothing, it1, None, false),
                Ok((
                    Order::Use {
                        slot: ItemSlot::of::<1>(),
                        target: Target::None,
                    },
                    QueueMode::Now,
                )),
            ),
            (
                msg(Code::CastToggleAlt, Aimed::Nothing, tal0, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::CastToggleAlt, Aimed::Nothing, attrs, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::DropItem, Aimed::Nothing, it0, None, false),
                Ok((
                    Order::Put {
                        slot: ItemSlot::of::<0>(),
                        target: PutTarget::None,
                    },
                    QueueMode::Now,
                )),
            ),
            (
                msg(Code::DropItemAtFountain, Aimed::Nothing, it1, None, false),
                Ok((
                    Order::Put {
                        slot: ItemSlot::of::<1>(),
                        target: PutTarget::None,
                    },
                    QueueMode::Now,
                )),
            ),
            (
                msg(Code::DropItemAtFountain, Aimed::At(pos), it0, None, true),
                Ok((
                    Order::Put {
                        slot: ItemSlot::of::<0>(),
                        target: PutTarget::Pos(pos),
                    },
                    QueueMode::Append,
                )),
            ),
            (
                msg(
                    Code::DropItem,
                    Aimed::Unit(unknown_handle),
                    it0,
                    None,
                    false,
                ),
                Err(Unmapped::MalformedDotaOrder(Code::DropItem)),
            ),
            (
                msg(Code::DropItemAtFountain, Aimed::Number(1), it0, None, false),
                Err(Unmapped::MalformedDotaOrder(Code::DropItemAtFountain)),
            ),
        ] {
            assert_eq!(decode(&input, None, &Field), expected, "{input:?}");
        }

        // 2. Unknown target handles must return MissingHandle across all unit-aimed decode paths.
        for (code, what) in [
            (Code::MoveToTarget, None),
            (Code::Interact, None),
            (Code::AttackTarget, None),
            (Code::CastTarget, ab0),
            (Code::GiveItem, it0),
            (Code::PickupItem, None),
            (Code::PickupRune, None),
        ] {
            let input = msg(code, Aimed::Unit(unknown_handle), what, None, false);
            assert_eq!(
                decode(&input, None, &Field),
                Err(Unmapped::MissingHandle),
                "{code:?}"
            );
        }

        // 3. Unmapped shop item ID must return MissingItem.
        assert_eq!(
            decode(
                &msg(
                    Code::PurchaseItem,
                    Aimed::Nothing,
                    None,
                    Some(999_999),
                    false
                ),
                None,
                &Field
            ),
            Err(Unmapped::MissingItem)
        );

        // 4. Bad Eldwurm's Edda targets and wrong button kinds return exact error variants.
        for (input, expected) in [
            (
                msg(
                    Code::ConsumeItem,
                    Aimed::Unit(it0.expect("item handle")),
                    edda,
                    None,
                    false,
                ),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(
                    Code::ConsumeItem,
                    Aimed::Unit(unknown_handle),
                    edda,
                    None,
                    false,
                ),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::ConsumeItem, Aimed::Number(u8::MAX), edda, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::ConsumeItem, Aimed::Nothing, edda, None, false),
                Err(Unmapped::MalformedDotaOrder(Code::ConsumeItem)),
            ),
            (
                msg(Code::ConsumeItem, Aimed::At(pos), edda, None, false),
                Err(Unmapped::MalformedDotaOrder(Code::ConsumeItem)),
            ),
            (
                msg(Code::ConsumeItem, Aimed::Tree(TREE_ID), edda, None, false),
                Err(Unmapped::MalformedDotaOrder(Code::ConsumeItem)),
            ),
            (
                msg(Code::TrainAbility, Aimed::Nothing, it0, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::CastNoTarget, Aimed::Nothing, tal0, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::CastNoTarget, Aimed::Nothing, attrs, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::SellItem, Aimed::Nothing, ab0, None, false),
                Err(Unmapped::MissingButton),
            ),
            (
                msg(Code::MoveItem, Aimed::Number(u8::MAX), it0, None, false),
                Err(Unmapped::MissingButton),
            ),
        ] {
            assert_eq!(decode(&input, None, &Field), expected, "{input:?}");
        }

        // 5. EjectItemFromStash on a non-stash item slot returns MissingButton.
        assert_eq!(
            decode_seat(
                &msg(Code::EjectItemFromStash, Aimed::Nothing, it0, None, false),
                &Field
            ),
            Err(Unmapped::MissingButton)
        );
    }
}
