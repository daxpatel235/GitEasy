//! The engine and the model files: which models there are, where they live,
//! whether they are there, and getting them there.
//!
//! None of it is in the installer. Each is downloaded once — from the setup's
//! model page, from Settings, or the first time someone clicks Generate —
//! into the app's data folder:
//!
//! ```text
//! <data dir>/local-ai/
//!   choice                      "yes" / "no" — written by the installer or the app
//!   active-model                the id of the model Generate uses
//!   idle                        seconds before an idle model is stopped
//!   engine/<build>/…            llama.cpp's llama-server, unpacked (shared)
//!   model/<file>.gguf           each downloaded model
//! ```
//!
//! Every download is checked against a SHA-256 pinned below, so a truncated or
//! tampered file is never run. Downloads resume where they stopped.

use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult, ErrorKind};

/// One file to download.
pub struct Asset {
    pub url: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

/// One of the models GitEasy offers.
pub struct ModelSpec {
    /// Stable id, stored in `active-model` and passed by the installer.
    pub id: &'static str,
    pub name: &'static str,
    /// What it is best for, in one line under the name.
    pub summary: &'static str,
    /// Memory the engine uses with this model loaded (context and buffers
    /// included), measured from llama-server's working set.
    pub memory: u64,
    pub asset: Asset,
}

/// Where GitEasy's models are published: its fine-tunes, on Hugging Face.
/// A macro so the file URLs below are joined at compile time with `concat!`.
macro_rules! model_repo {
    () => {
        "https://huggingface.co/daxpatel235/GitEasy-Commit/resolve/main/"
    };
}
#[cfg(test)]
const MODEL_REPO: &str = model_repo!();

/// GitEasy's own models: Qwen2.5-Coder fine-tuned to write one commit line
/// per file, 4-bit (Q4_K_M), with the vocabulary trimmed to what code uses.
/// Apache-2.0. The hashes are the files that were benchmarked.
pub static MODELS: [ModelSpec; 2] = [
    ModelSpec {
        id: "1.5b",
        name: "GitEasy Commit 1.5B",
        summary: "Most accurate. Best for bigger or more complex changes. About 1.5 s a file.",
        memory: 1_602 * 1024 * 1024,
        asset: Asset {
            url: concat!(model_repo!(), "GitEasy-Commit-1.5B-Q4_K_M.gguf"),
            file: "GitEasy-Commit-1.5B-Q4_K_M.gguf",
            sha256: "eb6e815076e18fed52e904e0b7214f6744e3608b201034f785291b5387676b25",
            size: 883_968_896,
        },
    },
    ModelSpec {
        id: "0.5b",
        name: "GitEasy Commit 0.5B",
        summary: "Fastest and smallest. Great for everyday changes and older PCs. About 0.7 s a file.",
        memory: 431 * 1024 * 1024,
        asset: Asset {
            url: concat!(model_repo!(), "GitEasy-Commit-0.5B-Q4_K_M.gguf"),
            file: "GitEasy-Commit-0.5B-Q4_K_M.gguf",
            sha256: "44a21a460f01aec406f2049d9c5b48d10b19d8c278a984f578bee335fbeacb14",
            size: 319_857_024,
        },
    },
];

/// Used until the person picks one: the more accurate model.
pub const DEFAULT_MODEL: &str = "1.5b";

/// Whether the models are GitEasy's own fine-tunes. A fine-tuned model is
/// asked with the short prompt (no worked examples) it was trained on.
pub const MODEL_IS_TUNED: bool = true;

/// The llama.cpp release the engine is pinned to. Changing it means updating
/// every URL, hash and size below together.
const ENGINE_BUILD: &str = "b13418";

/// llama.cpp's CPU build for this platform. MIT.
#[cfg(all(windows, target_arch = "x86_64"))]
static ENGINE: Option<Asset> = Some(Asset {
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13418/llama-b13418-bin-win-cpu-x64.zip",
    file: "llama-b13418-bin-win-cpu-x64.zip",
    sha256: "04e64b1c07fb7ef70a332fcb6ed44accbc444ef56600b3b4046cfdbf870d36b9",
    size: 27_602_208,
});

#[cfg(all(windows, target_arch = "aarch64"))]
static ENGINE: Option<Asset> = Some(Asset {
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13418/llama-b13418-bin-win-cpu-arm64.zip",
    file: "llama-b13418-bin-win-cpu-arm64.zip",
    sha256: "9ecd19f1a734625b3832ba5cb5b553c2de76adb89897604b3de33c16d7254290",
    size: 15_429_236,
});

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
static ENGINE: Option<Asset> = Some(Asset {
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13418/llama-b13418-bin-macos-arm64.tar.gz",
    file: "llama-b13418-bin-macos-arm64.tar.gz",
    sha256: "b6e79526234c31dc9f464cc192ef40458c392471823652b1ad437bde417f2b8f",
    size: 17_756_043,
});

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
static ENGINE: Option<Asset> = Some(Asset {
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13418/llama-b13418-bin-ubuntu-x64.tar.gz",
    file: "llama-b13418-bin-ubuntu-x64.tar.gz",
    sha256: "acc02513631850b59f377104d043a054681a10d73a111e5933c52745c90a0f39",
    size: 24_681_205,
});

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
static ENGINE: Option<Asset> = Some(Asset {
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13418/llama-b13418-bin-ubuntu-arm64.tar.gz",
    file: "llama-b13418-bin-ubuntu-arm64.tar.gz",
    sha256: "245f8c1b91f27df7b4270030b46dfe29faf16548b3a72d3ecd152958d86e2acb",
    size: 20_070_476,
});

/// llama.cpp publishes no CPU build for anything else GitEasy ships on (Intel
/// Macs). There the descriptions come from the diff facts alone.
#[cfg(not(any(
    all(windows, target_arch = "x86_64"),
    all(windows, target_arch = "aarch64"),
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "linux", target_arch = "aarch64"),
)))]
static ENGINE: Option<Asset> = None;

