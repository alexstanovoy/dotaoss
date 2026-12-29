//! The demo's authored team presentation, before the playable tick range begins.

use std::collections::BTreeMap;

use dotadem::{Entities, Entity, StringTables, Value};
use dotaoss_replay::meta::{DotaShowcase, DotaShowcasePlayer, DotaShowcaseScene};
use dotaoss_replay::writer::ReplayWriter;

use super::{Converter, DOTA_STATE_TEAM_SHOWCASE, SeatInfo};
use crate::fields::secs_to_ticks;

pub(super) struct Capture {
    showcase: DotaShowcase,
    wearables: Vec<Wearable>,
}

impl Capture {
    pub(super) fn record(self, writer: &mut ReplayWriter) {
        if self.showcase.end_demo_tick <= self.showcase.start_demo_tick {
            return;
        }
        writer.record_dota_showcase(self.showcase);
        for wearable in self.wearables {
            writer.record_dota_showcase_wearable(
                wearable.slot,
                wearable.equip_slot,
                wearable.item_def,
                wearable.style,
            );
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Wearable {
    slot: u8,
    equip_slot: u32,
    item_def: u32,
    style: Option<u32>,
}

impl Converter {
    pub(super) fn observe_showcase(
        &mut self,
        demo_tick: u32,
        game_state: i32,
        entities: &Entities,
        rules: &Entity,
        tables: &StringTables,
    ) {
        if self.match_started {
            return;
        }
        if let Some(capture) = self.showcase.as_mut() {
            let showcase = &mut capture.showcase;
            if showcase.end_demo_tick != showcase.start_demo_tick {
                return;
            }
            if game_state != DOTA_STATE_TEAM_SHOWCASE {
                showcase.end_demo_tick = demo_tick;
                return;
            }
            for (slot, team) in [2u8, 3u8].into_iter().enumerate() {
                if showcase.scenes[slot].is_none() {
                    showcase.scenes[slot] = scene(entities, rules, team);
                }
            }
            let need_players = showcase.players.is_empty();
            let need_wearables = capture.wearables.is_empty();
            if need_players || need_wearables {
                let resource = self
                    .player_resource
                    .handle
                    .and_then(|handle| entities.by_handle(handle));
                if let Some((resource, roster)) = resource.zip(self.read_roster(entities))
                    && let Some(capture) = self.showcase.as_mut()
                {
                    if need_players {
                        capture.showcase.players = roster
                            .iter()
                            .map(|seat| showcase_player(entities, resource, seat))
                            .collect();
                    }
                    if need_wearables {
                        capture.wearables = roster
                            .iter()
                            .flat_map(|seat| equipped(entities, resource, tables, seat))
                            .collect();
                    }
                }
            }
            return;
        }
        if game_state != DOTA_STATE_TEAM_SHOWCASE {
            return;
        }

        let scenes = [2, 3].map(|team| scene(entities, rules, team));
        let mut players = Vec::new();
        let mut wearables = Vec::new();
        let resource = self
            .player_resource
            .handle
            .and_then(|handle| entities.by_handle(handle));
        if let Some((resource, roster)) = resource.zip(self.read_roster(entities)) {
            for seat in roster {
                players.push(showcase_player(entities, resource, &seat));
                wearables.extend(equipped(entities, resource, tables, &seat));
            }
        }
        self.showcase = Some(Capture {
            showcase: DotaShowcase {
                start_demo_tick: demo_tick,
                end_demo_tick: demo_tick,
                scenes,
                players,
            },
            wearables,
        });
    }
}

fn showcase_player(entities: &Entities, resource: &Entity, seat: &SeatInfo) -> DotaShowcasePlayer {
    let player = seat.player_id;
    let team_data = format!("m_vecPlayerTeamData.{player:04}");
    let profile = format!("m_vecPlayerData.{player:04}");
    let read = |name: String| field(entities, resource, &name);
    let hero_badge_xp =
        read(format!("{team_data}.m_unSelectedHeroBadgeXP")).and_then(Value::as_u32);
    let accolades = std::array::from_fn(|index| {
        let kind = read(format!("{profile}.m_eAccoladeType.{index:04}"))?.as_i32()?;
        let data = read(format!("{profile}.m_unAccoladeData.{index:04}"))?.as_u64()?;
        (kind > 0).then_some((kind, data))
    });
    DotaShowcasePlayer {
        slot: seat.slot.index(),
        hero: seat.hero.0,
        hero_badge_xp,
        accolades,
    }
}

fn equipped(
    entities: &Entities,
    resource: &Entity,
    tables: &StringTables,
    seat: &SeatInfo,
) -> Vec<Wearable> {
    let player = seat.player_id;
    // EconItems keys owners by the low account word of the Steam ID.
    let owner = field(
        entities,
        resource,
        &format!("m_vecPlayerData.{player:04}.m_iPlayerSteamID"),
    )
    .and_then(Value::as_u64)
    .map(|id| id as u32)
    .filter(|&account| account != 0);
    let hero = field(
        entities,
        resource,
        &format!("m_vecPlayerTeamData.{player:04}.m_nSelectedHeroID"),
    )
    .and_then(Value::as_u32)
    .filter(|&hero| hero != 0);
    let Some((owner, hero)) = owner.zip(hero) else {
        return Vec::new();
    };
    let mut items = BTreeMap::new();
    for (_, item) in tables.econ_items() {
        let Ok(item) = item else { continue };
        let Some(item_def) = item.def_index.filter(|&definition| definition != 0) else {
            continue;
        };
        if item.account_id != Some(owner) {
            continue;
        }
        for state in item.equipped_state().filter_map(Result::ok) {
            let Some(equip_slot) = state.new_slot.filter(|_| state.new_class == Some(hero)) else {
                continue;
            };
            let wearable = Some(Wearable {
                slot: seat.slot.index(),
                equip_slot,
                item_def,
                style: item.style,
            });
            items
                .entry(equip_slot)
                .and_modify(|known| {
                    if *known != wearable {
                        *known = None;
                    }
                })
                .or_insert(wearable);
        }
    }
    items.into_values().flatten().collect()
}

fn scene(entities: &Entities, rules: &Entity, team: u8) -> Option<DotaShowcaseScene> {
    let item_def = field(
        entities,
        rules,
        &format!("m_pGameRules.m_nTeamVersusScreen.{team:04}"),
    )?
    .as_u32()?;
    let seconds = field(
        entities,
        rules,
        &format!("m_pGameRules.m_flShowcaseTime.{team:04}"),
    )?
    .as_f32()?;
    let duration_ticks = secs_to_ticks(seconds);
    (item_def != 0 && duration_ticks > 0).then_some(DotaShowcaseScene {
        item_def,
        duration_ticks,
    })
}

fn field<'a>(entities: &Entities, entity: &'a Entity, name: &str) -> Option<&'a Value> {
    entity.get(&entities.path_in(entity, name).ok()?)
}
