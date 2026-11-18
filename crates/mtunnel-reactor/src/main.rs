#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod log_window;
mod pages;
mod shell;
mod system;

#[cfg(windows)]
fn main() {
    let executable = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|dir| dir.join("tunnel.exe")))
        .unwrap_or_else(|| "tunnel.exe".into());

    windows_reactor::App::run_component::<app::Application>(mtunnel_core::tunnel::Tunnel::new(
        executable,
    ))
    .expect("Unable to start MTunnel. Windows App Runtime is required.");
}

#[cfg(not(windows))]
fn main() {
    eprintln!("MTunnel requires Windows.");
    std::process::exit(1);
}
