//! Draft decision driver over the client session's timed lobby wait.
//! The lobby remains authoritative; transport, framing, and deadlines live in `dotaoss_client`.
use crate::draft::{
    BotSeat, CmAction, MAX_CM_FRAMES, MAX_FRAMES, cm_captain_for, cm_fallback, cm_team_picks,
};
use dotaoss_client::{
    DRAFT_FRAME_TICKS, Lobby, LobbyEvent, LobbyTiming, Seated, TimedTransport, Transport,
    wait_for_start,
};
use dotaoss_proto::{
    CaptainsModePhase, CaptainsModeState, ClientMsg, DraftAction, HeroId, MapId, MatchInfo,
    PickPhase, ServerMsg, SlotId, Team,
};
use std::io;
use std::time::Duration;

/// Yield the opening four-fifths of captain selection when a human teammate may claim captain.
const CM_HUMAN_CAPTAIN_YIELD_MS: u32 = dotaoss_core::CM_CAPTAIN_PICK_MS / 5;

pub struct DraftConfig<'a> {
    pub team: Team,
    pub seats: &'a [BotSeat],
}

pub trait Selection {
    fn has_script(&self) -> bool;
    fn propose(
        &mut self,
        map: MapId,
        rules: dotaoss_proto::RulePreset,
        lobby: &Lobby,
        tick: u32,
        prior_failures: &mut u32,
    ) -> io::Result<Proposals>;
}

pub struct Proposals {
    pub seats: Vec<BotSeat>,
    pub actions: Vec<CmAction>,
    pub complete: bool,
    pub fallback: bool,
    pub initialized: bool,
}

pub struct LiveDraft<'a> {
    policy: Option<&'a mut dyn Selection>,
    pending: [Option<HeroId>; 10],
    retry: [bool; 10],
    ready: [bool; 10],
    frames: u32,
    draft_failures: u32,
    draft_abandoned: bool,
    pub recorded: Option<Vec<ServerMsg>>,
    cm_captain_sent: bool,
    cm_last_phase_sent: Option<CaptainsModePhase>,
    ad_last_turn_sent: Option<(u8, u8)>,
}

impl<'a> LiveDraft<'a> {
    pub fn new(policy: Option<&'a mut dyn Selection>) -> Self {
        Self {
            policy,
            pending: [None; 10],
            retry: [false; 10],
            ready: [false; 10],
            frames: 0,
            draft_failures: 0,
            draft_abandoned: false,
            recorded: None,
            cm_captain_sent: false,
            cm_last_phase_sent: None,
            ad_last_turn_sent: None,
        }
    }

    pub fn run<T: TimedTransport>(
        &mut self,
        connections: &mut [(T, Seated)],
        config: &DraftConfig<'_>,
        map: Option<MapId>,
        rules: Option<dotaoss_proto::RulePreset>,
        timing: LobbyTiming,
        now: impl FnMut() -> Duration,
    ) -> io::Result<MatchInfo> {
        if connections.len() != config.seats.len()
            || connections
                .iter()
                .any(|(_, seat)| !config.seats.iter().any(|owned| owned.slot == seat.slot))
        {
            return Err(io::Error::other(
                "lobby connections do not match controlled seats",
            ));
        }
        wait_for_start(
            connections,
            timing,
            now,
            |event, lobby, links| match event {
                LobbyEvent::Updated => self.observe(lobby, links),
                LobbyEvent::Frame => self.pick(lobby, links, config, map, rules),
            },
        )
    }

    fn observe<T: Transport>(
        &mut self,
        lobby: &Lobby,
        connections: &mut [(T, Seated)],
    ) -> io::Result<()> {
        let skips_ready = matches!(
            lobby.pick,
            PickPhase::CaptainsMode(_) | PickPhase::AbilityDraft(_)
        );
        for (link, seated) in connections {
            if self.confirm_pick(lobby, seated.slot)? && !skips_ready {
                link.send(&ClientMsg::Draft(DraftAction::SetReady(true)))?;
                self.ready[usize::from(seated.slot.index())] = true;
            }
        }
        Ok(())
    }

