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
    // Before the log is touched: a second Tint only shows the first one's window.
    let only = presence::claim_single_instance();
    journal::start(vault.path("tint.log"), only);
    if !only {
        journal::note(&format!("tint {}: another Tint is running; showing its window instead", env!("CARGO_PKG_VERSION")));
        presence::show_running_instance();
        return;
    }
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
    let graphics = graphics::choose()?;
    slint::BackendSelector::new().require_wgpu_30(graphics).select().map_err(|error| format!("no graphics backend: {error}"))?;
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

/// The device the interface and the live background share, made here rather than
/// by Slint so that the backend, the adapter and the limits are Tint's choice.
mod graphics {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::{WGPUConfiguration, WGPUSettings, journal, wgpu};

    /// Direct3D 12 first on Windows, Vulkan only when Direct3D can't make a device,
    /// then Windows' software adapter. Slint's own order is Vulkan first, and Intel's
    /// Vulkan driver of 2020 (igvk64.dll 26.20.100.7755) crashed inside the first
    /// call, ten launches of ten: a crash in a driver can't be caught and retried,
    /// so the safe API has to be the first one asked. `WGPU_BACKEND` and
    /// `WGPU_ADAPTER_NAME` still choose when they are set.
    pub fn choose() -> Result<WGPUConfiguration, String> {
        let settings = WGPUSettings::default();
        let named = std::env::var_os("WGPU_BACKEND").is_some();
        let order: &[wgpu::Backends] = if named {
            &[settings.backends]
        } else if cfg!(windows) {
            &[wgpu::Backends::DX12, wgpu::Backends::VULKAN]
        } else {
            &[wgpu::Backends::PRIMARY]
        };
        let mut failures = Vec::new();
        for &backends in order {
            match device(&settings, backends, false) {
                Ok(chosen) => return Ok(chosen),
                Err(why) => {
                    journal::note(&format!("graphics: {why}"));
                    failures.push(why);
                }
            }
        }
        // A machine with no GPU at all (a virtual machine, GitHub's build machine).
        // Slow, but a window that opens beats one that doesn't. Slint refuses a
        // software adapter unless this is set.
        // SAFETY: nothing else is running yet; this is the first thing the only thread does.
        unsafe { std::env::set_var("SLINT_WGPU_CPU", "1") };
        let software = if named { settings.backends } else { order[0] };
        device(&settings, software, true).map_err(|why| format!("no graphics device: {}; {why}", failures.join("; ")))
    }

