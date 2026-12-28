//! Windows' web view itself and the script in it, tried on a made-up page, as the Mac's are in `tests/youtube.rs`.
//!
//! The page has the site's address and comes from here: whatever the web view asks for is answered by the test, and
//! no other computer has a name in its browser, so the real site is never asked for. The web view is in a window that is
//! never shown, and what it keeps goes with the test. What that leaves unproved is what the site itself does.

use super::*;
use crate::vault::Vault;
use crate::youtube::made_up::{NEWER, PAGE, PLAYER, SONG};
use crate::youtube::{YouTube, address::HOME};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Once;
use std::time::Instant;
use tint_ui::app::{Intent, State};
use tint_ui::navigation::{Service, Surface};
use tint_ui::transport::{Command, Playback, Repeat};
use tint_ui::youtube::{Action, Place as Corner, Stage};
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, ExecuteScriptCompletedHandler, WebResourceRequestedEventHandler};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Gdi::{CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetPixel, PatBlt, ReleaseDC, SelectObject, WHITENESS};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetKeyboardState, VK_P};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetParent, MSG, PM_REMOVE, PeekMessageW, PostMessageW, SW_SHOWNA, SWP_NOZORDER, SendMessageW,
    SetParent, SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WS_POPUP,
};

/// How long to wait for what the browser does. That it took half a minute to throw a page's data away was seen beside ten other test programs.
const PATIENCE: Duration = Duration::from_secs(90);

/// What an address answers: a number of HTTP's, headers and a page. One that isn't in the list has the site's page.
type Answers = Rc<RefCell<HashMap<String, (i32, String, String)>>>;

struct Bench {
    youtube: YouTube,
    state: State,
    /// The page as `Web` has it, for as long as it does.
    inner: Rc<RefCell<std::rc::Weak<Inner>>>,
    /// The web view that asks here for all it loads.
    answered: Option<ICoreWebView2>,
    answers: Answers,
    /// The addresses it has asked for.
    asked: Rc<RefCell<Vec<String>>>,
    /// Nobody answers it, as without a network.
    alone: Rc<Cell<bool>>,
    browsed: Rc<RefCell<Vec<String>>>,
    /// The window's own keys, pressed in the page.
    pressed: Vec<Command>,
    window: HWND,
    folder: PathBuf,
    began: Instant,
}

