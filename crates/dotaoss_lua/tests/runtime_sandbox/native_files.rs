use crate::support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use dotaoss_lua::{Limits, ScriptKind};
use dotaoss_proto::{HeroId, SlotId, Team};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(1);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "dotaoss_lua_files_{}_{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).expect("private fixture directory");
        Self(root)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("remove owned fixture");
    }
}

#[cfg(target_os = "linux")]
fn make_fifo(path: &Path) {
    rustix::fs::mknodat(
        rustix::fs::CWD,
        path,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        0,
    )
    .expect("fifo");
}

/// `rustix` offers no FIFO creation on Apple platforms.
#[cfg(not(target_os = "linux"))]
fn make_fifo(path: &Path) {
    let status = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .expect("mkfifo");
    assert!(status.success(), "fifo");
}

#[test]
fn preloaded_modules_use_distinct_roots_and_need_no_files_during_think() {
    let pack = Directory::new();
    let runtime = Directory::new();
    std::fs::create_dir(pack.path().join("game")).expect("pack subdirectory");
    std::fs::write(pack.path().join("game/shared.lua"), b"return 17").expect("pack module");
    std::fs::write(runtime.path().join("shared.lua"), b"return 29").expect("runtime module");
    let modules =
        dotaoss_lua::native::load_modules(pack.path(), Some(runtime.path()), Limits::DEFAULT)
            .expect("preload");
    std::fs::remove_file(pack.path().join("game/shared.lua")).expect("remove source");
    std::fs::remove_file(runtime.path().join("shared.lua")).expect("remove source");
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).expect("modules");
    lua.add_script(SlotId::of::<0>(), ScriptKind::Takeover, "preloaded", b"function Think() assert(require('bots/game/shared') == 17) assert(require('game/shared') == 29) assert(dofile('game/shared') == 29) end").expect("script");
    let turn = lua.think(&sessions[0]).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn source_reader_refuses_unsafe_sources_with_relative_diagnostics() {
    for kind in [0, 1, 2] {
        let pack = Directory::new();
        let outside = Directory::new();
        let file = pack.path().join("module.lua");
        match kind {
            0 => {
                std::fs::write(outside.path().join("secret.lua"), b"return 'outside'")
                    .expect("outside");
                std::os::unix::fs::symlink(outside.path().join("secret.lua"), &file)
                    .expect("symlink");
            }
            1 => make_fifo(&file),
            _ => std::fs::write(&file, [b' '; 17]).expect("oversize"),
        }
        let error = dotaoss_lua::native::load_modules(
            pack.path(),
            None,
            Limits::DEFAULT.with_module_size(16),
        )
        .expect_err("refused file");
        let message = error.to_string();
        assert!(!message.contains(pack.path().to_str().expect("fixture name")));
        assert!(!message.contains(outside.path().to_str().expect("fixture name")));
        let reason = match kind {
            0 => "symbolic links are not allowed",
            1 => "FIFO sources are not allowed",
            _ => "module source limit exceeded",
        };
        assert_eq!(
            message,
            format!("module source \"bots/module.lua\": {reason}")
        );
    }
}

#[test]
fn source_reader_refuses_a_symlinked_directory_and_excessive_depth() {
    let pack = Directory::new();
    let outside = Directory::new();
    std::fs::write(outside.path().join("module.lua"), b"return 17").expect("outside");
    std::os::unix::fs::symlink(outside.path(), pack.path().join("linked"))
        .expect("directory symlink");
    let error = dotaoss_lua::native::load_modules(pack.path(), None, Limits::DEFAULT)
        .expect_err("directory symlink");
    assert_eq!(
        error.to_string(),
        r#"module source "bots/linked": symbolic links are not allowed"#
    );
    std::fs::remove_file(pack.path().join("linked")).expect("remove symlink");
    let mut directory = pack.path().to_path_buf();
    for _ in 0..17 {
        directory.push("nested");
        std::fs::create_dir(&directory).expect("nested directory");
    }
    std::fs::write(directory.join("module.lua"), b"return 17").expect("module");
    assert!(
        dotaoss_lua::native::load_modules(pack.path(), None, Limits::DEFAULT)
            .expect_err("depth limit")
            .to_string()
            .contains("limit")
    );
}

