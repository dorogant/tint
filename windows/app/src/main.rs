// A release build is a window app: without this Windows opens a console beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backdrop;
mod journal;

use slint::wgpu_30::{WGPUConfiguration, WGPUSettings, wgpu};

slint::include_modules!();

fn main() -> Result<(), Box<dyn std::error::Error>> {
    journal::note(&format!("tint {} starting", env!("CARGO_PKG_VERSION")));

    let mut graphics = WGPUSettings::default();
    // The integrated GPU where there are two: Tint's drawing is light, and it should
    // stay off the GPU a game is using and not wake it on battery.
    graphics.power_preference = wgpu::PowerPreference::LowPower;
    graphics.device_memory_hints = wgpu::MemoryHints::MemoryUsage;
    slint::BackendSelector::new().require_wgpu_30(WGPUConfiguration::Automatic(graphics)).select()?;

    let window = MainWindow::new()?;
    let _clock = backdrop::attach(&window)?;
    window.run()?;
    journal::note("tint: closed");
    Ok(())
}