impl Bench {
    /// The site, asked for in a window of 900 by 700 that is never shown.
    fn open(name: &str) -> Bench {
        static APART: Once = Once::new();
        // Nobody looks, so the browser draws by itself and not on the graphics chip.
        // SAFETY: Windows lets any thread set one while others read them.
        APART.call_once(|| unsafe { std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", r#"--host-resolver-rules="MAP * ~NOTFOUND" --disable-gpu"#) });
        // SAFETY: this thread's own, here and in all that follows: its window, its web view and its messages.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let folder = std::env::temp_dir().join(format!("tint-rune-web-{}-{name}", std::process::id()));
        let window = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Tint"), WS_POPUP, 0, 0, 900, 700, None, None, None, None) }.unwrap();
        let inner: Rc<RefCell<std::rc::Weak<Inner>>> = Rc::default();
        let browsed: Rc<RefCell<Vec<String>>> = Rc::default();
        let (made, sent) = (inner.clone(), browsed.clone());
        let mut youtube = YouTube::with(
            Vault::at(folder.clone()),
            Box::new(move |place| {
                // Rune's part: the place for the web view comes into the window.
                let within = super::window(&place.slot)?;
                unsafe {
                    let clip = GetParent(within).ok()?;
                    SetParent(clip, Some(window)).ok()?;
                    for part in [clip, within] {
                        SetWindowPos(part, None, 0, 0, 900, 700, SWP_NOZORDER).ok()?;
                    }
                    let _ = ShowWindow(clip, SW_SHOWNA);
                }
                let web = Web::new(place)?;
                made.replace(Rc::downgrade(&web.0));
                Some(Box::new(web))
            }),
            Box::new(move |url| sent.borrow_mut().push(url.to_owned())),
        );
        youtube.start(Arc::new(|| ()));
        let mut state = State::default();
        state.visible = true;
        state.nav.show_service(Service::YouTubeMusic);
        youtube.send(&mut state, Intent::YouTube(Action::Open));
        let (answers, asked, alone) = Default::default();
        let mut bench = Bench { youtube, state, inner, answered: None, answers, asked, alone, browsed, pressed: Vec::new(), window, folder, began: Instant::now() };
        bench.until("the site", |bench| bench.state.youtube.stage == Stage::Ready);
        bench.whole();
        bench
    }

    fn view(&self) -> ICoreWebView2 {
        self.inner.borrow().upgrade().and_then(|inner| inner.here()).expect("a web view").1
    }

    /// Has a web view that has just come ask here for all it loads, before it has asked for anything.
    fn look_after(&mut self) {
        let Some(inner) = self.inner.borrow().upgrade() else { return };
        // The place says of itself that it is in no window, for it is in none of Rune's.
        if matches!(*inner.life.borrow(), Life::Waiting) {
            inner.begin();
        }
        let Some((controller, view)) = inner.here().filter(|(_, view)| self.answered.as_ref() != Some(view)) else { return };
        let (answers, asked, alone) = (self.answers.clone(), self.asked.clone(), self.alone.clone());
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |view, request| {
            let (view, request) = (view.ok_or(E_POINTER)?, request.ok_or(E_POINTER)?);
            unsafe {
                let url = words(|to| request.Request()?.Uri(to))?;
                asked.borrow_mut().push(url.clone());
                if alone.get() {
                    return Ok(());
                }
                let (number, headers, page) = answers.borrow().get(&url).cloned().unwrap_or_else(|| (200, "Content-Type: text/html; charset=utf-8".into(), PAGE.into()));
                let response = view.cast::<ICoreWebView2_2>()?.Environment()?.CreateWebResourceResponse(
                    SHCreateMemStream(Some(page.as_bytes())).as_ref(), number, w!("Made up"), &HSTRING::from(headers),
                )?;
                request.SetResponse(&response)
            }
        }));
        unsafe {
            // Made in a window that isn't shown it counts as out of sight, and no key reaches the page.
            controller.SetIsVisible(true).unwrap();
            view.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL).unwrap();
            view.add_WebResourceRequested(&handler, &mut 0).unwrap();
        }
        self.answered = Some(view);
    }

    /// A frame of the window's: what Windows has to say, and then a poll.
    fn frame(&mut self) {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            self.look_after();
        }
        self.look_after();
        self.state.now = self.began.elapsed().as_secs_f64();
        self.youtube.hear(&mut self.state);
        while let Some(Intent::Transport(command)) = self.youtube.pressed() {
            self.pressed.push(command);
        }
        self.youtube.show(&mut self.state);
        thread::sleep(Duration::from_millis(5));
    }

    fn until(&mut self, what: &str, mut done: impl FnMut(&Bench) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done(self) {
            assert!(Instant::now() < deadline, "still waiting for {what}; the page is {:?} of {:?}, asked for {:?}", self.state.youtube.stage, self.state.youtube.host, self.asked.borrow());
            self.frame();
        }
    }

    /// Long enough for what shouldn't come to have come.
    fn rest(&mut self) {
        let end = Instant::now() + Duration::from_millis(400);
        while Instant::now() < end {
            self.frame();
        }
    }

    /// To a page as if another had led there, and until all of it is there.
    fn load(&mut self, address: &str) {
        let host = Url::parse(address).unwrap().host_str().map(str::to_owned);
        self.state.youtube.host = None;
        unsafe { self.view().Navigate(&HSTRING::from(address)) }.unwrap();
        self.until(address, |bench| bench.state.youtube.host == host);
        assert_eq!(self.state.youtube.stage, Stage::Ready);
        self.whole();
    }

    fn whole(&mut self) {
        self.answers("document.readyState", "complete");
    }

    /// Until the page answers a script with this.
    fn answers(&mut self, script: &str, what: &str) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let said = self.script(script);
            if said == what {
                return;
            }
            assert!(Instant::now() < deadline, "{script}: {said}, and not {what}");
            self.frame();
        }
    }

    fn script(&mut self, text: &str) -> String {
        let answer: Rc<RefCell<Option<String>>> = Rc::default();
        let kept = answer.clone();
        let done = ExecuteScriptCompletedHandler::create(Box::new(move |went, said| {
            kept.replace(Some(went.map_or_else(|error| error.to_string(), |()| said)));
            Ok(())
        }));
        unsafe { self.view().ExecuteScript(&HSTRING::from(text), &done) }.unwrap();
        self.until(text, |_| answer.borrow().is_some());
        let said = answer.take().unwrap();
        serde_json::from_str(&said).unwrap_or(said)
    }

    /// What only the browser itself can do, through what its own tools for developers speak.
    fn protocol(&mut self, method: &str, with: Value) {
        let done = Rc::new(Cell::new(false));
        let kept = done.clone();
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, _| {
            kept.set(true);
            Ok(())
        }));
        unsafe { self.view().CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(with.to_string()), &handler) }.unwrap();
        self.until(method, |_| done.get());
    }

    /// With the mouse. To the browser that is the listener's press, and none that a script makes is.
    fn click(&mut self, what: &str) {
        let at = self.script(&format!("(({{x, y, width, height}}) => JSON.stringify([x + width / 2, y + height / 2]))(document.querySelector('{what}').getBoundingClientRect())"));
        let [x, y]: [f64; 2] = serde_json::from_str(&at).unwrap_or_else(|error| panic!("{what} is nowhere: {at}: {error}"));
        for kind in ["mousePressed", "mouseReleased"] {
            self.protocol("Input.dispatchMouseEvent", json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1}));
        }
    }

    fn send(&mut self, intent: Intent) {
        assert_eq!(self.youtube.send(&mut self.state, intent), None);
    }

    fn press(&mut self, command: Command) {
        self.send(Intent::Transport(command));
    }

    fn playback(&self) -> Playback {
        self.state.player.transport.playback
    }

    fn song(&self) -> (&str, &str) {
        self.state.player.track.as_ref().map_or(("", ""), |track| (track.uri.as_str(), track.name.as_str()))
    }

    /// A page of the site's with the player that pretends, and a song on.
    fn play(&mut self, address: &str) {
        self.load(address);
        assert_eq!(self.script(&format!("{PLAYER} 'ready'")), "ready");
        self.script("video.play()");
        self.until("the song", |bench| bench.playback() == Playback::Playing && bench.youtube.sounds());
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let process = self.youtube.process();
        self.youtube.close(&mut self.state);
        let _ = unsafe { DestroyWindow(self.window) };
        // The browser lets go of its files a moment after its last page, and after what it still has to say here.
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&message) };
            }
            if fs::remove_dir_all(&self.folder).is_ok() || !self.folder.exists() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if !thread::panicking() {
            panic!("the browser {process:?} still holds {:?}", self.folder);
        }
    }
}

