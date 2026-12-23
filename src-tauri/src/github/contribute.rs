//! Downloaded copies, and sending changes back.
//!
//! A project downloaded from GitHub as a ZIP has every file but no history and
//! no link to where it came from, so Git cannot open it and nothing can be sent
//! back. This module repairs that, then sends the work:
//!
//! * [`guess_origin`] reads the folder for where it came from: its name
//!   (`GitEasy-1.1.0` is project `GitEasy`, version `1.1.0`), GitHub links in
//!   its README and manifests, and the signed-in account's projects.
//! * [`connect_download`] links the folder to that project without changing a
//!   single file: it fetches the history, finds the version whose files match
//!   the folder's best, and points the branch at it. The person's own edits
//!   are then ordinary changes, ready to commit.
//! * [`plan`] and [`send`] deliver commits as a pull request: straight to a new
//!   branch when the account can push to the project, or through the account's
//!   own copy (a fork) when it cannot.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::error::{AppError, AppResult, ErrorKind};
use crate::exec::{gh_installed, gh_raw, git, git_raw};
use crate::git::repo::{describe, parse_github_url, slug_from_url};
use crate::models::Repository;

/* -------------------------------------------------------------------------- */
/* Where a folder came from                                                    */
/* -------------------------------------------------------------------------- */

/// A project the folder may have been downloaded from.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OriginGuess {
    /// `owner/name`.
    pub slug: String,
    pub url: String,
    /// The version the folder's name points to: `1.1.0`, `main`, a commit.
    pub version: Option<String>,
    /// Why GitEasy thinks so, in a few words.
    pub reason: String,
}

/// Files that commonly name the project's own GitHub address.
const LINK_FILES: [&str; 11] = [
    "README.md",
    "readme.md",
    "README",
    "README.rst",
    "package.json",
    "Cargo.toml",
    "src-tauri/Cargo.toml",
    "pyproject.toml",
    "composer.json",
    "pubspec.yaml",
    "go.mod",
];

/// Path segments after `github.com/` that are GitHub pages, not owners.
const NOT_OWNERS: [&str; 12] = [
    "user-attachments",
    "orgs",
    "sponsors",
    "apps",
    "features",
    "topics",
    "settings",
    "marketplace",
    "login",
    "about",
    "pricing",
    "collections",
];

/// Projects `folder` may have come from, most likely first.
pub fn guess_origin(folder: &Path) -> Vec<OriginGuess> {
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let splits = name_splits(&name);

    let mut guesses: Vec<OriginGuess> = Vec::new();

    // The project's own files: about this very project, so they come first.
    for file in LINK_FILES {
        let Some(text) = read_start(&folder.join(file)) else {
            continue;
        };
        for slug in github_links(&text) {
            let repo_name = slug.split('/').nth(1).unwrap_or_default();
            // `go.mod`'s module line is the project's own address whatever its
            // name; elsewhere a link only counts if it names this project, as
            // READMEs link to plenty of others.
            let matched = splits.iter().find(|(n, _)| n.eq_ignore_ascii_case(repo_name));
            if file == "go.mod" || matched.is_some() {
                let version = matched.and_then(|(_, v)| v.clone());
                add(&mut guesses, slug, version, format!("Linked in {file}"));
            }
        }
    }

    // A renamed folder matches nothing by name: offer what its own files link
    // to instead, as the person confirms the choice anyway.
    if guesses.is_empty() {
        for file in LINK_FILES {
            let Some(text) = read_start(&folder.join(file)) else {
                continue;
            };
            for slug in github_links(&text).into_iter().take(3) {
                add(&mut guesses, slug, None, format!("Linked in {file}"));
            }
        }
    }

    // The signed-in account's projects with a matching name.
    if let Ok(repos) = super::auth::my_repos(200) {
        for repo in repos {
            let repo_name = repo.slug.split('/').nth(1).unwrap_or_default().to_string();
            if let Some((_, version)) = splits.iter().find(|(n, _)| n.eq_ignore_ascii_case(&repo_name)) {
                let reason = if repo.is_fork { "Your copy (fork) on GitHub" } else { "Your project on GitHub" };
                add(&mut guesses, repo.slug.clone(), version.clone(), reason.to_string());
            }
        }
    }

    guesses.truncate(6);
    guesses
}

/// Add a guess unless that project is already in the list.
fn add(guesses: &mut Vec<OriginGuess>, slug: String, version: Option<String>, reason: String) {
    if !guesses.iter().any(|g| g.slug.eq_ignore_ascii_case(&slug)) {
        guesses.push(OriginGuess {
            url: format!("https://github.com/{slug}"),
            slug,
            version,
            reason,
        });
    }
}

