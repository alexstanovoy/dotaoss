use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::{AckPolicy, Ingested, MatchStatic, SessionOptions};
use dotaoss_core::{Catalogue, DOTA_ID, rules_for};
use dotaoss_proto::{HeroId, MapId, Pick, RulePreset, ServerMsg, SlotId, Team, TickMode, Vec2};
use dotaoss_world::LocalMatchKits as _;
use dotaoss_world::local::{LocalMatch, LocalMessage};
use dotaoss_world::{MatchConfig, OrderDelay, SpawnModifier};

/// Dry, open mid lane ground on the Radiant side of the river: the map's centre is river water on
/// the 7.42 ground, where a scene staged by teleports does not stand as it was written.
#[allow(
    dead_code,
    reason = "shared among the tests that stage heroes near mid"
)]
pub const OPEN_MID: Vec2 = Vec2::from_ints(8400, 8400);

#[allow(dead_code, reason = "shared transactional seat issue helper for tests")]
pub fn try_issue(
    session: &mut BotSession,
    order: dotaoss_client_sdk::IssuedOrder,
) -> Result<dotaoss_proto::OutgoingOrder, dotaoss_client_sdk::IssueError> {
    let mut ready = session.seated()?;
    let seen = ready.latest();
    let mut outgoing = None;
    ready
        .issue_unchecked(order, seen, |sent| {
            outgoing = Some(sent.clone());
            Ok::<_, core::convert::Infallible>(())
        })
        .map_err(|err| match err {
            dotaoss_client_sdk::SubmitError::Issue(issue) => issue,
            dotaoss_client_sdk::SubmitError::Enqueue(never) => match never {},
        })?;
    Ok(outgoing.expect("enqueued"))
}

#[allow(dead_code, reason = "shared transactional seat issue helper for tests")]
#[track_caller]
pub fn issue(
    session: &mut BotSession,
    order: dotaoss_client_sdk::IssuedOrder,
) -> dotaoss_proto::OutgoingOrder {
    try_issue(session, order).expect("issue order")
}

pub fn opening(teams: &[Team]) -> (LocalMatch, Vec<Vec<ServerMsg>>) {
    opening_match(
        &teams
            .iter()
            .map(|&team| (team, HeroId::SHADOW_FIEND))
            .collect::<Vec<_>>(),
        Vec::new(),
        DOTA_ID,
        RulePreset::SoloMid,
        false,
    )
}

#[allow(
    dead_code,
    reason = "shared fixture also used by the full-map draft smoke test"
)]
pub fn opening_heroes(
    heroes: &[(Team, HeroId)],
    spawn_modifiers: Vec<SpawnModifier>,
    map_id: MapId,
) -> (LocalMatch, Vec<Vec<ServerMsg>>) {
    opening_match(heroes, spawn_modifiers, map_id, RulePreset::Default, false)
}

#[allow(dead_code, reason = "shared cheat-enabled opening fixture")]
pub fn opening_heroes_with_cheats(
    heroes: &[(Team, HeroId)],
    spawn_modifiers: Vec<SpawnModifier>,
    map_id: MapId,
) -> (LocalMatch, Vec<Vec<ServerMsg>>) {
    opening_match(heroes, spawn_modifiers, map_id, RulePreset::Default, true)
}

fn opening_match(
    heroes: &[(Team, HeroId)],
    spawn_modifiers: Vec<SpawnModifier>,
    map_id: MapId,
    preset: RulePreset,
    cheats: bool,
) -> (LocalMatch, Vec<Vec<ServerMsg>>) {
    let config = MatchConfig {
        match_id: 7,
        master_key: [7; 32],
        stream: 1,
        picks: heroes
            .iter()
            .enumerate()
            .map(|(slot, &(team, hero))| Pick {
                slot: SlotId::new(slot as u8).expect("slot"),
                team,
                hero,
            })
            .collect(),
        map: map_id,
        rules: rules_for(map_id, preset),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats,
        spawn_modifiers,
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
    };
    let (local, opening) = LocalMatch::new(&config, &[OrderDelay::NONE]).expect("match");
    (local, opening)
}