/// Rune's window for it paints nothing. While Google's page or the site was on its way, a glaring white stood there, or an old
/// picture of Tint's own window.
#[test]
fn its_place_is_dark_until_a_page_has_come() {
    let slot = NativeView::new();
    let place = Place { slot: slot.clone(), folder: PathBuf::new(), line: Line::new(Arc::new(|| ())), address: HOME.into() };
    let (_web, within) = (Web::new(place).unwrap(), super::window(&slot).unwrap());
    // SAFETY: this thread's own, the window and the picture it is asked to stand on.
    unsafe {
        SetWindowPos(within, None, 0, 0, 40, 30, SWP_NOZORDER).unwrap();
        let screen = GetDC(None);
        let (picture, pixels) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, 40, 30));
        let before = SelectObject(picture, pixels.into());
        PatBlt(picture, 0, 0, 40, 30, WHITENESS).unwrap();
        SendMessageW(within, WM_ERASEBKGND, Some(WPARAM(picture.0 as usize)), None);
        let seen = [(0, 0), (39, 0), (20, 15), (0, 29), (39, 29)].map(|(x, y)| GetPixel(picture, x, y).0);
        SelectObject(picture, before);
        let _ = (DeleteObject(pixels.into()), DeleteDC(picture), ReleaseDC(None, screen));
        assert_eq!(seen, [0x03_03_03; 5]);
    }
}

