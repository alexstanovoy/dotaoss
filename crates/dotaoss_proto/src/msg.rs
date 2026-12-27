//! The messages themselves, and the lobby types they carry.

use crate::{
    AbilityDraftSnapshot, AbilityId, AbilitySlot, Cheat, DraftChoice, EntityId, EventKind, Fixed,
    GameSpan, Heard, HeroId, ItemId, ItemSlot, LaneId, Line, MapId, MatchRules, Order, PlayerId,
    QueueMode, SayRefusal, SeatKey, SeatOrder, SeatSlot, SlotId, Team, Tick, Ticks, Vec2,
    WorldView,
};
use serde::{Deserialize, Serialize};

/// Why a participant connected.
///
/// A player and a bot take a seat and see through its team's fog of war; a
/// spectator takes none.
///
/// Frozen, as [`ClientMsg::Hello`] that carries it: a role no older server
/// knows would end the connection before the server reads the fingerprint.
/// Finer kinds of watching come from the key a spectator presents.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// A human at a client, taking a seat.
    Player,
    /// A program taking a seat, which can receive Workshop observations.
    Bot,
    /// An observer with no seat.
    Spectator,
    /// A connection that is told the lobby, the start, departures and the end,
    /// and never a tick.
    Referee,
}

/// How the server decides when to advance a tick.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TickMode {
    /// Advance on a wall clock at the configured rate. An order that misses
    /// its tick applies on the next one.
    Realtime,
    /// Advance once every connected seat has acknowledged the tick, or when
    /// the server's acknowledgement timeout runs out.
    Lockstep,
}

/// One seat's hero choice.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pick {
    pub slot: SlotId,
    pub team: Team,
    /// Which hero it picked.
    pub hero: HeroId,
}

/// One row of the lobby, before the match starts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LobbySlot {
    /// Which seat this row is.
    pub slot: SlotId,
    pub team: Team,
    /// Display name of whoever holds it. Empty while the seat is open.
    #[serde(deserialize_with = "crate::bounded::seat_name")]
    pub name: String,
    /// What holds it. Absent while the seat is open.
    pub role: Option<Role>,
    /// Which hero has been picked. Absent until one is.
    pub hero: Option<HeroId>,
    /// Whether the participant has declared itself ready.
    pub ready: bool,
}

/// Current stage of a Dota 7.42a Captains Mode (`GAMEMODE_CM`) draft.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptainsModePhase {
    /// Brief intro before captain selection (`HEROPICK_STATE_CM_INTRO`).
    Intro,
    /// Teams claim or are assigned captains (`HEROPICK_STATE_CM_CAPTAINPICK`).
    CaptainPick,
    /// Active ban turn (`index` in `0..14` for `HEROPICK_STATE_CM_BAN1..=BAN14`).
    Ban { index: u8, team: Team },
    /// Active hero draft turn (`index` in `0..10` for `HEROPICK_STATE_CM_SELECT1..=SELECT10`).
    Pick { index: u8, team: Team },
    /// Players claim heroes from their team's drafted pool (`HEROPICK_STATE_CM_PICK`).
    HeroAssign,
}

/// Public Captains Mode draft state broadcast in [`ServerMsg::LobbyState`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CaptainsModeState {
    /// Current Captains Mode draft phase.
    pub phase: CaptainsModePhase,
    /// Side that acts first in the draft (`Team::Radiant` or `Team::Dire`).
    pub first_pick: Team,
    /// Radiant captain seat once chosen.
    pub radiant_captain: Option<SlotId>,
    /// Dire captain seat once chosen.
    pub dire_captain: Option<SlotId>,
    /// Heroes banned so far in draft order (bounded to [`crate::limits::MAX_CM_BANS`]).
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_CM_BANS }>")]
    pub bans: Vec<HeroId>,
    /// Heroes drafted for Radiant (bounded to [`crate::limits::MAX_CM_TEAM_PICKS`]).
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_CM_TEAM_PICKS }>"
    )]
    pub radiant_picks: Vec<HeroId>,
    /// Heroes drafted for Dire (bounded to [`crate::limits::MAX_CM_TEAM_PICKS`]).
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_CM_TEAM_PICKS }>"
    )]
    pub dire_picks: Vec<HeroId>,
    /// Time remaining on the current phase's base timer (`GameSpan::ZERO` while draining reserve).
    pub phase_left: GameSpan,
    /// Radiant's remaining reserve time pool.
    pub radiant_reserve: GameSpan,
    /// Dire's remaining reserve time pool.
    pub dire_reserve: GameSpan,
}

/// Where the hero selection stands (see the [`contract`](crate::contract)).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub enum PickPhase {
    /// The clock has not started: not every seat has been held yet.
    #[default]
    Waiting,
    /// The selection time is running.
    Selecting {
        /// Time until it runs out, as the server saw it when it sent this.
        left: GameSpan,
    },
    /// The selection time ran out: a seat still without a hero loses starting
    /// gold for every second until it picks.
    Late {
        /// Time until a seat still without a hero is given a random one, as
        /// the server saw it when it sent this.
        left: GameSpan,
    },
    /// Every hero is picked and final: the tactical phase, in which the
    /// seats plan their start (the shop is theirs to browse) before the match
    /// begins.
    Tactical {
        /// Time until the match begins, as the server saw it when it sent this.
        left: GameSpan,
    },
    /// Captains Mode (`GAMEMODE_CM`) draft and hero assignment phase.
    CaptainsMode(Box<CaptainsModeState>),
    /// Ability Draft (`GAMEMODE_ABILITY_DRAFT`) snake draft phase.
    AbilityDraft(Box<AbilityDraftSnapshot>),
}

