use crate::support;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_lua::{GcStress, LuaTeam, ScriptKind};
use dotaoss_proto::{Cheat, HeroId, Order, SlotId, Team, Vec2};

fn lua(side: Team, slot: SlotId, source: &[u8]) -> LuaTeam {
    let mut lua = crate::support::default_team(side, slot, HeroId::SHADOW_FIEND);
    lua.set_gc_stress(GcStress::Full);
    lua.add_script(slot, ScriptKind::Takeover, "glyph_queries", source)
        .expect("script");
    lua
}

#[test]
fn glyph_queries_and_action_follow_the_real_cooldown_without_observing_the_other_side() {
    for (index, side) in [(0, Team::Radiant), (1, Team::Dire)] {
        let (mut local, mut sessions) =
            support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
        support::apply_cheats(
            &mut local,
            &mut sessions,
            0,
            &[Cheat::Refresh, Cheat::AllVision { on: true }],
        );
        let slot = SlotId::new(index as u8).expect("slot");
        let mut active=lua(side,slot,br#"
            local phase=0
            function Think()
                phase=phase+1
                local bot=GetBot()
                if phase==1 then
                    assert(GetGlyphCooldown()==0)
                    local enemy=GetUnitList(UNIT_LIST_ENEMY_HEROES)[1]
                    assert(enemy)
                    assert(not pcall(bot.ActionImmediate_Glyph,{}))
                    local ok,reason=pcall(bot.ActionImmediate_Glyph,enemy)
                    assert(not ok and string.find(tostring(reason),'action requires the active bot',1,true))
                    bot:ActionImmediate_Glyph()
                else
                    local cooldown=GetGlyphCooldown()
                    assert(cooldown>0)
                    bot:Action_MoveToLocation(Vector(math.floor(cooldown*30+0.5),200,0))
                end
            end
        "#);
        let first = active.think(&sessions[index]).expect("ready think");
        support::assert_ran_clean(&first);
        assert_eq!(
            first.bots[0].orders,
            vec![IssuedOrder::seat(dotaoss_proto::SeatOrder::Glyph)]
        );
        let outgoing = crate::support::issue(&mut sessions[index], first.bots[0].orders[0].clone());
        let mut commands = [Vec::new(), Vec::new()];
        commands[index].push(outgoing);
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&commands[0], &commands[1]]).expect("activate"))
        {
            assert!(
                !stream.iter().any(|message| matches!(
                    message,
                    dotaoss_proto::ServerMsg::OrderRejected { .. }
                )),
                "glyph accepted"
            );
            support::fold(session, stream);
        }
        let own = sessions[index]
            .current()
            .expect("view")
            .glyphs
            .iter()
            .find(|glyph| glyph.team == side)
            .expect("own glyph");
        assert!(!own.active_for.is_zero());
        let ticks = own.ready_after.expect("observed cooldown");
        assert!(!ticks.is_zero());
        let second = active.think(&sessions[index]).expect("cooling think");
        support::assert_ran_clean(&second);
        assert_eq!(
            second.bots[0].orders,
            vec![IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(
                    9216 + ticks.count() as i32,
                    9416
                ))
            })]
        );
        let foreign = sessions[1 - index]
            .current()
            .expect("other view")
            .glyphs
            .iter()
            .find(|glyph| glyph.team == side)
            .expect("foreign glyph");
        assert!(!foreign.active_for.is_zero() && foreign.ready_after.is_none());
        let mut other=lua(side.enemy(),SlotId::new((1-index) as u8).expect("slot"),br#"function Think() assert(GetGlyphCooldown()==0) GetBot():Action_MoveToLocation(Vector(0,200,0)) end"#);
        let observed = other
            .think(&sessions[1 - index])
            .expect("own other cooldown");
        support::assert_ran_clean(&observed);
        assert_eq!(
            observed.bots[0].orders,
            vec![IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(9216, 9416))
            })]
        );
    }
}
