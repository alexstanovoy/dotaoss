use std::time::{Duration, Instant};

use dotaoss_proto::{
    MAX_SEATS, PAUSE_RESUME_TICKS, PAUSE_UNPAUSE_LOCK_TICKS, PauseView, SlotId, Team,
};

const PAUSE_COOLDOWN_TICKS: u32 = 9_000;
const PAUSE_TICKS_PER_SECOND: u128 = 30;
/// Dota 7.42a: pausing is disallowed during the first 3:00 of game time when nobody is disconnected.
pub(super) const EARLY_PAUSE_BAN_TICKS: u32 = 180 * 30;
/// Dota 7.42a: enemies cannot unpause for 5 seconds even without a disconnect.
const PAUSE_NORMAL_LOCK_TICKS: u16 = 5 * 30;
/// Dota 7.42a: minimum 1 second pause before any player may unpause.
const PAUSE_MIN_DURATION: Duration = Duration::from_secs(1);
/// Dota 7.42a: pause auto-resumes after 300 seconds (5 minutes).
const PAUSE_MAX_DURATION: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(super) struct MatchPause {
    pub(super) active: Option<ActivePause>,
    next_pause: [u32; MAX_SEATS],
    team_locks: [Option<Instant>; 2],
}

pub(super) struct ActivePause {
    pub(super) started: Instant,
    pub(super) team: Team,
    slot: SlotId,
    normal_lock_until: Instant,
    lock_until: Option<Instant>,
    pub(super) resume_at: Option<Instant>,
}

fn team_slot(team: Team) -> usize {
    usize::from(team == Team::Dire)
}

impl MatchPause {
    pub(super) fn start(
        &mut self,
        slot: SlotId,
        team: Team,
        tick: u32,
        early_banned: bool,
        now: Instant,
    ) -> bool {
        let Some(ready_at) = self.next_pause.get_mut(usize::from(slot.0)) else {
            return false;
        };
        if early_banned || self.active.is_some() || tick < *ready_at {
            return false;
        }
        *ready_at = tick.saturating_add(PAUSE_COOLDOWN_TICKS);
        self.begin(slot, team, now);
        true
    }

    pub(super) fn start_debug(&mut self, slot: SlotId, team: Team, now: Instant) {
        if self.active.is_none() {
            self.begin(slot, team, now);
        }
    }

    fn begin(&mut self, slot: SlotId, team: Team, now: Instant) {
        let lock_until = self.team_locks[team_slot(team)];
        self.active = Some(ActivePause {
            started: now,
            team,
            slot,
            normal_lock_until: now + pause_duration(PAUSE_NORMAL_LOCK_TICKS),
            lock_until,
            resume_at: None,
        });
    }

    pub(super) fn auto_resume_if_expired(&mut self, now: Instant) {
        if let Some(active) = &mut self.active
            && active.resume_at.is_none()
            && now.saturating_duration_since(active.started) >= PAUSE_MAX_DURATION
        {
            active.resume_at = Some(now + pause_duration(PAUSE_RESUME_TICKS));
        }
    }

    pub(super) fn sync_team_disconnect(&mut self, team: Team, disconnected: bool) {
        if !disconnected {
            self.team_locks[team_slot(team)] = None;
        }
    }

    pub(super) fn observe_disconnect(&mut self, now: Instant) {
        let Some(active) = &mut self.active else {
            return;
        };
        let team = active.team;
        let until = *self.team_locks[team_slot(team)]
            .get_or_insert(now + pause_duration(PAUSE_UNPAUSE_LOCK_TICKS));
        if active.lock_until.is_none() {
            active.lock_until = Some(until);
        }
    }

    pub(super) fn request_resume(&mut self, team: Team, disconnected: bool, now: Instant) -> bool {
        if let Some(active_team) = self.active.as_ref().map(|active| active.team) {
            self.sync_team_disconnect(active_team, disconnected);
        }
        if disconnected {
            self.observe_disconnect(now);
        }
        self.active
            .as_mut()
            .is_some_and(|active| active.request_resume(team, disconnected, now))
    }
}

impl ActivePause {
    pub(super) fn observe_disconnect(&mut self, now: Instant) {
        self.lock_until
            .get_or_insert(now + pause_duration(PAUSE_UNPAUSE_LOCK_TICKS));
    }

