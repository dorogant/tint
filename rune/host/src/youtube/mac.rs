//! The site in the Mac's own web view (`makePage` and the delegate in
//! `YouTubePlayback.swift`). All of it is on the main thread, where WebKit calls
//! back; what it calls back into only leaves word on the `Line`.

use super::address::{self, Destination};
use super::{Event, Line, Page, Place, SCRIPT};
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::{
    NSBundle, NSDate, NSDictionary, NSError, NSKeyValueChangeKey, NSKeyValueChangeNewKey, NSKeyValueObservingOptions, NSNumber,
    NSObjectNSKeyValueObserverRegistration, NSProcessInfo, NSString, NSURL, NSURLErrorCancelled, NSURLRequest, NSUUID, ns_string,
};
use objc2_web_kit::{
    WKContentWorld, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy,
    WKNavigationType, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore,
};
use rune::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use std::sync::Arc;

/// The site's own store, apart from Safari's and from the Swift app's: two running
/// programs with one store would write over each other's sign-in.
const STORE: [u8; 16] = [0x6b, 0x0e, 0x5f, 0x1d, 0x2a, 0x94, 0x4c, 0x37, 0x9d, 0x58, 0xe1, 0x73, 0x0c, 0xb8, 0x46, 0xf2];

/// The name the script says things under.
const HANDLER: &str = "tintMusic";

const CAN_GO_BACK: &str = "canGoBack";

/// The site, asked for from its first page.
pub fn make(place: Place) -> Option<Box<dyn Page>> {
    let mtm = MainThreadMarker::new()?;
    // SAFETY: on the main thread, as `mtm` proves.
    let store = unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&NSUUID::from_bytes(STORE), mtm) };
    let web = Web::new(&place, store, mtm)?;
    web.go_home();
    Some(Box::new(web))
}

pub struct Web {
    pub view: Retained<WKWebView>,
    ears: Retained<Ears>,
    store: Retained<WKWebsiteDataStore>,
    line: Arc<Line>,
    mtm: MainThreadMarker,
}

fn text(url: Option<Retained<NSURL>>) -> Option<String> {
    Some(url?.absoluteString()?.to_string())
}

impl Web {
    /// The web view with the script in it and nothing loaded, keeping what a page
    /// leaves behind in `store`. None when `place` has no view to put it in.
    pub fn new(place: &Place, store: Retained<WKWebsiteDataStore>, mtm: MainThreadMarker) -> Option<Web> {
        let RawWindowHandle::AppKit(handle) = place.slot.window_handle().ok()?.as_raw() else { return None };
        // SAFETY: the handle is the slot's own view, which lives as long as the slot
        // does, and `place` holds the slot for the length of this call.
        let container: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        let ears = Ears::new(place.line.clone(), mtm);
        // SAFETY: everything here is WebKit's documented use on the main thread, which
        // `mtm` proves. WebKit doesn't keep its delegate: `Web` does, and takes it back in `drop`.
        let view = unsafe {
            let configuration = WKWebViewConfiguration::new(mtm);
            configuration.setWebsiteDataStore(&store);
            configuration.setApplicationNameForUserAgent(Some(&NSString::from_str(&browser_name(safari().as_deref(), system()))));
            // A world of the script's own: it sees the page, and the page can't see it.
            let world = WKContentWorld::defaultClientWorld(mtm);
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm), &NSString::from_str(SCRIPT), WKUserScriptInjectionTime::AtDocumentStart, true, &world,
            );
            let controller = configuration.userContentController();
            controller.addUserScript(&script);
            controller.addScriptMessageHandler_contentWorld_name(ProtocolObject::from_ref(&*ears), &world, &NSString::from_str(HANDLER));
            let view = WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), container.bounds(), &configuration);
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*ears)));
            view.setAllowsBackForwardNavigationGestures(true);
            // The site moves between its pages without loading any, so its history
            // is the one thing no navigation tells of.
            let object: &NSObject = &view;
            object.addObserver_forKeyPath_options_context(&ears, &NSString::from_str(CAN_GO_BACK), NSKeyValueObservingOptions::New, std::ptr::null_mut());
            // White until there is a page in it, which in this window is a flash.
            view.setHidden(true);
            view
        };
        container.addSubview(&view);
        Some(Web { view, ears, store, line: place.line.clone(), mtm })
    }

    fn go_home(&self) {
        let Some(home) = NSURL::URLWithString(ns_string!(address::HOME)) else { return };
        // SAFETY: on the main thread, where `Web` was made and has to stay.
        unsafe { self.view.loadRequest(&NSURLRequest::requestWithURL(&home)) };
    }

    fn address(&self) -> Option<String> {
        // SAFETY: as in `go_home`, here and in all that follows.
        text(unsafe { self.view.URL() })
    }
}

