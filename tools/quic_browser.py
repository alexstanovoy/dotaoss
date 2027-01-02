#!/usr/bin/env python3
"""End-to-end native QUIC + headless Chromium + headless Firefox WebTransport proof suite.

Builds and runs `dotaoss_delta_stream`'s `quic_browser_lab` example against real headless
Chromium and Playwright Firefox in completely desktop-isolated environments (no display,
no D-Bus session/system bus, isolated temp HOME and XDG_RUNTIME_DIR, and no
`--webtransport-developer-mode` so Chromium's real throttle brake is exercised).
"""

from __future__ import annotations

import argparse
import base64
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[1]


def find_chromium() -> Path:
    override = os.environ.get("CHROMIUM_BIN")
    if override:
        path = Path(override)
        if path.is_file():
            return path
        raise RuntimeError(f"CHROMIUM_BIN does not exist: {path}")
    for candidate in ("/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/google-chrome"):
        if Path(candidate).is_file():
            return Path(candidate)
    found = shutil.which("chromium") or shutil.which("google-chrome")
    if found:
        return Path(found)
    raise RuntimeError("headless Chromium not found (set CHROMIUM_BIN)")


def find_firefox() -> Path:
    override = os.environ.get("FIREFOX_BIN")
    if override:
        path = Path(override)
        if path.is_file():
            return path
        raise RuntimeError(f"FIREFOX_BIN does not exist: {path}")
    pw_root = Path.home() / ".cache" / "ms-playwright"
    if pw_root.is_dir():
        candidates = sorted(pw_root.glob("firefox-*/firefox/firefox"), reverse=True)
        for path in candidates:
            if path.is_file():
                return path
    found = shutil.which("firefox")
    if found:
        return Path(found)
    raise RuntimeError("headless Firefox not found (install Playwright Firefox or set FIREFOX_BIN)")


def isolated_env(work_dir: Path) -> dict[str, str]:
    """Build a minimal desktop-isolated environment for a browser process."""
    home = work_dir / "home"
    runtime = home / "run"
    for subdir in (home, runtime, home / "config", home / "cache", home / "data"):
        subdir.mkdir(parents=True, exist_ok=True)
    os.chmod(runtime, 0o700)
    return {
        "PATH": "/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "HOME": str(home),
        "XDG_RUNTIME_DIR": str(runtime),
        "XDG_CONFIG_HOME": str(home / "config"),
        "XDG_CACHE_HOME": str(home / "cache"),
        "XDG_DATA_HOME": str(home / "data"),
        "DBUS_SESSION_BUS_ADDRESS": "disabled:",
        "DBUS_SYSTEM_BUS_ADDRESS": "disabled:",
    }


def write_firefox_prefs(profile_dir: Path) -> None:
    profile_dir.mkdir(parents=True, exist_ok=True)
    (profile_dir / "user.js").write_text(
        'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        'user_pref("datareporting.policy.dataSubmissionEnabled", false);\n'
        'user_pref("toolkit.telemetry.enabled", false);\n'
        'user_pref("browser.startup.homepage_override.mstone", "ignore");\n'
        'user_pref("app.update.enabled", false);\n'
        'user_pref("browser.tabs.warnOnOpen", false);\n',
        encoding="utf-8",
    )


def kill_group(proc: subprocess.Popen[bytes] | subprocess.Popen[str]) -> None:
    if proc.poll() is not None:
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        proc.wait(timeout=3)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            pass


