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
        if self.length_ms <= 0.0 {
            return Ok(());
        }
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
