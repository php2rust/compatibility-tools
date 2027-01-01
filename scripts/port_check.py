#!/usr/bin/env python3
"""The port check: every gate a change must pass, in one command.

Standard library only; Windows and Linux; runs from any directory and
needs nothing outside this repository. It runs the script tests,
`cargo +nightly fmt --all --check` (rustfmt.toml has nightly-only
options), clippy with and without `--all-features` (`-D warnings`) and
the tests with `--all-features`. Every check runs even after a failure;
the failures are listed at the end and the exit status is non-zero if
any failed. Recording vectors from PHP (`scripts/record.sh`) needs Docker
and is not part of the check.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import shlex
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]

# rustfmt.toml's unstable options need a nightly rustfmt.
FMT_TOOLCHAIN = "nightly"

# The features of php2rs-compatibility-tools, one for each module.
FEATURES = ("value", "vectors", "regex", "regex-pcre2", "hash", "date", "intl", "intl-format",
            "dom", "dom-html", "embedded-files", "curl", "http-stream", "runtime", "test-support")


def run(*args: str) -> None:
    print("+", shlex.join(args), flush=True)
    started = time.perf_counter()
    try:
        subprocess.run(args, cwd=ROOT, check=True)
    finally:
        print(f"  elapsed: {time.perf_counter() - started:.2f}s", flush=True)


def run_checks(commands: list[tuple[str, ...]]) -> int:
    """Run every command; report all failures at the end."""
    failed = []
    for command in commands:
        try:
            run(*command)
        except (subprocess.CalledProcessError, OSError) as error:
            failed.append(shlex.join(command))
            print(error, file=sys.stderr)
    if failed:
        print("Failed checks: " + "; ".join(failed), file=sys.stderr)
    return int(bool(failed))


def commands() -> list[tuple[str, ...]]:
    return [
        (sys.executable, "-m", "unittest", "discover", "-s", "scripts", "-p", "test_*.py"),
        ("cargo", f"+{FMT_TOOLCHAIN}", "fmt", "--all", "--check"),
        ("cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"),
        # Each module builds without the others' features.
        *(("cargo", "check", "--locked", "-p", "php2rs-compatibility-tools", "--features", feature)
          for feature in FEATURES),
        ("cargo", "clippy", "--locked", "--workspace", "--all-targets", "--all-features",
         "--", "-D", "warnings"),
        ("cargo", "test", "--locked", "--workspace", "--all-features", "--no-fail-fast"),
    ]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    return run_checks(commands())


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode or 1)
    except OSError as error:
        sys.exit(str(error))
