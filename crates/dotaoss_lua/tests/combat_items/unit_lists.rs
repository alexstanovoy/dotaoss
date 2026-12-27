use crate::support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{LuaTeam, ScriptKind};
use dotaoss_proto::{
    Cheat, CreepTier, DemoUnit, HeroId, ItemId, ItemSlot, Order, SlotId, Target, Team, UnitKind,
    Vec2,
};
use dotaoss_world::local::LocalMatch;

fn assert_script_ran(turn: &dotaoss_lua::TeamTurn, x: i32, y: i32) {
    support::assert_move_order(turn, 0, x, y);
}

fn team(side: Team, slot: SlotId) -> LuaTeam {
    crate::support::default_team(side, slot, HeroId::SHADOW_FIEND)
}

fn move_both(local: &mut LocalMatch, sessions: &mut [BotSession], positions: [Vec2; 2]) {
    let orders: Vec<_> = sessions
        .iter_mut()
        .zip(positions)
        .map(|(session, position)| {
            crate::support::issue(
                session,
                IssuedOrder::hero(Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(position),
                }),
            )
        })
        .collect();
    let streams = local.step(&[&orders[0..1], &orders[1..2]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
}

fn sees_enemy(session: &BotSession) -> bool {
    session
        .current()
        .expect("view")
        .units
        .iter()
        .any(|unit| unit.kind == UnitKind::Hero && unit.team == session.enemy())
}

#[test]
fn global_unit_lists_include_visible_units_and_drop_remembered_enemies_from_both_sides() {
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        support::apply_cheats(
            &mut local,
            &mut sessions,
            0,
            &[Cheat::CreepSpawning { on: false }],
        );
        let slot = SlotId::new(index as u8).expect("slot");
        let mut lua = team(side, slot);
        lua.add_script(slot, ScriptKind::Takeover, "visible_lists", br#"
            local phase, enemy = 0, nil
            local function same(left, right)
                return left.x == right.x and left.y == right.y and left.z == right.z
            end
            function Think()
                phase = phase + 1
                local bot = GetBot()
                assert(type(bot.GetOrigin) == 'function')
                assert(same(bot:GetOrigin(), bot:GetLocation()))
                local ok, reason = pcall(bot.GetOrigin, {})
                assert(not ok and string.find(tostring(reason), 'unit handle expected', 1, true))
                assert(not pcall(bot.GetOrigin, setmetatable({}, {__index=bot})))
                local own = GetUnitList(UNIT_LIST_ALLIED_HEROES)
                assert(#own == 1 and own[1] == GetBot())
                local enemies = GetUnitList(UNIT_LIST_ENEMY_HEROES)
                if phase == 2 then
                    assert(#enemies == 1 and enemies[1]:GetTeam() == GetOpposingTeam())
                    enemy = enemies[1]
                    assert(same(enemy:GetOrigin(), enemy:GetLocation()))
                else
                    assert(#enemies == 0)
                    if phase >= 3 then
                        assert(enemy and not enemy:CanBeSeen())
                        if phase == 3 then assert(same(enemy:GetOrigin(), enemy:GetLocation()))
                        else
                            for _, name in ipairs({'GetOrigin','GetLocation'}) do
                                local ok, reason = pcall(enemy[name],enemy)
                                assert(not ok and string.find(tostring(reason),'unit is no longer known',1,true))
                            end
                        end
                    end
                end
                for _, unit in ipairs(GetUnitList(UNIT_LIST_ALL)) do assert(unit:CanBeSeen()) end
                for _, unit in ipairs(GetUnitList(UNIT_LIST_ALLIES)) do assert(unit:GetTeam() == GetTeam()) end
                for _, unit in ipairs(GetUnitList(UNIT_LIST_ENEMIES)) do assert(unit:GetTeam() == GetOpposingTeam()) end
                local buildings = GetUnitList(UNIT_LIST_ALLIED_BUILDINGS)
                local tower, found = GetTower(GetTeam(), TOWER_MID_1), false
                for _, unit in ipairs(buildings) do
                    assert(not unit:IsHero() and unit:GetTeam() == GetTeam())
                    if unit == tower then found = true end
                end
                assert(tower and found)
                GetBot():Action_MoveToLocation(Vector(100+phase,200,0))
            end
        "#).expect("script");
        let turn = lua.think(&sessions[index]).expect("initial view");
        assert_script_ran(&turn, 9317, 9416);
        let center = Vec2::from_ints(9216, 9216);
        for _ in 0..3600 {
            if sees_enemy(&sessions[index]) {
                break;
            }
            move_both(&mut local, &mut sessions, [center; 2]);
        }
        assert!(
            sees_enemy(&sessions[index]),
            "the ordinary moves reached enemy vision"
        );
        let turn = lua.think(&sessions[index]).expect("visible enemy");
        assert_script_ran(&turn, 9318, 9416);
        let observed_enemy = sessions[index]
            .current()
            .expect("view")
            .units
            .iter()
            .find(|unit| unit.kind == UnitKind::Hero && unit.team == sessions[index].enemy())
            .expect("visible enemy")
            .id;
        let positions = [
            dotaoss_core::fountain_pos(sessions[index].map(), Team::Radiant),
            dotaoss_core::fountain_pos(sessions[index].map(), Team::Dire),
        ];
        for _ in 0..1800 {
            if !sees_enemy(&sessions[index]) {
                break;
            }
            move_both(&mut local, &mut sessions, positions);
        }
        assert!(
            !sees_enemy(&sessions[index]),
            "the enemy left this side's sight"
        );
        assert!(
            sessions[index].entity(observed_enemy).is_some(),
            "the hidden enemy is still remembered"
        );
        let turn = lua.think(&sessions[index]).expect("hidden enemy");
        assert_script_ran(&turn, 9319, 9416);
        let mut view = sessions[index].current().expect("view").clone();
        view.tick = view.tick.saturating_add(dotaoss_proto::Ticks::new(481));
        support::ingest_tick(&mut sessions[index], view, Vec::new());
        assert!(sessions[index].entity(observed_enemy).is_none());
        let turn = lua.think(&sessions[index]).expect("forgotten enemy");
        assert_script_ran(&turn, 9320, 9416);
    }
}

#[test]
fn unit_lists_classify_visible_creeps_wards_buildings_and_neutrals() {
    use dotaoss_core::NeutralKind;

    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    let position = support::OPEN_MID;
    support::apply_cheats(
        &mut local,
        &mut sessions,
        0,
        &[
            Cheat::CreepSpawning { on: false },
            Cheat::AllVision { on: true },
            Cheat::Teleport { at: position },
            Cheat::SpawnUnit {
                unit: DemoUnit::LaneCreep {
                    kind: dotaoss_proto::LaneCreepKind::MELEE,
                    tier: CreepTier::Normal,
                },
                team: Team::Radiant,
                at: position + Vec2::from_ints(100, 0),
            },
            Cheat::SpawnUnit {
                unit: DemoUnit::LaneCreep {
                    kind: dotaoss_proto::LaneCreepKind::MELEE,
                    tier: CreepTier::Normal,
                },
                team: Team::Dire,
                at: position + Vec2::from_ints(200, 0),
            },
            Cheat::SpawnUnit {
                unit: DemoUnit::Neutral {
                    id: NeutralKind::Kobold.id(),
                },
                team: Team::Neutral,
                at: position + Vec2::from_ints(300, 0),
            },
            Cheat::Item {
                item: ItemId::SENTRY_WARD,
            },
        ],
    );
    support::apply_cheats(
        &mut local,
        &mut sessions,
        1,
        &[
            Cheat::Teleport {
                at: position + Vec2::from_ints(-100, 100),
            },
            Cheat::Item {
                item: ItemId::SENTRY_WARD,
            },
        ],
    );
    // Both teams place a Sentry Ward within true-sight range of each other so Radiant sees
    // exactly 1 allied ward and 1 enemy Sentry Ward (while AllVision reveals Dire's base fillers).
    let rad_place = support::issue(
        &mut sessions[0],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::Pos(position + Vec2::from_ints(0, 100)),
        }),
    );
    let dire_place = support::issue(
        &mut sessions[1],
        IssuedOrder::hero(Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::Pos(position + Vec2::from_ints(100, 100)),
        }),
    );
    support::step_accepted(&mut local, &mut sessions, &[&[rad_place], &[dire_place]]);
    for _ in 0..20 {
        let units = &sessions[0].current().expect("view").units;
        if units
            .iter()
            .any(|u| u.kind == UnitKind::WardSentry && u.team == Team::Radiant)
            && units
                .iter()
                .any(|u| u.kind == UnitKind::WardSentry && u.team == Team::Dire)
        {
            break;
        }
        support::advance_sessions(&mut local, &mut sessions, 1);
    }
    assert!(
        sessions[0]
            .current()
            .expect("view")
            .units
            .iter()
            .any(|unit| unit.kind == dotaoss_proto::UnitKind::WardSentry && unit.team == Team::Dire),
        "the fixture reveals the enemy ward"
    );
    let mut lua = team(Team::Radiant, SlotId::of::<0>());
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "unit_categories",
        br#"
        function Think()
            assert(#GetUnitList(UNIT_LIST_ALLIED_CREEPS) == 1)
            assert(#GetUnitList(UNIT_LIST_ENEMY_CREEPS) == 1)
            assert(#GetUnitList(UNIT_LIST_NEUTRAL_CREEPS) == 1)
            assert(#GetUnitList(UNIT_LIST_ALLIED_WARDS) == 1)
            assert(#GetUnitList(UNIT_LIST_ENEMY_WARDS) == 1)
            local found = false
            for _, unit in ipairs(GetUnitList(UNIT_LIST_ENEMY_BUILDINGS)) do
                if unit:GetUnitName() == 'npc_dota_badguys_fillers' then found = true end
            end
            assert(found)
            for _, unit in ipairs(GetUnitList(UNIT_LIST_ENEMIES)) do
                assert(unit:GetTeam() == TEAM_DIRE)
            end
            GetBot():Action_MoveToLocation(Vector(123,456,0))
        end
    "#,
    )
    .expect("script");
    assert_script_ran(&lua.think(&sessions[0]).expect("think"), 9339, 9672);
}

#[test]
fn global_unit_lists_reject_invalid_categories_and_return_independent_tables() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team(Team::Radiant, SlotId::of::<0>());
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "list_boundaries",
        br#"
        function Think()
            assert(type(GetUnitList) == 'function')
            for _, value in ipairs({-1,15,0.5,1e300,-1e300,0/0,math.huge,-math.huge,{}}) do
                assert(not pcall(GetUnitList, value))
            end
            local first = GetUnitList(UNIT_LIST_ALLIED_HEROES)
            assert(#first == 1 and first[1] == GetBot())
            first[1] = {}
            local second = GetUnitList(UNIT_LIST_ALLIED_HEROES)
            assert(second ~= first and second[1] == GetBot())
            assert(#GetUnitList(UNIT_LIST_NEUTRAL_CREEPS) == 0)
            assert(type(GetUnitList(UNIT_LIST_ALLIED_OTHER)) == 'table')
            assert(type(GetUnitList(UNIT_LIST_ENEMY_OTHER)) == 'table')
            assert(#GetUnitList(UNIT_LIST_THINKERS) == 0)
            GetBot():Action_MoveToLocation(Vector(123,456,0))
        end
    "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    assert_script_ran(&turn, 9339, 9672);
}
