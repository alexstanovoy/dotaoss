use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{HeroId, NavTarget, Order, SlotId, Team};

use crate::aot_host_spec::{
    BUILTIN_FIXTURE_SOURCES, CONSTANTS, HOST_FUNCTIONS, STACK_OVERFLOW_FIXTURE_SOURCES,
    UPVALUE_LIMIT_FIXTURE_SOURCES, WORKSHOP_CONSTANTS,
};
use crate::{BotSeat, LuaTeam, ModuleBank, SCRIPT_LIMITS, ScriptKind, test_support as support};

const LUA_STDLIB_GLOBALS: &[&str] = &[
    "_G",
    "_VERSION",
    "assert",
    "collectgarbage",
    "coroutine",
    "debug",
    "dofile",
    "error",
    "gcinfo",
    "getfenv",
    "getmetatable",
    "ipairs",
    "load",
    "loadfile",
    "loadstring",
    "math",
    "module",
    "newproxy",
    "next",
    "package",
    "pairs",
    "pcall",
    "print",
    "rawequal",
    "rawget",
    "rawset",
    "require",
    "select",
    "setfenv",
    "setmetatable",
    "string",
    "table",
    "tonumber",
    "tostring",
    "type",
    "unpack",
    "utf8",
    "xpcall",
];

const SPECIAL_HOST_GLOBALS: &[&str] = &[
    "CDOTABaseAbility_BotScript",
    "CDOTA_Bot_Script",
    "GetScriptDirectory",
];

fn build_bank_from_sources(
    sources: &[(&str, &[u8])],
    limits: crate::Limits,
    prepare: bool,
    extra_comment: bool,
) -> ModuleBank {
    let mut bank = ModuleBank::new(limits);
    if prepare {
        bank.prepare_workshop();
    }
    for &(name, source) in sources {
        if extra_comment && name == "bots/bot_generic" {
            let mut modified = source.to_vec();
            modified.extend_from_slice(b"\n-- fallback fingerprint\n");
            bank.insert(name, &modified).expect("insert modified");
        } else {
            bank.insert(name, source).expect("insert fixture");
        }
    }
    bank
}

fn step_local(
    local: &mut dotaoss_world::local::LocalMatch,
    sessions: &mut [dotaoss_bot_sdk::BotSession],
) {
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[], &[]]).expect("step local"))
    {
        support::fold(session, stream);
    }
}

fn move_target_raw(orders: &[IssuedOrder]) -> Option<(i32, i32)> {
    match orders {
        [
            IssuedOrder::Unit {
                unit: None,
                order:
                    Order::Move {
                        target: NavTarget::Pos(pos),
                    },
                ..
            },
        ] => Some((pos.x.raw, pos.y.raw)),
        _ => None,
    }
}

#[test]
fn aot_host_spec_covers_entire_api_catalogue() {
    let catalogue = LuaTeam::api_catalogue().expect("api catalogue");
    let mut catalogue_constants = BTreeSet::new();
    let mut catalogue_globals = BTreeSet::new();
    for line in catalogue.lines() {
        let Some((kind, name)) = line.split_once('\t') else {
            continue;
        };
        match kind {
            "constant" => {
                catalogue_constants.insert(name);
            }
            "global" => {
                catalogue_globals.insert(name);
            }
            _ => {}
        }
    }

    let mut spec_constants = BTreeSet::new();
    for &(name, _) in CONSTANTS.iter().chain(WORKSHOP_CONSTANTS) {
        assert!(
            spec_constants.insert(name),
            "duplicate constant in aot_host_spec: {name}"
        );
    }
    assert_eq!(
        catalogue_constants, spec_constants,
        "aot_host_spec CONSTANTS/WORKSHOP_CONSTANTS must match api_catalogue constants exactly"
    );

    let stdlib: BTreeSet<&str> = LUA_STDLIB_GLOBALS.iter().copied().collect();
    let special: BTreeSet<&str> = SPECIAL_HOST_GLOBALS.iter().copied().collect();
    let expected_host_fns: BTreeSet<&str> = catalogue_globals
        .into_iter()
        .filter(|name| !stdlib.contains(name) && !special.contains(name))
        .collect();
    let mut spec_host_fns = BTreeSet::new();
    for &name in HOST_FUNCTIONS {
        assert!(
            spec_host_fns.insert(name),
            "duplicate host function in aot_host_spec: {name}"
        );
    }
    assert_eq!(
        expected_host_fns, spec_host_fns,
        "aot_host_spec HOST_FUNCTIONS must match all non-stdlib host globals in api_catalogue"
    );
}

