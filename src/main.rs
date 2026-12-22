#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! DUCKDOCK: a desktop organizer.
//!
//!   duckdock          start, or open the settings if it runs already
//!   duckdock --quit   ask the running copy to quit
//!   duckdock --check-update DIR   look on GitHub, download into DIR, write DIR\update.txt
//!   duckdock --after PID   start once that copy has ended (used to restart after an update)
mod app;
mod autostart;
mod canvas;
mod icons;
mod model;
mod plugins;
mod pond;
mod settings;
mod shell;
mod updater;
mod view;
mod wallpaper;

use std::path::PathBuf;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--guard") => {
            guard(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0));
            return Ok(());
        }
        Some("--icons") => {
            icons::serve(std::io::stdin().lock(), std::io::stdout().lock());
            return Ok(());
        }
        Some("--check-update") => {
            let dir = PathBuf::from(args.get(1).cloned().unwrap_or_default());
            let report = match updater::latest() {
                Err(e) => format!("failed: {e}"),
                Ok(r) => {
                    let got = r.exe.as_ref().map(|a| updater::download(a, &dir.join("duckdock.exe")));
                    format!("version {}, newer: {}, notes: {:?}, download: {:?}", r.version, updater::newer(&r.version, updater::VERSION), r.notes, got)
                }
            };
            let _ = std::fs::write(dir.join("update.txt"), report);
            return Ok(());
        }
        Some("--quit") => unsafe {
            if let Ok(h) = FindWindowW(app::MAIN_CLASS, None) {
                PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0))?;
            }
            return Ok(());
        },
        _ => {}
    }
    if let (Some("--after"), Some(pid)) = (args.first().map(String::as_str), args.get(1).and_then(|p| p.parse().ok())) {
        wait_for(pid);
    }
    // A version downloaded last time takes over now, before anything runs.
    let exe = std::env::current_exe().map_err(|_| Error::from_thread())?;
    if !cfg!(debug_assertions) {
        match updater::swap(&exe) {
            Ok(true) => {
                let _ = std::process::Command::new(&exe).spawn();
                return Ok(());
            }
            Ok(false) => updater::tidy(&exe),
            Err(e) => eprintln!("could not install the update: {e}"),
        }
    }
    let _one = unsafe { CreateMutexW(None, false, app::ONLY_ONE)? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // Already running: starting it again opens the settings.
        unsafe {
            if let Ok(h) = FindWindowW(app::MAIN_CLASS, None) {
                let _ = AllowSetForegroundWindow(u32::MAX);
                let _ = PostMessageW(Some(h), app::WM_SETTINGS, WPARAM(0), LPARAM(0));
            }
        }
        return Ok(());
    }
    // A separate process, so it still works if this one is killed.
    if let Err(e) = std::process::Command::new(exe).args(["--guard", &std::process::id().to_string()]).spawn() {
        eprintln!("guard did not start: {e}");
    }
    // DUCKDOCK_HOME keeps tests away from the real settings.
    let home = std::env::var_os("DUCKDOCK_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DUCKDOCK"));
    app::run(home.join("state.json"))
}

fn wait_for(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, 30_000);
        }
    }
}

/// Waits for DUCKDOCK to end for any reason, then brings the Windows icons back.
fn guard(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
        }
    }
    for _ in 0..20 {
        if unsafe { FindWindowW(app::MAIN_CLASS, None) }.is_ok() {
            return; // started again already
        }
        if let Some(d) = shell::Desktop::find() {
            d.show_icons(shell::user_wants_icons());
            return;
        }
        std::thread::sleep(Duration::from_millis(500)); // Explorer is restarting
    }
}