#[allow(
    dead_code,
    reason = "shared fixture also used by the transport driver test"
)]
pub fn local(teams: &[Team]) -> (LocalMatch, Vec<BotSession>) {
    let (local, opening) = opening(teams);
    (
        local,
        sessions(opening, &vec![HeroId::SHADOW_FIEND; teams.len()]),
    )
}

#[allow(
    dead_code,
    reason = "only the melee API contracts need a different hero"
)]
pub fn local_with_modifiers(
    heroes: &[(Team, HeroId)],
    modifiers: Vec<SpawnModifier>,
) -> (LocalMatch, Vec<BotSession>) {
    let (local, opening) = opening_match(heroes, modifiers, DOTA_ID, RulePreset::SoloMid, true);
    (
        local,
        sessions(
            opening,
            &heroes.iter().map(|&(_, hero)| hero).collect::<Vec<_>>(),
        ),
    )
}

#[allow(dead_code, reason = "expected pregame goal in native body contracts")]
pub fn pregame_laning_goal(map: &dotaoss_core::MapDef, side: Team) -> dotaoss_proto::Vec2 {
    let towers = if side == Team::Radiant {
        map.radiant_towers
    } else {
        map.dire_towers
    };
    let tower = |tier| {
        towers
            .iter()
            .find(|&&(lane, t, _)| lane == dotaoss_core::rules::LANE_MID && t == tier)
            .expect("mid tower")
            .2
    };
    let front = tower(1);
    let mut line = dotaoss_core::lane_polyline(map, dotaoss_core::rules::LANE_MID);
    if side == Team::Dire {
        line.reverse();
    }
    pregame_laning_goal_on_line(&line, front)
}

#[allow(
    dead_code,
    reason = "independent prefix-distance oracle for lane geometry"
)]
pub fn pregame_laning_goal_on_line(
    line: &[dotaoss_proto::Vec2],
    front: dotaoss_proto::Vec2,
) -> dotaoss_proto::Vec2 {
    let prefix: Vec<dotaoss_proto::Vec2> =
        if let Some(index) = line.iter().position(|&point| point == front) {
            line[..=index].to_vec()
        } else {
            // On the 7.42 path_corner lane chains, towers sit beside the polyline; project onto the
            // nearest segment so the prefix ends at the projected point on the lane.
            let (tx, ty) = (i128::from(front.x.raw), i128::from(front.y.raw));
            let mut best: Option<(i128, usize, dotaoss_proto::Vec2)> = None;
            for (seg, pair) in line.windows(2).enumerate() {
                let (ax, ay) = (i128::from(pair[0].x.raw), i128::from(pair[0].y.raw));
                let (dx, dy) = (
                    i128::from(pair[1].x.raw) - ax,
                    i128::from(pair[1].y.raw) - ay,
                );
                let len_sq = dx * dx + dy * dy;
                let (px, py) = if len_sq == 0 {
                    (ax, ay)
                } else {
                    let t = ((tx - ax) * dx + (ty - ay) * dy).clamp(0, len_sq);
                    (ax + dx * t / len_sq, ay + dy * t / len_sq)
                };
                let dist_sq = (tx - px) * (tx - px) + (ty - py) * (ty - py);
                if best.is_none_or(|(d, _, _)| dist_sq < d) {
                    best = Some((
                        dist_sq,
                        seg,
                        dotaoss_proto::Vec2 {
                            x: dotaoss_proto::Fixed { raw: px as i32 },
                            y: dotaoss_proto::Fixed { raw: py as i32 },
                        },
                    ));
                }
            }
            let (_, seg, proj) = best.expect("lane polyline has at least one segment");
            let mut pts = line[..=seg].to_vec();
            pts.push(proj);
            pts
        };
    let lengths: Vec<_> = prefix
        .windows(2)
        .map(|pair| dotaoss_core::isqrt64(pair[0].distance_squared(pair[1])))
        .collect();
    let mut along =
        (lengths.iter().sum::<i64>() - i64::from(dotaoss_proto::Fixed::from_int(300).raw)).max(0);
    for (pair, &length) in prefix.windows(2).zip(&lengths) {
        if along <= length {
            return dotaoss_core::point_along(
                pair[1],
                pair[0],
                dotaoss_proto::Fixed {
                    raw: (length - along) as i32,
                },
            );
        }
        along -= length;
    }
    *prefix.last().expect("lane endpoint")
}

