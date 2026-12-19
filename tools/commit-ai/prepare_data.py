"""Build GitEasy's commit-message dataset from CommitPackFT.

CommitPackFT (bigcode/commitpackft, MIT) is single-file commits from
permissively licensed open-source projects, already filtered for messages that
read like instructions. Each one is a file before and after, and the line a
person wrote for it -- exactly the shape of a GitEasy per-file line.

This script:

1. downloads the languages GitEasy users are likely to commit;
2. cleans the data -- drops what would teach the model bad habits: merges,
   reverts, version bumps, release notes, bot commits, issue-number-only and
   link-only messages, non-English text, messages that do not start with an
   instruction verb, and patches larger than what GitEasy shows the model;
3. builds every patch with real `git diff`, as GitEasy itself reads changes,
   including the function names git puts in hunk headers;
4. splits by repository, so no project in the test set was seen in training.

The Rust side (`commit_eval prompts`) then applies GitEasy's own line checks
and drops any human line the app would reject.

Usage:
    python prepare_data.py --out work/data
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import random
import re
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from huggingface_hub import hf_hub_download

# What GitEasy users commit most. Config formats are included: GitEasy asks the
# model about them too (only manifests and lockfiles are described from facts).
LANGS = [
    "python", "javascript", "typescript", "jsx", "java", "c#", "c++", "c", "go",
    "rust", "php", "ruby", "kotlin", "swift", "dart", "vue", "css", "scss", "html",
    "markdown", "json", "yaml", "toml", "shell", "powershell", "sql", "dockerfile",
]

# GitEasy shows the model at most this much of a diff (facts.rs,
# PROMPT_DIFF_BYTES). Anything larger would train it to describe changes it
# cannot see.
MAX_DIFF_BYTES = 2400

# GitEasy reads files up to 512 KB for the brief; source files this large are
# rare, and storing them would bloat the case files for no gain.
MAX_CONTENT_CHARS = 200_000

# The first word of a good per-file line.
IMPERATIVE = set("""
add adjust align allow append apply avoid build bump cache call catch change check
clarify clean cleanup clear close collapse combine compute configure convert copy
correct create declare decouple default define delete deprecate detect disable
display document drop emit enable enforce ensure escape exclude expand expose
extend extract fetch filter fix flatten force format generate guard handle hide
ignore implement import improve include increase inline insert introduce invert
keep let limit load lock log lower make mark match merge migrate move normalize
normalise omit open optimize optimise override parse pass patch persist prefer
prepare preserve prevent print protect provide raise read rebuild reduce refactor
refresh register reject release reload remove rename render reorder replace
report require reset resolve restore restrict restructure retry return reuse
revise rewrite rework run sanitize sanitise save scale select send separate set
show simplify skip sort specify split start stop store strip support switch sync
throw tidy toggle track treat trim tweak unify update upgrade use validate verify
wait warn wrap write
""".split())

# Words that mark a message GitEasy should not learn from.
REJECT = re.compile(
    r"(https?://|www\.|#\d+|\bgh-\d+\b|\bissue\s*\d+|@\w|\bmerge\b|\brevert|\bwip\b"
    r"|\bbump\b|\brelease\b|\bchangelog\b|\bversion\s+\d|\bv?\d+\.\d+\.\d+"
    r"|\[skip ci\]|\[ci skip\]|\bautomated\b|\bauto-generated\b|\bdependabot\b"
    r"|\brenovate\b|\bmisc\b|\bstuff\b|\bminor\b|\bsmall changes?\b|\bvarious\b|\boops\b)",
    re.IGNORECASE,
)

CONVENTIONAL = re.compile(
    r"^(feat|fix|refactor|docs|test|tests|chore|style|perf|build|ci|revert)(\([^)]*\))?!?:\s*",
    re.IGNORECASE,
)
# "[core] Add x", "api: Add x", "core/http: Add x"
TAG_PREFIX = re.compile(r"^(\[[^\]]{1,30}\]\s*|[\w./-]{1,30}:\s+)")


def clean_subject(subject: str, strict: bool) -> str | None:
    """The author's line, cleaned -- or None when the commit should be dropped.

    With labels written by a teacher (claude.ai), the author's line is only a
    hint about intent, so it only has to be English and not a merge, bump,
    release or bot commit. `strict` additionally requires it to read like a
    good per-file line on its own (instruction verb, 4-16 words), for when the
    author's line is the training target.
    """
    line = subject.strip().splitlines()[0].strip() if subject.strip() else ""
    line = CONVENTIONAL.sub("", line)
    line = TAG_PREFIX.sub("", line).strip()
    line = line.rstrip(".;: ").strip()

    if not line or REJECT.search(line):
        return None
    if sum(c.isascii() for c in line) < len(line):
        return None  # not plain English text
    words = line.split()
    if len(words) < 2 or len(line) > 160 or line.endswith("?") or line.isupper():
        return None
    if strict and (not 4 <= len(words) <= 16 or words[0].lower() not in IMPERATIVE):
        return None
    return line[0].upper() + line[1:]


def git_patch(old_name: str, new_name: str, old: str, new: str) -> str | None:
    """`git diff --no-index` between the two versions, as GitEasy sees a change.

    Only the file name is kept, not its folders: git picks its diff rules from
    the name, and deep project trees would break Windows' path length limit.
    """
    try:
        return _git_patch(Path(old_name).name, Path(new_name).name, old, new)
    except (OSError, UnicodeError, ValueError):
        return None


def _git_patch(old_name: str, new_name: str, old: str, new: str) -> str | None:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        a = root / "a" / old_name
        b = root / "b" / new_name
        a.parent.mkdir(parents=True, exist_ok=True)
        b.parent.mkdir(parents=True, exist_ok=True)

        left = os.devnull
        right = os.devnull
        if old:
            a.write_text(old, encoding="utf-8", newline="")
            left = str(a.relative_to(root))
        if new:
            b.write_text(new, encoding="utf-8", newline="")
            right = str(b.relative_to(root))

        result = subprocess.run(
            ["git", "-c", "core.quotepath=off", "-c", "core.autocrlf=false", "diff",
             "--no-index", "--no-color", "--no-renames", "--unified=3", "--", left, right],
            cwd=root, capture_output=True, text=True, encoding="utf-8", errors="replace",
        )
        # 1 means "the files differ", which is the point.
        if result.returncode not in (0, 1) or not result.stdout.strip():
            return None
        return result.stdout


def hunk_body(patch: str) -> str:
    lines = patch.splitlines()
    for i, line in enumerate(lines):
        if line.startswith("@@"):
            return "\n".join(lines[i:])
    return ""


def bucket(repos: str) -> str:
    """train / val / test, by the project the commit came from."""
    repo = (repos or "").split(",")[0].strip().lower()
    n = int(hashlib.md5(repo.encode()).hexdigest(), 16) % 100
    return "train" if n < 90 else "val" if n < 95 else "test"


def candidates(lang: str, cache: Path):
    path = hf_hub_download(
        repo_id="bigcode/commitpackft",
        repo_type="dataset",
        filename=f"data/{lang}/data.jsonl",
        cache_dir=str(cache),
    )
    with open(path, encoding="utf-8") as f:
        for line in f:
            try:
                yield json.loads(line)
            except json.JSONDecodeError:
                continue


def build_case(row: dict, lang: str, strict: bool) -> dict | None:
    reference = clean_subject(row.get("subject", ""), strict)
    if reference is None:
        return None

    old, new = row.get("old_contents") or "", row.get("new_contents") or ""
    if old == new or len(old) + len(new) > 300_000:
        return None

    old_name = row.get("old_file") or row.get("new_file")
    new_name = row.get("new_file") or old_name
    patch = git_patch(old_name, new_name, old, new)
    if patch is None:
        return None

    body = hunk_body(patch)
    if not body or len(body.encode("utf-8")) > MAX_DIFF_BYTES:
        return None

    additions = sum(1 for l in body.splitlines() if l.startswith("+"))
    deletions = sum(1 for l in body.splitlines() if l.startswith("-"))

    if not old:
        status = "added"
    elif not new:
        status = "deleted"
    elif old_name != new_name:
        status = "renamed"
    else:
        status = "modified"

    return {
        "id": f"{row.get('commit', '')[:12]}-{lang}",
        "lang": lang,
        "repo": (row.get("repos") or "").split(",")[0],
        "path": new_name,
        "original_path": old_name if status == "renamed" else None,
        "status": status,
        "additions": additions,
        "deletions": deletions,
        "patch": patch,
        # The whole file as it now stands -- GitEasy reads its brief (what the
        # file is for, what it defines) from this. None for a deleted file,
        # exactly as in the app.
        "content": new if new and len(new) <= MAX_CONTENT_CHARS else None,
        "reference": reference,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", default="work/data")
    parser.add_argument("--cache", default="work/hf-cache")
    # Sized for labels written in claude.ai: about 3,200 training cases is ~32
    # batches of 100. Raise for more data, lower for less pasting.
    parser.add_argument("--train-per-lang", type=int, default=120)
    parser.add_argument("--val-per-lang", type=int, default=6)
    parser.add_argument("--test-per-lang", type=int, default=12)
    parser.add_argument("--langs", default=",".join(LANGS))
    parser.add_argument("--workers", type=int, default=8)
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument(
        "--strict",
        action="store_true",
        help="keep only author lines that are good training targets themselves (no teacher labels)",
    )
    args = parser.parse_args()

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    caps = {"train": args.train_per_lang, "val": args.val_per_lang, "test": args.test_per_lang}
    files = {split: open(out / f"cases_{split}.jsonl", "w", encoding="utf-8") for split in caps}
    seen_subjects: set[str] = set()
    totals = {split: 0 for split in caps}
    random.seed(args.seed)

    for lang in args.langs.split(","):
        rows = list(candidates(lang, Path(args.cache)))
        random.shuffle(rows)

        # Cheap filters first, so git only runs for rows that can be kept.
        pending = []
        for row in rows:
            subject = clean_subject(row.get("subject", ""), args.strict)
            if subject is None or subject.lower() in seen_subjects:
                continue
            seen_subjects.add(subject.lower())
            pending.append(row)

        counts = {split: 0 for split in caps}
        with ThreadPoolExecutor(max_workers=args.workers) as pool:
            # In batches, stopping as soon as every split of this language is full.
            for start in range(0, len(pending), 256):
                if all(counts[s] >= caps[s] for s in caps):
                    break
                batch = pending[start:start + 256]
                for row, case in zip(batch, pool.map(lambda r: build_case(r, lang, args.strict), batch)):
                    if case is None:
                        continue
                    split = bucket(row.get("repos", ""))
                    if counts[split] >= caps[split]:
                        continue
                    counts[split] += 1
                    files[split].write(json.dumps(case, ensure_ascii=False) + "\n")

        for split in caps:
            totals[split] += counts[split]
        print(f"{lang:<12} {len(rows):>7} commits -> train {counts['train']:>4}  val {counts['val']:>3}  test {counts['test']:>3}", flush=True)

    for f in files.values():
        f.close()
    print(f"total: {totals}")


if __name__ == "__main__":
    main()