def spawn_chromium(
    binary: Path,
    env: dict[str, str],
    profile_dir: Path,
    url: str,
    log_path: Path,
    extra_args: list[str] | None = None,
) -> subprocess.Popen[bytes]:
    profile_dir.mkdir(parents=True, exist_ok=True)
    cmd = [
        str(binary),
        "--headless=new",
        "--password-store=basic",
        "--disable-gpu",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-background-networking",
        f"--user-data-dir={profile_dir}",
        *(extra_args or []),
        url,
    ]
    log = open(log_path, "wb")
    try:
        return subprocess.Popen(
            cmd,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
    finally:
        log.close()


def spawn_firefox(
    binary: Path,
    env: dict[str, str],
    profile_dir: Path,
    urls: list[str],
    log_path: Path,
) -> subprocess.Popen[bytes]:
    write_firefox_prefs(profile_dir)
    cmd = [
        str(binary),
        "--headless",
        "--no-remote",
        "--profile",
        str(profile_dir),
        *urls,
    ]
    log = open(log_path, "wb")
    try:
        return subprocess.Popen(
            cmd,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
    finally:
        log.close()


def cdp_driver(
    profile_dir: Path,
    query_match: str,
    seconds: float,
    hide: bool,
    results: dict[str, str],
) -> None:
    """Freezes or hides a headless Chromium tab via its DevTools protocol port."""
    port_file = profile_dir / "DevToolsActivePort"
    for _ in range(150):
        if port_file.is_file() and port_file.stat().st_size > 0:
            break
        time.sleep(0.1)
    if not port_file.is_file():
        results[query_match] = "missing DevToolsActivePort"
        return
    port = int(port_file.read_text(encoding="utf-8").splitlines()[0])
    pages = []
    for _ in range(80):
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/json", timeout=5) as resp:
                listing = json.load(resp)
            pages = [p for p in listing if p.get("type") == "page" and query_match in p.get("url", "")]
            if pages:
                break
        except OSError:
            pass
        time.sleep(0.1)
    if not pages:
        results[query_match] = f"no page matching {query_match}"
        return
    if hide:
        time.sleep(2.0)
        req = urllib.request.Request(f"http://127.0.0.1:{port}/json/new?about:blank", method="PUT")
        with urllib.request.urlopen(req, timeout=5) as resp:
            created = json.load(resp)
        results[query_match] = f"HIDE:{created.get('type', '')}"
        time.sleep(seconds)
        return

    ws_url = pages[0]["webSocketDebuggerUrl"]
    path = ws_url.split(str(port), 1)[1]
    sock = socket.create_connection(("127.0.0.1", port), timeout=10)
    try:
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        handshake = (
            f"GET {path} HTTP/1.1\r\n"
            f"Host: 127.0.0.1:{port}\r\n"
            f"Upgrade: websocket\r\n"
            f"Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            f"Sec-WebSocket-Version: 13\r\n\r\n"
        )
        sock.sendall(handshake.encode("ascii"))
        head = sock.recv(4096).split(b"\r\n", 1)[0] + b" "
        if b" 101 " not in head:
            results[query_match] = f"ws upgrade failed: {head!r}"
            return

        def send_cdp(msg_id: int, method: str, **params: str) -> bytes:
            body = json.dumps({"id": msg_id, "method": method, "params": params}).encode("utf-8")
            mask = os.urandom(4)
            if len(body) < 126:
                prefix = bytes([0x81, 0x80 | len(body)])
            else:
                prefix = bytes([0x81, 0xFE]) + struct.pack(">H", len(body))
            masked = bytes(b ^ mask[i % 4] for i, b in enumerate(body))
            sock.sendall(prefix + mask + masked)
            return sock.recv(65536)

        time.sleep(2.0)
        freeze_reply = send_cdp(1, "Page.setWebLifecycleState", state="frozen")
        time.sleep(seconds)
        wake_reply = send_cdp(2, "Page.setWebLifecycleState", state="active")
        ok = b'"id":1' in freeze_reply and b'"id":2' in wake_reply
        results[query_match] = "FREEZE_OK" if ok else f"unexpected cdp reply: {freeze_reply[:80]!r}"
    finally:
        sock.close()


def find_wasm_bindgen() -> Path:
    found = shutil.which("wasm-bindgen")
    if found:
        return Path(found)
    candidate = Path.home() / ".cargo" / "bin" / "wasm-bindgen"
    if candidate.is_file():
        return candidate
    raise RuntimeError("wasm-bindgen CLI not found on PATH or in ~/.cargo/bin")


def build_web_harness() -> Path:
    """Builds the real `wasm32` `web.rs` harness crate and runs `wasm-bindgen --target web`."""
    wasm_bindgen = find_wasm_bindgen()
    manifest = ROOT / "tools" / "quic_web_harness" / "Cargo.toml"
    target_dir = ROOT / "target" / "quic-web-harness"
    out_dir = target_dir / "pkg"
    out_dir.mkdir(parents=True, exist_ok=True)
    build_cmd = [
        "cargo",
        "build",
        "--manifest-path",
        str(manifest),
        "--target",
        "wasm32-unknown-unknown",
        "--release",
        "--locked",
        "--offline",
        "--target-dir",
        str(target_dir),
    ]
    subprocess.run(build_cmd, cwd=ROOT, check=True)
    wasm_path = target_dir / "wasm32-unknown-unknown" / "release" / "quic_web_harness.wasm"
    if not wasm_path.is_file():
        raise RuntimeError(f"missing compiled wasm harness: {wasm_path}")
    subprocess.run(
        [
            str(wasm_bindgen),
            "--target",
            "web",
            "--no-typescript",
            "--out-dir",
            str(out_dir),
            str(wasm_path),
        ],
        cwd=ROOT,
        check=True,
    )
    return out_dir


def build_lab_binary() -> Path:
    cmd = [
        "cargo",
        "build",
        "--profile",
        "test-release",
        "-p",
        "dotaoss_delta_stream",
        "--features",
        "quic-client,quic-server",
        "--example",
        "quic_browser_lab",
        "--message-format=json-render-diagnostics",
    ]
    result = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
    for line in result.stdout.splitlines():
        if not line.startswith("{"):
            continue
        msg = json.loads(line)
        if (
            msg.get("reason") == "compiler-artifact"
            and msg.get("executable")
            and msg["target"]["name"] == "quic_browser_lab"
        ):
            return Path(msg["executable"])
    raise RuntimeError("cargo did not report quic_browser_lab executable")


def wait_for_pattern(log_path: Path, pattern: str, timeout_s: float) -> str:
    deadline = time.monotonic() + timeout_s
    regex = re.compile(pattern, re.MULTILINE)
    while time.monotonic() < deadline:
        if log_path.is_file():
            text = log_path.read_text(encoding="utf-8", errors="replace")
            match = regex.search(text)
            if match:
                return text
        time.sleep(0.1)
    content = log_path.read_text(encoding="utf-8", errors="replace") if log_path.is_file() else ""
    raise RuntimeError(f"timed out waiting for {pattern!r}; log so far:\n{content}")


def run_core_phase(binary: Path, chromium: Path, firefox: Path, work: Path) -> str:
    log_path = work / "core.log"
    env = isolated_env(work / "core_env")
    procs: list[subprocess.Popen[bytes]] = []
    with open(log_path, "wb") as server_log:
        server = subprocess.Popen(
            [str(binary), "core", "4"],
            cwd=ROOT,
            stdin=subprocess.DEVNULL,
            stdout=server_log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
    procs.append(server)
    try:
        text = wait_for_pattern(log_path, r"^OTHER ", 20.0)
        page_url = re.search(r"^PAGE (\S+)", text, re.MULTILINE)
        other_url = re.search(r"^OTHER (\S+)", text, re.MULTILINE)
        assert page_url and other_url, f"missing PAGE/OTHER lines:\n{text}"
        wait_for_pattern(log_path, r"^NATIVE wrong hash:", 20.0)

        procs.append(spawn_chromium(chromium, env, work / "cr1", page_url.group(1), work / "cr1.log"))
        procs.append(spawn_chromium(chromium, env, work / "cr2", other_url.group(1), work / "cr2.log"))
        procs.append(
            spawn_firefox(
                firefox,
                env,
                work / "ff",
                [page_url.group(1), other_url.group(1)],
                work / "ff.log",
            )
        )
        server.wait(timeout=60)
    finally:
        for proc in reversed(procs):
            kill_group(proc)

    output = log_path.read_text(encoding="utf-8", errors="replace")
    verify_core_output(output)
    return output


def verify_core_output(output: str) -> None:
    errors: list[str] = []

    def check(cond: bool, msg: str) -> None:
        if not cond:
            errors.append(msg)

    check(re.search(r"^CERT sha256=[0-9a-f]{64} not_after=\d+$", output, re.MULTILINE) is not None, "missing valid CERT line")
    check(
        re.search(r"^NATIVE right hash: max_dg=\d+ echo=\"DOTAOSS preamble\" datagrams=300/300 streams=20/20 closed=7:the match is over$", output, re.MULTILINE) is not None,
        "native right-hash check failed",
    )
    check(
        re.search(r"^NATIVE wrong hash: refused:.*certificate hash mismatch", output, re.MULTILINE) is not None,
        "native wrong-hash check failed",
    )

    # First browser draft settings logged for both browser kinds.
    for browser_kind in ("chromium", "firefox"):
        m = re.search(rf"^SETTINGS {browser_kind}: (.+)$", output, re.MULTILINE)
        check(m is not None, f"missing first draft settings log for {browser_kind}")
        if m:
            settings_text = m.group(1)
            check("0x33=1" in settings_text, f"{browser_kind} settings missing 0x33=1: {settings_text}")
            check("0x2b603742=1" in settings_text, f"{browser_kind} settings missing 0x2b603742=1: {settings_text}")

    reports = []
    for line in output.splitlines():
        if line.startswith("REPORT "):
            payload = line[len("REPORT ") :]
            if payload.startswith("{"):
                reports.append(json.loads(payload))
    check(len(reports) == 4, f"expected 4 core browser reports, got {len(reports)}")

    seen_main: set[str] = set()
    seen_foreign: set[str] = set()
    for rep in reports:
        agent = rep.get("agent", "")
        kind = "firefox" if "Firefox" in agent else "chromium" if "Chrome" in agent else "unknown"
        check(kind in ("chromium", "firefox"), f"unexpected browser agent: {agent}")
        check(rep.get("secure") is True, f"{kind}: not secure context")
        if rep.get("foreign"):
            seen_foreign.add(kind)
            check(str(rep.get("session", "")).startswith("refused:"), f"{kind} foreign origin not refused: {rep}")
            continue
        seen_main.add(kind)
        for neg in ("wrong_hash", "no_hash", "wrong_path", "fifteen_days"):
            val = str(rep.get(neg, ""))
            check(val.startswith("refused:"), f"{kind} {neg} was not refused: {val}")

        plain = rep.get("plain", {})
        check(isinstance(plain, dict), f"{kind} plain failed: {plain}")
        if isinstance(plain, dict):
            check(plain.get("set_buffer") == 256, f"{kind} plain set_buffer != 256: {plain}")
            check(plain.get("echo") == "DOTAOSS preamble", f"{kind} plain echo mismatch: {plain}")
            check(plain.get("closed") == {"code": 7, "reason": "the match is over"}, f"{kind} plain closed mismatch: {plain}")
            check(plain.get("datagrams", 0) >= 285, f"{kind} plain datagrams too low: {plain}")
            check(plain.get("sizes") == [1100], f"{kind} plain sizes != [1100]: {plain}")
            check(plain.get("streams") == 20, f"{kind} plain streams != 20: {plain}")
            check(plain.get("kinds") == [1], f"{kind} plain kinds != [1]: {plain}")

        forgot = rep.get("forgot_the_buffer", {})
        check(isinstance(forgot, dict), f"{kind} forgot_the_buffer failed: {forgot}")
        if isinstance(forgot, dict):
            check(forgot.get("set_buffer") == 1, f"{kind} forgot set_buffer != 1: {forgot}")
            check(forgot.get("closed") == {"code": 7, "reason": "the match is over"}, f"{kind} forgot closed mismatch: {forgot}")
            if kind == "chromium" and isinstance(plain, dict):
                check(
                    forgot.get("datagrams", 300) < plain.get("datagrams", 0) and forgot.get("datagrams", 300) < 280,
                    f"chromium forgot_the_buffer did not show default-buffer loss: forgot={forgot.get('datagrams')} plain={plain.get('datagrams')}",
                )

        loss = rep.get("two_percent_loss", {})
        check(isinstance(loss, dict), f"{kind} two_percent_loss failed: {loss}")
        if isinstance(loss, dict):
            check(loss.get("echo") == "DOTAOSS preamble", f"{kind} loss echo mismatch: {loss}")
            check(loss.get("closed") == {"code": 7, "reason": "the match is over"}, f"{kind} loss closed mismatch: {loss}")
            check(240 <= loss.get("datagrams", 0) <= 300, f"{kind} loss datagrams out of range: {loss}")
            check(loss.get("streams") == 20, f"{kind} loss streams != 20: {loss}")
            check(loss.get("kinds") == [1], f"{kind} loss kinds != [1]: {loss}")

    check(seen_main == {"chromium", "firefox"}, f"missing main reports: {seen_main}")
    check(seen_foreign == {"chromium", "firefox"}, f"missing foreign reports: {seen_foreign}")

    if errors:
        raise RuntimeError("CORE PHASE FAILED:\n  - " + "\n  - ".join(errors) + f"\n\n--- core.log ---\n{output}")


def run_faults_phase(binary: Path, chromium: Path, firefox: Path, work: Path) -> str:
    log_path = work / "faults.log"
    env = isolated_env(work / "faults_env")
    # Chromium parts: each in its own isolated profile so Chromium's throttle brake is per-process.
    chrome_parts = ["dead", "mute", "rebind", "cut", "reload", "reload_bye", "forget"]
    firefox_parts = ["dead", "mute", "rebind", "cut", "reload", "reload_bye"]
    # Plus two CDP-driven Chromium tabs: `sleep` (frozen) and `hidden` (backgrounded behind another tab).
    expected_reports = len(chrome_parts) + len(firefox_parts) + 2
    limit_seconds = 65

    procs: list[subprocess.Popen[bytes]] = []
    cdp_results: dict[str, str] = {}
    threads: list[threading.Thread] = []

    with open(log_path, "wb") as server_log:
        server = subprocess.Popen(
            [str(binary), "faults", str(expected_reports), str(limit_seconds)],
            cwd=ROOT,
            stdin=subprocess.DEVNULL,
            stdout=server_log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
    procs.append(server)
    try:
        text = wait_for_pattern(log_path, r"^PAGE ", 20.0)
        page_match = re.search(r"^PAGE (\S+)", text, re.MULTILINE)
        assert page_match, f"missing PAGE line:\n{text}"
        base_url = page_match.group(1)

        for part in chrome_parts:
            procs.append(spawn_chromium(chromium, env, work / f"cr_{part}", f"{base_url}?{part}", work / f"cr_{part}.log"))

        sleep_prof = work / "cr_sleep"
        procs.append(
            spawn_chromium(
                chromium,
                env,
                sleep_prof,
                f"{base_url}?sleep",
                work / "cr_sleep.log",
                extra_args=["--remote-debugging-port=0"],
            )
        )
        t_freeze = threading.Thread(target=cdp_driver, args=(sleep_prof, "sleep", 6.0, False, cdp_results), daemon=True)
        t_freeze.start()
        threads.append(t_freeze)

        hidden_prof = work / "cr_hidden"
        procs.append(
            spawn_chromium(
                chromium,
                env,
                hidden_prof,
                f"{base_url}?hidden",
                work / "cr_hidden.log",
                extra_args=["--remote-debugging-port=0"],
            )
        )
        t_hide = threading.Thread(target=cdp_driver, args=(hidden_prof, "hidden", 8.0, True, cdp_results), daemon=True)
        t_hide.start()
        threads.append(t_hide)

        ff_urls = [f"{base_url}?{part}" for part in firefox_parts]
        procs.append(spawn_firefox(firefox, env, work / "ff_faults", ff_urls, work / "ff_faults.log"))

        server.wait(timeout=limit_seconds + 20)
        for thread in threads:
            thread.join(timeout=15)
    finally:
        for proc in reversed(procs):
            kill_group(proc)

    output = log_path.read_text(encoding="utf-8", errors="replace")
    verify_faults_output(output, cdp_results)
    return output


def verify_faults_output(output: str, cdp_results: dict[str, str]) -> None:
    errors: list[str] = []

    def check(cond: bool, msg: str) -> None:
        if not cond:
            errors.append(msg)

    # Native dead & mute timeouts (10s idle limit).
    for label in ("nobody listens", "nobody answers"):
        m = re.search(rf"^NATIVE {label}, idle limit Some\(10\): timed out after ([0-9.]+) s$", output, re.MULTILINE)
        check(m is not None, f"missing native {label} timeout")
        if m:
            secs = float(m.group(1))
            check(8.0 <= secs <= 15.0, f"native {label} timeout out of range: {secs}s")

    # Relay migration event occurred.
    check("RELAY: a new address towards the server" in output, "NAT rebind relay did not fire")

    # Server immediately sees pagehide goodbye (code 4: reload) in BOTH Chrome and Firefox.
    for browser_tag in ("Chrome", "Firefox"):
        check(
            re.search(rf"^SERVER before-reload-bye-{browser_tag}: the session ended after [0-9.]+ s: closed with code 4: reload$", output, re.MULTILINE) is not None,
            f"server did not observe immediate pagehide goodbye for {browser_tag}",
        )
    # Server observes Chromium frozen tab closing promptly.
    m_sleep = re.search(r"^SERVER sleep: the session ended after ([0-9.]+) s:", output, re.MULTILINE)
    check(m_sleep is not None and float(m_sleep.group(1)) < 6.0, f"server did not see frozen tab end promptly: {m_sleep}")
    # Server observes cut sessions timing out via idle timeout (~12s = 2s flow + 10s idle).
    cut_ends = [float(m.group(1)) for m in re.finditer(r"^SERVER cut: the session ended after ([0-9.]+) s: connection lost: timed out$", output, re.MULTILINE)]
    check(len(cut_ends) >= 2 and all(9.0 <= s <= 18.0 for s in cut_ends), f"unexpected server cut timeouts: {cut_ends}")

    check(cdp_results.get("sleep") == "FREEZE_OK", f"CDP freeze failed: {cdp_results}")
    check(cdp_results.get("hidden", "").startswith("HIDE:"), f"CDP hide failed: {cdp_results}")

    by_key: dict[tuple[str, str], dict] = {}
    for line in output.splitlines():
        m = re.match(r"^REPORT [0-9.]+ s (\{.*\})$", line)
        if not m:
            continue
        rep = json.loads(m.group(1))
        browser = "firefox" if rep.get("browser", "").startswith("Firefox") else "chromium"
        by_key[(browser, rep["part"])] = rep

    # Verify Chromium & Firefox rebind (zero skipped datagrams, stays open).
    for browser in ("chromium", "firefox"):
        rep = by_key.get((browser, "rebind"))
        check(rep is not None, f"missing {browser} rebind report")
        if rep:
            check(str(rep.get("ended", "")).startswith("still open"), f"{browser} rebind dropped: {rep}")
            check(rep.get("datagrams", 0) >= 150, f"{browser} rebind too few datagrams: {rep}")
            check(rep.get("numbers_skipped") == 0, f"{browser} rebind skipped datagrams: {rep}")
            check(rep.get("longest_gap_ms", 9999) < 250, f"{browser} rebind gap too large: {rep}")

    # Verify Chromium & Firefox line cut detection.
    for browser in ("chromium", "firefox"):
        rep = by_key.get((browser, "cut"))
        check(rep is not None, f"missing {browser} cut report")
        if rep:
            check(rep.get("datagrams", 0) >= 30, f"{browser} cut received too few initial datagrams: {rep}")
            ended = rep.get("ended")
            check(isinstance(ended, dict) and str(ended.get("how", "")).startswith("error:"), f"{browser} cut did not report error: {rep}")

    # Verify dead & mute server failure timing.
    cr_dead = by_key.get(("chromium", "dead"))
    check(cr_dead is not None and cr_dead["nobody_listens"][1] != "opened" and cr_dead["nobody_listens"][0] < 2000, f"chromium dead unexpected: {cr_dead}")
    ff_dead = by_key.get(("firefox", "dead"))
    check(ff_dead is not None and ff_dead["nobody_listens"][1] != "opened" and ff_dead["nobody_listens"][0] >= 15000, f"firefox dead unexpected: {ff_dead}")

    cr_mute = by_key.get(("chromium", "mute"))
    check(cr_mute is not None and cr_mute["nobody_answers"][1] != "opened" and 1000 <= cr_mute["nobody_answers"][0] <= 12000, f"chromium mute unexpected: {cr_mute}")
    ff_mute = by_key.get(("firefox", "mute"))
    check(ff_mute is not None and ff_mute["nobody_answers"][1] != "opened" and ff_mute["nobody_answers"][0] >= 15000, f"firefox mute unexpected: {ff_mute}")

    # Verify reload and reload_bye reconnect quickly in both browsers.
    for browser in ("chromium", "firefox"):
        for part in ("reload", "reload_bye"):
            rep = by_key.get((browser, part))
            check(rep is not None, f"missing {browser} {part} report")
            if rep:
                res = rep.get("after_reload", [99999, ""])
                check(res[1] == "opened" and res[0] < 1500, f"{browser} {part} reconnect failed: {rep}")

    # Verify Chromium frozen tab drops session; hidden tab keeps receiving datagrams.
    cr_sleep = by_key.get(("chromium", "sleep"))
    check(cr_sleep is not None and isinstance(cr_sleep.get("ended"), dict), f"chromium frozen tab did not close: {cr_sleep}")
    cr_hidden = by_key.get(("chromium", "hidden"))
    check(
        cr_hidden is not None
        and cr_hidden.get("hidden") is True
        and str(cr_hidden.get("ended", "")).startswith("still open")
        and cr_hidden.get("datagrams", 0) >= 180,
        f"chromium hidden tab did not stay open with datagrams: {cr_hidden}",
    )

    # Verify Chromium throttle brake is active (NO --webtransport-developer-mode!) and reload clears it.
    cr_forget = by_key.get(("chromium", "forget"))
    check(cr_forget is not None, "missing chromium throttle-brake (forget) report")
    if cr_forget:
        ten = cr_forget.get("ten_failures", [])
        after = cr_forget.get("after_a_reload", [99999, ""])
        check(len(ten) == 10 and max(ten[-2:]) >= 1000, f"chromium throttle brake did not engage (was developer mode on?): {ten}")
        check(after[1] == "opened" and after[0] < 1000, f"chromium reload did not clear throttle brake: {after}")

    if errors:
        raise RuntimeError("FAULTS PHASE FAILED:\n  - " + "\n  - ".join(errors) + f"\n\n--- faults.log ---\n{output}")


def run_web_phase(
    binary: Path,
    harness_dir: Path,
    chromium: Path,
    firefox: Path,
    work: Path,
) -> str:
    log_path = work / "web.log"
    env = isolated_env(work / "web_env")
    procs: list[subprocess.Popen[bytes]] = []
    with open(log_path, "wb") as server_log:
        server = subprocess.Popen(
            [str(binary), "web", "2", str(harness_dir)],
            cwd=ROOT,
            stdin=subprocess.DEVNULL,
            stdout=server_log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
    procs.append(server)
    try:
        text = wait_for_pattern(log_path, r"^PAGE ", 20.0)
        page_match = re.search(r"^PAGE (\S+)", text, re.MULTILINE)
        assert page_match, f"missing PAGE line:\n{text}"
        url = page_match.group(1)

        procs.append(spawn_chromium(chromium, env, work / "cr_web", url, work / "cr_web.log"))
        procs.append(spawn_firefox(firefox, env, work / "ff_web", [url], work / "ff_web.log"))
        server.wait(timeout=65)
    finally:
        for proc in reversed(procs):
            kill_group(proc)

    output = log_path.read_text(encoding="utf-8", errors="replace")
    verify_web_output(output)
    return output


def verify_web_output(output: str) -> None:
    errors: list[str] = []

    def check(cond: bool, msg: str) -> None:
        if not cond:
            errors.append(msg)

    m_active = re.search(r"^WEB_ACTIVE (\d+)$", output, re.MULTILINE)
    check(
        m_active is not None and int(m_active.group(1)) == 0,
        f"expected WEB_ACTIVE 0 (zero ghost sessions), got: {m_active.group(0) if m_active else 'missing'}",
    )

    reports: dict[str, dict] = {}
    for line in output.splitlines():
        if line.startswith("WEB_REPORT "):
            payload = line[len("WEB_REPORT ") :]
            if payload.startswith("{"):
                rep = json.loads(payload)
                if "tag" in rep:
                    reports[rep["tag"]] = rep

    check(set(reports) == {"Chrome", "Firefox"}, f"expected Chrome & Firefox web.rs reports, got {sorted(reports)}")

    ends: dict[str, tuple[float, str]] = {}
    for m in re.finditer(r"^WEB_END (\S+) after ([0-9.]+) s: (.+)$", output, re.MULTILINE):
        ends[m.group(1)] = (float(m.group(2)), m.group(3))
    begins = set(re.findall(r"^WEB_BEGIN (\S+)$", output, re.MULTILINE))
    qpacks = dict(re.findall(r"^WEB_QPACK (\S+): (\S+)$", output, re.MULTILINE))

    for tag in ("Chrome", "Firefox"):
        rep = reports.get(tag)
        if not rep:
            continue
        check("error" not in rep, f"{tag} web.rs error: {rep.get('error')}")
        check(
            rep.get("rejections_before_reload") == [],
            f"{tag} unhandled rejections before reload: {rep.get('rejections_before_reload')}",
        )
        check(
            rep.get("rejections_after_reload") == [],
            f"{tag} unhandled rejections after reload: {rep.get('rejections_after_reload')}",
        )

        core = rep.get("core")
        check(isinstance(core, dict), f"{tag} web.rs core failed: {core}")
        if isinstance(core, dict):
            check(core.get("echo") == "DOTAOSS preamble", f"{tag} web.rs echo mismatch: {core}")
            check(core.get("datagrams", 0) >= 285, f"{tag} web.rs datagrams too low: {core}")
            check(core.get("streams") == 5, f"{tag} web.rs streams != 5: {core}")
            check(core.get("close_code") == 7, f"{tag} web.rs close_code != 7: {core}")
            check(core.get("close_reason") == "the match is over", f"{tag} web.rs close_reason mismatch: {core}")
            check(core.get("close_error") is None, f"{tag} web.rs unexpected close_error: {core}")

        check(str(rep.get("wrong", "")).startswith("refused:"), f"{tag} web.rs wrong hash not refused: {rep.get('wrong')}")
        check(rep.get("close_with") == "closed", f"{tag} web.rs close_with failed: {rep.get('close_with')}")
        check(rep.get("drop_open") == "dropped", f"{tag} web.rs drop_open failed: {rep.get('drop_open')}")
        check(rep.get("drop_dialing") == "pending=true, dropped", f"{tag} web.rs drop_dialing failed: {rep.get('drop_dialing')}")
        check(rep.get("after_reload") == "dropped", f"{tag} web.rs after_reload failed: {rep.get('after_reload')}")

        # Verify explicit close_with(9, "player left") reached server cleanly before Drop.
        cw_end = ends.get(f"close_with-{tag}")
        check(
            cw_end is not None and "closed with code 9: player left" in cw_end[1],
            f"{tag} close_with did not deliver code 9: {cw_end}",
        )

        # Verify accept_uni() on a real browser session with QPACK streams stayed pending (no None) and did not kill session.
        check(
            qpacks.get(f"qpack-{tag}") == "pending_dropped",
            f"{tag} qpack accept_uni unexpected result: {qpacks.get(f'qpack-{tag}')}",
        )
        qp_end = ends.get(f"qpack-{tag}")
        check(
            qp_end is not None and 0.7 <= qp_end[0] <= 3.0,
            f"{tag} qpack session ended at unexpected time (should survive 500ms accept_uni drop then end on client drop): {qp_end}",
        )

        # Verify dropping an open WebSession closes promptly (no ghost session!).
        do_end = ends.get(f"drop_open-{tag}")
        check(
            f"drop_open-{tag}" in begins and do_end is not None and do_end[0] < 0.8,
            f"{tag} drop_open ghost session (not closed promptly on Drop): begin={f'drop_open-{tag}' in begins} end={do_end}",
        )

        # Verify dropping a pending connect() future leaves ZERO ghost session!
        dd_key = f"drop_dialing-{tag}"
        if dd_key in begins:
            dd_end = ends.get(dd_key)
            check(
                dd_end is not None and dd_end[0] < 0.8,
                f"{tag} drop_dialing ghost session (stayed open after dropped connect()): end={dd_end}",
            )

        # Verify PageHide closed the held session promptly on reload.
        h_end = ends.get(f"hold-{tag}")
        check(
            f"hold-{tag}" in begins and h_end is not None and h_end[0] < 3.0,
            f"{tag} hold session not closed on pagehide reload: begin={f'hold-{tag}' in begins} end={h_end}",
        )

        # Verify post-reload connect + drop closed promptly.
        ar_end = ends.get(f"after_reload-{tag}")
        check(
            f"after_reload-{tag}" in begins and ar_end is not None and ar_end[0] < 2.0,
            f"{tag} after_reload session not closed on Drop: begin={f'after_reload-{tag}' in begins} end={ar_end}",
        )

    if errors:
        raise RuntimeError("WEB.RS PHASE FAILED:\n  - " + "\n  - ".join(errors) + f"\n\n--- web.log ---\n{output}")


def run_once(
    binary: Path,
    harness_dir: Path | None,
    chromium: Path,
    firefox: Path,
    run_idx: int,
    only: str,
) -> None:
    tmp_parent = ROOT / "target" / "quic-browser-tmp"
    tmp_parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=f"run{run_idx}-", dir=tmp_parent) as scratch:
        work = Path(scratch)
        t0 = time.monotonic()
        core_out = ""
        faults_out = ""
        web_out = ""
        core_s = faults_s = web_s = 0.0
        if only in ("all", "core"):
            ts = time.monotonic()
            core_out = run_core_phase(binary, chromium, firefox, work)
            core_s = time.monotonic() - ts
        if only in ("all", "faults"):
            ts = time.monotonic()
            faults_out = run_faults_phase(binary, chromium, firefox, work)
            faults_s = time.monotonic() - ts
        if only in ("all", "web"):
            assert harness_dir is not None
            ts = time.monotonic()
            web_out = run_web_phase(binary, harness_dir, chromium, firefox, work)
            web_s = time.monotonic() - ts
        total_s = time.monotonic() - t0
        settings_lines = [line for line in core_out.splitlines() if line.startswith("SETTINGS ")]
        native_line = next((line for line in core_out.splitlines() if line.startswith("NATIVE right hash:")), "")
        brake_line = ""
        for line in faults_out.splitlines():
            m = re.match(r"^REPORT [0-9.]+ s (\{.*\})$", line)
            if m:
                rep = json.loads(m.group(1))
                if rep.get("part") == "forget":
                    brake_line = f"throttle={rep.get('ten_failures')} after_reload={rep.get('after_a_reload')}"
                    break
        web_active = next((line for line in web_out.splitlines() if line.startswith("WEB_ACTIVE ")), "")
        web_lines: list[str] = []
        if web_out:
            ends = {
                m.group(1): f"{m.group(2)}s"
                for m in re.finditer(r"^WEB_END (\S+) after ([0-9.]+) s:", web_out, re.MULTILINE)
            }
            for line in web_out.splitlines():
                if line.startswith("WEB_REPORT {"):
                    rep = json.loads(line[len("WEB_REPORT ") :])
                    tag = rep.get("tag", "?")
                    core = rep.get("core", {})
                    web_lines.append(
                        f"WEB_RS {tag}: dg={core.get('datagrams')}/300 streams={core.get('streams')}/5 "
                        f"drop_open={ends.get(f'drop_open-{tag}', 'none')} "
                        f"drop_dialing={ends.get(f'drop_dialing-{tag}', 'aborted')} "
                        f"hold={ends.get(f'hold-{tag}', 'none')} "
                        f"after_reload={ends.get(f'after_reload-{tag}', 'none')}"
                    )
        print(
            f"quic_browser: run {run_idx} ok (core={core_s:.1f}s, faults={faults_s:.1f}s, web={web_s:.1f}s, total={total_s:.1f}s)",
            flush=True,
        )
        for line in (*settings_lines, native_line, *web_lines, web_active):
            if line:
                print(f"  {line}", flush=True)
        if brake_line:
            print(f"  CHROMIUM_BRAKE {brake_line}", flush=True)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=1, help="consecutive full verification runs (default: 1)")
    parser.add_argument(
        "--only",
        choices=("all", "core", "faults", "web"),
        default="all",
        help="run only a specific phase (default: all)",
    )
    args = parser.parse_args(argv)
    if args.runs < 1:
        parser.error("--runs must be >= 1")
    try:
        chromium = find_chromium()
        firefox = find_firefox()
        binary = build_lab_binary()
        harness_dir = build_web_harness() if args.only in ("all", "web") else None
        for idx in range(1, args.runs + 1):
            run_once(binary, harness_dir, chromium, firefox, idx, args.only)
    except Exception as error:
        print(f"quic_browser: FAILED: {error}", file=sys.stderr)
        return 1
    print(f"quic_browser: all {args.runs} run(s) passed (native + chromium + firefox)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