    fn confirm_pick(&mut self, lobby: &Lobby, slot: SlotId) -> io::Result<bool> {
        let index = usize::from(slot.index());
        let row = lobby
            .slots
            .iter()
            .find(|row| row.slot == slot)
            .ok_or_else(|| io::Error::other("lobby omitted a controlled seat"))?;
        if row.hero.is_some() {
            self.pending[index] = None;
            return Ok(!row.ready && !self.ready[index]);
        }
        if self.pending[index].is_some_and(|hero| Self::taken(lobby, slot, hero)) {
            self.pending[index] = None;
            self.retry[index] = true;
        }
        Ok(false)
    }

    fn taken(lobby: &Lobby, slot: SlotId, hero: HeroId) -> bool {
        !lobby.same_heroes
            && lobby
                .slots
                .iter()
                .any(|row| row.slot != slot && row.hero == Some(hero))
    }

    fn available(&self, lobby: &Lobby, slot: SlotId, hero: HeroId) -> bool {
        lobby.heroes.contains(&hero)
            && !Self::taken(lobby, slot, hero)
            && (lobby.same_heroes || !self.pending.contains(&Some(hero)))
    }

    fn pick<T: Transport>(
        &mut self,
        lobby: &Lobby,
        connections: &mut [(T, Seated)],
        config: &DraftConfig<'_>,
        map: Option<MapId>,
        rules: Option<dotaoss_proto::RulePreset>,
    ) -> io::Result<()> {
        if matches!(lobby.pick, PickPhase::CaptainsMode(_)) {
            return self.pick_captains_mode(lobby, connections, config, map, rules);
        }
        if let PickPhase::AbilityDraft(ad) = &lobby.pick {
            return self.pick_ability_draft(ad, connections);
        }
        if matches!(lobby.pick, PickPhase::Tactical { .. })
            || (lobby.pick == PickPhase::Waiting
                && self.policy.is_some()
                && lobby.slots.len() == 10)
            || connections.iter().all(|(_, seated)| {
                self.ready[usize::from(seated.slot.index())]
                    || lobby
                        .slots
                        .iter()
                        .any(|row| row.slot == seated.slot && row.hero.is_some())
            })
        {
            return Ok(());
        }
        let (proposals, fallback) = self.proposals(lobby, map, rules)?;
        for (link, seated) in connections {
            let slot = seated.slot;
            let index = usize::from(slot.index());
            if self.pending[index].is_some()
                || lobby
                    .slots
                    .iter()
                    .any(|row| row.slot == slot && row.hero.is_some())
            {
                continue;
            }
            let hero = self.candidate(
                lobby,
                slot,
                config,
                &proposals,
                fallback || self.retry[index],
            )?;
            if let Some(hero) = hero {
                link.send(&ClientMsg::Draft(DraftAction::PickHero(hero)))?;
                self.pending[index] = Some(hero);
            }
        }
        Ok(())
    }

    fn pick_ability_draft<T: Transport>(
        &mut self,
        ad: &dotaoss_proto::AbilityDraftSnapshot,
        connections: &mut [(T, Seated)],
    ) -> io::Result<()> {
        let turn_key = (ad.round, ad.turn);
        if self.ad_last_turn_sent == Some(turn_key) {
            return Ok(());
        }
        let Some(active) = ad.active_slot else {
            return Ok(());
        };
        let Some((link, _)) = connections
            .iter_mut()
            .find(|(_, seated)| seated.slot == active)
        else {
            return Ok(());
        };
        let Some(seat) = ad.seats.iter().find(|seat| seat.slot == active) else {
            return Ok(());
        };
        let choice = if seat.hero.is_none() {
            ad.pool
                .heroes
                .iter()
                .find(|entry| entry.taken_by.is_none())
                .map(|entry| dotaoss_proto::DraftChoice::Hero(entry.hero))
        } else if seat.basics.len() < usize::from(dotaoss_proto::AD_BASIC_QUOTA) {
            ad.pool
                .abilities
                .iter()
                .find(|entry| entry.taken_by.is_none() && !entry.is_ultimate)
                .map(|entry| dotaoss_proto::DraftChoice::Ability(entry.ability))
        } else if seat.ultimate.is_none() {
            ad.pool
                .abilities
                .iter()
                .find(|entry| entry.taken_by.is_none() && entry.is_ultimate)
                .map(|entry| dotaoss_proto::DraftChoice::Ability(entry.ability))
        } else {
            None
        };
        if let Some(choice) = choice {
            link.send(&ClientMsg::Draft(DraftAction::TakeAbility(choice)))?;
            self.ad_last_turn_sent = Some(turn_key);
        }
        Ok(())
    }

