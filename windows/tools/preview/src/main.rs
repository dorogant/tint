//! Draws one component of a .slint file to a PNG, without a window:
//!
//! ```sh
//! cargo run -q -p tint-preview -- FILE.slint OUT.png [--component Name] [--size 1180x760]
//!     [--scale 1] [--data FILE.json] [--click X,Y]... [--time MS]
//! ```
//!
//! `--data` is a JSON object of property values to set before drawing:
//! `"name"` sets a property of the component, `"Global.name"` one of a global
//! the previewed file exports (`export { Playback } from "state.slint";`). Numbers, booleans and strings are themselves, an array is a model, an
//! object a struct, and three objects are special: `{"@image": "cover.png"}` (a
//! path beside the JSON file), `{"@color": "#rrggbbaa"}` and `{"@enum": "Page.home"}`.
//! A plain string given to a colour, length or duration property is not converted:
//! lengths are numbers of logical pixels, durations numbers of milliseconds.
//!
//! `--click` presses and releases the left button at a point (in logical pixels)
//! before drawing, in the order given, and prints every callback of the component
//! or of a global that fired, so a control's wiring can be checked. `--time` lets
//! that many milliseconds of animation pass first.
//!
//! The software renderer draws no shadows and no blur. Layout, text, colours,
//! rounded clips and paths are as the app draws them; how it finally looks is the
//! screenshot from Windows.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{LogicalPosition, PhysicalSize, PlatformError, Rgb8Pixel, SharedString};
use slint_interpreter::{ComponentHandle, Compiler, Struct, Value, ValueType};

/// A window that is only a buffer, and a clock that moves when told to.
struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    now: Rc<Cell<Duration>>,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.now.get()
    }
}

struct Options {
    file: PathBuf,
    out: PathBuf,
    component: Option<String>,
    size: (f32, f32),
    scale: f32,
    data: Option<PathBuf>,
    clicks: Vec<(f32, f32)>,
    time: u64,
    /// Times this many whole redraws and says what one costs.
    bench: u32,
}

fn options() -> Result<Options, String> {
    const USAGE: &str = "usage: tint-preview FILE.slint OUT.png [--component Name] [--size WxH] [--scale S] [--data FILE.json] [--click X,Y]... [--time MS] [--bench FRAMES]";
    let mut plain = Vec::new();
    let mut options = Options {
        file: PathBuf::new(),
        out: PathBuf::new(),
        component: None,
        size: (1180.0, 760.0),
        scale: 1.0,
        data: None,
        clicks: Vec::new(),
        time: 0,
        bench: 0,
    };
    let pair = |text: &str, separator: char| -> Option<(f32, f32)> {
        let (a, b) = text.split_once(separator)?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    };
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut value = || arguments.next().ok_or_else(|| format!("{argument} needs a value\n{USAGE}"));
        match argument.as_str() {
            "--component" => options.component = Some(value()?),
            "--size" => options.size = pair(&value()?, 'x').ok_or("--size is WIDTHxHEIGHT")?,
            "--scale" => options.scale = value()?.parse().map_err(|_| "--scale is a number")?,
            "--data" => options.data = Some(PathBuf::from(value()?)),
            "--click" => options.clicks.push(pair(&value()?, ',').ok_or("--click is X,Y")?),
            "--time" => options.time = value()?.parse().map_err(|_| "--time is milliseconds")?,
            "--bench" => options.bench = value()?.parse().map_err(|_| "--bench is a number of frames")?,
            _ => plain.push(argument),
        }
    }
    let [file, out] = plain.try_into().map_err(|_| USAGE.to_owned())?;
    (options.file, options.out) = (PathBuf::from(file), PathBuf::from(out));
    Ok(options)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let options = options()?;
    let surface = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let now = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Headless { window: surface.clone(), now: now.clone() }))
        .map_err(|error| format!("{error:?}"))?;

    let mut compiler = Compiler::default();
    // The style the app is built with on Windows, whatever machine this runs on.
    compiler.set_style("fluent".into());
    let result = finish(compiler.build_from_path(&options.file));
    let mut failed = false;
    for diagnostic in result.diagnostics() {
        eprintln!("{diagnostic}");
        failed |= diagnostic.level() == slint_interpreter::DiagnosticLevel::Error;
    }
    if failed {
        return Err(format!("{} did not compile", options.file.display()));
    }
    let names: Vec<String> = result.component_names().map(str::to_owned).collect();
    let name = match &options.component {
        Some(name) => name.clone(),
        // The last exported component is the file's main one, as the compiler has it.
        None => names.last().cloned().ok_or("the file exports no component")?,
    };
    let definition = result.component(&name).ok_or_else(|| format!("no exported component {name}; there are: {}", names.join(", ")))?;
    let instance = definition.create().map_err(|error| error.to_string())?;

    let (width, height) = ((options.size.0 * options.scale) as u32, (options.size.1 * options.scale) as u32);
    surface.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: options.scale });
    surface.set_size(PhysicalSize::new(width, height));

    if let Some(path) = &options.data {
        let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let data: serde_json::Value = serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        let folder = path.parent().unwrap_or(Path::new("."));
        let kinds: Vec<(String, ValueType)> = definition.properties().collect();
        for (key, json) in data.as_object().ok_or("the data must be a JSON object")? {
            let value = value(json, folder)?;
            let set = match key.split_once('.') {
                // A global can be reached only if the previewed file itself exports it.
                Some((global, property)) => instance
                    .set_global_property(global, property, value)
                    .map_err(|error| format!("{error:?} (the file must `export {{ {global} }}` for its values to be set)")),
                None => {
                    // A whole number for a float or the reverse is the usual slip; say what was expected.
                    let expected = kinds.iter().find(|(name, _)| name == key).map(|(_, kind)| format!("{kind:?}"));
                    instance.set_property(key, value).map_err(|error| format!("{error:?} (the property is {})", expected.unwrap_or("not declared".into())))
                }
            };
            set.map_err(|error| format!("{key}: {error}"))?;
        }
    }

    for callback in definition.callbacks() {
        let said = callback.clone();
        let _ = instance.set_callback(&callback, move |arguments| {
            println!("callback {said}({})", arguments.iter().map(|value| format!("{value:?}")).collect::<Vec<_>>().join(", "));
            Value::Void
        });
    }
    for global in definition.globals() {
        for callback in definition.global_callbacks(&global).into_iter().flatten() {
            let said = format!("{global}.{callback}");
            let _ = instance.set_global_callback(&global, &callback, move |arguments| {
                println!("callback {said}({})", arguments.iter().map(|value| format!("{value:?}")).collect::<Vec<_>>().join(", "));
                Value::Void
            });
        }
    }

    instance.show().map_err(|error| error.to_string())?;
    let mut pixels = vec![Rgb8Pixel::default(); (width * height) as usize];
    let draw = |pixels: &mut Vec<Rgb8Pixel>| {
        slint::platform::update_timers_and_animations();
        surface.request_redraw();
        surface.draw_if_needed(|renderer| {
            renderer.render(pixels, width as usize);
        });
    };
    // Once before anything is pressed: a control has no size to be hit until it is laid out.
    draw(&mut pixels);
    for (x, y) in &options.clicks {
        let position = LogicalPosition::new(*x, *y);
        surface.dispatch_event(WindowEvent::PointerMoved { position });
        surface.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
        surface.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        draw(&mut pixels);
    }
    if options.time > 0 {
        // In steps, as frames would come, so chained animations each get their start.
        let steps = options.time.div_ceil(16);
        for _ in 0..steps {
            now.set(now.get() + Duration::from_millis(16));
            draw(&mut pixels);
        }
    }
    draw(&mut pixels);
    if options.bench > 0 {
        // Every frame drawn whole, as a window over a moving background is: an
        // upper bound for the CPU, which rasterizes here what a GPU would.
        let mut times: Vec<f64> = (0..options.bench)
            .map(|_| {
                let start = std::time::Instant::now();
                draw(&mut pixels);
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("whole redraw: median {:.2} ms, best {:.2} ms over {} frames", times[times.len() / 2], times[0], times.len());
    }

    let file = std::fs::File::create(&options.out).map_err(|error| format!("{}: {error}", options.out.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]).collect();
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer.write_image_data(&bytes).map_err(|error| error.to_string())?;
    println!("{}: {name}, {width}x{height}", options.out.display());
    Ok(())
}

/// The compiler reads files as it goes and never waits on anything else, so its
/// future is done after being asked a few times.
fn finish<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}

