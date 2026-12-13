use crate::support;
use dotaoss_lua::{Limits, ScriptKind};
use dotaoss_proto::{HeroId, SlotId, Team};

#[test]
fn visible_towers_report_their_engine_unit_names() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId(0), ScriptKind::Takeover, "tower_names", br#"
        function Think()
            for team=2,3 do
                local faction=team==2 and 'goodguys' or 'badguys'
                for tower=0,10 do
                    local tier=tower<9 and tower%3+1 or 4
                    local lane=tower<3 and 'top' or tower<6 and 'mid' or 'bot'
                    local suffix=tier==4 and '' or '_'..lane
                    assert(GetTower(team,tower):GetUnitName()=='npc_dota_'..faction..'_tower'..tier..suffix,'tower unit name')
                end
            end
        end
    "#).expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn the_first_solo_mid_wave_reports_canonical_creep_names() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let position = sessions[0].map().creep_spawns[0][usize::from(dotaoss_core::rules::LANE_MID)];
    for _ in 0..=sessions[0].statics().metadata().rules.pregame_ticks + 1 {
        let order = sessions[0]
            .issue(dotaoss_client::IssuedOrder::hero(
                dotaoss_proto::Order::Move {
                    target: dotaoss_proto::Target::Pos(position),
                },
            ))
            .expect("order");
        let streams = local.step(&[&[order], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId(0), ScriptKind::Takeover, "creep_names", br#"
        function Think()
            local creeps=GetBot():GetNearbyCreeps(1600,false)
            assert(#creeps>0,'first wave is nearby')
            for _,creep in ipairs(creeps) do
                local name=creep:GetUnitName()
                assert(string.find(name,'npc_dota_creep_goodguys_',1,true)==1 or name=='npc_dota_goodguys_siege','creep unit name')
            end
        end
    "#).expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn demo_creeps_keep_their_npc_faction_and_upgrade_names_on_the_custom_team() {
    use dotaoss_client::IssuedOrder;
    use dotaoss_proto::{Cheat, CreepTier, DemoUnit, Order, UnitKind};
    let (mut local, mut sessions) = support::local_hero_demo_with_cheats(&[Team::Radiant]);
    for tier in [CreepTier::Normal, CreepTier::Super, CreepTier::Mega] {
        support::step_issued(
            &mut local,
            &mut sessions,
            0,
            &[IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::DemoSpawnUnit {
                    unit: DemoUnit::LaneCreep {
                        kind: UnitKind::CreepRanged,
                        tier,
                    },
                },
            })],
        );
    }
    let hero = sessions[0]
        .current()
        .unwrap()
        .player(SlotId(0))
        .unwrap()
        .hero;
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId(0),
        hero,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "demo_unit_names",
        br#"
        function Think()
            local expected = {
                npc_dota_creep_goodguys_ranged = true,
                npc_dota_creep_goodguys_ranged_upgraded = true,
                npc_dota_creep_goodguys_ranged_upgraded_mega = true,
            }
            local count = 0
            for _,unit in ipairs(GetUnitList(UNIT_LIST_ALL)) do
                if unit:GetTeam() == 6 then
                    local name = unit:GetUnitName()
                    assert(expected[name], 'demo NPC name: '..tostring(name))
                    expected[name] = nil
                    count = count + 1
                end
            end
            assert(count == 3, 'all three creep tiers are visible')
        end
    "#,
    )
    .expect("script");
    support::assert_ran_clean(&lua.think(&sessions[0]).expect("think"));
}
