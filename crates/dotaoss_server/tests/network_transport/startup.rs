//! What the server binary does before it announces its port.

use std::process::{Command, Stdio};

#[test]
fn a_replay_that_cannot_be_written_fails_before_the_port_is_announced() {
    // A path through a file cannot be created on any platform.
    let replay = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml/match.drp");
    let started = start(&["--replay", replay], &[]);
    assert!(!started.success);
    assert!(!started.ready, "{:?}", started.stdout);
    assert!(
        started
            .stdout
            .iter()
            .all(|line| !line.contains("listening on")),
        "{:?}",
        started.stdout
    );
    assert!(
        started.stderr.contains(replay),
        "stderr: {}",
        started.stderr
    );
}

/// What the binary printed before it said `READY` (then it is stopped) or
/// exited, and whether it got that far.
struct Start {
    ready: bool,
    success: bool,
    stdout: Vec<String>,
    stderr: String,
}

fn start(args: &[&str], env: &[(&str, &str)]) -> Start {
    use std::io::{BufRead, BufReader, Read};
    let mut child = Command::new(env!("CARGO_BIN_EXE_dotaoss_server"))
        .args(["--port", "0"])
        .args(args)
        .env_remove("DOTAOSS_SEATS")
        .env_remove("DOTAOSS_REFEREE_KEY")
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the server starts");
    let (mut ready, mut stdout) = (false, Vec::new());
    for line in BufReader::new(child.stdout.take().expect("piped")).lines() {
        let line = line.expect("stdout is text");
        if line == "READY" {
            ready = true;
            child.kill().expect("the server is stopped");
            break;
        }
        stdout.push(line);
    }
    let success = child.wait().expect("the server is waited on").success();
    let mut stderr = String::new();
    let mut pipe = child.stderr.take().expect("piped");
    pipe.read_to_string(&mut stderr).expect("stderr is text");
    Start {
        ready,
        success,
        stdout,
        stderr,
    }
}

/// A file the server is asked to leave fails the start with the file's path and the OS's reason
/// on stderr, for a launcher's log: nothing is printed on stdout and no port is announced.
#[test]
fn a_file_the_server_cannot_create_fails_the_start_naming_the_path_and_the_reason() {
    let missing =
        std::env::temp_dir().join(format!("dotaoss-startup-missing-{}", std::process::id()));
    let file = missing.join("match.file");
    let reason = std::fs::File::create(&file)
        .expect_err("the directory is not there")
        .to_string();
    for (what, flag) in [("replay", "--replay"), ("meta", "--meta")] {
        let started = start(&[flag, file.to_str().expect("a text path")], &[]);
        assert!(!started.ready, "{what}: {:?}", started.stdout);
        assert!(started.stdout.is_empty(), "{what}: {:?}", started.stdout);
        assert_eq!(
            started.stderr,
            format!("dotaoss_server: {what} {}: {reason}\n", file.display())
        );
    }
}

#[test]
fn without_a_bind_address_the_server_listens_on_loopback_only() {
    let start = start(&[], &[]);
    assert!(start.ready, "{}", start.stderr);
    assert!(
        start.stdout[0].starts_with("dotaoss_server listening on 127.0.0.1:"),
        "{:?}",
        start.stdout
    );
}

#[test]
fn plain_text_where_other_machines_reach_is_refused_unless_asked_for() {
    let refused = start(&["--bind", "0.0.0.0"], &[]);
    assert!(!refused.ready, "{:?}", refused.stdout);
    assert!(refused.stdout.is_empty(), "{:?}", refused.stdout);
    assert!(
        refused.stderr.contains("--insecure-plaintext"),
        "{}",
        refused.stderr
    );

    let allowed = start(&["--bind", "0.0.0.0", "--insecure-plaintext"], &[]);
    assert!(allowed.ready, "{}", allowed.stderr);
    assert!(
        allowed.stdout[0].starts_with("dotaoss_server listening on 0.0.0.0:"),
        "{:?}",
        allowed.stdout
    );
    assert!(allowed.stderr.contains("in clear"), "{}", allowed.stderr);
}

#[test]
fn keys_are_taken_from_the_environment_never_from_arguments() {
    let key = "11".repeat(32);
    let seat = format!("{key}:0:one,{key}:1:two");
    let refused = start(&["--seat", &seat], &[]);
    assert!(!refused.ready, "{:?}", refused.stdout);
    assert!(refused.stdout.is_empty(), "{:?}", refused.stdout);

    let reserved = start(
        &[],
        &[("DOTAOSS_SEATS", &seat), ("DOTAOSS_REFEREE_KEY", &key)],
    );
    assert!(reserved.ready, "{}", reserved.stderr);
    assert!(!reserved.stderr.contains(&key), "{}", reserved.stderr);
}

/// A lobby started below its seats has a side nobody sits on: the server takes the seats as they
/// are.
#[test]
fn reserved_seats_may_leave_a_side_empty() {
    let (one, two) = ("11".repeat(32), "22".repeat(32));
    let seats = format!("{one}:0:first,{two}:0:second");
    let started = start(&[], &[("DOTAOSS_SEATS", &seats)]);
    assert!(started.ready, "{}", started.stderr);
}

#[cfg(feature = "websocket")]
#[test]
fn with_a_certificate_only_tls_leaves_the_machine() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tls");
    let (cert, key) = (format!("{dir}/cert.pem"), format!("{dir}/key.pem"));
    let start = start(
        &[
            "--bind",
            "0.0.0.0",
            "--ws-port",
            "0",
            "--tls-cert",
            &cert,
            "--tls-key",
            &key,
        ],
        &[],
    );
    assert!(start.ready, "{}", start.stderr);
    assert!(
        start.stdout[0].starts_with("dotaoss_server listening on 127.0.0.1:"),
        "{:?}",
        start.stdout
    );
    assert!(
        start.stdout[1].starts_with("dotaoss_server listening on wss://0.0.0.0:"),
        "{:?}",
        start.stdout
    );
}

#[test]
fn the_binary_refuses_a_hello_timeout_override() {
    let refused = start(&["--hello-timeout-secs", "0"], &[]);
    assert!(!refused.success);
    assert!(refused.stdout.is_empty());
    assert!(
        refused
            .stderr
            .contains("unexpected argument '--hello-timeout-secs'"),
        "{}",
        refused.stderr
    );
}
