//! Integration tests for `dotaoss_testkit::vscript`: catalog bijectivity, `ScenarioIr` JSON
//! round-trip, VScript Lua compilation with inline assertions, native `run_in_dotaoss` execution,
//! `emit_dotaoss_testkit_rust` codegen, and deterministic calibrated fuzzing + shrinking.

use dotaoss_core::{HEROES, hero_def};
use dotaoss_proto::{Angle, Fixed, HeroId, StatusFlags, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::run_in_dotaoss;
use dotaoss_testkit::vscript::{
    AssertionIr, AssertionKind, CheatOpIr, CheckpointIr, CompileError, ControlKindIr, DamageKindIr,
    DotaBugRef, FuzzConfig, HeroSetupIr, LearnedAbilityIr, OracleEvidence, OrderIr, Pos2,
    PropertyDiff, SCENARIO_IR_SCHEMA_VERSION, ScenarioIr, StatusFlagKind, StepIr, TeamIr,
    UnsupportedReason, VscriptOptions, WaitEventIr, catalog, compile_to_vscript,
    emit_dotaoss_testkit_rust, generate_calibrated_scenario, shrink_scenario,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Interval, ScenarioBuilder, Seat, fixed,
};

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
    // At 1000 units/s the bolt crosses at most the 250 between centres,
    // at least the gap between the two 24-unit bounds. Bracket on the match grid.
    let hz = u64::from(dotaoss_core::rules::TICKS_PER_SECOND);
    let cooldown_at = |frames: u64| {
        12.s() - std::time::Duration::from_nanos((frames * 1_000_000_000 + hz / 2) / hz)
    };
    let first_contact = (250 - 24 - 24) * hz / 1000;
    let last_contact = (250 * hz).div_ceil(1000);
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
                        // 320 through 27% resistance (25% + 16 INT × 0.125%).
                        // The pool and the hit expose whole health.
                        min: -234,
                        max: -233,
                    },
                ),
                AssertionIr::new(
                    "pudge_dmg_range",
                    "dire_1",
                    AssertionKind::DamageTakenRange {
                        window: Some("bolt".into()),
                        damage_kind: None,
                        inflictor: Some("sven_storm_bolt".into()),
                        min: 233,
                        max: 234,
                    },
                ),
                AssertionIr::new(
                    "bolt_on_cd",
                    "rad_0",
                    AssertionKind::AbilityCooldownRange {
                        ability_key: "sven_storm_bolt".into(),
                        min: cooldown_at(last_contact),
                        max: cooldown_at(first_contact),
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
fn catalog_maps_all_128_heroes_and_coordinates_bijectively() {
    assert_eq!(HEROES.len(), 128);
    for h in &HEROES {
        assert!(h.key.starts_with("npc_dota_hero_"), "hero key: {}", h.key);
        assert_eq!(catalog::hero_key(h.id), Some(h.key));
        assert_eq!(catalog::resolve_hero_key(h.key), Some(h.id));
    }
    let sven = hero_def(HeroId::SVEN).expect("sven def");
    assert_eq!(sven.key, "npc_dota_hero_sven");

    let pos = Pos2::from_vec2(ARENA_WEST);
    let (dx, dy) = catalog::dotaoss_to_dota_xy(pos);
    // Dota's world origin is the map centre, DotaOSS's its corner: half of the 18432-unit map apart.
    let centre = dotaoss_core::rules::MAP_SIZE / 2;
    assert_eq!(
        (dx.round() as i32, dy.round() as i32),
        (
            ARENA_WEST.x.to_int() - centre,
            ARENA_WEST.y.to_int() - centre
        )
    );
    let back = catalog::dota_to_dotaoss_pos(dx, dy);
    assert_eq!(back.to_vec2(), ARENA_WEST);

    let east_deg = catalog::angle_to_deg(Angle { brads: 0 });
    let (fx, fy) = catalog::deg_to_forward_xy(east_deg);
    assert_eq!((fx, fy), (1.0, 0.0));
}

#[test]
fn scenario_ir_roundtrips_json_and_compiles_with_inline_assertions() {
    let sc = sven_vs_pudge_scenario();
    assert_eq!(sc.schema_version, SCENARIO_IR_SCHEMA_VERSION);
    let json = sc.to_json_pretty().expect("serialize scenario");
    let decoded = ScenarioIr::from_json(&json).expect("deserialize scenario");
    assert_eq!(sc, decoded);
    let mut old = sc.clone();
    old.schema_version = 1;
    let error = ScenarioIr::from_json(&old.to_json_pretty().unwrap()).unwrap_err();
    assert!(error.contains("unsupported scenario schema 1"), "{error}");

    let lua = compile_to_vscript(&decoded, &VscriptOptions::default()).expect("compile lua");
    assert!(lua.contains("CreateUnitByName(\"npc_dota_hero_sven\""));
    assert!(lua.contains("DOTA_UNIT_ORDER_CAST_TARGET"));
    assert!(lua.contains("assert_bool(\"after_bolt\", \"pudge_stunned\""));
    assert!(lua.contains("assert_range(\"after_bolt\", \"pudge_dmg_range\""));
    assert!(lua.contains("assert_range(\"after_bolt\", \"bolt_on_cd\""));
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

fn first_checkpoint_assertions(sc: &mut ScenarioIr) -> &mut Vec<AssertionIr> {
    sc.steps
        .iter_mut()
        .find_map(|step| match step {
            StepIr::Checkpoint(cp) => Some(&mut cp.assertions),
            _ => None,
        })
        .expect("fixture has a checkpoint")
}

#[test]
fn compiler_refuses_checks_dota_gives_no_way_to_observe() {
    // Typed damage filters are now supported via oracle_damage_listener (MODIFIER_EVENT_ON_TAKEDAMAGE).
    let mut typed_damage = sven_vs_pudge_scenario();
    first_checkpoint_assertions(&mut typed_damage).push(AssertionIr::new(
        "magical_only",
        "dire_1",
        AssertionKind::DamageTakenEq {
            window: None,
            damage_kind: Some(DamageKindIr::Magical),
            inflictor: None,
            expected: 0,
        },
    ));
    let lua = compile_to_vscript(&typed_damage, &VscriptOptions::default())
        .expect("damage-type filter compiles with oracle_damage_listener");
    assert!(
        lua.contains("damage_taken_by_kind[\"dire_1\"][DAMAGE_TYPE_MAGICAL]"),
        "expected typed damage lookup in generated Lua"
    );

    let mut rejected_stop = sven_vs_pudge_scenario();
    rejected_stop.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::Stop,
        expect_rejected: Some(true),
    });
    let err = compile_to_vscript(&rejected_stop, &VscriptOptions::default())
        .expect_err("a stop order changes nothing Dota could show");
    assert!(err.to_string().contains("stop or hold"), "{err}");
}

#[test]
fn compiled_scenario_places_units_like_dota_and_reads_orders_from_their_effect() {
    let lua = compile_to_vscript(&sven_vs_pudge_scenario(), &VscriptOptions::default())
        .expect("compile lua");
    assert!(lua.contains("place_exact(\"rad_0\", u, p)"));
    assert!(
        !lua.contains("u:SetAbsOrigin("),
        "a forced position leaves a unit stuck in Dota"
    );
    assert!(lua.contains("pending_order_checks[#pending_order_checks + 1]"));
    assert!(
        !lua.contains("is_order_blocked"),
        "rejections are observed, not predicted"
    );
    assert!(!lua.contains("dota_hp_tol"), "no fitted tolerances");
    assert!(lua.contains("damage_rounding(hits)"));
    assert!(lua.contains("float_step(GameRules:GetGameTime() + expected)"));
    assert!(lua.contains("float_step(expected) + 1/65536"));
}

#[test]
fn compiled_scenario_requires_order_checks_and_causal_waits_to_finish() {
    let mut sc = sven_vs_pudge_scenario();
    sc.steps
        .retain(|step| !matches!(step, StepIr::Checkpoint(_)));
    assert_eq!(sc.assertion_count(), 2);
    let lua = compile_to_vscript(&sc, &VscriptOptions::default()).unwrap();
    assert!(lua.contains("local expected_checks = 2"));
    assert!(lua.contains("assertions_total ~= expected_checks"));
    assert!(lua.contains("wait timed out"));
    assert!(!lua.contains("satisfied or wait_elapsed"));
}

#[test]
fn run_in_dotaoss_executes_scenario_ir_and_checks_all_assertions() {
    let sc = sven_vs_pudge_scenario();
    let res = run_in_dotaoss(&sc).expect("run_in_dotaoss succeeds");
    assert!(
        res.passed,
        "expected all assertions to pass in DotaOSS: {:?}",
        res.assertions
            .iter()
            .filter(|a| !a.passed)
            .collect::<Vec<_>>()
    );
    assert_eq!(res.captures.len(), 3);
    assert!(res.assertions.len() >= 9);
}

#[test]
fn an_unmet_causal_wait_fails_before_the_next_assertion() {
    let mut scenario = sven_vs_pudge_scenario();
    scenario.steps.insert(
        0,
        StepIr::WaitUntil {
            event: WaitEventIr::Death {
                actor: "dire_1".into(),
            },
            max_ticks: 2,
        },
    );
    let error = run_in_dotaoss(&scenario).expect_err("Pudge is alive");
    assert!(error.contains("wait timed out after 2 ticks"), "{error}");
}

#[test]
fn an_owned_bear_has_its_own_pools_in_the_scenario() {
    let mut scenario = ScenarioIr::new("owned_bear");
    let mut druid = HeroSetupIr::new(
        "druid",
        TeamIr::Radiant,
        "npc_dota_hero_lone_druid",
        Pos2::from_vec2(ARENA_WEST),
    );
    let ability = "lone_druid_spirit_bear";
    druid.abilities.push(LearnedAbilityIr {
        ability_key: ability.into(),
        level: 1,
    });
    scenario.setup.heroes.push(druid);
    scenario.steps = vec![
        StepIr::Order {
            actor: "druid".into(),
            order: OrderIr::CastNoTarget {
                ability_key: ability.into(),
            },
            expect_rejected: Some(false),
        },
        StepIr::BindSummon {
            actor: "bear".into(),
            owner: "druid".into(),
            ability_key: ability.into(),
            unit_key: "npc_dota_lone_druid_bear1".into(),
            ordinal: 0,
        },
        StepIr::Checkpoint(CheckpointIr {
            label: "bear_ready".into(),
            capture_actors: vec!["bear".into()],
            assertions: vec![
                AssertionIr::new(
                    "health",
                    "bear",
                    AssertionKind::MaxHpRange {
                        min: 1500,
                        max: 1500,
                    },
                ),
                AssertionIr::new(
                    "mana",
                    "bear",
                    AssertionKind::MaxManaRange { min: 300, max: 300 },
                ),
                AssertionIr::new(
                    "fraction",
                    "bear",
                    AssertionKind::HealthFractionEq {
                        expected: Fixed::ONE,
                    },
                ),
            ],
        }),
    ];
    compile_to_vscript(&scenario, &VscriptOptions::default()).expect("supported summon");
    let run = run_in_dotaoss(&scenario).expect("bear should spawn");
    assert_eq!(run.assertions.len(), 4);
    assert!(run.passed, "{:?}", run.assertions);
}

#[test]
fn emit_dotaoss_testkit_rust_produces_idiomatic_black_box_test() {
    let sc = sven_vs_pudge_scenario();
    let ev = OracleEvidence {
        dota_build: "7.42a (build 6997)".into(),
        seed: Some(42),
        summary: "Storm Bolt damage check".into(),
        diffs: vec![PropertyDiff {
            checkpoint: "after_bolt".into(),
            actor: "dire_1".into(),
            property: "hp".into(),
            dotaoss_value: "468".into(),
            dota_value: "466".into(),
        }],
    };
    let rust = emit_dotaoss_testkit_rust(&sc, &ev);
    assert!(rust.contains("#[test]"));
    assert!(rust.contains("use dotaoss_scenarios::Build as _;"));
    assert!(rust.contains("fn sven_storm_bolt_and_bkb_vs_pudge()"));
    assert!(rust.contains("ScenarioBuilder::new()"));
    assert!(rust.contains("HeroId::SVEN"));
    assert!(rust.contains("HeroId::PUDGE"));
    assert!(rust.contains(".passive()"));
    assert!(rust.contains("s.observe("));
    assert!(rust.contains("Dota 7.42a (build 6997)"));
    assert!(!rust.contains("Fixed { raw:"));
    assert!(!rust.contains(".disarmed()"));
    assert!(!rust.contains("fn hero_key"));
    assert!(!rust.contains("fn ability_key"));
    assert!(!rust.contains("fn item_key"));
    assert!(!rust.contains("#![allow(unused_imports"));
    assert!(!rust.contains("dotaoss_server"));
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
    s.observe(pudge).pos.assert_eq(ARENA_EAST);
    s.observe(sven).disarmed.assert_false();
    s.observe(pudge).disarmed.assert_false();
    s.observe(pudge).stunned.assert_false();

    // Storm Hammer level 4 deals `AbilityDamage` 320 Magical through Pudge's resistance: the
    // product, rounded either way.
    let bolt = (Fixed::ONE - s.view(pudge).magic_resist).mul_ratio(320, 1);
    let bolt = Interval::whole_units("320 × (1 − Pudge magic resistance)", bolt);
    let mark = s.checkpoint();
    s.hero(sven).cast_on(storm_bolt, pudge).until_hit();

    let hp_after = s.observe(pudge).hp;
    s.observe(pudge).stunned.assert_true();
    s.observe(pudge).status(StatusFlags::STUNNED).assert_true();
    (hp_before - hp_after).assert_gt(180);
    s.observe_damage_since(mark, pudge)
        .by_ability(storm_bolt)
        .assert_in(bolt);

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
    let (sc_a, res_a) =
        generate_calibrated_scenario(&dotaoss_world::KITS, 0, &cfg).expect("fuzz scenario 0");
    let (sc_b, _) = generate_calibrated_scenario(&dotaoss_world::KITS, 0, &cfg)
        .expect("fuzz scenario 0 repeat");
    assert_eq!(
        sc_a, sc_b,
        "fuzzer must be 100% deterministic for fixed seed"
    );
    assert!(
        res_a.passed,
        "calibrated assertions must pass natively in DotaOSS"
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

    // Also verify all 5 fuzz archetypes across 10 indices compile and pass in DotaOSS.
    for idx in 0..10 {
        let (sc, res) =
            generate_calibrated_scenario(&dotaoss_world::KITS, idx, &cfg).expect("fuzz scenario");
        assert!(res.passed, "fuzz idx {idx} ({}) failed in DotaOSS", sc.name);
        compile_to_vscript(&sc, &VscriptOptions::default()).expect("compile fuzz scenario");
    }
    let _ = Vec2::ZERO;
}

#[test]
fn expanded_fuzzer_covers_multi_hero_chains_real_attacks_and_mixed_units_without_disarmed_crutch() {
    let cfg = FuzzConfig {
        seed: 742,
        ..FuzzConfig::default()
    };
    let mut saw_multi_hero = false;
    let mut saw_big_skirmish = false;
    let mut saw_causal_chain = false;
    let mut saw_real_attack = false;
    let mut saw_mixed_or_save = false;

    for idx in 0..64 {
        let (sc, res) = generate_calibrated_scenario(&dotaoss_world::KITS, idx, &cfg)
            .expect("generate fuzz scenario");
        assert!(res.passed, "fuzz idx {idx} ({}) failed in DotaOSS", sc.name);
        assert!(sc.assertion_count() > 0);
        for h in &sc.setup.heroes {
            assert!(
                h.no_auto_attack && !h.disarmed,
                "fuzz hero {} in {} must use no_auto_attack instead of disarmed crutch",
                h.id,
                sc.name
            );
        }
        if sc.setup.heroes.len() >= 4 {
            saw_multi_hero = true;
        }
        if sc.setup.heroes.len() >= 6 {
            saw_big_skirmish = true;
        }
        if sc.name.contains("_causal_")
            || sc.name.contains("_soulbind_")
            || sc.name.contains("_bounce_")
            || sc.name.contains("_refresher_")
        {
            saw_causal_chain = true;
        }
        if sc.name.contains("_attack_")
            || sc.name.contains("_evasion_")
            || sc.name.contains("_reflect_")
            || sc.name.contains("_real_disarm_")
        {
            saw_real_attack = true;
        }
        if sc.name.contains("_mixed_")
            || sc.name.contains("_trees_")
            || sc.name.contains("_invis_")
            || sc.name.contains("_lethal_")
        {
            saw_mixed_or_save = true;
        }

        let lua = compile_to_vscript(&sc, &VscriptOptions::default()).expect("compile fuzz lua");
        assert!(lua.contains("ORACLE_CASE_RESULT"));
        assert!(
            lua.contains("dota_player_units_auto_attack_mode"),
            "passive VScript scenarios must suppress auto-attack via convars + SetIdleAcquire(false)"
        );
        assert!(
            !lua.contains(r#"AddNewModifier(foe, nil, "modifier_disarmed", {duration = 600.0})"#),
            "fuzz scenario {} must not emit fake 600s modifier_disarmed",
            sc.name
        );

        let ev = OracleEvidence {
            dota_build: "7.42a (build 6997)".into(),
            seed: Some(cfg.seed),
            summary: String::new(),
            diffs: Vec::new(),
        };
        let rust = emit_dotaoss_testkit_rust(&sc, &ev);
        assert!(
            !rust.contains("Fixed { raw:"),
            "emitted raw Fixed in {}",
            sc.name
        );
        assert!(
            !rust.contains(".disarmed()"),
            "emitted .disarmed() in {}",
            sc.name
        );
        assert!(
            !rust.contains(" ms(") && !rust.contains("(ms("),
            "emitted legacy ms() in {}",
            sc.name
        );
        assert!(
            !rust.contains(" secs(") && !rust.contains("(secs("),
            "emitted legacy secs() in {}",
            sc.name
        );
    }

    assert!(saw_multi_hero, "expected >=4-hero skirmish scenarios");
    assert!(
        saw_big_skirmish,
        "expected >=6-hero (3v3/4v4/5v5) skirmish scenarios"
    );
    assert!(
        saw_causal_chain,
        "expected multi-step causal combat chain scenarios"
    );
    assert!(
        saw_real_attack,
        "expected real auto-attack/evasion/reflection/disarm scenarios"
    );
    assert!(
        saw_mixed_or_save,
        "expected mixed-unit/trees/invis/lethal-save scenarios"
    );
}

#[test]
fn rust_emit_hero_const_expr_maps_every_registered_hero() {
    use dotaoss_testkit::vscript::hero_const_expr;
    assert_eq!(
        hero_const_expr("npc_dota_hero_nevermore"),
        "HeroId::SHADOW_FIEND"
    );
    assert_eq!(
        hero_const_expr("npc_dota_hero_queenofpain"),
        "HeroId::QUEEN_OF_PAIN"
    );
    assert_eq!(
        hero_const_expr("npc_dota_hero_necrolyte"),
        "HeroId::NECROPHOS"
    );
    assert_eq!(
        hero_const_expr("npc_dota_hero_skeleton_king"),
        "HeroId::WRAITH_KING"
    );
    assert_eq!(hero_const_expr("npc_dota_hero_zuus"), "HeroId::ZEUS");
    assert_eq!(
        hero_const_expr("npc_dota_hero_vengefulspirit"),
        "HeroId::VENGEFUL_SPIRIT"
    );
    assert_eq!(hero_const_expr("npc_dota_hero_sven"), "HeroId::SVEN");
    assert!(dotaoss_core::HEROES.len() >= 127);
    for h in dotaoss_core::HEROES {
        let expr = hero_const_expr(h.key);
        assert!(
            expr.starts_with("HeroId::"),
            "bad hero expr for {}: {expr}",
            h.key
        );
        let sym = expr.strip_prefix("HeroId::").expect("prefix");
        assert!(
            sym.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'),
            "non-ident hero symbol for {}: {expr}",
            h.key
        );
    }
}

#[test]
fn vscript_compiler_and_runner_enforce_harness_hygiene_fixes() {
    use dotaoss_testkit::vscript::{
        AssertionIr, AssertionKind, CheatOpIr, CheckpointIr, HeroSetupIr, LearnedAbilityIr,
        OrderIr, Pos2, ScenarioIr, StepIr, TeamIr,
    };

    // 1. Toggle items (RC-FUZZ-02), RegrowAllTrees (RC-FUZZ-04), ensure_seat_owner (RC-FUZZ-05),
    //    Strong dispel RemoveExceptions=true (RC-FUZZ-06), unconditional day SetTimeOfDay (RC-FUZZ-08),
    //    and ArmorRange / MoveSpeedRange (RC-FUZZ-11).
    let mut sc = ScenarioIr::new("harness_hygiene_contract");
    sc.setup.night = None; // must still emit SetTimeOfDay(0.25) so night never bleeds across batch
    let mut dk = HeroSetupIr::new(
        "rad_0",
        TeamIr::Radiant,
        "npc_dota_hero_dragon_knight",
        Pos2::new(11248.0, 14948.0),
    );
    dk.level = 20;
    dk.abilities.push(LearnedAbilityIr {
        ability_key: "dragon_knight_elder_dragon_form".into(),
        level: 3,
    });
    dk.scepter = true; // RC-FUZZ-07: must learn 3 ranks BEFORE scepter -> Black Dragon level 4!
    dk.items.push("item_armlet".into());
    dk.items.push("item_berserkers_sabatons".into());
    dk.no_auto_attack = true;
    dk.held = true;

    let mut foe = HeroSetupIr::new(
        "dire_0",
        TeamIr::Dire,
        "npc_dota_hero_pudge",
        Pos2::new(11508.0, 14948.0),
    );
    foe.level = 18;
    foe.no_auto_attack = true;
    foe.held = true;
    sc.setup.heroes = vec![dk, foe];

    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        // Even UseItemNoTarget on a toggle item must compile to DOTA_UNIT_ORDER_CAST_TOGGLE!
        order: OrderIr::UseItemNoTarget {
            item_key: "item_armlet".into(),
        },
        expect_rejected: Some(false),
    });
    sc.steps.push(StepIr::Order {
        actor: "rad_0".into(),
        order: OrderIr::ToggleItem {
            item_key: "item_berserkers_sabatons".into(),
        },
        expect_rejected: Some(false),
    });
    sc.steps.push(StepIr::Cheat {
        op: CheatOpIr::Dispel {
            actor: "rad_0".into(),
            strong: true,
            buffs: false,
        },
    });
    sc.steps.push(StepIr::AdvanceTicks { ticks: 5 });
    sc.steps.push(StepIr::Checkpoint(CheckpointIr {
        label: "check".into(),
        capture_actors: vec!["rad_0".into(), "dire_0".into()],
        assertions: vec![
            AssertionIr::new(
                "a0",
                "rad_0",
                AssertionKind::AbilityLevelEq {
                    ability_key: "dragon_knight_elder_dragon_form".into(),
                    expected: 4,
                },
            ),
            AssertionIr::new(
                "a1",
                "rad_0",
                AssertionKind::MoveSpeedRange {
                    min: fixed!(200),
                    max: fixed!(500),
                },
            ),
            AssertionIr::new(
                "a2",
                "rad_0",
                AssertionKind::ArmorRange {
                    min: fixed!(1),
                    max: fixed!(60),
                },
            ),
        ],
    }));

    let res = run_in_dotaoss(&sc).expect("run_in_dotaoss");
    assert!(
        res.passed,
        "RC-FUZZ-07/11 failed in DotaOSS: {:?}",
        res.assertions
    );

    let lua = compile_to_vscript(&sc, &VscriptOptions::default()).expect("compile lua");
    assert_eq!(
        lua.matches("DOTA_UNIT_ORDER_CAST_TOGGLE").count(),
        2,
        "RC-FUZZ-02: both item_armlet and item_berserkers_sabatons must emit CAST_TOGGLE"
    );
    assert!(
        lua.contains("GridNav:RegrowAllTrees()"),
        "RC-FUZZ-04: batch setup & cleanup must regrow felled trees"
    );
    assert!(
        lua.contains("ensure_seat_owner("),
        "RC-FUZZ-05: heroes must acquire distinct seat player owners"
    );
    assert!(
        lua.contains("u:Purge(false, true, false, true, true)"),
        "RC-FUZZ-06: strong dispel Purge must pass RemoveExceptions=true"
    );
    assert!(
        lua.contains("GameRules:SetTimeOfDay(0.25)"),
        "RC-FUZZ-08: daytime cases must unconditionally reset SetTimeOfDay(0.25)"
    );
    assert!(
        lua.contains("assert_range(")
            && lua.contains(r#""move_speed""#)
            && lua.contains(r#""armor""#),
        "RC-FUZZ-11: ArmorRange & MoveSpeedRange must compile to assert_range"
    );

    let ev = OracleEvidence {
        dota_build: "7.42a (build 6997)".into(),
        seed: Some(1),
        summary: String::new(),
        diffs: Vec::new(),
    };
    let rust = emit_dotaoss_testkit_rust(&sc, &ev);
    assert!(rust.contains(
        ".move_speed.assert_in(dotaoss_testkit::Interval::data(\"a1\", fixed!(200)..=fixed!(500)))"
    ));
    assert!(rust.contains(
        ".armor.assert_in(dotaoss_testkit::Interval::data(\"a2\", fixed!(1)..=fixed!(60)))"
    ));
}

#[test]
fn compiler_keeps_zero_damage_and_open_cooldown_bounds_strict() {
    let mut sc = sven_vs_pudge_scenario();
    let checks = first_checkpoint_assertions(&mut sc);
    checks.push(AssertionIr::new(
        "zero",
        "dire_1",
        AssertionKind::DamageTakenRange {
            window: None,
            damage_kind: None,
            inflictor: None,
            min: 0,
            max: 0,
        },
    ));
    // [1 ns, 1 s] is how a strict positive lower bound can be represented.
    checks.push(AssertionIr::new(
        "active",
        "rad_0",
        AssertionKind::AbilityCooldownRange {
            ability_key: "sven_storm_bolt".into(),
            min: std::time::Duration::from_nanos(1),
            max: 1.s(),
        },
    ));
    let cooldown = checks.last_mut().unwrap();
    cooldown.derivation = Some("positive cooldown through one second".into());
    let lua = compile_to_vscript(&sc, &VscriptOptions::default()).unwrap();
    let zero = lua.lines().find(|l| l.contains("\"zero\"")).unwrap();
    assert!(zero.contains("dealt, 0, 0)"), "{zero}");
    let active = lua.lines().find(|l| l.contains("\"active\"")).unwrap();
    assert!(
        active.contains("0.000000001, 1, nil, nil, \"positive cooldown through one second\")"),
        "{active}"
    );
    let ev = OracleEvidence {
        dota_build: "7.42a".into(),
        seed: None,
        summary: String::new(),
        diffs: Vec::new(),
    };
    let rust = emit_dotaoss_testkit_rust(&sc, &ev);
    assert!(rust.contains("1e-9.s()..=1.0.s()"), "{rust}");
}

#[test]
fn oracle_equality_rejects_adjacent_fixed_values_and_preserves_fractional_targets() {
    let mut sc = sven_vs_pudge_scenario();
    sc.setup.heroes[0].pos = Pos2::new(13248.25, 5000.25);
    let checks = first_checkpoint_assertions(&mut sc);
    checks.push(AssertionIr::new(
        "one_step_fast",
        "rad_0",
        AssertionKind::MoveSpeedEq {
            expected: fixed!(325) + Fixed::EPSILON,
        },
    ));
    checks.push(AssertionIr::new(
        "fractional",
        "rad_0",
        AssertionKind::PosEq {
            expected: Vec2 {
                x: fixed!(13248.25),
                y: fixed!(5000.5),
            },
        },
    ));
    checks.push(AssertionIr::new(
        "one_nanosecond",
        "rad_0",
        AssertionKind::AbilityCooldownEq {
            ability_key: "sven_storm_bolt".into(),
            expected: std::time::Duration::from_nanos(1),
        },
    ));
    let res = run_in_dotaoss(&sc).expect("run equality fixture");
    for id in ["one_step_fast", "fractional", "one_nanosecond"] {
        let outcome = res
            .assertions
            .iter()
            .find(|a| a.id == id)
            .expect("assertion was evaluated");
        assert!(!outcome.passed, "{id} incorrectly passed");
    }
    let ev = OracleEvidence {
        dota_build: "7.42a".into(),
        seed: None,
        summary: String::new(),
        diffs: Vec::new(),
    };
    let rust = emit_dotaoss_testkit_rust(&sc, &ev);
    assert!(
        rust.contains(
            ".at(Vec2 { x: dotaoss_testkit::fixed!(13248.25), y: dotaoss_testkit::fixed!(5000.25) })"
        ),
        "{rust}"
    );
    assert!(
        rust.contains(".pos.assert_eq(Vec2 { x: fixed!(13248.25), y: fixed!(5000.5) })"),
        "{rust}"
    );
}
