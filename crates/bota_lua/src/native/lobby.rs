//! Drives draft callbacks from the server's public lobby and starts gameplay on its final picks.
use super::worker::{WorkerPermit, draft_frame, prepare_draft, setup, validate_config};
use super::{HeroSelection, NativeConfig, NativeError, NativeTeam};
use crate::{BotSeat, LuaTeam, ModuleBank};
use bota_client_core::{Lobby, Net, Seated, Transport};
use bota_proto::{ClientMsg, HeroId, MapId, MatchInfo, PickPhase, ServerMsg, SlotId};
use std::io;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(67);
pub(super) const MAX_FRAMES: u32 = crate::api::match_metadata::SELECTION_TICKS / 2;
const LOBBY_TIMEOUT: Duration = Duration::from_secs(120);

/// Continues a seated connection with the match-start message already read by the draft.
pub struct LobbyLink {
    link: Net,
    start: Option<ServerMsg>,
}

impl Transport for LobbyLink {
    fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
        match self.start.take() {
            Some(message) => Ok(Some(message)),
            None => self.link.recv(),
        }
    }

    fn send(&mut self, message: &ClientMsg) -> io::Result<()> {
        self.link.send(message)
    }
}

/// Selects on the live server, then constructs the gameplay VM using the confirmed seats.
pub fn prepare_team_lobby(
    mut config: NativeConfig,
    modules: ModuleBank,
    mut connections: Vec<(Net, Seated)>,
    map: Option<MapId>,
    rules: Option<bota_proto::RulePreset>,
) -> io::Result<(Vec<(LobbyLink, Seated)>, NativeTeam)> {
    validate_config(&config).map_err(io::Error::other)?;
    if connections.is_empty()
        || config.seats.len() != connections.len()
        || connections.iter().enumerate().any(|(index, (_, seated))| {
            seated.slot.0 >= 10
                || !config.seats.iter().any(|seat| seat.slot == seated.slot)
                || connections[..index]
                    .iter()
                    .any(|(_, other)| other.slot == seated.slot)
        })
    {
        return Err(io::Error::other("lobby connections do not match Lua seats"));
    }
    let sources = modules
        .freeze(config.limits)
        .map_err(setup)
        .map_err(io::Error::other)?;
    config.seats.sort_unstable_by_key(|seat| seat.slot.0);
    let carry_draft = sources.prepare && config.hero_selection == HeroSelection::Pack;
    let (info, drafts) = std::thread::scope(|scope| {
        let draft_sources = sources.clone();
        let config = &config;
        let connections = &mut connections;
        std::thread::Builder::new()
            .name("lua_draft".to_owned())
            .stack_size(16 << 20)
            .spawn_scoped(scope, move || {
                let _permit = WorkerPermit::acquire().map_err(io::Error::other)?;
                let lua = (config.hero_selection == HeroSelection::Pack)
                    .then(|| prepare_draft(config, draft_sources))
                    .transpose()
                    .map_err(io::Error::other)?;
                let mut draft = LiveDraft::new(lua);
                draft.recorded = carry_draft.then(Vec::new);
                let info = draft.run(connections, config, map, rules)?;
                Ok::<_, io::Error>((info, draft.recorded.unwrap_or_default()))
            })?
            .join()
            .map_err(|_| io::Error::other(NativeError::Panicked))?
    })?;
    config.seats = confirmed_seats(&mut connections, &info, config.team)?;
    config.seats.sort_unstable_by_key(|seat| seat.slot.0);
    config.hero_selection = HeroSelection::Fixed;
    let draft = (carry_draft && !drafts.is_empty())
        .then(|| super::worker::DraftReplay::new(info.map, info.rules.preset, drafts));
    let worker =
        NativeTeam::start_sources(config, sources, || {}, draft).map_err(io::Error::other)?;
    let mut start = Some(ServerMsg::MatchStart { info });
    let connections = connections
        .into_iter()
        .map(|(link, seated)| {
            (
                LobbyLink {
                    link,
                    start: start.take(),
                },
                seated,
            )
        })
        .collect();
    Ok((connections, worker))
}

