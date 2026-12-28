//! The site in WebView2, the web view Windows has from Microsoft's browser. Most
//! computers have it and some don't. All of it is on the window's own thread, where
//! WebView2 calls back, one call after another; what it calls either leaves word on
//! the `Line` or looks after the web view itself.
//!
//! It comes in steps, a browser and then a web view in it, and nothing here waits
//! for them: the window goes on drawing meanwhile.

use super::address::{self, Destination};
use super::{Event, FULL_SCREEN, Line, Page, Place, SCRIPT};
use rune::NativeView;
use rune::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use std::{fs, ptr, thread};
use url::Url;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler, ClearBrowsingDataCompletedHandler, ContentLoadingEventHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, DownloadStartingEventHandler,
    HistoryChangedEventHandler, MoveFocusRequestedEventHandler, NavigationStartingEventHandler, NewWindowRequestedEventHandler, ProcessFailedEventHandler,
    ScriptDialogOpeningEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{COLORREF, E_POINTER, ERROR_FILE_NOT_FOUND, ERROR_PRODUCT_UNINSTALLED, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{DC_BRUSH, FillRect, GetStockObject, HBRUSH, HDC, SetDCBrushColor};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_1, VK_2, VK_3, VK_4, VK_BROWSER_BACK, VK_CONTROL, VK_F, VK_F11, VK_LEFT, VK_MENU, VK_OEM_4, VK_OEM_COMMA, VK_R, VK_S,
    VK_SHIFT, VK_U,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetClientRect, WM_ERASEBKGND, WM_MOVE, WM_NCDESTROY, WM_SETFOCUS, WM_SIZE};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, Result, w};

/// The site's page, asked for from the address it is to begin with as soon as the place for it is in the window.
pub fn make(place: Place) -> Option<Box<dyn Page>> {
    Some(Box::new(Web::new(place)?))
}

/// The page as the window has it. What WebView2 calls back into finds the same
/// `Inner`, and only for as long as this holds it.
pub struct Web(Rc<Inner>);

struct Inner {
    slot: NativeView,
    /// Where the site keeps what it keeps.
    folder: PathBuf,
    line: Arc<Line>,
    /// Where the page was last sent, for a web view that isn't there yet or has to be made again. Once
    /// the site has come, that is the site.
    address: RefCell<String>,
    life: RefCell<Life>,
    /// The window the web view fills and the one around it all, while `listen` hears both.
    heard: Cell<Option<(HWND, HWND)>>,
    /// Whether the web view draws, which it does until it is told not to.
    drawn: Cell<bool>,
    /// How many times as large as by itself the page is drawn.
    zoom: Cell<f64>,
    /// The browser has ended under the web view, which answers nothing from then on.
    ended: Cell<bool>,
    /// Signed out: the page gives way to an empty one while all the site has kept is removed.
    leaving: Cell<bool>,
}

enum Life {
    /// Until its place is in the window. The place waits for that under a window
    /// nobody sees, and a web view made there never shows, wherever it is put later.
    Waiting,
    Making,
    Here(ICoreWebView2Controller, ICoreWebView2),
    /// It couldn't be made. `reload` tries again.
    Gone,
}

