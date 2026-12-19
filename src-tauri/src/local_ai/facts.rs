//! What a diff certainly says, without guessing.
//!
//! For each file this pulls out the names that changed — functions, classes,
//! imports, dependency versions, settings, headings, test cases — straight
//! from the added and removed lines. Those facts do three jobs:
//!
//! 1. They are handed to the model, so a small model describes the real names
//!    instead of inventing plausible ones.
//! 2. They are what a model's line is checked against: a line that mentions
//!    none of them, or names something the diff does not contain, is rejected.
//! 3. They make the offline description, used when the model is not
//!    installed, is switched off, or could not produce a good line.
//!
//! Some files are described from the facts alone even when the model is
//! available — lockfiles, images, deletions, pure renames, dependency bumps —
//! because there the facts are already the whole, exact story.

use crate::models::ChangedFile;

/// How much of a diff the model is shown, in bytes. Enough to understand a
/// change, small enough that a CPU reads it in a second or two.
const PROMPT_DIFF_BYTES: usize = 2_400;

/// At most this many names per list, so the line stays a line.
const MAX_NAMES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Code,
    Test,
    Docs,
    Style,
    Config,
    Manifest,
    Lockfile,
    Asset,
    Generated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepChange {
    Added { name: String, version: String },
    Removed { name: String },
    Changed { name: String, from: String, to: String },
}

#[derive(Debug, Clone)]
pub struct FileFacts {
    pub path: String,
    /// added | modified | deleted | renamed | untracked
    pub status: String,
    pub original_path: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub kind: Kind,
    pub language: &'static str,
    pub binary: bool,
    pub whitespace_only: bool,

    pub added_symbols: Vec<String>,
    pub removed_symbols: Vec<String>,
    /// Defined on both sides (its signature changed) or named in a hunk
    /// header (code inside it changed).
    pub changed_symbols: Vec<String>,
    pub added_imports: Vec<String>,
    pub removed_imports: Vec<String>,
    pub dependencies: Vec<DepChange>,
    /// The project's own version, when a manifest or config bumps it.
    pub version_bump: Option<(String, String)>,
    pub keys: Vec<String>,
    pub headings: Vec<String>,
    pub tests: Vec<String>,
    /// Comments the change added — often the "why".
    pub notes: Vec<String>,

    /// The file's brief, read from the whole file as it now stands: what its
    /// header comment or docstring says it is for…
    pub about: Option<String>,
    /// …and what it defines, top level first. Gives the model the context a
    /// diff alone lacks: what the code around the change is.
    pub outline: Vec<String>,

    /// The diff, trimmed for the prompt.
    pub prompt_diff: String,
    /// Everything the diff contains, lowercased, for checking that a name the
    /// model used really appears in it.
    pub haystack: String,
    /// Every word-like name in the diff and the file, spelled as written: what
    /// a slightly misspelled name in the model's line is corrected to.
    pub names: Vec<String>,
}

impl FileFacts {
    pub fn is_new(&self) -> bool {
        self.status == "added" || self.status == "untracked"
    }

    pub fn is_deleted(&self) -> bool {
        self.status == "deleted"
    }

    /// The file name, as it appears in a sentence.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// Whether the model has anything to add over the facts.
    pub fn needs_model(&self) -> bool {
        if self.binary || self.whitespace_only || self.is_deleted() {
            return false;
        }
        if matches!(self.kind, Kind::Lockfile | Kind::Asset | Kind::Generated | Kind::Manifest) {
            return false;
        }
        // A pure rename has no content to describe.
        if self.original_path.is_some() && self.additions + self.deletions == 0 {
            return false;
        }
        !self.prompt_diff.trim().is_empty()
    }

    /// Every name the facts found, for checking a model's line is about this
    /// file. Split into words as well, so "refresh the token" counts as being
    /// about `refreshToken`.
    pub fn keywords(&self) -> Vec<String> {
        let mut names: Vec<&str> = Vec::new();
        names.extend(self.added_symbols.iter().map(String::as_str));
        names.extend(self.removed_symbols.iter().map(String::as_str));
        names.extend(self.changed_symbols.iter().map(String::as_str));
        names.extend(self.added_imports.iter().map(String::as_str));
        names.extend(self.removed_imports.iter().map(String::as_str));
        names.extend(self.keys.iter().map(String::as_str));
        names.extend(self.headings.iter().map(String::as_str));
        names.extend(self.tests.iter().map(String::as_str));
        for dep in &self.dependencies {
            names.push(match dep {
                DepChange::Added { name, .. }
                | DepChange::Removed { name }
                | DepChange::Changed { name, .. } => name.as_str(),
            });
        }

        let mut out: Vec<String> = Vec::new();
        for name in names {
            let lower = name.to_ascii_lowercase();
            if lower.len() >= 3 && !out.contains(&lower) {
                out.push(lower);
            }
            for word in split_words(name) {
                if word.len() >= 4 && !STOP_WORDS.contains(&word.as_str()) && !out.contains(&word) {
                    out.push(word);
                }
            }
        }
        out
    }

    /// The facts as bullet points, for the prompt.
    pub fn prompt_facts(&self) -> String {
        let mut lines: Vec<String> = Vec::new();

        if self.whitespace_only {
            lines.push("only whitespace and indentation changed".into());
        }
        if !self.added_symbols.is_empty() {
            lines.push(format!("defines new: {}", self.added_symbols.join(", ")));
        }
        if !self.removed_symbols.is_empty() {
            lines.push(format!("deletes: {}", self.removed_symbols.join(", ")));
        }
        if !self.changed_symbols.is_empty() {
            lines.push(format!("edits inside: {}", self.changed_symbols.join(", ")));
        }
        if !self.added_imports.is_empty() {
            lines.push(format!("new imports: {}", self.added_imports.join(", ")));
        }
        if !self.removed_imports.is_empty() {
            lines.push(format!("removed imports: {}", self.removed_imports.join(", ")));
        }
        if !self.tests.is_empty() {
            lines.push(format!("test cases: {}", quoted(&self.tests)));
        }
        if !self.headings.is_empty() {
            lines.push(format!("sections: {}", self.headings.join(", ")));
        }
        if !self.keys.is_empty() {
            lines.push(format!("settings: {}", self.keys.join(", ")));
        }
        if let Some((from, to)) = &self.version_bump {
            lines.push(format!("version {from} -> {to}"));
        }
        for dep in &self.dependencies {
            lines.push(match dep {
                DepChange::Added { name, version } => format!("adds dependency {name} {version}"),
                DepChange::Removed { name } => format!("removes dependency {name}"),
                DepChange::Changed { name, from, to } => format!("dependency {name} {from} -> {to}"),
            });
        }
        for note in &self.notes {
            lines.push(format!("comment added: \"{note}\""));
        }

        if lines.is_empty() {
            return "- (no named functions, settings or sections found)".into();
        }
        lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n")
    }

