//! The round trip of a connection, timed where the bytes leave and arrive.
//!
//! The meter sends a [`ClientMsg::Probe`] a second and the server's network side answers each
//! with a [`ServerMsg::Echo`](dotaoss_proto::ServerMsg::Echo) as it reads it. The send and the
//! receipt are stamped by the socket layer on a monotonic clock the caller supplies (a duration
//! since any fixed start), never by a frame or a tick, so the ping is the line's, whatever the
//! tick rate. It feeds nothing into the simulation or a session: it is for the player's eyes.

use std::time::Duration;

use dotaoss_proto::ClientMsg;

/// How often a probe goes out.
pub const PROBE_INTERVAL: Duration = Duration::from_secs(1);

/// Each sample moves the smoothed ping this fraction of the way to it: a running average that
/// follows a change in a few seconds yet does not jump with one slow packet, as the ping Dota
/// shows.
const SMOOTHING: u64 = 4;

/// The probe in flight, the smoothed ping so far.
#[derive(Clone, Debug, Default)]
pub struct PingMeter {
    next_id: u32,
    /// The probe awaiting its echo: its id and when it was sent.
    in_flight: Option<(u32, Duration)>,
    /// When the last probe went out, answered or not.
    last_sent: Option<Duration>,
    smoothed: Option<Duration>,
}

impl PingMeter {
    /// The probe to send now, stamped as sent at `now`; none while the last went out less than
    /// [`PROBE_INTERVAL`] ago. A probe never answered is given up on when the next goes out.
    pub fn probe(&mut self, now: Duration) -> Option<ClientMsg> {
        if self
            .last_sent
            .is_some_and(|last| now.saturating_sub(last) < PROBE_INTERVAL)
        {
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.in_flight = Some((id, now));
        self.last_sent = Some(now);
        Some(ClientMsg::Probe { id })
    }

    /// Takes the echo of probe `id` as received at `now`; one that answers no probe in flight
    /// (a late echo of a probe given up on) is ignored.
    pub fn echoed(&mut self, id: u32, now: Duration) {
        let Some((sent_id, sent)) = self.in_flight else {
            return;
        };
        if sent_id != id {
            return;
        }
        self.in_flight = None;
        self.smoothed = Some(smooth(self.smoothed, elapsed(sent, now)));
    }

    /// The smoothed round trip, once an echo has come back.
    pub const fn ping(&self) -> Option<Duration> {
        self.smoothed
    }
}

/// A time as a number to reckon with. A server's messages set the reckoning off, and `Duration`'s
/// own has panics that the compiler cannot rule out.
fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

/// The time from `sent` to `now`, zero should `now` be the earlier.
pub(crate) fn elapsed(sent: Duration, now: Duration) -> Duration {
    Duration::from_nanos(nanos(now).saturating_sub(nanos(sent)))
}

/// The running average moved towards `sample`.
pub(crate) fn smooth(average: Option<Duration>, sample: Duration) -> Duration {
    let Some(average) = average else {
        return sample;
    };
    let (average, sample) = (nanos(average), nanos(sample));
    let step = average.abs_diff(sample).checked_div(SMOOTHING).unwrap_or(0);
    Duration::from_nanos(if sample >= average {
        average.saturating_add(step)
    } else {
        average.saturating_sub(step)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_moves_the_average_a_fourth_of_the_way_to_it() {
        let millis = Duration::from_millis;
        assert_eq!(smooth(None, millis(80)), millis(80));
        assert_eq!(smooth(Some(millis(100)), millis(200)), millis(125));
        assert_eq!(smooth(Some(millis(200)), millis(100)), millis(175));
        assert_eq!(smooth(Some(millis(100)), millis(100)), millis(100));
        assert_eq!(
            smooth(Some(millis(1)), Duration::from_secs(5)),
            Duration::from_micros(1_250_750)
        );
    }

    #[test]
    fn an_echo_that_seems_to_precede_its_probe_took_no_time() {
        let (sent, now) = (Duration::new(3, 900_000_000), Duration::new(5, 100_000_000));
        assert_eq!(elapsed(sent, now), Duration::from_millis(1200));
        assert_eq!(elapsed(now, sent), Duration::ZERO);
    }

    #[test]
    fn a_step_is_rounded_down_to_the_nanosecond_and_no_sample_overflows_it() {
        let nanos = Duration::from_nanos;
        assert_eq!(smooth(Some(nanos(10)), nanos(17)), nanos(11));
        assert_eq!(smooth(Some(nanos(17)), nanos(10)), nanos(16));
        assert_eq!(smooth(Some(nanos(10)), nanos(13)), nanos(10));
        let furthest = smooth(Some(Duration::ZERO), Duration::MAX);
        assert_eq!(furthest, nanos(u64::MAX / 4));
    }
}
