use std::time::{Duration, Instant};

use bota_proto::{
    MAX_SEATS, PAUSE_RESUME_TICKS, PAUSE_UNPAUSE_LOCK_TICKS, PauseView, SlotId, Team,
};

const PAUSE_COOLDOWN_TICKS: u32 = 9_000;
const PAUSE_TICKS_PER_SECOND: u128 = 30;

#[derive(Default)]
pub(super) struct MatchPause {
    pub(super) active: Option<ActivePause>,
    next_pause: [u32; MAX_SEATS],
}

pub(super) struct ActivePause {
    pub(super) started: Instant,
    pub(super) team: Team,
    slot: SlotId,
    lock_until: Option<Instant>,
    pub(super) resume_at: Option<Instant>,
}

impl MatchPause {
    pub(super) fn start(&mut self, slot: SlotId, team: Team, tick: u32, now: Instant) -> bool {
        let ready_at = &mut self.next_pause[usize::from(slot.0)];
        if self.active.is_some() || tick < *ready_at {
            return false;
        }
        *ready_at = tick.saturating_add(PAUSE_COOLDOWN_TICKS);
        self.active = Some(ActivePause {
            started: now,
            team,
            slot,
            lock_until: None,
            resume_at: None,
        });
        true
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
        if self.resume_at.is_some() || (team != self.team && self.lock_left(disconnected, now) != 0)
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
        if disconnected && self.resume_at.is_none() {
            self.lock_until.map_or(0, |end| ticks_left(end, now))
        } else {
            0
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
        assert!(pause.start(SlotId(0), Team::Radiant, 1, now));
        assert!(!pause.start(SlotId(1), Team::Dire, 1, now));
        pause.active = None;
        assert!(!pause.start(SlotId(0), Team::Radiant, 9000, now));
        assert!(pause.start(SlotId(1), Team::Dire, 9000, now));
        pause.active = None;
        assert!(pause.start(SlotId(0), Team::Radiant, 9001, now));
    }

    #[test]
    fn disconnect_locks_the_enemy_but_an_ally_can_start_the_countdown() {
        let mut pause = MatchPause::default();
        let now = Instant::now();
        assert!(pause.start(SlotId(0), Team::Radiant, 1, now));
        let active = pause.active.as_mut().unwrap();
        assert!(!active.request_resume(Team::Dire, true, now));
        assert_eq!(active.view(true, now).unpause_locked_ticks, 900);
        assert_eq!(active.view(false, now).unpause_locked_ticks, 0);
        assert!(active.request_resume(Team::Radiant, true, now));
        assert_eq!(active.view(true, now).resume_countdown_ticks, 90);
        assert_eq!(active.view(true, now).unpause_locked_ticks, 0);
        assert!(!active.request_resume(Team::Dire, true, now));
        assert_eq!(active.resume_at, Some(now + Duration::from_secs(3)));
    }

    #[test]
    fn the_enemy_can_resume_exactly_thirty_seconds_after_disconnect() {
        let mut pause = MatchPause::default();
        let now = Instant::now();
        assert!(pause.start(SlotId(0), Team::Radiant, 1, now));
        let active = pause.active.as_mut().unwrap();
        active.observe_disconnect(now);
        assert!(!active.request_resume(Team::Dire, true, now + Duration::from_millis(29_999)));
        assert!(active.request_resume(Team::Dire, true, now + Duration::from_secs(30)));
    }
}
