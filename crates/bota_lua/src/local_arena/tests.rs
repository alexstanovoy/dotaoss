use bota_proto::{HeroId, SlotId, Team};
use serde_json::Value;

use super::{LocalLobby, ModuleBank, Options, play, start_info};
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
    let bad = Options::parse(args.into_iter().chain(["4000001"]).map(Into::into));
    assert_eq!(
        bad.err().unwrap().to_string(),
        "--fuel-per-call must be an integer in 1..=4000000"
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
