//! Running the engine — only while it is needed.
//!
//! `llama-server` runs on a free port bound to 127.0.0.1 only, with every layer
//! on the CPU, no console window and below-normal priority.
//!
//! It never starts with GitEasy. It starts when the person clicks Generate (or
//! writes one line again) — loading takes about 0.6 s for the 0.5B model and
//! 1.4 s for the 1.5B — and stops again, to give its memory back:
//!
//! * once it has been idle for the time chosen in Settings (30 s by default),
//! * when GitEasy is minimised and nothing is being written,
//! * when GitEasy quits.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::install;
use crate::error::{AppError, AppResult, ErrorKind};

/// How often the idle timer looks. Fine enough for a 15-second setting.
const WATCHDOG_TICK: Duration = Duration::from_secs(2);

/// Loading a gigabyte from a slow disk can take a while; past this something
/// is wrong.
const START_TIMEOUT: Duration = Duration::from_secs(120);

/// Room for the instructions, two worked examples and a trimmed diff.
const CONTEXT_TOKENS: &str = "4096";

struct Running {
    child: Child,
    port: u16,
    last_used: Instant,
}

static SERVER: Mutex<Option<Running>> = Mutex::new(None);
/// A different model file to load instead of the installed one — only the
/// accuracy test sets this, to compare models through the same code.
static MODEL_OVERRIDE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);
static IN_USE: AtomicUsize = AtomicUsize::new(0);
static EXITING: AtomicBool = AtomicBool::new(false);
static WATCHDOG: Once = Once::new();

/// Held while a request is in flight, so the idle timer never stops the
/// engine in the middle of a sentence.
pub struct Lease {
    port: u16,
}

impl Drop for Lease {
    fn drop(&mut self) {
        IN_USE.fetch_sub(1, Ordering::SeqCst);
        if let Ok(mut guard) = SERVER.lock() {
            if let Some(running) = guard.as_mut() {
                running.last_used = Instant::now();
            }
        }
    }
}

/// The running engine, started if it is not running yet.
pub fn acquire() -> AppResult<Lease> {
    let mut guard = SERVER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

    // One that crashed or was killed by the OS is replaced rather than reused.
    let dead = match guard.as_mut() {
        Some(running) => !matches!(running.child.try_wait(), Ok(None)),
        None => false,
    };
    if dead {
        *guard = None;
    }

    if guard.is_none() {
        *guard = Some(start()?);
    }

    let port = match guard.as_mut() {
        Some(running) => {
            running.last_used = Instant::now();
            running.port
        }
        None => return Err(not_ready("The local model is not running.")),
    };

    IN_USE.fetch_add(1, Ordering::SeqCst);
    start_watchdog();
    Ok(Lease { port })
}

/// Stop the engine if nothing is being written — when GitEasy is minimised.
/// Never waits: an engine that is starting right now holds the lock, and
/// keeps running until it has been used and gone idle.
pub fn stop_if_idle() {
    if IN_USE.load(Ordering::SeqCst) > 0 {
        return;
    }
    let Ok(mut guard) = SERVER.try_lock() else {
        return;
    };
    if IN_USE.load(Ordering::SeqCst) > 0 {
        return;
    }
    if let Some(mut running) = guard.take() {
        let _ = running.child.kill();
        let _ = running.child.wait();
    }
}

/// Whether the engine is loaded right now (false while it is still starting).
pub fn is_running() -> bool {
    match SERVER.try_lock() {
        Ok(mut guard) => guard
            .as_mut()
            .map(|running| matches!(running.child.try_wait(), Ok(None)))
            .unwrap_or(false),
        Err(_) => false,
    }
}

/// Stop the engine now, if it is running.
pub fn shutdown() {
    let mut guard = SERVER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(mut running) = guard.take() {
        let _ = running.child.kill();
        let _ = running.child.wait();
    }
}

/// Stop the engine because GitEasy is quitting — including one that is still
/// starting up, so nothing is left behind holding a gigabyte of memory.
pub fn shutdown_for_exit() {
    EXITING.store(true, Ordering::SeqCst);
    shutdown();
}

/// Load `model` instead of the installed model from now on, stopping any
/// engine already running. For the accuracy test only.
pub fn use_model_file(model: std::path::PathBuf) {
    shutdown();
    *MODEL_OVERRIDE.lock().unwrap_or_else(|p| p.into_inner()) = Some(model);
}

/// Threads for reading the prompt: every hardware thread the system offers.
fn batch_threads() -> String {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .to_string()
}