static DOWNLOADING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
/// The models the running download is fetching, for the status.
static DOWNLOADING_MODELS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());



/* -------------------------------------------------------------------------- */
/* Paths                                                                       */
/* -------------------------------------------------------------------------- */

pub fn root() -> PathBuf {
    crate::store::data_dir().join("local-ai")
}

fn model_dir() -> PathBuf {
    root().join("model")
}

fn model_file(spec: &ModelSpec) -> PathBuf {
    model_dir().join(spec.asset.file)
}

/// The model Generate uses.
pub fn model_path() -> PathBuf {
    model_file(active_spec())
}

fn engine_dir() -> PathBuf {
    root().join("engine").join(ENGINE_BUILD)
}

fn choice_path() -> PathBuf {
    root().join("choice")
}

fn active_path() -> PathBuf {
    root().join("active-model")
}

/// Where the engine's own output goes, for diagnosing a failed start.
pub fn log_path() -> PathBuf {
    root().join("engine.log")
}

fn server_name() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

/// The unpacked `llama-server`, wherever in the archive it sat.
pub fn server_binary() -> Option<PathBuf> {
    if !engine_dir().join(".ready").exists() {
        return None;
    }
    find_file(&engine_dir(), server_name(), 4)
}

fn find_file(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut folders = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            folders.push(path);
        } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return Some(path);
        }
    }

    if depth == 0 {
        return None;
    }
    folders.into_iter().find_map(|folder| find_file(&folder, name, depth - 1))
}

/* -------------------------------------------------------------------------- */
/* Which models there are, and which one is used                              */
/* -------------------------------------------------------------------------- */

pub fn model_spec(id: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|m| m.id == id)
}

