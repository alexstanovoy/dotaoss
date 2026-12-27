use crate::support;
use dotaoss_lua::{Keys, Limits, ScriptKind};
use dotaoss_proto::{HeroId, SlotId, Team};
#[test]
fn lane_front_empty_creeps_and_tower_fronts_are_viewer_relative_on_both_sides() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for (index, session) in sessions.iter().enumerate() {
        let mut lua = support::seat_team(
            session.team(),
            SlotId::new(index as u8).expect("slot"),
            HeroId::SHADOW_FIEND,
            Limits::DEFAULT,
            Keys {
                hash: [1, 2],
                random: 3,
            },
        );
        lua.add_script(
            SlotId::new(index as u8).expect("slot"),
            ScriptKind::Takeover,
            "lane_front",
            br#"function Think()
    assert(GetLaneFrontAmount(GetTeam(),LANE_MID,true)==0)
    assert(GetLaneFrontAmount(GetOpposingTeam(),LANE_MID,true)==1)
    local front=GetLaneFrontAmount(GetTeam(),LANE_MID,false)
    assert(front>0 and front<0.5)
    assert(GetLaneFrontAmount(GetTeam(),99,true)==0)
    assert(not pcall(GetLaneFrontAmount,GetTeam(),LANE_MID,{}))
  end"#,
        )
        .unwrap();
        let result = lua.think(session).unwrap();
        support::assert_ran_clean(&result);
    }
}

#[test]
fn observed_creeps_advance_the_front_without_waiting_for_waves() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{Cheat, Vec2};
    for index in 0..2 {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        let command = crate::support::issue(
            &mut sessions[index],
            IssuedOrder::cheat(Cheat::CreateCreeps {
                enemy: false,
                at: Vec2::from_ints(9216, 9216),
            }),
        );
        let mut commands = [Vec::new(), Vec::new()];
        commands[index].push(command);
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&commands[0], &commands[1]]).unwrap())
        {
            support::fold(session, stream);
        }
        let mut lua = support::seat_team(
            sessions[index].team(),
            SlotId::new(index as u8).expect("slot"),
            HeroId::SHADOW_FIEND,
            Limits::DEFAULT,
            Keys {
                hash: [1, 2],
                random: 3,
            },
        );
        lua.add_script(SlotId::new(index as u8).expect("slot"),ScriptKind::Takeover,"front_wave",b"function Think() local front=GetLaneFrontAmount(GetTeam(),LANE_MID,true); assert(front>0 and front<1) end").unwrap();
        let turn = lua.think(&sessions[index]).unwrap();
        support::assert_ran_clean(&turn);
    }
}

#[test]
fn full_map_pregame_fronts_start_at_each_sides_living_lane_towers() {
    let (_, sessions) =
        support::local_on_map(&[Team::Radiant, Team::Dire], dotaoss_proto::MapId(0));
    for (slot, session) in sessions.iter().enumerate() {
        let slot = SlotId::new(slot as u8).expect("slot");
        let mut lua = support::default_team(session.team(), slot, HeroId::SHADOW_FIEND);
        lua.add_script(
            slot,
            ScriptKind::Takeover,
            "full_map_fronts",
            br#"
            function Think()
                assert(DotaTime() < 0)
                for lane,tierOne in ipairs({TOWER_TOP_1, TOWER_MID_1, TOWER_BOT_1}) do
                    local tower = GetTower(GetTeam(), tierOne)
                    assert(tower)
                    local proj = GetLocationAlongLane(lane, GetAmountAlongLane(lane, tower:GetLocation()).amount)
                    local front = GetLaneFrontLocation(GetTeam(), lane, 0)
                    assert(((front.x - proj.x)^2 + (front.y - proj.y)^2)^0.5 < 1)
                end
            end
        "#,
        )
        .unwrap();
        let turn = lua.think(session).unwrap();
        support::assert_ran_clean(&turn);
    }
}
