//! Lobby driver for the current synchronous transport. The lobby remains authoritative.
use crate::draft::{BotSeat, CmAction, MAX_FRAMES, cm_captain_for, cm_hero_available, cm_team_picks, fallback};
use bota_client_core::{Lobby, Net, Seated, Transport};
use bota_proto::{
    CaptainsModePhase, CaptainsModeState, ClientMsg, HeroId, MapId, MatchInfo, PickPhase,
    ServerMsg, SlotId, Team,
};
use std::io;
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_millis(67);
const MAX_CM_FRAMES: u32 = 20_000;
const LOBBY_TIMEOUT: Duration = Duration::from_secs(
    bota_core::rules::PICK_SECS
        + bota_core::rules::PICK_PENALTY_SECS
        + bota_core::rules::TACTICAL_SECS
        + 15,
);
const CM_LOBBY_TIMEOUT: Duration = Duration::from_secs(1200);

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

impl LobbyLink {
    pub fn resume(connections: Vec<(Net, Seated)>, info: MatchInfo) -> Vec<(LobbyLink, Seated)> {
    let mut start = Some(ServerMsg::MatchStart { info });
    connections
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
        .collect()
    }
}

pub struct DraftConfig<'a> {
    pub team: Team,
    pub seats: &'a [BotSeat],
}

pub trait Selection {
    fn has_script(&self) -> bool;
    fn propose(&mut self, map: MapId, rules: bota_proto::RulePreset, lobby: &Lobby, tick: u32, prior_failures: &mut u32) -> io::Result<Proposals>;
}

pub struct Proposals {
    pub seats: Vec<BotSeat>,
    pub actions: Vec<CmAction>,
    pub complete: bool,
    pub fallback: bool,
    pub initialized: bool,
}

pub struct LiveDraft<'a> {
    pub lobby: Lobby,
    policy: Option<&'a mut dyn Selection>,
    pending: [Option<HeroId>; 10],
    retry: [bool; 10],
    ready: [bool; 10],
    began: Instant,
    next_frame: Instant,
    frames: u32,
    draft_failures: u32,
    draft_abandoned: bool,
    pub recorded: Option<Vec<ServerMsg>>,
    cm_captain_sent: bool,
    cm_last_phase_sent: Option<CaptainsModePhase>,
}

impl<'a> LiveDraft<'a> {
    pub fn new(policy: Option<&'a mut dyn Selection>) -> Self {
        let now = Instant::now();
        Self {
            lobby: Lobby::default(),
            policy,
            pending: [None; 10],
            retry: [false; 10],
            ready: [false; 10],
            began: now,
            next_frame: now,
            frames: 0,
            draft_failures: 0,
            draft_abandoned: false,
            recorded: None,
            cm_captain_sent: false,
            cm_last_phase_sent: None,
        }
    }