/// The model is there and complete. Its hash was checked when it arrived;
/// re-hashing a gigabyte on every status call would make the dialog slow.
fn model_ready_for(spec: &ModelSpec) -> bool {
    fs::metadata(model_file(spec))
        .map(|m| m.len() == spec.asset.size)
        .unwrap_or(false)
}

/// The model Generate uses: the one chosen, while it is downloaded; else the
/// first one that is; else the default, ready to be downloaded.
pub fn active_spec() -> &'static ModelSpec {
    let chosen = fs::read_to_string(active_path())
        .ok()
        .and_then(|text| model_spec(text.trim()));

    if let Some(spec) = chosen {
        if model_ready_for(spec) {
            return spec;
        }
    }
    if let Some(ready) = MODELS.iter().find(|m| model_ready_for(m)) {
        return ready;
    }
    chosen
        .or_else(|| model_spec(DEFAULT_MODEL))
        .unwrap_or(&MODELS[0])
}

/// Make `id` the model Generate uses. The caller restarts the engine.
pub fn set_active_model(id: &str) -> AppResult<()> {
    let spec = model_spec(id).ok_or_else(|| AppError::invalid("There is no model by that name."))?;
    fs::create_dir_all(root()).map_err(disk)?;
    fs::write(active_path(), spec.id).map_err(disk)
}

/* -------------------------------------------------------------------------- */
/* State                                                                       */
/* -------------------------------------------------------------------------- */

pub fn supported() -> bool {
    ENGINE.is_some()
}

fn engine_ready() -> bool {
    server_binary().is_some()
}

/// The model Generate uses is downloaded.
pub fn model_ready() -> bool {
    model_ready_for(active_spec())
}

/// The engine and the model Generate uses are both ready.
pub fn installed() -> bool {
    supported() && engine_ready() && model_ready()
}

/// What the person chose: in the installer, in the commit dialog, or in
/// Settings. `None` until they have been asked.
pub fn read_choice() -> Option<bool> {
    let text = fs::read_to_string(choice_path()).ok()?;
    match text.trim().to_ascii_lowercase().as_str() {
        "yes" | "1" | "true" => Some(true),
        "no" | "0" | "false" => Some(false),
        _ => None,
    }
}

pub fn write_choice(enabled: bool) -> AppResult<()> {
    fs::create_dir_all(root()).map_err(disk)?;
    fs::write(choice_path(), if enabled { "yes" } else { "no" }).map_err(disk)
}

/// How long the engine may sit unused before it is stopped, in seconds, as
/// offered in Settings. 0 means "only when GitEasy closes".
pub const IDLE_CHOICES: [u64; 7] = [15, 30, 60, 120, 300, 600, 0];

/// Short: the model loads again in about a second when it is next needed, and
/// the memory (0.4–1.6 GB) is back for everything else in the meantime.
pub const DEFAULT_IDLE_SECONDS: u64 = 30;

fn idle_path() -> PathBuf {
    root().join("idle")
}

/// "Stop the model when it has been idle for …".
pub fn read_idle_seconds() -> u64 {
    fs::read_to_string(idle_path())
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .filter(|seconds| IDLE_CHOICES.contains(seconds))
        .unwrap_or(DEFAULT_IDLE_SECONDS)
}

pub fn write_idle_seconds(seconds: u64) -> AppResult<()> {
    if !IDLE_CHOICES.contains(&seconds) {
        return Err(AppError::invalid("That is not one of the idle times on offer."));
    }
    fs::create_dir_all(root()).map_err(disk)?;
    fs::write(idle_path(), seconds.to_string()).map_err(disk)
}

