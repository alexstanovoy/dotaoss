use std::collections::BTreeSet;
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use dotaoss_client::{Link, Lobby, Redial, Transport, greet};
use dotaoss_core::{CM_DRAFT_ORDER, CaptainsModeConfig, DraftAction};
use dotaoss_proto::{
    CaptainsModePhase, CaptainsModeState, ClientMsg, HeroId, PickPhase, Role, RulePreset,
    ServerMsg, SlotId, Team,
};
use dotaoss_server::game_loop::run_captains_mode_with_config;
use dotaoss_server::outside::Outside;

use crate::common::{IO_GUARD, server_opts};

struct CmClient {
    link: Link,
    slot: SlotId,
    lobby: Lobby,
}

impl CmClient {
    fn connect(address: &str, name: &str) -> Self {
        let mut link = Link::connect(address, IO_GUARD)
            .expect("connect CM client")
            .with_redial(Redial::OFF);
        let lobby = greet(&mut link, Role::Bot, name, None).expect("greet CM client");
        let slot = lobby.seated().expect("seated CM client").slot;
        Self { link, slot, lobby }
    }

    fn send(&mut self, msg: &ClientMsg) {
        self.link.send(msg).expect("send CM message");
    }

    fn wait_cm_until(
        &mut self,
        predicate: impl Fn(&CaptainsModeState, &Lobby) -> bool,
    ) -> CaptainsModeState {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(cm) = self.lobby.cm_state()
                && predicate(cm, &self.lobby)
            {
                return cm.clone();
            }
            assert!(Instant::now() < deadline, "timed out waiting for CM state");
            let msg = self
                .link
                .recv()
                .expect("recv lobby message")
                .expect("server stayed open");
            self.lobby.observe(&msg);
            if matches!(msg, ServerMsg::MatchStart { .. }) {
                panic!("match started before expected CM state");
            }
        }
    }

    fn wait_match_start(&mut self) -> dotaoss_proto::MatchInfo {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for MatchStart"
            );
            let msg = self
                .link
                .recv()
                .expect("recv before match start")
                .expect("server stayed open");
            if let ServerMsg::MatchStart { info } = msg {
                return info;
            }
            self.lobby.observe(&msg);
        }
    }

    fn expect_snapshot_and_ack(&mut self) -> u32 {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            assert!(Instant::now() < deadline, "timed out waiting for snapshot");
            let msg = self
                .link
                .recv()
                .expect("recv in match")
                .expect("server stayed open");
            if let ServerMsg::Snapshot { view } = msg {
                let tick = view.tick;
                self.send(&ClientMsg::Ack { tick });
                return tick;
            }
        }
    }
}

fn cm_opts() -> dotaoss_server::game_loop::ServerOpts {
    let mut opts = server_opts();
    opts.map = dotaoss_core::DOTA_ID;
    opts.rules = RulePreset::CaptainsMode;
    opts.players = 10;
    opts.same_heroes = false;
    opts.tactical_time = Duration::ZERO;
    opts.empty_after = Some(Duration::from_millis(200));
    opts
}

fn serve_cm(
    opts: dotaoss_server::game_loop::ServerOpts,
    cm_config: CaptainsModeConfig,
) -> (
    String,
    thread::JoinHandle<std::io::Result<dotaoss_server::game_loop::MatchEnd>>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind CM test port");
    let address = listener.local_addr().expect("bound addr").to_string();
    let handle = thread::spawn(move || {
        run_captains_mode_with_config(listener, opts, cm_config, Outside::default())
    });
    (address, handle)
}

