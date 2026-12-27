#!/usr/bin/env python3
"""Batch headless Dota 7.42a VScript oracle runner and DotaOSS diff comparator.

Executes batches of 20-100+ compiled `dotaoss_testkit` VScript `.lua` scenarios inside ONE single
headless `dota2 -dedicated` session, parses `ORACLE_JSON` and `ORACLE_CASE_RESULT` records,
compares checkpoint captures against optional `DotaOSS` results, supports multi-offset `--stability`
sweeps and automatic single-case retries, and emits a structured JSON report.

All local paths are passed strictly via CLI arguments or environment variables (zero hardcoded
machine paths).
"""
from __future__ import annotations

import argparse
from collections.abc import Callable
import contextlib
import ctypes
import json
import math
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any, BinaryIO

PR_SET_PDEATHSIG = 1
WRITABLE_DIRS = {"cfg", "save", "rpt", "replays", "screenshots", "logs", "demos"}
DEFAULT_CALIBRATION_DIR = Path(__file__).resolve().parent / "oracle_calibration"

LM_TAKE_NO_DAMAGE_LUA = """lm_take_no_damage = class({})

function lm_take_no_damage:DeclareFunctions()
  return {
    MODIFIER_PROPERTY_ABSOLUTE_NO_DAMAGE_MAGICAL,
    MODIFIER_PROPERTY_ABSOLUTE_NO_DAMAGE_PHYSICAL,
    MODIFIER_PROPERTY_ABSOLUTE_NO_DAMAGE_PURE,
  }
end

function lm_take_no_damage:GetTexture()
  return "modifier_invulnerable"
end

function lm_take_no_damage:GetAbsoluteNoDamageMagical()
  return 1
end

function lm_take_no_damage:GetAbsoluteNoDamagePhysical()
  return 1
end

function lm_take_no_damage:GetAbsoluteNoDamagePure()
  return 1
end

function lm_take_no_damage:IsPurgable()
  return false
end
"""

ORACLE_DAMAGE_LISTENER_LUA = """oracle_damage_listener = class({})

function oracle_damage_listener:IsHidden()
  return true
end

function oracle_damage_listener:IsPurgable()
  return false
end

function oracle_damage_listener:IsPurgeException()
  return false
end

function oracle_damage_listener:RemoveOnDeath()
  return false
end

function oracle_damage_listener:GetAttributes()
  return MODIFIER_ATTRIBUTE_PERMANENT + MODIFIER_ATTRIBUTE_IGNORE_INVULNERABLE
end

function oracle_damage_listener:DeclareFunctions()
  return {
    MODIFIER_EVENT_ON_TAKEDAMAGE,
    MODIFIER_EVENT_ON_DAMAGE_HPLOSS,
    MODIFIER_EVENT_ON_DAMAGE_HP_LOSS_SELF,
    MODIFIER_EVENT_ON_ATTACK,
    MODIFIER_EVENT_ON_ABILITY_EXECUTED,
    MODIFIER_EVENT_ON_ABILITY_FULLY_CAST,
    MODIFIER_EVENT_ON_ABILITY_END_CHANNEL,
  }
end

function oracle_damage_listener:OnTakeDamage(params)
  if _G.__oracle_on_take_damage then _G.__oracle_on_take_damage(params) end
end

function oracle_damage_listener:OnDamageHPLoss(params)
  if _G.__oracle_on_take_damage then _G.__oracle_on_take_damage(params) end
end

function oracle_damage_listener:OnDamageHPLossSelf(params)
  if _G.__oracle_on_take_damage then _G.__oracle_on_take_damage(params) end
end

function oracle_damage_listener:OnAttack(params)
  if _G.__oracle_on_attack then _G.__oracle_on_attack(params) end
end

function oracle_damage_listener:OnAbilityExecuted(params)
  if _G.__oracle_on_ability_executed then _G.__oracle_on_ability_executed(params) end
end

function oracle_damage_listener:OnAbilityFullyCast(params)
  if _G.__oracle_on_ability_fully_cast then _G.__oracle_on_ability_fully_cast(params) end
end

function oracle_damage_listener:OnAbilityEndChannel(params)
  if _G.__oracle_on_ability_end_channel then _G.__oracle_on_ability_end_channel(params) end
end
"""


def install_runtime_modifiers(vscripts_dir: Path) -> None:
    """Writes Lua modifiers required by compiled oracle scenarios into `scripts/vscripts/`."""
    vscripts_dir.mkdir(parents=True, exist_ok=True)
    (vscripts_dir / "lm_take_no_damage.lua").write_text(LM_TAKE_NO_DAMAGE_LUA, encoding="utf-8")
    (vscripts_dir / "oracle_damage_listener.lua").write_text(ORACLE_DAMAGE_LISTENER_LUA, encoding="utf-8")


def make_pdeathsig_preexec(sig: int = signal.SIGKILL) -> Callable[[], None] | None:
    """Returns a Linux `preexec_fn` that sends `sig` to the child if its parent exits."""
    if sys.platform != "linux":
        return None
    parent_pid = os.getpid()
    prctl = ctypes.CDLL(None).prctl

    def _set_pdeathsig() -> None:
        prctl(PR_SET_PDEATHSIG, int(sig), 0, 0, 0)
        if os.getppid() != parent_pid:
            os._exit(1)

    return _set_pdeathsig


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
    install_runtime_modifiers(vscripts)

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


def detect_dota_build(game_dir: Path) -> str:
    """Reads `ClientVersion` / `ServerVersion` (and optional `PatchVersion`) from `<game_dir>/dota/steam.inf`."""
    steam_inf = game_dir / "dota" / "steam.inf"
    try:
        text = read_limited(steam_inf, MAX_SCENARIO_BYTES).decode("utf-8", "replace")
    except (OSError, ValueError):
        return "build unknown"
    version: str | None = None
    for key in ("ClientVersion", "ServerVersion"):
        m = re.search(rf"^\s*{key}\s*=\s*(\S+)", text, re.MULTILINE)
        if m:
            version = m.group(1).strip()
            break
    patch_m = re.search(r"^\s*PatchVersion\s*=\s*(\S+)", text, re.MULTILINE)
    patch = patch_m.group(1).strip() if patch_m else None
    if version and patch:
        return f"{patch} (build {version})"
    if version:
        return f"build {version}"
    return "build unknown"


def validate_export_files(lua_path: Path, *, allow_truncated: bool = False) -> str | None:
    """Guards against truncated `.lua` or `.scenario.json` exports before launching Dota."""
    try:
        lua_text = read_limited(lua_path, MAX_SCENARIO_BYTES).decode("utf-8", "replace")
    except (OSError, ValueError) as err:
        return f"unreadable lua export: {err}"
    stripped = lua_text.strip()
    if not stripped:
        return "truncated lua export: empty file"
    if "-- Auto-generated Dota 7.42a VScript oracle scenario" in stripped:
        has_footer = stripped.endswith("-- ORACLE_EOF") or (
            "if _G.ORACLE_BATCH_MODE then" in stripped and stripped.endswith("end")
        )
        if not has_footer:
            return "truncated lua export: missing footer (-- ORACLE_EOF)"

    ir_path = lua_path.with_name(lua_path.name[: -len(".lua")] + ".scenario.json")
    if ir_path.exists():
        try:
            ir = json.loads(read_limited(ir_path, MAX_SCENARIO_BYTES))
        except (OSError, ValueError, json.JSONDecodeError) as err:
            return f"truncated scenario JSON: {err}"
        if not allow_truncated and isinstance(ir, dict) and ir.get("truncated"):
            return "truncated export: Rust test panicked mid-scenario (pass --allow-truncated for ON_FAIL RED probes)"
    return None


