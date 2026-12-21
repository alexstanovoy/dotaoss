//! Network seat identity, reservations, and the mapping between wire and match slots.
//!
//! All draft rules, hero picks, readiness, and pre-match timers live exclusively inside
//! [`crate::Match`] ([`crate::draft`]).

use dotaoss_proto::{HeroId, LobbySlot, PlayerId, Role, SeatKey, SlotId, Team};

/// The hero a dummy seat plays: Shadow Fiend.
pub const DUMMY_HERO: HeroId = HeroId::SHADOW_FIEND;

/// One seat of the match and who currently holds it.
#[derive(Clone, Debug)]
pub struct RosterSeat {
    pub slot: SlotId,
    pub team: Team,
    /// The connection holding it. Absent while open.
    pub player: Option<PlayerId>,
    /// Display name of the holder. Empty while open.
    pub name: String,
    pub version: Option<String>,
    /// Absent while open.
    pub role: Option<Role>,
    /// A seat nobody holds: ready from the start, its hero stays put and never acts.
    pub dummy: bool,
    /// The key minted by the server for an unreserved seat, which takes the
    /// seat back after a lost connection, also mid-match.
    pub claim: Option<SeatKey>,
}

impl RosterSeat {
    /// Hands the seat to a connection. The name is cleaned and cut to
    /// [`dotaoss_core::rules::MAX_SHOWN_NAME_BYTES`] ([`dotaoss_core::clean_name`]).
    pub fn hold(&mut self, player: PlayerId, name: String, role: Role, version: Option<String>) {
        self.player = Some(player);
        self.name = dotaoss_core::clean_name(&name);
        self.role = Some(role);
        self.version = version;
    }

    pub fn identity(&self) -> dotaoss_proto::SeatIdentity {
        dotaoss_proto::SeatIdentity {
            slot: self.slot,
            name: self.name.clone(),
            bot: self.role == Some(Role::Bot),
            version: self.version.clone(),
        }
    }
}

/// Whether a connecting client may supply the display version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VersionSource {
    Client,
    Fixed(Option<String>),
}

impl Default for VersionSource {
    /// Nothing is trusted unless a reservation says so.
    fn default() -> Self {
        Self::Fixed(None)
    }
}

/// A seat held back for whoever presents its key.
#[derive(Clone, Debug)]
pub struct ReservedSeat {
    /// What entitles a connection to the seat.
    pub key: SeatKey,
    /// The name whoever holds the seat is shown under.
    pub name: String,
    /// The side the seat plays on.
    pub team: Team,
    /// The kind of player the seat is for: [`Role::Bot`] or [`Role::Player`]
    /// (a human). A `Hello` of the other role is refused. Absent admits both.
    pub kind: Option<Role>,
    pub version: VersionSource,
}

/// All seats, and the `PlayerId` to `SlotId` mapping.
///
/// The simulation never sees a `PlayerId`; this is where network identity stops.
#[derive(Clone, Debug)]
pub struct Roster {
    /// Every seat, sorted by slot.
    pub seats: Vec<RosterSeat>,
}

impl Roster {
    /// An empty roster: even slots are Radiant, odd are Dire. With `dummy`
    /// the last seat is a dummy seat playing [`DUMMY_HERO`].
    ///
    /// [`Roster::reserved`] seats each reservation on its own side instead.
    pub fn new(players: u8, dummy: bool) -> Roster {
        let mut roster = Roster {
            seats: (0..players)
                .map(|i| RosterSeat {
                    slot: SlotId::new(i).expect("roster player count fits MAX_SEATS"),
                    team: if i.is_multiple_of(2) {
                        Team::Radiant
                    } else {
                        Team::Dire
                    },
                    player: None,
                    name: String::new(),
                    version: None,
                    role: None,
                    dummy: false,
                    claim: None,
                })
                .collect(),
        };
        if dummy && let Some(seat) = roster.seats.last_mut() {
            seat.dummy = true;
            seat.name = "dummy".to_string();
            seat.role = Some(Role::Bot);
        }
        roster
    }

