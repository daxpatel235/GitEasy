//! The commit-message accuracy test and fine-tuning data builder.
//!
//! Runs GitEasy's own `local_ai` code — the same file brief, fact reading,
//! prompts, line cleaning and checks the app ships — so what is measured, and
//! what the model is trained on, is exactly what people get.
//!
//! ```text
//! # 1. Files to hand to claude.ai, which writes the ideal line for each case
//! commit_eval batches    <cases.jsonl> <out-dir> [--size 200] [--prefix train] [--limit N]
//!
//! # 2. The fine-tuning set, from claude.ai's label files
//! commit_eval train-data <cases.jsonl> <labels-dir> <train.jsonl> [--val val.jsonl] [--val-share 0.08]
//!
//! # 3. The accuracy test
//! commit_eval run <cases.jsonl> <results.jsonl> [--labels <dir>]
//!     [--model file.gguf] [--style examples|tuned] [--facts-only] [--limit N]
//! ```
//!
//! `cases.jsonl` comes from `tools/commit-ai/prepare_data.py`.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{json, Value};

use giteasy_lib::local_ai::describe::{self, PromptStyle};
use giteasy_lib::local_ai::facts::{self, FileFacts};
use giteasy_lib::local_ai::server::{self, ChatMessage};
use giteasy_lib::models::ChangedFile;

const USAGE: &str = "usage:
  commit_eval batches    <cases.jsonl> <out-dir> [--size 200] [--prefix train] [--limit N]
  commit_eval train-data <cases.jsonl> <labels-dir> <train.jsonl> [--val val.jsonl] [--val-share 0.08]
  commit_eval run        <cases.jsonl> <results.jsonl> [--labels dir] [--model file.gguf] [--style examples|tuned] [--facts-only] [--limit N]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("batches") if args.len() >= 3 => batches(&args[1], &args[2], &args[3..]),
        Some("train-data") if args.len() >= 4 => train_data(&args[1], &args[2], &args[3], &args[4..]),
        Some("run") if args.len() >= 3 => run(&args[1], &args[2], &args[3..]),
        _ => Err(USAGE.to_string()),
    };

    if let Err(message) = result {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

/* -------------------------------------------------------------------------- */
/* Cases                                                                       */
/* -------------------------------------------------------------------------- */

struct Case {
    id: String,
    lang: String,
    file: ChangedFile,
    patch: String,
    content: Option<String>,
    /// What the commit's author wrote — a hint about intent, not the target.
    author: String,
    /// The project it came from.
    repo: String,
}

impl Case {
    fn facts(&self) -> FileFacts {
        facts::read(&self.file, &self.patch, self.content.as_deref())
    }
}

fn read_cases(path: &str) -> Result<Vec<Case>, String> {
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let mut cases = Vec::new();

    for (number, line) in BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let value: Value =
            serde_json::from_str(&line).map_err(|e| format!("{path}:{}: {e}", number + 1))?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let count = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0) as u32;

        cases.push(Case {
            id: text("id"),
            lang: text("lang"),
            file: ChangedFile {
                path: text("path"),
                status: text("status"),
                additions: count("additions"),
                deletions: count("deletions"),
                staged: true,
                diff: String::new(),
                original_path: value.get("original_path").and_then(Value::as_str).map(str::to_string),
            },
            patch: text("patch"),
            content: value.get("content").and_then(Value::as_str).map(str::to_string),
            author: text("reference"),
            repo: text("repo"),
        });
    }
    Ok(cases)
}

/// `labels_*.jsonl` files from claude.ai: `{"id": "...", "line": "..."}`.
fn read_labels(dir: &str) -> Result<HashMap<String, String>, String> {
    let mut labels = HashMap::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("{dir}: {e}"))?;

    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        if !name.ends_with(".jsonl") && !name.ends_with(".json") {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        for line in text.lines() {
            // Tolerate the odd code fence or blank line a chat download adds.
            let line = line.trim().trim_start_matches('\u{feff}');
            if !line.starts_with('{') {
                continue;
            }
            match serde_json::from_str::<Value>(line) {
                Ok(value) => {
                    let id = value.get("id").and_then(Value::as_str).unwrap_or_default();
                    let label = value.get("line").and_then(Value::as_str).unwrap_or_default();
                    if !id.is_empty() && !label.trim().is_empty() {
                        labels.insert(id.to_string(), label.trim().to_string());
                    }
                }
                Err(e) => eprintln!("{name}: skipped a line that is not JSON ({e})"),
            }
        }
    }
    Ok(labels)
}

fn writer(path: &Path) -> Result<BufWriter<File>, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    File::create(path)
        .map(BufWriter::new)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn messages_json(messages: &[ChatMessage]) -> Vec<Value> {
    messages
        .iter()
        .map(|m| json!({ "role": m.role, "content": m.content }))
        .collect()
}

