use bota_proto::{HeroId, SlotId, Team};
use serde_json::Value;

use super::{LocalLobby, ModuleBank, Options, play, play_with_activity_profiles, start_info};
use crate::{SCRIPT_LIMITS, native::HeroSelection};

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
    let picked: Vec<bota_proto::Pick> = serde_json::from_value(value["picks"].clone()).unwrap();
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
        bota_core::DOTA_ID,
        bota_proto::RulePreset::SoloMid,
        1,
        false,
    )
    .unwrap();
    assert!(lobby.pick_and_ready(SlotId(0), HeroId::AXE));
    assert!(!lobby.pick_and_ready(SlotId(0), HeroId::LINA));
    assert!(!lobby.pick_and_ready(SlotId(1), HeroId::AXE));
    assert!(lobby.pick_and_ready(SlotId(1), HeroId::LINA));
    let (_, mut opening) = lobby.start().unwrap();
    let info = start_info(&mut opening).unwrap();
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
    let bad = Options::parse(args.into_iter().chain(["100000001"]).map(Into::into));
    assert_eq!(
        bad.err().unwrap().to_string(),
        "--fuel-per-call must be an integer in 1..=100000000"
    );
    let options = Options {
        selection: HeroSelection::Fixed,
        map: bota_core::DOTA_ID,
        rules: bota_proto::RulePreset::SoloMid,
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
        map: bota_core::DOTA_ID,
        rules: bota_proto::RulePreset::SoloMid,
        max_ticks: 1,
        initialization_fuel: 1000,
        ..Options::default()
    };
    let script = b"local sum = 0; for i = 1, 2000 do sum = sum + i end; function Think() end";
    let low = play(&options, [pack(script), pack(script)])
        .unwrap()
        .deterministic;
    options.initialization_fuel = 16_000_000;
    let high = play(&options, [pack(script), pack(script)])
        .unwrap()
        .deterministic;
    assert_eq!(low["ticks_without_fuel_exhaustion"], 0);
    assert_eq!(high["ticks_without_fuel_exhaustion"], 1);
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
    let picks: Vec<bota_proto::Pick> =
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
    let err_picks: Vec<bota_proto::Pick> =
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
        map: bota_core::DOTA_ID,
        rules: bota_proto::RulePreset::SoloMid,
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
    assert!(
        deaths_summary["radiant"]["deaths"].as_u64().unwrap_or(0) >= 2,
        "radiant must have >= 2 deaths"
    );
    assert_eq!(deaths_summary["dire"]["towers"], 0);

    // 2. Tower terminal reason: Native Solo Mid fallback (no bot_generic override) on Radiant Viper
    // pushes mid against an idle Dire opponent and takes Dire T1 Mid cleanly.
    let mut native_pusher = ModuleBank::new(SCRIPT_LIMITS);
    native_pusher.prepare_workshop();
    let tower_options = Options {
        selection: HeroSelection::Fixed,
        heroes: [HeroId::VIPER, HeroId::LINA],
        map: bota_core::DOTA_ID,
        rules: bota_proto::RulePreset::SoloMid,
        max_ticks: 24_000,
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
    assert!(
        tower_summary["radiant"]["towers"].as_u64().unwrap_or(0) >= 1,
        "radiant must have >= 1 tower destroyed"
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