#[test]
fn the_site_in_windows_own_web_view_is_heard_and_pressed() {
    let mut bench = Bench::open("heard");
    assert_eq!(bench.state.youtube.host.as_deref(), Some("music.youtube.com"));
    bench.until("whether somebody is signed in", |bench| bench.state.youtube.signed_in == Some(false));
    assert!(!bench.state.youtube.can_go_back && bench.youtube.process().is_some());
    println!("ok: the site comes, asked for once: {:?}", bench.asked.borrow());

    bench.load("https://accounts.google.com/signin");
    // The way to Tint is open to any page there, and only the site is listened to.
    bench.script("const said = {document: 'x', turn: 1, state: 'playing', id: '01234abc-_Z', title: 'Not the site', artist: 'Nobody', seconds: 1, length: 9}; chrome.webview.postMessage(JSON.stringify(said))");
    bench.rest();
    assert!(!bench.youtube.sounds() && bench.state.youtube.signed_in.is_none() && bench.state.youtube.signing_in);
    println!("ok: a sign-in page is not heard");

    bench.load(SONG);
    bench.until("no way back to Google's page", |bench| !bench.state.youtube.can_go_back);
    assert!(bench.state.youtube.came_in && !bench.state.youtube.signing_in);
    assert_eq!(bench.script(&format!("{PLAYER} 'ready'")), "ready");
    bench.rest();
    assert!(!bench.youtube.sounds(), "a page that hasn't played hasn't the sound");
    bench.script("video.play()");
    bench.until("the song", |bench| bench.playback() == Playback::Playing);
    assert_eq!(bench.song(), ("ytmusic:track:01234abc-_Z", "Test song"));
    let player = &bench.state.player;
    assert_eq!((player.service, player.liked, player.duration_ms(), player.clock.position_ms), (Service::YouTubeMusic, Some(false), 240_000.0, 1250.0));
    let first = player.generation;
    bench.script("fire('waiting')");
    bench.until("the wait", |bench| bench.playback() == Playback::Loading);
    bench.script("fire('playing')");
    bench.until("the sound again", |bench| bench.playback() == Playback::Playing);
    bench.script("video.pause()");
    bench.until("the pause", |bench| bench.playback() == Playback::Paused);
    assert_eq!(bench.state.player.generation, first, "one song all along");
    println!("ok: the page's song, its pauses and waits reach the bar");

    for _ in 0..2 {
        bench.script("history.pushState({}, '', '/explore')");
        bench.until("a page of the site's to go back to", |bench| bench.state.youtube.can_go_back);
        bench.send(Intent::YouTube(Action::Back));
        bench.until("the first of them again", |bench| !bench.state.youtube.can_go_back);
        assert_eq!(bench.script("location.href"), SONG);
    }
    // However it is asked for, nothing leads from the song back to the sign-in: by a script, and by a mouse's own button.
    bench.script("history.back()");
    bench.rest();
    assert!(ask(|to| unsafe { bench.view().CanGoBack(to) }).unwrap().as_bool(), "Google's page is still before this one");
    unsafe { bench.view().GoBack() }.unwrap();
    bench.rest();
    assert_eq!((bench.script("typeof video"), bench.state.youtube.host.as_deref()), ("object".into(), Some("music.youtube.com")), "the page is the one the song is on");
    assert_eq!((bench.song().0, bench.state.player.generation), ("ytmusic:track:01234abc-_Z", first));
    println!("ok: Back goes through the site's own pages and never to those of the sign-in");

    bench.send(Intent::Seek { generation: first, position_ms: 12_500.0 });
    bench.send(Intent::Volume(0.5));
    bench.press(Command::Next);
    assert_eq!(bench.playback(), Playback::Loading, "what is only on its way shows as a song that loads");
    bench.script("video.play()");
    bench.until("the start", |bench| bench.youtube.wake_at().is_none() && bench.playback() == Playback::Playing);
    bench.press(Command::TogglePlayPause);
    bench.until("the pause", |bench| bench.youtube.wake_at().is_none() && bench.playback() == Playback::Paused);
    let half = (1000f64.sqrt() - 1.0) / 999.0;
    assert_eq!(bench.script(&format!("[video.currentTime, Math.abs(video.volume - {half}) < 1e-6, document.title, video.paused].join()")), "12.5,true,next,true");
    bench.press(Command::TogglePlayPause);
    assert_eq!(bench.playback(), Playback::Playing, "shown at once");
    bench.until("the page's word for it", |bench| bench.youtube.wake_at().is_none());
    assert_eq!(bench.script("String(video.paused)"), "false");
    bench.send(Intent::YouTube(Action::Search));
    bench.rest();
    assert_eq!(bench.script("document.activeElement.parentNode.localName"), "ytmusic-search-box");
    bench.press(Command::CycleRepeat);
    bench.press(Command::Shuffle);
    bench.send(Intent::SetLiked { uri: "ytmusic:track:01234abc-_Z".into(), liked: true });
    bench.until("the bar's marks", |bench| bench.state.player.transport.repeat == Repeat::Context && bench.state.player.liked == Some(true));
    assert_eq!(bench.script("bar.dataset.shuffled"), "1");
    println!("ok: a seek, the volume, Next, a pause, a start, the search field, repeat, shuffle and a like are the page's own");

    let shown = "[document.documentElement.getAttribute('tint-look'), getComputedStyle(document.querySelector('ytmusic-player-bar')).display !== 'none'].join()";
    assert_eq!(bench.script(shown), ",true", "as the site draws it");
    // A film that plays is laid out for the room it has when the site hears of another size, and at no other time.
    bench.script("const laid = []; addEventListener('resize', () => laid.push(document.documentElement.hasAttribute('tint-look')))");
    bench.state.settings.youtube_original = false;
    bench.script("const entries = [...document.querySelectorAll('ytmusic-guide-entry-renderer')];
        entries.forEach((entry, at) => entry.onclick = () => {
            history.pushState(null, '', ['/', '/explore', '/library'][at]);
            entries.forEach(other => other.toggleAttribute('active', other === entry));
        })");
    for corner in [Corner::Explore, Corner::Library, Corner::Home] {
        bench.send(Intent::YouTube(Action::Go(corner)));
        bench.until("the site's own menu", |bench| bench.state.youtube.place == Some(corner));
    }
    // Nothing of Tint's window shows through a page in Windows' web view.
    assert_eq!(bench.script(shown), "solid,false", "Tint's bar is there instead");
    assert_eq!(bench.script("String(laid.at(-1))"), "true", "a film stays as small as it was in more room");
    bench.state.settings.youtube_original = true;
    bench.rest();
    assert_eq!(bench.script(shown), ",true");
    assert_eq!(bench.script("String(laid.at(-1))"), "false", "a film stays as large as it was in less room");
    assert_eq!((bench.playback(), bench.state.player.generation), (Playback::Playing, first), "none of it stopped the music");
    println!("ok: Tint's look goes on and comes off, and the sidebar presses the site's own menu");

    // Turned down for the equalizer.
    bench.script("const native = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume').get, one = document.createElement('video'); one.volume = 0.5; document.body.append(one)");
    let mut asks = |share, question| {
        bench.youtube.hush(super::super::Order { share, question });
        let deadline = Instant::now() + PATIENCE;
        let said = loop {
            if let Some(said) = bench.youtube.hushed() {
                break said;
            }
            assert!(Instant::now() < deadline, "the page never says that it is done");
            bench.frame();
        };
        (said, bench.script("[native.call(one), one.volume].map(level => Number(level.toFixed(6))).join('/')"))
    };
    assert_eq!(asks(0.001, 7), ((7, true), "0.0005/0.5".into()));
    // Whether it was still turned down half a second ago depends on how fast this went.
    let ((answered, _), heard) = asks(1.0, 8);
    assert_eq!((answered, heard.as_str()), (8, "0.5/0.5"));
    println!("ok: turned down for the equalizer, the page plays at a thousandth and the site finds the volume it set");
}

/// The site has two colours for its bars, and a browser that is told those asks nothing else about them: Windows' own stood
/// beside the page, twice as wide as Tint's and with its arrows, and under a row of covers while the pointer was on it. The
/// covers have buttons to go on with; the moods over them have none, and keep a bar for whoever has a mouse.
#[test]
fn the_sites_scroll_bars_are_thin_in_tints_look_and_its_rows_of_covers_have_none() {
    let mut bench = Bench::open("scroll");
    let sites = "html, #covers { scrollbar-color: rgb(170, 170, 170) transparent; } body { height: 3000px; } #covers, #chips { overflow-x: scroll; }";
    bench.script(&format!("const sites = new CSSStyleSheet(); sites.replaceSync('{sites}'); document.adoptedStyleSheets = [sites];
        const [covers, chips] = ['covers', 'chips'].map(id => Object.assign(document.createElement('div'), {{id}}));
        const moods = document.createElement('ytmusic-chip-cloud-renderer'); moods.append(chips); document.body.append(covers, moods)"));
    let look = "String(document.documentElement.getAttribute('tint-look'))";
    let bars = "[innerWidth - document.documentElement.clientWidth, ...[covers, chips].map(row => row.offsetHeight - row.clientHeight)].join()";
    let its_own = bench.script(bars);
    assert!(its_own.split(',').all(|bar| bar.parse::<f64>().is_ok_and(|wide| wide > 8.0)), "as the site draws them: {its_own}");
    for (original, says, wide) in [(false, "solid", "8,0,8"), (true, "null", its_own.as_str())] {
        bench.state.settings.youtube_original = original;
        bench.answers(look, says);
        assert_eq!(bench.script(bars), wide, "with the look {says}");
    }
}

#[test]
fn a_link_out_of_the_web_view_goes_to_the_browser_and_only_when_it_is_pressed() {
    let mut bench = Bench::open("links");
    bench.play(SONG);
    bench.script("const add = (id, what, more) => { const made = Object.assign(document.createElement(what), more); made.id = id; made.textContent = id; made.style.display = 'block'; document.body.append(made); return made; };
        add('wide', 'a', {href: 'https://example.com/wide', target: '_blank'});
        add('share', 'button').onclick = () => open('https://example.com/shared', '_blank');
        add('google', 'a', {href: 'https://myaccount.google.com/'});
        add('plain', 'a', {href: 'http://example.com/plain'});
        add('file', 'a', {href: 'file:///C:/Windows/win.ini'});
        add('store', 'a', {href: 'ms-windows-store://pdp/?ProductId=9NBLGGH4NNS1'})");
    // Nobody has pressed any of these. A press counts for five seconds, and a script that is handed in for one.
    bench.script("[() => open('https://example.com/unasked'), () => document.querySelector('#wide').click(), () => document.querySelector('#out').click(),
        () => { location.href = 'https://example.com/sent'; }, () => { title('Tried'); fire('durationchange'); }].forEach((sent, at) => setTimeout(sent, 6000 + 250 * at))");
    bench.until("each of them tried", |bench| bench.song().1 == "Tried");
    let first = bench.state.player.generation;
    assert_eq!(*bench.browsed.borrow(), [""; 0]);
    for (link, address) in [
        ("#out", Some("https://example.com/elsewhere")), ("#wide", Some("https://example.com/wide")), ("#share", Some("https://example.com/shared")),
        ("#google", Some("https://myaccount.google.com/")), ("#plain", None), ("#file", None), ("#store", None),
    ] {
        bench.click(link);
        bench.rest();
        assert_eq!(bench.browsed.take(), address.into_iter().collect::<Vec<_>>(), "{link}");
    }
    assert_eq!((bench.script("typeof add"), bench.playback(), bench.state.player.generation), ("function".into(), Playback::Playing, first), "the song plays on");
    println!("ok: a link out goes to the browser, a page that sends itself out goes nowhere, and the song plays on");

    // The site sends its page on to where none of its pages are.
    bench.answers.borrow_mut().insert("https://music.youtube.com/away".into(), (302, "Location: https://example.com/away".into(), String::new()));
    bench.script("location.href = '/away'");
    bench.until("word that no page comes", |bench| bench.state.youtube.stage == Stage::Failed);
    assert_eq!((bench.browsed.take(), bench.script("typeof add")), (vec![], "function".to_owned()), "the page before it stays");
    println!("ok: a page that is sent on to another site never comes, and that is said");

    // Told to be quiet for Spotify, until the listener presses something in it.
    bench.youtube.stop();
    bench.rest();
    assert_eq!(bench.script("video.play(); String(video.paused)"), "true");
    bench.script("document.dispatchEvent(new KeyboardEvent('keydown')); video.play()");
    bench.rest();
    assert!(!bench.youtube.sounds(), "a script can't press");
    // Nor can the page by being loaded again, and the new one hasn't heard yet that it is to be quiet.
    bench.load(SONG);
    bench.script(&format!("{PLAYER} video.play(); ''"));
    bench.rest();
    assert_eq!((bench.youtube.sounds(), bench.script("String(video.paused)").as_str()), (false, "true"));
    bench.click("#movie_player");
    bench.rest();
    bench.script("video.play()");
    bench.until("the sound, for the listener has pressed something", |bench| bench.youtube.sounds());
    println!("ok: told to be quiet, the page starts again only by a press of the listener's own");
}

/// The site asks before it is left for as long as a song plays (`warnOnTabCloseIfPlaying` in its script of December 2026), and a
/// browser hands that on once somebody has pressed something in the page. On the Mac nobody is asked.
#[test]
fn a_song_that_plays_keeps_nobody_from_another_page() {
    let mut bench = Bench::open("leaves");
    bench.load("https://music.youtube.com/explore");
    for (way, page) in [(Action::Reload, SONG), (Action::Back, "https://music.youtube.com/explore"), (Action::SignIn, "https://accounts.google.com/")] {
        bench.play(SONG);
        bench.script("addEventListener('beforeunload', event => { if (!video.paused) { event.preventDefault(); event.returnValue = false; } })");
        bench.click("#movie_player");
        bench.asked.take();
        bench.send(Intent::YouTube(way));
        bench.until(&format!("the page that {way:?} leads to"), |bench| bench.asked.borrow().iter().any(|asked| asked.starts_with(page)));
        bench.until("it", |bench| bench.state.youtube.stage == Stage::Ready && !bench.youtube.sounds());
        println!("ok: {way:?} in the middle of a song");
    }
}

#[test]
fn a_page_that_ends_in_windows_own_web_view_comes_back() {
    let mut bench = Bench::open("ends");
    bench.play(SONG);
    // The process that draws the page.
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe { bench.view().CallDevToolsProtocolMethod(w!("Page.crash"), w!("{}"), &handler) }.unwrap();
    bench.until("the page's end", |bench| bench.state.youtube.stage == Stage::Failed && bench.state.youtube.host.is_none());
    assert!(!bench.youtube.sounds());
    bench.send(Intent::YouTube(Action::Reload));
    bench.until("the site again", |bench| bench.state.youtube.stage == Stage::Ready && bench.state.youtube.host.as_deref() == Some("music.youtube.com"));
    bench.whole();
    println!("ok: a page whose process has ended is there again when it is asked for");
    bench.play(SONG);

    // The browser with all that is in it.
    let process = bench.youtube.process().expect("its number");
    unsafe {
        let browser = OpenProcess(PROCESS_TERMINATE, false, process).unwrap();
        TerminateProcess(browser, 1).unwrap();
        CloseHandle(browser).unwrap();
    }
    bench.until("the browser's end", |bench| bench.state.youtube.stage == Stage::Failed && bench.state.youtube.host.is_none());
    assert!(!bench.youtube.sounds());
    bench.asked.take();
    bench.send(Intent::YouTube(Action::Reload));
    bench.until("the site in a new browser", |bench| bench.state.youtube.stage == Stage::Ready);
    assert!(bench.youtube.process().is_some_and(|new| new != process));
    assert_eq!(bench.asked.borrow().first().map(String::as_str), Some(HOME));
    bench.play(SONG);
    println!("ok: a browser that has ended is started again, and the site is in it");

    bench.alone.set(true);
    for _ in 0..2 {
        bench.send(Intent::YouTube(Action::Reload));
        bench.until("word that no page comes", |bench| bench.state.youtube.stage == Stage::Failed && bench.state.youtube.host.is_none());
        assert!(!bench.youtube.sounds());
    }
    bench.alone.set(false);
    bench.send(Intent::YouTube(Action::Reload));
    bench.until("the site", |bench| bench.state.youtube.stage == Stage::Ready && bench.state.youtube.host.as_deref() == Some("music.youtube.com"));
    println!("ok: without a network it is said that no page comes, and with one it does");
}

#[test]
fn signing_out_empties_the_web_view_and_a_window_that_closes_ends_its_browser() {
    let mut bench = Bench::open("out");
    bench.play(SONG);
    bench.script("document.cookie = 'who=somebody; max-age=9999; path=/; secure'; localStorage.setItem('who', 'somebody')");
    let kept = "[document.cookie, localStorage.getItem('who')].join()";
    assert_eq!(bench.script(kept), "who=somebody,somebody");
    bench.send(Intent::YouTube(Action::SignOut));
    assert_eq!((bench.state.youtube.stage, bench.youtube.sounds()), (Stage::Clearing, false));
    bench.until("the site's data to be gone", |bench| bench.state.youtube.stage == Stage::Unopened);
    println!("ok: signing out says when what the site kept is gone");
    bench.send(Intent::YouTube(Action::Open));
    bench.until("the site again", |bench| bench.state.youtube.stage == Stage::Ready);
    bench.whole();
    assert_eq!(bench.script(kept), ",");
    bench.play(SONG);
    println!("ok: and it is");

    let browser = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, bench.youtube.process().unwrap()) }.unwrap();
    drop(bench);
    assert_eq!(unsafe { WaitForSingleObject(browser, 10_000) }, WAIT_OBJECT_0, "the browser outlives its window");
    unsafe { CloseHandle(browser) }.unwrap();
    println!("ok: the browser ends with the window");
}

/// They reach the browser's own window and not Tint's, which has them from WebView2.
#[test]
fn the_windows_keys_are_answered_while_the_page_has_the_keyboard() {
    let mut bench = Bench::open("keys");
    bench.play(SONG);
    bench.script("const keys = []; addEventListener('keydown', event => { if (event.key !== 'Control') keys.push((event.ctrlKey ? 'Ctrl+' : '') + event.key); }, true)");
    let inner = bench.inner.borrow().upgrade().unwrap();
    let ((controller, _), within) = (inner.here().unwrap(), super::window(&inner.slot).unwrap());
    unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) }.unwrap();
    bench.until("the keyboard in the page", |_| unsafe { GetFocus() != within && GetAncestor(GetFocus(), GA_ROOT) == GetAncestor(within, GA_ROOT) });
    let released = Rc::new(Cell::new(0));
    let count = released.clone();
    let up = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, key| {
        let key = key.ok_or(E_POINTER)?;
        count.set(count.get() + usize::from(ask(|to| unsafe { key.KeyEventKind(to) })? == COREWEBVIEW2_KEY_EVENT_KIND_KEY_UP));
        Ok(())
    }));
    unsafe { controller.add_AcceleratorKeyPressed(&up, &mut 0) }.unwrap();
    let post = |key: VIRTUAL_KEY, message, how| unsafe { PostMessageW(Some(GetFocus()), message, WPARAM(key.0.into()), LPARAM(how)) }.unwrap();
    // Down for so many of the messages that Windows sends while a key is, and up again.
    let strike = |bench: &mut Bench, key: VIRTUAL_KEY, times: usize| {
        let before = released.get();
        for time in 0..times {
            post(key, WM_KEYDOWN, if time == 0 { 1 } else { 0x4000_0001 });
        }
        post(key, WM_KEYUP, 0xC000_0001);
        bench.until("the key to be up", |_| released.get() > before);
    };
    // Only this thread and the browser take Ctrl for held, and the browser from the next key on.
    let with_ctrl = |bench: &mut Bench, key: VIRTUAL_KEY, times: usize| {
        let mut held = [0; 256];
        held[usize::from(VK_CONTROL.0)] = 0x80;
        unsafe { SetKeyboardState(&held) }.unwrap();
        post(VK_CONTROL, WM_KEYDOWN, 1);
        strike(bench, key, times);
        unsafe { SetKeyboardState(&[0; 256]) }.unwrap();
        strike(bench, VK_CONTROL, 0);
    };

    with_ctrl(&mut bench, VK_OEM_COMMA, 1);
    assert!(bench.state.settings_asked && !bench.state.full_screen_asked);
    strike(&mut bench, VK_F11, 1);
    assert!(bench.state.full_screen_asked);
    with_ctrl(&mut bench, VK_S, 3);
    with_ctrl(&mut bench, VK_R, 1);
    // By this one the browser would print, if it weren't told to leave its own to the page.
    with_ctrl(&mut bench, VK_P, 1);
    bench.answers("keys.join()", "Ctrl+p");
    assert_eq!(bench.pressed, [Command::Shuffle, Command::CycleRepeat], "one that is held counts once");
    println!("ok: Ctrl+comma, S and R and F11 are the window's, and what isn't is the page's");

    bench.script("history.pushState({}, '', '/explore')");
    strike(&mut bench, VK_BROWSER_BACK, 1);
    bench.answers("location.pathname", "/watch");
    with_ctrl(&mut bench, VK_F, 1);
    bench.answers("document.activeElement.parentNode.localName", "ytmusic-search-box");
    with_ctrl(&mut bench, VK_3, 1);
    assert_eq!(bench.state.nav.surface(), Surface::NowPlaying);
    with_ctrl(&mut bench, VK_1, 1);
    assert_eq!(bench.state.nav.service(), Service::Spotify);
    println!("ok: so are the ways back, to the search field and to other pages");
}

