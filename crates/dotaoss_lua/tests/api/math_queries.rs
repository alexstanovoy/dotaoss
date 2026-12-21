use crate::support;

use dotaoss_lua::{Limits, ScriptKind};
use dotaoss_proto::{HeroId, Order, SlotId, Team, Vec2};

#[test]
fn min_and_max_compare_two_engine_floats_and_reject_operands_that_are_not_numbers() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "math_queries", br#"
        function Think()
            assert(type(Min) == 'function' and type(Max) == 'function')
            assert(not pcall(Min,'1',2) and not pcall(Max,'-3',-2))
            assert(Min(0.5,0.66) == 0.5 and Min(0.66,0.5) == 0.5)
            assert(Max(-0.5,-0.66) == -0.5 and Max(-0.66,-0.5) == -0.5)
            assert(Min(-1.25,2.5) == -1.25 and Max(-1.25,2.5) == 2.5)
            assert(Min(0,0) == 0 and Max(0,0) == 0)
            assert(Min(1.25,1.25) == 1.25 and Max(1.25,1.25) == 1.25)
            local upper = 3.4028234663852886e38
            assert(Min(-upper,upper) == -upper and Max(-upper,upper) == upper)
            for _, method in ipairs({Min,Max}) do
                for _, bad in ipairs({'1',{},false,GetBot()}) do
                    assert(not pcall(method,bad,1))
                    assert(not pcall(method,1,bad))
                end
                assert(not pcall(method))
                assert(not pcall(method,1))
                local ok, reason = pcall(method,{},1)
                assert(not ok and string.find(tostring(reason),'number expected',1,true))
            end
            -- Dota takes any float: infinities compare, a NaN answers as the engine's own comparison does.
            assert(Min(math.huge,1) == 1 and Max(math.huge,1) == math.huge)
            assert(Min(-math.huge,1) == -math.huge and Max(-math.huge,1) == 1)
            assert(Min(1e300,1) == 1 and Max(1e300,1) == 1e300)
            assert(Min(0/0,1) == 1)
            GetBot():Action_MoveToLocation(Vector(123,456,0))
        end
    "#).expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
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