def stability_delays(runs: int) -> list[float]:
    """Deterministic 30 Hz tick offsets covering all three 10 Hz clock phases (`k ≡ i (mod 3)`)."""
    if runs <= 1:
        return [0.0]
    # Exact server ticks k = i + 3 * (i // 3) -> 0, 1, 2, 6, 7, 8, ...
    # Every run satisfies round(delay * 30) % 3 == i % 3, sampling all 3 phases for runs >= 3.
    return [round((i + 3 * (i // 3)) / 30.0, 6) for i in range(runs)]


def build_batch_driver_lua(
    batch_id: str,
    modules: list[tuple[str, str]] | list[tuple[str, str, int, float]],
    per_case_game_timeout: float,
    shift: tuple[float, float] = (0.0, 0.0),
) -> str:
    has_stability = any(len(item) > 2 and item[2] > 1 for item in modules)
    rows: list[str] = []
    for item in modules:
        if len(item) == 2:
            name, mod = item
            run_no, delay = 1, 0.0
        else:
            name, mod, run_no, delay = item
        target_phase = (run_no - 1) % 3
        delay_ticks = max(0, int(round(delay * 30.0)))
        extra_ticks = max(0, delay_ticks - target_phase)
        align_lua = "true" if has_stability else "false"
        rows.append(
            f'  {{ name = {json.dumps(name)}, mod = {json.dumps(mod)}, run = {run_no}, '
            f'delay = {delay:.6f}, target_phase = {target_phase}, extra_ticks = {extra_ticks}, '
            f'align_phase = {align_lua} }}'
        )
    entries = ",\n".join(rows)
    return f"""-- Auto-generated Dota 7.42a VScript batch runner ({batch_id})
_G.ORACLE_BATCH_MODE = true
_G.ORACLE_SHIFT = {{ x = {shift[0]:.1f}, y = {shift[1]:.1f} }}
local CASES = {{
{entries}
}}
local idx = 1
local total = #CASES
local active = nil
local driver = SpawnEntityFromTableSynchronous("info_target", {{targetname = "oracle_batch_driver"}})

local BATCH_BASELINE = {{}}
if Entities and Entities.First and Entities.Next then
  local e = Entities:First()
  while e ~= nil do
    if not e:IsNull() then BATCH_BASELINE[e:entindex()] = true end
    e = Entities:Next(e)
  end
end

local function driver_is_protected(e)
  if e == nil or e:IsNull() or e == driver then return true end
  local cn = e:GetClassname() or ""
  return cn == "worldent" or cn == "dota_gamerules" or cn == "dota_player_manager"
    or cn == "dota_player_controller" or cn == "player"
    or cn == "dota_data_radiant" or cn == "dota_data_dire"
    or cn == "dota_data_neutral" or cn == "dota_data_spectator"
    or cn == "dota_data_custom1" or cn == "dota_data_nonspectator"
    or cn == "ent_dota_fountain" or cn == "ent_dota_shop"
    or cn == "ent_dota_tree" or cn == "dota_fow_blocker_node"
    or string.sub(cn, 1, 17) == "info_player_start"
    or string.sub(cn, 1, 4) == "env_" or string.sub(cn, 1, 5) == "func_"
    or string.sub(cn, 1, 8) == "trigger_" or string.sub(cn, 1, 6) == "point_"
    or string.sub(cn, 1, 6) == "logic_"
end

local function emergency_cleanup()
  _G.__oracle_on_take_damage = nil
  _G.__oracle_on_attack = nil
  _G.__oracle_on_ability_executed = nil
  _G.__oracle_on_ability_fully_cast = nil
  _G.__oracle_on_ability_end_channel = nil
  if _G.__oracle_active_listeners then
    for _, lid in ipairs(_G.__oracle_active_listeners) do
      if lid ~= nil and StopListeningToGameEvent then
        pcall(StopListeningToGameEvent, lid)
      end
    end
    _G.__oracle_active_listeners = {{}}
  end
  if _G.__oracle_active_fow_viewers then
    for _, fv in ipairs(_G.__oracle_active_fow_viewers) do
      if fv ~= nil and fv[2] ~= nil and RemoveFOWViewer then
        pcall(RemoveFOWViewer, fv[1], fv[2])
      end
    end
    _G.__oracle_active_fow_viewers = {{}}
  end
  if _G.__oracle_active_stock and GameRules and GameRules.SetItemStockCount then
    for _, st in pairs(_G.__oracle_active_stock) do
      if st ~= nil then
        pcall(function() GameRules:SetItemStockCount(st.initial, st.team, st.item, -1) end)
      end
    end
    _G.__oracle_active_stock = {{}}
  end
  if Entities and Entities.FindByClassname then
    local gr = Entities:FindByClassname(nil, "dota_gamerules")
    if gr and not gr:IsNull() then gr:SetContextThink("oracle_step", nil, 0) end
  end
  if Entities and Entities.First and Entities.Next then
    local doomed = {{}}
    local e = Entities:First()
    while e ~= nil do
      if not e:IsNull() and not BATCH_BASELINE[e:entindex()] and not driver_is_protected(e) then
        doomed[#doomed + 1] = e
      end
      e = Entities:Next(e)
    end
    for i = 1, #doomed do
      if doomed[i] and not doomed[i]:IsNull() then UTIL_Remove(doomed[i]) end
    end
  end
  if _G.__oracle_team_seats and PlayerResource then
    for _, pool in pairs(_G.__oracle_team_seats) do
      for _, pid in pairs(pool) do
        if pid ~= nil and pid >= 0 then
          PlayerResource:SetGold(pid, 0, true)
          PlayerResource:SetGold(pid, 0, false)
        end
      end
    end
  end
  if GridNav and GridNav.RegrowAllTrees then GridNav:RegrowAllTrees() end
  if Convars then
    Convars:SetInt("dota_all_vision", 0)
    Convars:SetInt("dota_creeps_no_spawning", 1)
    Convars:SetInt("dota_ability_debug", 0)
    Convars:SetInt("dota_player_units_auto_attack_mode", 0)
    Convars:SetInt("dota_player_units_auto_attack_after_spell", 0)
  end
  if SendToServerConsole then
    SendToServerConsole("dota_all_vision 0")
    SendToServerConsole("dota_creeps_no_spawning 1")
    SendToServerConsole("dota_ability_debug 0")
  end
  if GameRules and GameRules.SetTimeOfDay then GameRules:SetTimeOfDay(0.25) end
end

local function emit_err(name, msg)
  local esc = tostring(msg):gsub("\\\\", "\\\\\\\\"):gsub('"', '\\\\"'):gsub("\\n", " ")
  print(string.format('ORACLE_CASE_RESULT {{"assertions_failed":0,"assertions_passed":0,"assertions_total":0,"error":"%s","passed":false,"scenario":"%s","ticks":0}}', esc, name))
end

local function finish()
  print(string.format('ORACLE_BATCH_DONE {{"batch":"%s","total":%d}}', {json.dumps(batch_id)}, total))
  UTIL_Remove(driver)
end

local next_case
local function launch_next()
  local entry = CASES[idx]
  if not entry then return true end
  idx = idx + 1
  active = entry

  -- Isolate per-case errors: clean the arena and continue to the next case instead of aborting the batch.
  local function abort(msg)
    if active ~= entry then return end
    active = nil
    driver:SetContextThink("oracle_watchdog", nil, 0)
    pcall(emergency_cleanup)
    emit_err(entry.name, msg)
    driver:SetContextThink("oracle_launch_" .. idx, next_case, 0)
  end
  local function cleaned()
    if active ~= entry then return end
    active = nil
    driver:SetContextThink("oracle_watchdog", nil, 0)
    -- Defer even a synchronous setup failure until after UTIL_Remove has taken effect.
    driver:SetContextThink("oracle_launch_" .. idx, next_case, 0)
  end

  local function start_entry()
    if active ~= entry then return end
    local gt = GameRules and GameRules.GetGameTime and GameRules:GetGameTime() or 0
    local esc_name = tostring(entry.name):gsub("\\\\", "\\\\\\\\"):gsub('"', '\\\\"')
    print(string.format('ORACLE_RUN_START {{"game_time":%.4f,"run":%d,"scenario":"%s"}}', gt, entry.run, esc_name))
    package.loaded[entry.mod] = nil
    local ok_req, mod = pcall(require, entry.mod)
    if not ok_req or type(mod) ~= "table" or type(mod.run) ~= "function" then
      abort("load failed: " .. tostring(mod))
      return
    end
    driver:SetContextThink("oracle_watchdog", function()
      abort("game-time watchdog timeout")
    end, {per_case_game_timeout:.1f})
    local ok_run, err_run = pcall(mod.run, cleaned)
    if not ok_run then abort("run failed: " .. tostring(err_run)) end
  end

  local function wait_ticks(n, fn)
    if n <= 0 then fn(); return end
    local rem = n
    driver:SetContextThink("oracle_stagger_" .. idx, function()
      if active ~= entry then return nil end
      rem = rem - 1
      if rem <= 0 then
        fn()
        return nil
      end
      return 1.0 / 30.0
    end, 1.0 / 30.0)
  end

  if entry.align_phase then
    local gt0 = GameRules and GameRules.GetGameTime and GameRules:GetGameTime() or 0
    local cur_tick = math.floor(gt0 * 30.0 + 0.5)
    local phase_delta = (entry.target_phase - (cur_tick % 3)) % 3
    wait_ticks(phase_delta + (entry.extra_ticks or 0), start_entry)
  elseif entry.delay and entry.delay > 0 then
    driver:SetContextThink("oracle_stagger_" .. idx, start_entry, entry.delay)
  else
    start_entry()
  end
end

next_case = function()
  if launch_next() then finish() end
end
driver:SetContextThink("oracle_launch_1", next_case, 0)
"""


def parse_oracle_output_runs(
    net_lines: list[str],
) -> list[dict[str, Any]]:
    """Parses sequential per-run records (supports repeated scenarios under `--stability N`)."""
    runs: list[dict[str, Any]] = []
    cur: dict[str, Any] | None = None

    for line in net_lines:
        if line.startswith("ORACLE_RUN_START "):
            payload = line[len("ORACLE_RUN_START "):].strip()
            try:
                obj = json.loads(payload)
            except json.JSONDecodeError:
                continue
            cur = {
                "scenario": str(obj.get("scenario", "")),
                "run": int(obj.get("run", 1)),
                "game_time": float(obj.get("game_time", 0.0)),
                "result": None,
                "assertions": [],
                "captures": [],
            }
            runs.append(cur)
        elif line.startswith("ORACLE_JSON "):
            payload = line[len("ORACLE_JSON "):].strip()
            try:
                obj = json.loads(payload)
            except json.JSONDecodeError:
                continue
            sc = str(obj.get("scenario", ""))
            if cur is None or cur["scenario"] != sc:
                cur = {
                    "scenario": sc,
                    "run": 1,
                    "game_time": 0.0,
                    "result": None,
                    "assertions": [],
                    "captures": [],
                }
                runs.append(cur)
            kind = obj.get("type")
            if kind == "assert":
                cur["assertions"].append(obj)
            elif kind == "capture":
                cur["captures"].append(obj)
        elif line.startswith("ORACLE_CASE_RESULT "):
            payload = line[len("ORACLE_CASE_RESULT "):].strip()
            try:
                obj = json.loads(payload)
            except json.JSONDecodeError:
                continue
            sc = str(obj.get("scenario", ""))
            if cur is None or cur["scenario"] != sc:
                cur = {
                    "scenario": sc,
                    "run": 1,
                    "game_time": 0.0,
                    "result": obj,
                    "assertions": [],
                    "captures": [],
                }
                runs.append(cur)
            elif cur["result"] is not None:
                cur["result"]["error"] = cur["result"].get("error") or "duplicate ORACLE_CASE_RESULT"
            else:
                cur["result"] = obj
    return runs


def summarize_stability(
    run_records: list[dict[str, Any]],
    *,
    expected_runs: int | None = None,
    float_tol: float = 1e-4,
) -> dict[str, Any]:
    """Summarizes assertion value ranges across `--stability N` staggered runs."""
    by_key: dict[tuple[str, str, str, str], list[dict[str, Any]]] = {}
    order: list[tuple[str, str, str, str]] = []
    for rec in run_records:
        for a in rec.get("assertions", []):
            key = (
                str(a.get("checkpoint", "")),
                str(a.get("id", "")),
                str(a.get("actor", "")),
                str(a.get("property", "")),
            )
            if key not in by_key:
                by_key[key] = []
                order.append(key)
            by_key[key].append(a)

    assertions_summary: list[dict[str, Any]] = []
    varying: list[str] = []
    complete_assertions = True
    for key in order:
        cp, aid, actor, prop = key
        entries = by_key[key]
        if len(entries) != len(run_records):
            complete_assertions = False
        vals = [str(e.get("actual", "")) for e in entries]
        outcomes = [str(e.get("outcome", "pass" if e.get("passed") else "fail")) for e in entries]
        numeric: list[float] = []
        all_numeric = bool(vals)
        for v in vals:
            try:
                numeric.append(float(v))
            except ValueError:
                all_numeric = False
                break
        if all_numeric and numeric:
            val_varies = (max(numeric) - min(numeric)) > float_tol
        else:
            val_varies = len(set(vals)) > 1
        varies = val_varies or len(set(outcomes)) > 1
        item: dict[str, Any] = {
            "checkpoint": cp,
            "id": aid,
            "actor": actor,
            "property": prop,
            "values": vals,
            "outcomes": outcomes,
            "varies": varies,
        }
        if all_numeric and numeric:
            item["min"] = min(numeric)
            item["max"] = max(numeric)
        if varies:
            varying.append(f"{cp}/{aid}:{actor}.{prop}")
        assertions_summary.append(item)

    game_times = [round(float(r.get("game_time", 0.0)), 4) for r in run_records]
    start_phases = [int(round(gt * 30.0)) % 3 for gt in game_times]
    runs_ok = bool(run_records) and (expected_runs is None or len(run_records) == expected_runs)
    has_all_results = bool(run_records) and all(isinstance(r.get("result"), dict) for r in run_records)
    run_statuses: list[str] = []
    run_errors: list[str | None] = []
    for r in run_records:
        res_obj = r.get("result")
        asserts = r.get("assertions", [])
        if isinstance(res_obj, dict):
            st = classify_case_outcome(res_obj, asserts, [], [])[0]
            err_msg = case_error(res_obj, asserts)
        else:
            st = "error"
            err_msg = "missing ORACLE_CASE_RESULT"
        run_statuses.append(st)
        run_errors.append(err_msg)
    all_passed = has_all_results and all(bool(r["result"].get("passed")) for r in run_records)
    consistent_status = (
        run_statuses[0]
        if runs_ok and has_all_results and len(set(run_statuses)) == 1
        else None
    )
    same_error = len(set(run_errors)) == 1
    stable = (
        runs_ok
        and has_all_results
        and complete_assertions
        and consistent_status is not None
        and (consistent_status != "error" or same_error)
        and len(varying) == 0
    )

    out: dict[str, Any] = {
        "runs": len(run_records),
        "game_times": game_times,
        "start_phases": start_phases,
        "phases_covered": sorted(set(start_phases)),
        "all_passed": all_passed,
        "run_statuses": run_statuses,
        "consistent_status": consistent_status,
        "stable": stable,
        "varying_assertions": varying,
        "assertions": assertions_summary,
    }
    if expected_runs is not None:
        out["expected_runs"] = expected_runs
    return out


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
    stability_runs: int = 1,
    runs_out: list[dict[str, Any]] | None = None,
) -> tuple[dict[str, dict[str, Any]], dict[str, list[dict[str, Any]]], dict[str, list[dict[str, Any]]], float]:
    vscripts_dir = mirror_game / "dota" / "scripts" / "vscripts"
    install_runtime_modifiers(vscripts_dir)
    batch_tag = f"oracle_batch_{batch_idx:03d}"
    batch_dir = vscripts_dir / batch_tag
    if batch_dir.exists():
        shutil.rmtree(batch_dir)
    batch_dir.mkdir(parents=True, exist_ok=True)

    delays = stability_delays(max(1, stability_runs))
    modules: list[tuple[str, str, int, float]] = []
    for i, (name, lua_path) in enumerate(cases, start=1):
        mod_file = f"case_{i:04d}"
        shutil.copy2(lua_path, batch_dir / f"{mod_file}.lua")
        for run_no, delay in enumerate(delays, start=1):
            modules.append((name, f"{batch_tag}/{mod_file}", run_no, delay))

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
        preexec_fn=make_pdeathsig_preexec(),
    )
    console: NetConsole | None = None
    try:
        console = NetConsole(process, log_path, nport)
        if not console.wait(r"LoopActivateAllSystems done|Server is hibernating|Host_NewGame|S:Gamerules", boot_timeout):
            return {}, {}, {}, time.monotonic() - t0
        if not console.connect(timeout=30.0):
            return {}, {}, {}, time.monotonic() - t0

        console.send("dota_creeps_no_spawning 1")
        console.send("dota_all_vision 0")
        console.send("dota_dev forcegamestart")
        if not console.wait(r"DOTA_GAMERULES_STATE_GAME_IN_PROGRESS", boot_timeout, source="net"):
            return {}, {}, {}, time.monotonic() - t0
        console.send(f"host_timescale {timescale:.2f}")
        console.send("echo ORACLE_READY")
        if not console.wait(r"^ORACLE_READY$", boot_timeout, source="net"):
            return {}, {}, {}, time.monotonic() - t0
        console.send(f"script_reload_code {driver_name}")

        batch_deadline = max(30.0, len(modules) * case_timeout)
        console.wait(r"ORACLE_BATCH_DONE", batch_deadline, source="net")
        elapsed = time.monotonic() - t0
        lines = console.net_lines()
        if runs_out is not None:
            runs_out.extend(parse_oracle_output_runs(lines))
        res, asserts, caps = parse_oracle_output(lines)
        return res, asserts, caps, elapsed
    finally:
        try:
            if console is not None:
                try:
                    console.send("quit")
                except Exception:
                    pass
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                with contextlib.suppress(ProcessLookupError):
                    process.kill()
                process.wait(timeout=5)
            except BaseException:
                with contextlib.suppress(ProcessLookupError):
                    process.kill()
                with contextlib.suppress(subprocess.TimeoutExpired):
                    process.wait(timeout=5)
                raise
        finally:
            if console is not None:
                console.close()


HP_ROUNDING = 1
MANA_ROUNDING = 1.0
FLOAT_EPS = 0.001
RATE_EPS = 0.01
POS_EPS = 1.0
ATTACK_DAMAGE_ROUNDING = 1
DAMAGE_TOTAL_ROUNDING = 1


def compare_captures(
    dotaoss_caps: list[dict[str, Any]],
    dota_caps: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    diffs: list[dict[str, Any]] = []
    dota_by_cp = {str(c.get("checkpoint", c.get("label", ""))): c for c in dota_caps}
    for bcp in dotaoss_caps:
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
                    "dotaoss_value": str(ba.get("alive")), "dota_value": str(da.get("alive")),
                })
                continue
            if not ba.get("alive"):
                continue
            # Rounding only: DotaOSS keeps whole points, Dota truncates its fractions.
            hp_tol = HP_ROUNDING
            if abs(int(ba["hp"]) - int(da["hp"])) > hp_tol:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "hp",
                    "dotaoss_value": str(ba["hp"]), "dota_value": str(da["hp"]),
                })
            if "max_hp" in ba and "max_hp" in da and abs(int(ba["max_hp"]) - int(da["max_hp"])) > hp_tol:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "max_hp",
                    "dotaoss_value": str(ba["max_hp"]), "dota_value": str(da["max_hp"]),
                })
            mp_tol = MANA_ROUNDING
            if float(ba.get("max_mana", 0)) > 0 and abs(float(ba["mana"]) - float(da["mana"])) > mp_tol:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "mana",
                    "dotaoss_value": f"{float(ba['mana']):.1f}", "dota_value": f"{float(da['mana']):.1f}",
                })
            if isinstance(ba.get("pos"), dict) and isinstance(da.get("pos"), dict):
                bx, by = float(ba["pos"].get("x", 0.0)), float(ba["pos"].get("y", 0.0))
                dx, dy = float(da["pos"].get("x", 0.0)), float(da["pos"].get("y", 0.0))
                if math.hypot(bx - dx, by - dy) > POS_EPS:
                    diffs.append({
                        "checkpoint": label, "actor": name, "property": "pos",
                        "dotaoss_value": f"({bx:.2f}, {by:.2f})",
                        "dota_value": f"({dx:.2f}, {dy:.2f})",
                    })
            if abs(float(ba["armor"]) - float(da["armor"])) > FLOAT_EPS:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "armor",
                    "dotaoss_value": f"{float(ba['armor']):.2f}", "dota_value": f"{float(da['armor']):.2f}",
                })
            if (
                "magic_resist" in ba
                and "magic_resist" in da
                and abs(float(ba["magic_resist"]) - float(da["magic_resist"])) > FLOAT_EPS
            ):
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "magic_resist",
                    "dotaoss_value": f"{float(ba['magic_resist']):.3f}",
                    "dota_value": f"{float(da['magic_resist']):.3f}",
                })
            if abs(float(ba["move_speed"]) - float(da["move_speed"])) > RATE_EPS:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "move_speed",
                    "dotaoss_value": f"{float(ba['move_speed']):.1f}", "dota_value": f"{float(da['move_speed']):.1f}",
                })
            if "attack_damage_min" in ba and "attack_damage_min" in da:
                if abs(int(ba["attack_damage_min"]) - int(da["attack_damage_min"])) > ATTACK_DAMAGE_ROUNDING:
                    diffs.append({
                        "checkpoint": label, "actor": name, "property": "attack_damage_min",
                        "dotaoss_value": str(ba["attack_damage_min"]),
                        "dota_value": str(da["attack_damage_min"]),
                    })
            if "attack_damage_max" in ba and "attack_damage_max" in da:
                if abs(int(ba["attack_damage_max"]) - int(da["attack_damage_max"])) > ATTACK_DAMAGE_ROUNDING:
                    diffs.append({
                        "checkpoint": label, "actor": name, "property": "attack_damage_max",
                        "dotaoss_value": str(ba["attack_damage_max"]),
                        "dota_value": str(da["attack_damage_max"]),
                    })
            if "damage_taken_total" in ba and "damage_taken_total" in da:
                if abs(int(ba["damage_taken_total"]) - int(da["damage_taken_total"])) > DAMAGE_TOTAL_ROUNDING:
                    diffs.append({
                        "checkpoint": label, "actor": name, "property": "damage_taken_total",
                        "dotaoss_value": str(ba["damage_taken_total"]),
                        "dota_value": str(da["damage_taken_total"]),
                    })
            if "hp_loss_taken" in ba and "hp_loss_taken" in da:
                if abs(int(ba["hp_loss_taken"]) - int(da["hp_loss_taken"])) > DAMAGE_TOTAL_ROUNDING:
                    diffs.append({
                        "checkpoint": label, "actor": name, "property": "hp_loss_taken",
                        "dotaoss_value": str(ba["hp_loss_taken"]),
                        "dota_value": str(da["hp_loss_taken"]),
                    })
            if isinstance(ba.get("damage_taken_by_kind"), dict) and isinstance(da.get("damage_taken_by_kind"), dict):
                for dk in ("physical", "magical", "pure"):
                    if dk in ba["damage_taken_by_kind"] and dk in da["damage_taken_by_kind"]:
                        bv = int(ba["damage_taken_by_kind"][dk])
                        dv = int(da["damage_taken_by_kind"][dk])
                        if abs(bv - dv) > DAMAGE_TOTAL_ROUNDING:
                            diffs.append({
                                "checkpoint": label, "actor": name,
                                "property": f"damage_taken_by_kind.{dk}",
                                "dotaoss_value": str(bv),
                                "dota_value": str(dv),
                            })
            b_st = sorted(ba.get("statuses", []))
            d_st = sorted(da.get("statuses", []))
            if b_st != d_st:
                diffs.append({
                    "checkpoint": label, "actor": name, "property": "statuses",
                    "dotaoss_value": ",".join(b_st) or "none", "dota_value": ",".join(d_st) or "none",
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


def load_dotaoss_results(path: str | None) -> dict[str, dict[str, Any]]:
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
    elif xpass_asserts:
        # Surface unexpected passes loudly: raw_reads must never hide an xpass as partial.
        status = "xpass"
    elif xfail_asserts or (sc_bug and prop_diffs):
        status = "xfail"
    elif has_bug_expectation:
        status = "xpass"
    elif raw_reads or res.get("raw_read_count") or not dota_asserts or not res.get("think_order_ok", True):
        status = "partial"
    else:
        status = "pass"
    return status, unexpected_failed, xfail_asserts, xpass_asserts


def resolve_compiler_bin(explicit: str = "", repo_root: Path | None = None) -> Path:
    """Builds `dotaoss_vscript_fuzz` via Cargo so `.scenario.json` calibration always uses fresh output."""
    if explicit:
        p = Path(explicit).resolve()
        if not p.is_file():
            raise ValueError(f"--compiler-bin not found: {p}")
        return p
    root = repo_root if repo_root is not None else Path(__file__).resolve().parent.parent
    cargo_toml = root / "Cargo.toml"
    if not cargo_toml.is_file():
        raise ValueError(
            f"cannot compile .scenario.json calibration suite: no Cargo workspace at {root} and no --compiler-bin"
        )
    proc = subprocess.run(
        ["cargo", "build", "--locked", "--profile", "test-release", "--bin", "dotaoss_vscript_fuzz"],
        cwd=str(root),
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise ValueError(
            f"failed to build dotaoss_vscript_fuzz compiler (exit {proc.returncode}):\n"
            f"{proc.stderr.strip() or proc.stdout.strip()}"
        )
    built = root / "target" / "test-release" / "dotaoss_vscript_fuzz"
    if not built.is_file():
        raise ValueError(f"built compiler binary missing at {built}")
    return built


def prepare_calibration_cases(
    calibration_dir: Path,
    compiled_dir: Path,
    *,
    compiler_bin: str = "",
    repo_root: Path | None = None,
) -> tuple[list[tuple[str, Path]], list[tuple[str, Path, str]]]:
    """Prepares calibration cases, compiling `.scenario.json` inputs through `compile_to_vscript`."""
    scenario_jsons = sorted(calibration_dir.glob("*.scenario.json"))
    if scenario_jsons:
        if compiled_dir.exists():
            shutil.rmtree(compiled_dir)
        compiled_dir.mkdir(parents=True, exist_ok=True)
        bin_path = resolve_compiler_bin(compiler_bin, repo_root=repo_root)
        proc = subprocess.run(
            [str(bin_path), "compile", str(calibration_dir), str(compiled_dir)],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            raise ValueError(
                f"calibration compilation failed (exit {proc.returncode}): "
                f"{proc.stderr.strip() or proc.stdout.strip()}"
            )
        positive: list[tuple[str, Path]] = []
        negative: list[tuple[str, Path, str]] = []
        for sc_path in scenario_jsons:
            sc_obj = json.loads(read_limited(sc_path, MAX_SCENARIO_BYTES))
            sc_name = str(sc_obj["name"])
            lua_path = compiled_dir / f"{sc_name}.lua"
            if not lua_path.is_file():
                # Fall back to matching stem if filename differs from scenario name.
                alt = compiled_dir / (sc_path.name[: -len(".scenario.json")] + ".lua")
                if alt.is_file():
                    lua_path = alt
                else:
                    raise ValueError(
                        f"calibration scenario {sc_path.name} failed to compile to {lua_path.name}"
                    )
            source = str(sc_obj.get("source") or "")
            if source.startswith("expect_error:"):
                negative.append((sc_name, lua_path, source[len("expect_error:"):].strip()))
            else:
                positive.append((sc_name, lua_path))
        return positive, negative

    cal_cases, _ = discover_inputs([str(calibration_dir)])
    return cal_cases, []


def run_calibration_preflight(
    calibration_dir: Path,
    mirror_game: Path,
    home_dir: Path,
    run_dir: Path,
    *,
    batch_idx: int,
    game_port: int,
    netcon_port: int,
    boot_timeout: float,
    case_timeout: float,
    map_name: str,
    compiler_bin: str = "",
    check_isolation: bool = False,
    iso_mirror_game: Path | None = None,
) -> tuple[bool, dict[str, Any], float]:
    """Runs all oracle calibration cases at 1x timescale and verifies 100% pass.

    When `calibration_dir` contains `.scenario.json` files, compiles every case directly through
    `compile_to_vscript` (`dotaoss_vscript_fuzz compile`) before launching Dota. Negative-contract
    cases (`"source": "expect_error:<substr>"`) must error with `<substr>`. When `check_isolation`
    is True, also runs the final positive case standalone and verifies identical assertion values
    against the batched run.
    """
    try:
        pos_cases, neg_cases = prepare_calibration_cases(
            calibration_dir,
            run_dir / "calibration_compiled",
            compiler_bin=compiler_bin,
        )
    except ValueError as err:
        return False, {"passed": 0, "total": 0, "ok": False, "error": str(err), "cases": []}, 0.0

    if not pos_cases:
        return False, {
            "passed": 0, "total": 0, "ok": False,
            "error": f"no calibration scripts in {calibration_dir}", "cases": [],
        }, 0.0

    batch_cases: list[tuple[str, Path]] = list(pos_cases) + [(n, p) for n, p, _ in neg_cases]
    run_iso_parallel = (
        check_isolation
        and len(pos_cases) >= 2
        and iso_mirror_game is not None
        and game_port == 0
        and netcon_port == 0
    )
    iso_holder: dict[str, Any] = {}
    iso_thread: threading.Thread | None = None
    t_wall0 = time.monotonic()
    if run_iso_parallel:
        canary_name, canary_lua = pos_cases[-1]

        def _run_iso() -> None:
            iso_holder["res"] = run_dota_batch(
                iso_mirror_game,
                home_dir,
                run_dir,
                batch_idx + 1,
                [(canary_name, canary_lua)],
                game_port=0,
                netcon_port=0,
                timescale=1.0,
                boot_timeout=boot_timeout,
                case_timeout=case_timeout,
                map_name=map_name,
                shift=(0.0, 0.0),
                stability_runs=1,
            )

        iso_thread = threading.Thread(target=_run_iso, daemon=True)
        iso_thread.start()

    res_map, asserts_map, _caps_map, elapsed = run_dota_batch(
        mirror_game,
        home_dir,
        run_dir,
        batch_idx,
        batch_cases,
        game_port=game_port,
        netcon_port=netcon_port,
        timescale=1.0,
        boot_timeout=boot_timeout,
        case_timeout=case_timeout,
        map_name=map_name,
        shift=(0.0, 0.0),
        stability_runs=1,
    )
    if iso_thread is not None:
        iso_thread.join()
        elapsed = max(elapsed, time.monotonic() - t_wall0)
    entries: list[dict[str, Any]] = []
    passed_count = 0
    for name, lua_path in pos_cases:
        res = res_map.get(name)
        asserts = asserts_map.get(name, [])
        if res is None:
            entries.append({
                "scenario": name,
                "lua_path": str(lua_path),
                "status": "error",
                "error": "missing ORACLE_CASE_RESULT",
                "assertions": asserts,
            })
            continue
        status, failed, xf, xp = classify_case_outcome(res, asserts, [], [])
        if status == "pass":
            passed_count += 1
        entries.append({
            "scenario": name,
            "lua_path": str(lua_path),
            "status": status,
            "error": case_error(res, asserts),
            "assertions_total": len(asserts),
            "failed_assertions": failed,
            "xfail_assertions": xf,
            "xpass_assertions": xp,
        })

    neg_entries: list[dict[str, Any]] = []
    neg_ok = True
    for name, lua_path, want_err in neg_cases:
        res = res_map.get(name)
        asserts = asserts_map.get(name, [])
        err_msg = case_error(res, asserts) if res is not None else "missing ORACLE_CASE_RESULT"
        matched = (res is not None) and (err_msg is not None) and (want_err in err_msg)
        if not matched:
            neg_ok = False
        neg_entries.append({
            "scenario": name,
            "lua_path": str(lua_path),
            "status": "pass" if matched else "fail",
            "expected_error": want_err,
            "actual_error": err_msg,
        })

    isolation_report: dict[str, Any] | None = None
    iso_ok = True
    if check_isolation and len(pos_cases) >= 2 and passed_count == len(pos_cases):
        canary_name, canary_lua = pos_cases[-1]
        if "res" in iso_holder:
            iso_res_map, iso_asserts_map, _iso_caps, _iso_elapsed = iso_holder["res"]
        else:
            iso_res_map, iso_asserts_map, _iso_caps, iso_elapsed = run_dota_batch(
                mirror_game,
                home_dir,
                run_dir,
                batch_idx + 1,
                [(canary_name, canary_lua)],
                game_port=game_port,
                netcon_port=netcon_port,
                timescale=1.0,
                boot_timeout=boot_timeout,
                case_timeout=case_timeout,
                map_name=map_name,
                shift=(0.0, 0.0),
                stability_runs=1,
            )
            elapsed += iso_elapsed
        iso_res = iso_res_map.get(canary_name)
        iso_asserts = iso_asserts_map.get(canary_name, [])
        batch_asserts = asserts_map.get(canary_name, [])
        iso_status = (
            classify_case_outcome(iso_res, iso_asserts, [], [])[0]
            if iso_res is not None
            else "error"
        )
        batch_sig = [
            (a.get("checkpoint"), a.get("id"), a.get("actor"), a.get("property"), a.get("outcome"), a.get("actual"))
            for a in batch_asserts
        ]
        alone_sig = [
            (a.get("checkpoint"), a.get("id"), a.get("actor"), a.get("property"), a.get("outcome"), a.get("actual"))
            for a in iso_asserts
        ]
        iso_ok = (iso_status == "pass") and (batch_sig == alone_sig)
        isolation_report = {
            "scenario": canary_name,
            "alone_status": iso_status,
            "matches_batch": batch_sig == alone_sig,
            "ok": iso_ok,
        }

    ok = (passed_count == len(pos_cases)) and neg_ok and iso_ok
    report: dict[str, Any] = {
        "passed": passed_count,
        "total": len(pos_cases),
        "ok": ok,
        "cases": entries,
    }
    if neg_entries:
        report["negative_guards"] = neg_entries
    if isolation_report is not None:
        report["batch_vs_alone"] = isolation_report
    return ok, report, elapsed


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run compiled dotaoss_testkit VScripts in headless Dota 7.42a.")
    parser.add_argument("--dota-game-dir", default=os.environ.get("DOTAOSS_DOTA_GAME_DIR", ""), help="Path to Dota 7.42a 'game' directory.")
    parser.add_argument("--steamclient-so", default=os.environ.get("DOTAOSS_STEAMCLIENT_SO", ""), help="Optional path to steamclient.so.")
    parser.add_argument("--home-dir", default="", help="Writable HOME for Dota server (default: <work-dir>/home).")
    parser.add_argument("--work-dir", required=True, help="Writable directory for mirror and run logs.")
    parser.add_argument("--scenarios", nargs="+", default=[], help="Compiled .lua files or directories.")
    parser.add_argument("--dotaoss-results", default="", help="Optional JSON results from DotaOSS run-dotaoss.")
    parser.add_argument("--out-json", default="", help="Output path for structured JSON oracle report.")
    parser.add_argument("--batch-size", type=int, default=40, help="Scenarios per dedicated server session (default: 40).")
    parser.add_argument("--timescale", type=float, default=10.0, help="host_timescale for 30 Hz stepping (default: 10.0).")
    parser.add_argument("--port", type=int, default=0, help="Game UDP port (0 = auto free port).")
    parser.add_argument("--netcon-port", type=int, default=0, help="Netcon TCP port (0 = auto free port).")
    parser.add_argument("--boot-timeout", type=float, default=120.0, help="Server boot timeout in seconds.")
    parser.add_argument("--case-timeout", type=float, default=20.0, help="Per-case wall-clock timeout in seconds.")
    parser.add_argument("--map", default="dota", help="Map name to load (default: dota).")
    parser.add_argument("--limit", type=int, default=0, help="Optional cap on number of scenarios to execute (0 = all).")
    parser.add_argument(
        "--calibrate", action="store_true",
        help="Run the oracle calibration suite at 1x timescale and exit 0 iff every calibration case passes.",
    )
    parser.add_argument(
        "--no-calibrate", action="store_true",
        help="Skip the automatic calibration preflight before running oracle batches.",
    )
    parser.add_argument(
        "--calibration-dir", default=None,
        help="Directory containing oracle calibration .scenario.json (or .lua) cases.",
    )
    parser.add_argument(
        "--compiler-bin", default=os.environ.get("DOTAOSS_VSCRIPT_COMPILER", ""),
        help="Optional path to dotaoss_vscript_fuzz compiler binary for .scenario.json calibration.",
    )
    parser.add_argument(
        "--stability", type=int, default=1,
        help="Run each scenario N times at staggered start times in one session and report assertion value ranges.",
    )
    parser.add_argument(
        "--no-retry", action="store_true",
        help="Disable the automatic 1x batch-size-1 retry on errored batch cases.",
    )
    parser.add_argument(
        "--allow-truncated", action="store_true",
        help="Allow running DOTAOSS_EXPORT_VSCRIPT_ON_FAIL exports whose Rust test panicked mid-scenario.",
    )
    parser.add_argument(
        "--dota-shift", default="0,0",
        help="Diagnostic: move every scenario by DX,DY on Dota's map (e.g. off blocked terrain); "
             "the terrain then differs from DotaOSS's, so a shifted run is evidence, not a verdict.",
    )
    args = parser.parse_args(argv)

    if not args.calibrate and not args.scenarios:
        print("error: --scenarios is required unless --calibrate is passed", file=sys.stderr)
        return 2
    if not args.calibrate and not args.out_json:
        print("error: --out-json is required unless --calibrate is passed", file=sys.stderr)
        return 2
    if args.stability < 1:
        print(f"error: --stability must be >= 1, got {args.stability}", file=sys.stderr)
        return 2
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

    dota_build = detect_dota_build(Path(args.dota_game_dir).resolve() if args.dota_game_dir else mirror_game)
    explicit_cal_dir = args.calibration_dir is not None
    cal_dir = Path(args.calibration_dir).resolve() if explicit_cal_dir else DEFAULT_CALIBRATION_DIR
    cal_has_inputs = cal_dir.is_dir() and (
        any(cal_dir.glob("*.scenario.json")) or any(cal_dir.glob("*.lua"))
    )
    if (args.calibrate or (explicit_cal_dir and not args.no_calibrate)) and not cal_has_inputs:
        print(
            f"error: calibration directory {cal_dir} is missing or contains no calibration cases",
            file=sys.stderr,
        )
        return 2

    total_wall = 0.0
    next_batch_idx = 0
    calibration_report: dict[str, Any] | None = None

    should_calibrate = args.calibrate or (not args.no_calibrate and cal_has_inputs)
    if should_calibrate:
        iso_mirror_game: Path | None = None
        if args.calibrate and args.dota_game_dir and args.port == 0 and args.netcon_port == 0:
            iso_mirror_game = work_dir / "mirror_iso" / "game"
            steam_so = Path(args.steamclient_so).resolve() if args.steamclient_so else None
            prepare_mirror(Path(args.dota_game_dir).resolve(), iso_mirror_game, home_dir, steam_so)
        cal_ok, calibration_report, cal_elapsed = run_calibration_preflight(
            cal_dir,
            mirror_game,
            home_dir,
            run_dir,
            batch_idx=next_batch_idx,
            game_port=args.port,
            netcon_port=args.netcon_port,
            boot_timeout=args.boot_timeout,
            case_timeout=args.case_timeout,
            map_name=args.map,
            compiler_bin=args.compiler_bin,
            check_isolation=args.calibrate,
            iso_mirror_game=iso_mirror_game,
        )
        next_batch_idx += 2 if args.calibrate else 1
        total_wall += cal_elapsed
        extras: list[str] = []
        if "negative_guards" in calibration_report:
            ng = calibration_report["negative_guards"]
            ng_pass = sum(1 for x in ng if x["status"] == "pass")
            extras.append(f"guards={ng_pass}/{len(ng)}")
        if "batch_vs_alone" in calibration_report:
            extras.append(
                f"batch_vs_alone={'pass' if calibration_report['batch_vs_alone']['ok'] else 'fail'}"
            )
        extra_str = f" ({', '.join(extras)})" if extras else ""
        print(
            f"vscript_oracle calibration [{dota_build}]: "
            f"{calibration_report['passed']}/{calibration_report['total']} pass{extra_str} "
            f"wall={cal_elapsed:.2f}s"
        )
        if not cal_ok:
            if calibration_report.get("error"):
                print(f"  CALIBRATION ERROR: {calibration_report['error']}", file=sys.stderr)
            for c in calibration_report.get("cases", []):
                if c["status"] != "pass":
                    print(
                        f"  CALIBRATION FAIL [{c['status']}]: {c['scenario']} "
                        f"error={c.get('error')} failed={c.get('failed_assertions')}",
                        file=sys.stderr,
                    )
            for ng in calibration_report.get("negative_guards", []):
                if ng["status"] != "pass":
                    print(
                        f"  CALIBRATION GUARD FAIL: {ng['scenario']} "
                        f"expected_error={ng['expected_error']!r} actual_error={ng['actual_error']!r}",
                        file=sys.stderr,
                    )
            if isinstance(calibration_report.get("batch_vs_alone"), dict) and not calibration_report["batch_vs_alone"]["ok"]:
                print(
                    f"  CALIBRATION ISOLATION FAIL: {calibration_report['batch_vs_alone']}",
                    file=sys.stderr,
                )
            if args.out_json:
                out_path = Path(args.out_json)
                out_path.parent.mkdir(parents=True, exist_ok=True)
                out_path.write_text(
                    json.dumps({"dota_build": dota_build, "calibration": calibration_report}, indent=2),
                    encoding="utf-8",
                )
            return 1
        if args.calibrate and not args.scenarios:
            if args.out_json:
                out_path = Path(args.out_json)
                out_path.parent.mkdir(parents=True, exist_ok=True)
                out_path.write_text(
                    json.dumps({"dota_build": dota_build, "calibration": calibration_report}, indent=2),
                    encoding="utf-8",
                )
            return 0

    lua_cases, unsupported = discover_inputs(args.scenarios)
    if args.limit > 0:
        lua_cases = lua_cases[: args.limit]
    dotaoss_map = load_dotaoss_results(args.dotaoss_results or None)

    def build_case_entry(
        name: str,
        lua_path: Path,
        res: dict[str, Any] | None,
        dota_asserts: list[dict[str, Any]],
        dota_caps: list[dict[str, Any]],
        *,
        stability_records: list[dict[str, Any]] | None = None,
    ) -> dict[str, Any]:
        if res is None:
            entry: dict[str, Any] = {
                "scenario": name,
                "lua_path": str(lua_path),
                "status": "error",
                "error": "missing ORACLE_CASE_RESULT (server exited or timed out)",
                "assertions": dota_asserts,
                "captures": dota_caps,
                "diffs": [],
            }
            if stability_records is not None:
                entry["stability"] = summarize_stability(stability_records, expected_runs=args.stability)
            return entry

        dotaoss_res = dotaoss_map.get(name)
        err = case_error(res, dota_asserts)
        prop_diffs = (
            compare_captures(dotaoss_res.get("captures", []), dota_caps)
            if dotaoss_res is not None
            else []
        )
        raw_reads = scenario_raw_reads(lua_path)
        status, failed_asserts, xfail_asserts, xpass_asserts = classify_case_outcome(
            res, dota_asserts, prop_diffs, raw_reads
        )
        entry = {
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
            "assertions": dota_asserts,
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
            entry["expected_dota_bug"] = res["expected_dota_bug"]
        if stability_records is not None:
            entry["stability"] = summarize_stability(stability_records, expected_runs=args.stability)
        return entry

    # Guard against truncated exports before launching Dota.
    valid_cases: list[tuple[str, Path]] = []
    all_case_reports: list[dict[str, Any]] = []
    for name, lua_path in lua_cases:
        trunc_err = validate_export_files(lua_path, allow_truncated=args.allow_truncated)
        if trunc_err is not None:
            all_case_reports.append({
                "scenario": name,
                "lua_path": str(lua_path),
                "status": "error",
                "error": trunc_err,
                "assertions": [],
                "captures": [],
                "diffs": [],
            })
        else:
            valid_cases.append((name, lua_path))

    batch_size = max(1, args.batch_size)
    if next_batch_idx == 0:
        next_batch_idx = 1

    for start in range(0, len(valid_cases), batch_size):
        chunk = valid_cases[start : start + batch_size]
        run_records: list[dict[str, Any]] = []
        res_map, asserts_map, caps_map, elapsed = run_dota_batch(
            mirror_game,
            home_dir,
            run_dir,
            next_batch_idx,
            chunk,
            game_port=args.port,
            netcon_port=args.netcon_port,
            timescale=args.timescale,
            boot_timeout=args.boot_timeout,
            case_timeout=args.case_timeout,
            map_name=args.map,
            shift=(shift_x, shift_y),
            stability_runs=args.stability,
            runs_out=run_records if args.stability > 1 else None,
        )
        next_batch_idx += 1
        total_wall += elapsed

        by_sc_runs: dict[str, list[dict[str, Any]]] = {}
        for rec in run_records:
            by_sc_runs.setdefault(rec["scenario"], []).append(rec)

        chunk_entries: list[tuple[str, Path, dict[str, Any]]] = []
        for name, lua_path in chunk:
            if args.stability > 1:
                sc_runs = by_sc_runs.get(name, [])
                # Use the first run (or first failing/errored run) as the primary outcome,
                # plus full stability value-range summary across all N runs.
                primary = next((r for r in sc_runs if r["result"] is None or not r["result"].get("passed")), sc_runs[0] if sc_runs else None)
                res = primary["result"] if primary else None
                dota_asserts = primary["assertions"] if primary else []
                dota_caps = primary["captures"] if primary else []
                entry = build_case_entry(name, lua_path, res, dota_asserts, dota_caps, stability_records=sc_runs)
            else:
                entry = build_case_entry(
                    name,
                    lua_path,
                    res_map.get(name),
                    asserts_map.get(name, []),
                    caps_map.get(name, []),
                )
            chunk_entries.append((name, lua_path, entry))

        # Re-verify ANY non-error discrepancy observed at timescale > 1.0 in one batched 1x run.
        reverify_indices: list[int] = []
        if args.timescale > 1.0:
            for idx_in_chunk, (_nm, _lp, entry) in enumerate(chunk_entries):
                if entry["status"] in {"mismatch", "xpass"}:
                    reverify_indices.append(idx_in_chunk)

        if reverify_indices:
            reverify_cases = [(chunk_entries[i][0], chunk_entries[i][1]) for i in reverify_indices]
            rv_runs: list[dict[str, Any]] = []
            rv_res, rv_asserts, rv_caps, rv_elapsed = run_dota_batch(
                mirror_game,
                home_dir,
                run_dir,
                next_batch_idx,
                reverify_cases,
                game_port=args.port,
                netcon_port=args.netcon_port,
                timescale=1.0,
                boot_timeout=args.boot_timeout,
                case_timeout=args.case_timeout,
                map_name=args.map,
                shift=(shift_x, shift_y),
                stability_runs=args.stability,
                runs_out=rv_runs if args.stability > 1 else None,
            )
            next_batch_idx += 1
            total_wall += rv_elapsed
            rv_by_sc: dict[str, list[dict[str, Any]]] = {}
            for rec in rv_runs:
                rv_by_sc.setdefault(rec["scenario"], []).append(rec)
            for idx_in_chunk in reverify_indices:
                name, lua_path, old_entry = chunk_entries[idx_in_chunk]
                first_status = old_entry["status"]
                if args.stability > 1:
                    r_sc = rv_by_sc.get(name, [])
                    primary = next((r for r in r_sc if r["result"] is None or not r["result"].get("passed")), r_sc[0] if r_sc else None)
                    new_entry = build_case_entry(
                        name,
                        lua_path,
                        primary["result"] if primary else None,
                        primary["assertions"] if primary else [],
                        primary["captures"] if primary else [],
                        stability_records=r_sc,
                    )
                else:
                    new_entry = build_case_entry(
                        name,
                        lua_path,
                        rv_res.get(name),
                        rv_asserts.get(name, []),
                        rv_caps.get(name, []),
                    )
                new_entry["timescale_reverified"] = True
                new_entry["initial_timescale_status"] = first_status
                chunk_entries[idx_in_chunk] = (name, lua_path, new_entry)

        # Retry errored cases individually at batch size 1 (and 1x timescale if timescale > 1.0).
        for idx_in_chunk, (name, lua_path, entry) in enumerate(chunk_entries):
            needs_error_reverify = args.timescale > 1.0 and entry["status"] == "error" and not entry.get("timescale_reverified")
            needs_batch_retry = entry["status"] == "error" and len(chunk) > 1 and not args.no_retry
            if needs_error_reverify or needs_batch_retry:
                first_status = entry.get("initial_timescale_status") or entry["status"]
                first_error = entry.get("error")
                was_reverified = bool(entry.get("timescale_reverified"))
                retry_timescale = 1.0 if args.timescale > 1.0 else args.timescale
                retry_runs: list[dict[str, Any]] = []
                r_res, r_asserts, r_caps, r_elapsed = run_dota_batch(
                    mirror_game,
                    home_dir,
                    run_dir,
                    next_batch_idx,
                    [(name, lua_path)],
                    game_port=args.port,
                    netcon_port=args.netcon_port,
                    timescale=retry_timescale,
                    boot_timeout=args.boot_timeout,
                    case_timeout=args.case_timeout,
                    map_name=args.map,
                    shift=(shift_x, shift_y),
                    stability_runs=args.stability,
                    runs_out=retry_runs if args.stability > 1 else None,
                )
                next_batch_idx += 1
                total_wall += r_elapsed
                if args.stability > 1:
                    r_sc = [r for r in retry_runs if r["scenario"] == name]
                    primary = next((r for r in r_sc if r["result"] is None or not r["result"].get("passed")), r_sc[0] if r_sc else None)
                    entry = build_case_entry(
                        name,
                        lua_path,
                        primary["result"] if primary else None,
                        primary["assertions"] if primary else [],
                        primary["captures"] if primary else [],
                        stability_records=r_sc,
                    )
                else:
                    entry = build_case_entry(
                        name,
                        lua_path,
                        r_res.get(name),
                        r_asserts.get(name, []),
                        r_caps.get(name, []),
                    )
                if needs_batch_retry:
                    entry["retried"] = True
                    entry["first_error"] = first_error
                if needs_error_reverify or was_reverified:
                    entry["timescale_reverified"] = True
                    entry["initial_timescale_status"] = first_status
                chunk_entries[idx_in_chunk] = (name, lua_path, entry)

        for _name, _lua_path, entry in chunk_entries:
            all_case_reports.append(entry)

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
    retried_count = sum(1 for r in all_case_reports if r.get("retried"))
    timescale_reverified_count = sum(1 for r in all_case_reports if r.get("timescale_reverified"))
    spm = (executed / total_wall * 60.0) if total_wall > 0 else 0.0
    varying_cases = sum(
        1 for r in all_case_reports if isinstance(r.get("stability"), dict) and not r["stability"].get("stable", True)
    )
    summary = {
        "dota_build": dota_build,
        "executed": executed,
        "retried": retried_count,
        "timescale_reverified": timescale_reverified_count,
        "counts": counts,
        "wall_secs": round(total_wall, 3),
        "scenarios_per_min": round(spm, 2),
        "timescale": args.timescale,
        "dota_shift": [shift_x, shift_y],
        "batch_size": batch_size,
        "stability_runs": args.stability,
        "varying_cases": varying_cases,
        "run_dir": str(run_dir),
        "cases": all_case_reports,
        "unsupported_cases": unsupported,
    }
    if calibration_report is not None:
        summary["calibration"] = calibration_report

    out_path = Path(args.out_json)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(summary, indent=2), encoding="utf-8")

    if counts["xpass"] > 0:
        xpass_names = [r["scenario"] for r in all_case_reports if r["status"] == "xpass"]
        print(
            f"WARNING: XPASS ({counts['xpass']} case(s) unexpectedly passed in live Dota — "
            f"Valve bug may be fixed): {', '.join(xpass_names)}",
            file=sys.stderr,
        )

    stab_note = f" stability={args.stability} varying={varying_cases}" if args.stability > 1 else ""
    print(
        f"vscript_oracle [{dota_build}]: executed={executed} pass={counts['pass']} xfail={counts['xfail']} "
        f"xpass={counts['xpass']} partial={counts['partial']} mismatch={counts['mismatch']} "
        f"error={counts['error']} unsupported={counts['unsupported']}{stab_note} "
        f"wall={total_wall:.2f}s throughput={spm:.1f} scenarios/min -> {out_path}"
    )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except ValueError as error:
        sys.exit(f"vscript_oracle: {error}")
