import subprocess
import sys
import unittest
from unittest.mock import patch

import port_check


class PortCheckTest(unittest.TestCase):
    def test_runs_every_check_with_nightly_fmt(self):
        with patch.object(sys, "argv", ["port_check.py"]), \
                patch.object(port_check, "run") as run:
            self.assertEqual(port_check.main(), 0)
        commands = [args.args for args in run.call_args_list]
        self.assertEqual(commands, [
            (sys.executable, "-m", "unittest", "discover", "-s", "scripts", "-p", "test_*.py"),
            ("cargo", "+nightly", "fmt", "--all", "--check"),
            ("cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"),
            *(("cargo", "check", "--locked", "-p", "php2rs-compatibility-tools",
               "--features", feature) for feature in port_check.FEATURES),
            ("cargo", "clippy", "--locked", "--workspace", "--all-targets", "--all-features",
             "--", "-D", "warnings"),
            ("cargo", "test", "--locked", "--workspace", "--all-features", "--no-fail-fast"),
        ])

    def test_failures_do_not_stop_later_checks(self):
        error = subprocess.CalledProcessError(1, "x")
        with patch.object(sys, "argv", ["port_check.py"]), \
                patch.object(port_check, "run", side_effect=error) as run:
            self.assertEqual(port_check.main(), 1)
        self.assertEqual(run.call_count, 5 + len(port_check.FEATURES))


if __name__ == "__main__":
    unittest.main()
