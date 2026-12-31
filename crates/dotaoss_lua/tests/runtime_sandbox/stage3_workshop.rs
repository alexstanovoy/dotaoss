use crate::support;
use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam, ScriptKind};
use dotaoss_proto::{HeroId, SlotId, Team};
use luagee::{Error, Limit};

const KEYS: Keys = support::DEFAULT_KEYS;

#[test]
fn intermediate_initialization_fuel_preserves_think_call_and_tick_limits() {
    let limits = Limits::DEFAULT
        .with_fuel_per_call(250_000)
        .with_fuel_per_tick(800_000);
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant, Team::Radiant]);
    let seats = [0, 2, 3].map(|slot| BotSeat {
        slot: SlotId::new(slot).expect("slot"),
        hero: HeroId::SHADOW_FIEND,
    });
    for seats in [&seats[..1], &seats[..]] {
        let mut lua = LuaTeam::new_with_initialization_fuel(
            Team::Radiant,
            seats,
            limits,
            300_000,
            KEYS,
            true,
        )
        .expect("team");
        for seat in seats {
            lua.add_script(
                seat.slot,
                ScriptKind::Takeover,
                "spin",
                b"function Think() while true do end end",
            )
            .expect("script");
        }
        let turn = lua.think(&sessions[0]).expect("turn");
        let fuel = turn.statistics.expect("fuel measurement").fuel;
        let think_fuel = seats.len() as u64 * limits.fuel_per_call;
        // Each Think exhausts its call budget, with a small extra charge for host callbacks.
        assert!((think_fuel..think_fuel + 1_000).contains(&fuel), "{fuel}");
        assert!(fuel <= limits.fuel_per_tick);
        assert_eq!(turn.failures.len(), seats.len(), "{:?}", turn.failures);
        assert!(
            turn.failures
                .iter()
                .all(|failure| matches!(failure.error, Error::Limit(Limit::FuelPerCall))),
            "{:?}",
            turn.failures
        );
    }
}

#[test]
fn initialization_fuel_covers_one_time_load_without_raising_per_tick_budget() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let limits = Limits::DEFAULT
        .with_fuel_per_call(5_000)
        .with_fuel_per_tick(15_000);
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        limits,
        150_000,
        KEYS,
        true,
    )
    .expect("team");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "large_init",
        br#"
        local sum = 0
        for i = 1, 25000 do sum = sum + i end
        local frame = 0
        function Think()
            frame = frame + 1
            if frame == 1 then
                GetBot():Action_MoveToLocation(Vector(sum % 100, 0, 0))
            else
                while true do end
            end
        end
    "#,
    )
    .expect("script");
    let first = lua.think(&sessions[0]).expect("first turn");
    support::assert_ran_clean(&first);
    assert_eq!(first.bots[0].orders.len(), 1);
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[], &[]]).expect("step"))
    {
        support::fold(session, stream);
    }
    let second = lua.think(&sessions[0]).expect("second turn");
    assert_eq!(second.failures.len(), 1);
    assert!(
        second.failures[0]
            .error
            .to_string()
            .contains("ran out of fuel"),
        "{:?}",
        second.failures
    );
}

#[test]
fn failed_initializer_does_not_receive_initialization_fuel_again_on_retry() {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let limits = Limits::DEFAULT
        .with_fuel_per_call(4_000)
        .with_fuel_per_tick(12_000);
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        limits,
        80_000,
        KEYS,
        false,
    )
    .expect("team");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "retry_init",
        br#"
        _G.attempts = (_G.attempts or 0) + 1
        local s = 0
        for i = 1, 15000 do s = s + i end
        if _G.attempts == 1 then error('first init failed') end
        function Think() GetBot():Action_MoveToLocation(Vector(s % 50, 0, 0)) end
    "#,
    )
    .expect("script");
    let first = lua.think(&sessions[0]).expect("first turn");
    assert_eq!(first.failures.len(), 1);
    assert!(
        first.failures[0]
            .error
            .to_string()
            .contains("first init failed")
    );
    for (session, stream) in sessions
        .iter_mut()
        .zip(local.step(&[&[], &[]]).expect("step"))
    {
        support::fold(session, stream);
    }
    let second = lua.think(&sessions[0]).expect("retry turn");
    assert_eq!(second.failures.len(), 1);
    assert!(
        second.failures[0]
            .error
            .to_string()
            .contains("ran out of fuel"),
        "retry must run under ordinary per-call fuel: {:?}",
        second.failures
    );
}

