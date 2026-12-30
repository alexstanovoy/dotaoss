use dotaoss_proto::{HeroId, SlotId, Team};
use dotaoss_world::LocalLobbyKits as _;
use serde_json::Value;

use super::{LocalLobby, ModuleBank, Options, play, play_with_activity_profiles};
use dotaoss_lua::{SCRIPT_LIMITS, native::HeroSelection};

const WALK: &[u8] = b"
function Think()
    assert(#GetUnitList(UNIT_LIST_ENEMY_HEROES) == 0)
    local bot = GetBot()
    if DotaTime() < -89 then bot:Action_MoveToLocation(Vector(0, 0, 0)) end
end
";

fn pack(script: &[u8]) -> ModuleBank {
    let mut modules = ModuleBank::new(SCRIPT_LIMITS);
    modules.prepare_workshop();
    modules.insert("bot_generic", script).unwrap();
    modules
}

fn drafting_pack() -> ModuleBank {
    let mut modules = pack(WALK);
    modules.insert("hero_selection", br#"
        local assigned = false
        function Think()
            local other = GetTeamPlayers(GetOpposingTeam())[1]
            if GetTeam() == TEAM_DIRE and GetSelectedHeroName(other) == "" then return end
            for _, id in ipairs(GetTeamPlayers(GetTeam())) do
                if IsPlayerInHeroSelectionControl(id) then
                    local hero = GetTeam() == TEAM_RADIANT and "npc_dota_hero_axe" or "npc_dota_hero_lina"
                    SelectHero(id, hero)
                    assigned = true
                    return
                end
            end
        end
        function UpdateLaneAssignments()
            assert(assigned)
            return {LANE_TOP, LANE_TOP, LANE_TOP, LANE_TOP, LANE_TOP}
        end
    "#).unwrap();
    modules
}

#[test]
fn fixed_matches_with_the_same_seed_and_keys_have_identical_match_json() {
    let options = Options {
        selection: HeroSelection::Fixed,
        max_ticks: 12,
        seed: 102,
        hash: [[101, 102], [103, 104]],
        ..Options::default()
    };
    let first = play(&options, [pack(WALK), pack(WALK)]).unwrap();
    let second = play(&options, [pack(WALK), pack(WALK)]).unwrap();
    assert_eq!(
        serde_json::to_vec(&first.deterministic).unwrap(),
        serde_json::to_vec(&second.deterministic).unwrap()
    );
    assert_eq!(first.deterministic["final_tick"], 12);
    assert_eq!(first.deterministic["status"], "tick_cap");
    assert_eq!(first.deterministic["radiant"]["callback_failures"], 0);
    assert_eq!(first.deterministic["dire"]["callback_failures"], 0);
}

#[test]
fn parallel_pack_drafts_and_turns_match_the_sequential_result() {
    let mut options = Options {
        same_heroes: false,
        max_ticks: 18,
        ..Options::default()
    };
    let sequential = play(&options, [drafting_pack(), drafting_pack()]).unwrap();
    options.parallel = true;
    let parallel = play(&options, [drafting_pack(), drafting_pack()]).unwrap();
    let value = sequential.deterministic;
    assert_eq!(
        serde_json::to_vec(&value).unwrap(),
        serde_json::to_vec(&parallel.deterministic).unwrap()
    );
    let picked: Vec<dotaoss_proto::Pick> = serde_json::from_value(value["picks"].clone()).unwrap();
    assert_eq!(picked[0].hero, HeroId::AXE);
    assert_eq!(picked[5].hero, HeroId::LINA);
    let heroes: std::collections::BTreeSet<_> = picked.iter().map(|pick| pick.hero).collect();
    assert_eq!(heroes.len(), 10);
    assert_eq!(value["radiant"]["callback_failures"], 0);
    assert_eq!(value["dire"]["callback_failures"], 0);
}

#[test]
fn full_map_team_views_hide_enemy_bodies_and_orders_change_the_world() {
    let options = Options {
        selection: HeroSelection::Fixed,
        max_ticks: 20,
        ..Options::default()
    };
    let active = play(&options, [pack(WALK), pack(WALK)])
        .unwrap()
        .deterministic;
    let idle = play(
        &options,
        [pack(b"function Think() end"), pack(b"function Think() end")],
    )
    .unwrap()
    .deterministic;
    for side in ["radiant", "dire"] {
        assert_eq!(
            active[side]["callback_failures"], 0,
            "{side} discovered a hidden unit"
        );
        assert_eq!(active[side]["orders_rejected"], 0);
        assert!(active[side]["orders_released"].as_u64().unwrap() >= 5);
        assert_eq!(idle[side]["orders_released"], 0);
    }
    assert_ne!(active["world_fingerprint"], idle["world_fingerprint"]);
}

#[test]
fn solo_mid_lobby_refuses_a_duplicate_and_a_change_after_ready() {
    let mut lobby = LocalLobby::new(
        dotaoss_core::DOTA_ID,
        dotaoss_proto::RulePreset::SoloMid,
        1,
        false,
    )
    .unwrap();
    assert!(lobby.pick_and_ready(SlotId::of::<0>(), HeroId::AXE));
    assert!(!lobby.pick_and_ready(SlotId::of::<0>(), HeroId::LINA));
    assert!(!lobby.pick_and_ready(SlotId::of::<1>(), HeroId::AXE));
    assert!(lobby.pick_and_ready(SlotId::of::<1>(), HeroId::LINA));
    let (_, info) = dotaoss_gym::Seated::<dotaoss_gym::Player>::from_lobby(lobby, 1, 2).unwrap();
    assert_eq!(
        info.picks
            .iter()
            .map(|pick| (pick.team, pick.hero))
            .collect::<Vec<_>>(),
        [(Team::Radiant, HeroId::AXE), (Team::Dire, HeroId::LINA)]
    );
}

#[test]
fn fuel_limits_count_each_exhausted_turn_and_reject_out_of_range_values() {
    let args = [
        "--radiant-scripts",
        "radiant",
        "--dire-scripts",
        "dire",
        "--fuel-per-call",
    ];
    let bad = Options::parse(args.into_iter().chain(["125000001"]).map(Into::into));
    assert_eq!(
        bad.err().unwrap().to_string(),
        "--fuel-per-call must be an integer in 1..=125000000"
    );
    let options = Options {
        selection: HeroSelection::Fixed,
        map: dotaoss_core::DOTA_ID,
        rules: dotaoss_proto::RulePreset::SoloMid,
        max_ticks: 4,
        limits: SCRIPT_LIMITS
            .with_fuel_per_call(6_000)
            .with_fuel_per_tick(12_000),
        ..Options::default()
    };
    let result = play(
        &options,
        [
            pack(b"function Think() while true do end end"),
            pack(b"function Think() end"),
        ],
    )
    .unwrap()
    .deterministic;
    assert_eq!(result["turns"], 4);
    assert_eq!(result["ticks_without_fuel_exhaustion"], 0);
    assert_eq!(result["radiant"]["turns_with_fuel_exhaustion"], 4);
    assert_eq!(result["dire"]["turns_with_fuel_exhaustion"], 0);
    assert_eq!(result["winner"], Value::Null);
}

#[test]
fn initialization_fuel_can_be_lower_than_callback_fuel() {
    let mut options = Options {
        selection: HeroSelection::Fixed,
        map: dotaoss_core::DOTA_ID,
        rules: dotaoss_proto::RulePreset::SoloMid,
        max_ticks: 1,
        initialization_fuel: 1000,
        ..Options::default()
    };
    let script = b"local sum = 0; for i = 1, 2000 do sum = sum + i end; function Think() end";
    let low = play(&options, [pack(script), pack(script)])
        .unwrap()
        .deterministic;
    options.initialization_fuel = dotaoss_lua::MAX_INITIALIZATION_FUEL;
    let high = play(&options, [pack(script), pack(script)])
        .unwrap()
        .deterministic;
    assert_eq!(low["ticks_without_fuel_exhaustion"], 0);
    assert_eq!(high["ticks_without_fuel_exhaustion"], 1);
}

#[test]
fn init_fuel_option_enforces_max_initialization_fuel() {
    let base = [
        "--radiant-scripts",
        "radiant",
        "--dire-scripts",
        "dire",
        "--init-fuel",
    ];
    let max_text = dotaoss_lua::MAX_INITIALIZATION_FUEL.to_string();
    let ok = Options::parse(base.into_iter().chain([max_text.as_str()]).map(Into::into))
        .expect("MAX_INITIALIZATION_FUEL must be accepted");
    assert_eq!(ok.initialization_fuel, dotaoss_lua::MAX_INITIALIZATION_FUEL);

    let over_text = (dotaoss_lua::MAX_INITIALIZATION_FUEL + 1).to_string();
    for bad_value in ["0", over_text.as_str(), "16000000"] {
        let err = Options::parse(base.into_iter().chain([bad_value]).map(Into::into))
            .err()
            .unwrap_or_else(|| panic!("expected --init-fuel {bad_value} to be rejected"));
        assert_eq!(
            err.to_string(),
            format!(
                "--init-fuel must be an integer in 1..={}",
                dotaoss_lua::MAX_INITIALIZATION_FUEL
            )
        );
    }
    assert!(
        super::options::HELP.contains(&format!("max {}", dotaoss_lua::MAX_INITIALIZATION_FUEL)),
        "CLI help text must match MAX_INITIALIZATION_FUEL"
    );

    let arena_err = dotaoss_lua::LuaTeam::new_with_isolated_initialization(
        Team::Radiant,
        &[dotaoss_lua::BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        SCRIPT_LIMITS,
        dotaoss_lua::MAX_INITIALIZATION_FUEL + 1,
        dotaoss_lua::Keys {
            hash: [17, 19],
            random: 1,
        },
    )
    .err()
    .expect(
        "isolated initialization must reject initialization_fuel above MAX_INITIALIZATION_FUEL",
    );
    assert!(
        arena_err
            .to_string()
            .contains("script initialization fuel exceeds host limit"),
        "unexpected error: {arena_err}"
    );
}

#[test]
fn draft_fuel_exhaustion_and_lua_error_fall_back_cleanly_with_determinism() {
    // 1. Draft Think() infinite loop (fuel exhaustion) falls back cleanly and deterministically.
    let make_fuel_pack = || {
        let mut p = pack(WALK);
        p.insert("hero_selection", b"function Think() while true do end end")
            .unwrap();
        p
    };
    let options = Options {
        selection: HeroSelection::Pack,
        same_heroes: false,
        max_ticks: 4,
        seed: 77,
        limits: SCRIPT_LIMITS.with_fuel_per_call(250_000),
        ..Options::default()
    };
    let first = play(&options, [make_fuel_pack(), drafting_pack()])
        .expect("draft fuel exhaustion must fall back instead of aborting");
    let second =
        play(&options, [make_fuel_pack(), drafting_pack()]).expect("second run must also succeed");
    assert_eq!(
        serde_json::to_vec(&first.deterministic).unwrap(),
        serde_json::to_vec(&second.deterministic).unwrap(),
        "draft fallback must be bit-identical across runs"
    );
    let picks: Vec<dotaoss_proto::Pick> =
        serde_json::from_value(first.deterministic["picks"].clone()).unwrap();
    assert_eq!(picks.len(), 10);
    assert_eq!(
        picks
            .iter()
            .map(|pick| pick.hero)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        10
    );
    assert_eq!(first.deterministic["radiant"]["draft_fuel_exhaustions"], 3);
    assert_eq!(first.deterministic["radiant"]["draft_failures"], 3);
    assert_eq!(first.deterministic["radiant"]["draft_fallback"], true);
    // The Dire fixture proposes Lina for every seat and reaches the frame cap under unique drafting.
    assert_eq!(first.deterministic["dire"]["draft_fallback"], true);
    assert_eq!(first.deterministic["dire"]["draft_failures"], 0);

    // 2. Partial legal pick followed by Lua error preserves seat 0's pick and falls back for the rest.
    let mut partial_err_pack = pack(WALK);
    partial_err_pack
        .insert(
            "hero_selection",
            br#"
            local step = 0
            function Think()
                step = step + 1
                if step == 1 then
                    local id = GetTeamPlayers(GetTeam())[1]
                    if IsPlayerInHeroSelectionControl(id) then
                        SelectHero(id, "npc_dota_hero_axe")
                    end
                    return
                end
                error("synthetic draft failure")
            end
            "#,
        )
        .unwrap();
    let err_run = play(&options, [partial_err_pack, drafting_pack()])
        .expect("partial draft Lua error must fall back cleanly");
    let err_picks: Vec<dotaoss_proto::Pick> =
        serde_json::from_value(err_run.deterministic["picks"].clone()).unwrap();
    assert_eq!(
        err_picks[0].hero,
        HeroId::AXE,
        "already-submitted legal pick before draft failure must be preserved"
    );
    assert_eq!(err_run.deterministic["radiant"]["draft_failures"], 3);
    assert_eq!(
        err_run.deterministic["radiant"]["draft_fuel_exhaustions"],
        0
    );
    assert_eq!(err_run.deterministic["radiant"]["draft_fallback"], true);

    // 3. Draft init fuel exhaustion falls back immediately without aborting.
    let mut init_fuel_pack = pack(WALK);
    init_fuel_pack
        .insert("hero_selection", b"while true do end function Think() end")
        .unwrap();
    let mut low_init = options;
    low_init.initialization_fuel = 1000;
    let init_run = play(&low_init, [init_fuel_pack, drafting_pack()])
        .expect("draft init fuel exhaustion must fall back cleanly");
    assert_eq!(
        init_run.deterministic["radiant"]["draft_fuel_exhaustions"],
        1
    );
    assert_eq!(init_run.deterministic["radiant"]["draft_failures"], 1);
    assert_eq!(init_run.deterministic["radiant"]["draft_fallback"], true);
}

#[test]
fn draft_syntax_error_falls_back_and_gameplay_still_loads() {
    let options = Options {
        selection: HeroSelection::Pack,
        max_ticks: 4,
        ..Options::default()
    };
    let mut broken = pack(WALK);
    broken.insert("hero_selection", b"function Think(").unwrap();
    let summary = play(&options, [broken, drafting_pack()])
        .expect("an invalid draft script leaves the gameplay scripts usable")
        .deterministic;
    assert_eq!(summary["radiant"]["draft_failures"], 1);
    assert_eq!(summary["radiant"]["draft_fuel_exhaustions"], 0);
    assert_eq!(summary["radiant"]["draft_fallback"], true);
    assert_eq!(summary["radiant"]["callback_failures"], 0);
}

#[test]
fn draft_frame_cap_reports_fallback_without_a_script_failure() {
    let options = Options {
        selection: HeroSelection::Pack,
        max_ticks: 1,
        ..Options::default()
    };
    let mut idle = pack(WALK);
    idle.insert("hero_selection", b"function Think() end")
        .unwrap();
    let summary = play(&options, [idle, drafting_pack()])
        .unwrap()
        .deterministic;
    assert_eq!(summary["radiant"]["draft_failures"], 0);
    assert_eq!(summary["radiant"]["draft_fallback"], true);
}

#[test]
fn solo_mid_arena_reports_tower_and_hero_deaths_terminal_reasons() {
    // 1. Hero deaths terminal reason: Radiant walks into Dire T1 Mid until dying twice.
    let suicide = pack(
        br#"
        function Think()
            local bot = GetBot()
            if not bot:IsAlive() then return end
            local tower = GetTower(TEAM_DIRE, TOWER_MID_1)
            if tower ~= nil then
                bot:Action_MoveToLocation(tower:GetLocation())
            end
        end
        "#,
    );
    let deaths_options = Options {
        selection: HeroSelection::Fixed,
        heroes: [HeroId::LINA, HeroId::VIPER],
        map: dotaoss_core::DOTA_ID,
        rules: dotaoss_proto::RulePreset::SoloMid,
        max_ticks: 6_000,
        ..Options::default()
    };
    let deaths_summary = play(&deaths_options, [suicide, pack(b"function Think() end")])
        .expect("solo mid hero deaths")
        .deterministic;
    assert_eq!(deaths_summary["winner"], "dire");
    assert_eq!(
        deaths_summary["status"], "hero_deaths",
        "Solo Mid ending via 2 hero deaths must report status='hero_deaths': {deaths_summary}"
    );
    assert_eq!(
        deaths_summary["radiant"]["deaths"], 2,
        "Solo Mid ends on the second radiant hero death"
    );
    assert_eq!(deaths_summary["dire"]["towers"], 0);

    // 2. Tower terminal reason: Native Solo Mid fallback (no bot_generic override) on Radiant Viper
    // pushes mid against an idle Dire opponent and takes Dire T1 Mid cleanly.
    let mut native_pusher = ModuleBank::new(SCRIPT_LIMITS);
    native_pusher.prepare_workshop();
    let tower_options = Options {
        selection: HeroSelection::Fixed,
        heroes: [HeroId::VIPER, HeroId::LINA],
        map: dotaoss_core::DOTA_ID,
        rules: dotaoss_proto::RulePreset::SoloMid,
        max_ticks: 36_000,
        ..Options::default()
    };
    let tower_summary = play(
        &tower_options,
        [native_pusher, pack(b"function Think() end")],
    )
    .expect("solo mid tower kill")
    .deterministic;
    assert_eq!(tower_summary["winner"], "radiant");
    assert_eq!(
        tower_summary["status"], "tower",
        "Solo Mid ending via T1 mid destruction must report status='tower': {tower_summary}"
    );
    assert_eq!(
        tower_summary["radiant"]["towers"], 1,
        "Solo Mid ends on the first tower destroyed"
    );
}

#[test]
fn arena_scripts_read_hero_animation_activity() {
    // Dota answers an idle or running hero with its activity (1500 idle, 1502 run); -1 means no animation data loaded.
    let reads = pack(b"
        local frame = 0
        function Think()
            frame = frame + 1
            local bot = GetBot()
            assert(bot:GetAnimActivity() == (frame == 1 and 1500 or 1502), 'wrong animation activity')
            assert(bot:GetAnimCycle() >= 0 and bot:GetAnimCycle() <= 1, 'invalid animation cycle')
            if frame == 1 then bot:Action_MoveToLocation(Vector(0, 0, 0)) end
        end
    ");
    let options = Options {
        selection: HeroSelection::Fixed,
        max_ticks: 12,
        ..Options::default()
    };
    let summary = play_with_activity_profiles(&options, [reads, pack(WALK)]).unwrap();
    assert_eq!(summary.deterministic["radiant"]["callback_failures"], 0);
}

// Dota 7.42a conformance of whole Workshop teams: every seat of a team shares the team's session here, as in Dota.
// Each pack asserts what the game's own dedicated server showed to the same Lua; an assertion failure is a callback failure.

/// Plays both teams with `script` as `bot_generic` for `ticks` and returns the callback failures of (Radiant, Dire).
fn conformance_failures(script: &[u8], ticks: u32) -> (Value, Value) {
    let options = Options {
        selection: HeroSelection::Fixed,
        max_ticks: ticks,
        ..Options::default()
    };
    let summary = play(&options, [pack(script), pack(script)]).unwrap();
    (
        summary.deterministic["radiant"]["callback_failures"].clone(),
        summary.deterministic["dire"]["callback_failures"].clone(),
    )
}

#[test]
fn town_portal_of_every_seat_channels_and_teleports_the_hero() {
    // Dota: a lone Action_UseAbilityOnLocation of the opening Town Portal Scroll at the seat's tier-1 mid tower channels
    // and puts the hero beside the tower, whichever seat of the team casts it. Five scrolls read at once to one tower
    // channel one after another for longer (Dota's repeated-teleport penalty), the last of them 6.5 s, so the landing
    // is read after 10 s.
    let script = b"
        local frame, cast, start = 0, nil, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            local tower = GetTower(GetTeam(), TOWER_MID_1)
            if cast == nil and DotaTime() >= 10 then
                cast = frame
                start = bot:GetLocation()
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), tower:GetLocation())
            elseif cast and frame == cast + 10 then
                assert(bot:IsChanneling(), 'seat ' .. bot:GetPlayerID() .. ' stopped channelling its Town Portal')
            elseif cast and frame == cast + 300 then
                assert(GetUnitToUnitDistance(bot, tower) < 600, 'seat ' .. bot:GetPlayerID() .. ' never arrived: ' .. GetUnitToUnitDistance(bot, tower))
            end
        end
    ";
    let (radiant, dire) = conformance_failures(script, 3400);
    assert_eq!((radiant, dire), (Value::from(0), Value::from(0)));
}

#[test]
fn current_active_ability_during_a_town_portal_channel_does_not_raise() {
    // Dota answers GetCurrentActiveAbility() of a hero channelling its Town Portal Scroll without an error. The first seat
    // channels its Town Portal to the end here as well, so only the read is under test.
    let script = b"
        local frame, cast = 0, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if bot:GetPlayerID() ~= 0 and bot:GetPlayerID() ~= 5 then return end
            if cast == nil and DotaTime() >= 10 then
                cast = frame
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), GetTower(GetTeam(), TOWER_MID_1):GetLocation())
            elseif cast and frame > cast and frame <= cast + 60 then
                assert(bot:IsChanneling(), 'the first seat channels its Town Portal')
                local ok, err = pcall(function() return bot:GetCurrentActiveAbility() end)
                assert(ok, 'GetCurrentActiveAbility raised during the channel: ' .. tostring(err))
            end
        end
    ";
    let (radiant, dire) = conformance_failures(script, 3100);
    assert_eq!((radiant, dire), (Value::from(0), Value::from(0)));
}