/// The older bar has its mark of an advertisement a moment after that has begun, and the next word of it comes a second later: for so
/// long an advertisement was a song in Tint, with a name, a cover and somebody's words being looked for. The player has its own before.
#[test]
fn an_advertisement_is_told_as_one_from_its_first_moment() {
    let mut bench = Bench::open("advert");
    bench.play(SONG);
    let first = bench.state.player.generation;
    // In the order the site has it in, read off it with a song that played.
    bench.script("const film = document.querySelector('#movie_player'); film.classList.add('ad-showing');
        title('Buy this'); video.currentTime = 0; fire('playing'); bar.setAttribute('is-advertisement', '')");
    bench.until("the advertisement", |bench| bench.state.player.generation > first);
    assert!(bench.youtube.advert() && bench.state.advert(), "a song for its first second");
    bench.script("film.classList.remove('ad-showing'); bar.removeAttribute('is-advertisement');
        title('Second song'); video.currentTime = 0; fire('playing')");
    bench.until("the song after it", |bench| bench.state.player.generation > first + 1);
    assert!(!bench.youtube.advert() && bench.song().1 == "Second song");
    println!("ok: an advertisement is told as one from its first moment, and the song after it as a song");
}

/// The site empties its player for the next song before it says which that is. For so long, half a second on a quick line, the last
/// song stood in Tint at 0:00 of 0:00 with Play beside it, whenever another was picked in the page.
#[test]
fn between_two_songs_the_last_one_stands_where_it_was() {
    let mut bench = Bench::open("between");
    bench.play(SONG);
    bench.script("video.currentTime = 100; fire('seeked')");
    bench.until("its middle", |bench| bench.state.player.position_ms(bench.state.now) >= 100_000.0);
    let first = bench.state.player.generation;
    bench.script("const film = document.querySelector('#movie_player'), empty = mode => {
        film.className = mode;
        Object.assign(video, {readyState: 0, currentTime: 0, duration: NaN, paused: true});
        fire('emptied');
    };
    empty('buffering-mode'); bar.toggleAttribute('player-page-open', true)");
    bench.until("word of the next", |bench| bench.playback() != Playback::Playing);
    bench.rest();
    let player = &bench.state.player;
    assert_eq!((bench.playback(), bench.song().1, player.generation, player.duration_ms()), (Playback::Loading, "Test song", first, 240_000.0));
    assert!((100_000.0..101_000.0).contains(&player.position_ms(bench.state.now)), "at {}", player.position_ms(bench.state.now));
    // The next one's name comes before the player holds anything of it, for long where the network is gone, and it is told more than once.
    for word in ["emptied", "waiting"] {
        bench.script(&format!("title('Second song'); fire('{word}')"));
        bench.until("its name", |bench| bench.song().1 == "Second song");
        bench.rest();
        assert_eq!((bench.playback(), bench.state.player.position_ms(bench.state.now)), (Playback::Loading, 0.0), "at {word}");
    }
    bench.script("Object.assign(video, {readyState: 4, duration: 200}); video.play()");
    bench.until("the next", |bench| bench.playback() == Playback::Playing);
    assert_eq!((bench.song().1, bench.state.player.generation, bench.state.player.duration_ms()), ("Second song", first + 1, 200_000.0));
    println!("ok: between two songs the last one stands where it was, as a song that loads");

    // Paused there it stays so, however long the next takes, and that one waits to be started.
    bench.script("video.pause = () => { if (!video.paused) { video.paused = true; fire('pause'); } }; empty('buffering-mode')");
    bench.until("word of the third", |bench| bench.playback() == Playback::Loading);
    bench.press(Command::TogglePlayPause);
    bench.until("the pause", |bench| bench.youtube.wake_at().is_none());
    assert_eq!((bench.playback(), bench.song().1), (Playback::Paused, "Second song"));
    bench.script("title('Third song'); Object.assign(video, {readyState: 4, duration: 180}); video.play()");
    bench.until("the third", |bench| bench.song().1 == "Third song");
    assert_eq!((bench.playback(), bench.script("String(video.paused)").as_str()), (Playback::Paused, "true"));
    bench.press(Command::TogglePlayPause);
    bench.until("its start", |bench| bench.youtube.wake_at().is_none() && bench.playback() == Playback::Playing);
    println!("ok: a pause between two songs is told at once, and the next one keeps it");

    // The same at the very end of a song, before the site has begun to bring the next.
    bench.script("Object.assign(video, {paused: true, ended: true, currentTime: 180}); fire('ended')");
    bench.until("its end", |bench| bench.playback() != Playback::Playing);
    bench.press(Command::TogglePlayPause);
    bench.until("the pause", |bench| bench.youtube.wake_at().is_none());
    assert_eq!((bench.playback(), bench.song().1), (Playback::Paused, "Third song"));
    bench.script("video.ended = false; empty('buffering-mode'); title('Fourth song'); Object.assign(video, {readyState: 4, duration: 160}); video.play()");
    bench.until("the fourth", |bench| bench.song().1 == "Fourth song");
    assert_eq!((bench.playback(), bench.script("String(video.paused)").as_str()), (Playback::Paused, "true"));
    bench.press(Command::TogglePlayPause);
    bench.until("its start", |bench| bench.youtube.wake_at().is_none() && bench.playback() == Playback::Playing);
    println!("ok: and so it does at the very end of a song");

    bench.script("empty('ended-mode')");
    bench.until("the end", |bench| bench.playback() == Playback::Paused);
    assert_eq!((bench.youtube.wake_at(), bench.song().1), (None, "Fourth song"), "nothing comes after it");
    println!("ok: with no other song on its way the last one doesn't load");
}

/// With nothing more in its queue the site leaves its player empty when an advertisement came after the last song. Play did nothing there
/// but say for ever that the song loads, and only a press in the page had it play again.
#[test]
fn the_last_song_is_played_again_from_an_empty_player() {
    let mut bench = Bench::open("last");
    bench.play(SONG);
    bench.script("const film = document.querySelector('#movie_player'), again = document.createElement('button');
        again.id = 'play-pause-button';
        again.onclick = () => { film.className = 'playing-mode'; Object.assign(video, {readyState: 4, duration: 240}); video.play(); };
        bar.append(again);
        advertise(true); title('Buy this'); fire('playing')");
    bench.until("the advertisement", |bench| bench.youtube.advert());
    // The site's bar takes its own mark off after the player has said the last word.
    bench.script("film.className = 'ended-mode'; title('Test song');
        Object.assign(video, {readyState: 0, currentTime: 0, duration: NaN, paused: true});
        fire('emptied'); bar.removeAttribute('is-advertisement')");
    bench.until("the song that is left there", |bench| bench.song().1 == "Test song");
    assert_eq!((bench.youtube.advert(), bench.playback()), (false, Playback::Loading), "there may be another one behind it");
    bench.until("its end", |bench| bench.playback() == Playback::Paused);
    bench.press(Command::TogglePlayPause);
    bench.until("the song again", |bench| bench.youtube.wake_at().is_none() && bench.playback() == Playback::Playing);
    println!("ok: the last song is played again from an empty player");
}

/// Some accounts have it since December 2026, and none of the older one's marks are on it.
#[test]
fn the_sites_newer_bar_is_heard_and_pressed_in_windows_own_web_view() {
    let mut bench = Bench::open("newer");
    bench.play(SONG);
    bench.script(&format!("{NEWER} video.play()"));
    bench.state.settings.youtube_original = false;
    // Tint's bar is there instead.
    bench.answers("getComputedStyle(layout.querySelector('[slot=player-bar]')).display", "none");
    assert_eq!((bench.song().1, bench.youtube.sounds(), bench.state.youtube.site_bar), ("Test song", true, false));
    for (command, title) in [(Command::Next, "next"), (Command::Previous, "previous")] {
        bench.script("document.title = ''; video.currentTime = 1; fire('seeked')");
        bench.rest();
        bench.press(command);
        bench.rest();
        assert_eq!(bench.script("document.title"), title);
    }
    bench.press(Command::Shuffle);
    bench.press(Command::CycleRepeat);
    bench.until("its repeat", |bench| bench.state.player.transport.repeat == Repeat::Context);
    let uri = bench.song().0.to_owned();
    bench.send(Intent::SetLiked { uri, liked: true });
    bench.until("its like", |bench| bench.state.player.liked == Some(true));
    assert_eq!(bench.script("[at(45468).ariaPressed, at(51548).ariaPressed, heart.ariaPressed].join()"), "true,true,true");
    bench.send(Intent::Volume(0.9));
    bench.answers("[video.volume.toFixed(4), range.value].join()", "0.5007,50");
    assert_eq!(bench.state.player.volume, 0.9);
    println!("ok: the newer bar is heard and pressed as the older one is");
}
