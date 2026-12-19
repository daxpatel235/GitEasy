//! Writing the commit: one line per file.
//!
//! The commit message is nothing but those lines — `path: description` for
//! each file, the biggest change first, since Git and GitHub take the first
//! line as the title. For every file:
//!
//! 1. The facts are read from its diff and the file's brief from the whole
//!    file ([`facts`]), and an offline line is built from them straight away,
//!    so the dialog is never empty.
//! 2. If the file needs it and the model is available, the model is shown the
//!    brief, the facts and the trimmed diff and writes one full line, streamed
//!    as it goes.
//! 3. The line is checked. It is rejected if it is too short or vague, names
//!    something that does not appear in the file, or repeats the line already
//!    written for another file. A rejected line is sent back once with what
//!    was wrong; if the second attempt fails too, the offline line is used.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

use serde::Serialize;

use super::facts::{self, FileFacts};
use super::install;
use super::server::{self, ChatMessage, ChatOptions, Lease};
use crate::models::ChangedFile;

/// Each run takes a number; starting a new run or closing the dialog moves the
/// counter on, which tells the old run to stop at its next step.
static RUN: AtomicU64 = AtomicU64::new(0);

pub fn cancel() {
    RUN.fetch_add(1, Ordering::SeqCst);
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum DescribeEvent {
    /// The offline line for every file, sent first so every row has something
    /// in it from the very first frame.
    Drafts { files: Vec<FileDraft> },
    /// starting | ready | off | missing | unsupported | failed
    Engine { state: &'static str, message: Option<String> },
    /// The model has started (or restarted) writing this file's line.
    FileStart { path: String },
    /// The next piece of text for this file's line.
    FileText { path: String, text: String },
    /// This file's line is final. `source` is "model" or "facts".
    FileDone { path: String, description: String, source: &'static str },
    Finished,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDraft {
    pub path: String,
    pub description: String,
    /// Whether the model will be asked to write this one.
    pub needs_model: bool,
}

/// One changed file, as the describer needs it.
pub struct FileInput {
    pub file: ChangedFile,
    /// Its raw patch.
    pub patch: String,
    /// The whole file as it now stands; none for a deleted or unreadable file.
    pub content: Option<String>,
}

pub struct Request {
    /// The files, in the order the dialog lists them.
    pub files: Vec<FileInput>,
    /// Lines the result must not repeat: the other files' current lines, and
    /// this file's own when the person asked for a different one.
    pub avoid: Vec<String>,
    /// Asked for again: vary the wording more.
    pub fresh: bool,
    pub use_model: bool,
}

pub fn run(request: Request, mut emit: impl FnMut(DescribeEvent)) {
    let run_id = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    let live = move || RUN.load(Ordering::SeqCst) == run_id;

    let all_facts: Vec<FileFacts> = request
        .files
        .iter()
        .map(|input| facts::read(&input.file, &input.patch, input.content.as_deref()))
        .collect();

    emit(DescribeEvent::Drafts {
        files: all_facts
            .iter()
            .map(|f| FileDraft {
                path: f.path.clone(),
                description: f.sentence(),
                needs_model: request.use_model && f.needs_model(),
            })
            .collect(),
    });

    let wants_model = all_facts.iter().any(FileFacts::needs_model);
    let lease = if !request.use_model {
        emit(engine("off", None));
        None
    } else if !install::supported() {
        emit(engine("unsupported", None));
        None
    } else if !install::installed() {
        emit(engine("missing", None));
        None
    } else if !wants_model {
        None
    } else {
        emit(engine("starting", None));
        match server::acquire() {
            Ok(lease) => {
                emit(engine("ready", None));
                Some(lease)
            }
            Err(error) => {
                emit(engine("failed", Some(error.message)));
                None
            }
        }
    };

    let mut written: Vec<String> = request.avoid.iter().map(|s| normalise(s)).collect();

    for fact in &all_facts {
        if !live() {
            return;
        }

        let from_model = match &lease {
            Some(lease) if fact.needs_model() => {
                write_file_line(lease, fact, &written, request.fresh, &live, &mut emit).line
            }
            _ => None,
        };
        if !live() {
            return;
        }

        let (description, source) = match from_model {
            Some(line) => (line, "model"),
            None => (fact.sentence(), "facts"),
        };

        written.push(normalise(&description));
        emit(DescribeEvent::FileDone {
            path: fact.path.clone(),
            description,
            source,
        });
    }

    if live() {
        emit(DescribeEvent::Finished);
    }
}

fn engine(state: &'static str, message: Option<String>) -> DescribeEvent {
    DescribeEvent::Engine { state, message }
}

/* -------------------------------------------------------------------------- */
/* One file                                                                    */
/* -------------------------------------------------------------------------- */

const FILE_INSTRUCTIONS: &str = "You write the per-file lines of a git commit message.\n\
For the one file you are shown, reply with exactly one line saying what changed in that file.\n\
Rules:\n\
- Start with an imperative verb: Add, Fix, Remove, Rename, Move, Replace, Extract, Handle, Validate, Retry, Simplify, Update.\n\
- One full line of 10 to 20 words: what changed and where, then its effect.\n\
- Give a reason (so…, to…, because…) only when the diff, a comment or the brief shows it. Never guess one.\n\
- When the change touches several places, describe the main change, not a side detail.\n\
- Name the real functions, components, settings or packages involved, spelled exactly as in the code.\n\
- Use the file's brief to understand what the code is, but describe only what this diff changes.\n\
- Never mention anything that is not in the file. Do not mention the file name.\n\
- No quotes, no markdown, no trailing period.";

/// Worked examples, shown before every file. They teach the shape of a good
/// line far better than rules alone, and the engine caches them, so they cost
/// nothing after the first file.
///
/// Raw strings, so the diff lines keep their leading spaces exactly.
const EXAMPLES: [(&str, &str); 3] = [
    (
        r#"File: src/cart/total.js (edited, +1 −1, JavaScript)
About: Price calculations for the shopping cart
Defines: computeTotal, applyDiscount, formatPrice
Facts found in the diff:
- edits inside: computeTotal
Diff:
@@ -12,7 +12,7 @@ export function computeTotal(items) {
   if (!items.length) return 0
-  return items.reduce((sum, item) => sum + item.price, 0)
+  return items.reduce((sum, item) => sum + item.price * item.quantity, 0)
 }"#,
        "Multiply each item's price by its quantity in computeTotal so cart totals count every unit",
    ),
    (
        r#"File: src/components/EmptyCart.tsx (new file, +10, TypeScript (React))
Defines: EmptyCart
Facts found in the diff:
- defines new: EmptyCart
- new imports: react-router-dom
Diff:
@@ -0,0 +1,10 @@
+import { Link } from "react-router-dom";
+
+export function EmptyCart() {
+  return (
+    <div className="empty-cart">
+      <p>Your cart is empty.</p>
+      <Link to="/shop">Browse products</Link>
+    </div>
+  );
+}"#,
        "Add EmptyCart component that tells shoppers their cart is empty and links them back to the shop",
    ),
    (
        r#"File: src/api/client.ts (edited, +4 −1, TypeScript)
About: Thin wrapper around fetch used by every API call
Defines: request, withAuth, AuthError, BASE_URL
Facts found in the diff:
- edits inside: request
- comment added: "retry once when the access token has expired"
Diff:
@@ -40,8 +40,11 @@ async function request(path: string, init: RequestInit) {
   const response = await fetch(BASE_URL + path, withAuth(init));
-  if (response.status === 401) throw new AuthError();
+  // retry once when the access token has expired
+  if (response.status === 401 && (await refreshSession())) {
+    return fetch(BASE_URL + path, withAuth(init));
+  }
   return response;"#,
        "Retry the request once after refreshSession renews an expired token instead of throwing AuthError on 401",
    ),
];

fn file_prompt(fact: &FileFacts) -> String {
    let status = if fact.is_new() {
        "new file".to_string()
    } else if let Some(from) = &fact.original_path {
        format!("moved from {from}")
    } else {
        "edited".to_string()
    };

    let counts = if fact.deletions == 0 {
        format!("+{}", fact.additions)
    } else {
        format!("+{} −{}", fact.additions, fact.deletions)
    };

    let language = if fact.language.is_empty() {
        String::new()
    } else {
        format!(", {}", fact.language)
    };

    // The file's brief: what it is for and what it defines.
    let mut brief = String::new();
    if let Some(about) = &fact.about {
        brief.push_str(&format!("About: {about}\n"));
    }
    if !fact.outline.is_empty() {
        brief.push_str(&format!("Defines: {}\n", fact.outline.join(", ")));
    }

    // Only when the facts found something: "none found" is tokens for nothing.
    let facts = fact.prompt_facts();
    let facts = if facts.starts_with("- (no ") {
        String::new()
    } else {
        format!("Facts found in the diff:\n{facts}\n")
    };

    format!(
        "File: {} ({status}, {counts}{language})\n{brief}{facts}Diff:\n{}",
        fact.path,
        fact.prompt_diff.trim_end()
    )
}

/// How the model is asked.
///
/// The stock model needs the rules and three worked examples in every prompt.
/// A model fine-tuned on GitEasy's own prompts has learnt both, so it gets the
/// short form — the same instructions without the examples — which is several
/// hundred fewer tokens for the CPU to read per file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptStyle {
    Examples,
    Tuned,
}

/// 0 = Examples, 1 = Tuned. Starts as whatever the shipped model expects;
/// the accuracy test switches it to compare models.
static PROMPT_STYLE: AtomicU8 = AtomicU8::new(if install::MODEL_IS_TUNED { 1 } else { 0 });

pub fn set_prompt_style(style: PromptStyle) {
    PROMPT_STYLE.store(if style == PromptStyle::Tuned { 1 } else { 0 }, Ordering::SeqCst);
}

pub fn prompt_style() -> PromptStyle {
    if PROMPT_STYLE.load(Ordering::SeqCst) == 1 {
        PromptStyle::Tuned
    } else {
        PromptStyle::Examples
    }
}

/// The conversation that asks for one file's line, in the current style.
/// Fine-tuning data is built with exactly this (in the tuned style), so the
/// model is trained on the prompts it will be given.
pub fn file_messages(fact: &FileFacts) -> Vec<ChatMessage> {
    let mut messages = vec![ChatMessage::system(FILE_INSTRUCTIONS)];
    if prompt_style() == PromptStyle::Examples {
        for (question, answer) in EXAMPLES {
            // Should a checkout ever turn the source's line endings into CRLF,
            // the examples still reach the model as plain diffs.
            messages.push(ChatMessage::user(question.replace('\r', "")));
            messages.push(ChatMessage::assistant(answer));
        }
    }
    messages.push(ChatMessage::user(file_prompt(fact)));
    messages
}

/// What happened while writing one file's line — for the accuracy test.
#[derive(Debug, Clone, Default)]
pub struct Attempted {
    /// The accepted line, or `None` when the facts line has to be used.
    pub line: Option<String>,
    pub attempts: usize,
    /// Why each rejected attempt was rejected: too_short, vague, invented,
    /// repeats, not_grounded.
    pub rejected: Vec<String>,
    /// What the model actually wrote each time, before cleaning.
    pub raw: Vec<String>,
}

/// The accuracy test's way in: one file, the full write → check → retry path,
/// with nothing streamed anywhere.
pub fn describe_one(lease: &Lease, fact: &FileFacts, written: &[String]) -> (String, &'static str, Attempted) {
    let attempted = write_file_line(lease, fact, written, false, &|| true, &mut |_| {});
    match &attempted.line {
        Some(line) => (line.clone(), "model", attempted),
        None => (fact.sentence(), "facts", attempted),
    }
}

/// Clean a line the way a model's line is cleaned. Public for the data builder.
pub fn clean(raw: &str, fact: &FileFacts) -> String {
    clean_line(raw, fact)
}

/// Check a line the way a model's line is checked: `Err` names the problem.
/// The data builder uses it to drop human messages GitEasy would reject.
pub fn check(line: &str, fact: &FileFacts, written: &[String]) -> Result<(), &'static str> {
    check_line(line, fact, written).map_err(|problem| problem.code())
}

fn write_file_line(
    lease: &Lease,
    fact: &FileFacts,
    written: &[String],
    fresh: bool,
    live: &dyn Fn() -> bool,
    emit: &mut dyn FnMut(DescribeEvent),
) -> Attempted {
    const ATTEMPTS: usize = 2;
    let mut messages = file_messages(fact);
    let mut report = Attempted::default();

    for attempt in 0..ATTEMPTS {
        if !live() {
            return report;
        }
        report.attempts = attempt + 1;
        emit(DescribeEvent::FileStart { path: fact.path.clone() });

        let path = fact.path.clone();
        let options = ChatOptions {
            // A 20-word line is about 30 tokens; room for one long word more.
            max_tokens: 64,
            temperature: if fresh || attempt > 0 { 0.7 } else { 0.2 },
        };

        let answer = server::chat(lease, &messages, options, |piece| {
            if !live() {
                return false;
            }
            emit(DescribeEvent::FileText {
                path: path.clone(),
                text: piece.to_string(),
            });
            true
        });
        let Ok(raw) = answer else {
            report.rejected.push("no_answer".into());
            return report;
        };
        report.raw.push(raw.clone());

        let line = correct_names(&clean_line(&raw, fact), fact);

        match check_line(&line, fact, written) {
            // Being about this file is checked by matching names, which a good
            // paraphrase ("the line height of #subscribe-instructions") can
            // miss. The accuracy test showed asking again for that alone makes
            // the line worse far more often than better, so it is kept;
            // invented names, vagueness and repeats are still sent back.
            Ok(()) | Err(Problem::NotGrounded) => {
                report.line = Some(line);
                return report;
            }
            Err(problem) => {
                report.rejected.push(problem.code().into());
                messages.push(ChatMessage::assistant(raw.trim().to_string()));
                messages.push(ChatMessage::user(problem.hint(fact)));
            }
        }
    }

    report
}

/* -------------------------------------------------------------------------- */
/* Checking a line                                                             */
/* -------------------------------------------------------------------------- */

#[derive(Debug, PartialEq, Eq)]
enum Problem {
    TooShort,
    TooLong,
    Vague,
    Invented(String),
    Repeats,
    NotGrounded,
}

impl Problem {
    fn code(&self) -> &'static str {
        match self {
            Problem::TooShort => "too_short",
            Problem::TooLong => "too_long",
            Problem::Vague => "vague",
            Problem::Invented(_) => "invented",
            Problem::Repeats => "repeats",
            Problem::NotGrounded => "not_grounded",
        }
    }

    fn hint(&self, fact: &FileFacts) -> String {
        let names = fact_names(fact);
        let examples = if names.is_empty() {
            String::new()
        } else {
            format!(" — for example {}", names.join(", "))
        };

        match self {
            Problem::TooShort => {
                "Too short. Write one complete line of 10 to 20 words: what changed, where, and its effect.".into()
            }
            Problem::TooLong => {
                "Too long. Rewrite it as one line of 10 to 20 words: the change itself, then its effect.".into()
            }
            Problem::Vague => format!("Too vague. Say exactly what changed{examples}."),
            Problem::Invented(name) => format!(
                "{name} does not appear in this diff. Rewrite the line using only names that appear in the diff."
            ),
            Problem::Repeats => {
                "That is almost the same as the line written for another file. Describe what is specific to this file.".into()
            }
            Problem::NotGrounded => format!("Name what actually changed{examples}."),
        }
    }
}

/// The shortest line accepted. The target is 10 to 20 words; under 6 is a
/// label, not a description.
pub const MIN_WORDS: usize = 6;

/// The longest line accepted. The target is 10 to 20; a little slack keeps a
/// good 22-word line from being thrown away.
pub const MAX_WORDS: usize = 24;

/// The longest line kept, in characters — a safety net only; `MAX_WORDS`
/// sends long lines back to be rewritten rather than cut.
pub const MAX_LINE_CHARS: usize = 200;

/// Words that say nothing about what changed.
const VAGUE_WORDS: [&str; 36] = [
    "update", "updated", "updates", "change", "changed", "changes", "modify", "modified", "edit",
    "edited", "code", "file", "files", "minor", "small", "some", "various", "the", "a", "an", "to",
    "in", "of", "and", "for", "this", "make", "made", "improve", "improvements", "refactor",
    "logic", "functionality", "tweaks", "cleanup", "stuff",
];

fn check_line(line: &str, fact: &FileFacts, written: &[String]) -> Result<(), Problem> {
    let words = word_list(line);
    // A full line, not a label: "Fix parser" tells a reviewer nothing.
    if words.len() < MIN_WORDS {
        return Err(Problem::TooShort);
    }
    // A run-on line would otherwise be cut off mid-sentence.
    if words.len() > MAX_WORDS {
        return Err(Problem::TooLong);
    }

    if words.iter().all(|w| VAGUE_WORDS.contains(&w.as_str())) {
        return Err(Problem::Vague);
    }

    for token in line.split_whitespace() {
        let token = token
            .trim_matches(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':' || c == '$'))
            .trim_end_matches("()");
        if looks_like_identifier(token) && !fact.haystack.contains(&token.to_ascii_lowercase()) {
            return Err(Problem::Invented(token.to_string()));
        }
    }

    for other in written {
        if similarity(&words, &word_list(other)) >= 0.75 {
            return Err(Problem::Repeats);
        }
    }

    let keywords = fact.keywords();
    let lower = line.to_ascii_lowercase();
    if !keywords.is_empty() && !keywords.iter().any(|k| lower.contains(k.as_str())) {
        return Err(Problem::NotGrounded);
    }

    Ok(())
}

/// Names that are written like code but are ordinary words in a sentence.
const KNOWN_WORDS: [&str; 24] = [
    "javascript", "typescript", "github", "gitlab", "macos", "ios", "iphone", "ipad", "oauth",
    "youtube", "postgresql", "mysql", "mongodb", "graphql", "websocket", "websockets", "nodejs",
    "vscode", "powershell", "linkedin", "paypal", "wordpress", "jquery", "devops",
];

/// A token written like code — `refreshToken`, `load_user`, `git::status` —
/// rather than an English word. Those must appear in the diff.
fn looks_like_identifier(token: &str) -> bool {
    if token.len() < 3 || !token.chars().any(|c| c.is_alphabetic()) {
        return false;
    }
    if KNOWN_WORDS.contains(&token.to_ascii_lowercase().as_str()) {
        return false;
    }
    if token.contains("::") || token.contains('_') && token.chars().any(|c| c.is_alphabetic()) {
        return true;
    }
    // camelCase: a lowercase letter directly followed by an uppercase one.
    let chars: Vec<char> = token.chars().collect();
    chars.windows(2).any(|pair| pair[0].is_lowercase() && pair[1].is_uppercase())
}

/* -------------------------------------------------------------------------- */
/* Correcting a misspelled name                                                */
/* -------------------------------------------------------------------------- */

/// A small model copies long names imperfectly: `is_ee_inf` for
/// `is_ieee_inf`, `RepeatingMigrationInterface` for
/// `RepeatableMigrationInterface`. A name that is not in the change but is
/// within a few letters of exactly one name that is gets that name's real
/// spelling, so a good line is not thrown away for a typo. A name with no
/// close match is left alone, for the check to reject as invented.
fn correct_names(line: &str, fact: &FileFacts) -> String {
    let mut out: Vec<String> = Vec::new();
    for word in line.split(' ') {
        let core = word
            .trim_matches(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':' || c == '$'))
            .trim_end_matches("()");
        let fixed = if !core.contains("::")
            && looks_like_identifier(core)
            && !fact.haystack.contains(&core.to_ascii_lowercase())
        {
            closest_name(core, &fact.names).map(|real| word.replacen(core, real, 1))
        } else {
            None
        };
        out.push(fixed.unwrap_or_else(|| word.to_string()));
    }
    out.join(" ")
}