pub fn sessions(opening: Vec<Vec<ServerMsg>>, heroes: &[HeroId]) -> Vec<BotSession> {
    opening
        .into_iter()
        .enumerate()
        .map(|(slot, stream)| {
            let ServerMsg::MatchStart { info } = &stream[0] else {
                panic!("start")
            };
            let mut session = BotSession::seat(
                MatchStatic::new(info).expect("statics"),
                SlotId::new(slot as u8).expect("slot"),
                Some(heroes[slot]),
                SessionOptions {
                    ack: AckPolicy::Never,
                    ..SessionOptions::default()
                },
            )
            .expect("session");
            fold(&mut session, stream.into_iter().skip(1));
            session
        })
        .collect()
}

pub fn fold(session: &mut BotSession, stream: impl IntoIterator<Item = ServerMsg>) -> Option<Team> {
    let mut won = None;
    for message in stream {
        if let Ingested::Over { winner, .. } = session.ingest(message, &mut ()).expect("stream") {
            won = Some(winner);
        }
    }
    won
}

/// The fuel the interpreter takes for the host calling a native that does nothing. The fuel tests pin the host work a
/// callback charges above this, so that a change of the interpreter's own prices does not move them.
#[allow(
    dead_code,
    reason = "only the tests that pin a callback's host charge need the baseline"
)]
pub fn bare_native_call_fuel() -> u64 {
    let limits = luagee::Limits::DEFAULT;
    let mut lua = luagee::Lua::new(
        limits,
        luagee::Keys {
            hash: [17, 19],
            random: 23,
        },
    )
    .expect("vm");
    let function = lua
        .function("bare_native", std::sync::Arc::new(|_, _| Ok(0)))
        .expect("callback");
    lua.begin_tick();
    lua.call(function, &[]).expect("bare call");
    limits.fuel_per_tick - lua.tick_fuel_left()
}

#[allow(dead_code, reason = "shared real-order encounter fixture")]
pub fn durable_creep_encounter(
    hero: HeroId,
) -> (LocalMatch, Vec<BotSession>, dotaoss_proto::EntityId) {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Fixed, ModifierSpec, Order};
    use dotaoss_world::{
        ModifierDuration, SpawnCategory, SpawnModifier, SpawnSelector, SpawnTarget,
    };
    let modifiers = vec![SpawnModifier {
        select: SpawnSelector {
            team: None,
            targets: vec![
                SpawnTarget::Category(SpawnCategory::LaneCreep),
                SpawnTarget::Category(SpawnCategory::Hero),
            ],
        },
        spec: ModifierSpec {
            max_hp: 40_000,
            ..ModifierSpec::NOMINAL
        },
        duration: ModifierDuration::MatchLong,
    }];
    let (mut local, mut sessions) = local_with_modifiers(
        &[(Team::Radiant, hero), (Team::Dire, HeroId::SHADOW_FIEND)],
        modifiers,
    );
    let tower = sessions[0]
        .map()
        .radiant_towers
        .iter()
        .find(|&&(lane, tier, _)| lane == dotaoss_core::rules::LANE_MID && tier == 1)
        .expect("tower")
        .2;
    let position = dotaoss_core::move_towards(
        tower,
        dotaoss_proto::Vec2::from_ints(9216, 9216),
        Fixed::from_int(800),
    );
    for _ in 0..sessions[0].statics().metadata().rules.pregame_ticks.count() + 1200 {
        let order = issue(
            &mut sessions[0],
            IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(position),
            }),
        );
        let streams = local.step(&[&[order], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            fold(session, stream);
        }
        let own = sessions[0].own_hero().expect("hero");
        let target = sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .filter(|unit| {
                unit.team == Team::Dire
                    && dotaoss_core::kind_def(unit.kind).creep
                    && unit.pos.within(own.pos, Fixed::from_int(1600))
            })
            .min_by_key(|unit| (unit.pos.distance_squared(own.pos), unit.id))
            .map(|unit| unit.id);
        if let Some(target) = target {
            return (local, sessions, target);
        }
    }
    panic!("no enemy creep reached the lane");
}