    /// An empty roster of reserved seats, each on its reservation's side.
    pub fn reserved(reserved: &[ReservedSeat]) -> Roster {
        let players = u8::try_from(reserved.len()).expect("at most 255 reserved seats");
        let mut roster = Roster::new(players, false);
        for (seat, reservation) in roster.seats.iter_mut().zip(reserved) {
            seat.team = reservation.team;
        }
        roster
    }

    /// Whether any seat is held by a connection.
    pub fn anyone_seated(&self) -> bool {
        self.seats.iter().any(|s| s.player.is_some())
    }

    /// The seats of `reserved` that no connection holds: each was kept for someone who has not
    /// come. None without reservations, whose seats nobody is expected at.
    pub fn absent(&self, reserved: &[ReservedSeat]) -> Vec<SlotId> {
        if reserved.is_empty() {
            return Vec::new();
        }
        self.seats
            .iter()
            .filter(|seat| seat.player.is_none())
            .map(|seat| seat.slot)
            .collect()
    }

    /// The seat a key is reserved for. Every reservation is compared, so the time
    /// taken does not tell which one matched.
    pub fn seat_for_key(&self, reserved: &[ReservedSeat], key: &SeatKey) -> Option<SlotId> {
        let mut found = None;
        for (seat, reservation) in self.seats.iter().zip(reserved) {
            if reservation.key == *key {
                found = Some(seat.slot);
            }
        }
        found
    }

    /// The unreserved seat a key claimed. Every claim is compared, so the
    /// time taken does not tell which one matched.
    pub fn seat_for_claim(&self, key: &SeatKey) -> Option<SlotId> {
        let mut found = None;
        for seat in &self.seats {
            if seat.claim.as_ref() == Some(key) {
                found = Some(seat.slot);
            }
        }
        found
    }

    /// The seat a connection holds.
    pub fn seat_of(&self, player: PlayerId) -> Option<&RosterSeat> {
        self.seats.iter().find(|s| s.player == Some(player))
    }

    /// The seat a connection holds, for updating.
    pub fn seat_of_mut(&mut self, player: PlayerId) -> Option<&mut RosterSeat> {
        self.seats.iter_mut().find(|s| s.player == Some(player))
    }

    /// The first open seat, if any.
    pub fn free_seat_mut(&mut self) -> Option<&mut RosterSeat> {
        self.seats
            .iter_mut()
            .find(|s| s.player.is_none() && !s.dummy)
    }

    /// A connection can leave a running game while its seat identity remains public.
    pub fn disconnect(&mut self, player: PlayerId) {
        if let Some(seat) = self.seat_of_mut(player) {
            seat.player = None;
        }
    }

    /// Opens whatever seat a connection held, clearing its lobby identity.
    pub fn release(&mut self, player: PlayerId) {
        if let Some(seat) = self.seat_of_mut(player) {
            seat.player = None;
            seat.name.clear();
            seat.version = None;
            seat.role = None;
        }
    }

    /// Closes the roster to the players seated: when somebody holds a seat, none lies empty below
    /// the last held one and every held seat satisfies `is_ready`, drops the seats after the last
    /// held one and returns the new seat count.
    pub fn close_to_seated(&mut self, is_ready: impl Fn(SlotId) -> bool) -> Option<usize> {
        let last = self.seats.iter().rposition(|s| s.player.is_some())?;
        let held = &self.seats[..=last];
        if !held.iter().all(|s| s.player.is_some() && is_ready(s.slot)) {
            return None;
        }
        let keep = last + 1;
        self.seats.truncate(keep);
        Some(keep)
    }

    /// Whether every seat is held (a dummy needs no holder).
    pub fn all_held(&self) -> bool {
        self.seats.iter().all(|s| s.dummy || s.player.is_some())
    }

    /// Projects network seat identities combined with [`crate::Match::draft_seat_state`] onto
    /// wire [`LobbySlot`] rows.
    pub fn lobby_slots(
        &self,
        seat_state: impl Fn(SlotId) -> (Option<HeroId>, bool),
    ) -> Vec<LobbySlot> {
        self.seats
            .iter()
            .map(|s| {
                let (hero, ready) = seat_state(s.slot);
                LobbySlot {
                    slot: s.slot,
                    team: s.team,
                    name: s.name.clone(),
                    role: s.role,
                    hero,
                    ready,
                }
            })
            .collect()
    }
}
