//! The keyboard's lights, in the colour of the playing cover, in one of two ways.
//!
//! OpenRGB, where it runs and knows the keyboard (`openrgb`): it lights it whichever program is
//! in front, so also during a game.
//!
//! Or Windows' Dynamic Lighting, which has them for every keyboard that speaks the USB standard
//! for lamps (HID LampArray). Windows hands those lights to the program in front. It doesn't say
//! what becomes of a colour that was set before the program went behind another, nor how the
//! lights are given back. So they are let go of whenever Tint isn't in front, and looked for and
//! lit again when it is, which also finds a keyboard that was plugged in meanwhile.

#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "lamps/openrgb.rs"]
mod openrgb;

use rune::Waker;
use tint_ui::app::Keyboard;

/// The lights of a computer. Called on the interface's thread, with every poll.
pub trait Lamps {
    /// Shows a colour, or lets go of the keyboard. `front` is whether Tint is the program in
    /// front. Answers what is known of the keyboard.
    fn show(&mut self, color: Option<u32>, front: bool) -> Keyboard;
}

/// None where the system has no way to them. A Mac's keyboard is lit white by its own lamps.
pub fn this_computer(wake: Waker) -> Option<Box<dyn Lamps>> {
    #[cfg(windows)]
    return Some(Box::new(system::Lights::new(wake)));
    #[cfg(not(windows))]
    {
        drop(wake);
        None
    }
}

#[cfg(windows)]
mod system {
    use super::openrgb::{self, Found, Link};
    use super::Lamps;
    use rune::Waker;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use tint_ui::app::Keyboard;
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Devices::Lights::{LampArray, LampArrayKind};
    use windows::UI::Color;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::Result;

    /// How long one song's colour takes to become the next one's.
    const FADE: Duration = Duration::from_millis(900);

    /// Between two steps of that. A keyboard that needs longer says so.
    const STEP: Duration = Duration::from_millis(33);

    /// How often OpenRGB is looked for, or looked after, while a colour stands: it may be opened
    /// after Tint, or closed. Each time is one connection inside the computer.
    const AGAIN: Duration = Duration::from_secs(5);

    /// The keyboard is given back when Tint closes, which waits no longer than this for it.
    const FAREWELL: Duration = Duration::from_millis(400);

    /// A colour, and whether Tint is in front. Or nothing: the keyboard isn't Tint's to light.
    type Wish = Option<(u32, bool)>;

    /// The lights are a thread's: looking for a keyboard waits for Windows or for OpenRGB, and
    /// each colour goes out over USB.
    pub struct Lights {
        wake: Waker,
        /// The wishes' way to the thread, which begins with the first colour, and its last word.
        thread: Option<(Sender<Wish>, Receiver<()>)>,
        sent: Wish,
        known: Arc<Mutex<Keyboard>>,
    }

    impl Lights {
        pub fn new(wake: Waker) -> Lights {
            Lights { wake, thread: None, sent: None, known: Arc::new(Mutex::new(Keyboard::Unknown)) }
        }
    }

    impl Lamps for Lights {
        fn show(&mut self, color: Option<u32>, front: bool) -> Keyboard {
            let wish = color.map(|color| (color, front));
            if self.sent != wish {
                self.sent = wish;
                let (thread, _) = self.thread.get_or_insert_with(|| {
                    let ((sender, asked), (over, ended)) = (mpsc::channel(), mpsc::channel());
                    let (known, wake) = (self.known.clone(), self.wake.clone());
                    thread::spawn(move || {
                        light(&asked, &known, &wake);
                        let _ = over.send(());
                    });
                    (sender, ended)
                });
                let _ = thread.send(wish);
            }
            *self.known.lock().unwrap()
        }
    }

    impl Drop for Lights {
        fn drop(&mut self) {
            if let Some((sender, ended)) = self.thread.take() {
                drop(sender);
                let _ = ended.recv_timeout(FAREWELL);
            }
        }
    }

    enum By {
        OpenRgb(Link),
        Windows(Vec<LampArray>),
    }

    impl By {
        /// False once it has no keyboard any more.
        fn show(&mut self, [r, g, b]: [u8; 3]) -> bool {
            match self {
                By::OpenRgb(link) => link.show([r, g, b]).is_ok(),
                By::Windows(keyboards) => {
                    // One that was unplugged says so here.
                    keyboards.retain(|keyboard| keyboard.SetColor(Color { A: 255, R: r, G: g, B: b }).is_ok());
                    !keyboards.is_empty()
                }
            }
        }

        fn step(&self) -> Duration {
            match self {
                By::OpenRgb(_) => STEP,
                By::Windows(keyboards) => keyboards.iter().map(slowest).fold(STEP, Duration::max),
            }
        }

