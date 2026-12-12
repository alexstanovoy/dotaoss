#!/usr/bin/env python3
"""Batch headless Dota 7.42a (build 6997) VScript oracle runner and bota diff comparator.

Executes batches of 20-100+ compiled `bota_testkit` VScript `.lua` scenarios inside ONE single
headless `dota2 -dedicated` session, parses `ORACLE_JSON` and `ORACLE_CASE_RESULT` records,
compares checkpoint captures against optional `bota` results, and emits a structured JSON report.

All local paths are passed strictly via CLI arguments or environment variables (zero hardcoded
machine paths).
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any, BinaryIO

WRITABLE_DIRS = {"cfg", "save", "rpt", "replays", "screenshots", "logs", "demos"}


def pick_free_port(kind: int = socket.SOCK_STREAM) -> int:
    with socket.socket(socket.AF_INET, kind) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


def mirror_tree(source: Path, target: Path) -> None:
    target.mkdir(parents=True, exist_ok=True)
    for child in source.iterdir():
        destination = target / child.name
        if destination.exists() or destination.is_symlink():
            continue
        if child.name.startswith("gameinfo") or child.name.endswith(".soc"):
            shutil.copy2(child, destination)
        elif child.name == "cfg" and child.is_dir():
            shutil.copytree(child, destination, symlinks=True)
        elif child.name in WRITABLE_DIRS and child.is_dir():
            destination.mkdir()
        elif child.name == "scripts" and target.name == "dota":
            continue
        else:
            destination.symlink_to(child, target_is_directory=child.is_dir())
    for name in WRITABLE_DIRS:
        (target / name).mkdir(exist_ok=True)


def prepare_mirror(dota_game_dir: Path, mirror_game: Path, home_dir: Path, steamclient_so: Path | None) -> None:
    mirror_game.mkdir(parents=True, exist_ok=True)
    for child in dota_game_dir.iterdir():
        destination = mirror_game / child.name
        if child.name in {"dota", "core", "bin"} or destination.exists() or destination.is_symlink():
            continue
        destination.symlink_to(child, target_is_directory=child.is_dir())

    binaries = mirror_game / "bin" / "linuxsteamrt64"
    binaries.mkdir(parents=True, exist_ok=True)
    for child in (dota_game_dir / "bin" / "linuxsteamrt64").iterdir():
        destination = binaries / child.name
        if destination.exists() or destination.is_symlink():
            continue
        if child.is_dir():
            destination.mkdir()
        elif child.name == "dota2" or ".so" not in child.name:
            shutil.copy2(child, destination)
        else:
            destination.symlink_to(child)

    mirror_tree(dota_game_dir / "dota", mirror_game / "dota")
    mirror_tree(dota_game_dir / "core", mirror_game / "core")

    scripts = mirror_game / "dota" / "scripts"
    scripts.mkdir(exist_ok=True)
    for child in (dota_game_dir / "dota" / "scripts").iterdir():
        destination = scripts / child.name
        if child.name == "vscripts" or destination.exists() or destination.is_symlink():
            continue
        destination.symlink_to(child, target_is_directory=child.is_dir())

    vscripts = scripts / "vscripts"
    vscripts.mkdir(exist_ok=True)
    for name in ("game", "bots_example"):
        src = dota_game_dir / "dota" / "scripts" / "vscripts" / name
        destination = vscripts / name
        if src.exists() and not (destination.exists() or destination.is_symlink()):
            destination.symlink_to(src, target_is_directory=True)

    sdk_dir = home_dir / ".steam" / "sdk64"
    sdk_dir.mkdir(parents=True, exist_ok=True)
    sdk_target = sdk_dir / "steamclient.so"
    if not sdk_target.exists() and steamclient_so is not None:
        shutil.copy2(steamclient_so, sdk_target)


# The two streams share one budget per dedicated session, including incomplete and empty lines.
MAX_LINE_BYTES = 1 << 20
MAX_CONSOLE_BYTES = 32 << 20
MAX_CONSOLE_LINES = 200_000
MAX_SCENARIO_BYTES = 16 << 20
MAX_REPORT_BYTES = 64 << 20


def read_limited(path: Path, limit: int) -> bytes:
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError(f"{path} exceeds {limit} bytes")
    return data


class NetConsole:
    """Streams stdout + netcon from a headless `dota2 -dedicated` server."""

    def __init__(self, process: subprocess.Popen[bytes], log_path: Path, netcon_port: int) -> None:
        self.process = process
        self.netcon_port = netcon_port
        self.log = log_path.open("w", encoding="utf-8")
        self.lines: list[tuple[str, str]] = []
        self.remaining = MAX_CONSOLE_BYTES
        self.changed = threading.Condition()
        self.ended: set[str] = set()
        self.error: str | None = None
        self.sock: socket.socket | None = None
        self.t0 = time.monotonic()
        assert process.stdout is not None
        threading.Thread(target=self._pump, args=("out", process.stdout), daemon=True).start()

    def record(self, source: str, text: str, size: int | None = None) -> None:
        with self.changed:
            if self.log.closed or self.error:
                return
            self.remaining -= len(text.encode()) if size is None else size
            if self.remaining < 0:
                self.error = f"console exceeds {MAX_CONSOLE_BYTES} bytes"
            elif len(self.lines) >= MAX_CONSOLE_LINES:
                self.error = f"console exceeds {MAX_CONSOLE_LINES} lines"
            else:
                self.lines.append((source, text))
                self.log.write(f"{time.monotonic() - self.t0:9.3f} {source} {text}\n")
                self.log.flush()
            self.changed.notify_all()

    def _pump(self, source: str, stream: BinaryIO) -> None:
        try:
            while raw := stream.readline(MAX_LINE_BYTES + 1):
                if len(raw) > MAX_LINE_BYTES:
                    raise ValueError(f"{source} line exceeds {MAX_LINE_BYTES} bytes")
                self.record(source, raw.decode("utf-8", "replace").rstrip("\r\n"), len(raw))
                if self.error or self.log.closed:
                    break
        except (OSError, ValueError) as error:
            with self.changed:
                self.error = self.error or str(error)
        finally:
            with self.changed:
                self.ended.add(source)
                self.changed.notify_all()

    def _pump_net(self) -> None:
        assert self.sock is not None
        with self.sock.makefile("rb") as stream:
            self._pump("net", stream)

    def connect(self, timeout: float = 30.0) -> bool:
        deadline = time.monotonic() + timeout
        while (remaining := deadline - time.monotonic()) > 0:
            with self.changed:
                self._check()
                if "out" in self.ended:
                    return False
                mark = len(self.lines)
            try:
                self.sock = socket.create_connection(("127.0.0.1", self.netcon_port), timeout=remaining)
            except OSError:
                # Retry only as startup advances, or wake on EOF or a budget failure.
                with self.changed:
                    self.changed.wait_for(lambda: len(self.lines) != mark or self.error or self.ended,
                                          deadline - time.monotonic())
                continue
            self.sock.settimeout(None)
            threading.Thread(target=self._pump_net, daemon=True).start()
            return True
        return False

    def send(self, line: str) -> None:
        if self.sock is not None:
            self.record("send", line)
            self.sock.sendall(f"{line}\r\n".encode())

    def _check(self) -> None:
        if self.error:
            raise ValueError(self.error)

    def wait(self, pattern: str, timeout: float, source: str | None = None) -> bool:
        regex = re.compile(pattern)
        deadline = time.monotonic() + timeout
        cursor = 0
        with self.changed:
            while True:
                self._check()
                while cursor < len(self.lines):
                    src, text = self.lines[cursor]
                    cursor += 1
                    if (source is None or src == source) and regex.search(text):
                        return True
                if (source or "out") in self.ended or self.log.closed:
                    return False
                if not self.changed.wait(deadline - time.monotonic()):
                    return False

    def net_lines(self) -> list[str]:
        with self.changed:
            self._check()
            return [text for src, text in self.lines if src == "net"]

    def close(self) -> None:
        with self.changed:
            self.log.close()
            self.changed.notify_all()
        if self.sock is not None:
            try:
                self.sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            self.sock.close()


# Game ticks between two cases of a batch: projectiles, thinkers and delayed effects of the case
# before land on nothing instead of on the next case's units.
SETTLE_TICKS_BETWEEN_CASES = 60


def build_batch_driver_lua(
    batch_id: str,
    modules: list[tuple[str, str]],
    per_case_game_timeout: float,
    shift: tuple[float, float] = (0.0, 0.0),
) -> str:
    entries = ",\n".join(
        f'  {{ name = {json.dumps(name)}, mod = {json.dumps(mod)} }}'
        for name, mod in modules
    )
    return f"""-- Auto-generated Dota 7.42a VScript batch runner ({batch_id})