/// The one name within reach of `wrong`, if exactly one is closest.
fn closest_name<'a>(wrong: &str, names: &'a [String]) -> Option<&'a str> {
    let wrong = wrong.to_ascii_lowercase();
    let len = wrong.chars().count();
    // Short names are too easily confused with another real name.
    let reach = match len {
        0..=4 => return None,
        5 => 1,
        6..=19 => 2,
        _ => len * 15 / 100,
    };

    let mut best: Option<(usize, &str)> = None;
    let mut tied = false;
    for name in names {
        let candidate = name.to_ascii_lowercase();
        if candidate.len().abs_diff(len) > reach {
            continue;
        }
        let distance = edit_distance(&wrong, &candidate);
        if distance == 0 || distance > reach {
            continue;
        }
        match best {
            Some((d, other)) if distance == d && !other.eq_ignore_ascii_case(name) => tied = true,
            Some((d, _)) if distance >= d => {}
            _ => {
                best = Some((distance, name.as_str()));
                tied = false;
            }
        }
    }
    if tied {
        None
    } else {
        best.map(|(_, name)| name)
    }
}

/// Levenshtein distance between two ASCII-lowercased names.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut previous = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let current = row[j];
            row[j] = if a[i - 1] == b[j - 1] {
                previous
            } else {
                1 + previous.min(row[j]).min(row[j - 1])
            };
            previous = current;
        }
    }
    row[b.len()]
}