#[allow(
    dead_code,
    reason = "shared by courier integration and worker continuation contracts"
)]
pub fn courier_delivery_setup() -> (LocalMatch, Vec<BotSession>) {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{ItemId, Order, Vec2};
    let (mut local, mut sessions) = local(&[Team::Radiant, Team::Dire]);
    let walk = issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9216, 9216)),
        }),
    );
    for tick in 0..250 {
        let first = [walk.clone()];
        let orders = if tick == 0 { &first[..] } else { &[] };
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[orders, &[]]).expect("walk step"))
        {
            fold(session, stream);
        }
    }
    let buy = issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Buy {
            item: ItemId::IRON_BRANCH,
        }),
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[buy], &[]]).expect("stash purchase"))
    {
        fold(session, stream);
    }
    assert!(
        sessions[0].current().expect("view").players[0]
            .stash()
            .expect("own stash")
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::IRON_BRANCH)
    );
    (local, sessions)
}

#[allow(
    dead_code,
    reason = "shared by courier integration and worker continuation contracts"
)]
pub fn courier_modules(fail_level_once: bool) -> dotaoss_lua::ModuleBank {
    let mut modules = dotaoss_lua::ModuleBank::new(dotaoss_lua::Limits::DEFAULT);
    modules
        .insert(
            "mode_laning_generic",
            b"function GetDesire() return 1 end function Think() end",
        )
        .expect("mode");
    modules
        .insert(
            "item_purchase_nevermore",
            b"function ItemPurchaseThink() end",
        )
        .expect("purchase");
    let usage = if fail_level_once {
        b"function AbilityUsageThink() end function ItemUsageThink() end function BuybackUsageThink() end function AbilityLevelUpThink() if not failed then failed=true error('one deferred turn') end end".as_slice()
    } else {
        b"function AbilityUsageThink() end function ItemUsageThink() end function BuybackUsageThink() end function AbilityLevelUpThink() end".as_slice()
    };
    modules
        .insert("ability_item_usage_nevermore", usage)
        .expect("usage");
    modules
}

#[allow(dead_code, reason = "shared fixture used by match metadata queries")]
pub fn local_on_map(teams: &[Team], map: MapId) -> (LocalMatch, Vec<BotSession>) {
    let heroes: Vec<_> = teams
        .iter()
        .map(|&team| (team, HeroId::SHADOW_FIEND))
        .collect();
    let (local, opening) = opening_heroes(&heroes, Vec::new(), map);
    (
        local,
        sessions(opening, &vec![HeroId::SHADOW_FIEND; teams.len()]),
    )
}

#[allow(
    dead_code,
    reason = "shared fixture of scenarios reached by cheat orders"
)]
pub fn local_with_cheats(teams: &[Team], map: MapId) -> (LocalMatch, Vec<BotSession>) {
    let heroes: Vec<_> = teams
        .iter()
        .map(|&team| (team, HeroId::SHADOW_FIEND))
        .collect();
    let (local, opening) = opening_match(&heroes, Vec::new(), map, RulePreset::Default, true);
    (
        local,
        sessions(opening, &vec![HeroId::SHADOW_FIEND; teams.len()]),
    )
}

#[allow(
    dead_code,
    reason = "shared fixture of solo-mid scenarios reached by cheat orders"
)]
pub fn local_solo_mid_with_cheats(teams: &[Team]) -> (LocalMatch, Vec<BotSession>) {
    let heroes: Vec<_> = teams
        .iter()
        .map(|&team| (team, HeroId::SHADOW_FIEND))
        .collect();
    let (local, opening) = opening_match(&heroes, Vec::new(), DOTA_ID, RulePreset::SoloMid, true);
    (
        local,
        sessions(opening, &vec![HeroId::SHADOW_FIEND; teams.len()]),
    )
}

