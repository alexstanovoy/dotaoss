use std::collections::BTreeSet;

use dotaoss_bot::BotSession;
use dotaoss_client::{Lobby, MatchStatic, SessionOptions};
use dotaoss_core::{CM_DRAFT_ORDER, CaptainsModeConfig, DOTA_ID, DraftAction};
use dotaoss_lua::{BotSeat, CmAction, Keys, LuaTeam, ModuleBank, SCRIPT_LIMITS};
use dotaoss_proto::{CaptainsModePhase, HeroId, RulePreset, ServerMsg, SlotId, Team};
use dotaoss_server::local::LocalLobby;

const KEYS_RADIANT: Keys = Keys {
    hash: [17, 19],
    random: 101,
};
const KEYS_DIRE: Keys = Keys {
    hash: [23, 29],
    random: 202,
};

const CM_HERO_SELECTION: &[u8] = br#"
local POOL = {
    "npc_dota_hero_antimage",
    "npc_dota_hero_axe",
    "npc_dota_hero_bane",
    "npc_dota_hero_bloodseeker",
    "npc_dota_hero_crystal_maiden",
    "npc_dota_hero_drow_ranger",
    "npc_dota_hero_earthshaker",
    "npc_dota_hero_juggernaut",
    "npc_dota_hero_mirana",
    "npc_dota_hero_nevermore",
    "npc_dota_hero_morphling",
    "npc_dota_hero_phantom_lancer",
    "npc_dota_hero_puck",
    "npc_dota_hero_pudge",
    "npc_dota_hero_razor",
    "npc_dota_hero_sand_king",
    "npc_dota_hero_storm_spirit",
    "npc_dota_hero_sven",
    "npc_dota_hero_tiny",
    "npc_dota_hero_vengefulspirit",
    "npc_dota_hero_windrunner",
    "npc_dota_hero_zuus",
    "npc_dota_hero_kunkka",
    "npc_dota_hero_lina",
    "npc_dota_hero_lion",
    "npc_dota_hero_shadow_shaman",
    "npc_dota_hero_slardar",
    "npc_dota_hero_tidehunter",
    "npc_dota_hero_witch_doctor",
    "npc_dota_hero_lich",
}

local function next_available()
    local mine = GetTeam()
    local enemy = GetOpposingTeam()
    for _, h in ipairs(POOL) do
        if not IsCMBannedHero(h) and not IsCMPickedHero(mine, h) and not IsCMPickedHero(enemy, h) then
            return h
        end
    end
    return nil
end