/// The empty window Rune keeps for the web view.
fn window(slot: &NativeView) -> Option<HWND> {
    match slot.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// What WebView2 writes to the place it is given.
fn ask<T: Default>(write: impl FnOnce(*mut T) -> Result<()>) -> Result<T> {
    let mut value = T::default();
    write(&mut value)?;
    Ok(value)
}

/// The same for words, which are the caller's to let go of.
fn words(write: impl FnOnce(*mut PWSTR) -> Result<()>) -> Result<String> {
    ask(write).map(take_pwstr)
}

/// The address of the page that is showing.
fn source(view: &ICoreWebView2) -> Result<String> {
    // SAFETY: as in `begin`.
    words(|to| unsafe { view.Source(to) })
}

/// The page that shows is the site's own.
fn on_the_site(view: &ICoreWebView2) -> bool {
    source(view).is_ok_and(|url| address::is_player(&url))
}

/// What shows wherever a page paints nothing itself. The site is black, and a web view's own
/// white would be a flash before it. Google's forms count on that white: the one about cookies,
/// which comes before the site the first time, is black on it and can't be read on black.
fn ground(host: &str) -> COREWEBVIEW2_COLOR {
    let light = if host.is_empty() || host == address::PLAYER { 3 } else { 255 };
    COREWEBVIEW2_COLOR { A: 255, R: light, G: light, B: light }
}

/// Removes what the site has kept, where no web view is left to do it. The browser
/// lets go of its files a moment after its last page, so it is tried for a while.
fn remove(folder: PathBuf, line: Arc<Line>) {
    thread::spawn(move || {
        for _ in 0..40 {
            if fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        line.say(Event::Cleared);
    });
}

/// Has a method of `Inner` answer an event of WebView2's for as long as there is a
/// page. What a method fails at ends there: the page goes on, and there is nobody to tell.
macro_rules! on {
    ($from:expr, $add:ident, $handler:ident, $inner:expr, $answer:ident) => {{
        let inner = Rc::downgrade($inner);
        let handler = $handler::create(Box::new(move |from, what| {
            if let (Some(inner), Some(from), Some(what)) = (inner.upgrade(), from, what) {
                let _ = inner.$answer(&from, &what);
            }
            Ok(())
        }));
        // The number is for taking one back. Closing the web view takes them all.
        $from.$add(&handler, &mut 0)?;
    }};
}

impl Inner {
    fn here(&self) -> Option<(ICoreWebView2Controller, ICoreWebView2)> {
        match &*self.life.borrow() {
            Life::Here(controller, view) => Some((controller.clone(), view.clone())),
            _ => None,
        }
    }

    // MARK: Coming and going

    /// Asks for a browser that keeps the site's things in this folder.
    fn begin(self: &Rc<Self>) {
        self.life.replace(Life::Making);
        let inner = Rc::downgrade(self);
        let there = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |asked, browser| {
            if let Some(inner) = inner.upgrade() {
                inner.told(asked.and_then(|()| inner.enter(&browser.ok_or(E_POINTER)?)));
            }
            Ok(())
        }));
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: on the thread that has the window and all of WebView2's objects,
        // which `Rc` keeps them to. What is handed over is counted or is copied.
        let begun = unsafe {
            // As on the Mac, where a page needs no press to play: Tint's bar presses by a script.
            // The system's media keys are Tint's to answer (`media`). The browser would as well,
            // and also for a song that is paused while Spotify plays.
            options.set_additional_browser_arguments("--autoplay-policy=no-user-gesture-required --disable-features=HardwareMediaKeyHandling".to_owned());
            let options = ICoreWebView2EnvironmentOptions::from(options);
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &HSTRING::from(self.folder.as_path()), &options, &there)
        };
        self.told(begun);
    }

    /// Asks the browser for a web view in the window.
    fn enter(self: &Rc<Self>, browser: &ICoreWebView2Environment) -> Result<()> {
        let inner = Rc::downgrade(self);
        let there = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |asked, controller| {
            match (inner.upgrade(), controller) {
                (Some(inner), controller) => inner.told(asked.and_then(|()| inner.settle(controller.ok_or(E_POINTER)?))),
                // The page was closed before it had come.
                // SAFETY: as in `begin`, here and in all that follows.
                (None, Some(controller)) => drop(unsafe { controller.Close() }),
                (None, None) => {}
            }
            Ok(())
        }));
        unsafe { browser.CreateCoreWebView2Controller(window(&self.slot).ok_or(E_POINTER)?, &there) }
    }

    /// The web view is there, with nothing in it yet.
    fn settle(self: &Rc<Self>, controller: ICoreWebView2Controller) -> Result<()> {
        let view = unsafe { controller.CoreWebView2()? };
        self.life.replace(Life::Here(controller.clone(), view.clone()));
        self.drawn.set(true);
        self.ended.set(false);
        self.listen_in();
        self.fit()?;
        self.enlarge()?;
        self.stand_on("");
        unsafe {
            let settings = view.Settings()?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetIsZoomControlEnabled(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            // They come to `questioned` instead.
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
                // A browser's: Ctrl+F for a search in the page, Ctrl+P, F5. Those for text stay.
                settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
            }
            on!(view, add_NavigationStarting, NavigationStartingEventHandler, self, asked);
            on!(view, add_NewWindowRequested, NewWindowRequestedEventHandler, self, opened);
            on!(view, add_ContentLoading, ContentLoadingEventHandler, self, arrived);
            on!(view, add_WebMessageReceived, WebMessageReceivedEventHandler, self, said);
            on!(view, add_ScriptDialogOpening, ScriptDialogOpeningEventHandler, self, questioned);
            on!(view, add_ProcessFailed, ProcessFailedEventHandler, self, failed);
            on!(controller, add_AcceleratorKeyPressed, AcceleratorKeyPressedEventHandler, self, pressed);
            on!(controller, add_MoveFocusRequested, MoveFocusRequestedEventHandler, self, tabbed_out);
            if let Ok(view) = view.cast::<ICoreWebView2_4>() {
                on!(view, add_DownloadStarting, DownloadStartingEventHandler, self, download);
            }
            // The one event that comes with nothing to say, so `on` wouldn't pass it on. It counts Google's pages
            // from before a sign-in as well, so of the site's own it is the script that tells.
            let line = self.line.clone();
            let history = HistoryChangedEventHandler::create(Box::new(move |view, _| {
                if let Some(Ok(can)) = view.filter(|view| !on_the_site(view)).map(|view| ask(|to| view.CanGoBack(to))) {
                    line.say(Event::CanGoBack(can.as_bool()));
                }
                Ok(())
            }));
            view.add_HistoryChanged(&history, &mut 0)?;
            // It is in the pages asked for once it has been taken in, and in none before.
            let inner = Rc::downgrade(self);
            let ready = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |added, _| {
                if let Some(inner) = inner.upgrade() {
                    inner.told(added.and_then(|()| inner.go()));
                }
                Ok(())
            }));
            view.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(SCRIPT), &ready)
        }
    }

    fn go(&self) -> Result<()> {
        let Some((_, view)) = self.here() else { return Ok(()) };
        let address = HSTRING::from(self.address.borrow().as_str());
        unsafe { view.Navigate(&address) }
    }

    /// Has a web view made again after the browser has ended or none could be made. It goes to its address then.
    fn revive(&self) {
        if self.ended.take() {
            self.close();
        }
        if matches!(*self.life.borrow(), Life::Gone) {
            self.life.replace(Life::Waiting);
            // It begins at the next poll, and nothing else asks for one.
            (self.line.wake)();
        }
    }

    /// How a step on the way to the page went. One that failed was the last.
    fn told(&self, step: Result<()>) {
        let Err(error) = step else { return };
        self.close();
        let missing = [ERROR_FILE_NOT_FOUND, ERROR_PRODUCT_UNINSTALLED].map(|none| none.to_hresult()).contains(&error.code());
        self.line.say(if missing { Event::Missing } else { Event::Failed });
    }

    /// Ends the page and its sound, and hears no more of it.
    fn close(&self) {
        if let Some((within, around)) = self.heard.take() {
            for window in [within, around] {
                // Nothing is there to be taken off a window that has gone by itself.
                let _ = unsafe { RemoveWindowSubclass(window, Some(listen), LISTENER) };
            }
        }
        if let Life::Here(controller, _) = self.life.replace(Life::Gone) {
            let _ = unsafe { controller.Close() };
        }
    }

    // MARK: Its place in the window

    fn listen_in(&self) {
        let Some(within) = window(&self.slot) else { return };
        let around = unsafe { GetAncestor(within, GA_ROOT) };
        self.heard.set(Some((within, around)));
        for window in [within, around] {
            // SAFETY: both are this thread's. `close` takes `listen` off them before `self` goes.
            let _ = unsafe { SetWindowSubclass(window, Some(listen), LISTENER, ptr::from_ref(self) as usize) };
        }
    }

    /// The whole of its place. Rune sizes the window in there, and WebView2 has to hear of it as well.
    fn fit(&self) -> Result<()> {
        let (Some((controller, _)), Some((within, _))) = (self.here(), self.heard.get()) else { return Ok(()) };
        let mut room = RECT::default();
        unsafe {
            GetClientRect(within, &mut room)?;
            controller.SetBounds(room)
        }
    }

    /// The web view keeps it for every page after this one as well.
    fn enlarge(&self) -> Result<()> {
        let Some((controller, _)) = self.here() else { return Ok(()) };
        unsafe { controller.SetZoomFactor(self.zoom.get()) }
    }

    /// Gives a page of this host what it is to be seen on. None of it may have been painted yet.
    fn stand_on(&self, host: &str) {
        if let Some(Ok(controller)) = self.here().map(|(controller, _)| controller.cast::<ICoreWebView2Controller2>()) {
            let _ = unsafe { controller.SetDefaultBackgroundColor(ground(host)) };
        }
    }

    // MARK: What the page does

    /// The page is to give way to another. What a page puts inside itself doesn't ask here.
    fn asked(&self, view: &ICoreWebView2, going: &ICoreWebView2NavigationStartingEventArgs) -> Result<()> {
        if self.leaving.get() {
            return Ok(());
        }
        unsafe {
            // Nowhere, until it has turned out to be allowed, whatever goes wrong on the way.
            going.SetCancel(true)?;
            let url = words(|to| going.Uri(to))?;
            let sent_on = ask(|to| going.IsRedirected(to))?.as_bool();
            let kind = going.cast::<ICoreWebView2NavigationStartingEventArgs3>().and_then(|going| ask(|to| going.NavigationKind(to))).unwrap_or(COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT);
            // A mouse's own button for Back asks nobody. Once somebody has signed in, Google's pages stand before the
            // site's first one, and back to them the song would end.
            if kind == COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD && on_the_site(view) && !address::is_player(&url) {
                return Ok(());
            }
            // Back and Reload are the listener's doing as well, and neither is a link.
            let pressed = !sent_on && kind == COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT && ask(|to| going.IsUserInitiated(to))?.as_bool();
            let to = if pressed { address::pressed(&url, on_the_site(view)) } else { address::destination(&url, false) };
            match to {
                Destination::Here => going.SetCancel(false)?,
                Destination::Browser => self.line.say(Event::Outside(url)),
                // It had set out for a page that may show, and none will.
                Destination::Nowhere if sent_on => self.line.say(Event::Failed),
                Destination::Nowhere => {}
            }
        }
        Ok(())
    }

    /// The page asks for a window of its own.
    fn opened(&self, view: &ICoreWebView2, asked: &ICoreWebView2NewWindowRequestedEventArgs) -> Result<()> {
        unsafe {
            // First, or WebView2 opens one.
            asked.SetHandled(true)?;
            let url = words(|to| asked.Uri(to))?;
            if !ask(|to| asked.IsUserInitiated(to))?.as_bool() {
                return Ok(());
            }
            match address::destination(&url, true) {
                // A link that asks for one gets the one there is.
                Destination::Here => view.Navigate(&HSTRING::from(url))?,
                Destination::Browser => self.line.say(Event::Outside(url)),
                Destination::Nowhere => {}
            }
        }
        Ok(())
    }

    /// Another page has taken the place of the last one. None of it has run yet.
    fn arrived(&self, view: &ICoreWebView2, page: &ICoreWebView2ContentLoadingEventArgs) -> Result<()> {
        // The browser's own page about an error stands where the site's was, which is gone.
        if unsafe { ask(|to| page.IsErrorPage(to)) }?.as_bool() {
            self.line.say(Event::Died);
            return Ok(());
        }
        let host = Url::parse(&source(view)?).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
        self.stand_on(&host);
        let site = host == address::PLAYER;
        if site {
            self.address.replace(address::HOME.to_owned());
        }
        self.line.say(Event::Arrived(host));
        if site {
            // Until the script says otherwise.
            self.line.say(Event::CanGoBack(false));
        }
        Ok(())
    }

    /// The script's words, if they are the script's: only the page itself is heard
    /// here, and it has to be the site's. WebView2 has no world of its own for a
    /// script, so the site could say the same things. `report` takes nothing on trust.
    fn said(&self, _: &ICoreWebView2, message: &ICoreWebView2WebMessageReceivedEventArgs) -> Result<()> {
        unsafe {
            if address::is_player(&words(|to| message.Source(to))?) {
                self.line.say(Event::Said(words(|to| message.TryGetWebMessageAsString(to))?));
            }
        }
        Ok(())
    }

    /// A dialog of the page's, which is none of Tint's and isn't shown, as on the Mac. The site asks whether it may be
    /// left for as long as a song plays: Tint would wait for a page that is never sent for, and for good once
    /// the answer is no. It may be left.
    fn questioned(&self, _: &ICoreWebView2, dialog: &ICoreWebView2ScriptDialogOpeningEventArgs) -> Result<()> {
        unsafe {
            if ask(|to| dialog.Kind(to))? == COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD {
                dialog.Accept()?;
            }
        }
        Ok(())
    }

    /// One of the browser's processes has ended or hangs. It starts most of them again by itself.
    fn failed(&self, _: &ICoreWebView2, what: &ICoreWebView2ProcessFailedEventArgs) -> Result<()> {
        let kind = unsafe { ask(|to| what.ProcessFailedKind(to)) }?;
        self.ended.set(self.ended.get() || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED);
        if self.ended.get() && self.leaving.get() {
            // It would have said when it was done.
            remove(self.folder.clone(), self.line.clone());
        } else if self.ended.get() || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
            self.line.say(Event::Died);
        }
        Ok(())
    }

    /// Ctrl and a key, and the ways back a browser has, which don't reach the window
    /// while the web view has the keyboard. The browser stands still until this returns.
    fn pressed(&self, _: &ICoreWebView2Controller, key: &ICoreWebView2AcceleratorKeyPressedEventArgs) -> Result<()> {
        unsafe {
            let held = |key: VIRTUAL_KEY| GetKeyState(i32::from(key.0)) < 0;
            let (kind, pressed) = (ask(|to| key.KeyEventKind(to))?, VIRTUAL_KEY(ask(|to| key.VirtualKey(to))? as u16));
            let Some(ours) = ours(pressed, kind, held) else { return Ok(()) };
            key.SetHandled(true)?;
            // Windows repeats a key that is held, and what these four do would come and go with it.
            if !matches!(ours, FULL_SCREEN | ',' | 's' | 'r') || !ask(|to| key.PhysicalKeyStatus(to))?.WasKeyDown.as_bool() {
                self.line.say(Event::Key(ours));
            }
        }
        Ok(())
    }

    /// Tab, past the last thing in the page or before the first.
    fn tabbed_out(&self, _: &ICoreWebView2Controller, focus: &ICoreWebView2MoveFocusRequestedEventArgs) -> Result<()> {
        unsafe {
            self.slot.tabbed_out(ask(|to| focus.Reason(to))? == COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS);
            focus.SetHandled(true)
        }
    }

    /// Nothing is saved from the site, as on the Mac, whose web view has nowhere to put it.
    fn download(&self, _: &ICoreWebView2, file: &ICoreWebView2DownloadStartingEventArgs) -> Result<()> {
        unsafe { file.SetCancel(true) }
    }

    /// Has the browser remove all the site has kept. A web view closed before that is done never says it is.
    fn wipe(&self, view: &ICoreWebView2) -> Result<()> {
        let line = self.line.clone();
        let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |_| {
            line.say(Event::Cleared);
            Ok(())
        }));
        unsafe { view.cast::<ICoreWebView2_13>()?.Profile()?.cast::<ICoreWebView2Profile2>()?.ClearBrowsingDataAll(&done) }
    }
}

