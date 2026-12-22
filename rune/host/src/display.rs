//! How the display Tint's window is on refreshes. Windows draws a window that was woken at once and
//! shows it with the next refresh, so the pictures music moves are asked for by the refresh.

use std::cell::Cell;
use std::ptr::{from_mut, null_mut};
use std::time::{Duration, Instant};
use tint_ui::app::Refresh;
use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

/// Refreshes a second that a display may have. Drivers have said 1, and a refresh every 29 millionths of a second.
const LIKELY: std::ops::RangeInclusive<f64> = 20.0..=600.0;

/// How long the word for a display that isn't the first one stands. It is asked of the driver.
const STANDS: Duration = Duration::from_secs(1);

thread_local! {
    /// The display that was asked about last, the seconds between its refreshes, and when that was.
    static OTHER: Cell<Option<(isize, f64, Instant)>> = const { Cell::new(None) };
}

/// Asked thirty to a few hundred times a second, on the window's thread.
pub fn refresh() -> Refresh {
    // SAFETY: a handle that is no window's any more gets the first display.
    let display = crate::media::window_handle().map_or(0, |window| unsafe { MonitorFromWindow(window as _, MONITOR_DEFAULTTONEAREST) } as isize);
    let mut screen = MONITORINFOEXW::default();
    screen.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: a handle that is none, or no display's any more, gets no answer; the answer is as large as it says.
    let known = display != 0 && unsafe { GetMonitorInfoW(display as _, from_mut(&mut screen).cast()) } != 0;
    let first = !known || screen.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0;
    // What puts the windows together tells of the first display only.
    if first && let Some(refresh) = composed() {
        return refresh;
    }
    if let Some((of, every, asked)) = OTHER.get() && of == display && asked.elapsed() < STANDS {
        return Refresh { every, since: None };
    }
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let name = if known { screen.szDevice.as_ptr() } else { null_mut() };
    // SAFETY: the name ends with a zero and is there for the call, as the answer's room is.
    let told = unsafe { EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut mode) } != 0;
    let hertz = mode.dmDisplayFrequency;
    let every = Refresh::named(if told && LIKELY.contains(&f64::from(hertz)) { hertz } else { 60 });
    OTHER.set(Some((display, every, Instant::now())));
    Refresh { every, since: None }
}

/// By the clock Windows puts the windows together by.
fn composed() -> Option<Refresh> {
    let mut info = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let (mut now, mut second) = (0_i64, 0_i64);
    // SAFETY: each is given room for its answer, and none keeps it.
    let told = unsafe { DwmGetCompositionTimingInfo(null_mut(), &mut info) == 0 && QueryPerformanceCounter(&mut now) != 0 && QueryPerformanceFrequency(&mut second) != 0 };
    let (times, seconds) = (info.rateRefresh.uiNumerator, info.rateRefresh.uiDenominator);
    let rate = f64::from(times) / f64::from(seconds);
    let since = now.wrapping_sub(info.qpcVBlank as i64) as f64 / second as f64;
    (told && LIKELY.contains(&rate) && since.is_finite()).then_some(Refresh { every: 1.0 / rate, since: Some(since) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a display that is on, so it is run by hand: `cargo test -p tint-rune -- --ignored display`.
    #[test]
    #[ignore = "needs a display"]
    fn the_display_refreshes_as_often_as_it_says_and_when() {
        let began = Instant::now();
        let mut answers = Vec::new();
        for _ in 0..200 {
            let asked = Instant::now();
            let refresh = refresh();
            answers.push((asked.duration_since(began).as_secs_f64(), refresh, asked.elapsed()));
            std::thread::sleep(Duration::from_millis(7));
        }
        let (_, Refresh { every, .. }, _) = answers[0];
        let mut took: Vec<_> = answers.iter().map(|(_, _, took)| *took).collect();
        took.sort();
        println!("{:.3} refreshes a second; an answer takes {:?}, the slowest took {:?}", 1.0 / every, took[100], took[199]);
        // Each answer's last refresh is a whole number of them after the last one's. Counted from the first
        // answer's they were 0.65 ms out after a second and a half, for Windows named 59.988 a second where
        // there were 60.016. Nothing in Tint counts that far.
        let last = |(at, refresh, _): &(f64, Refresh, Duration)| Some(at - refresh.since?);
        let mut out: Vec<f64> = answers
            .windows(2)
            .filter_map(|pair| Some((last(&pair[1])? - last(&pair[0])?) / every))
            .map(|refreshes| (refreshes - refreshes.round()).abs() * every * 1e3)
            .collect();
        out.sort_by(f64::total_cmp);
        println!("{} answers say when; the middle one is {:.3} ms out, the worst {:.3}", out.len(), out[out.len() / 2], out[out.len() - 1]);
        assert!(out.len() > 190 && out[out.len() * 9 / 10] < 0.5, "it isn't known when the display refreshes");
    }
}