impl Page for Web {
    fn control(&self, action: &'static str, value: f64, turn: u64) {
        if !self.address().is_some_and(|url| address::is_player(&url)) {
            return;
        }
        let (action, value, turn) = (NSString::from_str(action), NSNumber::new_f64(value), NSNumber::new_u64(turn));
        let arguments: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&[ns_string!("action"), ns_string!("value"), ns_string!("turn")], &[&*action as &AnyObject, &*value as &AnyObject, &*turn as &AnyObject]);
        // SAFETY: the arguments are a string and two numbers, which WebKit can hand to a script.
        unsafe {
            self.view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                ns_string!("return window.tintControl?.(action, value, turn)"), Some(&arguments), None, &WKContentWorld::defaultClientWorld(self.mtm), None,
            );
        }
    }

    fn pause(&self) {
        unsafe { self.view.pauseAllMediaPlaybackWithCompletionHandler(None) };
    }

    fn reload(&self) {
        match self.address() {
            Some(_) => drop(unsafe { self.view.reload() }),
            None => self.go_home(),
        }
    }

    fn back(&self) {
        unsafe { self.view.goBack() };
    }

    fn see_through(&self, on: bool) {
        // WebKit has no public name for it. A system that no longer knows this one keeps its ground.
        if self.view.respondsToSelector(objc2::sel!(_setDrawsBackground:)) {
            // SAFETY: it was just asked for, and takes one boolean.
            let () = unsafe { msg_send![&*self.view, _setDrawsBackground: !on] };
        }
    }

    fn clear(self: Box<Self>) -> Option<Box<dyn Page>> {
        let (store, line, mtm) = (self.store.clone(), self.line.clone(), self.mtm);
        // The page first, or it would go on writing what is being removed.
        drop(self);
        // It may be called and let go on any thread: a `Line` is made for that.
        let done = RcBlock::new(move || line.say(Event::Cleared));
        // SAFETY: on the main thread. WebKit holds on to its store until it has called back.
        unsafe { store.removeDataOfTypes_modifiedSince_completionHandler(&WKWebsiteDataStore::allWebsiteDataTypes(mtm), &NSDate::distantPast(), &done) };
        None
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        // SAFETY: what `new` set up is taken down once, on the same thread, before
        // `ears` goes; nothing calls into it afterwards.
        unsafe {
            let object: &NSObject = &self.view;
            object.removeObserver_forKeyPath(&self.ears, &NSString::from_str(CAN_GO_BACK));
            self.view.setNavigationDelegate(None);
            let controller = self.view.configuration().userContentController();
            controller.removeScriptMessageHandlerForName_contentWorld(&NSString::from_str(HANDLER), &WKContentWorld::defaultClientWorld(self.mtm));
            controller.removeAllUserScripts();
            self.view.stopLoading();
            self.view.pauseAllMediaPlaybackWithCompletionHandler(None);
            // Whoever may still hold the view holds an empty page.
            self.view.loadHTMLString_baseURL(ns_string!(""), None);
            self.view.removeFromSuperview();
        }
    }
}