/// Which map tree/terrain edition this match or recording uses.
///
/// The map's static trees, terrain grid, opaque cells, fountains, secret shops, and shop tables
/// are served locally from `dotaoss_data` keyed by `(map, map_edition)`.
///
/// Each variant is permanently bound to its map geometry edition and never moves to a future map
/// layout: a future map change appends a new variant rather than reinterpreting an existing one.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub enum MapEdition {
    /// Dota 7.42a map layout for builds 7023..=7029 (`CDemoFileHeader::build_num == 10_996`).
    #[default]
    From7023,
    /// Earlier Dota 7.42a map layout for builds up to 6999 (`CDemoFileHeader::build_num == 10_982`).
    Until6999,
}

impl MapEdition {
    /// Replay header build number (`CDemoFileHeader::build_num`) for builds up to 6999.
    pub const BUILD_UNTIL_6999: i32 = 10_982;
    /// Replay header build number (`CDemoFileHeader::build_num`) for builds 7023..=7029.
    pub const BUILD_FROM_7023: i32 = 10_996;

    /// Resolves a replay header build number to its known map edition.
    #[must_use]
    pub const fn from_replay_build(header_build: i32) -> Option<Self> {
        match header_build {
            Self::BUILD_UNTIL_6999 => Some(Self::Until6999),
            Self::BUILD_FROM_7023 => Some(Self::From7023),
            _ => None,
        }
    }
}

/// The public description of a match.
///
/// Sent when the match begins and to anyone joining later.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MatchInfo {
    /// Identifies this match in logs and replay files.
    pub match_id: u64,
    /// Which map is being played.
    pub map: MapId,
    /// Which static map edition (trees/terrain/blockers) is used.
    pub map_edition: MapEdition,
    /// Simulation ticks per second.
    pub tick_rate: u16,
    /// How the server advances ticks.
    pub mode: TickMode,
    /// Every seat and its hero, sorted by [`SlotId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub picks: Vec<Pick>,
    /// Whether the match honours cheat orders, as its host set it: a client
    /// and a replay tell a cheat match by it, as Dota marks one.
    pub cheats: bool,
    /// How many item ids (from `0`) the match plays with. No id at or past
    /// this count is sold, held or told in the match.
    pub catalogue: u16,
    /// Whether neutral item crafting and Madstone are enabled in this match.
    pub neutral_items: bool,
    /// Authoritative match rules layered on top of the map geometry.
    pub rules: MatchRules,
}

/// Why the server refused an order, or a [`ClientMsg::Hello`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RejectReason {
    HeroDead,
    /// The target does not exist, or is not currently visible to this team.
    UnknownTarget,
    /// The ability or item does not accept this kind of target.
    WrongTargetKind,
    /// The ability or item is still on cooldown.
    OnCooldown,
    NotEnoughMana,
    NotEnoughGold,
    /// The referenced ability or inventory slot is empty.
    EmptySlot,
    /// The ability works on its own and is never cast, or the item cannot be
    /// used.
    NotCastable,
    /// The ability has no points in it yet.
    NotLearned,
    /// The item has no charges left to spend.
    NoCharges,
    /// The item has come out of the backpack and is not working yet, or a
    /// mana item has nothing to fill; or the order says it was given on the
    /// view of a tick the match has not reached.
    NotReady,
    /// The order named a unit this seat does not drive.
    NotYourUnit,
    /// No item with this id is sold.
    UnknownItem,
    /// The order requires shop access: stash transfer or a secret-shop purchase.
    NotAtShop,
    InventoryFull,
    /// The unit is stunned, feared or channelling.
    Disabled,
    /// Only the seat that bought an item may sell it or mark it for sale.
    NotYourItem,
    /// The spot aimed at is ground nothing may stand on.
    ClosedGround,
    /// The slot named is not one the unit carries on itself.
    NotInBag,
    /// The match was not started with cheats on.
    NoCheats,
    /// The cheat is not valid for the current match context (for example, an
    /// unsupported map spot, disallowed rune kind, or ineligible target).
    /// Out-of-domain cheat values fail wire decode instead.
    BadCheat,
    /// The shop has none of the item left until it restocks.
    OutOfStock,
    /// No skill point is left, the hero's tree has no such talent, its tier
    /// has not opened at the hero's level, or the talent or its tier is
    /// already taken.
    CannotLearn,
    /// The stack holds a scroll that came for nothing: the one every hero
    /// starts with or one a death handed out. No shop buys it back.
    Unsellable,
    /// A `Hello` admitted to nothing: no key where one is needed, a key no
    /// seat or role is held for, no open seat, an unreserved seat asked
    /// for mid-match without the key that claimed it, or no room for one
    /// more watcher without a key.
    NotAdmitted,
    /// A `Hello` with the right key for a seat a live connection holds. It
    /// may come back once that connection has ended or been found dead.
    SeatHeld,
    /// The unit's queue holds [`MAX_QUEUED_ORDERS`](crate::limits::MAX_QUEUED_ORDERS) orders
    /// already, or the seat gave more than
    /// [`MAX_ORDERS_PER_TICK`](crate::limits::MAX_ORDERS_PER_TICK) orders that would take effect
    /// on one tick.
    QueueFull,
    /// A [`Disassemble`](crate::Order::Disassemble) of an item that cannot be
    /// taken apart now: it is built of nothing, its rule is never, or its
    /// rule allows it only within a while of its being combined and that has
    /// run out.
    NotDisassemblable,
    /// A [`SetCombineLock`](crate::Order::SetCombineLock) on an item that is
    /// part of no recipe.
    CannotLockCombining,
    /// A Bottle holding a rune cannot be laid down, handed over, sold or put
    /// away out of the inventory: it stays in hand until the rune takes
    /// effect.
    HoldsRune,
    /// This catalogue row prohibits the requested item transfer or slot.
    ItemRestricted,
    /// Every component of the requested recipe is already owned.
    NothingToBuy,
    /// A [`Buyback`](crate::SeatOrder::Buyback) while the seat's hero stands, or
    /// while it is rising by a reincarnation: Dota's
    /// `CANT_BUYBACK_UNIT_NOT_DEAD`.
    HeroAlive,
    /// An order or cheat naming a unit that is not a real hero.
    NotAHero,
    BadVersion,
    VersionNotAllowed,
    /// A [`Scan`](crate::SeatOrder::Scan) while the side holds no charge of it, or while as many of
    /// its scans as one side may have are looking: Dota's "Cannot Radar currently".
    NoScanCharge,
    /// Neutral item crafting is disabled in this match.
    NeutralItemsDisabled,
    /// The next neutral item tier has not unlocked yet by game time.
    NeutralTierLocked,
    /// The seat does not hold enough Madstone to craft the current offer.
    NotEnoughMadstone,
    /// The chosen artifact or enchantment index is out of bounds for the current offer.
    InvalidNeutralChoice,
    /// A [`ChooseUpgrade`](crate::Order::ChooseUpgrade) of an upgrade the hero does not hold,
    /// that offers it no numbered options, or whose option it chose already for good.
    NoUpgradeToChoose,
    /// A [`ChooseUpgrade`](crate::Order::ChooseUpgrade) whose option is none the upgrade offers.
    InvalidUpgradeOption,
    /// The unit is silenced and cannot cast this ability.
    Silenced,
}