    /// A description built from the facts alone. Always true; as specific as
    /// the facts allow.
    pub fn sentence(&self) -> String {
        let name = self.name().to_string();
        let stem = stem(&self.path);

        let line = if self.binary || self.kind == Kind::Asset {
            if self.is_new() {
                format!("Add {name}")
            } else if self.is_deleted() {
                format!("Remove {name}")
            } else {
                format!("Replace {name}")
            }
        } else if self.kind == Kind::Lockfile {
            if self.is_new() {
                "Add the dependency lockfile".to_string()
            } else if self.is_deleted() {
                "Remove the dependency lockfile".to_string()
            } else {
                "Update locked dependency versions".to_string()
            }
        } else if self.kind == Kind::Generated {
            "Regenerate build output".to_string()
        } else if self.is_deleted() {
            if self.removed_symbols.is_empty() {
                format!("Remove {name} ({} lines)", self.deletions)
            } else {
                format!("Remove {stem}, including {}", list(&self.removed_symbols, 3))
            }
        } else if self.original_path.is_some() && self.additions + self.deletions == 0 {
            format!("Rename from {}", self.original_path.as_deref().unwrap_or_default())
        } else if self.whitespace_only {
            "Reformat whitespace and indentation".to_string()
        } else {
            let body = match self.kind {
                Kind::Manifest | Kind::Config => self.settings_sentence(),
                Kind::Docs => self.docs_sentence(&stem),
                Kind::Test => self.test_sentence(&stem),
                Kind::Style => self.style_sentence(&stem),
                _ => self.code_sentence(&stem),
            };
            match &self.original_path {
                Some(from) => format!("Move from {from} and {}", lower_first(&body)),
                None => body,
            }
        };

        truncate_words(&line, 110)
    }

    fn settings_sentence(&self) -> String {
        let mut parts: Vec<String> = Vec::new();

        if let Some((_, to)) = &self.version_bump {
            parts.push(format!("bump version to {to}"));
        }
        for dep in self.dependencies.iter().take(3) {
            parts.push(match dep {
                DepChange::Added { name, version } if !version.is_empty() => format!("add {name} {version}"),
                DepChange::Added { name, .. } => format!("add {name}"),
                DepChange::Removed { name } => format!("remove {name}"),
                DepChange::Changed { name, to, .. } => format!("update {name} to {to}"),
            });
        }
        if self.dependencies.len() > 3 {
            parts.push(format!("{} more dependency changes", self.dependencies.len() - 3));
        }
        if parts.is_empty() && !self.keys.is_empty() {
            parts.push(format!("change {} {}", list(&self.keys, 3), plural(self.keys.len(), "setting", "settings")));
        }

        if parts.is_empty() {
            if self.is_new() {
                return format!("Add {} configuration", stem(&self.path));
            }
            return format!("Update {} settings", self.name());
        }
        sentence_case(&join_clauses(&parts))
    }

    fn docs_sentence(&self, stem: &str) -> String {
        if self.is_new() {
            if self.headings.is_empty() {
                return format!("Add {stem} documentation");
            }
            return format!("Add {stem} documentation covering {}", list(&self.headings, 3));
        }
        match self.headings.len() {
            0 => format!("Revise {stem} text"),
            1 => format!("Revise the {} section", self.headings[0]),
            _ => format!("Revise the {} sections", list(&self.headings, 3)),
        }
    }

    fn test_sentence(&self, stem: &str) -> String {
        if !self.tests.is_empty() {
            let verb = if self.is_new() { "Add tests" } else { "Cover" };
            return format!("{verb} {}", quoted(&self.tests[..self.tests.len().min(2)]));
        }
        self.code_sentence(stem)
    }

    fn style_sentence(&self, stem: &str) -> String {
        let selectors: Vec<String> = self
            .added_symbols
            .iter()
            .chain(self.changed_symbols.iter())
            .cloned()
            .collect();
        if selectors.is_empty() {
            return format!("Restyle {stem}");
        }
        if self.is_new() {
            return format!("Add styles for {}", list(&selectors, 3));
        }
        format!("Restyle {}", list(&selectors, 3))
    }

    fn code_sentence(&self, stem: &str) -> String {
        if self.is_new() {
            if self.added_symbols.is_empty() {
                return format!("Add {stem} ({} lines)", self.additions);
            }
            return format!("Add {stem} with {}", list(&self.added_symbols, 3));
        }

        let mut parts: Vec<String> = Vec::new();
        if !self.added_symbols.is_empty() {
            parts.push(format!("add {}", list(&self.added_symbols, 3)));
        }
        if !self.removed_symbols.is_empty() {
            parts.push(format!("remove {}", list(&self.removed_symbols, 2)));
        }
        if !self.changed_symbols.is_empty() {
            parts.push(format!("update {}", list(&self.changed_symbols, 3)));
        }
        if parts.len() < 2 && !self.added_imports.is_empty() {
            parts.push(format!("import {}", list(&self.added_imports, 2)));
        }
        if parts.len() < 2 && !self.removed_imports.is_empty() {
            parts.push(format!("drop the {} import", list(&self.removed_imports, 2)));
        }

        if parts.is_empty() {
            return if self.deletions == 0 {
                format!("Add {} lines to {stem}", self.additions)
            } else if self.additions == 0 {
                format!("Remove {} lines from {stem}", self.deletions)
            } else {
                format!("Edit {stem} (+{} −{})", self.additions, self.deletions)
            };
        }
        sentence_case(&join_clauses(&parts[..parts.len().min(3)]))
    }
}

/* -------------------------------------------------------------------------- */
/* Reading a diff                                                              */
/* -------------------------------------------------------------------------- */

