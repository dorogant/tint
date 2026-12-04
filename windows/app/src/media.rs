//! The keyboard's media keys and Windows' media overlay (the port of
//! Sources/Floe/Playback/NowPlaying.swift): the song in the flyout that comes
//! with the volume keys and on the lock screen, and play, pause, next, previous
//! and seeking from there back to the player. A gamer's keyboard keys reach Tint
//! this way while a game has the focus. Nothing here runs on a clock: Windows is
//! told when the song, the play state or the position changes, and moves the
//! overlay's progress on by itself.

/// What the overlay shows of the song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artists: String,
    pub album: String,
    pub cover: Option<String>,
    pub length_ms: f64,
}

/// A media key, or a button or the seek bar in the overlay.
// Only Windows' controls send them.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    /// To this many milliseconds into the song.
    Seek(f64),
}

/// Tint's entry in Windows' media controls. Inert until `attach` and on other
/// systems, so the app's tests run anywhere.
#[derive(Default)]
pub struct Media {
    #[cfg(windows)]
    controls: Option<system::Controls>,
    song: Option<Song>,
    /// Playing, and where, as last told.
    state: Option<(bool, f64)>,
}

impl Media {
    /// Joins Windows' media controls through `window`, which must already have
    /// its native window: the controls belong to one. `command` is called on a
    /// thread of Windows', not the interface's.
    pub fn attach(&mut self, window: &slint::Window, command: impl Fn(Command) + Send + Sync + 'static) {
        #[cfg(windows)]
        {
            if self.controls.is_some() {
                return;
            }
            match system::Controls::new(window, command) {
                Ok(controls) => {
                    self.controls = Some(controls);
                    // Whatever arrived before the window existed.
                    let (song, state) = (self.song.take(), self.state.take());
                    self.show_song(song);
                    if let Some((playing, position_ms)) = state {
                        self.show_state(playing, position_ms);
                    }
                }
                Err(error) => crate::journal::note(&format!("media: no media controls: {error}")),
            }
        }
        #[cfg(not(windows))]
        let _ = (window, command);
    }

    /// The song shown, or none: the overlay then goes away.
    pub fn show_song(&mut self, song: Option<Song>) {
        if song == self.song && self.attached() {
            return;
        }
        #[cfg(windows)]
        if let Some(controls) = &self.controls
            && let Err(error) = controls.show_song(song.as_ref())
        {
            crate::journal::note(&format!("media: the song didn't reach Windows: {error}"));
        }
        self.song = song;
        // The timeline belongs to the song; the next state brings it again.
        self.state = None;
    }

    /// Playing or not, `position_ms` into the song.
    pub fn show_state(&mut self, playing: bool, position_ms: f64) {
        // Positions a moment apart while playing say nothing new: Windows moves the bar.
        let same = self.state.is_some_and(|(was, at)| was == playing && (at - position_ms).abs() < 1000.0);
        if same && self.attached() {
            return;
        }
        #[cfg(windows)]
        if let Some(controls) = &self.controls {
            let length_ms = self.song.as_ref().map_or(0.0, |song| song.length_ms);
            if let Err(error) = controls.show_state(self.song.is_some(), playing, position_ms, length_ms) {
                crate::journal::note(&format!("media: the play state didn't reach Windows: {error}"));
            }
        }
        self.state = Some((playing, position_ms));
    }

    fn attached(&self) -> bool {
        #[cfg(windows)]
        return self.controls.is_some();
        #[cfg(not(windows))]
        false
    }
}

#[cfg(windows)]
mod system {
    use std::sync::Arc;

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Storage::Streams::RandomAccessStreamReference;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::{ISystemMediaTransportControlsInterop, RO_INIT_SINGLETHREADED, RoInitialize};
    use windows::core::{Error, HSTRING, Ref, Result};

    use super::{Command, Song};

    pub struct Controls {
        controls: SystemMediaTransportControls,
        pressed: i64,
        seeked: i64,
    }

    /// WinRT's TimeSpan counts 100 ns ticks.
    fn span(ms: f64) -> TimeSpan {
        TimeSpan { Duration: (ms.max(0.0) * 10_000.0) as i64 }
    }

