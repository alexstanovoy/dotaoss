//! The demo's authored team presentation, before the playable tick range begins.

use bota_replay::meta::{DotaShowcase, DotaShowcasePlayer, DotaShowcaseScene};
use dotadem::{Entities, Entity, Value};

use super::{Converter, DOTA_STATE_TEAM_SHOWCASE};
use crate::fields::secs_to_ticks;

impl Converter {
    pub(super) fn observe_showcase(
        &mut self,
        demo_tick: u32,
        game_state: i32,
        entities: &Entities,
        rules: &Entity,
    ) {
        if self.match_started {
            return;
        }
        if let Some(showcase) = self.showcase.as_mut() {
            if game_state != DOTA_STATE_TEAM_SHOWCASE
                && showcase.end_demo_tick == showcase.start_demo_tick
            {
                showcase.end_demo_tick = demo_tick;
            }
            return;
        }
        if game_state != DOTA_STATE_TEAM_SHOWCASE {
            return;
        }

        let scenes = [2, 3].map(|team| scene(entities, rules, team));
        let players = self.showcase_players(entities);
        self.showcase = Some(DotaShowcase {
            start_demo_tick: demo_tick,
            end_demo_tick: demo_tick,
            scenes,
            players,
        });
    }

    fn showcase_players(&self, entities: &Entities) -> Vec<DotaShowcasePlayer> {
        let resource = self
            .player_resource
            .handle
            .and_then(|handle| entities.by_handle(handle));
        let Some((resource, roster)) = resource.zip(self.read_roster(entities)) else {
            return Vec::new();
        };
        roster
            .into_iter()
            .filter_map(|seat| {
                let player = seat.player_id;
                let team_data = format!("m_vecPlayerTeamData.{player:04}");
                let profile = format!("m_vecPlayerData.{player:04}");
                let field = |name: String| field(entities, resource, &name);
                let hero_badge_xp =
                    field(format!("{team_data}.m_unSelectedHeroBadgeXP")).and_then(Value::as_u32);
                let accolades = std::array::from_fn(|index| {
                    let kind = field(format!("{profile}.m_eAccoladeType.{index:04}"))?.as_i32()?;
                    let data = field(format!("{profile}.m_unAccoladeData.{index:04}"))?.as_u64()?;
                    (kind > 0).then_some((kind, data))
                });
                (hero_badge_xp.is_some() || accolades.iter().any(Option::is_some)).then_some(
                    DotaShowcasePlayer {
                        slot: seat.slot.0,
                        hero: seat.hero.0,
                        hero_badge_xp,
                        accolades,
                    },
                )
            })
            .collect()
    }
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