/// Read one file's change. `content` is the whole file as it now stands (none
/// for a deleted file); it is where the file's brief comes from.
pub fn read(file: &ChangedFile, patch: &str, content: Option<&str>) -> FileFacts {
    let lower_path = file.path.to_ascii_lowercase();
    let mut binary = false;

    let mut plus: Vec<&str> = Vec::new();
    let mut minus: Vec<&str> = Vec::new();
    let mut contexts: Vec<&str> = Vec::new();
    let mut in_hunk = false;

    for line in patch.lines() {
        if line.starts_with("Binary files") || line.starts_with("GIT binary patch") {
            binary = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("@@") {
            in_hunk = true;
            if let Some(end) = rest.find("@@") {
                let context = rest[end + 2..].trim();
                if !context.is_empty() {
                    contexts.push(context);
                }
            }
            continue;
        }
        // Everything before the first hunk is the header (`diff --git`,
        // `index`, `---`, `+++`), which is not content.
        if !in_hunk {
            continue;
        }
        if let Some(rest) = line.strip_prefix('+') {
            plus.push(rest);
        } else if let Some(rest) = line.strip_prefix('-') {
            minus.push(rest);
        }
    }

    let kind = kind_of(&lower_path, binary);
    let mut facts = FileFacts {
        path: file.path.clone(),
        status: file.status.clone(),
        original_path: file.original_path.clone(),
        additions: file.additions,
        deletions: file.deletions,
        kind,
        language: language_of(&lower_path),
        binary,
        whitespace_only: whitespace_only(&plus, &minus),
        added_symbols: Vec::new(),
        removed_symbols: Vec::new(),
        changed_symbols: Vec::new(),
        added_imports: Vec::new(),
        removed_imports: Vec::new(),
        dependencies: Vec::new(),
        version_bump: None,
        keys: Vec::new(),
        headings: Vec::new(),
        tests: Vec::new(),
        notes: Vec::new(),
        about: None,
        outline: Vec::new(),
        prompt_diff: prompt_diff(patch),
        // Names from anywhere in the file are real, not invented: a line may
        // say which existing helper the change now calls.
        haystack: format!("{}\n{}\n{}", file.path, patch, content.unwrap_or_default())
            .to_ascii_lowercase(),
        names: names_in(&[patch, content.unwrap_or_default()]),
    };

    if binary || matches!(kind, Kind::Asset | Kind::Lockfile | Kind::Generated) {
        return facts;
    }

    if let Some(text) = content {
        facts.about = about(text, kind);
        if !matches!(kind, Kind::Docs | Kind::Config | Kind::Manifest) {
            facts.outline = outline(text, kind == Kind::Style);
        }
    }

    match kind {
        Kind::Manifest | Kind::Config => read_settings(&mut facts, &plus, &minus, kind),
        Kind::Docs => read_headings(&mut facts, &plus, &minus, &contexts),
        _ => read_code(&mut facts, &plus, &minus, &contexts),
    }

    // A name whose old definition was removed but which the file still
    // defines or uses was moved or rewritten, not deleted.
    if let Some(content) = content {
        let removed = std::mem::take(&mut facts.removed_symbols);
        for name in removed {
            if contains_word(content, &name) {
                push_unique(&mut facts.changed_symbols, name);
            } else {
                facts.removed_symbols.push(name);
            }
        }
        facts.changed_symbols.truncate(MAX_NAMES);
    }

    facts
}

/// Whether `word` appears in `text` as a whole word.
fn contains_word(text: &str, word: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

fn read_code(facts: &mut FileFacts, plus: &[&str], minus: &[&str], contexts: &[&str]) {
    let style = facts.kind == Kind::Style;
    let define = |line: &&str| if style { selector(line) } else { definition(line) };

    let plus_defs = unique(plus.iter().filter_map(define));
    let minus_defs = unique(minus.iter().filter_map(define));

    for name in &plus_defs {
        if minus_defs.contains(name) {
            push_unique(&mut facts.changed_symbols, name.clone());
        } else {
            push_unique(&mut facts.added_symbols, name.clone());
        }
    }
    for name in &minus_defs {
        if !plus_defs.contains(name) {
            push_unique(&mut facts.removed_symbols, name.clone());
        }
    }

    // Where the edits sit: the function or class Git named in each hunk
    // header. Skipped for new files — every line is new there.
    if !facts.is_new() {
        for context in contexts {
            if let Some(name) = definition(context).or_else(|| if style { selector(context) } else { None }) {
                if !facts.added_symbols.contains(&name) && !facts.removed_symbols.contains(&name) {
                    push_unique(&mut facts.changed_symbols, name);
                }
            }
        }
    }

    let plus_imports = unique(plus.iter().filter_map(|l| import(l)));
    let minus_imports = unique(minus.iter().filter_map(|l| import(l)));
    for module in &plus_imports {
        if !minus_imports.contains(module) {
            push_unique(&mut facts.added_imports, module.clone());
        }
    }
    for module in &minus_imports {
        if !plus_imports.contains(module) {
            push_unique(&mut facts.removed_imports, module.clone());
        }
    }

    for line in plus {
        if let Some(name) = test_name(line) {
            push_unique(&mut facts.tests, name);
        }
    }
    if facts.tests.is_empty() && facts.kind == Kind::Test {
        // A test file whose cases are functions (`def test_x`, `#[test] fn x`).
        for name in &facts.added_symbols {
            if name.to_ascii_lowercase().starts_with("test") {
                facts.tests.push(name.clone());
            }
        }
    }

    for line in plus {
        if let Some(note) = comment(line) {
            if facts.notes.len() < 2 && !facts.notes.contains(&note) {
                facts.notes.push(note);
            }
        }
    }

    for list in [
        &mut facts.added_symbols,
        &mut facts.removed_symbols,
        &mut facts.changed_symbols,
        &mut facts.added_imports,
        &mut facts.removed_imports,
        &mut facts.tests,
    ] {
        list.truncate(MAX_NAMES);
    }
}

fn read_headings(facts: &mut FileFacts, plus: &[&str], minus: &[&str], contexts: &[&str]) {
    for line in plus.iter().chain(minus.iter()).chain(contexts.iter()) {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            let heading = trimmed.trim_start_matches('#').trim();
            if !heading.is_empty() && heading.len() <= 60 {
                push_unique(&mut facts.headings, heading.to_string());
            }
        }
    }
    facts.headings.truncate(MAX_NAMES);
}

fn read_settings(facts: &mut FileFacts, plus: &[&str], minus: &[&str], kind: Kind) {
    let manifest = kind == Kind::Manifest;

    let mut old: Vec<(String, String)> = Vec::new();
    let mut new: Vec<(String, String)> = Vec::new();

    for (lines, into) in [(minus, &mut old), (plus, &mut new)] {
        for line in lines {
            if let Some((key, value)) = key_value(line) {
                into.push((key, value));
            }
        }
    }

    fn find(list: &[(String, String)], key: &str) -> Option<String> {
        list.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    // The project's own version.
    if let (Some(from), Some(to)) = (find(&old, "version"), find(&new, "version")) {
        if from != to && looks_like_version(&to) {
            facts.version_bump = Some((from, to));
        }
    }

    for (key, value) in &new {
        if key == "version" {
            continue;
        }
        if manifest && looks_like_version(value) {
            let change = match find(&old, key) {
                Some(from) if &from == value => continue,
                Some(from) => DepChange::Changed { name: key.clone(), from, to: value.clone() },
                None => DepChange::Added { name: key.clone(), version: value.clone() },
            };
            if !facts.dependencies.contains(&change) {
                facts.dependencies.push(change);
            }
        } else if find(&old, key).as_ref() != Some(value) {
            push_unique(&mut facts.keys, key.clone());
        }
    }

    for (key, value) in &old {
        if key == "version" {
            continue;
        }
        if find(&new, key).is_none() {
            if manifest && looks_like_version(value) {
                let change = DepChange::Removed { name: key.clone() };
                if !facts.dependencies.contains(&change) {
                    facts.dependencies.push(change);
                }
            } else {
                push_unique(&mut facts.keys, key.clone());
            }
        }
    }

    // Bare lines with no `key: value` shape — `requirements.txt` entries,
    // YAML list items — still count as something that changed.
    if facts.keys.is_empty() && facts.dependencies.is_empty() && manifest {
        for line in plus {
            if let Some(name) = requirement(line) {
                let change = DepChange::Added { name, version: String::new() };
                if !facts.dependencies.contains(&change) {
                    facts.dependencies.push(change);
                }
            }
        }
    }

    facts.keys.truncate(MAX_NAMES);
}

/* -------------------------------------------------------------------------- */
/* The file's brief                                                            */
/* -------------------------------------------------------------------------- */

/// What the file says it is for: its first descriptive comment or docstring
/// (licence headers skipped), or a document's first heading.
fn about(content: &str, kind: Kind) -> Option<String> {
    let mut block: Vec<String> = Vec::new();
    let mut in_docstring: Option<&str> = None;

    for raw in content.lines().take(60) {
        let line = raw.trim();

        if kind == Kind::Docs {
            if let Some(heading) = line.strip_prefix('#') {
                let heading = heading.trim_start_matches('#').trim();
                if !heading.is_empty() {
                    return Some(truncate_words(heading, 120));
                }
            }
            continue;
        }

        // Inside a Python docstring.
        if let Some(quote) = in_docstring {
            let (text, closed) = match line.find(quote) {
                Some(end) => (&line[..end], true),
                None => (line, false),
            };
            if !text.trim().is_empty() {
                block.push(text.trim().to_string());
            }
            if closed {
                in_docstring = None;
                if let Some(found) = finish_block(&mut block) {
                    return Some(found);
                }
            }
            continue;
        }

        if line.is_empty() || line.starts_with("#!") || line.starts_with("#include") || line.starts_with("#[") {
            if let Some(found) = finish_block(&mut block) {
                return Some(found);
            }
            continue;
        }

        for quote in ["\"\"\"", "'''"] {
            if let Some(rest) = line.strip_prefix(quote) {
                match rest.find(quote) {
                    Some(end) => block.push(rest[..end].trim().to_string()),
                    None => {
                        block.push(rest.trim().to_string());
                        in_docstring = Some(quote);
                    }
                }
            }
        }
        if in_docstring.is_some() || line.starts_with("\"\"\"") || line.starts_with("'''") {
            if in_docstring.is_none() {
                if let Some(found) = finish_block(&mut block) {
                    return Some(found);
                }
            }
            continue;
        }

        let comment = ["//!", "///", "//", "/**", "/*", "*/", "* ", "*", "#", "--", "<!--"]
            .iter()
            .find_map(|marker| line.strip_prefix(marker));

        match comment {
            Some(text) => {
                let text = text.trim().trim_end_matches("*/").trim_end_matches("-->").trim();
                if !text.is_empty() && !text.starts_with('@') {
                    block.push(text.to_string());
                }
            }
            // The first line of code ends the search: a comment further down
            // describes a function, not the file.
            None => return finish_block(&mut block),
        }
    }
    finish_block(&mut block)
}

/// Turn a gathered comment block into the brief, unless it is a licence
/// header or says nothing.
fn finish_block(block: &mut Vec<String>) -> Option<String> {
    if block.is_empty() {
        return None;
    }
    let text = block.join(" ");
    block.clear();

    let lower = text.to_ascii_lowercase();
    let licence = ["copyright", "license", "licence", "spdx", "all rights reserved", "eslint-disable", "prettier-ignore", "@ts-"]
        .iter()
        .any(|word| lower.contains(word));
    let words = text.split_whitespace().count();
    if licence || words < 3 {
        return None;
    }
    Some(truncate_words(&text.split_whitespace().collect::<Vec<_>>().join(" "), 160))
}

/// What the file defines, top level first, as far as the first few thousand
/// lines go.
fn outline(content: &str, style: bool) -> Vec<String> {
    let mut top: Vec<String> = Vec::new();
    let mut nested: Vec<String> = Vec::new();

    for line in content.lines().take(4000) {
        let indent = line.len() - line.trim_start().len();
        if indent > 4 {
            continue;
        }
        let name = if style { selector(line) } else { definition(line) };
        if let Some(name) = name {
            let into = if indent == 0 { &mut top } else { &mut nested };
            push_unique(into, name);
        }
    }

    for name in nested {
        push_unique(&mut top, name);
    }
    top.truncate(12);
    top
}

/* -------------------------------------------------------------------------- */
/* Line readers                                                                */
/* -------------------------------------------------------------------------- */

/// Words that start a declaration in some language, after which the name
/// comes next.
const DECLARERS: [&str; 22] = [
    "fn ", "function* ", "function ", "def ", "fun ", "func ", "class ", "struct ", "enum ",
    "trait ", "interface ", "type ", "record ", "object ", "protocol ", "extension ", "mod ",
    "module ", "macro_rules! ", "union ", "namespace ", "sub ",
];

/// Words that may sit before a declaration and say nothing about it.
const MODIFIERS: [&str; 20] = [
    "export ", "default ", "pub(crate) ", "pub(super) ", "pub ", "async ", "public ", "private ",
    "protected ", "internal ", "static ", "abstract ", "final ", "override ", "open ", "unsafe ",
    "extern ", "inline ", "virtual ", "declare ",
];

/// Words that look like a type or a name before `(` but are control flow or
/// keywords.
const NOT_TYPES: [&str; 27] = [
    "if", "for", "while", "switch", "catch", "return", "else", "new", "throw", "match", "await",
    "case", "do", "yield", "using", "synchronized", "foreach", "super", "this", "typeof",
    "sizeof", "elif", "fixed", "unchecked", "function", "async", "default",
];

/// Whether `value` (what follows `=` in `const x = …`) is a function:
/// `function (…)`, `async (…) =>`, `(a, b) =>`, `(a): T =>` or `a =>`. A value
/// that merely contains an arrow (`list.map(c => c.id)`) is not.
fn is_function_value(value: &str) -> bool {
    let value = value.trim_start();
    let value = value.strip_prefix("async").map(str::trim_start).unwrap_or(value);
    if value.starts_with("function") {
        return true;
    }
    if let Some(rest) = value.strip_prefix('(') {
        let mut depth = 1;
        for (i, c) in rest.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        let after = rest[i + 1..].trim_start();
                        // `(a): Promise<T> =>` — a TypeScript return type.
                        return after.starts_with("=>")
                            || after.starts_with(':') && after.contains("=>");
                    }
                }
                _ => {}
            }
        }
        return false;
    }
    let name: String = value.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$').collect();
    !name.is_empty() && value[name.len()..].trim_start().starts_with("=>")
}

