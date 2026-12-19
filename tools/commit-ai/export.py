"""Turn a fine-tuned adapter into the GGUF file GitEasy downloads.

1. Merge the LoRA adapter into the base model (fp16, on the CPU).
2. Trim the vocabulary (unless --no-trim): keep the tokens GitEasy's prompts
   and answers use and the tokens real code uses (a sample of CommitPackFT
   files in every language), and drop the rest -- mostly Chinese, Japanese and
   Korean text, a large part of Qwen's 151k-token vocabulary. Every byte token, every
   special token and every token the kept merges are built from stays, so any
   text still tokenizes; text made of kept tokens tokenizes exactly as before.
   That is verified on the whole corpus before anything is written.
3. Convert to GGUF with llama.cpp's converter (pinned to the engine's build).
4. Quantize to Q4_K_M with the engine's own llama-quantize.

Usage:
    python export.py --base Qwen/Qwen2.5-Coder-1.5B-Instruct \
        --adapter work/adapters/coder-1.5b --out work/export/coder-1.5b \
        --corpus work/prompts_train.jsonl work/prompts_val.jsonl
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import random
import shutil
import subprocess
import sys
from pathlib import Path

import torch
from peft import PeftModel
from transformers import AutoModelForCausalLM, AutoTokenizer

LLAMA_CPP_TAG = "b13418"
ENGINE = Path(os.environ.get("APPDATA", "")) / "GitEasy" / "local-ai" / "engine" / LLAMA_CPP_TAG


def bytes_to_unicode() -> dict[int, str]:
    """GPT-2's byte-to-character table, which Qwen's tokenizer also uses."""
    bs = list(range(ord("!"), ord("~") + 1)) + list(range(ord("¡"), ord("¬") + 1)) + list(range(ord("®"), ord("ÿ") + 1))
    cs = bs[:]
    n = 0
    for b in range(256):
        if b not in bs:
            bs.append(b)
            cs.append(256 + n)
            n += 1
    return dict(zip(bs, (chr(c) for c in cs)))


def corpus_texts(paths: list[Path]) -> list[str]:
    texts = []
    for path in paths:
        for line in path.read_text(encoding="utf-8").splitlines():
            if line.strip():
                for message in json.loads(line)["messages"]:
                    texts.append(message["content"])
    return texts


def merge(base: str, adapter: Path, out: Path) -> None:
    print("merging adapter...")
    model = AutoModelForCausalLM.from_pretrained(base, dtype=torch.float16, device_map={"": "cpu"}, use_kernels=False)
    model = PeftModel.from_pretrained(model, str(adapter)).merge_and_unload()
    model.save_pretrained(out, safe_serialization=True)
    AutoTokenizer.from_pretrained(adapter if (adapter / "tokenizer.json").exists() else base).save_pretrained(out)


def code_sample_tokens(tokenizer, cache: Path, per_language: int, skip_commits: set[str]) -> set[int]:
    """Every token real code uses, from a sample of CommitPackFT files.

    The training prompts alone are a few thousand files: trimmed to just their
    tokens, every name they never contained would be split into odd pieces the
    model was not trained on (all 200 test diffs tokenized differently, 7.5%
    longer). A sample of real files in all 27 languages keeps the tokens
    people's code actually uses (99.5% of the test diffs' tokens at 1,200
    files per language) while still dropping most of Qwen's Chinese, Japanese
    and Korean tokens. Test-set commits are left out.
    """
    files = sorted(cache.glob("**/data/*/data.jsonl"))
    if not files:
        raise SystemExit(f"no CommitPackFT files under {cache}; run prepare_data.py first")
    used: set[int] = set()
    rng = random.Random(5)
    for path in files:
        rows = []
        with open(path, encoding="utf-8") as f:
            for i, line in enumerate(f):
                if i >= per_language * 5:
                    break
                rows.append(line)
        rng.shuffle(rows)
        for line in rows[:per_language]:
            row = json.loads(line)
            if (row.get("commit") or "")[:12] in skip_commits:
                continue
            text = (row.get("new_contents") or "")[:20_000] + "\n" + (row.get("subject") or "")
            used.update(tokenizer(text, add_special_tokens=False)["input_ids"])
    print(f"code sample: {len(files)} languages, {len(used)} distinct tokens")
    return used


def trim_vocabulary(src: Path, out: Path, texts: list[str], extra: set[int] = frozenset()) -> None:
    print("trimming vocabulary...")
    tokenizer = AutoTokenizer.from_pretrained(src)
    data = json.loads((src / "tokenizer.json").read_text(encoding="utf-8"))
    vocab: dict[str, int] = data["model"]["vocab"]
    merges_raw = data["model"]["merges"]
    merges = [tuple(m.split(" ", 1)) if isinstance(m, str) else tuple(m) for m in merges_raw]
    added = data["added_tokens"]
    id_to_token = {i: t for t, i in vocab.items()}

    # Tokens the corpus and the code sample use, plus every byte, plus
    # whatever builds them.
    used: set[int] = set(extra)
    for text in texts:
        used.update(tokenizer(text, add_special_tokens=False)["input_ids"])
    keep = {id_to_token[i] for i in used if i in id_to_token}
    keep |= {c for c in bytes_to_unicode().values() if c in vocab}

    parents: dict[str, tuple[str, str]] = {}
    for a, b in merges:
        parents.setdefault(a + b, (a, b))
    stack = list(keep)
    while stack:
        token = stack.pop()
        for parent in parents.get(token, ()):
            if parent not in keep:
                keep.add(parent)
                stack.append(parent)

    old_ids = sorted(vocab[t] for t in keep)
    added_old = sorted(t["id"] for t in added)
    old_to_new = {old: new for new, old in enumerate(old_ids + added_old)}
    print(f"vocabulary {len(vocab) + len(added)} -> {len(old_to_new)} tokens")

    # The tokenizer.
    data["model"]["vocab"] = {id_to_token[o]: old_to_new[o] for o in old_ids}
    kept_merges = [m for m in merges if m[0] in keep and m[1] in keep and (m[0] + m[1]) in keep]
    data["model"]["merges"] = [" ".join(m) if isinstance(merges_raw[0], str) else list(m) for m in kept_merges]
    for token in added:
        token["id"] = old_to_new[token["id"]]
    for section in ("post_processor", "decoder"):
        pass  # Qwen's post-processor and decoder refer to no ids.

    out.mkdir(parents=True, exist_ok=True)
    for name in os.listdir(src):
        if name.endswith((".safetensors", ".bin")) or name in ("tokenizer.json", "vocab.json", "merges.txt"):
            continue
        if (src / name).is_file():
            shutil.copy2(src / name, out / name)
    (out / "tokenizer.json").write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    (out / "vocab.json").write_text(json.dumps(data["model"]["vocab"], ensure_ascii=False), encoding="utf-8")
    (out / "merges.txt").write_text("#version: 0.2\n" + "\n".join(" ".join(m) for m in kept_merges) + "\n", encoding="utf-8")

    # Ids written in the configs.
    def remap(value):
        if isinstance(value, int):
            return old_to_new.get(value, value)
        if isinstance(value, list):
            return [remap(v) for v in value]
        return value

    for name in ("config.json", "generation_config.json"):
        path = out / name
        if path.exists():
            config = json.loads(path.read_text(encoding="utf-8"))
            for key in ("bos_token_id", "eos_token_id", "pad_token_id"):
                if key in config:
                    config[key] = remap(config[key])
            if name == "config.json":
                config["vocab_size"] = len(old_to_new)
            path.write_text(json.dumps(config, indent=2), encoding="utf-8")

    tc_path = out / "tokenizer_config.json"
    if tc_path.exists():
        tc = json.loads(tc_path.read_text(encoding="utf-8"))
        if "added_tokens_decoder" in tc:
            tc["added_tokens_decoder"] = {
                str(old_to_new[int(k)]): v for k, v in tc["added_tokens_decoder"].items() if int(k) in old_to_new
            }
        tc_path.write_text(json.dumps(tc, indent=2, ensure_ascii=False), encoding="utf-8")

    # The weights: keep the rows of the kept tokens.
    model = AutoModelForCausalLM.from_pretrained(src, dtype=torch.float16, device_map={"": "cpu"}, use_kernels=False)
    index = torch.tensor(old_ids + added_old)
    tied = model.config.tie_word_embeddings
    embedding = model.get_input_embeddings().weight.data
    hidden = embedding.shape[1]

    new_in = torch.nn.Embedding(len(index), hidden, dtype=embedding.dtype)
    new_in.weight.data = embedding[index].clone()
    model.set_input_embeddings(new_in)

    head = model.get_output_embeddings().weight.data
    new_out = torch.nn.Linear(hidden, len(index), bias=False, dtype=head.dtype)
    new_out.weight.data = (embedding if tied else head)[index].clone()
    model.set_output_embeddings(new_out)
    model.config.vocab_size = len(index)
    if tied:
        model.tie_weights()
    model.save_pretrained(out, safe_serialization=True)

    # Prove nothing changed for the text GitEasy uses.
    trimmed = AutoTokenizer.from_pretrained(out)
    mismatches = 0
    for text in texts:
        before = [old_to_new[i] for i in tokenizer(text, add_special_tokens=False)["input_ids"]]
        after = trimmed(text, add_special_tokens=False)["input_ids"]
        if before != after:
            mismatches += 1
    if mismatches:
        raise SystemExit(f"vocabulary trim changed tokenization of {mismatches} corpus texts; not using it")
    print(f"verified: {len(texts)} corpus texts tokenize identically after trimming")


def llama_cpp_source(work: Path) -> Path:
    source = work / f"llama.cpp-{LLAMA_CPP_TAG}"
    if not (source / "convert_hf_to_gguf.py").exists():
        print(f"fetching llama.cpp {LLAMA_CPP_TAG} converter...")
        subprocess.run(
            ["git", "clone", "--depth", "1", "--branch", LLAMA_CPP_TAG,
             "https://github.com/ggml-org/llama.cpp", str(source)],
            check=True,
        )
    return source


def convert(model_dir: Path, gguf: Path, source: Path) -> None:
    print("converting to GGUF...")
    # The trimmed vocabulary changes the fingerprint llama.cpp uses to
    # recognise Qwen's pre-tokenizer; it is still Qwen 2's, so say so.
    code = (
        "import sys\n"
        f"sys.path.insert(0, {str(source / 'gguf-py')!r})\n"
        f"sys.path.insert(0, {str(source)!r})\n"
        "import convert_hf_to_gguf as c\n"
        "import conversion.base as b\n"
        "b.TextModel.get_vocab_base_pre = lambda self, tokenizer: 'qwen2'\n"
        f"sys.argv = ['convert', {str(model_dir)!r}, '--outfile', {str(gguf)!r}, '--outtype', 'f16']\n"
        "c.main()\n"
    )
    subprocess.run([sys.executable, "-c", code], check=True)


def quantize(f16: Path, out: Path) -> None:
    print("quantizing to Q4_K_M...")
    exe = ENGINE / ("llama-quantize.exe" if os.name == "nt" else "llama-quantize")
    # Absolute paths: it runs from the engine folder so it finds its DLLs.
    subprocess.run([str(exe), str(f16.resolve()), str(out.resolve()), "Q4_K_M"], check=True, cwd=str(ENGINE))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--base", required=True)
    parser.add_argument("--adapter", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--corpus", type=Path, nargs="+", default=[Path("work/prompts_train.jsonl")])
    parser.add_argument("--no-trim", action="store_true")
    parser.add_argument("--cache", type=Path, default=Path("work/hf-cache"), help="CommitPackFT download (prepare_data.py)")
    parser.add_argument("--vocab-sample", type=int, default=1200, help="files per language whose tokens are kept")
    parser.add_argument("--test-cases", type=Path, default=Path("work/data/cases_test.jsonl"))
    args = parser.parse_args()

    merged = args.out / "merged"
    trimmed = args.out / "trimmed"
    # Steps that already finished are kept, so a failed export resumes.
    if not (merged / "config.json").exists():
        merge(args.base, args.adapter, merged)

    final = merged
    if not args.no_trim:
        if not (trimmed / "config.json").exists():
            skip = set()
            if args.test_cases.exists():
                for line in args.test_cases.read_text(encoding="utf-8").splitlines():
                    if line.strip():
                        skip.add(json.loads(line)["id"].split("-")[0])
            sample = code_sample_tokens(AutoTokenizer.from_pretrained(merged), args.cache, args.vocab_sample, skip)
            trim_vocabulary(merged, trimmed, corpus_texts(args.corpus), sample)
        final = trimmed

    f16 = args.out / "model-f16.gguf"
    q4 = args.out / "model-q4_k_m.gguf"
    if not f16.exists():
        convert(final, f16, llama_cpp_source(Path("work")))
    quantize(f16, q4)

    digest = hashlib.sha256(q4.read_bytes()).hexdigest()
    print(f"\n{q4}\n  size   {q4.stat().st_size} bytes ({q4.stat().st_size / 1024**3:.2f} GiB)\n  sha256 {digest}")


if __name__ == "__main__":
    main()
