use crate::support;

use dotaoss_lua::{Keys, Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, Order, SlotId, Team};

fn team(limits: Limits) -> LuaTeam {
    support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        limits,
        Keys {
            hash: [1, 2],
            random: 3,
        },
    )
}

#[test]
fn modes_arbitrate_every_nine_ticks_and_run_transition_hooks() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team(Limits::DEFAULT);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Mode(1),
        "low",
        br#"
        local started = false
        function GetDesire() return 0.4 end
        function OnStart() assert(GetBot().ended == 2) started = true end
        function Think() assert(started) GetBot():Action_MoveToLocation(Vector(1,0,0)) end
    "#,
    )
    .expect("mode");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Mode(2),
        "high",
        br#"
        local started = false
        function GetDesire() if GameTime() < 0.3 then return 0.8 else return 0.2 end end
        function OnStart() started = true end
        function OnEnd() GetBot().ended = 2 end
        function Think() assert(started) GetBot():Action_MoveToLocation(Vector(2,0,0)) end
    "#,
    )
    .expect("mode");
    for tick in 0..10 {
        let turn = lua.think(&sessions[0]).expect("think");
        support::assert_ran_clean(&turn);
        assert_eq!(
            turn.bots[0].orders,
            vec![
                dotaoss_client_sdk::IssuedOrder::hero(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(dotaoss_proto::Vec2::from_ints(
                        9216 + if tick < 9 { 2 } else { 1 },
                        9216
                    ))
                }),
                dotaoss_client_sdk::IssuedOrder::hero(Order::Learn {
                    slot: dotaoss_proto::AbilitySlot::of::<0>()
                }),
                dotaoss_client_sdk::IssuedOrder::hero(Order::Buy {
                    item: dotaoss_proto::ItemId::IRON_BRANCH
                }),
            ],
            "mode overrides replace body movement while missing auxiliary hooks retain their defaults"
        );
        let Some(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(position),
        }) = turn.bots[0].orders[0].unit_order().cloned()
        else {
            panic!("move")
        };
        assert_eq!(position.x.to_int(), 9216 + if tick < 9 { 2 } else { 1 });
        let streams = local.step(&[&[], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
}

#[test]
fn takeover_runs_team_and_auxiliary_hooks_without_running_modes() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team(Limits::DEFAULT);
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "takeover", b"function Think() assert(_G.team_turns == 1) GetBot().hooks = 0 GetBot():Action_MoveToLocation(Vector(3,0,0)) end").expect("script");
    lua.add_script(SlotId::of::<0>(), ScriptKind::Mode(1), "unused_mode", b"function GetDesire() error('takeover suppresses modes') end function Think() error('takeover suppresses modes') end").expect("script");
    lua.add_script(SlotId::of::<0>(), ScriptKind::ItemPurchase, "purchase", b"function ItemPurchaseThink() assert(GetBot().hooks == 5) GetBot():Action_MoveToLocation(Vector(5,0,0)) end").expect("script");
    lua.add_script(SlotId::of::<0>(), ScriptKind::AbilityItemUsage, "abilities", br#"
        local function hook() GetBot().hooks = GetBot().hooks + 1 end
        AbilityUsageThink = hook ItemUsageThink = hook CourierUsageThink = hook BuybackUsageThink = hook AbilityLevelUpThink = hook
    "#).expect("script");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::TeamDesires,
        "team",
        b"function TeamThink() _G.team_turns = (_G.team_turns or 0) + 1 end",
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots[0].orders.len(), 2);
}

#[test]
fn sparse_fuel_failures_warn_at_most_once_per_thirty_ticks() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team(
        Limits::DEFAULT
            .with_fuel_per_call(500)
            .with_fuel_per_tick(10_000),
    );
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "sparse_spin", b"local calls = 0 function Think() calls = calls + 1 if calls%20 == 1 then while true do end end end").expect("script");
    let mut warnings = Vec::new();
    for tick in 0..41 {
        let turn = lua.think(&sessions[0]).expect("think");
        if turn.failures.iter().any(|failure| failure.report) {
            warnings.push(tick);
        }
        let streams = local.step(&[&[], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    assert_eq!(warnings, [0, 40]);
}

#[test]
fn a_seat_cannot_install_two_takeovers_for_the_same_override() {
    let mut lua = team(Limits::DEFAULT);
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "first",
        b"function Think() end",
    )
    .expect("script");
    let error = lua
        .add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "second",
            b"function Think() end",
        )
        .expect_err("one takeover per seat");
    assert!(error.to_string().contains("duplicate script override"));
}

/// A Workshop pack of mode files alone, for the Radiant Shadow Fiend.
fn mode_pack(files: &[(&str, &str)]) -> LuaTeam {
    let mut modules = dotaoss_lua::ModuleBank::new(dotaoss_lua::SCRIPT_LIMITS);
    modules.prepare_workshop();
    for &(name, source) in files {
        modules.insert(name, source.as_bytes()).expect(name);
    }
    let mut lua = support::default_team(Team::Radiant, SlotId::of::<0>(), HeroId::SHADOW_FIEND);
    lua.set_modules(modules).expect("modules");
    lua.load_pack().expect("pack");
    lua
}

/// Where the mode that ran sent the hero, off the map's centre: each mode of these packs moves to
/// a spot of its own.
fn moved_to(turn: &dotaoss_lua::TeamTurn) -> Vec<i32> {
    support::assert_ran_clean(turn);
    turn.bots[0]
        .orders
        .iter()
        .filter_map(|order| match order.unit_order() {
            Some(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(at),
            }) => Some(at.x.to_int() - 9216),
            _ => None,
        })
        .collect()
}