#[test]
fn captains_mode_full_network_draft_enforces_742a_rules_and_enters_live_match() {
    let cm_config = CaptainsModeConfig::standard(Team::Radiant);
    let (address, server) = serve_cm(cm_opts(), cm_config);

    let mut clients: Vec<CmClient> = (0..10)
        .map(|i| CmClient::connect(&address, &format!("cm_bot_{i}")))
        .collect();

    // Wait for CaptainPick on seat 0 (all 10 seats are now connected).
    let initial = clients[0].wait_cm_until(|cm, _| cm.phase == CaptainsModePhase::CaptainPick);
    assert_eq!(initial.first_pick, Team::Radiant);
    assert_eq!(initial.radiant_captain, None);
    assert_eq!(initial.dire_captain, None);
    assert_eq!(initial.radiant_reserve_ms, 130_000);
    assert_eq!(initial.dire_reserve_ms, 130_000);
    assert!(initial.phase_left_ms <= 10_000);

    // Map team slots from server's lobby view (unreserved seats alternate Radiant/Dire).
    let radiant_idx: Vec<usize> = clients
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            clients[0]
                .lobby
                .slots
                .iter()
                .any(|s| s.slot == c.slot && s.team == Team::Radiant)
        })
        .map(|(i, _)| i)
        .collect();
    let dire_idx: Vec<usize> = clients
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            clients[0]
                .lobby
                .slots
                .iter()
                .any(|s| s.slot == c.slot && s.team == Team::Dire)
        })
        .map(|(i, _)| i)
        .collect();
    assert_eq!(radiant_idx.len(), 5);
    assert_eq!(dire_idx.len(), 5);

    let rad_cap_idx = radiant_idx[0];
    let rad_other_idx = radiant_idx[1];
    let dire_cap_idx = dire_idx[0];
    let rad_cap_slot = clients[rad_cap_idx].slot;
    let dire_cap_slot = clients[dire_cap_idx].slot;

    // Cross-team captain claim and premature ban must be ignored.
    clients[rad_cap_idx].send(&ClientMsg::SetCaptain {
        slot: dire_cap_slot,
    });
    clients[rad_cap_idx].send(&ClientMsg::CmBan { hero: HeroId(0) });

    // Valid captain claims for both teams transition immediately to BAN1 (step 0).
    clients[rad_cap_idx].send(&ClientMsg::SetCaptain { slot: rad_cap_slot });
    clients[dire_cap_idx].send(&ClientMsg::SetCaptain {
        slot: dire_cap_slot,
    });

    let mut expected_bans = Vec::new();
    let mut expected_rad_picks = Vec::new();
    let mut expected_dire_picks = Vec::new();

    for (step_idx, step_def) in CM_DRAFT_ORDER.iter().enumerate() {
        let expected_phase = step_def.phase(Team::Radiant);
        let state = clients[0].wait_cm_until(|cm, _| cm.phase == expected_phase);
        assert_eq!(state.radiant_captain, Some(rad_cap_slot));
        assert_eq!(state.dire_captain, Some(dire_cap_slot));
        assert_eq!(state.bans, expected_bans);
        assert_eq!(state.radiant_picks, expected_rad_picks);
        assert_eq!(state.dire_picks, expected_dire_picks);

        let active_team = step_def.side.team(Team::Radiant);
        let (cap_idx, wrong_cap_idx) = if active_team == Team::Radiant {
            (rad_cap_idx, dire_cap_idx)
        } else {
            (dire_cap_idx, rad_cap_idx)
        };
        let hero = HeroId(step_idx as u16);

        // Probe server-side rejection of invalid actions at key steps.
        if step_idx == 0 {
            // Non-captain teammate, enemy captain, and wrong action type must all be rejected.
            clients[rad_other_idx].send(&ClientMsg::CmBan { hero: HeroId(50) });
            clients[wrong_cap_idx].send(&ClientMsg::CmBan { hero: HeroId(51) });
            clients[cap_idx].send(&ClientMsg::CmPick { hero: HeroId(52) });
            clients[cap_idx].send(&ClientMsg::PickHero { hero: HeroId(53) });
        } else if step_idx == 1 {
            // Duplicate ban of already-banned hero must be rejected.
            clients[cap_idx].send(&ClientMsg::CmBan { hero: HeroId(0) });
        } else if step_idx == 7 {
            // Pick of already-banned hero and CmBan during Pick phase must be rejected.
            clients[cap_idx].send(&ClientMsg::CmPick { hero: HeroId(0) });
            clients[cap_idx].send(&ClientMsg::CmBan { hero: HeroId(60) });
        }

        match step_def.action {
            DraftAction::Ban(_) => {
                clients[cap_idx].send(&ClientMsg::CmBan { hero });
                expected_bans.push(hero);
            }
            DraftAction::Pick(_) => {
                clients[cap_idx].send(&ClientMsg::CmPick { hero });
                if active_team == Team::Radiant {
                    expected_rad_picks.push(hero);
                } else {
                    expected_dire_picks.push(hero);
                }
            }
        }
    }

    assert_eq!(expected_bans.len(), 14);
    assert_eq!(expected_rad_picks.len(), 5);
    assert_eq!(expected_dire_picks.len(), 5);

    // Wait for HeroAssign phase (CM_PICK).
    let assign_state = clients[0].wait_cm_until(|cm, _| cm.phase == CaptainsModePhase::HeroAssign);
    assert_eq!(assign_state.bans, expected_bans);
    assert_eq!(assign_state.radiant_picks, expected_rad_picks);
    assert_eq!(assign_state.dire_picks, expected_dire_picks);

    // Invalid HeroAssign attempts: banned hero, enemy drafted hero, and undrafted hero.
    clients[radiant_idx[0]].send(&ClientMsg::PickHero {
        hero: expected_bans[0],
    });
    clients[radiant_idx[0]].send(&ClientMsg::PickHero {
        hero: expected_dire_picks[0],
    });
    clients[radiant_idx[0]].send(&ClientMsg::PickHero { hero: HeroId(90) });

    // Valid pick by Radiant seat 0, then duplicate pick attempt by Radiant seat 1.
    clients[radiant_idx[0]].send(&ClientMsg::PickHero {
        hero: expected_rad_picks[0],
    });
    clients[0].wait_cm_until(|_, lobby| {
        lobby
            .slots
            .iter()
            .any(|s| s.slot == rad_cap_slot && s.hero == Some(expected_rad_picks[0]))
    });
    clients[radiant_idx[1]].send(&ClientMsg::PickHero {
        hero: expected_rad_picks[0],
    });

    // Complete remaining 9 valid assignments.
    for (i, &idx) in radiant_idx.iter().enumerate().skip(1) {
        clients[idx].send(&ClientMsg::PickHero {
            hero: expected_rad_picks[i],
        });
    }
    for (i, &idx) in dire_idx.iter().enumerate() {
        clients[idx].send(&ClientMsg::PickHero {
            hero: expected_dire_picks[i],
        });
    }

    // All 10 clients must receive MatchStart with exact drafted heroes.
    let info = clients[0].wait_match_start();
    assert_eq!(info.rules.preset, RulePreset::CaptainsMode);
    assert_eq!(info.picks.len(), 10);
    let banned_set: BTreeSet<HeroId> = expected_bans.iter().copied().collect();
    let rad_set: BTreeSet<HeroId> = expected_rad_picks.iter().copied().collect();
    let dire_set: BTreeSet<HeroId> = expected_dire_picks.iter().copied().collect();
    let mut all_assigned = BTreeSet::new();
    for pick in &info.picks {
        assert!(!banned_set.contains(&pick.hero));
        assert!(all_assigned.insert(pick.hero));
        match pick.team {
            Team::Radiant => assert!(rad_set.contains(&pick.hero)),
            Team::Dire => assert!(dire_set.contains(&pick.hero)),
            other => panic!("unexpected team {other:?}"),
        }
    }
    assert_eq!(all_assigned.len(), 10);

    for client in clients.iter_mut().skip(1) {
        let other = client.wait_match_start();
        assert_eq!(other.picks, info.picks);
    }

    // Step 3 live lockstep ticks across all 10 seats.
    for expected_tick in 1..=3 {
        for client in &mut clients {
            let tick = client.expect_snapshot_and_ack();
            assert_eq!(tick, expected_tick);
        }
    }

    drop(clients);
    assert!(server.join().expect("server thread exited cleanly").is_ok());
}