fn value(json: &serde_json::Value, folder: &Path) -> Result<Value, String> {
    use serde_json::Value as Json;
    Ok(match json {
        Json::Null => Value::Void,
        Json::Bool(flag) => Value::Bool(*flag),
        Json::Number(number) => Value::Number(number.as_f64().unwrap_or(0.0)),
        Json::String(text) => Value::String(SharedString::from(text.as_str())),
        Json::Array(items) => {
            let items = items.iter().map(|item| value(item, folder)).collect::<Result<Vec<_>, _>>()?;
            Value::Model(slint::ModelRc::new(slint::VecModel::from(items)))
        }
        Json::Object(fields) => {
            if let Some(Json::String(path)) = fields.get("@image") {
                let path = folder.join(path);
                let image = slint::Image::load_from_path(&path).map_err(|_| format!("{} is not a picture", path.display()))?;
                return Ok(Value::Image(image));
            }
            if let Some(Json::String(text)) = fields.get("@color") {
                return Ok(Value::Brush(slint::Brush::SolidColor(color(text)?)));
            }
            if let Some(Json::String(text)) = fields.get("@enum") {
                let (kind, case) = text.split_once('.').ok_or("@enum is \"Enum.value\"")?;
                return Ok(Value::EnumerationValue(kind.to_owned(), case.to_owned()));
            }
            let mut record = Struct::default();
            for (name, field) in fields {
                record.set_field(name.clone(), value(field, folder)?);
            }
            Value::Struct(record)
        }
    })
}

/// `#rrggbb` or `#rrggbbaa`.
fn color(text: &str) -> Result<slint::Color, String> {
    let digits = text.trim_start_matches('#');
    let byte = |at: usize| u8::from_str_radix(digits.get(at..at + 2).unwrap_or(""), 16).map_err(|_| format!("{text} is not #rrggbb or #rrggbbaa"));
    let alpha = if digits.len() == 8 { byte(6)? } else { 255 };
    if digits.len() != 6 && digits.len() != 8 {
        return Err(format!("{text} is not #rrggbb or #rrggbbaa"));
    }
    Ok(slint::Color::from_argb_u8(alpha, byte(0)?, byte(2)?, byte(4)?))
}
