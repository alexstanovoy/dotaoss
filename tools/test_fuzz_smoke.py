"""Execute the smoke runner against a local seed and a harmless harness stand-in."""

from pathlib import Path
import subprocess
import tempfile
import unittest

import fuzz_smoke


class FuzzSmoke(unittest.TestCase):
    def test_replays_the_committed_seed_and_runs_a_bounded_campaign(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = root / "sample"
            seed = root / "seeds/sample/regression"
            seed.parent.mkdir(parents=True)
            seed.write_text("reproducer")
            target.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> log\n')
            target.chmod(0o755)
            fuzz_smoke.exercise(target, root)
            replay, campaign = (root / "log").read_text().splitlines()
            self.assertIn(str(seed), replay)
            self.assertIn("-seed=1", campaign)
            self.assertIn(f"-artifact_prefix={root}/artifacts/sample/", campaign)
            self.assertTrue((root / "artifacts/sample").is_dir())
            self.assertRegex(campaign, r"-runs=[1-9][0-9]*")
            self.assertEqual(list(seed.parent.iterdir()), [seed])
            target.write_text("#!/bin/sh\nexit 1\n")
            with self.assertRaises(subprocess.CalledProcessError):
                fuzz_smoke.exercise(target, root)