/// What a key pressed in the page is to the window around it, as `Event::Key` has it. None is the page's own.
fn ours(pressed: VIRTUAL_KEY, kind: COREWEBVIEW2_KEY_EVENT_KIND, held: impl Fn(VIRTUAL_KEY) -> bool) -> Option<char> {
    // Ctrl with Alt is AltGr, which types. Alt by itself makes a key the system's.
    let alone = |modifier: VIRTUAL_KEY| [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().all(|key| held(key) == (key == modifier));
    Some(match pressed {
        VK_BROWSER_BACK if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN => '[',
        VK_LEFT if kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN && alone(VK_MENU) => '[',
        // None of the three is held.
        VK_F11 if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && alone(VK_F11) => FULL_SCREEN,
        _ if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN || !alone(VK_CONTROL) => return None,
        VK_1 => '1',
        VK_2 => '2',
        VK_3 => '3',
        VK_4 => '4',
        VK_F => 'f',
        VK_U => 'u',
        VK_S => 's',
        VK_R => 'r',
        VK_OEM_COMMA => ',',
        VK_OEM_4 => '[',
        _ => return None,
    })
}

const LISTENER: usize = 1;

/// Hears what the window tells the two windows and WebView2 needs to know. Windows
/// calls it, so nothing in it may panic.
unsafe extern "system" fn listen(window: HWND, message: u32, first: WPARAM, second: LPARAM, _: usize, inner: usize) -> LRESULT {
    if matches!(message, WM_SIZE | WM_SETFOCUS | WM_MOVE) {
        // SAFETY: `listen_in` gave the address of an `Inner` whose `close`, before it
        // goes, takes this off both windows. They are on its thread.
        let inner = unsafe { &*(inner as *const Inner) };
        let within = inner.heard.get().is_some_and(|(within, _)| within == window);
        if let Some((controller, _)) = inner.here() {
            let _ = match message {
                WM_SIZE if within => inner.fit(),
                WM_SETFOCUS if within => unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) },
                // A menu opens where the web view last heard its window was.
                WM_MOVE if !within => unsafe { controller.NotifyParentWindowPositionChanged() },
                _ => Ok(()),
            };
        }
    }
    unsafe {
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(window, Some(listen), LISTENER);
        }
        DefSubclassProc(window, message, first, second)
    }
}