fn word_list(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '_')
                .to_ascii_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Share of words two lines have in common (Jaccard), 0.0–1.0.
fn similarity(a: &[String], b: &[String]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let shared = a.iter().filter(|w| b.contains(w)).count();
    let union = a.len() + b.iter().filter(|w| !a.contains(w)).count();
    shared as f32 / union as f32
}

fn normalise(text: &str) -> String {
    word_list(text).join(" ")
}

/// Up to four names from the facts, as written, for a retry hint.
fn fact_names(fact: &FileFacts) -> Vec<String> {
    fact.added_symbols
        .iter()
        .chain(fact.changed_symbols.iter())
        .chain(fact.removed_symbols.iter())
        .chain(fact.keys.iter())
        .chain(fact.headings.iter())
        .chain(fact.added_imports.iter())
        .take(4)
        .cloned()
        .collect()
}

/* -------------------------------------------------------------------------- */
/* Cleaning a line                                                             */
/* -------------------------------------------------------------------------- */

/// Third-person and past forms a model sometimes opens with, and the
/// imperative a commit line uses instead.
const VERB_FORMS: [(&str, &str); 44] = [
    ("adds", "Add"), ("added", "Add"), ("updates", "Update"), ("updated", "Update"),
    ("removes", "Remove"), ("removed", "Remove"), ("fixes", "Fix"), ("fixed", "Fix"),
    ("renames", "Rename"), ("renamed", "Rename"), ("changes", "Change"), ("changed", "Change"),
    ("introduces", "Introduce"), ("introduced", "Introduce"), ("replaces", "Replace"),
    ("replaced", "Replace"), ("moves", "Move"), ("moved", "Move"), ("refactors", "Refactor"),
    ("refactored", "Refactor"), ("implements", "Implement"), ("implemented", "Implement"),
    ("improves", "Improve"), ("improved", "Improve"), ("creates", "Create"), ("created", "Create"),
    ("deletes", "Delete"), ("deleted", "Delete"), ("extracts", "Extract"), ("extracted", "Extract"),
    ("bumps", "Bump"), ("bumped", "Bump"), ("converts", "Convert"), ("converted", "Convert"),
    ("simplifies", "Simplify"), ("simplified", "Simplify"), ("handles", "Handle"),
    ("handled", "Handle"), ("validates", "Validate"), ("validated", "Validate"),
    ("defines", "Define"), ("defined", "Define"), ("exports", "Export"), ("exported", "Export"),
];