        fn let_go(self) {
            if let By::OpenRgb(link) = self {
                link.give_back();
            }
        }
    }

    /// A way from one colour to another.
    struct Fade {
        from: [f32; 3],
        to: [f32; 3],
        began: Instant,
    }

    /// Until Tint ends.
    fn light(asked: &Receiver<Wish>, known: &Mutex<Keyboard>, wake: &Waker) {
        // SAFETY: the thread is new, and nothing else has said how it takes part.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let (mut by, mut wish): (Option<By>, Wish) = (None, None);
        let (mut lit, mut fade): (Option<[f32; 3]>, Option<Fade>) = (None, None);
        // A connection that broke, until its keyboards are found again: it knows how they were before. Once nothing
        // lights them the listener may have them shine another way.
        let mut last = None;
        loop {
            let next = match (&by, &fade, wish) {
                (Some(by), Some(_), _) => asked.recv_timeout(by.step()),
                (_, _, Some(_)) => asked.recv_timeout(AGAIN),
                _ => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let news = match next {
                Ok(next) => {
                    wish = next;
                    true
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => {
                    by.into_iter().for_each(By::let_go);
                    return;
                }
            };
            let Some((color, front)) = wish else {
                by.take().into_iter().for_each(By::let_go);
                (last, lit, fade) = (None, None, None);
                continue;
            };
            by = match by {
                Some(By::OpenRgb(link)) if !link.stands() => {
                    last = Some(link);
                    None
                }
                Some(By::Windows(_)) if !front => None,
                by => by,
            };
            if by.is_none() {
                let (found, now) = look(&mut last, news && front);
                by = found;
                let mut known = known.lock().unwrap();
                // One that Windows lights isn't missing because Tint is behind another program.
                if *known != now && !(*known == Keyboard::Windows && by.is_none() && !front) {
                    *known = now;
                    wake();
                }
                drop(known);
                // The first colour has nothing to come from. It is set over and over for as long as a
                // fade takes all the same: Windows may need a moment to hand the lights over.
                (lit, fade) = (None, None);
            }
            let Some(way) = &mut by else { continue };
            let to = [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32);
            if fade.as_ref().map(|fade| fade.to).or(lit) != Some(to) {
                fade = Some(Fade { from: lit.unwrap_or(to), to, began: Instant::now() });
            }
            let Some(Fade { from, to, began }) = &fade else { continue };
            let part = (began.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
            let eased = part * part * (3.0 - 2.0 * part);
            let now: [f32; 3] = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * eased);
            let there = way.show(now.map(|level| level.round() as u8));
            // At its end it is the colour itself, to the last bit: it is compared with the next one.
            lit = Some(if part >= 1.0 { *to } else { now });
            if part >= 1.0 || !there {
                fade = None;
            }
            // A connection that broke is seen to have with the next round, which knows how the
            // keyboard was before.
            if !there && matches!(by, Some(By::Windows(_))) {
                (by, lit) = (None, None);
            }
        }
    }

    /// OpenRGB first, which lights the keyboard whoever is in front. It has to be opened by hand
    /// and its server started: whoever has done that means it to.
    fn look(last: &mut Option<Link>, front: bool) -> (Option<By>, Keyboard) {
        let openrgb = match Found::at(openrgb::ADDRESS, last) {
            Found::Keyboard(link) => return (Some(By::OpenRgb(link)), Keyboard::OpenRgb),
            Found::NoKeyboard => Keyboard::UnknownToOpenRgb,
            Found::Nobody => Keyboard::Missing,
        };
        match front.then(windows).and_then(Result::ok) {
            Some(keyboards) if !keyboards.is_empty() => (Some(By::Windows(keyboards)), Keyboard::Windows),
            _ => (None, openrgb),
        }
    }

    /// The keyboards whose lights Windows can change.
    fn windows() -> Result<Vec<LampArray>> {
        let known = DeviceInformation::FindAllAsyncAqsFilter(&LampArray::GetDeviceSelector()?)?.get()?;
        let lamps = known.into_iter().filter_map(|device| LampArray::FromIdAsync(&device.Id().ok()?).ok()?.get().ok());
        Ok(lamps.filter(|lamps| lamps.LampArrayKind().is_ok_and(|kind| kind == LampArrayKind::Keyboard)).collect())
    }

    /// The time a keyboard needs between two colours. Windows counts it in steps of a hundred nanoseconds.
    fn slowest(keyboard: &LampArray) -> Duration {
        let span = keyboard.MinUpdateInterval().map_or(0, |span| span.Duration);
        Duration::from_nanos(u64::try_from(span).unwrap_or(0).saturating_mul(100)).min(Duration::from_secs(1))
    }
}