#[allow(
    dead_code,
    reason = "shared fixture of hero-demo scenarios reached by cheat orders"
)]
pub fn local_hero_demo_with_cheats(teams: &[Team]) -> (LocalMatch, Vec<BotSession>) {
    let heroes: Vec<_> = teams
        .iter()
        .map(|&team| (team, HeroId::SHADOW_FIEND))
        .collect();
    let (local, opening) = opening_match(
        &heroes,
        Vec::new(),
        dotaoss_core::DEMO_ID,
        RulePreset::HeroDemo,
        true,
    );
    (
        local,
        sessions(opening, &vec![HeroId::SHADOW_FIEND; teams.len()]),
    )
}

#[allow(
    dead_code,
    reason = "the observed damage contract needs another hero's self-damage ability"
)]
pub fn local_for_heroes_with_cheats(heroes: &[(Team, HeroId)]) -> (LocalMatch, Vec<BotSession>) {
    let (local, opening) = opening_match(heroes, Vec::new(), DOTA_ID, RulePreset::SoloMid, true);
    (
        local,
        sessions(
            opening,
            &heroes.iter().map(|(_, hero)| *hero).collect::<Vec<_>>(),
        ),
    )
}

#[allow(
    dead_code,
    reason = "shared real-order fixture for attack and worker-completion tests"
)]
pub fn stationary_creep_encounter(
    hero: HeroId,
) -> (LocalMatch, Vec<BotSession>, dotaoss_proto::EntityId) {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, ControlKind, Fixed, ModifierSpec, Target, Vec2};
    let (mut local, mut sessions) =
        local_for_heroes_with_cheats(&[(Team::Radiant, hero), (Team::Dire, HeroId::SHADOW_FIEND)]);
    let at = OPEN_MID;
    let orders: Vec<_> = [
        Cheat::Teleport { at },
        Cheat::CreateCreeps {
            enemy: true,
            at: at + Vec2::from_ints(224, 0),
        },
    ]
    .into_iter()
    .map(|cheat| issue(&mut sessions[0], IssuedOrder::cheat(cheat)))
    .collect();
    let streams = local.step(&[&orders, &[]]).expect("spawn creeps step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        fold(session, stream);
    }
    let ids: Vec<_> = sessions[0]
        .current()
        .expect("current view after creep spawn")
        .units
        .iter()
        .filter(|unit| unit.team == Team::Dire && dotaoss_core::kind_def(unit.kind).creep)
        .map(|unit| unit.id)
        .collect();
    let mut orders = Vec::new();
    for &id in &ids {
        for cheat in [
            Cheat::ApplyModifier {
                target: Target::Unit(id),
                spec: dotaoss_proto::BoundedModifierSpec::new(ModifierSpec {
                    max_hp: 40000,
                    ..ModifierSpec::NOMINAL
                })
                .expect("bounded spec"),
                ticks: dotaoss_proto::ModifierTicks::of::<3000>(),
            },
            Cheat::Control {
                target: Target::Unit(id),
                control: ControlKind::Stun,
                ticks: dotaoss_proto::ModifierTicks::of::<3000>(),
            },
        ] {
            orders.push(issue(&mut sessions[0], IssuedOrder::cheat(cheat)));
        }
    }
    let streams = local.step(&[&orders, &[]]).expect("buff creeps step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        fold(session, stream);
    }
    let own = sessions[0].own_hero().expect("own hero").pos;
    let target = sessions[0]
        .current()
        .expect("current view after buff")
        .units
        .iter()
        .filter(|unit| ids.contains(&unit.id))
        .min_by_key(|unit| (unit.pos.distance_squared(own), unit.id))
        .expect("spawned creep target")
        .id;
    assert!(
        sessions[0]
            .current()
            .expect("current view for range check")
            .unit(target)
            .expect("target unit in view")
            .pos
            .within(own, Fixed::from_int(800))
    );
    (local, sessions, target)
}