fn clean_line(raw: &str, fact: &FileFacts) -> String {
    let first = raw.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");

    let mut line = first
        .trim_start_matches(['-', '*', '•'])
        .trim()
        .trim_matches(['"', '\'', '`'])
        .trim()
        .to_string();

    // A model that echoes the file name first: "auth.ts: Add …"
    for prefix in [fact.path.as_str(), fact.name()] {
        if let Some(head) = line.get(..prefix.len()) {
            if head.eq_ignore_ascii_case(prefix) {
                line = line[prefix.len()..].trim_start_matches([':', '-', ' ']).to_string();
                break;
            }
        }
    }

    for opener in ["this file ", "this change ", "this commit ", "the file ", "in this file, ", "this diff "] {
        if let Some(head) = line.get(..opener.len()) {
            if head.eq_ignore_ascii_case(opener) {
                line = line[opener.len()..].to_string();
                break;
            }
        }
    }

    // "adds x" / "Added x" → "Add x"
    if let Some((first_word, rest)) = line.split_once(' ') {
        let lower = first_word.to_ascii_lowercase();
        if let Some((_, imperative)) = VERB_FORMS.iter().find(|(form, _)| *form == lower) {
            line = format!("{imperative} {rest}");
        }
    }

    let line = line.trim().trim_end_matches(['.', ';', ',']).trim();
    facts::truncate_words(&facts::sentence_case(line), MAX_LINE_CHARS)
}
#[cfg(test)]
mod tests {
    use super::*;

