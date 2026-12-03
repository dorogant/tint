// A release build is a window app: without this Windows opens a console beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod artwork;
mod backdrop;
mod clipboard;
mod icon;
mod journal;
mod links;
mod lyrics;
mod presence;
mod sound;
mod thumbs;
mod vault;
mod visualizer;

use slint::ComponentHandle;
use slint::wgpu_30::{WGPUConfiguration, WGPUSettings, wgpu};

slint::include_modules!();

fn main() {
    let vault = vault::Vault::open();
    journal::start(vault.path("tint.log"));
    journal::note(&format!("tint {} starting", env!("CARGO_PKG_VERSION")));
    // A window app has nowhere to print: what stops it goes to the log.
    std::panic::set_hook(Box::new(|panic| journal::note(&format!("tint: panicked: {panic}"))));
    if let Err(error) = run(vault) {
        journal::note(&format!("tint: stopped: {error}"));
        std::process::exit(1);
    }
    journal::note("tint: closed");
}

fn run(vault: vault::Vault) -> Result<(), Box<dyn std::error::Error>> {
    let mut graphics = WGPUSettings::default();
    // The integrated GPU where there are two: Tint's drawing is light, and it should
    // stay off the GPU a game is using and not wake it on battery.
    graphics.power_preference = wgpu::PowerPreference::LowPower;
    graphics.device_memory_hints = wgpu::MemoryHints::MemoryUsage;
    let select = |graphics: &WGPUSettings| {
        slint::BackendSelector::new().require_wgpu_30(WGPUConfiguration::Automatic(graphics.clone())).select()
    };
    if let Err(error) = select(&graphics) {
        // A machine with no GPU at all (a virtual machine, GitHub's build machine):
        // the interface toolkit refuses Windows' software adapter unless told to take
        // it. Slow, but a window that opens beats one that doesn't.
        journal::note(&format!("tint: {error}; taking the software adapter"));
        // SAFETY: nothing else is running yet; this is the first thing the only thread does.
        unsafe { std::env::set_var("SLINT_WGPU_CPU", "1") };
        select(&graphics).map_err(|error| format!("no graphics backend: {error}"))?;
    }
    journal::note("tint: graphics backend chosen");

    let window = MainWindow::new().map_err(|error| format!("the window could not be made: {error}"))?;
    journal::note("tint: window made");
    app::start(&window, vault)?;
    // `TINT_DRY` stops short of showing the window: enough to check on a developer's
    // machine that the graphics set-up works, without putting a window on their screen.
    // The native window exists only once the event loop has shown it.
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        if let Some(window) = weak.upgrade() {
            icon::show(window.window());
            app::shown();
        }
    });
    let shown = if std::env::var_os("TINT_DRY").is_some() { Ok(()) } else { window.run() };
    app::close();
    shown.map_err(|error| format!("the window stopped: {error}"))?;
    Ok(())
}