/// The ways a downloaded folder's name splits into project and version.
///
/// GitHub names a ZIP's folder `<project>-<version>`: `GitEasy-1.1.0` for a
/// release (without its `v`), `GitEasy-main` for a branch, `GitEasy-<sha>` for
/// a commit. Project names can contain dashes too, so every split is offered,
/// longest project name first, then the whole name with no version. Windows
/// adds ` (1)` to a second download of the same file; that is dropped.
pub fn name_splits(name: &str) -> Vec<(String, Option<String>)> {
    let mut name = name.trim();
    if let Some(open) = name.rfind(" (") {
        if name.ends_with(')') && name[open + 2..name.len() - 1].chars().all(|c| c.is_ascii_digit()) {
            name = name[..open].trim_end();
        }
    }

    let mut splits: Vec<(String, Option<String>)> = name
        .match_indices('-')
        .map(|(i, _)| (name[..i].to_string(), name[i + 1..].to_string()))
        .filter(|(project, version)| !project.is_empty() && !version.is_empty())
        .map(|(project, version)| (project, Some(version)))
        .collect();
    splits.reverse();
    if !name.is_empty() {
        splits.push((name.to_string(), None));
    }
    splits
}

/// The first part of a small text file, if there is one.
fn read_start(path: &Path) -> Option<String> {
    use std::io::Read;

    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(200 * 1024).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Every `owner/name` that `text` links to on github.com, in order.
pub fn github_links(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();

    for (at, _) in text.match_indices("github.com") {
        let rest = &text[at + "github.com".len()..];
        let Some(rest) = rest.strip_prefix('/').or_else(|| rest.strip_prefix(':')) else {
            continue;
        };

        let segment = |s: &str| -> String {
            s.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .collect()
        };
        let owner = segment(rest);
        let after_owner = &rest[owner.len()..];
        let Some(after_owner) = after_owner.strip_prefix('/') else {
            continue;
        };
        let repo = segment(after_owner);
        let repo = repo.strip_suffix(".git").unwrap_or(&repo).trim_end_matches('.').to_string();

        let slug = format!("{owner}/{repo}");
        if valid_slug(&slug)
            && !NOT_OWNERS.contains(&owner.to_ascii_lowercase().as_str())
            && !found.iter().any(|f| f.eq_ignore_ascii_case(&slug))
        {
            found.push(slug);
        }
    }

    found
}

/// `owner/name` as GitHub allows it, and nothing a command could read as a flag.
pub fn valid_slug(slug: &str) -> bool {
    let mut parts = slug.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let owner_ok = !owner.is_empty()
        && owner.len() <= 39
        && !owner.starts_with('-')
        && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let name_ok = !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('-')
        && name != "."
        && name != ".."
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    owner_ok && name_ok
}

/// `owner/name` from whatever the person typed or pasted: the slug itself, a
/// project page, or a clone address.
pub fn parse_project(input: &str) -> Option<String> {
    let input = input.trim();
    if valid_slug(input) {
        return Some(input.to_string());
    }
    let url = if input.starts_with("github.com/") {
        format!("https://{input}")
    } else {
        input.to_string()
    };
    let slug = slug_from_url(&parse_github_url(&url)?)?;
    valid_slug(&slug).then_some(slug)
}

/* -------------------------------------------------------------------------- */
/* Connecting a downloaded folder                                              */
/* -------------------------------------------------------------------------- */

/// What connecting a downloaded folder found.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectResult {
    pub repository: Repository,
    /// The version the files matched: a tag, a branch, or a short commit.
    pub matched: String,
    /// Files that differ from that version: the person's own edits.
    pub changed_files: u32,
}

/// One version the folder might be a copy of.
struct Candidate {
    commit: String,
    /// How to name it to the person.
    label: String,
    /// The branch to put the folder on if this one wins.
    branch: Option<String>,
}

/// History commits compared at most, walking back from a branch's tip.
const HISTORY_LIMIT: usize = 400;
/// Newest tags and branches compared at most. Each comparison is a Git call,
/// and a ZIP is nearly always of a recent version.
const MAX_TAGS: usize = 150;
const MAX_BRANCHES: usize = 50;

