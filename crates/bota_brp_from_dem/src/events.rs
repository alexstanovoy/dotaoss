//! Combat log and state-transition event projection into `bota_proto::EventKind`.

use bota_proto::limits::MAX_EVENTS_PER_BATCH;
use bota_proto::{
    DamageKind, EntityId, EventKind, HeroId, Inflictor, ObjectiveKind, SlotId, Team, UnitKind, Vec2,
};
use dotadem::combat_log::{CombatLogEntry, CombatLogNames};
use dotadem::kinds::combat_log;

use crate::catalogue::catalogue;
use crate::fields::{source2_to_vec2, team_from_dota};
use crate::kit::rune_from_dota;
use crate::map_data::classify_structure;

/// Matches `bota_client_core::limits::MAX_RESTORATION_REPORT`.
const MAX_RESTORATION_REPORT: i32 = 100_000;

pub(crate) type HeroLookupFn<'a> = &'a dyn Fn(&str) -> Option<(SlotId, EntityId, Team)>;
pub(crate) type StructureLookupFn<'a> =
    &'a dyn Fn(&str, Team) -> Option<(EntityId, UnitKind, Vec2)>;
pub(crate) type SlotLookupFn<'a> = &'a dyn Fn(i32) -> Option<SlotId>;

/// Context for resolving combat-log unit names (`npc_dota_*`) to live or recently alive entities
/// and seats.
pub(crate) struct EventContext<'a> {
    pub hero_slot_by_key: HeroLookupFn<'a>,
    pub structure_by_name_team: StructureLookupFn<'a>,
    pub roshan_entity: Option<EntityId>,
    pub tormentor_entity: Option<EntityId>,
    pub slot_from_player_id: SlotLookupFn<'a>,
}

/// Converts one decoded Source 2 combat log entry into zero or more `bota_proto::EventKind`s.
pub(crate) fn project_combat_log_entry(
    entry: &CombatLogEntry<'_>,
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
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
    let target_name = resolve(entry.target_name);
    let inflictor_name = resolve(entry.inflictor_name);

    let attacker_hero = attacker_name
        .filter(|_| !entry.is_attacker_illusion.unwrap_or(false))
        .and_then(|n| (ctx.hero_slot_by_key)(n));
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
            out.push(EventKind::Damaged {
                source: attacker_hero.map(|(_, eid, _)| eid),
                target,
                amount,
                kind: dmg_kind,
                inflictor,
                removal: false,
                critical: false,
            });
        }
        combat_log::HEAL => {
            let amount = (entry.value.unwrap_or(0) as i32).clamp(0, MAX_RESTORATION_REPORT);
            if amount <= 0 || entry.heal_from_regen.unwrap_or(false) {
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