#[cfg(feature = "native")]
#[test]
fn worker_stack_size_matches_required_stack_size() {
    assert_eq!(
        crate::native::WORKER_STACK_SIZE,
        crate::RECOMMENDED_STACK_BYTES
    );
    assert_eq!(
        crate::native::WORKER_STACK_SIZE,
        crate::required_stack_size(&SCRIPT_LIMITS)
    );
    assert_eq!(crate::RECOMMENDED_STACK_BYTES, 16 << 20);
    assert_eq!(crate::DEFAULT_ASSUMED_STACK_BYTES, 2 << 20);
}

// Shared cross-engine pins verified by BOTH `--features native` (interpreter) AND `--features native,aot`.
const EXPECTED_PREPARED_TARGETS: [(i32, i32); 5] = [
    (152_240_128, 206_962_688),
    (139_788_288, 208_928_768),
    (153_550_848, 210_894_848),
    (141_099_008, 212_860_928),
    (154_861_568, 214_827_008),
];
const EXPECTED_PREPARED_FUEL: [u64; 5] = [316, 287, 287, 287, 287];

const EXPECTED_UNPREPARED_TARGETS: [(i32, i32); 5] = [
    (155_975_680, 206_962_688),
    (143_523_840, 208_928_768),
    (157_286_400, 210_894_848),
    (144_834_560, 212_860_928),
    (158_597_120, 214_827_008),
];
const EXPECTED_UNPREPARED_FUEL: [u64; 5] = [314, 285, 285, 285, 285];

const EXPECTED_UPVALUE_120_TARGET: (i32, i32) = (872_349_696, 603_979_776);
const EXPECTED_UPVALUE_120_FUEL: u64 = 274;
const EXPECTED_UPVALUE_60_FALLBACK_FUEL: u64 = 3451;

#[test]
fn builtin_fixture_matches_pinned_orders_and_fuel_across_engines() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let seat = [BotSeat {
        slot: SlotId::of::<0>(),
        hero: HeroId::SHADOW_FIEND,
    }];
    let mut team = LuaTeam::new_measured(
        Team::Radiant,
        &seat,
        SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
        true,
    )
    .expect("measured fixture team");
    team.set_aot_explain(true);
    team.set_modules(build_bank_from_sources(
        BUILTIN_FIXTURE_SOURCES,
        SCRIPT_LIMITS,
        true,
        false,
    ))
    .expect("set fixture modules");
    assert_eq!(team.is_aot_compiled(), crate::aot_enabled());
    team.load_pack().expect("load fixture pack");

    let mut targets = [(0i32, 0i32); 5];
    let mut fuels = [0u64; 5];
    for tick in 0..5 {
        let turn = team.think(&sessions[0]).expect("think");
        assert!(turn.failures.is_empty(), "tick {tick}: {:?}", turn.failures);
        targets[tick] = move_target_raw(&turn.bots[0].orders).expect("single move order");
        fuels[tick] = turn.statistics.as_ref().expect("stats").fuel;
        assert!(
            team.take_aot_explained().is_empty(),
            "tick {tick}: expected zero AOT deopts"
        );
        step_local(&mut local, &mut sessions);
    }
    assert_eq!(targets, EXPECTED_PREPARED_TARGETS, "targets={targets:?}");
    assert_eq!(fuels, EXPECTED_PREPARED_FUEL, "fuels={fuels:?}");
}

