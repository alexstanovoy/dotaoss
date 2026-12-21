//! Deterministic host-tick match pause state machine (Dota 7.42a / build 7029).
//!
//! No wall clock: all pause durations, locks, minimum hold, auto-resume, and
//! resume countdowns advance strictly on 30 Hz host ticks.

use dotaoss_proto::{
    MAX_SEATS, PAUSE_RESUME_TICKS, PAUSE_UNPAUSE_LOCK_TICKS, PauseView, SlotId, Team, Ticks,
};

/// Per-seat pause cooldown in simulation ticks (5 minutes at 30 Hz).
pub const PAUSE_COOLDOWN_TICKS: u32 = 9_000;
/// Dota 7.42a: pausing is disallowed during the first 3:00 of game time when nobody is disconnected.
pub const EARLY_PAUSE_BAN_TICKS: u32 = 180 * 30;
/// Dota 7.42a: minimum 1 second pause before any player may unpause (30 host ticks).
pub const PAUSE_MIN_TICKS: u32 = 30;
/// Dota 7.42a: enemies cannot unpause for 5 seconds even without a disconnect (150 host ticks).
pub const PAUSE_NORMAL_LOCK_TICKS: u16 = 5 * 30;
/// Dota 7.42a: pause auto-resumes after 300 seconds (9,000 host ticks).
pub const PAUSE_MAX_TICKS: u32 = 300 * 30;
/// Dota 7.42a: disconnected player grace window before automatic abandon (5 minutes = 9,000 sim ticks).
pub const DISCONNECT_ABANDON_TICKS: u32 = 5 * 60 * 30;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchPause {
    active: Option<ActivePause>,
    next_pause: [u32; MAX_SEATS],
    team_locks: [Option<u64>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ActivePause {
    started_host_tick: u64,
    team: Team,
    slot: SlotId,
    normal_lock_until: u64,
    lock_until: Option<u64>,
    resume_at: Option<u64>,
}

fn team_slot(team: Team) -> usize {
    usize::from(team == Team::Dire)
}

impl MatchPause {
    /// Whether a pause is currently active (including during its resume countdown).
    #[inline]
    pub const fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// The team that initiated the active pause, if paused.
    #[inline]
    pub fn active_team(&self) -> Option<Team> {
        self.active.as_ref().map(|active| active.team)
    }

    /// Remaining host ticks until the active resume countdown completes, if resuming.
    pub fn ticks_until_resume(&self, host_tick: u64) -> Option<u32> {
        let end = self.active.as_ref()?.resume_at?;
        Some(u32::try_from(end.saturating_sub(host_tick)).unwrap_or(u32::MAX))
    }

    /// Starts a normal player pause on `host_tick` (cooldown tracked on `sim_tick`).
    pub fn start(
        &mut self,
        slot: SlotId,
        team: Team,
        sim_tick: u32,
        early_banned: bool,
        host_tick: u64,
    ) -> bool {
        let Some(ready_at) = self.next_pause.get_mut(usize::from(slot.index())) else {
            return false;
        };
        if early_banned || self.active.is_some() || sim_tick < *ready_at {
            return false;
        }
        *ready_at = sim_tick.saturating_add(PAUSE_COOLDOWN_TICKS);
        self.begin(slot, team, host_tick);
        true
    }

    /// Starts a debug pause (bypasses early ban and per-seat cooldown).
    pub fn start_debug(&mut self, slot: SlotId, team: Team, host_tick: u64) -> bool {
        if self.active.is_some() {
            return false;
        }
        self.begin(slot, team, host_tick);
        true
    }

    /// Clears an active pause immediately (used for local debug-pause resume).
    pub fn clear_immediate(&mut self) -> bool {
        self.active.take().is_some()
    }

    /// Clears the unpause lock on an active pause (used by `LocalMatch` debug pause).
    pub fn clear_unpause_lock(&mut self, host_tick: u64) {
        if let Some(active) = &mut self.active {
            active.normal_lock_until = host_tick;
            active.lock_until = None;
        }
    }

    fn begin(&mut self, slot: SlotId, team: Team, host_tick: u64) {
        let lock_until = self.team_locks[team_slot(team)];
        self.active = Some(ActivePause {
            started_host_tick: host_tick,
            team,
            slot,
            normal_lock_until: host_tick.saturating_add(u64::from(PAUSE_NORMAL_LOCK_TICKS)),
            lock_until,
            resume_at: None,
        });
    }

    /// Clears `team`'s disconnect episode lock once all teammates have reconnected.
    pub fn sync_team_disconnect(&mut self, team: Team, disconnected: bool) {
        if !disconnected {
            self.team_locks[team_slot(team)] = None;
        }
    }

    /// Arms or reuses the active pausing team's 30-second disconnect lock episode.
    pub fn observe_disconnect(&mut self, host_tick: u64) {
        let Some(active) = &mut self.active else {
            return;
        };
        let team = active.team;
        let until = *self.team_locks[team_slot(team)]
            .get_or_insert(host_tick.saturating_add(u64::from(PAUSE_UNPAUSE_LOCK_TICKS)));
        if active.lock_until.is_none() {
            active.lock_until = Some(until);
        }
    }

    /// Requests resuming an active pause from `team` at `host_tick`.
    pub fn request_resume(&mut self, team: Team, disconnected: bool, host_tick: u64) -> bool {
        if let Some(active_team) = self.active.as_ref().map(|active| active.team) {
            self.sync_team_disconnect(active_team, disconnected);
        }
        if disconnected {
            self.observe_disconnect(host_tick);
        }
        self.active
            .as_mut()
            .is_some_and(|active| active.request_resume(team, disconnected, host_tick))
    }

    /// Triggers the 3-second resume countdown once an unresumed pause reaches [`PAUSE_MAX_TICKS`].
    pub fn auto_resume_if_expired(&mut self, host_tick: u64) {
        if let Some(active) = &mut self.active
            && active.resume_at.is_none()
            && host_tick.saturating_sub(active.started_host_tick) >= u64::from(PAUSE_MAX_TICKS)
        {
            active.resume_at = Some(host_tick.saturating_add(u64::from(PAUSE_RESUME_TICKS)));
        }
    }

    /// Advances the pause state machine to `host_tick` given per-team disconnect status
    /// `[Radiant, Dire]`, returning the current [`PauseView`] if still paused or `None` if active
    /// play should proceed.
    pub fn advance(&mut self, team_disconnected: [bool; 2], host_tick: u64) -> Option<PauseView> {
        self.sync_team_disconnect(Team::Radiant, team_disconnected[0]);
        self.sync_team_disconnect(Team::Dire, team_disconnected[1]);
        self.auto_resume_if_expired(host_tick);
        if let Some(active) = &self.active
            && active.resume_at.is_some_and(|end| host_tick >= end)
        {
            self.active = None;
            return None;
        }
        let team = self.active.as_ref()?.team;
        let disconnected = team_disconnected[team_slot(team)];
        if disconnected {
            self.observe_disconnect(host_tick);
        }
        self.active
            .as_ref()
            .map(|active| active.view(disconnected, host_tick))
    }

    /// Read-only projection of the current pause view at `host_tick`.
    pub fn view(&self, team_disconnected: [bool; 2], host_tick: u64) -> Option<PauseView> {
        let active = self.active.as_ref()?;
        let disconnected = team_disconnected[team_slot(active.team)];
        Some(active.view(disconnected, host_tick))
    }
}

impl ActivePause {
    fn request_resume(&mut self, team: Team, disconnected: bool, host_tick: u64) -> bool {
        if self.resume_at.is_some()
            || host_tick.saturating_sub(self.started_host_tick) < u64::from(PAUSE_MIN_TICKS)
            || (team != self.team && self.lock_left(disconnected, host_tick) != 0)
        {
            return false;
        }
        self.resume_at = Some(host_tick.saturating_add(u64::from(PAUSE_RESUME_TICKS)));
        true
    }

    fn view(&self, disconnected: bool, host_tick: u64) -> PauseView {
        PauseView {
            paused_by: Some(self.slot),
            resume_countdown: Ticks::new(u32::from(
                self.resume_at.map_or(0, |end| ticks_left(end, host_tick)),
            )),
            unpause_lock: Ticks::new(u32::from(self.lock_left(disconnected, host_tick))),
        }
    }

    fn lock_left(&self, disconnected: bool, host_tick: u64) -> u16 {
        if self.resume_at.is_some() {
            return 0;
        }
        let normal = ticks_left(self.normal_lock_until, host_tick);
        if disconnected {
            normal.max(self.lock_until.map_or(0, |end| ticks_left(end, host_tick)))
        } else {
            normal
        }
    }
}

fn ticks_left(end: u64, now: u64) -> u16 {
    u16::try_from(end.saturating_sub(now)).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_cooldown_is_per_seat_and_inclusive_at_9000_ticks() {
        let mut pause = MatchPause::default();
        let now = 100;
        assert!(!pause.start(SlotId::of::<0>(), Team::Radiant, 1, true, now));
        assert!(pause.start(SlotId::of::<0>(), Team::Radiant, 1, false, now));
        assert!(!pause.start(SlotId::of::<1>(), Team::Dire, 1, false, now));
        pause.clear_immediate();
        assert!(!pause.start(SlotId::of::<0>(), Team::Radiant, 9000, false, now));
        assert!(pause.start(SlotId::of::<1>(), Team::Dire, 9000, false, now));
        pause.clear_immediate();
        assert!(pause.start(SlotId::of::<0>(), Team::Radiant, 9001, false, now));
    }

    #[test]
    fn a_slot_past_the_seats_a_match_holds_never_pauses() {
        let mut pause = MatchPause::default();
        assert_eq!(
            SlotId::new(u8::try_from(MAX_SEATS).expect("the seats fit a slot")),
            None
        );
        assert!(!pause.start(SlotId::UNOWNED, Team::Radiant, 1, false, 0));
        assert!(!pause.is_active());
    }

    #[test]
    fn disconnect_locks_the_enemy_but_an_ally_can_start_the_countdown() {
        let mut pause = MatchPause::default();
        let now = 100;
        let after_min = now + u64::from(PAUSE_MIN_TICKS);
        assert!(pause.start(SlotId::of::<0>(), Team::Radiant, 1, false, now));
        // 1s minimum pause duration blocks immediate unpause even by an ally.
        assert!(!pause.request_resume(Team::Radiant, true, now));
        assert!(!pause.request_resume(Team::Dire, true, now));
        assert_eq!(
            pause.view([true, false], now).expect("paused").unpause_lock,
            Ticks::new(900)
        );
        // Without disconnect, enemy still faces the 5s (150-tick) normal lock.
        assert_eq!(
            pause
                .view([false, false], now)
                .expect("paused")
                .unpause_lock,
            Ticks::new(150)
        );
        assert!(!pause.request_resume(Team::Dire, false, after_min));
        assert!(pause.request_resume(Team::Radiant, true, after_min));
        let view = pause.view([true, false], after_min).expect("paused");
        assert_eq!(view.resume_countdown, Ticks::new(90));
        assert_eq!(view.unpause_lock, Ticks::ZERO);
        assert!(!pause.request_resume(Team::Dire, true, after_min));
        assert_eq!(pause.ticks_until_resume(after_min), Some(90));
    }

    #[test]
    fn normal_pause_locks_enemy_for_five_seconds_and_auto_resumes_at_300s() {
        let mut pause = MatchPause::default();
        let now = 500;
        assert!(pause.start(SlotId::of::<0>(), Team::Radiant, 6000, false, now));
        assert!(!pause.request_resume(Team::Dire, false, now + 149));
        assert!(pause.request_resume(Team::Dire, false, now + 150));

        let mut pause2 = MatchPause::default();
        assert!(pause2.start(SlotId::of::<0>(), Team::Radiant, 6000, false, now));
        pause2.auto_resume_if_expired(now + u64::from(PAUSE_MAX_TICKS) - 1);
        assert_eq!(pause2.ticks_until_resume(now), None);
        pause2.auto_resume_if_expired(now + u64::from(PAUSE_MAX_TICKS));
        assert_eq!(
            pause2.ticks_until_resume(now + u64::from(PAUSE_MAX_TICKS)),
            Some(u32::from(PAUSE_RESUME_TICKS))
        );
    }

    #[test]
    fn the_enemy_can_resume_exactly_thirty_seconds_after_disconnect() {
        let mut pause = MatchPause::default();
        let now = 200;
        assert!(pause.start(SlotId::of::<0>(), Team::Radiant, 1, false, now));
        pause.observe_disconnect(now);
        assert!(!pause.request_resume(Team::Dire, true, now + 899));
        assert!(pause.request_resume(Team::Dire, true, now + 900));
    }

    #[test]
    fn same_tick_teammate_pauses_share_disconnect_lock_until_new_disconnect() {
        let mut pause = MatchPause::default();
        let now = 100;
        assert!(pause.start(SlotId::of::<0>(), Team::Radiant, 5, false, now));
        pause.observe_disconnect(now);
        let at_30s = now + 900;
        assert!(pause.request_resume(Team::Dire, true, at_30s));
        assert!(pause.advance([true, false], at_30s + 90).is_none());

        // Resuming advances the real simulation tick (5 -> 6). A teammate re-pausing on tick 6
        // during the same disconnect episode shares the expired episode lock (only 5s normal lock remains).
        let at_33s = at_30s + 90;
        assert!(pause.start(SlotId::of::<2>(), Team::Radiant, 6, false, at_33s));
        pause.observe_disconnect(at_33s);
        let at_38s = at_33s + 150;
        assert_eq!(
            pause
                .view([true, false], at_38s)
                .expect("paused")
                .unpause_lock,
            Ticks::ZERO
        );
        assert!(pause.request_resume(Team::Dire, true, at_38s));

        // Only after all teammates reconnect (`sync_team_disconnect(false)`) and a new disconnect
        // episode occurs does the team receive a fresh 30s lock.
        pause.clear_immediate();
        pause.sync_team_disconnect(Team::Radiant, false);
        assert!(pause.start(SlotId::of::<4>(), Team::Radiant, 7, false, at_38s));
        pause.observe_disconnect(at_38s);
        assert_eq!(
            pause
                .view([true, false], at_38s)
                .expect("paused")
                .unpause_lock,
            Ticks::new(900)
        );
        // A second teammate disconnecting mid-episode never extends the running lock.
        let at_48s = at_38s + 300;
        pause.observe_disconnect(at_48s);
        assert_eq!(
            pause
                .view([true, false], at_48s)
                .expect("paused")
                .unpause_lock,
            Ticks::new(600)
        );
        assert!(!pause.request_resume(Team::Dire, true, at_48s));
    }

    #[test]
    fn mid_pause_reconnect_then_drop_does_not_rearm_fresh_lock() {
        let mut pause = MatchPause::default();
        let now = 50;
        assert!(pause.start(SlotId::of::<0>(), Team::Radiant, 1, false, now));
        pause.observe_disconnect(now);
        assert_eq!(
            pause.view([true, false], now).expect("paused").unpause_lock,
            Ticks::new(900)
        );

        // Disconnected player X reconnects during the active pause (`sync_team_disconnect(false)`),
        // then drops again at +10s (`observe_disconnect`): the active pause keeps its original
        // lock_until (600 ticks left, NOT a fresh 900)!
        let at_5s = now + 150;
        pause.sync_team_disconnect(Team::Radiant, false);
        assert_eq!(
            pause
                .view([false, false], at_5s)
                .expect("paused")
                .unpause_lock,
            Ticks::ZERO
        );
        let at_10s = now + 300;
        pause.observe_disconnect(at_10s);
        assert_eq!(
            pause
                .view([true, false], at_10s)
                .expect("paused")
                .unpause_lock,
            Ticks::new(600)
        );
    }
}
