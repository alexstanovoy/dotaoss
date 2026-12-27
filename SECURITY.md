# Security Policy

## Security Model

`DotaOSS` is designed to handle untrusted network peers, untrusted replay files, and untrusted Lua bot scripts safely:

- **Untrusted network traffic (`dotaoss_server`, `dotaoss_client_sdk`, `dotaoss_proto`):**
  - All wire frames are length-bounded and decoded defensively without panicking.
  - Non-loopback `--bind` listeners require TLS 1.3 (`--tls-cert`, `--tls-key`) unless `--insecure-plaintext` is explicitly enabled.
  - Seat and referee keys are passed only through environment variables (`DOTAOSS_SEATS`, `DOTAOSS_REFEREE_KEY`), never CLI arguments, stdout, or stderr.
  - Pre-`Hello` connections and TLS/WebSocket handshakes are bounded globally (64 concurrent handshakes) and per source IPv4 address / IPv6 `/64` and `/48` prefix; `X-Forwarded-For` is ignored.
  - Fog of War, invisibility, and hidden simulation state are filtered server-side; `dotaoss_proto` types cannot carry hidden enemy state.
- **Untrusted replay & metadata files (`dotaoss_replay`, `dotaoss_dem_convert`):**
  - The pure-Rust `dotaoss_replay` reader (`ruzstd`) and the `.dem` converter (`dotaoss_dem_convert`) enforce explicit file-size, decompressed-size, memory, and tick limits, returning typed errors on truncated or malformed inputs.
- **Sandboxed Lua bot hosting (`dotaoss_lua`):**
  - Bot scripts run inside the deterministic `luagee` VM with bounded per-call and per-tick fuel, bounded heap memory (256 MiB default), bounded snapshot/handle caches, and pinned-descriptor directory loading (`openat2` on Linux) that rejects symlinks, submounts, and non-regular files.
  - Scripts observe only fog-filtered `ClientSession` state and emit ordinary `IssuedOrder`s.
- **Memory safety, panics & fuzzing:**
  - Workspace crates are pure safe Rust (zero `unsafe` code; `#![forbid(unsafe_code)]` enforced on crate roots).
  - `tools/panic_audit.py` proves on the linked x86_64 code that nothing a peer sends reaches a panic in `dotaoss_proto` or `dotaoss_wire`, their dependencies and std included; its header says what the proof takes as given.
  - Coverage-guided fuzz targets in `fuzz/` and `crates/dotaoss_lua/fuzz/` continuously test protocol decoding, client streams, replay/metadata parsing, server sessions/orders, and Lua bindings.

## Reporting a Vulnerability

Please do **not** open a public issue for security vulnerabilities.

Instead, report vulnerabilities privately through GitHub Security Advisories on this repository. Include:

- Affected crate(s) and commit hash or version.
- A clear description of the issue and its impact (e.g., crash/panic, DoS/resource exhaustion, Fog of War leak, sandbox escape).
- A minimal reproduction (such as a failing test, malformed wire/replay bytes, or Lua script).

We will acknowledge receipt, investigate, and coordinate a fix before public disclosure.