/// Final numbers for one seat.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotStats {
    pub slot: SlotId,
    /// Kills scored.
    pub kills: u16,
    /// Times died.
    pub deaths: u16,
    /// Kills assisted.
    pub assists: u16,
    /// Enemy creeps last hit.
    pub last_hits: u16,
    /// Friendly creeps denied.
    pub denies: u16,
    /// Lifetime credited gold less death losses. The original wire name is retained.
    pub net_worth: i32,
    /// Damage dealt to enemy heroes.
    pub hero_damage: i32,
    /// Damage dealt to enemy buildings.
    pub structure_damage: i32,
    /// Current gold and the worth of owned inventory at the end of the match.
    pub current_net_worth: i32,
}

/// Everything a match produced, sent once when it ends.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MatchStats {
    /// Length of the match in ticks.
    pub duration: Ticks,
    /// One entry per seat, sorted by [`SlotId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub slots: Vec<SlotStats>,
    /// Permanent departures, in server acceptance order. A disconnected seat may return and
    /// is absent here unless its holder explicitly left the match.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub leaves: Vec<MatchLeave>,
}

/// A seat's explicit permanent departure.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MatchLeave {
    pub slot: SlotId,
    /// The server-world tick at which the departure was accepted, before the next advance.
    /// Zero also represents a departure before the world starts.
    pub tick: Tick,
}

/// What a server that runs one match for a launcher reports when the match
/// is over: the versioned bytes from [`crate::encode_match_report`], hex-encoded on its `RESULT` line.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MatchReport {
    /// Every seat and the hero it played, sorted by [`SlotId`].
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub picks: Vec<Pick>,
    /// The final numbers, as [`ServerMsg::MatchOver`] told them.
    pub stats: MatchStats,
}

/// The payload of one accepted order carried in [`SlotOrder`] and [`OutgoingOrder`]:
/// a unit order, a seat-level order, or a cheat command.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RecordedOrder {
    /// An order addressed to a unit (or the seat's own hero when `unit` is `None`).
    Unit {
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    },
    /// A seat-wide or team-wide order (`Glyph`, `Buyback`, `Scan`, `EjectFromStash`).
    Seat(SeatOrder),
    /// A cheat command addressed to `unit` (or the seat's own hero when `unit` is `None`).
    Cheat {
        unit: Option<EntityId>,
        cheat: Box<Cheat>,
    },
}

impl RecordedOrder {
    pub const fn unit(unit: Option<EntityId>, order: Order, queue: QueueMode) -> Self {
        Self::Unit { unit, order, queue }
    }

    pub const fn seat(order: SeatOrder) -> Self {
        Self::Seat(order)
    }

    pub fn cheat(unit: Option<EntityId>, cheat: Cheat) -> Self {
        Self::Cheat {
            unit,
            cheat: Box::new(cheat),
        }
    }

    pub const fn selector(&self) -> Option<EntityId> {
        match self {
            Self::Unit { unit, .. } | Self::Cheat { unit, .. } => *unit,
            Self::Seat(_) => None,
        }
    }

    pub fn visit_spots(&mut self, visit: &mut dyn FnMut(&mut Vec2)) {
        match self {
            Self::Unit { order, .. } => order.visit_spots(visit),
            Self::Seat(_) => {}
            Self::Cheat { cheat, .. } => cheat.visit_spots(visit),
        }
    }

    pub fn visit_ids(&mut self, visit: &mut dyn FnMut(&mut EntityId)) {
        match self {
            Self::Unit { unit, order, .. } => {
                if let Some(id) = unit {
                    visit(id);
                }
                order.visit_ids(visit);
            }
            Self::Seat(_) => {}
            Self::Cheat { unit, cheat } => {
                if let Some(id) = unit {
                    visit(id);
                }
                cheat.visit_ids(visit);
            }
        }
    }
}

/// One accepted order, as it is told to whoever may know of it.
///
/// Ability-slot orders (`Cast`, `Learn`, `ToggleAuto`, `ConsumeEdda`, and
/// `Cheat::LearnAbility`) use HUD/view slot numbering matching the projected
/// ability bar on the tick immediately preceding application (`tick - 1`), not
/// internal ability-book indices.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SlotOrder {
    /// Which seat gave it.
    pub slot: SlotId,
    /// The accepted order payload.
    pub order: RecordedOrder,
}

impl SlotOrder {
    pub const fn unit(
        slot: SlotId,
        unit: Option<EntityId>,
        order: Order,
        queue: QueueMode,
    ) -> Self {
        Self {
            slot,
            order: RecordedOrder::Unit { unit, order, queue },
        }
    }