#[cfg(all(feature = "native", target_os = "linux"))]
#[test]
fn finite_mode_desires_pass_one_and_nan_leaves_other_workshop_modes_eligible() {
    use dotaoss_lua::native::{HeroSelection, NativeConfig, NativeTeam, load_modules};
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "dotaoss_stage3_desire_past_one_{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mode_farm_generic.lua"),
        br#"
        local calls = 0
        function GetDesire()
            calls = calls + 1
            if calls == 1 then return 1.1 else return 0/0 end
        end
        function Think()
            assert(GetBot():GetActiveMode() == BOT_MODE_FARM)
            assert(GetBot():GetActiveModeDesire() == 1.1)
            GetBot():Action_MoveToLocation(Vector(10, 20, 0))
        end
    "#,
    )
    .unwrap();
    std::fs::write(
        dir.join("mode_rune_generic.lua"),
        b"function GetDesire() return -1 end function Think() end",
    )
    .unwrap();
    std::fs::write(
        dir.join("mode_laning_generic.lua"),
        br#"function GetDesire() return 0.9 end
            function Think()
                assert(GetBot():GetActiveMode() == BOT_MODE_LANING)
                GetBot():Action_MoveToLocation(Vector(30, 40, 0))
            end"#,
    )
    .unwrap();
    let seats = vec![BotSeat {
        slot: SlotId::of::<0>(),
        hero: HeroId::SHADOW_FIEND,
    }];
    let mut cfg = NativeConfig::new(Team::Radiant, seats, KEYS);
    cfg.hero_selection = HeroSelection::Fixed;
    cfg.deterministic = true;
    let bank = load_modules(&dir, None, cfg.limits).unwrap();
    let mut lua = NativeTeam::new(cfg, bank).unwrap();
    std::fs::remove_dir_all(&dir).expect("remove temp workshop dir");
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let first = lua.think(&sessions[0]).expect("farm turn");
    support::assert_ran_clean(&first);
    assert!(!first.bots[0].orders.is_empty());
    for _ in 0..9 {
        for (session, stream) in sessions
            .iter_mut()
            .zip(local.step(&[&[], &[]]).expect("step"))
        {
            support::fold(session, stream);
        }
    }
    let nan_turn = lua.think(&sessions[0]).expect("nan turn");
    support::assert_ran_clean(&nan_turn);
    assert!(!nan_turn.bots[0].orders.is_empty());
}