/// One model, as Settings and the commit dialog list it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    pub id: String,
    pub name: String,
    pub summary: String,
    /// The download, in bytes.
    pub size_bytes: u64,
    /// Memory it takes while it runs, in bytes.
    pub memory_bytes: u64,
    pub installed: bool,
    /// The one Generate uses.
    pub active: bool,
    /// Part of the download that is running now.
    pub downloading: bool,
    /// Still to download for this model alone, in bytes (less once a download
    /// has been part-way). The engine comes on top: `engine_bytes`.
    pub remaining_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAiStatus {
    /// False on platforms with no CPU engine (Intel Macs).
    pub supported: bool,
    /// The engine and the model Generate uses are both ready.
    pub installed: bool,
    /// The person's answer, if they have given one.
    pub enabled: Option<bool>,
    /// Seconds the model may sit unused before it is stopped; 0 = only when
    /// GitEasy closes. It is also stopped when GitEasy is minimised.
    pub idle_seconds: u64,
    /// The model Generate uses.
    pub model_id: String,
    pub model_name: String,
    /// Memory that model takes while it runs, in bytes.
    pub memory_bytes: u64,
    /// Still to download before Generate can use that model, engine included.
    pub download_bytes: u64,
    /// The engine, if it still has to be downloaded (shared by every model).
    pub engine_bytes: u64,
    /// What the downloaded files take on disk.
    pub installed_bytes: u64,
    pub downloading: bool,
    /// Every model on offer, in order.
    pub models: Vec<ModelOption>,
}

fn remaining_for(spec: &ModelSpec) -> u64 {
    if model_ready_for(spec) {
        return 0;
    }
    let partial = fs::metadata(part_path(&model_file(spec), &spec.asset))
        .map(|m| m.len())
        .unwrap_or(0);
    spec.asset.size.saturating_sub(partial)
}

pub fn status() -> LocalAiStatus {
    let active = active_spec();
    let engine_bytes = match ENGINE.as_ref() {
        Some(engine) if !engine_ready() => engine.size,
        _ => 0,
    };
    let fetching = DOWNLOADING_MODELS.lock().map(|g| g.clone()).unwrap_or_default();
    let downloading = DOWNLOADING.load(Ordering::SeqCst);

    let models = MODELS
        .iter()
        .map(|spec| ModelOption {
            id: spec.id.to_string(),
            name: spec.name.to_string(),
            summary: spec.summary.to_string(),
            size_bytes: spec.asset.size,
            memory_bytes: spec.memory,
            installed: model_ready_for(spec),
            active: spec.id == active.id,
            downloading: downloading && fetching.contains(&spec.id),
            remaining_bytes: remaining_for(spec),
        })
        .collect();

    LocalAiStatus {
        supported: supported(),
        installed: installed(),
        enabled: read_choice(),
        idle_seconds: read_idle_seconds(),
        model_id: active.id.to_string(),
        model_name: active.name.to_string(),
        memory_bytes: active.memory,
        download_bytes: if supported() { engine_bytes + remaining_for(active) } else { 0 },
        engine_bytes,
        installed_bytes: folder_size(&root().join("engine")) + folder_size(&model_dir()),
        downloading,
        models,
    }
}

fn folder_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };

    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                folder_size(&path)
            } else {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

/* -------------------------------------------------------------------------- */
/* Download                                                                    */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    /// engine | model | verifying | unpacking | done
    pub phase: &'static str,
    /// The model being fetched; none for the engine.
    pub model: Option<&'static str>,
    /// Bytes received so far, across everything in this download.
    pub received: u64,
    pub total: u64,
}

