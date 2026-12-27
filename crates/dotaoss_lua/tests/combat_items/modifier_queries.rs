use crate::support;

use dotaoss_lua::{Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{
    AbilityId, ActionPhase, Beat, CooldownView, EffectId, EffectView, HeroId, Inflictor, SlotId,
    StatusFlags, Team, UnitActionView,
};

fn team() -> LuaTeam {
    support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    )
}

fn assert_script_ran(turn: &dotaoss_lua::TeamTurn) {
    support::assert_move_order(turn, 0, 9339, 9672);
}

#[test]
fn reported_modifiers_supply_names_indices_stacks_remaining_time_and_conditions() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let own = sessions[0].own_hero().expect("hero").id;
    support::advance(&mut sessions[0], |view| {
        let tick = view.tick;
        let unit = view
            .units
            .iter_mut()
            .find(|unit| unit.id == own)
            .expect("hero");
        unit.statuses.bits |= StatusFlags::STUNNED | StatusFlags::INVISIBLE;
        unit.action = Some(UnitActionView {
            began: tick,
            phase: ActionPhase::CastPoint,
            phase_zero: Beat::at(tick),
            inflictor: Some(Inflictor::Ability(AbilityId::RAZE_NEAR)),
        });
        unit.effects = vec![
            EffectView {
                effective_controls: 0,
                id: EffectId::STUNNED,
                key: 0,
                time: Some(CooldownView {
                    left: dotaoss_proto::Ticks::new(75),
                    total: dotaoss_proto::Ticks::new(150),
                }),
                stacks: None,
                caster: None,
                inflictor: None,
            },
            EffectView {
                effective_controls: 0,
                id: EffectId::ILLUSION,
                key: 0,
                time: None,
                stacks: Some(7),
                caster: Some(own),
                inflictor: None,
            },
        ];
    });
    let mut lua = team();
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "modifier_data", br#"
        function Think()
            local unit = GetBot()
            assert(unit:NumModifiers() == 2)
            assert(unit:HasModifier('modifier_stunned') and unit:HasModifier('modifier_illusion'))
            assert(not unit:HasModifier('modifier_not_reported'))
            assert(unit:GetModifierByName('modifier_stunned') == 0)
            assert(unit:GetModifierByName('modifier_illusion') == 1)
            assert(unit:GetModifierByName('modifier_not_reported') == -1)
            assert(unit:GetModifierName(0) == 'modifier_stunned' and unit:GetModifierName(1) == 'modifier_illusion')
            assert(unit:GetModifierRemainingDuration(0) == 2.5 and unit:GetModifierRemainingDuration(1) == -1)
            assert(unit:GetModifierStackCount(0) == 0 and unit:GetModifierStackCount(1) == 7)
            assert(unit:IsIllusion() and unit:IsStunned() and unit:IsInvisible() and unit:IsCastingAbility())
            assert(not unit:IsCreep() and not unit:IsTower())
            unit:Action_MoveToLocation(Vector(123,456,0))
        end
    "#).expect("script");
    assert_script_ran(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn modifier_queries_reject_forged_receivers_and_malformed_names_and_indices() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team();
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "modifier_boundaries", br#"
        function Think()
            local unit = GetBot()
            for _, name in ipairs({'HasModifier','NumModifiers','GetModifierByName','GetModifierName',
                'GetModifierRemainingDuration','GetModifierStackCount','IsIllusion','IsStunned',
                'IsInvisible','IsCastingAbility','IsCreep','IsTower'}) do
                local method = unit[name]
                assert(type(method) == 'function' and not pcall(method, {}, 0))
            end
            assert(unit:GetModifierStackCount(-1) == -1)
            assert(not pcall(unit.GetModifierRemainingDuration, unit, -1))
            for _, value in ipairs({0.5,1e300,-1e300,0/0,math.huge,-math.huge,{}}) do
                for _, name in ipairs({'GetModifierName','GetModifierRemainingDuration','GetModifierStackCount'}) do
                    assert(not pcall(unit[name], unit, value))
                end
            end
            local ok, reason = pcall(unit.GetModifierName, unit, -1)
            assert(not ok and string.find(tostring(reason), 'integer within bounds expected', 1, true))
            for _, value in ipairs({0,1e300,0/0,math.huge,{}}) do
                assert(not pcall(unit.HasModifier, unit, value))
                assert(not pcall(unit.GetModifierByName, unit, value))
            end
            assert(not unit:IsIllusion() and not unit:IsStunned() and not unit:IsCastingAbility())
            unit:Action_MoveToLocation(Vector(123,456,0))
        end
    "#).expect("script");
    assert_script_ran(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn visible_creeps_and_towers_have_their_received_unit_kinds() {
    let (_, sessions, _) = support::durable_creep_encounter(HeroId::SHADOW_FIEND);
    let mut lua = team();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "unit_kinds",
        br#"
        function Think()
            local creeps = GetBot():GetNearbyCreeps(1600,true)
            assert(#creeps > 0)
            for _, creep in ipairs(creeps) do assert(creep:IsCreep() and not creep:IsTower()) end
            local tower = GetTower(GetTeam(), TOWER_MID_1)
            assert(tower and tower:IsTower() and not tower:IsCreep())
            GetBot():Action_MoveToLocation(Vector(123,456,0))
        end
    "#,
    )
    .expect("script");
    assert_script_ran(&lua.think(&sessions[0]).expect("think"));
}

#[test]
fn an_absent_modifier_stack_sentinel_does_not_cancel_the_body_order() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = team();
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "absent_modifier",
        br#"
        function Think()
            local unit = GetBot()
            local absent = unit:GetModifierByName('modifier_not_reported')
            assert(absent == -1 and unit:GetModifierStackCount(absent) == -1)
            assert(unit:GetModifierStackCount(2147483647) == -1)
            assert(unit:GetModifierStackCount(-2147483648) == -1)
            unit:Action_MoveToLocation(Vector(123,456,0))
        end
    "#,
    )
    .expect("script");
    assert_script_ran(&lua.think(&sessions[0]).expect("think"));
}