#[test]
fn captains_mode_timeouts_auto_captain_skip_ban_random_pick_and_auto_assign() {
    let cm_config = CaptainsModeConfig {
        first_pick: Team::Dire,
        intro_ms: 0,
        captain_pick_ms: 60,
        ban_phase1_ms: 40,
        ban_later_ms: 40,
        pick_ms: 40,
        reserve_ms: 40,
        hero_assign_ms: 60,
    };
    let (address, server) = serve_cm(cm_opts(), cm_config);

    let mut clients: Vec<CmClient> = (0..10)
        .map(|i| CmClient::connect(&address, &format!("idle_bot_{i}")))
        .collect();

    // Never send a single CM action: verify server timers drive the whole draft to MatchStart.
    let mut saw_cm_lobby = false;
    let info = loop {
        let msg = clients[0]
            .link
            .recv()
            .expect("recv during timeout draft")
            .expect("server stayed open");
        match msg {
            ServerMsg::LobbyState {
                pick: PickPhase::CaptainsMode(ref cm),
                ..
            } => {
                saw_cm_lobby = true;
                // Ban timeouts skip bans (0 bans added).
                assert!(cm.bans.is_empty(), "timed-out bans must be skipped");
            }
            ServerMsg::MatchStart { info } => break info,
            _ => {}
        }
    };
    assert!(saw_cm_lobby, "must observe PickPhase::CaptainsMode");
    assert_eq!(info.rules.preset, RulePreset::CaptainsMode);
    assert_eq!(info.picks.len(), 10);
    let unique: BTreeSet<HeroId> = info.picks.iter().map(|p| p.hero).collect();
    assert_eq!(unique.len(), 10, "auto-picked CM heroes must be distinct");

    for client in clients.iter_mut().skip(1) {
        let other = client.wait_match_start();
        assert_eq!(other.picks, info.picks);
    }

    for client in &mut clients {
        assert_eq!(client.expect_snapshot_and_ack(), 1);
    }

    drop(clients);
    assert!(server.join().expect("server thread exited cleanly").is_ok());
}