pub fn cancel_download() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Fetch the engine if it is missing, then each of `ids` that is missing
/// (the model Generate uses when `ids` is empty), reporting progress as it
/// goes. A model downloaded while the one in use is not becomes the one in
/// use.
pub fn download(ids: &[String], mut progress: impl FnMut(DownloadProgress)) -> AppResult<()> {
    let engine = ENGINE.as_ref().ok_or_else(unsupported)?;

    let mut specs: Vec<&'static ModelSpec> = Vec::new();
    for id in ids {
        let spec = model_spec(id).ok_or_else(|| AppError::invalid("There is no model by that name."))?;
        if !specs.iter().any(|s| s.id == spec.id) {
            specs.push(spec);
        }
    }
    if specs.is_empty() {
        specs.push(active_spec());
    }

    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        return Err(AppError::invalid("A model is already downloading."));
    }
    CANCEL.store(false, Ordering::SeqCst);
    if let Ok(mut fetching) = DOWNLOADING_MODELS.lock() {
        *fetching = specs.iter().map(|s| s.id).collect();
    }

    let result = download_missing(engine, &specs, &mut progress);

    if let Ok(mut fetching) = DOWNLOADING_MODELS.lock() {
        fetching.clear();
    }
    DOWNLOADING.store(false, Ordering::SeqCst);

    if result.is_ok() {
        // Downloading it is as clear a "yes" as the installer question.
        let _ = write_choice(true);
        // The one in use is not there yet, a downloaded one is: use that.
        let chosen_ready = fs::read_to_string(active_path())
            .ok()
            .and_then(|text| model_spec(text.trim()))
            .is_some_and(model_ready_for);
        if !chosen_ready {
            if let Some(first) = specs.iter().find(|s| model_ready_for(s)) {
                let _ = set_active_model(first.id);
            }
        }
        remove_retired_models();
    }
    result
}

fn download_missing(
    engine: &Asset,
    specs: &[&'static ModelSpec],
    progress: &mut dyn FnMut(DownloadProgress),
) -> AppResult<()> {
    fs::create_dir_all(root()).map_err(disk)?;

    let need_engine = !engine_ready();
    let needed: Vec<&'static ModelSpec> =
        specs.iter().copied().filter(|s| !model_ready_for(s)).collect();

    let mut total = 0;
    if need_engine {
        total += engine.size;
    }
    total += needed.iter().map(|s| s.asset.size).sum::<u64>();

    let mut done = 0;

    if need_engine {
        let downloads = root().join("downloads");
        fs::create_dir_all(&downloads).map_err(disk)?;

        let archive = downloads.join(engine.file);
        fetch(engine, engine.url, &archive, None, done, total, "engine", progress)?;
        done += engine.size;

        progress(DownloadProgress {
            phase: "unpacking",
            model: None,
            received: done,
            total,
        });
        unpack(&archive, &engine_dir())?;
        let _ = fs::remove_file(&archive);
    }

    for spec in needed {
        fs::create_dir_all(model_dir()).map_err(disk)?;
        let url = model_url(spec);
        fetch(&spec.asset, &url, &model_file(spec), Some(spec.id), done, total, "model", progress)?;
        done += spec.asset.size;
    }

    progress(DownloadProgress {
        phase: "done",
        model: None,
        received: done,
        total,
    });
    Ok(())
}

/// Where a model downloads from. Debug builds can point at a local mirror
/// with `GITEASY_MODEL_URL_BASE` to test the download path; the SHA-256 check
/// still decides whether a file is used.
fn model_url(spec: &ModelSpec) -> String {
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("GITEASY_MODEL_URL_BASE") {
        return format!("{}/{}", base.trim_end_matches('/'), spec.asset.file);
    }
    spec.asset.url.to_string()
}

/// Model files left from an earlier GitEasy (the stock Qwen model it once
/// used) are no use now: free their space once a current model is in.
fn remove_retired_models() {
    let Ok(entries) = fs::read_dir(model_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let current = MODELS
            .iter()
            .any(|m| name == m.asset.file || name == format!("{}.part", m.asset.file));
        if !current && (name.ends_with(".gguf") || name.ends_with(".gguf.part")) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn part_path(dest: &Path, asset: &Asset) -> PathBuf {
    dest.with_file_name(format!("{}.part", asset.file))
}

/// Download one asset to `dest`, resuming a `.part` file if there is one, and
/// only moving it into place once its SHA-256 matches.
#[allow(clippy::too_many_arguments)]
fn fetch(
    asset: &Asset,
    url: &str,
    dest: &Path,
    model: Option<&'static str>,
    base: u64,
    total: u64,
    phase: &'static str,
    progress: &mut dyn FnMut(DownloadProgress),
) -> AppResult<()> {
    let part = part_path(dest, asset);
    let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);

    if have > asset.size {
        let _ = fs::remove_file(&part);
        have = 0;
    }

    if have < asset.size {
        // No overall timeout — a gigabyte on a slow line takes as long as it
        // takes. A stalled connection still fails, after a minute of silence.
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(60))
            .build();

        let mut request = agent.get(url).set("User-Agent", "GitEasy");
        if have > 0 {
            request = request.set("Range", &format!("bytes={have}-"));
        }

        let response = request.call().map_err(|e| {
            AppError::new(
                ErrorKind::Network,
                "Could not download the model. Check your internet connection and try again.",
            )
            .with_detail(e.to_string())
        })?;

        // A server that ignores the range sends the whole file again.
        let resumed = have > 0 && response.status() == 206;
        if !resumed {
            have = 0;
        }

        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&part)
            .map_err(disk)?;

        let mut reader = response.into_reader();
        let mut buffer = vec![0u8; 256 * 1024];
        let mut last_report = Instant::now();

        loop {
            if CANCEL.load(Ordering::SeqCst) {
                return Err(AppError::invalid(
                    "Download paused. It picks up where it stopped next time.",
                ));
            }

            let n = reader.read(&mut buffer).map_err(|e| {
                AppError::new(
                    ErrorKind::Network,
                    "The download was interrupted. Try again — it continues from where it stopped.",
                )
                .with_detail(e.to_string())
            })?;

            if n == 0 {
                break;
            }

            file.write_all(&buffer[..n]).map_err(disk)?;
            have += n as u64;

            if last_report.elapsed() >= Duration::from_millis(150) {
                last_report = Instant::now();
                progress(DownloadProgress {
                    phase,
                    model,
                    received: base + have.min(asset.size),
                    total,
                });
            }
        }

        file.flush().map_err(disk)?;
    }

    progress(DownloadProgress {
        phase: "verifying",
        model,
        received: base + asset.size,
        total,
    });

    let actual = sha256_file(&part)?;
    if actual != asset.sha256 {
        let _ = fs::remove_file(&part);
        return Err(AppError::new(
            ErrorKind::Network,
            "The download arrived damaged (its checksum did not match), so it was thrown away. Try again.",
        ));
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest).map_err(disk)
}

