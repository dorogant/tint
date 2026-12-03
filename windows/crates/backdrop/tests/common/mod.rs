//! What the tests and examples/render_png.rs share: the fixtures the Mac app
//! wrote (tests/reference/README.md says how), and the sums over a picture
//! that `RenderedFrame` does in Tests/BackgroundTestSupport.swift.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tint_backdrop::offscreen::{Gpu, Offscreen};
use tint_backdrop::{BackgroundAnimator, BackgroundKind, BeamUniforms, FluidUniforms, HighwayScene, RainUniforms, Renderer, Rgb};
use tint_signal::{BANDS, SpectrumFrame};

/// The Mac's layer format, so the bytes read back are in the order its tests read theirs.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
pub const REFERENCE_WIDTH: u32 = 973;
pub const REFERENCE_HEIGHT: u32 = 616;

pub fn reference() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference")
}

fn lines(name: &str) -> Vec<String> {
    let path = reference().join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    text.lines().filter(|line| !line.starts_with('#') && !line.trim().is_empty()).map(str::to_owned).collect()
}

fn floats<'a>(words: impl Iterator<Item = &'a str>) -> Vec<f32> {
    words.map(|word| word.parse().unwrap_or_else(|_| panic!("not a number: {word}"))).collect()
}

/// A palette from palettes.txt, converted as `BackgroundAnimator.prepare` converts the Mac's doubles.
pub fn palette(name: &str) -> Vec<Rgb> {
    let line = lines("palettes.txt").into_iter().find(|line| line.split(' ').next() == Some(name)).unwrap_or_else(|| panic!("no palette {name}"));
    let values: Vec<f64> = line.split(' ').skip(1).map(|word| word.parse().unwrap()).collect();
    assert_eq!(values.len(), 15);
    values.chunks(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect()
}

/// The analysis frames of frames-<name>.txt: the Mac analyzer's output for a synthetic track.
pub fn frames(name: &str) -> Vec<SpectrumFrame> {
    lines(&format!("frames-{name}.txt"))
        .iter()
        .map(|line| {
            let v = floats(line.split(' '));
            assert_eq!(v.len(), BANDS + 11);
            let mut frame = SpectrumFrame::QUIET;
            frame.bands.copy_from_slice(&v[..BANDS]);
            let l = &v[BANDS..];
            frame.layers.bass = l[0];
            frame.layers.low_mid = l[1];
            frame.layers.mid = l[2];
            frame.layers.high = l[3];
            frame.layers.lead = l[4];
            frame.layers.kick = l[5];
            frame.layers.snare = l[6];
            frame.layers.hat = l[7];
            frame.layers.beats = l[8];
            frame.layers.tempo = l[9];
            frame.layers.confidence = l[10];
            frame
        })
        .collect()
}

/// 56 floats in the order of the struct's fields.
pub fn uniforms(values: &[f32]) -> FluidUniforms {
    assert_eq!(values.len() * 4, size_of::<FluidUniforms>());
    bytemuck::pod_read_unaligned(bytemuck::cast_slice(values))
}

pub fn flat(uniforms: &FluidUniforms) -> &[f32] {
    bytemuck::cast_slice(bytemuck::bytes_of(uniforms))
}

/// A picture the Mac drew with Metal, and the uniforms it drew it from.
pub struct State {
    pub name: String,
    pub uniforms: FluidUniforms,
    /// B G R A, rows top down, as Metal's texture held them.
    pub metal: Vec<u8>,
}

pub const STATES: [&str; 4] = ["1-quiet-ocean", "2-loud-sunset", "3-clear-neutral", "4-winddown-navy"];

pub fn state(name: &str) -> State {
    let mut values = Vec::new();
    let mut hash = 0u64;
    for line in lines(&format!("state-{name}.txt")) {
        let mut words = line.split(' ');
        match words.next().unwrap() {
            "fnv1a64" => hash = u64::from_str_radix(words.next().unwrap(), 16).unwrap(),
            _ => values.extend(floats(words)),
        }
    }
    let (width, height, mut metal) = read_png(&reference().join(format!("state-{name}.png")));
    assert_eq!((width, height), (REFERENCE_WIDTH, REFERENCE_HEIGHT));
    swap_red_and_blue(&mut metal);
    // The PNG went through ImageIO on the way out; this says it came back as Metal drew it.
    assert_eq!(fnv1a64(&metal), hash, "state-{name}.png is not the picture its uniforms were hashed with");
    State { name: name.to_owned(), uniforms: uniforms(&values), metal }
}

/// The three kinds whose fixtures are `scene-<name>-…` and `sequence-<name>.txt`.
pub const SCENES: [(&str, BackgroundKind); 3] = [("beams", BackgroundKind::Beams), ("rain", BackgroundKind::Rain), ("highway", BackgroundKind::Highway)];

/// Everything the renderer hands the shaders for the animator's kind and a
/// drawable of this size, as the floats the fixtures hold: Fluid's block (56),
/// Beams' (180), Rain's (128), or Highway's four (street at half the size,
/// pane, near blur, far blur: 112).
pub fn scene_uniforms(animator: &BackgroundAnimator, width: f32, height: f32) -> Vec<f32> {
    fn floats<T: bytemuck::Pod>(block: &T) -> Vec<f32> {
        bytemuck::cast_slice(bytemuck::bytes_of(block)).to_vec()
    }
    match animator.configuration().kind {
        BackgroundKind::Fluid => floats(&animator.fluid_uniforms(width, height)),
        BackgroundKind::Beams => floats(&animator.beam_uniforms(width, height)),
        BackgroundKind::Rain => floats(&animator.rain_uniforms(width, height)),
        BackgroundKind::Highway => floats(&animator.highway_scene(width, height)),
        other => panic!("no fixtures for {other:?}"),
    }
}

/// A block of uniforms from the floats a fixture holds.
pub fn block<T: bytemuck::Pod>(values: &[f32]) -> T {
    assert_eq!(values.len() * 4, size_of::<T>());
    bytemuck::pod_read_unaligned(bytemuck::cast_slice(values))
}

/// A picture of Beams, Rain or Highway the Mac drew with Metal, and what it drew it from.
pub struct Scene {
    pub name: String,
    pub uniforms: Vec<f32>,
    /// B G R A, rows top down, as Metal's texture held them.
    pub metal: Vec<u8>,
}

pub fn scene(kind: &str, name: &str) -> Scene {
    let mut values = Vec::new();
    let mut hash = 0u64;
    for line in lines(&format!("scene-{kind}-{name}.txt")) {
        let mut words = line.split(' ');
        match words.next().unwrap() {
            "fnv1a64" => hash = u64::from_str_radix(words.next().unwrap(), 16).unwrap(),
            _ => values.extend(floats(words)),
        }
    }
    let (width, height, mut metal) = read_png(&reference().join(format!("scene-{kind}-{name}.png")));
    assert_eq!((width, height), (REFERENCE_WIDTH, REFERENCE_HEIGHT));
    swap_red_and_blue(&mut metal);
    assert_eq!(fnv1a64(&metal), hash, "scene-{kind}-{name}.png is not the picture its uniforms were hashed with");
    Scene { name: format!("{kind} {name}"), uniforms: values, metal }
}

impl Scene {
    /// Draws these uniforms with wgpu, whichever kind's they are.
    pub fn draw(&self, kind: BackgroundKind, offscreen: &mut Offscreen, renderer: &mut Renderer) -> Vec<u8> {
        match kind {
            BackgroundKind::Beams => offscreen.render_beams(renderer, &block::<BeamUniforms>(&self.uniforms)).to_vec(),
            BackgroundKind::Rain => offscreen.render_rain(renderer, &block::<RainUniforms>(&self.uniforms)).to_vec(),
            BackgroundKind::Highway => offscreen.render_highway(renderer, &block::<HighwayScene>(&self.uniforms)).to_vec(),
            other => panic!("no fixtures for {other:?}"),
        }
    }
}

pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

fn swap_red_and_blue(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
}

/// Width, height and R G B A bytes.
pub fn read_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::fs::File::open(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.color_type, info.bit_depth), (png::ColorType::Rgba, png::BitDepth::Eight), "{}", path.display());
    (info.width, info.height, pixels)
}