_G.ORACLE_BATCH_MODE = true
_G.ORACLE_SHIFT = {{ x = {shift[0]:.1f}, y = {shift[1]:.1f} }}
local CASES = {{
{entries}
}}
local idx = 1
local total = #CASES
local running = false
local case_start_time = 0
local wait_ticks = 0
local driver = SpawnEntityFromTableSynchronous("info_target", {{targetname = "oracle_batch_driver"}})

local function emit_err(name, msg)
  local esc = tostring(msg):gsub("\\\\", "\\\\\\\\"):gsub('"', '\\\\"'):gsub("\\n", " ")
  print(string.format('ORACLE_CASE_RESULT {{"assertions_failed":0,"assertions_passed":0,"assertions_total":0,"error":"%s","passed":false,"scenario":"%s","ticks":0}}', esc, name))
end

local function launch_next()
  if idx > total then
    print(string.format('ORACLE_BATCH_DONE {{"batch":"%s","total":%d}}', {json.dumps(batch_id)}, total))
    return true
  end
  local entry = CASES[idx]
  idx = idx + 1
  running = true
  case_start_time = GameRules:GetGameTime()
  package.loaded[entry.mod] = nil
  local ok_req, mod = pcall(require, entry.mod)
  if not ok_req or type(mod) ~= "table" or type(mod.run) ~= "function" then
    emit_err(entry.name, "load failed: " .. tostring(mod))
    running = false
    wait_ticks = 2
    return
  end
  local ok_run, err_run = pcall(mod.run, function()
    running = false
    wait_ticks = {SETTLE_TICKS_BETWEEN_CASES}
  end)
  if not ok_run then
    emit_err(entry.name, "run failed: " .. tostring(err_run))
    running = false
    wait_ticks = 2
  end
