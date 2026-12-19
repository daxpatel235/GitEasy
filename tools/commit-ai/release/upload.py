"""Publish GitEasy Commit to Hugging Face: both GGUF models, the LoRA adapters
and the model card, in one commit.

    hf auth login                                   # once, with a *write* token
    python release/upload.py                        # private repo (default)
    python release/upload.py --public               # only after review

Every GGUF is checked against the SHA-256 the export printed before anything is
sent, and the app pins the same hashes, so what is published is exactly what was
benchmarked.
"""

from __future__ import annotations

import argparse
import hashlib
import os
from pathlib import Path

from huggingface_hub import CommitOperationAdd, HfApi

HERE = Path(__file__).resolve().parent
WORK = HERE.parent / "work"

# What goes where in the repo, and the hash each GGUF must have.
FILES = [
    (WORK / "export/r2-coder-1.5b/model-q4_k_m.gguf", "GitEasy-Commit-1.5B-Q4_K_M.gguf",
     "eb6e815076e18fed52e904e0b7214f6744e3608b201034f785291b5387676b25"),
    (WORK / "export/r2-coder-0.5b/model-q4_k_m.gguf", "GitEasy-Commit-0.5B-Q4_K_M.gguf",
     "44a21a460f01aec406f2049d9c5b48d10b19d8c278a984f578bee335fbeacb14"),
    (WORK / "adapters/r2-coder-1.5b/adapter_config.json", "adapters/1.5b/adapter_config.json", None),
    (WORK / "adapters/r2-coder-1.5b/adapter_model.safetensors", "adapters/1.5b/adapter_model.safetensors", None),
    (WORK / "adapters/r2-coder-0.5b/adapter_config.json", "adapters/0.5b/adapter_config.json", None),
    (WORK / "adapters/r2-coder-0.5b/adapter_model.safetensors", "adapters/0.5b/adapter_model.safetensors", None),
    (HERE / "README.md", "README.md", None),
]


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--repo", default="daxpatel235/GitEasy-Commit")
    parser.add_argument("--public", action="store_true", help="create or switch the repo to public")
    parser.add_argument("--dry-run", action="store_true", help="check everything, upload nothing")
    args = parser.parse_args()

    # A stale HF_TOKEN in the environment would override `hf auth login`.
    if os.environ.get("HF_TOKEN") and os.environ.get("GITEASY_USE_ENV_TOKEN") != "1":
        os.environ.pop("HF_TOKEN")

    operations = []
    for local, remote, expected in FILES:
        if not local.exists():
            raise SystemExit(f"missing: {local}")
        size = local.stat().st_size
        if expected:
            actual = sha256(local)
            if actual != expected:
                raise SystemExit(f"{local.name}: sha256 {actual} is not the benchmarked {expected}")
            print(f"ok  {remote:<45} {size / 2**30:5.2f} GiB  sha256 verified")
        else:
            print(f"ok  {remote:<45} {size / 2**20:8.1f} MiB")
        operations.append(CommitOperationAdd(path_in_repo=remote, path_or_fileobj=str(local)))

    if args.dry_run:
        print("\ndry run: nothing uploaded")
        return

    api = HfApi()
    user = api.whoami()["name"]
    print(f"\nsigned in as {user}")
    api.create_repo(args.repo, repo_type="model", private=not args.public, exist_ok=True)
    api.update_repo_settings(args.repo, private=not args.public)
    print(f"repo {args.repo} ({'public' if args.public else 'private'}); uploading...")

    commit = api.create_commit(
        repo_id=args.repo,
        operations=operations,
        commit_message="GitEasy Commit v1.0: 1.5B and 0.5B GGUF, LoRA adapters, model card",
    )
    print(f"\ndone: {commit.commit_url}")
    for _, remote, expected in FILES:
        if expected:
            print(f"  https://huggingface.co/{args.repo}/resolve/main/{remote}")


if __name__ == "__main__":
    main()