/// Link the downloaded `folder` to the GitHub project `project`, leaving every
/// file exactly as it is. If anything fails, the folder is put back as it was.
pub fn connect_download(folder: &Path, project: &str, version: Option<&str>) -> AppResult<ConnectResult> {
    if !folder.is_dir() {
        return Err(AppError::new(ErrorKind::NotARepository, "That folder no longer exists."));
    }
    if folder.join(".git").exists() {
        return Err(AppError::invalid("That folder is already a Git project. Open it directly."));
    }
    if let Ok(inside) = git(folder, &["rev-parse", "--show-toplevel"]) {
        return Err(AppError::invalid(format!(
            "That folder is inside another Git project ({}). Open that one instead, or move the folder out of it first.",
            inside.trim()
        )));
    }

    let slug = parse_project(project).ok_or_else(|| {
        AppError::invalid("That does not look like a GitHub project. Paste its address, like https://github.com/owner/project.")
    })?;

    let result = connect_inner(folder, &slug, version);
    if result.is_err() {
        // Leave the folder exactly as it was found.
        let _ = std::fs::remove_dir_all(folder.join(".git"));
    }
    result
}

fn connect_inner(folder: &Path, slug: &str, version: Option<&str>) -> AppResult<ConnectResult> {
    if git(folder, &["init", "-b", "main"]).is_err() {
        git(folder, &["init"])?;
    }
    git(folder, &["remote", "add", "origin", &format!("https://github.com/{slug}.git")])?;

    let fetched = git_raw(folder, &["fetch", "--tags", "--prune", "origin"])?;
    if !fetched.ok() {
        let lower = fetched.stderr.to_lowercase();
        let error = if lower.contains("not found") || lower.contains("could not read") || lower.contains("authentication") {
            AppError::new(
                ErrorKind::NotAuthenticated,
                format!("GitHub has no project at {slug}, or it is private and this account cannot see it. Check the address, or sign in with an account that has access."),
            )
        } else {
            AppError::new(ErrorKind::Network, format!("Could not download {slug}'s history from GitHub."))
        };
        return Err(error.with_detail(&fetched.stderr));
    }

    let default = default_remote_branch(folder);
    if let Some(default) = &default {
        let _ = git(
            folder,
            &["symbolic-ref", "refs/remotes/origin/HEAD", &format!("refs/remotes/origin/{default}")],
        );
    }

    // The folder's files as a tree, to compare with each version. Ignored
    // files (`node_modules`, build output) stay out, as they would on GitHub.
    git(folder, &["add", "--all"])?;
    let tree = git(folder, &["write-tree"])?.trim().to_string();

    let candidates = candidates(folder, version, default.as_deref());
    let mut best: Option<(usize, u32)> = None;
    let mut seen = std::collections::HashSet::new();

    for (index, candidate) in candidates.iter().enumerate() {
        if !seen.insert(candidate.commit.clone()) {
            continue;
        }
        let differing = count_differences(folder, &candidate.commit, &tree);
        if best.map_or(true, |(_, fewest)| differing < fewest) {
            best = Some((index, differing));
        }
        if differing == 0 {
            break;
        }
    }

    // Walking back along a branch finds the exact commit a "Download ZIP"
    // of that branch was taken at, when its tip has moved on since.
    let walk_from = best
        .and_then(|(i, _)| candidates[i].branch.clone())
        .or_else(|| default.clone());
    if best.map_or(true, |(_, fewest)| fewest > 0) {
        if let Some(branch) = walk_from {
            let history = git(
                folder,
                &["rev-list", &format!("--max-count={HISTORY_LIMIT}"), &format!("refs/remotes/origin/{branch}")],
            )
            .unwrap_or_default();
            let mut since_best = 0;
            let mut walked: Vec<Candidate> = Vec::new();
            for commit in history.lines().map(str::trim).filter(|c| !c.is_empty()) {
                if !seen.insert(commit.to_string()) {
                    continue;
                }
                let differing = count_differences(folder, commit, &tree);
                walked.push(Candidate {
                    commit: commit.to_string(),
                    label: format!("{branch} at {}", &commit[..7.min(commit.len())]),
                    branch: Some(branch.clone()),
                });
                let fewest = best.map_or(u32::MAX, |(_, f)| f);
                if differing < fewest {
                    best = Some((candidates.len() + walked.len() - 1, differing));
                    since_best = 0;
                    if differing == 0 {
                        break;
                    }
                } else {
                    since_best += 1;
                    // Far past the closest match and getting no nearer.
                    if since_best >= 60 {
                        break;
                    }
                }
            }
            let mut all = candidates;
            all.extend(walked);
            return attach(folder, all, best, default);
        }
    }

    attach(folder, candidates, best, default)
}

