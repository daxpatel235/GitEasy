#!/usr/bin/env python3
"""
Strict checks for a release, so a mistake stops it before anything is built
or uploaded.

Two modes:

  check_release.py --tag v1.2.0
      Before building. Every place the version is written agrees with the
      tag; the changelog and the in-app notes have an entry for it; no
      temporary test code is left in. Run it locally before pushing a tag:
      it reads only the working folder.

  check_release.py --assets release.json --version 1.2.0
      After every platform has built. Every installer for every platform is
      on the release, so nobody finds their download missing.

Exits non-zero, with one line per problem, if anything is wrong.
Standard library only, and Python 3.8+ (the Ubuntu 22.04 runner has 3.10,
so no tomllib: the two TOML files are read with a pattern instead).
"""

import argparse
import json
import os
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]

# Every installer the release must carry, per platform. `{v}` is the version.
INSTALLERS = {
    "Windows x64": ["GitEasy_{v}_x64-setup.exe", "GitEasy_{v}_x64_en-US.msi"],
    "Windows ARM": ["GitEasy_{v}_arm64-setup.exe"],
    "macOS Apple silicon": ["GitEasy_{v}_aarch64.dmg"],
    "macOS Intel": ["GitEasy_{v}_x64.dmg"],
    "Linux x64": [
        "GitEasy_{v}_amd64.AppImage",
        "GitEasy_{v}_amd64.deb",
        "GitEasy-{v}-1.x86_64.rpm",
    ],
    "Linux ARM": [
        "GitEasy_{v}_aarch64.AppImage",
        "GitEasy_{v}_arm64.deb",
        "GitEasy-{v}-1.aarch64.rpm",
    ],
}

# Left in by hand while testing; never part of a release.
TEMPORARY_MARKERS = ["TEMP-TEST", "TEMP: delete"]


def read(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def versions_written() -> dict:
    """Every place the app's version is written, and what it says there."""
    found = {}

    found["src-tauri/tauri.conf.json"] = json.loads(read("src-tauri/tauri.conf.json")).get("version")
    found["package.json"] = json.loads(read("package.json")).get("version")

    lock = json.loads(read("package-lock.json"))
    found["package-lock.json"] = lock.get("version")
    found["package-lock.json (packages)"] = lock.get("packages", {}).get("", {}).get("version")

    # The first `version =` in Cargo.toml is the [package] one.
    cargo = re.search(r'^\[package\][^\[]*?^version\s*=\s*"([^"]+)"', read("src-tauri/Cargo.toml"), re.M | re.S)
    found["src-tauri/Cargo.toml"] = cargo.group(1) if cargo else None

    cargo_lock = re.search(r'^name = "giteasy"\nversion = "([^"]+)"', read("src-tauri/Cargo.lock"), re.M)
    found["src-tauri/Cargo.lock"] = cargo_lock.group(1) if cargo_lock else None

    return found


def check_source(tag: str) -> list:
    problems = []

    match = re.fullmatch(r"v(\d+\.\d+\.\d+)", tag)
    if not match:
        return [f"Tag {tag} is not of the form vMAJOR.MINOR.PATCH"]
    version = match.group(1)

    for where, written in versions_written().items():
        if written != version:
            problems.append(f"{where} says {written!r}, the tag says {version}")

    # The newest changelog entry is this version, with a date.
    heading = re.search(r"^## (\S+) — (\d{4}-\d{2}-\d{2})\s*$", read("CHANGELOG.md"), re.M)
    if not heading:
        problems.append("CHANGELOG.md has no '## X.Y.Z — YYYY-MM-DD' heading")
    elif heading.group(1) != version:
        problems.append(f"CHANGELOG.md's newest entry is {heading.group(1)}, not {version}")

    # The first entry of the in-app notes is this version, so people who
    # update are told what changed.
    note = re.search(r'version:\s*"([^"]+)"', read("src/data/releaseNotes.ts"))
    if not note:
        problems.append("src/data/releaseNotes.ts has no version entry")
    elif note.group(1) != version:
        problems.append(f"src/data/releaseNotes.ts's newest entry is {note.group(1)}, not {version}")

    for folder in ["src", "src-tauri/src", "src-tauri/examples"]:
        for path in sorted((ROOT / folder).rglob("*")):
            if path.suffix not in {".rs", ".ts", ".tsx"} or not path.is_file():
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            for marker in TEMPORARY_MARKERS:
                if marker in text:
                    problems.append(f"{path.relative_to(ROOT).as_posix()} still has temporary code ({marker})")

    return problems


def check_assets(release_file: str, version: str) -> list:
    release = json.loads(pathlib.Path(release_file).read_text(encoding="utf-8"))
    names = {asset["name"] for asset in release.get("assets", [])}
    problems = []
    for platform, files in INSTALLERS.items():
        for pattern in files:
            name = pattern.format(v=version)
            if name not in names:
                problems.append(f"{platform}: {name} is missing from the release")
    return problems


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tag", help="the release tag, e.g. v1.2.0")
    parser.add_argument("--assets", help="a release's JSON from the GitHub API")
    parser.add_argument("--version", help="the version, with --assets")
    args = parser.parse_args()

    if args.assets:
        if not args.version:
            parser.error("--assets needs --version")
        problems = check_assets(args.assets, args.version)
        passed = f"Every installer for {args.version} is on the release ({sum(map(len, INSTALLERS.values()))} files, 6 platforms)."
    elif args.tag:
        problems = check_source(args.tag)
        passed = f"{args.tag}: versions, changelog and in-app notes agree; no temporary code."
    else:
        parser.error("give --tag, or --assets with --version")

    for problem in problems:
        print(f"::error::{problem}" if "GITHUB_ACTIONS" in os.environ else f"FAIL  {problem}")
    if problems:
        return 1
    print(passed)
    return 0


if __name__ == "__main__":
    sys.exit(main())
