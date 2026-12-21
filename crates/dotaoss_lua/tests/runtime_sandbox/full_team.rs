use std::io::Cursor;

use dotaoss_bot_sdk::BotSession;
use dotaoss_client::{IssuedOrder, Lobby, MatchStatic, ReplayPlayer};
use dotaoss_lua::{
    BotSeat, Keys, ModuleBank, SCRIPT_LIMITS, TeamTurn,
    native::{NativeConfig, NativeTeam, refeed_team},
};
use dotaoss_proto::{
    AbilityId, EventKind, HeroId, ItemId, LobbySlot, MapId, Order, REPLAY_PREAMBLE_MAGIC,
    ReplayRecord, Role, ServerMsg, SlotId, Team, encode_preamble,
};

const MAP: MapId = MapId(0);
const KEYS: Keys = crate::support::DEFAULT_KEYS;
const LAST_FRAME: usize = 40;

fn roster() -> [(Team, HeroId); 10] {
    let mut other = dotaoss_core::HEROES
        .iter()
        .filter(|hero| hero.id != HeroId::SHADOW_FIEND);
    std::array::from_fn(|index| {
        let side = [Team::Radiant, Team::Dire][index % 2];
        let hero = if index == 0 {
            HeroId::SHADOW_FIEND
        } else {
            other.next().unwrap().id
        };
        (side, hero)
    })
}

fn config(roster: &[(Team, HeroId); 10], side: Team) -> NativeConfig {
    let mut config = NativeConfig::new(
        side,
        roster
            .iter()
            .enumerate()
            .filter(|(_, (team, _))| *team == side)
            .map(|(slot, _)| BotSeat {
                slot: SlotId::new(slot as u8).expect("slot"),
                hero: HeroId::SHADOW_FIEND,
            })
            .collect(),
        KEYS,
    );
    config.deterministic = true;
    config.selection_lobby = Some((
        MAP,
        dotaoss_proto::RulePreset::Default,
        Lobby {
            slots: roster
                .iter()
                .enumerate()
                .rev()
                .map(|(slot, &(team, _))| LobbySlot {
                    slot: SlotId::new(slot as u8).expect("slot"),
                    team,
                    name: String::new(),
                    role: Some(Role::Bot),
                    hero: None,
                    ready: false,
                })
                .collect(),
            heroes: dotaoss_core::HEROES.iter().map(|hero| hero.id).collect(),
            same_heroes: false,
            ..Lobby::default()
        },
    ));
    config
}

fn put(bank: &mut ModuleBank, name: &str, source: &str) {
    bank.insert(name, source.as_bytes())
        .expect("original test script");
}

fn put_move(bank: &mut ModuleBank, short: &str, expected: &str, lane: &str, takeover: bool) {
    let source = format!(
        r#"
            local function Move()
                {expected}
                local bot = GetBot()
                assert(bot:GetAssignedLane() == {})
                assert(not bot:WasRecentlyDamagedByAnyHero(10))
                assert(bot:GetAbilityInSlot(999) == nil)
                assert(bot:IsFacingLocation(bot:GetLocation(), 180))
                local front = GetLaneFrontLocation(GetTeam(), bot:GetAssignedLane(), RandomInt(10, 30))
                bot:Action_MoveToLocation(front)
            end
        "#,
        lane
    );
    if takeover {
        put(
            bank,
            &format!("bot_{short}"),
            &format!("{source} function Think() if not moved then moved=true Move() end end"),
        );
    } else {
        put(
            bank,
            &format!("mode_laning_{short}"),
            &format!("{source} function GetDesire() return 1 end function Think() Move() end"),
        );
    }
}