#[allow(dead_code, reason = "shared deterministic Lua VM keys")]
pub const DEFAULT_KEYS: dotaoss_lua::Keys = dotaoss_lua::Keys {
    hash: [17, 19],
    random: 23,
};

#[allow(dead_code, reason = "shared single-seat LuaTeam builder")]
pub fn seat_team(
    side: Team,
    slot: SlotId,
    hero: HeroId,
    limits: dotaoss_lua::Limits,
    keys: dotaoss_lua::Keys,
) -> dotaoss_lua::LuaTeam {
    dotaoss_lua::LuaTeam::new(side, &[dotaoss_lua::BotSeat { slot, hero }], limits, keys)
        .expect("lua team")
}

#[allow(dead_code, reason = "shared default single-seat LuaTeam builder")]
pub fn default_team(side: Team, slot: SlotId, hero: HeroId) -> dotaoss_lua::LuaTeam {
    seat_team(side, slot, hero, dotaoss_lua::Limits::DEFAULT, DEFAULT_KEYS)
}

#[allow(
    dead_code,
    reason = "shared default Radiant Shadow Fiend LuaTeam builder"
)]
pub fn sf_team() -> dotaoss_lua::LuaTeam {
    default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND)
}

#[allow(dead_code, reason = "shared multi-slot Shadow Fiend LuaTeam builder")]
pub fn sf_slots_team(
    side: Team,
    slots: &[u8],
    limits: dotaoss_lua::Limits,
) -> dotaoss_lua::LuaTeam {
    let seats: Vec<_> = slots
        .iter()
        .map(|&slot| dotaoss_lua::BotSeat {
            slot: SlotId::new(slot).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    dotaoss_lua::LuaTeam::new(side, &seats, limits, DEFAULT_KEYS).expect("lua team")
}

#[allow(dead_code, reason = "shared LocalMatch + BotSession step helper")]
pub fn step_sessions(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    orders: &[&[dotaoss_proto::OutgoingOrder]],
) {
    let streams = local.step(orders).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        fold(session, stream);
    }
}

#[allow(dead_code, reason = "shared step helper asserting no order rejections")]
pub fn step_accepted(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    orders: &[&[dotaoss_proto::OutgoingOrder]],
) {
    for (session, stream) in sessions.iter_mut().zip(local.step(orders).expect("step")) {
        assert!(
            !stream
                .iter()
                .any(|message| matches!(message, ServerMsg::OrderRejected { .. })),
            "ordinary orders accepted: {stream:?}"
        );
        fold(session, stream);
    }
}

#[allow(
    dead_code,
    reason = "shared seat-issued step helper asserting acceptance"
)]
pub fn step_issued(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    seat: usize,
    orders: &[dotaoss_client_sdk::IssuedOrder],
) {
    let sent: Vec<_> = orders
        .iter()
        .map(|order| issue(&mut sessions[seat], order.clone()))
        .collect();
    let mut batches: Vec<&[_]> = vec![&[]; sessions.len()];
    batches[seat] = &sent;
    step_accepted(local, sessions, &batches);
}

/// One tick of a match as a host of bots runs it: every team thinks, what its bots order passes the host's delivery
/// filter into the ledger of their seat, the world takes what was sent, and every seat is told of the tick. Answers
/// with what each seat sent.
#[allow(
    dead_code,
    reason = "shared by the whole-match tests and the benchmark"
)]
pub fn play_tick(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    teams: &mut [dotaoss_lua::LuaTeam],
) -> Vec<Vec<dotaoss_proto::OutgoingOrder>> {
    use dotaoss_bot_sdk::orders::{Delivery, delivery};
    let mut sent = vec![Vec::new(); sessions.len()];
    for lua in teams {
        let first = usize::from(dotaoss_bot_sdk::Bot::seats(lua)[0].index());
        let turn = lua.think(&sessions[first]).expect("a turn");
        assert_ran_clean(&turn);
        for bot in turn.bots {
            let seat = usize::from(bot.slot.index());
            for order in bot.orders {
                if delivery(&sessions[seat], order.clone()) == Delivery::Send {
                    sent[seat].push(issue(&mut sessions[seat], order));
                }
            }
        }
    }
    let orders: Vec<_> = sent.iter().map(Vec::as_slice).collect();
    let step = local.step_shared(&orders, &[]).expect("a tick");
    for (session, stream) in sessions.iter_mut().zip(&step.streams) {
        for message in stream {
            match message {
                LocalMessage::Tick(record) => {
                    session.ingest_shared_tick(std::sync::Arc::clone(record), &mut ())
                }
                LocalMessage::Wire(message) => session.ingest((**message).clone(), &mut ()),
            }
            .expect("stream");
        }
    }
    local.recycle_streams(step.streams);
    sent
}