fn option<'a>(options: &'a [String], name: &str) -> Option<&'a str> {
    options
        .iter()
        .position(|o| o == name)
        .and_then(|i| options.get(i + 1))
        .map(String::as_str)
}

/* -------------------------------------------------------------------------- */
/* 1. Batches for claude.ai                                                    */
/* -------------------------------------------------------------------------- */

/// Write `<prefix>_NNN.md` files, each holding `size` cases exactly as GitEasy
/// would show them to the model, plus the author's message as a hint. Files
/// GitEasy describes from facts alone (lockfiles, images, bumps…) are skipped:
/// the model never sees those.
fn batches(input: &str, out_dir: &str, options: &[String]) -> Result<(), String> {
    describe::set_prompt_style(PromptStyle::Tuned);
    let size: usize = option(options, "--size").and_then(|s| s.parse().ok()).unwrap_or(100);
    let prefix = option(options, "--prefix").unwrap_or("batch");
    let limit: usize = option(options, "--limit").and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);

    // Languages interleaved, so every batch — and any `--limit` — covers all
    // of them rather than the first few in the file.
    let mut by_lang: BTreeMap<String, Vec<Case>> = BTreeMap::new();
    for case in read_cases(input)? {
        if case.facts().needs_model() {
            by_lang.entry(case.lang.clone()).or_default().push(case);
        }
    }
    let mut queues: Vec<std::vec::IntoIter<Case>> = by_lang.into_values().map(Vec::into_iter).collect();
    let mut cases: Vec<Case> = Vec::new();
    while cases.len() < limit {
        let before = cases.len();
        for queue in queues.iter_mut() {
            if cases.len() >= limit {
                break;
            }
            if let Some(case) = queue.next() {
                cases.push(case);
            }
        }
        if cases.len() == before {
            break;
        }
    }

    let out = PathBuf::from(out_dir);
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;

    let files = cases.len().div_ceil(size);
    for (number, chunk) in cases.chunks(size).enumerate() {
        let name = if files == 1 {
            prefix.to_string()
        } else {
            format!("{prefix}_{}", number + 1)
        };
        let mut file = writer(&out.join(format!("{name}.md")))?;
        writeln!(file, "# {name} — {} cases\n", chunk.len()).map_err(|e| e.to_string())?;
        writeln!(file, "Write the labels file `labels_{name}.jsonl` with one line per case below.\n")
            .map_err(|e| e.to_string())?;

        for case in chunk {
            let facts = case.facts();
            let prompt = describe::file_messages(&facts)
                .last()
                .map(|m| m.content.clone())
                .unwrap_or_default();
            writeln!(
                file,
                "## case {}\nAuthor's original message (hint about intent only): {}\n\n```text\n{}\n```\n",
                case.id,
                case.author,
                prompt.replace("```", "` ` `")
            )
            .map_err(|e| e.to_string())?;
        }
        file.flush().map_err(|e| e.to_string())?;
    }

    eprintln!(
        "{} cases needing the model -> {} files of up to {size} in {out_dir}",
        cases.len(),
        cases.len().div_ceil(size)
    );
    Ok(())
}

/* -------------------------------------------------------------------------- */
/* 2. Fine-tuning data                                                         */
/* -------------------------------------------------------------------------- */

/// The training set: GitEasy's tuned prompt for each case, answered with
/// claude.ai's line — cleaned and checked exactly as a model's line is, so the
/// model only learns lines the app itself would accept.
fn train_data(input: &str, labels_dir: &str, output: &str, options: &[String]) -> Result<(), String> {
    describe::set_prompt_style(PromptStyle::Tuned);
    let labels = read_labels(labels_dir)?;
    let cases = read_cases(input)?;

    // `--val <file>` holds back a share of the cases to watch the fine-tune on
    // lines it never trained on. Whole projects are held back (the same ones
    // every time), so validation is code the model has not seen, as for a
    // real user; by commit, a project's other commits would leak its names.
    let val_share: f64 = option(options, "--val-share").and_then(|s| s.parse().ok()).unwrap_or(0.08);
    let mut val_out = match option(options, "--val") {
        Some(path) => Some(writer(Path::new(path))?),
        None => None,
    };
    let held_back = |case: &Case| {
        let key = if case.repo.is_empty() { &case.id } else { &case.repo };
        let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
        (hash % 10_000) as f64 / 10_000.0 < val_share
    };

    let mut out = writer(Path::new(output))?;
    let mut kept = 0usize;
    let mut validation = 0usize;
    let mut dropped: BTreeMap<&'static str, usize> = BTreeMap::new();

    for case in &cases {
        let Some(label) = labels.get(&case.id) else {
            *dropped.entry("no_label").or_default() += 1;
            continue;
        };
        let facts = case.facts();
        if !facts.needs_model() {
            *dropped.entry("described_from_facts").or_default() += 1;
            continue;
        }

        let answer = describe::clean(label, &facts);
        match describe::check(&answer, &facts, &[]) {
            // Grounding is a soft check in the app too: a good line can say
            // what a change does without repeating an identifier.
            Ok(()) | Err("not_grounded") => {}
            Err(problem) => {
                *dropped.entry(problem).or_default() += 1;
                continue;
            }
        }

        let mut messages = messages_json(&describe::file_messages(&facts));
        messages.push(json!({ "role": "assistant", "content": answer }));
        let record = json!({ "id": case.id, "lang": case.lang, "messages": messages });
        match val_out.as_mut() {
            Some(val) if held_back(case) => {
                writeln!(val, "{record}").map_err(|e| e.to_string())?;
                validation += 1;
            }
            _ => {
                writeln!(out, "{record}").map_err(|e| e.to_string())?;
                kept += 1;
            }
        }
    }

    out.flush().map_err(|e| e.to_string())?;
    if let Some(val) = val_out.as_mut() {
        val.flush().map_err(|e| e.to_string())?;
    }
    eprintln!(
        "{} labels found; {kept} for training, {validation} held back for validation, of {} cases; dropped {:?}",
        labels.len(),
        cases.len(),
        dropped
    );
    Ok(())
}

