// A release build is a window app: without this Windows opens a console beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backdrop;
mod journal;

use slint::wgpu_30::{WGPUConfiguration, WGPUSettings, wgpu};

slint::include_modules!();

fn main() {
    journal::note(&format!("tint {} starting", env!("CARGO_PKG_VERSION")));
    // A window app has nowhere to print: what stops it goes to the log.
    std::panic::set_hook(Box::new(|panic| journal::note(&format!("tint: panicked: {panic}"))));
    if let Err(error) = run() {
        journal::note(&format!("tint: stopped: {error}"));
        std::process::exit(1);
    }
    journal::note("tint: closed");
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut graphics = WGPUSettings::default();
    // The integrated GPU where there are two: Tint's drawing is light, and it should
    // stay off the GPU a game is using and not wake it on battery.
    graphics.power_preference = wgpu::PowerPreference::LowPower;
    graphics.device_memory_hints = wgpu::MemoryHints::MemoryUsage;
    slint::BackendSelector::new()
        .require_wgpu_30(WGPUConfiguration::Automatic(graphics))
        .select()
        .map_err(|error| format!("no graphics backend: {error}"))?;
    journal::note("tint: graphics backend chosen");

    let window = MainWindow::new().map_err(|error| format!("the window could not be made: {error}"))?;
    journal::note("tint: window made");
    let _clock = backdrop::attach(&window).map_err(|error| format!("the backdrop could not be attached: {error:?}"))?;
    // `TINT_DRY` stops short of showing the window: enough to check on a developer's
    // machine that the graphics set-up works, without putting a window on their screen.
    if std::env::var_os("TINT_DRY").is_some() {
        return Ok(());
    }
    window.run().map_err(|error| format!("the window stopped: {error}"))?;
    Ok(())
}
