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

/// Projects a single tick's combat log batch into `bota_proto::EventKind`s, pairing
/// `combat_log::DEATH` hero kills with same-batch `combat_log::GOLD` (`gold_reason == 12`)
/// kill bounties so `EventKind::Died::bounty` populates `MetaRecord::Kill::gold`.
pub(crate) fn project_combat_log_batch(
    entries: &[CombatLogEntry<'_>],
    names: &CombatLogNames<'_>,
    ctx: &EventContext<'_>,
    out: &mut Vec<EventKind>,
) {
    let mut kill_gold_by_hero: rustc_hash::FxHashMap<EntityId, u32> =
        rustc_hash::FxHashMap::default();
    for entry in entries {
        if entry.kind.map(|k| k.raw()) == Some(combat_log::GOLD)
            && entry.gold_reason == Some(12)
            && !entry.is_target_illusion.unwrap_or(false)
            && let Some(tname) = names.get(entry.target_name)
            && let Some((_, eid, _)) = (ctx.hero_slot_by_key)(tname)
        {
            *kill_gold_by_hero.entry(eid).or_insert(0) += entry.value.unwrap_or(0);
        }
    }

    let start_len = out.len();
    for entry in entries {
        project_combat_log_entry(entry, names, ctx, out);
    }

    if kill_gold_by_hero.is_empty() {
        return;
    }
    let mut kills_by_killer: rustc_hash::FxHashMap<EntityId, u32> =
        rustc_hash::FxHashMap::default();
    for ev in &out[start_len..] {
        if let EventKind::Died {
            killer: Some(k),
            denied: false,
            ..
        } = *ev
        {
            *kills_by_killer.entry(k).or_insert(0) += 1;
        }
    }
    for ev in &mut out[start_len..] {
        if let EventKind::Died {
            killer: Some(k),
            denied: false,
            bounty,
            ..
        } = ev
            && bounty.is_none()
            && let Some(&total) = kill_gold_by_hero.get(k)
            && total > 0
        {
            let count = kills_by_killer.get(k).copied().unwrap_or(1).max(1);
            let share = (total / count).min(i32::MAX as u32) as i32;
            if share > 0 {
                *bounty = Some(share);
            }
        }
    }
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
        let struct_lookup = |_: &str, _: Team| None;
        let slot_lookup = |_: i32| None;
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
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
        let struct_lookup = |_: &str, _: Team| None;
        let slot_lookup = |_: i32| None;
        let ctx = EventContext {
            hero_slot_by_key: &hero_lookup,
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
}