    fn device(settings: &WGPUSettings, backends: wgpu::Backends, software: bool) -> Result<WGPUConfiguration, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            flags: settings.instance_flags,
            // Slint's: on Direct3D, the swap chain kind that can be see-through.
            backend_options: settings.backend_options.clone(),
            memory_budget_thresholds: settings.instance_memory_budget_thresholds,
            display: None,
        });
        let adapter = if software {
            block(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: true,
                compatible_surface: None,
                apply_limit_buckets: false,
            }))
            .map_err(|error| format!("{backends:?} has no software adapter: {error}"))?
        } else {
            match block(wgpu::util::initialize_adapter_from_env(&instance, None)) {
                Ok(adapter) => adapter,
                Err(_) => {
                    let adapters = block(instance.enumerate_adapters(backends));
                    let infos: Vec<_> = adapters.iter().map(wgpu::Adapter::get_info).collect();
                    let preference = wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower);
                    let index = pick(&infos, preference).ok_or_else(|| format!("{backends:?} has no GPU"))?;
                    adapters.into_iter().nth(index).ok_or("the adapter went")?
                }
            }
        };
        let info = adapter.get_info();
        let offered = adapter.limits();
        let (tier, limits) = limits(&offered);
        let descriptor = wgpu::DeviceDescriptor {
            label: Some("tint"),
            // As Slint asks: everything the adapter has that isn't experimental.
            required_features: settings.device_required_features | (adapter.features() - wgpu::Features::all_experimental_mask()),
            required_limits: limits,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: MEMORY,
            trace: wgpu::Trace::default(),
        };
        let (device, queue) = block(adapter.request_device(&descriptor)).map_err(|error| format!("{} on {:?} gave no device: {error}", info.name, info.backend))?;
        journal::note(&format!(
            "graphics: {} ({:?}, {:?}, driver {} {}), {tier} limits, textures up to {}",
            info.name, info.backend, info.device_type, info.driver, info.driver_info, offered.max_texture_dimension_2d
        ));
        Ok(WGPUConfiguration::Manual { instance, adapter, device, queue })
    }

    /// GPU memory is taken from Windows in blocks that textures are cut from.
    /// wgpu's `MemoryUsage` lets the blocks grow from 8 to 64 MB on Vulkan, and a
    /// block is given back only when nothing is left in it and it isn't the last:
    /// one skip to a new album's cover added 64 MB that stayed (bug 6, an MX350
    /// on Vulkan). Blocks of 4 to 16 MB bound that step; a texture larger than a
    /// block gets memory of its own, given back with it. Direct3D 12 keeps its
    /// blocks at the smallest size.
    const MEMORY: wgpu::MemoryHints = wgpu::MemoryHints::Manual { suballocated_device_memory_block_size: (4 << 20)..(16 << 20) };

    /// The adapter to draw with: never the software one while there is a GPU,
    /// and of two GPUs the one `preference` asks for. Tint's drawing is light:
    /// low power keeps it off the GPU a game is using and doesn't wake that one
    /// on battery.
    pub(crate) fn pick(adapters: &[wgpu::AdapterInfo], preference: wgpu::PowerPreference) -> Option<usize> {
        let rank = |kind: wgpu::DeviceType| match (kind, preference) {
            (wgpu::DeviceType::Cpu, _) => None,
            (wgpu::DeviceType::IntegratedGpu, wgpu::PowerPreference::HighPerformance) => Some(1),
            (wgpu::DeviceType::IntegratedGpu, _) => Some(0),
            (wgpu::DeviceType::DiscreteGpu, wgpu::PowerPreference::HighPerformance) => Some(0),
            (wgpu::DeviceType::DiscreteGpu, _) => Some(1),
            (wgpu::DeviceType::VirtualGpu, _) => Some(2),
            (wgpu::DeviceType::Other, _) => Some(3),
        };
        adapters.iter().enumerate().filter_map(|(index, info)| rank(info.device_type).map(|rank| (rank, index))).min().map(|(_, index)| index)
    }

    /// The most the device can be asked for from three steps. Slint's default
    /// is WebGL 2's, which has no compute shaders at all: Chladni's sand ran into
    /// "max_compute_workgroup_size of [0, 0, 0]" on an NVIDIA MX350 that has them.
    /// Textures as large as the adapter takes, so a window on a 4K screen fits.
    pub(crate) fn limits(offered: &wgpu::Limits) -> (&'static str, wgpu::Limits) {
        let steps = [
            ("WebGPU", wgpu::Limits::default()),
            ("downlevel", wgpu::Limits::downlevel_defaults()),
            ("WebGL 2", wgpu::Limits::downlevel_webgl2_defaults()),
        ];
        for (name, limits) in &steps {
            let limits = few_descriptors(limits.clone().using_resolution(offered.clone()));
            if limits.check_limits(offered) {
                return (name, limits);
            }
        }
        ("WebGL 2", few_descriptors(wgpu::Limits::downlevel_webgl2_defaults().using_resolution(offered.clone())))
    }

    /// Direct3D 12 makes its one shader-visible heap of views as large as this
    /// limit, for the device's whole life: wgpu's default of a million is 32 to
    /// 64 MB of descriptors (32 or 64 bytes each, by driver), most of it in video
    /// memory on a discrete GPU. The interface and the background keep a few
    /// thousand alive (up to six per image the interface draws), so 65,536 leaves
    /// room to spare at a fifteenth of the cost.
    pub(crate) fn few_descriptors(limits: wgpu::Limits) -> wgpu::Limits {
        wgpu::Limits { max_non_sampler_bindings: limits.max_non_sampler_bindings.min(DESCRIPTORS), ..limits }
    }

    pub(crate) const DESCRIPTORS: u32 = 1 << 16;

    /// wgpu's native calls are finished when they return; their futures are ready
    /// at the first look. The loop is only a guard.
    fn block<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
            std::thread::yield_now();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn adapter(name: &str, device_type: wgpu::DeviceType) -> wgpu::AdapterInfo {
            wgpu::AdapterInfo { name: name.into(), ..wgpu::AdapterInfo::new(device_type, wgpu::Backend::Dx12) }
        }

        #[test]
        fn the_software_adapter_is_never_picked_beside_a_gpu() {
            let laptop = [
                adapter("Microsoft Basic Render Driver", wgpu::DeviceType::Cpu),
                adapter("NVIDIA GeForce MX350", wgpu::DeviceType::DiscreteGpu),
                adapter("Intel(R) UHD Graphics", wgpu::DeviceType::IntegratedGpu),
            ];
            assert_eq!(pick(&laptop, wgpu::PowerPreference::LowPower), Some(2));
            assert_eq!(pick(&laptop, wgpu::PowerPreference::HighPerformance), Some(1));
            assert_eq!(pick(&laptop[..1], wgpu::PowerPreference::LowPower), None);
        }

        #[test]
        fn a_gpu_with_compute_shaders_gets_limits_that_have_them() {
            // What a Direct3D 12 GPU offers: more than WebGPU's defaults.
            let gpu = wgpu::Limits { max_texture_dimension_2d: 16384, ..wgpu::Limits::default() };
            let (tier, granted) = limits(&gpu);
            assert_eq!(tier, "WebGPU");
            assert!(granted.max_compute_workgroup_size_x >= 64 && granted.max_compute_invocations_per_workgroup >= 64);
            assert_eq!(granted.max_texture_dimension_2d, 16384);
            // Direct3D 12 sizes its descriptor heap from this; a million is tens of MB.
            assert_eq!(granted.max_non_sampler_bindings, DESCRIPTORS);

            let older = wgpu::Limits { max_texture_dimension_2d: 8192, ..wgpu::Limits::downlevel_defaults() };
            let (tier, granted) = limits(&older);
            assert_eq!(tier, "downlevel");
            assert!(granted.max_compute_workgroup_size_x >= 64);

            let no_compute = wgpu::Limits { max_texture_dimension_2d: 4096, ..wgpu::Limits::downlevel_webgl2_defaults() };
            assert_eq!(limits(&no_compute).0, "WebGL 2");
        }
    }
}
