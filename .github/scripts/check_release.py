#!/usr/bin/env python3
"""
Strict checks for a release, so a mistake stops it before anything is built
or uploaded.

Four modes:

  check_release.py --tag v1.2.0
      Before building. Every place the version is written agrees with the
      tag; the changelog and the in-app notes have an entry for it; no
      temporary test code is left in. Run it locally before pushing a tag:
      it reads only the working folder.

  check_release.py --bundle out --platform "Linux (ARM)" --version 1.2.0
      Right after one platform builds. Its folder holds exactly the files
      that platform must produce: installers, update bundles, signatures.

  check_release.py --files dist --version 1.2.0
      Before publishing. The folder holds exactly every platform's files.

  check_release.py --assets release.json --version 1.2.0
      After publishing the draft. Every installer is on the release.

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

# What each platform's build must produce, keyed by the build's name in
# release.yml. `{v}` is the version.
#   installers  what people download from the release page
#   updates     what the in-app updater downloads; each has a `.sig` beside it
#               (an installer can be both)
PLATFORMS = {
    "Windows": {
        "installers": ["GitEasy_{v}_x64-setup.exe", "GitEasy_{v}_x64_en-US.msi"],
        "updates": ["GitEasy_{v}_x64-setup.exe", "GitEasy_{v}_x64_en-US.msi"],
    },
    "Windows (ARM)": {
        "installers": ["GitEasy_{v}_arm64-setup.exe"],
        "updates": ["GitEasy_{v}_arm64-setup.exe"],
    },
    "macOS (Apple silicon)": {
        "installers": ["GitEasy_{v}_aarch64.dmg"],
        "updates": ["GitEasy_aarch64.app.tar.gz"],
    },
    "macOS (Intel)": {
        "installers": ["GitEasy_{v}_x64.dmg"],
        "updates": ["GitEasy_x64.app.tar.gz"],
    },
    "Linux": {
        "installers": ["GitEasy_{v}_amd64.AppImage", "GitEasy_{v}_amd64.deb", "GitEasy-{v}-1.x86_64.rpm"],
        "updates": ["GitEasy_{v}_amd64.AppImage", "GitEasy_{v}_amd64.deb", "GitEasy-{v}-1.x86_64.rpm"],
    },
    "Linux (ARM)": {
        "installers": ["GitEasy_{v}_aarch64.AppImage", "GitEasy_{v}_arm64.deb", "GitEasy-{v}-1.aarch64.rpm"],
        "updates": ["GitEasy_{v}_aarch64.AppImage", "GitEasy_{v}_arm64.deb", "GitEasy-{v}-1.aarch64.rpm"],
    },
}


def platform_files(platform: str, version: str) -> set:
    """Every file one platform's build must produce, signatures included."""
    spec = PLATFORMS[platform]
    files = {name.format(v=version) for name in spec["installers"] + spec["updates"]}
    files |= {name.format(v=version) + ".sig" for name in spec["updates"]}
    return files


def all_installers(version: str) -> list:
    return [name.format(v=version) for spec in PLATFORMS.values() for name in spec["installers"]]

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


def exact(folder: str, expected: set, what: str) -> list:
    """`folder` holds exactly `expected`, and none of it is empty."""
    path = pathlib.Path(folder)
    if not path.is_dir():
        return [f"{folder} does not exist"]
    found = {f.name for f in path.iterdir() if f.is_file()}
    problems = [f"{what}: {name} is missing" for name in sorted(expected - found)]
    problems += [f"{what}: {name} was not expected" for name in sorted(found - expected)]
    problems += [f"{what}: {f.name} is empty" for f in path.iterdir() if f.is_file() and f.stat().st_size == 0]
    return problems


def check_bundle(folder: str, platform: str, version: str) -> list:
    if platform not in PLATFORMS:
        return [f"unknown platform {platform!r}; known: {', '.join(PLATFORMS)}"]
    return exact(folder, platform_files(platform, version), platform)


def check_files(folder: str, version: str) -> list:
    expected = set()
    for platform in PLATFORMS:
        expected |= platform_files(platform, version)
    return exact(folder, expected, "release files")


def check_assets(release_file: str, version: str) -> list:
    release = json.loads(pathlib.Path(release_file).read_text(encoding="utf-8"))
    names = {asset["name"] for asset in release.get("assets", [])}
    return [f"{name} is missing from the release" for name in all_installers(version) if name not in names]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tag", help="the release tag, e.g. v1.2.0")
    parser.add_argument("--bundle", help="one platform's build output folder, with --platform")
    parser.add_argument("--platform", help="the build's name, e.g. 'Linux (ARM)'")
    parser.add_argument("--files", help="the folder holding every platform's files")
    parser.add_argument("--assets", help="a release's JSON from the GitHub API")
    parser.add_argument("--version", help="the version, with --bundle, --files or --assets")
    args = parser.parse_args()

    if (args.bundle or args.files or args.assets) and not args.version:
        parser.error("--bundle, --files and --assets need --version")

    if args.bundle:
        if not args.platform:
            parser.error("--bundle needs --platform")
        problems = check_bundle(args.bundle, args.platform, args.version)
        passed = f"{args.platform}: all {len(platform_files(args.platform, args.version))} files for {args.version} are there."
    elif args.files:
        problems = check_files(args.files, args.version)
        total = sum(len(platform_files(p, args.version)) for p in PLATFORMS)
        passed = f"All {total} files for {args.version} from all {len(PLATFORMS)} platforms are there, and nothing else."
    elif args.assets:
        problems = check_assets(args.assets, args.version)
        passed = f"Every installer for {args.version} is on the release ({len(all_installers(args.version))} files, {len(PLATFORMS)} platforms)."
    elif args.tag:
        problems = check_source(args.tag)
        passed = f"{args.tag}: versions, changelog and in-app notes agree; no temporary code."
    else:
        parser.error("give --tag, --bundle, --files or --assets")

    for problem in problems:
        print(f"::error::{problem}" if "GITHUB_ACTIONS" in os.environ else f"FAIL  {problem}")
    if problems:
        return 1
    print(passed)
    return 0


if __name__ == "__main__":
    sys.exit(main())