#[test]
fn town_portal_scroll_stays_in_its_slot_until_the_hero_arrives() {
    // Dota (run probe5): while a hero channelled its opening Town Portal Scroll, slot 15 still held item_tpscroll with
    // one charge and its 80 s cooldown running; the slot emptied once the hero stood at the tower.
    let script = b"
        local frame, cast = 0, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if bot:GetPlayerID() ~= 0 and bot:GetPlayerID() ~= 5 then return end
            if cast == nil and DotaTime() >= 10 then
                cast = frame
                bot:Action_UseAbilityOnLocation(bot:GetItemInSlot(15), GetTower(GetTeam(), TOWER_MID_1):GetLocation())
            elseif cast and frame > cast and bot:IsChanneling() then
                local scroll = bot:GetItemInSlot(15)
                assert(scroll ~= nil and scroll:GetName() == 'item_tpscroll', 'the channelled scroll left slot 15')
                assert(scroll:GetCurrentCharges() == 1, 'the channelled scroll lost its charge')
            end
        end
    ";
    let (radiant, dire) = conformance_failures(script, 3100);
    assert_eq!((radiant, dire), (Value::from(0), Value::from(0)));
}

#[test]
fn move_queued_behind_a_town_portal_waits_for_the_teleport() {
    // Dota (run probe5): ActionQueue_UseAbilityOnLocation(Town Portal) then ActionQueue_MoveToLocation(tower + 300):
    // the action type read MOVE_TO a frame later and IDLE the frame after, the hero channelled for 3 s, landed at the
    // tower and only then walked the queued move.
    let script = b"
        local frame, cast = 0, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if bot:GetPlayerID() ~= 0 and bot:GetPlayerID() ~= 5 then return end
            local tower = GetTower(GetTeam(), TOWER_MID_1)
            if cast == nil and DotaTime() >= 10 then
                cast = frame
                bot:ActionQueue_UseAbilityOnLocation(bot:GetItemInSlot(15), tower:GetLocation())
                bot:ActionQueue_MoveToLocation(tower:GetLocation() + Vector(300, 0, 0))
            elseif cast and frame == cast + 30 then
                assert(bot:IsChanneling(), 'the queued move broke the Town Portal channel')
            elseif cast and frame == cast + 150 then
                assert(GetUnitToUnitDistance(bot, tower) < 700, 'the hero never teleported: ' .. GetUnitToUnitDistance(bot, tower))
            end
        end
    ";
    let (radiant, dire) = conformance_failures(script, 3300);
    assert_eq!((radiant, dire), (Value::from(0), Value::from(0)));
}