const PLATE: usize = 2;

/// Rune's window for a view paints nothing: what shows in it until a page is drawn there is white, or an old picture of the
/// window around it. This is what the site stands on. Windows calls it, so nothing in it may panic.
unsafe extern "system" fn plate(window: HWND, message: u32, first: WPARAM, second: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: Windows gives what it is to be painted on, and the brush is Windows' own.
    unsafe {
        if message == WM_ERASEBKGND {
            let (onto, dark, mut room) = (HDC(first.0 as *mut _), ground(""), RECT::default());
            let _ = GetClientRect(window, &mut room);
            SetDCBrushColor(onto, COLORREF(u32::from_le_bytes([dark.R, dark.G, dark.B, 0])));
            FillRect(onto, &room, HBRUSH(GetStockObject(DC_BRUSH).0));
            return LRESULT(1);
        }
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(window, Some(plate), PLATE);
        }
        DefSubclassProc(window, message, first, second)
    }
}

impl Web {
    fn new(place: Place) -> Option<Web> {
        let Place { slot, folder, line, address } = place;
        // SAFETY: the window is this thread's, and what `plate` needs is its own.
        let _ = unsafe { SetWindowSubclass(window(&slot)?, Some(plate), PLATE, 0) };
        // SAFETY: asks nothing of the caller. WebView2 asks it of the thread it is made
        // on, and a thread that has done it for something else may do it again.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Some(Web(Rc::new(Inner {
            slot,
            folder,
            line,
            address: RefCell::new(address),
            life: RefCell::new(Life::Waiting),
            heard: Cell::new(None),
            drawn: Cell::new(true),
            zoom: Cell::new(1.0),
            ended: Cell::new(false),
            leaving: Cell::new(false),
        })))
    }
}

