//! What stands between an order and the world: evidence of what the check of the order found.
//!
//! None of these types is `Clone` or `Copy`, their fields are private, and only this module's checks make one. So code that
//! holds one need not ask again: the check was made, once, for this order, and against the world as its [`Epoch`] says it
//! still is.

use dotaoss_proto::{Cheat, ItemId, QueueMode, SlotId, TalentSlot, UpgradeKind, Vec2};

use crate::game::{
    BearShardPurchase, BookSlot, BuybackPermit, CraftPermit, EddaPermit, Entity, GlyphPermit,
    PurchasePlan, ResolvedOrder, ScanPermit, StashedItem, World,
};

/// How often the world was told that it changes ([`World::mark_changed`]). It is told by a tick, the commands before it, a settling,
/// a seat left and an order carried out, and by the methods that change what checks look at the most: the ones that stand a body
/// up, take it away, lay it down or move it, give it a side, an order, a modifier or experience, begin or break off its action,
/// fell a tree, change a bag, a book or a shelf, or do by themselves what an order does. The tests of this module go through all of
/// them (`DOORS`).
///
/// That is not every change. A field of [`World`] written directly moves nothing here, and neither does a method missing from
/// that list. So different epochs mean that the world was changed, but equal ones do not prove that it was not. What keeps a check
/// and its order together is [`World::admit`]: it leaves no room between them, and no code outside this module ever holds a
/// [`Revalidated`]. The epoch is the second guard, against a mistake within it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Epoch(u64);

impl World {
    /// Says that the world is about to change: no order checked before this is carried out after it.
    #[inline]
    pub(crate) fn mark_changed(&mut self) {
        self.epoch.0 = self.epoch.0.wrapping_add(1);
    }
}

/// An order checked against the world as it is now. Only [`World::revalidate`] and [`World::revalidate_queued`] make one,
/// and only [`World::apply`] takes one, all of them within this module.
#[must_use = "an order that was checked is not carried out yet: `World::apply` does that"]
pub(crate) struct Revalidated<'o> {
    /// The seat that gave it, which a refusal or a drift answers.
    pub(super) giver: SlotId,
    pub(super) seq: u32,
    /// The world it was checked against.
    pub(super) epoch: Epoch,
    /// What it is counted as when it drifts.
    pub(super) label: &'static str,
    pub(super) order: Resolved<'o>,
}

/// What an order comes to, everything it names found.
pub(super) enum Resolved<'o> {
    /// What a seat does for itself or its side, whatever its hero does.
    Seat(SeatAct),
    /// What is done at once, beside whatever the body does, or by a hero that lies dead.
    Deed(Deed),
    /// What a body does.
    Body {
        /// The seat it is carried out as: the hero's own, where the giver controls another's.
        seat: SlotId,
        body: OwnedBody,
        command: BodyCommand,
        occasion: Occasion,
    },
    Cheat {
        seat: SlotId,
        /// The unit it works through; none while the seat's hero lies dead.
        target: Option<Entity>,
        cheat: &'o Cheat,
    },
}

/// A seat's own order, with the leave it needs.
pub(super) enum SeatAct {
    Glyph(GlyphPermit),
    Buyback(BuybackPermit),
    Scan { permit: ScanPermit, at: Vec2 },
    Eject(StashedItem),
}

/// Learning, trading, and changing what a bag or a book holds.
pub(super) enum Deed {
    Learn(AbilityRef),
    LearnTalent {
        body: OwnedBody,
        talent: TalentSlot,
    },
    LearnAttributeBonus(OwnedBody),
    ChooseUpgrade {
        body: OwnedBody,
        upgrade: UpgradeKind,
        option: core::num::NonZeroU8,
    },
    Buy(Purchase),
    BuyBearShard(BearShardPurchase),
    CraftNeutral(CraftPermit),
    Sell(Sale),
    Swap {
        item: ItemRef,
        to: usize,
    },
    SwitchWard(ItemRef),
    Disassemble(ItemRef),
    SetCombineLock {
        item: ItemRef,
        locked: bool,
    },
    ToggleAuto(AbilityRef),
    ConsumeEdda {
        seat: SlotId,
        permit: EddaPermit,
    },
}

/// An order that takes a body, as it is queued and waits.
pub(super) struct BodyCommand {
    pub(super) order: ResolvedOrder,
    /// The unit it walks to, attacks, takes or hands something to. None where it names none. What a cast or a use aims at is
    /// looked up again as it begins, which may be many ticks from now.
    pub(super) mark: Option<VisibleTarget>,
}

/// How an order to a body comes to be carried out now.
#[derive(Clone, Copy)]
pub(super) enum Occasion {
    /// Its seat gives it, for now or for later.
    Given(QueueMode),
    /// Its turn has come, in the queue or behind a cast point.
    InTurn,
}

/// A unit its seat drives now: its hero, standing or dead, or another it controls.
#[must_use = "what a check found is for the order it checked"]
#[derive(Debug)]
pub(crate) struct OwnedBody(pub(super) Entity);

impl OwnedBody {
    pub(crate) const fn entity(&self) -> Entity {
        self.0
    }
}

/// A unit, rune or item on the ground that the seat's side is shown now.
#[must_use = "what a check found is for the order it checked"]
#[derive(Debug)]
pub(crate) struct VisibleTarget(pub(super) Entity);

impl VisibleTarget {
    pub(crate) const fn entity(&self) -> Entity {
        self.0
    }
}

/// An item in one of a seat's slots: in the bag of a unit it drives, or in its stash.
#[must_use = "what a check found is for the order it checked"]
#[derive(Debug)]
pub(crate) struct ItemRef {
    /// The place of the seat in the match.
    pub(super) seat: usize,
    pub(super) holder: Entity,
    pub(super) at: usize,
}

impl ItemRef {
    pub(crate) const fn seat(&self) -> usize {
        self.seat
    }

    pub(crate) const fn holder(&self) -> Entity {
        self.holder
    }

    pub(crate) const fn at(&self) -> usize {
        self.at
    }
}

/// An ability in the book of a unit its seat drives.
#[must_use = "what a check found is for the order it checked"]
#[derive(Debug)]
pub(crate) struct AbilityRef {
    pub(super) owner: Entity,
    pub(super) slot: BookSlot,
}

impl AbilityRef {
    pub(crate) const fn owner(&self) -> Entity {
        self.owner
    }

    pub(crate) fn index(&self) -> usize {
        usize::from(self.slot.index())
    }
}

/// A sale: an item a shop takes from here, or one that is marked until it is brought to one.
#[must_use = "what a check found is for the order it checked"]
#[derive(Debug)]
pub(crate) struct Sale {
    pub(super) item: ItemRef,
    pub(super) at_shop: bool,
}

impl Sale {
    pub(crate) const fn item(&self) -> &ItemRef {
        &self.item
    }

    pub(crate) const fn at_shop(&self) -> bool {
        self.at_shop
    }
}

/// What a seat can pay for, that its shops have, and that finds room: planned whole.
#[must_use = "what a check found is for the order it checked"]
#[derive(Debug)]
pub(crate) struct Purchase {
    /// The place of the seat in the match.
    pub(super) seat: usize,
    pub(super) item: ItemId,
    pub(super) plan: PurchasePlan,
}

impl Purchase {
    pub(crate) const fn seat(&self) -> usize {
        self.seat
    }

    pub(crate) const fn item(&self) -> ItemId {
        self.item
    }

    pub(crate) const fn plan(&self) -> &PurchasePlan {
        &self.plan
    }
}
