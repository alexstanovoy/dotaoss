//! Live-vs-replay team projection parity helpers built on [`bota_replay::project::TeamProjector`].

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::io::Read as _;
use std::time::Duration;

use bota_proto::{
    EntityId, FrameReader, ReplayRecord, ServerMsg, Team, WorldView, encode_frame_to_vec,
};
use bota_replay::{project::TeamProjector, reader::UnpackedReplay, writer::ReplayWriter};

use crate::diag::format_duration;
use crate::server::TestServer;
use crate::view::{DeliveredEvent, TeamView};
use crate::{Checkpoint, EventSeq, ticks_to_duration};

const NAMELESS: EntityId = EntityId {
    idx: 0,
    generation: 0,
};

fn sort_canonical<T: Debug>(items: &mut [T]) {
    items.sort_by_cached_key(|item| format!("{item:?}"));
}

/// Normalizes an entire [`WorldView`] by zeroing per-team opaque [`EntityId`] handles across
/// every collection (`units`, `players`, `projectiles`, `loot`, `aggro`, `teleports`, `runes`,
/// `pools`, `tethers`) and canonically sorting handle-ordered collections.
///
/// Every non-handle field of `WorldView` and `PlayerView` (gold, XP, stash, kit, buyback,
/// upgrades, ground zones, felled/planted trees, stock, talents, glyphs, clock, lairs, cheats,
/// pause, relocate warnings, time-of-day overrides, etc.) is preserved verbatim for structural
/// equality comparison.
#[must_use]
pub fn without_handles(view: &WorldView) -> WorldView {
    let mut normalized = view.clone();
    for unit in &mut normalized.units {
        unit.id = NAMELESS;
        unit.control_host = unit.control_host.map(|_| NAMELESS);
        for effect in &mut unit.effects {
            effect.caster = effect.caster.map(|_| NAMELESS);
        }
        for order in &mut unit.queue {
            order.visit_ids(&mut |id| *id = NAMELESS);
        }
    }
    sort_canonical(&mut normalized.units);

    for player in &mut normalized.players {
        player.unit = player.unit.map(|_| NAMELESS);
    }

    for projectile in &mut normalized.projectiles {
        projectile.id = NAMELESS;
        projectile.source = projectile.source.map(|_| NAMELESS);
        projectile.target = projectile.target.map(|_| NAMELESS);
    }
    sort_canonical(&mut normalized.projectiles);

    for item in &mut normalized.loot {
        item.id = NAMELESS;
    }
    sort_canonical(&mut normalized.loot);

    for entry in &mut normalized.aggro {
        entry.unit = NAMELESS;
        entry.target = entry.target.map(|_| NAMELESS);
        if let Some(swing) = &mut entry.swing {
            swing.target = NAMELESS;
        }
    }
    sort_canonical(&mut normalized.aggro);

    for tp in &mut normalized.teleports {
        tp.building = NAMELESS;
    }

    for rune in &mut normalized.runes {
        rune.id = NAMELESS;
    }
    sort_canonical(&mut normalized.runes);

    for pool in &mut normalized.pools {
        pool.id = NAMELESS;
    }
    sort_canonical(&mut normalized.pools);

    for tether in &mut normalized.tethers {
        tether.id = NAMELESS;
        tether.source = tether.source.map(|_| NAMELESS);
        if let Some(head) = &mut tether.head {
            head.caught = head.caught.map(|_| NAMELESS);
        }
    }
    sort_canonical(&mut normalized.tethers);

    normalized
}