#[test]
fn attack_target_is_nil_while_the_attacker_walks_to_its_target() {
    // Dota (run probe4): after Action_AttackUnit on a creep 1130 units away, GetAttackTarget() stayed nil for all 45 frames
    // the hero walked towards it; only the action type said ATTACK.
    let script = b"
        local frame, target = 0, nil
        function Think()
            frame = frame + 1
            local bot = GetBot()
            if bot:GetPlayerID() ~= 0 then return end
            if target == nil then
                if DotaTime() < 40 then
                    if frame % 30 == 0 then bot:Action_MoveToLocation(GetLaneFrontLocation(GetTeam(), LANE_MID, -900)) end
                    return
                end
                target = bot:GetNearbyCreeps(1600, true)[1]
                if target then bot:Action_AttackUnit(target, false) end
                return
            end
            if not target:IsNull() and target:IsAlive() and GetUnitToUnitDistance(bot, target) > bot:GetAttackRange() + 150 then
                assert(bot:GetAttackTarget() == nil, 'attack target reported while walking, at ' .. GetUnitToUnitDistance(bot, target))
            end
        end
    ";
    let (radiant, _) = conformance_failures(script, 4400);
    assert_eq!(radiant, Value::from(0));
}

#[test]
fn captains_mode_arena_runs_full_draft_deterministically_sequential_and_parallel() {
    let parsed = Options::parse(
        [
            "--radiant-scripts",
            "radiant",
            "--dire-scripts",
            "dire",
            "--rules",
            "captains_mode",
        ]
        .into_iter()
        .map(Into::into),
    )
    .expect("dotaoss_arena accepts --rules captains_mode");
    assert_eq!(parsed.rules, dotaoss_proto::RulePreset::CaptainsMode);

    let mut options = Options {
        selection: HeroSelection::Fixed,
        rules: dotaoss_proto::RulePreset::CaptainsMode,
        max_ticks: 18,
        seed: 314,
        ..Options::default()
    };
    let sequential = play(&options, [pack(WALK), pack(WALK)]).expect("sequential CM arena");
    options.parallel = true;
    let parallel = play(&options, [pack(WALK), pack(WALK)]).expect("parallel CM arena");
    assert_eq!(
        serde_json::to_vec(&sequential.deterministic).unwrap(),
        serde_json::to_vec(&parallel.deterministic).unwrap()
    );
    let cm = &sequential.deterministic["captains_mode"];
    assert_eq!(cm["bans"].as_array().unwrap().len(), 14);
    assert_eq!(cm["radiant_picks"].as_array().unwrap().len(), 5);
    assert_eq!(cm["dire_picks"].as_array().unwrap().len(), 5);
    assert!(cm["radiant_captain"].as_u64().is_some());
    assert!(cm["dire_captain"].as_u64().is_some());
    let picks: Vec<dotaoss_proto::Pick> =
        serde_json::from_value(sequential.deterministic["picks"].clone()).unwrap();
    let unique: std::collections::BTreeSet<_> = picks.iter().map(|p| p.hero).collect();
    assert_eq!(unique.len(), 10);
    assert_eq!(sequential.deterministic["radiant"]["callback_failures"], 0);
    assert_eq!(sequential.deterministic["dire"]["callback_failures"], 0);
}