    fn pick_captains_mode<T: Transport>(
        &mut self,
        lobby: &Lobby,
        connections: &mut [(T, Seated)],
        config: &DraftConfig<'_>,
        map: Option<MapId>,
        rules: Option<dotaoss_proto::RulePreset>,
    ) -> io::Result<()> {
        let Some(cm) = lobby.cm_state().cloned() else {
            return Ok(());
        };
        let scripted = self
            .policy
            .as_ref()
            .is_some_and(|policy| policy.has_script())
            && !self.draft_abandoned
            && self.frames < MAX_CM_FRAMES;
        if scripted {
            let effective_map = map.unwrap_or(dotaoss_core::DOTA_ID);
            let effective_rules = rules.unwrap_or(dotaoss_proto::RulePreset::CaptainsMode);
            let outcome = self.propose(lobby, effective_map, effective_rules)?;
            let actions = outcome.actions;
            let proposals = outcome.seats;
            self.apply_cm_actions(connections, config.team, &cm, &actions)?;
            if cm.phase == CaptainsModePhase::HeroAssign {
                self.apply_cm_hero_assign(lobby, connections, config.team, &cm, &proposals, false)?;
            }
            return Ok(());
        }
        self.fallback_captains_mode(lobby, connections, config, &cm)
    }

    fn apply_cm_actions<T: Transport>(
        &mut self,
        connections: &mut [(T, Seated)],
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
                    if let (Some((link, _)), Some(seat)) = (connections.get_mut(index), slot.seat())
                    {
                        link.send(&ClientMsg::Draft(DraftAction::SetCaptain(seat)))?;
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
                        link.send(&ClientMsg::Draft(DraftAction::Ban(hero)))?;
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
                        link.send(&ClientMsg::Draft(DraftAction::Draft(hero)))?;
                        self.cm_last_phase_sent = Some(cm.phase);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn apply_cm_hero_assign<T: Transport>(
        &mut self,
        lobby: &Lobby,
        connections: &mut [(T, Seated)],
        team: Team,
        cm: &CaptainsModeState,
        proposals: &[BotSeat],
        fallback: bool,
    ) -> io::Result<()> {
        let pool = cm_team_picks(cm, team);
        for (link, seated) in connections {
            let slot = seated.slot;
            let index = usize::from(slot.index());
            if self.pending[index].is_some()
                || lobby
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
                        && !Self::taken(lobby, slot, seat.hero)
                        && !self.pending.contains(&Some(seat.hero))
                })
                .map(|seat| seat.hero);
            let hero = proposed.or_else(|| {
                fallback
                    .then(|| {
                        pool.iter().copied().find(|&h| {
                            !Self::taken(lobby, slot, h) && !self.pending.contains(&Some(h))
                        })
                    })
                    .flatten()
            });
            if let Some(hero) = hero {
                link.send(&ClientMsg::Draft(DraftAction::PickHero(hero)))?;
                self.pending[index] = Some(hero);
            }
        }
        Ok(())
    }

    fn fallback_captains_mode<T: Transport>(
        &mut self,
        lobby: &Lobby,
        connections: &mut [(T, Seated)],
        config: &DraftConfig<'_>,
        cm: &CaptainsModeState,
    ) -> io::Result<()> {
        let team = config.team;
        if cm.phase == CaptainsModePhase::HeroAssign {
            return self.apply_cm_hero_assign(lobby, connections, team, cm, &[], true);
        }
        let all_bots = lobby
            .slots
            .iter()
            .filter(|row| row.team == team)
            .all(|row| connections.iter().any(|(_, s)| s.slot == row.slot));
        let captain = connections
            .first()
            .filter(|_| all_bots || cm.phase_left.millis() <= CM_HUMAN_CAPTAIN_YIELD_MS)
            .map(|(_, s)| s.slot);
        let preferred = config
            .seats
            .get(cm_team_picks(cm, team).len())
            .map(|s| s.hero);
        if let Some(action) = cm_fallback(cm, team, &lobby.heroes, captain, preferred) {
            self.apply_cm_actions(connections, team, cm, &[action])?;
        }
        Ok(())
    }

