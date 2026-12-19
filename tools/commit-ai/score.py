"""Score the accuracy test and write the report.

Each `results.jsonl` comes from `commit_eval run` (one per model variant).
The reference for every case is the line claude.ai wrote for it (or the
author's message, for cases without one).

Measures, per variant:

* accepted      -- lines the model wrote that passed GitEasy's checks
                   (the rest fell back to the facts-only line)
* first try     -- accepted on the first attempt, no rejected draft
* invented      -- lines naming code that is not in the file (should be 0;
                   GitEasy's checker rejects them), plus how often the model's
                   first draft invented something before the checker caught it
* full length   -- lines of 10-20 words, as asked
* grounded      -- lines naming something GitEasy found in the change
* agreement     -- how close the line is to the reference line:
                   ROUGE-L F1 over words, and recall of the code names the
                   reference uses
* speed         -- median and 90th-percentile seconds per file on this CPU

Usage:
    python score.py work/results/base-1.5b.jsonl work/results/tuned-0.5b.jsonl ... \
        --out work/report.md
"""

from __future__ import annotations

import argparse
import json
import re
import statistics
from collections import defaultdict
from pathlib import Path

CODE_NAME = re.compile(r"[A-Za-z_$][\w$]*(?:::[\w$]+)*")


def words(text: str) -> list[str]:
    return [w for w in re.findall(r"[a-z0-9_$:]+", text.lower()) if w]


def rouge_l(candidate: str, reference: str) -> float:
    a, b = words(candidate), words(reference)
    if not a or not b:
        return 0.0
    # Longest common subsequence, two rows.
    previous = [0] * (len(b) + 1)
    for x in a:
        current = [0]
        for j, y in enumerate(b):
            current.append(previous[j] + 1 if x == y else max(previous[j + 1], current[j]))
        previous = current
    lcs = previous[-1]
    if lcs == 0:
        return 0.0
    precision, recall = lcs / len(a), lcs / len(b)
    return 2 * precision * recall / (precision + recall)


def code_names(text: str) -> set[str]:
    """Identifiers written like code: camelCase, snake_case, a::b."""
    names = set()
    for token in CODE_NAME.findall(text):
        if "_" in token or "::" in token or re.search(r"[a-z][A-Z]", token):
            names.add(token.lower())
    return names


def percent(n: int, d: int) -> str:
    return f"{100 * n / d:.1f}%" if d else "-"


def summarise(path: Path) -> dict:
    rows = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
    model_rows = [r for r in rows if r.get("needs_model")]

    accepted = [r for r in model_rows if r["source"] == "model"]
    first_try = [r for r in accepted if r.get("attempts") == 1 and not r.get("rejected")]
    invented_final = [r for r in rows if any(not n["in_file"] for n in r.get("names", []))]
    invented_draft = [r for r in model_rows if "invented" in r.get("rejected", [])]
    lengths = [len(r["line"].split()) for r in model_rows]
    full_length = [n for n in lengths if 10 <= n <= 20]
    grounded = [r for r in model_rows if any(k in r["line"].lower() for k in r.get("keywords", []))]

    rouge = [rouge_l(r["line"], r["reference"]) for r in model_rows]
    name_recall = []
    for r in model_rows:
        wanted = code_names(r["reference"])
        if wanted:
            name_recall.append(len(wanted & code_names(r["line"])) / len(wanted))

    seconds = sorted(r["ms"] / 1000 for r in model_rows if r["source"] != "facts" or r.get("attempts"))

    by_lang: dict[str, list[float]] = defaultdict(list)
    for r, score in zip(model_rows, rouge):
        by_lang[r["lang"]].append(score)

    return {
        "name": path.stem,
        "cases": len(rows),
        "model_cases": len(model_rows),
        "accepted": percent(len(accepted), len(model_rows)),
        "first_try": percent(len(first_try), len(model_rows)),
        "invented_final": percent(len(invented_final), len(rows)),
        "invented_draft": percent(len(invented_draft), len(model_rows)),
        "full_length": percent(len(full_length), len(lengths)),
        "avg_words": f"{statistics.mean(lengths):.1f}" if lengths else "-",
        "grounded": percent(len(grounded), len(model_rows)),
        "rouge_l": f"{statistics.mean(rouge):.3f}" if rouge else "-",
        "name_recall": f"{statistics.mean(name_recall):.3f}" if name_recall else "-",
        "median_s": f"{statistics.median(seconds):.1f}" if seconds else "-",
        "p90_s": f"{seconds[int(0.9 * (len(seconds) - 1))]:.1f}" if seconds else "-",
        "by_lang": {lang: statistics.mean(v) for lang, v in by_lang.items()},
        "rows": model_rows,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("results", nargs="+", type=Path)
    parser.add_argument("--out", type=Path, default=Path("work/report.md"))
    parser.add_argument("--examples", type=int, default=12)
    args = parser.parse_args()

    variants = [summarise(p) for p in args.results]

    columns = [
        ("Variant", "name"),
        ("Model cases", "model_cases"),
        ("Accepted", "accepted"),
        ("First try", "first_try"),
        ("Invented (final)", "invented_final"),
        ("Invented (draft)", "invented_draft"),
        ("10-20 words", "full_length"),
        ("Avg words", "avg_words"),
        ("Grounded", "grounded"),
        ("ROUGE-L vs reference", "rouge_l"),
        ("Name recall", "name_recall"),
        ("Median s/file", "median_s"),
        ("p90 s/file", "p90_s"),
    ]

    lines = ["# GitEasy commit-line accuracy\n"]
    lines.append("| " + " | ".join(c for c, _ in columns) + " |")
    lines.append("|" + "---|" * len(columns))
    for v in variants:
        lines.append("| " + " | ".join(str(v[k]) for _, k in columns) + " |")

    langs = sorted({lang for v in variants for lang in v["by_lang"]})
    lines.append("\n## ROUGE-L by language\n")
    lines.append("| Language | " + " | ".join(v["name"] for v in variants) + " |")
    lines.append("|---|" + "---|" * len(variants))
    for lang in langs:
        cells = [f"{v['by_lang'][lang]:.3f}" if lang in v["by_lang"] else "-" for v in variants]
        lines.append(f"| {lang} | " + " | ".join(cells) + " |")

    lines.append("\n## Side by side\n")
    first = variants[0]["rows"][: args.examples]
    for row in first:
        lines.append(f"**{row['path']}** ({row['lang']})\n")
        lines.append(f"- reference: {row['reference']}")
        for v in variants:
            match = next((r for r in v["rows"] if r["id"] == row["id"]), None)
            if match:
                lines.append(f"- {v['name']} [{match['source']}]: {match['line']}")
        lines.append("")

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text("\n".join(lines), encoding="utf-8")
    print("\n".join(lines[: 3 + len(variants)]))
    print(f"\nfull report: {args.out}")


if __name__ == "__main__":
    main()