fn sha256_file(path: &Path) -> AppResult<String> {
    let mut reader = BufReader::new(File::open(path).map_err(disk)?);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];

    loop {
        let n = reader.read(&mut buffer).map_err(disk)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }

    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Unpack the engine archive with the system's own `tar`, which reads both
/// `.zip` (Windows 10+ ships bsdtar) and `.tar.gz`.
fn unpack(archive: &Path, into: &Path) -> AppResult<()> {
    let staging = into.with_extension("unpacking");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(disk)?;

    let mut command = tar_command();
    command.arg("-xf").arg(archive).arg("-C").arg(&staging);

    let output = command.output().map_err(|e| {
        AppError::new(ErrorKind::Unknown, "Could not unpack the engine.").with_detail(e.to_string())
    })?;

    if !output.status.success() {
        let _ = fs::remove_dir_all(&staging);
        return Err(AppError::new(ErrorKind::Unknown, "Could not unpack the engine.")
            .with_detail(String::from_utf8_lossy(&output.stderr).to_string()));
    }

    let binary = find_file(&staging, server_name(), 4).ok_or_else(|| {
        AppError::new(
            ErrorKind::Unknown,
            "The engine download did not contain llama-server.",
        )
    })?;

    #[cfg(unix)]
    if let Some(folder) = binary.parent() {
        make_executable(folder);
    }
    #[cfg(not(unix))]
    let _ = binary;

    let _ = fs::remove_dir_all(into);
    fs::rename(&staging, into).map_err(disk)?;
    fs::write(into.join(".ready"), ENGINE_BUILD).map_err(disk)?;

    // Older engine builds are no use once this one is in place.
    if let Some(parent) = into.parent() {
        if let Ok(entries) = fs::read_dir(parent) {
            for entry in entries.flatten() {
                if entry.path() != into {
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
    }

    Ok(())
}

fn tar_command() -> Command {
    // On Windows, the System32 copy specifically: a Git Bash `tar` earlier on
    // PATH is GNU tar, which cannot read a zip.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let system_root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let mut command = Command::new(system_root.join("System32").join("tar.exe"));
        command.creation_flags(0x0800_0000);
        command
    }

    #[cfg(not(windows))]
    {
        Command::new("tar")
    }
}

#[cfg(unix)]
fn make_executable(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;

    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
            }
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Downloading from the Windows setup                                          */
/* -------------------------------------------------------------------------- */

/// Run by the setup's "Auto commit messages" page as
/// `GitEasy.exe --download-model <status file> <model id>…`.
///
/// The setup page cannot call into Rust, so the two talk through files next to
/// `status`:
///
/// * `status` — written here: three lines, the percentage, a sentence to show,
///   and the state (`running`, `done`, `error`, `cancelled`). ASCII only, so
///   NSIS reads it the same on every code page.
/// * `status.alive` — touched by the setup page twice a second. If it goes
///   quiet the setup was closed, and the download stops rather than carrying
///   on unseen. What arrived is kept; the app resumes it later.
/// * `status.cancel` — created by the "Download later" button.
pub fn download_for_setup(status: PathBuf, ids: Vec<String>) -> i32 {
    let alive = status.with_extension("alive");
    let cancel = status.with_extension("cancel");

    if let Some(folder) = status.parent() {
        let _ = fs::create_dir_all(folder);
    }

    let report = |percent: u64, text: &str, state: &str| {
        let _ = fs::write(
            &status,
            format!("{}\r\n{}\r\n{}\r\n", percent.min(100), ascii(text), state),
        );
    };

    report(0, "Starting the download...", "running");

    // Watch for "Download later" and for the setup going away.
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(1));

        let stale = fs::metadata(&alive)
            .and_then(|m| m.modified())
            .map(|touched| {
                touched
                    .elapsed()
                    .map(|age| age > Duration::from_secs(20))
                    .unwrap_or(false)
            })
            .unwrap_or(true);

        if stale || cancel.exists() {
            cancel_download();
        }
    });

    let result = download(&ids, |progress| {
        let percent = if progress.total > 0 {
            progress.received.saturating_mul(100) / progress.total
        } else {
            0
        };
        let what = progress
            .model
            .and_then(model_spec)
            .map(|m| m.name)
            .unwrap_or("the engine");
        let text = match progress.phase {
            "verifying" => format!("Checking {what} (SHA-256)..."),
            "unpacking" => "Unpacking the engine...".to_string(),
            "done" => "Downloaded and checked.".to_string(),
            _ => format!(
                "Downloading {what}: {} of {}",
                human_size(progress.received),
                human_size(progress.total)
            ),
        };
        report(percent, &text, "running");
    });

    match result {
        Ok(()) => {
            report(100, "Downloaded and checked. Auto commit messages are ready.", "done");
            0
        }
        Err(error) if CANCEL.load(Ordering::SeqCst) => {
            let _ = error;
            report(0, "Paused. GitEasy continues the download when you click Generate.", "cancelled");
            1
        }
        Err(error) => {
            report(0, &error.message, "error");
            1
        }
    }
}