/// Point the folder's branch at the winning version, keeping every file.
fn attach(
    folder: &Path,
    candidates: Vec<Candidate>,
    best: Option<(usize, u32)>,
    default: Option<String>,
) -> AppResult<ConnectResult> {
    let Some((index, _)) = best else {
        return Err(AppError::invalid(
            "That GitHub project has no history yet, so there is nothing to connect this folder to.",
        ));
    };
    let winner = &candidates[index];
    let branch = winner
        .branch
        .clone()
        .or(default)
        .unwrap_or_else(|| "main".to_string());

    // `--mixed` moves the branch and Git's index, never the working files.
    git(folder, &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])?;
    git(folder, &["reset", "--quiet", "--mixed", &winner.commit])?;
    restore_left_out(folder);
    if git(folder, &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{branch}")]).is_ok() {
        let _ = git(folder, &["branch", "--set-upstream-to", &format!("origin/{branch}")]);
    }

    let changed_files = git(folder, &["status", "--porcelain", "--untracked-files=all"])
        .map(|out| out.lines().filter(|l| !l.trim().is_empty()).count() as u32)
        .unwrap_or(0);

    Ok(ConnectResult {
        repository: describe(folder)?,
        matched: winner.label.clone(),
        changed_files,
    })
}

/// Put back files GitHub leaves out of every ZIP.
///
/// A project can mark files `export-ignore` in `.gitattributes` (tests, CI
/// settings), and GitHub's ZIP leaves them out. They would otherwise show up
/// as deletions the person never made, and a careless commit would delete
/// them from the project. Only missing files are written; nothing that is in
/// the folder is touched.
fn restore_left_out(folder: &Path) {
    let Ok(deleted) = git(folder, &["ls-files", "--deleted", "-z"]) else {
        return;
    };
    let missing: Vec<&str> = deleted.split('\0').map(str::trim).filter(|p| !p.is_empty()).collect();
    if missing.is_empty() {
        return;
    }

    // A whole folder is usually marked (`tests/ export-ignore`), and Git
    // answers for the folder, asked as `tests/`, not for the files in it. So
    // each file is asked about along with every folder above it.
    let mut asked: Vec<String> = Vec::new();
    for file in &missing {
        let mut at = 0;
        while let Some(slash) = file[at..].find('/') {
            at += slash + 1;
            asked.push(file[..at].to_string());
        }
        asked.push((*file).to_string());
    }
    asked.sort();
    asked.dedup();

    let mut marked: std::collections::HashSet<String> = std::collections::HashSet::new();
    for chunk in asked.chunks(200) {
        // `--cached`: the attributes as the project has them, which still
        // works when `.gitattributes` itself was left out of the ZIP.
        let mut args = vec!["check-attr", "--cached", "-z", "export-ignore", "--"];
        args.extend(chunk.iter().map(String::as_str));
        let Ok(out) = git(folder, &args) else { continue };
        // `-z` output is path, attribute, value, each ended by NUL.
        let fields: Vec<&str> = out.split('\0').collect();
        for entry in fields.chunks(3) {
            if let [path, _, value] = entry {
                if value.trim() == "set" {
                    marked.insert(path.trim().to_string());
                }
            }
        }
    }

    let left_out: Vec<String> = missing
        .iter()
        .filter(|file| {
            marked.contains(**file)
                || file.match_indices('/').any(|(i, _)| marked.contains(&file[..=i]))
        })
        .map(|file| (*file).to_string())
        .collect();

    for chunk in left_out.chunks(200) {
        let mut args = vec!["checkout", "--"];
        args.extend(chunk.iter().map(String::as_str));
        let _ = git(folder, &args);
    }
}

/// The project's default branch, as GitHub reports it.
fn default_remote_branch(folder: &Path) -> Option<String> {
    let symref = git(folder, &["ls-remote", "--symref", "origin", "HEAD"]).ok()?;
    let from_remote = symref.lines().find_map(|line| {
        line.strip_prefix("ref: refs/heads/")
            .and_then(|rest| rest.split_whitespace().next())
            .map(str::to_string)
    });
    from_remote.or_else(|| {
        ["main", "master"]
            .into_iter()
            .find(|b| {
                git(folder, &["rev-parse", "--verify", "--quiet", &format!("refs/remotes/origin/{b}")]).is_ok()
            })
            .map(str::to_string)
    })
}

