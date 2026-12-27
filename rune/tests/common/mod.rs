//! What the tests that press the window share: a backend that only writes down what it is asked, and a click.

use rune::Runtime;
use tint_ui::app::{Backend, Intent, State, Tint};
use tint_ui::player::Clock;

pub const FRAME: f64 = 1.0 / 60.0;

#[derive(Default)]
pub struct Recorder {
    pub log: Vec<Intent>,
    /// Something arrived from outside, to report at the next poll as a real backend does.
    pub changed: bool,
}

impl Backend for Recorder {
    fn send(&mut self, state: &mut State, intent: Intent) {
        match &intent {
            Intent::Volume(level) => state.player.volume = *level,
            Intent::Seek { generation, position_ms } if *generation == state.player.generation => {
                state.player.clock = Clock { position_ms: *position_ms, at: state.now, ..state.player.clock };
            }
            _ => {}
        }
        self.log.push(intent);
    }

    fn poll(&mut self, _state: &mut State) -> bool {
        std::mem::take(&mut self.changed)
    }
}

/// Changes the state the way a backend does: between frames, saying so at the next poll.
pub fn arrive(runtime: &mut Runtime<Tint>, change: impl FnOnce(&mut State)) {
    change(&mut runtime.state);
    runtime.state.backend::<Recorder>().expect("the recorder").changed = true;
    runtime.frame(FRAME);
}

pub fn rect(runtime: &Runtime<Tint>, key: &str) -> [f32; 4] {
    runtime.presented(key).unwrap_or_else(|| panic!("missing {key}")).0
}

pub fn tap(runtime: &mut Runtime<Tint>, key: &str) {
    let [x, y, w, h] = rect(runtime, key);
    runtime.pointer_down(x + w / 2.0, y + h / 2.0);
    runtime.pointer_up(x + w / 2.0, y + h / 2.0);
    runtime.frame(FRAME);
}
