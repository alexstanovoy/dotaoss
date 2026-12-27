//! A host that asks a team what it would do, and plays the hero by a plan of its own.
use crate::support;
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::DOTA_ID;
use dotaoss_lua::ScriptKind;
use dotaoss_proto::{AttackTarget, Cheat, Order, SlotId, Team, Vec2};

const FIGHTER: &str = r#"
function Think()
    local bot, weakest = GetBot(), nil
    for _, creep in ipairs(bot:GetNearbyCreeps(1200, true)) do
        if weakest == nil or creep:GetHealth() < weakest:GetHealth() then weakest = creep end
    end
    bot:Action_AttackUnit(weakest, false)
end
"#;

#[test]
fn a_team_whose_hero_orders_are_never_sent_says_on_every_tick_whom_the_hero_should_attack() {
    let (mut local, mut sessions) =
        support::local_with_cheats(&[Team::Radiant, Team::Dire], DOTA_ID);
    let at = support::OPEN_MID;
    let creeps = |east| Cheat::CreateCreeps {
        enemy: true,
        at: at + Vec2::from_ints(east, 0),
    };
    let stage = [Cheat::Teleport { at }, creeps(500), creeps(700)];
    support::apply_cheats(&mut local, &mut sessions, 0, &stage);
    let mut lua = support::sf_team();
    let seat = SlotId::of::<0>();
    lua.add_script(seat, ScriptKind::Takeover, "fighter", FIGHTER.as_bytes())
        .expect("script");

    let mut advised = Vec::new();
    for tick in 0..240 {
        let turn = lua.think(&sessions[0]).expect("a turn");
        support::assert_ran_clean(&turn);
        let advice = turn.bots[0].orders.last().and_then(IssuedOrder::unit_order);
        let Some(&Order::Attack {
            target: AttackTarget::Unit(target),
        }) = advice
        else {
            panic!("no advice on tick {tick}: {advice:?}");
        };
        let view = sessions[0].current().expect("a view");
        let creeps = view.units.iter().filter(|unit| {
            unit.team == Team::Dire && dotaoss_core::kind_def(unit.kind).creep && unit.hp > 0
        });
        let weakest = creeps.map(|unit| unit.hp).min();
        let health = view.unit(target).map(|unit| unit.hp);
        assert_eq!(health, weakest, "stale advice on tick {tick}");
        if advised.last() != Some(&target) {
            advised.push(target);
        }
        let own_plan = IssuedOrder::hero(Order::Attack {
            target: AttackTarget::Pos(at + Vec2::from_ints(600, 0)),
        });
        support::step_issued(&mut local, &mut sessions, 0, &[own_plan]);
        lua.forget_hero_actions();
    }
    assert!(advised.len() > 1, "nothing changed in the fight");
}