    impl Controls {
        pub fn new(window: &slint::Window, command: impl Fn(Command) + Send + Sync + 'static) -> Result<Controls> {
            let handle = window.window_handle();
            let Ok(RawWindowHandle::Win32(handle)) = handle.window_handle().map(|handle| handle.as_raw()) else {
                return Err(Error::empty());
            };
            // winit has already made this thread a single-threaded apartment for
            // drag and drop; this is a no-op then and only matters if it hasn't.
            // SAFETY: called on the interface's thread, which lives as long as the app.
            let _ = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
            let interop = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
            // SAFETY: the window is ours and alive.
            let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(HWND(handle.hwnd.get() as _)) }?;
            controls.SetIsEnabled(true)?;
            controls.SetIsPlayEnabled(true)?;
            controls.SetIsPauseEnabled(true)?;
            controls.SetIsNextEnabled(true)?;
            controls.SetIsPreviousEnabled(true)?;
            controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            let command = Arc::new(command);
            let on_button = Arc::clone(&command);
            let pressed = controls.ButtonPressed(&TypedEventHandler::new(
                move |_, args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                    let Some(args) = args.as_ref() else { return Ok(()) };
                    let button = args.Button()?;
                    let command = match button {
                        SystemMediaTransportControlsButton::Play => Command::Play,
                        SystemMediaTransportControlsButton::Pause => Command::Pause,
                        SystemMediaTransportControlsButton::Next => Command::Next,
                        SystemMediaTransportControlsButton::Previous => Command::Previous,
                        // Some keyboards send Stop for their play key's second press.
                        SystemMediaTransportControlsButton::Stop => Command::Pause,
                        _ => return Ok(()),
                    };
                    on_button(command);
                    Ok(())
                },
            ))?;
            let seeked = controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
                move |_, args: Ref<PlaybackPositionChangeRequestedEventArgs>| {
                    if let Some(args) = args.as_ref() {
                        let ticks = args.RequestedPlaybackPosition()?.Duration;
                        command(Command::Seek(ticks as f64 / 10_000.0));
                    }
                    Ok(())
                },
            ))?;
            Ok(Controls { controls, pressed, seeked })
        }

        pub fn show_song(&self, song: Option<&Song>) -> Result<()> {
            let display = self.controls.DisplayUpdater()?;
            let Some(song) = song else {
                display.ClearAll()?;
                display.Update()?;
                return self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed);
            };
            display.SetType(MediaPlaybackType::Music)?;
            let music = display.MusicProperties()?;
            music.SetTitle(&HSTRING::from(song.title.as_str()))?;
            music.SetArtist(&HSTRING::from(song.artists.as_str()))?;
            music.SetAlbumTitle(&HSTRING::from(song.album.as_str()))?;
            // Windows fetches the cover itself: no second copy of it in Tint.
            match &song.cover {
                Some(url) => display.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&Uri::CreateUri(&HSTRING::from(url.as_str()))?)?)?,
                None => display.SetThumbnail(None)?,
            }
            display.Update()
        }

        pub fn show_state(&self, has_song: bool, playing: bool, position_ms: f64, length_ms: f64) -> Result<()> {
            let status = match (has_song, playing) {
                (false, _) => MediaPlaybackStatus::Closed,
                (true, true) => MediaPlaybackStatus::Playing,
                (true, false) => MediaPlaybackStatus::Paused,
            };
            self.controls.SetPlaybackStatus(status)?;
            if !has_song || length_ms <= 0.0 {
                return Ok(());
            }
            let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
            timeline.SetStartTime(span(0.0))?;
            timeline.SetEndTime(span(length_ms))?;
            timeline.SetMinSeekTime(span(0.0))?;
            timeline.SetMaxSeekTime(span(length_ms))?;
            timeline.SetPosition(span(position_ms.min(length_ms)))?;
            self.controls.UpdateTimelineProperties(&timeline)
        }
    }

    impl Drop for Controls {
        fn drop(&mut self) {
            let _ = self.controls.RemoveButtonPressed(self.pressed);
            let _ = self.controls.RemovePlaybackPositionChangeRequested(self.seeked);
            let _ = self.controls.SetIsEnabled(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_what_arrives_before_the_window_exists() {
        let mut media = Media::default();
        let song = Song { title: "Paper Lanterns".into(), length_ms: 200_000.0, ..Song::default() };
        media.show_song(Some(song.clone()));
        media.show_state(true, 1_000.0);
        assert_eq!(media.song.as_ref(), Some(&song));
        assert_eq!(media.state, Some((true, 1_000.0)));
        // A new song forgets the old one's position.
        media.show_song(None);
        assert_eq!(media.state, None);
    }
}
