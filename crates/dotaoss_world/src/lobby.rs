//! Seats, picks, readiness, and the mapping between wire and match identity.

use dotaoss_proto::{
    GameSpan, HeroId, LobbySlot, PickPhase, PlayerId, Role, SeatKey, SlotId, Team, TickRate, Ticks,
};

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
    /// Absent until picked.
    pub hero: Option<HeroId>,
    pub ready: bool,
    /// Whether the pick is final: it was made, or stood, while the seat was
    /// ready. It stays so when readiness is withdrawn or the holder changes,
    /// so the last to ready cannot wait for the others' picks and switch.
    pub pick_locked: bool,
    /// Whole seconds the seat picked after the selection time ran out; it
    /// starts the match with that much penalty gold less.
    pub late_secs: u32,
    /// A seat nobody holds: ready from the start, its hero stays put and never acts.
    pub dummy: bool,
    /// The key minted by the server for an unreserved seat, which takes the
    /// seat back after a lost connection, also mid-match.
    pub claim: Option<SeatKey>,
    /// Whether this seat needs a one-shot neutral crafting catch-up after rejoining mid-match.
    pub needs_neutral_sync: bool,
}

impl RosterSeat {
    /// Hands the seat to a connection, not yet ready; its pick stays. The
    /// name is cleaned and cut to [`dotaoss_core::rules::MAX_SHOWN_NAME_BYTES`]
    /// ([`dotaoss_core::clean_name`]).
    pub fn hold(&mut self, player: PlayerId, name: String, role: Role, version: Option<String>) {
        self.player = Some(player);
        self.name = dotaoss_core::clean_name(&name);
        self.role = Some(role);
        self.version = version;
        self.ready = false;
        self.needs_neutral_sync = false;
    }
}

