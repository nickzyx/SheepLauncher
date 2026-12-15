#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Validate and summarize the human-editable parity checklist."""
from collections import Counter
from datetime import date
from pathlib import Path
import fcntl
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
FEATURES = ROOT / "qa/features"
PRISM = "2dc9d80eb8054303bc6b96161897448997ab1511"
IMPLEMENTATIONS = ("Present", "Partial", "Different", "Missing", "Unavailable")
OUTCOMES = ("Passed", "Failed", "Blocked")
HEADER = "| ID | Behavior | Prism | Sheep | Implementation | Verification |"


def rows():
    for file in sorted(FEATURES.glob("*.md")):
        lines = file.read_text().splitlines()
        if len(lines) < 5 or lines[2] != HEADER:
            raise ValueError(f"{file.name}: missing feature table")
        for number, line in enumerate(lines[4:], 5):
            if not line.strip():
                continue
            fields = [part.strip() for part in line.split("|")[1:-1]]
            if len(fields) != 6 or not all(fields):
                raise ValueError(f"{file.name}:{number}: expected six nonempty fields")
            yield file, number, fields


def validate():
    from scenarios import CASES
    upstream = set(subprocess.check_output(
        ["git", "ls-tree", "-r", "--name-only", PRISM, "launcher"], cwd=ROOT, text=True
    ).splitlines())
    ids = set()
    cases = {case.id for case in CASES}
    mapped = set()
    errors = []
    stats = {}
    for file, line, (key, _, prism, sheep, state, result) in rows():
        where = f"{file.name}:{line}"
        if not re.fullmatch(re.escape(file.stem) + r"\.[a-z][a-z0-9_]*", key) or key in ids:
            errors.append(f"{where} invalid or duplicate ID {key}")
        ids.add(key)
        if state not in IMPLEMENTATIONS:
            errors.append(f"{where} invalid implementation {state}")
        outcome, _, stamp = result.partition(" ")
        if result != "Not run":
            if key not in cases:
                errors.append(f"{where} recorded outcome has no linked scenario")
            try:
                if outcome not in OUTCOMES or date.fromisoformat(stamp) > date.today():
                    raise ValueError
            except ValueError:
                errors.append(f"{where} invalid verification {result}")
        counts = stats.setdefault(file.stem, Counter())
        counts[state] += 1
        counts[outcome if result != "Not run" else "Not run"] += 1
        for source, reference in [(prism, True), (sheep, False)]:
            paths = re.findall(r"`([^`]+)`", source)
            if not paths and not source.startswith("—"):
                errors.append(f"{where} missing source or explicit dash")
            for path in paths:
                actual = "launcher/" + path.replace("gpui/", "minecraft-workspace/src/", 1)
                if reference:
                    mapped.add(str(Path(actual).with_suffix("")))
                if not (actual in upstream if reference else (ROOT / actual).is_file()):
                    errors.append(f"{where} unknown source {path}")
    for form in sorted(path for path in upstream if path.endswith(".ui")):
        if form[:-3] not in mapped:
            errors.append(f"Unmapped Qt form {form}")
    if len(cases) != len(CASES):
        errors.append("Duplicate scenario ID")
    for key in sorted(cases - ids):
        errors.append(f"No checklist entry for {key}")
    if errors:
        raise ValueError("\n".join(errors))
    return stats


def update(key, outcome):
    """Change only the selected row, keeping previous results for unrelated cases."""
    if outcome not in OUTCOMES:
        raise ValueError(outcome)
    # Replacing the table changes its inode. Lock a stable sibling for the
    # whole read-modify-replace so concurrent runs keep each other's rows.
    with (FEATURES / ".checklist.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        _update_row(key, outcome)


def _update_row(key, outcome):
    file = FEATURES / (key.split(".")[0] + ".md")
    text = file.read_text()
    pattern = rf"(?m)^(\| {re.escape(key)} \|.*\| )[^|\n]+ \|$"
    new, count = re.subn(pattern, rf"\g<1>{outcome} {date.today().isoformat()} |", text)
    if count != 1:
        raise ValueError(f"Expected one checklist entry for {key}, found {count}")
    if text != new:
        # An interrupted write must never truncate the rest of the inventory.
        with tempfile.TemporaryDirectory(dir=file.parent) as directory:
            replacement = Path(directory) / file.name
            replacement.write_text(new)
            replacement.replace(file)


if __name__ == "__main__":
    stats = validate()
    print(f"{'Area':22}", *(f"{name:>11}" for name in (*IMPLEMENTATIONS, *OUTCOMES, "Not run")))
    for area, counts in [*stats.items(), ("Total", sum(stats.values(), Counter()))]:
        print(f"{area:22}", *(f"{counts[name]:11}" for name in (*IMPLEMENTATIONS, *OUTCOMES, "Not run")))