    pub const fn seat(slot: SlotId, order: SeatOrder) -> Self {
        Self {
            slot,
            order: RecordedOrder::Seat(order),
        }
    }

    pub fn cheat(slot: SlotId, unit: Option<EntityId>, cheat: Cheat) -> Self {
        Self {
            slot,
            order: RecordedOrder::cheat(unit, cheat),
        }
    }
}

/// An order as a client sends it, with the snapshot tick it was decided on always told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingOrder {
    /// Above every sequence number before it; a rejection carries it back.
    pub seq: u32,
    /// The tick of the snapshot it was decided on, from which the server
    /// measures the order delay.
    pub seen: Tick,
    /// Ability-bar layout revision observed by the sender for ability-slot orders.
    pub layout: Option<u32>,
    /// The order payload to send.
    pub order: RecordedOrder,
}

impl OutgoingOrder {
    pub const fn unit(
        seq: u32,
        unit: Option<EntityId>,
        order: Order,
        seen: Tick,
        queue: QueueMode,
    ) -> Self {
        Self {
            seq,
            seen,
            layout: None,
            order: RecordedOrder::Unit { unit, order, queue },
        }
    }

    pub const fn unit_with_layout(
        seq: u32,
        unit: Option<EntityId>,
        order: Order,
        seen: Tick,
        layout: Option<u32>,
        queue: QueueMode,
    ) -> Self {
        Self {
            seq,
            seen,
            layout,
            order: RecordedOrder::Unit { unit, order, queue },
        }
    }

    pub const fn seat(seq: u32, order: SeatOrder, seen: Tick) -> Self {
        Self {
            seq,
            seen,
            layout: None,
            order: RecordedOrder::Seat(order),
        }
    }

    pub fn cheat(seq: u32, unit: Option<EntityId>, cheat: Cheat, seen: Tick) -> Self {
        Self {
            seq,
            seen,
            layout: None,
            order: RecordedOrder::cheat(unit, cheat),
        }
    }

    /// The message that carries it.
    pub fn message(self) -> ClientMsg {
        match self.order {
            RecordedOrder::Unit { unit, order, queue } => ClientMsg::Order {
                seq: self.seq,
                unit,
                order,
                seen: Some(self.seen),
                queue,
                layout: self.layout,
            },
            RecordedOrder::Seat(order) => ClientMsg::SeatOrder {
                seq: self.seq,
                order,
                seen: Some(self.seen),
            },
            RecordedOrder::Cheat { unit, cheat } => ClientMsg::Cheat {
                seq: self.seq,
                unit,
                cheat,
                seen: Some(self.seen),
            },
        }
    }
}

/// Draft-phase command submitted by a seat.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DraftAction {
    /// Select a hero during All Pick, or assign a drafted team hero during Captains Mode `HeroAssign`.
    PickHero(HeroId),
    /// Toggle lock-in / ready during All Pick (requires a picked hero).
    SetReady(bool),
    /// Claim `SeatSlot` as team captain during Captains Mode `CaptainPick`.
    SetCaptain(SeatSlot),
    /// Ban a hero during Captains Mode.
    Ban(HeroId),
    /// Draft a hero into the team's pool during Captains Mode.
    Draft(HeroId),
    /// Pick a hero body or ability during Ability Draft.
    TakeAbility(DraftChoice),
}

/// Match-control command submitted by a seat.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MatchAction {
    /// Request a normal player pause (subject to 3:00 early ban and 5-minute cooldown).
    Pause,
    /// Request unpausing an active pause (subject to 1s min hold and 5s/30s enemy lock).
    Unpause,
    /// Permanently leave the match (cancels during draft/strategy; abandons & checks forfeit in-match).
    Leave,
    /// Request a debug pause (accepted only from bot seats).
    DebugPause,
}

/// Fog-filtered, handle-aliased atomic tick record for one team side.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SideRecord {
    /// Process-local allocator tag for zero-allocation buffer recycling across `Match::project_side`.
    /// Never serialized onto the wire and ignored by equality.
    #[serde(skip)]
    pool_owner: u64,
    pub tick: Tick,
    pub team: Team,
    pub view: WorldView,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_EVENTS_PER_BATCH }>"
    )]
    pub events: Vec<EventKind>,
    /// Orders taken on this tick for this side. Always empty on the live server path (where
    /// key-locked spectators receive per-seat [`ServerMsg::Orders`] separately); populated by
    /// offline replay projection when reconstructing a side's stream from a `.drp` recording.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_ORDERS_TOLD }>")]
    pub orders: Vec<SlotOrder>,
}

impl PartialEq for SideRecord {
    fn eq(&self, other: &Self) -> bool {
        self.tick == other.tick
            && self.team == other.team
            && self.view == other.view
            && self.events == other.events
            && self.orders == other.orders
    }
}

impl Eq for SideRecord {}

impl SideRecord {
    /// Construct a [`SideRecord`] with the given tick, team, view, events, and orders.
    #[must_use]
    pub const fn new(
        tick: Tick,
        team: Team,
        view: WorldView,
        events: Vec<EventKind>,
        orders: Vec<SlotOrder>,
    ) -> Self {
        Self {
            pool_owner: 0,
            tick,
            team,
            view,
            events,
            orders,
        }
    }

    /// Construct an empty [`SideRecord`] for `team`.
    #[must_use]
    pub fn empty(team: Team) -> Self {
        Self {
            pool_owner: 0,
            tick: Tick::ZERO,
            team,
            view: WorldView::default(),
            events: Vec::new(),
            orders: Vec::new(),
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn with_pool_owner(pool_owner: u64, team: Team) -> Self {
        Self {
            pool_owner,
            ..Self::empty(team)
        }
    }

    #[doc(hidden)]
    #[inline]
    pub const fn pool_owner(&self) -> u64 {
        self.pool_owner
    }

    #[doc(hidden)]
    #[inline]
    pub fn tag_pool_owner(&mut self, pool_owner: u64) {
        self.pool_owner = pool_owner;
    }
}

/// Full-map atomic tick record for open spectators and `.drp` replay recordings.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct FullRecord {
    pub tick: Tick,
    pub view: WorldView,
    #[serde(
        deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_EVENTS_PER_BATCH }>"
    )]
    pub events: Vec<EventKind>,
}

