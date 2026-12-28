//! The panel that comes with the volume keys on Windows, the lock screen and the
//! keyboard's media keys, through the system's media controls: the port of the
//! Windows app's `media.rs`.

use super::{Key, Keys, Panel, Song};
use rune::raw_window_handle::RawWindowHandle;
use std::cell::Cell;
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::{E_HANDLE, HWND};
use windows::Win32::System::WinRT::{ISystemMediaTransportControlsInterop, RO_INIT_SINGLETHREADED, RoInitialize};
use windows::core::{HSTRING, Ref, Result, factory};

thread_local! {
    /// The controls belong to a window: the one that comes forward when the
    /// song in the panel is pressed.
    static WINDOW: Cell<Option<isize>> = const { Cell::new(None) };
}

pub fn remember(window: &rune::WindowHandle) {
    let handle = window.with_raw_handle(|handle| match handle.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    });
    WINDOW.set(handle.ok().flatten());
}

pub fn handle() -> Option<isize> {
    WINDOW.get()
}

pub struct Controls {
    controls: SystemMediaTransportControls,
    pressed: i64,
    sought: i64,
    length_ms: f64,
}

/// Windows counts time in steps of a hundred nanoseconds.
fn span(ms: f64) -> TimeSpan {
    TimeSpan { Duration: (ms.max(0.0) * 10_000.0) as i64 }
}

impl Controls {
    /// On the thread of the window, which has to be there.
    pub fn join(keys: Keys) -> Result<Controls> {
        let window = WINDOW.get().ok_or(E_HANDLE)?;
        // Nothing where the window has already made its thread one of these.
        // SAFETY: the interface's thread, which lives as long as the app does.
        let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
        let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: the window is Tint's own, and up.
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(window as _)) }?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        // No button of the panel's, but some keyboards have the key. Windows drops it where nobody said that it is taken.
        controls.SetIsStopEnabled(true)?;
        let press = keys.clone();
        let pressed = controls.ButtonPressed(&TypedEventHandler::new(move |_, event: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
            let Some(event) = event.as_ref() else { return Ok(()) };
            match event.Button()? {
                SystemMediaTransportControlsButton::Play => press.press(Key::Play),
                // Some keyboards send Stop for the second press of their play key.
                SystemMediaTransportControlsButton::Pause | SystemMediaTransportControlsButton::Stop => press.press(Key::Pause),
                SystemMediaTransportControlsButton::Next => press.press(Key::Next),
                SystemMediaTransportControlsButton::Previous => press.press(Key::Previous),
                _ => {}
            }
            Ok(())
        }))?;
        let sought = controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(move |_, event: Ref<PlaybackPositionChangeRequestedEventArgs>| {
            if let Some(event) = event.as_ref() {
                keys.press(Key::Seek(event.RequestedPlaybackPosition()?.Duration as f64 / 10_000.0));
            }
            Ok(())
        }))?;
        controls.SetIsEnabled(true)?;
        Ok(Controls { controls, pressed, sought, length_ms: 0.0 })
    }

    fn show(&self, song: &Song) -> Result<()> {
        let display = self.controls.DisplayUpdater()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(&song.title))?;
        music.SetArtist(&HSTRING::from(&song.artists))?;
        music.SetAlbumTitle(&HSTRING::from(&song.album))?;
        // Windows gets the cover itself: no second copy of it in Tint.
        let cover = song.cover.as_ref().map(|address| RandomAccessStreamReference::CreateFromUri(&Uri::CreateUri(&HSTRING::from(address))?)).transpose()?;
        display.SetThumbnail(cover.as_ref())?;
        display.Update()
    }

    fn clear(&self) -> Result<()> {
        let display = self.controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.Update()?;
        self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)
    }

    fn tell(&self, playing: bool, position_ms: f64) -> Result<()> {
        self.controls.SetPlaybackStatus(if playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
        // Of a song whose length isn't known it goes from nought to nought: no line, and not the last song's.
        let line = SystemMediaTransportControlsTimelineProperties::new()?;
        line.SetStartTime(span(0.0))?;
        line.SetEndTime(span(self.length_ms))?;
        line.SetMinSeekTime(span(0.0))?;
        line.SetMaxSeekTime(span(self.length_ms))?;
        line.SetPosition(span(position_ms.min(self.length_ms)))?;
        self.controls.UpdateTimelineProperties(&line)
    }
}