/* -------------------------------------------------------------------------- */
/* 3. The accuracy test                                                        */
/* -------------------------------------------------------------------------- */

/// Every case through the app's write → check → retry path, recording what
/// came out, where it came from and how long it took. `score.py` turns the
/// results into the report.
fn run(input: &str, output: &str, options: &[String]) -> Result<(), String> {
    // Absolute, because the engine runs from its own folder.
    let model = match option(options, "--model") {
        Some(path) => Some(
            std::fs::canonicalize(path)
                .map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\")))
                .map_err(|e| format!("model {path}: {e}"))?,
        ),
        None => None,
    };
    let style = match option(options, "--style") {
        Some("tuned") => PromptStyle::Tuned,
        _ => PromptStyle::Examples,
    };
    let facts_only = options.iter().any(|o| o == "--facts-only");
    let limit: usize = option(options, "--limit").and_then(|n| n.parse().ok()).unwrap_or(usize::MAX);
    let labels = match option(options, "--labels") {
        Some(dir) => read_labels(dir)?,
        None => HashMap::new(),
    };

    describe::set_prompt_style(style);
    if let Some(path) = &model {
        server::use_model_file(path.clone());
    }

    let cases = read_cases(input)?;
    let lease = if facts_only {
        None
    } else {
        let started = Instant::now();
        let lease = server::acquire()
            .map_err(|e| format!("{} {}", e.message, e.detail.unwrap_or_default()))?;
        eprintln!("engine ready in {:.1}s", started.elapsed().as_secs_f32());
        Some(lease)
    };

    let mut out = writer(Path::new(output))?;
    let total = cases.len().min(limit);

    for (index, case) in cases.iter().take(limit).enumerate() {
        let facts = case.facts();
        let facts_line = facts.sentence();
        let started = Instant::now();

        let (line, source, attempted) = match &lease {
            Some(lease) if facts.needs_model() => describe::describe_one(lease, &facts, &[]),
            _ => (facts_line.clone(), "facts", Default::default()),
        };
        let ms = started.elapsed().as_millis() as u64;

        let record = json!({
            "id": case.id,
            "lang": case.lang,
            "path": case.file.path,
            "reference": labels.get(&case.id).cloned().unwrap_or_else(|| case.author.clone()),
            "reference_source": if labels.contains_key(&case.id) { "claude" } else { "author" },
            "line": line,
            "source": source,
            "facts_line": facts_line,
            "needs_model": facts.needs_model(),
            "attempts": attempted.attempts,
            "rejected": attempted.rejected,
            "raw": attempted.raw,
            "keywords": facts.keywords(),
            "names": code_names(&line, &facts),
            "ms": ms,
        });
        writeln!(out, "{record}").map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;

        eprintln!("[{}/{}] {:>5}ms {:<6} {}", index + 1, total, ms, source, line);
    }

    server::shutdown();
    Ok(())
}

/// The code-like names in `line`, each with whether the file contains it —
/// the scorer counts the ones that are not as hallucinations.
fn code_names(line: &str, facts: &FileFacts) -> Vec<Value> {
    line.split_whitespace()
        .map(|token| {
            token
                .trim_matches(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':' || c == '$'))
                .to_string()
        })
        .filter(|token| {
            let chars: Vec<char> = token.chars().collect();
            token.len() >= 3
                && (token.contains('_')
                    || token.contains("::")
                    || chars.windows(2).any(|p| p[0].is_lowercase() && p[1].is_uppercase()))
        })
        .map(|token| {
            let found = facts.haystack.contains(&token.to_ascii_lowercase());
            json!({ "name": token, "in_file": found })
        })
        .collect()
}