impl FullRecord {
    pub const fn new(tick: Tick, view: WorldView, events: Vec<EventKind>) -> Self {
        Self { tick, view, events }
    }
}

impl ClientMsg {
    /// The first postcard message on a connection, sent after both peers
    /// exchange and match the 40-byte raw build preamble.
    pub fn hello(role: Role, name: impl Into<String>, key: Option<SeatKey>) -> ClientMsg {
        ClientMsg::Hello {
            role,
            name: name.into(),
            key,
            agent: None,
        }
    }

    /// A [`ClientMsg::Hello`] carrying an optional opaque agent version string.
    pub fn hello_with_agent(
        role: Role,
        name: impl Into<String>,
        key: Option<SeatKey>,
        agent: Option<String>,
    ) -> ClientMsg {
        ClientMsg::Hello {
            role,
            name: name.into(),
            key,
            agent,
        }
    }
}

/// A client's rendered look-at point and camera distance in the map's render coordinates.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraTarget {
    pub position: Vec2,
    pub height: Fixed,
    pub distance: Fixed,
}

/// Anything a participant can say to the server.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ClientMsg {
    /// First postcard message on a connection after both peers match the raw
    /// 40-byte build preamble.
    Hello {
        /// Why this connection exists.
        role: Role,
        /// Display name for the lobby and the scoreboard, cut to 32 bytes
        /// (see the [`contract`](crate::contract)).
        #[serde(
            deserialize_with = "crate::bounded::string::<_, { crate::MAX_ANNOUNCED_NAME_BYTES }>"
        )]
        name: String,
        /// The key a server with reserved seats asks for, or the server-minted
        /// rejoin key returned in [`ServerMsg::Welcome::rejoin`].
        key: Option<SeatKey>,
        /// Optional opaque agent version string (bots and custom clients).
        #[serde(deserialize_with = "crate::identity::version")]
        agent: Option<String>,
    },
    /// Interactive draft action (All Pick, Captains Mode, or Ability Draft).
    Draft(DraftAction),
    /// Match-level control action (pause, unpause, debug pause, permanent leave).
    Match(MatchAction),
    /// Tell one of the units this seat drives what to do.
    ///
    /// Each unit takes at most one order given unqueued per tick, the last
    /// one accepted, and every queued order given after it (see the
    /// [`contract`](crate::contract)).
    Order {
        /// Chosen by the sender. A [`ServerMsg::OrderRejected`] names the
        /// order by this.
        seq: u32,
        /// Which unit it is for. Absent means the seat's own hero.
        unit: Option<EntityId>,
        /// What to do.
        order: Order,
        /// The tick of the view the order was given on. Absent when the
        /// sender does not say; the server measures no delay from it then.
        seen: Option<Tick>,
        /// How the order interacts with the unit's current action and pending queue.
        queue: QueueMode,
        /// Observed [`OwnUnitView::ability_layout_epoch`](crate::OwnUnitView::ability_layout_epoch)
        /// for ability-slot orders so a button rebind mid-flight is refused instead of misfiring.
        layout: Option<u32>,
    },
    /// Declare that this participant has finished thinking about a tick.
    ///
    /// Only meaningful in [`TickMode::Lockstep`].
    Ack {
        /// The tick being acknowledged.
        tick: Tick,
    },
    /// Choose whose eyes a spectator watches through.
    ///
    /// A seat sets the fog of the snapshots to its side's; absent watches
    /// everything. Borrowed eyes are never told orders. Ignored for a seated
    /// participant and for a spectator whose key fixed its eyes.
    ViewAs {
        /// Which seat to watch as. Absent, or a seat not in the match, for the
        /// whole map.
        seat: Option<SeatSlot>,
    },
    /// Answers a [`ServerMsg::Ping`]. Any message shows the connection is
    /// alive; this one is for a participant with nothing else to say.
    Pong,
    /// Says a line to an audience. The server passes it on as
    /// [`ServerMsg::Heard`], to the speaker too, or refuses it with
    /// [`ServerMsg::SayRefused`] (see the [`contract`](crate::contract)).
    Say(Line),
    /// Asks the server to compress what it sends on this connection from now
    /// on, chat aside, as [`ServerMsg::Compressed`] parts of one stream.
    /// Allowed once the `Hello` is sent; a second one changes nothing.
    Compress(Codec),
    /// Asks the server to answer at once with [`ServerMsg::Echo`] naming the same `id`, so the
    /// sender can time the round trip of the connection.
    Probe { id: u32 },
    /// Report the camera for this seat's recording. It never changes the match or another view.
    Camera(CameraTarget),
    /// Issue a seat-level or team-level order (`Glyph`, `Buyback`, `Scan`, `EjectFromStash`).
    SeatOrder {
        /// Chosen by the sender. A [`ServerMsg::OrderRejected`] names the order by this.
        seq: u32,
        /// The seat-level order to execute.
        order: SeatOrder,
        /// The tick of the view the order was given on.
        seen: Option<Tick>,
    },
    /// Issue a cheat command (honoured only when the match was started with cheats enabled).
    Cheat {
        /// Chosen by the sender. A [`ServerMsg::OrderRejected`] names the order by this.
        seq: u32,
        /// Which unit it is for. Absent means the seat's own hero.
        unit: Option<EntityId>,
        /// The cheat payload.
        cheat: Box<Cheat>,
        /// The tick of the view the order was given on.
        seen: Option<Tick>,
    },
}