/// A panel that can't be told shows what it had: there is nothing better to do about it.
impl Panel for Controls {
    fn song(&mut self, song: Option<&Song>) {
        self.length_ms = song.map_or(0.0, |song| song.length_ms);
        let _ = song.map_or_else(|| self.clear(), |song| self.show(song));
    }

    fn moved(&mut self, playing: bool, position_ms: f64) {
        let _ = self.tell(playing, position_ms);
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.pressed);
        let _ = self.controls.RemovePlaybackPositionChangeRequested(self.sought);
        let _ = self.clear();
        let _ = self.controls.SetIsEnabled(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Sessions,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, WINDOW_EX_STYLE, WS_POPUP,
    };
    use windows::core::w;

    /// Windows' list tells programs apart and not their windows, so there is one panel at a time.
    static TURN: Mutex<()> = Mutex::new(());

    /// This program in Windows' own list of what plays, which its panel and the lock screen are drawn from.
    fn listed() -> Option<Session> {
        let own = std::env::current_exe().ok()?.file_name()?.to_string_lossy().into_owned();
        let sessions = Sessions::RequestAsync().ok()?.get().ok()?.GetSessions().ok()?;
        sessions.into_iter().find(|session| session.SourceAppUserModelId().is_ok_and(|id| id.to_string_lossy() == own))
    }

    /// The title in that list, and how far its line goes, in ms.
    fn shown() -> Option<(String, f64)> {
        let session = listed()?;
        let title = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?.Title().ok()?.to_string_lossy();
        Some((title, session.GetTimelineProperties().ok()?.EndTime().ok()?.Duration as f64 / 10_000.0))
    }

    /// Windows is told and tells on threads of its own. The window's has its messages seen to meanwhile.
    fn until(what: &str, mut so: impl FnMut() -> bool) {
        let began = Instant::now();
        while !so() {
            assert!(began.elapsed() < Duration::from_secs(5), "never happened: {what}; Windows shows {:?}", shown());
            let mut message = MSG::default();
            // SAFETY: this thread's own messages, of the one window it has.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&message) };
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Tint's part of the panel with a song of four minutes in it, for a window of this thread's that is never shown.
    fn with_a_song(then: impl FnOnce(&mut Controls, &Receiver<Key>)) {
        let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // SAFETY: the window is gone before the thread is.
        let window = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Tint"), WS_POPUP, 0, 0, 10, 10, None, None, None, None) }.unwrap();
        WINDOW.set(Some(window.0 as isize));
        let (sender, pressed) = channel();
        let mut panel = Controls::join(Keys { sender, wake: Arc::new(|| ()) }).unwrap();
        panel.song(Some(&Song { title: "Four minutes".into(), length_ms: 240_000.0, ..Song::default() }));
        panel.moved(true, 60_000.0);
        until("the song is in the panel", || shown() == Some(("Four minutes".into(), 240_000.0)));
        then(&mut panel, &pressed);
        drop(panel);
        unsafe { DestroyWindow(window) }.unwrap();
    }

    /// Some keyboards have a Stop. Windows said that it had handed one on, and none came.
    ///
    /// By hand, with the other one here: `cargo test -p tint-rune windows_panel -- --ignored`.
    #[test]
    #[ignore = "is seen in Windows' own panel, and has the media keys for as long"]
    fn windows_panel_hands_on_a_stop() {
        with_a_song(|_, pressed| {
            assert!(listed().unwrap().TryStopAsync().unwrap().get().unwrap());
            until("a Stop comes as Pause", || pressed.try_recv() == Ok(Key::Pause));
        });
    }

    /// YouTube Music names a song first, and how long it is a while after. Until then the panel drew the line of the last one.
    #[test]
    #[ignore = "is seen in Windows' own panel, and has the media keys for as long"]
    fn windows_panel_keeps_no_line_of_the_last_song() {
        with_a_song(|panel, _| {
            panel.song(Some(&Song { title: "Nobody knows how long".into(), ..Song::default() }));
            panel.moved(true, 1_000.0);
            until("the next song is in the panel, without a line", || shown() == Some(("Nobody knows how long".into(), 0.0)));
        });
    }
}
