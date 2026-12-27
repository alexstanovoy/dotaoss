use std::net::TcpListener;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::Duration;

use dotaoss_client_sdk::{Ingested, Net, Seat, Transport, greet};
use dotaoss_lua::{
    BotSeat, ModuleBank, SCRIPT_LIMITS,
    native::{NativeConfig, prepare_team_lobby},
};
use dotaoss_proto::{HeroId, MapId, Role, SeatKey, Team, TickMode};
use dotaoss_server::{
    chat::ChatOpts,
    game_loop::{DEFAULT_SPECTATORS_PER_SEAT, ServerOpts, run_with},
    lobby::{ReservedSeat, VersionSource},
    net::DEFAULT_MESSAGES_PER_SEC,
    outside::{Outside, StopRequest, TimeLimit},
    spectators::Spectators,
};

fn reservations() -> Vec<ReservedSeat> {
    (0..10)
        .map(|index| ReservedSeat {
            key: SeatKey::from_hex(&format!("{:064x}", index + 1)).unwrap(),
            team: if index % 2 == 0 {
                Team::Radiant
            } else {
                Team::Dire
            },
            name: format!("draft-{index}"),
            kind: Some(Role::Bot),
            version: VersionSource::default(),
        })
        .collect()
}

fn server_options(reserved: Vec<ReservedSeat>) -> ServerOpts {
    ServerOpts {
        mode: TickMode::Lockstep,
        tick_rate: 30,
        players: 10,
        map: MapId(0),
        rules: dotaoss_proto::RulePreset::Default,
        replay: None,
        replay_max_bytes: None,
        meta: None,
        seed: Some(11),
        match_id: None,
        reserved,
        referee_key: None,
        start_after: None,
        max_connections: None,
        cheats: false,
        lobby_cheats: false,
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        objectives: None,
        runes: None,
        dummy_seat: false,
        seated_start: false,
        ack_timeout_ticks: 30,
        idle_timeout: None,
        order_delays: Vec::new(),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        max_spectators_per_seat: DEFAULT_SPECTATORS_PER_SEAT,
        spectators: Spectators::Off,
        heroes: None,
        abandon_unjoined: false,
        empty_after: Some(Duration::ZERO),
        pick_time: dotaoss_dev_features::hang_guard(),
        pick_penalty_time: Duration::from_secs(5),
        tactical_time: Duration::ZERO,
        same_heroes: false,
        ability_draft: false,
        chat: ChatOpts::DEFAULT,
    }
}

fn preferences() -> Vec<HeroId> {
    dotaoss_core::HEROES
        .iter()
        .rev()
        .take(10)
        .map(|hero| hero.id)
        .collect()
}

fn pack() -> ModuleBank {
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    let names: Vec<_> = preferences()
        .iter()
        .map(|&hero| format!("{:?}", dotaoss_core::hero_def(hero).unwrap().key))
        .collect();
    let draft = format!(
        r#"
        local preferred = {{{}}}
        local calls = 0
        function Think()
            local ours, theirs = GetTeamPlayers(GetTeam()), GetTeamPlayers(GetOpposingTeam())
            local used = {{}}
            local opposingPick = false
            for _,id in ipairs(theirs) do
                assert(not IsPlayerBot(id))
                local hero = GetSelectedHeroName(id)
                if hero ~= '' then used[hero] = true; opposingPick = true end
            end
            local ownPick = false
            for _,id in ipairs(ours) do
                local hero = GetSelectedHeroName(id)
                if hero ~= '' then used[hero] = true; ownPick = true end
            end
            for _,id in ipairs(ours) do
                if IsPlayerInHeroSelectionControl(id) and (not ownPick or opposingPick) then
                    for _,hero in ipairs(preferred) do
                        if not used[hero] then
                            SelectHero(id, hero)
                            return
                        end
                    end
                end
            end
        end
        function UpdateLaneAssignments()
            calls = calls + 1
            assert(calls == 1)
            return {{LANE_TOP, LANE_TOP, LANE_TOP, LANE_TOP, LANE_TOP}}
        end
    "#,
        names.join(",")
    );
    modules.insert("hero_selection", draft.as_bytes()).unwrap();
    for hero in preferences() {
        let name = dotaoss_core::hero_def(hero).unwrap().key;
        let short = name.strip_prefix("npc_dota_hero_").unwrap();
        let source = format!(
            "function Think() local bot = GetBot() assert(bot:GetUnitName() == {name:?} and bot:GetAssignedLane() == LANE_TOP) bot:Action_MoveToLocation(Vector(0, 0, 0)) end"
        );
        modules
            .insert(&format!("bot_{short}"), source.as_bytes())
            .unwrap();
    }
    modules
}

fn first_team_turn(address: &str, side: Team, reservations: &[ReservedSeat]) -> Vec<HeroId> {
    let connections: Vec<_> = reservations
        .iter()
        .rev()
        .filter(|row| row.team == side)
        .map(|row| {
            let mut link = Net::connect(address).unwrap();
            let lobby = greet(&mut link, Role::Bot, &row.name, Some(row.key)).unwrap();
            (link, lobby.seated().unwrap())
        })
        .collect();
    let seats = connections
        .iter()
        .map(|(_, seat)| BotSeat {
            slot: seat.slot,
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut config = NativeConfig::new(side, seats, crate::support::DEFAULT_KEYS);
    config.deterministic = true;
    let (mut links, mut worker) = prepare_team_lobby(
        config,
        pack(),
        connections,
        Some(MapId(0)),
        Some(dotaoss_proto::RulePreset::Default),
    )
    .expect("both teams draft before the server deadline");
    assert!(
        worker
            .seats()
            .windows(2)
            .all(|pair| pair[0].slot.index() < pair[1].slot.index())
    );
    let (link, seated) = &mut links[0];
    let mut seat = Seat::new(*seated, Default::default());
    for _ in 0..128 {
        let msg = link.recv().unwrap().expect("first complete tick");
        if matches!(seat.ingest(msg, &mut ()).unwrap(), Ingested::Tick { .. }) {
            let session = dotaoss_bot_sdk::BotSession::new(seat.session().unwrap().clone());
            let turn = worker.think(&session).unwrap();
            crate::support::assert_ran_clean(&turn);
            assert_eq!(turn.bots.len(), 5);
            assert!(turn.bots.iter().all(|bot| bot.orders.len() == 1));
            return worker.seats().iter().map(|seat| seat.hero).collect();
        }
    }
    panic!("no complete first tick");
}

#[test]
fn two_live_packs_with_overlapping_preferences_draft_ten_distinct_heroes() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let reservations = reservations();
    let opts = server_options(reservations.clone());
    let stop = Arc::new(AtomicBool::new(false));
    let outside = Outside::new(
        TimeLimit::new(dotaoss_dev_features::hang_guard(), Duration::ZERO),
        StopRequest::on(stop.clone()),
    );
    let server = thread::spawn(move || run_with(listener, opts, outside));
    let mut selected = thread::scope(|scope| {
        let run = |side| first_team_turn(&address, side, &reservations);
        let radiant = scope.spawn(move || run(Team::Radiant));
        let dire = scope.spawn(move || run(Team::Dire));
        [radiant.join().unwrap(), dire.join().unwrap()].concat()
    });
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap().unwrap();
    selected.sort_unstable();
    let mut wanted = preferences();
    wanted.sort_unstable();
    assert_eq!(selected, wanted);
}
