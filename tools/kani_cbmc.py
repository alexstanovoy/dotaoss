"""What tools/kani.py puts in the place of `cbmc` for Kani to call: CBMC itself, admitted when its memory fits.

Kani starts as many harnesses at once as it is told to and knows nothing of their size. Each CBMC waits here until what it
is known to take fits beside those that run, the largest first. Then it runs under a limit of CPU time, which unlike a
wall-clock timeout means the same on a busy machine. What it prints goes on to Kani unchanged, with a copy kept beside its
exit status and the memory it took.
"""

import contextlib
import ctypes
import fcntl
import json
import os
from pathlib import Path
import resource
import signal
import subprocess
import sys
import time

PR_SET_PDEATHSIG = 1
LOOK_AGAIN_SECONDS = 0.25


def started(pid: int) -> str | None:
    """When process `pid` started, or none if it is gone: a number may be another process's by now."""
    try:
        return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[19]
    except (OSError, IndexError):
        return None


def available_memory_mb() -> int:
    """The memory that is free now: the machine's, within the limits of the control groups this process is in."""
    free = next(int(line.split()[1]) // 1024 for line in Path("/proc/meminfo").read_text().splitlines() if line.startswith("MemAvailable:"))
    with contextlib.suppress(OSError, ValueError, IndexError):
        group = Path("/sys/fs/cgroup") / Path("/proc/self/cgroup").read_text().splitlines()[0].split(":", 2)[2].lstrip("/")
        while group != Path("/sys/fs/cgroup"):
            limit = (group / "memory.max").read_text().strip()
            if limit != "max":
                free = min(free, (int(limit) - int((group / "memory.current").read_text())) // 2**20)
            group = group.parent
    return free


def taken_mb(pid: int) -> int:
    """What the CBMC that process `pid` runs holds already."""
    taken = 0
    with contextlib.suppress(OSError, ValueError):
        for child in Path(f"/proc/{pid}/task/{pid}/children").read_text().split():
            with contextlib.suppress(OSError, ValueError):
                status = Path(f"/proc/{child}/status").read_text()
                taken += next((int(line.split()[1]) // 1024 for line in status.splitlines() if line.startswith("VmRSS:")), 0)
    return taken


def may_start(mine: dict, others: list[dict], free_mb: int) -> bool:
    """Whether the process `mine` fits now, beside what those that run may still come to take: something always runs, and a
    larger one that fits as well goes first."""
    running = [each for each in others if each["running"]]
    room = free_mb * 9 // 10 - sum(max(0, each["memory_mb"] - each["taken_mb"]) for each in running)

    def fits(each: dict) -> bool:
        return not running or each["memory_mb"] <= room

    waiting = [each for each in others if not each["running"]]
    return fits(mine) and not any(fits(each) and (each["memory_mb"], -each["pid"]) > (mine["memory_mb"], -mine["pid"]) for each in waiting)


def admitted(ledger: Path, memory_mb: int) -> None:
    """Returns once this process may take `memory_mb`; it holds them until it ends."""
    mine = {"pid": os.getpid(), "started": started(os.getpid()), "memory_mb": memory_mb, "running": False}
    while not mine["running"]:
        with open(ledger, "a+") as file:
            fcntl.flock(file, fcntl.LOCK_EX)
            file.seek(0)
            known = json.loads(file.read() or "[]")
            others = [each for each in known if each["pid"] != mine["pid"] and started(each["pid"]) == each["started"]]
            mine["running"] = may_start(mine, [each | {"taken_mb": taken_mb(each["pid"])} for each in others], available_memory_mb())
            file.seek(0)
            file.truncate()
            json.dump([*others, mine], file)
        if not mine["running"]:
            time.sleep(LOOK_AGAIN_SECONDS)


def main() -> int:
    plan = json.loads(Path(os.environ["DOTAOSS_CBMC_PLAN"]).read_text())
    command = [plan["cbmc"], *sys.argv[1:]]
    arguments = " ".join(sys.argv[1:])
    memory_mb = next((size for program, size in plan["memory_mb"].items() if program in arguments), None)
    if memory_mb is None:  # not a proof: `cbmc --version`
        os.execv(command[0], command)
    admitted(Path(plan["ledger"]), memory_mb)

    def of_the_child() -> None:
        ctypes.CDLL(None).prctl(PR_SET_PDEATHSIG, signal.SIGKILL)  # Kani kills this process at a timeout: CBMC goes too
        resource.setrlimit(resource.RLIMIT_CPU, (plan["cpu_seconds"], plan["cpu_seconds"] + 5))

    kept = Path(plan["output"]) / str(os.getpid())
    with open(kept.with_suffix(".output"), "wb") as copy:
        child = subprocess.Popen(command, stdout=subprocess.PIPE, preexec_fn=of_the_child)
        while chunk := child.stdout.read1(1 << 16):
            copy.write(chunk)
            sys.stdout.buffer.write(chunk)
            sys.stdout.buffer.flush()
        status = child.wait()
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    record = {"arguments": arguments, "status": status, "memory_mb": usage.ru_maxrss // 1024, "cpu_seconds": round(usage.ru_utime + usage.ru_stime, 1)}
    kept.with_suffix(".json").write_text(json.dumps(record))
    if status < 0:
        os.kill(os.getpid(), signal.SIGKILL if status == -signal.SIGXCPU else -status)
    return status


if __name__ == "__main__":
    sys.exit(main())