fn put_usage(bank: &mut ModuleBank, short: &str, expected: &str, raze: bool) {
    let ability_item = if raze {
        r#"
            function AbilityLevelUpThink()
                local bot = GetBot()
                local ability = bot:GetAbilityInSlot(0)
                if ability:GetLevel() == 0 then bot:ActionImmediate_LevelAbility(ability:GetName()) end
            end
            function AbilityUsageThink()
                local bot = GetBot()
                local ability = bot:GetAbilityInSlot(0)
                if not cast and ability:IsFullyCastable() then
                    bot:Action_UseAbility(ability)
                    cast = true
                end
            end
            function ItemUsageThink()
                local bot = GetBot()
                local mango = bot:GetItemInSlot(0)
                if not used and mango and not bot:GetAbilityInSlot(0):IsCooldownReady() then
                    bot:Action_UseAbility(mango)
                    used = true
                end
            end
        "#
    } else {
        r#"
            function AbilityLevelUpThink() end
            function AbilityUsageThink() end
            function ItemUsageThink() end
        "#
    };
    put(
        bank,
        &format!("ability_item_usage_{short}"),
        &format!(
            r#"
            {expected}
            {ability_item}
            function CourierUsageThink()
                if commanded then return end
                local bot, found = GetBot(), false
                assert(GetNumCouriers() == 5)
                for i=0,4 do
                    local courier = GetCourier(i)
                    if courier:GetPlayerID() == bot:GetPlayerID() then
                        assert(bot:ActionImmediate_Courier(courier, COURIER_ACTION_TAKE_AND_TRANSFER_ITEMS))
                        found = true
                    else
                        assert(not bot:ActionImmediate_Courier(courier, COURIER_ACTION_TAKE_AND_TRANSFER_ITEMS))
                    end
                end
                assert(found)
                commanded = true
            end
        "#
        ),
    );
}

fn put_purchase(bank: &mut ModuleBank, short: &str, expected: &str, raze: bool) {
    let purchase = if raze {
        "if not purchased then GetBot():ActionImmediate_PurchaseItem('item_enchanted_mango'); purchased=true end"
    } else {
        ""
    };
    put(
        bank,
        &format!("item_purchase_{short}"),
        &format!("{expected} function ItemPurchaseThink() {purchase} end"),
    );
}

