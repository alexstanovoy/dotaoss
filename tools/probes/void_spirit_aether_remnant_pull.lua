-- Auto-generated Dota 7.42a VScript oracle scenario
-- Scenario: probe::void_spirit::aether_remnant_pull_status_flags
-- Reproducible live probe for S5-181 (W3-H10): verifies the exact status flags set by live Dota's
-- `modifier_void_spirit_aether_remnant_pull` (`IsStunned=false`, `IsSilenced=true`,
-- `IsCommandRestricted=true`, `IsRooted=false`, `IsTaunted=false`).
-- Run via:
--   python3 tools/vscript_oracle.py --work-dir /tmp/probe \
--     --scenarios tools/probes/void_spirit_aether_remnant_pull.lua --out-json /tmp/probe.json

local function run_scenario(on_done)
  local scenario_name = "probe::void_spirit::aether_remnant_pull_status_flags"
  local anchor = Vector(5056, -3192, 128)
  local assertions_total = 0
  local assertions_passed = 0
  local assertions_failed = 0

  local function emit_assert(id, prop, actual, expected)
    assertions_total = assertions_total + 1
    local ok = (actual == expected)
    if ok then assertions_passed = assertions_passed + 1 else assertions_failed = assertions_failed + 1 end
    print(string.format(
      'ORACLE_JSON {"type":"assert","scenario":"%s","checkpoint":"cp_0","id":"%s","actor":"dire_1","property":"%s","passed":%s,"outcome":"%s","expected":"%s","actual":"%s","tick":2}',
      scenario_name, id, prop, ok and "true" or "false", ok and "pass" or "fail", tostring(expected), tostring(actual)
    ))
  end

  local vs = CreateUnitByName("npc_dota_hero_void_spirit", anchor, true, nil, nil, DOTA_TEAM_GOODGUYS)
  local axe = CreateUnitByName("npc_dota_hero_axe", anchor + Vector(300, 0, 0), true, nil, nil, DOTA_TEAM_BADGUYS)
  local ab = vs:FindAbilityByName("void_spirit_aether_remnant")
  if ab then ab:SetLevel(4) end
  axe:AddNewModifier(vs, ab, "modifier_void_spirit_aether_remnant_pull", { duration = 2.0 })

  local thinker = Entities:FindByClassname(nil, "dota_gamerules")
  local step = 0
  thinker:SetContextThink("oracle_step", function()
    step = step + 1
    if step < 2 then return 1.0 / 30.0 end
    emit_assert("a_0", "effect.modifier_void_spirit_aether_remnant_pull", axe:HasModifier("modifier_void_spirit_aether_remnant_pull"), true)
    emit_assert("a_1", "status.stunned", axe:IsStunned(), false)
    emit_assert("a_2", "status.silenced", axe:IsSilenced(), true)
    emit_assert("a_3", "status.command_restricted", axe:IsCommandRestricted(), true)
    emit_assert("a_4", "status.rooted", axe:IsRooted(), false)
    emit_assert("a_5", "status.taunted", axe.IsTaunted and axe:IsTaunted() or false, false)

    UTIL_Remove(vs)
    UTIL_Remove(axe)
    thinker:SetContextThink("oracle_step", nil, 0)
    print(string.format(
      'ORACLE_CASE_RESULT {"scenario":"%s","passed":%s,"assertions_total":%d,"assertions_passed":%d,"assertions_failed":%d,"ticks":2,"think_order_ok":true,"raw_read_count":0}',
      scenario_name, (assertions_failed == 0) and "true" or "false", assertions_total, assertions_passed, assertions_failed
    ))
    if on_done then on_done() end
    return nil
  end, 1.0 / 30.0)
end

if _G.ORACLE_BATCH_MODE then
  return { name = "probe::void_spirit::aether_remnant_pull_status_flags", run = run_scenario }
else
  run_scenario(nil)
end
-- ORACLE_EOF
