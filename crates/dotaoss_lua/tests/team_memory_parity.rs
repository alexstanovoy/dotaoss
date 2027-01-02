//! Side-by-side equivalence proof comparing per-seat tracking against shared per-side
//! [`dotaoss_bot_sdk::TeamMemory`] over a real 5v5 Lua script match.

#![expect(clippy::unwrap_used, reason = "integration test assertions")]

mod support;

use std::sync::Arc;

use dotaoss_bot_sdk::{
    BotSession, TeamMemory,
    orders::{Delivery, delivery},
};
use dotaoss_client_sdk::{MatchStatic, SessionOptions, SharedTeamView};
use dotaoss_core::{Catalogue, DOTA_ID, rules_for};
use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam, ModuleBank, SCRIPT_LIMITS};
use dotaoss_proto::{
    Audience, Body, HeroId, Line, OutgoingOrder, Pick, Ping, PingAt, PingKind, RulePreset,
    ServerMsg, SlotId, Team, TickMode, Vec2,
};
use dotaoss_world::{
    LocalMatchKits as _, MatchConfig, OrderDelay,
    local::{LocalMatch, LocalMessage},
};

const MATCH_TICKS: u32 = 3_000;

const HEROES: [(Team, HeroId); 10] = [
    (Team::Radiant, HeroId::LINA),
    (Team::Radiant, HeroId::SVEN),
    (Team::Radiant, HeroId::CRYSTAL_MAIDEN),
    (Team::Radiant, HeroId::SNIPER),
    (Team::Radiant, HeroId::AXE),
    (Team::Dire, HeroId::LION),
    (Team::Dire, HeroId::JUGGERNAUT),
    (Team::Dire, HeroId::SHADOW_FIEND),
    (Team::Dire, HeroId::MIRANA),
    (Team::Dire, HeroId::PUDGE),
];

/// Script that exercises buying, leveling, spell casts, item usage, movement, attacks,
/// deaths, fog transitions, and occasional invalid item-slot uses across all 10 seats.
const PARITY_SCRIPT: &[u8] = b"
local bought = false
local leveled = false
local dropped = false
function Think()
    local bot = GetBot()
    if not bot:IsAlive() then return end
    if not bought then
        bot:ActionImmediate_PurchaseItem('item_branches')
        bot:ActionImmediate_PurchaseItem('item_faerie_fire')
        bought = true
    end
    if not leveled and bot:GetAbilityPoints() > 0 then
        local a0 = bot:GetAbilityInSlot(0)
        if a0 ~= nil and a0:CanAbilityBeUpgraded() then
            bot:ActionImmediate_LevelAbility(a0:GetName())
            leveled = true
        end
    end
    if not dropped and DotaTime() > -75 then
        local branch = bot:GetItemInSlot(0)
        if branch ~= nil then
            bot:Action_DropItem(branch, bot:GetLocation())
            dropped = true
            return
        end
    end
    local enemies = bot:GetNearbyHeroes(1200, true, BOT_MODE_NONE)
    if #enemies > 0 then
        local target = enemies[1]
        local a0 = bot:GetAbilityInSlot(0)
        if a0 ~= nil and a0:IsFullyCastable() then
            local beh = a0:GetBehavior()
            if bit.band(beh, ABILITY_BEHAVIOR_UNIT_TARGET) ~= 0 then
                bot:Action_UseAbilityOnEntity(a0, target)
                return
            elseif bit.band(beh, ABILITY_BEHAVIOR_POINT) ~= 0 then
                bot:Action_UseAbilityOnLocation(a0, target:GetLocation())
                return
            elseif bit.band(beh, ABILITY_BEHAVIOR_NO_TARGET) ~= 0 then
                bot:Action_UseAbility(a0)
                return
            end
        end
        local item = bot:GetItemInSlot(1)
        if item ~= nil and item:IsFullyCastable() and bot:GetHealth() < bot:GetMaxHealth() then
            bot:Action_UseAbility(item)
            return
        end
        bot:Action_AttackUnit(target, false)
        return
    end
    local creeps = bot:GetNearbyLaneCreeps(900, true)
    if #creeps > 0 then
        bot:Action_AttackUnit(creeps[1], false)
        return
    end
    local goal = GetAncient(GetOpposingTeam()):GetLocation()
    if DotaTime() > -45 and math.floor(DotaTime()) % 30 >= 25 then
        goal = GetAncient(GetTeam()):GetLocation()
    end
    bot:Action_AttackMove(goal)
end
";

fn build_team(team: Team, seats: &[BotSeat], random: u64) -> LuaTeam {
    let mut bank = ModuleBank::new(SCRIPT_LIMITS);
    bank.prepare_workshop();
    bank.insert("bot_generic", PARITY_SCRIPT).unwrap();
    let mut lua = LuaTeam::new_with_initialization_fuel(
        team,
        seats,
        Limits::DEFAULT,
        4_000_000,
        Keys {
            hash: [17, 19],
            random,
        },
        false,
    )
    .unwrap();
    lua.set_modules(bank).unwrap();
    lua.load_pack().unwrap();
    lua
}