/// What the pack's active mode did at each of the first `turns` arbitrations.
fn arbitrations(lua: &mut LuaTeam, turns: usize) -> Vec<Vec<i32>> {
    let (mut local, mut sessions) =
        support::local_on_map(&[Team::Radiant, Team::Dire], dotaoss_core::DOTA_ID);
    (0..turns)
        .map(|_| {
            let moved = moved_to(&lua.think(&sessions[0]).expect("think"));
            for _ in 1..dotaoss_bot::MODE_INTERVAL {
                support::advance_sessions(&mut local, &mut sessions, 1);
                support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
            }
            support::advance_sessions(&mut local, &mut sessions, 1);
            moved
        })
        .collect()
}

#[test]
fn wisdom_shrine_and_lotus_pool_mode_files_bid_and_run() {
    // Dota 7.42a runs `mode_wisdom_shrine_generic` as mode 29 and `mode_lotus_pool_generic` as 30.
    let mut lua = mode_pack(&[
        (
            "mode_wisdom_shrine_generic",
            r#"
            local bids = 0
            function GetDesire() bids = bids + 1 return bids == 1 and 0.9 or 0.1 end
            function OnEnd() GetBot().shrine_left = true end
            function Think()
                local bot = GetBot()
                assert(bot:GetActiveMode() == BOT_MODE_WISDOM_SHRINE and bot:GetActiveMode() == 29)
                bot:Action_MoveToLocation(Vector(29, 0, 0))
            end
            "#,
        ),
        (
            "mode_lotus_pool_generic",
            r#"
            function GetDesire() return 0.8 end
            function OnStart() assert(GetBot().shrine_left) end
            function Think()
                local bot = GetBot()
                assert(bot:GetActiveMode() == BOT_MODE_LOTUS_POOL and bot:GetActiveMode() == 30)
                bot:Action_MoveToLocation(Vector(30, 0, 0))
            end
            "#,
        ),
    ]);
    assert_eq!(arbitrations(&mut lua, 2), [[29], [30]]);
}

#[test]
fn a_desire_above_one_beats_a_lower_mode_that_wants_all_of_one() {
    // An emergency override of 1.5 outbids laning at its absolute 1.0. What is no finite number
    // still wants nothing.
    let bid = |mode: &str, desire: &str, spot: i32| {
        format!(
            "function GetDesire() return {desire} end
             function Think()
                 local bot = GetBot()
                 assert(bot:GetActiveMode() == {mode} and bot:GetActiveModeDesire() == {desire})
                 bot:Action_MoveToLocation(Vector({spot}, 0, 0))
             end"
        )
    };
    let laning = bid("BOT_MODE_LANING", "1.0", 1);
    let roaming = bid("BOT_MODE_TEAM_ROAM", "1.5", 15);
    let mut lua = mode_pack(&[
        ("mode_laning_generic", &laning),
        ("mode_team_roam_generic", &roaming),
        (
            "mode_farm_generic",
            "function GetDesire() return 1 / 0 end function Think() error('infinite') end",
        ),
        (
            "mode_ward_generic",
            "function GetDesire() return 0 / 0 end function Think() error('no number') end",
        ),
        (
            "mode_rune_generic",
            "function GetDesire() return -2 end function Think() error('negative') end",
        ),
    ]);
    assert_eq!(arbitrations(&mut lua, 2), [[15], [15]]);
}

#[test]
fn the_greatest_finite_desires_stay_finite_under_the_running_modes_weight() {
    // A tenth on top of the running mode's desire goes past what a number holds. The weight only
    // compares bids: laning holds on against the greatest one, and reads back what it bid.
    let mut lua = mode_pack(&[
        (
            "mode_laning_generic",
            r#"
            local desire = 1.7e308
            function GetDesire() return desire end
            function Think()
                local bot = GetBot()
                assert(bot:GetActiveMode() == BOT_MODE_LANING)
                assert(bot:GetActiveModeDesire() == desire and desire < math.huge)
                bot:Action_MoveToLocation(Vector(1, 0, 0))
            end
            "#,
        ),
        (
            "mode_farm_generic",
            r#"
            local bids = 0
            function GetDesire() bids = bids + 1 return bids == 1 and 1 or 1.7976931348623157e308 end
            function Think() error('the running mode holds on') end
            "#,
        ),
    ]);
    assert_eq!(arbitrations(&mut lua, 3), [[1], [1], [1]]);
}

#[test]
fn the_running_mode_holds_on_against_a_bid_within_a_tenth_above_it() {
    // Dota weighs the mode that runs at 1.1 times its desire: 0.5 holds against 0.54, not 0.56.
    let mut lua = mode_pack(&[
        (
            "mode_laning_generic",
            r#"
            function GetDesire() return 0.5 end
            function Think()
                assert(GetBot():GetActiveModeDesire() == 0.5)
                GetBot():Action_MoveToLocation(Vector(1, 0, 0))
            end
            "#,
        ),
        (
            "mode_farm_generic",
            r#"
            local bids, at = { 0.4, 0.54, 0.56 }, 0
            function GetDesire() at = at + 1 return bids[at] end
            function Think() GetBot():Action_MoveToLocation(Vector(2, 0, 0)) end
            "#,
        ),
    ]);
    assert_eq!(arbitrations(&mut lua, 3), [[1], [1], [2]]);
}