/// Turns the hero of `seat` to face a spot at once via `Cheat::SetFacing`.
#[allow(dead_code, reason = "shared among the tests that stage heroes")]
pub fn face_toward(local: &mut LocalMatch, sessions: &mut [BotSession], seat: usize, toward: Vec2) {
    apply_cheats(
        local,
        sessions,
        seat,
        &[dotaoss_proto::Cheat::SetFacing {
            target: dotaoss_proto::Target::None,
            toward,
        }],
    );
}

#[allow(dead_code, reason = "shared protocol cheat batch helper")]
pub fn apply_cheats(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    seat: usize,
    cheats: &[dotaoss_proto::Cheat],
) {
    let orders: Vec<_> = cheats
        .iter()
        .map(|&cheat| dotaoss_client_sdk::IssuedOrder::cheat(cheat))
        .collect();
    step_issued(local, sessions, seat, &orders);
}

#[allow(dead_code, reason = "shared gold staging helper")]
pub fn set_gold(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    seat: usize,
    target_gold: i32,
) {
    let current = sessions[seat]
        .own_player()
        .and_then(|p| p.gold())
        .unwrap_or(0);
    let delta = target_gold - current;
    if delta != 0 {
        apply_cheats(
            local,
            sessions,
            seat,
            &[dotaoss_proto::Cheat::Gold {
                amount: dotaoss_proto::CheatGold::new(delta).expect("gold delta bounded"),
            }],
        );
    }
}

#[allow(dead_code, reason = "shared courier teleport + stop staging helper")]
pub fn teleport_courier(
    local: &mut LocalMatch,
    sessions: &mut [BotSession],
    seat: usize,
    at: Vec2,
) {
    let courier = sessions[seat].own_courier().expect("seat courier").id;
    let orders = [
        dotaoss_client_sdk::IssuedOrder::cheat_on(
            Some(courier),
            dotaoss_proto::Cheat::Teleport { at },
        ),
        dotaoss_client_sdk::IssuedOrder::courier(
            courier,
            dotaoss_proto::Order::Move {
                target: dotaoss_proto::NavTarget::None,
            },
        ),
    ];
    step_issued(local, sessions, seat, &orders);
}

#[allow(dead_code, reason = "shared hero teleport + stop staging helper")]
pub fn teleport(local: &mut LocalMatch, sessions: &mut [BotSession], seat: usize, at: Vec2) {
    let orders = [
        dotaoss_client_sdk::IssuedOrder::cheat(dotaoss_proto::Cheat::Teleport { at }),
        dotaoss_client_sdk::IssuedOrder::hero(dotaoss_proto::Order::Move {
            target: dotaoss_proto::NavTarget::None,
        }),
    ];
    step_issued(local, sessions, seat, &orders);
}

#[allow(dead_code, reason = "shared no-order tick advance helper")]
pub fn advance_sessions(local: &mut LocalMatch, sessions: &mut [BotSession], ticks: u32) {
    let empty: Vec<&[dotaoss_proto::OutgoingOrder]> = vec![&[]; sessions.len()];
    for _ in 0..ticks {
        step_sessions(local, sessions, &empty);
    }
}

/// Completes the next tick of `session` with its current view, one tick later and edited by `change`, and no events.
#[allow(dead_code, reason = "shared observed-view edit")]
pub fn advance(session: &mut BotSession, change: impl FnOnce(&mut dotaoss_proto::WorldView)) {
    let mut view = session.current().expect("current view").clone();
    view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(1));
    change(&mut view);
    ingest_tick(session, view, Vec::new());
}