    pub fn proposals(
        &mut self,
        lobby: &Lobby,
        map: Option<MapId>,
        rules: Option<dotaoss_proto::RulePreset>,
    ) -> io::Result<(Vec<BotSeat>, bool)> {
        let mut proposals = Vec::new();
        let mut fallback =
            self.policy.is_none() || self.draft_abandoned || self.frames >= MAX_FRAMES;
        if self.policy.is_some() && !self.draft_abandoned && self.frames < MAX_FRAMES {
            let (map, rules) = (
                map.unwrap_or(dotaoss_core::DOTA_ID),
                rules.unwrap_or(if map.is_none() && lobby.slots.len() <= 2 {
                    dotaoss_proto::RulePreset::SoloMid
                } else {
                    dotaoss_proto::RulePreset::Default
                }),
            );
            let outcome = self.propose(lobby, map, rules)?;
            fallback |= outcome.complete || outcome.fallback;
            proposals = outcome.seats;
        }
        Ok((proposals, fallback))
    }

    fn propose(
        &mut self,
        lobby: &Lobby,
        map: MapId,
        rules: dotaoss_proto::RulePreset,
    ) -> io::Result<Proposals> {
        let Some(policy) = self.policy.as_mut() else {
            return Err(io::Error::other("missing draft policy"));
        };
        let outcome = policy.propose(
            map,
            rules,
            lobby,
            self.frames * DRAFT_FRAME_TICKS,
            &mut self.draft_failures,
        )?;
        self.draft_abandoned |= outcome.fallback;
        if outcome.initialized
            && let Some(recorded) = &mut self.recorded
        {
            recorded.push(ServerMsg::LobbyState {
                slots: lobby.slots.clone(),
                heroes: lobby.heroes.clone(),
                same_heroes: lobby.same_heroes,
                pick: Box::new(lobby.pick.clone()),
            });
        }
        self.frames += 1;
        Ok(outcome)
    }

    fn candidate(
        &self,
        lobby: &Lobby,
        slot: SlotId,
        config: &DraftConfig<'_>,
        proposals: &[BotSeat],
        fallback: bool,
    ) -> io::Result<Option<HeroId>> {
        let preferred = config
            .seats
            .iter()
            .find(|seat| seat.slot == slot)
            .map(|seat| seat.hero)
            .ok_or_else(|| {
                io::Error::other(format!(
                    "missing draft seat config for slot {}",
                    slot.index()
                ))
            })?;
        Ok(proposals
            .iter()
            .find(|seat| seat.slot == slot && self.available(lobby, slot, seat.hero))
            .map(|seat| seat.hero)
            .or_else(|| {
                fallback
                    .then(|| {
                        crate::draft::fallback(Some(preferred), &lobby.heroes)
                            .find(|&hero| self.available(lobby, slot, hero))
                    })
                    .flatten()
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_client::LobbyLink;
    use dotaoss_proto::{
        GameSpan, LobbySlot, MapId, ObjectiveSet, Pick, PlayerId, Role, RuneSet, TickMode, Ticks,
        Vec2,
    };
    use std::cell::Cell;
    use std::collections::VecDeque;

    struct ScriptedLobby<'a> {
        clock: &'a Cell<Duration>,
        inbound: VecDeque<(Duration, ServerMsg)>,
        sent: Vec<ClientMsg>,
    }

    impl<'a> ScriptedLobby<'a> {
        fn new(clock: &'a Cell<Duration>) -> Self {
            Self {
                clock,
                inbound: VecDeque::new(),
                sent: Vec::new(),
            }
        }
    }

    impl Transport for ScriptedLobby<'_> {
        fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
            Ok(self.inbound.pop_front().map(|(_, msg)| msg))
        }

        fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
            self.sent.push(msg.clone());
            Ok(())
        }
    }

