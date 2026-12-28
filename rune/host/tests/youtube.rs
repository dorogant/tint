//! The Mac's web view and the script in it, tried on a made-up page.
//!
//! A web view belongs to the main thread, which a `#[test]` never gets, so this
//! has no harness: it runs from top to bottom and stops at what is wrong. The page
//! is a string whose own policy forbids it to load anything, its store is gone when
//! it ends, it is in no window, and its player is a `<video>` with nothing in it.
//! The real site is never asked for. What that leaves unproved is what the site
//! itself does: its markup, its sign-in, and its sound.

// The app's own files, of which this uses a part.
#![allow(dead_code, unused_imports)]

#[path = "../src/vault.rs"]
mod vault;
/// What `vault` calls the Mac's caches by. This test keeps nothing there.
const ID: &str = "com.example.tint-test";
#[path = "../src/youtube.rs"]
mod youtube;

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("the Mac's web view is tried on a Mac");
}

#[cfg(target_os = "macos")]
mod mac {
    use crate::vault::Vault;
    use crate::youtube::made_up::{NEWER, PAGE, PLAYER, SONG};
    use crate::youtube::{YouTube, system::Web};
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Sel};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEvent, NSEventModifierFlags, NSEventType, NSMenu, NSMenuItem, NSView,
        NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSError, NSPoint, NSRect, NSRunLoop, NSSize, NSString, NSURL, NSURLRequest};
    use objc2_web_kit::{WKContentWorld, WKWebView, WKWebsiteDataStore};
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use tint_ui::app::{Intent, State};
    use tint_ui::navigation::Service;
    use tint_ui::transport::{Command, Playback, Repeat};
    use tint_ui::youtube::{Action, Place, Stage};

    struct Bench {
        youtube: YouTube,
        state: State,
        view: Retained<WKWebView>,
        browsed: Rc<RefCell<Vec<String>>>,
        /// How often the web view asked for a poll.
        woken: Arc<AtomicUsize>,
        /// The window's own keys, pressed in the page.
        pressed: Vec<Command>,
        folder: PathBuf,
        began: Instant,
        mtm: MainThreadMarker,
    }

    impl Bench {
        fn open(mtm: MainThreadMarker) -> Bench {
            let folder = std::env::temp_dir().join(format!("tint-rune-web-{}", std::process::id()));
            let views: Rc<RefCell<Vec<Retained<WKWebView>>>> = Rc::default();
            let browsed: Rc<RefCell<Vec<String>>> = Rc::default();
            let (made, sent) = (views.clone(), browsed.clone());
            let mut youtube = YouTube::with(
                Vault::at(folder.clone()),
                Box::new(move |place| {
                    // SAFETY: on the main thread, as `mtm` proves.
                    let store = unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) };
                    // The app's web view, but for the store, and without the site asked for.
                    let web = Web::new(&place, store, mtm)?;
                    made.borrow_mut().push(web.view.clone());
                    Some(Box::new(web))
                }),
                Box::new(move |url| sent.borrow_mut().push(url.to_owned())),
            );
            let woken = Arc::new(AtomicUsize::new(0));
            let count = woken.clone();
            youtube.start(Arc::new(move || {
                count.fetch_add(1, Ordering::Relaxed);
            }));
            let mut state = State::default();
            state.nav.show_service(Service::YouTubeMusic);
            youtube.send(&mut state, Intent::YouTube(Action::Open));
            let view = views.borrow_mut().pop().expect("a web view in the slot");
            Bench { youtube, state, view, browsed, woken, pressed: Vec::new(), folder, began: Instant::now(), mtm }
        }

        /// A frame of the window's: what WebKit has to say, and then a poll.
        fn frame(&mut self) {
            let soon = NSDate::dateWithTimeIntervalSinceNow(0.01);
            // SAFETY: a constant of Foundation's.
            NSRunLoop::mainRunLoop().runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &soon);
            self.state.now = self.began.elapsed().as_secs_f64();
            self.youtube.hear(&mut self.state);
            while let Some(Intent::Transport(command)) = self.youtube.pressed() {
                self.pressed.push(command);
            }
            self.youtube.show(&mut self.state);
        }

        fn until(&mut self, what: &str, done: impl Fn(&Bench) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(20);
            while !done(self) {
                assert!(Instant::now() < deadline, "still waiting for {what}");
                self.frame();
            }
        }

        /// Long enough for what shouldn't come to have come.
        fn rest(&mut self) {
            let end = Instant::now() + Duration::from_millis(150);
            while Instant::now() < end {
                self.frame();
            }
        }

        fn load(&mut self, address: &str) {
            let url = NSURL::URLWithString(&NSString::from_str(address)).expect("an address");
            let host = url.host().map(|host| host.to_string());
            self.state.youtube.host = None;
            // Taken for a navigation like any other, but for where the page comes from.
            unsafe { self.view.loadSimulatedRequest_responseHTMLString(&NSURLRequest::requestWithURL(&url), &NSString::from_str(PAGE)) };
            self.until(address, |bench| bench.state.youtube.host == host && !unsafe { bench.view.isLoading() });
            assert_eq!(self.state.youtube.stage, Stage::Ready);
        }

        fn evaluate(&mut self, text: &str, world: &WKContentWorld) -> String {
            let answer: Rc<RefCell<Option<String>>> = Rc::default();
            let kept = answer.clone();
            let done = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
                // SAFETY: WebKit hands over live objects or null, on the main thread.
                let (value, error) = unsafe { (value.as_ref(), error.as_ref()) };
                let said = value.and_then(|value| value.downcast_ref::<NSString>()).map(|text| text.to_string());
                *kept.borrow_mut() = Some(match error {
                    Some(error) => format!("{error:?}"),
                    None => said.unwrap_or_default(),
                });
            });
            unsafe { self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(&NSString::from_str(text), None, world, Some(&done)) };
            self.until(text, |_| answer.borrow().is_some());
            answer.take().unwrap()
        }

        /// In the script's own world.
        fn script(&mut self, text: &str) -> String {
            let world = unsafe { WKContentWorld::defaultClientWorld(self.mtm) };
            self.evaluate(text, &world)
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
    }

    define_class!(
        /// Rune's view as far as the keyboard goes: it takes every order that comes up to it for its own. And a menu's
        /// item is for it, which it counts.
        // SAFETY: NSView may be subclassed on the main thread, and this has no `Drop` of its own.
        #[unsafe(super(NSView))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Cell<usize>]
        struct Greedy;

        impl Greedy {
            #[unsafe(method(doCommandBySelector:))]
            fn order(&self, _: Sel) {}

            #[unsafe(method(undo:))]
            fn undo(&self, _: Option<&AnyObject>) {}

            #[unsafe(method(redo:))]
            fn redo(&self, _: Option<&AnyObject>) {}

            #[unsafe(method(chosen:))]
            fn chosen(&self, _: Option<&AnyObject>) {
                self.ivars().set(self.ivars().get() + 1);
            }
        }
    );

    pub fn run() {
        let mtm = MainThreadMarker::new().expect("the main thread");
        let app = NSApplication::sharedApplication(mtm);
        // Nothing in the Dock and nothing in front.
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        let mut bench = Bench::open(mtm);

        let slot = bench.state.youtube.slot.clone().expect("a slot");
        assert!(slot.is_backed() && !slot.in_window());
        assert!(unsafe { bench.view.superview() }.is_some() && bench.view.isHidden(), "nothing to see until there is a page");
        bench.load("https://accounts.google.com/signin");
        assert!(!bench.view.isHidden() && !bench.state.youtube.can_go_back);
        let name = bench.script("navigator.userAgent");
        assert!(name.starts_with("Mozilla/5.0 (Macintosh;") && name.contains(" Version/") && name.ends_with(" Safari/605.1.15"), "{name}");
        assert_eq!(bench.script("typeof window.tintControl"), "undefined");
        assert_eq!(bench.script(&format!("{PLAYER} video.play(); typeof window.tintControl")), "undefined");
        bench.rest();
        assert!(!bench.youtube.sounds());
        println!("ok: a sign-in page is shown under Safari's name, and neither heard nor pressed");

        // As Google looks for it: in the page's own world, before anything of the page's has run.
        let page = unsafe { WKContentWorld::pageWorld(mtm) };
        const PASSKEYS: &str = "['PublicKeyCredential' in window, typeof PublicKeyCredential, typeof navigator.credentials].join()";
        assert_eq!(bench.evaluate(PASSKEYS, &page), "false,undefined,object");
        assert!(!bench.state.youtube.passkey);
        for (step, waits) in [("challenge/pk?TL=a", true), ("challenge/pwd", false), ("challenge/sk", true), ("challenge/selection", false)] {
            // Google goes from step to step without loading a page.
            bench.evaluate(&format!("history.pushState({{}}, '', '/v3/signin/{step}'); ''"), &page);
            bench.until(step, |bench| bench.state.youtube.passkey == waits);
        }
        for host in ["accounts.youtube.com", "accounts.google.de", "accounts.google.com.ua"] {
            bench.load(&format!("https://{host}/signin"));
            assert_eq!(bench.evaluate(PASSKEYS, &page), "false,undefined,object", "{host}");
        }
        println!("ok: Google's sign-in finds no passkeys to ask for, and a page that waits for one is told from the others");

        // Between Google's own pages there is a way back.
        assert!(bench.state.youtube.can_go_back && unsafe { bench.view.allowsBackForwardNavigationGestures() });
        bench.load(SONG);
        bench.until("no way back to Google's pages", |bench| !bench.state.youtube.can_go_back);
        assert!(!unsafe { bench.view.allowsBackForwardNavigationGestures() } && unsafe { bench.view.canGoBack() }, "two fingers would go there");
        assert_eq!(bench.evaluate(PASSKEYS, &page), "true,function,object", "the site itself is left as it is");
        assert!(bench.state.youtube.came_in && !bench.state.youtube.signing_in);
        assert_eq!(bench.evaluate("typeof window.tintControl + typeof window.webkit?.messageHandlers?.tintMusic", &page), "undefinedundefined");
        bench.until("whether somebody is signed in", |bench| bench.state.youtube.signed_in == Some(false));
        assert_eq!(bench.script(PLAYER), "function");
        bench.rest();
        assert!(!bench.youtube.sounds(), "a page that hasn't played hasn't the sound");
        bench.script("video.play(); ''");
        bench.until("the song", |bench| bench.playback() == Playback::Playing);
        assert_eq!(bench.song(), ("ytmusic:track:01234abc-_Z", "Test song"));
        let player = &bench.state.player;
        assert_eq!((player.service, player.liked, player.duration_ms()), (Service::YouTubeMusic, Some(false), 240_000.0));
        assert_eq!((player.track.as_ref().unwrap().artist_line().as_str(), player.clock.position_ms, player.transport.shuffle), ("Singer", 1250.0, None));
        let first = player.generation;
        bench.script("fire('waiting'); ''");
        bench.until("the wait", |bench| bench.playback() == Playback::Loading);
        bench.script("fire('playing'); ''");
        bench.until("the sound again", |bench| bench.playback() == Playback::Playing);
        bench.script("video.pause(); ''");
        bench.until("the pause", |bench| bench.playback() == Playback::Paused);
        assert_eq!(bench.state.player.generation, first, "one song all along");
        println!("ok: the page can't see the script, and its song, pauses and waits reach the bar");

        // Between the site's own pages there is a way back, and none past the first of them.
        for _ in 0..2 {
            bench.script("history.pushState({}, '', '/explore'); ''");
            bench.until("a page of the site's to go back to", |bench| bench.state.youtube.can_go_back);
            assert!(unsafe { bench.view.allowsBackForwardNavigationGestures() });
            bench.send(Intent::YouTube(Action::Back));
            bench.until("the first of them again", |bench| !bench.state.youtube.can_go_back);
            assert_eq!(bench.script("location.href"), SONG);
        }
        // However it is asked for, nothing leads from the song back to the sign-in.
        bench.evaluate("history.back(); ''", &page);
        bench.rest();
        unsafe { bench.view.goBack() };
        bench.rest();
        assert_eq!(bench.script("typeof video"), "object", "the page is the one the song is on");
        assert_eq!(bench.state.youtube.host.as_deref(), Some("music.youtube.com"));
        assert_eq!((bench.song().0, bench.state.player.generation), ("ytmusic:track:01234abc-_Z", first));
        println!("ok: Back goes through the site's own pages and never to those of the sign-in, and the song stays");

        bench.send(Intent::Seek { generation: first, position_ms: 12_500.0 });
        bench.send(Intent::Volume(0.5));
        bench.press(Command::Next);
        // What is only on its way shows as a song that loads.
        assert_eq!(bench.playback(), Playback::Loading);
        bench.script("video.play(); ''");
        bench.until("the start", |bench| bench.youtube.wake_at().is_none() && bench.playback() == Playback::Playing);
        bench.press(Command::TogglePlayPause);
        // WebKit pauses what plays, and this only pretends to.
        bench.script("video.pause(); ''");
        bench.until("the pause", |bench| bench.youtube.wake_at().is_none() && bench.playback() == Playback::Paused);
        bench.press(Command::TogglePlayPause);
        assert_eq!(bench.playback(), Playback::Playing, "shown at once");
        bench.until("the page's word for it", |bench| bench.youtube.wake_at().is_none());
        let half = (1000f64.sqrt() - 1.0) / 999.0;
        assert_eq!(bench.script(&format!("[video.currentTime, Math.abs(video.volume - {half}) < 1e-6, document.title, video.paused].join()")), "12.5,true,next,false");
        bench.send(Intent::YouTube(Action::Search));
        assert_eq!(bench.script("document.activeElement.parentNode.localName"), "ytmusic-search-box");
        println!("ok: a seek, the volume, Next, a start and the search field are the page's own");

        let shown = "[document.documentElement.hasAttribute('tint-look'), getComputedStyle(document.querySelector('ytmusic-player-bar')).display !== 'none'].join()";
        assert_eq!(bench.script(shown), "false,true", "as the site draws it");
        bench.state.settings.youtube_original = false;
        // Pressed, its menu moves the mark and the address, as the site's does.
        bench.script("const entries = [...document.querySelectorAll('ytmusic-guide-entry-renderer')];
            entries.forEach((entry, at) => entry.onclick = () => {
                history.pushState(null, '', ['/', '/explore', '/library'][at]);
                entries.forEach(other => other.toggleAttribute('active', other === entry));
            }); ''");
        for place in [Place::Explore, Place::Library, Place::Home] {
            bench.send(Intent::YouTube(Action::Go(place)));
            bench.until("the site's own menu", |bench| bench.state.youtube.place == Some(place));
        }
        assert_eq!(bench.script(shown), "true,false", "Tint's bar is there instead");
        assert_eq!(bench.script("const next = bar.querySelector('.next-button'); advertise(true); next.remove(); fire('durationchange'); ''"), "");
        bench.until("an advertisement without Next", |bench| bench.youtube.advert());
        assert_eq!(bench.script(shown), "true,true", "an advertisement keeps the bar it comes with");
        assert_eq!(bench.script("advertise(false); bar.remove(); fire('playing'); ''"), "");
        bench.until("the song before its controls", |bench| !bench.youtube.advert());
        assert!(!bench.state.youtube.strange && !bench.state.youtube.site_bar);
        assert_eq!(bench.script("document.body.append(bar); fire('playing'); ''"), "");
        bench.until("the site's bar without Next", |bench| bench.state.youtube.site_bar);
        assert_eq!(bench.script(shown), "true,true", "the player alone uses the site's controls");
        assert!(!bench.state.youtube.strange && bench.state.youtube.place == Some(Place::Home));
        assert_eq!(bench.script("bar.append(next); ''"), "");
        bench.until("Tint's bar without a reload", |bench| !bench.state.youtube.site_bar);
        assert_eq!(bench.script(shown), "true,false");
        assert_eq!(bench.playback(), Playback::Playing, "none of it stopped the music");
        assert_eq!(bench.state.player.generation, first);
        bench.state.settings.youtube_original = true;
        bench.rest();
        assert_eq!(bench.script(shown), "false,true");
        println!("ok: Tint's look goes on and comes off, and the sidebar presses the site's own menu");

        bench.press(Command::CycleRepeat);
        bench.press(Command::Shuffle);
        bench.send(Intent::SetLiked { uri: "ytmusic:track:01234abc-_Z".into(), liked: true });
        bench.until("the bar's marks", |bench| bench.state.player.transport.repeat == Repeat::Context && bench.state.player.liked == Some(true));
        bench.press(Command::CycleRepeat);
        bench.until("repeat one", |bench| bench.state.player.transport.repeat == Repeat::Track);
        assert_eq!(bench.script("bar.dataset.shuffled"), "1");
        assert!(!bench.youtube.advert());
        bench.script("advertise(true); document.title = ''; fire('durationchange'); ''");
        bench.until("the advertisement", |bench| bench.youtube.advert());
        bench.send(Intent::Seek { generation: first, position_ms: 99_000.0 });
        bench.press(Command::Next);
        assert_eq!(bench.script("[video.currentTime, document.title].join()"), "12.5,");
        bench.script("advertise(false); fire('durationchange'); ''");
        bench.until("the song after it", |bench| !bench.youtube.advert());
        bench.press(Command::Next);
        assert_eq!(bench.script("document.title"), "next");
        println!("ok: repeat, shuffle and a like are pressed on the site's bar and read back, and an advertisement is told from a song and can't be passed");

        // The site stops a page that nobody has touched for a while, and goes by these. A click made by script is none of them.
        bench.script("let touched = 0; for (const name of ['keydown', 'keyup', 'mousedown', 'mouseup']) document.addEventListener(name, () => touched++); ''");
        bench.press(Command::Next);
        bench.send(Intent::Seek { generation: first, position_ms: 12_500.0 });
        bench.send(Intent::Volume(0.6));
        assert_eq!(bench.script("String(touched)"), "3");

        let loud = "[video.volume.toFixed(4), knob.getAttribute('value'), video.muted].join()";
        // The site sets its own volume with the next song and in the middle of one. It doesn't always say so.
        bench.send(Intent::Volume(0.7));
        assert_eq!(bench.script(loud), "0.1250,37,false", "the site's slider goes along");
        for said in ["", "video.volume = 1; setTimeout(() => fire('volumechange')); ''", "video.volume = 1; fire('timeupdate'); ''"] {
            bench.script(said);
            bench.rest();
            assert_eq!(bench.script(loud), "0.1250,37,false", "{said}");
        }
        assert_eq!(bench.state.player.volume, 0.7);
        // Quieter by a key of the site's, muted by it and back.
        bench.script("slide(27); ''");
        bench.until("the site's own volume", |bench| bench.state.player.volume < 0.65);
        assert_eq!(bench.script(loud), "0.0700,27,false");
        let quieter = bench.state.player.volume;
        assert_eq!(bench.state.settings.volume, quieter);
        bench.script("mute(true); ''");
        bench.until("its mute", |bench| bench.state.player.volume == 0.0);
        bench.script("mute(false); ''");
        bench.until("the sound", |bench| bench.state.player.volume > 0.0);
        assert_eq!((bench.state.player.volume, bench.script(loud).as_str()), (quieter, "0.0700,27,false"));
        // And muted by Tint, below the first of the site's steps, and at the top.
        for (level, heard) in [(0.0, "0.0000,0,true"), (0.2, "0.0030,2,false"), (1.0, "1.0000,100,false")] {
            bench.send(Intent::Volume(level));
            bench.rest();
            assert_eq!((bench.script(loud).as_str(), bench.state.player.volume), (heard, level));
        }
        let quiet = bench.woken.load(Ordering::Relaxed);
        bench.script("for (let second = 1; second < 20; second++) bar.querySelector('#progress-bar').setAttribute('value', second); ''");
        bench.rest();
        assert_eq!(bench.woken.load(Ordering::Relaxed), quiet, "the site's progress bar says nothing");
        println!("ok: the site's volume slider moves Tint's, and its other slider wakes nothing");

        // The page is the song's only while the site shows it. The song goes on without it.
        bench.script("history.pushState({}, '', '/library'); fire('durationchange'); ''");
        bench.rest();
        assert_eq!((bench.song().0, bench.state.player.generation), ("ytmusic:track:01234abc-_Z", first));
        bench.script("touched = 0; title('Next song'); fire('durationchange'); ''");
        bench.until("the next song", |bench| bench.song().1 == "Next song");
        bench.rest();
        assert_eq!(bench.script("String(touched)"), "0", "told the volume again, the page wasn't touched by anybody");
        assert!(bench.song().0.starts_with("ytmusic:player:"), "a song without a number goes by its name");
        assert_eq!(bench.state.player.generation, first + 1);
        bench.script("video.ended = true; video.paused = true; fire('ended'); ''");
        bench.until("its end", |bench| bench.playback() == Playback::Paused);
        bench.script("video.currentTime = 0; video.play(); ''");
        bench.until("it again", |bench| bench.playback() == Playback::Playing);
        assert_eq!((bench.state.player.generation, bench.state.player.clock.position_ms), (first + 2, 0.0));
        // Meant for the song before, as a press that was on its way when it ended is.
        bench.script("document.title = ''; for (const action of ['seek', 'next', 'previous', 'like']) tintControl(action, 77, 1); ''");
        assert_eq!(bench.script("[video.currentTime, document.title, like.getAttribute('like-status')].join()"), "0,,LIKE");
        bench.script("tintControl('next', 0, 3); ''");
        assert_eq!(bench.script("document.title"), "next");
        println!("ok: every start is counted once, and a press meant for the last song does nothing to the next");

        // Wherever the site is, its player links to the song it plays, and goes on to the next a moment before its name is there.
        bench.script("const link = document.querySelector('.ytp-title-link'); link.href = 'https://music.youtube.com/watch?v=11234abc-_Z'; video.pause(); ''");
        bench.rest();
        assert_eq!(bench.state.player.generation, first + 2, "one song, and not two");
        bench.script("title('Third song'); video.play(); ''");
        bench.until("the third song", |bench| bench.song().1 == "Third song");
        assert_eq!((bench.song().0, bench.state.player.generation), ("ytmusic:track:11234abc-_Z", first + 3));
        bench.script("title('Fourth song'); fire('durationchange'); ''");
        bench.until("the fourth song", |bench| bench.song().1 == "Fourth song");
        assert!(bench.song().0.starts_with("ytmusic:player:"), "the last song's link isn't its own");
        bench.script("advertise(true); link.href = 'https://music.youtube.com/watch?v=99999abc-_Z'; title('Fifth song'); fire('durationchange'); ''");
        bench.until("the fifth song", |bench| bench.song().1 == "Fifth song");
        assert!(bench.song().0.starts_with("ytmusic:player:"), "nor is an advertisement's");
        bench.script("advertise(false); link.href = 'https://music.youtube.com/watch?v=51234abc-_Z'; video.currentTime = 2; fire('durationchange'); ''");
        bench.until("its number", |bench| bench.song().0 == "ytmusic:track:51234abc-_Z");
        assert_eq!(bench.state.player.generation, first + 5, "the advertisement was no song of its own");
        println!("ok: a song has its number on whatever page the site shows");

        let first = bench.state.player.generation - 2;
        let key = |on: &str, key: &str, code: &str, more: &str| {
            format!("String({on}.dispatchEvent(new KeyboardEvent('keydown', {{key: '{key}', code: '{code}', bubbles: true, cancelable: true, {more}}})))")
        };
        bench.script("let heard = 0; document.addEventListener('keydown', () => { heard += 1; }); ''");
        for (name, command) in [("ArrowRight", Command::Next), ("ArrowLeft", Command::Previous)] {
            assert_eq!(bench.script(&key("document.querySelector('#guide')", name, name, "")), "false");
            bench.until(name, |bench| !bench.pressed.is_empty());
            assert_eq!(std::mem::take(&mut bench.pressed), [command]);
        }
        // Held down it asks once. Up and down scroll, which is the browser's.
        assert_eq!(bench.script(&key("document.body", "ArrowRight", "ArrowRight", "repeat: true")), "false");
        assert_eq!(bench.script(&key("document.body", "ArrowDown", "ArrowDown", "")), "true");
        assert_eq!(bench.script("String(heard)"), "0", "the site walks from tile to tile with them");
        // The song's time and the volume move on with them once they were pressed. F is still the search's.
        bench.script("document.querySelector('#progress-bar').setAttribute('role', 'slider'); ''");
        for name in ["ArrowRight", "ArrowLeft", "ArrowUp"] {
            assert_eq!(bench.script(&key("document.querySelector('#progress-bar')", name, name, "")), "true");
        }
        assert_eq!(bench.script("const reached = heard; heard = 0; String(reached)"), "3");
        assert_eq!(bench.script(&key("document.querySelector('#progress-bar')", "f", "KeyF", "")), "false");
        // What is typed in keeps them, and so does whoever goes about with Tab.
        assert_eq!(bench.script(&key("document.querySelector('input')", "ArrowRight", "ArrowRight", "")), "true");
        assert_eq!(bench.script(&key("document.querySelector('input')", "f", "KeyF", "")), "true");
        assert_eq!(bench.script(&key("document.body", "Tab", "Tab", "")), "true");
        assert_eq!(bench.script(&key("document.body", "ArrowRight", "ArrowRight", "")), "true");
        assert_eq!(bench.script("String(heard)"), "4");
        // With ⌘, or Ctrl on Windows, they are the menu's keys for the same, wherever the keyboard is but where one types.
        let menu = if cfg!(target_os = "macos") { "metaKey: true" } else { "ctrlKey: true" };
        for (name, command) in [("ArrowRight", Command::Next), ("ArrowLeft", Command::Previous)] {
            assert_eq!(bench.script(&key("document.querySelector('#progress-bar')", name, name, menu)), "false");
            bench.until(name, |bench| !bench.pressed.is_empty());
            assert_eq!(std::mem::take(&mut bench.pressed), [command]);
            assert_eq!(bench.script(&key("document.querySelector('input')", name, name, menu)), "true");
        }
        assert_eq!(bench.script(&key("document.body", "f", "KeyF", menu)), "true", "the menu's own");
        assert_eq!(bench.script(&key("document.body", "ArrowRight", "ArrowRight", "altKey: true")), "true");
        bench.rest();
        assert!(bench.pressed.is_empty());
        bench.script("document.dispatchEvent(new PointerEvent('pointerdown')); ''");
        bench.script("document.activeElement.blur(); document.querySelector('input').value = 'last time'; ''");
        // On a Ukrainian keyboard the key has another letter.
        assert_eq!(bench.script(&key("document.body", "а", "KeyF", "")), "false");
        assert_eq!(bench.script("[document.activeElement.localName, getSelection().toString()].join()"), "input,last time");
        // Still down it writes nothing there. Pressed again it is a letter like any other, and so it is held.
        assert_eq!(bench.script(&key("document.querySelector('input')", "а", "KeyF", "repeat: true")), "false");
        assert_eq!(bench.script(&key("document.querySelector('input')", "а", "KeyF", "")), "true");
        assert_eq!(bench.script(&key("document.querySelector('input')", "а", "KeyF", "repeat: true")), "true");
        // Pressed in Tint's window, it is held down in here all the same.
        bench.send(Intent::YouTube(Action::Search));
        assert_eq!(bench.script(&key("document.querySelector('input')", "f", "KeyF", "repeat: true")), "false");
        assert_eq!(bench.script(&key("document.querySelector('input')", "o", "KeyO", "")), "true");
        assert_eq!(bench.script(&key("document.querySelector('input')", "f", "KeyF", "repeat: true")), "true");
        bench.rest();
        assert!(bench.pressed.is_empty());
        println!("ok: the arrows are the songs' in the page as well, and F goes to its search");

        // In a window that is never shown, with the keyboard in the page.
        let place = NSRect::new(NSPoint::ZERO, NSSize::new(400.0, 300.0));
        let greedy = Greedy::alloc(mtm).set_ivars(Cell::new(0));
        // SAFETY: NSView's and NSWindow's own beginnings. The window is let go by its last owner, which is this.
        let (greedy, window): (Retained<Greedy>, _) = unsafe {
            let window = NSWindow::alloc(mtm);
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(window, place, NSWindowStyleMask::Borderless, NSBackingStoreType::Buffered, false);
            window.setReleasedWhenClosed(false);
            (msg_send![super(greedy), initWithFrame: place], window)
        };
        window.setContentView(Some(&greedy));
        greedy.addSubview(&unsafe { bench.view.superview() }.expect("the slot's own view"));
        assert!(window.makeFirstResponder(Some(&bench.view)));
        let (bar, top, menu) = (NSMenu::new(mtm), NSMenuItem::new(mtm), NSMenu::new(mtm));
        // SAFETY: `Greedy` has the method, and lives longer than the menu is there.
        let item = unsafe { menu.addItemWithTitle_action_keyEquivalent(&NSString::from_str("Spotify"), Some(sel!(chosen:)), &NSString::from_str("1")) };
        unsafe { item.setTarget(Some(&greedy)) };
        top.setSubmenu(Some(&menu));
        bar.addItem(&top);
        app.setMainMenu(Some(&bar));
        let key = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::ZERO, NSEventModifierFlags::Command, 0.0, window.windowNumber(), None, &NSString::from_str("1"), &NSString::from_str("1"), false, 18,
        );
        assert!(window.performKeyEquivalent(&key.expect("a key")), "the page has it first");
        bench.until("the menu", |_| greedy.ivars().get() > 0);
        app.setMainMenu(None);
        bench.script("const field = document.querySelector('input'); field.value = ''; field.focus(); document.execCommand('insertText', false, 'abc'); ''");
        for (order, left) in [(sel!(undo:), ""), (sel!(redo:), "abc")] {
            // SAFETY: both orders take who gives them, or nobody.
            assert!(unsafe { bench.view.tryToPerform_with(order, None) });
            assert_eq!(bench.script("field.value"), left, "{order}");
        }
        println!("ok: a key with ⌘ that the page has no use for is the menu bar's, and Undo is the page's");

        bench.script("document.querySelector('#out').click(); ''");
        bench.until("the link", |bench| !bench.browsed.borrow().is_empty());
        bench.evaluate("location.href = 'https://example.com/sent'; ''", &page);
        // The buttons under Share open theirs by script. What a script opens by itself, with nothing pressed, goes nowhere.
        bench.evaluate("setTimeout(() => { open('https://example.com/unasked'); document.querySelector('#out').click(); }, 1200); ''", &page);
        bench.evaluate("open('https://example.com/shared', '_blank'); ''", &page);
        bench.until("what a script opens", |bench| bench.browsed.borrow().len() == 3);
        assert_eq!(*bench.browsed.borrow(), ["https://example.com/elsewhere", "https://example.com/shared", "https://example.com/elsewhere"]);
        assert!(bench.youtube.sounds() && bench.state.youtube.host.as_deref() == Some("music.youtube.com"));
        println!("ok: a link out goes to the browser, a page that sends itself out goes nowhere, and the song plays on");

        bench.load(SONG);
        bench.script(&format!("{PLAYER} video.play(); ''"));
        // It counts its songs from one, and Tint goes on from its own.
        let again = first + 3;
        bench.until("the new page's song", |bench| bench.youtube.sounds() && bench.state.player.generation == again);
        // Kept by the web view and shown again: another page to Tint, though its script never stopped.
        bench.script("dispatchEvent(new PageTransitionEvent('pageshow', {persisted: true})); video.play(); ''");
        bench.until("the kept page's song", |bench| bench.state.player.generation == again + 1);
        println!("ok: a page loaded again, and one brought back, are heard as new");

        bench.load("https://music.youtube.com/");
        assert_eq!(bench.script(PLAYER), "function");
        bench.state.settings.youtube_original = false;
        bench.until("Home before the first song", |bench| bench.state.youtube.place == Some(Place::Home));
        // Back from another page, one the web view had kept is new to Tint and wears its look already.
        bench.state.youtube.place = None;
        bench.script("dispatchEvent(new PageTransitionEvent('pageshow', {persisted: true})); ''");
        bench.until("the place of a kept page", |bench| bench.state.youtube.place == Some(Place::Home));
        assert_eq!(bench.script("const next = bar.querySelector('.next-button'); next.remove(); video.play(); ''"), "");
        bench.until("the first song with the site's controls", |bench| bench.youtube.sounds() && bench.state.youtube.site_bar);
        assert_eq!(bench.script(shown), "true,true");
        assert!(!bench.state.youtube.strange && bench.state.youtube.place == Some(Place::Home));
        assert_eq!(bench.script("bar.append(next); ''"), "");
        bench.until("Tint's controls on Home", |bench| !bench.state.youtube.site_bar);
        bench.press(Command::Next);
        assert_eq!(bench.script("document.title"), "next");
        assert_eq!(bench.script(shown), "true,false");
        bench.state.settings.youtube_original = true;
        bench.rest();
        println!("ok: starting a song on Home before Next arrives keeps Tint's look");

        // The bar that some accounts have since December 2026.
        bench.load("https://music.youtube.com/");
        assert_eq!(bench.script(PLAYER), "function");
        bench.script(&format!("{NEWER} video.play(); ''"));
        bench.state.settings.youtube_original = false;
        bench.until("a song on the newer bar", |bench| bench.youtube.sounds() && bench.state.youtube.place == Some(Place::Home));
        let shown = "[document.documentElement.hasAttribute('tint-look'), getComputedStyle(layout.querySelector('[slot=player-bar]')).display !== 'none'].join()";
        assert_eq!(bench.script(shown), "true,false", "Tint's bar is there instead");
        for (command, title) in [(Command::Next, "next"), (Command::Previous, "previous")] {
            bench.script("document.title = ''; video.currentTime = 1; fire('seeked'); ''");
            bench.rest();
            bench.press(command);
            assert_eq!(bench.script("document.title"), title);
        }
        bench.press(Command::Shuffle);
        assert_eq!(bench.script("at(45468).ariaPressed"), "true");
        for repeat in [Repeat::Context, Repeat::Track, Repeat::Off, Repeat::Context, Repeat::Track, Repeat::Off] {
            bench.press(Command::CycleRepeat);
            bench.until("the newer bar's repeat", |bench| bench.state.player.transport.repeat == repeat);
        }
        assert_eq!(bench.state.player.liked, Some(false));
        let uri = bench.song().0.to_owned();
        bench.send(Intent::SetLiked { uri, liked: true });
        bench.until("the newer bar's like", |bench| bench.state.player.liked == Some(true));
        assert_eq!(bench.script("heart.ariaPressed"), "true");
        let loud = "[video.volume.toFixed(4), range.value].join()";
        bench.send(Intent::Volume(0.7));
        bench.rest();
        assert_eq!((bench.script(loud).as_str(), bench.state.player.volume), ("0.1250,13", 0.7));
        // Its keys move the slider by the older bar's steps, so the number on it isn't the volume.
        bench.script("site.volume = 7; sound(); range.setAttribute('aria-valuenow', '27'); ''");
        bench.until("the newer bar's volume", |bench| bench.state.player.volume == quieter);
        assert_eq!(bench.script(loud), "0.0700,13");
        bench.script("range.value = 0; range.dispatchEvent(new Event('input')); ''");
        bench.until("the newer bar slid to nothing", |bench| bench.state.player.volume == 0.0);
        bench.rest();
        assert_eq!(bench.script(loud), "0.0000,0");
        bench.script("range.value = 40; range.dispatchEvent(new Event('input')); ''");
        bench.until("the sound", |bench| bench.state.player.volume > 0.0);
        bench.rest();
        assert_eq!(bench.script(loud), "0.4000,40");
        bench.script("tintControl('page', 0); ''");
        assert_eq!(bench.script("String(layout.hasAttribute('player-page-open'))"), "true");
        println!("ok: the site's newer bar is pressed and read as the older one is, in any language");

        bench.script("document.title = ''; film.classList.add('ad-showing'); fire('durationchange'); ''");
        bench.until("its advertisement", |bench| bench.youtube.advert());
        assert_eq!(bench.script(shown), "true,true", "with whatever the advertisement has on the site's bar");
        let before = bench.script("String(video.currentTime)");
        let generation = bench.state.player.generation;
        bench.send(Intent::Seek { generation, position_ms: 99_000.0 });
        bench.press(Command::Next);
        bench.script("for (let song = 1; song < 30; song++) { tintControl('next', 0, song); tintControl('seek', 99, song); } ''");
        assert_eq!(bench.script("[video.currentTime, document.title].join()"), format!("{before},"));
        bench.script("film.classList.remove('ad-showing'); fire('durationchange'); ''");
        bench.until("the song after its advertisement", |bench| !bench.youtube.advert() && !bench.state.youtube.site_bar);
        assert_eq!(bench.script(shown), "true,false");
        println!("ok: an advertisement on the newer bar is told from a song and can't be passed");

        // And one that nobody has seen yet: better the site's own than a Next that does nothing.
        bench.script("mini.remove(); layout.insertAdjacentHTML('beforeend', '<ytmusic-next-year slot=\"player-bar\">Next</ytmusic-next-year>'); fire('playing'); ''");
        bench.until("a bar unknown to Tint", |bench| bench.state.youtube.site_bar);
        assert_eq!(bench.script(shown), "true,true");
        bench.state.settings.youtube_original = true;
        bench.rest();
        println!("ok: a bar that Tint doesn't know stays in sight");

        // Windows' web view has one world, and `chrome.webview` for words both ways. A
        // stand-in for that in the page's own world has the script take the way it takes there.
        // The Mac's script is in the page as well: it gets a volume to hold that isn't the player's.
        bench.load(SONG);
        bench.script("Object.defineProperty(document.querySelector('video'), 'volume', {value: 1, writable: true}); ''");
        bench.evaluate("const sent = []; window.chrome = {webview: Object.assign(new EventTarget(), {postMessage: text => sent.push(text)})};
            Object.defineProperty(window, 'navigation', {value: Object.assign(new EventTarget(), {canGoBack: false})}); ''", &page);
        bench.evaluate(&format!("{}; ''", include_str!("../src/youtube/page.js")), &page);
        // Which of the pages before this one are the site's, only the page can tell there.
        const BACK: &str = "sent.map(JSON.parse).flatMap(({back}) => back ?? []).join()";
        assert_eq!(bench.evaluate(BACK, &page), "false");
        assert_eq!(bench.evaluate(&format!("navigation.canGoBack = true; navigation.dispatchEvent(new Event('currententrychange')); {BACK}"), &page), "false,true");
        assert_eq!(bench.evaluate(PLAYER, &page), "undefined", "the site finds nothing to press there");
        // As `windows.rs` writes them. The last seek is for a song that isn't on.
        let words: Vec<String> = [("play", 0.0, 0u64), ("seek", 30.5, 1), ("volume", 0.25, 1), ("next", 0.0, 1), ("seek", 77.0, 9), ("pause", 0.0, 0)].iter().map(|press| serde_json::to_string(press).unwrap()).collect();
        bench.evaluate("video.play(); ''", &page);
        bench.evaluate(&format!("for (const data of [{}]) chrome.webview.dispatchEvent(new MessageEvent('message', {{data}})); ''", words.join(", ")), &page);
        assert_eq!(bench.evaluate("[video.currentTime, video.volume, document.title, video.paused].join()", &page), "30.5,0.25,next,true");
        let said: serde_json::Value = serde_json::from_str(&bench.evaluate("sent.at(-1)", &page)).expect("a report");
        assert_eq!((said["state"].as_str(), said["seconds"].as_f64(), said["turn"].as_u64(), said["title"].as_str()), (Some("paused"), Some(30.5), Some(1), Some("Test song")));
        println!("ok: over Windows' messages the script says and does the same");

        // Turned down for the equalizer: what each player really plays at, and what the site is told.
        bench.evaluate("const real = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume').get, one = document.createElement('video');
            one.volume = 0.5; document.body.append(one);
            const word = (...data) => chrome.webview.dispatchEvent(new MessageEvent('message', {data}));
            const levels = (...all) => all.map(media => [real.call(media), media.volume].map(level => Number(level.toFixed(6))).join('/')).join(); ''", &page);
        let mut levels = |after: &str| bench.evaluate(&format!("{after}; levels(one)"), &page);
        assert_eq!(levels("word('hush', 1, 0)"), "0.5/0.5");
        assert_eq!(levels("word('hush', 0.001, 0)"), "0.0005/0.5");
        assert_eq!(levels("one.volume = 0.8"), "0.0008/0.8", "the site moves its slider");
        assert_eq!(levels("word('hush', 0.001, 0)"), "0.0008/0.8", "told twice");
        assert_eq!(levels("try { one.volume = 2 } catch (error) { document.title = error.name }"), "0.0008/0.8");
        assert_eq!(levels("word('hush', 1, 0)"), "0.8/0.8");
        assert_eq!(levels("word('hush', 0.001, 0)"), "0.0008/0.8");
        // It says when that is done, and whether it had to be: a moment ago counts, as it may not be heard yet.
        let mut said = |after: &str| bench.evaluate(&format!("{after}; (({{hushed, turned}}) => [hushed, turned].join())(JSON.parse(sent.at(-1)))"), &page);
        assert_eq!(said("sent.push('{}'); word('hush', 0.001, 0)"), ",", "nobody asked");
        assert_eq!(said("word('hush', 0.001, 7)"), "7,true");
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(said("one.volume = 0.6; one.volume = 0.8; word('hush', 0.001, 8)"), "8,false", "the site's slider isn't it");
        assert_eq!(said("real.call(one); document.body.append(document.createElement('audio')); word('hush', 0.001, 9)"), "9,true");
        // One that comes later is turned down as it starts, whoever has set its volume or hasn't.
        let later = "const two = document.createElement('video'), three = document.createElement('video'); three.volume = 0.25;
            for (const media of [two, three]) { document.body.append(media); media.dispatchEvent(new Event('play')); } levels(two, three)";
        assert_eq!(bench.evaluate(later, &page), "0.001/1,0.00025/0.25");
        assert_eq!(bench.evaluate("[document.title, Object.keys(HTMLMediaElement.prototype).includes('volume')].join()", &page), "IndexSizeError,true");
        // And one that never stands in the page, of which its events don't tell.
        let hidden = "const four = new Audio(), five = new Audio(); five.volume = 0.5; for (const media of [four, five]) media.play().catch(() => {}); levels(four, five)";
        assert_eq!(bench.evaluate(hidden, &page), "0.001/1,0.0005/0.5");
        assert_eq!(bench.evaluate("word('hush', 1, 0); levels(one, four, five)", &page), "0.8/0.8,1/1,0.5/0.5", "switched off, all of them are heard again");
        assert_eq!(bench.evaluate("word('hush', 0.001, 0); four.play().catch(() => {}); levels(one, four, five)", &page), "0.0008/0.8,0.001/1,0.0005/0.5");
        println!("ok: turned down for the equalizer, the page plays at a thousandth and the site finds the volume it set");

        let view = bench.view.clone();
        bench.send(Intent::YouTube(Action::SignOut));
        assert_eq!((bench.state.youtube.stage, bench.youtube.sounds()), (Stage::Clearing, false));
        assert!(unsafe { view.superview() }.is_none() && unsafe { view.navigationDelegate() }.is_none());
        bench.until("the site's data to be gone", |bench| bench.state.youtube.stage == Stage::Unopened);
        bench.rest();
        println!("ok: signing out ends the page and says when what it kept is gone");

        // Between two songs the site has nothing to pause, and starts the next whatever was said until then.
        let mut between = Bench::open(mtm);
        between.load(SONG);
        between.script(&format!("{PLAYER} video.play(); ''"));
        between.until("a song", |bench| bench.playback() == Playback::Playing);
        for goes_on in [false, true] {
            between.press(Command::Next);
            between.script("Object.assign(video, {readyState: 0, paused: true}); ''");
            between.press(Command::TogglePlayPause);
            if goes_on {
                between.press(Command::TogglePlayPause);
            }
            between.script(&format!("title('Song after {goes_on}'); video.readyState = 4; video.play(); ''"));
            let then = if goes_on { Playback::Playing } else { Playback::Paused };
            between.until("the song after", |bench| bench.youtube.wake_at().is_none() && bench.playback() == then && bench.song().1.starts_with("Song after"));
            assert_eq!(between.script("String(video.paused)"), (!goes_on).to_string());
            // It is one pause, and no more than that.
            between.script("video.play(); ''");
            between.until("the song itself", |bench| bench.playback() == Playback::Playing);
        }
        println!("ok: a pause between two songs is heard by the next");

        let mut quiet = Bench::open(mtm);
        quiet.load(SONG);
        quiet.script(&format!("{PLAYER} video.play(); ''"));
        quiet.until("a song", |bench| bench.youtube.sounds());
        quiet.youtube.stop();
        assert_eq!(quiet.script("video.play(); String(video.paused)"), "true");
        quiet.rest();
        assert!(!quiet.youtube.sounds());
        // Only a press of the listener's own ends that, and a script can't make one.
        quiet.script("document.dispatchEvent(new KeyboardEvent('keydown')); video.play(); ''");
        quiet.rest();
        assert!(!quiet.youtube.sounds());
        // Nor does another page, or the same one loaded again.
        quiet.load(SONG);
        quiet.script(&format!("{PLAYER} video.play(); ''"));
        quiet.rest();
        assert_eq!((quiet.youtube.sounds(), quiet.script("String(video.paused)").as_str()), (false, "true"));
        println!("ok: told to be quiet for Spotify, the site doesn't start again by itself");

        // A window that closes in the middle of a song.
        let folder = bench.folder.clone();
        let mut last = Bench::open(mtm);
        last.load(SONG);
        last.script(&format!("{PLAYER} video.play(); ''"));
        last.until("a song", |bench| bench.youtube.sounds());
        let view = last.view.clone();
        drop(last);
        assert!(unsafe { view.superview() }.is_none() && unsafe { view.navigationDelegate() }.is_none());
        bench.rest();
        let _ = std::fs::remove_dir_all(folder);
        println!("ok: a window that closes takes its page along");
    }
}