/// How a connection's stream is compressed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Codec {
    /// Raw DEFLATE (RFC 1951) with its 32 KiB window, flushed with an empty
    /// stored block after every message or tick the server sends.
    Deflate,
}

/// Anything the server can say to a participant.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ServerMsg {
    /// Accepts a [`ClientMsg::Hello`] and states the terms of the match.
    Welcome {
        /// Handle for this connection: seats are numbered from one in the
        /// order they were taken, watchers apart from them, so the number
        /// says nothing of how many came to watch.
        player_id: PlayerId,
        /// Which seat was assigned. Absent for a spectator.
        slot: Option<SlotId>,
        /// Simulation ticks per second.
        tick_rate: u16,
        /// How the server advances ticks.
        mode: TickMode,
        /// Server-minted key this participant presents in [`ClientMsg::Hello::key`]
        /// to reclaim its seat after a reconnect.
        rejoin: SeatKey,
    },
    /// The current state of the lobby, resent whenever it changes.
    LobbyState {
        /// Every seat, sorted by [`SlotId`].
        #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
        slots: Vec<LobbySlot>,
        /// Whether two seats may pick the same hero. When not, a hero some
        /// seat holds is refused to the others.
        same_heroes: bool,
        /// The state of the selection clock at the moment of sending.
        pick: Box<PickPhase>,
        /// The heroes a seat may pick: the server's pool (every hero when it names none). A pool
        /// of one is a forced pick: the server gives it to each seat as it is taken, ready.
        #[serde(deserialize_with = "crate::bounded::seq::<_, _, 256>")]
        heroes: Vec<HeroId>,
    },
    /// The match has begun.
    MatchStart {
        /// The public description of it.
        info: Box<MatchInfo>,
    },
    /// Atomic per-tick world view and events for one team side (seated players and team-POV
    /// spectators). Also carries same-tick pause updates while the simulation tick is frozen.
    Tick(Box<SideRecord>),
    /// Atomic per-tick full-map world view and events for open spectators and `.drp` replays.
    Spectate(Box<FullRecord>),
    /// An order was not accepted.
    OrderRejected {
        /// Which order, by the sequence number it was sent with.
        seq: u32,
        /// Why.
        reason: RejectReason,
    },
    /// The orders accepted on one tick, as far as the receiver may know
    /// them.
    ///
    /// Sent live only to a spectator whose seat key fixed its eyes, carrying
    /// that seat's orders alone (see the [`contract`](crate::contract)).
    /// Ability-slot orders use HUD/view slot numbering matching tick `tick - 1`.
    Orders {
        /// Which tick they were applied on.
        tick: Tick,
        /// The orders, in the order they were applied: by [`SlotId`], then
        /// in the order each seat gave them.
        #[serde(
            deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_ORDERS_TOLD }>"
        )]
        orders: Vec<SlotOrder>,
    },
    MatchOver {
        /// Which side won. [`Team::Neutral`] for a draw.
        winner: Team,
        /// Final numbers.
        stats: MatchStats,
    },
    /// A participant's connection ended. Every connection is told of a
    /// seat's; of a spectator's or a referee's only the spectators are, as
    /// players in Dota are not told about spectators.
    ParticipantLeft {
        /// Which connection.
        player_id: PlayerId,
        /// Which seat it held. Absent for a spectator. The seat stays in the
        /// match and its hero keeps standing there.
        slot: Option<SlotId>,
    },
    /// Sent about once a second on every connection, whatever else is sent,
    /// so a client hears from a live server even in a quiet lobby. A
    /// participant answers with [`ClientMsg::Pong`] (or any other message);
    /// one that stays silent too long is disconnected.
    Ping,
    /// Refuses a [`ClientMsg::Hello`]: the connection closes after it.
    Refused {
        /// Why: [`RejectReason::NotAdmitted`] or [`RejectReason::SeatHeld`].
        reason: RejectReason,
    },
    /// A line said to this connection's audience. Never compressed.
    Heard(Heard),
    /// The line this connection said last was not passed on.
    SayRefused { reason: SayRefusal },
    /// The next bytes of this connection's compressed stream, once it asked
    /// for one with [`ClientMsg::Compress`]: they unpack into whole frames of
    /// server messages, the way the connection itself carries them, and the
    /// stream is flushed at the end of each part, so a part never ends inside
    /// a frame of the next (see the [`contract`](crate::contract)).
    Compressed(
        #[serde(deserialize_with = "crate::bounded::bytes::<_, { crate::MAX_PAYLOAD_LEN }>")]
        Vec<u8>,
    ),
    /// The answer to a [`ClientMsg::Probe`], carrying its `id`. Sent ahead of anything still
    /// queued for the connection, but behind a frame already going out.
    Echo { id: u32 },
    /// Tells that an order was received, the moment the connection's network side read it: before
    /// the simulation has seen it, so it says nothing of whether the order is valid (a refusal
    /// follows as [`ServerMsg::OrderRejected`]) and answers a round trip, not a tick. Sent ahead
    /// of anything still queued, once for every [`ClientMsg::Order`] that passed the
    /// connection's allowance.
    OrderReceived {
        /// The order, by the sequence number it was sent with.
        seq: u32,
        /// The earliest tick the order can take effect on: the one after the tick the world stood
        /// on when the order was read. A server that delays orders on purpose
        /// (`--order-delay-ticks`) carries it out later still; the first snapshot after it tells
        /// the measured delay ([`WorldView::order_delays`](crate::WorldView::order_delays)).
        tick: Tick,
        /// When it was read, in microseconds since the connection opened, on the server's
        /// monotonic clock.
        at_us: u64,
    },
    /// The match was ended from outside, before it was played to a winner or a draw: the last
    /// message of the connection, as [`ServerMsg::MatchOver`] is of a match played out, and it
    /// ends the match for the client the same way (nothing is dialled again). The ending is
    /// nobody's win or loss; `reason` says who ended it.
    MatchAborted {
        /// Who ended the match.
        reason: AbortReason,
        /// The numbers of the match up to its end. Absent when it ended before the match began
        /// (in the lobby or the picks), where there are none.
        stats: Option<MatchStats>,
    },
    /// The match will be ended at its time limit unless it is over before: sent once to each
    /// connection, a few minutes ahead to those held then, and on admission, with the time that
    /// is left, to one admitted after (a seat dialing again, a mid-match spectator). It follows the
    /// server's wall clock, not the game's, and is no part of the simulation or of a replay.
    TimeLimitNear {
        /// Seconds left until the match is ended by [`AbortReason::TimeLimit`].
        remaining_secs: u32,
    },
    /// The public identity of one seat, also sent to spectators who join mid-match.
    SeatIdentity(crate::SeatIdentity),
    /// Sparse readiness for currently visible foreign units sent to a bot seat.
    WorkshopCastability(WorkshopCastabilityView),
    /// Authoritative reconnect handoff sent to a returning seat in place of guessing which
    /// prior orders were committed vs lost.
    Resumed {
        /// Contiguous sequence number committed by the server for the seat's prior connection.
        committed: u32,
        /// Explicit recent order outcomes up to `baseline.tick`.
        #[serde(
            deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_RESUMED_FATES }>"
        )]
        fates: Vec<OrderFate>,
        /// Pinned side snapshot and events baseline at the tick of resumption (including `scans`).
        baseline: Box<SideRecord>,
    },
}

