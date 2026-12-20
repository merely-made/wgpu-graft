#!/usr/bin/env python3


from __future__ import annotations

import os
import re
import subprocess
import sys

SERVO = "https://github.com/servo/servo.git"

BRANCH = re.compile(r"^refs/heads/(release/v(\d+(?:\.\d+)*))$")
TAG = re.compile(r"^refs/tags/v(\d+(?:\.\d+)*)$")


def version(text: str) -> tuple[int, ...]:
    return tuple(int(part) for part in text.split("."))


def main() -> int:
    listing = subprocess.run(
        ["git", "ls-remote", "--heads", "--tags", SERVO],
        capture_output=True,
        text=True,
        check=True,
    ).stdout

    branches: dict[tuple[int, ...], str] = {}
    upstream = ""
    tags: list[tuple[int, ...]] = []

    for line in listing.splitlines():
        sha, _, ref = line.partition("\t")
        ref = ref.strip()
        if ref.endswith("^{}"):
            continue
        if ref == "refs/heads/main":
            upstream = sha
        elif match := BRANCH.match(ref):
            branches[version(match.group(2))] = match.group(1)
        elif match := TAG.match(ref):
            tags.append(version(match.group(1)))

    if not branches:
        print("error: no release/vX.Y branches found upstream", file=sys.stderr)
        return 1

    newest = max(branches)
    shipped = [line for line in branches if any(tag[: len(line)] == line for tag in tags)]
    if not shipped:
        print("error: no release branch has a matching tag", file=sys.stderr)
        return 1
    released = max(shipped)

    out = [
        f"released={branches[released]}",
        f"newest={branches[newest]}",
        f"upstream={upstream}",
    ]
    for line in out:
        print(line)

    if path := os.environ.get("GITHUB_OUTPUT"):
        with open(path, "a", encoding="utf-8") as handle:
            handle.write("\n".join(out) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
