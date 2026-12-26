//! Structured diagnostic formatting for wait timeouts, causal ordering failures, and rejections.

use std::fmt::Write as _;
use std::time::Duration;

use dotaoss_proto::{EntityId, StatusFlags, UnitView};

use crate::EventSeq;
use crate::actor::SeatHandle;
use crate::server::TestServer;

const STATUS_TABLE: &[(u32, &str)] = &[
    (StatusFlags::STUNNED, "STUNNED"),
    (StatusFlags::SLOWED, "SLOWED"),
    (StatusFlags::DOT, "DOT"),
    (StatusFlags::INVISIBLE, "INVISIBLE"),
    (StatusFlags::MAGIC_IMMUNE, "MAGIC_IMMUNE"),
    (StatusFlags::SONG_SLEEP_ONLY, "SONG_SLEEP_ONLY"),
    (StatusFlags::INVULNERABLE, "INVULNERABLE"),
    (StatusFlags::CHANNELLING, "CHANNELLING"),
    (StatusFlags::FEARED, "FEARED"),
    (StatusFlags::CASTING, "CASTING"),
    (StatusFlags::SILENCED, "SILENCED"),
    (StatusFlags::ROOTED, "ROOTED"),
    (StatusFlags::DISARMED, "DISARMED"),
    (StatusFlags::MUTED, "MUTED"),
    (StatusFlags::HEXED, "HEXED"),
    (StatusFlags::BROKEN, "BROKEN"),
    (StatusFlags::TAUNTED, "TAUNTED"),
    (StatusFlags::LEASHED, "LEASHED"),
    (StatusFlags::ETHEREAL, "ETHEREAL"),
    (StatusFlags::DEBUFF_IMMUNE, "DEBUFF_IMMUNE"),
    (StatusFlags::PHASED, "PHASED"),
    (StatusFlags::FLYING_MOVEMENT, "FLYING_MOVEMENT"),
    (StatusFlags::FLYING_VISION, "FLYING_VISION"),
    (StatusFlags::UNTARGETABLE, "UNTARGETABLE"),
    (StatusFlags::OUT_OF_GAME, "OUT_OF_GAME"),
    (StatusFlags::TRUESIGHT_IMMUNE, "TRUESIGHT_IMMUNE"),
    (StatusFlags::HIDDEN_BODY, "HIDDEN_BODY"),
];

/// Decodes a [`StatusFlags`] bitset into human-readable flag names.
#[must_use]
pub(crate) fn status_names(flags: StatusFlags) -> Vec<&'static str> {
    STATUS_TABLE
        .iter()
        .filter_map(|&(bit, name)| (flags.bits & bit != 0).then_some(name))
        .collect()
}

pub(crate) fn format_duration(d: Duration) -> String {
    format!("{}.{:03}s", d.as_secs(), d.subsec_millis())
}

pub(crate) fn format_unit_summary(unit: &UnitView) -> String {
    let mut out = String::new();
    write_unit_summary(&mut out, "unit", unit);
    out
}

fn write_unit_summary(out: &mut String, label: &str, unit: &UnitView) {
    let statuses = status_names(unit.statuses);
    writeln!(
        out,
        "  {label}: pos=({},{}) facing={} hp={}/{} mana={}/{} ms={}",
        unit.pos.x.to_int(),
        unit.pos.y.to_int(),
        unit.facing.brads,
        unit.hp,
        unit.max_hp,
        unit.mana,
        unit.max_mana,
        unit.move_speed.to_int(),
    )
    .expect("write to String");
    writeln!(
        out,
        "    statuses={statuses:?} phase={:?} cast={:?} channel={:?} active_item={:?} queue={:?}",
        unit.action_phase(),
        unit.cast(),
        unit.channel(),
        unit.active_item(),
        unit.queue(),
    )
    .expect("write to String");
    if !unit.effects.is_empty() {
        let effects: Vec<_> = unit
            .effects
            .iter()
            .map(|e| format!("{:?}(left={:?},stacks={:?})", e.id, e.ticks_left, e.stacks))
            .collect();
        writeln!(out, "    effects=[{}]", effects.join(", ")).expect("write to String");
    }
}

