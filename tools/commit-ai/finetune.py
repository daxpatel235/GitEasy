"""Fine-tune Qwen2.5-Coder on GitEasy's per-file commit lines (QLoRA).

Trains a LoRA adapter on the prompts `commit_eval prompts` built -- GitEasy's
own prompt, in the short "tuned" style -- answered with cleaned human lines.
Only the answer is learnt; the prompt tokens are masked out.

Sized for a 4 GB laptop GPU (RTX 2050): the base model is loaded in 4-bit,
batch 1 with gradient accumulation, gradient checkpointing, 8-bit optimiser.

Usage:
    python finetune.py --base Qwen/Qwen2.5-Coder-1.5B-Instruct \
        --train work/prompts_train.jsonl --val work/prompts_val.jsonl \
        --out work/adapters/coder-1.5b
"""

from __future__ import annotations

import argparse
import json
import random
from pathlib import Path

import torch
from peft import LoraConfig, get_peft_model, prepare_model_for_kbit_training
from transformers import (
    AutoModelForCausalLM,
    AutoTokenizer,
    BitsAndBytesConfig,
    EarlyStoppingCallback,
    Trainer,
    TrainingArguments,
)


def load(path: str) -> list[list[dict]]:
    with open(path, encoding="utf-8") as f:
        return [json.loads(line)["messages"] for line in f if line.strip()]


def encode(tokenizer, messages: list[dict], max_len: int) -> dict | None:
    """Token ids for the whole conversation; labels only on the answer."""
    prompt = tokenizer.apply_chat_template(messages[:-1], tokenize=False, add_generation_prompt=True)
    full = tokenizer.apply_chat_template(messages, tokenize=False)
    prompt_ids = tokenizer(prompt, add_special_tokens=False)["input_ids"]
    full_ids = tokenizer(full, add_special_tokens=False)["input_ids"]

    if len(full_ids) > max_len or full_ids[: len(prompt_ids)] != prompt_ids:
        return None
    labels = [-100] * len(prompt_ids) + full_ids[len(prompt_ids):]
    return {"input_ids": full_ids, "labels": labels}