/// Completes one tick of `session` the way the server sends it: one atomic `ServerMsg::Tick`.
#[allow(dead_code, reason = "shared observed-tick ingestion")]
pub fn ingest_tick(
    session: &mut BotSession,
    view: dotaoss_proto::WorldView,
    events: Vec<dotaoss_proto::EventKind>,
) {
    let tick = view.tick;
    let team = view.viewer.unwrap_or_else(|| session.team());
    session
        .ingest(
            ServerMsg::Tick(Box::new(dotaoss_proto::SideRecord::new(
                tick,
                team,
                view,
                events,
                Vec::new(),
            ))),
            &mut (),
        )
        .expect("tick");
}

/// Strips own-side-only fields from a synthetic enemy `UnitView` cloned from an own-side hero so
/// `BotSession::ingest`'s FoW validator accepts it as an enemy observation.
#[allow(dead_code, reason = "shared synthetic enemy unit redaction helper")]
pub fn redact_enemy_unit(unit: &mut dotaoss_proto::UnitView) {
    unit.own = None;
    dotaoss_core::redact_enemy_action(unit.team, &mut unit.action);
    unit.vision_grant = None;
    unit.statuses.bits &= !dotaoss_proto::StatusFlags::PRIVATE;
    if let Some(neutral) = &mut unit.neutral {
        dotaoss_core::redact_neutral_runtime(neutral);
    }
    for ability in &mut unit.abilities {
        ability.level = None;
        ability.on &= dotaoss_core::is_public_ability_toggle(ability.id);
        ability.own = None;
    }
    for item in unit
        .items
        .iter_mut()
        .flatten()
        .chain(unit.town_portal.iter_mut())
    {
        item.own = None;
    }
    unit.effects.retain(|effect| {
        dotaoss_core::effect_def(effect.id).is_none_or(|definition| {
            definition.audience != dotaoss_core::EffectAudience::WearerSide
        })
    });
}

/// Asserts that the turn ran script hooks and none failed: a script that never ran would pass a check of its failures
/// alone.
#[allow(dead_code, reason = "shared clean script run assertion")]
#[track_caller]
pub fn assert_ran_clean(turn: &dotaoss_lua::TeamTurn) {
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    assert!(
        turn.hook_activity.scripted > 0,
        "no script hook ran: {:?}",
        turn.hook_activity
    );
}

#[allow(dead_code, reason = "shared takeover script move assertion")]
pub fn assert_move_order(turn: &dotaoss_lua::TeamTurn, bot: usize, x: i32, y: i32) {
    assert_ran_clean(turn);
    assert_eq!(
        turn.bots[bot].orders.len(),
        1,
        "the script reached its final action"
    );
    assert_eq!(
        turn.bots[bot].orders[0]
            .unit_order()
            .cloned()
            .expect("unit order"),
        dotaoss_proto::Order::Move {
            target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(x, y)),
        }
    );
}

/// A directory of a test's own, removed when it ends.
#[allow(dead_code, reason = "shared among the tests that load files")]
pub struct Directory(std::path::PathBuf);

#[allow(dead_code, reason = "shared among the tests that load files")]
impl Directory {
    pub fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let root = std::env::temp_dir().join(format!(
            "dotaoss_lua_files_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).expect("private fixture directory");
        Self(root)
    }

    pub fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove owned fixture");
    }
}

#[cfg(all(feature = "native", unix, not(target_vendor = "apple")))]
#[allow(dead_code, reason = "shared among the tests that load files")]
pub fn make_fifo(path: &std::path::Path) {
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        path,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )
    .expect("fifo");
}

/// `rustix` creates no FIFO on Apple's platforms.
#[cfg(all(feature = "native", target_vendor = "apple"))]
#[allow(dead_code, reason = "shared among the tests that load files")]
pub fn make_fifo(path: &std::path::Path) {
    let status = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .expect("mkfifo");
    assert!(status.success(), "mkfifo: {status}");
}