function Think()
    assert(GetGameMode() == GAMEMODE_CM, "expected GAMEMODE_CM")
    assert(GetGameState() == GAME_STATE_HERO_SELECTION, "expected HERO_SELECTION")
    local ps = GetHeroPickState()
    local team = GetTeam()
    local players = GetTeamPlayers(team)

    if ps == HEROPICK_STATE_CM_CAPTAINPICK then
        assert(not IsInCMBanPhase(), "not ban phase during captain pick")
        assert(not IsInCMPickPhase(), "not pick phase during captain pick")
        assert(GetCMPhaseTimeRemaining() >= 0 and GetCMPhaseTimeRemaining() <= 10.0, "captain timer")
        for _, id in ipairs(players) do
            assert(not IsPlayerInHeroSelectionControl(id), "no control during captain pick")
        end
        if GetCMCaptain() == -1 then
            for _, id in ipairs(players) do
                if IsPlayerBot(id) then
                    SetCMCaptain(id)
                    return
                end
            end
        end
        return
    end

    if ps >= HEROPICK_STATE_CM_BAN1 and ps <= HEROPICK_STATE_CM_BAN14 then
        assert(IsInCMBanPhase(), "must be in ban phase")
        assert(not IsInCMPickPhase(), "must not be in pick phase")
        local cap = GetCMCaptain()
        assert(cap >= 0, "captain must be assigned")
        if IsPlayerBot(cap) and IsPlayerInHeroSelectionControl(cap) then
            assert(GetCMPhaseTimeRemaining() >= 0, "non-negative phase time")
            local hero = next_available()
            assert(hero ~= nil, "available hero for ban")
            CMBanHero(hero)
        end
        return
    end

    if ps >= HEROPICK_STATE_CM_SELECT1 and ps <= HEROPICK_STATE_CM_SELECT10 then
        assert(not IsInCMBanPhase(), "must not be in ban phase")
        assert(IsInCMPickPhase(), "must be in pick phase")
        local cap = GetCMCaptain()
        assert(cap >= 0, "captain must be assigned")
        if IsPlayerBot(cap) and IsPlayerInHeroSelectionControl(cap) then
            local hero = next_available()
            assert(hero ~= nil, "available hero for pick")
            CMPickHero(hero)
        end
        return
    end

    if ps == HEROPICK_STATE_CM_PICK then
        assert(not IsInCMBanPhase(), "not ban phase during CM_PICK")
        assert(not IsInCMPickPhase(), "not pick phase during CM_PICK")
        local remaining = {}
        local taken = {}
        for _, id in ipairs(players) do
            local name = GetSelectedHeroName(id)
            if name ~= "" then
                taken[name] = true
            end
        end
        for _, h in ipairs(POOL) do
            if IsCMPickedHero(team, h) and not taken[h] then
                table.insert(remaining, h)
            end
        end
        local idx = 1
        for _, id in ipairs(players) do
            if IsPlayerBot(id) and IsPlayerInHeroSelectionControl(id) and GetSelectedHeroName(id) == "" then
                local hero = remaining[idx]
                if hero ~= nil then
                    SelectHero(id, hero)
                    idx = idx + 1
                end
            end
        end
    end
end

function UpdateLaneAssignments()
    assert(GetGameMode() == GAMEMODE_CM, "gameplay mode must remain GAMEMODE_CM")
    assert(GetCMCaptain() >= 0, "captain must remain readable in gameplay")
    assert(GetHeroPickState() == HEROPICK_STATE_NONE, "pick state must be NONE in gameplay")
    assert(not IsInCMBanPhase() and not IsInCMPickPhase(), "CM phases inactive in gameplay")
    return {LANE_TOP, LANE_MID, LANE_BOT, LANE_TOP, LANE_BOT}
end
"#;

fn observed(msg: &ServerMsg) -> Lobby {
    let mut lobby = Lobby::default();
    lobby.observe(msg);
    lobby
}

fn make_cm_pack(hero_selection: &[u8]) -> ModuleBank {
    let mut bank = ModuleBank::new(SCRIPT_LIMITS);
    bank.prepare_workshop();
    bank.insert("hero_selection", hero_selection)
        .expect("insert hero_selection");
    bank.insert("bot_generic", b"function Think() end")
        .expect("insert bot_generic");
    bank
}