class Collate:
    def __init__(self, pad_id: int):
        self.pad_id = pad_id

    def __call__(self, batch: list[dict]) -> dict:
        width = max(len(b["input_ids"]) for b in batch)
        ids, labels, mask = [], [], []
        for b in batch:
            pad = width - len(b["input_ids"])
            ids.append(b["input_ids"] + [self.pad_id] * pad)
            labels.append(b["labels"] + [-100] * pad)
            mask.append([1] * len(b["input_ids"]) + [0] * pad)
        return {
            "input_ids": torch.tensor(ids),
            "labels": torch.tensor(labels),
            "attention_mask": torch.tensor(mask),
        }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="Qwen/Qwen2.5-Coder-1.5B-Instruct")
    parser.add_argument("--train", default="work/prompts_train.jsonl")
    parser.add_argument("--val", default="work/prompts_val.jsonl")
    parser.add_argument("--out", required=True)
    parser.add_argument("--max-examples", type=int, default=6000)
    parser.add_argument("--max-len", type=int, default=1024)
    parser.add_argument("--epochs", type=float, default=1.0)
    parser.add_argument("--lr", type=float, default=2e-4)
    parser.add_argument("--rank", type=int, default=16)
    parser.add_argument("--accumulate", type=int, default=16)
    parser.add_argument("--seed", type=int, default=7)
    # The defaults fit a 4 GB laptop GPU. On a bigger one (Colab's 16 GB T4),
    # `--batch 4 --accumulate 4 --no-4bit --no-checkpointing` trains the same
    # thing (16 examples per optimiser step) several times faster.
    parser.add_argument("--batch", type=int, default=1, help="examples per forward pass")
    parser.add_argument("--no-4bit", action="store_true", help="load the base model in 16-bit instead of 4-bit")
    parser.add_argument("--no-checkpointing", action="store_true", help="keep activations instead of recomputing them")
    parser.add_argument("--eval-steps", type=int, default=50, help="optimiser steps between checks (and checkpoints)")
    parser.add_argument("--val-examples", type=int, default=150, help="held-back examples used for each check")
    parser.add_argument("--fp16", action="store_true", help="use fp16 even where bf16 works (what a T4 does)")
    args = parser.parse_args()

    random.seed(args.seed)
    torch.manual_seed(args.seed)
    if not torch.cuda.is_available():
        raise SystemExit("No CUDA GPU found. Fine-tuning needs the NVIDIA GPU (CPU would take days).")

    tokenizer = AutoTokenizer.from_pretrained(args.base)
    pad_id = tokenizer.pad_token_id if tokenizer.pad_token_id is not None else tokenizer.eos_token_id

    def prepare(path: str, limit: int) -> list[dict]:
        conversations = load(path)
        random.shuffle(conversations)
        out = [e for e in (encode(tokenizer, c, args.max_len) for c in conversations) if e]
        if len(out) < len(conversations):
            # Too long, or a template that does not end where the answer starts.
            print(f"{path}: skipped {len(conversations) - len(out)} of {len(conversations)} examples")
        return out[:limit]

    train = prepare(args.train, args.max_examples)
    # Enough to see the loss turn; each check costs a pass over all of them.
    val = prepare(args.val, args.val_examples)
    lengths = sorted(len(e["input_ids"]) for e in train)
    print(f"train {len(train)}  val {len(val)}  (max {args.max_len} tokens; "
          f"median {lengths[len(lengths) // 2]}, longest {lengths[-1]})")

    bf16 = torch.cuda.is_bf16_supported() and not args.fp16
    dtype = torch.bfloat16 if bf16 else torch.float16
    checkpointing = not args.no_checkpointing
    quantization = None if args.no_4bit else BitsAndBytesConfig(
        load_in_4bit=True,
        bnb_4bit_quant_type="nf4",
        bnb_4bit_use_double_quant=True,
        bnb_4bit_compute_dtype=dtype,
    )
    model = AutoModelForCausalLM.from_pretrained(
        args.base,
        quantization_config=quantization,
        dtype=dtype,
        device_map={"": 0},
        # Hub kernels need triton, which does not exist on Windows.
        use_kernels=False,
    )
    if quantization is not None:
        model = prepare_model_for_kbit_training(model, use_gradient_checkpointing=checkpointing)
    elif checkpointing:
        model.enable_input_require_grads()
    model = get_peft_model(
        model,
        LoraConfig(
            r=args.rank,
            lora_alpha=args.rank * 2,
            lora_dropout=0.05,
            bias="none",
            task_type="CAUSAL_LM",
            target_modules=["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
        ),
    )
    # The trained weights in fp32: fp16 mixed precision cannot unscale fp16
    # gradients, and on the 16-bit base they would otherwise be fp16.
    for parameter in model.parameters():
        if parameter.requires_grad:
            parameter.data = parameter.data.float()
    model.print_trainable_parameters()

    per_step = args.batch * args.accumulate
    trainer = Trainer(
        model=model,
        args=TrainingArguments(
            output_dir=args.out,
            per_device_train_batch_size=args.batch,
            per_device_eval_batch_size=args.batch,
            gradient_accumulation_steps=args.accumulate,
            # Batches of similar length waste little on padding.
            train_sampling_strategy="group_by_length" if args.batch > 1 else "random",
            num_train_epochs=args.epochs,
            learning_rate=args.lr,
            lr_scheduler_type="cosine",
            # 3% of the optimiser steps (transformers 5 has no warmup_ratio).
            warmup_steps=max(1, int(0.03 * args.epochs * len(train) / per_step)),
            logging_steps=10,
            eval_strategy="steps",
            eval_steps=args.eval_steps,
            save_strategy="steps",
            save_steps=args.eval_steps,
            save_total_limit=2,
            load_best_model_at_end=True,
            metric_for_best_model="eval_loss",
            bf16=bf16,
            fp16=not bf16,
            gradient_checkpointing=checkpointing,
            gradient_checkpointing_kwargs={"use_reentrant": False} if checkpointing else None,
            optim="paged_adamw_8bit",
            report_to="none",
            dataloader_num_workers=0,
            seed=args.seed,
        ),
        train_dataset=train,
        eval_dataset=val,
        data_collator=Collate(pad_id),
        # Stop once the held-out loss has not improved for three checks (150
        # optimiser steps): past that the model only memorises the labels.
        callbacks=[EarlyStoppingCallback(early_stopping_patience=3)],
    )
    # A run that was stopped (sleep, a crash, a closed window) picks up from
    # its last checkpoint instead of starting over.
    resume = any(p.name.startswith("checkpoint-") for p in Path(args.out).glob("checkpoint-*"))
    if resume:
        print("resuming from the last checkpoint")
    trainer.train(resume_from_checkpoint=resume or None)
    model.save_pretrained(args.out)
    tokenizer.save_pretrained(args.out)
    print(f"adapter saved to {args.out}")


if __name__ == "__main__":
    main()
