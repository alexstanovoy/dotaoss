//! The client built before names moved out is refused by the normal content-hash handshake.
use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn cargo_target_dir() -> PathBuf {
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(target);
    }
    let executable = std::env::current_exe().expect("test executable");
    // `<target>/<profile>/deps/<bin>` or Cargo 1.100's
    // `<target>/<profile>/build/<pkg>/<hash>/out/<bin>`.
    if executable.parent().and_then(Path::file_name) == Some(OsStr::new("out"))
        && executable.ancestors().nth(4).and_then(Path::file_name) == Some(OsStr::new("build"))
    {
        executable.ancestors().nth(6)
    } else {
        executable.ancestors().nth(3)
    }
    .expect("Cargo target directory")
    .to_path_buf()
}

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        if let Err(err) = self.0.kill()
            && err.kind() != std::io::ErrorKind::InvalidInput
        {
            eprintln!("failed to kill child server: {err}");
        }
        if let Err(err) = self.0.wait() {
            eprintln!("failed to wait on child server: {err}");
        }
    }
}

#[test]
fn the_previous_build_is_refused_with_the_exact_wire_mismatch_text() {
    let target = cargo_target_dir();
    let peer = target.join("replaced_client/peer");
    assert!(
        peer.is_file(),
        "build the previous client with tools/replaced_client.sh"
    );
    let fingerprint = Command::new(&peer)
        .arg("--wire-fingerprint")
        .output()
        .expect("previous fingerprint");
    assert!(fingerprint.status.success());
    let previous = String::from_utf8(fingerprint.stdout).expect("hex fingerprint");
    let previous = u64::from_str_radix(previous.trim(), 16).expect("hex fingerprint");
    assert_ne!(previous, dotaoss_core::WIRE_FINGERPRINT);
    assert!(
        !dotaoss_core::ADMITTED_WIRES
            .iter()
            .any(|wire| wire.wire == previous)
    );
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_dotaoss_server"))
            .args(["--port", "0", "--players", "1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("server starts"),
    );
    let pipe = server.0.stdout.take().expect("piped stdout");
    let (send, receive) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut address = None;
        for line in BufReader::new(pipe).lines().take(16) {
            let line = line.expect("server output");
            if let Some(value) = line.strip_prefix("dotaoss_server listening on ") {
                address = value.split_whitespace().next().map(str::to_owned);
            }
            if line == "READY" {
                send.send(address.expect("address before readiness"))
                    .expect("test awaits server readiness");
                break;
            }
        }
    });
    let address = receive
        .recv_timeout(Duration::from_secs(60))
        .expect("server listening");
    reader.join().expect("reader ends");
    let refused = Command::new(peer)
        .arg(address)
        .output()
        .expect("previous client runs");
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(refused.stderr).expect("error text"),
        format!(
            "the server speaks wire {:016x} and this client {previous:016x}; build both from matching commits\n",
            dotaoss_core::WIRE_FINGERPRINT
        )
    );
    assert!(
        refused.stdout.is_empty(),
        "a refused client never enters the match"
    );
}
