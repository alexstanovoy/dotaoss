//! Parity v4 s04 — Lua scripting API parity tests for assigned Scope A/B findings.

mod support;

use dotaoss_client::IssuedOrder;
use dotaoss_core::NeutralKind;
use dotaoss_lua::ScriptKind;
use dotaoss_proto::{Cheat, DemoUnit, Order, SlotId, Team};

#[test]
fn odobenus_frostmage_lua_ability_uses_dota_key_warpine_raider_seed_shot() {
    let (mut local, mut sessions) =
        support::local_solo_mid_with_cheats(&[Team::Radiant, Team::Dire]);
    support::step_issued(
        &mut local,
        &mut sessions,
        0,
        &[
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::Teleport {
                    at: support::OPEN_MID,
                },
            }),
            IssuedOrder::hero(Order::Cheat {
                cheat: Cheat::DemoSpawnUnit {
                    unit: DemoUnit::Neutral {
                        id: NeutralKind::OdobenusFrostmage.id(),
                    },
                },
            }),
        ],
    );
    support::advance_sessions(&mut local, &mut sessions, 2);

    // Confirm on the client snapshot that the neutral is visible before running Lua.
    let view = sessions[0].current().expect("current view");
    assert!(
        view.units
            .iter()
            .any(|u| u.neutral_creep == Some(NeutralKind::OdobenusFrostmage.id())),
        "setup precondition: Odobenus Frostmage must be visible in Radiant snapshot"
    );

    let source = r#"
        function Think()
            local frostmage = nil
            for _, unit in ipairs(GetUnitList(UNIT_LIST_ALL)) do
                if unit:GetUnitName() == "npc_dota_neutral_odobenus_frostmage" then
                    frostmage = unit
                    break
                end
            end
            assert(frostmage ~= nil, "setup precondition: Odobenus Frostmage handle not found in GetUnitList")
            local ab = frostmage:GetAbilityInSlot(0)
            assert(ab ~= nil and not ab:IsNull(), "setup precondition: Odobenus Frostmage slot 0 ability missing")
            local name = ab:GetName()
            assert(
                name == "warpine_raider_seed_shot",
                "Odobenus Frostmage Snowball Shot must expose Dota 7.42a script key 'warpine_raider_seed_shot', got '" .. tostring(name) .. "'"
            )
            local looked_up = frostmage:GetAbilityByName("warpine_raider_seed_shot")
            assert(
                looked_up ~= nil and not looked_up:IsNull(),
                "GetAbilityByName('warpine_raider_seed_shot') must resolve on Odobenus Frostmage"
            )
        end
    "#;

    let mut lua = support::sf_team();
    lua.add_script(
        SlotId(0),
        ScriptKind::Takeover,
        "odobenus_frostmage_ability_key",
        source.as_bytes(),
    )
    .expect("script");
    let turn = lua
        .think(&sessions[0])
        .expect("think with Odobenus Frostmage visible");
    support::assert_ran_clean(&turn);
}