#[test]
fn unprepared_bank_matches_pinned_orders_and_fuel_across_engines() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let seat = [BotSeat {
        slot: SlotId::of::<0>(),
        hero: HeroId::SHADOW_FIEND,
    }];
    let mut team = LuaTeam::new_measured(
        Team::Radiant,
        &seat,
        SCRIPT_LIMITS,
        support::DEFAULT_KEYS,
        true,
    )
    .expect("unprepared fixture team");
    team.set_modules(build_bank_from_sources(
        BUILTIN_FIXTURE_SOURCES,
        SCRIPT_LIMITS,
        false,
        false,
    ))
    .expect("set unprepared modules");
    // Unprepared banks must NEVER dispatch to a Workshop-prepared compiled program.
    assert!(!team.is_aot_compiled());
    team.load_pack().expect("load unprepared pack");

    let mut targets = [(0i32, 0i32); 5];
    let mut fuels = [0u64; 5];
    for tick in 0..5 {
        let turn = team.think(&sessions[0]).expect("think");
        assert!(turn.failures.is_empty(), "tick {tick}: {:?}", turn.failures);
        targets[tick] = move_target_raw(&turn.bots[0].orders).expect("single move order");
        fuels[tick] = turn.statistics.as_ref().expect("stats").fuel;
        step_local(&mut local, &mut sessions);
    }
    assert_ne!(
        targets, EXPECTED_PREPARED_TARGETS,
        "unprepared fixture must produce distinct coordinates from Workshop-prepared fixture"
    );
    assert_eq!(targets, EXPECTED_UNPREPARED_TARGETS, "targets={targets:?}");
    assert_eq!(fuels, EXPECTED_UNPREPARED_FUEL, "fuels={fuels:?}");
}

#[test]
fn upvalue_limit_fixture_matches_interpreter_under_tighter_limit() {
    let seat = [BotSeat {
        slot: SlotId::of::<0>(),
        hero: HeroId::SHADOW_FIEND,
    }];

    // 1. Under SCRIPT_LIMITS (120 upvalues): compiles & executes cleanly (AOT-compiled under `aot`).
    {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let mut team = LuaTeam::new_measured(
            Team::Radiant,
            &seat,
            SCRIPT_LIMITS,
            support::DEFAULT_KEYS,
            true,
        )
        .expect("120-upvalue team");
        team.set_aot_explain(true);
        team.set_modules(build_bank_from_sources(
            UPVALUE_LIMIT_FIXTURE_SOURCES,
            SCRIPT_LIMITS,
            true,
            false,
        ))
        .expect("set 120-upvalue modules");
        assert_eq!(team.is_aot_compiled(), crate::aot_enabled());
        team.load_pack().expect("load 120-upvalue pack");
        let turn = team.think(&sessions[0]).expect("think 120");
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        let target = move_target_raw(&turn.bots[0].orders).expect("move target");
        let fuel = turn.statistics.as_ref().expect("stats").fuel;
        assert!(team.take_aot_explained().is_empty(), "expected zero deopts");
        assert_eq!(target, EXPECTED_UPVALUE_120_TARGET, "target={target:?}");
        assert_eq!(fuel, EXPECTED_UPVALUE_120_FUEL, "fuel={fuel}");
    }

    // 2. Under function_upvalues = 60: must refuse compiled program, reject 90-upvalue chunk with
    //    identical syntax refusal, and run the built-in default bot identically on both engines.
    {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let tight_limits = SCRIPT_LIMITS.with_function_upvalues(60);
        let mut team = LuaTeam::new_measured(
            Team::Radiant,
            &seat,
            tight_limits,
            support::DEFAULT_KEYS,
            true,
        )
        .expect("60-upvalue team");
        team.set_modules(build_bank_from_sources(
            UPVALUE_LIMIT_FIXTURE_SOURCES,
            tight_limits,
            true,
            false,
        ))
        .expect("set 60-upvalue modules");
        assert!(!team.is_aot_compiled());
        team.load_pack().expect("load 60-upvalue pack");
        let turn = team.think(&sessions[0]).expect("think 60");
        assert!(
            turn.failures.is_empty(),
            "syntax-refused bot_generic falls back cleanly to built-in default bot: {:?}",
            turn.failures
        );
        // Built-in default bot runs cleanly after takeover chunk refusal (orders must NOT be the
        // 90-upvalue script's move to (4095, 0) — instead built-in bot moves, learns, and buys).
        assert_eq!(turn.bots[0].orders.len(), 3, "{:?}", turn.bots[0].orders);
        assert!(matches!(
            turn.bots[0].orders[0],
            IssuedOrder::Unit {
                unit: None,
                order: Order::Move { .. },
                ..
            }
        ));
        assert!(matches!(
            turn.bots[0].orders[1],
            IssuedOrder::Unit {
                unit: None,
                order: Order::Learn { .. },
                ..
            }
        ));
        assert!(matches!(
            turn.bots[0].orders[2],
            IssuedOrder::Unit {
                unit: None,
                order: Order::Buy { .. },
                ..
            }
        ));
        let fuel = turn.statistics.as_ref().expect("stats").fuel;
        assert_eq!(fuel, EXPECTED_UPVALUE_60_FALLBACK_FUEL, "fuel={fuel}");
    }
}