/// Writes a picture for looking at: the colour of B G R A bytes without their
/// alpha, which is the premultiplied picture over black.
pub fn write_png(path: &Path, bgra: &[u8], width: u32, height: u32) {
    let rgb: Vec<u8> = bgra.chunks_exact(4).flat_map(|pixel| [pixel[2], pixel[1], pixel[0]]).collect();
    let file = std::fs::File::create(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&rgb).unwrap();
}

/// How far a picture is from the Mac's, in code values (1 is 1/255) over the
/// three colour channels and alpha.
#[derive(Debug, Clone, Copy)]
pub struct Distance {
    pub mean: f64,
    pub largest: u8,
    /// The share of bytes that differ at all, and by more than one.
    pub changed: f64,
    pub over_one: f64,
    /// Mean of the signed difference: a picture that is lighter or darker throughout.
    pub bias: f64,
}

pub fn distance(ours: &[u8], theirs: &[u8]) -> Distance {
    assert_eq!(ours.len(), theirs.len());
    let (mut sum, mut signed, mut largest, mut changed, mut over_one) = (0u64, 0i64, 0u8, 0u64, 0u64);
    for (a, b) in ours.iter().zip(theirs) {
        let d = a.abs_diff(*b);
        sum += u64::from(d);
        signed += i64::from(*a) - i64::from(*b);
        largest = largest.max(d);
        changed += u64::from(d > 0);
        over_one += u64::from(d > 1);
    }
    let count = ours.len() as f64;
    Distance { mean: sum as f64 / count, largest, changed: changed as f64 / count, over_one: over_one as f64 / count, bias: signed as f64 / count }
}

