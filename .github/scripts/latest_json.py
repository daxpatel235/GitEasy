#!/usr/bin/env python3
"""
Write latest.json, the file every installed GitEasy reads to find updates,
from the signatures the release builds uploaded.

The platform builds run in parallel, so none of them writes latest.json (two
jobs editing one file at once can silently drop a platform). Each build
uploads its installers and a `.sig` file beside every updater artefact; this
script turns those into latest.json once, after all of them have finished.

It writes the same shape tauri-action did for 1.0.2: a `<os>-<arch>-<kind>`
entry for every signed artefact, plus a plain `<os>-<arch>` entry pointing at
the default one. The macOS `.app.tar.gz` bundles are addressed on the
standing `updates` pre-release, where the workflow moves them, so the release
page itself lists only installers.

Besides latest.json it writes two plans for the workflow to carry out:
  move.txt    `<asset name> <new name>`: macOS bundles to copy to `updates`
  delete.txt  asset names to remove from the release once latest.json is up

Usage:
  latest_json.py --release release.json --sigs DIR --repo OWNER/NAME
                 --tag v1.1.0 --version 1.1.0 [--out DIR]
                 [--require darwin-aarch64,...] [--pub-date ISO]
"""

import argparse
import datetime
import json
import pathlib
import re
import sys

INSTALLERS = (".exe", ".msi", ".dmg", ".AppImage", ".deb", ".rpm")

# Updater artefact suffix -> (kind, os). Order matters: "-setup.exe" before
# any plainer match.
KINDS = [
    (".app.tar.gz", "app", "darwin"),
    (".AppImage", "appimage", "linux"),
    (".deb", "deb", "linux"),
    (".rpm", "rpm", "linux"),
    (".msi", "msi", "windows"),
    ("-setup.exe", "nsis", "windows"),
]

# What the plain `<os>-<arch>` entry points at, first available wins. The
# same choice tauri-action made for 1.0.2 (MSI before NSIS on Windows); the
# updater asks for its own `-<kind>` entry first anyway.
DEFAULT_KIND = {"darwin": ["app"], "linux": ["appimage"], "windows": ["msi", "nsis"]}

# Every platform the release builds. A missing one means a build did not
# upload its signature, and latest.json would quietly leave those users
# without updates: fail instead.
REQUIRED = [
    "darwin-aarch64",
    "darwin-x86_64",
    "linux-x86_64",
    "linux-aarch64",
    "windows-x86_64",
    "windows-aarch64",
]

UPDATES_TAG = "updates"


def arch_of(name: str):
    lower = name.lower()
    if re.search(r"aarch64|arm64", lower):
        return "aarch64"
    if re.search(r"x86_64|amd64|x64", lower):
        return "x86_64"
    return None


def kind_of(name: str):
    for suffix, kind, os_name in KINDS:
        if name.endswith(suffix):
            return kind, os_name
    return None, None


def build(release, sig_dir, repo, tag, version, required, pub_date):
    base = f"https://github.com/{repo}/releases/download"
    names = [a["name"] for a in release["assets"]]
    platforms = {}
    moves = []
    problems = []

    for sig in sorted(n for n in names if n.endswith(".sig")):
        target = sig[: -len(".sig")]
        kind, os_name = kind_of(target)
        arch = arch_of(target)
        if kind is None or arch is None:
            problems.append(f"cannot tell the platform of {sig}")
            continue
        if target not in names:
            problems.append(f"{sig} is on the release but {target} is not")
            continue

        signature = (pathlib.Path(sig_dir) / sig).read_text(encoding="utf-8")
        if kind == "app":
            moved = f"{version}_{target}"
            moves.append((target, moved))
            url = f"{base}/{UPDATES_TAG}/{moved}"
        else:
            url = f"{base}/{tag}/{target}"

        key = f"{os_name}-{arch}-{kind}"
        if key in platforms:
            problems.append(f"two artefacts for {key}")
        platforms[key] = {"signature": signature, "url": url}

    for os_name, kinds in DEFAULT_KIND.items():
        for arch in ("aarch64", "x86_64"):
            for kind in kinds:
                entry = platforms.get(f"{os_name}-{arch}-{kind}")
                if entry:
                    platforms[f"{os_name}-{arch}"] = dict(entry)
                    break

    for key in required:
        if key not in platforms:
            problems.append(f"no signed update for {key}")

    latest = {
        "version": version,
        "notes": release.get("body") or "",
        "pub_date": pub_date,
        "platforms": dict(sorted(platforms.items())),
    }

    keep = set(n for n in names if n.endswith(INSTALLERS)) | {"latest.json"}
    delete = [n for n in names if n not in keep]
    return latest, moves, delete, problems


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--release", required=True, help="the release as GitHub's API returns it (JSON file)")
    parser.add_argument("--sigs", required=True, help="folder holding the downloaded .sig assets")
    parser.add_argument("--repo", required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--out", default=".")
    parser.add_argument("--require", default=",".join(REQUIRED))
    parser.add_argument("--pub-date", default=None)
    args = parser.parse_args()

    release = json.loads(pathlib.Path(args.release).read_text(encoding="utf-8"))
    pub_date = args.pub_date or datetime.datetime.now(datetime.timezone.utc).strftime(
        "%Y-%m-%dT%H:%M:%S.%f"
    )[:-3] + "Z"
    required = [r for r in args.require.split(",") if r]

    latest, moves, delete, problems = build(
        release, args.sigs, args.repo, args.tag, args.version, required, pub_date
    )
    if problems:
        for p in problems:
            print(f"error: {p}", file=sys.stderr)
        sys.exit(1)

    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "latest.json").write_text(json.dumps(latest, indent=2) + "\n", encoding="utf-8")
    (out / "move.txt").write_text("".join(f"{a} {b}\n" for a, b in moves), encoding="utf-8")
    (out / "delete.txt").write_text("".join(f"{n}\n" for n in delete), encoding="utf-8")

    for key, entry in latest["platforms"].items():
        print(f"{key:24} {entry['url']}")
    print(f"move to {UPDATES_TAG}: {len(moves)}, remove from the release: {len(delete)}")


if __name__ == "__main__":
    main()
