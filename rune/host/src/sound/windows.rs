//! Windows' process loopback (`tint_audio::Tap`): it hears a process and those
//! it started. It can't keep them quiet as the Mac's tap does. For the equalizer
//! they are turned down instead (`equalizer`).

#[cfg(test)]
mod by_hand;
mod equalizer;

use super::{Desk, Filter, Hush, Output, Reader, Refused, Ring, Tap};
use std::any::Any;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Once};
use tint_audio::Feed;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoIncrementMTAUsage};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{Interface, PWSTR, Result};

#[derive(Default)]
pub struct Windows {
    page: Arc<Hush>,
}

impl Desk for Windows {
    fn tap(&self, process: u32, feed: &Arc<Feed>, taken: Option<&Arc<Ring>>) -> std::result::Result<Box<dyn Tap>, Refused> {
        com();
        let Some(ring) = taken else {
            return tint_audio::Tap::start(process, feed.clone()).map(|tap| Box::new(tap) as Box<dyn Tap>).map_err(|_| Refused::Failed);
        };
        if !equalizer::plays(process) {
            return Err(Refused::NotYet);
        }
        let page = self.page.is(process).then(|| self.page.clone());
        let taken = equalizer::Taken::new(process, page, rate(), feed.clone(), ring.clone());
        taken.map(|taken| Box::new(taken) as Box<dyn Tap>).ok_or(Refused::Failed)
    }

    fn takes_over(&self) -> bool {
        true
    }

    fn hush(&self) -> Option<Arc<Hush>> {
        Some(self.page.clone())
    }

    fn mend(&self, process: u32) -> bool {
        let ours = !self.page.is(process);
        if ours {
            com();
            equalizer::mend(process);
        }
        ours
    }

    fn play(&self, sound: Reader, filter: Filter, rate: f64) -> Option<Box<dyn Any>> {
        equalizer::Speaker::start(sound, filter, rate as u32).map(|speaker| Box::new(speaker) as Box<dyn Any>)
    }

    /// The usual output and the rate it runs at.
    fn place(&self) -> u64 {
        com();
        let mut place = DefaultHasher::new();
        (output().map(|output| output.id), rate()).hash(&mut place);
        place.finish()
    }

    fn output(&self) -> Option<Output> {
        com();
        output()
    }

    fn spotify(&self) -> Option<u32> {
        com();
        spotify().ok().flatten()
    }
}

/// Keeps COM ready for every thread that hasn't set it up for itself, as the sound's own haven't.
fn com() {
    static COM: Once = Once::new();
    // SAFETY: asks nothing of the caller. Nothing ever takes it back.
    COM.call_once(|| _ = unsafe { CoIncrementMTAUsage() });
}

/// The output that music goes to unless it is told otherwise.
fn usual() -> Result<IMMDevice> {
    // SAFETY: plain calls to objects that are kept for as long as they are used.
    unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)?.GetDefaultAudioEndpoint(eRender, eMultimedia) }
}

fn output() -> Option<Output> {
    let device = wasapi::DeviceEnumerator::new().ok()?.get_default_device_for_role(wasapi::Direction::Render, wasapi::Role::Multimedia).ok()?;
    Some(Output { id: device.get_id().ok()?, name: device.get_friendlyname().ok()? })
}

/// Frames a second the usual output is mixed at. One that Tint can't bring to the analysis' own is
/// left to Windows to convert.
fn rate() -> u32 {
    const COMMON: u32 = 48_000;
    let mixed = || wasapi::DeviceEnumerator::new()?.get_default_device(wasapi::Direction::Render)?.get_iaudioclient()?.get_mixformat();
    let rate = mixed().map_or(COMMON, |format| format.get_samplespersec());
    if rate <= 96_000 && tint_audio::resample::Resampler::new(rate).is_some() { rate } else { COMMON }
}

impl Tap for tint_audio::Tap {
    fn rate(&self) -> f64 {
        f64::from(self.sample_rate())
    }

    fn heard(&self) -> u64 {
        self.sounding_deliveries()
    }

    fn runs(&self) -> bool {
        self.is_running()
    }
}

/// Spotify's own app, while it plays on any of this computer's outputs. The usual one is looked
/// at first: Windows can send a single app to another.
fn spotify() -> Result<Option<u32>> {
    // SAFETY: plain calls to objects that are kept for as long as they are used.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let usual = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).ok();
        let all = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let rest = (0..all.GetCount()?).filter_map(|index| all.Item(index).ok());
        Ok(usual.into_iter().chain(rest).find_map(|device| spotify_on(&device).ok().flatten()))
    }
}

/// The one of Spotify's processes that plays on `device`. An app that rests keeps its session
/// there, which isn't active then.
fn spotify_on(device: &IMMDevice) -> Result<Option<u32>> {
    // SAFETY: as above.
    unsafe {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        Ok((0..sessions.GetCount()?).find_map(|index| {
            let session: IAudioSessionControl2 = sessions.GetSession(index).ok()?.cast().ok()?;
            let process = session.GetProcessId().ok()?;
            let plays = session.GetState().ok()? == AudioSessionStateActive && is_spotify(&program(process)?);
            plays.then_some(process)
        }))
    }
}

/// The file a process was started from.
fn program(process: u32) -> Option<String> {
    let mut name = [0u16; 1024];
    let mut length = name.len() as u32;
    // SAFETY: Windows writes no more than `length` characters, and the handle is closed once.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let asked = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length);
        _ = CloseHandle(handle);
        asked.ok()?;
    }
    Some(String::from_utf16_lossy(&name[..length as usize]))
}

/// The one from Spotify's site and the one from Microsoft's store are both called this.
fn is_spotify(program: &str) -> bool {
    program.rsplit('\\').next().is_some_and(|file| file.eq_ignore_ascii_case("Spotify.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotifys_app_is_known_by_its_file_and_never_taken_for_soloist() {
        for app in [r"C:\Users\Somebody\AppData\Roaming\Spotify\Spotify.exe", r"C:\Program Files\WindowsApps\SpotifyAB\spotify.exe"] {
            assert!(is_spotify(app), "{app}");
        }
        for other in [r"C:\Spotify.exe\game.exe", r"C:\Spotify\soloist.exe", r"C:\NotSpotify.exe", ""] {
            assert!(!is_spotify(other), "{other}");
        }
    }

    /// The question itself, whatever plays on the machine that runs this: this program's file is
    /// found, and one that isn't there has none.
    #[test]
    fn a_process_is_asked_for_its_file() {
        let own = program(std::process::id()).expect("this program's own file");
        assert_eq!(std::path::Path::new(&own).file_name(), std::env::current_exe().unwrap().file_name());
        assert_eq!(program(0), None);
    }
}