#[test]
fn custom_loader_installed_before_set_modules_survives_aot_reopen() {
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let seat = [BotSeat {
        slot: SlotId::of::<0>(),
        hero: HeroId::SHADOW_FIEND,
    }];
    let mut team =
        LuaTeam::new(Team::Radiant, &seat, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("team");
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_cb = Arc::clone(&calls);
    team.set_loader(move |module: &crate::ModuleName| {
        if module.to_string() == "bots/custom_extra" {
            calls_cb.fetch_add(1, Ordering::Relaxed);
            Some(b"return { bonus = 77 }".to_vec())
        } else {
            None
        }
    });
    team.set_modules(build_bank_from_sources(
        BUILTIN_FIXTURE_SOURCES,
        SCRIPT_LIMITS,
        true,
        false,
    ))
    .expect("set fixture modules");
    assert_eq!(team.is_aot_compiled(), crate::aot_enabled());
    team.add_script(
        SlotId::of::<0>(),
        ScriptKind::ItemPurchase,
        "bots/custom_check",
        br#"
local extra = require("custom_extra")
function ItemPurchaseThink()
    assert(extra.bonus == 77, "custom loader module value mismatch")
end
"#,
    )
    .expect("add custom_check");
    team.load_pack().expect("load pack");
    let turn = team.think(&sessions[0]).expect("think");
    assert!(turn.failures.is_empty(), "{:?}", turn.failures);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "custom loader must be preserved across AOT reopen and invoked once"
    );
}

#[test]
fn compiled_pack_catches_60_local_recursion_overflow_on_16_mib_thread() {
    std::thread::Builder::new()
        .name("aot-16mib-overflow".to_owned())
        .stack_size(16 << 20)
        .spawn(|| {
            let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
            let seat = [BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }];
            let mut team = LuaTeam::new(Team::Radiant, &seat, SCRIPT_LIMITS, support::DEFAULT_KEYS)
                .expect("team");
            team.set_stack_bytes(16 << 20);
            team.set_aot_explain(true);
            team.set_modules(build_bank_from_sources(
                STACK_OVERFLOW_FIXTURE_SOURCES,
                SCRIPT_LIMITS,
                true,
                false,
            ))
            .expect("set stack overflow modules");
            assert_eq!(team.is_aot_compiled(), crate::aot_enabled());
            team.load_pack().expect("load stack overflow pack");

            for tick in 1..=3i32 {
                let turn = team
                    .think(&sessions[0])
                    .expect("think after pcall overflow");
                assert!(
                    turn.failures.is_empty(),
                    "tick {tick}: expected pcall to catch stack overflow cleanly: {:?}",
                    turn.failures
                );
                assert_eq!(
                    turn.bots[0].orders.len(),
                    1,
                    "tick {tick}: Think must continue after catching stack overflow"
                );
                assert!(
                    team.take_aot_explained().is_empty(),
                    "tick {tick}: 60-table-local recursion fixture must run compiled without deopts"
                );
                step_local(&mut local, &mut sessions);
            }
        })
        .expect("spawn 16 MiB thread")
        .join()
        .expect("16 MiB thread must not panic or abort with SIGABRT");
}