impl TestServer {
    /// Builds a structured state dump for timeout and unexpected-rejection panics.
    pub(crate) fn format_diagnostic(
        &self,
        reason: &str,
        focus_seat: Option<usize>,
        focus_unit: Option<EntityId>,
        since_seq: EventSeq,
        since_time: Duration,
    ) -> String {
        let mut out = String::new();
        writeln!(
            out,
            "dotaoss_testkit failure at t={} (clock={}s): {reason}",
            format_duration(self.game_time()),
            self.clock_secs(),
        )
        .expect("write to String");
        for seat in 0..self.seat_count() {
            let marker = if focus_seat == Some(seat) { "*" } else { " " };
            let label = format!(
                "{marker}seat[{seat}] {:?} {:?}",
                self.seats[seat].team, self.seats[seat].hero,
            );
            if let Some(unit) = self.own_hero_view(seat) {
                write_unit_summary(&mut out, &label, unit);
            } else {
                let respawn = self
                    .own_player_view(seat)
                    .map_or(0, |player| player.respawn_left.count());
                writeln!(out, "  {label}: <not on map, respawn_left={respawn}>")
                    .expect("write to String");
            }
        }
        if let (Some(seat), Some(unit_id)) = (focus_seat, focus_unit)
            && self.own_hero_view(seat).is_none_or(|h| h.id != unit_id)
            && let Some(unit) = self.raw_view(seat).unit(unit_id)
        {
            write_unit_summary(&mut out, &format!("*unit({unit_id:?})"), unit);
        }
        let rejected_lines: Vec<String> = self
            .rejections
            .iter()
            .enumerate()
            .flat_map(|(seat, list)| {
                list.iter()
                    .filter(move |&&(time, _)| time >= since_time)
                    .map(move |&(time, r)| {
                        format!("t={} seat={seat}: {r:?}", format_duration(time))
                    })
            })
            .collect();
        if !rejected_lines.is_empty() {
            writeln!(out, "  rejections since t={}:", format_duration(since_time))
                .expect("write to String");
            for line in rejected_lines.iter().rev().take(8).rev() {
                writeln!(out, "    {line}").expect("write to String");
            }
        }
        let event_seat = focus_seat.unwrap_or(0);
        let recent: Vec<_> = self.events[event_seat]
            .iter()
            .filter(|ev| ev.seq >= since_seq)
            .rev()
            .take(12)
            .collect();
        if !recent.is_empty() {
            writeln!(
                out,
                "  recent events (seat={event_seat}, since {since_seq}, up to 12):"
            )
            .expect("write to String");
            for ev in recent.into_iter().rev() {
                writeln!(
                    out,
                    "    [{} t={}] {:?}",
                    ev.seq,
                    format_duration(ev.time),
                    ev.kind
                )
                .expect("write to String");
            }
        }
        out
    }

    /// Renders a concise causal event trace for `seat` since `since`.
    pub(crate) fn format_causal_trace(&self, seat: SeatHandle, since: EventSeq) -> String {
        let mut out = String::new();
        let events = &self.events[seat.index()];
        let slice = &events[events.partition_point(|ev| ev.seq < since)..];
        writeln!(
            out,
            "causal event trace for seat {} ({:?}, {} events since {since}):",
            seat.seat,
            seat.hero,
            slice.len()
        )
        .expect("write to String");
        if slice.is_empty() {
            writeln!(out, "  <no events>").expect("write to String");
        } else {
            let skip = slice.len().saturating_sub(24);
            if skip > 0 {
                writeln!(out, "  ... ({skip} earlier events omitted)").expect("write to String");
            }
            for ev in &slice[skip..] {
                writeln!(
                    out,
                    "  [{} t={}] {:?}",
                    ev.seq,
                    format_duration(ev.time),
                    ev.kind
                )
                .expect("write to String");
            }
        }
        out
    }
}
