//! Control Center and the media keys of a Mac, through Apple's MediaPlayer: the
//! port of `Sources/Floe/Playback/NowPlaying.swift` at tag v0.4.13. There are no bindings for
//! this framework among ours, so the few calls it takes are written out here.

use super::{Key, Keys, Panel, Song};
use block2::{Block, RcBlock};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Sel};
use objc2::{AnyThread, class, msg_send, sel};
use objc2_app_kit::NSImage;
use objc2_foundation::{NSData, NSDictionary, NSNumber, NSSize, NSString};
use std::ptr::NonNull;

#[link(name = "MediaPlayer", kind = "framework")]
unsafe extern "C" {
    static MPMediaItemPropertyTitle: &'static NSString;
    static MPMediaItemPropertyArtist: &'static NSString;
    static MPMediaItemPropertyAlbumTitle: &'static NSString;
    static MPMediaItemPropertyPlaybackDuration: &'static NSString;
    static MPMediaItemPropertyArtwork: &'static NSString;
    static MPNowPlayingInfoPropertyElapsedPlaybackTime: &'static NSString;
    static MPNowPlayingInfoPropertyPlaybackRate: &'static NSString;
}

type Info = NSDictionary<NSString, AnyObject>;

/// `MPRemoteCommandHandlerStatusSuccess`.
const DONE: isize = 0;

/// `MPNowPlayingPlaybackState`.
#[derive(Clone, Copy)]
#[repr(usize)]
enum Playback {
    Playing = 1,
    Paused = 2,
    Stopped = 3,
}

pub struct Center {
    /// The keys' commands, each with what answers it, to be taken back.
    answers: Vec<(Retained<AnyObject>, Retained<AnyObject>)>,
    song: Option<Song>,
    artwork: Option<Retained<AnyObject>>,
}

/// What an event of MediaPlayer's asks for.
type Asks = fn(&AnyObject) -> Key;

/// The commands of the shared center that Tint answers.
fn commands() -> [(Sel, Asks); 6] {
    [
        (sel!(playCommand), |_| Key::Play),
        (sel!(pauseCommand), |_| Key::Pause),
        (sel!(togglePlayPauseCommand), |_| Key::Toggle),
        (sel!(nextTrackCommand), |_| Key::Next),
        (sel!(previousTrackCommand), |_| Key::Previous),
        (sel!(changePlaybackPositionCommand), sought),
    ]
}

impl Center {
    pub fn join(keys: Keys) -> Center {
        // SAFETY: the shared center and its commands live as long as the app does,
        // and each block is copied by the command that is given it.
        let answers = unsafe {
            let center: Retained<AnyObject> = msg_send![class!(MPRemoteCommandCenter), sharedCommandCenter];
            commands().map(|(name, asks)| {
                let command: Retained<AnyObject> = msg_send![&center, performSelector: name];
                let target: Retained<AnyObject> = msg_send![&command, addTargetWithHandler: &*answer(keys.clone(), asks)];
                (command, target)
            })
        };
        Center { answers: answers.into(), song: None, artwork: None }
    }
}

/// Where the playhead was let go of.
fn sought(event: &AnyObject) -> Key {
    // SAFETY: the position's command sends an `MPChangePlaybackPositionCommandEvent`.
    let seconds: f64 = unsafe { msg_send![event, positionTime] };
    Key::Seek(seconds * 1000.0)
}

type Answer = dyn Fn(NonNull<AnyObject>) -> isize;

/// What MediaPlayer calls when a key is pressed. It doesn't say on which thread.
fn answer(keys: Keys, asks: Asks) -> RcBlock<Answer> {
    RcBlock::new(move |event: NonNull<AnyObject>| {
        // SAFETY: the event is there for as long as the call is.
        keys.press(asks(unsafe { event.as_ref() }));
        DONE
    })
}

/// A cover's file as MediaPlayer takes it. It asks for the picture when it needs
/// it, on a queue of its own.
fn artwork(file: &[u8]) -> Option<Retained<AnyObject>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(file))?;
    // In pixels: a file that says it is meant for print would be a stamp in points.
    let picture = image.representations().firstObject()?;
    let size = NSSize::new(picture.pixelsWide() as f64, picture.pixelsHigh() as f64);
    image.setSize(size);
    // The picture never changes after this, so handing it to another thread is all right.
    let asked = RcBlock::new(move |_: NSSize| Retained::autorelease_ptr(image.clone()));
    let asked: &Block<dyn Fn(NSSize) -> *mut NSImage> = &asked;
    // SAFETY: the block is copied, and returns an autoreleased picture as it should.
    unsafe {
        let artwork: Allocated<AnyObject> = msg_send![class!(MPMediaItemArtwork), alloc];
        msg_send![artwork, initWithBoundsSize: size, requestHandler: asked]
    }
}