fn assert_seat_matches_team_memory(
    tick: u32,
    seat: usize,
    session: &BotSession,
    memory: &TeamMemory,
) {
    assert_eq!(
        memory.view(),
        session.current(),
        "view mismatch at tick {tick}, seat {seat}"
    );
    assert_eq!(
        memory.entities(),
        session.entities(),
        "entity tracks mismatch at tick {tick}, seat {seat}"
    );
    assert_eq!(
        memory.missiles(),
        session.missiles(),
        "missile tracks mismatch at tick {tick}, seat {seat}"
    );
    assert_eq!(
        memory.loot(),
        session.loot(),
        "loot tracks mismatch at tick {tick}, seat {seat}"
    );
    assert_eq!(
        memory.recent_events(),
        session.recent_events(),
        "recent events mismatch at tick {tick}, seat {seat}"
    );
    assert_eq!(
        memory.workshop_castability(),
        session.workshop_castability(),
        "workshop castability mismatch at tick {tick}, seat {seat}"
    );
    let mem_lines: Vec<_> = memory.recent_team_lines().collect();
    let seat_lines: Vec<_> = session.recent_team_lines().collect();
    assert_eq!(
        mem_lines, seat_lines,
        "recent team lines mismatch at tick {tick}, seat {seat}"
    );
    for slot_idx in 0..10u8 {
        let slot = SlotId::new(slot_idx).unwrap();
        let mem_body = memory.body_of(slot);
        let seat_body = session.body_of(slot);
        assert_eq!(
            mem_body, seat_body,
            "body_of({slot_idx}) mismatch at tick {tick}, seat {seat}"
        );
        let mem_courier = memory.courier_of(slot);
        let seat_courier = session.courier_of(slot);
        assert_eq!(
            mem_courier, seat_courier,
            "courier_of({slot_idx}) mismatch at tick {tick}, seat {seat}"
        );
        if let Some(id) = seat_body {
            assert_eq!(
                memory.known(id),
                session.known(id),
                "known(hero {id:?}) mismatch at tick {tick}, seat {seat}"
            );
            assert_eq!(
                memory.talents_of(id),
                session.talents_of(id),
                "talents_of({id:?}) mismatch at tick {tick}, seat {seat}"
            );
        }
        if let Some(id) = seat_courier {
            assert_eq!(
                memory.known(id),
                session.known(id),
                "known(courier {id:?}) mismatch at tick {tick}, seat {seat}"
            );
        }
    }
    for track in session.entities() {
        assert_eq!(
            memory.known(track.id),
            session.known(track.id),
            "known(entity {:?}) mismatch at tick {tick}, seat {seat}",
            track.id
        );
        assert_eq!(
            memory.talents_of(track.id),
            session.talents_of(track.id),
            "talents_of(entity {:?}) mismatch at tick {tick}, seat {seat}",
            track.id
        );
    }
}

