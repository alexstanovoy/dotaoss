//! What players and spectators say to each other: never part of the match
//! (see the [`contract`](crate::contract)).

use crate::{
    AbilitySlot, EntityId, GameSpan, HeroId, ItemId, ItemSlot, SeatSlot, SlotId, Tick, Vec2,
};
use serde::{Deserialize, Serialize};

/// Who a line is for.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Audience {
    /// Every seat and every spectator.
    All,
    /// The speaker's side: its seats, and the spectators watching through
    /// one of them with its key.
    Team,
    /// The spectators. A seat never hears it.
    Spectators,
}

/// What a line says.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Body {
    /// Plain text: one line of Unicode within
    /// [`MAX_CHAT_BYTES`](crate::limits::MAX_CHAT_BYTES) and
    /// [`MAX_CHAT_GRAPHEMES`](crate::limits::MAX_CHAT_GRAPHEMES), without control, bidi or
    /// invisible characters (`dotaoss_core::chat_text_fault`).
    Text(
        #[serde(
            deserialize_with = "crate::bounded::string::<_, { crate::limits::MAX_CHAT_BYTES }>"
        )]
        String,
    ),
    /// A mark on the map for the speaker's side: said to
    /// [`Audience::Team`] only, as Dota's pings are.
    Ping(Ping),
    /// A structured team call.
    Call(TeamCall),
}

/// A ping: what kind, and where.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ping {
    pub kind: PingKind,
    pub at: PingAt,
}

/// Dota's plain and danger pings, followed by the ping wheel.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PingKind {
    Regular,
    Danger,
    Attack,
    OnMyWay,
    EnemyVision,
    NeedVision,
    Defend,
    Gather,
}

/// Where a ping points.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PingAt {
    /// A spot on the map.
    Spot(Vec2),
    /// A unit, by its name in the speaker's side's names: one that side's
    /// view holds at the moment it is said (see the
    /// [`contract`](crate::contract)).
    Unit(EntityId),
}

/// Lanes named in calls.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LaneId {
    Top,
    Mid,
    Bot,
}

/// Objectives named in calls.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallObjective {
    Roshan,
    Tormentor,
    SmokeGank,
    Push,
    PullOrStack,
    Rune,
    ShrineOfWisdom,
    LotusPool,
}

/// Team or seat resources that may be called out.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourceCall {
    Buyback,
    Glyph,
    Scan,
}

/// Alt-click and chat-wheel calls for a seat's team. Status values come from the
/// recipient's view of the named ability, item or resource.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TeamCall {
    AbilityStatus {
        unit: EntityId,
        slot: AbilitySlot,
    },
    ItemStatus {
        unit: EntityId,
        slot: ItemSlot,
    },
    WantPurchase {
        item: ItemId,
    },
    Missing {
        lane: LaneId,
        hero: Option<HeroId>,
        returned: bool,
    },
    Objective {
        kind: CallObjective,
        lane: Option<LaneId>,
    },
    TeamResource {
        kind: ResourceCall,
    },
    Reply {
        to_seat: SeatSlot,
        affirm: bool,
    },
}

impl TeamCall {
    /// Whether numeric fields are within their protocol bounds.
    pub fn fits(self) -> bool {
        match self {
            Self::AbilityStatus { slot, .. } => {
                usize::from(slot.index()) < crate::MAX_ABILITY_SLOTS
            }
            Self::ItemStatus { slot, .. } => slot.index() <= ItemSlot::NEUTRAL.index(),
            Self::Reply { .. } => true,
            _ => true,
        }
    }
}

/// One thing said: to whom, and what.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Line {
    pub to: Audience,
    pub body: Body,
}

/// Who said a line.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Speaker {
    /// The player or bot holding this seat, alive or dead.
    Seat(SlotId),
    /// A spectator, by the name it announced, cleaned and cut as a seat's
    /// name is.
    Spectator(String),
}

/// A line as its hearers are told it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Heard {
    /// The live game tick when the speaker spoke. Absent before the match.
    pub tick: Option<Tick>,
    pub from: Speaker,
    pub line: Line,
}

/// Why a [`ClientMsg::Say`](crate::ClientMsg::Say) was not passed on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SayRefusal {
    /// Over the speaker's rate. The retry delay is game time for a seat in a
    /// match, and wall time for lobby and spectator text.
    TooFast { retry_in: GameSpan },
    /// This speaker may not talk to this audience on this server, or the
    /// server's chat is off.
    NotAllowed,
    /// The text breaks the text rules: empty, too long, or holding a
    /// character no line may hold.
    Unfit,
}

impl Line {
    /// Calls `visit` on the entity handle the line names, if it names one:
    /// the walk that puts a side's names into a line and takes them out
    /// again, as views, events and orders have theirs.
    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        match &mut self.body {
            Body::Ping(Ping {
                at: PingAt::Unit(unit),
                ..
            })
            | Body::Call(
                TeamCall::AbilityStatus { unit, .. } | TeamCall::ItemStatus { unit, .. },
            ) => visit(unit),
            Body::Ping(Ping {
                at: PingAt::Spot(_),
                ..
            })
            | Body::Call(_)
            | Body::Text(_) => {}
        }
    }
}

impl Heard {
    /// Calls `visit` on the entity handle the line heard names, if any.
    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        self.line.visit_ids(visit);
    }
}