fn put_selection(bank: &mut ModuleBank, names: &[Vec<String>; 2]) {
    put(
        bank,
        "hero_selection",
        &format!(
            r#"
        local heroes = GetTeam() == TEAM_RADIANT and {{{}}} or {{{}}}
        local drafting, laneFrames = false, 0
        function Think()
            drafting = true
            RandomInt(1, 100)
            assert(GetBot() == nil and GetGameMode() == GAMEMODE_AP)
            local wand = GetItemComponents('item_magic_wand')
            assert(#wand > 0 and #wand[1] > 1 and #GetItemComponents('item_branches') == 0)
            assert(GetGameState() == GAME_STATE_HERO_SELECTION and GetHeroPickState() == HEROPICK_STATE_AP_SELECT)
            local ours, theirs = GetTeamPlayers(GetTeam()), GetTeamPlayers(GetOpposingTeam())
            assert(#ours == 5 and #theirs == 5 and IsTeamPlayer(ours[5]) and not IsTeamPlayer(20))
            assert(IsPlayerBot(ours[5]) and not IsPlayerBot(theirs[1]))
            assert(not IsPlayerInHeroSelectionControl(theirs[1]))
            SelectHero(theirs[1], heroes[1])
            SelectHero(ours[1], 'npc_dota_hero_missing')
            assert(GetSelectedHeroName(ours[1]) == '' and GetSelectedHeroName(theirs[1]) == '')
            for i,id in ipairs(ours) do
                assert(IsPlayerInHeroSelectionControl(id))
                SelectHero(id, heroes[i])
                assert(GetSelectedHeroName(id) == heroes[i])
            end
        end
        function UpdateLaneAssignments()
            assert(not drafting)
            laneFrames = laneFrames + 1
            assert(GetTeamMember(5):GetUnitName() == heroes[5])
            return {{LANE_BOT, LANE_MID, LANE_TOP, LANE_TOP, laneFrames == 1 and LANE_BOT or LANE_MID}}
        end
    "#,
            names[0].join(","),
            names[1].join(",")
        ),
    );
}

fn modules(roster: &[(Team, HeroId); 10]) -> ModuleBank {
    let mut bank = ModuleBank::new(SCRIPT_LIMITS);
    let mut names = [Vec::new(), Vec::new()];
    for (index, &(_, hero)) in roster.iter().enumerate() {
        let name = dotaoss_core::hero_def(hero).unwrap().key;
        let short = name.strip_prefix("npc_dota_hero_").unwrap();
        let base = 5 * (index % 2);
        let rank = index / 2;
        names[index % 2].push(format!("{name:?}"));
        let expected = format!(
            "assert(GetBot():GetUnitName() == {name:?}) assert(GetBot():GetPlayerID() == {})",
            base + rank
        );
        let lane = ["3", "2", "1", "1", "(GameTime() < 0.05 and 3 or 2)"][rank];
        put_move(&mut bank, short, &expected, lane, index == 0);
        put_usage(&mut bank, short, &expected, index == 0);
        put_purchase(&mut bank, short, &expected, index == 0);
    }
    put_selection(&mut bank, &names);
    put(
        &mut bank,
        "team_desires",
        r#"
        function TeamThink() assert(GetBot() == nil and #GetTeamPlayers(GetTeam()) == 5) end
        function UpdatePushLaneDesires() return {0,1,0} end
        function UpdateDefendLaneDesires() return {0,0,0} end
    "#,
    );
    bank
}

fn orders(turn: &TeamTurn) -> Vec<(SlotId, Vec<IssuedOrder>)> {
    assert_eq!(turn.failure_count(), 0, "{:?}", turn.failures);
    assert_eq!(turn.bots.len(), 5);
    turn.bots
        .iter()
        .map(|bot| (bot.slot, bot.orders.clone()))
        .collect()
}

fn record(tape: &mut Vec<u8>, record: &ReplayRecord) {
    dotaoss_proto::encode_frame(record, tape).expect("replay frame");
}

type SeatOrders = Vec<(SlotId, Vec<IssuedOrder>)>;
type TurnLog = Vec<(u32, SeatOrders)>;

#[derive(Default)]
struct Observed {
    raze: bool,
    mango: bool,
    courier_casts: [bool; 10],
}

impl Observed {
    fn events(&mut self, message: &ServerMsg) {
        if let ServerMsg::Tick(rec) = message {
            self.mango |= rec.events.iter().any(|event| {
                matches!(
                    event,
                    EventKind::ItemUsed {
                        item: ItemId::MANGO,
                        ..
                    }
                )
            });
            self.raze |= rec.events.iter().any(|event| {
                matches!(
                    event,
                    EventKind::AbilityCast {
                        ability: AbilityId::RAZE_NEAR,
                        ..
                    }
                )
            });
        }
    }

    fn issue(
        &mut self,
        turn: &SeatOrders,
        sessions: &mut [BotSession],
        pending: &mut [Vec<dotaoss_proto::OutgoingOrder>],
    ) {
        for (slot, issued) in turn {
            let index = usize::from(slot.index());
            let session = &mut sessions[index];
            for order in issued {
                if order.unit_selector().is_some()
                    && matches!(order.unit_order().cloned(), Some(Order::Cast { .. }))
                {
                    assert_eq!(
                        order.unit_selector(),
                        session.own_courier().map(|courier| courier.id)
                    );
                    self.courier_casts[index] = true;
                }
                if !session.ledger().repeats(order.clone()) {
                    pending[index].push(crate::support::issue(session, order.clone()));
                }
            }
        }
    }
}

fn observe_opening(
    roster: &[(Team, HeroId); 10],
    hosts: &mut [NativeTeam; 2],
) -> ([Vec<u8>; 2], [TurnLog; 2]) {
    let (mut game, mut streams) = super::support::opening_heroes(roster, Vec::new(), MAP);
    let ServerMsg::MatchStart { info } = &streams[0][0] else {
        panic!("match start");
    };
    let statics = MatchStatic::new(info).expect("match statics");
    let mut sessions: Vec<_> = roster
        .iter()
        .enumerate()
        .map(|(slot, &(_, hero))| {
            BotSession::seat(
                statics.clone(),
                SlotId::new(slot as u8).expect("slot"),
                Some(hero),
                Default::default(),
            )
            .unwrap()
        })
        .collect();
    let mut tapes = [vec![], vec![]];
    let mut expected = [vec![], vec![]];
    let mut observed = Observed::default();
    for tape in &mut tapes {
        tape.extend_from_slice(&encode_preamble(
            REPLAY_PREAMBLE_MAGIC,
            dotaoss_core::BUILD_ID,
        ));
    }
    for frame in 0..=LAST_FRAME {
        fold_streams(&mut sessions, &mut tapes, streams.drain(..), &mut observed);
        let mut pending = vec![Vec::new(); roster.len()];
        for side in 0..2 {
            let turn = hosts[side].think(&sessions[side]).expect("full-map turn");
            let issued = orders(&turn);
            observed.issue(&issued, &mut sessions, &mut pending);
            expected[side].push((sessions[side].current().unwrap().tick.index(), issued));
        }
        for session in &mut sessions {
            session.end_turn();
        }
        if frame < LAST_FRAME {
            let pending: Vec<_> = pending.iter().map(Vec::as_slice).collect();
            streams = game.step(&pending).expect("ten-seat simulation step");
        }
    }
    assert_eq!(observed.courier_casts, [true; 10]);
    assert!(observed.raze, "learned ability landed in the simulation");
    assert!(
        observed.mango,
        "purchased item took effect in the simulation"
    );
    (tapes, expected)
}

fn fold_streams(
    sessions: &mut [BotSession],
    tapes: &mut [Vec<u8>; 2],
    streams: impl Iterator<Item = Vec<ServerMsg>>,
    observed: &mut Observed,
) {
    for (index, (session, messages)) in sessions.iter_mut().zip(streams).enumerate() {
        for message in messages {
            if let Some(tape) = tapes.get_mut(index) {
                record(tape, &ReplayRecord::Msg(message.clone()));
            }
            if matches!(message, ServerMsg::MatchStart { .. }) {
                continue;
            }
            observed.events(&message);
            assert!(
                !matches!(message, ServerMsg::OrderRejected { .. }),
                "{message:?}"
            );
            super::support::fold(session, [message]);
        }
    }
}

#[test]
fn alternating_full_map_teams_draft_play_and_refeed_all_five_seats() {
    let roster = roster();
    let configs = [config(&roster, Team::Radiant), config(&roster, Team::Dire)];
    let mut hosts = configs
        .clone()
        .map(|config| NativeTeam::new(config, modules(&roster)).expect("draft and pack startup"));
    for host in &hosts {
        assert_eq!(host.seats().len(), 5);
        for seat in host.seats() {
            assert_eq!(seat.hero, roster[usize::from(seat.slot.index())].1);
        }
    }
    let (tapes, expected) = observe_opening(&roster, &mut hosts);
    for (side, (tape, config)) in tapes.into_iter().zip(configs).enumerate() {
        let slot = SlotId::new(side as u8).expect("slot");
        let mut replayed = vec![];
        let result = refeed_team(
            ReplayPlayer::from_reader(Cursor::new(tape.clone())),
            slot,
            modules(&roster),
            config,
            |tick, turn| replayed.push((tick, orders(turn))),
        )
        .expect("deterministic team refeed");
        assert_eq!(result.statistics.script_failures, 0);
        assert_eq!(replayed, expected[side]);

        replayed.clear();
        let result = dotaoss_lua::native::refeed_fixed_team(
            ReplayPlayer::from_reader(Cursor::new(tape)),
            slot,
            modules(&roster),
            KEYS,
            |tick, turn| replayed.push((tick, orders(turn))),
        )
        .expect("same gameplay state with fixed picks");
        assert_eq!(result.statistics.script_failures, 0);
        assert_eq!(replayed, expected[side]);
    }
}

#[test]
fn every_registered_hero_loads_its_named_takeover_on_the_full_map() {
    for group in dotaoss_core::HEROES.chunks(5) {
        let roster: Vec<_> = group
            .iter()
            .map(|hero| (Team::Radiant, hero.id))
            .chain([(Team::Dire, HeroId::SHADOW_FIEND)])
            .collect();
        let (_, streams) = super::support::opening_heroes(&roster, Vec::new(), MAP);
        let ServerMsg::MatchStart { info } = &streams[0][0] else {
            panic!("match start");
        };
        let mut session = BotSession::seat(
            MatchStatic::new(info).unwrap(),
            SlotId::of::<0>(),
            Some(group[0].id),
            Default::default(),
        )
        .unwrap();
        super::support::fold(&mut session, streams[0].iter().skip(1).cloned());

        let mut bank = ModuleBank::new(SCRIPT_LIMITS);
        let seats = group.iter().enumerate().map(|(slot, hero)| {
            let short = hero.key.strip_prefix("npc_dota_hero_").unwrap();
            put(&mut bank, &format!("bot_{short}"), &format!(
                "function Think() local me = GetBot() assert(me:GetUnitName() == {:?}) me:Action_MoveToLocation(Vector({},0,0)) end",
                hero.key, hero.id.0
            ));
            BotSeat { slot: SlotId::new(slot as u8).expect("slot"), hero: hero.id }
        }).collect();
        let mut config = NativeConfig::new(Team::Radiant, seats, KEYS);
        config.hero_selection = dotaoss_lua::native::HeroSelection::Fixed;
        config.deterministic = true;
        let mut host = NativeTeam::new(config, bank).unwrap();
        let turn = host.think(&session).unwrap();
        crate::support::assert_ran_clean(&turn);
        assert_eq!(turn.bots.len(), group.len());
        for (bot, hero) in turn.bots.iter().zip(group) {
            assert_eq!(
                bot.orders,
                [IssuedOrder::hero(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(
                        9216 + i32::from(hero.id.0),
                        9216
                    )),
                })],
                "{}",
                hero.key
            );
        }
    }
}

#[test]
fn lane_callback_failure_preserves_the_previous_assignment_and_is_reported_once() {
    let (mut game, mut sessions) = super::support::local_on_map(&[Team::Radiant, Team::Dire], MAP);
    let mut lua =
        super::support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.add_script(
        SlotId::of::<0>(),
        dotaoss_lua::ScriptKind::HeroSelection,
        "lanes",
        br#"
        local n = 0
        function UpdateLaneAssignments()
            n = n + 1
            if n == 2 then error("lane callback failed") end
            return {n == 1 and LANE_TOP or LANE_BOT}
        end
    "#,
    )
    .unwrap();
    lua.add_script(
        SlotId::of::<0>(),
        dotaoss_lua::ScriptKind::Takeover,
        "check_lanes",
        br#"
        local n = 0
        function Think()
            n = n + 1
            assert(GetBot():GetAssignedLane() == (n <= 2 and LANE_TOP or LANE_BOT))
        end
    "#,
    )
    .unwrap();
    for expected in [false, true, false] {
        let result = lua.think(&sessions[0]).unwrap();
        assert_eq!(
            result.failure_count(),
            u64::from(expected),
            "{:?}",
            result.failures
        );
        if expected {
            assert!(
                result.failures[0]
                    .error
                    .to_string()
                    .contains("lane callback failed")
            );
        }
        super::support::step_accepted(&mut game, &mut sessions, &[&[], &[]]);
    }
}

#[test]
fn recorded_public_draft_frames_restore_team_module_state_before_five_seat_refeed() {
    let roster = roster();
    let (_, opening) = super::support::opening_heroes(&roster, vec![], MAP);
    let start = opening[0][0].clone();
    let lobby = config(&roster, Team::Radiant).selection_lobby.unwrap().2;
    let frame = ServerMsg::LobbyState {
        slots: lobby.slots,
        same_heroes: lobby.same_heroes,
        heroes: lobby.heroes,
        pick: Box::new(lobby.pick),
    };
    let mut tape = encode_preamble(REPLAY_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).to_vec();
    for _ in 0..2 {
        record(&mut tape, &ReplayRecord::Msg(frame.clone()));
    }
    record(&mut tape, &ReplayRecord::Msg(start));
    for message in &opening[0][1..] {
        record(&mut tape, &ReplayRecord::Msg(message.clone()));
    }
    let bank = || {
        let mut modules = ModuleBank::new(SCRIPT_LIMITS);
        put(&mut modules, "shared", "return {frames=0}");
        put(
            &mut modules,
            "hero_selection",
            r#"
            local shared = require('team/shared')
            function Think() shared.frames = shared.frames + 1 end
        "#,
        );
        put(
            &mut modules,
            "bot_generic",
            r#"
            local shared = require('team/shared')
            function Think()
                assert(shared.frames == 2)
                GetBot():Action_MoveToLocation(Vector(GetBot():GetPlayerID() * 50,0))
            end
        "#,
        );
        modules
    };
    let run = || {
        let mut observed = Vec::new();
        let result = dotaoss_lua::native::refeed_fixed_team(
            ReplayPlayer::from_reader(Cursor::new(tape.clone())),
            SlotId::of::<0>(),
            bank(),
            KEYS,
            |tick, turn| observed.push((tick, orders(turn))),
        )
        .unwrap();
        assert_eq!(result.orders, 5);
        observed
    };
    assert_eq!(run(), run());
}