end

driver:SetContextThink("oracle_batch_loop", function()
  if running then
    if GameRules:GetGameTime() - case_start_time > {per_case_game_timeout:.1f} then
      local failed_case = CASES[idx - 1]
      if failed_case then
        emit_err(failed_case.name, "game-time watchdog timeout")
      end
      running = false
      wait_ticks = {SETTLE_TICKS_BETWEEN_CASES}
    end
    return 1.0 / 30.0
  end
  if wait_ticks > 0 then
    wait_ticks = wait_ticks - 1
    return 1.0 / 30.0
  end
  -- Done only once ORACLE_BATCH_DONE is out: a last case that fails in setup finishes inside
  -- launch_next, and stopping then left the runner waiting for the line until its deadline.
  if launch_next() then
    if driver and not driver:IsNull() then UTIL_Remove(driver) end
    return nil
  end
  return 1.0 / 30.0
end, 1.0 / 30.0)
"""


def parse_oracle_output(net_lines: list[str]) -> tuple[dict[str, dict[str, Any]], dict[str, list[dict[str, Any]]], dict[str, list[dict[str, Any]]]]:
    results: dict[str, dict[str, Any]] = {}
    assertions_by_case: dict[str, list[dict[str, Any]]] = {}
    captures_by_case: dict[str, list[dict[str, Any]]] = {}

    for line in net_lines:
        if line.startswith("ORACLE_JSON "):
            payload = line[len("ORACLE_JSON "):].strip()
            try:
                obj = json.loads(payload)
            except json.JSONDecodeError:
                continue
            sc = str(obj.get("scenario", ""))
            kind = obj.get("type")
            if kind == "assert":
                assertions_by_case.setdefault(sc, []).append(obj)
            elif kind == "capture":
                captures_by_case.setdefault(sc, []).append(obj)
        elif line.startswith("ORACLE_CASE_RESULT "):
            payload = line[len("ORACLE_CASE_RESULT "):].strip()
            try:
                obj = json.loads(payload)
            except json.JSONDecodeError:
                continue
            sc = str(obj.get("scenario", ""))
            if sc in results:
                results[sc]["error"] = results[sc].get("error") or "duplicate ORACLE_CASE_RESULT"
            else:
                results[sc] = obj
    return results, assertions_by_case, captures_by_case


def run_dota_batch(
    mirror_game: Path,
    home_dir: Path,
    run_dir: Path,
    batch_idx: int,
    cases: list[tuple[str, Path]],
    *,
    game_port: int,
    netcon_port: int,
    timescale: float,
    boot_timeout: float,
    case_timeout: float,
    map_name: str,
    shift: tuple[float, float] = (0.0, 0.0),
) -> tuple[dict[str, dict[str, Any]], dict[str, list[dict[str, Any]]], dict[str, list[dict[str, Any]]], float]:
    vscripts_dir = mirror_game / "dota" / "scripts" / "vscripts"
    batch_tag = f"oracle_batch_{batch_idx:03d}"
    batch_dir = vscripts_dir / batch_tag
    if batch_dir.exists():
        shutil.rmtree(batch_dir)
    batch_dir.mkdir(parents=True, exist_ok=True)

    modules: list[tuple[str, str]] = []
    for i, (name, lua_path) in enumerate(cases, start=1):
        mod_file = f"case_{i:04d}"
        shutil.copy2(lua_path, batch_dir / f"{mod_file}.lua")
        modules.append((name, f"{batch_tag}/{mod_file}"))

    driver_name = f"oracle_driver_{batch_idx:03d}.lua"
    per_case_game_timeout = max(40.0, case_timeout * max(timescale, 1.0))
    (vscripts_dir / driver_name).write_text(
        build_batch_driver_lua(batch_tag, modules, per_case_game_timeout, shift),
        encoding="utf-8",
    )

    gport = game_port if game_port > 0 else pick_free_port(socket.SOCK_DGRAM)
    nport = netcon_port if netcon_port > 0 else pick_free_port(socket.SOCK_STREAM)
    run_dir.mkdir(parents=True, exist_ok=True)
    log_path = run_dir / f"batch_{batch_idx:03d}_server.log"

    env = dict(os.environ)
    env["HOME"] = str(home_dir)
    env["LD_LIBRARY_PATH"] = str(mirror_game / "bin" / "linuxsteamrt64")
    env["ENABLE_PATHMATCH"] = "1"
    argv = [
        str(mirror_game / "bin" / "linuxsteamrt64" / "dota2"),
        "-dedicated", "-console", "-novid", "-nosound", "-insecure", "-nomaster",
        "-ip", "127.0.0.1", "-port", str(gport), "-netconport", str(nport),
        "-game", str(mirror_game / "dota"),
        "+hostport", str(gport),
        "+sv_lan", "1", "+sv_cheats", "1", "+sv_hibernate_when_empty", "0",
        "+dota_creeps_no_spawning", "1",
        "+dota_auto_surrender_all_disconnected_timeout", "36000",
        "+map", map_name,
    ]
    t0 = time.monotonic()
    process = subprocess.Popen(
        argv,
        cwd=str(mirror_game),
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    console = NetConsole(process, log_path, nport)
    try:
        if not console.wait(r"LoopActivateAllSystems done|Server is hibernating|Host_NewGame|S:Gamerules", boot_timeout):
            return {}, {}, {}, time.monotonic() - t0
        if not console.connect(timeout=30.0):
            return {}, {}, {}, time.monotonic() - t0

        console.send("dota_creeps_no_spawning 1")
        console.send("dota_all_vision 1")
        console.send("dota_dev forcegamestart")
        console.wait(r"DOTA_GAMERULES_STATE_GAME_IN_PROGRESS", 15.0, source="net")
        console.send(f"host_timescale {timescale:.2f}")
        time.sleep(0.1)
        console.send(f"script_reload_code {driver_name}")

        batch_deadline = max(30.0, len(cases) * case_timeout)
        console.wait(r"ORACLE_BATCH_DONE", batch_deadline, source="net")
        elapsed = time.monotonic() - t0
        res, asserts, caps = parse_oracle_output(console.net_lines())
        return res, asserts, caps, elapsed
    finally:
        try:
            console.send("quit")
        except Exception:
            pass
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)
        console.close()


HP_ROUNDING = 1
MANA_ROUNDING = 1.0
FLOAT_EPS = 0.001
RATE_EPS = 0.01


def compare_captures(
    bota_caps: list[dict[str, Any]],
    dota_caps: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    diffs: list[dict[str, Any]] = []
    dota_by_cp = {str(c.get("checkpoint", c.get("label", ""))): c for c in dota_caps}
    for bcp in bota_caps:
        label = str(bcp.get("label", bcp.get("checkpoint", "")))
        dcp = dota_by_cp.get(label)
        if not dcp:
            diffs.append({"checkpoint": label, "property": "missing_checkpoint"})
            continue
        dota_actors = {a["actor"]: a for a in dcp.get("actors", [])}
        for ba in bcp.get("actors", []):
            name = ba["actor"]
            da = dota_actors.get(name)
            if not da:
                diffs.append({"checkpoint": label, "actor": name, "property": "missing_actor"})
                continue
            if bool(ba.get("alive")) != bool(da.get("alive")):
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "alive",
                    "bota_value": str(ba.get("alive")), "dota_value": str(da.get("alive")),
                })
                continue
            if not ba.get("alive"):
                continue
            # Rounding only: bota keeps whole points, Dota truncates its fractions.
            hp_tol = HP_ROUNDING
            if abs(int(ba["hp"]) - int(da["hp"])) > hp_tol:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "hp",
                    "bota_value": str(ba["hp"]), "dota_value": str(da["hp"]),
                })
            if "max_hp" in ba and "max_hp" in da and abs(int(ba["max_hp"]) - int(da["max_hp"])) > hp_tol:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "max_hp",
                    "bota_value": str(ba["max_hp"]), "dota_value": str(da["max_hp"]),
                })
            mp_tol = MANA_ROUNDING
            if float(ba.get("max_mana", 0)) > 0 and abs(float(ba["mana"]) - float(da["mana"])) > mp_tol:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "mana",
                    "bota_value": f"{float(ba['mana']):.1f}", "dota_value": f"{float(da['mana']):.1f}",
                })
            if abs(float(ba["armor"]) - float(da["armor"])) > FLOAT_EPS:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "armor",
                    "bota_value": f"{float(ba['armor']):.2f}", "dota_value": f"{float(da['armor']):.2f}",
                })
            if (
                "magic_resist" in ba
                and "magic_resist" in da
                and abs(float(ba["magic_resist"]) - float(da["magic_resist"])) > FLOAT_EPS
            ):
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "magic_resist",
                    "bota_value": f"{float(ba['magic_resist']):.3f}",
                    "dota_value": f"{float(da['magic_resist']):.3f}",
                })
            if abs(float(ba["move_speed"]) - float(da["move_speed"])) > RATE_EPS:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "move_speed",
                    "bota_value": f"{float(ba['move_speed']):.1f}", "dota_value": f"{float(da['move_speed']):.1f}",
                })
            b_st = sorted(ba.get("statuses", []))
            d_st = sorted(da.get("statuses", []))
            if b_st != d_st:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "statuses",
                    "bota_value": ",".join(b_st) or "none", "dota_value": ",".join(d_st) or "none",
                })
    return diffs


def scenario_raw_reads(lua_path: Path) -> list[str]:
    """Reads the test made outside the observe API, from the `.scenario.json` exported beside the Lua."""
    ir_path = lua_path.with_name(lua_path.name[: -len(".lua")] + ".scenario.json")
    try:
        return list(json.loads(read_limited(ir_path, MAX_SCENARIO_BYTES)).get("raw_reads", []))
    except (OSError, json.JSONDecodeError):
        return []


def extract_scenario_name(lua_path: Path) -> str:
    try:
        for line in read_limited(lua_path, MAX_SCENARIO_BYTES).decode(errors="replace").split("\n", 10)[:10]:
            if line.startswith("-- Scenario: "):
                return line[len("-- Scenario: "):].strip()
    except OSError:
        pass
    return lua_path.stem


def discover_inputs(paths: list[str]) -> tuple[list[tuple[str, Path]], list[dict[str, Any]]]:
    lua_cases: list[tuple[str, Path]] = []
    unsupported: list[dict[str, Any]] = []
    for raw in paths:
        p = Path(raw)
        if p.is_dir():
            scripts = sorted(p.glob("*.lua"))
            markers = sorted(p.glob("*.unsupported.json"))
        elif p.suffix == ".lua" and p.exists():
            scripts = [p]
            marker = p.with_suffix(".unsupported.json")
            markers = [marker] if marker.exists() else []
        else:
            continue
        for f in scripts:
            # An unsupported re-export may leave the previous successful Lua file behind.
            if not f.with_suffix(".unsupported.json").exists():
                lua_cases.append((extract_scenario_name(f), f))
        for u in markers:
            try:
                data = json.loads(read_limited(u, MAX_SCENARIO_BYTES))
                unsupported.append({
                    "scenario": data.get("name", u.stem),
                    "status": "unsupported",
                    "unsupported": data.get("unsupported"),
                })
            except (OSError, json.JSONDecodeError):
                unsupported.append({"scenario": u.stem, "status": "unsupported"})
    return lua_cases, unsupported


def load_bota_results(path: str | None) -> dict[str, dict[str, Any]]:
    if not path:
        return {}
    raw = json.loads(read_limited(Path(path), MAX_REPORT_BYTES))
    if isinstance(raw, list):
        return {str(item["scenario"]): item for item in raw}
    if isinstance(raw, dict) and "results" in raw:
        return {str(item["scenario"]): item for item in raw["results"]}
    if isinstance(raw, dict) and "scenario" in raw:
        return {str(raw["scenario"]): raw}
    return {}


def case_error(res: dict[str, Any], assertions: list[dict[str, Any]]) -> str | None:
    """Console lines can be truncated or lost independently of the case result."""
    if res.get("error"):
        return str(res["error"])
    failed = sum(not a.get("passed") and not a.get("expected_dota_bug") for a in assertions)
    counts = {
        "assertions_total": len(assertions),
        "assertions_passed": sum(bool(a.get("passed")) for a in assertions),
        "assertions_failed": failed,
        "assertions_xfail": sum(not a.get("passed") and bool(a.get("expected_dota_bug")) for a in assertions),
        "assertions_xpass": sum(bool(a.get("passed")) and bool(a.get("expected_dota_bug")) for a in assertions),
    }
    for key, count in counts.items():
        if res.get(key, count) != count:
            return f"{key} reported {res[key]}, received {count} records"
    if res.get("passed", failed == 0) != (failed == 0):
        return "case result disagrees with assertion records"
    return None


def classify_case_outcome(
    res: dict[str, Any],
    dota_asserts: list[dict[str, Any]],
    prop_diffs: list[dict[str, Any]],
    raw_reads: list[str] | None = None,
) -> tuple[str, list[dict[str, Any]], list[dict[str, Any]], list[dict[str, Any]]]:
    """Classifies one executed scenario into error / mismatch / xfail / xpass / partial / pass.

    `partial`: nothing failed, but the test also read state outside the observe API, so some of
    what it asserted was never checked on Dota. A scenario with no checks at all is `partial` too.
    """
    err = case_error(res, dota_asserts)
    sc_bug = res.get("expected_dota_bug")
    unexpected_failed = [
        a for a in dota_asserts if not a.get("passed", False) and not a.get("expected_dota_bug")
    ]
    xfail_asserts = [
        a for a in dota_asserts if not a.get("passed", False) and a.get("expected_dota_bug")
    ]
    xpass_asserts = [
        a for a in dota_asserts if a.get("passed", False) and a.get("expected_dota_bug")
    ]
    has_bug_expectation = bool(sc_bug or xfail_asserts or xpass_asserts)

    if err:
        status = "error"
    elif unexpected_failed or (prop_diffs and not sc_bug):
        status = "mismatch"
    elif raw_reads or res.get("raw_read_count") or not dota_asserts or not res.get("think_order_ok", True):
        status = "partial"
    elif xfail_asserts or (sc_bug and prop_diffs):
        status = "xfail"
    elif has_bug_expectation:
        status = "xpass"
    else:
        status = "pass"
    return status, unexpected_failed, xfail_asserts, xpass_asserts


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run compiled bota_testkit VScripts in headless Dota 7.42a.")
    parser.add_argument("--dota-game-dir", default=os.environ.get("BOTA_DOTA_GAME_DIR", ""), help="Path to Dota 7.42a 'game' directory.")
    parser.add_argument("--steamclient-so", default=os.environ.get("BOTA_STEAMCLIENT_SO", ""), help="Optional path to steamclient.so.")
    parser.add_argument("--home-dir", default="", help="Writable HOME for Dota server (default: <work-dir>/home).")
    parser.add_argument("--work-dir", required=True, help="Writable directory for mirror and run logs.")
    parser.add_argument("--scenarios", nargs="+", required=True, help="Compiled .lua files or directories.")
    parser.add_argument("--bota-results", default="", help="Optional JSON results from bota run-bota.")
    parser.add_argument("--out-json", required=True, help="Output path for structured JSON oracle report.")
    parser.add_argument("--batch-size", type=int, default=40, help="Scenarios per dedicated server session (default: 40).")
    parser.add_argument("--timescale", type=float, default=10.0, help="host_timescale for 30 Hz stepping (default: 10.0).")
    parser.add_argument("--port", type=int, default=0, help="Game UDP port (0 = auto free port).")
    parser.add_argument("--netcon-port", type=int, default=0, help="Netcon TCP port (0 = auto free port).")
    parser.add_argument("--boot-timeout", type=float, default=120.0, help="Server boot timeout in seconds.")
    parser.add_argument("--case-timeout", type=float, default=20.0, help="Per-case wall-clock timeout in seconds.")
    parser.add_argument("--map", default="dota", help="Map name to load (default: dota).")
    parser.add_argument("--limit", type=int, default=0, help="Optional cap on number of scenarios to execute (0 = all).")
    parser.add_argument(
        "--dota-shift", default="0,0",
        help="Diagnostic: move every scenario by DX,DY on Dota's map (e.g. off blocked terrain); "
             "the terrain then differs from bota's, so a shifted run is evidence, not a verdict.",
    )
    args = parser.parse_args(argv)

    try:
        shift_x, shift_y = (float(v) for v in args.dota_shift.split(","))
    except ValueError:
        print(f"error: --dota-shift wants DX,DY, got {args.dota_shift!r}", file=sys.stderr)
        return 2
    work_dir = Path(args.work_dir).resolve()
    home_dir = Path(args.home_dir).resolve() if args.home_dir else (work_dir / "home")
    mirror_game = work_dir / "mirror" / "game"
    run_dir = work_dir / "runs" / f"run_{int(time.time())}"

    if args.dota_game_dir:
        steam_so = Path(args.steamclient_so).resolve() if args.steamclient_so else None
        prepare_mirror(Path(args.dota_game_dir).resolve(), mirror_game, home_dir, steam_so)
    elif not (mirror_game / "bin" / "linuxsteamrt64" / "dota2").exists():
        print("error: --dota-game-dir is required when mirror is not yet prepared", file=sys.stderr)
        return 2

    lua_cases, unsupported = discover_inputs(args.scenarios)
    if args.limit > 0:
        lua_cases = lua_cases[: args.limit]
    bota_map = load_bota_results(args.bota_results or None)

    all_case_reports: list[dict[str, Any]] = []
    total_wall = 0.0
    batch_size = max(1, args.batch_size)

    for b_idx, start in enumerate(range(0, len(lua_cases), batch_size), start=1):
        chunk = lua_cases[start : start + batch_size]
        res_map, asserts_map, caps_map, elapsed = run_dota_batch(
            mirror_game,
            home_dir,
            run_dir,
            b_idx,
            chunk,
            game_port=args.port,
            netcon_port=args.netcon_port,
            timescale=args.timescale,
            boot_timeout=args.boot_timeout,
            case_timeout=args.case_timeout,
            map_name=args.map,
            shift=(shift_x, shift_y),
        )
        total_wall += elapsed

        for name, lua_path in chunk:
            res = res_map.get(name)
            dota_asserts = asserts_map.get(name, [])
            dota_caps = caps_map.get(name, [])
            bota_res = bota_map.get(name)

            if res is None:
                all_case_reports.append({
                    "scenario": name,
                    "lua_path": str(lua_path),
                    "status": "error",
                    "error": "missing ORACLE_CASE_RESULT (server exited or timed out)",
                    "assertions": dota_asserts,
                    "captures": dota_caps,
                    "diffs": [],
                })
                continue

            err = case_error(res, dota_asserts)
            prop_diffs = (
                compare_captures(bota_res.get("captures", []), dota_caps)
                if bota_res is not None
                else []
            )
            raw_reads = scenario_raw_reads(lua_path)
            status, failed_asserts, xfail_asserts, xpass_asserts = classify_case_outcome(
                res, dota_asserts, prop_diffs, raw_reads
            )

            case_entry: dict[str, Any] = {
                "scenario": name,
                "lua_path": str(lua_path),
                "status": status,
                "error": err,
                "ticks": res.get("ticks", 0),
                "assertions_total": res.get("assertions_total", len(dota_asserts)),
                "assertions_passed": res.get("assertions_passed", len(dota_asserts) - len(failed_asserts) - len(xfail_asserts)),
                "assertions_failed": res.get("assertions_failed", len(failed_asserts)),
                "assertions_xfail": res.get("assertions_xfail", len(xfail_asserts)),
                "assertions_xpass": res.get("assertions_xpass", len(xpass_asserts)),
                "failed_assertions": failed_asserts,
                "xfail_assertions": xfail_asserts,
                "xpass_assertions": xpass_asserts,
                "captures": dota_caps,
                "diffs": prop_diffs,
                "raw_reads": raw_reads,
                # False: the step thinker thought after the units, the case's timing may be a tick off.
                "think_order_ok": res.get("think_order_ok", True),
            }
            if res.get("expected_dota_bug"):
                case_entry["expected_dota_bug"] = res["expected_dota_bug"]
            all_case_reports.append(case_entry)

    counts = {
        "pass": sum(1 for r in all_case_reports if r["status"] == "pass"),
        "xfail": sum(1 for r in all_case_reports if r["status"] == "xfail"),
        "xpass": sum(1 for r in all_case_reports if r["status"] == "xpass"),
        "partial": sum(1 for r in all_case_reports if r["status"] == "partial"),
        "mismatch": sum(1 for r in all_case_reports if r["status"] == "mismatch"),
        "error": sum(1 for r in all_case_reports if r["status"] == "error"),
        "unsupported": len(unsupported),
    }
    executed = len(all_case_reports)
    spm = (executed / total_wall * 60.0) if total_wall > 0 else 0.0
    summary = {
        "dota_build": "7.42a (build 6997)",
        "executed": executed,
        "counts": counts,
        "wall_secs": round(total_wall, 3),
        "scenarios_per_min": round(spm, 2),
        "timescale": args.timescale,
        "dota_shift": [shift_x, shift_y],
        "batch_size": batch_size,
        "run_dir": str(run_dir),
        "cases": all_case_reports,
        "unsupported_cases": unsupported,
    }

    out_path = Path(args.out_json)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(summary, indent=2), encoding="utf-8")

    print(
        f"vscript_oracle: executed={executed} pass={counts['pass']} xfail={counts['xfail']} "
        f"xpass={counts['xpass']} partial={counts['partial']} mismatch={counts['mismatch']} "
        f"error={counts['error']} unsupported={counts['unsupported']} "
        f"wall={total_wall:.2f}s throughput={spm:.1f} scenarios/min -> {out_path}"
    )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except ValueError as error:
        sys.exit(f"vscript_oracle: {error}")
