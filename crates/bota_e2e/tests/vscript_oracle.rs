//! Integration tests for `bota_testkit::vscript`: catalog bijectivity, `ScenarioIr` JSON
//! round-trip, VScript Lua compilation with inline assertions, native `run_in_bota` execution,
//! `emit_bota_testkit_rust` codegen, and deterministic calibrated fuzzing + shrinking.

use bota_core::{HEROES, hero_def};
use bota_proto::{Angle, Fixed, HeroId, StatusFlags, Vec2};
use bota_testkit::vscript::{
    AssertionIr, AssertionKind, CheatOpIr, CheckpointIr, CompileError, ControlKindIr, DamageKindIr,
    DotaBugRef, FuzzConfig, HeroSetupIr, LearnedAbilityIr, OracleEvidence, OrderIr, Pos2,
    PropertyDiff, SCENARIO_IR_SCHEMA_VERSION, ScenarioIr, StatusFlagKind, StepIr, TeamIr,
    UnsupportedReason, VscriptOptions, WaitEventIr, catalog, compile_to_vscript,
    emit_bota_testkit_rust, generate_calibrated_scenario, run_in_bota, shrink_scenario,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, DurationExt, ScenarioBuilder, Seat};

fn sven_vs_pudge_scenario() -> ScenarioIr {
    let mut sc = ScenarioIr::new("sven_storm_bolt_and_bkb_vs_pudge");
    let mut sven = HeroSetupIr::new(
        "rad_0",
        TeamIr::Radiant,
        "npc_dota_hero_sven",
        Pos2::from_vec2(ARENA_WEST),
    );
    sven.level = 7;
    sven.facing_deg = Some(0.0);
    sven.no_auto_attack = true;
    sven.held = true;
    sven.abilities.push(LearnedAbilityIr {
        ability_key: "sven_storm_bolt".into(),
        level: 4,
    });
    sven.items.push("item_black_king_bar".into());

    let mut pudge = HeroSetupIr::new(
        "dire_1",
        TeamIr::Dire,
        "npc_dota_hero_pudge",
        Pos2::from_vec2(ARENA_EAST),
    );
    pudge.level = 1;
    pudge.facing_deg = Some(180.0);
    pudge.no_auto_attack = true;
    pudge.held = true;

    sc.setup.heroes = vec![sven, pudge];
    sc.steps = vec![
        StepIr::Checkpoint(CheckpointIr {
            label: "initial".into(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: vec![
                AssertionIr::new(
                    "init_alive",
                    "dire_1",
                    AssertionKind::Alive { expected: true },
                ),
                AssertionIr::new(
                    "init_bkb_item",
                    "rad_0",
                    AssertionKind::HasItem {
                        item_key: "item_black_king_bar".into(),
                        expected: true,
                    },
                ),
                AssertionIr::new(
                    "init_bolt_lvl",
                    "rad_0",
                    AssertionKind::AbilityLevelEq {
                        ability_key: "sven_storm_bolt".into(),
                        expected: 4,
                    },
                ),
            ],
        }),
        StepIr::Cheat {
            op: CheatOpIr::MarkDamageWindow {
                label: "bolt".into(),
            },
        },
        StepIr::Order {
            actor: "rad_0".into(),
            order: OrderIr::CastTarget {
                ability_key: "sven_storm_bolt".into(),
                target: "dire_1".into(),
            },
            expect_rejected: Some(false),
        },
        StepIr::WaitUntil {
            event: WaitEventIr::Damage {
                victim: "dire_1".into(),
                inflictor: Some("sven_storm_bolt".into()),
            },
            max_ticks: 90,
        },
        StepIr::Checkpoint(CheckpointIr {
            label: "after_bolt".into(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: vec![
                AssertionIr::new(
                    "pudge_stunned",
                    "dire_1",
                    AssertionKind::StatusFlag {
                        flag: StatusFlagKind::Stunned,
                        expected: true,
                    },
                ),
                AssertionIr::new(
                    "pudge_hp_drop",
                    "dire_1",
                    AssertionKind::HpDeltaRange {
                        from_checkpoint: "initial".into(),
                        min: -320,
                        max: -180,
                    },
                ),
                AssertionIr::new(
                    "pudge_dmg_range",
                    "dire_1",
                    AssertionKind::DamageTakenRange {
                        window: Some("bolt".into()),
                        damage_kind: Some(DamageKindIr::Magical),
                        inflictor: Some("sven_storm_bolt".into()),
                        min: 180,
                        max: 300,
                    },
                ),
                AssertionIr::new(
                    "bolt_on_cd",
                    "rad_0",
                    AssertionKind::AbilityCooldownNear {
                        ability_key: "sven_storm_bolt".into(),
                        expected: 11.4,
                        tol: 1.0,
                    },
                ),
            ],
        }),
        StepIr::Order {
            actor: "rad_0".into(),
            order: OrderIr::UseItemNoTarget {
                item_key: "item_black_king_bar".into(),
            },
            expect_rejected: Some(false),
        },
        StepIr::Cheat {
            op: CheatOpIr::Dispel {
                actor: "dire_1".into(),
                strong: true,
                buffs: false,
            },
        },
        StepIr::AdvanceTicks { ticks: 5 },
        StepIr::Checkpoint(CheckpointIr {
            label: "after_bkb_and_purge".into(),
            capture_actors: vec!["rad_0".into(), "dire_1".into()],
            assertions: vec![
                AssertionIr::new(
                    "sven_bkb_active",
                    "rad_0",
                    AssertionKind::StatusFlag {
                        flag: StatusFlagKind::DebuffImmune,
                        expected: true,
                    },
                ),
                AssertionIr::new(
                    "pudge_purged",
                    "dire_1",
                    AssertionKind::StatusFlag {
                        flag: StatusFlagKind::Stunned,
                        expected: false,
                    },
                ),
            ],
        }),
    ];
    sc
}

#[test]
fn catalog_maps_all_127_heroes_and_coordinates_bijectively() {
    assert_eq!(HEROES.len(), 127);
    for h in &HEROES {
        assert!(h.key.starts_with("npc_dota_hero_"), "hero key: {}", h.key);
        assert_eq!(catalog::hero_key(h.id), Some(h.key));
        assert_eq!(catalog::resolve_hero_key(h.key), Some(h.id));
    }
    let sven = hero_def(HeroId::SVEN).expect("sven def");
    assert_eq!(sven.key, "npc_dota_hero_sven");

    let pos = Pos2::from_vec2(ARENA_WEST);
    let (dx, dy) = catalog::bota_to_dota_xy(pos);
    assert_eq!((dx.round() as i32, dy.round() as i32), (-1216, -4216));
    let back = catalog::dota_to_bota_pos(dx, dy);
    assert_eq!(back.to_vec2(), ARENA_WEST);

    let east_deg = catalog::angle_to_deg(Angle { brads: 0 });
    let (fx, fy) = catalog::deg_to_forward_xy(east_deg);
    assert!(fx > 0.99 && fy.abs() < 0.01);
}

#[test]
fn scenario_ir_roundtrips_json_and_compiles_with_inline_assertions() {
    let sc = sven_vs_pudge_scenario();
    assert_eq!(sc.schema_version, SCENARIO_IR_SCHEMA_VERSION);
    let json = sc.to_json_pretty().expect("serialize scenario");
    let decoded = ScenarioIr::from_json(&json).expect("deserialize scenario");
    assert_eq!(sc, decoded);

    let lua = compile_to_vscript(&decoded, &VscriptOptions::default()).expect("compile lua");
    assert!(lua.contains("CreateUnitByName(\"npc_dota_hero_sven\""));
    assert!(lua.contains("DOTA_UNIT_ORDER_CAST_TARGET"));
    assert!(lua.contains("assert_bool(\"after_bolt\", \"pudge_stunned\""));
    assert!(lua.contains("assert_range(\"after_bolt\", \"pudge_dmg_range\""));
    assert!(lua.contains("assert_near(\"after_bolt\", \"bolt_on_cd\""));
    assert!(lua.contains("ORACLE_CASE_RESULT"));
    assert!(lua.contains("ORACLE_BATCH_MODE"));
    assert!(lua.contains("IsDebuffImmune"));
}

#[test]
fn compiler_rejects_unsupported_and_invalid_scenarios_cleanly() {
    let mut unsupported = sven_vs_pudge_scenario();
    unsupported.unsupported = Some(UnsupportedReason::ReplayParity);
    assert_eq!(
        compile_to_vscript(&unsupported, &VscriptOptions::default()),
        Err(CompileError::Unsupported(UnsupportedReason::ReplayParity))
    );

    let mut bad_hero = sven_vs_pudge_scenario();
    bad_hero.setup.heroes[0].hero_key = "npc_dota_hero_not_real".into();
    assert_eq!(
        compile_to_vscript(&bad_hero, &VscriptOptions::default()),
        Err(CompileError::UnknownHero("npc_dota_hero_not_real".into()))
    );

    let empty = ScenarioIr::new("empty");
    assert_eq!(
        compile_to_vscript(&empty, &VscriptOptions::default()),
        Err(CompileError::EmptyScenario)
    );
}

#[test]
fn run_in_bota_executes_scenario_ir_and_checks_all_assertions() {
    let sc = sven_vs_pudge_scenario();
    let res = run_in_bota(&sc).expect("run_in_bota succeeds");
    assert!(
        res.passed,
        "expected all assertions to pass in bota: {:?}",
        res.assertions
            .iter()
            .filter(|a| !a.passed)
            .collect::<Vec<_>>()
    );
    assert_eq!(res.captures.len(), 3);
    assert!(res.assertions.len() >= 9);
}

#[test]
fn emit_bota_testkit_rust_produces_idiomatic_black_box_test() {
    let sc = sven_vs_pudge_scenario();
    let ev = OracleEvidence {
        dota_build: "7.42a (build 6997)".into(),
        seed: Some(42),
        summary: "Storm Bolt damage check".into(),
        diffs: vec![PropertyDiff {
            checkpoint: "after_bolt".into(),
            actor: "dire_1".into(),
            property: "hp".into(),
            bota_value: "468".into(),
            dota_value: "466".into(),
        }],
    };
    let rust = emit_bota_testkit_rust(&sc, &ev);
    assert!(rust.contains("#[test]"));
    assert!(rust.contains("fn sven_storm_bolt_and_bkb_vs_pudge()"));
    assert!(rust.contains("ScenarioBuilder::new()"));
    assert!(rust.contains("s.observe("));
    assert!(rust.contains("Dota 7.42a (build 6997)"));
    assert!(!rust.contains("bota_server"));
    assert!(!rust.contains(".world()"));
    assert!(!rust.contains("assert_eq!"));
}

#[test]
fn unified_observe_non_macro_assertions_and_deltas_work() {
    let storm_bolt = catalog::resolve_ability_key("sven_storm_bolt").expect("sven_storm_bolt");
    let (mut s, [sven, pudge]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            Seat::rad(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(7)
                .learn(storm_bolt, 4)
                .item("item_black_king_bar")
                .passive(),
            Seat::dire(HeroId::PUDGE).at(ARENA_EAST).level(1).passive(),
        ])
        .build();

    let hp_before = s.observe(pudge).hp;
    s.observe(pudge).alive.assert_true();
    s.observe(sven)
        .item("item_black_king_bar")
        .has
        .assert_true();
    s.observe(sven).ability(storm_bolt).level.assert_eq(4);
    s.observe(pudge)
        .pos
        .assert_near(ARENA_EAST, Fixed::from_int(16));
    s.observe(sven).disarmed.assert_false();
    s.observe(pudge).disarmed.assert_false();
    s.observe(pudge).stunned.assert_false();

    let mark = s.checkpoint();
    s.hero(sven).cast_on(storm_bolt, pudge).until_hit();

    let hp_after = s.observe(pudge).hp;
    s.observe(pudge).stunned.assert_true();
    s.observe(pudge).status(StatusFlags::STUNNED).assert_true();
    (hp_before - hp_after).assert_gt(180);
    s.observe_damage_since(mark, pudge)
        .by_ability(storm_bolt)
        .assert_in(180..=320);

    s.hero(sven).use_item("item_black_king_bar");
    s.advance(100.ms());
    s.observe(sven).debuff_immune.assert_true();
}

#[test]
fn expect_dota_bug_compiles_xfail_metadata_and_causal_waits() {
    let mut sc = sven_vs_pudge_scenario();
    sc.expected_dota_bug = Some(DotaBugRef::new("demo-bug-001", "known Valve bug"));
    let lua = compile_to_vscript(&sc, &VscriptOptions::default()).expect("compile lua");
    assert!(lua.contains("scenario_dota_bug = { id = \"demo-bug-001\""));
    assert!(lua.contains("assertions_xfail"));
    assert!(lua.contains("assertions_xpass"));
    assert!(lua.contains("kind = \"wait\""));
    assert!(lua.contains("damage_taken_by_infl"));
}

#[test]
fn fuzzer_generates_deterministic_calibrated_scenarios_and_shrinks() {
    let cfg = FuzzConfig {
        seed: 1337,
        ..FuzzConfig::default()
    };
    let (sc_a, res_a) = generate_calibrated_scenario(0, &cfg).expect("fuzz scenario 0");
    let (sc_b, _) = generate_calibrated_scenario(0, &cfg).expect("fuzz scenario 0 repeat");
    assert_eq!(
        sc_a, sc_b,
        "fuzzer must be 100% deterministic for fixed seed"
    );
    assert!(
        res_a.passed,
        "calibrated assertions must pass natively in bota"
    );
    assert!(sc_a.assertion_count() > 0);
    let lua = compile_to_vscript(&sc_a, &VscriptOptions::default()).expect("compile fuzz lua");
    assert!(lua.contains("ORACLE_CASE_RESULT"));

    // Verify shrinking truncates after the first failing checkpoint cleanly.
    let mut multi = sven_vs_pudge_scenario();
    multi.steps.push(StepIr::Cheat {
        op: CheatOpIr::ApplyControl {
            caster: Some("rad_0".into()),
            target: "dire_1".into(),
            control: ControlKindIr::Silence,
            duration_secs: 2.0,
        },
    });
    let shrunk = shrink_scenario(&multi, Some("after_bolt"));
    assert!(shrunk.steps.len() < multi.steps.len());
    assert!(matches!(
        shrunk.steps.last(),
        Some(StepIr::Checkpoint(cp)) if cp.label == "after_bolt"
    ));

    // Also verify all 5 fuzz archetypes across 10 indices compile and pass in bota.
    for idx in 0..10 {
        let (sc, res) = generate_calibrated_scenario(idx, &cfg).expect("fuzz scenario");
        assert!(res.passed, "fuzz idx {idx} ({}) failed in bota", sc.name);
        compile_to_vscript(&sc, &VscriptOptions::default()).expect("compile fuzz scenario");
    }
    let _ = Vec2::ZERO;
}
