use crate::support;

use dotaoss_lua::{GcStress, ScriptKind};
use dotaoss_proto::{HeroId, Order, SlotId, Team, Vec2};

#[test]
fn solo_mid_reports_its_engine_mode_and_assigned_mid_lane_on_both_sides() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let slot = SlotId::new(index as u8).expect("slot");
        let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
        lua.set_gc_stress(GcStress::Full);
        lua.add_script(
            slot,
            ScriptKind::Takeover,
            "match_metadata",
            br#"
            function Think()
                assert(type(GetGameMode) == 'function' and GetGameMode() == 21)
                local bot = GetBot()
                assert(bot:GetAssignedLane() == 2 and LANE_MID == 2)
                local tower = GetTower(GetTeam(), TOWER_MID_1)
                assert(tower and tower:GetAssignedLane() == 0)
                local method = bot.GetAssignedLane
                local ok, reason = pcall(method, {})
                assert(not ok and string.find(tostring(reason), 'unit handle expected', 1, true))
                assert(not pcall(method, setmetatable({}, {__index=bot})))
                bot:Action_MoveToLocation(Vector(123,456,0))
            end
        "#,
        )
        .expect("script");
        let turn = lua.think(&sessions[index]).expect("think");
        support::assert_ran_clean(&turn);
        assert_eq!(turn.bots[0].orders.len(), 1);
        assert_eq!(
            turn.bots[0].orders[0]
                .unit_order()
                .cloned()
                .expect("unit order"),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9339, 9672))
            }
        );
    }
}

#[test]
fn a_non_solo_mid_map_rejects_an_unmapped_engine_mode_and_has_no_lane_assignment() {
    let (_, sessions) =
        support::local_on_map(&[Team::Radiant, Team::Dire], dotaoss_proto::MapId(1));
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let slot = SlotId::new(index as u8).expect("slot");
        let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
        lua.add_script(slot, ScriptKind::Takeover, "unmapped_engine_mode", br#"
            function Think()
                local ok, reason = pcall(GetGameMode)
                assert(not ok and string.find(tostring(reason), 'the configured map has no engine game-mode mapping', 1, true))
                assert(GetBot():GetAssignedLane() == 0)
                GetBot():Action_MoveToLocation(Vector(123,456,0))
            end
        "#).expect("script");
        let turn = lua.think(&sessions[index]).expect("think");
        support::assert_ran_clean(&turn);
        assert_eq!(turn.bots[0].orders.len(), 1);
        assert_eq!(
            turn.bots[0].orders[0]
                .unit_order()
                .cloned()
                .expect("unit order"),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9339, 9672))
            }
        );
    }
}
