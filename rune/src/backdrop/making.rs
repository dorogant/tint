//! Makes a kind's shaders where the window doesn't have to wait for them.
//!
//! The first time a computer sees Highway's they take a third of a second on an M3,
//! and where Direct3D compiles them they can take seconds. So each kind is made on a
//! thread of its own, one at a time, and the stage looks once a frame whether it is
//! through. A thread for each also means that whatever Metal hands over for the
//! length of a pool goes with the thread that asked for it. The playhead's designs
//! (`playhead`) are made the same way, and what a window doesn't open with (`fx`).

use super::gpu::{self, Card, Gone};
use super::{Backdrop, MERCURY, PORTED, mercury, ported};
use rune::compose::DeviceKey;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{Builder, JoinHandle};
use std::time::Instant;

/// What draws one kind.
pub(super) enum Painter {
    Mercury(Box<mercury::Renderer>),
    Ported(Box<ported::Painter>),
}

/// Makes a kind's painter, or gives up before it has begun on its shaders if the last argument says that nobody waits.
pub(super) type Make = fn(&Card, usize, Gone<'_>) -> Option<Painter>;

/// `None` as well for a kind this device can't draw.
pub(super) fn painter(card: &Card, kind: usize, gone: Gone<'_>) -> Option<Painter> {
    let name = Backdrop::ALL.into_iter().find(|backdrop| backdrop.live() == Some(kind)).map_or("a background", Backdrop::name);
    gpu::sound(&card.device, name, || match kind {
        MERCURY => mercury::Renderer::new(&card.device, card.cache.as_ref(), gone).map(|renderer| Painter::Mercury(Box::new(renderer))),
        _ => ported::Painter::new(card, PORTED[kind - 1], gone).map(|painter| Painter::Ported(Box::new(painter))),
    })
}

/// One kind on its way, or one of anything else that takes shaders.
pub(crate) struct Making<T> {
    pub kind: usize,
    pub key: DeviceKey,
    gone: Arc<AtomicBool>,
    thread: Option<JoinHandle<Option<T>>>,
    began: Instant,
    /// Seconds the window's own clock has gone on by since.
    waited: f32,
}

impl<T: Send + 'static> Making<T> {
    /// How far that clock may be ahead of the real one before it is no window's, in seconds.
    const AHEAD: f32 = 0.1;

    /// `None` when there is no thread to be had.
    pub fn start(card: Card, kind: usize, make: impl FnOnce(&Card, Gone<'_>) -> Option<T> + Send + 'static) -> Option<Making<T>> {
        let gone = Arc::new(AtomicBool::new(false));
        let (key, told) = (card.fit.device, gone.clone());
        let work = move || make(&card, &|| told.load(Ordering::Relaxed));
        let thread = Builder::new().name("tint-backdrop".into()).spawn(work).ok()?;
        Some(Making { kind, key, gone, thread: Some(thread), began: Instant::now(), waited: 0.0 })
    }

    /// Whether to `take` it, asked once a frame. A picture for a file, and a test, draw their
    /// frames faster than time passes: those wait for it, and show what a window would by then.
    pub fn is_through(&mut self, dt: f32) -> bool {
        self.waited += dt;
        self.is_finished() || self.waited > self.began.elapsed().as_secs_f32() + Self::AHEAD
    }

    /// Nobody waits for it any more. It ends with the shader it is at.
    pub fn let_go(&self) {
        self.gone.store(true, Ordering::Relaxed);
    }

    pub fn is_let_go(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// What came of it: nothing for a kind that can't be drawn here, that was let go, or whose making panicked.
    pub fn take(mut self) -> Option<T> {
        self.thread.take()?.join().ok().flatten()
    }
}

impl<T> Drop for Making<T> {
    /// Waits for the thread. What it holds keeps its device, and Direct3D gives no new device while a
    /// removed one is kept; and a program that ends must not leave a thread in the driver behind.
    fn drop(&mut self) {
        self.gone.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}