#[test]
fn aot_deopt_recording_marks_truncated_at_cap() {
    let mut deopts = Vec::new();
    let mut truncated = false;
    let first_batch: Vec<String> = (0..super::MAX_AOT_DEOPTS)
        .map(|i| format!("note-{i}"))
        .collect();
    assert!(!super::record_deopt_notes(
        &mut deopts,
        &mut truncated,
        first_batch
    ));
    assert_eq!(deopts.len(), super::MAX_AOT_DEOPTS);
    assert!(!truncated);

    assert!(super::record_deopt_notes(
        &mut deopts,
        &mut truncated,
        vec!["overflow-note".to_owned()]
    ));
    assert_eq!(deopts.len(), super::MAX_AOT_DEOPTS);
    assert!(truncated);

    assert!(!super::record_deopt_notes(
        &mut deopts,
        &mut truncated,
        vec!["ignored-after-cap".to_owned()]
    ));
    assert_eq!(deopts.len(), super::MAX_AOT_DEOPTS);
}

#[test]
fn parallel_arena_evaluator_recovers_from_60_table_local_recursion() {
    // Note: `dotaoss_lua`'s built-in test fixtures are `#[cfg(test)]`-only, so this arena test
    // exercises parallel `Seated::play_teams_with_stack` in evaluator/interpreter mode unless
    // `DOTAOSS_AOT_PACKS` explicitly compiled the pack. Compiled AOT stack-guard coverage lives in
    // `dotaoss_lua::aot_tests`.
    let make_pack = || {
        let mut modules = ModuleBank::new(SCRIPT_LIMITS);
        modules.prepare_workshop();
        modules
            .insert(
                "bots/bot_generic",
                br#"
local deep = require(GetScriptDirectory() .. "/lib/deep_recurse")
local ticks = 0
function Think()
    ticks = ticks + 1
    local ok, err = pcall(deep.recurse)
    assert(not ok, "expected stack overflow")
    assert(tostring(err):find("stack overflow", 1, true) ~= nil, "unexpected: " .. tostring(err))
    GetBot():Action_MoveToLocation(Vector(ticks * 100, 0, 0))
end
"#,
            )
            .unwrap();
        modules
            .insert(
                "bots/lib/deep_recurse",
                br#"
local M = {}
local function depth(n, s)
    if n == 0 then return 0 end
    local a0 = s[1] or {}
    local a1 = s[2] or {}
    local a2 = s[3] or {}
    local a3 = s[4] or {}
    local a4 = s[5] or {}
    local a5 = s[6] or {}
    local a6 = s[7] or {}
    local a7 = s[1] or {}
    local a8 = s[2] or {}
    local a9 = s[3] or {}
    local a10 = s[4] or {}
    local a11 = s[5] or {}
    local a12 = s[6] or {}
    local a13 = s[7] or {}
    local a14 = s[1] or {}
    local a15 = s[2] or {}
    local a16 = s[3] or {}
    local a17 = s[4] or {}
    local a18 = s[5] or {}
    local a19 = s[6] or {}
    local a20 = s[7] or {}
    local a21 = s[1] or {}
    local a22 = s[2] or {}
    local a23 = s[3] or {}
    local a24 = s[4] or {}
    local a25 = s[5] or {}
    local a26 = s[6] or {}
    local a27 = s[7] or {}
    local a28 = s[1] or {}
    local a29 = s[2] or {}
    local a30 = s[3] or {}
    local a31 = s[4] or {}
    local a32 = s[5] or {}
    local a33 = s[6] or {}
    local a34 = s[7] or {}
    local a35 = s[1] or {}
    local a36 = s[2] or {}
    local a37 = s[3] or {}
    local a38 = s[4] or {}
    local a39 = s[5] or {}
    local a40 = s[6] or {}
    local a41 = s[7] or {}
    local a42 = s[1] or {}
    local a43 = s[2] or {}
    local a44 = s[3] or {}
    local a45 = s[4] or {}
    local a46 = s[5] or {}
    local a47 = s[6] or {}
    local a48 = s[7] or {}
    local a49 = s[1] or {}
    local a50 = s[2] or {}
    local a51 = s[3] or {}
    local a52 = s[4] or {}
    local a53 = s[5] or {}
    local a54 = s[6] or {}
    local a55 = s[7] or {}
    local a56 = s[1] or {}
    local a57 = s[2] or {}
    local a58 = s[3] or {}
    local a59 = s[4] or {}
    local r = depth(n - 1, s)
    local x = {a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16, a17, a18, a19, a20, a21, a22, a23, a24, a25, a26, a27, a28, a29, a30, a31, a32, a33, a34, a35, a36, a37, a38, a39, a40, a41, a42, a43, a44, a45, a46, a47, a48, a49, a50, a51, a52, a53, a54, a55, a56, a57, a58, a59}
    return r + #x
end
function M.recurse()
    return depth(1000000, { {}, 2, "three", 4.5, true, {}, 7 })
end
return M
"#,
            )
            .unwrap();
        modules
    };
    let summary = std::thread::Builder::new()
        .name("arena-16mib-overflow".to_owned())
        .stack_size(16 << 20)
        .spawn(move || {
            let options = Options {
                selection: HeroSelection::Fixed,
                rules: dotaoss_proto::RulePreset::SoloMid,
                parallel: true,
                max_ticks: 4,
                ..Options::default()
            };
            play(&options, [make_pack(), make_pack()]).expect("parallel 16 MiB play")
        })
        .expect("spawn 16 MiB thread")
        .join()
        .expect("parallel 16 MiB thread must not abort");
    if dotaoss_lua::aot_pack_count() == 0 {
        assert_eq!(summary.aot.compiled, [false, false]);
    }
    assert_eq!(summary.deterministic["radiant"]["callback_failures"], 0);
    assert_eq!(summary.deterministic["dire"]["callback_failures"], 0);
    assert!(
        summary.deterministic["radiant"]["orders_released"]
            .as_u64()
            .unwrap()
            >= 1
    );
    assert!(
        summary.deterministic["dire"]["orders_released"]
            .as_u64()
            .unwrap()
            >= 1
    );
}