fn confirmed_seats(
    connections: &mut [(Net, Seated)],
    info: &MatchInfo,
    team: bota_proto::Team,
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

struct LiveDraft {
    lobby: Lobby,
    lua: Option<LuaTeam>,
    pending: [Option<HeroId>; 10],
    retry: [bool; 10],
    ready: [bool; 10],
    began: Instant,
    next_frame: Instant,
    frames: u32,
    recorded: Option<Vec<ServerMsg>>,
}

impl LiveDraft {
    fn new(lua: Option<LuaTeam>) -> Self {
        let now = Instant::now();
        Self {
            lobby: Lobby::default(),
            lua,
            pending: [None; 10],
            retry: [false; 10],
            ready: [false; 10],
            began: now,
            next_frame: now,
            frames: 0,
            recorded: None,
        }
    }

    fn run(
        &mut self,
        connections: &mut [(Net, Seated)],
        config: &NativeConfig,
        map: Option<MapId>,
        rules: Option<bota_proto::RulePreset>,
    ) -> io::Result<MatchInfo> {
        let timeout = self.began + LOBBY_TIMEOUT;
        while Instant::now() < timeout {
            let wait = self
                .next_frame
                .saturating_duration_since(Instant::now())
                .min(FRAME);
            if let Some(message) = connections[0].0.recv_timeout(wait)? {
                match message {
                    ServerMsg::MatchStart { info } => return Ok(info),
                    ServerMsg::LobbyState { .. } => {
                        self.observe(&message, connections)?;
                        continue;
                    }
                    ServerMsg::Refused { reason } => {
                        return Err(io::Error::other(format!("lobby refused seat: {reason:?}")));
                    }
                    ServerMsg::MatchAborted { reason, .. } => {
                        return Err(io::Error::other(format!("lobby ended: {reason:?}")));
                    }
                    _ => {}
                }
            }
            if Instant::now() >= self.next_frame {
                self.next_frame = Instant::now() + FRAME;
                if !self.lobby.slots.is_empty() {
                    self.pick(connections, config, map, rules)?;
                }
            }
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "timed out waiting for match start",
        ))
    }

    fn observe(
        &mut self,
        message: &ServerMsg,
        connections: &mut [(Net, Seated)],
    ) -> io::Result<()> {
        self.lobby.observe(message);
        for (link, seated) in connections {
            if self.confirm_pick(seated.slot)? {
                link.send(&ClientMsg::SetReady(true))?;
                self.ready[usize::from(seated.slot.0)] = true;
            }
        }
        Ok(())
    }

    fn confirm_pick(&mut self, slot: SlotId) -> io::Result<bool> {
        let index = usize::from(slot.0);
        let row = self
            .lobby
            .slots
            .iter()
            .find(|row| row.slot == slot)
            .ok_or_else(|| io::Error::other("lobby omitted a controlled seat"))?;
        if row.hero.is_some() {
            self.pending[index] = None;
            return Ok(!row.ready && !self.ready[index]);
        }
        if self.pending[index].is_some_and(|hero| self.taken(slot, hero)) {
            self.pending[index] = None;
            self.retry[index] = true;
        }
        Ok(false)
    }

    fn taken(&self, slot: SlotId, hero: HeroId) -> bool {
        !self.lobby.same_heroes
            && self
                .lobby
                .slots
                .iter()
                .any(|row| row.slot != slot && row.hero == Some(hero))
    }

    fn available(&self, slot: SlotId, hero: HeroId) -> bool {
        self.lobby.heroes.contains(&hero)
            && !self.taken(slot, hero)
            && (self.lobby.same_heroes || !self.pending.contains(&Some(hero)))
    }

    fn pick(
        &mut self,
        connections: &mut [(Net, Seated)],
        config: &NativeConfig,
        map: Option<MapId>,
        rules: Option<bota_proto::RulePreset>,
    ) -> io::Result<()> {
        let phase = self.lobby.pick;
        if matches!(phase, PickPhase::Tactical { .. })
            || (phase == PickPhase::Waiting && self.lua.is_some() && self.lobby.slots.len() == 10)
            || connections.iter().all(|(_, seated)| {
                self.ready[usize::from(seated.slot.0)]
                    || self
                        .lobby
                        .slots
                        .iter()
                        .any(|row| row.slot == seated.slot && row.hero.is_some())
            })
        {
            return Ok(());
        }
        let (proposals, fallback) = self.proposals(map, rules)?;
        for (link, seated) in connections {
            let slot = seated.slot;
            let index = usize::from(slot.0);
            if self.pending[index].is_some()
                || self
                    .lobby
                    .slots
                    .iter()
                    .any(|row| row.slot == slot && row.hero.is_some())
            {
                continue;
            }
            let hero = self.candidate(slot, config, &proposals, fallback || self.retry[index]);
            if let Some(hero) = hero {
                link.send(&ClientMsg::PickHero { hero })?;
                self.pending[index] = Some(hero);
            }
        }
        Ok(())
    }
    fn proposals(
        &mut self,
        map: Option<MapId>,
        rules: Option<bota_proto::RulePreset>,
    ) -> io::Result<(Vec<BotSeat>, bool)> {
        let mut proposals = Vec::new();
        let mut fallback = self.lua.is_none()
            || self.frames >= MAX_FRAMES
            || matches!(self.lobby.pick, PickPhase::Late { .. });
        if let Some(lua) = &mut self.lua
            && self.frames < MAX_FRAMES
        {
            let (map, rules) = match (map, rules) {
                (Some(map), Some(rules)) => (map, rules),
                (Some(map), None) => (map, bota_proto::RulePreset::Default),
                (None, Some(rules)) => (bota_core::DOTA_ID, rules),
                (None, None) => (
                    bota_core::DOTA_ID,
                    if self.lobby.slots.len() > 2 {
                        bota_proto::RulePreset::Default
                    } else {
                        bota_proto::RulePreset::SoloMid
                    },
                ),
            };
            lua.refresh_selection_lobby(map, rules, &self.lobby)
                .map_err(setup)
                .map_err(io::Error::other)?;
            fallback |= draft_frame(lua, self.frames * 2).map_err(io::Error::other)?;
            if let Some(recorded) = &mut self.recorded {
                recorded.push(ServerMsg::LobbyState {
                    slots: self.lobby.slots.clone(),
                    heroes: self.lobby.heroes.clone(),
                    same_heroes: self.lobby.same_heroes,
                    pick: self.lobby.pick,
                    catalogue: self
                        .lobby
                        .catalogue
                        .unwrap_or(bota_core::Catalogue::FULL)
                        .prefix(),
                });
            }
            self.frames += 1;
            proposals = lua.selection_proposals();
        }
        Ok((proposals, fallback))
    }

    fn candidate(
        &self,
        slot: SlotId,
        config: &NativeConfig,
        proposals: &[BotSeat],
        fallback: bool,
    ) -> Option<HeroId> {
        let preferred = config
            .seats
            .iter()
            .find(|seat| seat.slot == slot)
            .expect("validated slot")
            .hero;
        proposals
            .iter()
            .find(|seat| seat.slot == slot && self.available(slot, seat.hero))
            .map(|seat| seat.hero)
            .or_else(|| {
                fallback
                    .then(|| {
                        std::iter::once(preferred)
                            .chain(self.lobby.heroes.iter().copied())
                            .find(|&hero| self.available(slot, hero))
                    })
                    .flatten()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::{LobbySlot, Team};

    #[test]
    fn a_pick_won_by_the_other_team_reopens_the_seat_without_readying_it() {
        let mut draft = LiveDraft::new(None);
        for (index, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            draft.lobby.slots.push(LobbySlot {
                slot: SlotId(index as u8),
                team,
                name: String::new(),
                role: None,
                hero: None,
                ready: false,
            });
        }
        let ours = SlotId(0);
        draft.lobby.heroes = vec![HeroId::PUDGE, HeroId::SHADOW_FIEND];
        let config = NativeConfig::new(
            Team::Radiant,
            vec![BotSeat {
                slot: ours,
                hero: HeroId::PUDGE,
            }],
            crate::test_support::DEFAULT_KEYS,
        );
        draft.pending[0] = Some(HeroId::PUDGE);
        assert!(!draft.confirm_pick(ours).unwrap());
        assert_eq!(draft.pending[0], Some(HeroId::PUDGE));

        draft.lobby.slots[1].hero = Some(HeroId::PUDGE);
        assert!(!draft.confirm_pick(ours).unwrap());
        assert_eq!(draft.pending[0], None);
        assert!(draft.retry[0]);
        assert_eq!(
            draft.candidate(ours, &config, &[], draft.retry[0]),
            Some(HeroId::SHADOW_FIEND)
        );

        draft.pending[0] = Some(HeroId::SHADOW_FIEND);
        draft.lobby.slots[0].hero = Some(HeroId::SHADOW_FIEND);
        assert!(draft.confirm_pick(ours).unwrap());
        assert_eq!(draft.pending[0], None);
    }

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
                slot: SlotId(0),
                hero: HeroId::SHADOW_FIEND,
            }],
            crate::test_support::DEFAULT_KEYS,
        );
        let sources = modules
            .freeze(config.limits)
            .expect("freeze selection module");
        let lua = prepare_draft(&config, sources).expect("prepare draft");
        let mut draft = LiveDraft::new(Some(lua));
        for (index, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            draft.lobby.slots.push(LobbySlot {
                slot: SlotId(index as u8),
                team,
                name: String::new(),
                role: None,
                hero: None,
                ready: false,
            });
        }
        draft.lobby.heroes = vec![HeroId::PUDGE, HeroId::SHADOW_FIEND];

        // Explicit --map dota without --rules in a 2-slot lobby must NOT guess SoloMid.
        let (proposals, _) = draft
            .proposals(Some(bota_core::DOTA_ID), None)
            .expect("explicit map proposals");
        assert_eq!(
            proposals,
            vec![BotSeat {
                slot: SlotId(0),
                hero: HeroId::PUDGE,
            }],
            "explicit --map dota without --rules must select Default (mode 1), not SoloMid (mode 21)"
        );

        // Neither --map nor --rules still guesses SoloMid for a 2-slot lobby.
        let (guessed, _) = draft.proposals(None, None).expect("guessed proposals");
        assert_eq!(
            guessed,
            vec![BotSeat {
                slot: SlotId(0),
                hero: HeroId::SHADOW_FIEND,
            }],
            "omitting both --map and --rules in a 2-slot lobby guesses SoloMid (mode 21)"
        );
    }
}