    pub fn run(
        &mut self,
        connections: &mut [(Net, Seated)],
        config: &DraftConfig<'_>,
        map: Option<MapId>,
        rules: Option<bota_proto::RulePreset>,
    ) -> io::Result<MatchInfo> {
        if connections.is_empty() || connections.len() != config.seats.len()
            || connections.iter().enumerate().any(|(index, (_, seat))| {
                usize::from(seat.slot.0) >= bota_proto::limits::MAX_SEATS
                    || !config.seats.iter().any(|owned| owned.slot == seat.slot)
                    || connections[..index].iter().any(|(_, other)| other.slot == seat.slot)
            }) {
            return Err(io::Error::other("lobby connections do not match controlled seats"));
        }
        loop {
            let timeout = self.began
                + if matches!(self.lobby.pick, PickPhase::CaptainsMode(_)) {
                    CM_LOBBY_TIMEOUT
                } else {
                    LOBBY_TIMEOUT
                };
            if Instant::now() >= timeout {
                break;
            }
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
        let in_cm = matches!(self.lobby.pick, PickPhase::CaptainsMode(_));
        for (link, seated) in connections {
            if self.confirm_pick(seated.slot)? && !in_cm {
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
        config: &DraftConfig<'_>,
        map: Option<MapId>,
        rules: Option<bota_proto::RulePreset>,
    ) -> io::Result<()> {
        if matches!(self.lobby.pick, PickPhase::CaptainsMode(_)) {
            return self.pick_captains_mode(connections, config, map, rules);
        }
        if matches!(self.lobby.pick, PickPhase::Tactical { .. })
            || (self.lobby.pick == PickPhase::Waiting
                && self.policy.is_some()
                && self.lobby.slots.len() == 10)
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

    fn pick_captains_mode(
        &mut self,
        connections: &mut [(Net, Seated)],
        config: &DraftConfig<'_>,
        map: Option<MapId>,
        rules: Option<bota_proto::RulePreset>,
    ) -> io::Result<()> {
        let Some(cm) = self.lobby.cm_state().cloned() else {
            return Ok(());
        };
        let scripted = self
            .policy
            .as_ref()
            .is_some_and(|policy| policy.has_script())
            && !self.draft_abandoned
            && self.frames < MAX_CM_FRAMES;
        if scripted {
            let effective_map = map.unwrap_or(bota_core::DOTA_ID);
            let effective_rules = rules.unwrap_or(bota_proto::RulePreset::CaptainsMode);
            let outcome = self.propose(effective_map, effective_rules)?;
            let actions = outcome.actions;
            let proposals = outcome.seats;
            self.apply_cm_actions(connections, config.team, &cm, &actions)?;
            if cm.phase == CaptainsModePhase::HeroAssign {
                self.apply_cm_hero_assign(connections, config.team, &cm, &proposals, false)?;
            }
            return Ok(());
        }
        self.fallback_captains_mode(connections, config, &cm)
    }

    fn apply_cm_actions(
        &mut self,
        connections: &mut [(Net, Seated)],
        team: Team,
        cm: &CaptainsModeState,
        actions: &[CmAction],
    ) -> io::Result<()> {
        for &action in actions {
            match action {
                CmAction::SetCaptain { slot }
                    if cm.phase == CaptainsModePhase::CaptainPick
                        && cm_captain_for(cm, team).is_none()
                        && !self.cm_captain_sent =>
                {
                    let index = connections
                        .iter()
                        .position(|(_, seated)| seated.slot == slot)
                        .unwrap_or(0);
                    if let Some((link, _)) = connections.get_mut(index) {
                        link.send(&ClientMsg::SetCaptain { slot })?;
                        self.cm_captain_sent = true;
                    }
                }
                CmAction::Ban { hero } => {
                    if let CaptainsModePhase::Ban { team: active, .. } = cm.phase
                        && active == team
                        && self.cm_last_phase_sent != Some(cm.phase)
                        && let Some(captain) = cm_captain_for(cm, team)
                        && let Some((link, _)) = connections
                            .iter_mut()
                            .find(|(_, seated)| seated.slot == captain)
                    {
                        link.send(&ClientMsg::CmBan { hero })?;
                        self.cm_last_phase_sent = Some(cm.phase);
                    }
                }
                CmAction::Pick { hero } => {
                    if let CaptainsModePhase::Pick { team: active, .. } = cm.phase
                        && active == team
                        && self.cm_last_phase_sent != Some(cm.phase)
                        && let Some(captain) = cm_captain_for(cm, team)
                        && let Some((link, _)) = connections
                            .iter_mut()
                            .find(|(_, seated)| seated.slot == captain)
                    {
                        link.send(&ClientMsg::CmPick { hero })?;
                        self.cm_last_phase_sent = Some(cm.phase);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn apply_cm_hero_assign(
        &mut self,
        connections: &mut [(Net, Seated)],
        team: Team,
        cm: &CaptainsModeState,
        proposals: &[BotSeat],
        fallback: bool,
    ) -> io::Result<()> {
        let pool = cm_team_picks(cm, team);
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
            let proposed = proposals
                .iter()
                .find(|seat| {
                    seat.slot == slot
                        && pool.contains(&seat.hero)
                        && !self.taken(slot, seat.hero)
                        && !self.pending.contains(&Some(seat.hero))
                })
                .map(|seat| seat.hero);
            let hero = proposed.or_else(|| {
                fallback
                    .then(|| {
                        pool.iter()
                            .copied()
                            .find(|&h| !self.taken(slot, h) && !self.pending.contains(&Some(h)))
                    })
                    .flatten()
            });
            if let Some(hero) = hero {
                link.send(&ClientMsg::PickHero { hero })?;
                self.pending[index] = Some(hero);
            }
        }
        Ok(())
    }

    fn fallback_captains_mode(
        &mut self,
        connections: &mut [(Net, Seated)],
        config: &DraftConfig<'_>,
        cm: &CaptainsModeState,
    ) -> io::Result<()> {
        let team = config.team;
        match cm.phase {
            CaptainsModePhase::Intro => {}
            CaptainsModePhase::CaptainPick => {
                if cm_captain_for(cm, team).is_none() && !self.cm_captain_sent {
                    let all_team_bots = self
                        .lobby
                        .slots
                        .iter()
                        .filter(|row| row.team == team)
                        .all(|row| connections.iter().any(|(_, s)| s.slot == row.slot));
                    if (all_team_bots || cm.phase_left_ms <= 2_000)
                        && let Some((link, seated)) = connections.first_mut()
                    {
                        link.send(&ClientMsg::SetCaptain { slot: seated.slot })?;
                        self.cm_captain_sent = true;
                    }
                }
            }
            CaptainsModePhase::Ban { team: active, .. }
                if active == team && self.cm_last_phase_sent != Some(cm.phase) =>
            {
                if let Some(captain) = cm_captain_for(cm, team)
                    && let Some((link, _)) = connections
                        .iter_mut()
                        .find(|(_, seated)| seated.slot == captain)
                    && let Some(hero) = self
                        .lobby
                        .heroes
                        .iter()
                        .copied()
                        .find(|&h| cm_hero_available(cm, h))
                {
                    link.send(&ClientMsg::CmBan { hero })?;
                    self.cm_last_phase_sent = Some(cm.phase);
                }
            }
            CaptainsModePhase::Pick { team: active, .. }
                if active == team && self.cm_last_phase_sent != Some(cm.phase) =>
            {
                if let Some(captain) = cm_captain_for(cm, team)
                    && let Some((link, _)) = connections
                        .iter_mut()
                        .find(|(_, seated)| seated.slot == captain)
                {
                    let picked_so_far = cm_team_picks(cm, team).len();
                    let preferred = config.seats.get(picked_so_far).map(|s| s.hero);
                    let hero = fallback(preferred, &self.lobby.heroes)
                        .find(|&h| cm_hero_available(cm, h));
                    if let Some(hero) = hero {
                        link.send(&ClientMsg::CmPick { hero })?;
                        self.cm_last_phase_sent = Some(cm.phase);
                    }
                }
            }
            CaptainsModePhase::HeroAssign => {
                self.apply_cm_hero_assign(connections, team, cm, &[], true)?;
            }
            _ => {}
        }
        Ok(())
    }
    pub fn proposals(
        &mut self,
        map: Option<MapId>,
        rules: Option<bota_proto::RulePreset>,
    ) -> io::Result<(Vec<BotSeat>, bool)> {
        let mut proposals = Vec::new();
        let mut fallback = self.policy.is_none() || self.draft_abandoned || self.frames >= MAX_FRAMES;
        if self.policy.is_some()
            && !self.draft_abandoned
            && self.frames < MAX_FRAMES
        {
            let (map, rules) = (
                map.unwrap_or(bota_core::DOTA_ID),
                rules.unwrap_or(if map.is_none() && self.lobby.slots.len() <= 2 {
                    bota_proto::RulePreset::SoloMid
                } else {
                    bota_proto::RulePreset::Default
                }),
            );
            let outcome = self.propose(map, rules)?;
            fallback |= outcome.complete || outcome.fallback;
            proposals = outcome.seats;
        }
        Ok((proposals, fallback))
    }

    fn propose(&mut self, map: MapId, rules: bota_proto::RulePreset) -> io::Result<Proposals> {
        let policy = self.policy.as_mut().expect("checked for a draft policy");
        let outcome = policy.propose(map, rules, &self.lobby, self.frames * 2, &mut self.draft_failures)?;
        self.draft_abandoned |= outcome.fallback;
        if outcome.initialized && let Some(recorded) = &mut self.recorded {
            recorded.push(ServerMsg::LobbyState {
                slots: self.lobby.slots.clone(),
                heroes: self.lobby.heroes.clone(),
                same_heroes: self.lobby.same_heroes,
                pick: self.lobby.pick.clone(),
                catalogue: self.lobby.catalogue.unwrap_or(bota_core::Catalogue::FULL).prefix(),
            });
        }
        self.frames += 1;
        Ok(outcome)
    }

    fn candidate(
        &self,
        slot: SlotId,
        config: &DraftConfig<'_>,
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
                        crate::draft::fallback(Some(preferred), &self.lobby.heroes)
                            .find(|&hero| self.available(slot, hero))
                    })
                    .flatten()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bota_proto::LobbySlot;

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
        let config = DraftConfig { team: Team::Radiant, seats: &[BotSeat {slot: ours, hero: HeroId::PUDGE}] };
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

}
