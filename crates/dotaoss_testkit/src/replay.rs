//! Live-vs-replay team projection parity helpers (full replay checks gated by `feature = "parity"`).

#[cfg(feature = "parity")]
use std::collections::BTreeMap;
use std::fmt::Debug;
#[cfg(feature = "parity")]
use std::io::Read as _;
#[cfg(feature = "parity")]
use std::path::PathBuf;
#[cfg(feature = "parity")]
use std::time::Duration;

#[cfg(feature = "parity")]
use dotaoss_core::projection::SideProjector;
use dotaoss_proto::{EntityId, EventKind, WorldView};
#[cfg(feature = "parity")]
use dotaoss_proto::{FrameReader, ReplayRecord, ServerMsg, Team, Tick, encode_frame_to_vec};
#[cfg(feature = "parity")]
use dotaoss_replay::{reader::UnpackedReplay, writer::ReplayWriter};

#[cfg(feature = "parity")]
use crate::diag::format_duration;
#[cfg(feature = "parity")]
use crate::server::TestServer;
#[cfg(feature = "parity")]
use crate::view::{DeliveredEvent, TeamView};
#[cfg(feature = "parity")]
use crate::{Checkpoint, EventSeq, instant_to_duration};

const NAMELESS: EntityId = EntityId::new(0, 0);

fn zero_and_sort<T: Debug>(items: &mut [T], mut zero: impl FnMut(&mut T)) {
    for item in items.iter_mut() {
        zero(item);
    }
    items.sort_by_cached_key(|item| format!("{item:?}"));
}

/// Normalizes an entire [`WorldView`] by zeroing per-team opaque [`EntityId`] handles across
/// every collection and canonically sorting handle-ordered collections.
#[must_use]
pub fn without_handles(view: &WorldView) -> WorldView {
    let mut norm = view.clone();
    zero_and_sort(&mut norm.units, |u| {
        u.id = NAMELESS;
        if let Some(host) = &mut u.host {
            *host = NAMELESS;
        }
        if let Some(dotaoss_proto::DenyEligibility::Only(issuers)) = u.deny_mut() {
            for issuer in issuers.iter_mut() {
                *issuer = NAMELESS;
            }
        }
        for e in &mut u.effects {
            e.key = 0;
            e.caster = e.caster.map(|_| NAMELESS);
        }
        if let Some(queue) = u.queue_mut() {
            for o in queue {
                o.visit_ids(&mut |id| *id = NAMELESS);
            }
        }
    });
    for p in &mut norm.players {
        p.unit = p.unit.map(|_| NAMELESS);
    }
    zero_and_sort(&mut norm.projectiles, |pr| {
        (pr.id, pr.source, pr.target) = (
            NAMELESS,
            pr.source.map(|_| NAMELESS),
            pr.target.map(|_| NAMELESS),
        );
    });
    zero_and_sort(&mut norm.loot, |l| l.id = NAMELESS);
    zero_and_sort(&mut norm.aggro, |a| {
        a.unit = NAMELESS;
        a.target = a.target.map(|_| NAMELESS);
        if let Some(s) = &mut a.swing {
            s.target = NAMELESS;
        }
    });
    for tp in &mut norm.teleports {
        tp.building = NAMELESS;
    }
    zero_and_sort(&mut norm.runes, |r| r.id = NAMELESS);
    zero_and_sort(&mut norm.pools, |p| p.id = NAMELESS);
    zero_and_sort(&mut norm.tethers, |t| {
        t.id = NAMELESS;
        t.source = t.source.map(|_| NAMELESS);
        if let Some(h) = &mut t.head {
            h.caught = h.caught.map(|_| NAMELESS);
        }
    });
    for portal in &mut norm.portals {
        for endpoint in &mut portal.endpoints {
            *endpoint = endpoint.map(|_| NAMELESS);
        }
    }
    for zone in &mut norm.ground_zones {
        zone.host = zone.host.map(|_| NAMELESS);
    }
    for skipped in &mut norm.skipped_ticks {
        for ev in &mut skipped.events {
            ev.visit_ids(&mut |id| *id = NAMELESS);
        }
    }
    zero_and_sort(&mut norm.later, |fact| {
        fact.visit_ids(&mut |id| *id = NAMELESS);
    });
    norm
}