#[cfg(feature = "aot")]
mod aot_runtime_tests {
    use dotaoss_proto::{HeroId, SlotId, Team};

    use crate::aot_host_spec::{
        BUILTIN_FIXTURE_SOURCES, STACK_OVERFLOW_FIXTURE_SOURCES, UPVALUE_LIMIT_FIXTURE_SOURCES,
    };
    use crate::{BotSeat, LuaTeam, SCRIPT_LIMITS, ScriptKind, test_support as support};

    use super::{build_bank_from_sources, step_local};

    #[test]
    fn fallback_open_mode_runs_uncompiled_script_cleanly() {
        let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let mut team = LuaTeam::new(
            Team::Radiant,
            &[BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            SCRIPT_LIMITS,
            support::DEFAULT_KEYS,
        )
        .expect("fallback team");
        assert!(!team.is_aot_compiled());
        team.add_script(
            SlotId::of::<0>(),
            ScriptKind::Takeover,
            "bots/ad_hoc",
            b"function Think() GetBot():Action_MoveToLocation(Vector(128, 64, 0)) end",
        )
        .expect("add ad_hoc");
        let turn = team.think(&sessions[0]).expect("think");
        assert!(turn.failures.is_empty(), "{:?}", turn.failures);
        assert_eq!(turn.bots[0].orders.len(), 1);
    }

    fn fixture_measured_team(extra_comment: bool, expect_compiled: bool) -> LuaTeam {
        let seat = [BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }];
        let mut team = LuaTeam::new_measured(
            Team::Radiant,
            &seat,
            SCRIPT_LIMITS,
            support::DEFAULT_KEYS,
            true,
        )
        .expect("measured fixture team");
        if expect_compiled {
            team.set_aot_explain(true);
        }
        team.set_modules(build_bank_from_sources(
            BUILTIN_FIXTURE_SOURCES,
            SCRIPT_LIMITS,
            true,
            extra_comment,
        ))
        .expect("set fixture modules");
        assert_eq!(
            team.is_aot_compiled(),
            expect_compiled,
            "unexpected AOT match state for extra_comment={extra_comment}"
        );
        team.load_pack().expect("load fixture pack");
        team
    }

    #[test]
    fn builtin_fixture_compiles_and_matches_fallback_bit_for_bit() {
        let (mut local_aot, mut sessions_aot) = support::local(&[Team::Radiant, Team::Dire]);
        let (mut local_fb, mut sessions_fb) = support::local(&[Team::Radiant, Team::Dire]);
        let mut aot_team = fixture_measured_team(false, true);
        let mut fb_team = fixture_measured_team(true, false);

        for tick in 0..5 {
            let turn_aot = aot_team.think(&sessions_aot[0]).expect("aot think");
            let turn_fb = fb_team.think(&sessions_fb[0]).expect("fb think");
            assert!(
                turn_aot.failures.is_empty(),
                "tick {tick}: {:?}",
                turn_aot.failures
            );
            assert!(
                turn_fb.failures.is_empty(),
                "tick {tick}: {:?}",
                turn_fb.failures
            );
            assert_eq!(
                turn_aot.bots[0].orders, turn_fb.bots[0].orders,
                "tick {tick}: orders diverged between AOT and fallback"
            );
            assert_eq!(
                turn_aot.statistics.as_ref().expect("aot stats").fuel,
                turn_fb.statistics.as_ref().expect("fb stats").fuel,
                "tick {tick}: fuel diverged between AOT and fallback"
            );
            let deopts = aot_team.take_aot_explained();
            assert!(
                deopts.is_empty(),
                "tick {tick}: expected zero AOT deopts, got: {deopts:#?}"
            );
            step_local(&mut local_aot, &mut sessions_aot);
            step_local(&mut local_fb, &mut sessions_fb);
        }
    }