#[test]
fn shared_team_memory_matches_per_seat_sessions_on_every_tick_of_a_5v5_script_match() {
    let picks: Vec<Pick> = HEROES
        .iter()
        .enumerate()
        .map(|(i, &(team, hero))| Pick {
            slot: SlotId::new(i as u8).unwrap(),
            team,
            hero,
        })
        .collect();
    let config = MatchConfig {
        match_id: 99,
        master_key: [99u8; 32],
        stream: 1,
        picks: picks.clone(),
        map: DOTA_ID,
        rules: rules_for(DOTA_ID, RulePreset::Default),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: true,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (mut local, opening) = LocalMatch::new(&config, &[OrderDelay::NONE]).unwrap();

    let ServerMsg::MatchStart { info } = &opening[0][0] else {
        panic!("expected MatchStart");
    };
    let statics = MatchStatic::new(info).unwrap();
    let mut sessions: Vec<BotSession> = opening
        .into_iter()
        .enumerate()
        .map(|(i, msgs)| {
            let mut s = BotSession::seat(
                Arc::clone(&statics),
                SlotId::new(i as u8).unwrap(),
                Some(HEROES[i].1),
                SessionOptions::default(),
            )
            .unwrap();
            for m in msgs.into_iter().skip(1) {
                s.ingest(m, &mut ()).unwrap();
            }
            s
        })
        .collect();

    // Build two shared TeamMemories seeded with the exact opening tick (once per side).
    let mut team_memories = [
        TeamMemory::new(
            Arc::clone(&statics),
            Some(Team::Radiant),
            SessionOptions::default().forget_after_ticks,
        ),
        TeamMemory::new(
            Arc::clone(&statics),
            Some(Team::Dire),
            SessionOptions::default().forget_after_ticks,
        ),
    ];
    for (side, seat_idx) in [0usize, 5].into_iter().enumerate() {
        let rec = Arc::clone(sessions[seat_idx].current_arc().unwrap());
        let shared = SharedTeamView::new(&statics, rec).unwrap();
        team_memories[side].fold_shared_team_view(&shared).unwrap();
        team_memories[side].sync_workshop_castability(sessions[seat_idx].workshop_castability());
        team_memories[side].sync_recent_team_lines(sessions[seat_idx].recent_team_lines());
    }
    for (seat, session) in sessions.iter().enumerate() {
        assert_seat_matches_team_memory(local.tick(), seat, session, &team_memories[seat / 5]);
    }

    let rad_seats: Vec<BotSeat> = picks[..5]
        .iter()
        .map(|p| BotSeat {
            slot: p.slot,
            hero: p.hero,
        })
        .collect();
    let dire_seats: Vec<BotSeat> = picks[5..]
        .iter()
        .map(|p| BotSeat {
            slot: p.slot,
            hero: p.hero,
        })
        .collect();
    let mut teams = [
        build_team(Team::Radiant, &rad_seats, 1_001),
        build_team(Team::Dire, &dire_seats, 2_002),
    ];

    let mut sent: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); 10];
    let mut comparisons = 0u64;
    let mut saw_orders = 0u64;
    let mut saw_missiles = false;
    let mut saw_loot = false;
    let mut saw_fogged = false;
    let mut saw_death = false;
    let mut saw_pings = false;
    let mut saw_enemy_by_owner = false;

    let ping_line = [Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Regular,
            at: PingAt::Spot(Vec2::from_ints(9_216, 9_216)),
        }),
    }];

    for _ in 0..MATCH_TICKS {
        if local.victor().is_some() {
            break;
        }
        let rad_refs: Vec<&BotSession> = sessions[..5].iter().collect();
        let dire_refs: Vec<&BotSession> = sessions[5..].iter().collect();
        let turns = [
            teams[0].think_team(&rad_refs).unwrap(),
            teams[1].think_team(&dire_refs).unwrap(),
        ];
        for (side, turn) in turns.into_iter().enumerate() {
            assert_eq!(turn.failure_count(), 0, "{:?}", turn.failures);
            for (offset, bot) in turn.bots.into_iter().enumerate() {
                let seat = side * 5 + offset;
                sent[seat].clear();
                for issued in bot.orders {
                    if delivery(&sessions[seat], issued.clone()) == Delivery::Send {
                        let out = support::try_issue(&mut sessions[seat], issued).unwrap();
                        sent[seat].push(out);
                        saw_orders += 1;
                    }
                }
                let _ = sessions[seat].end_turn();
            }
        }

        let order_refs: Vec<&[OutgoingOrder]> = sent.iter().map(Vec::as_slice).collect();
        let lines: [&[Line]; 10] = if local.tick() % 300 == 50 {
            [
                &ping_line[..],
                &[],
                &[],
                &[],
                &[],
                &ping_line[..],
                &[],
                &[],
                &[],
                &[],
            ]
        } else {
            [&[]; 10]
        };
        let step = local.step_shared(&order_refs, &lines).unwrap();
        let tick = local.tick();

        // 1. Fold old per-seat sessions independently (10x).
        for (session, msgs) in sessions.iter_mut().zip(&step.streams) {
            for msg in msgs {
                match msg {
                    LocalMessage::Tick(rec) => {
                        session.ingest_shared_tick(Arc::clone(rec), &mut ()).unwrap();
                    }
                    LocalMessage::Wire(w) => {
                        session.ingest((**w).clone(), &mut ()).unwrap();
                    }
                }
            }
        }

        // 2. Fold new shared TeamMemory ONCE per side (2x).
        for (side, seat_idx) in [0usize, 5].into_iter().enumerate() {
            for msg in &step.streams[seat_idx] {
                if let LocalMessage::Tick(rec) = msg {
                    let shared = SharedTeamView::new(&statics, Arc::clone(rec)).unwrap();
                    team_memories[side].fold_shared_team_view(&shared).unwrap();
                    team_memories[side]
                        .sync_workshop_castability(sessions[seat_idx].workshop_castability());
                    team_memories[side]
                        .sync_recent_team_lines(sessions[seat_idx].recent_team_lines());
                }
            }
        }

        local.recycle_streams(step.streams);

        // 3. Assert EXACT equality across EVERY seat on EVERY tick.
        for (seat, session) in sessions.iter().enumerate() {
            let mem = &team_memories[seat / 5];
            assert_seat_matches_team_memory(tick, seat, session, mem);
            comparisons += 1;
        }

        for mem in &team_memories {
            saw_missiles |= !mem.missiles().is_empty();
            saw_loot |= !mem.loot().is_empty();
            saw_fogged |= mem.entities().iter().any(|t| !t.visible);
            saw_death |= mem.entities().iter().any(|t| t.last_death.is_some());
            saw_pings |= mem.recent_team_lines().next().is_some();
            saw_enemy_by_owner |= mem.enemy_heroes().next().is_some();
        }
    }

    assert_eq!(comparisons, u64::from(MATCH_TICKS) * 10);
    assert!(saw_orders > 500, "real bot orders emitted: {saw_orders}");
    assert!(saw_missiles, "missiles observed during match");
    assert!(saw_loot, "ground loot observed during match");
    assert!(saw_fogged, "fogged tracks observed during match");
    assert!(saw_death, "deaths observed during match");
    assert!(saw_pings, "team pings observed during match");
    assert!(saw_enemy_by_owner, "enemy heroes tracked by owner");
}
