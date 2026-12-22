"""Unit tests for tools/pins.py, with cargo and the pack fetcher replaced by stand-ins that write down how they were called."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
CARGO = r"""#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
arguments = sys.argv[1:]
seen = {key: value for key, value in os.environ.items() if key.startswith(("DOTAOSS_COVERAGE_", "DOTAOSS_WORKSHOP_"))}
pin = "COVERAGE" if "coverage_determinism" in arguments else "WORKSHOP"
token = os.environ.get(f"DOTAOSS_{pin}_RECORD_TOKEN")
with open(os.environ["PINS_TRACE"], "a") as trace:
    trace.write(json.dumps({"arguments": arguments, "environment": seen, "token": bool(token and Path(token).is_file())}) + "\n")
if token:
    Path(token).unlink()
said = os.environ.get("PINS_SAYS")
recorded = os.environ.get(f"DOTAOSS_{pin}_RECORD_PIN") == "1"
ticks = os.environ.get("DOTAOSS_WORKSHOP_VERIFY_TICKS")
usual = f"WORKSHOP-PREFIX-VERIFIED {ticks} 0x1122334455667788" if ticks else f"{pin}-PIN{'S' if pin == 'COVERAGE' else ''}-{'RECORDED' if recorded else 'VERIFIED'} 0x1122334455667788"
print("test the_pin ... ok")
print(said if said is not None else usual)
sys.exit(int(os.environ.get("PINS_STATUS", "0")))
"""
LEAKED = {
    "coverage": {
        "DOTAOSS_COVERAGE_PIN": "heroes_00", "DOTAOSS_COVERAGE_DUMP_TICK": "10", "DOTAOSS_COVERAGE_STOP_AFTER_DUMP": "1",
        "DOTAOSS_COVERAGE_RECORD_PIN": "1", "DOTAOSS_COVERAGE_RECORD_TOKEN": "/tmp/leaked", "DOTAOSS_COVERAGE_DUMP_TAPE_DIR": "/tmp/leaked",
    },
    "workshop": {
        "DOTAOSS_WORKSHOP_DUMP_TICK": "10", "DOTAOSS_WORKSHOP_STOP_AFTER_DUMP": "1", "DOTAOSS_WORKSHOP_DUMP_TAPE": "/tmp/leaked",
        "DOTAOSS_WORKSHOP_MAX_TICKS": "9", "DOTAOSS_WORKSHOP_VERIFY_TICKS": "300", "DOTAOSS_WORKSHOP_RECORD_PIN": "1",
        "DOTAOSS_WORKSHOP_RECORD_TOKEN": "/tmp/leaked",
    },
}


class Pins(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.tools = self.root / "repo/tools"
        self.tools.mkdir(parents=True)
        shutil.copy(TOOLS / "pins.py", self.tools)
        self.files = {"coverage": self.tools / "coverage_determinism_pins.json", "workshop": self.tools / "workshop_determinism_pin.json"}
        for file in self.files.values():
            file.write_text("{}\n")
        (self.tools / "bisect_workshop_determinism.py").write_text(
            "import os, sys\nopen(os.environ['PINS_FETCHED'], 'w').write(' '.join(sys.argv[1:]))\nprint('/packs/radiant')\n"
            "print('/packs/dire') if not os.environ.get('PINS_ONE_PACK') else None\n")
        (self.root / "bin").mkdir()
        (self.root / "bin/cargo").write_text(CARGO)
        (self.root / "bin/cargo").chmod(0o755)
        self.trace, self.fetched = self.root / "trace", self.root / "fetched"
        clean = {name: value for name, value in os.environ.items() if not name.startswith(("DOTAOSS_", "PINS_"))}
        self.environment = clean | {"PATH": f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}", "PINS_TRACE": str(self.trace),
                                    "PINS_FETCHED": str(self.fetched)}

    def pins(self, *arguments, **environment):
        self.trace.write_text("")
        return subprocess.run([sys.executable, str(self.tools / "pins.py"), *arguments], cwd=self.root, env=self.environment | environment,
                              capture_output=True, text=True)

    def call(self):
        """The one test the last run started."""
        call, = (json.loads(line) for line in self.trace.read_text().splitlines())
        return call

    def test_a_verification_drops_whatever_could_filter_shorten_or_record_it(self):
        expected = {
            "coverage": {"DOTAOSS_COVERAGE_PIN_FILE": str(self.files["coverage"]), "DOTAOSS_COVERAGE_VERIFY": "1"},
            "workshop": {"DOTAOSS_WORKSHOP_PIN_FILE": str(self.files["workshop"]), "DOTAOSS_WORKSHOP_PACK_RADIANT": "/packs/radiant",
                         "DOTAOSS_WORKSHOP_PACK_DIRE": "/packs/dire"},
        }
        for pin in ("coverage", "workshop"):
            with self.subTest(pin=pin):
                done = self.pins("verify", pin, **LEAKED["coverage"], **LEAKED["workshop"])
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
                self.assertEqual(done.stdout.splitlines()[-1], f"PINS-OK {pin}")
                self.assertEqual(self.call()["environment"], expected[pin])
                self.assertIn("--exact", self.call()["arguments"])
        self.assertIn("--ignored", self.call()["arguments"])

    def test_a_test_that_does_not_say_what_it_verified_fails_though_it_exits_well(self):
        for said in ("", "COVERAGE-PINS-VERIFIED", "COVERAGE-PINS-RECORDED 0x1122334455667788", "all COVERAGE-PINS-VERIFIED 0x1122334455667788"):
            with self.subTest(said=said):
                done = self.pins("verify", "coverage", PINS_SAYS=said)
                self.assertEqual(done.returncode, 1)
                self.assertIn("PINS-FAIL verify coverage: the coverage test did not say COVERAGE-PINS-VERIFIED", done.stderr)
        done = self.pins("verify", "coverage", PINS_STATUS="101")
        self.assertEqual(done.returncode, 1)
        self.assertIn("the coverage test failed (exit status 101)", done.stderr)
        self.assertNotIn("PINS-OK", done.stdout)

    def test_a_prefix_must_be_said_to_be_that_prefix(self):
        self.assertEqual(self.pins("verify", "workshop", "--ticks", "9000").returncode, 0)
        self.assertEqual(self.call()["environment"]["DOTAOSS_WORKSHOP_VERIFY_TICKS"], "9000")
        for said in ("WORKSHOP-PIN-VERIFIED 0x1122334455667788", "WORKSHOP-PREFIX-VERIFIED 300 0x1122334455667788"):
            done = self.pins("verify", "workshop", "--ticks", "9000", PINS_SAYS=said)
            self.assertEqual(done.returncode, 1, said)
        self.assertEqual(self.pins("verify", "workshop", PINS_SAYS="WORKSHOP-PREFIX-VERIFIED 9000 0x1122334455667788").returncode, 1)

    def test_a_recording_has_a_token_of_its_own_and_never_says_ok(self):
        for pin in ("coverage", "workshop"):
            with self.subTest(pin=pin):
                done = self.pins("record", pin, **LEAKED[pin])
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
                self.assertEqual(done.stdout.splitlines()[-1], f"PINS-RECORDED {pin}")
                self.assertNotIn("PINS-OK", done.stdout)
                call = self.call()
                self.assertTrue(call["token"])
                self.assertEqual(call["environment"][f"DOTAOSS_{pin.upper()}_RECORD_PIN"], "1")
                self.assertNotEqual(call["environment"][f"DOTAOSS_{pin.upper()}_RECORD_TOKEN"], "/tmp/leaked")
                self.assertFalse({name for name in call["environment"] if name.endswith(("_VERIFY", "_DUMP_TICK", "_STOP_AFTER_DUMP", "_MAX_TICKS", "COVERAGE_PIN"))})

    def test_a_horizon_is_named_on_the_command_line_alone(self):
        self.assertEqual(self.pins("record", "workshop", "--max-ticks", "600").returncode, 0)
        self.assertEqual(self.call()["environment"]["DOTAOSS_WORKSHOP_MAX_TICKS"], "600")
        for wrong in (("verify", "coverage", "--ticks", "300"), ("record", "workshop", "--ticks", "300"), ("verify", "workshop", "--max-ticks", "300")):
            self.assertEqual(self.pins(*wrong).returncode, 2, wrong)

    def test_a_custom_pin_is_told_and_its_path_is_the_callers(self):
        (self.root / "mine.json").write_text("{}\n")
        done = self.pins("verify", "coverage", DOTAOSS_COVERAGE_PIN_FILE="mine.json", DOTAOSS_COVERAGE_TAPE_DIR="tapes")
        self.assertEqual(done.stdout.splitlines()[-1], "PINS-OK coverage (custom pin)")
        self.assertEqual(self.call()["environment"], {
            "DOTAOSS_COVERAGE_PIN_FILE": str(self.root / "mine.json"), "DOTAOSS_COVERAGE_TAPE_DIR": str(self.root / "tapes"), "DOTAOSS_COVERAGE_VERIFY": "1"})
        self.assertIn("no pin", self.pins("verify", "coverage", DOTAOSS_COVERAGE_PIN_FILE="missing.json").stderr)

    def test_the_packs_are_fetched_at_the_pins_commits_and_checked_unless_recorded(self):
        self.pins("verify", "workshop", DOTAOSS_WORKSHOP_CACHE_DIR="cache", DOTAOSS_WORKSHOP_GIT_CACHE="mirror")
        self.assertEqual(self.fetched.read_text(), f"fetch --pin {self.files['workshop']} --cache-dir {self.root}/cache --format lines --git-cache {self.root}/mirror")
        self.pins("record", "workshop")
        self.assertTrue(self.fetched.read_text().endswith(" --no-verify-digest"))
        done = self.pins("verify", "workshop", PINS_ONE_PACK="1")
        self.assertEqual(done.returncode, 1)
        self.assertIn("workshop-fetch (exit status 0, 1 packs)", done.stderr)
        self.assertEqual(self.trace.read_text(), "")


if __name__ == "__main__":
    unittest.main()
