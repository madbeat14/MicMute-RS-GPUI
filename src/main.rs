// A release build is a GUI app: no console window behind it on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! MicMuteRs entry point.
//!
//! Logging and the panic hook live here; [`micmute::app::run`] owns the GPUI
//! application, the runtime workers and the main-thread event loop.

/// `%TEMP%\micmute_debug.log`, default filter `debug`; stderr with `info` when
/// the file cannot be created (same policy as the Tauri app).
fn init_logging() {
    let log_path = {
        let mut path = std::env::temp_dir();
        path.push("micmute_debug.log");
        path
    };
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
        .ok();

    if let Some(file) = log_file {
        tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("debug")),
            )
            .with_target(true)
            .with_writer(std::sync::Mutex::new(file))
            .init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
            )
            .with_target(true)
            .init();
    }
}

/// Surface the panic payload and source location through `tracing` so they
/// reach the same log sink as everything else, and mirror them to stderr.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(|s| s.as_str()))
            .unwrap_or("no payload");
        tracing::error!(panic = %payload, location = %location, "APPLICATION PANIC");
        eprintln!("PANIC: {} at {}", payload, location);
    }));
}

fn main() {
    init_logging();
    install_panic_hook();

    micmute::app::run();
}