/// "1.1 GB", "26 MB" — the same units the app shows.
fn human_size(bytes: u64) -> String {
    let gb = bytes as f64 / 1024f64.powi(3);
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{} MB", ((bytes as f64 / 1024f64.powi(2)).round() as u64).max(1))
    }
}

/// Plain ASCII for the setup page: dashes and ellipses spelled out, anything
/// else dropped.
fn ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '—' | '–' => out.push('-'),
            '…' => out.push_str("..."),
            '‘' | '’' => out.push('\''),
            '“' | '”' => out.push('"'),
            '\r' | '\n' => out.push(' '),
            c if c.is_ascii() => out.push(c),
            _ => {}
        }
    }
    out
}

/* -------------------------------------------------------------------------- */
/* Removing                                                                    */
/* -------------------------------------------------------------------------- */

/// Delete one model. The last one to go takes the engine with it.
pub fn remove_model(id: &str) -> AppResult<()> {
    let spec = model_spec(id).ok_or_else(|| AppError::invalid("There is no model by that name."))?;
    if DOWNLOADING.load(Ordering::SeqCst) {
        return Err(AppError::invalid("A model is downloading. Pause the download first."));
    }

    // Windows will not delete a file another process has open.
    if spec.id == active_spec().id {
        super::server::shutdown();
    }

    let file = model_file(spec);
    for path in [part_path(&file, &spec.asset), file] {
        if path.exists() {
            fs::remove_file(&path).map_err(disk)?;
        }
    }

    if !MODELS.iter().any(|m| model_ready_for(m)) {
        remove()?;
    }
    Ok(())
}