    fn fact(path: &str, patch: &str) -> FileFacts {
        let file = ChangedFile {
            path: path.into(),
            status: "modified".into(),
            additions: 2,
            deletions: 1,
            staged: true,
            diff: String::new(),
            original_path: None,
        };
        facts::read(&file, patch, None)
    }

    const AUTH_PATCH: &str = "@@ -1,3 +1,4 @@ export class Auth {\n+export function refreshToken() {\n-  return null\n+  return decode(token)\n";

    #[test]
    fn cleans_echoed_names_and_tenses() {
        let f = fact("src/auth.ts", AUTH_PATCH);
        assert_eq!(clean_line("auth.ts: adds refreshToken helper.", &f), "Add refreshToken helper");
        assert_eq!(clean_line("\"This file updated the Auth class\"", &f), "Update the Auth class");
        assert_eq!(clean_line("- Fix token decoding\nextra line", &f), "Fix token decoding");
    }

    #[test]
    fn rejects_invented_names() {
        let f = fact("src/auth.ts", AUTH_PATCH);
        assert_eq!(
            check_line("Add fetchUserProfile to the Auth class", &f, &[]),
            Err(Problem::Invented("fetchUserProfile".into()))
        );
        assert_eq!(check_line("Add refreshToken to the Auth class", &f, &[]), Ok(()));
    }