/// The name a line declares, if it declares one.
pub(crate) fn definition(line: &str) -> Option<String> {
    let indent = line.len() - line.trim_start().len();
    let mut text = line.trim();

    if text.is_empty()
        || text.starts_with("//")
        || text.starts_with("/*")
        || text.starts_with('*')
        || text.starts_with('#') && !text.starts_with("#[")
        || text.starts_with("<!--")
        || text.starts_with("--")
    {
        return None;
    }
    if text.starts_with("#[") {
        return None;
    }

    // Peel off modifiers, in any order.
    loop {
        let before = text;
        for modifier in MODIFIERS {
            if let Some(rest) = text.strip_prefix(modifier) {
                text = rest.trim_start();
            }
        }
        if let Some(rest) = text.strip_prefix("const fn ") {
            text = rest;
            return identifier(text);
        }
        if text == before {
            break;
        }
    }

    for declarer in DECLARERS {
        if let Some(rest) = text.strip_prefix(declarer) {
            let rest = rest.trim_start();
            // Go methods: `func (r *Repo) Save(` — the name follows the receiver.
            if declarer == "func " && rest.starts_with('(') {
                let after = rest.split_once(')').map(|(_, a)| a.trim_start())?;
                return identifier(after);
            }
            return identifier(rest);
        }
    }

    // `const handleClick = (…) =>`, `let load = async function`
    for binder in ["const ", "let ", "var ", "static ", "val "] {
        if let Some(rest) = text.strip_prefix(binder) {
            let name = identifier(rest)?;
            let after = &rest[rest.find(name.as_str()).unwrap_or(0) + name.len()..];
            // The value after `=` (or after a TypeScript type annotation).
            let value = after.split_once('=').map(|(_, v)| v).unwrap_or("");
            let is_function = !value.starts_with('>') && is_function_value(value);
            // Top-level constants carry meaning too (`export const ROUTES`).
            let top_level = indent == 0 && after.trim_start().starts_with(['=', ':']);
            if is_function || top_level {
                return Some(name);
            }
            return None;
        }
    }

    if indent > 8 || !(text.ends_with('{') || text.ends_with(')')) || text.ends_with(");") {
        return None;
    }

    let open = text.find('(')?;
    let mut head = text[..open].trim_end();

    if !head.contains("::") {
        if let Some((key, value)) = head.split_once(':') {
            let key = key.trim().trim_matches(['\'', '"']);
            let value = value.trim();
            if key.is_empty() || key.contains(char::is_whitespace) || NOT_TYPES.contains(&key) {
                return None;
            }
            if value.split_whitespace().count() <= 1 {
                // Only with a body: `"x": int(y)` in a Python dict is no method.
                if !text.ends_with('{') {
                    return None;
                }
                // An object-literal method: `'home': function () {`,
                // `save: async (x) => {`, `rollback: on('willTransition', …) {`.
                // The name is the key.
                return identifier(key).filter(|n| n == key);
            }
            // `public: void save() {` — a C++ access label; the declaration follows.
            head = value;
        }
    }

    let mut words = head.split_whitespace().rev();
    let name = words.next()?.trim_start_matches(['*', '&']);

    match words.next() {
        // `Type name(args) {` — methods in Java, C#, C++ and friends.
        Some(type_word) => {
            let first = head.split_whitespace().next().unwrap_or_default();
            if NOT_TYPES.contains(&first) || NOT_TYPES.contains(&type_word) || head.contains('=') {
                return None;
            }
            identifier(name).filter(|n| n == name)
        }
        // `login(user) {` — a method in a JavaScript or TypeScript class. A
        // call taking a callback (`useEffect(() => {`) is not one.
        None => {
            if indent == 0
                || !text.ends_with('{')
                || text.contains("=>")
                || text.contains("function")
                || head.contains(['.', '=', '<', '$'])
            {
                return None;
            }
            identifier(name).filter(|n| n == name)
        }
    }
}