#[cfg(all(feature = "native", target_os = "linux"))]
#[test]
fn boolean_mode_desires_read_as_zero_in_workshop_packs_as_the_reference_reads_a_number() {
    use dotaoss_lua::native::{HeroSelection, NativeConfig, NativeTeam, load_modules};
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("dotaoss_boolean_desire_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A pack's ward mode answers `false` when it does not want to ward.
    std::fs::write(
        dir.join("mode_ward_generic.lua"),
        b"function GetDesire() return false end function Think() error('ward must not run') end",
    )
    .unwrap();
    std::fs::write(
        dir.join("mode_rune_generic.lua"),
        br#"
        function GetDesire() return true end
        function Think() error('rune must not run') end
    "#,
    )
    .unwrap();
    std::fs::write(
        dir.join("mode_farm_generic.lua"),
        br#"
        function GetDesire() return 0.25 end
        function Think()
            assert(GetBot():GetActiveMode() == BOT_MODE_FARM)
            GetBot():Action_MoveToLocation(Vector(10, 20))
        end
    "#,
    )
    .unwrap();
    let seats = vec![BotSeat {
        slot: SlotId::of::<0>(),
        hero: HeroId::SHADOW_FIEND,
    }];
    let mut cfg = NativeConfig::new(Team::Radiant, seats, KEYS);
    cfg.hero_selection = HeroSelection::Fixed;
    cfg.deterministic = true;
    let bank = load_modules(&dir, None, cfg.limits).unwrap();
    let mut lua = NativeTeam::new(cfg, bank).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let turn = lua.think(&sessions[0]).expect("turn");
    support::assert_ran_clean(&turn);
    assert!(
        !turn.bots[0].orders.is_empty(),
        "farm, the one wanted, runs"
    );
}

#[cfg(all(feature = "native", target_os = "linux"))]
#[test]
fn prepared_seat_modules_share_tables_and_the_first_bot_capture() {
    use dotaoss_lua::native::{HeroSelection, NativeConfig, NativeTeam, load_modules};
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "dotaoss_stage3_mod_share_{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("shared_util.lua"),
        b"local M = { loads = (_G.shared_loads or 0) + 1 } _G.shared_loads = M.loads return M",
    )
    .unwrap();
    std::fs::write(
        dir.join("seat_bound.lua"),
        b"local bot = GetBot() return { who = bot }",
    )
    .unwrap();
    std::fs::write(
        dir.join("bot_generic.lua"),
        br#"
        local util = require('shared_util')
        local bound = require('seat_bound')
        function Think()
            assert(util.loads == 1)
            assert(bound.who == GetTeamMember(1))
            assert(require('seat_bound') == bound)
            assert(dofile('seat_bound').who == GetBot())
            GetBot():Action_MoveToLocation(Vector(util.loads, 0, 0))
        end
    "#,
    )
    .unwrap();
    let seats: Vec<_> = [0, 2]
        .map(|s| BotSeat {
            slot: SlotId::new(s).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
        })
        .to_vec();
    let mut cfg = NativeConfig::new(Team::Radiant, seats, KEYS);
    cfg.hero_selection = HeroSelection::Fixed;
    cfg.deterministic = true;
    let bank = load_modules(&dir, None, cfg.limits).unwrap();
    let mut team = NativeTeam::new(cfg, bank).unwrap();
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire, Team::Radiant]);
    let turn = team.think(&sessions[0]).unwrap();
    std::fs::remove_dir_all(&dir).expect("remove temp workshop dir");
    support::assert_ran_clean(&turn);
    assert_eq!(turn.bots.len(), 2);
    assert!(turn.bots.iter().all(|b| b.orders.len() == 1));
}

#[test]
fn separate_initialization_fuel_survives_ticks_after_memory_cap() {
    let limits = Limits::DEFAULT
        .with_memory(32 << 20)
        .with_fuel_per_call(250_000)
        .with_fuel_per_tick(500_000);
    let mut lua = LuaTeam::new_with_initialization_fuel(
        Team::Radiant,
        &[BotSeat {
            slot: SlotId::of::<0>(),
            hero: HeroId::SHADOW_FIEND,
        }],
        limits,
        1_000_000,
        KEYS,
        false,
    )
    .expect("team");
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "grow_past_cap",
        br#"
        kept = {}
        local chunk = string.rep("x", 8192)
        function Think()
            for i = 1, 200 do
                kept[#kept + 1] = chunk .. tostring(#kept)
            end
        end
    "#,
    )
    .expect("script");
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut limit_ticks = 0u32;
    for _ in 0..40 {
        let turn = lua
            .think(&sessions[0])
            .expect("team stays alive past memory cap");
        if turn
            .failures
            .iter()
            .any(|f| matches!(f.error, Error::Limit(Limit::Memory | Limit::FuelPerCall)))
        {
            limit_ticks += 1;
            if limit_ticks >= 3 {
                break;
            }
        }
        let streams = local.step(&[&[], &[]]).expect("step");
        for (session, stream) in sessions.iter_mut().zip(streams) {
            support::fold(session, stream);
        }
    }
    assert!(
        limit_ticks >= 3,
        "script should fail across multiple ticks without breaking fuel_drain"
    );
}