impl std::fmt::Display for Distance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "mean {:.4}, largest {}, {:.2}% of bytes differ, {:.4}% by more than one, bias {:+.4}",
            self.mean,
            self.largest,
            self.changed * 100.0,
            self.over_one * 100.0,
            self.bias
        )
    }
}

/// One GPU for all the tests of a binary: they run on several threads at once.
pub fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::request().expect("these tests draw: they need a GPU or the software adapter");
        println!("Adapter: {}", gpu.description());
        gpu
    })
}

/// A rendered frame, as `RenderedFrame` in the Mac's tests: premultiplied B G R A.
#[derive(Clone)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub bytes: Vec<u8>,
}

impl Picture {
    /// Rec. 709 luma of the encoded values, as the shaders limit it.
    pub fn luma(&self, x: usize, y: usize) -> f32 {
        let i = (y * self.width + x) * 4;
        (0.0722 * f32::from(self.bytes[i]) + 0.7152 * f32::from(self.bytes[i + 1]) + 0.2126 * f32::from(self.bytes[i + 2])) / 255.0
    }

    pub fn mean_luma(&self) -> f32 {
        let mut sum = 0.0f64;
        for y in 0..self.height {
            for x in 0..self.width {
                sum += f64::from(self.luma(x, y));
            }
        }
        (sum / (self.width * self.height) as f64) as f32
    }

    pub fn max_luma(&self) -> f32 {
        let mut peak = 0.0f32;
        for y in 0..self.height {
            for x in 0..self.width {
                peak = peak.max(self.luma(x, y));
            }
        }
        peak
    }

    /// Mean absolute difference per colour channel, 0…1.
    pub fn difference(&self, other: &Picture) -> f32 {
        let mut sum = 0u64;
        for (i, (a, b)) in self.bytes.iter().zip(&other.bytes).enumerate() {
            if i % 4 != 3 {
                sum += u64::from(a.abs_diff(*b));
            }
        }
        (sum as f64 / (self.width * self.height * 3) as f64 / 255.0) as f32
    }

    /// Mean colour of the frame, 0…1 RGB.
    pub fn mean_color(&self) -> [f32; 3] {
        let mut sum = [0u64; 3];
        for pixel in self.bytes.chunks_exact(4) {
            sum[0] += u64::from(pixel[2]);
            sum[1] += u64::from(pixel[1]);
            sum[2] += u64::from(pixel[0]);
        }
        sum.map(|s| (s as f64 / (self.width * self.height) as f64 / 255.0) as f32)
    }

    /// The frame scaled about its centre by `factor` (above 1 zooms in), bilinear.
    pub fn zoomed(&self, factor: f32) -> Picture {
        let mut out = vec![0u8; self.bytes.len()];
        let (cx, cy) = (self.width as f32 / 2.0, self.height as f32 / 2.0);
        for y in 0..self.height {
            for x in 0..self.width {
                let sx = (cx + (x as f32 + 0.5 - cx) / factor - 0.5).clamp(0.0, (self.width - 1) as f32);
                let sy = (cy + (y as f32 + 0.5 - cy) / factor - 0.5).clamp(0.0, (self.height - 1) as f32);
                let (x0, y0) = (sx as usize, sy as usize);
                let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
                let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
                for c in 0..4 {
                    let at = |x: usize, y: usize| f32::from(self.bytes[(y * self.width + x) * 4 + c]);
                    let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
                    let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
                    out[(y * self.width + x) * 4 + c] = (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        Picture { width: self.width, height: self.height, bytes: out }
    }
}

pub fn distance3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The renderer and a texture to draw into, as `OffscreenRenderer` in the Mac's tests.
pub struct Stage {
    pub renderer: Renderer,
    pub offscreen: Offscreen,
}

impl Stage {
    pub fn new(width: u32, height: u32) -> Stage {
        let gpu = gpu();
        let renderer = Renderer::new(&gpu.device, &gpu.queue, FORMAT).expect("the shaders must compile");
        Stage { renderer, offscreen: Offscreen::new(gpu, width, height, FORMAT) }
    }

    pub fn render(&mut self, animator: &BackgroundAnimator) -> Picture {
        let bytes = self.offscreen.render(&mut self.renderer, animator).to_vec();
        Picture { width: self.offscreen.width as usize, height: self.offscreen.height as usize, bytes }
    }
}
