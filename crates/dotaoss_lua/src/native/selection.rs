//! Connect Workshop hero selection and the gameplay VM to the SDK runner.
use super::worker::{WorkerPermit, prepare_draft, setup, validate_config};
use super::{HeroSelection, NativeConfig, NativeError, NativeTeam};
use crate::{BotSeat, LuaTeam, ModuleBank};
use dotaoss_bot_sdk::play::lobby::{DraftConfig, LiveDraft, Proposals, Selection};
use dotaoss_client_sdk::{Lobby, LobbyTiming, Net, Seated, monotonic_clock};
use dotaoss_proto::{MapId, MatchInfo};
use std::io;

pub type LobbyLink = dotaoss_client_sdk::LobbyLink<Net>;

impl Selection for LuaTeam {
    fn has_script(&self) -> bool {
        self.has_hero_selection_script()
    }

    fn propose(
        &mut self,
        map: MapId,
        rules: dotaoss_proto::RulePreset,
        lobby: &Lobby,
        tick: u32,
        prior_failures: &mut u32,
    ) -> io::Result<Proposals> {
        let outcome = self
            .draft(map, rules, lobby, tick, prior_failures)
            .map_err(io::Error::other)?;
        Ok(Proposals {
            seats: self.selection_proposals(),
            actions: self.take_cm_actions(),
            complete: outcome.complete,
            fallback: outcome.fallback,
            initialized: !outcome.init_failed,
        })
    }
}

/// Selects on the live server, then constructs the gameplay VM using the confirmed seats.
pub fn prepare_team_lobby(
    mut config: NativeConfig,
    modules: ModuleBank,
    mut connections: Vec<(Net, Seated)>,
    map: Option<MapId>,
    rules: Option<dotaoss_proto::RulePreset>,
) -> io::Result<(Vec<(LobbyLink, Seated)>, NativeTeam)> {
    validate_config(&config).map_err(io::Error::other)?;
    super::validate_seat_slots(
        &connections,
        &config.seats,
        "lobby connections do not match Lua seats",
        "lobby connections do not match Lua seats",
    )?;
    let sources = modules
        .freeze(config.limits)
        .map_err(setup)
        .map_err(io::Error::other)?;
    config.seats.sort_unstable_by_key(|seat| seat.slot.index());
    let carry_draft = sources.prepare && config.hero_selection == HeroSelection::Pack;
    let (info, drafts) = std::thread::scope(|scope| {
        let draft_sources = sources.clone();
        let config = &config;
        let connections = &mut connections;
        let stack_size = crate::required_stack_size(&config.limits);
        std::thread::Builder::new()
            .name("lua_draft".to_owned())
            .stack_size(stack_size)
            .spawn_scoped(scope, move || {
                let _permit =
                    WorkerPermit::acquire(config.max_workers).map_err(io::Error::other)?;
                let mut lua = (config.hero_selection == HeroSelection::Pack)
                    .then(|| prepare_draft(config, draft_sources))
                    .transpose()
                    .map_err(io::Error::other)?;
                if let Some(lua) = lua.as_mut() {
                    lua.set_stack_bytes(stack_size);
                }
                let mut draft = LiveDraft::new(lua.as_mut().map(|lua| lua as &mut dyn Selection));
                draft.recorded = carry_draft.then(Vec::new);
                let timing = LobbyTiming::for_seat(&connections[0].1);
                let info = draft.run(
                    connections,
                    &DraftConfig {
                        team: config.team,
                        seats: &config.seats,
                    },
                    map,
                    rules,
                    timing,
                    monotonic_clock(),
                )?;
                Ok::<_, io::Error>((info, draft.recorded.unwrap_or_default()))
            })?
            .join()
            .map_err(|_| io::Error::other(NativeError::Panicked))?
    })?;
    config.seats = confirmed_seats(&mut connections, &info, config.team)?;
    config.seats.sort_unstable_by_key(|seat| seat.slot.index());
    config.hero_selection = HeroSelection::Fixed;
    let draft = (carry_draft && !drafts.is_empty())
        .then(|| super::worker::DraftReplay::new(info.map, info.rules.preset, drafts));
    let worker =
        NativeTeam::start_sources(config, sources, || {}, draft).map_err(io::Error::other)?;
    let connections = LobbyLink::resume(connections, info);
    Ok((connections, worker))
}

fn confirmed_seats(
    connections: &mut [(Net, Seated)],
    info: &MatchInfo,
    team: dotaoss_proto::Team,
) -> io::Result<Vec<BotSeat>> {
    connections
        .iter_mut()
        .map(|(_, seated)| {
            let pick = info
                .picks
                .iter()
                .find(|pick| pick.team == team && pick.slot == seated.slot)
                .ok_or_else(|| io::Error::other("match start omitted a controlled lobby seat"))?;
            seated.hero = Some(pick.hero);
            Ok(BotSeat {
                slot: pick.slot,
                hero: pick.hero,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::{HeroId, LobbySlot, SlotId, Team};

    #[test]
    fn explicit_map_without_rules_in_1v1_lobby_keeps_default_rules() {
        let mut modules = ModuleBank::new(crate::SCRIPT_LIMITS);
        modules.prepare_workshop();
        modules
            .insert(
                "hero_selection",
                br#"function Think()
                    if GetGameMode() == 1 then
                        SelectHero(0, "npc_dota_hero_pudge")
                    else
                        SelectHero(0, "npc_dota_hero_nevermore")
                    end
                end"#,
            )
            .expect("selection module");
        let config = NativeConfig::new(
            Team::Radiant,
            vec![BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            crate::test_support::DEFAULT_KEYS,
        );
        let sources = modules
            .freeze(config.limits)
            .expect("freeze selection module");
        let mut lua = prepare_draft(&config, sources).expect("prepare draft");
        let mut draft = LiveDraft::new(Some(&mut lua));
        let mut lobby = Lobby::default();
        for (index, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            lobby.slots.push(LobbySlot {
                slot: SlotId::new(index as u8).expect("slot"),
                team,
                name: String::new(),
                role: None,
                hero: None,
                ready: false,
            });
        }
        lobby.heroes = vec![HeroId::PUDGE, HeroId::SHADOW_FIEND];

        // Explicit --map dota without --rules in a 2-slot lobby must NOT guess SoloMid.
        let (proposals, _) = draft
            .proposals(&lobby, Some(dotaoss_core::DOTA_ID), None)
            .expect("explicit map proposals");
        assert_eq!(
            proposals,
            vec![BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::PUDGE,
            }],
            "explicit --map dota without --rules must select Default (mode 1), not SoloMid (mode 21)"
        );

        // Neither --map nor --rules still guesses SoloMid for a 2-slot lobby.
        let (guessed, _) = draft
            .proposals(&lobby, None, None)
            .expect("guessed proposals");
        assert_eq!(
            guessed,
            vec![BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            "omitting both --map and --rules in a 2-slot lobby guesses SoloMid (mode 21)"
        );
    }
}
