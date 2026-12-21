// Release builds use the GUI subsystem on Windows, so no console window opens
// when the app starts. Pipes inherited from Claude Code still work for the
// `statusline` subcommand.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod commands;
mod console;
mod media;
mod panel;
mod pet;
mod quota_api;
mod stats;
mod tray;
mod updater;
mod usage;
mod whats_new;

use cuw_core::{cli, config::Config, i18n, paths};

fn main() {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        // Checked before anything Tauri-related so this path stays fast.
        Some(cuw_core::claude_settings::SUBCOMMAND) => {
            std::process::exit(cli::run_statusline(&paths::data_dir()))
        }
        Some("install-statusline") => cli_exit(cli::run_install),
        Some("uninstall-statusline") => cli_exit(cli::run_uninstall),
        _ => app::run(),
    }
}

/// Runs a one-shot CLI command, prints its message and exits.
fn cli_exit(command: fn(&std::path::Path, &i18n::I18n) -> (i32, String)) -> ! {
    console::attach_parent();
    let base = paths::data_dir();
    let i18n = i18n::I18n::new(i18n::resolve(&Config::load(&base).locale));
    let (code, message) = command(&base, &i18n);
    if code == 0 {
        println!("{message}");
    } else {
        eprintln!("{message}");
    }
    std::process::exit(code)
}
