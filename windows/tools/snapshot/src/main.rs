//! Draws each state of the interface to a PNG, without a window:
//!
//! ```sh
//! cargo run -p tint-snapshot -- OUT_DIR [BACKDROP.png] [SCALE]
//! ```

use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize, PlatformError, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

slint::include_modules!();

struct Headless(Rc<MinimalSoftwareWindow>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let out = PathBuf::from(arguments.next().ok_or("usage: tint-snapshot OUT_DIR [BACKDROP.png] [SCALE]")?);
    let backdrop = arguments.next().filter(|path| !path.is_empty());
    let scale: f32 = arguments.next().and_then(|scale| scale.parse().ok()).unwrap_or(1.0);
    std::fs::create_dir_all(&out)?;

    let surface = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(surface.clone()))).map_err(|error| format!("{error:?}"))?;
    let window = MainWindow::new()?;
    let standard = PhysicalSize::new((1180.0 * scale) as u32, (760.0 * scale) as u32);
    surface.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
    surface.set_size(standard);
    if let Some(path) = backdrop {
        window.set_backdrop(picture(std::io::BufReader::new(std::fs::File::open(Path::new(&path))?))?);
    }
    window.show()?;

    let shoot = |name: &str| -> Result<(), Box<dyn std::error::Error>> {
        let PhysicalSize { width, height } = surface.size();
        let mut pixels = vec![Rgb8Pixel::default(); (width * height) as usize];
        surface.request_redraw();
        surface.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, width as usize);
        });
        let file = std::io::BufWriter::new(std::fs::File::create(out.join(format!("{name}.png")))?);
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let bytes: Vec<u8> = pixels.iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]).collect();
        encoder.write_header()?.write_image_data(&bytes)?;
        Ok(())
    };

    window.set_page(Page::Setup);
    shoot("1-setup-first-run")?;

    window.set_soloist_found(true);
    window.set_soloist_path(r"C:\Users\someone\AppData\Local\Tint\Soloist\soloist.exe".into());
    shoot("2-setup-soloist-found")?;

    window.set_notice("Spotify didn't accept this key. Check it and try again.".into());
    window.set_can_retry(true);
    shoot("3-setup-failed")?;

    window.set_soloist_expired(true);
    window.set_notice("".into());
    window.set_can_retry(false);
    shoot("4-setup-expired")?;

    window.set_soloist_expired(false);
    window.set_page(Page::Connecting);
    shoot("5-connecting")?;

    window.set_page(Page::Pairing);
    shoot("6-pairing")?;

    window.set_page(Page::Player);
    shoot("7-player-nothing")?;

    window.set_track_title("A Song With a Fairly Long Name (Remastered 2011)".into());
    window.set_track_artists("An Artist, Another Artist".into());
    window.set_playing(true);
    window.set_progress(0.37);
    window.set_elapsed("1:24".into());
    window.set_duration("3:48".into());
    window.set_volume(0.6);
    let cover = include_bytes!("../../../crates/artwork/tests/fixtures/encoded/vivid-100.png");
    window.set_cover(picture(std::io::Cursor::new(cover))?);
    window.set_has_cover(true);
    shoot("8-player-playing")?;

    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        surface.dispatch_event(WindowEvent::PointerPressed { position, button });
        surface.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    let weak = window.as_weak();
    window.on_show_lyrics(move |open| {
        if let Some(window) = weak.upgrade() {
            window.set_lyrics_open(open);
        }
    });
    click(1020.0, 40.0);
    assert!(window.get_lyrics_open());
    window.set_lyrics_state(LyricState::Synced);
    window.set_lyrics_started(true);
    window.set_lyrics_previous("The evening settles on the rooftops".into());
    window.set_lyrics_current("Every window holds a little light".into());
    window.set_lyrics_next("We keep walking past the station".into());
    window.set_lyrics_full(("The evening settles on the rooftops\nEvery window holds a little light\nWe keep walking past the station\n\n".repeat(8)).into());
    shoot("10-player-lyrics-follow")?;
    click(1090.0, 116.0);
    assert!(window.get_lyrics_reading());
    shoot("11-player-lyrics-read")?;
    click(1090.0, 116.0);
    assert!(!window.get_lyrics_reading());
    surface.set_size(PhysicalSize::new((880.0 * scale) as u32, (560.0 * scale) as u32));
    shoot("12-player-lyrics-compact")?;
    surface.set_size(standard);
    click(1020.0, 40.0);
    assert!(!window.get_lyrics_open());

    let library = window.global::<Library>();
    let weak = window.as_weak();
    library.on_show(move |open| { if let Some(window) = weak.upgrade() { window.global::<Library>().set_opened(open); } });
    click(945.0, 40.0);
    assert!(library.get_opened());
    shoot("13-library-connect")?;
    surface.set_size(PhysicalSize::new((880.0 * scale) as u32, (560.0 * scale) as u32));
    library.set_connected(true);
    library.set_liked(true);
    library.set_rows(Rc::new(slint::VecModel::from((1..=12).map(|index| CatalogRow { title: format!("Song {index}").into(), detail: "Artist".into(), track: true, pinned: false }).collect::<Vec<_>>())).into());
    library.set_has_next(true);
    shoot("14-library-compact")?;
    let actions = Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = actions.clone();
    library.on_activate(move |index| seen.borrow_mut().push(format!("play:{index}")));
    let seen = actions.clone();
    library.on_save(move |index| seen.borrow_mut().push(format!("save:{index}")));
    let seen = actions.clone();
    library.on_more(move || seen.borrow_mut().push("next".into()));
    let seen = actions.clone();
    library.on_search(move |query, kind| seen.borrow_mut().push(format!("search:{kind}:{query}")));
    click(814.0, 237.0);
    click(725.0, 237.0);
    click(790.0, 516.0);
    library.set_query("a song".into());
    click(815.0, 139.0);
    assert_eq!(&*actions.borrow(), &["play:0", "save:0", "next", "search:0:a song"]);
    click(795.0, 48.0);
    assert!(!library.get_opened());
    surface.set_size(standard);

    click(60.0, 40.0);
    shoot("9-about")?;
    Ok(())
}

/// An 8-bit RGB or RGBA PNG as an image for the interface.
fn picture(source: impl std::io::BufRead + std::io::Seek) -> Result<slint::Image, Box<dyn std::error::Error>> {
    let mut reader = png::Decoder::new(source).read_info()?;
    let mut bytes = vec![0; reader.output_buffer_size().ok_or("the picture is too large")?];
    let info = reader.next_frame(&mut bytes)?;
    let step = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => 4,
        (png::ColorType::Rgb, png::BitDepth::Eight) => 3,
        other => return Err(format!("unsupported PNG format: {other:?}, expected 8-bit RGB or RGBA").into()),
    };
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(info.width, info.height);
    for (pixel, source) in buffer.make_mut_slice().iter_mut().zip(bytes.chunks_exact(step)) {
        *pixel = Rgba8Pixel { r: source[0], g: source[1], b: source[2], a: if step == 4 { source[3] } else { 255 } };
    }
    Ok(slint::Image::from_rgba8(buffer))
}
