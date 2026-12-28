//! Spotify while YouTube Music has the sound. One of the two plays at a time, the
//! one last started (`FloeCore.take` on the Mac). The account, its pages and the
//! engine go on underneath; what played stops, and the bar is left alone until the
//! sound is Spotify's again.

use super::*;

/// For how long, in seconds, something the engine starts may be a start that was on
/// its way when the other service took over. That one is stopped as well. A later one
/// was made on purpose, from a phone or another Spotify app.
const LATE: f64 = 3.0;

pub(super) struct Aside {
    /// When it began, or when the engine last came up, on the app clock.
    since: f64,
    connected: bool,
    called: bool,
    /// The engine plays, and until then nobody knows whether it is this computer that is heard.
    pub(super) unsure: Option<f64>,
}

impl Aside {
    pub(super) fn since(now: f64) -> Aside {
        Aside { since: now, connected: false, called: false, unsure: None }
    }
}

impl Session {
    /// The other service has the sound. `state.player` is still what Spotify played.
    pub fn step_aside(&mut self, state: &State) {
        if self.aside.is_some() {
            return;
        }
        self.held = None;
        self.early = None;
        self.waiting = None;
        self.picked = None;
        let mut aside = Aside::since(state.now);
        // One that is being woken gets its pause after that.
        let device = self.device.as_ref().or(self.last.as_ref().filter(|_| self.asleep));
        match (&mut self.here, device) {
            (Some(here), _) if self.playing_here => {
                here.pause(state.now);
                aside.connected = here.player().state().is_connected();
            }
            (_, Some(device)) if matches!(state.player.transport.playback, Playback::Playing | Playback::Loading) => {
                let pause = Job::Control(device.clone(), Control::Pause);
                self.commanded();
                self.worker.send(pause);
            }
            _ => {}
        }
        // A look on its way is at a player that isn't shown.
        self.ticket += 1;
        self.aside = Some(aside);
    }

    /// The sound is Spotify's again. `state.player` has been cleared for it.
    pub fn come_back(&mut self, state: &mut State) {
        if self.aside.take().is_none() {
            return;
        }
        self.next_read = state.now;
        self.seen = Seen::of(state);
        if let Some(here) = self.here.as_mut().filter(|_| self.playing_here) {
            here.stand_back();
            if here.is_elsewhere() {
                // A phone that plays has a volume of its own.
                here.show(state);
            } else {
                // There is one volume, whoever plays, and it may have been moved
                // meanwhile. Sending it shows all the rest of the player as well.
                here.send(state, Intent::Volume(state.settings.volume));
            }
        }
    }

    /// Spotify starts while the other service still has the sound.
    pub(super) fn take_back(&mut self, state: &mut State) {
        if self.aside.is_some() {
            state.player.clear();
            self.come_back(state);
        }
    }

    /// Whether Spotify is to have the sound the other service has: it was started from
    /// elsewhere, or has taken it back already.
    pub fn called(&self) -> bool {
        self.aside.as_ref().is_none_or(|aside| aside.called)
    }

    /// Follows the engine without showing any of it. True when it moved something a view reads.
    pub(super) fn overhear(&mut self, state: &mut State) -> bool {
        let (Some(aside), Some(here)) = (&mut self.aside, &mut self.here) else { return false };
        let told = here.player().state();
        // What a phone plays by itself is no start here.
        let (connected, playing, loading) = (told.is_connected(), told.is_playing && !here.is_elsewhere(), told.is_loading);
        if connected || told.has_connected {
            self.playing_here = true;
            self.device = None;
            state.connect.remote = false;
        }
        if connected && !aside.connected {
            aside.since = state.now;
            if loading {
                // It was lost while it played, and takes up the song it was at.
                here.pause(state.now);
            }
        }
        aside.connected = connected;
        aside.unsure = here.unsure_until(state.now).filter(|_| playing);
        if playing && aside.unsure.is_none() {
            if state.now - aside.since < LATE { here.pause(state.now) } else { aside.called = true }
        }
        // Turned from a phone, this computer's volume is the other service's too.
        let Some(volume) = here.moved_volume() else { return false };
        (state.player.volume, state.settings.volume) = (volume, volume);
        true
    }
}