impl RosterSeat {
    pub fn identity(&self) -> dotaoss_proto::SeatIdentity {
        dotaoss_proto::SeatIdentity {
            slot: self.slot,
            name: self.name.clone(),
            bot: self.role == Some(Role::Bot),
            version: self.version.clone(),
        }
    }
    /// Gives the seat the hero a forced pick names, final and ready: nothing is left to choose.
    pub fn force(&mut self, hero: Option<HeroId>) {
        if let Some(hero) = hero {
            self.hero = Some(hero);
            self.pick_locked = true;
            self.ready = true;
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
/// The simulation never sees a `PlayerId`; this is where network identity
/// stops.
#[derive(Clone, Debug)]
pub struct Roster {
    /// Every seat, sorted by slot.
    pub seats: Vec<RosterSeat>,
}

impl Roster {
    /// An empty roster: even slots are Radiant, odd are Dire. With `dummy`
    /// the last seat is a ready dummy playing [`DUMMY_HERO`].
    ///
    /// [`Roster::reserved`] seats each reservation on its own side instead.
    pub fn new(players: u8, dummy: bool) -> Roster {
        let mut roster = Roster {
            seats: (0..players)
                .map(|i| RosterSeat {
                    slot: SlotId(i),
                    team: if i.is_multiple_of(2) {
                        Team::Radiant
                    } else {
                        Team::Dire
                    },
                    player: None,
                    name: String::new(),
                    version: None,
                    role: None,
                    hero: None,
                    ready: false,
                    pick_locked: false,
                    late_secs: 0,
                    dummy: false,
                    claim: None,
                    needs_neutral_sync: false,
                })
                .collect(),
        };
        if dummy && let Some(seat) = roster.seats.last_mut() {
            seat.dummy = true;
            seat.name = "dummy".to_string();
            seat.role = Some(Role::Bot);
            seat.hero = Some(DUMMY_HERO);
            seat.ready = true;
            seat.pick_locked = true;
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

    /// Opens whatever seat a connection held; its pick stays.
    pub fn release(&mut self, player: PlayerId) {
        if let Some(seat) = self.seat_of_mut(player) {
            seat.player = None;
            seat.name.clear();
            seat.version = None;
            seat.role = None;
            seat.ready = false;
        }
    }

    /// Closes the roster to the players seated: when somebody holds a seat, none lies empty below
    /// the last held one and every held seat is ready, the seats after the last held one are
    /// dropped (they get no hero) and this answers true.
    pub fn close_to_seated(&mut self) -> bool {
        let Some(last) = self.seats.iter().rposition(|s| s.player.is_some()) else {
            return false;
        };
        let held = &self.seats[..=last];
        if !held.iter().all(|s| s.player.is_some() && s.ready) {
            return false;
        }
        self.seats.truncate(last + 1);
        true
    }

    /// Whether every seat is held (a dummy needs no holder).
    pub fn all_held(&self) -> bool {
        self.seats.iter().all(|s| s.dummy || s.player.is_some())
    }

    /// Whether every seat has a hero.
    pub fn all_picked(&self) -> bool {
        self.seats.iter().all(|s| s.hero.is_some())
    }

    /// Whether any seat holds this hero.
    pub fn holds(&self, hero: HeroId) -> bool {
        self.seats.iter().any(|s| s.hero == Some(hero))
    }

    /// Applies a pick after checking that the hero is on the permitted roster.
    pub fn pick(
        &mut self,
        player: PlayerId,
        hero: HeroId,
        same_heroes: bool,
        late_secs: u32,
        past_selection: bool,
    ) -> bool {
        if !same_heroes && self.taken_by_other(player, hero) {
            return false;
        }
        let Some(seat) = self
            .seat_of_mut(player)
            .filter(|seat| !seat.pick_locked && seat.hero != Some(hero))
        else {
            return false;
        };
        if seat.hero.is_none() {
            seat.late_secs = late_secs;
        }
        seat.hero = Some(hero);
        seat.pick_locked = seat.ready || past_selection;
        true
    }

    pub fn set_ready(&mut self, player: PlayerId, ready: bool) -> bool {
        let Some(seat) = self.seat_of_mut(player).filter(|seat| seat.ready != ready) else {
            return false;
        };
        seat.ready = ready;
        seat.pick_locked |= ready && seat.hero.is_some();
        true
    }

    /// Whether another seat than `player`'s holds this hero.
    pub fn taken_by_other(&self, player: PlayerId, hero: HeroId) -> bool {
        self.seats
            .iter()
            .any(|s| s.hero == Some(hero) && s.player != Some(player))
    }

    /// Whether every seat is held, picked and ready with its pick.
    pub fn all_locked_in(&self) -> bool {
        self.all_held() && self.all_picked() && self.seats.iter().all(|s| s.ready)
    }

    /// Whether every seat is a dummy or held by a bot: a game of bots alone
    /// has no tactical phase.
    pub fn only_bots(&self) -> bool {
        self.seats
            .iter()
            .all(|s| s.dummy || s.role == Some(Role::Bot))
    }

    /// The lobby as the wire sees it.
    pub fn lobby_slots(&self) -> Vec<LobbySlot> {
        self.seats
            .iter()
            .map(|s| LobbySlot {
                slot: s.slot,
                team: s.team,
                name: s.name.clone(),
                role: s.role,
                hero: s.hero,
                ready: s.ready,
            })
            .collect()
    }

    /// The picks. Panics unless every seat has picked.
    pub fn picks(&self) -> Vec<dotaoss_proto::Pick> {
        self.seats
            .iter()
            .map(|s| dotaoss_proto::Pick {
                slot: s.slot,
                team: s.team,
                hero: s.hero.expect("picks are read only when all are ready"),
            })
            .collect()
    }
}

const fn ticks_to_left_ms(rem_ticks: u64) -> u32 {
    let clamped = if rem_ticks > u32::MAX as u64 {
        u32::MAX
    } else {
        rem_ticks as u32
    };
    match TickRate::DOTA.span(Ticks::new(clamped)) {
        Ok(span) => span.millis(),
        Err(_) => u32::MAX,
    }
}

/// Pure host-tick lobby selection clock used by network hosts before `Match` starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyClock {
    /// Not every seat has been held yet; selection has not started.
    Waiting,
    /// Seats pick freely until `ends_tick`.
    Selecting { ends_tick: u64 },
    /// Captains Mode draft and hero assignment (driven on 30 Hz host ticks).
    CaptainsMode,
    /// Selection ran out at `since_tick`; unpicked seats lose starting gold until `ends_tick`.
    Late { since_tick: u64, ends_tick: u64 },
    /// Every pick is final; the match starts at `ends_tick`.
    Tactical { ends_tick: u64 },
}

impl LobbyClock {
    /// Starts selection at `now_tick` for `select_ticks` host ticks.
    #[inline]
    pub const fn start(now_tick: u64, select_ticks: u32) -> Self {
        Self::Selecting {
            ends_tick: now_tick.saturating_add(select_ticks as u64),
        }
    }

    /// Transitions from selection expiry at `ends_tick` into the late-pick penalty window.
    #[inline]
    pub const fn run_out(ends_tick: u64, penalty_ticks: u32) -> Self {
        Self::Late {
            since_tick: ends_tick,
            ends_tick: ends_tick.saturating_add(penalty_ticks as u64),
        }
    }

    /// Transitions into the strategy / tactical phase at `now_tick`.
    #[inline]
    pub const fn tactical(now_tick: u64, tactical_ticks: u32) -> Self {
        Self::Tactical {
            ends_tick: now_tick.saturating_add(tactical_ticks as u64),
        }
    }

    /// Host tick at which the clock next transitions on its own.
    #[inline]
    pub const fn due_tick(&self) -> Option<u64> {
        match *self {
            Self::Selecting { ends_tick }
            | Self::Late { ends_tick, .. }
            | Self::Tactical { ends_tick } => Some(ends_tick),
            Self::Waiting | Self::CaptainsMode => None,
        }
    }

    /// Whole seconds elapsed in the late-pick penalty window at `now_tick`, capped at its end.
    #[inline]
    pub const fn late_secs(&self, now_tick: u64) -> u32 {
        match *self {
            Self::Late {
                since_tick,
                ends_tick,
            } => {
                let capped = if now_tick < ends_tick {
                    now_tick
                } else {
                    ends_tick
                };
                (capped.saturating_sub(since_tick) / (TickRate::DOTA.per_second() as u64)) as u32
            }
            _ => 0,
        }
    }

    /// Whether picks become immediately locked as soon as they are made.
    #[inline]
    pub const fn is_past_selection(&self) -> bool {
        !matches!(
            self,
            Self::Waiting | Self::Selecting { .. } | Self::CaptainsMode
        )
    }

    /// Wire [`PickPhase`] projection at `now_tick`.
    #[inline]
    pub const fn phase(&self, now_tick: u64) -> PickPhase {
        match *self {
            Self::Waiting | Self::CaptainsMode => PickPhase::Waiting,
            Self::Selecting { ends_tick } => PickPhase::Selecting {
                left: GameSpan::from_millis(ticks_to_left_ms(ends_tick.saturating_sub(now_tick))),
            },
            Self::Late { ends_tick, .. } => PickPhase::Late {
                left: GameSpan::from_millis(ticks_to_left_ms(ends_tick.saturating_sub(now_tick))),
            },
            Self::Tactical { ends_tick } => PickPhase::Tactical {
                left: GameSpan::from_millis(ticks_to_left_ms(ends_tick.saturating_sub(now_tick))),
            },
        }
    }
}

/// Converts a millisecond wait to 30 Hz host ticks, rounding up via [`TickRate::DOTA`].
#[inline]
pub const fn lobby_ms_to_ticks_ceil(ms: u32) -> u32 {
    TickRate::DOTA.ticks_ceil(GameSpan::from_millis(ms)).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draft::{
        AD_PICK_TIMEOUT_TICKS, ALL_PICK_PENALTY_TICKS, ALL_PICK_SELECT_TICKS, STRATEGY_TICKS,
    };

    #[test]
    fn lobby_clock_ticks_match_dota_7029_constants() {
        assert_eq!(ALL_PICK_SELECT_TICKS, 2_250);
        assert_eq!(ALL_PICK_PENALTY_TICKS, 900);
        assert_eq!(STRATEGY_TICKS, 900);
        assert_eq!(AD_PICK_TIMEOUT_TICKS, 210);

        let clock = LobbyClock::start(100, ALL_PICK_SELECT_TICKS);
        assert_eq!(clock.due_tick(), Some(2_350));
        assert_eq!(
            clock.phase(100),
            PickPhase::Selecting {
                left: dotaoss_proto::GameSpan::from_millis(75_000)
            }
        );
        assert!(!clock.is_past_selection());

        let late = LobbyClock::run_out(2_350, ALL_PICK_PENALTY_TICKS);
        assert_eq!(late.due_tick(), Some(3_250));
        assert!(late.is_past_selection());
        assert_eq!(late.late_secs(2_350 + 29), 0);
        assert_eq!(late.late_secs(2_350 + 30), 1);
        assert_eq!(late.late_secs(2_350 + 900), 30);
        assert_eq!(late.late_secs(2_350 + 9_000), 30);
        assert_eq!(
            late.phase(2_350 + 300),
            PickPhase::Late {
                left: dotaoss_proto::GameSpan::from_millis(20_000)
            }
        );
    }
}
