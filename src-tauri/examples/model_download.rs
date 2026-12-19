//! Exercises the two-model download path end to end: download, which model is
//! in use, switching, removing. Meant to run against a throwaway data folder
//! and a local mirror:
//!
//! ```text
//! set APPDATA=<temp folder>              (the data folder is %APPDATA%\GitEasy)
//! set GITEASY_MODEL_URL_BASE=http://127.0.0.1:8765
//! cargo run --example model_download
//! ```

use giteasy_lib::local_ai::install;

fn show(label: &str) {
    let s = install::status();
    println!("-- {label}: in use {} (installed: {}), engine to fetch {} bytes", s.model_id, s.installed, s.engine_bytes);
    for m in &s.models {
        println!(
            "   {:<20} installed {:<5} active {:<5} remaining {:>10}",
            m.name, m.installed, m.active, m.remaining_bytes
        );
    }
}

fn check(ok: bool, what: &str) {
    if !ok {
        eprintln!("FAILED: {what}");
        std::process::exit(1);
    }
    println!("ok: {what}");
}

fn main() {
    show("start");
    check(!install::status().models.iter().any(|m| m.installed), "no model installed at the start");

    // 1. Download the small one only: it becomes the one in use.
    let mut last = 0;
    install::download(&["0.5b".to_string()], |p| {
        let pct = if p.total > 0 { p.received * 100 / p.total } else { 0 };
        if pct >= last + 25 || p.phase != "model" {
            println!("   {:<9} {:>3}%  {:?}", p.phase, pct, p.model);
            last = pct;
        }
    })
    .expect("download 0.5b");
    show("after downloading 0.5B");
    let s = install::status();
    check(s.installed && s.model_id == "0.5b", "0.5B downloaded, verified and in use");

    // 2. Download the large one too: the one in use stays the small one.
    install::download(&["1.5b".to_string()], |_| {}).expect("download 1.5b");
    show("after downloading 1.5B");
    let s = install::status();
    check(s.models.iter().all(|m| m.installed), "both models downloaded");
    check(s.model_id == "0.5b", "downloading another model does not switch the one in use");

    // 3. Switch.
    install::set_active_model("1.5b").expect("switch");
    check(install::status().model_id == "1.5b", "switched to 1.5B");

    // 4. Remove the one in use: the other takes over.
    install::remove_model("1.5b").expect("remove 1.5b");
    let s = install::status();
    check(s.installed && s.model_id == "0.5b", "removing the one in use falls back to the other");

    // 5. Remove the last: the engine goes too.
    install::remove_model("0.5b").expect("remove 0.5b");
    let s = install::status();
    check(!s.models.iter().any(|m| m.installed) && s.engine_bytes > 0, "removing the last model removes the engine");

    println!("all download checks passed");
}