fn make_team(team: Team, slots: &[SlotId], keys: Keys, pack: ModuleBank) -> LuaTeam {
    let seats: Vec<BotSeat> = slots
        .iter()
        .map(|&slot| BotSeat {
            slot,
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut lua = LuaTeam::new(team, &seats, SCRIPT_LIMITS, keys).expect("create LuaTeam");
    lua.set_modules(pack).expect("set modules");
    lua.load_pack().expect("load pack");
    lua
}

fn apply_cm_actions(
    lobby: &mut LocalLobby,
    team: Team,
    sender_fallback: SlotId,
    actions: &[CmAction],
) -> bool {
    let captain = lobby.cm_draft().and_then(|d| d.captain(team));
    let mut acted = false;
    for &action in actions {
        match action {
            CmAction::SetCaptain { slot } => {
                acted |= lobby.cm_set_captain(sender_fallback, slot);
            }
            CmAction::Ban { hero } => {
                if let Some(cap) = captain {
                    acted |= lobby.cm_ban(cap, hero);
                }
            }
            CmAction::Pick { hero } => {
                if let Some(cap) = captain {
                    acted |= lobby.cm_pick(cap, hero);
                }
            }
        }
    }
    acted
}

#[test]
fn lua_captains_mode_full_draft_exercises_all_742a_apis_and_enters_live_match() {
    let mut lobby =
        LocalLobby::with_cm_config(DOTA_ID, 42, CaptainsModeConfig::standard(Team::Radiant))
            .expect("CM LocalLobby");

    let radiant_slots: Vec<SlotId> = (0..5).map(SlotId).collect();
    let dire_slots: Vec<SlotId> = (5..10).map(SlotId).collect();
    let mut radiant = make_team(
        Team::Radiant,
        &radiant_slots,
        KEYS_RADIANT,
        make_cm_pack(CM_HERO_SELECTION),
    );
    let mut dire = make_team(
        Team::Dire,
        &dire_slots,
        KEYS_DIRE,
        make_cm_pack(CM_HERO_SELECTION),
    );

    let mut observed_states = BTreeSet::new();
    let mut tick = 1u32;

    for _ in 0..200 {
        if lobby.cm_is_complete() {
            break;
        }
        let mut acted = false;
        for (team, slots, lua) in [
            (Team::Radiant, &radiant_slots, &mut radiant),
            (Team::Dire, &dire_slots, &mut dire),
        ] {
            if lobby.cm_is_complete() {
                break;
            }
            let msg = lobby.state(tick * 100);
            let public = observed(&msg);
            if let Some(cm) = public.cm_state() {
                observed_states.insert(dotaoss_core::cm_heropick_state(cm.phase));
            }
            lua.update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
                .expect("update selection lobby");
            let turn = lua.select_heroes(tick).expect("select_heroes");
            assert!(
                turn.failures.is_empty(),
                "unexpected CM Lua failure on {team:?}: {:?}",
                turn.failures
            );
            tick += 1;
            let actions = lua.take_cm_actions();
            acted |= apply_cm_actions(&mut lobby, team, slots[0], &actions);
            if public
                .cm_state()
                .is_some_and(|cm| cm.phase == CaptainsModePhase::HeroAssign)
            {
                for seat in &turn.seats {
                    if public
                        .slots
                        .iter()
                        .any(|r| r.slot == seat.slot && r.hero.is_none())
                    {
                        acted |= lobby.pick_and_ready(seat.slot, seat.hero);
                    }
                }
            }
        }
        if !acted {
            lobby.advance_cm(500);
        }
    }

    assert!(lobby.cm_is_complete(), "CM draft must complete");

    // Verify all 26 distinct heropick states (6 = CAPTAINPICK, 7..=20 = BAN1..14, 21..=30 = SELECT1..10, 31 = CM_PICK).
    for expected in 6u8..=31 {
        assert!(
            observed_states.contains(&expected),
            "missing HEROPICK_STATE {expected} in observed states {observed_states:?}"
        );
    }

    let draft = lobby.cm_draft().expect("cm draft");
    assert_eq!(draft.captain(Team::Radiant), Some(SlotId(0)));
    assert_eq!(draft.captain(Team::Dire), Some(SlotId(5)));
    assert_eq!(draft.bans().len(), 14);
    assert_eq!(draft.team_picks(Team::Radiant).len(), 5);
    assert_eq!(draft.team_picks(Team::Dire).len(), 5);

    let rad_pool: BTreeSet<HeroId> = draft.team_picks(Team::Radiant).iter().copied().collect();
    let dire_pool: BTreeSet<HeroId> = draft.team_picks(Team::Dire).iter().copied().collect();
    let bans: BTreeSet<HeroId> = draft.bans().iter().copied().collect();
    assert!(rad_pool.is_disjoint(&dire_pool));
    assert!(rad_pool.is_disjoint(&bans));
    assert!(dire_pool.is_disjoint(&bans));

    // Transition into live match and run 10 simulation ticks verifying gameplay CM hooks (`UpdateLaneAssignments`).
    let (mut game, streams) = lobby.start().expect("start CM local match");
    let info = match streams[0][0].as_wire().expect("wire opening") {
        ServerMsg::MatchStart { info } => info.clone(),
        other => panic!("expected MatchStart, got {other:?}"),
    };
    let statics = MatchStatic::new(&info).expect("statics");
    let mut sessions: Vec<BotSession> = streams
        .into_iter()
        .enumerate()
        .map(|(i, stream)| {
            let mut session = BotSession::seat(
                statics.clone(),
                SlotId(i as u8),
                None,
                SessionOptions::default(),
            )
            .expect("seat session");
            for msg in stream.into_iter().skip(1) {
                let wire = match msg {
                    dotaoss_server::local::LocalMessage::Wire(wire) => *wire,
                    dotaoss_server::local::LocalMessage::Snapshot(view) => ServerMsg::Snapshot {
                        view: (*view).clone(),
                    },
                    dotaoss_server::local::LocalMessage::Events { tick, events } => {
                        ServerMsg::Events { tick, events }
                    }
                };
                session.ingest(wire, &mut ()).expect("ingest opening");
            }
            session
        })
        .collect();

    assert_eq!(
        sessions[0].statics().metadata().rules.preset,
        RulePreset::CaptainsMode
    );

    for _ in 0..10 {
        let rad_turn = radiant.think(&sessions[0]).expect("radiant gameplay think");
        let dire_turn = dire.think(&sessions[5]).expect("dire gameplay think");
        assert!(
            rad_turn.failures.is_empty(),
            "radiant gameplay failures: {:?}",
            rad_turn.failures
        );
        assert!(
            dire_turn.failures.is_empty(),
            "dire gameplay failures: {:?}",
            dire_turn.failures
        );
        let step = game.step(&[&[][..]; 10]).expect("step CM world");
        for (session, msgs) in sessions.iter_mut().zip(step) {
            for msg in msgs {
                session.ingest(msg, &mut ()).expect("ingest tick");
            }
        }
    }
}

#[test]
fn lua_captains_mode_mixed_human_and_bot_team_respects_human_captain_and_assigns_remaining_bots() {
    // Scenario A: Human is Radiant slot 0 and claims captain; Radiant Lua controls bots in slots 1..5.
    let mut lobby =
        LocalLobby::with_cm_config(DOTA_ID, 77, CaptainsModeConfig::standard(Team::Radiant))
            .expect("mixed CM LocalLobby");

    let radiant_bot_slots: Vec<SlotId> = (1..5).map(SlotId).collect();
    let dire_bot_slots: Vec<SlotId> = (5..10).map(SlotId).collect();
    let mut radiant_bots = make_team(
        Team::Radiant,
        &radiant_bot_slots,
        KEYS_RADIANT,
        make_cm_pack(CM_HERO_SELECTION),
    );
    let mut dire_bots = make_team(
        Team::Dire,
        &dire_bot_slots,
        KEYS_DIRE,
        make_cm_pack(CM_HERO_SELECTION),
    );

    // Human claims captain for Radiant slot 0.
    assert!(lobby.cm_set_captain(SlotId(0), SlotId(0)));

    let mut human_hero_cursor = 50u16;
    let mut human_assigned = false;

    for tick in 1u32..=200 {
        if lobby.cm_is_complete() {
            break;
        }
        let mut acted = false;
        let state = lobby.state(tick * 100);
        let public = observed(&state);

        // Radiant bots tick first — MUST NOT emit any captain/ban/pick actions while human is captain!
        radiant_bots
            .update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
            .expect("radiant update");
        let rad_turn = radiant_bots.select_heroes(tick).expect("radiant select");
        assert!(rad_turn.failures.is_empty(), "{:?}", rad_turn.failures);
        let rad_actions = radiant_bots.take_cm_actions();
        assert!(
            rad_actions.is_empty(),
            "bots must NOT emit captain/ban/pick actions when human is captain: {rad_actions:?}"
        );

        // Human acts on Radiant's turn.
        if let Some(cm) = public.cm_state() {
            match cm.phase {
                CaptainsModePhase::Ban {
                    team: Team::Radiant,
                    ..
                } => {
                    while !lobby.cm_ban(SlotId(0), HeroId(human_hero_cursor)) {
                        human_hero_cursor += 1;
                    }
                    human_hero_cursor += 1;
                    acted = true;
                }
                CaptainsModePhase::Pick {
                    team: Team::Radiant,
                    ..
                } => {
                    while !lobby.cm_pick(SlotId(0), HeroId(human_hero_cursor)) {
                        human_hero_cursor += 1;
                    }
                    human_hero_cursor += 1;
                    acted = true;
                }
                CaptainsModePhase::HeroAssign => {
                    if !human_assigned {
                        let human_hero = cm.radiant_picks[0];
                        assert!(lobby.pick_and_ready(SlotId(0), human_hero));
                        human_assigned = true;
                        acted = true;
                    } else {
                        for seat in &rad_turn.seats {
                            if public
                                .slots
                                .iter()
                                .any(|r| r.slot == seat.slot && r.hero.is_none())
                            {
                                acted |= lobby.pick_and_ready(seat.slot, seat.hero);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // Dire bots act autonomously on Dire's turn.
        if !lobby.cm_is_complete() {
            let state = lobby.state(tick * 100);
            let public = observed(&state);
            dire_bots
                .update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
                .expect("dire update");
            let dire_turn = dire_bots.select_heroes(tick).expect("dire select");
            assert!(dire_turn.failures.is_empty(), "{:?}", dire_turn.failures);
            let dire_actions = dire_bots.take_cm_actions();
            acted |= apply_cm_actions(&mut lobby, Team::Dire, SlotId(5), &dire_actions);
            if public
                .cm_state()
                .is_some_and(|cm| cm.phase == CaptainsModePhase::HeroAssign)
            {
                for seat in &dire_turn.seats {
                    if public
                        .slots
                        .iter()
                        .any(|r| r.slot == seat.slot && r.hero.is_none())
                    {
                        acted |= lobby.pick_and_ready(seat.slot, seat.hero);
                    }
                }
            }
        }

        if !acted {
            lobby.advance_cm(500);
        }
    }

    assert!(
        lobby.cm_is_complete(),
        "mixed human+bot CM draft must complete"
    );
    let (_, streams) = lobby.start().expect("start mixed CM match");
    assert_eq!(streams.len(), 10);

    // Scenario B: Human on Radiant slot 4 stays silent -> 10s captain timeout auto-assigns bot slot 0 as captain,
    // bots draft all bans & picks and assign slots 0..4, and 60s HeroAssign timeout auto-assigns human slot 4.
    let mut lobby_b =
        LocalLobby::with_cm_config(DOTA_ID, 88, CaptainsModeConfig::standard(Team::Dire))
            .expect("mixed timeout CM LocalLobby");

    let rad_bots_b_slots: Vec<SlotId> = (0..4).map(SlotId).collect();
    let mut rad_bots_b = make_team(
        Team::Radiant,
        &rad_bots_b_slots,
        KEYS_RADIANT,
        make_cm_pack(CM_HERO_SELECTION),
    );
    let mut dire_bots_b = make_team(
        Team::Dire,
        &dire_bot_slots,
        KEYS_DIRE,
        make_cm_pack(CM_HERO_SELECTION),
    );

    // Advance past 10s captain timeout with silent human -> server auto-assigns slot 0 (bot!) & slot 5.
    assert!(lobby_b.advance_cm(10_000));
    assert_eq!(
        lobby_b.cm_draft().unwrap().captain(Team::Radiant),
        Some(SlotId(0))
    );

    let mut tick_b = 1u32;
    for _ in 0..400 {
        if lobby_b.cm_is_complete() {
            break;
        }
        let mut acted = false;
        for (team, slots, lua) in [
            (Team::Radiant, &rad_bots_b_slots, &mut rad_bots_b),
            (Team::Dire, &dire_bot_slots, &mut dire_bots_b),
        ] {
            if lobby_b.cm_is_complete() {
                break;
            }
            let state = lobby_b.state(tick_b * 100);
            let public = observed(&state);
            lua.update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
                .expect("update B");
            let turn = lua.select_heroes(tick_b).expect("select B");
            assert!(turn.failures.is_empty(), "{:?}", turn.failures);
            tick_b += 1;
            let actions = lua.take_cm_actions();
            acted |= apply_cm_actions(&mut lobby_b, team, slots[0], &actions);
            if public
                .cm_state()
                .is_some_and(|cm| cm.phase == CaptainsModePhase::HeroAssign)
            {
                for seat in &turn.seats {
                    if public
                        .slots
                        .iter()
                        .any(|r| r.slot == seat.slot && r.hero.is_none())
                    {
                        acted |= lobby_b.pick_and_ready(seat.slot, seat.hero);
                    }
                }
            }
        }
        if !acted {
            lobby_b.advance_cm(500);
        }
    }

    assert!(
        lobby_b.cm_is_complete(),
        "mixed draft with silent human must auto-assign the final hero and complete"
    );
    let (_, streams_b) = lobby_b.start().expect("start mixed timeout CM match");
    assert_eq!(streams_b.len(), 10);
}

#[test]
fn lua_captains_mode_rejects_invalid_lua_calls_without_crashing() {
    let abusive_script = br#"
        function Think()
            local ps = GetHeroPickState()
            if ps == HEROPICK_STATE_CM_CAPTAINPICK then
                -- Attempt to set an enemy player as captain (must be ignored).
                SetCMCaptain(5)
                -- Premature ban/pick/select (must all be ignored).
                CMBanHero("npc_dota_hero_axe")
                CMPickHero("npc_dota_hero_lina")
                SelectHero(0, "npc_dota_hero_pudge")
            elseif ps >= HEROPICK_STATE_CM_BAN1 and ps <= HEROPICK_STATE_CM_BAN14 then
                -- Unknown hero, wrong action type, and direct SelectHero must all be ignored cleanly.
                CMBanHero("npc_dota_hero_nonexistent")
                CMPickHero("npc_dota_hero_axe")
                SelectHero(0, "npc_dota_hero_axe")
            elseif ps == HEROPICK_STATE_CM_PICK then
                -- Attempt to select a banned hero or enemy hero (must be ignored).
                SelectHero(0, "npc_dota_hero_antimage")
            end
        end
    "#;
    let mut lobby =
        LocalLobby::with_cm_config(DOTA_ID, 99, CaptainsModeConfig::standard(Team::Radiant))
            .expect("abusive CM LocalLobby");
    let radiant_slots: Vec<SlotId> = (0..5).map(SlotId).collect();
    let mut radiant = make_team(
        Team::Radiant,
        &radiant_slots,
        KEYS_RADIANT,
        make_cm_pack(abusive_script),
    );

    // CaptainPick: enemy SetCMCaptain + premature ban/pick/select emit zero actions and zero errors.
    let public = observed(&lobby.state(0));
    radiant
        .update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
        .unwrap();
    let turn = radiant.select_heroes(1).unwrap();
    assert!(turn.failures.is_empty());
    assert!(radiant.take_cm_actions().is_empty());

    // Advance into BAN1 with Radiant slot 0 as captain.
    assert!(lobby.cm_set_captain(SlotId(0), SlotId(0)));
    assert!(lobby.cm_set_captain(SlotId(5), SlotId(5)));
    let public = observed(&lobby.state(100));
    radiant
        .update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
        .unwrap();
    let turn = radiant.select_heroes(2).unwrap();
    assert!(turn.failures.is_empty());
    assert!(radiant.take_cm_actions().is_empty());

    // Complete the 24 draft steps externally (banning Anti-Mage as BAN1), enter HeroAssign.
    for (i, step) in CM_DRAFT_ORDER.iter().enumerate() {
        let team = step.side.team(Team::Radiant);
        let cap = if team == Team::Radiant {
            SlotId(0)
        } else {
            SlotId(5)
        };
        let hero = HeroId(i as u16); // HeroId(0) == Anti-Mage (banned!)
        match step.action {
            DraftAction::Ban(_) => assert!(lobby.cm_ban(cap, hero)),
            DraftAction::Pick(_) => assert!(lobby.cm_pick(cap, hero)),
        }
    }
    let public = observed(&lobby.state(200));
    assert_eq!(
        public.cm_state().unwrap().phase,
        CaptainsModePhase::HeroAssign
    );
    radiant
        .update_selection_lobby(DOTA_ID, RulePreset::CaptainsMode, &public)
        .unwrap();
    let turn = radiant.select_heroes(3).unwrap();
    assert!(turn.failures.is_empty());
    // Selecting banned Anti-Mage must not have been accepted as slot 0's pick.
    assert_ne!(turn.seats[0].hero, HeroId(0));
}

#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[test]
fn live_tcp_prepare_team_lobby_completes_captains_mode_draft_and_plays_match() {
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use dotaoss_client::{Net, Seated, Transport, greet};
    use dotaoss_lua::native::{HeroSelection, NativeConfig, prepare_team_lobby};
    use dotaoss_proto::{ClientMsg, Role, TickMode};
    use dotaoss_server::{
        game_loop::{DEFAULT_SPECTATORS_PER_SEAT, ServerOpts, run_captains_mode_with_config},
        net::DEFAULT_MESSAGES_PER_SEC,
        outside::Outside,
        spectators::Spectators,
    };

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind port");
    let address = listener.local_addr().expect("addr").to_string();

    let opts = ServerOpts {
        pick_time: Duration::from_secs(dotaoss_core::rules::PICK_SECS),
        pick_penalty_time: Duration::from_secs(dotaoss_core::rules::PICK_PENALTY_SECS),
        tactical_time: Duration::ZERO,
        same_heroes: false,
        chat: dotaoss_server::chat::ChatOpts::DEFAULT,
        mode: TickMode::Lockstep,
        tick_rate: 30,
        players: 10,
        replay: None,
        replay_max_bytes: None,
        meta: None,
        seed: Some(1234),
        match_id: None,
        reserved: Vec::new(),
        referee_key: None,
        start_after: None,
        max_connections: None,
        map: DOTA_ID,
        rules: RulePreset::CaptainsMode,
        cheats: false,
        lobby_cheats: false,
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: true,
        objectives: None,
        runes: None,
        dummy_seat: false,
        seated_start: false,
        ack_timeout_ticks: 150,
        idle_timeout: None,
        order_delays: Vec::new(),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        max_spectators_per_seat: DEFAULT_SPECTATORS_PER_SEAT,
        spectators: Spectators::Off,
        heroes: None,
        abandon_unjoined: false,
        empty_after: Some(Duration::from_millis(200)),
    };

    let cm_cfg = CaptainsModeConfig::standard(Team::Radiant);
    let server = thread::spawn(move || {
        run_captains_mode_with_config(listener, opts, cm_cfg, Outside::default())
    });

    // Connect 10 bots; unreserved seats alternate even = Radiant, odd = Dire.
    let mut radiant_conns: Vec<(Net, Seated)> = Vec::new();
    let mut dire_conns: Vec<(Net, Seated)> = Vec::new();
    for i in 0..10 {
        let mut net = Net::connect(&address).expect("connect net");
        let lobby = greet(&mut net, Role::Bot, &format!("tcp_cm_{i}"), None).expect("greet");
        let seated = lobby.seated().expect("seated");
        if seated.slot.0.is_multiple_of(2) {
            radiant_conns.push((net, seated));
        } else {
            dire_conns.push((net, seated));
        }
    }
    assert_eq!(radiant_conns.len(), 5);
    assert_eq!(dire_conns.len(), 5);

    let rad_seats: Vec<BotSeat> = radiant_conns
        .iter()
        .map(|(_, s)| BotSeat {
            slot: s.slot,
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let dire_seats: Vec<BotSeat> = dire_conns
        .iter()
        .map(|(_, s)| BotSeat {
            slot: s.slot,
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();

    let rad_config = NativeConfig::new(Team::Radiant, rad_seats, KEYS_RADIANT);
    let mut dire_config = NativeConfig::new(Team::Dire, dire_seats, KEYS_DIRE);
    dire_config.hero_selection = HeroSelection::Fixed;

    let rad_pack = make_cm_pack(CM_HERO_SELECTION);
    let dire_pack = make_cm_pack(b"function Think() end");

    // Run both teams through `prepare_team_lobby` concurrently (Radiant scripted, Dire Fixed fallback).
    let rad_handle = thread::spawn(move || {
        prepare_team_lobby(
            rad_config,
            rad_pack,
            radiant_conns,
            Some(DOTA_ID),
            Some(RulePreset::CaptainsMode),
        )
    });
    let dire_handle = thread::spawn(move || {
        prepare_team_lobby(
            dire_config,
            dire_pack,
            dire_conns,
            Some(DOTA_ID),
            Some(RulePreset::CaptainsMode),
        )
    });

    let (mut rad_links, mut rad_worker) = rad_handle.join().unwrap().expect("radiant lobby");
    let (mut dire_links, mut dire_worker) = dire_handle.join().unwrap().expect("dire lobby");

    let all_heroes: BTreeSet<HeroId> = rad_worker
        .seats()
        .iter()
        .chain(dire_worker.seats())
        .map(|s| s.hero)
        .collect();
    assert_eq!(all_heroes.len(), 10, "all 10 drafted heroes must be unique");

    // Read MatchStart from link[0] on each team, open ClientSessions, and play 3 live ticks over TCP!
    let open_sessions = |links: &mut [(dotaoss_lua::native::LobbyLink, Seated)]| {
        links
            .iter_mut()
            .map(|(link, seated)| {
                loop {
                    let msg = link.recv().expect("recv opening").expect("open");
                    if let ServerMsg::MatchStart { info } = msg {
                        assert_eq!(info.rules.preset, RulePreset::CaptainsMode);
                        return BotSession::start(seated, &info, SessionOptions::default())
                            .expect("start session");
                    }
                }
            })
            .collect::<Vec<_>>()
    };
    let mut rad_sessions = open_sessions(&mut rad_links);
    let mut dire_sessions = open_sessions(&mut dire_links);

    for expected_tick in 1..=3 {
        for (links, sessions, worker) in [
            (&mut rad_links, &mut rad_sessions, &mut rad_worker),
            (&mut dire_links, &mut dire_sessions, &mut dire_worker),
        ] {
            for ((link, _), session) in links.iter_mut().zip(sessions.iter_mut()) {
                loop {
                    let msg = link.recv().expect("recv").expect("open");
                    let is_snap = matches!(msg, ServerMsg::Snapshot { .. });
                    session.ingest(msg, &mut ()).expect("ingest");
                    if is_snap {
                        let tick = session.current().unwrap().tick;
                        assert_eq!(tick, expected_tick);
                        link.send(&ClientMsg::Ack { tick }).expect("ack");
                        break;
                    }
                }
            }
            let turn = worker.think(&sessions[0]).expect("worker think");
            assert!(
                turn.failures.is_empty(),
                "gameplay failures: {:?}",
                turn.failures
            );
        }
    }

    drop(rad_links);
    drop(dire_links);
    drop(rad_worker);
    drop(dire_worker);
    assert!(server.join().expect("server thread exited cleanly").is_ok());
}
