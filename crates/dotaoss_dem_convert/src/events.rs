//! Combat log and state-transition event projection into `dotaoss_proto::EventKind`.

use dotadem::combat_log::{CombatLogEntry, CombatLogNames};
use dotadem::kinds::combat_log;
use dotadem::message::dota::{ChatEvent, ChatEventType};
use dotaoss_proto::limits::MAX_EVENTS_PER_BATCH;
use dotaoss_proto::{
    DamageKind, EntityId, EventKind, GoldWhy, Inflictor, ItemId, ObjectiveKind, Payment, RuneKind,
    SlotId, Team, UnitKind, Vec2,
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::catalogue::catalogue;
use crate::combat_units::{Clue, CombatUnit, CombatUnits, UnitRole, Wanted};
use crate::fields::{believed, source2_to_vec2, team_from_dota, told_amount};
use crate::kit::rune_from_dota;
use crate::map_data::classify_structure;

/// Matches `dotaoss_client_sdk::limits::MAX_RESTORATION_REPORT`.
const MAX_RESTORATION_REPORT: i32 = 100_000;

pub(crate) struct RunePickup {
    pub player_id: i32,
    pub kind: RuneKind,
    pub gold: Option<i32>,
    pub source_time: Option<u32>,
    pub fills_bottle: bool,
}

impl RunePickup {
    pub(crate) fn from_chat(chat: &ChatEvent) -> Option<Self> {
        let fills_bottle = match chat.event_type? {
            ChatEventType::RUNE_BOTTLE => true,
            ChatEventType::RUNE_PICKUP => false,
            _ => return None,
        };
        // Wisdom shrine experience (source value 8) has no corresponding RuneKind.
        let kind = rune_from_dota(i32::try_from(chat.value?).ok()?)?;
        Some(Self {
            player_id: chat.playerid_1?,
            kind,
            fills_bottle,
            source_time: chat.time.filter(|time| time.is_finite()).map(f32::to_bits),
            // The second value is gold per teammate. The third is gold for the whole team.
            gold: chat
                .value2
                .filter(|_| kind == RuneKind::Bounty)
                .and_then(|value| i32::try_from(value).ok()),
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RuneActivation {
    pub unit: EntityId,
    pub kind: RuneKind,
    pub bottled: bool,
    pub gold: Option<i32>,
    pub source_time: Option<u32>,
    pub still_stored: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum RuneReport {
    Bottled {
        unit: EntityId,
        kind: RuneKind,
        source_time: Option<u32>,
    },
    Activated(RuneActivation),
}

type RuneKey = (EntityId, RuneKind);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum PickupTime {
    Source(u32),
    Sample(u32),
}

/// Recent reports cover one broadcast interval when state and user messages straddle frames.
#[derive(Default)]
pub(crate) struct RuneReports {
    bottled: FxHashMap<RuneKey, (u32, PickupTime)>,
    activated: FxHashMap<RuneKey, (u32, bool)>,
    chats: FxHashMap<(RuneKey, PickupTime, Option<i32>), u32>,
}

impl RuneReports {
    pub(crate) fn merge(
        &mut self,
        tick: u32,
        chat: impl Iterator<Item = RuneReport>,
        events: &mut Vec<EventKind>,
    ) {
        const BROADCAST_TICKS: u32 = 3;
        let recent = |prior| tick.saturating_sub(prior) <= BROADCAST_TICKS;
        self.bottled.retain(|_, (prior, _)| recent(*prior));
        self.activated.retain(|_, (prior, _)| recent(*prior));
        self.chats.retain(|_, prior| recent(*prior));
        let chat: Vec<_> = chat.collect();
        let chat_keys: FxHashSet<_> = chat
            .iter()
            .map(|report| match report {
                RuneReport::Bottled { unit, kind, .. } => (*unit, *kind),
                RuneReport::Activated(pickup) => (pickup.unit, pickup.kind),
            })
            .collect();
        events.retain(|event| {
            let EventKind::RuneActivated {
                unit,
                kind,
                bottled,
                ..
            } = *event
            else {
                return true;
            };
            let key = (unit, kind);
            if chat_keys.contains(&key)
                || (!bottled && self.bottled.contains_key(&key))
                || self.activated.contains_key(&key)
            {
                return false;
            }
            self.activated.insert(key, (tick, true));
            true
        });
        for report in chat {
            let (unit, kind, source_time) = match report {
                RuneReport::Bottled {
                    unit,
                    kind,
                    source_time,
                } => (unit, kind, source_time),
                RuneReport::Activated(ref a) => (a.unit, a.kind, a.source_time),
            };
            let key = (unit, kind);
            let time = source_time.map_or(PickupTime::Sample(tick), PickupTime::Source);
            let RuneReport::Activated(RuneActivation {
                mut bottled,
                gold,
                still_stored,
                ..
            }) = report
            else {
                if self
                    .bottled
                    .insert(key, (tick, time))
                    .is_none_or(|(_, prior)| prior != time)
                    && events.len() < MAX_EVENTS_PER_BATCH
                {
                    events.push(EventKind::RuneBottled { unit, kind });
                }
                continue;
            };
            if self.chats.insert((key, time, gold), tick).is_some() {
                continue;
            }
            if !bottled && let Some(&(_, fill)) = self.bottled.get(&key) {
                if time == fill {
                    continue;
                }
                // A rune can be filled and used between two inventory samples. The
                // distinct, ordered source times survive the lost snapshot transition.
                if let (PickupTime::Source(fill), PickupTime::Source(pickup)) = (fill, time) {
                    bottled = !still_stored && f32::from_bits(fill) < f32::from_bits(pickup);
                }
            }
            // A late chat report may describe a pickup already emitted from the combat log.
            let prior = self.activated.insert(key, (tick, false));
            if !prior.is_some_and(|(_, combat)| combat) && events.len() < MAX_EVENTS_PER_BATCH {
                events.push(EventKind::RuneActivated {
                    unit,
                    kind,
                    bottled,
                    gold,
                });
            }
        }
    }
}

#[cfg(test)]
mod rune_tests {
    use super::*;

    #[test]
    fn wave4_b13_bottle_chat_recovers_refill_when_the_inventory_state_does_not_change() {
        let mut chat = ChatEvent::decode(&[]).unwrap();
        chat.event_type = Some(ChatEventType::RUNE_BOTTLE);
        chat.playerid_1 = Some(3);
        chat.value = Some(5);
        let refill = RunePickup::from_chat(&chat).expect("bottle chat supplies the fill");
        assert_eq!((refill.player_id, refill.kind), (3, RuneKind::Bounty));
        assert!(refill.fills_bottle);
    }

    #[test]
    fn rune_reports_merge_combat_log_chat_and_bottle_transitions() {
        let unit = EntityId::new(25, 1);
        let kind = RuneKind::Haste;
        let activation = EventKind::RuneActivated {
            unit,
            kind,
            bottled: false,
            gold: None,
        };
        let chat = |bottled| {
            RuneReport::Activated(RuneActivation {
                unit,
                kind,
                bottled,
                gold: None,
                source_time: None,
                still_stored: false,
            })
        };
        let mut reports = RuneReports::default();
        let mut events = vec![activation.clone()];
        let fill = RuneReport::Bottled {
            unit,
            kind,
            source_time: None,
        };
        reports.merge(100, [fill, chat(false)].into_iter(), &mut events);
        assert_eq!(events, [EventKind::RuneBottled { unit, kind }]);
        events.clear();
        reports.merge(102, [chat(true)].into_iter(), &mut events);
        assert_eq!(
            events,
            [EventKind::RuneActivated {
                unit,
                kind,
                bottled: true,
                gold: None
            }]
        );
        events = vec![activation.clone()];
        reports.merge(104, std::iter::empty(), &mut events);
        assert!(events.is_empty());
        events = vec![activation.clone()];
        reports.merge(106, [chat(false)].into_iter(), &mut events);
        assert_eq!(events, [activation]);
    }

    #[test]
    fn distinct_rune_pickups_in_one_broadcast_sample_are_kept() {
        let unit = EntityId::new(25, 1);
        let chat = |time, gold| {
            RuneReport::Activated(RuneActivation {
                unit,
                kind: RuneKind::Bounty,
                bottled: false,
                gold: Some(gold),
                source_time: Some(time),
                still_stored: false,
            })
        };
        let mut reports = RuneReports::default();
        let mut events = Vec::new();
        let first = chat(101, 46);
        let second = chat(102, 58);
        reports.merge(103, [first, first, second].into_iter(), &mut events);
        assert!(matches!(
            &events[..],
            [
                EventKind::RuneActivated { gold: Some(46), .. },
                EventKind::RuneActivated { gold: Some(58), .. },
            ]
        ));
    }

    #[test]
    fn wave4_b13_separate_source_times_distinguish_quick_release_from_a_fill_echo() {
        let unit = EntityId::new(1324, 1);
        let kind = RuneKind::Bounty;
        let fill = 1_370.433_3_f32.to_bits();
        let echo = RuneReport::Activated(RuneActivation {
            unit,
            kind,
            bottled: false,
            gold: None,
            source_time: Some(fill),
            still_stored: false,
        });
        let release = RuneReport::Activated(RuneActivation {
            unit,
            kind,
            bottled: false,
            gold: Some(70),
            source_time: Some(1_370.466_7_f32.to_bits()),
            still_stored: false,
        });
        let mut reports = RuneReports::default();
        let mut events = Vec::new();
        reports.merge(
            43_814,
            [
                RuneReport::Bottled {
                    unit,
                    kind,
                    source_time: Some(fill),
                },
                echo,
                release,
            ]
            .into_iter(),
            &mut events,
        );
        assert_eq!(
            events,
            [
                EventKind::RuneBottled { unit, kind },
                EventKind::RuneActivated {
                    unit,
                    kind,
                    bottled: true,
                    gold: Some(70)
                },
            ]
        );
    }
}

pub(crate) type HeroLookupFn<'a> = &'a dyn Fn(&str) -> Option<(SlotId, EntityId, Team)>;
pub(crate) type SummonOwnerLookupFn<'a> =
    &'a dyn Fn(&str, Team) -> Option<(SlotId, EntityId, Team)>;
pub(crate) type StructureLookupFn<'a> =
    &'a dyn Fn(&str, Team) -> Option<(EntityId, UnitKind, Vec2)>;
pub(crate) type SlotLookupFn<'a> = &'a dyn Fn(i32) -> Option<SlotId>;

/// Context for resolving combat-log unit names (`npc_dota_*`) to live or recently alive entities
/// and seats.
pub(crate) struct EventContext<'a> {
    pub hero_slot_by_key: HeroLookupFn<'a>,
    pub summon_owner_by_name: SummonOwnerLookupFn<'a>,
    pub structure_by_name_team: StructureLookupFn<'a>,
    pub roshan_entity: Option<EntityId>,
    pub tormentor_entity: Option<EntityId>,
    pub vanished_runes: &'a [(RuneKind, Vec2)],
    pub slot_from_player_id: SlotLookupFn<'a>,
    /// Seats whose hero this batch announces as killed, each with the hero the game credits.
    pub kill_credits: &'a [(SlotId, EntityId)],
    /// Every unit a line may name, to give a healer or a recipient its own entity.
    pub units: &'a CombatUnits,
}

/// Projects a single tick's combat log batch into `dotaoss_proto::EventKind`s, pairing
/// `combat_log::DEATH` hero kills with same-batch `combat_log::GOLD` (`gold_reason == 12`)
/// kill bounties and assist gold as [`EventKind::Paid`] records,
/// and tagging `Damaged::critical` from same-batch `combat_log::CRITICAL_DAMAGE`.
/// Returns the event indices of attack damage, which can be corroborated by impact cues.
pub(crate) fn project_combat_log_batch(
    entries: &[CombatLogEntry<'_>],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    out: &mut Vec<EventKind>,
) -> Vec<usize> {
    let criticals = critical_attacks(entries);
    let mut deaths = Vec::new();
    let mut attack_events = Vec::new();
    let mut unit_falls = Vec::new();
    let mut used_vanished_runes = vec![false; ctx.vanished_runes.len()];
    for (index, entry) in entries.iter().enumerate() {
        let len = out.len();
        project_combat_log_entry_inner(
            entry,
            names,
            ctx,
            criticals.contains(&index),
            &mut used_vanished_runes,
            out,
        );
        if entry
            .kind
            .is_some_and(|kind| kind.raw() == combat_log::DEATH)
            && (entry.is_target_illusion == Some(true)
                || names
                    .get(entry.target_name)
                    .and_then(ctx.hero_slot_by_key)
                    .is_none())
            && let Some(offset) = out[len..]
                .iter()
                .position(|event| matches!(event, EventKind::Died { .. }))
        {
            unit_falls.push((len + offset, index));
        }
        if entry.damage_category == Some(1) && matches!(&out[len..], [EventKind::Damaged { .. }]) {
            attack_events.push(len);
        }
        if let [
            EventKind::Died {
                unit,
                credited_hero,
                denied,
                assists,
                ..
            },
        ] = &out[len..]
            && entry.is_target_illusion != Some(true)
            && let Some((_, _, victim_team)) =
                names.get(entry.target_name).and_then(ctx.hero_slot_by_key)
        {
            deaths.push(HeroDeath {
                victim: *unit,
                team: victim_team.enemy(),
                killer: if *denied {
                    None
                } else {
                    credited_hero.as_deref().copied()
                },
                assists: *assists,
                time: combat_time(entry),
            });
        }
    }
    emit_tempest_double_deaths(entries, names, ctx, &deaths, out);
    if !deaths.is_empty() {
        award_kill_gold(entries, names, ctx, &deaths, out);
    }
    award_unit_kill_gold(entries, names, ctx, &unit_falls, out);
    award_bounty_and_midas_gold(entries, names, ctx, &unit_falls, out);
    attack_events
}

/// Gold reasons of a kill that is no hero's: a building, a lane or neutral creep, Roshan, a
/// courier, a ward, and a summoned unit (`DOTA_ModifyGold_*`).
const UNIT_KILL_GOLD_REASONS: [u32; 8] = [11, 13, 14, 15, 16, 20, 21, 22];

/// `EDOTA_ModifyGold_Reason::DOTA_ModifyGold_CreepKill`.
const GOLD_REASON_CREEP_KILL: u32 = 13;

/// `EDOTA_ModifyGold_Reason::DOTA_ModifyGold_WardKill`.
const GOLD_REASON_WARD_KILL: u32 = 20;

/// `EDOTA_ModifyGold_Reason::DOTA_ModifyGold_BountyRune` (verified from Dota 2 build 7029).
const GOLD_REASON_BOUNTY_RUNE: u32 = 17;

/// `EDOTA_ModifyGold_Reason::DOTA_ModifyGold_Midas` (verified from Dota 2 build 7029).
const GOLD_REASON_MIDAS: u32 = 23;

/// Emits [`EventKind::Paid`] payouts for Bounty Rune gold (`DOTA_ModifyGold_BountyRune`, reason
/// 17) and Hand of Midas gold (`DOTA_ModifyGold_Midas`, reason 23). Neither overlaps with hero
/// kill gold (reason 12) or [`UNIT_KILL_GOLD_REASONS`].
fn award_bounty_and_midas_gold(
    entries: &[CombatLogEntry<'_>],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    falls: &[(usize, usize)],
    out: &mut Vec<EventKind>,
) {
    let mut used_falls = vec![false; falls.len()];
    for entry in entries {
        if !entry
            .kind
            .is_some_and(|kind| kind.raw() == combat_log::GOLD)
            || entry.is_target_illusion == Some(true)
        {
            continue;
        }
        let reason = entry.gold_reason;
        if reason != Some(GOLD_REASON_BOUNTY_RUNE) && reason != Some(GOLD_REASON_MIDAS) {
            continue;
        }
        let Some((recipient, _, team)) =
            names.get(entry.target_name).and_then(ctx.hero_slot_by_key)
        else {
            continue;
        };
        let Some(amount) = entry
            .value
            .and_then(|value| i32::try_from(value).ok())
            .filter(|&value| value > 0)
        else {
            continue;
        };
        if out.len() >= MAX_EVENTS_PER_BATCH {
            break;
        }
        let (why, from) = if reason == Some(GOLD_REASON_BOUNTY_RUNE) {
            (GoldWhy::Rune, None)
        } else {
            let gold_time = combat_time(entry);
            let matched = falls.iter().enumerate().position(|(idx, &(_, line))| {
                if used_falls[idx] {
                    return false;
                }
                let death = &entries[line];
                combat_time(death) == gold_time
                    && names.get(death.inflictor_name) == Some("item_hand_of_midas")
                    && names
                        .get(death.attacker_name)
                        .and_then(ctx.hero_slot_by_key)
                        .or_else(|| {
                            names
                                .get(death.damage_source_name)
                                .and_then(ctx.hero_slot_by_key)
                        })
                        .is_some_and(|(slot, _, _)| slot == recipient)
            });
            let from = matched.and_then(|idx| {
                used_falls[idx] = true;
                match out[falls[idx].0] {
                    EventKind::Died { unit, .. } => Some(unit),
                    _ => None,
                }
            });
            (GoldWhy::Item(ItemId::HAND_OF_MIDAS), from)
        };
        out.push(EventKind::Paid {
            to: recipient,
            team,
            payment: Payment::Gold {
                amount,
                gross: amount,
                why,
            },
            from,
        });
    }
}

fn is_dewardable_ward(name: &str) -> bool {
    matches!(name, "npc_dota_observer_wards" | "npc_dota_sentry_wards")
}

fn kill_gold_recipient(
    death: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
) -> Option<(SlotId, Team)> {
    let attacker_team = death
        .attacker_team
        .and_then(|t| team_from_dota(t as i32))
        .unwrap_or(Team::Neutral);
    names
        .get(death.attacker_name)
        .and_then(ctx.hero_slot_by_key)
        .or_else(|| {
            names
                .get(death.damage_source_name)
                .and_then(ctx.hero_slot_by_key)
        })
        .or_else(|| {
            names
                .get(death.attacker_name)
                .and_then(|name| (ctx.summon_owner_by_name)(name, attacker_team))
        })
        .map(|(slot, _, team)| (slot, team))
}

fn find_primary_kill_gold(
    entries: &[CombatLogEntry<'_>],
    paid: &[bool],
    line: usize,
    death_time: Option<u32>,
    recipient: SlotId,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
) -> Option<usize> {
    let matches_primary = |index: usize, entry: &CombatLogEntry<'_>| {
        !paid[index]
            && entry
                .kind
                .is_some_and(|kind| kind.raw() == combat_log::GOLD)
            && entry
                .gold_reason
                .is_some_and(|reason| UNIT_KILL_GOLD_REASONS.contains(&reason))
            && combat_time(entry) == death_time
            && names
                .get(entry.target_name)
                .and_then(ctx.hero_slot_by_key)
                .is_some_and(|(slot, _, _)| slot == recipient)
    };
    // Real Dota combat logs write GOLD before DEATH (including Flagbearer kills: GOLD bounty,
    // DEATH, GOLD bonus). Prefer the nearest unpaid matching GOLD line before DEATH, falling back
    // to lines after DEATH when none precedes it.
    entries
        .iter()
        .enumerate()
        .take(line)
        .rev()
        .find(|&(index, entry)| matches_primary(index, entry))
        .or_else(|| {
            entries
                .iter()
                .enumerate()
                .skip(line + 1)
                .find(|&(index, entry)| matches_primary(index, entry))
        })
        .map(|(index, _)| index)
}

fn find_allied_ward_gold(
    entries: &[CombatLogEntry<'_>],
    paid: &[bool],
    line: usize,
    death_time: Option<u32>,
    team: Team,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
) -> Option<(usize, SlotId, Team)> {
    let matches_allied_ward = |index: usize, entry: &CombatLogEntry<'_>| {
        if paid[index]
            || !entry
                .kind
                .is_some_and(|kind| kind.raw() == combat_log::GOLD)
            || entry.gold_reason != Some(GOLD_REASON_WARD_KILL)
            || combat_time(entry) != death_time
        {
            return None;
        }
        let (slot, _, gold_team) = names
            .get(entry.target_name)
            .and_then(ctx.hero_slot_by_key)?;
        (gold_team == team).then_some((index, slot, gold_team))
    };
    entries
        .iter()
        .enumerate()
        .take(line)
        .rev()
        .find_map(|(index, entry)| matches_allied_ward(index, entry))
        .or_else(|| {
            entries
                .iter()
                .enumerate()
                .skip(line + 1)
                .find_map(|(index, entry)| matches_allied_ward(index, entry))
        })
}

fn award_flagbearer_bonus_gold(
    entries: &[CombatLogEntry<'_>],
    paid: &mut [bool],
    flagbearer_falls: &[(EntityId, Team, Option<u32>)],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    out: &mut Vec<EventKind>,
) {
    for &(victim, team, death_time) in flagbearer_falls {
        let mut awarded_slots = FxHashSet::default();
        for (index, entry) in entries.iter().enumerate() {
            if paid[index]
                || !entry
                    .kind
                    .is_some_and(|kind| kind.raw() == combat_log::GOLD)
                || entry.gold_reason != Some(GOLD_REASON_CREEP_KILL)
                || entry.is_target_illusion == Some(true)
                || combat_time(entry) != death_time
            {
                continue;
            }
            let Some((slot, _, gold_team)) =
                names.get(entry.target_name).and_then(ctx.hero_slot_by_key)
            else {
                continue;
            };
            if gold_team != team || !awarded_slots.insert(slot) {
                continue;
            }
            let amount = entry
                .value
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(0);
            paid[index] = true;
            if amount > 0 && out.len() < MAX_EVENTS_PER_BATCH {
                out.push(EventKind::Paid {
                    to: slot,
                    team: gold_team,
                    payment: Payment::Gold {
                        amount,
                        gross: amount,
                        why: GoldWhy::FlagbearerBonus,
                    },
                    from: Some(victim),
                });
            }
        }
    }
}

/// Pays each non-hero `Died` (`falls`: its event and the DEATH line it came from) the gold its
/// killer's seat earned for it: the nearest unpaid matching GOLD line before DEATH (falling back
/// to lines after DEATH), each line paying one fall. Flagbearer creeps additionally pay
/// `GoldWhy::FlagbearerBonus` lines to the killer and nearby allies, and Observer/Sentry Ward
/// dewards pay allied True Sight providers via `GOLD_REASON_WARD_KILL`.
fn award_unit_kill_gold(
    entries: &[CombatLogEntry<'_>],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    falls: &[(usize, usize)],
    out: &mut Vec<EventKind>,
) {
    let mut paid = vec![false; entries.len()];
    let mut flagbearer_falls = Vec::new();
    for &(event, line) in falls {
        let death = &entries[line];
        let Some((recipient, team)) = kill_gold_recipient(death, names, ctx) else {
            continue;
        };
        let EventKind::Died { unit: victim, .. } = out[event] else {
            continue;
        };
        let death_time = combat_time(death);
        let target_name = names.get(death.target_name);
        if target_name.is_some_and(|n| n.contains("flagbearer")) {
            flagbearer_falls.push((victim, team, death_time));
        }

        let resolved =
            find_primary_kill_gold(entries, &paid, line, death_time, recipient, names, ctx)
                .map(|index| (index, recipient, team))
                .or_else(|| {
                    target_name
                        .filter(|name| is_dewardable_ward(name))
                        .and_then(|_| {
                            find_allied_ward_gold(
                                entries, &paid, line, death_time, team, names, ctx,
                            )
                        })
                });
        let Some((index, pay_to, pay_team)) = resolved else {
            continue;
        };
        paid[index] = true;
        let amount = entries[index]
            .value
            .and_then(|value| i32::try_from(value).ok())
            .unwrap_or(0);
        if amount > 0 && out.len() < MAX_EVENTS_PER_BATCH {
            out.push(EventKind::Paid {
                to: pay_to,
                team: pay_team,
                payment: Payment::Gold {
                    amount,
                    gross: amount,
                    why: GoldWhy::KillBounty,
                },
                from: Some(victim),
            });
        }
    }

    award_flagbearer_bonus_gold(entries, &mut paid, &flagbearer_falls, names, ctx, out);
}

pub(crate) fn combat_time(entry: &CombatLogEntry<'_>) -> Option<u32> {
    entry
        .timestamp_raw
        .or(entry.timestamp)
        .filter(|t| t.is_finite())
        .map(f32::to_bits)
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct AttackHit {
    attacker: u32,
    target: u32,
    inflictor: u32,
    attacker_illusion: bool,
    target_illusion: bool,
    time: u32,
    health_before: i32,
}

impl AttackHit {
    fn new(entry: &CombatLogEntry<'_>, health_before: i32) -> Option<Self> {
        Some(Self {
            attacker: entry.attacker_name.filter(|&n| n != 0)?,
            target: entry.target_name.filter(|&n| n != 0)?,
            inflictor: entry.inflictor_name.unwrap_or(0),
            attacker_illusion: entry.is_attacker_illusion == Some(true),
            target_illusion: entry.is_target_illusion == Some(true),
            time: combat_time(entry)?,
            health_before,
        })
    }
}

#[derive(Clone, Copy)]
enum CriticalMatch {
    Unmatched,
    Unique(usize),
    Ambiguous,
}

fn critical_attacks(entries: &[CombatLogEntry<'_>]) -> FxHashSet<usize> {
    let mut hits = FxHashMap::default();
    for entry in entries {
        if entry
            .kind
            .is_some_and(|kind| kind.raw() == combat_log::CRITICAL_DAMAGE)
            && let Some(hit) = entry.health.and_then(|hp| AttackHit::new(entry, hp))
        {
            hits.entry(hit)
                .and_modify(|m| *m = CriticalMatch::Ambiguous)
                .or_insert(CriticalMatch::Unmatched);
        }
    }
    if hits.is_empty() {
        return FxHashSet::default();
    }
    for (index, entry) in entries.iter().enumerate() {
        if entry
            .kind
            .is_some_and(|kind| kind.raw() == combat_log::DAMAGE)
            && entry.damage_category == Some(1)
            && let Some(amount) = entry
                .value
                .and_then(|v| i32::try_from(v).ok())
                .filter(|&v| v > 0)
            && let Some(before) = entry.health.and_then(|hp| hp.checked_add(amount))
            && let Some(key) = AttackHit::new(entry, before)
            && let Some(hit) = hits.get_mut(&key)
        {
            // The marker carries the pre-hit health and a raw roll. The damage row carries
            // post-hit health and applied damage, which can differ from the roll.
            *hit = match *hit {
                CriticalMatch::Unmatched => CriticalMatch::Unique(index),
                _ => CriticalMatch::Ambiguous,
            };
        }
    }
    hits.into_values()
        .filter_map(|hit| match hit {
            CriticalMatch::Unique(index) => Some(index),
            _ => None,
        })
        .collect()
}

fn resolve_tempest_double_body(
    ctx: &EventContext<'_>,
    target_name: &str,
    owner_slot: SlotId,
    owner_hero: EntityId,
    owner_team: Team,
) -> Option<EntityId> {
    ctx.units
        .resolve(
            target_name,
            owner_team,
            Wanted::Body,
            Some(owner_slot),
            Clue::Fell(0),
            None,
        )
        .filter(|&id| id != owner_hero)
        .or_else(|| {
            ctx.units
                .pick(
                    target_name,
                    owner_team,
                    Wanted::Body,
                    Some(owner_slot),
                    Some(owner_hero),
                )
                .map(|u| u.id)
        })
}

fn tempest_double_bounty_recipients(
    entries: &[CombatLogEntry<'_>],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    deaths: &[HeroDeath],
    at: u32,
    enemy_team: Team,
) -> Vec<(SlotId, EntityId, Team, i32)> {
    if deaths
        .iter()
        .any(|death| death.team == enemy_team && death.time == Some(at))
    {
        return Vec::new();
    }
    entries
        .iter()
        .filter_map(|gold_entry| {
            if !gold_entry
                .kind
                .is_some_and(|kind| kind.raw() == combat_log::GOLD)
                || gold_entry.gold_reason != Some(12)
                || gold_entry.is_target_illusion == Some(true)
                || combat_time(gold_entry) != Some(at)
            {
                return None;
            }
            let (slot, hero, team) = names
                .get(gold_entry.target_name)
                .and_then(ctx.hero_slot_by_key)?;
            if team != enemy_team {
                return None;
            }
            let amount = gold_entry
                .value
                .and_then(|v| i32::try_from(v).ok())
                .filter(|&v| v > 0)?;
            Some((slot, hero, team, amount))
        })
        .collect()
}

/// Emits `EventKind::Died` and `EventKind::Paid` when an Arc Warden Tempest Double is killed.
/// Source 2 omits `combat_log::DEATH` for Tempest Double kills and instead logs
/// `MODIFIER_REMOVE(modifier_arc_warden_tempest_double_debuff, health=0)` alongside `GOLD(12)`.
fn emit_tempest_double_deaths(
    entries: &[CombatLogEntry<'_>],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    deaths: &[HeroDeath],
    out: &mut Vec<EventKind>,
) {
    for entry in entries {
        if !entry
            .kind
            .is_some_and(|kind| kind.raw() == combat_log::MODIFIER_REMOVE)
            || entry.health != Some(0)
            || names.get(entry.inflictor_name) != Some("modifier_arc_warden_tempest_double_debuff")
        {
            continue;
        }
        let Some(target_name) = names.get(entry.target_name) else {
            continue;
        };
        let Some((owner_slot, owner_hero, owner_team)) = (ctx.hero_slot_by_key)(target_name) else {
            continue;
        };
        let Some(at) = combat_time(entry) else {
            continue;
        };
        let Some(double_id) =
            resolve_tempest_double_body(ctx, target_name, owner_slot, owner_hero, owner_team)
        else {
            continue;
        };
        let bounty_recipients =
            tempest_double_bounty_recipients(entries, names, ctx, deaths, at, owner_team.enemy());
        let killer = out
            .iter()
            .rev()
            .find_map(|event| match *event {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    ..
                } if target == double_id => Some(src),
                _ => None,
            })
            .or_else(|| bounty_recipients.first().map(|&(_, hero, _, _)| hero));
        if out.len() < MAX_EVENTS_PER_BATCH {
            out.push(EventKind::Died {
                unit: double_id,
                killer,
                denied: false,
                assists: 0,
                credited_hero: None,
                pose: None,
                audience: None,
            });
        }
        for (slot, hero, team, amount) in bounty_recipients {
            add_kill_gold(out, double_id, slot, team, killer == Some(hero), amount);
        }
    }
}

struct HeroDeath {
    victim: EntityId,
    team: Team,
    killer: Option<EntityId>,
    assists: u16,
    time: Option<u32>,
}

fn award_kill_gold(
    entries: &[CombatLogEntry<'_>],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    deaths: &[HeroDeath],
    out: &mut Vec<EventKind>,
) {
    let mut tempest_double_deaths = std::collections::BTreeSet::new();
    let mut gold = std::collections::BTreeMap::new();
    for entry in entries {
        if entry
            .kind
            .is_some_and(|kind| kind.raw() == combat_log::MODIFIER_REMOVE)
            && entry.health == Some(0)
            && names.get(entry.inflictor_name) == Some("modifier_arc_warden_tempest_double_debuff")
            && let Some((_, _, owner_team)) =
                names.get(entry.target_name).and_then(ctx.hero_slot_by_key)
            && let Some(at) = combat_time(entry)
        {
            // Killing Arc Warden's Tempest Double emits GOLD(12) without a DEATH entry.
            tempest_double_deaths.insert((at, owner_team.enemy()));
        } else if entry
            .kind
            .is_some_and(|kind| kind.raw() == combat_log::GOLD)
            && entry.gold_reason == Some(12)
            && entry.is_target_illusion != Some(true)
            && let Some((slot, hero, team)) =
                names.get(entry.target_name).and_then(ctx.hero_slot_by_key)
            && let Some(amount) = entry
                .value
                .and_then(|v| i32::try_from(v).ok())
                .filter(|&v| v > 0)
        {
            let total = gold
                .entry((slot, hero, team, combat_time(entry)))
                .or_insert(0i32);
            *total = total.saturating_add(amount);
        }
    }
    for ((recipient, hero, team, time), total) in gold {
        if let Some(at) = time
            && tempest_double_deaths.contains(&(at, team))
            && !deaths
                .iter()
                .any(|death| death.team == team && death.time == Some(at))
        {
            continue;
        }
        let evidence = |death: &HeroDeath| {
            let same_time = time.is_some() && time == death.time;
            let killer = death.killer == Some(hero);
            let assists =
                death.assists & 1u16.checked_shl(u32::from(recipient.index())).unwrap_or(0) != 0;
            (same_time, killer, assists)
        };
        let eligible = || deaths.iter().filter(|death| death.team == team);
        let Some(best) = eligible().map(evidence).max() else {
            continue;
        };
        let recipients = || eligible().filter(|d| evidence(d) == best);
        let count = i32::try_from(recipients().count()).expect("bounded events batch");
        for (index, death) in recipients().enumerate() {
            // When Source cannot distinguish the deaths, split the gold in event order and
            // carry the remainder so each seat receives exactly its recorded total.
            let amount = total / count + i32::from(index < (total % count) as usize);
            if amount > 0 {
                add_kill_gold(
                    out,
                    death.victim,
                    recipient,
                    team,
                    death.killer == Some(hero),
                    amount,
                );
            }
        }
    }
}

fn add_kill_gold(
    out: &mut Vec<EventKind>,
    victim: EntityId,
    recipient: SlotId,
    team: Team,
    last_hit: bool,
    amount: i32,
) {
    let why = if last_hit {
        GoldWhy::KillBounty
    } else {
        GoldWhy::Assist
    };
    if let Some(EventKind::Paid {
        payment:
            Payment::Gold {
                amount: existing,
                gross,
                ..
            },
        ..
    }) = out.iter_mut().find(|event| {
        matches!(
            event,
            EventKind::Paid {
                to,
                from: Some(from),
                payment: Payment::Gold { .. },
                ..
            } if *to == recipient && *from == victim
        )
    }) {
        *existing = existing.saturating_add(amount);
        *gross = gross.saturating_add(amount);
    } else if out.len() < MAX_EVENTS_PER_BATCH {
        out.push(EventKind::Paid {
            to: recipient,
            team,
            payment: Payment::Gold {
                amount,
                gross: amount,
                why,
            },
            from: Some(victim),
        });
    }
}

/// Converts one decoded Source 2 combat log entry into zero or more `dotaoss_proto::EventKind`s.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn project_combat_log_entry(
    entry: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    out: &mut Vec<EventKind>,
) {
    let mut used_vanished_runes = vec![false; ctx.vanished_runes.len()];
    project_combat_log_entry_inner(entry, names, ctx, false, &mut used_vanished_runes, out);
}

/// The spell a summon's own attack ability counts for, as the live server credits its damage.
fn summoning_spell(ability: &str) -> Option<&'static str> {
    match ability {
        "warlock_golem_permanent_immolation" => Some("warlock_rain_of_chaos"),
        "warlock_imp_explode" => Some("warlock_eldritch_summoning"),
        _ => None,
    }
}

fn is_hp_removal_damage(name: &str, entry: &CombatLogEntry<'_>) -> bool {
    match name {
        "necrolyte_heartstopper_aura"
        | "oracle_false_promise"
        | "terrorblade_sunder"
        | "item_orb_of_venom"
        | "item_prophets_pendulum"
        | "ringmaster_spotlight" => true,
        // Self-cost inflictors deal HP removal only to the caster (`target_is_self == true`),
        // whereas their enemy hits are normal Magical/Physical spell damage.
        "item_armlet"
        | "item_soul_ring"
        | "item_blood_grenade"
        | "item_bloodslinger"
        | "item_riftshadow_prism"
        | "huskar_burning_spear"
        | "phoenix_icarus_dive"
        | "phoenix_fire_spirits"
        | "phoenix_sun_ray"
        | "bloodseeker_bloodrage"
        | "terrorblade_demon_zeal" => entry.target_is_self == Some(true),
        // HP-removal / execute / delayed-rum / self-drain inflictors report
        // `damage_type == 0` (`DOTA_DAMAGE_TYPE_NONE`), whereas their normal spell hits report
        // Physical (1), Magical (2), or Pure (4).
        "undying_soul_rip"
        | "kunkka_ghostship"
        | "kunkka_admirals_rum"
        | "item_berserkers_sabatons"
        | "chen_zealot"
        | "chen_martyrdom"
        | "dazzle_nothl_projection"
        | "ancient_apparition_ice_blast"
        | "axe_culling_blade"
        | "clinkz_death_pact"
        | "item_hand_of_midas"
        | "arc_warden_tempest_double"
        | "enchantress_little_friends"
        | "lich_death_charge"
        | "night_stalker_midnight_feast"
        | "skeleton_king_vampiric_spirit"
        | "life_stealer_infest"
        | "mirana_arrow"
        | "pudge_meat_hook"
        | "miniboss_reflect" => entry.damage_type == Some(0),
        _ => {
            entry.target_is_self == Some(true)
                && dotaoss_core::item_by_key(name)
                    .and_then(dotaoss_core::item_def)
                    .is_some_and(|def| def.health_cost > 0)
        }
    }
}

/// The healer and the recipient of a restoration line, each as the unit itself. Source counts a
/// restoration towards the seat its damage source names when the healer is not the recipient and
/// the recipient is a hero body (an illusion, the Spirit Bear too), so a bear, a clone, an
/// illusion or a ward keeps its own entity even when the recipient is its owner's hero. `named` is
/// the recipient as the line's health tells it apart from others of its name. `credited`
/// is the seat's hero the line is booked to: the healer is always one of that seat's units, even
/// when a replica of its hero under another seat's control did the healing.
fn restoration_parties(
    entry: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    named: Option<EntityId>,
    credited: Option<(SlotId, EntityId, Team)>,
) -> Option<(Option<EntityId>, EntityId)> {
    let team_of = |team: Option<u32>| team.and_then(|t| team_from_dota(t as i32));
    let target_name = names.get(entry.target_name)?;
    let target_team = team_of(entry.target_team);
    let latest = |wanted| {
        let unit = ctx
            .units
            .pick(target_name, target_team?, wanted, None, None)?;
        Some(unit.id)
    };
    let target = if entry.is_target_illusion == Some(true) {
        named.or_else(|| latest(Wanted::Illusion))?
    } else if let Some((_, hero, _)) = (ctx.hero_slot_by_key)(target_name) {
        named.unwrap_or(hero)
    } else {
        named.or_else(|| latest(Wanted::Companion))?
    };
    if entry.target_is_self == Some(true) {
        return Some((Some(target), target));
    }
    let owner = credited.map(|(slot, _, _)| slot);
    let attacker_team = team_of(entry.attacker_team);
    let healer = names.get(entry.attacker_name).and_then(|name| {
        let pick = |wanted| {
            ctx.units
                .pick(name, attacker_team?, wanted, owner, Some(target))
        };
        if entry.is_attacker_illusion == Some(true) {
            pick(Wanted::Illusion)
        } else if let Some((slot, hero, _)) = (ctx.hero_slot_by_key)(name) {
            // When the hero itself is the recipient, the healer is another body of its name.
            (hero != target)
                .then_some(CombatUnit {
                    id: hero,
                    role: UnitRole::Hero,
                    owner: Some(slot),
                })
                .or_else(|| pick(Wanted::Body))
        } else {
            pick(Wanted::Companion)
        }
    });
    let healer = healer
        .filter(|unit| owner.is_none() || unit.owner == owner)
        .map(|unit| unit.id)
        .or_else(|| {
            let (slot, hero, team) = credited?;
            (hero != target).then_some(hero).or_else(|| {
                let unit = ctx
                    .units
                    .pick(target_name, team, Wanted::Any, Some(slot), Some(target));
                unit.filter(|unit| unit.owner == Some(slot))
                    .map(|unit| unit.id)
            })
        });
    Some((healer.or(credited.map(|(_, hero, _)| hero)), target))
}

fn pick_vanished_rune_body(
    ctx: &EventContext<'_>,
    used_vanished_runes: &mut [bool],
    name: &str,
    team: Team,
    slot: SlotId,
    rune_kind: RuneKind,
) -> Option<EntityId> {
    let best = ctx
        .vanished_runes
        .iter()
        .enumerate()
        .filter(|&(idx, &(kind, _))| !used_vanished_runes[idx] && kind == rune_kind)
        .filter_map(|(idx, &(_, pos))| {
            let body = ctx.units.resolve(
                name,
                team,
                Wanted::Body,
                Some(slot),
                Clue::Standing,
                Some(pos),
            )?;
            let dist = ctx
                .units
                .position(body)
                .map_or(u128::MAX, |at| crate::convert::dist_sq_vec2(at, pos));
            Some((dist, idx, body))
        })
        .min_by_key(|&(dist, idx, _)| (dist, idx))?;
    used_vanished_runes[best.1] = true;
    Some(best.2)
}

fn project_combat_log_entry_inner(
    entry: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    critical: bool,
    used_vanished_runes: &mut [bool],
    out: &mut Vec<EventKind>,
) {
    if out.len() >= MAX_EVENTS_PER_BATCH * 4 {
        return;
    }
    let Some(kind) = entry.kind else {
        return;
    };
    let cat = catalogue();
    let resolve = |idx: Option<u32>| names.get(idx);
    let attacker_name = resolve(entry.attacker_name);
    let damage_source_name = resolve(entry.damage_source_name);
    let target_name = resolve(entry.target_name);
    let inflictor_name = resolve(entry.inflictor_name);

    let attacker_team = entry
        .attacker_team
        .and_then(|team| team_from_dota(team as i32));
    let attacker_team_hint = attacker_team.unwrap_or(Team::Neutral);
    let named_attacker = attacker_name.and_then(ctx.hero_slot_by_key);
    let damage_owner = damage_source_name.and_then(ctx.hero_slot_by_key);
    let summon_owner =
        || attacker_name.and_then(|name| (ctx.summon_owner_by_name)(name, attacker_team_hint));
    // Opposing illusions carry the copied body's name even when a hero on the other side
    // controls the attack. A named owner must agree with the physical team's combat log field.
    let attacker_hero =
        if entry.is_attacker_illusion == Some(true) && attacker_team_hint != Team::Neutral {
            let on_attacking_side =
                |&(_, _, team): &(SlotId, EntityId, Team)| team == attacker_team_hint;
            damage_owner
                .filter(on_attacking_side)
                .or_else(|| named_attacker.filter(on_attacking_side))
                .or_else(summon_owner)
        } else {
            named_attacker.or(damage_owner).or_else(summon_owner)
        };
    let target_hero = target_name
        .filter(|_| !entry.is_target_illusion.unwrap_or(false))
        .and_then(|n| (ctx.hero_slot_by_key)(n));
    // A line names units by NPC name and side alone. The state tells same-named units apart:
    // the target by the health the line reports (or by having fallen, for a death), the
    // attacker by standing nearest to its target.
    let amount = told_amount(entry.value);
    let health_after = |change| {
        let left = entry.health.map(believed);
        left.map_or(Clue::Standing, |left| Clue::Health { left, change })
    };
    let target_clue = match kind.raw() {
        combat_log::DAMAGE => health_after(-amount),
        combat_log::HEAL => health_after(amount),
        combat_log::DEATH => Clue::Fell(amount),
        _ => Clue::Standing,
    };
    let named_attacker_at = named_attacker.and_then(|(_, unit, _)| ctx.units.position(unit));
    let target_body = || {
        let (_, hero, team) = target_hero?;
        let Clue::Health { .. } = target_clue else {
            return Some(hero);
        };
        ctx.units
            .resolve(
                target_name?,
                team,
                Wanted::Body,
                None,
                target_clue,
                named_attacker_at,
            )
            .or(Some(hero))
    };
    let target_unit = target_body().or_else(|| {
        let name = target_name?;
        let team = entry
            .target_team
            .and_then(|team| team_from_dota(team as i32))?;
        let wanted = if entry.is_target_illusion == Some(true) {
            Wanted::Illusion
        } else {
            Wanted::Companion
        };
        ctx.units
            .resolve(name, team, wanted, None, target_clue, named_attacker_at)
    });
    let target_at = target_unit.and_then(|unit| ctx.units.position(unit));
    let attacker_unit = (|| {
        let name = attacker_name?;
        let team = attacker_team.or_else(|| attacker_hero.map(|(_, _, team)| team));
        let owner = attacker_hero.map(|(seat, _, _)| seat);
        if entry.is_attacker_illusion == Some(true) {
            return ctx.units.resolve(
                name,
                team?,
                Wanted::Illusion,
                owner,
                Clue::Standing,
                target_at,
            );
        }
        if let Some((slot, unit, hero_team)) = named_attacker {
            return ctx
                .units
                .resolve(
                    name,
                    team.unwrap_or(hero_team),
                    Wanted::Body,
                    Some(slot),
                    Clue::Standing,
                    target_at,
                )
                .or(Some(unit));
        }
        let team = team.unwrap_or(Team::Neutral);
        ctx.units
            .resolve(
                name,
                team,
                Wanted::Companion,
                owner,
                Clue::Standing,
                target_at,
            )
            .or_else(|| (ctx.structure_by_name_team)(name, team).map(|(unit, _, _)| unit))
            .or(match name {
                "npc_dota_roshan" => ctx.roshan_entity,
                "npc_dota_miniboss" => ctx.tormentor_entity,
                _ => None,
            })
    })();
    let physical_attacker = || attacker_unit;
    let physical_target = || target_unit;
    let inflictor = inflictor_name.and_then(|name| {
        if let Some(item) = cat.item_by_key(name) {
            Some(Inflictor::Item(item))
        } else {
            cat.ability_by_key(summoning_spell(name).unwrap_or(name))
                .map(Inflictor::Ability)
        }
    });

    match kind.raw() {
        combat_log::DAMAGE => {
            if amount <= 0 {
                return;
            }
            let target_team = entry
                .target_team
                .and_then(|t| team_from_dota(t as i32))
                .unwrap_or(Team::Neutral);
            let target_id = physical_target()
                .or_else(|| {
                    target_name
                        .and_then(|n| (ctx.structure_by_name_team)(n, target_team))
                        .map(|(eid, _, _)| eid)
                })
                .or_else(|| {
                    if target_name == Some("npc_dota_roshan") {
                        ctx.roshan_entity
                    } else if target_name == Some("npc_dota_miniboss") {
                        ctx.tormentor_entity
                    } else {
                        None
                    }
                });
            let Some(target) = target_id else {
                return;
            };
            let removal = inflictor_name.is_some_and(|name| is_hp_removal_damage(name, entry));
            let dmg_kind = match entry.damage_type {
                Some(2) => DamageKind::Magical,
                Some(4) => DamageKind::Pure,
                Some(0) if removal => DamageKind::Pure,
                _ => DamageKind::Physical,
            };
            out.push(EventKind::Damaged {
                source: physical_attacker(),
                target,
                amount,
                kind: dmg_kind,
                inflictor,
                removal,
                critical,
            });
        }
        combat_log::HEAL => {
            let amount = amount.min(MAX_RESTORATION_REPORT);
            if amount <= 0
                || (entry.heal_from_regen.unwrap_or(false)
                    && (inflictor.is_none() || entry.target_is_self == Some(true)))
            {
                return;
            }
            let credited = damage_owner.or(attacker_hero);
            let Some((source, target)) =
                restoration_parties(entry, names, ctx, target_unit, credited)
            else {
                return;
            };
            out.push(EventKind::Healed {
                source,
                target,
                amount,
                mana: 0,
                inflictor,
            });
        }
        combat_log::MANA_RESTORED => {
            let mana = amount.min(MAX_RESTORATION_REPORT);
            if mana <= 0 {
                return;
            }
            let credited = damage_owner.or(attacker_hero);
            let Some((source, target)) =
                restoration_parties(entry, names, ctx, target_unit, credited)
            else {
                return;
            };
            out.push(EventKind::Healed {
                source,
                target,
                amount: 0,
                mana,
                inflictor,
            });
        }
        combat_log::DEATH => {
            let attacker_team = entry
                .attacker_team
                .and_then(|t| team_from_dota(t as i32))
                .or_else(|| attacker_hero.map(|(_, _, t)| t));
            let target_team = entry
                .target_team
                .and_then(|t| team_from_dota(t as i32))
                .or_else(|| target_hero.map(|(_, _, t)| t))
                .unwrap_or(Team::Neutral);

            // Real hero death -> `EventKind::Died` (triggers `MetaRecord::Kill`).
            if let Some((victim_slot, victim_eid, victim_team)) = target_hero {
                // Skip Aegis / Wraith King reincarnation triggers — not a real hero death.
                if entry.will_reincarnate.unwrap_or(false) {
                    return;
                }
                // When Meepo dies, Source 2 emits a separate `DEATH` entry for each surviving
                // clone with `attacker == target == npc_dota_hero_meepo` and
                // `inflictor == "meepo_divided_we_stand"`. Emit only the true death entry.
                if inflictor_name == Some("meepo_divided_we_stand") && attacker_name == target_name
                {
                    return;
                }
                let denied = attacker_team == Some(victim_team);
                let mut assists = 0u16;
                for pid in entry.assist_players().filter_map(|r| r.ok()) {
                    if let Some(s) = (ctx.slot_from_player_id)(pid)
                        && s.index() < 16
                    {
                        assists |= 1u16 << s.index();
                    }
                }
                // A last hit by a creep or a tower is credited as the game announces it.
                let credited_hero = if !denied {
                    let announced = || {
                        let mut credits = ctx.kill_credits.iter();
                        credits.find(|(victim, _)| *victim == victim_slot)
                    };
                    attacker_hero
                        .map(|(_, hero, _)| hero)
                        .or_else(|| announced().map(|&(_, hero)| hero))
                        .map(Box::new)
                } else {
                    None
                };
                out.push(EventKind::Died {
                    unit: victim_eid,
                    killer: physical_attacker(),
                    denied,
                    assists,
                    credited_hero,
                    pose: None,
                    audience: None,
                });
                return;
            }

            // Any other unit's death is a `Died` as the live server tells every fall: a creep's,
            // a courier's, a ward's, an illusion's or a summon's, and a building's or a boss's
            // ahead of its own announcement. Its gold is paired from the same stretch's lines.
            let denied = attacker_team == Some(target_team);
            let fall = |unit| EventKind::Died {
                unit,
                killer: physical_attacker(),
                denied,
                assists: 0,
                credited_hero: None,
                pose: None,
                audience: None,
            };

            // Structure death -> `EventKind::StructureDestroyed` (triggers `MetaRecord::Structure`).
            if entry.is_target_building.unwrap_or(false)
                && let Some(tname) = target_name
                && let Some((eid, ukind, pos)) = (ctx.structure_by_name_team)(tname, target_team)
            {
                let (lane, tier, ranged) = classify_structure(target_team, ukind, pos);
                out.push(fall(eid));
                out.push(EventKind::StructureDestroyed {
                    unit: eid,
                    team: target_team,
                    kind: ukind,
                    lane,
                    tier,
                    ranged,
                });
                return;
            }

            // Roshan / Tormentor death -> `EventKind::BossFell`.
            let boss = match target_name {
                Some("npc_dota_roshan") => Some((ObjectiveKind::Roshan, ctx.roshan_entity)),
                Some("npc_dota_miniboss") => Some((ObjectiveKind::Tormentor, ctx.tormentor_entity)),
                _ => None,
            };
            if let Some((objective, unit)) = boss {
                if let Some(unit) = unit.or_else(physical_target) {
                    out.push(fall(unit));
                }
                out.push(EventKind::BossFell {
                    objective,
                    team: attacker_team,
                    // The live server names Roshan's physical killer and no Tormentor's.
                    killer: (objective == ObjectiveKind::Roshan)
                        .then(physical_attacker)
                        .flatten(),
                });
            } else if let Some(unit) = physical_target() {
                out.push(fall(unit));
            }
        }
        combat_log::ABILITY => {
            if let Some(caster) = physical_attacker()
                && let Some(Inflictor::Ability(ability)) = inflictor
            {
                let point = entry
                    .location_x
                    .zip(entry.location_y)
                    .filter(|&(x, y)| x.is_finite() && y.is_finite() && (x != 0.0 || y != 0.0))
                    .map(|(x, y)| source2_to_vec2(f64::from(x), f64::from(y)));
                let target = physical_target()
                    .filter(|&eid| eid != caster || entry.target_is_self == Some(true))
                    .map(Box::new);
                let level = entry
                    .ability_level
                    .and_then(|v| u8::try_from(v).ok())
                    .filter(|&lvl| lvl > 0);
                out.push(EventKind::AbilityCast {
                    caster,
                    ability,
                    point,
                    aim_end: None,
                    target,
                    facing: None,
                    level,
                    audience: None,
                });
            }
        }
        combat_log::ITEM => {
            if let Some(Inflictor::Item(item)) = inflictor {
                let at = entry
                    .location_x
                    .zip(entry.location_y)
                    .filter(|&(x, y)| x.is_finite() && y.is_finite() && (x != 0.0 || y != 0.0))
                    .map(|(x, y)| source2_to_vec2(f64::from(x), f64::from(y)));
                out.push(EventKind::ItemUsed {
                    caster: physical_attacker(),
                    item,
                    at,
                    target: physical_target(),
                });
            }
        }
        combat_log::PURCHASE => {
            if let Some((slot, _, _)) = target_hero.or(attacker_hero)
                && let Some(item_name) = names.get(entry.value)
                && let Some(item) = cat.item_by_key(item_name)
                // Dota also logs what the parts a player bought built, which no one bought, and what
                // two of a kind made: a Ward Dispenser, a Great Famango.
                && dotaoss_core::item_def(item)
                    .is_some_and(|def| def.components.is_empty() && !def.unbuyable)
            {
                out.push(EventKind::ItemBought { slot, item });
            }
        }
        combat_log::BUYBACK => {
            if let Some(pid) = entry.value.and_then(|v| i32::try_from(v).ok())
                && let Some(slot) = (ctx.slot_from_player_id)(pid)
            {
                out.push(EventKind::BoughtBack { slot });
            } else if let Some((slot, _, _)) = target_hero.or(attacker_hero) {
                out.push(EventKind::BoughtBack { slot });
            }
        }
        combat_log::HERO_LEVELUP => {
            if let Some((_, unit, _)) = target_hero.or(attacker_hero)
                && let Some(lvl) = entry.value.and_then(|v| u8::try_from(v).ok())
                && lvl >= 2
            {
                out.push(EventKind::LevelUp { unit, level: lvl });
            }
        }
        combat_log::PICKUP_RUNE => {
            if let Some((slot, hero_unit, team)) = attacker_hero.or(target_hero)
                && let Some(raw_rune) = entry.value.or(entry.rune_type)
                && let Some(rune_kind) = rune_from_dota(raw_rune as i32)
            {
                let unit = attacker_name
                    .or(target_name)
                    .and_then(|name| {
                        pick_vanished_rune_body(
                            ctx,
                            used_vanished_runes,
                            name,
                            team,
                            slot,
                            rune_kind,
                        )
                    })
                    .unwrap_or(hero_unit);
                out.push(EventKind::RuneActivated {
                    unit,
                    kind: rune_kind,
                    bottled: false,
                    gold: None,
                });
            }
        }
        combat_log::ATTACK_EVADE => {
            if let Some(target) = physical_target() {
                out.push(EventKind::Missed {
                    source: physical_attacker(),
                    target,
                });
            }
        }
        combat_log::UNIT_TELEPORTED => {
            if let Some((slot, _, _)) = target_hero.or(attacker_hero) {
                out.push(EventKind::Teleported { slot, landed: true });
            }
        }
        combat_log::AEGIS_TAKEN => {
            if let Some((slot, _, team)) = attacker_hero.or(target_hero) {
                out.push(EventKind::ItemTaken {
                    item: ItemId::AEGIS,
                    by: slot,
                    team,
                });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use dotadem::combat_log::CombatLogNames;
    use dotadem::{Limits, StringTables};

    use super::*;
    use crate::combat_units::{CombatUnit, UnitRole};

    fn test_tables_with_names(names: &[&str]) -> StringTables {
        let mut tables = StringTables::new(Limits::default());
        let payload = encode_create_string_table("CombatLogNames", names);
        let msg = dotadem::Message::CreateStringTable(
            dotadem::message::net::CreateStringTable::decode(&payload).expect("decode table"),
        );
        tables.apply_message(&msg, |_, _| {}).expect("apply table");
        tables
    }

    fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn encode_bytes_field(field: u32, bytes: &[u8], out: &mut Vec<u8>) {
        encode_varint((u64::from(field) << 3) | 2, out);
        encode_varint(bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }

    fn encode_varint_field(field: u32, val: u64, out: &mut Vec<u8>) {
        encode_varint(u64::from(field) << 3, out);
        encode_varint(val, out);
    }

    fn encode_create_string_table(name: &str, entries: &[&str]) -> Vec<u8> {
        // Minimal uncompressed CreateStringTable proto containing `entries` as keys.
        let mut raw = Vec::new();
        // Bitstream: entry_bits = 1 (incremental = false -> bit 0? Actually build via bit writer).
        // Simpler: test via CombatLogEntry directly with a mocked empty StringTables? No, `names.get`
        // needs a real CombatLogNames table. Use `dotadem::combat_log::CombatLogEntry::decode` +
        // encode `CreateStringTable` with `string_data` bit stream:
        let mut bits: Vec<bool> = Vec::new();
        let push_bits = |bits: &mut Vec<bool>, val: u32, count: u32| {
            for i in 0..count {
                bits.push(((val >> i) & 1) != 0);
            }
        };
        for key in entries {
            bits.push(true); // incremental index
            bits.push(true); // has key
            bits.push(false); // no history reuse
            for &b in key.as_bytes() {
                push_bits(&mut bits, u32::from(b), 8);
            }
            push_bits(&mut bits, 0, 8); // NUL terminator
            bits.push(false); // no value
        }
        let mut byte = 0u8;
        for (i, bit) in bits.into_iter().enumerate() {
            if bit {
                byte |= 1 << (i % 8);
            }
            if i % 8 == 7 {
                raw.push(byte);
                byte = 0;
            }
        }
        if !raw.is_empty() || byte != 0 {
            raw.push(byte);
        }
        let mut out = Vec::new();
        encode_bytes_field(1, name.as_bytes(), &mut out);
        encode_varint_field(2, entries.len() as u64, &mut out); // num_entries
        encode_varint_field(3, 0, &mut out); // user_data_fixed_size = false
        encode_varint_field(4, 0, &mut out); // user_data_size
        encode_varint_field(5, 0, &mut out); // user_data_size_bits
        encode_varint_field(6, 0, &mut out); // flags
        encode_bytes_field(7, &raw, &mut out); // string_data
        encode_varint_field(8, 0, &mut out); // data_compressed = false
        out
    }

    #[test]
    fn reincarnation_and_meepo_clone_cascade_do_not_emit_fake_deaths() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_meepo",
            "npc_dota_hero_puck",
            "meepo_divided_we_stand",
        ]);
        let names = CombatLogNames::new(&tables);
        assert_eq!(names.get(Some(0)), Some("npc_dota_hero_meepo"));
        assert_eq!(names.get(Some(1)), Some("npc_dota_hero_puck"));
        assert_eq!(names.get(Some(2)), Some("meepo_divided_we_stand"));

        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_meepo" => Some((SlotId::of::<0>(), EntityId::new(10, 1), Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId::of::<5>(), EntityId::new(20, 1), Team::Dire)),
            _ => None,
        };
        let summon_lookup = |_: &str, _: Team| None;
        let struct_lookup = |_: &str, _: Team| None;
        let slot_lookup = |_: i32| None;
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &summon_lookup,
            structure_by_name_team: &struct_lookup,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &slot_lookup,
            kill_credits: &[],
            units: &CombatUnits::default(),
        };

        // 1. Reincarnation death (`will_reincarnate = true`) -> ignored.
        let mut reinc = CombatLogEntry::decode(&[]).expect("empty entry");
        reinc.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DEATH));
        reinc.attacker_name = Some(1);
        reinc.target_name = Some(0);
        reinc.will_reincarnate = Some(true);
        let mut out = Vec::new();
        project_combat_log_entry(&reinc, &names, &ctx, &mut out);
        assert!(
            out.is_empty(),
            "reincarnation must not emit EventKind::Died"
        );

        // 2. Meepo clone cascade (`meepo_divided_we_stand` self-kill) -> ignored.
        let mut clone_death = CombatLogEntry::decode(&[]).expect("empty entry");
        clone_death.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DEATH));
        clone_death.attacker_name = Some(0);
        clone_death.target_name = Some(0);
        clone_death.inflictor_name = Some(2);
        project_combat_log_entry(&clone_death, &names, &ctx, &mut out);
        assert!(
            out.is_empty(),
            "Meepo clone cascade must not emit EventKind::Died"
        );

        // 3. True enemy kill of Meepo -> emits exactly one `EventKind::Died`.
        let mut real_death = CombatLogEntry::decode(&[]).expect("empty entry");
        real_death.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DEATH));
        real_death.attacker_name = Some(1);
        real_death.target_name = Some(0);
        project_combat_log_entry(&real_death, &names, &ctx, &mut out);
        assert_eq!(out.len(), 1);
        assert!(matches!(
            out[0],
            EventKind::Died {
                unit,
                killer: Some(killer),
                denied: false,
                ..
            } if unit == EntityId::new(10, 1) && killer == EntityId::new(20, 1)
        ));
    }

    #[test]
    fn hero_death_bounty_aggregates_combat_log_gold_reason_12() {
        let tables = test_tables_with_names(&["npc_dota_hero_meepo", "npc_dota_hero_puck"]);
        let names = CombatLogNames::new(&tables);
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_meepo" => Some((SlotId::of::<0>(), EntityId::new(10, 1), Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId::of::<5>(), EntityId::new(20, 1), Team::Dire)),
            _ => None,
        };
        let summon_lookup = |_: &str, _: Team| None;
        let struct_lookup = |_: &str, _: Team| None;
        let slot_lookup = |_: i32| None;
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &summon_lookup,
            structure_by_name_team: &struct_lookup,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &slot_lookup,
            kill_credits: &[],
            units: &CombatUnits::default(),
        };

        let mut death = CombatLogEntry::decode(&[]).expect("empty entry");
        death.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DEATH));
        death.attacker_name = Some(1); // Puck
        death.target_name = Some(0); // Meepo

        // Source 2 emits `combat_log::GOLD` with `gold_reason == 12` (hero kill) for the killer
        // in the same tick batch (bounty + killer's assist share).
        let mut gold_bounty = CombatLogEntry::decode(&[]).expect("empty entry");
        gold_bounty.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::GOLD));
        gold_bounty.target_name = Some(1); // Puck receives kill bounty
        gold_bounty.value = Some(210);
        gold_bounty.gold_reason = Some(12);

        let mut gold_assist = CombatLogEntry::decode(&[]).expect("empty entry");
        gold_assist.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::GOLD));
        gold_assist.target_name = Some(1); // Puck's AoE kill gold share
        gold_assist.value = Some(40);
        gold_assist.gold_reason = Some(12);

        let mut out = Vec::new();
        project_combat_log_batch(&[death, gold_bounty, gold_assist], &names, &ctx, &mut out);
        assert!(matches!(out[0], EventKind::Died { .. }));
        assert!(
            matches!(
                out.get(1),
                Some(EventKind::Paid {
                    payment: Payment::Gold {
                        amount: 250,
                        why: GoldWhy::KillBounty,
                        ..
                    },
                    ..
                })
            ),
            "expected EventKind::Paid with 250 KillBounty gold, got {:?}",
            out
        );
    }

    #[test]
    fn a_kill_whose_last_hit_was_a_creeps_is_credited_to_the_hero_the_game_announces() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_meepo",
            "npc_dota_hero_puck",
            "npc_dota_creep_badguys_melee",
        ]);
        let puck = EntityId::new(20, 1);
        let hero_lookup = |key: &str| match key {
            "npc_dota_hero_meepo" => Some((SlotId::of::<0>(), EntityId::new(10, 1), Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId::of::<5>(), puck, Team::Dire)),
            _ => None,
        };
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &|_, _| None,
            structure_by_name_team: &|_, _| None,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &|_| None,
            kill_credits: &[(SlotId::of::<0>(), puck)],
            units: &CombatUnits::default(),
        };
        let mut death = CombatLogEntry::decode(&[]).expect("empty entry");
        death.kind = Some(combat_log::DEATH.into());
        death.attacker_name = Some(2);
        death.attacker_team = Some(3);
        death.target_name = Some(0);
        death.target_team = Some(2);
        let mut bounty = CombatLogEntry::decode(&[]).expect("empty entry");
        bounty.kind = Some(combat_log::GOLD.into());
        bounty.target_name = Some(1);
        bounty.value = Some(160);
        bounty.gold_reason = Some(12);

        let mut out = Vec::new();
        project_combat_log_batch(
            &[death, bounty],
            &CombatLogNames::new(&tables),
            &ctx,
            &mut out,
        );
        assert!(
            matches!(&out[0], EventKind::Died { killer: None, credited_hero: Some(hero), .. } if **hero == puck),
            "{out:?}"
        );
        assert!(
            matches!(
                out[1],
                EventKind::Paid {
                    payment: Payment::Gold {
                        amount: 160,
                        why: GoldWhy::KillBounty,
                        ..
                    },
                    ..
                }
            ),
            "{out:?}"
        );
    }

    #[test]
    fn what_a_player_bought_is_told_and_what_its_parts_built_is_not() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_puck",
            "item_recipe_magic_wand",
            "item_magic_wand",
        ]);
        let names = CombatLogNames::new(&tables);
        let slot = SlotId::of::<5>();
        let hero_lookup = |key: &str| {
            (key == "npc_dota_hero_puck").then_some((slot, EntityId::new(20, 1), Team::Dire))
        };
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &|_, _| None,
            structure_by_name_team: &|_, _| None,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &|_| None,
            kill_credits: &[],
            units: &CombatUnits::default(),
        };
        let bought = |item_name: u32| {
            let mut entry = CombatLogEntry::decode(&[]).expect("empty entry");
            entry.kind = Some(dotadem::combat_log::CombatLogKind::from(
                combat_log::PURCHASE,
            ));
            entry.target_name = Some(0);
            entry.value = Some(item_name);
            entry
        };
        let mut out = Vec::new();
        project_combat_log_batch(&[bought(1), bought(2)], &names, &ctx, &mut out);
        let item = catalogue()
            .item_by_key("item_recipe_magic_wand")
            .expect("the recipe");
        assert_eq!(out, [EventKind::ItemBought { slot, item }]);
    }

    #[test]
    fn illusion_attacker_damage_is_attributed_and_death_awards_are_populated() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_phantom_lancer",
            "npc_dota_hero_puck",
            "npc_dota_hero_lion",
        ]);
        let names = CombatLogNames::new(&tables);
        let pl_id = EntityId::new(10, 1);
        let puck_id = EntityId::new(20, 1);
        let lion_id = EntityId::new(11, 1);
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_phantom_lancer" => Some((SlotId::of::<0>(), pl_id, Team::Radiant)),
            "npc_dota_hero_lion" => Some((SlotId::of::<1>(), lion_id, Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId::of::<5>(), puck_id, Team::Dire)),
            _ => None,
        };
        let summon_lookup = |_: &str, _: Team| None;
        let struct_lookup = |_: &str, _: Team| None;
        let slot_lookup = |pid: i32| match pid {
            0 => Some(SlotId::of::<0>()),
            1 => Some(SlotId::of::<1>()),
            5 => Some(SlotId::of::<5>()),
            _ => None,
        };
        let mut units = CombatUnits::default();
        let illusion = standing(12, UnitRole::Illusion, 0);
        units.observe(0, "npc_dota_hero_phantom_lancer", Team::Radiant, illusion);
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &summon_lookup,
            structure_by_name_team: &struct_lookup,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &slot_lookup,
            kill_credits: &[],
            units: &units,
        };

        // 1. Phantom Lancer's illusion damages Puck in its own body.
        let mut illu_dmg = CombatLogEntry::decode(&[]).expect("empty");
        illu_dmg.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DAMAGE));
        illu_dmg.attacker_name = Some(0);
        illu_dmg.is_attacker_illusion = Some(true);
        illu_dmg.target_name = Some(1);
        illu_dmg.is_target_illusion = Some(false);
        illu_dmg.value = Some(120);
        illu_dmg.damage_type = Some(1);

        // 2. PL kills Puck with Lion assisting -> Died::awards must carry KillBounty + AssistGold.
        let mut death = CombatLogEntry::decode(&[]).expect("empty");
        death.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DEATH));
        death.attacker_name = Some(0);
        death.target_name = Some(1);
        let mut killer_gold = CombatLogEntry::decode(&[]).expect("empty");
        killer_gold.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::GOLD));
        killer_gold.target_name = Some(0);
        killer_gold.value = Some(260);
        killer_gold.gold_reason = Some(12);
        let mut assist_gold = CombatLogEntry::decode(&[]).expect("empty");
        assist_gold.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::GOLD));
        assist_gold.target_name = Some(2);
        assist_gold.value = Some(95);
        assist_gold.gold_reason = Some(12);

        let mut out = Vec::new();
        project_combat_log_batch(
            &[illu_dmg, death, killer_gold, assist_gold],
            &names,
            &ctx,
            &mut out,
        );
        assert!(
            matches!(
                out[0],
                EventKind::Damaged {
                    source: Some(s),
                    target: t,
                    amount: 120,
                    ..
                } if s == illusion.id && t == puck_id
            ),
            "illusion damage must name the physical attacker, got {:?}",
            out[0]
        );
        assert!(
            matches!(out[1], EventKind::Died { .. }),
            "hero death must emit Died, got {:?}",
            out[1]
        );
        let paid: Vec<_> = out
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::Paid {
                    to,
                    payment: Payment::Gold { amount, why, .. },
                    ..
                } => Some((to.index(), amount, why)),
                _ => None,
            })
            .collect();
        assert_eq!(
            paid,
            vec![(0, 260, GoldWhy::KillBounty), (1, 95, GoldWhy::Assist),],
            "hero death must emit Paid with killer + assist gold, got {out:?}"
        );
    }

    #[test]
    fn bounty_rune_gold_reason_17_emits_paid_gold_why_rune_for_each_allied_seat() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_lion",
            "npc_dota_hero_puck",
            "npc_dota_hero_sven",
        ]);
        let names = CombatLogNames::new(&tables);
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_lion" => Some((SlotId::of::<0>(), EntityId::new(10, 1), Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId::of::<1>(), EntityId::new(11, 1), Team::Radiant)),
            "npc_dota_hero_sven" => Some((SlotId::of::<5>(), EntityId::new(20, 1), Team::Dire)),
            _ => None,
        };
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &|_, _| None,
            structure_by_name_team: &|_, _| None,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &|_| None,
            kill_credits: &[],
            units: &CombatUnits::default(),
        };

        let mut pickup = CombatLogEntry::decode(&[]).expect("empty");
        pickup.kind = Some(dotadem::combat_log::CombatLogKind::from(
            combat_log::PICKUP_RUNE,
        ));
        pickup.attacker_name = Some(0);
        pickup.value = Some(5); // Bounty rune

        let gold_for = |target: u32, amount: u32, illusion: bool| {
            let mut row = CombatLogEntry::decode(&[]).expect("empty");
            row.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::GOLD));
            row.target_name = Some(target);
            row.value = Some(amount);
            row.gold_reason = Some(GOLD_REASON_BOUNTY_RUNE);
            row.is_target_illusion = Some(illusion);
            row
        };

        let mut out = Vec::new();
        project_combat_log_batch(
            &[
                pickup,
                gold_for(0, 40, false),
                gold_for(1, 40, false),
                gold_for(0, 40, true), // illusions must not duplicate seat payout
            ],
            &names,
            &ctx,
            &mut out,
        );
        let paid: Vec<_> = out
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::Paid {
                    to,
                    team,
                    payment: Payment::Gold { amount, gross, why },
                    from,
                } => Some((to.index(), team, amount, gross, why, from)),
                _ => None,
            })
            .collect();
        assert_eq!(
            paid,
            vec![
                (0, Team::Radiant, 40, 40, GoldWhy::Rune, None),
                (1, Team::Radiant, 40, 40, GoldWhy::Rune, None),
            ],
            "bounty rune gold_reason=17 must emit Paid(GoldWhy::Rune) once per real allied hero, got {out:?}"
        );
        assert!(
            out.iter().any(|ev| matches!(
                ev,
                EventKind::RuneActivated {
                    kind: RuneKind::Bounty,
                    ..
                }
            )),
            "RuneActivated must remain emitted alongside Paid, got {out:?}"
        );
    }

    #[test]
    fn hand_of_midas_gold_reason_23_emits_paid_item_midas_without_double_counting() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_invoker",
            "npc_dota_creep_badguys_melee",
            "item_hand_of_midas",
        ]);
        let names = CombatLogNames::new(&tables);
        let invoker_id = EntityId::new(10, 1);
        let creep_id = EntityId::new(99, 1);
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_invoker" => Some((SlotId::of::<0>(), invoker_id, Team::Radiant)),
            _ => None,
        };
        let mut units = CombatUnits::default();
        units.observe(
            0,
            "npc_dota_creep_badguys_melee",
            Team::Dire,
            CombatUnit {
                id: creep_id,
                role: UnitRole::Companion,
                owner: None,
            },
        );
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &|_, _| None,
            structure_by_name_team: &|_, _| None,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &|_| None,
            kill_credits: &[],
            units: &units,
        };

        let mut death = CombatLogEntry::decode(&[]).expect("empty");
        death.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DEATH));
        death.attacker_name = Some(0);
        death.target_name = Some(1);
        death.target_team = Some(3); // Dire
        death.inflictor_name = Some(2);
        death.timestamp_raw = Some(420.0);

        let mut midas_gold = CombatLogEntry::decode(&[]).expect("empty");
        midas_gold.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::GOLD));
        midas_gold.target_name = Some(0);
        midas_gold.value = Some(160);
        midas_gold.gold_reason = Some(GOLD_REASON_MIDAS);
        midas_gold.timestamp_raw = Some(420.0);

        let mut out = Vec::new();
        project_combat_log_batch(&[death, midas_gold], &names, &ctx, &mut out);
        let paid: Vec<_> = out
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::Paid {
                    to,
                    team,
                    payment: Payment::Gold { amount, gross, why },
                    from,
                } => Some((to.index(), team, amount, gross, why, from)),
                _ => None,
            })
            .collect();
        assert_eq!(
            paid,
            vec![(
                0,
                Team::Radiant,
                160,
                160,
                GoldWhy::Item(ItemId::HAND_OF_MIDAS),
                Some(creep_id),
            )],
            "Midas gold_reason=23 must emit one Paid(GoldWhy::Item(HAND_OF_MIDAS)) referencing the transmuted creep, got {out:?}"
        );

        // Standalone Midas gold entry without a paired DEATH still emits Paid with from = None.
        let mut standalone_out = Vec::new();
        let mut standalone = CombatLogEntry::decode(&[]).expect("empty");
        standalone.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::GOLD));
        standalone.target_name = Some(0);
        standalone.value = Some(160);
        standalone.gold_reason = Some(GOLD_REASON_MIDAS);
        project_combat_log_batch(&[standalone], &names, &ctx, &mut standalone_out);
        assert_eq!(
            standalone_out,
            vec![EventKind::Paid {
                to: SlotId::of::<0>(),
                team: Team::Radiant,
                payment: Payment::Gold {
                    amount: 160,
                    gross: 160,
                    why: GoldWhy::Item(ItemId::HAND_OF_MIDAS),
                },
                from: None,
            }]
        );
    }

    fn contract_batch(entries: &[CombatLogEntry<'_>]) -> Vec<EventKind> {
        contract_batch_with_units(entries, &CombatUnits::default())
    }

    fn contract_batch_with_units(
        entries: &[CombatLogEntry<'_>],
        units: &CombatUnits,
    ) -> Vec<EventKind> {
        let tables = test_tables_with_names(&["", "puck", "luna", "lion", "sven", "chen", "tower"]);
        let lookup = |name: &str| {
            let seat = match name {
                "puck" => 0,
                "luna" => 1,
                "lion" => 2,
                "sven" => 5,
                "chen" => 6,
                _ => return None,
            };
            let team = if seat < 5 { Team::Radiant } else { Team::Dire };
            Some((
                SlotId::new(seat).expect("slot"),
                EntityId::new(u32::from(seat) + 100, 1),
                team,
            ))
        };
        let ctx = EventContext {
            hero_slot_by_key: &lookup,
            summon_owner_by_name: &|_, _| None,
            structure_by_name_team: &|_, _| None,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &|pid| u8::try_from(pid).ok().and_then(SlotId::new),
            kill_credits: &[],
            units,
        };
        let mut out = Vec::new();
        project_combat_log_batch(entries, &CombatLogNames::new(&tables), &ctx, &mut out);
        out
    }

    fn combat_entry(kind: i32) -> CombatLogEntry<'static> {
        let mut entry = CombatLogEntry::decode(&[]).unwrap();
        entry.kind = Some(dotadem::combat_log::CombatLogKind::from(kind));
        entry
    }

    #[test]
    fn what_a_golem_burns_counts_for_the_spell_that_called_it() {
        let spell = summoning_spell("warlock_golem_permanent_immolation").expect("immolation");
        assert_eq!(
            catalogue().ability_by_key(spell),
            Some(dotaoss_proto::AbilityId::CHAOTIC_OFFERING)
        );
        assert_eq!(summoning_spell("warlock_golem_flaming_fists"), None);
        assert_eq!(
            catalogue().ability_by_key("warlock_golem_flaming_fists"),
            Some(dotaoss_proto::AbilityId::WARLOCK_GOLEM_FLAMING_FISTS)
        );
        assert_eq!(summoning_spell("lion_impale"), None);
    }

    #[test]
    fn the_damage_source_distinguishes_same_named_enemy_illusions() {
        let mut hit = combat_entry(combat_log::DAMAGE);
        hit.attacker_name = Some(1);
        hit.target_name = Some(1);
        hit.damage_source_name = Some(4);
        hit.attacker_team = Some(3);
        hit.is_attacker_illusion = Some(true);
        hit.value = Some(12);
        let mut unresolved = hit;
        unresolved.damage_source_name = Some(2);
        let mut units = CombatUnits::default();
        units.observe(0, "puck", Team::Dire, standing(109, UnitRole::Illusion, 5));
        units.observe(0, "puck", Team::Dire, standing(110, UnitRole::Illusion, 6));
        let out = contract_batch_with_units(&[hit, unresolved], &units);
        assert!(matches!(
            &out[..],
            [
                EventKind::Damaged {
                    source: Some(source),
                    ..
                },
                EventKind::Damaged { source: None, .. },
            ] if source.index() == 109
        ));
    }

    #[test]
    fn critical_marker_names_only_the_matching_attack_in_the_batch() {
        let mut marker = combat_entry(combat_log::CRITICAL_DAMAGE);
        marker.attacker_name = Some(1);
        marker.target_name = Some(4);
        marker.timestamp_raw = Some(100.0);
        marker.health = Some(1000);
        marker.value = Some(250);
        let damage = |category, value, health| {
            let mut hit = marker;
            hit.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DAMAGE));
            hit.damage_category = Some(category);
            hit.value = Some(value);
            hit.health = Some(health);
            hit
        };
        let hit = damage(1, 200, 800);
        let spell = damage(0, 100, 900);
        let secondary = damage(1, 77, 723);
        let out = contract_batch(&[marker, spell, hit, secondary]);
        assert!(matches!(
            &out[..],
            [
                EventKind::Damaged {
                    critical: false,
                    ..
                },
                EventKind::Damaged { critical: true, .. },
                EventKind::Damaged {
                    critical: false,
                    ..
                },
            ]
        ));
        let ambiguous = contract_batch(&[marker, hit, hit]);
        assert!(ambiguous.iter().all(|e| matches!(
            e,
            EventKind::Damaged {
                critical: false,
                ..
            }
        )));
    }

    fn kill_gold(recipient: u32, amount: u32) -> CombatLogEntry<'static> {
        let mut row = combat_entry(combat_log::GOLD);
        row.target_name = Some(recipient);
        row.value = Some(amount);
        row.gold_reason = Some(12);
        row
    }

    fn hero_death(killer: u32, victim: u32, assister: u8) -> CombatLogEntry<'static> {
        // Packed assist_players field, with one roster player ID.
        let mut row = CombatLogEntry::decode(match assister {
            1 => &[0xc2, 0x02, 1, 1],
            2 => &[0xc2, 0x02, 1, 2],
            _ => &[],
        })
        .unwrap();
        row.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DEATH));
        row.attacker_name = Some(killer);
        row.target_name = Some(victim);
        row
    }

    fn awards_by_seat(events: &[EventKind], death_event: &EventKind) -> Vec<(u8, i32)> {
        let EventKind::Died { unit, .. } = *death_event else {
            return Vec::new();
        };
        let mut amounts: Vec<_> = events
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::Paid {
                    to,
                    payment: Payment::Gold { amount, .. },
                    from: Some(from),
                    ..
                } if from == unit => Some((to.index(), amount)),
                _ => None,
            })
            .collect();
        amounts.sort_unstable();
        amounts
    }

    #[test]
    fn wave4_b21_denied_hero_death_preserves_enemy_gold_without_awarding_the_denier() {
        let death = hero_death(5, 4, 0);
        let out = contract_batch(&[death, kill_gold(1, 80), kill_gold(5, 40)]);
        assert!(matches!(out[0], EventKind::Died { denied: true, .. }));
        assert_eq!(awards_by_seat(&out, &out[0]), [(0, 80)]);
    }

    #[test]
    fn kill_gold_includes_nearby_teammates_who_did_not_assist() {
        let death = hero_death(1, 4, 1);
        assert_eq!(death.assist_players().next().unwrap().unwrap(), 1);
        let out = contract_batch(&[death, kill_gold(1, 302), kill_gold(2, 47), kill_gold(3, 47)]);
        assert_eq!(awards_by_seat(&out, &out[0]), [(0, 302), (1, 47), (2, 47)]);
    }

    #[test]
    fn a_tower_kill_can_give_aoe_gold_to_heroes() {
        let out = contract_batch(&[hero_death(6, 4, 1), kill_gold(1, 140), kill_gold(2, 140)]);
        assert_eq!(awards_by_seat(&out, &out[0]), [(0, 140), (1, 140)]);
        assert!(matches!(out[0], EventKind::Died { killer: None, .. }));
    }

    #[test]
    fn multi_kill_keeps_each_seats_gold_and_uses_exclusive_assist_evidence() {
        let out = contract_batch(&[
            hero_death(1, 4, 1),
            hero_death(1, 5, 2),
            kill_gold(1, 451),
            kill_gold(2, 47),
            kill_gold(3, 45),
        ]);
        assert_eq!(awards_by_seat(&out, &out[0]), [(0, 226), (1, 47)]);
        assert_eq!(awards_by_seat(&out, &out[1]), [(0, 225), (2, 45)]);
    }

    #[test]
    fn tempest_double_kill_gold_does_not_inflate_another_hero_death_in_the_same_broadcast() {
        // Table: 1=puck(R0), 2=luna(R1), 3=lion(R2), 4=sven(D5), 5=chen(D6), 6=tower, 7=tempest_debuff
        let tables = test_tables_with_names(&[
            "",
            "puck",
            "luna",
            "lion",
            "sven",
            "chen",
            "tower",
            "modifier_arc_warden_tempest_double_debuff",
        ]);
        let lookup = |name: &str| {
            let seat = match name {
                "puck" => 0,
                "luna" => 1,
                "lion" => 2,
                "sven" => 5,
                "chen" => 6,
                _ => return None,
            };
            let team = if seat < 5 { Team::Radiant } else { Team::Dire };
            Some((
                SlotId::new(seat).expect("slot"),
                EntityId::new(u32::from(seat) + 100, 1),
                team,
            ))
        };
        let ctx = EventContext {
            hero_slot_by_key: &lookup,
            summon_owner_by_name: &|_, _| None,
            structure_by_name_team: &|_, _| None,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &|pid| u8::try_from(pid).ok().and_then(SlotId::new),
            kill_credits: &[],
            units: &CombatUnits::default(),
        };
        // At t = 1176.867: Dire sven (4) kills Radiant puck's (1) Tempest Double -> 220 GOLD(12)
        // + MODIFIER_REMOVE of modifier_arc_warden_tempest_double_debuff at health 0 (no hero DEATH).
        let mut clone_gold = kill_gold(4, 220);
        clone_gold.timestamp_raw = Some(1176.867);
        let mut clone_remove = combat_entry(combat_log::MODIFIER_REMOVE);
        clone_remove.attacker_name = Some(1);
        clone_remove.target_name = Some(1);
        clone_remove.inflictor_name = Some(7);
        clone_remove.health = Some(0);
        clone_remove.timestamp_raw = Some(1176.867);

        // At t = 1176.900 in the same broadcast: Dire chen (5) kills Radiant luna (2) with sven (4)
        // assisting -> 250 GOLD(12) to chen and 70 GOLD(12) to sven.
        let mut death = hero_death(5, 2, 5);
        death.timestamp_raw = Some(1_176.9);
        let mut killer_gold = kill_gold(5, 250);
        killer_gold.timestamp_raw = Some(1_176.9);
        let mut assist_gold = kill_gold(4, 70);
        assist_gold.timestamp_raw = Some(1_176.9);

        let mut out = Vec::new();
        project_combat_log_batch(
            &[clone_gold, clone_remove, death, killer_gold, assist_gold],
            &CombatLogNames::new(&tables),
            &ctx,
            &mut out,
        );
        // Dire sven's 220 Tempest Double bounty from t=1176.867 must NOT inflate luna's death at t=1176.900.
        assert_eq!(awards_by_seat(&out, &out[0]), [(5, 70), (6, 250)]);
    }

    #[test]
    fn a15_hp_removal_distinguishes_self_cost_from_enemy_damage() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_huskar",
            "npc_dota_hero_puck",
            "huskar_burning_spear",
            "phoenix_sun_ray",
            "undying_soul_rip",
            "kunkka_ghostship",
            "necrolyte_heartstopper_aura",
        ]);
        let names = CombatLogNames::new(&tables);
        let huskar_id = EntityId::new(10, 1);
        let puck_id = EntityId::new(20, 1);
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_huskar" => Some((SlotId::of::<0>(), huskar_id, Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId::of::<5>(), puck_id, Team::Dire)),
            _ => None,
        };
        let summon_lookup = |_: &str, _: Team| None;
        let struct_lookup = |_: &str, _: Team| None;
        let slot_lookup = |_: i32| None;
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &summon_lookup,
            structure_by_name_team: &struct_lookup,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &slot_lookup,
            kill_credits: &[],
            units: &CombatUnits::default(),
        };

        let mk_dmg = |target_idx: u32, inflictor_idx: u32, is_self: bool, dmg_type: u32| {
            let mut e = CombatLogEntry::decode(&[]).expect("empty");
            e.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::DAMAGE));
            e.attacker_name = Some(0);
            e.target_name = Some(target_idx);
            e.inflictor_name = Some(inflictor_idx);
            e.target_is_self = Some(is_self);
            e.damage_type = Some(dmg_type);
            e.value = Some(50);
            e
        };

        let entries = [
            // 0: Huskar burning spear enemy burn -> NOT removal.
            mk_dmg(1, 2, false, 2),
            // 1: Huskar burning spear self HP cost -> removal.
            mk_dmg(0, 2, true, 0),
            // 2: Phoenix sun ray enemy damage -> NOT removal.
            mk_dmg(1, 3, false, 2),
            // 3: Undying soul rip magical enemy damage -> NOT removal.
            mk_dmg(1, 4, false, 2),
            // 4: Undying soul rip HP-removal siphon (dmg_type == 0) -> removal.
            mk_dmg(0, 4, false, 0),
            // 5: Kunkka ghostship crash (dmg_type == 2) -> NOT removal.
            mk_dmg(1, 5, false, 2),
            // 6: Kunkka ghostship rum hangover (dmg_type == 0) -> removal.
            mk_dmg(0, 5, false, 0),
            // 7: Heartstopper Aura -> always removal.
            mk_dmg(1, 6, false, 0),
        ];
        let mut out = Vec::new();
        project_combat_log_batch(&entries, &names, &ctx, &mut out);
        let removals: Vec<bool> = out
            .iter()
            .map(|e| match *e {
                EventKind::Damaged { removal, .. } => removal,
                _ => panic!("expected Damaged"),
            })
            .collect();
        assert_eq!(
            removals,
            vec![false, true, false, false, true, false, true, true],
            "enemy spell damage must not be flagged removal: true"
        );
    }

    #[test]
    fn a16_heal_from_regen_preserves_ability_inflicted_allied_heals() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_juggernaut",
            "npc_dota_hero_puck",
            "juggernaut_healing_ward",
        ]);
        let names = CombatLogNames::new(&tables);
        let jugg_id = EntityId::new(10, 1);
        let puck_id = EntityId::new(11, 1);
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_juggernaut" => Some((SlotId::of::<0>(), jugg_id, Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId::of::<1>(), puck_id, Team::Radiant)),
            _ => None,
        };
        let summon_lookup = |_: &str, _: Team| None;
        let struct_lookup = |_: &str, _: Team| None;
        let slot_lookup = |_: i32| None;
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &summon_lookup,
            structure_by_name_team: &struct_lookup,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &slot_lookup,
            kill_credits: &[],
            units: &CombatUnits::default(),
        };

        // 1. Allied ability-inflicted regen heal -> MUST be emitted.
        let mut ally_ward_heal = CombatLogEntry::decode(&[]).expect("empty");
        ally_ward_heal.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::HEAL));
        ally_ward_heal.attacker_name = Some(0);
        ally_ward_heal.target_name = Some(1);
        ally_ward_heal.inflictor_name = Some(2);
        ally_ward_heal.target_is_self = Some(false);
        ally_ward_heal.heal_from_regen = Some(true);
        ally_ward_heal.value = Some(42);

        // 2. Passive base regen without inflictor -> MUST be skipped.
        let mut base_regen = CombatLogEntry::decode(&[]).expect("empty");
        base_regen.kind = Some(dotadem::combat_log::CombatLogKind::from(combat_log::HEAL));
        base_regen.attacker_name = Some(1);
        base_regen.target_name = Some(1);
        base_regen.target_is_self = Some(true);
        base_regen.heal_from_regen = Some(true);
        base_regen.value = Some(5);

        let mut out = Vec::new();
        project_combat_log_batch(&[ally_ward_heal, base_regen], &names, &ctx, &mut out);
        assert_eq!(
            out.len(),
            1,
            "expected only allied ability regen heal: {out:?}"
        );
        assert!(matches!(
            out[0],
            EventKind::Healed {
                source: Some(s),
                target: t,
                amount: 42,
                ..
            } if s == jugg_id && t == puck_id
        ));
    }

    /// Radiant (2) and Dire (3) as the combat log writes sides.
    const RADIANT: u32 = 2;
    const DIRE: u32 = 3;

    fn unit_id(idx: u32) -> EntityId {
        EntityId::new(idx, 1)
    }

    fn standing(idx: u32, role: UnitRole, owner: u8) -> CombatUnit {
        CombatUnit {
            id: unit_id(idx),
            role,
            owner: Some(SlotId::new(owner).expect("slot")),
        }
    }

    /// One heal line: names are indexes into the table of the test.
    fn heal_line(
        attacker: u32,
        target: u32,
        damage_source: u32,
        inflictor: Option<u32>,
        sides: (u32, u32),
    ) -> CombatLogEntry<'static> {
        let mut line = combat_entry(combat_log::HEAL);
        line.attacker_name = Some(attacker);
        line.target_name = Some(target);
        line.damage_source_name = Some(damage_source);
        line.inflictor_name = inflictor;
        line.attacker_team = Some(sides.0);
        line.target_team = Some(sides.1);
        line.is_attacker_hero = Some(true);
        line.is_target_hero = Some(true);
        line.is_attacker_illusion = Some(false);
        line.is_target_illusion = Some(false);
        line.target_is_self = Some(false);
        line.value = Some(37);
        line
    }

    /// Projects one line with the heroes of the given names as seat heroes (slot, entity idx) on
    /// the side given.
    fn project_heal(
        names: &[&str],
        seat_heroes: &[(&str, u8, u32, Team)],
        units: &CombatUnits,
        line: &CombatLogEntry<'_>,
    ) -> Vec<EventKind> {
        let tables = test_tables_with_names(names);
        let hero_lookup = |key: &str| {
            seat_heroes
                .iter()
                .find(|(name, ..)| *name == key)
                .map(|&(_, slot, idx, team)| (SlotId::new(slot).expect("slot"), unit_id(idx), team))
        };
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &|_, _| None,
            structure_by_name_team: &|_, _| None,
            roshan_entity: None,
            tormentor_entity: None,
            vanished_runes: &[],
            slot_from_player_id: &|_| None,
            kill_credits: &[],
            units,
        };
        let mut out = Vec::new();
        project_combat_log_entry(line, &CombatLogNames::new(&tables), &ctx, &mut out);
        out
    }

    const DRUID: &str = "npc_dota_hero_lone_druid";
    const BEAR: &str = "npc_dota_lone_druid_bear1";
    const SPIRIT_LINK: &str = "lone_druid_spirit_link";

    #[test]
    fn spirit_link_heal_into_the_bear_names_the_bear_as_recipient_and_the_druid_as_healer() {
        let mut units = CombatUnits::default();
        units.observe(1, BEAR, Team::Radiant, standing(11, UnitRole::Companion, 0));
        let line = heal_line(0, 1, 0, Some(2), (RADIANT, RADIANT));
        let out = project_heal(
            &[DRUID, BEAR, SPIRIT_LINK],
            &[(DRUID, 0, 10, Team::Radiant)],
            &units,
            &line,
        );
        assert_eq!(
            out,
            [EventKind::Healed {
                source: Some(unit_id(10)),
                target: unit_id(11),
                amount: 37,
                mana: 0,
                inflictor: catalogue()
                    .ability_by_key(SPIRIT_LINK)
                    .map(Inflictor::Ability),
            }]
        );
    }

    #[test]
    fn an_ally_hero_healing_the_bear_keeps_both_as_distinct_entities() {
        let mut units = CombatUnits::default();
        units.observe(1, BEAR, Team::Radiant, standing(11, UnitRole::Companion, 0));
        let largo = "npc_dota_hero_largo";
        let line = heal_line(0, 1, 0, None, (RADIANT, RADIANT));
        let out = project_heal(
            &[largo, BEAR],
            &[(DRUID, 0, 10, Team::Radiant), (largo, 4, 14, Team::Radiant)],
            &units,
            &line,
        );
        assert!(matches!(
            out[..],
            [EventKind::Healed { source: Some(s), target: t, amount: 37, .. }]
                if s == unit_id(14) && t == unit_id(11)
        ));
    }

    #[test]
    fn a_self_heal_of_the_bear_or_a_hero_stays_one_entity() {
        let mut units = CombatUnits::default();
        units.observe(1, BEAR, Team::Radiant, standing(11, UnitRole::Companion, 0));
        let mut bear = heal_line(1, 1, 0, None, (RADIANT, RADIANT));
        bear.target_is_self = Some(true);
        let mut hero = heal_line(0, 0, 0, None, (RADIANT, RADIANT));
        hero.target_is_self = Some(true);
        let seats = [(DRUID, 0, 10, Team::Radiant)];
        for (line, id) in [(bear, 11), (hero, 10)] {
            let out = project_heal(&[DRUID, BEAR], &seats, &units, &line);
            assert!(matches!(
                out[..],
                [EventKind::Healed { source: Some(s), target: t, .. }]
                    if s == unit_id(id) && t == unit_id(id)
            ));
        }
    }

    #[test]
    fn a_summon_healing_its_owner_is_its_own_entity_and_not_the_owner() {
        let frostmage = "npc_dota_neutral_odobenus_frostmage";
        let enchantress = "npc_dota_hero_enchantress";
        let mut units = CombatUnits::default();
        units.observe(
            1,
            frostmage,
            Team::Dire,
            standing(21, UnitRole::Companion, 6),
        );
        let mut line = heal_line(0, 1, 1, None, (DIRE, DIRE));
        line.is_attacker_hero = Some(false);
        let out = project_heal(
            &[frostmage, enchantress],
            &[(enchantress, 6, 20, Team::Dire)],
            &units,
            &line,
        );
        assert!(matches!(
            out[..],
            [EventKind::Healed { source: Some(s), target: t, .. }]
                if s == unit_id(21) && t == unit_id(20)
        ));
    }

    #[test]
    fn an_illusion_controlled_by_an_ally_heals_its_controller_as_a_different_entity() {
        let (furion, seer) = ("npc_dota_hero_furion", "npc_dota_hero_dark_seer");
        let mut units = CombatUnits::default();
        units.observe(1, furion, Team::Dire, standing(31, UnitRole::Illusion, 7));
        let mut line = heal_line(0, 1, 1, None, (DIRE, DIRE));
        line.is_attacker_illusion = Some(true);
        let out = project_heal(
            &[furion, seer],
            &[(furion, 2, 30, Team::Radiant), (seer, 7, 40, Team::Dire)],
            &units,
            &line,
        );
        assert!(matches!(
            out[..],
            [EventKind::Healed { source: Some(s), target: t, .. }]
                if s == unit_id(31) && t == unit_id(40)
        ));
    }

    #[test]
    fn a_heal_into_an_illusion_names_the_illusion() {
        let (furion, seer) = ("npc_dota_hero_furion", "npc_dota_hero_dark_seer");
        let mut units = CombatUnits::default();
        units.observe(1, furion, Team::Dire, standing(31, UnitRole::Illusion, 7));
        let mut line = heal_line(1, 0, 1, None, (DIRE, DIRE));
        line.is_target_illusion = Some(true);
        let out = project_heal(
            &[furion, seer],
            &[(furion, 2, 30, Team::Radiant), (seer, 7, 40, Team::Dire)],
            &units,
            &line,
        );
        assert!(matches!(
            out[..],
            [EventKind::Healed { source: Some(s), target: t, .. }]
                if s == unit_id(40) && t == unit_id(31)
        ));
    }

    #[test]
    fn a_clone_of_the_hero_heals_the_hero_when_the_line_names_the_hero_on_both_sides() {
        let meepo = "npc_dota_hero_meepo";
        let mut units = CombatUnits::default();
        units.observe(1, meepo, Team::Dire, standing(50, UnitRole::Hero, 5));
        units.observe(1, meepo, Team::Dire, standing(51, UnitRole::Clone, 5));
        let line = heal_line(0, 0, 0, None, (DIRE, DIRE));
        let out = project_heal(&[meepo], &[(meepo, 5, 50, Team::Dire)], &units, &line);
        assert!(matches!(
            out[..],
            [EventKind::Healed { source: Some(s), target: t, .. }]
                if s == unit_id(51) && t == unit_id(50)
        ));
    }

    #[test]
    fn a_replica_of_a_hero_under_another_seat_heals_for_the_seat_the_damage_source_names() {
        let (brood, seer) = ("npc_dota_hero_broodmother", "npc_dota_hero_dark_seer");
        let mut units = CombatUnits::default();
        units.observe(1, brood, Team::Dire, standing(70, UnitRole::Illusion, 7));
        let mut line = heal_line(0, 1, 0, None, (DIRE, DIRE));
        line.is_attacker_illusion = Some(true);
        let out = project_heal(
            &[brood, seer],
            &[(brood, 1, 60, Team::Radiant), (seer, 7, 61, Team::Dire)],
            &units,
            &line,
        );
        assert!(
            matches!(
                out[..],
                [EventKind::Healed { source: Some(s), target: t, .. }]
                    if s == unit_id(60) && t == unit_id(61)
            ),
            "the replica belongs to the seer, the heal to the broodmother: {out:?}"
        );
    }

    #[test]
    fn a_replica_healing_its_own_hero_body_names_another_unit_of_the_seat_booked() {
        let brood = "npc_dota_hero_broodmother";
        let mut units = CombatUnits::default();
        units.observe(1, brood, Team::Dire, standing(70, UnitRole::Illusion, 7));
        units.observe(1, brood, Team::Radiant, standing(71, UnitRole::Illusion, 1));
        let mut line = heal_line(0, 0, 0, None, (DIRE, RADIANT));
        line.is_attacker_illusion = Some(true);
        let out = project_heal(&[brood], &[(brood, 1, 60, Team::Radiant)], &units, &line);
        assert!(
            matches!(
                out[..],
                [EventKind::Healed { source: Some(s), target: t, .. }]
                    if s == unit_id(71) && t == unit_id(60)
            ),
            "the booked seat's own illusion heals its hero: {out:?}"
        );
    }

    #[test]
    fn a_clone_that_left_the_view_is_still_the_healer_of_an_effect_that_outlived_it() {
        let dazzle = "npc_dota_hero_dazzle";
        let mut units = CombatUnits::default();
        units.observe(1, dazzle, Team::Dire, standing(80, UnitRole::Hero, 6));
        units.observe(1, dazzle, Team::Dire, standing(81, UnitRole::Clone, 6));
        units.retire(1 + 5 * dotaoss_core::rules::TICKS_PER_SECOND);
        let line = heal_line(0, 0, 0, None, (DIRE, DIRE));
        let out = project_heal(&[dazzle], &[(dazzle, 6, 80, Team::Dire)], &units, &line);
        assert!(
            matches!(
                out[..],
                [EventKind::Healed { source: Some(s), target: t, .. }]
                    if s == unit_id(81) && t == unit_id(80)
            ),
            "the clone cast the effect before it was gone: {out:?}"
        );
    }

    #[test]
    fn a_heal_into_a_building_or_a_creep_names_no_recipient() {
        let tower = "npc_dota_goodguys_tower1_mid";
        let mut line = heal_line(0, 1, 0, None, (RADIANT, RADIANT));
        line.is_target_hero = Some(false);
        let out = project_heal(
            &[DRUID, tower],
            &[(DRUID, 0, 10, Team::Radiant)],
            &CombatUnits::default(),
            &line,
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn mana_restored_to_the_bear_names_the_bear_too() {
        let mut units = CombatUnits::default();
        units.observe(1, BEAR, Team::Radiant, standing(11, UnitRole::Companion, 0));
        let mut line = heal_line(0, 1, 0, None, (RADIANT, RADIANT));
        line.kind = Some(dotadem::combat_log::CombatLogKind::from(
            combat_log::MANA_RESTORED,
        ));
        let out = project_heal(
            &[DRUID, BEAR],
            &[(DRUID, 0, 10, Team::Radiant)],
            &units,
            &line,
        );
        assert!(matches!(
            out[..],
            [EventKind::Healed { source: Some(s), target: t, amount: 0, mana: 37, .. }]
                if s == unit_id(10) && t == unit_id(11)
        ));
    }

    #[test]
    fn non_vision_wards_do_not_claim_allied_deward_gold() {
        assert!(is_dewardable_ward("npc_dota_observer_wards"));
        assert!(is_dewardable_ward("npc_dota_sentry_wards"));
        assert!(!is_dewardable_ward("npc_dota_venomancer_plague_ward_1"));
        assert!(!is_dewardable_ward("npc_dota_shadow_shaman_ward_1"));
        assert!(!is_dewardable_ward("npc_dota_witch_doctor_death_ward"));
    }
}
