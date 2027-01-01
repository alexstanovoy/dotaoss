"""Unit tests for tools/build_pgo.sh, with cargo, the compiler and llvm-profdata replaced by stand-ins that write down how they were called."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
# Every stand-in, and every program that the one for cargo builds: each is named by its path.
STAND_IN = r"""#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
name, arguments = Path(sys.argv[0]).name, sys.argv[1:]
if name == "rustc":
    print("host: sample-host" if arguments == ["-vV"] else os.environ["PGO_SYSROOT"])
    sys.exit(0)
with open(os.environ["PGO_TRACE"], "a") as trace:
    trace.write(json.dumps({"name": name, "arguments": arguments, "flags": os.environ.get("RUSTFLAGS", ""), "directory": os.getcwd(),
                            "profiles": os.environ.get("LLVM_PROFILE_FILE", "")}) + "\n")
if os.environ.get("PGO_FAILS") and os.environ["PGO_FAILS"] in " ".join([name, *arguments]):
    sys.exit(f"{name}: told to fail")
if name == "cargo":
    release = Path(os.environ["CARGO_TARGET_DIR"]) / "release"
    built = {"--bin": "{}", "--example": "examples/{}", "--bench": "deps/{}-0123456789abcdef"}
    for option, value in zip(arguments, arguments[1:]):
        if option in built and arguments[0] != "test":
            program = release / built[option].format(value)
            program.parent.mkdir(parents=True, exist_ok=True)
            program.write_text(Path(sys.argv[0]).read_text() + f"# {os.environ['RUSTFLAGS']}\n")
            program.chmod(0o755)
            if option == "--bench":
                print(json.dumps({"reason": "compiler-artifact", "target": {"name": value}, "executable": str(program)}, separators=(",", ":")))
                print(f"   Compiling {value}", file=sys.stderr)
    if os.environ.get("PGO_FAILS_AFTER") and os.environ["PGO_FAILS_AFTER"] in os.environ.get("RUSTFLAGS", ""):
        sys.exit(f"{name}: failed after emitting bench artifact")
elif name == "llvm-profdata":
    Path(arguments[2]).write_text("".join(sorted(Path(raw).read_text() for raw in arguments[3:])))
elif os.environ.get("LLVM_PROFILE_FILE"):
    Path(os.environ["LLVM_PROFILE_FILE"].replace("%m-%p", str(os.getpid()))).write_text(" ".join([name, *arguments]) + "\n")