/// A CSS selector a rule starts with.
fn selector(line: &str) -> Option<String> {
    let text = line.trim();
    let head = text.strip_suffix('{')?.trim();
    if head.is_empty() || head.len() > 40 || head.starts_with('@') && !head.starts_with("@media") {
        return None;
    }
    Some(head.to_string())
}

/// The leading identifier of `text`.
fn identifier(text: &str) -> Option<String> {
    let name: String = text
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
        .collect();

    let first = name.chars().next()?;
    if !(first.is_alphabetic() || first == '_' || first == '$') || name.len() > 60 {
        return None;
    }
    if NOT_TYPES.contains(&name.as_str()) {
        return None;
    }
    Some(name)
}

/// The module a line imports.
pub(crate) fn import(line: &str) -> Option<String> {
    let text = line.trim();

    // JavaScript / TypeScript: `import x from "y"`, `import "y"`, and the
    // last line of a multi-line import, `} from "y"`.
    if text.starts_with("import ")
        || (text.starts_with("export ") || text.starts_with('}')) && text.contains(" from ")
    {
        if let Some(index) = text.find(" from ") {
            return quoted_value(&text[index + 6..]);
        }
        if let Some(module) = quoted_value(&text[7..]) {
            return Some(module);
        }
        // Python / Java / Kotlin: `import os`, `import a.b.C;`
        let module = text[7..].trim().trim_end_matches(';');
        let starts_well = module
            .chars()
            .next()
            .map(|c| c.is_alphanumeric() || c == '_' || c == '@')
            .unwrap_or(false);
        if module.contains(' ') || !starts_well {
            return None;
        }
        return Some(module.to_string());
    }
    if let Some(index) = text.find("require(") {
        return quoted_value(&text[index + 8..]);
    }
    // Python: `from a.b import c`
    if let Some(rest) = text.strip_prefix("from ") {
        let module = rest.split_whitespace().next()?;
        if rest.contains(" import ") {
            return Some(module.to_string());
        }
    }
    // Rust: `use crate::git::status;` → `crate::git::status`
    if let Some(rest) = text.strip_prefix("use ").or_else(|| text.strip_prefix("pub use ")) {
        let module = rest.split(['{', ';']).next()?.trim().trim_end_matches("::");
        if !module.is_empty() {
            return Some(module.to_string());
        }
    }
    // C / C++: `#include <x>` / `#include "x"`
    if let Some(rest) = text.strip_prefix("#include") {
        let module = rest.trim().trim_matches(['<', '>', '"']);
        if !module.is_empty() {
            return Some(module.to_string());
        }
    }
    // C#: `using System.Linq;`
    if let Some(rest) = text.strip_prefix("using ") {
        let module = rest.trim_end_matches(';').trim();
        if !module.contains(' ') && !module.contains('(') && !module.is_empty() {
            return Some(module.to_string());
        }
    }
    None
}

/// The string inside the first pair of quotes.
fn quoted_value(text: &str) -> Option<String> {
    let start = text.find(['"', '\'', '`'])?;
    let quote = text[start..].chars().next()?;
    let rest = &text[start + 1..];
    let end = rest.find(quote)?;
    let value = &rest[..end];
    (!value.is_empty()).then(|| value.to_string())
}