fn effect(id: EffectId) -> EffectView {
    EffectView {
        effective_controls: 0,
        id,
        key: 0,
        time: Some(CooldownView {
            left: dotaoss_proto::Ticks::new(90),
            total: dotaoss_proto::Ticks::new(90),
        }),
        stacks: None,
        caster: None,
        inflictor: None,
    }
}

/// IsMuted uses the body's resolved condition alongside its reported effects.
#[test]
fn is_muted_reports_the_received_status_flag() {
    for (shown, muted) in [
        (vec![], false),
        (vec![effect(EffectId(191))], false),
        (vec![effect(EffectId::DOOM)], true),
        (vec![effect(EffectId::DUEL)], true),
        (vec![effect(EffectId::LION_VOODOO)], true),
        (vec![effect(EffectId::STUNNED)], false),
    ] {
        let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let own = sessions[0].own_hero().expect("hero").id;
        support::advance(&mut sessions[0], |view| {
            let unit = view
                .units
                .iter_mut()
                .find(|unit| unit.id == own)
                .expect("hero");
            unit.effects = shown.clone();
            if muted {
                unit.statuses.bits |= dotaoss_proto::StatusFlags::MUTED;
            }
        });
        let mut lua = team();
        let script = format!(
            "function Think()
                assert(GetBot():IsMuted() == {muted})
                assert((math.floor(GetBot():GetStatusFlags() / 65536) % 2 ~= 0) == {muted})
                GetBot():Action_MoveToLocation(Vector(123,456,0))
            end"
        );
        lua.add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "is_muted",
            script.as_bytes(),
        )
        .expect("script");
        assert_script_ran(&lua.think(&sessions[0]).expect("think"));
    }
}