    impl TimedTransport for ScriptedLobby<'_> {
        fn recv_timeout(&mut self, wait: Duration) -> io::Result<Option<ServerMsg>> {
            let due = self.clock.get() + wait;
            if let Some(&(at, _)) = self.inbound.front()
                && at <= due
            {
                self.clock.set(at);
                return self.recv();
            }
            self.clock.set(due);
            Ok(None)
        }
    }

    fn seated(slot: u8) -> Seated {
        Seated {
            player: PlayerId(u32::from(slot) + 1),
            slot: SlotId::new(slot).expect("seat slot fits"),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            hero: None,
            rejoin: None,
        }
    }

    fn lobby_state(slots: Vec<LobbySlot>, pick: PickPhase, heroes: Vec<HeroId>) -> ServerMsg {
        ServerMsg::LobbyState {
            slots,
            heroes,
            same_heroes: false,
            pick: Box::new(pick),
        }
    }

    fn match_info(picks: Vec<Pick>) -> MatchInfo {
        MatchInfo {
            match_id: 42,
            map: MapId(0),
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 128,
            terrain_rle: vec![(16_384, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks,
            shop: Vec::new(),
            fountains: [Vec2::ZERO; 2],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: Ticks::ZERO,
                shop_range: 0,
                objectives: ObjectiveSet::NONE,
                runes: RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::SoloMid)
            },
        }
    }

    #[test]
    fn a_pick_won_by_the_other_team_reopens_the_seat_without_readying_it() {
        let mut draft = LiveDraft::new(None);
        let mut lobby = Lobby::default();
        for (index, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            lobby.slots.push(LobbySlot {
                slot: SlotId::new(index as u8).expect("lobby slot fits"),
                team,
                name: String::new(),
                role: None,
                hero: None,
                ready: false,
            });
        }
        let ours = SlotId::of::<0>();
        lobby.heroes = vec![HeroId::PUDGE, HeroId::SHADOW_FIEND];
        let config = DraftConfig {
            team: Team::Radiant,
            seats: &[BotSeat {
                slot: ours,
                hero: HeroId::PUDGE,
            }],
        };
        draft.pending[0] = Some(HeroId::PUDGE);
        assert!(!draft.confirm_pick(&lobby, ours).unwrap());
        assert_eq!(draft.pending[0], Some(HeroId::PUDGE));

        lobby.slots[1].hero = Some(HeroId::PUDGE);
        assert!(!draft.confirm_pick(&lobby, ours).unwrap());
        assert_eq!(draft.pending[0], None);
        assert!(draft.retry[0]);
        assert_eq!(
            draft
                .candidate(&lobby, ours, &config, &[], draft.retry[0])
                .expect("configured seat candidate"),
            Some(HeroId::SHADOW_FIEND)
        );
        let missing = draft
            .candidate(&lobby, SlotId::of::<9>(), &config, &[], true)
            .expect_err("missing seat config must error");
        assert!(missing.to_string().contains("missing draft seat config"));

        draft.pending[0] = Some(HeroId::SHADOW_FIEND);
        lobby.slots[0].hero = Some(HeroId::SHADOW_FIEND);
        assert!(draft.confirm_pick(&lobby, ours).unwrap());
        assert_eq!(draft.pending[0], None);
    }

    #[test]
    fn live_draft_retries_contested_pick_readies_and_resumes_match_start_over_injected_clock() {
        let clock = Cell::new(Duration::ZERO);
        let heroes = vec![HeroId::PUDGE, HeroId::SHADOW_FIEND];
        let slot_row = |slot: u8, team: Team, hero: Option<HeroId>| LobbySlot {
            slot: SlotId::new(slot).expect("slot row fits"),
            team,
            name: format!("seat-{slot}"),
            role: Some(Role::Bot),
            hero,
            ready: false,
        };
        let mut link = ScriptedLobby::new(&clock);
        link.inbound.push_back((
            Duration::ZERO,
            lobby_state(
                vec![
                    slot_row(0, Team::Radiant, None),
                    slot_row(1, Team::Dire, None),
                ],
                PickPhase::Selecting {
                    left: GameSpan::from_millis(30_000),
                },
                heroes.clone(),
            ),
        ));
        // Dire wins Pudge right after our first frame tries Pudge.
        link.inbound.push_back((
            Duration::from_millis(20),
            lobby_state(
                vec![
                    slot_row(0, Team::Radiant, None),
                    slot_row(1, Team::Dire, Some(HeroId::PUDGE)),
                ],
                PickPhase::Selecting {
                    left: GameSpan::from_millis(29_980),
                },
                heroes.clone(),
            ),
        ));
        // Server confirms our fallback pick of Shadow Fiend after the second frame (at 67 ms).
        link.inbound.push_back((
            Duration::from_millis(80),
            lobby_state(
                vec![
                    slot_row(0, Team::Radiant, Some(HeroId::SHADOW_FIEND)),
                    slot_row(1, Team::Dire, Some(HeroId::PUDGE)),
                ],
                PickPhase::Selecting {
                    left: GameSpan::from_millis(29_920),
                },
                heroes,
            ),
        ));
        let info = match_info(vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::PUDGE,
            },
        ]);
        link.inbound.push_back((
            Duration::from_millis(90),
            ServerMsg::MatchStart {
                info: Box::new(info.clone()),
            },
        ));
        link.inbound
            .push_back((Duration::from_millis(95), ServerMsg::Echo { id: 7 }));

        let mut connections = vec![(link, seated(0))];
        let config = DraftConfig {
            team: Team::Radiant,
            seats: &[BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::PUDGE,
            }],
        };
        let mut draft = LiveDraft::new(None);
        let received = draft
            .run(
                &mut connections,
                &config,
                None,
                None,
                LobbyTiming::default(),
                || clock.get(),
            )
            .expect("draft completes");
        assert_eq!(received, info);
        assert_eq!(
            connections[0].0.sent,
            vec![
                ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE)),
                ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
                ClientMsg::Draft(DraftAction::SetReady(true)),
            ]
        );
        let mut resumed = LobbyLink::resume(connections, received);
        assert_eq!(
            resumed[0].0.recv().unwrap(),
            Some(ServerMsg::MatchStart {
                info: Box::new(info),
            })
        );
        assert_eq!(
            resumed[0].0.recv().unwrap(),
            Some(ServerMsg::Echo { id: 7 })
        );
        assert_eq!(resumed[0].0.recv().unwrap(), None);
    }

    #[test]
    fn live_draft_captains_mode_fallback_drives_phases_and_honors_injected_deadline() {
        let clock = Cell::new(Duration::ZERO);
        let heroes = vec![HeroId::PUDGE, HeroId::SHADOW_FIEND, HeroId::AXE];
        let slots = vec![
            LobbySlot {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                name: "r0".into(),
                role: Some(Role::Bot),
                hero: None,
                ready: false,
            },
            LobbySlot {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                name: "d0".into(),
                role: Some(Role::Bot),
                hero: None,
                ready: false,
            },
        ];
        let mut link = ScriptedLobby::new(&clock);
        let cm_state = |phase: CaptainsModePhase,
                        captain: Option<SlotId>,
                        bans: Vec<HeroId>,
                        radiant_picks: Vec<HeroId>| {
            PickPhase::CaptainsMode(Box::new(CaptainsModeState {
                phase,
                first_pick: Team::Radiant,
                radiant_captain: captain,
                dire_captain: Some(SlotId::of::<1>()),
                bans,
                radiant_picks,
                dire_picks: vec![HeroId::AXE],
                phase_left: GameSpan::from_millis(10_000),
                radiant_reserve: GameSpan::from_millis(130_000),
                dire_reserve: GameSpan::from_millis(130_000),
            }))
        };
        link.inbound.push_back((
            Duration::ZERO,
            lobby_state(
                slots.clone(),
                cm_state(CaptainsModePhase::CaptainPick, None, vec![], vec![]),
                heroes.clone(),
            ),
        ));
        link.inbound.push_back((
            Duration::from_millis(50),
            lobby_state(
                slots.clone(),
                cm_state(
                    CaptainsModePhase::Ban {
                        index: 0,
                        team: Team::Radiant,
                    },
                    Some(SlotId::of::<0>()),
                    vec![],
                    vec![],
                ),
                heroes.clone(),
            ),
        ));
        link.inbound.push_back((
            Duration::from_millis(120),
            lobby_state(
                slots.clone(),
                cm_state(
                    CaptainsModePhase::Pick {
                        index: 0,
                        team: Team::Radiant,
                    },
                    Some(SlotId::of::<0>()),
                    vec![HeroId::PUDGE],
                    vec![],
                ),
                heroes.clone(),
            ),
        ));
        link.inbound.push_back((
            Duration::from_millis(190),
            lobby_state(
                slots,
                cm_state(
                    CaptainsModePhase::HeroAssign,
                    Some(SlotId::of::<0>()),
                    vec![HeroId::PUDGE],
                    vec![HeroId::SHADOW_FIEND],
                ),
                heroes,
            ),
        ));

        let mut connections = vec![(link, seated(0))];
        let config = DraftConfig {
            team: Team::Radiant,
            seats: &[BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
        };
        let timing = LobbyTiming {
            captains_timeout: Duration::from_millis(250),
            ..LobbyTiming::default()
        };
        let mut draft = LiveDraft::new(None);
        let err = draft
            .run(&mut connections, &config, None, None, timing, || {
                clock.get()
            })
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(clock.get(), Duration::from_millis(250));
        assert_eq!(
            connections[0].0.sent,
            vec![
                ClientMsg::Draft(DraftAction::SetCaptain(dotaoss_proto::SeatSlot::of::<0>(),)),
                ClientMsg::Draft(DraftAction::Ban(HeroId::PUDGE)),
                ClientMsg::Draft(DraftAction::Draft(HeroId::SHADOW_FIEND)),
                ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
            ]
        );
    }

    #[test]
    fn live_draft_ability_draft_bot_completes_under_default_timing_with_real_session() {
        use std::cell::RefCell;
        use std::rc::Rc;

        use dotaoss_world::{
            AbilityDraftConfig, AdTimings, DraftSeat, DraftSetup, Match, MatchCommand,
            MatchSecrets, MatchSetup,
        };

        struct SharedAdHost {
            clock: Cell<Duration>,
            game: Match,
            started_sent: bool,
            next_turn_at: Duration,
            dirty: bool,
        }

        struct AdLink {
            slot: SlotId,
            host: Rc<RefCell<SharedAdHost>>,
            sent: Vec<ClientMsg>,
        }

        impl SharedAdHost {
            fn lobby_msg(&self) -> ServerMsg {
                let pick = self.game.draft_pick_phase();
                let (slots, heroes) = if let PickPhase::AbilityDraft(ref snap) = pick {
                    let slots = snap
                        .seats
                        .iter()
                        .map(|s| LobbySlot {
                            slot: s.slot,
                            team: s.team,
                            name: format!("b{}", s.slot.index()),
                            role: Some(Role::Bot),
                            hero: s.hero,
                            ready: false,
                        })
                        .collect();
                    let heroes = snap.pool.heroes.iter().map(|h| h.hero).collect();
                    (slots, heroes)
                } else {
                    (Vec::new(), Vec::new())
                };
                lobby_state(slots, pick, heroes)
            }

            fn active_slot(&self) -> Option<SlotId> {
                match self.game.draft_pick_phase() {
                    PickPhase::AbilityDraft(snap) => snap.active_slot,
                    _ => None,
                }
            }
            fn is_ready(&self) -> bool {
                self.game.draft_pending_start()
                    || matches!(
                        self.game.phase(),
                        dotaoss_world::Phase::PreGame | dotaoss_world::Phase::Playing
                    )
            }
        }

        impl Transport for AdLink {
            fn send(&mut self, message: &ClientMsg) -> io::Result<()> {
                self.sent.push(message.clone());
                let mut host = self.host.borrow_mut();
                if let ClientMsg::Draft(action) = message {
                    host.game
                        .submit(self.slot, 0, None, MatchCommand::Draft(*action))
                        .map_err(|e| io::Error::other(format!("illegal AD draft action: {e:?}")))?;
                    host.dirty = true;
                }
                Ok(())
            }

            fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
                Ok(None)
            }
        }

        impl TimedTransport for AdLink {
            fn recv_timeout(&mut self, wait: Duration) -> io::Result<Option<ServerMsg>> {
                let mut host = self.host.borrow_mut();
                if host.is_ready() {
                    if !host.started_sent {
                        host.started_sent = true;
                        if host.game.draft_pending_start() {
                            let _ = host.game.step();
                        }
                        return Ok(Some(ServerMsg::MatchStart {
                            info: Box::new(match_info(host.game.info().picks.clone())),
                        }));
                    }
                    return Ok(None);
                }
                if host.dirty {
                    host.dirty = false;
                    return Ok(Some(host.lobby_msg()));
                }
                let now = host.clock.get();
                let due = now + wait;
                // Simulate Dire seats timing out their 7s turns so total elapsed time exceeds the
                // 150s standard All Pick deadline while staying within Ability Draft's deadline.
                let active_is_dire = host.active_slot().is_some_and(|slot| slot.index() >= 5);
                if active_is_dire && host.next_turn_at <= due {
                    let target = host.next_turn_at;
                    host.clock.set(target);
                    for _ in 0..210 {
                        let _ = host.game.step();
                        if !host.active_slot().is_some_and(|slot| slot.index() >= 5) {
                            break;
                        }
                    }
                    host.next_turn_at = target + Duration::from_secs(7);
                    if host.is_ready() {
                        host.started_sent = true;
                        if host.game.draft_pending_start() {
                            let _ = host.game.step();
                        }
                        return Ok(Some(ServerMsg::MatchStart {
                            info: Box::new(match_info(host.game.info().picks.clone())),
                        }));
                    }
                    return Ok(Some(host.lobby_msg()));
                }
                host.clock.set(due);
                if active_is_dire && host.next_turn_at < due {
                    host.next_turn_at = due + Duration::from_secs(7);
                }
                Ok(None)
            }
        }

        let seats: Vec<DraftSeat> = (0..10u8)
            .map(|i| {
                DraftSeat::player(
                    SlotId::new(i).expect("seat fits"),
                    if i < 5 { Team::Radiant } else { Team::Dire },
                )
            })
            .collect();
        let setup = MatchSetup {
            map: MapId(0),
            rules: dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::AbilityDraft(AdTimings {
                seats,
                config: AbilityDraftConfig::default(),
                strategy_ticks: 0,
            }),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: dotaoss_core::Catalogue::FULL,
            sandbox: None,
            chat: dotaoss_world::chat::SeatChat::Off,
            disconnect_grace_ticks: None,
        };
        use dotaoss_world::MatchKits as _;
        let game = Match::new(&setup, &MatchSecrets::from_seed(909)).expect("ad match");
        let host = Rc::new(RefCell::new(SharedAdHost {
            clock: Cell::new(Duration::ZERO),
            game,
            started_sent: false,
            next_turn_at: Duration::from_secs(7),
            dirty: true,
        }));
        let mut connections: Vec<(AdLink, Seated)> = (0..5u8)
            .map(|i| {
                (
                    AdLink {
                        slot: SlotId::new(i).expect("ad seat fits"),
                        host: Rc::clone(&host),
                        sent: Vec::new(),
                    },
                    seated(i),
                )
            })
            .collect();
        let bot_seats: Vec<BotSeat> = (0..5u8)
            .map(|i| BotSeat {
                slot: SlotId::new(i).expect("bot seat fits"),
                hero: HeroId::SHADOW_FIEND,
            })
            .collect();
        let config = DraftConfig {
            team: Team::Radiant,
            seats: &bot_seats,
        };
        let mut draft = LiveDraft::new(None);
        let info = draft
            .run(
                &mut connections,
                &config,
                None,
                None,
                LobbyTiming::default(),
                || host.borrow().clock.get(),
            )
            .expect("bot Ability Draft must complete without timing out under default timing");
        assert_eq!(info.picks.len(), 10);
        // Five Dire seats * 5 rounds * 7s = 175s > 150s standard timeout.
        assert!(
            host.borrow().clock.get() > LobbyTiming::default().timeout,
            "test must exercise Ability Draft deadline beyond standard timeout"
        );
        for (link, _) in &connections {
            let takes = link
                .sent
                .iter()
                .filter(|m| matches!(m, ClientMsg::Draft(DraftAction::TakeAbility(_))))
                .count();
            assert_eq!(takes, 5, "each Radiant bot must make 5 explicit AD picks");
            assert!(
                link.sent
                    .iter()
                    .all(|m| !matches!(m, ClientMsg::Draft(DraftAction::SetReady(_)))),
                "bots must not send SetReady during Ability Draft"
            );
        }
    }
}
