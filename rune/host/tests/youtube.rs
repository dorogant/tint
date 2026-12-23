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
    use crate::youtube::{YouTube, system::Web};
    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSError, NSRunLoop, NSString, NSURL, NSURLRequest};
    use objc2_web_kit::{WKContentWorld, WKWebView, WKWebsiteDataStore};
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    use tint_ui::app::{Intent, State};
    use tint_ui::navigation::Service;
    use tint_ui::transport::{Command, Playback, Repeat};
    use tint_ui::youtube::{Action, Place, Stage};

    const SONG: &str = "https://music.youtube.com/watch?v=01234abc-_Z";

    /// The site's page as far as the script knows it.
    const PAGE: &str = r#"
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'">
        <ytmusic-app-layout><i id="content" class="ytmusic-app"></i></ytmusic-app-layout>
        <ytmusic-nav-bar><ytmusic-search-box><input></ytmusic-search-box></ytmusic-nav-bar>
        <i id="guide"><ytmusic-guide-entry-renderer active>Home</ytmusic-guide-entry-renderer>
          <ytmusic-guide-entry-renderer>Explore</ytmusic-guide-entry-renderer><ytmusic-guide-entry-renderer>Library</ytmusic-guide-entry-renderer></i>
        <ytmusic-player-bar repeat-mode="NONE"><span class="title">Test song</span><span class="byline"><a>Singer</a></span>
          <button class="next-button"></button><button class="previous-button"></button>
          <yt-icon-button class="repeat"></yt-icon-button><yt-icon-button class="shuffle"></yt-icon-button>
          <i id="like-button-renderer" like-status="INDIFFERENT"><i id="button-shape-like"><button></button></i></i>
          <i class="toggle-player-page-button"></i>
          <i id="progress-bar" value="0"></i><i id="volume-slider" value="100"></i></ytmusic-player-bar>
        <a id="out" href="https://example.com/elsewhere">Out</a>
        <video></video>
    "#;

    /// A player in the page that only pretends: it changes its marks and says so, as the site's does.
    const PLAYER: &str = r"
        const video = document.querySelector('video');
        Object.defineProperties(video, {
            paused: {value: true, writable: true}, ended: {value: false, writable: true}, duration: {value: 240},
            currentTime: {value: 1.25, writable: true}, volume: {value: 1, writable: true}
        });
        const fire = name => video.dispatchEvent(new Event(name));
        video.pause = () => { video.paused = true; fire('pause'); };
        video.play = () => { video.paused = false; video.ended = false; fire('playing'); };
        const bar = document.querySelector('ytmusic-player-bar'), like = bar.querySelector('#like-button-renderer');
        const title = text => bar.querySelector('.title').textContent = text;
        bar.querySelector('.next-button').onclick = () => document.title = 'next';
        bar.querySelector('.previous-button').onclick = () => document.title = 'previous';
        // Repeat steps its mode, the others flip a mark.
        bar.querySelector('.repeat').onclick = () => bar.setAttribute('repeat-mode', {NONE: 'ALL', ALL: 'ONE', ONE: 'NONE'}[bar.getAttribute('repeat-mode')]);
        bar.querySelector('.shuffle').onclick = () => bar.dataset.shuffled = (Number(bar.dataset.shuffled) || 0) + 1;
        like.querySelector('button').onclick = () => like.setAttribute('like-status', like.getAttribute('like-status') === 'LIKE' ? 'INDIFFERENT' : 'LIKE');
        video.pause();
        typeof window.tintControl;
    ";

    struct Bench {
        youtube: YouTube,
        state: State,
        view: Retained<WKWebView>,
        browsed: Rc<RefCell<Vec<String>>>,
        /// How often the web view asked for a poll.
        woken: Arc<AtomicUsize>,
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
            Bench { youtube, state, view, browsed, woken, folder, began: Instant::now(), mtm }
        }

        /// A frame of the window's: what WebKit has to say, and then a poll.
        fn frame(&mut self) {
            let soon = NSDate::dateWithTimeIntervalSinceNow(0.01);
            // SAFETY: a constant of Foundation's.
            NSRunLoop::mainRunLoop().runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &soon);
            self.state.now = self.began.elapsed().as_secs_f64();
            self.youtube.hear(&mut self.state);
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

    pub fn run() {
        let mtm = MainThreadMarker::new().expect("the main thread");
        // Nothing in the Dock and nothing in front.
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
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

        bench.load(SONG);
        bench.until("the page before to go back to", |bench| bench.state.youtube.can_go_back);
        let page = unsafe { WKContentWorld::pageWorld(mtm) };
        assert_eq!(bench.evaluate("typeof window.tintControl + typeof window.webkit?.messageHandlers?.tintMusic", &page), "undefinedundefined");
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

        bench.send(Intent::Seek { generation: first, position_ms: 12_500.0 });
        bench.send(Intent::Volume(0.5));
        bench.press(Command::Next);
        bench.press(Command::TogglePlayPause);
        bench.until("the start", |bench| bench.playback() == Playback::Playing);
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
        bench.script("bar.setAttribute('is-advertisement', ''); ''");
        assert_eq!(bench.script(shown), "true,true", "an advertisement keeps the bar it comes with");
        bench.script("bar.removeAttribute('is-advertisement'); ''");
        assert_eq!(bench.playback(), Playback::Playing, "none of it stopped the music");
        bench.script("const next = bar.querySelector('.next-button'); next.remove(); fire('playing'); ''");
        bench.until("a site whose bar can't be pressed", |bench| bench.state.youtube.strange);
        assert_eq!(bench.script(shown), "false,true", "stands as it is, with its own bar");
        bench.script("bar.append(next); ''");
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
        bench.script("bar.setAttribute('is-advertisement', ''); document.title = ''; fire('durationchange'); ''");
        bench.until("the advertisement", |bench| bench.youtube.advert());
        bench.send(Intent::Seek { generation: first, position_ms: 99_000.0 });
        bench.press(Command::Next);
        assert_eq!(bench.script("[video.currentTime, document.title].join()"), "12.5,");
        bench.script("bar.removeAttribute('is-advertisement'); fire('durationchange'); ''");
        bench.until("the song after it", |bench| !bench.youtube.advert());
        bench.press(Command::Next);
        assert_eq!(bench.script("document.title"), "next");
        println!("ok: repeat, shuffle and a like are pressed on the site's bar and read back, and an advertisement is told from a song and can't be passed");

        bench.script("bar.querySelector('#volume-slider').setAttribute('value', '50'); ''");
        bench.until("the site's own volume", |bench| bench.state.player.volume > 0.89);
        assert_eq!(bench.state.settings.volume, bench.state.player.volume);
        let quiet = bench.woken.load(Ordering::Relaxed);
        bench.script("for (let second = 1; second < 20; second++) bar.querySelector('#progress-bar').setAttribute('value', second); ''");
        bench.rest();
        assert_eq!(bench.woken.load(Ordering::Relaxed), quiet, "the site's progress bar says nothing");
        println!("ok: the site's volume slider moves Tint's, and its other slider wakes nothing");

        // The page is the song's only while the site shows it. The song goes on without it.
        bench.script("history.pushState({}, '', '/library'); fire('durationchange'); ''");
        bench.rest();
        assert_eq!((bench.song().0, bench.state.player.generation), ("ytmusic:track:01234abc-_Z", first));
        bench.script("title('Next song'); fire('durationchange'); ''");
        bench.until("the next song", |bench| bench.song().1 == "Next song");
        assert_eq!((bench.song().0, bench.state.player.generation), ("ytmusic:player", first + 1));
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

        bench.script("document.querySelector('#out').click(); ''");
        bench.until("the link", |bench| !bench.browsed.borrow().is_empty());
        bench.evaluate("location.href = 'https://example.com/sent'; ''", &page);
        bench.rest();
        assert_eq!(*bench.browsed.borrow(), ["https://example.com/elsewhere"]);
        assert!(bench.youtube.sounds() && bench.state.youtube.host.as_deref() == Some("music.youtube.com"));
        println!("ok: a link out goes to the browser, a page that sends itself out goes nowhere, and the song plays on");

        bench.youtube.stop();
        assert_eq!(bench.script("video.play(); String(video.paused)"), "true");
        bench.rest();
        assert!(!bench.youtube.sounds());
        // Only a press of the listener's own ends that, and a script can't make one.
        bench.script("document.dispatchEvent(new KeyboardEvent('keydown')); video.play(); ''");
        bench.rest();
        assert!(!bench.youtube.sounds());
        println!("ok: told to be quiet for Spotify, the page doesn't start again by itself");

        bench.load(SONG);
        bench.script(&format!("{PLAYER} video.play(); ''"));
        bench.until("the new page's song", |bench| bench.youtube.sounds());
        let again = bench.state.player.generation;
        assert_eq!(again, first + 3, "a new page counts its songs from one, and Tint goes on from its own");
        // Kept by the web view and shown again: another page to Tint, though its script never stopped.
        bench.script("dispatchEvent(new PageTransitionEvent('pageshow', {persisted: true})); video.play(); ''");
        bench.until("the kept page's song", |bench| bench.state.player.generation == again + 1);
        println!("ok: a page loaded again, and one brought back, are heard as new");

        // Windows' web view has one world, and `chrome.webview` for words both ways. A
        // stand-in for that in the page's own world has the script take the way it takes there.
        bench.load(SONG);
        bench.evaluate("const sent = []; window.chrome = {webview: Object.assign(new EventTarget(), {postMessage: text => sent.push(text)})}; ''", &page);
        bench.evaluate(&format!("{}; ''", include_str!("../src/youtube/page.js")), &page);
        assert_eq!(bench.evaluate(PLAYER, &page), "undefined", "the site finds nothing to press there");
        // As `windows.rs` writes them. The last seek is for a song that isn't on.
        let words: Vec<String> = [("play", 0.0, 0u64), ("seek", 30.5, 1), ("volume", 0.25, 1), ("next", 0.0, 1), ("seek", 77.0, 9), ("pause", 0.0, 0)].iter().map(|press| serde_json::to_string(press).unwrap()).collect();
        assert_eq!(words[1], r#"["seek",30.5,1]"#);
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