    pub(super) fn request_resume(&mut self, team: Team, disconnected: bool, now: Instant) -> bool {
        if disconnected {
            self.observe_disconnect(now);
        }
        if self.resume_at.is_some()
            || now.saturating_duration_since(self.started) < PAUSE_MIN_DURATION
            || (team != self.team && self.lock_left(disconnected, now) != 0)
        {
            return false;
        }
        self.resume_at = Some(now + pause_duration(PAUSE_RESUME_TICKS));
        true
    }

    pub(super) fn view(&self, disconnected: bool, now: Instant) -> PauseView {
        PauseView {
            paused_by: Some(self.slot),
            resume_countdown_ticks: self.resume_at.map_or(0, |end| ticks_left(end, now)),
            unpause_locked_ticks: self.lock_left(disconnected, now),
        }
    }

    fn lock_left(&self, disconnected: bool, now: Instant) -> u16 {
        if self.resume_at.is_some() {
            return 0;
        }
        let normal = ticks_left(self.normal_lock_until, now);
        if disconnected {
            normal.max(self.lock_until.map_or(0, |end| ticks_left(end, now)))
        } else {
            normal
        }
    }
}

fn pause_duration(ticks: u16) -> Duration {
    Duration::from_millis(u64::from(ticks) * 1_000 / PAUSE_TICKS_PER_SECOND as u64)
}