/// Normalizes a slice of wire [`EventKind`] values by zeroing per-team opaque [`EntityId`]
/// handles so live and replayed event batches can be compared independently of alias seeds.
#[must_use]
pub fn events_without_handles(events: &[EventKind]) -> Vec<EventKind> {
    events
        .iter()
        .map(|event| {
            let mut norm = event.clone();
            norm.visit_ids(&mut |id| *id = NAMELESS);
            norm
        })
        .collect()
}

#[cfg(feature = "parity")]
impl TestServer {
    #[track_caller]
    fn require_recorded(&self, op: &str) {
        assert!(
            self.recorded,
            "dotaoss_testkit: {op} requires `.with_replay_parity()` on ScenarioBuilder"
        );
    }

    /// Flushes recorded replay tape and packs `MatchStart` + all records into compressed `.drp`
    /// replay bytes via [`ReplayWriter::buffered`].
    #[track_caller]
    pub fn replay_bytes(&mut self) -> Vec<u8> {
        self.require_recorded("replay export");
        self.drain_local_records();
        let mut writer = ReplayWriter::buffered(None, false).expect("open buffered replay");
        writer.record(&ReplayRecord::Msg(self.match_start.clone()));
        for record in &self.recorded_tape {
            writer.record(record);
        }
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated, "dotaoss_testkit: replay buffer truncated");
        buffers.expect("buffered replay bytes").replay
    }

    /// Explicitly finalizes and atomically writes the configured replay dump (from
    /// [`crate::DUMP_REPLAY_DIR_ENV`] or [`crate::ScenarioBuilder::dump_replay_dir`]) to disk,
    /// returning the written `.drp` path.
    ///
    /// Returns `Ok(None)` when replay dumping is not enabled for this server or has already been
    /// dumped. Consuming the pending dumper here prevents a duplicate dump on [`Drop`].
    pub fn dump_replay(&mut self) -> std::io::Result<Option<PathBuf>> {
        if self.replay_dumper.is_none() {
            return Ok(None);
        }
        self.drain_local_records();
        let Some(dumper) = self.replay_dumper.take() else {
            return Ok(None);
        };
        dumper.finish_and_write().map(Some)
    }

    /// Round-trips [`Self::replay_bytes`] through [`UnpackedReplay`] + [`FrameReader`] and returns
    /// every decoded [`ReplayRecord`].
    #[track_caller]
    pub fn replay_records(&mut self) -> Vec<ReplayRecord> {
        let bytes = self.replay_bytes();
        let mut unpacked = UnpackedReplay::new(std::io::Cursor::new(bytes));
        let mut reader = FrameReader::new();
        let mut chunk = vec![0u8; 64 * 1024];
        let mut out = Vec::new();
        loop {
            while let Some(record) = reader.next_message().expect("decode replay record") {
                out.push(record);
            }
            let limit = chunk.len().min(reader.remaining_room());
            let read = unpacked
                .read(&mut chunk[..limit])
                .expect("unpack recorded replay");
            if read == 0 {
                break;
            }
            reader.push(&chunk[..read]).expect("push replay bytes");
        }
        out
    }

    /// Projects all recorded [`ReplayRecord`]s for `team` via [`SideProjector`] and returns every
    /// projected [`DeliveredEvent`] with monotonic sequence numbers and simulation timestamps.
    #[track_caller]
    pub fn project_replay_events(&mut self, team: Team) -> Vec<DeliveredEvent> {
        let rate = self.tick_rate();
        let records = self.replay_records();
        let mut projector = SideProjector::for_replay(team);
        let mut out = Vec::new();
        for record in &records {
            if let Some(ServerMsg::Tick(rec)) = projector.project_record(record) {
                let time = instant_to_duration(rec.tick, rate);
                for kind in rec.events {
                    let seq = EventSeq(out.len());
                    out.push(DeliveredEvent { seq, time, kind });
                }
            }
        }
        out
    }

    #[track_caller]
    fn project_replay_ticks(
        &mut self,
        teams: &[Team],
    ) -> Vec<(Team, BTreeMap<Tick, (WorldView, Vec<EventKind>)>)> {
        self.require_recorded("replay parity");
        self.drain_local_records();
        let start_rec = ReplayRecord::Msg(self.match_start.clone());
        let mut projectors: Vec<(Team, SideProjector, BTreeMap<Tick, (WorldView, Vec<EventKind>)>)> =
            teams
                .iter()
                .map(|&team| {
                    let mut projector = SideProjector::for_replay(team);
                    assert!(
                        projector.project_record(&start_rec).is_some(),
                        "MatchStart must project into team view"
                    );
                    (team, projector, BTreeMap::new())
                })
                .collect();
        let mut reader = FrameReader::new();
        for record in &self.recorded_tape {
            let frame = encode_frame_to_vec(record).expect("encode replay record");
            reader.push(&frame).expect("push replay frame");
            let decoded: ReplayRecord = reader
                .next_message()
                .expect("decode replay record")
                .expect("complete replay record");
            for (_, projector, ticks) in &mut projectors {
                if let Some(ServerMsg::Tick(rec)) = projector.project_record(&decoded) {
                    ticks.insert(rec.tick, (rec.view, rec.events));
                }
            }
        }
        projectors
            .into_iter()
            .map(|(team, _, ticks)| (team, ticks))
            .collect()
    }

    /// Round-trips all recorded [`ReplayRecord`]s through wire framing and projects them for
    /// `team` via [`SideProjector`], keyed by elapsed simulation [`Duration`].
    #[track_caller]
    pub fn project_replay_views(&mut self, team: Team) -> BTreeMap<Duration, WorldView> {
        let rate = self.tick_rate();
        self.project_replay_ticks(&[team])
            .pop()
            .expect("single team projection")
            .1
            .into_iter()
            .map(|(t, (view, _))| (instant_to_duration(t, rate), view))
            .collect()
    }

    /// Round-trips all recorded [`ReplayRecord`]s through wire framing and projects them for
    /// `team` via [`SideProjector`], returning per-tick `(WorldView, Vec<EventKind>)` keyed by
    /// elapsed simulation [`Duration`].
    #[track_caller]
    pub fn project_replay_ticks_by_time(
        &mut self,
        team: Team,
    ) -> BTreeMap<Duration, (WorldView, Vec<EventKind>)> {
        let rate = self.tick_rate();
        self.project_replay_ticks(&[team])
            .pop()
            .expect("single team projection")
            .1
            .into_iter()
            .map(|(t, tick)| (instant_to_duration(t, rate), tick))
            .collect()
    }

    /// Asserts that `team`'s replayed snapshot at the current simulation instant agrees with the
    /// live snapshot seen by a seat on `team`, comparing the projection returned by `facts`.
    #[track_caller]
    pub fn assert_replay_view_matches_at_current<T: Debug + PartialEq>(
        &mut self,
        team: Team,
        facts: impl Fn(TeamView<'_>) -> T,
    ) {
        let mark = self.checkpoint();
        self.assert_replay_view_matches_at(team, mark, facts);
    }

    /// Asserts that `team`'s replayed snapshot at `mark` agrees with the live snapshot recorded
    /// for a seat on `team` at `mark`, comparing the projection returned by `facts`.
    #[track_caller]
    pub fn assert_replay_view_matches_at<T: Debug + PartialEq>(
        &mut self,
        team: Team,
        mark: Checkpoint,
        facts: impl Fn(TeamView<'_>) -> T,
    ) {
        let seat = self
            .first_seat_on(team)
            .unwrap_or_else(|| panic!("dotaoss_testkit: no seat on team {team:?}"));
        let rate = self.tick_rate();
        let live = self.history[seat]
            .iter()
            .find(|v| v.tick == mark.tick)
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "dotaoss_testkit: no live snapshot recorded for {team:?} at t={} \
                     (did you enable `.with_replay_parity()`?)",
                    format_duration(mark.time)
                )
            });
        let replayed = self
            .project_replay_ticks(&[team])
            .pop()
            .expect("single team projection")
            .1;
        let (projected, _) = replayed.get(&mark.tick).unwrap_or_else(|| {
            panic!(
                "dotaoss_testkit: no replayed snapshot for {team:?} at t={}",
                format_duration(mark.time)
            )
        });
        assert_eq!(live.tick, projected.tick, "different snapshot instants");
        assert_eq!(
            facts(TeamView::new(projected, rate)),
            facts(TeamView::new(&live, rate)),
            "team replay mismatch for {team:?} at t={}",
            format_duration(mark.time)
        );
    }

    #[track_caller]
    fn check_team_parity_against(
        &self,
        team: Team,
        mark: Checkpoint,
        replayed: &BTreeMap<Tick, (WorldView, Vec<EventKind>)>,
    ) {
        let seat = self
            .first_seat_on(team)
            .unwrap_or_else(|| panic!("dotaoss_testkit: no seat on team {team:?}"));
        let rate = self.tick_rate();
        let live_slice = self.history[seat].get(mark.history_len..).unwrap_or(&[]);
        assert!(
            !live_slice.is_empty(),
            "dotaoss_testkit: no live frames recorded for {team:?} since t={} \
             (did you enable `.with_replay_parity()` and advance simulation?)",
            format_duration(mark.time)
        );
        let mut live_events_by_time: BTreeMap<Duration, Vec<EventKind>> = BTreeMap::new();
        for ev in self.events[seat].iter().filter(|ev| ev.seq >= mark.seq) {
            live_events_by_time
                .entry(ev.time)
                .or_default()
                .push(ev.kind.clone());
        }
        for live in live_slice {
            let tick_time = instant_to_duration(live.tick, rate);
            let live_time = format_duration(tick_time);
            let (projected, projected_events) = replayed.get(&live.tick).unwrap_or_else(|| {
                panic!("dotaoss_testkit: missing replayed snapshot for {team:?} at t={live_time}")
            });
            assert_eq!(
                without_handles(projected),
                without_handles(live),
                "{team:?} live-vs-replay mismatch at t={live_time}"
            );
            let live_events = live_events_by_time
                .get(&tick_time)
                .map_or(&[][..], Vec::as_slice);
            assert_eq!(
                events_without_handles(projected_events),
                events_without_handles(live_events),
                "{team:?} live-vs-replay event mismatch at t={live_time}"
            );
        }
    }

    /// Asserts that `team`'s live snapshots and wire-framed [`SideProjector`] replay snapshots
    /// and events match (handle-normalized) across every frame since `mark`.
    #[track_caller]
    pub fn assert_replay_parity_since(&mut self, team: Team, mark: Checkpoint) {
        let replayed = self
            .project_replay_ticks(&[team])
            .pop()
            .expect("single team projection")
            .1;
        self.check_team_parity_against(team, mark, &replayed);
    }

    /// Asserts full handle-normalized live-vs-replay view and event parity since `mark` for
    /// every team present in the match, encoding and decoding the recorded tape once.
    #[track_caller]
    pub fn assert_all_replay_parity_since(&mut self, mark: Checkpoint) {
        let teams: Vec<Team> = [Team::Radiant, Team::Dire]
            .into_iter()
            .filter(|&team| self.first_seat_on(team).is_some())
            .collect();
        let projected_by_team = self.project_replay_ticks(&teams);
        for (team, replayed) in &projected_by_team {
            self.check_team_parity_against(*team, mark, replayed);
        }
    }
}