/// Versions to compare, the folder name's own version first, then every tag
/// (newest first) and every branch.
fn candidates(folder: &Path, version: Option<&str>, default: Option<&str>) -> Vec<Candidate> {
    let mut list: Vec<Candidate> = Vec::new();
    let commit_of = |rev: &str| {
        git(folder, &["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")])
            .ok()
            .map(|c| c.trim().to_string())
    };

    if let Some(version) = version.map(str::trim).filter(|v| !v.is_empty() && !v.starts_with('-')) {
        let bare = version.trim_start_matches(['v', 'V']);
        for tag in [version.to_string(), format!("v{bare}"), bare.to_string()] {
            if let Some(commit) = commit_of(&format!("refs/tags/{tag}")) {
                list.push(Candidate { commit, label: tag, branch: None });
            }
        }
        if let Some(commit) = commit_of(&format!("refs/remotes/origin/{version}")) {
            list.push(Candidate { commit, label: version.to_string(), branch: Some(version.to_string()) });
        }
        // A ZIP of one commit is named after its full hash.
        if version.len() >= 7 && version.chars().all(|c| c.is_ascii_hexdigit()) {
            if let Some(commit) = commit_of(version) {
                list.push(Candidate { label: version[..7].to_string(), commit, branch: default.map(str::to_string) });
            }
        }
    }

    // One call for every ref, with annotated tags already peeled to their
    // commit (`*objectname`), rather than one `rev-parse` per ref.
    let refs = git(
        folder,
        &[
            "for-each-ref",
            "--sort=-creatordate",
            "--format=%(refname)%09%(objectname)%09%(*objectname)",
            "refs/tags",
            "refs/remotes/origin",
        ],
    )
    .unwrap_or_default();
    let (mut tags, mut branches) = (0, 0);
    for line in refs.lines() {
        let mut fields = line.trim().split('\t');
        let (Some(name), Some(object)) = (fields.next(), fields.next()) else {
            continue;
        };
        let commit = fields.next().filter(|peeled| !peeled.is_empty()).unwrap_or(object).to_string();
        if name.ends_with("/HEAD") || commit.is_empty() {
            continue;
        }
        if let Some(tag) = name.strip_prefix("refs/tags/") {
            if tags < MAX_TAGS {
                tags += 1;
                list.push(Candidate { commit, label: tag.to_string(), branch: None });
            }
        } else if let Some(branch) = name.strip_prefix("refs/remotes/origin/") {
            if branches < MAX_BRANCHES {
                branches += 1;
                list.push(Candidate { commit, label: branch.to_string(), branch: Some(branch.to_string()) });
            }
        }
    }

    list
}

/// How many files differ between a commit and the folder's tree.
fn count_differences(folder: &Path, commit: &str, tree: &str) -> u32 {
    git(folder, &["diff", "--name-only", "--no-renames", commit, tree])
        .map(|out| out.lines().filter(|l| !l.trim().is_empty()).count() as u32)
        .unwrap_or(u32::MAX)
}

/* -------------------------------------------------------------------------- */
/* Sending changes                                                             */
/* -------------------------------------------------------------------------- */

/// Where the person's commits would go, and how.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionPlan {
    /// The project the pull request goes to, `owner/name`.
    pub target: String,
    pub target_url: String,
    /// The branch the pull request asks to merge into.
    pub base_branch: String,
    /// The signed-in account.
    pub login: String,
    /// The account can push to `target`: no fork needed.
    pub can_push: bool,
    /// The account's copy of `target`, once there is one.
    pub fork: Option<String>,
    /// Commits not yet on `target`'s base branch.
    pub commits: u32,
    /// Files changed but not committed; they are not sent.
    pub uncommitted: u32,
    pub current_branch: String,
    /// On the base branch: a new branch is made for the commits.
    pub needs_branch: bool,
    pub suggested_title: String,
    pub suggested_branch: String,
}

/// A pull request that was opened (or was already open).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionResult {
    pub url: String,
    pub number: u64,
    /// A fork was made or used.
    pub forked: bool,
    pub branch: String,
    pub repository: Repository,
}

fn signed_in_login() -> AppResult<String> {
    if !gh_installed() {
        return Err(AppError::new(
            ErrorKind::GitHubCliMissing,
            "Sending changes uses the official GitHub CLI, which is not installed. Get it from cli.github.com, then try again.",
        ));
    }
    super::auth::account().map(|a| a.login).ok_or_else(|| {
        AppError::new(ErrorKind::NotAuthenticated, "Sign in to GitHub first, so your changes can be sent from your account.")
    })
}

