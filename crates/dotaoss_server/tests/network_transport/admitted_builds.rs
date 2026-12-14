//! This build and the builds of the wires it admits (`dotaoss_core::ADMITTED_WIRES`) play each
//! other, both ways, as real separate programs: this build's client takes a seat at the earlier
//! build's server and buys an item there, and the earlier build's client (`examples/admitted_peer.rs`
//! as that build compiled it) does the same at this build's server. Both matches play on the
//! earlier build's items.
//!
//! The earlier builds come from `tools/admitted.sh build`, under `ADMITTED_BUILDS` (the Cargo
//! target directory's `admitted` when unset, as the script has it); a build missing fails the
//! test, naming the command.

#[path = "../admitted/peer.rs"]
mod peer;

use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;

use dotaoss_core::{ADMITTED_WIRES, AdmittedWire};
use dotaoss_proto::{ItemId, MapId, TickMode, fingerprint_to_hex};
use dotaoss_server::game_loop::{ServerOpts, run};

/// What each client buys: an item of the first catalogue ever admitted, sold at the fountain.
const BOUGHT: ItemId = ItemId::CIRCLET;

/// Where the builds of the admitted wires are: `ADMITTED_BUILDS`, else `admitted` in the Cargo
/// target directory this test was built into, as `tools/admitted.sh` has it.
fn builds() -> PathBuf {
    if let Some(builds) = std::env::var_os("ADMITTED_BUILDS") {
        return PathBuf::from(builds);
    }
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(target).join("admitted");
    }
    let test = std::env::current_exe().expect("the test's own path");
    // `<target>/<profile>/deps/<this test>` or Cargo 1.100's
    // `<target>/<profile>/build/<pkg>/<hash>/out/<this test>`.
    let target = if test.parent().and_then(Path::file_name) == Some(OsStr::new("out"))
        && test.ancestors().nth(4).and_then(Path::file_name) == Some(OsStr::new("build"))
    {
        test.ancestors().nth(6)
    } else {
        test.ancestors().nth(3)
    }
    .expect("a test binary in a Cargo target directory");
    target.join("admitted")
}

/// A program of the build of `admitted`, which must be there.
fn program(admitted: AdmittedWire, name: &str) -> PathBuf {
    let path = builds()
        .join(fingerprint_to_hex(admitted.wire))
        .join("bin")
        .join(name);
    assert!(
        path.is_file(),
        "{} is missing: build the admitted wires with `tools/admitted.sh build`",
        path.display()
    );
    path
}

/// The server of the build of `admitted`, started on a free port of loopback for one seat on the
/// demo map with cheats, and its address.
struct EarlierServer {
    child: Child,
    address: String,
}

impl EarlierServer {
    fn start(admitted: AdmittedWire) -> EarlierServer {
        let server = program(admitted, "dotaoss_server");
        let wire = Command::new(&server)
            .arg("--wire-fingerprint")
            .output()
            .expect("the earlier server says its wire");
        assert_eq!(
            String::from_utf8_lossy(&wire.stdout).trim(),
            fingerprint_to_hex(admitted.wire),
            "{} is of another wire",
            server.display()
        );
        let mut child = Command::new(&server)
            .args(["--port", "0", "--players", "1", "--map", "1", "--cheats"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the earlier server starts");
        let stdout = BufReader::new(child.stdout.take().expect("piped"));
        let mut address = None;
        for line in stdout.lines() {
            let line = line.expect("stdout is text");
            if let Some(at) = line.strip_prefix("dotaoss_server listening on ") {
                address = at.split_whitespace().next().map(str::to_owned);
            }
            if line == "READY" {
                break;
            }
        }
        let address = address.expect("the earlier server announced its port");
        EarlierServer { child, address }
    }
}

impl Drop for EarlierServer {
    fn drop(&mut self) {
        if let Err(err) = self.child.kill()
            && err.kind() != std::io::ErrorKind::InvalidInput
        {
            eprintln!("failed to kill child server: {err}");
        }
        if let Err(err) = self.child.wait() {
            eprintln!("failed to wait on child server: {err}");
        }
    }
}

/// This build's server, in this process, for one seat on the demo map with cheats.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("bound").to_string();
    let opts = ServerOpts {
        mode: TickMode::Realtime,
        players: 1,
        seed: Some(11),
        map: MapId(1),
        rules: dotaoss_proto::RulePreset::Default,
        cheats: true,
        ..crate::common::server_opts()
    };
    thread::spawn(move || {
        if let Err(err) = run(listener, opts) {
            eprintln!("admitted_builds test server stopped: {err}");
        }
    });
    address
}

/// What a client buying [`BOUGHT`] in a match on the items of `admitted` says.
fn bought_on(admitted: AdmittedWire, said: &str) {
    let expected = format!("catalogue {} tick ", admitted.catalogue.items);
    assert!(
        said.starts_with(&expected) && said.ends_with(&format!(" bought {}", BOUGHT.0)),
        "{said:?}"
    );
}

/// This build's client at the server of every admitted wire: it is refused its own wire, dials
/// again speaking the server's, takes the seat and buys in a match on the earlier build's items.
#[test]
fn this_builds_client_plays_on_the_server_of_every_admitted_wire() {
    for &admitted in ADMITTED_WIRES {
        let server = EarlierServer::start(admitted);
        let said = peer::play(&server.address, BOUGHT).unwrap_or_else(|error| {
            panic!(
                "at the server of wire {}: {error}",
                fingerprint_to_hex(admitted.wire)
            )
        });
        bought_on(admitted, &said);
    }
}

/// The client of every admitted wire, its own program, at this build's server: seated, and buying
/// in a match on its items.
#[test]
fn the_client_of_every_admitted_wire_plays_on_this_builds_server() {
    for &admitted in ADMITTED_WIRES {
        let client = program(admitted, "examples/admitted_peer");
        let address = serve();
        let output = Command::new(&client)
            .args([address.as_str(), &BOUGHT.0.to_string()])
            .stdin(Stdio::null())
            .output()
            .expect("the earlier client runs");
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "the client of wire {}: {said} {}",
            fingerprint_to_hex(admitted.wire),
            String::from_utf8_lossy(&output.stderr)
        );
        bought_on(admitted, said.trim());
    }
}