/// A test case's name: `it("does x")`, `test('x')`, `describe("x")`.
fn test_name(line: &str) -> Option<String> {
    let text = line.trim();
    for opener in ["it(", "test(", "describe(", "it.only(", "test.only(", "it.each(", "context("] {
        if let Some(rest) = text.strip_prefix(opener) {
            let name = quoted_value(rest)?;
            if name.len() <= 80 {
                return Some(name);
            }
        }
    }
    None
}

/// A comment a line adds, when it says something.
fn comment(line: &str) -> Option<String> {
    let text = line.trim();
    let body = text
        .strip_prefix("//")
        .or_else(|| text.strip_prefix("# "))
        .or_else(|| text.strip_prefix("/*"))
        .or_else(|| text.strip_prefix("* "))?
        .trim()
        .trim_end_matches("*/")
        .trim();

    let words = body.split_whitespace().count();
    let letters = body.chars().filter(|c| c.is_alphabetic()).count();
    if words < 3 || letters < 10 || body.starts_with('!') || body.starts_with('/') {
        return None;
    }
    Some(truncate_words(body, 80))
}

/// `"key": "value"`, `key: value`, `key = "value"`, `KEY=value`.
fn key_value(line: &str) -> Option<(String, String)> {
    let text = line.trim().trim_end_matches(',');
    if text.is_empty() || text.starts_with('#') || text.starts_with("//") || text.starts_with(';') {
        return None;
    }

    let split = text
        .find("\":")
        .map(|i| (i + 1, 1))
        .or_else(|| text.find(" = ").map(|i| (i, 3)))
        .or_else(|| text.find(": ").map(|i| (i, 2)))
        .or_else(|| text.find('=').map(|i| (i, 1)))
        .or_else(|| text.strip_suffix(':').map(|t| (t.len(), 1)))?;

    let (index, width) = split;
    let key = text[..index]
        .trim()
        .trim_matches(['"', '\''])
        .trim_start_matches("- ")
        .trim();
    let raw_value = text[(index + width).min(text.len())..].trim();

    if key.is_empty()
        || key.len() > 50
        || !key.chars().all(|c| c.is_alphanumeric() || "-_./@".contains(c))
    {
        return None;
    }

    // `name = { version = "1.2", features = […] }`
    let value = if raw_value.starts_with('{') {
        raw_value
            .split("version")
            .nth(1)
            .and_then(quoted_value)
            .unwrap_or_default()
    } else {
        raw_value.trim_matches(['"', '\'']).to_string()
    };

    Some((key.to_string(), value))
}

/// `requests==2.31`, `flask>=3`, `numpy` — one requirements.txt entry.
fn requirement(line: &str) -> Option<String> {
    let text = line.trim();
    if text.is_empty() || text.starts_with('#') || text.starts_with('-') {
        return None;
    }
    let name: String = text
        .chars()
        .take_while(|c| c.is_alphanumeric() || "-_.".contains(*c))
        .collect();
    (!name.is_empty() && name.len() <= 50).then_some(name)
}

fn looks_like_version(value: &str) -> bool {
    let value = value.trim();
    let first = match value.chars().next() {
        Some(c) => c,
        None => return false,
    };
    first.is_ascii_digit()
        || "^~<>=*".contains(first)
        || (first == 'v' && value[1..].starts_with(|c: char| c.is_ascii_digit()))
        || ["workspace:", "npm:", "latest", "file:", "git+", "github:"]
            .iter()
            .any(|p| value.starts_with(p))
}

/// The same lines on both sides once all whitespace is removed.
fn whitespace_only(plus: &[&str], minus: &[&str]) -> bool {
    if plus.is_empty() || minus.is_empty() {
        return false;
    }
    let squash = |lines: &[&str]| {
        let mut out: Vec<String> = lines
            .iter()
            .map(|l| l.chars().filter(|c| !c.is_whitespace()).collect::<String>())
            .filter(|l| !l.is_empty())
            .collect();
        out.sort();
        out
    };
    squash(plus) == squash(minus)
}

/// The most names kept from one file, so a huge file cannot slow the check.
const MAX_FILE_NAMES: usize = 20_000;

/// Every distinct word of four or more characters that could be a name —
/// letters, digits, `_` and `$`, with at least one letter — as written.
fn names_in(texts: &[&str]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for text in texts {
        for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$')) {
            if word.len() >= 4
                && word.chars().any(|c| c.is_ascii_alphabetic())
                && seen.insert(word)
            {
                out.push(word.to_string());
                if out.len() >= MAX_FILE_NAMES {
                    return out;
                }
            }
        }
    }
    out
}

/// The diff as the model is shown it: compact, so a CPU reads it quickly and
/// a change in several places fits whole.
///
/// - every added and removed line is kept;
/// - of the unchanged lines git shows around a change, only the one right
///   next to it is kept (the hunk header and the file's brief already say
///   where it is);
/// - hunk headers lose their line numbers and keep only the function or
///   class git found around the change: `@@ fn parse_config(path: &Path)`.
fn prompt_diff(patch: &str) -> String {
    // The hunks, without the file header before the first one.
    let lines: Vec<&str> = patch
        .lines()
        .skip_while(|line| !line.starts_with("@@"))
        .filter(|line| !line.starts_with('\\')) // "\ No newline at end of file"
        .collect();
    let is_change = |line: &str| line.starts_with('+') || line.starts_with('-');

    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        let shown: String = if let Some(rest) = line.strip_prefix("@@") {
            match rest.find("@@") {
                Some(end) if !rest[end + 2..].trim().is_empty() => format!("@@ {}", rest[end + 2..].trim()),
                _ => "@@".to_string(),
            }
        } else if is_change(line) {
            line.trim_end().to_string()
        } else {
            let next_to_change = (i > 0 && is_change(lines[i - 1]))
                || lines.get(i + 1).is_some_and(|next| is_change(next));
            if !next_to_change || line.trim().is_empty() {
                continue;
            }
            line.trim_end().to_string()
        };

        // Long minified lines say nothing a person could read.
        let shown = if shown.len() > 200 {
            let mut end = 200;
            while !shown.is_char_boundary(end) {
                end -= 1;
            }
            shown[..end].to_string()
        } else {
            shown
        };

        if out.len() + shown.len() + 1 > PROMPT_DIFF_BYTES {
            out.push_str("… (more changes not shown)\n");
            break;
        }
        out.push_str(&shown);
        out.push('\n');
    }
    out
}

/* -------------------------------------------------------------------------- */
/* Classifying a file                                                          */
/* -------------------------------------------------------------------------- */