impl Page for Web {
    fn control(&self, action: &'static str, value: f64, turn: u64) {
        let Some((_, view)) = self.0.here().filter(|(_, view)| on_the_site(view)) else { return };
        if let Ok(words) = serde_json::to_string(&(action, value, turn)) {
            let _ = unsafe { view.PostWebMessageAsJson(&HSTRING::from(words)) };
        }
    }

    fn zoom(&self, times: f64) {
        self.0.zoom.set(times);
        let _ = self.0.enlarge();
    }

    fn pause(&self) {
        self.control("pause", 0.0, 0);
    }

    fn go(&self, address: &str) {
        self.0.address.replace(address.to_owned());
        self.0.revive();
        let _ = self.0.go();
    }

    fn stop(&self) {
        self.0.address.replace(address::HOME.to_owned());
        if let Some((_, view)) = self.0.here() {
            let _ = unsafe { view.Stop() };
        }
    }

    fn reload(&self) {
        let inner = &self.0;
        inner.revive();
        let Some((_, view)) = inner.here() else { return };
        let loaded = source(&view).is_ok_and(|url| address::destination(&url, false) == Destination::Here);
        let _ = if loaded { unsafe { view.Reload() } } else { inner.go() };
    }

    fn back(&self) {
        if let Some((_, view)) = self.0.here() {
            let _ = unsafe { view.GoBack() };
        }
    }