/// Delete the engine and every model. The choice file stays, so turning the
/// feature off is remembered.
pub fn remove() -> AppResult<()> {
    if DOWNLOADING.load(Ordering::SeqCst) {
        return Err(AppError::invalid(
            "A model is downloading. Pause the download first.",
        ));
    }

    super::server::shutdown();

    for folder in [root().join("engine"), model_dir(), root().join("downloads")] {
        if folder.exists() {
            fs::remove_dir_all(&folder).map_err(disk)?;
        }
    }
    let _ = fs::remove_file(log_path());
    Ok(())
}

/* -------------------------------------------------------------------------- */
/* Errors                                                                      */
/* -------------------------------------------------------------------------- */

fn disk(e: std::io::Error) -> AppError {
    AppError::new(
        ErrorKind::Unknown,
        "Could not write the model files. Check there is enough free disk space.",
    )
    .with_detail(e.to_string())
}

fn unsupported() -> AppError {
    AppError::invalid(
        "Auto commit messages need a 64-bit Windows or Linux PC, or an Apple-silicon Mac. Descriptions are still written from the diff.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_file_sits_next_to_its_destination() {
        let spec = &MODELS[0];
        let dest = PathBuf::from("a").join("b").join(spec.asset.file);
        let part = part_path(&dest, &spec.asset);
        assert_eq!(part.parent(), dest.parent());
        assert!(part.to_string_lossy().ends_with(".gguf.part"));
    }

    #[test]
    fn every_model_downloads_from_the_release_repo() {
        for spec in &MODELS {
            assert_eq!(spec.asset.url, format!("{MODEL_REPO}{}", spec.asset.file));
            assert_eq!(spec.asset.sha256.len(), 64);
        }
        assert!(model_spec(DEFAULT_MODEL).is_some());
        assert!(model_spec("7b").is_none());
    }

    #[test]
    fn missing_folder_has_no_size() {
        assert_eq!(folder_size(Path::new("definitely/not/here")), 0);
    }

    #[test]
    fn setup_text_is_plain_ascii() {
        assert_eq!(ascii("Try again — it continues…"), "Try again - it continues...");
        assert_eq!(ascii("two\nlines"), "two lines");
    }

    #[test]
    fn sizes_read_like_the_app() {
        assert_eq!(human_size(1_144_922_976), "1.1 GB");
        assert_eq!(human_size(27_602_208), "26 MB");
    }
}