fn info(song: &Song, artwork: Option<&AnyObject>, playing: bool, position_ms: f64) -> Retained<Info> {
    let (title, artists, album) = (NSString::from_str(&song.title), NSString::from_str(&song.artists), NSString::from_str(&song.album));
    let length = NSNumber::new_f64(song.length_ms / 1000.0);
    let position = NSNumber::new_f64(position_ms / 1000.0);
    let rate = NSNumber::new_f64(if playing { 1.0 } else { 0.0 });
    // SAFETY: the framework's own names, there since macOS 10.12.
    let (mut names, artwork_name) = unsafe {
        let names = vec![
            MPMediaItemPropertyTitle,
            MPMediaItemPropertyArtist,
            MPMediaItemPropertyPlaybackDuration,
            MPNowPlayingInfoPropertyElapsedPlaybackTime,
            MPNowPlayingInfoPropertyPlaybackRate,
        ];
        (names, MPMediaItemPropertyArtwork)
    };
    let mut values: Vec<&AnyObject> = vec![&title, &artists, &length, &position, &rate];
    if !song.album.is_empty() {
        // SAFETY: as above.
        names.push(unsafe { MPMediaItemPropertyAlbumTitle });
        values.push(&album);
    }
    if let Some(artwork) = artwork {
        names.push(artwork_name);
        values.push(artwork);
    }
    NSDictionary::from_slices(&names, &values)
}

fn publish(info: Option<&Info>, playback: Playback) {
    // SAFETY: the center copies the dictionary, and may be told from any thread.
    unsafe {
        let center: Retained<AnyObject> = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let () = msg_send![&center, setNowPlayingInfo: info];
        let () = msg_send![&center, setPlaybackState: playback as usize];
    }
}

impl Panel for Center {
    fn song(&mut self, song: Option<&Song>) {
        let cover = |song: Option<&Song>| song.and_then(|song| song.cover.clone());
        if cover(song) != cover(self.song.as_ref()) {
            self.artwork = None;
        }
        self.song = song.cloned();
        if song.is_none() {
            publish(None, Playback::Stopped);
        }
    }

    fn moved(&mut self, playing: bool, position_ms: f64) {
        let Some(song) = &self.song else { return };
        let info = info(song, self.artwork.as_deref(), playing, position_ms);
        publish(Some(&info), if playing { Playback::Playing } else { Playback::Paused });
    }

    fn wants_covers(&self) -> bool {
        true
    }

    fn cover(&mut self, file: Vec<u8>) {
        self.artwork = artwork(&file);
    }
}

impl Drop for Center {
    fn drop(&mut self) {
        for (command, target) in &self.answers {
            // SAFETY: the target is the one this command gave for its block.
            let () = unsafe { msg_send![&**command, removeTarget: &**target] };
        }
        publish(None, Playback::Stopped);
    }
}

/// Nothing here joins the real center: a test that did would take the media keys
/// from whatever the person at this computer is listening to.
#[cfg(test)]
mod tests {
    use super::*;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::NSObject;
    use objc2::{ClassType, define_class};
    use std::sync::{Arc, mpsc};
    use std::thread;

    define_class!(
        /// The playhead let go of: MediaPlayer's own can't be made by hand.
        #[unsafe(super(NSObject))]
        struct LetGo;

        impl LetGo {
            #[unsafe(method(positionTime))]
            fn position(&self) -> f64 {
                61.5
            }
        }
    );

    /// Something of Objective-C's on its way to another thread, as MediaPlayer
    /// takes its blocks and pictures to its own.
    struct Handed<T>(T);
    // SAFETY: the tests give each away for good, or join before looking again.
    unsafe impl<T> Send for Handed<T> {}

    fn elsewhere<T, R>(thing: T, work: impl FnOnce(T) -> R + Send) -> R
    where
        R: Send,
    {
        let thing = Handed(thing);
        thread::scope(|scope| {
            scope
                .spawn(move || {
                    let thing = thing;
                    autoreleasepool(|_| work(thing.0))
                })
                .join()
                .unwrap()
        })
    }

    #[test]
    fn a_key_pressed_on_another_thread_arrives() {
        let (sender, pressed) = mpsc::channel();
        let (woken, waits) = mpsc::channel();
        let keys = Keys { sender, wake: Arc::new(move || woken.send(()).unwrap()) };
        let next = answer(keys.clone(), |_| Key::Next);
        let done = elsewhere(next, |next| next.call((NonNull::from(&**NSObject::new()),)));
        assert_eq!((done, pressed.try_recv()), (DONE, Ok(Key::Next)));
        assert!(waits.try_recv().is_ok());

        let seek = answer(keys, sought);
        elsewhere(seek, |seek| {
            // SAFETY: an object of a class with nothing to set up.
            let event: Retained<LetGo> = unsafe { msg_send![LetGo::class(), new] };
            seek.call((NonNull::from(&***event),))
        });
        assert_eq!(pressed.try_recv(), Ok(Key::Seek(61_500.0)));
    }