#[test]
fn source_reader_rejects_a_regular_source_hard_linked_outside_the_pack() {
    let pack = Directory::new();
    let outside = Directory::new();
    let original = outside.path().join("private.lua");
    std::fs::write(&original, b"return 'outside the pack'").expect("outside fixture");
    std::fs::hard_link(&original, pack.path().join("linked.lua")).expect("hard link");
    let error = dotaoss_lua::native::load_modules(pack.path(), None, Limits::DEFAULT)
        .expect_err("a pack must not load an inode shared outside its root");
    assert!(error.to_string().contains("hard link"), "{error}");
    assert_eq!(
        std::fs::read(original).expect("outside source untouched"),
        b"return 'outside the pack'"
    );
}

#[test]
fn source_diagnostics_escape_relative_names_and_do_not_disclose_the_root() {
    let pack = Directory::new();
    let relative = "bad\x1b[31m\n.lua";
    std::fs::write(pack.path().join(relative), b"return 1").expect("source");
    let error = dotaoss_lua::native::load_modules(pack.path(), None, Limits::DEFAULT)
        .expect_err("invalid name");
    let rendered = error.to_string();
    assert_eq!(
        rendered,
        r#"module source "bots/bad\u{1b}[31m\n.lua": invalid module name"#
    );
    assert!(!rendered.chars().any(char::is_control));
    assert!(!rendered.contains(pack.path().to_str().expect("root")));
}

#[test]
fn missing_runtime_root_is_identified_without_its_absolute_path() {
    let pack = Directory::new();
    let missing = pack.path().join("missing");
    let error = dotaoss_lua::native::load_modules(pack.path(), Some(&missing), Limits::DEFAULT)
        .expect_err("missing runtime root");
    assert_eq!(
        error.to_string(),
        r#"module source "game/": module root cannot be resolved"#
    );
}

#[test]
fn invalid_auxiliary_lua_filename_is_skipped_without_opening_its_source() {
    let pack = Directory::new();
    std::fs::write(pack.path().join("scratch .lua"), vec![0; 4097]).unwrap();
    std::fs::write(
        pack.path().join("bot_generic.lua"),
        b"function Think() assert(not pcall(require,'scratch ')) end",
    )
    .unwrap();
    let limits = Limits::DEFAULT.with_module_size(4096);
    let modules = dotaoss_lua::native::load_modules(pack.path(), None, limits).unwrap();
    let (_, sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        limits,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).unwrap();
    lua.load_pack().unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
}

#[test]
fn file_pack_runs_metered_chunk_factories_and_delegates_missing_full_map_laning() {
    let pack = Directory::new();
    std::fs::write(
        pack.path().join("batched.lua"),
        [vec![b' '; 16_384], b"return {...}".to_vec()].concat(),
    )
    .unwrap();
    std::fs::write(
        pack.path().join("mode_laning_generic.lua"),
        br#"
        local loaded = require('batched')
        assert(loaded == require('bots.batched'))
        assert(dofile('batched') ~= dofile('batched'))
        function GetDesire() return 0.5 end
    "#,
    )
    .unwrap();
    let (_, opening) = support::opening_heroes(
        &[
            (Team::Radiant, HeroId::SHADOW_FIEND),
            (Team::Dire, HeroId::AXE),
        ],
        vec![],
        dotaoss_proto::MapId(0),
    );
    let sessions = support::sessions(opening, &[HeroId::SHADOW_FIEND, HeroId::AXE]);
    let limits = Limits::DEFAULT.with_fuel_per_call(2000);
    let modules = dotaoss_lua::native::load_modules(pack.path(), None, limits).unwrap();
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        limits,
        support::DEFAULT_KEYS,
    );
    lua.set_modules(modules).unwrap();
    lua.load_pack().unwrap();
    let turn = lua.think(&sessions[0]).unwrap();
    support::assert_ran_clean(&turn);
    assert!(turn.bots[0].orders.iter().any(|issued| matches!(
        issued.unit_order().cloned(),
        Some(dotaoss_proto::Order::Move { .. })
    )));
}
