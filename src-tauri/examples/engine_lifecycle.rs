//! Checks the model's lifecycle against the installed engine and model:
//! it starts only when asked, stops by itself once idle for the chosen time,
//! and stops at once when GitEasy is minimised.
//!
//! ```text
//! cargo run --example engine_lifecycle
//! ```

use std::time::{Duration, Instant};

use giteasy_lib::local_ai::{install, server};

fn main() {
    if !install::installed() {
        eprintln!("the engine and model are not installed; nothing to check");
        std::process::exit(2);
    }
    let previous = install::read_idle_seconds();
    install::write_idle_seconds(15).expect("set idle to 15 s");

    let result = std::panic::catch_unwind(|| {
        assert!(!server::is_running(), "the engine must not be running before it is asked for");

        // 1. Starts when asked (what Generate does).
        let started = Instant::now();
        let lease = server::acquire().expect("start the engine");
        println!("started in {:.1} s", started.elapsed().as_secs_f32());
        assert!(server::is_running());
        drop(lease);

        // 2. Stops by itself after 15 s idle (the watchdog ticks every 2 s).
        let idle_from = Instant::now();
        while server::is_running() && idle_from.elapsed() < Duration::from_secs(40) {
            std::thread::sleep(Duration::from_millis(500));
        }
        let waited = idle_from.elapsed().as_secs_f32();
        assert!(!server::is_running(), "still running after {waited:.0} s idle");
        assert!(waited >= 14.5, "stopped too early, after {waited:.1} s");
        println!("stopped by itself after {waited:.1} s idle (limit 15 s)");

        // 3. Minimised while idle: stops at once.
        let lease = server::acquire().expect("start again");
        drop(lease);
        server::stop_if_idle();
        assert!(!server::is_running(), "minimising did not stop an idle engine");
        println!("minimised while idle: stopped at once");

        // 4. Minimised while a line is being written: keeps running.
        let lease = server::acquire().expect("start again");
        server::stop_if_idle();
        assert!(server::is_running(), "minimising stopped an engine that was in use");
        println!("minimised while writing: kept running");
        drop(lease);
        server::shutdown();
    });

    install::write_idle_seconds(previous).expect("restore the idle setting");
    match result {
        Ok(()) => println!("all lifecycle checks passed"),
        Err(_) => std::process::exit(1),
    }
}