define_class!(
    /// What WebKit calls back.
    // SAFETY: NSObject may be subclassed freely, and this has no `Drop` of its own.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Arc<Line>]
    struct Ears;

    unsafe impl NSObjectProtocol for Ears {}

    unsafe impl WKScriptMessageHandler for Ears {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn said(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            if let Some(words) = heard(message) {
                self.ivars().say(Event::Said(words));
            }
        }
    }

    unsafe impl WKNavigationDelegate for Ears {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn asked(&self, view: &WKWebView, action: &WKNavigationAction, decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
            let allowed = self.allows(view, action);
            decide.call((if allowed { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn answered(&self, _: &WKWebView, answer: &WKNavigationResponse, decide: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) {
            // SAFETY: read on the main thread, where WebKit calls this.
            let (main, url) = unsafe { (answer.isForMainFrame(), text(answer.response().URL())) };
            let allowed = !main || url.is_some_and(|url| address::destination(&url, false) == Destination::Here);
            decide.call((if allowed { WKNavigationResponsePolicy::Allow } else { WKNavigationResponsePolicy::Cancel },));
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn arrived(&self, view: &WKWebView, _: Option<&WKNavigation>) {
            view.setHidden(false);
            // SAFETY: as in `answered`.
            let host = unsafe { view.URL() }.and_then(|url| url.host()).map(|host| host.to_string());
            self.ivars().say(Event::Arrived(host.unwrap_or_default()));
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn never_arrived(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.failed(error);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn broke_off(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.failed(error);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn died(&self, _: &WKWebView) {
            self.ivars().say(Event::Died);
        }
    }

    impl Ears {
        /// The page's history grew or ran out. The new value comes along, so this
        /// touches nothing that belongs to a thread.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(&self, _: Option<&NSString>, _: Option<&AnyObject>, change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>, _: *mut c_void) {
            // SAFETY: a constant of Foundation's.
            let value = change.and_then(|change| change.objectForKey(unsafe { NSKeyValueChangeNewKey }));
            if let Some(can) = value.as_ref().and_then(|value| value.downcast_ref::<NSNumber>()) {
                self.ivars().say(Event::CanGoBack(can.as_bool()));
            }
        }
    }
);

impl Ears {
    fn new(line: Arc<Line>, mtm: MainThreadMarker) -> Retained<Ears> {
        let this = Ears::alloc(mtm).set_ivars(line);
        // SAFETY: `init` of NSObject, which takes nothing.
        unsafe { msg_send![super(this), init] }
    }

    fn allows(&self, view: &WKWebView, action: &WKNavigationAction) -> bool {
        // SAFETY: read on the main thread, where WebKit asks.
        let (frame, link, request) = unsafe { (action.targetFrame(), action.navigationType() == WKNavigationType::LinkActivated, action.request()) };
        // What a page puts inside itself is its own.
        if frame.as_ref().is_some_and(|frame| !unsafe { frame.isMainFrame() }) {
            return true;
        }
        let Some(url) = text(request.URL()) else { return false };
        match address::destination(&url, link) {
            Destination::Here if frame.is_some() => return true,
            // A link that asks for a window of its own gets the one there is.
            Destination::Here if link => drop(unsafe { view.loadRequest(&request) }),
            Destination::Browser => self.ivars().say(Event::Outside(url)),
            Destination::Here | Destination::Nowhere => {}
        }
        false
    }

    fn failed(&self, error: &NSError) {
        // One given up for the next isn't a failure.
        if error.code() != NSURLErrorCancelled {
            self.ivars().say(Event::Failed);
        }
    }
}

/// The script's words, if they are the script's: from the site's own page, and from
/// the page itself and nothing inside it.
fn heard(message: &WKScriptMessage) -> Option<String> {
    // SAFETY: read on the main thread, where WebKit delivers it.
    unsafe {
        let frame = message.frameInfo();
        let origin = frame.securityOrigin();
        let site = frame.isMainFrame() && origin.protocol().to_string() == "https" && origin.host().to_string() == address::PLAYER && matches!(origin.port(), 0 | 443);
        let showing = message.webView().and_then(|view| text(view.URL())).is_some_and(|url| address::is_player(&url));
        message.body().downcast_ref::<NSString>().filter(|_| site && showing).map(|words| words.to_string())
    }
}

/// What the web view adds to its name so it reads as Safari's. A web view names only
/// the engine ("AppleWebKit/605.1.15 (KHTML, like Gecko)"), and YouTube Music answers
/// that with "not optimized for your browser, get Chrome": 2 KB against the 800 KB of
/// the real site for the same request with Safari's name. It is the same engine, so
/// the site works as in Safari.
fn browser_name(safari: Option<&str>, (major, minor): (isize, isize)) -> String {
    // The system's version stands in: they have matched since macOS 26.
    let plain = |version: &&str| (1..=12).contains(&version.len()) && version.bytes().all(|digit| digit.is_ascii_digit() || digit == b'.');
    let version = safari.filter(plain).map_or_else(|| format!("{major}.{minor}"), str::to_owned);
    format!("Version/{version} Safari/605.1.15")
}

/// The version of the Safari on this Mac.
fn safari() -> Option<String> {
    let safari = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"))?;
    Some(safari.objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"))?.downcast_ref::<NSString>()?.to_string())
}

fn system() -> (isize, isize) {
    let version = NSProcessInfo::processInfo().operatingSystemVersion();
    (version.majorVersion, version.minorVersion)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_web_view_takes_safaris_name_and_no_other() {
        assert_eq!(browser_name(Some("26.1.2"), (27, 0)), "Version/26.1.2 Safari/605.1.15");
        for odd in [None, Some(""), Some("26 beta"), Some("26.1)\r\nX: y"), Some("1234567890.123")] {
            assert_eq!(browser_name(odd, (27, 0)), "Version/27.0 Safari/605.1.15", "{odd:?}");
        }
    }
}
