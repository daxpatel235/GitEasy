// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `GitEasy.exe --download-model <status file> [<model id>…]` is how the
    // Windows setup downloads the commit-message models ticked on its "Auto
    // commit messages" page: the same downloader the app uses, with no window,
    // reporting progress through the status file the setup page reads.
    let args: Vec<String> = std::env::args().collect();
    if let Some(index) = args.iter().position(|a| a == "--download-model") {
        let status = args.get(index + 1).cloned();
        let models = args.iter().skip(index + 2).cloned().collect();
        std::process::exit(giteasy_lib::download_model_for_setup(status, models));
    }

    giteasy_lib::run()
}
