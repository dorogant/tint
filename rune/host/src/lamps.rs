//! The keyboard's lights, in the colour of the playing cover: Windows' Dynamic Lighting, which
//! has them for every keyboard that speaks the USB standard for lamps (HID LampArray). One that
//! only its maker's own program can light isn't among them.
//!
//! Windows hands the lights to the program in front. It doesn't say what becomes of a colour
//! that was set before the program went behind another, nor how the lights are given back. So
//! they are let go of whenever Tint isn't in front, and looked for and lit again when it is,
//! which also finds a keyboard that was plugged in meanwhile.

use rune::Waker;

/// The lights of a computer. Called on the interface's thread, with every poll.
pub trait Lamps {
    /// Shows a colour, or lets go of the keyboard. Answers whether there is one whose lights can
    /// be changed: nothing before it was looked for.
    fn show(&mut self, color: Option<u32>) -> Option<bool>;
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
    use super::Lamps;
    use rune::Waker;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Devices::Lights::{LampArray, LampArrayKind};
    use windows::UI::Color;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::Result;

    /// How long one song's colour takes to become the next one's.
    const FADE: Duration = Duration::from_millis(900);

    /// Between two steps of that. A keyboard that needs longer says so.
    const STEP: Duration = Duration::from_millis(33);

    /// The lights are a thread's: looking for a keyboard waits for Windows, and each colour goes
    /// out over USB.
    pub struct Lights {
        wake: Waker,
        /// The colours' way to the thread, which begins with the first.
        thread: Option<Sender<Option<u32>>>,
        sent: Option<u32>,
        found: Arc<Mutex<Option<bool>>>,
    }

    impl Lights {
        pub fn new(wake: Waker) -> Lights {
            Lights { wake, thread: None, sent: None, found: Arc::default() }
        }
    }

    impl Lamps for Lights {
        fn show(&mut self, color: Option<u32>) -> Option<bool> {
            if self.sent != color {
                self.sent = color;
                let thread = self.thread.get_or_insert_with(|| {
                    let (sender, asked) = mpsc::channel();
                    let (found, wake) = (self.found.clone(), self.wake.clone());
                    thread::spawn(move || light(&asked, &found, &wake));
                    sender
                });
                let _ = thread.send(color);
            }
            *self.found.lock().unwrap()
        }
    }

    /// A way from one colour to another.
    struct Fade {
        from: [f32; 3],
        to: [f32; 3],
        began: Instant,
    }

    /// Until Tint ends.
    fn light(asked: &Receiver<Option<u32>>, found: &Mutex<Option<bool>>, wake: &Waker) {
        // SAFETY: the thread is new, and nothing else has said how it takes part.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let (mut keyboards, mut step) = (Vec::new(), STEP);
        let (mut lit, mut fade): (Option<[f32; 3]>, Option<Fade>) = (None, None);
        loop {
            let next = match &fade {
                Some(_) => asked.recv_timeout(step),
                None => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(Some(color)) => {
                    if keyboards.is_empty() {
                        keyboards = look().unwrap_or_default();
                        step = keyboards.iter().map(slowest).fold(STEP, Duration::max);
                        lit = None;
                        let any = Some(!keyboards.is_empty());
                        if std::mem::replace(&mut *found.lock().unwrap(), any) != any {
                            wake();
                        }
                    }
                    let to = [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32);
                    // The first colour has nothing to come from. It is set over and over for as long as a
                    // fade takes all the same: Windows may need a moment to hand the lights over.
                    fade = (!keyboards.is_empty()).then(|| Fade { from: lit.unwrap_or(to), to, began: Instant::now() });
                }
                Ok(None) => {
                    keyboards.clear();
                    fade = None;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let Some(Fade { from, to, began }) = &fade else { continue };
            let part = (began.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0);
            let eased = part * part * (3.0 - 2.0 * part);
            let now: [f32; 3] = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * eased);
            let [r, g, b] = now.map(|level| level.round() as u8);
            // One that was unplugged. The next colour looks for others when none is left.
            keyboards.retain(|keyboard| keyboard.SetColor(Color { A: 255, R: r, G: g, B: b }).is_ok());
            lit = Some(now);
            if part >= 1.0 || keyboards.is_empty() {
                fade = None;
            }
        }
    }

    /// The keyboards whose lights Windows can change.
    fn look() -> Result<Vec<LampArray>> {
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