    /// What is said to the real center has never been said in a test, so the
    /// framework is asked whether it has a word for each of them, and of that kind.
    #[test]
    fn the_framework_has_what_is_asked_of_it() {
        let (remote, command, now) = (class!(MPRemoteCommandCenter), class!(MPRemoteCommand), class!(MPNowPlayingInfoCenter));
        remote.metaclass().verify_sel::<(), *mut AnyObject>(sel!(sharedCommandCenter)).unwrap();
        for (name, _) in commands() {
            remote.verify_sel::<(), *mut AnyObject>(name).unwrap();
        }
        command.verify_sel::<(&Block<Answer>,), *mut AnyObject>(sel!(addTargetWithHandler:)).unwrap();
        command.verify_sel::<(&AnyObject,), ()>(sel!(removeTarget:)).unwrap();
        class!(MPChangePlaybackPositionCommandEvent).verify_sel::<(), f64>(sel!(positionTime)).unwrap();
        now.metaclass().verify_sel::<(), *mut AnyObject>(sel!(defaultCenter)).unwrap();
        now.verify_sel::<(Option<&Info>,), ()>(sel!(setNowPlayingInfo:)).unwrap();
        now.verify_sel::<(usize,), ()>(sel!(setPlaybackState:)).unwrap();
    }

    /// Four pixels by two, in the plainest format there is.
    fn bitmap() -> Vec<u8> {
        let mut file = b"BM".to_vec();
        for word in [54 + 24, 0, 54, 40, 4, 2, 1 | 24 << 16, 0, 24, 2835, 2835, 0, 0_u32] {
            file.extend(word.to_le_bytes());
        }
        file.extend([200; 24]);
        file
    }

    #[test]
    fn a_cover_is_given_out_on_another_thread_and_outlives_its_file() {
        assert!(artwork(b"not a picture").is_none());
        let artwork = artwork(&bitmap()).expect("a picture");
        let size = elsewhere(artwork, |artwork| {
            let sizes = [1.0, 300.0].map(|side| {
                // SAFETY: as MediaPlayer asks for it.
                let image: Option<Retained<NSImage>> = unsafe { msg_send![&artwork, imageWithSize: NSSize::new(side, side)] };
                image.expect("the picture").size()
            });
            drop(artwork);
            sizes[1]
        });
        assert_eq!((size.width, size.height), (4.0, 2.0));
    }

    /// Nothing is said to the real center: this one never joined it, isn't told whether the song
    /// plays, and is never dropped.
    #[test]
    fn a_cover_is_kept_for_as_long_as_the_song_has_it() {
        let mut center = std::mem::ManuallyDrop::new(Center { answers: Vec::new(), song: None, artwork: None });
        let song = |album: &str, cover: &str| {
            Song { title: "Rain".into(), album: album.into(), cover: Some(cover.into()), ..Song::default() }
        };
        center.song(Some(&song("", "one")));
        center.cover(bitmap());
        center.song(Some(&song("Album", "one")));
        assert!(center.artwork.is_some());
        center.song(Some(&song("Album", "two")));
        assert!(center.artwork.is_none());
    }

    #[test]
    fn the_center_is_told_what_the_mac_app_tells_it() {
        let song = Song { title: "Rain".into(), artists: "One, Two".into(), album: "Album".into(), cover: None, length_ms: 200_000.0 };
        let word = |info: &Info, name: &NSString| info.objectForKey(name).and_then(|value| value.downcast::<NSString>().ok()).map(|value| value.to_string());
        let number = |info: &Info, name: &NSString| info.objectForKey(name).and_then(|value| value.downcast::<NSNumber>().ok()).map(|value| value.as_f64());
        let told = info(&song, None, true, 61_500.0);
        // SAFETY: the framework's own names.
        unsafe {
            assert_eq!(word(&told, MPMediaItemPropertyTitle).as_deref(), Some("Rain"));
            assert_eq!(word(&told, MPMediaItemPropertyArtist).as_deref(), Some("One, Two"));
            assert_eq!(word(&told, MPMediaItemPropertyAlbumTitle).as_deref(), Some("Album"));
            assert_eq!(number(&told, MPMediaItemPropertyPlaybackDuration), Some(200.0));
            assert_eq!(number(&told, MPNowPlayingInfoPropertyElapsedPlaybackTime), Some(61.5));
            assert_eq!(number(&told, MPNowPlayingInfoPropertyPlaybackRate), Some(1.0));
            assert!(told.objectForKey(MPMediaItemPropertyArtwork).is_none());

            let cover = artwork(&bitmap());
            let bare = info(&Song { album: String::new(), ..song }, cover.as_deref(), false, 0.0);
            assert_eq!(number(&bare, MPNowPlayingInfoPropertyPlaybackRate), Some(0.0));
            assert!(bare.objectForKey(MPMediaItemPropertyAlbumTitle).is_none());
            assert!(bare.objectForKey(MPMediaItemPropertyArtwork).is_some());
        }
    }
}