    #[cfg(feature = "native")]
    #[test]
    fn pack_team_fast_path_opens_compiled_program_directly() {
        let pack = crate::native::Pack::new(
            build_bank_from_sources(BUILTIN_FIXTURE_SOURCES, SCRIPT_LIMITS, true, false),
            SCRIPT_LIMITS,
        )
        .expect("pack");
        let mut team = pack
            .team_with_aot_explain(
                Team::Radiant,
                &[BotSeat {
                    slot: SlotId::of::<0>(),
                    hero: HeroId::SHADOW_FIEND,
                }],
                crate::native::DEFAULT_INITIALIZATION_FUEL,
                support::DEFAULT_KEYS,
                true,
            )
            .expect("team");
        assert!(team.is_aot_compiled());
        assert!(
            team.take_aot_explained().is_empty(),
            "setting up compiled pack sources must produce zero deopts"
        );
    }

    #[test]
    fn compiled_and_uncompiled_teams_run_side_by_side_in_same_process() {
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let mut radiant = LuaTeam::new(
            Team::Radiant,
            &[BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            SCRIPT_LIMITS,
            support::DEFAULT_KEYS,
        )
        .expect("radiant");
        radiant
            .set_modules(build_bank_from_sources(
                BUILTIN_FIXTURE_SOURCES,
                SCRIPT_LIMITS,
                true,
                false,
            ))
            .expect("radiant modules");
        radiant.load_pack().expect("radiant pack");

        let mut dire = LuaTeam::new(
            Team::Dire,
            &[BotSeat {
                slot: SlotId::of::<1>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            SCRIPT_LIMITS,
            support::DEFAULT_KEYS,
        )
        .expect("dire");
        dire.set_modules(build_bank_from_sources(
            BUILTIN_FIXTURE_SOURCES,
            SCRIPT_LIMITS,
            true,
            true,
        ))
        .expect("dire modules");
        dire.load_pack().expect("dire pack");

        assert!(radiant.is_aot_compiled());
        assert!(!dire.is_aot_compiled());

        for _ in 0..3 {
            let r_turn = radiant.think(&sessions[0]).expect("radiant think");
            let d_turn = dire.think(&sessions[1]).expect("dire think");
            assert!(r_turn.failures.is_empty(), "{:?}", r_turn.failures);
            assert!(d_turn.failures.is_empty(), "{:?}", d_turn.failures);
            assert_eq!(r_turn.bots[0].orders.len(), 1);
            assert_eq!(d_turn.bots[0].orders.len(), 1);
            step_local(&mut local, &mut sessions);
        }
    }

    #[test]
    fn lookup_pack_requires_prepare_and_matching_non_fuel_limits() {
        let fp = crate::aot_host_spec::fingerprint_sources(BUILTIN_FIXTURE_SOURCES.iter().copied());
        assert!(crate::engine::lookup_pack(&fp, true, SCRIPT_LIMITS).is_some());
        // Fuel-only changes keep compiled dispatch eligible.
        assert!(
            crate::engine::lookup_pack(
                &fp,
                true,
                SCRIPT_LIMITS
                    .with_fuel_per_call(250_000)
                    .with_fuel_per_tick(800_000),
            )
            .is_some()
        );
        // Unprepared banks are rejected.
        assert!(crate::engine::lookup_pack(&fp, false, SCRIPT_LIMITS).is_none());
        // Every non-fuel limit difference disables compiled dispatch.
        for changed in [
            SCRIPT_LIMITS.with_memory(SCRIPT_LIMITS.memory / 2),
            SCRIPT_LIMITS.with_string_length(SCRIPT_LIMITS.string_length / 2),
            SCRIPT_LIMITS.with_call_depth(SCRIPT_LIMITS.call_depth / 2),
            SCRIPT_LIMITS.with_syntax_depth(SCRIPT_LIMITS.syntax_depth / 2),
            SCRIPT_LIMITS.with_pattern_depth(SCRIPT_LIMITS.pattern_depth / 2),
            SCRIPT_LIMITS.with_function_upvalues(60),
            SCRIPT_LIMITS.with_module_size(SCRIPT_LIMITS.module_size / 2),
            SCRIPT_LIMITS.with_scripts_size(SCRIPT_LIMITS.scripts_size / 2),
            SCRIPT_LIMITS.with_module_count(SCRIPT_LIMITS.module_count / 2),
        ] {
            assert!(
                crate::engine::lookup_pack(&fp, true, changed).is_none(),
                "expected lookup_pack to reject non-fuel limit change: {changed:?}"
            );
        }
    }

    #[test]
    fn precompiled_chunk_load_rejects_tighter_runtime_upvalue_limit_directly() {
        let tight = SCRIPT_LIMITS.with_function_upvalues(60);
        let mut lua = crate::engine::open_program(
            &crate::engine::aot_registry::upvalue_limit_fixture::PROGRAM,
            tight,
            support::DEFAULT_KEYS,
            crate::DEFAULT_ASSUMED_STACK_BYTES,
        )
        .expect("open precompiled program");
        let (name, source) = UPVALUE_LIMIT_FIXTURE_SOURCES[0];
        let err = lua
            .load(name, source)
            .expect_err("Lua::load must reject precompiled chunk exceeding runtime upvalue limit");
        assert!(
            matches!(err, crate::engine::Error::Syntax { ref message, .. } if message.contains("more than 60 upvalues")),
            "unexpected error: {err:?}"
        );
    }

    #[test]
    fn compiled_stack_overflow_fixture_survives_8_mib_thread_with_set_stack_bytes() {
        std::thread::Builder::new()
            .name("aot-8mib-overflow".to_owned())
            .stack_size(8 << 20)
            .spawn(|| {
                let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
                let seat = [BotSeat {
                    slot: SlotId::of::<0>(),
                    hero: HeroId::SHADOW_FIEND,
                }];
                let mut team =
                    LuaTeam::new(Team::Radiant, &seat, SCRIPT_LIMITS, support::DEFAULT_KEYS)
                        .expect("team");
                team.set_stack_bytes(8 << 20);
                team.set_aot_explain(true);
                team.set_modules(build_bank_from_sources(
                    STACK_OVERFLOW_FIXTURE_SOURCES,
                    SCRIPT_LIMITS,
                    true,
                    false,
                ))
                .expect("modules");
                assert!(team.is_aot_compiled());
                team.load_pack().expect("pack");
                for tick in 1..=2 {
                    let turn = team.think(&sessions[0]).expect("think on 8 MiB thread");
                    assert!(turn.failures.is_empty(), "tick {tick}: {:?}", turn.failures);
                    assert_eq!(turn.bots[0].orders.len(), 1);
                    assert!(
                        team.take_aot_explained().is_empty(),
                        "tick {tick}: expected zero deopts on 8 MiB thread"
                    );
                    step_local(&mut local, &mut sessions);
                }
            })
            .expect("spawn 8 MiB thread")
            .join()
            .expect("8 MiB thread must not abort");
    }

    #[test]
    fn compiled_stack_overflow_fixture_survives_default_2_mib_thread_without_set_stack_bytes() {
        std::thread::spawn(|| {
            let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
            let seat = [BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }];
            let mut team = LuaTeam::new(Team::Radiant, &seat, SCRIPT_LIMITS, support::DEFAULT_KEYS)
                .expect("team");
            // Intentionally do NOT call set_stack_bytes: default 2 MiB assumption must stay safe.
            team.set_aot_explain(true);
            team.set_modules(build_bank_from_sources(
                STACK_OVERFLOW_FIXTURE_SOURCES,
                SCRIPT_LIMITS,
                true,
                false,
            ))
            .expect("modules");
            assert!(team.is_aot_compiled());
            team.load_pack().expect("pack");
            for tick in 1..=2 {
                let turn = team
                    .think(&sessions[0])
                    .expect("think on default 2 MiB thread");
                assert!(turn.failures.is_empty(), "tick {tick}: {:?}", turn.failures);
                assert_eq!(turn.bots[0].orders.len(), 1);
                assert!(
                    team.take_aot_explained().is_empty(),
                    "tick {tick}: expected zero deopts on default 2 MiB thread"
                );
                step_local(&mut local, &mut sessions);
            }
        })
        .join()
        .expect("default 2 MiB std::thread must catch stack overflow cleanly without SIGABRT");
    }

    #[test]
    fn moved_compiled_team_catches_60_table_local_recursion_via_bot_set_stack_bytes() {
        let seat = [BotSeat {
            slot: SlotId::of::<1>(),
            hero: HeroId::SHADOW_FIEND,
        }];
        let mut team =
            LuaTeam::new(Team::Dire, &seat, SCRIPT_LIMITS, support::DEFAULT_KEYS).expect("dire");
        team.set_aot_explain(true);
        team.set_modules(build_bank_from_sources(
            STACK_OVERFLOW_FIXTURE_SOURCES,
            SCRIPT_LIMITS,
            true,
            false,
        ))
        .expect("modules");
        assert!(team.is_aot_compiled());
        team.load_pack().expect("pack");

        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        tx.send(team).expect("send dire team to worker");
        std::thread::Builder::new()
            .name("aot-dire-worker".to_owned())
            .stack_size(16 << 20)
            .spawn(move || {
                let mut team = rx.recv().expect("receive dire team");
                dotaoss_bot_sdk::Bot::set_stack_bytes(&mut team, 16 << 20);
                let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
                for tick in 1..=2 {
                    let turn = team.think(&sessions[1]).expect("dire worker think");
                    assert!(turn.failures.is_empty(), "tick {tick}: {:?}", turn.failures);
                    assert_eq!(turn.bots[0].orders.len(), 1);
                    assert!(
                        team.take_aot_explained().is_empty(),
                        "tick {tick}: moved dire team must stay compiled with zero deopts"
                    );
                    step_local(&mut local, &mut sessions);
                }
            })
            .expect("spawn 16 MiB dire worker thread")
            .join()
            .expect("moved compiled team on 16 MiB worker must not abort");
    }

    #[cfg(feature = "native")]
    #[test]
    fn native_team_worker_runs_compiled_60_table_local_recursion_on_16_mib_thread() {
        let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let mut config = crate::native::NativeConfig::new(
            Team::Radiant,
            vec![BotSeat {
                slot: SlotId::of::<0>(),
                hero: HeroId::SHADOW_FIEND,
            }],
            support::DEFAULT_KEYS,
        );
        config.hero_selection = crate::native::HeroSelection::Fixed;
        let bank =
            build_bank_from_sources(STACK_OVERFLOW_FIXTURE_SOURCES, SCRIPT_LIMITS, true, false);
        let mut native = crate::native::NativeTeam::new(config, bank).expect("native worker");
        assert!(
            native.is_aot_compiled(),
            "NativeTeam worker must dispatch to compiled AOT fixture"
        );
        for tick in 1..=2 {
            let turn = native
                .think(&sessions[0])
                .expect("native worker think with 60-table-local recursion");
            assert!(turn.failures.is_empty(), "tick {tick}: {:?}", turn.failures);
            assert_eq!(turn.bots[0].orders.len(), 1);
            step_local(&mut local, &mut sessions);
        }
    }
}