    fn process(&self) -> Option<u32> {
        let (_, view) = self.0.here()?;
        ask(|to| unsafe { view.BrowserProcessId(to) }).ok().filter(|id| *id != 0)
    }

    fn tend(&mut self, showing: bool) -> bool {
        let inner = &self.0;
        if matches!(*inner.life.borrow(), Life::Waiting) {
            if !inner.slot.in_window() {
                return true;
            }
            inner.begin();
        }
        if let Some((controller, _)) = inner.here()
            && inner.drawn.replace(showing) != showing
        {
            // A page out of sight plays on. It only stops drawing.
            let _ = unsafe { controller.SetIsVisible(showing) };
        }
        false
    }

    fn clear(self: Box<Self>) -> Option<Box<dyn Page>> {
        let inner = &self.0;
        if let Some((_, view)) = inner.here().filter(|_| !inner.ended.get()) {
            // The page as well, or it would go on writing what is being removed.
            inner.leaving.set(true);
            let _ = unsafe { view.Navigate(w!("about:blank")) };
            if inner.wipe(&view).is_ok() {
                return Some(self);
            }
        }
        let (folder, line) = (inner.folder.clone(), inner.line.clone());
        drop(self);
        remove(folder, line);
        None
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
#[path = "windows/view.rs"]
mod view;
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_RIGHT;

    #[test]
    fn only_the_site_itself_stands_on_black() {
        let light = |host| ground(host).R;
        assert_eq!([light(""), light(address::PLAYER)], [3, 3]);
        for form in ["consent.youtube.com", "consent.google.com", "accounts.google.com", "www.youtube.com"] {
            assert_eq!(light(form), 255, "{form}");
        }
    }

    /// `tint_ui::menus` has them all. The arrows with Ctrl aren't here: in a field of the site's they go from word to word.
    #[test]
    fn the_windows_own_keys_are_its_own_in_the_page_too() {
        let (down, system) = (COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN);
        let with = |held: &'static [VIRTUAL_KEY]| move |key| held.contains(&key);
        let keys = [
            (VK_OEM_COMMA, ','), (VK_OEM_4, '['), (VK_F, 'f'), (VK_1, '1'), (VK_2, '2'), (VK_3, '3'), (VK_4, '4'), (VK_U, 'u'), (VK_S, 's'), (VK_R, 'r'),
        ];
        for (key, letter) in keys {
            assert_eq!(ours(key, down, with(&[VK_CONTROL])), Some(letter), "Ctrl and {letter}");
            // Typed, by AltGr as well, and with Shift, which makes it another.
            for held in [&[][..], &[VK_CONTROL, VK_MENU], &[VK_CONTROL, VK_SHIFT], &[VK_SHIFT]] {
                assert_eq!(ours(key, down, with(held)), None, "{letter} with {held:?}");
            }
        }
        assert_eq!(ours(VK_LEFT, system, with(&[VK_MENU])), Some('['));
        assert_eq!(ours(VK_BROWSER_BACK, down, with(&[])), Some('['));
        assert_eq!(ours(VK_F11, down, with(&[])), Some(FULL_SCREEN));
        for held in [&[][..], &[VK_CONTROL]] {
            assert_eq!([VK_LEFT, VK_RIGHT].map(|key| ours(key, down, with(held))), [None; 2], "{held:?}");
        }
    }
}