fn kind_of(path: &str, binary: bool) -> Kind {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");

    const LOCKFILES: [&str; 10] = [
        "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "cargo.lock", "poetry.lock",
        "gemfile.lock", "composer.lock", "go.sum", "bun.lockb", "pipfile.lock",
    ];
    const MANIFESTS: [&str; 11] = [
        "package.json", "cargo.toml", "pyproject.toml", "go.mod", "gemfile", "composer.json",
        "pubspec.yaml", "build.gradle", "build.gradle.kts", "pipfile", "deno.json",
    ];
    const ASSETS: [&str; 18] = [
        "png", "jpg", "jpeg", "gif", "webp", "ico", "icns", "bmp", "svg", "mp3", "mp4", "wav",
        "ttf", "woff", "woff2", "otf", "pdf", "zip",
    ];

    if LOCKFILES.contains(&name) || ext == "lock" {
        Kind::Lockfile
    } else if MANIFESTS.contains(&name) || name.starts_with("requirements") && ext == "txt" || ext == "csproj" {
        Kind::Manifest
    } else if binary || ASSETS.contains(&ext) {
        Kind::Asset
    } else if path.starts_with("dist/") || path.contains("/dist/") || name.ends_with(".min.js") || ext == "map" {
        Kind::Generated
    } else if matches!(ext, "md" | "mdx" | "rst" | "adoc" | "txt") || name.starts_with("license") || path.starts_with("docs/") {
        Kind::Docs
    } else if matches!(ext, "css" | "scss" | "sass" | "less" | "styl") {
        Kind::Style
    } else if is_test_path(path, name) {
        Kind::Test
    } else if matches!(ext, "json" | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf" | "env" | "properties" | "xml" | "plist")
        || name.starts_with(".env")
        || matches!(name, ".gitignore" | ".gitattributes" | ".editorconfig" | "dockerfile" | "makefile" | ".npmrc" | ".nvmrc")
        || path.starts_with(".github/")
    {
        Kind::Config
    } else {
        Kind::Code
    }
}

/// A test file by the usual conventions — not merely a path containing the
/// letters "test", which would include `latest.ts` and `contest/`.
fn is_test_path(path: &str, name: &str) -> bool {
    let in_test_folder = path
        .split('/')
        .any(|segment| matches!(segment, "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e"));

    in_test_folder
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || name.ends_with("_test.go")
        || name.ends_with("_test.py")
        || name.ends_with("test.java")
        || name.ends_with("tests.cs")
}

fn language_of(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "rs" => "Rust",
        "ts" | "mts" | "cts" => "TypeScript",
        "tsx" => "TypeScript (React)",
        "js" | "mjs" | "cjs" => "JavaScript",
        "jsx" => "JavaScript (React)",
        "py" => "Python",
        "go" => "Go",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "c" | "h" => "C",
        "cpp" | "cc" | "hpp" | "cxx" => "C++",
        "cs" => "C#",
        "rb" => "Ruby",
        "php" => "PHP",
        "dart" => "Dart",
        "vue" => "Vue",
        "svelte" => "Svelte",
        "html" | "htm" => "HTML",
        "css" | "scss" | "sass" | "less" => "CSS",
        "md" | "mdx" => "Markdown",
        "json" => "JSON",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "sh" | "bash" | "zsh" => "Shell",
        "ps1" => "PowerShell",
        "sql" => "SQL",
        "nsh" | "nsi" => "NSIS",
        _ => "",
    }
}

/* -------------------------------------------------------------------------- */
/* Wording helpers                                                             */
/* -------------------------------------------------------------------------- */

/// Words too common to show a line is about a particular file.
pub(crate) const STOP_WORDS: [&str; 24] = [
    "test", "tests", "file", "data", "value", "index", "this", "that", "with", "from", "update",
    "change", "type", "list", "item", "items", "main", "default", "config", "util", "utils",
    "helper", "init", "name",
];

/// `refreshToken` → refresh, token; `load_user` → load, user.
pub(crate) fn split_words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;

    for c in name.chars() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current).to_ascii_lowercase());
            }
            previous_lower = false;
            continue;
        }
        if c.is_uppercase() && previous_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current).to_ascii_lowercase());
        }
        previous_lower = c.is_lowercase() || c.is_ascii_digit();
        current.push(c);
    }
    if !current.is_empty() {
        words.push(current.to_ascii_lowercase());
    }
    words
}

/// The file's name without its folder or extension; `index.ts` and `mod.rs`
/// are named after their folder.
pub(crate) fn stem(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split_once('.').map(|(s, _)| s).unwrap_or(name);

    if matches!(stem, "index" | "mod" | "main" | "lib" | "__init__") {
        if let Some((dir, _)) = path.rsplit_once('/') {
            if let Some(parent) = dir.rsplit('/').next() {
                if !parent.is_empty() {
                    return parent.to_string();
                }
            }
        }
    }
    if stem.is_empty() {
        name.to_string()
    } else {
        stem.to_string()
    }
}

fn unique(items: impl Iterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        push_unique(&mut out, item);
    }
    out
}

fn push_unique(into: &mut Vec<String>, item: String) {
    if !into.contains(&item) {
        into.push(item);
    }
}

/// "a", "a and b", "a, b and c", "a, b and 2 more".
fn list(items: &[String], max: usize) -> String {
    let shown: Vec<&str> = items.iter().take(max).map(String::as_str).collect();
    let rest = items.len().saturating_sub(max);

    match (shown.len(), rest) {
        (0, _) => String::new(),
        (1, 0) => shown[0].to_string(),
        (_, 0) => format!("{} and {}", shown[..shown.len() - 1].join(", "), shown[shown.len() - 1]),
        _ => format!("{} and {rest} more", shown.join(", ")),
    }
}

fn quoted(items: &[String]) -> String {
    let wrapped: Vec<String> = items.iter().map(|i| format!("\"{i}\"")).collect();
    list(&wrapped, 3)
}

fn join_clauses(parts: &[String]) -> String {
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        _ => format!("{} and {}", parts[..parts.len() - 1].join(", "), parts[parts.len() - 1]),
    }
}

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 {
        one
    } else {
        many
    }
}

