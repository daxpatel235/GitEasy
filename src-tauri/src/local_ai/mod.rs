//! Auto commit messages, written on this computer.
//!
//! One small model (Qwen2.5-Coder 1.5B) runs on the CPU through llama.cpp's
//! `llama-server`. Nothing here reaches the network except the one-time
//! download of the engine and the model, which the person asks for.
//!
//! The work is split four ways:
//!
//! * [`install`] — where the files live, the download (resumable, SHA-256
//!   checked) and the yes/no choice the installer or the app recorded.
//! * [`server`] — starts the engine only when a commit is being written, and
//!   stops it again after a few idle minutes so it holds no memory otherwise.
//! * [`facts`] — reads each file's diff and pulls out what is certainly true:
//!   functions added or removed, imports, dependency versions, settings,
//!   headings. Also the offline description used whenever the model is not.
//! * [`describe`] — asks the model for one line per file, grounded in those
//!   facts, and rejects any line that is vague, repeats another file's line,
//!   or names something the diff does not contain.

pub mod describe;
pub mod facts;
pub mod install;
pub mod server;