/// `owner/name` of a remote, if it is on GitHub.
fn remote_slug(repo: &Path, remote: &str) -> Option<String> {
    let url = git(repo, &["remote", "get-url", remote]).ok()?;
    slug_from_url(&parse_github_url(&url)?)
}

/// Work out where the commits on the current branch would go.
pub fn plan(repo: &Path) -> AppResult<ContributionPlan> {
    let login = signed_in_login()?;

    // A fork sends to its original project; anything else to its own.
    let (target_remote, target) = match remote_slug(repo, "upstream") {
        Some(slug) => ("upstream", slug),
        None => (
            "origin",
            remote_slug(repo, "origin").ok_or_else(|| {
                AppError::invalid("This project is not connected to a GitHub project, so there is nowhere to send it.")
            })?,
        ),
    };

    let info = gh_raw(
        Some(repo),
        &["api", &format!("repos/{target}"), "--jq", "[.permissions.push, .default_branch] | @tsv"],
    )?;
    if !info.ok() {
        return Err(AppError::new(ErrorKind::Network, format!("Could not read {target} on GitHub.")).with_detail(&info.stderr));
    }
    let mut fields = info.stdout.trim().split('\t');
    let can_push = fields.next() == Some("true");
    let base_branch = fields
        .next()
        .map(str::trim)
        .filter(|b| !b.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| crate::git::repo::default_branch(repo));

    let fork = (target_remote == "upstream").then(|| remote_slug(repo, "origin")).flatten();

    // The project's newest version of the base branch, so the count below is
    // of commits it really lacks. A remote added by hand may never have been
    // fetched at all. Offline, the last known version is used.
    let _ = git_raw(repo, &["fetch", "--quiet", target_remote, &base_branch]);

    let base_ref = format!("refs/remotes/{target_remote}/{base_branch}");
    let range = if git(repo, &["rev-parse", "--verify", "--quiet", &base_ref]).is_ok() {
        format!("{base_ref}..HEAD")
    } else {
        "HEAD".to_string()
    };
    let commits = git(repo, &["rev-list", "--count", &range])
        .ok()
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0);
    let uncommitted = git(repo, &["status", "--porcelain"])
        .map(|out| out.lines().filter(|l| !l.trim().is_empty()).count() as u32)
        .unwrap_or(0);

    let current_branch = crate::git::current_branch(repo)?;
    let suggested_title = git(repo, &["log", "-1", "--format=%s"]).unwrap_or_default().trim().to_string();

    Ok(ContributionPlan {
        target_url: format!("https://github.com/{target}"),
        target,
        needs_branch: current_branch == base_branch,
        suggested_branch: branch_name_from(&suggested_title),
        base_branch,
        login,
        can_push,
        fork,
        commits,
        uncommitted,
        current_branch,
        suggested_title,
    })
}

/// A branch name made from a commit title: `Fix the login button` becomes
/// `fix-the-login-button`.
pub fn branch_name_from(title: &str) -> String {
    let mut name = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c.to_ascii_lowercase());
        } else if !name.ends_with('-') && !name.is_empty() {
            name.push('-');
        }
        if name.len() >= 40 {
            break;
        }
    }
    let name = name.trim_matches('-').to_string();
    if name.is_empty() {
        "my-changes".to_string()
    } else {
        name
    }
}

/// Send the commits on the current branch to the project as a pull request.
pub fn send(repo: &Path, branch: &str, title: &str, body: &str) -> AppResult<ContributionResult> {
    let plan = plan(repo)?;
    let title = title.trim();

    if plan.commits == 0 {
        return Err(AppError::invalid(if plan.uncommitted > 0 {
            "Commit your changes first. Only committed work can be sent."
        } else {
            "There is nothing to send: this branch has no commits that the project does not already have."
        }));
    }
    if title.is_empty() {
        return Err(AppError::invalid("Give the request a title, so the owner knows what it is."));
    }

    // The commits go on their own branch, never the project's main one.
    let branch = if plan.needs_branch {
        let branch = branch.trim().to_string();
        crate::git::validate_branch_name(repo, &branch)?;
        if branch == plan.base_branch {
            return Err(AppError::invalid(format!("Pick a name other than {}; that is the project's main branch.", plan.base_branch)));
        }
        if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
            return Err(AppError::invalid(format!("You already have a branch called {branch}. Pick another name.")));
        }
        git(repo, &["checkout", "-b", &branch])?;
        // The base branch goes back to the project's own version: the new
        // work lives on the new branch now.
        let remote = if plan.fork.is_some() { "upstream" } else { "origin" };
        let base_ref = format!("refs/remotes/{remote}/{}", plan.base_branch);
        if git(repo, &["rev-parse", "--verify", "--quiet", &base_ref]).is_ok() {
            let _ = git(repo, &["branch", "--force", &plan.base_branch, &base_ref]);
        }
        branch
    } else {
        plan.current_branch.clone()
    };

    let (head, forked) = if plan.can_push && plan.fork.is_none() {
        push(repo, "origin", &branch)?;
        (branch.clone(), false)
    } else {
        let fork = match &plan.fork {
            Some(fork) => fork.clone(),
            None => make_fork(repo, &plan.target)?,
        };
        push_with_retry(repo, &branch)?;
        let owner = fork.split('/').next().unwrap_or(&plan.login).to_string();
        (format!("{owner}:{branch}"), true)
    };

    let (url, number) = open_pull_request(repo, &plan.target, &plan.base_branch, &head, &branch, title, body)?;

    Ok(ContributionResult {
        url,
        number,
        forked,
        branch,
        repository: describe(repo)?,
    })
}