fn start() -> AppResult<Running> {
    let binary = install::server_binary()
        .ok_or_else(|| not_ready("The local model engine is not installed."))?;

    let override_model = MODEL_OVERRIDE.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let model = match override_model {
        Some(path) => path,
        None => {
            if !install::model_ready() {
                return Err(not_ready("The local model is not downloaded yet."));
            }
            install::model_path()
        }
    };

    let port = free_port()?;
    let port_arg = port.to_string();

    let mut command = Command::new(&binary);
    command
        .arg("-m")
        .arg(&model)
        .args(["--host", "127.0.0.1", "--port", port_arg.as_str()])
        .args(["-c", CONTEXT_TOKENS])
        // One conversation at a time, and nothing offloaded to a GPU: the
        // same behaviour on every machine.
        .args(["-np", "1", "-ngl", "0"])
        // Reading the prompt is most of the time per file and scales with
        // every hardware thread; writing stays on the physical cores
        // (llama.cpp's default), where it runs fastest.
        .args(["-tb", batch_threads().as_str()])
        .stdin(Stdio::null())
        .stdout(Stdio::null());

    match File::create(install::log_path()) {
        Ok(log) => command.stderr(Stdio::from(log)),
        Err(_) => command.stderr(Stdio::null()),
    };

    if let Some(folder) = binary.parent() {
        command.current_dir(folder);
        // The engine's shared libraries sit next to it.
        #[cfg(target_os = "linux")]
        command.env("LD_LIBRARY_PATH", folder);
        #[cfg(target_os = "macos")]
        command.env("DYLD_LIBRARY_PATH", folder);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: never a console window, not even a flash.
        // BELOW_NORMAL_PRIORITY_CLASS: writing lines never makes the rest of
        // the computer stutter; on an idle machine it runs at full speed.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }

    let mut child = command.spawn().map_err(|e| {
        AppError::new(ErrorKind::Unknown, "Could not start the local model.").with_detail(e.to_string())
    })?;

    let health = format!("http://127.0.0.1:{port}/health");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(1))
        .timeout_read(Duration::from_secs(2))
        .build();
    let deadline = Instant::now() + START_TIMEOUT;

    loop {
        if EXITING.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(not_ready("GitEasy is closing."));
        }

        if let Ok(Some(_)) = child.try_wait() {
            return Err(
                AppError::new(ErrorKind::Unknown, "The local model stopped while starting.")
                    .with_detail(log_tail()),
            );
        }

        // 503 while the model loads, 200 once it can answer.
        if let Ok(response) = agent.get(&health).call() {
            if response.status() == 200 {
                break;
            }
        }

        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(
                AppError::new(ErrorKind::Unknown, "The local model took too long to start.")
                    .with_detail(log_tail()),
            );
        }

        std::thread::sleep(Duration::from_millis(250));
    }

    Ok(Running {
        child,
        port,
        last_used: Instant::now(),
    })
}

fn free_port() -> AppResult<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| {
        AppError::new(ErrorKind::Unknown, "Could not find a free local port for the model.")
            .with_detail(e.to_string())
    })?;
    let port = listener
        .local_addr()
        .map_err(|e| {
            AppError::new(ErrorKind::Unknown, "Could not find a free local port for the model.")
                .with_detail(e.to_string())
        })?
        .port();
    Ok(port)
}

/// Stop the engine once it has been idle for the time chosen in Settings.
fn start_watchdog() {
    WATCHDOG.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(WATCHDOG_TICK);

            if IN_USE.load(Ordering::SeqCst) > 0 {
                continue;
            }

            // 0: kept loaded until GitEasy quits (or is minimised).
            let limit = install::read_idle_seconds();
            if limit == 0 {
                continue;
            }

            let Ok(mut guard) = SERVER.try_lock() else {
                continue;
            };

            let idle = guard
                .as_ref()
                .map(|running| running.last_used.elapsed() >= Duration::from_secs(limit))
                .unwrap_or(false);

            if idle {
                if let Some(mut running) = guard.take() {
                    let _ = running.child.kill();
                    let _ = running.child.wait();
                }
            }
        });
    });
}

/// The last part of the engine's log, for the "what happened" line.
fn log_tail() -> String {
    let Ok(mut file) = File::open(install::log_path()) else {
        return String::new();
    };
    let length = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = file.seek(SeekFrom::Start(length.saturating_sub(800)));

    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).trim().to_string()
}

fn not_ready(message: &str) -> AppError {
    AppError::new(ErrorKind::Unknown, message)
}

/* -------------------------------------------------------------------------- */
/* Asking                                                                      */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: &'static str,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self { role: "system", content: content.into() }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self { role: "user", content: content.into() }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self { role: "assistant", content: content.into() }
    }
}

pub struct ChatOptions {
    pub max_tokens: u32,
    pub temperature: f32,
}

/// Ask for one reply, streaming each piece of text to `on_text` as it is
/// written. `on_text` returns false to stop early (the dialog was closed).
pub fn chat(
    lease: &Lease,
    messages: &[ChatMessage],
    options: ChatOptions,
    mut on_text: impl FnMut(&str) -> bool,
) -> AppResult<String> {
    let body = serde_json::json!({
        "messages": messages,
        "max_tokens": options.max_tokens,
        "temperature": options.temperature,
        "top_p": 0.9,
        "stream": true,
        // Every request shares the same instructions and examples; the engine
        // keeps them evaluated between files instead of reading them again.
        "cache_prompt": true,
        // One line is the whole answer.
        "stop": ["\n"],
    });

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(120))
        .build();

    let response = agent
        .post(&format!("http://127.0.0.1:{}/v1/chat/completions", lease.port))
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
        .map_err(|e| {
            AppError::new(ErrorKind::Unknown, "The local model did not answer.").with_detail(e.to_string())
        })?;

    let reader = BufReader::new(response.into_reader());
    let mut text = String::new();

    for line in reader.lines() {
        let line = line.map_err(|e| {
            AppError::new(ErrorKind::Unknown, "The local model stopped answering.").with_detail(e.to_string())
        })?;

        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data == "[DONE]" {
            break;
        }

        let Ok(value) = serde_json::from_str::<serde_json::Value>(data) else {
            continue;
        };

        if let Some(piece) = value
            .pointer("/choices/0/delta/content")
            .and_then(|v| v.as_str())
        {
            if !piece.is_empty() {
                text.push_str(piece);
                if !on_text(piece) {
                    break;
                }
            }
        }

        let finished = value
            .pointer("/choices/0/finish_reason")
            .map(|v| !v.is_null())
            .unwrap_or(false);
        if finished {
            break;
        }
    }

    Ok(text)
}
