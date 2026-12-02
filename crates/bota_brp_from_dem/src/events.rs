//! Combat log and state-transition event projection into `bota_proto::EventKind`.

use bota_proto::limits::{MAX_DEATH_GOLD_AWARDS, MAX_EVENTS_PER_BATCH};
use bota_proto::{
    DamageKind, EntityId, EventKind, GoldAward, GoldAwardKind, HeroId, Inflictor, ObjectiveKind,
    RuneKind, SlotId, Team, UnitKind, Vec2,
};
use dotadem::combat_log::{CombatLogEntry, CombatLogNames};
use dotadem::kinds::combat_log;
use dotadem::message::dota::{ChatEvent, ChatEventType};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::catalogue::catalogue;
use crate::fields::{source2_to_vec2, team_from_dota};
use crate::kit::rune_from_dota;
use crate::map_data::classify_structure;

/// Matches `bota_client_core::limits::MAX_RESTORATION_REPORT`.
const MAX_RESTORATION_REPORT: i32 = 100_000;

pub(crate) struct RunePickup {
    pub player_id: i32,
    pub kind: RuneKind,
    pub gold: Option<i32>,
    pub source_time: Option<u32>,
}

impl RunePickup {
    pub(crate) fn from_chat(chat: &ChatEvent) -> Option<Self> {
        if chat.event_type != Some(ChatEventType::RUNE_PICKUP) {
            return None;
        }
        // Wisdom shrine experience (source value 8) has no corresponding RuneKind.
        let kind = rune_from_dota(i32::try_from(chat.value?).ok()?)?;
        Some(Self {
            player_id: chat.playerid_1?,
            kind,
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
    bottled: FxHashMap<RuneKey, u32>,
    activated: FxHashMap<RuneKey, (u32, bool)>,
    chats: FxHashMap<(RuneKey, PickupTime, Option<i32>), u32>,
}

impl RuneReports {
    pub(crate) fn merge(
        &mut self,
        tick: u32,
        chat: impl Iterator<Item = RuneActivation>,
        events: &mut Vec<EventKind>,
    ) {
        const BROADCAST_TICKS: u32 = 3;
        let recent = |prior| tick.saturating_sub(prior) <= BROADCAST_TICKS;
        self.bottled.retain(|_, prior| recent(*prior));
        self.activated.retain(|_, (prior, _)| recent(*prior));
        self.chats.retain(|_, prior| recent(*prior));
        for event in &*events {
            if let EventKind::RuneBottled { unit, kind } = *event {
                self.bottled.insert((unit, kind), tick);
            }
        }
        let chat: Vec<_> = chat.collect();
        let chat_keys: FxHashSet<_> = chat
            .iter()
            .map(|pickup| (pickup.unit, pickup.kind))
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
        for RuneActivation {
            unit,
            kind,
            bottled,
            gold,
            source_time,
        } in chat
        {
            let key = (unit, kind);
            let time = source_time.map_or(PickupTime::Sample(tick), PickupTime::Source);
            if (!bottled && self.bottled.contains_key(&key))
                || self.chats.insert((key, time, gold), tick).is_some()
            {
                continue;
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
    fn rune_reports_merge_combat_log_chat_and_bottle_transitions() {
        let unit = EntityId {
            idx: 25,
            generation: 1,
        };
        let kind = RuneKind::Haste;
        let activation = EventKind::RuneActivated {
            unit,
            kind,
            bottled: false,
            gold: None,
        };
        let chat = |bottled| RuneActivation {
            unit,
            kind,
            bottled,
            gold: None,
            source_time: None,
        };
        let mut reports = RuneReports::default();
        let mut events = vec![EventKind::RuneBottled { unit, kind }, activation.clone()];
        reports.merge(100, [chat(false)].into_iter(), &mut events);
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
        let unit = EntityId {
            idx: 25,
            generation: 1,
        };
        let chat = |time, gold| RuneActivation {
            unit,
            kind: RuneKind::Bounty,
            bottled: false,
            gold: Some(gold),
            source_time: Some(time),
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
    pub slot_from_player_id: SlotLookupFn<'a>,
}

/// Projects a single tick's combat log batch into `bota_proto::EventKind`s, pairing
/// `combat_log::DEATH` hero kills with same-batch `combat_log::GOLD` (`gold_reason == 12`)
/// kill bounties and assist gold so `EventKind::Died::{bounty, awards}` populate accurately,
/// and tagging `Damaged::critical` from same-batch `combat_log::CRITICAL_DAMAGE`.
pub(crate) fn project_combat_log_batch(
    entries: &[CombatLogEntry<'_>],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    out: &mut Vec<EventKind>,
) {
    let mut kill_gold_by_hero: rustc_hash::FxHashMap<EntityId, (SlotId, Team, u32)> =
        rustc_hash::FxHashMap::default();
    let mut crit_hits: rustc_hash::FxHashSet<(Option<u32>, Option<u32>, u32)> =
        rustc_hash::FxHashSet::default();
    for entry in entries {
        match entry.kind.map(|k| k.raw()) {
            Some(combat_log::GOLD)
                if entry.gold_reason == Some(12) && !entry.is_target_illusion.unwrap_or(false) =>
            {
                if let Some(tname) = names.get(entry.target_name)
                    && let Some((slot, eid, team)) = (ctx.hero_slot_by_key)(tname)
                {
                    let slot_entry = kill_gold_by_hero.entry(eid).or_insert((slot, team, 0));
                    slot_entry.2 = slot_entry.2.saturating_add(entry.value.unwrap_or(0));
                }
            }
            Some(combat_log::CRITICAL_DAMAGE) => {
                crit_hits.insert((
                    entry.attacker_name,
                    entry.target_name,
                    entry.value.unwrap_or(0),
                ));
            }
            _ => {}
        }
    }

    let start_len = out.len();
    for entry in entries {
        let is_crit = entry.kind.map(|k| k.raw()) == Some(combat_log::DAMAGE)
            && (crit_hits.contains(&(
                entry.attacker_name,
                entry.target_name,
                entry.value.unwrap_or(0),
            )) || crit_hits
                .iter()
                .any(|&(a, t, _)| a == entry.attacker_name && t == entry.target_name));
        project_combat_log_entry_inner(entry, names, ctx, is_crit, out);
    }

    if kill_gold_by_hero.is_empty() {
        return;
    }
    let mut kills_by_killer: rustc_hash::FxHashMap<EntityId, u32> =
        rustc_hash::FxHashMap::default();
    let mut deaths_by_winning_team: [u32; 2] = [0, 0];
    for ev in &out[start_len..] {
        if let EventKind::Died {
            killer: Some(k),
            denied: false,
            ..
        } = *ev
        {
            *kills_by_killer.entry(k).or_insert(0) += 1;
            if let Some(&(_, team, _)) = kill_gold_by_hero.get(&k) {
                match team {
                    Team::Radiant => deaths_by_winning_team[0] += 1,
                    Team::Dire => deaths_by_winning_team[1] += 1,
                    Team::Neutral => {}
                }
            }
        }
    }
    for ev in &mut out[start_len..] {
        if let EventKind::Died {
            killer: Some(k),
            denied: false,
            bounty,
            assists,
            awards,
            ..
        } = ev
        {
            let mut death_awards: Vec<GoldAward> = Vec::new();
            let killer_info = kill_gold_by_hero.get(k).copied();
            let killer_team = killer_info.map(|(_, t, _)| t);
            if let Some((killer_slot, team, total)) = killer_info
                && total > 0
            {
                let count = kills_by_killer.get(k).copied().unwrap_or(1).max(1);
                let share = (total / count).min(i32::MAX as u32) as i32;
                if share > 0 {
                    if bounty.is_none() {
                        *bounty = Some(share);
                    }
                    death_awards.push(GoldAward {
                        recipient: killer_slot,
                        team,
                        kind: GoldAwardKind::KillBounty,
                        amount: share,
                    });
                }
            }
            if let Some(kt) = killer_team {
                let team_deaths = match kt {
                    Team::Radiant => deaths_by_winning_team[0].max(1),
                    Team::Dire => deaths_by_winning_team[1].max(1),
                    Team::Neutral => 1,
                };
                let mut assist_entries: Vec<(SlotId, Team, u32)> = kill_gold_by_hero
                    .iter()
                    .filter(|&(&eid, &(slot, team, total))| {
                        eid != *k
                            && total > 0
                            && team == kt
                            && (*assists == 0
                                || (slot.0 < 16 && (*assists & (1u16 << slot.0)) != 0))
                    })
                    .map(|(_, &info)| info)
                    .collect();
                assist_entries.sort_unstable_by_key(|&(slot, _, _)| slot.0);
                for (slot, team, total) in assist_entries {
                    if death_awards.len() >= MAX_DEATH_GOLD_AWARDS {
                        break;
                    }
                    let share = (total / team_deaths).min(i32::MAX as u32) as i32;
                    if share > 0 {
                        death_awards.push(GoldAward {
                            recipient: slot,
                            team,
                            kind: GoldAwardKind::AssistGold,
                            amount: share,
                        });
                    }
                }
            }
            if !death_awards.is_empty() && awards.is_none() {
                *awards = Some(Box::new(death_awards));
            }
        }
    }
}

/// Converts one decoded Source 2 combat log entry into zero or more `bota_proto::EventKind`s.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn project_combat_log_entry(
    entry: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    out: &mut Vec<EventKind>,
) {
    project_combat_log_entry_inner(entry, names, ctx, false, out);
}

fn is_hp_removal_damage(name: &str, entry: &CombatLogEntry<'_>) -> bool {
    match name {
        "necrolyte_heartstopper_aura" | "oracle_false_promise" | "terrorblade_sunder" => true,
        // Self-cost inflictors deal HP removal only to the caster (`target_is_self == true`),
        // whereas their enemy hits are normal Magical/Physical spell damage.
        "item_armlet"
        | "item_soul_ring"
        | "huskar_burning_spear"
        | "phoenix_icarus_dive"
        | "phoenix_sun_ray" => entry.target_is_self == Some(true),
        // Soul Rip allied siphon and Ghostship delayed rum hangover report `damage_type == 0`
        // (HP removal), whereas enemy hits report `damage_type == 2` (Magical).
        "undying_soul_rip" | "kunkka_ghostship" => entry.damage_type == Some(0),
        _ => false,
    }
}

fn project_combat_log_entry_inner(
    entry: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    critical: bool,
    out: &mut Vec<EventKind>,
) {
    if out.len() >= MAX_EVENTS_PER_BATCH {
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

    let attacker_team_hint = entry
        .attacker_team
        .and_then(|t| team_from_dota(t as i32))
        .unwrap_or(Team::Neutral);
    // Attribute illusion attackers AND owned summons/wards/bears to their owning hero so hero
    // damage, structure damage, healing, and kills match Dota 2 / Stratz accounting.
    let attacker_hero = attacker_name
        .and_then(|n| (ctx.hero_slot_by_key)(n))
        .or_else(|| damage_source_name.and_then(|n| (ctx.hero_slot_by_key)(n)))
        .or_else(|| attacker_name.and_then(|n| (ctx.summon_owner_by_name)(n, attacker_team_hint)));
    let target_hero = target_name
        .filter(|_| !entry.is_target_illusion.unwrap_or(false))
        .and_then(|n| (ctx.hero_slot_by_key)(n));
    let inflictor = inflictor_name.and_then(|name| {
        if let Some(item) = cat.item_by_key(name) {
            Some(Inflictor::Item(item))
        } else {
            cat.ability_by_key(name).map(Inflictor::Ability)
        }
    });

    match kind.raw() {
        combat_log::DAMAGE => {
            let amount = entry.value.unwrap_or(0).min(i32::MAX as u32) as i32;
            if amount <= 0 {
                return;
            }
            let target_team = entry
                .target_team
                .and_then(|t| team_from_dota(t as i32))
                .unwrap_or(Team::Neutral);
            let target_id = target_hero
                .map(|(_, eid, _)| eid)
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
            let dmg_kind = match entry.damage_type.unwrap_or(1) {
                2 => DamageKind::Magical,
                4 => DamageKind::Pure,
                _ => DamageKind::Physical,
            };
            let removal = inflictor_name.is_some_and(|name| is_hp_removal_damage(name, entry));
            out.push(EventKind::Damaged {
                source: attacker_hero.map(|(_, eid, _)| eid),
                target,
                amount,
                kind: dmg_kind,
                inflictor,
                removal,
                critical,
            });
        }
        combat_log::HEAL => {
            let amount = (entry.value.unwrap_or(0) as i32).clamp(0, MAX_RESTORATION_REPORT);
            if amount <= 0
                || (entry.heal_from_regen.unwrap_or(false)
                    && (inflictor.is_none() || entry.target_is_self == Some(true)))
            {
                return;
            }
            let Some((_, target, _)) = target_hero else {
                return;
            };
            out.push(EventKind::Healed {
                source: attacker_hero.map(|(_, eid, _)| eid),
                target,
                amount,
                mana: 0,
                inflictor,
            });
        }
        combat_log::MANA_RESTORED => {
            let mana = (entry.value.unwrap_or(0) as i32).clamp(0, MAX_RESTORATION_REPORT);
            if mana <= 0 {
                return;
            }
            let Some((_, target, _)) = target_hero else {
                return;
            };
            out.push(EventKind::Healed {
                source: attacker_hero.map(|(_, eid, _)| eid),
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
            if let Some((_, victim_eid, victim_team)) = target_hero {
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
                        && s.0 < 16
                    {
                        assists |= 1u16 << s.0;
                    }
                }
                let killer_eid = attacker_hero.map(|(_, eid, _)| eid);
                let credited_hero = if !denied {
                    killer_eid.map(Box::new)
                } else {
                    None
                };
                out.push(EventKind::Died {
                    unit: victim_eid,
                    killer: killer_eid,
                    denied,
                    gold: 0,
                    bounty: None,
                    assists,
                    awards: None,
                    credited_hero,
                });
                return;
            }

            // Structure death -> `EventKind::StructureDestroyed` (triggers `MetaRecord::Structure`).
            if entry.is_target_building.unwrap_or(false)
                && let Some(tname) = target_name
                && let Some((eid, ukind, pos)) = (ctx.structure_by_name_team)(tname, target_team)
            {
                let (lane, tier, ranged) = classify_structure(target_team, ukind, pos);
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
            if target_name == Some("npc_dota_roshan") {
                out.push(EventKind::BossFell {
                    objective: ObjectiveKind::Roshan,
                    team: attacker_team,
                });
            } else if target_name == Some("npc_dota_miniboss") {
                out.push(EventKind::BossFell {
                    objective: ObjectiveKind::Tormentor,
                    team: attacker_team,
                });
            }
        }
        combat_log::ABILITY => {
            if let Some((_, caster, _)) = attacker_hero
                && let Some(Inflictor::Ability(ability)) = inflictor
            {
                out.push(EventKind::AbilityCast { caster, ability });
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
                    caster: attacker_hero.map(|(_, eid, _)| eid),
                    item,
                    at,
                    target: target_hero.map(|(_, eid, _)| eid),
                });
            }
        }
        combat_log::PURCHASE => {
            if let Some((slot, _, _)) = target_hero.or(attacker_hero)
                && let Some(item_name) = names.get(entry.value)
                && let Some(item) = cat.item_by_key(item_name)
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
            if let Some((_, unit, _)) = attacker_hero.or(target_hero)
                && let Some(raw_rune) = entry.value.or(entry.rune_type)
                && let Some(rune_kind) = rune_from_dota(raw_rune as i32)
            {
                out.push(EventKind::RuneActivated {
                    unit,
                    kind: rune_kind,
                    bottled: false,
                    gold: None,
                });
            }
        }
        combat_log::ATTACK_EVADE => {
            if let Some((_, target, _)) = target_hero {
                out.push(EventKind::Missed {
                    source: attacker_hero.map(|(_, eid, _)| eid),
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
            if let Some((slot, _, team)) = attacker_hero.or(target_hero)
                && let Some(aegis) = cat.item_by_key("item_aegis")
            {
                out.push(EventKind::ItemTaken {
                    item: aegis,
                    by: slot,
                    team,
                });
            }
        }
        _ => {}
    }
}

/// Checks if a hero key matches any hero in `bota_core::HEROES`.
#[allow(dead_code)]
pub(crate) fn hero_key_of(id: HeroId) -> Option<&'static str> {
    bota_core::hero_def(id).map(|def| def.key)
}

#[cfg(test)]
mod tests {
    use dotadem::combat_log::CombatLogNames;
    use dotadem::{Limits, StringTables};

    use super::*;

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
            "npc_dota_hero_meepo" => Some((
                SlotId(0),
                EntityId {
                    idx: 10,
                    generation: 1,
                },
                Team::Radiant,
            )),
            "npc_dota_hero_puck" => Some((
                SlotId(5),
                EntityId {
                    idx: 20,
                    generation: 1,
                },
                Team::Dire,
            )),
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
            slot_from_player_id: &slot_lookup,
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
                unit: EntityId {
                    idx: 10,
                    generation: 1
                },
                killer: Some(EntityId {
                    idx: 20,
                    generation: 1
                }),
                denied: false,
                ..
            }
        ));
    }

    #[test]
    fn hero_death_bounty_aggregates_combat_log_gold_reason_12() {
        let tables = test_tables_with_names(&["npc_dota_hero_meepo", "npc_dota_hero_puck"]);
        let names = CombatLogNames::new(&tables);
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_meepo" => Some((
                SlotId(0),
                EntityId {
                    idx: 10,
                    generation: 1,
                },
                Team::Radiant,
            )),
            "npc_dota_hero_puck" => Some((
                SlotId(5),
                EntityId {
                    idx: 20,
                    generation: 1,
                },
                Team::Dire,
            )),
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
            slot_from_player_id: &slot_lookup,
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
        assert_eq!(out.len(), 1);
        assert!(
            matches!(
                out[0],
                EventKind::Died {
                    gold: 0,
                    bounty: Some(250),
                    ..
                }
            ),
            "expected EventKind::Died with gold: 0 and bounty: Some(250), got {:?}",
            out[0]
        );
    }

    #[test]
    fn illusion_attacker_damage_is_attributed_and_death_awards_are_populated() {
        let tables = test_tables_with_names(&[
            "npc_dota_hero_phantom_lancer",
            "npc_dota_hero_puck",
            "npc_dota_hero_lion",
        ]);
        let names = CombatLogNames::new(&tables);
        let pl_id = EntityId {
            idx: 10,
            generation: 1,
        };
        let puck_id = EntityId {
            idx: 20,
            generation: 1,
        };
        let lion_id = EntityId {
            idx: 11,
            generation: 1,
        };
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_phantom_lancer" => Some((SlotId(0), pl_id, Team::Radiant)),
            "npc_dota_hero_lion" => Some((SlotId(1), lion_id, Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId(5), puck_id, Team::Dire)),
            _ => None,
        };
        let summon_lookup = |_: &str, _: Team| None;
        let struct_lookup = |_: &str, _: Team| None;
        let slot_lookup = |pid: i32| match pid {
            0 => Some(SlotId(0)),
            1 => Some(SlotId(1)),
            5 => Some(SlotId(5)),
            _ => None,
        };
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
            summon_owner_by_name: &summon_lookup,
            structure_by_name_team: &struct_lookup,
            roshan_entity: None,
            tormentor_entity: None,
            slot_from_player_id: &slot_lookup,
        };

        // 1. Illusion of Phantom Lancer damages Puck -> source must be attributed to PL (not None).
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
                } if s == pl_id && t == puck_id
            ),
            "illusion damage must attribute source to owning hero, got {:?}",
            out[0]
        );
        assert!(
            matches!(
                &out[1],
                EventKind::Died {
                    bounty: Some(260),
                    awards: Some(aw),
                    ..
                } if aw.len() == 2
            ),
            "hero death must populate Died::awards with killer + assist gold, got {:?}",
            out[1]
        );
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
        let huskar_id = EntityId {
            idx: 10,
            generation: 1,
        };
        let puck_id = EntityId {
            idx: 20,
            generation: 1,
        };
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_huskar" => Some((SlotId(0), huskar_id, Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId(5), puck_id, Team::Dire)),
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
            slot_from_player_id: &slot_lookup,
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
        let jugg_id = EntityId {
            idx: 10,
            generation: 1,
        };
        let puck_id = EntityId {
            idx: 11,
            generation: 1,
        };
        let hero_lookup = |k: &str| match k {
            "npc_dota_hero_juggernaut" => Some((SlotId(0), jugg_id, Team::Radiant)),
            "npc_dota_hero_puck" => Some((SlotId(1), puck_id, Team::Radiant)),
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
            slot_from_player_id: &slot_lookup,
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
}