/// Make (or find) the account's fork of `target`, and wire the remotes so
/// `origin` is the fork and `upstream` the original, as Sync expects.
fn make_fork(repo: &Path, target: &str) -> AppResult<String> {
    let out = gh_raw(
        Some(repo),
        &["api", "--method", "POST", &format!("repos/{target}/forks"), "--jq", ".full_name"],
    )?;
    let fork = out.stdout.trim().to_string();
    if !out.ok() || !valid_slug(&fork) {
        return Err(AppError::new(
            ErrorKind::Rejected,
            format!("GitHub would not make your copy of {target}. Some projects do not allow forks."),
        )
        .with_detail(&out.stderr));
    }

    if remote_slug(repo, "upstream").is_none() {
        git(repo, &["remote", "rename", "origin", "upstream"])?;
    } else {
        let _ = git(repo, &["remote", "remove", "origin"]);
    }
    git(repo, &["remote", "add", "origin", &format!("https://github.com/{fork}.git")])?;
    Ok(fork)
}

fn push(repo: &Path, remote: &str, branch: &str) -> AppResult<()> {
    let out = git_raw(repo, &["push", "--set-upstream", remote, &format!("refs/heads/{branch}:refs/heads/{branch}")])?;
    if out.ok() {
        return Ok(());
    }
    let lower = out.stderr.to_lowercase();
    let error = if lower.contains("permission") || lower.contains("403") {
        AppError::new(ErrorKind::NotAuthenticated, "GitHub did not let this account push there.")
    } else if lower.contains("could not resolve host") || lower.contains("unable to access") {
        AppError::new(ErrorKind::Network, "Could not reach GitHub. Check your internet connection and try again.")
    } else {
        AppError::new(ErrorKind::Rejected, "Could not send your branch to GitHub.")
    };
    Err(error.with_detail(&out.stderr))
}

/// A brand-new fork takes a few seconds to appear; push until it has.
fn push_with_retry(repo: &Path, branch: &str) -> AppResult<()> {
    let mut last = None;
    for attempt in 0..8 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(3));
        }
        match push(repo, "origin", branch) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind == ErrorKind::Network => return Err(error),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or_else(|| AppError::new(ErrorKind::Rejected, "Could not send your branch to your copy on GitHub.")))
}