/// Authoritative fate of one submitted order reported during [`ServerMsg::Resumed`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OrderFate {
    pub seq: u32,
    pub tick: Tick,
    pub rejected: Option<RejectReason>,
}

impl ServerMsg {
    /// Variant index of [`ServerMsg::Tick`] in postcard encoding.
    const TICK_VARIANT: u32 = 3;

    /// Encodes a [`ServerMsg::Tick`] wire frame for `record` with an empty `orders` list,
    /// avoiding cloning `record.view` or `record.events` on the live server hot path.
    pub fn encode_tick_without_orders_frame(
        record: &SideRecord,
    ) -> Result<Vec<u8>, crate::CodecError> {
        Self::encode_tick_parts_frame(record.tick, record.team, &record.view, &record.events, &[])
    }

    /// Encodes a [`ServerMsg::Tick`] wire frame from borrowed parts without cloning.
    pub fn encode_tick_parts_frame(
        tick: Tick,
        team: Team,
        view: &WorldView,
        events: &[EventKind],
        orders: &[SlotOrder],
    ) -> Result<Vec<u8>, crate::CodecError> {
        #[derive(Serialize)]
        struct SideRecordRef<'a> {
            tick: Tick,
            team: Team,
            view: &'a WorldView,
            events: &'a [EventKind],
            orders: &'a [SlotOrder],
        }
        struct TickMsgRef<'a>(SideRecordRef<'a>);
        impl Serialize for TickMsgRef<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_newtype_variant(
                    "ServerMsg",
                    ServerMsg::TICK_VARIANT,
                    "Tick",
                    &self.0,
                )
            }
        }
        crate::encode_frame_to_vec(&TickMsgRef(SideRecordRef {
            tick,
            team,
            view,
            events,
            orders,
        }))
    }

    /// Variant index of [`ServerMsg::Spectate`] in postcard encoding.
    const SPECTATE_VARIANT: u32 = 4;

    /// Encodes a [`ServerMsg::Spectate`] wire frame from borrowed view and event slices without
    /// cloning.
    pub fn encode_spectate_frame(
        tick: Tick,
        view: &WorldView,
        events: &[EventKind],
    ) -> Result<Vec<u8>, crate::CodecError> {
        #[derive(Serialize)]
        struct FullRecordRef<'a> {
            tick: Tick,
            view: &'a WorldView,
            events: &'a [EventKind],
        }
        struct SpectateMsgRef<'a>(Tick, &'a WorldView, &'a [EventKind]);
        impl Serialize for SpectateMsgRef<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let inner = FullRecordRef {
                    tick: self.0,
                    view: self.1,
                    events: self.2,
                };
                serializer.serialize_newtype_variant(
                    "ServerMsg",
                    ServerMsg::SPECTATE_VARIANT,
                    "Spectate",
                    &inner,
                )
            }
        }
        crate::encode_frame_to_vec(&SpectateMsgRef(tick, view, events))
    }
}

/// Workshop readiness for currently visible foreign units in one side's snapshot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WorkshopCastabilityView {
    pub tick: Tick,
    pub team: Team,
    /// Sorted by entity handle. Omitted units have no ready spells or equipment to disclose.
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_VIEW_UNITS }>")]
    pub units: Vec<(EntityId, WorkshopCastability)>,
}

/// Boolean readiness in the visible ability bar and the [`ItemSlot`] namespace.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct WorkshopCastability {
    /// One bit per entry of [`crate::UnitView::abilities`].
    pub abilities: u8,
    /// One bit per [`ItemSlot`], including the TP and neutral slots.
    pub items: u32,
}

impl WorkshopCastability {
    pub fn ability(self, slot: AbilitySlot) -> bool {
        self.abilities & 1u8.checked_shl(u32::from(slot.index())).unwrap_or(0) != 0
    }

    pub fn item(self, slot: ItemSlot) -> bool {
        self.items & 1u32.checked_shl(u32::from(slot.index())).unwrap_or(0) != 0
    }
}

/// Who ended a match that was not played to its end ([`ServerMsg::MatchAborted`]).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AbortReason {
    /// The time limit the server was given ran out.
    TimeLimit,
    /// The service that runs the server asked it to end the match (an operator, a shutdown).
    Stopped,
    /// An internal error inside the match aborted only that match.
    Internal,
}