    #[test]
    fn rejects_vague_and_repeated_lines() {
        let f = fact("src/auth.ts", AUTH_PATCH);
        assert_eq!(check_line("Fix it", &f, &[]), Err(Problem::TooShort));
        assert_eq!(
            check_line(
                "Add refreshToken to the Auth class so that every single request made by the client can refresh its token before it expires and then retry the call",
                &f,
                &[]
            ),
            Err(Problem::TooLong)
        );
        assert_eq!(
            check_line("Update the code and make some changes", &f, &[]),
            Err(Problem::Vague)
        );
        let written = vec![normalise("Add refreshToken to the Auth class")];
        assert_eq!(
            check_line("Add refreshToken to the Auth class", &f, &written),
            Err(Problem::Repeats)
        );
    }

    #[test]
    fn a_line_must_be_about_this_file() {
        let f = fact("src/auth.ts", AUTH_PATCH);
        assert_eq!(
            check_line("Return the decoded value early when nothing is cached", &f, &[]),
            Err(Problem::NotGrounded)
        );
        // A paraphrase of `refreshToken` still counts.
        assert_eq!(check_line("Refresh the token before it expires", &f, &[]), Ok(()));
    }

    #[test]
    fn names_from_the_rest_of_the_file_are_not_invented() {
        let file = ChangedFile {
            path: "src/auth.ts".into(),
            status: "modified".into(),
            additions: 2,
            deletions: 1,
            staged: true,
            diff: String::new(),
            original_path: None,
        };
        let content = "/** Session handling for the web app. */\nexport function validateToken(t) {}\nexport function refreshToken() {}\n";
        let f = facts::read(&file, AUTH_PATCH, Some(content));
        assert_eq!(f.about.as_deref(), Some("Session handling for the web app."));
        assert!(f.outline.contains(&"validateToken".to_string()));
        assert_eq!(
            check_line("Call validateToken before refreshToken returns the decoded session", &f, &[]),
            Ok(())
        );
    }

    #[test]
    fn misspelled_names_are_corrected_to_the_real_one() {
        let patch = "@@ -1,2 +1,2 @@\n-#if defined(SOLARIS)\n+#if defined(SOLARIS) || defined(UNIX_SOLARIS)\n #define is_ieee_inf(x) isinf(x)\n";
        let f = fact("core/fpbasis.c", patch);
        assert_eq!(
            correct_names("Check UNIX_SOLARIS in is_ee_inf as well", &f),
            "Check UNIX_SOLARIS in is_ieee_inf as well"
        );
        // Nothing close: left for the check to reject.
        assert_eq!(
            correct_names("Call parseFloatingValue here", &f),
            "Call parseFloatingValue here"
        );
        assert_eq!(edit_distance("thrust", "thrift"), 2);
    }

    #[test]
    fn identifiers_are_told_from_words() {
        assert!(looks_like_identifier("refreshToken"));
        assert!(looks_like_identifier("load_user"));
        assert!(looks_like_identifier("git::status"));
        assert!(!looks_like_identifier("Refresh"));
        assert!(!looks_like_identifier("token"));
        assert!(!looks_like_identifier("GitHub"));
    }
}
