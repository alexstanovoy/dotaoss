//! Spell estimates read the upgrades the script's side is told of its own heroes.

use crate::support;

use dotaoss_bot_sdk::{AbilityEvalContext, AbilityObservation, ability_damage_projection_with};
use dotaoss_lua::{Limits, ScriptKind};
use dotaoss_proto::{AbilityId, HeroId, HeroUpgrades, Order, SlotId, Team, UnitView};

/// A damaging hero ability whose damage a consumed Shard raises, as the client projects it.
fn shard_boosted(actor: &UnitView) -> AbilityId {
    dotaoss_core::ABILITIES
        .iter()
        .filter(|def| {
            !def.passive && !def.toggle() && dotaoss_core::NeutralAbility::of(def.id).is_none()
        })
        .map(|def| def.id)
        .find(|&id| {
            let observation = AbilityObservation {
                actor,
                target: actor,
                clock: 0,
                schedule: dotaoss_core::rules::Schedule::of(0),
            };
            let mut ctx = AbilityEvalContext::from_unit(actor);
            let plain = ability_damage_projection_with(id, 1, 3.0, observation, &ctx);
            ctx.shard = true;
            let boosted = ability_damage_projection_with(id, 1, 3.0, observation, &ctx);
            plain
                .zip(boosted)
                .is_some_and(|(plain, boosted)| boosted.amount > plain.amount)
        })
        .expect("an ability whose damage a Shard raises")
}

/// The script's estimate of its hero's spells on itself, with or without a consumed Shard told.
fn estimate(shard: bool) -> i32 {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let own = sessions[0].own_hero().expect("hero").clone();
    let ability = shard_boosted(&own);
    support::advance(&mut sessions[0], |view| {
        let unit = view
            .units
            .iter_mut()
            .find(|unit| unit.id == own.id)
            .expect("hero");
        let mut held = unit.abilities[0];
        held.id = ability;
        held.level = Some(1);
        held.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        unit.abilities = vec![held];
        let player = view
            .players
            .iter_mut()
            .find(|p| p.slot == SlotId::of::<0>())
            .expect("seat");
        player.set_upgrades(Some(HeroUpgrades {
            shard,
            ..player.upgrades().unwrap_or_default()
        }));
    });
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "estimate",
        br#"
        function Think()
            local bot = GetBot()
            local damage = bot:GetEstimatedDamageToTarget(false, bot, 3, DAMAGE_TYPE_ALL)
            bot:Action_MoveToLocation(Vector(damage, 0, 0))
        end
    "#,
    )
    .expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
    match turn.bots[0].orders[0].unit_order() {
        Some(Order::Move {
            target: dotaoss_proto::NavTarget::Pos(at),
        }) => at.x.to_int(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_consumed_shard_its_side_is_told_of_raises_the_spell_estimate() {
    assert!(estimate(true) > estimate(false));
}
