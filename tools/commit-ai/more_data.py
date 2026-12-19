"""Pick a second round of training cases aimed at where the model is weakest.

The first round (prepare_data.py) took the same number of cases from every
language. The accuracy test then showed where the fine-tuned model falls short:

- some languages lag (C, C#, Go, TypeScript, JavaScript most; then C++, PHP,
  Rust, SCSS, Dart, JSX, Dockerfile), so those get more cases;
- changes in several places are described by a side detail, so half of each
  language's cases are changes with two or more hunks.

Only commits from training-split projects are used (the same split by project
as prepare_data.py, so nothing here overlaps the test set), and none already in
cases_train / cases_val / cases_test.

Usage:
    python more_data.py --out work/data/cases_more.jsonl
"""

from __future__ import annotations

import argparse
import json
import random
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import prepare_data as base

# Cases per language, before GitEasy's own filter drops the ones it describes
# from facts alone (manifests, lockfiles...). Sums to a little over 3,000.
WEAKEST = {"c", "c#", "go", "typescript", "javascript"}
WEAK = {"c++", "php", "rust", "scss", "dart", "jsx", "dockerfile"}


def quota(lang: str) -> int:
    if lang in WEAKEST:
        return 222
    if lang in WEAK:
        return 147
    return 79


def hunks(case: dict) -> int:
    return sum(1 for line in case["patch"].splitlines() if line.startswith("@@"))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", type=Path, default=Path("work/data/cases_more.jsonl"))
    parser.add_argument("--data", type=Path, default=Path("work/data"))
    parser.add_argument("--cache", default="work/hf-cache")
    parser.add_argument("--workers", type=int, default=8)
    parser.add_argument("--seed", type=int, default=11)
    parser.add_argument("--max-scan", type=int, default=8000, help="candidates tried per language at most")
    args = parser.parse_args()

    used_ids: set[str] = set()
    seen_subjects: set[str] = set()
    for split in ("train", "val", "test"):
        for line in open(args.data / f"cases_{split}.jsonl", encoding="utf-8"):
            case = json.loads(line)
            used_ids.add(case["id"])
            seen_subjects.add(case["reference"].lower())

    random.seed(args.seed)
    total = 0
    with open(args.out, "w", encoding="utf-8") as out:
        for lang in base.LANGS:
            want = quota(lang)
            want_multi = want // 2
            rows = list(base.candidates(lang, Path(args.cache)))
            random.shuffle(rows)

            pending = []
            for row in rows:
                if base.bucket(row.get("repos", "")) != "train":
                    continue
                subject = base.clean_subject(row.get("subject", ""), False)
                if subject is None or subject.lower() in seen_subjects:
                    continue
                if f"{row.get('commit', '')[:12]}-{lang}" in used_ids:
                    continue
                seen_subjects.add(subject.lower())
                pending.append(row)
                if len(pending) >= args.max_scan:
                    break

            multi: list[dict] = []
            single: list[dict] = []
            with ThreadPoolExecutor(max_workers=args.workers) as pool:
                for start in range(0, len(pending), 256):
                    if len(multi) >= want_multi and len(single) >= want:
                        break
                    batch = pending[start:start + 256]
                    for case in pool.map(lambda r: base.build_case(r, lang, False), batch):
                        if case is None or case["id"] in used_ids:
                            continue
                        used_ids.add(case["id"])
                        (multi if hunks(case) >= 2 else single).append(case)

            # Half multi-place changes where there are enough; the rest single.
            chosen = multi[:want_multi]
            chosen += single[: want - len(chosen)]
            if len(chosen) < want:
                chosen += multi[want_multi: want_multi + want - len(chosen)]
            random.shuffle(chosen)

            for case in chosen:
                out.write(json.dumps(case, ensure_ascii=False) + "\n")
            total += len(chosen)
            several = sum(1 for c in chosen if hunks(c) >= 2)
            print(f"{lang:<12} {len(chosen):>4} cases ({several} in several places)", flush=True)

    print(f"total: {total} -> {args.out}")


if __name__ == "__main__":
    main()