/// What the recorder knows about a player's view.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayCamera {
    Target(CameraTarget),
    /// Dota records the pawn's eye position on the plane and its ground height in the map's
    /// render coordinates, along with the controller's zoom amount. Its client calculates
    /// the remaining camera transform.
    DotaEye {
        eye: Vec2,
        ground: Fixed,
        zoom: Fixed,
    },
}

/// One frame of a replay file.
///
/// A replay file begins with a raw 56-byte [`ReplayHeader`](crate::ReplayHeader), followed by a
/// sequence of frames carrying one record each, framed like the socket. A server writes the frames
/// as one Zstandard stream (RFC 8878); a player takes them so or plain, telling the two apart by
/// the bytes immediately after the header (see the [`contract`](crate::contract)).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ReplayRecord {
    /// A message from the recorded match, usually of the fogless spectator stream.
    /// A Workshop castability message is scoped to the side named in its payload.
    Msg(ServerMsg),
    /// The orders the server accepted on one tick. Ability-slot orders use
    /// HUD/view slot numbering matching the projected ability bar on `tick - 1`.
    Orders {
        /// Which tick they were applied on.
        tick: Tick,
        /// The orders, in the order they were applied: by [`SlotId`], then
        /// in the order each seat gave them.
        #[serde(
            deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_ORDERS_TOLD }>"
        )]
        orders: Vec<SlotOrder>,
    },
    /// A line said in the lobby or the match, recorded as the server took it
    /// in, among the records of the tick it stood on.
    Heard(Heard),
    /// A permanent departure accepted at this tick. Recorded even if the match has no result.
    Leave { tick: Tick, slot: SlotId },
    /// What the fogless recording of a tick cannot tell a side's replay, on the record before
    /// that tick's snapshot. Written only when there is a fact to tell, and never sent to a
    /// seat: a seat's own view already carries what it tells.
    ///
    /// A stream without it, such as one converted from a Dota replay, is projected from the
    /// snapshot alone.
    SideFacts(SideFacts),
    /// The camera of one seat at this tick. It never reaches a live spectator stream.
    Camera {
        tick: Tick,
        slot: SlotId,
        view: ReplayCamera,
    },
    /// The first record of every Zstandard frame after the first: the stream can be read from
    /// here, and the `records` records after it are what a viewer starting here needs that the
    /// records of later ticks do not tell (the match's opening records, the latest state of
    /// each kind, the snapshot of `tick`). A reader that came through the frames before skips
    /// them; the frame's later records begin with tick `tick + 1`.
    Keyframe { tick: Tick, records: u32 },
    /// The orders of a tick that the source of a converted recording does not tell, only what came
    /// of them (a talent learned, an item bought through the quickbuy): their places in the
    /// `orders` of that tick, ascending. On the record right after [`Orders`](Self::Orders), and
    /// never written by a server, which records every order as given.
    InferredOrders {
        tick: Tick,
        #[serde(
            deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_ORDERS_TOLD }>"
        )]
        orders: Vec<u16>,
    },
    /// What a seat has in its quickbuy from this tick on, in the order it is to be bought. Like
    /// the camera it is the player's own: it never reaches a live spectator stream, and no
    /// server knows it.
    Quickbuy {
        tick: Tick,
        slot: SlotId,
        #[serde(
            deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_QUICKBUY_ITEMS }>"
        )]
        items: Vec<QuickbuyItem>,
    },
    /// Wall time elapsed since the lobby opened, emitted alongside pre-match lobby records.
    LobbyClock { since_open: GameSpan },
    /// Additional pre-match draft facts (public bans, team-hidden bans/intentions, lane plans).
    /// Enemy `considered`, `inspected`, and `lanes` entries are stripped in team-POV replays.
    DraftFacts(Box<DraftFacts>),
}

/// Additional pre-match draft facts stored in [`ReplayRecord::DraftFacts`].
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct DraftFacts {
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_DRAFT_HEROES }>")]
    pub bans: Vec<(Option<Team>, HeroId)>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_DRAFT_HEROES }>")]
    pub hidden: Vec<(Team, HeroId)>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub considered: Vec<(SlotId, HeroId)>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub inspected: Vec<(SlotId, HeroId)>,
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SEATS }>")]
    pub lanes: Vec<(SlotId, LaneId)>,
}

/// One item of a quickbuy (see [`ReplayRecord::Quickbuy`]).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuickbuyItem {
    /// What a shop sells.
    pub item: ItemId,
    /// The item it is bought to build, when it is for one.
    pub part_of: Option<ItemId>,
}

/// The facts of one tick that a side's replay needs and the snapshot of everything cannot give
/// (see [`ReplayRecord::SideFacts`]).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct SideFacts {
    /// The tick of the snapshot these facts belong to.
    pub tick: Tick,
    /// Each illusion with the hero it shows as. The snapshot names its controller, who is
    /// not that hero's seat when another unit made it (a Scepter Phantasm of an ally).
    #[serde(deserialize_with = "crate::bounded::seq::<_, _, { crate::limits::MAX_SIDE_IMAGES }>")]
    pub images: Vec<(EntityId, EntityId)>,
    /// The abilities, in order, that the other side is told a unit has, for each unit whose
    /// bar differs from the one the snapshot shows its own side. A hero in Amphibian
    /// Rhapsody shows its songs to its own side and its base abilities to the other.
    #[serde(
        deserialize_with = "crate::bounded::pairs_of_seq::<_, _, _, { crate::limits::MAX_SIDE_BARS }, { crate::limits::MAX_ABILITY_SLOTS }>"
    )]
    pub enemy_bars: Vec<(EntityId, Vec<AbilityId>)>,
}

impl SideFacts {
    /// Whether there is nothing to tell: such facts are not recorded.
    pub fn is_empty(&self) -> bool {
        self.images.is_empty() && self.enemy_bars.is_empty()
    }
}
