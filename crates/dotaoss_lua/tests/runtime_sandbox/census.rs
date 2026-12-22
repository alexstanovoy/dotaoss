#[test]
fn installed_api_catalogue_is_available_without_pack_or_connection() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_dotaoss_botscript"))
        .arg("--api-catalogue")
        .output()
        .expect("catalogue process");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let catalogue = String::from_utf8(output.stdout).expect("UTF-8 catalogue");
    for entry in [
        "global\tGetBot\n",
        "unit\tGetHealth\n",
        "ability\tGetSpecialValueInt\n",
        "math\trandom\n",
    ] {
        assert!(
            catalogue.lines().any(|line| line == entry.trim_end()),
            "missing {entry:?}"
        );
    }
    assert!(!catalogue.contains("\tMissingProbe\n"));
}

#[test]
fn botscript_reports_escaped_script_errors_to_stderr() {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::thread;
    use std::time::Duration;

    use dotaoss_proto::{MapId, RulePreset, TickMode};
    use dotaoss_server::{
        chat::ChatOpts,
        game_loop::{DEFAULT_SPECTATORS_PER_SEAT, ServerOpts, run_with},
        net::DEFAULT_MESSAGES_PER_SEC,
        outside::{Outside, StopRequest, TimeLimit},
        spectators::Spectators,
    };

    struct TempDir(PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    static NEXT_DIR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = TempDir(std::env::temp_dir().join(format!(
        "dotaoss-botscript-stderr-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::Relaxed),
    )));
    std::fs::create_dir_all(&dir.0).expect("create script dir");
    std::fs::write(
        dir.0.join("bot_nevermore.lua"),
        "function Think()\n    error(\"boom-marker\\nforged-line\")\nend\n",
    )
    .expect("write failing script");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let address = listener.local_addr().expect("local addr").to_string();
    let opts = ServerOpts {
        mode: TickMode::Lockstep,
        tick_rate: 30,
        players: 2,
        map: MapId(0),
        rules: RulePreset::SoloMid,
        replay: None,
        replay_max_bytes: None,
        meta: None,
        seed: Some(7),
        match_id: None,
        reserved: Vec::new(),
        referee_key: None,
        start_after: None,
        max_connections: None,
        cheats: false,
        lobby_cheats: false,
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        objectives: None,
        runes: None,
        dummy_seat: true,
        seated_start: false,
        ack_timeout_ticks: 30,
        idle_timeout: None,
        order_delays: Vec::new(),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        max_spectators_per_seat: DEFAULT_SPECTATORS_PER_SEAT,
        spectators: Spectators::Off,
        heroes: None,
        abandon_unjoined: false,
        empty_after: Some(Duration::ZERO),
        pick_time: dotaoss_dev_features::hang_guard(),
        pick_penalty_time: Duration::from_secs(5),
        tactical_time: Duration::ZERO,
        same_heroes: true,
        ability_draft: false,
        chat: ChatOpts::DEFAULT,
    };
    let stop = Arc::new(AtomicBool::new(false));
    let outside = Outside::new(
        TimeLimit::new(dotaoss_dev_features::hang_guard(), Duration::ZERO),
        StopRequest::on(stop.clone()),
    );
    let server = thread::spawn(move || run_with(listener, opts, outside));

    let mut child = Command::new(env!("CARGO_BIN_EXE_dotaoss_botscript"))
        .env_remove("DOTAOSS_SEATS")
        .env_remove("RUST_LOG")
        .args([
            "--scripts",
            dir.0.to_str().expect("utf8 script dir"),
            "--address",
            &address,
            "--team",
            "radiant",
            "--selection",
            "fixed",
            "--hero",
            "npc_dota_hero_nevermore",
            "--hash-keys",
            "1,2",
            "--rng-seed",
            "3",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dotaoss_botscript");

    let stdout = child.stdout.take().expect("piped stdout");
    let stdout_thread = thread::spawn(move || std::io::read_to_string(stdout).unwrap_or_default());
    let stderr = child.stderr.take().expect("piped stderr");
    let mut lines = Vec::new();
    for line in BufReader::new(stderr).lines() {
        let line = line.expect("read stderr line");
        let saw_error = line.contains("lua bot turn failure") && line.contains("boom-marker");
        lines.push(line);
        if saw_error {
            stop.store(true, Ordering::Relaxed);
        }
    }
    let status = child.wait().expect("wait dotaoss_botscript");
    let out = stdout_thread.join().expect("stdout thread");
    stop.store(true, Ordering::Relaxed);
    server.join().expect("server thread").expect("server exit");

    assert!(
        status.success(),
        "dotaoss_botscript failed: stdout={out:?} stderr={lines:?}"
    );
    let failure_line = lines
        .iter()
        .find(|line| line.contains("lua bot turn failure"))
        .unwrap_or_else(|| {
            panic!("expected lua bot turn failure on stderr, got: stdout={out:?} stderr={lines:?}")
        });
    assert!(
        failure_line.contains("boom-marker\\nforged-line"),
        "expected escaped newline in stderr warning, got: {failure_line}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.trim_start().starts_with("forged-line")),
        "untrusted newline forged a separate stderr line: {lines:?}"
    );
}