fn ticks_left(end: Instant, now: Instant) -> u16 {
    (end.saturating_duration_since(now).as_nanos() * PAUSE_TICKS_PER_SECOND).div_ceil(1_000_000_000)
        as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_cooldown_is_per_seat_and_inclusive_at_9000_ticks() {
        let mut pause = MatchPause::default();
        let now = Instant::now();
        assert!(!pause.start(SlotId(0), Team::Radiant, 1, true, now));
        assert!(pause.start(SlotId(0), Team::Radiant, 1, false, now));
        assert!(!pause.start(SlotId(1), Team::Dire, 1, false, now));
        pause.active = None;
        assert!(!pause.start(SlotId(0), Team::Radiant, 9000, false, now));
        assert!(pause.start(SlotId(1), Team::Dire, 9000, false, now));
        pause.active = None;
        assert!(pause.start(SlotId(0), Team::Radiant, 9001, false, now));
    }

    #[test]
    fn a_slot_past_the_seats_a_match_holds_never_pauses() {
        let mut pause = MatchPause::default();
        let slot = SlotId(u8::try_from(MAX_SEATS).expect("the seats fit a slot"));
        assert!(!pause.start(slot, Team::Radiant, 1, false, Instant::now()));
        assert!(pause.active.is_none());
    }

    #[test]
    fn disconnect_locks_the_enemy_but_an_ally_can_start_the_countdown() {
        let mut pause = MatchPause::default();
        let now = Instant::now();
        let after_min = now + Duration::from_secs(1);
        assert!(pause.start(SlotId(0), Team::Radiant, 1, false, now));
        // 1s minimum pause duration blocks immediate unpause even by an ally.
        assert!(!pause.request_resume(Team::Radiant, true, now));
        assert!(!pause.request_resume(Team::Dire, true, now));
        let active = pause.active.as_mut().unwrap();
        assert_eq!(active.view(true, now).unpause_locked_ticks, 900);
        // Without disconnect, enemy still faces the 5s (150-tick) normal lock.
        assert_eq!(active.view(false, now).unpause_locked_ticks, 150);
        assert!(!pause.request_resume(Team::Dire, false, after_min));
        assert!(pause.request_resume(Team::Radiant, true, after_min));
        let active = pause.active.as_mut().unwrap();
        assert_eq!(active.view(true, after_min).resume_countdown_ticks, 90);
        assert_eq!(active.view(true, after_min).unpause_locked_ticks, 0);
        assert!(!pause.request_resume(Team::Dire, true, after_min));
        let active = pause.active.as_ref().unwrap();
        assert_eq!(active.resume_at, Some(after_min + Duration::from_secs(3)));
    }

    #[test]
    fn normal_pause_locks_enemy_for_five_seconds_and_auto_resumes_at_300s() {
        let mut pause = MatchPause::default();
        let now = Instant::now();
        assert!(pause.start(SlotId(0), Team::Radiant, 6000, false, now));
        assert!(!pause.request_resume(Team::Dire, false, now + Duration::from_millis(4_999)));
        assert!(pause.request_resume(Team::Dire, false, now + Duration::from_secs(5)));

        let mut pause2 = MatchPause::default();
        assert!(pause2.start(SlotId(0), Team::Radiant, 6000, false, now));
        pause2.auto_resume_if_expired(now + Duration::from_secs(299));
        assert!(pause2.active.as_ref().unwrap().resume_at.is_none());
        pause2.auto_resume_if_expired(now + Duration::from_secs(300));
        assert!(pause2.active.as_ref().unwrap().resume_at.is_some());
    }

    #[test]
    fn the_enemy_can_resume_exactly_thirty_seconds_after_disconnect() {
        let mut pause = MatchPause::default();
        let now = Instant::now();
        assert!(pause.start(SlotId(0), Team::Radiant, 1, false, now));
        pause.observe_disconnect(now);
        assert!(!pause.request_resume(Team::Dire, true, now + Duration::from_millis(29_999)));
        assert!(pause.request_resume(Team::Dire, true, now + Duration::from_secs(30)));
    }

    #[test]
    fn same_tick_teammate_pauses_share_disconnect_lock_until_new_disconnect() {
        let mut pause = MatchPause::default();
        let now = Instant::now();
        assert!(pause.start(SlotId(0), Team::Radiant, 5, false, now));
        pause.observe_disconnect(now);
        let at_30s = now + Duration::from_secs(30);
        assert!(pause.request_resume(Team::Dire, true, at_30s));
        pause.active = None;

        // Resuming advances the real simulation tick (5 -> 6). A teammate re-pausing on tick 6
        // during the same disconnect episode shares the expired episode lock (only 5s normal lock remains).
        let at_33s = at_30s + Duration::from_secs(3);
        assert!(pause.start(SlotId(2), Team::Radiant, 6, false, at_33s));
        pause.observe_disconnect(at_33s);
        let at_38s = at_33s + Duration::from_secs(5);
        assert_eq!(
            pause
                .active
                .as_ref()
                .unwrap()
                .view(true, at_38s)
                .unpause_locked_ticks,
            0
        );
        assert!(pause.request_resume(Team::Dire, true, at_38s));

        // Only after all teammates reconnect (`sync_team_disconnect(false)`) and a new disconnect
        // episode occurs does the team receive a fresh 30s lock.
        pause.active = None;
        pause.sync_team_disconnect(Team::Radiant, false);
        assert!(pause.start(SlotId(4), Team::Radiant, 7, false, at_38s));
        pause.observe_disconnect(at_38s);
        assert_eq!(
            pause
                .active
                .as_ref()
                .unwrap()
                .view(true, at_38s)
                .unpause_locked_ticks,
            900
        );
        // A second teammate disconnecting mid-episode never extends the running lock.
        let at_48s = at_38s + Duration::from_secs(10);
        pause.observe_disconnect(at_48s);
        assert_eq!(
            pause
                .active
                .as_ref()
                .unwrap()
                .view(true, at_48s)
                .unpause_locked_ticks,
            600
        );
        assert!(!pause.request_resume(Team::Dire, true, at_48s));
    }

    #[test]
    fn mid_pause_reconnect_then_drop_does_not_rearm_fresh_lock() {
        let mut pause = MatchPause::default();
        let now = Instant::now();
        assert!(pause.start(SlotId(0), Team::Radiant, 1, false, now));
        pause.observe_disconnect(now);
        assert_eq!(
            pause
                .active
                .as_ref()
                .unwrap()
                .view(true, now)
                .unpause_locked_ticks,
            900
        );

        // Disconnected player X reconnects during the active pause (`sync_team_disconnect(false)`),
        // then drops again at +10s (`observe_disconnect`): the active pause keeps its original
        // lock_until (~600 ticks left, NOT a fresh 900)!
        let at_5s = now + Duration::from_secs(5);
        pause.sync_team_disconnect(Team::Radiant, false);
        assert_eq!(
            pause
                .active
                .as_ref()
                .unwrap()
                .view(false, at_5s)
                .unpause_locked_ticks,
            0
        );
        let at_10s = now + Duration::from_secs(10);
        pause.observe_disconnect(at_10s);
        assert_eq!(
            pause
                .active
                .as_ref()
                .unwrap()
                .view(true, at_10s)
                .unpause_locked_ticks,
            600
        );
    }
}