/// Open the pull request, or return the one already open for this branch.
fn open_pull_request(
    repo: &Path,
    target: &str,
    base: &str,
    head: &str,
    branch: &str,
    title: &str,
    body: &str,
) -> AppResult<(String, u64)> {
    let out = gh_raw(
        Some(repo),
        &[
            "pr",
            "create",
            "--repo",
            target,
            "--base",
            base,
            "--head",
            head,
            // Joined, so a title starting with `-` is not read as an option.
            &format!("--title={title}"),
            &format!("--body={body}"),
        ],
    )?;

    let read_url = |text: &str| -> Option<(String, u64)> {
        let url = text
            .split_whitespace()
            .find(|w| w.starts_with("https://github.com/") && w.contains("/pull/"))?
            .to_string();
        let number = url.rsplit('/').next()?.parse().ok()?;
        Some((url, number))
    };

    if out.ok() {
        if let Some(found) = read_url(&out.stdout) {
            return Ok(found);
        }
    }
    // Already open: `gh` names it in the error.
    if out.stderr.to_lowercase().contains("already exists") {
        if let Some(found) = read_url(&out.stderr) {
            return Ok(found);
        }
    }
    if out.stderr.to_lowercase().contains("no commits between") {
        return Err(AppError::invalid(format!(
            "{branch} has nothing that {target} does not already have, so there is nothing to ask them to merge."
        )));
    }
    Err(AppError::new(
        ErrorKind::Rejected,
        format!("Your branch is on GitHub, but the request to {target} could not be opened. You can open it from GitHub's page for your branch."),
    )
    .with_detail(&out.stderr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_a_release_folder_name() {
        let splits = name_splits("GitEasy-1.1.0");
        assert_eq!(splits[0], ("GitEasy".to_string(), Some("1.1.0".to_string())));
        assert_eq!(splits.last().unwrap(), &("GitEasy-1.1.0".to_string(), None));
    }

    #[test]
    fn splits_a_dashed_project_name_every_way() {
        let splits = name_splits("my-cool-app-main");
        assert_eq!(splits[0], ("my-cool-app".to_string(), Some("main".to_string())));
        assert!(splits.contains(&("my".to_string(), Some("cool-app-main".to_string()))));
        assert!(splits.contains(&("my-cool-app-main".to_string(), None)));
    }

    #[test]
    fn drops_a_windows_duplicate_suffix() {
        assert_eq!(name_splits("GitEasy-main (2)")[0], ("GitEasy".to_string(), Some("main".to_string())));
    }

    #[test]
    fn finds_github_links_in_text() {
        let text = "See [GitEasy](https://github.com/daxpatel235/GitEasy/tree/main) and \
                    git@github.com:other/thing.git, plus https://github.com/user-attachments/assets/x \
                    and https://github.com/daxpatel235/GitEasy again.";
        assert_eq!(github_links(text), vec!["daxpatel235/GitEasy", "other/thing"]);
    }

    #[test]
    fn reads_a_project_from_what_was_pasted() {
        assert_eq!(parse_project("daxpatel235/GitEasy").as_deref(), Some("daxpatel235/GitEasy"));
        assert_eq!(parse_project("https://github.com/daxpatel235/GitEasy").as_deref(), Some("daxpatel235/GitEasy"));
        assert_eq!(parse_project("https://github.com/a/b.git").as_deref(), Some("a/b"));
        assert_eq!(parse_project("github.com/a/b").as_deref(), Some("a/b"));
        assert_eq!(parse_project("https://gitlab.com/a/b"), None);
        assert_eq!(parse_project("--upload-pack=x/y"), None);
    }

    #[test]
    fn rejects_slugs_that_are_not_github_names() {
        assert!(valid_slug("owner/name.with_dots-1"));
        assert!(!valid_slug("-owner/name"));
        assert!(!valid_slug("owner/-name"));
        assert!(!valid_slug("owner/.."));
        assert!(!valid_slug("owner/name/extra"));
        assert!(!valid_slug("own er/name"));
    }

    /// Files a ZIP leaves out (`export-ignore`) come back; real deletions and
    /// edits stay as the person made them.
    #[test]
    fn puts_back_only_files_left_out_of_a_zip() {
        let dir = std::env::temp_dir().join(format!("giteasy-left-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        let write = |path: &str, text: &str| std::fs::write(dir.join(path), text).unwrap();
        write(".gitattributes", "tests/ export-ignore\n.gitattributes export-ignore\n");
        write("tests/check.txt", "a test\n");
        write("app.txt", "the app\n");
        write("gone.txt", "deleted by the person\n");

        let run = |args: &[&str]| git(&dir, args).unwrap();
        run(&["init", "-q"]);
        run(&["add", "--all"]);
        run(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "start"]);

        // What a ZIP plus the person's own work looks like.
        std::fs::remove_dir_all(dir.join("tests")).unwrap();
        std::fs::remove_file(dir.join(".gitattributes")).unwrap();
        std::fs::remove_file(dir.join("gone.txt")).unwrap();
        write("app.txt", "the app, edited\n");

        restore_left_out(&dir);

        assert!(dir.join("tests/check.txt").exists());
        assert!(dir.join(".gitattributes").exists());
        assert!(!dir.join("gone.txt").exists());
        assert_eq!(std::fs::read_to_string(dir.join("app.txt")).unwrap(), "the app, edited\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn makes_branch_names_from_titles() {
        assert_eq!(branch_name_from("Fix the login button!"), "fix-the-login-button");
        assert_eq!(branch_name_from("   "), "my-changes");
        assert!(branch_name_from(&"word ".repeat(30)).len() <= 40);
    }
}