"""
BENCH = "sohai_vs_sohai-0123456789abcdef"
DUMMY = "dummy-0123456789abcdef"
TOLD = "--message-format=json-render-diagnostics"


class BuildPgo(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.repo, self.work, self.trace = self.root / "repo", self.root / "work", self.root / "trace"
        (self.repo / "tools").mkdir(parents=True)
        shutil.copy(TOOLS / "build_pgo.sh", self.repo / "tools")
        (self.repo / ".gitignore").write_text("target/\n")
        for sibling in ("heatel", "luagee"):
            (self.root / sibling).mkdir()
        for program in ("bin/cargo", "bin/rustc", "sysroot/lib/rustlib/sample-host/bin/llvm-profdata"):
            (self.root / program).parent.mkdir(parents=True, exist_ok=True)
            (self.root / program).write_text(STAND_IN)
            (self.root / program).chmod(0o755)
        clean = {name: value for name, value in os.environ.items() if not name.startswith(("PGO_", "GIT_", "CARGO_", "DOTAOSS_")) and name not in ("HEAVY", "RUSTFLAGS", "BASE_FLAGS")}
        self.environment = clean | {
            "PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}", "PGO_WORK": str(self.work), "PGO_TRACE": str(self.trace),
            "PGO_SYSROOT": str(self.root / "sysroot"), "GIT_CONFIG_GLOBAL": os.devnull,
        }
        self.git("init", "-q")
        self.git("add", ".")
        self.git("commit", "-qm", "base")

    def git(self, *arguments):
        command = ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *arguments]
        return subprocess.run(command, cwd=self.repo, env=self.environment, check=True, capture_output=True, text=True).stdout.strip()

    def pgo(self, *arguments, status=0, **environment):
        """What the script says on its standard output."""
        self.trace.write_text("")
        done = subprocess.run(["bash", str(self.repo / "tools/build_pgo.sh"), *arguments], cwd=self.root, env=self.environment | environment, capture_output=True, text=True)
        self.assertEqual(done.returncode, status, done.stdout + done.stderr)
        self.told = done.stderr
        return done.stdout

    def calls(self):
        return [json.loads(line) for line in self.trace.read_text().splitlines()]

    def commands(self):
        return [" ".join([call["name"], *call["arguments"]]) for call in self.calls()]

    def test_lua_is_trained_on_the_start_of_one_match_and_built_again_with_its_profile(self):
        self.pgo("build", "lua")
        work = self.work / "lua"
        builds = f"cargo build --release -p dotaoss_lua --features native --bin dotaoss_lua --bench sohai_vs_sohai {TOLD}"
        (profile,) = (work / "out").glob("*.profdata")
        self.assertEqual(profile.read_text(), f"{BENCH} --bench --seeds 2 --max-ticks 4000\n")
        instrumented, training, merge, optimised = self.calls()
        commands = self.commands()
        self.assertEqual((commands[0], commands[1], commands[3]), (builds, f"{BENCH} --bench --seeds 2 --max-ticks 4000", builds))
        self.assertEqual(merge["name"], "llvm-profdata")
        self.assertEqual(instrumented["flags"], f"-C target-cpu=native -Cprofile-generate={work}/prof")
        self.assertEqual(training["profiles"], f"{work}/prof/%m-%p.profraw")
        self.assertIn(f"-Cprofile-use={profile} ", optimised["flags"])
        self.assertEqual((instrumented["profiles"], optimised["profiles"]), ("", ""))
        for name in ("sohai_vs_sohai", "dotaoss_lua"):
            self.assertIn(f"-Cprofile-use={profile} ", (work / "out" / name).read_text())
            self.assertFalse((work / "out" / f"{name}-base").exists())

    def test_lua_is_verified_by_a_whole_pinned_match_that_it_was_not_trained_on(self):
        self.pgo("build", "lua")
        self.assertEqual(self.pgo("verify", "lua").splitlines()[-1], "IDENTICAL")
        self.assertEqual(self.commands(), ["sohai_vs_sohai --bench --seeds 1 --verify"])
        self.assertNotIn("IDENTICAL", self.pgo("verify", "lua", status=1, PGO_FAILS="--verify"))

    def test_the_baseline_has_no_profile(self):
        self.pgo("build", "lua", PGO_BASELINE="1")
        self.assertEqual(self.calls()[-1]["flags"], "-C target-cpu=native")
        for name in ("sohai_vs_sohai-base", "dotaoss_lua-base"):
            self.assertNotIn("-Cprofile", (self.work / "lua/out" / name).read_text().splitlines()[-1])

    def test_a_failure_ends_the_build_before_another_is_made_with_half_a_profile(self):
        for fails, calls in (("cargo build", 1), ("--max-ticks 4000", 2), ("llvm-profdata merge", 3)):
            with self.subTest(fails=fails):
                self.pgo("build", "lua", status=1, PGO_FAILS=fails)
                self.assertEqual(len(self.calls()), calls)
                self.assertFalse((self.work / "lua/out/sohai_vs_sohai").exists())

    def test_a_late_cargo_failure_after_emitting_the_bench_still_fails_the_build(self):
        # First make a valid PGO build so stale out/dotaoss_lua exists.
        self.pgo("build", "lua")
        first_out = (self.work / "lua/out/dotaoss_lua").read_text()
        # Late failure during PGO build must exit 1 and not announce a finished build.
        out = self.pgo("build", "lua", status=1, PGO_FAILS_AFTER="-Cprofile-use=")
        self.assertNotIn("built ", out)
        self.assertEqual((self.work / "lua/out/dotaoss_lua").read_text(), first_out)
        # Late failure during instrumented build must exit 1 before training runs.
        out = self.pgo("build", "lua", status=1, PGO_FAILS_AFTER="-Cprofile-generate=")
        self.assertNotIn("built ", out)
        self.assertEqual(len(self.calls()), 1)

    def test_stale_sibling_symlinks_are_refreshed(self):
        src = self.work / "lua/src"
        src.mkdir(parents=True)
        (src / "luagee").symlink_to(self.root / "nonexistent-luagee")
        self.pgo("build", "lua")
        self.assertEqual((src / "luagee").resolve(), self.root / "luagee")

    def test_a_training_leaves_out_the_profiles_of_the_one_before(self):
        for _ in range(2):
            self.pgo("build", "lua")
        for profile in (self.work / "lua/out").glob("*.profdata"):
            self.assertEqual(len(profile.read_text().splitlines()), 1)

    def test_the_server_is_what_is_built_unless_another_target_is_named(self):
        head = self.git("rev-parse", "HEAD")
        bench = f"cargo bench --profile release -p dotaoss_world --features bench --bench dummy --no-run {TOLD}"
        for arguments in (("build",), ("build", "server"), ("build", head), ("build", "server", head)):
            with self.subTest(arguments=arguments):
                self.assertIn(f"built {self.work}/out (commit {head}, ", self.pgo(*arguments))
                commands = [command for command in self.commands() if not command.startswith("llvm-profdata")]
                self.assertEqual(commands, [
                    "cargo build --release -p dotaoss_server --example local_match", bench, f"{DUMMY} --bench --profile-time 6 tick_loop",
                    f"{DUMMY} --bench --profile-time 12 match/map2_skirmish", f"{DUMMY} --bench --profile-time 4 micro", "local_match",
                    "cargo build --release -p dotaoss_server --bin dotaoss_server", bench,
                ])
        self.assertEqual(self.pgo("verify").splitlines()[-1], "IDENTICAL")
        self.assertEqual(self.commands(), ["cargo test --release -p dotaoss_world --features testing --lib game::tests::determinism", "cargo test --release -p dotaoss_server --lib",
                                           "dummy-bench --bench --profile-time 1 tick_loop|map2_skirmish|plan"])

    def test_the_commit_is_built_apart_beside_the_same_siblings_and_leaves_the_repository_clean(self):
        older = self.git("rev-parse", "HEAD")
        self.git("commit", "--allow-empty", "-qm", "later")
        self.pgo("build", "lua", older, PGO_WORK="")
        source = self.repo / "target/pgo/lua/src"
        self.assertEqual({call["directory"] for call in self.calls()}, {str(source / "dotaoss")})
        self.assertEqual(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=source / "dotaoss", text=True).strip(), older)
        self.assertEqual({path.name: path.resolve() for path in source.iterdir() if path.is_symlink()}, {name: self.root / name for name in ("heatel", "luagee")})
        self.assertEqual(self.git("status", "--porcelain"), "")

    def test_a_log_keeps_every_stage_and_what_cargo_says_of_it(self):
        log = self.root / "log"
        with open(log, "w") as written:
            command = ["bash", str(self.repo / "tools/build_pgo.sh"), "build", "lua"]
            subprocess.run(command, cwd=self.root, env=self.environment, stdout=written, stderr=subprocess.STDOUT, check=True)
        told = [line for line in log.read_text().splitlines() if line.startswith(("==", "   Compiling", "built"))]
        self.assertEqual(told[:-1], ["== instrumented build", "   Compiling sohai_vs_sohai", "== training workloads", "== merge", "== PGO build", "   Compiling sohai_vs_sohai"])
        self.assertTrue(told[-1].startswith("built "), told)

    def test_what_it_does_not_know_is_refused(self):
        self.pgo("build", "gone", status=128)
        self.pgo("measure", "lua", status=2)
        self.assertIn("unknown command measure; usage: build_pgo.sh build [server|lua] [COMMIT]", self.told)
        self.assertEqual(self.calls(), [])


if __name__ == "__main__":
    unittest.main()