impl TestServer {
    /// Flushes recorded replay tape and packs `MatchStart` + all records into compressed `.brp`
    /// replay bytes via [`ReplayWriter::buffered`].
    #[track_caller]
    pub fn replay_bytes(&mut self) -> Vec<u8> {
        let match_start = self.match_start.clone().expect(
            "bota_testkit: replay export requires `.with_replay_parity()` on ScenarioBuilder",
        );
        self.recorded_tape.extend(self.local.take_records());
        let mut writer = ReplayWriter::buffered(None, false).expect("open buffered replay");
        writer.record(&ReplayRecord::Msg(match_start));
        for record in &self.recorded_tape {
            writer.record(record);
        }
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated, "bota_testkit: replay buffer truncated");
        buffers.expect("buffered replay bytes").replay
    }

    /// Round-trips [`Self::replay_bytes`] through [`UnpackedReplay`] + [`FrameReader`] and returns
    /// every decoded [`ReplayRecord`].
    #[track_caller]
    pub fn replay_records(&mut self) -> Vec<ReplayRecord> {
        let bytes = self.replay_bytes();
        let mut raw = Vec::new();
        UnpackedReplay::new(std::io::Cursor::new(bytes))
            .read_to_end(&mut raw)
            .expect("unpack recorded replay");
        let mut reader = FrameReader::new();
        reader.push(&raw);
        let mut out = Vec::new();
        while let Some(record) = reader.next_message().expect("decode replay record") {
            out.push(record);
        }
        out
    }

    /// Projects all recorded [`ReplayRecord`]s for `team` via [`TeamProjector`] and returns every
    /// projected [`DeliveredEvent`] with monotonic sequence numbers and simulation timestamps.
    #[track_caller]
    pub fn project_replay_events(&mut self, team: Team) -> Vec<DeliveredEvent> {
        let rate = self.tick_rate();
        let records = self.replay_records();
        let mut projector = TeamProjector::new(team);
        let mut out = Vec::new();
        for record in &records {
            if let Some(ServerMsg::Events { tick, events }) = projector.project_record(record) {
                let time = ticks_to_duration(tick, rate);
                for kind in events {
                    let seq = EventSeq(out.len());
                    out.push(DeliveredEvent { seq, time, kind });
                }
            }
        }
        out
    }

    /// Round-trips all recorded [`ReplayRecord`]s through wire framing once and projects them
    /// simultaneously for every team in `teams`, keyed by internal tick for exact matching.
    #[track_caller]
    fn project_replay_views_by_tick(
        &mut self,
        teams: &[Team],
    ) -> Vec<(Team, BTreeMap<u32, WorldView>)> {
        let match_start = self.match_start.clone().expect(
            "bota_testkit: replay parity requires `.with_replay_parity()` on ScenarioBuilder",
        );
        self.recorded_tape.extend(self.local.take_records());
        let start_rec = ReplayRecord::Msg(match_start);
        let mut projectors: Vec<(Team, TeamProjector, BTreeMap<u32, WorldView>)> = teams
            .iter()
            .map(|&team| {
                let mut projector = TeamProjector::new(team);
                let _ = projector.project_record(&start_rec);
                (team, projector, BTreeMap::new())
            })
            .collect();
        let mut reader = FrameReader::new();
        for record in &self.recorded_tape {
            let frame = encode_frame_to_vec(record).expect("encode replay record");
            reader.push(&frame);
            let decoded: ReplayRecord = reader
                .next_message()
                .expect("decode replay record")
                .expect("complete replay record");
            for (_, projector, views) in &mut projectors {
                if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&decoded) {
                    views.insert(view.tick, view);
                }
            }
        }
        projectors
            .into_iter()
            .map(|(team, _, views)| (team, views))
            .collect()
    }

    /// Round-trips all recorded [`ReplayRecord`]s through wire framing (`encode_frame_to_vec`
    /// -> `FrameReader`) and projects them for `team` via [`TeamProjector`], keyed by elapsed
    /// simulation [`Duration`].
    #[track_caller]
    pub fn project_replay_views(&mut self, team: Team) -> BTreeMap<Duration, WorldView> {
        let rate = self.tick_rate();
        let by_tick = self
            .project_replay_views_by_tick(&[team])
            .pop()
            .expect("single team projection")
            .1;
        by_tick
            .into_iter()
            .map(|(t, view)| (ticks_to_duration(t, rate), view))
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
            .unwrap_or_else(|| panic!("bota_testkit: no seat on team {team:?}"));
        let rate = self.tick_rate();
        let live = self.history[seat]
            .iter()
            .find(|v| v.tick == mark.tick)
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "bota_testkit: no live snapshot recorded for {team:?} at t={} \
                     (did you enable `.with_replay_parity()`?)",
                    format_duration(mark.time)
                )
            });
        let replayed = self
            .project_replay_views_by_tick(&[team])
            .pop()
            .expect("single team projection")
            .1;
        let projected = replayed.get(&mark.tick).unwrap_or_else(|| {
            panic!(
                "bota_testkit: no replayed snapshot for {team:?} at t={}",
                format_duration(mark.time)
            )
        });
        assert_eq!(live.tick, projected.tick, "different snapshot instants");
        assert_eq!(
            facts(TeamView::with_rate(projected, rate)),
            facts(TeamView::with_rate(&live, rate)),
            "team replay mismatch for {team:?} at t={}",
            format_duration(mark.time)
        );
    }

    #[track_caller]
    fn check_team_parity_against(
        &self,
        team: Team,
        mark: Checkpoint,
        replayed: &BTreeMap<u32, WorldView>,
    ) {
        let seat = self
            .first_seat_on(team)
            .unwrap_or_else(|| panic!("bota_testkit: no seat on team {team:?}"));
        let rate = self.tick_rate();
        let live_slice = self.history[seat].get(mark.history_len..).unwrap_or(&[]);
        assert!(
            !live_slice.is_empty(),
            "bota_testkit: no live frames recorded for {team:?} since t={} \
             (did you enable `.with_replay_parity()` and advance simulation?)",
            format_duration(mark.time)
        );
        for live in live_slice {
            let live_time = format_duration(ticks_to_duration(live.tick, rate));
            let projected = replayed.get(&live.tick).unwrap_or_else(|| {
                panic!("bota_testkit: missing replayed snapshot for {team:?} at t={live_time}")
            });
            assert_eq!(
                without_handles(projected),
                without_handles(live),
                "{team:?} live-vs-replay mismatch at t={live_time}"
            );
        }
    }

    /// Asserts that `team`'s live snapshots and wire-framed [`TeamProjector`] replay snapshots
    /// match (full [`WorldView`], handle-normalized) across every frame since `mark`.
    #[track_caller]
    pub fn assert_replay_parity_since(&mut self, team: Team, mark: Checkpoint) {
        let replayed = self
            .project_replay_views_by_tick(&[team])
            .pop()
            .expect("single team projection")
            .1;
        self.check_team_parity_against(team, mark, &replayed);
    }

    /// Asserts full handle-normalized live-vs-replay parity since `mark` for every team present
    /// in the match (Radiant and/or Dire), encoding and decoding the recorded tape once.
    #[track_caller]
    pub fn assert_all_replay_parity_since(&mut self, mark: Checkpoint) {
        let teams: Vec<Team> = [Team::Radiant, Team::Dire]
            .into_iter()
            .filter(|&team| self.first_seat_on(team).is_some())
            .collect();
        let projected_by_team = self.project_replay_views_by_tick(&teams);
        for (team, replayed) in &projected_by_team {
            self.check_team_parity_against(*team, mark, replayed);
        }
    }
}