pub(crate) fn sentence_case(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub(crate) fn truncate_words(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let cut = text[..end].rfind(' ').unwrap_or(end);
    text[..cut].trim_end().trim_end_matches([',', ';', ':']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(path: &str, status: &str, additions: u32, deletions: u32) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            status: status.into(),
            additions,
            deletions,
            staged: true,
            diff: String::new(),
            original_path: None,
        }
    }

    #[test]
    fn finds_declarations_across_languages() {
        assert_eq!(definition("pub fn load_user(id: u32) {").as_deref(), Some("load_user"));
        assert_eq!(definition("export async function refreshToken() {").as_deref(), Some("refreshToken"));
        assert_eq!(definition("def slugify(text):").as_deref(), Some("slugify"));
        assert_eq!(definition("class AuthService {").as_deref(), Some("AuthService"));
        assert_eq!(definition("export const handleClick = () => {").as_deref(), Some("handleClick"));
        assert_eq!(definition("func (r *Repo) Save(ctx context.Context) error {").as_deref(), Some("Save"));
        assert_eq!(definition("  public String getName() {").as_deref(), Some("getName"));
    }

    #[test]
    fn control_flow_is_not_a_declaration() {
        assert_eq!(definition("    if (ready) {"), None);
        assert_eq!(definition("  } else if (x) {"), None);
        assert_eq!(definition("    return compute(x);"), None);
        assert_eq!(definition("    const total = items.length;"), None);
    }

    #[test]
    fn reads_imports() {
        assert_eq!(import("import { z } from \"zod\";").as_deref(), Some("zod"));
        assert_eq!(import("const fs = require('fs')").as_deref(), Some("fs"));
        assert_eq!(import("from app.models import User").as_deref(), Some("app.models"));
        assert_eq!(import("use crate::git::status;").as_deref(), Some("crate::git::status"));
        assert_eq!(import("#include <vector>").as_deref(), Some("vector"));
    }

    #[test]
    fn splits_identifiers_into_words() {
        assert_eq!(split_words("refreshToken"), vec!["refresh", "token"]);
        assert_eq!(split_words("load_user"), vec!["load", "user"]);
    }

    #[test]
    fn new_and_removed_functions_are_told_apart() {
        let patch = "diff --git a/src/auth.ts b/src/auth.ts\n--- a/src/auth.ts\n+++ b/src/auth.ts\n@@ -1,4 +1,4 @@ export class Auth {\n-export function oldLogin() {\n+export function login() {\n+export function refreshToken() {\n";
        let facts = read(&changed("src/auth.ts", "modified", 2, 1), patch, None);
        assert_eq!(facts.added_symbols, vec!["login", "refreshToken"]);
        assert_eq!(facts.removed_symbols, vec!["oldLogin"]);
        assert!(facts.changed_symbols.contains(&"Auth".to_string()));
    }

    #[test]
    fn a_removed_line_starting_with_dashes_is_content() {
        // `--- x` inside a hunk is a removed SQL comment, not a header.
        let patch = "--- a/q.sql\n+++ b/q.sql\n@@ -1 +1 @@\n--- old note\n+-- new note\n";
        let facts = read(&changed("q.sql", "modified", 1, 1), patch, None);
        assert!(facts.prompt_diff.contains("--- old note"));
    }

    #[test]
    fn object_methods_and_arrow_values_are_read_correctly() {
        assert_eq!(definition("  'home': function () {"), Some("home".into()));
        assert_eq!(definition("  rollbackIfDirty: on('willTransition', function(model) {"), Some("rollbackIfDirty".into()));
        assert_eq!(definition("  save: async (item) => {"), Some("save".into()));
        assert_eq!(definition("public: void save() {"), Some("save".into()));
        assert_eq!(definition("    \"x\": int(y)"), None);
        // An arrow inside a call is not a function value.
        assert_eq!(definition("  const recent = items.map(c => c.links.workflow)"), None);
        assert_eq!(definition("  const load = async (id) => {"), Some("load".into()));
        assert_eq!(definition("  const pick = (a): number => a.id"), Some("pick".into()));
        assert_eq!(definition("  let next = x => x + 1"), Some("next".into()));
    }

    #[test]
    fn a_definition_that_moved_is_not_reported_deleted() {
        let patch = "@@ -1,3 +1,3 @@\n-const configFile = 'app.conf.js'\n+function run() {\n+  const configFile = 'app.conf.js'\n";
        let content = "function run() {\n  const configFile = 'app.conf.js'\n}\n";
        let facts = read(&changed("src/run.js", "modified", 2, 1), patch, Some(content));
        assert!(facts.removed_symbols.is_empty());
        assert!(facts.changed_symbols.contains(&"configFile".to_string()));
    }

    #[test]
    fn the_prompt_diff_keeps_changes_and_their_nearest_context() {
        let patch = "diff --git a/a.py b/a.py\n--- a/a.py\n+++ b/a.py\n@@ -10,7 +10,7 @@ def load(path):\n     one = 1\n     two = 2\n     three = 3\n-    return None\n+    return read(path)\n     four = 4\n     five = 5\n\\ No newline at end of file\n";
        let facts = read(&changed("a.py", "modified", 1, 1), patch, None);
        assert_eq!(
            facts.prompt_diff,
            "@@ def load(path):\n     three = 3\n-    return None\n+    return read(path)\n     four = 4\n"
        );
    }

    #[test]
    fn dependency_bumps_are_exact() {
        let patch = "@@ -10,3 +10,4 @@\n-    \"react\": \"^18.2.0\",\n+    \"react\": \"^18.3.1\",\n+    \"zod\": \"^3.23.8\",\n";
        let facts = read(&changed("package.json", "modified", 2, 1), patch, None);
        assert!(facts.dependencies.contains(&DepChange::Changed {
            name: "react".into(),
            from: "^18.2.0".into(),
            to: "^18.3.1".into(),
        }));
        assert!(facts.dependencies.contains(&DepChange::Added {
            name: "zod".into(),
            version: "^3.23.8".into(),
        }));
        assert!(!facts.needs_model());
        assert_eq!(facts.sentence(), "Update react to ^18.3.1 and add zod ^3.23.8");
    }

    #[test]
    fn version_bump_is_named() {
        let patch = "@@ -1,3 +1,3 @@\n-  \"version\": \"1.0.2\",\n+  \"version\": \"1.0.3\",\n";
        let facts = read(&changed("package.json", "modified", 1, 1), patch, None);
        assert_eq!(facts.version_bump, Some(("1.0.2".into(), "1.0.3".into())));
        assert_eq!(facts.sentence(), "Bump version to 1.0.3");
    }

    #[test]
    fn whitespace_changes_are_recognised() {
        let patch = "@@ -1,2 +1,2 @@\n-if (a) {\n-return b;\n+if (a) {\n+    return b;\n";
        let facts = read(&changed("src/a.js", "modified", 2, 2), patch, None);
        assert!(facts.whitespace_only);
        assert!(!facts.needs_model());
    }

    #[test]
    fn lockfiles_never_need_the_model() {
        let facts = read(&changed("package-lock.json", "modified", 300, 200), "@@ -1 +1 @@\n-a\n+b\n", None);
        assert_eq!(facts.kind, Kind::Lockfile);
        assert!(!facts.needs_model());
        assert_eq!(facts.sentence(), "Update locked dependency versions");
    }

    #[test]
    fn markdown_headings_are_named() {
        let patch = "@@ -5,3 +5,4 @@ ## Install\n+## Usage\n+Run it.\n";
        let facts = read(&changed("README.md", "modified", 2, 0), patch, None);
        assert!(facts.headings.contains(&"Usage".to_string()));
        assert!(facts.headings.contains(&"Install".to_string()));
    }

    #[test]
    fn lists_read_naturally() {
        let items: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        assert_eq!(list(&items[..1], 3), "a");
        assert_eq!(list(&items[..2], 3), "a and b");
        assert_eq!(list(&items[..3], 3), "a, b and c");
        assert_eq!(list(&items, 3), "a, b, c and 1 more");
    }
}
