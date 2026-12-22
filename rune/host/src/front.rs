//! Whether Tint is the program in front, and which way the system scrolls: two things that
//! only the system knows and Rune doesn't say.
//!
//! Rune says when the window gets the keyboard and when it loses it, and most of the time
//! that is the same thing. A web page inside the window has the keyboard to itself on
//! Windows, though, and a menu or a file panel has it on the Mac, with Tint in front all
//! along. So the system is asked too, whenever the window is polled. It answers from what it
//! has told the process already, in well under a microsecond.

/// False off the main thread, where the Mac can't be asked, and on other systems.
pub fn leads() -> bool {
    system::leads()
}

/// `Tint::scrolls_along`. It is asked once: who changes this does so once in a computer's life.
pub fn scrolls_along() -> bool {
    system::scrolls_along()
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSUserDefaults, ns_string};

    pub fn leads() -> bool {
        MainThreadMarker::new().is_some_and(|main| NSApplication::sharedApplication(main).isActive())
    }

    pub fn scrolls_along() -> bool {
        let (settings, name) = (NSUserDefaults::standardUserDefaults(), ns_string!("com.apple.swipescrolldirection"));
        // It is on, and written down nowhere, until somebody has changed it.
        settings.objectForKey(name).is_none() || settings.boolForKey(name)
    }
}

#[cfg(windows)]
mod system {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    pub fn leads() -> bool {
        let mut owner = 0;
        // SAFETY: asks who is in front and whose that window is. There may be none, which the
        // second call answers by leaving `owner` alone.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut owner)) };
        owner == std::process::id()
    }

    /// A trackpad there can be told to. Its driver turns the wheel round then, which nobody is told of.
    pub fn scrolls_along() -> bool {
        false
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    pub fn leads() -> bool {
        false
    }

    pub fn scrolls_along() -> bool {
        false
    }
}
