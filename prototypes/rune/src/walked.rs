//! The study as `scripts/walk-rune.sh` starts it, to be walked through by e2e (https://e2e.com) while somebody works at
//! this Mac. e2e reads and presses through what macOS tells assistive tools, for which a window has to be open and drawn
//! but needs neither the focus nor to be seen. All of this one but a point lies past the corner of the screen. That point
//! is above other apps' windows: Rune draws no window that is off the screen. A see-through one would do as well, but
//! e2e's pictures of it are empty. Its menus open in it: the Mac's own would on the screen, in front of whoever works
//! there. What is copied in it goes to a clipboard of its own.

use rune::{App, Color, Cx, El, PopupEntry, PopupMenuRequest, Tx, col, el, row};
use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_void};
use std::mem::transmute;
use std::sync::OnceLock;
use tint_ui::app::{self, Tint};

type Object = *mut c_void;
/// The body of a method that is handed one object, or one BOOL, and returns nothing.
type With<T> = extern "C" fn(Object, Object, T);

#[derive(Clone, Copy)]
#[repr(C)]
struct Point(f64, f64);

/// Where it starts, from the left and from below, and its width and height.
#[derive(Clone, Copy)]
#[repr(C)]
struct Rect(f64, f64, f64, f64);

/// Above other apps' windows (`NSFloatingWindowLevel`).
const FLOATING: isize = 3;

/// Some of it can be seen (`NSWindowOcclusionStateVisible`).
const VISIBLE: usize = 1 << 1;

/// One for all walked copies: the system keeps each there ever was until it is started again.
const CLIPBOARD: &CStr = c"com.antonchurchyn.floe.rune.walks";

/// AppKit's own `makeKeyAndOrderFront:`.
static SHOW: OnceLock<With<Object>> = OnceLock::new();

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Object;
    fn sel_registerName(name: *const c_char) -> Object;
    fn class_getClassMethod(class: Object, name: Object) -> Object;
    fn class_getInstanceMethod(class: Object, name: Object) -> Object;
    fn method_setImplementation(method: Object, body: *const c_void) -> *const c_void;
    fn objc_msgSend();
}

/// Whether it was e2e that started this copy: it marks each one it starts, to know it by.
pub fn by_e2e() -> bool {
    std::env::var_os("E2E_DESKTOP_LAUNCH").is_some()
}

/// The study's window for a walk.
pub fn window() -> App<Tint> {
    unseen();
    let app = app::window_with(view, "Tint · Rune study", crate::dressed, &[]);
    app.in_window_popup_menus(true).on_popup_menu(|_: &mut Tint, menu, _: &mut Tx| MENU.set(Some(menu)))
}

thread_local! {
    /// The menu asked for last.
    static MENU: RefCell<Option<PopupMenuRequest>> = const { RefCell::new(None) };
}

fn view(app: &Tint, cx: &mut Cx<Tint>) -> El {
    let page = app::view(app, cx);
    let open = cx.popup_menu_fallback_open();
    let Some(asked) = MENU.with_borrow(Clone::clone).filter(|menu| open && menu.is_open()) else { return page };
    let s = app.scale();
    let (wide, tall, edge) = (s.px(240.0), s.px(26.0), s.px(6.0));
    let entry = |entry: &PopupEntry| {
        let PopupEntry::Item(item) = entry else { return el().w_full().h(1.0).fill(Color::WHITE.alpha(0.12)) };
        let id = item.id().to_owned();
        let named = s.label(item.title(), 13.0, 500.0, if item.is_enabled() { 1.0 } else { 0.4 });
        let mark = s.label(if item.is_checked() { "✓" } else { "" }, 13.0, 600.0, 1.0).w(s.px(18.0));
        let choice = row().key(format!("menu-{id}")).role("menuitem").label(item.title()).checked(item.is_checked());
        let choice = choice.w_full().h(tall).px(s.px(10.0)).center_y().hover_fill(Color::WHITE.alpha(0.1));
        let choice = choice.child(mark).child(named);
        if !item.is_enabled() {
            return choice.disabled(true);
        }
        choice.focusable(true).on_press(move |_: &mut Tint, tx: &mut Tx| tx.resolve_popup_menu(Some(&id)))
    };
    let entries: Vec<El> = asked.menu().entries().iter().map(entry).collect();
    let (width, height) = cx.window_size();
    let left = asked.point().x.min(width - wide - edge).max(edge);
    let top = asked.point().y.min(height - entries.len() as f32 * tall - 3.0 * edge).max(edge);
    let menu = s.popover().key("menu").role("menu").w(wide).py(edge).absolute(left, top);
    let menu = menu.child(col().w_full().children(entries));
    page.child(menu.modal_tx(true, |_: &mut Tint, tx: &mut Tx| tx.resolve_popup_menu(None)))
}

/// To be called before there is a window.
fn unseen() {
    extern "C" fn no_focus(_: Object, _: Object, _: bool) {}
    extern "C" fn anywhere(_: Object, _: Object, asked: Rect, _: Object) -> Rect {
        asked
    }
    extern "C" fn show(window: Object, name: Object, sender: Object) {
        let Rect(left, below, ..) = leftmost();
        let Rect(.., width, height) = ask(window, c"frame");
        tell(window, c"setFrameOrigin:", Point(left - width + 1.0, below - height + 1.0));
        tell(window, c"setIgnoresMouseEvents:", true);
        tell(window, c"setLevel:", FLOATING);
        if let Some(shown) = SHOW.get() {
            shown(window, name, sender);
        }
    }
    // Rune asks for the focus as any app does that starts.
    replaces(c"NSApplication", c"activateIgnoringOtherApps:", no_focus as With<bool> as *const c_void);
    // Several may be walked at once, and they lie over each other.
    extern "C" fn in_sight(_: Object, _: Object) -> usize {
        VISIBLE
    }
    let seen: extern "C" fn(Object, Object) -> usize = in_sight;
    replaces(c"NSWindow", c"occlusionState", seen as *const c_void);
    // Tab goes from control to control only where "Keyboard navigation" is on in the Mac's settings, and else from one
    // text field to the next.
    extern "C" fn everywhere(_: Object, _: Object) -> bool {
        true
    }
    let keyboard: extern "C" fn(Object, Object) -> bool = everywhere;
    replaces(c"NSApplication", c"isFullKeyboardAccessEnabled", keyboard as *const c_void);
    extern "C" fn own_clipboard(class: Object, _: Object) -> Object {
        // SAFETY: the name is a whole C string.
        let text = unsafe { objc_getClass(c"NSString".as_ptr()) };
        ask_with(class, c"pasteboardWithName:", ask_with::<_, Object>(text, c"stringWithUTF8String:", CLIPBOARD.as_ptr()))
    }
    let clipboard: extern "C" fn(Object, Object) -> Object = own_clipboard;
    replaces(c"NSPasteboard", c"generalPasteboard", clipboard as *const c_void);
    // AppKit would leave forty points of it on the screen.
    let free: extern "C" fn(Object, Object, Rect, Object) -> Rect = anywhere;
    replaces(c"NSWindow", c"constrainFrameRect:toScreen:", free as *const c_void);
    if let Some(shown) = replaces(c"NSWindow", c"makeKeyAndOrderFront:", show as With<Object> as *const c_void) {
        // SAFETY: AppKit's body of this method takes the window, the method's name and the sender.
        let _ = SHOW.set(unsafe { transmute::<*const c_void, With<Object>>(shown) });
    }
}

/// The screen that has none to the left of it.
fn leftmost() -> Rect {
    // SAFETY: the name is a whole C string.
    let screens: Object = ask(unsafe { objc_getClass(c"NSScreen".as_ptr()) }, c"screens");
    let mut found = Rect(0.0, 0.0, 0.0, 0.0);
    for index in 0..ask::<usize>(screens, c"count") {
        let frame: Rect = ask(ask_with(screens, c"objectAtIndex:", index), c"frame");
        if index == 0 || frame.0 < found.0 {
            found = frame;
        }
    }
    found
}

/// Gives a method of one of AppKit's classes another body, and returns the one it had.
fn replaces(class: &CStr, name: &CStr, body: *const c_void) -> Option<*const c_void> {
    // SAFETY: both names are whole C strings, and `body` takes what the method is handed.
    unsafe {
        let (class, name) = (objc_getClass(class.as_ptr()), selector(name));
        let methods = [class_getInstanceMethod(class, name), class_getClassMethod(class, name)];
        methods.into_iter().find(|method| !method.is_null()).map(|method| method_setImplementation(method, body))
    }
}

/// Asks an object for something.
fn ask<T>(object: Object, name: &CStr) -> T {
    // SAFETY: it is a live object on the main thread, and each of the names above answers with the type it is asked for.
    // All of them are numbers, objects or up to four `f64`, which arm64 returns in registers.
    let send = unsafe { transmute::<unsafe extern "C" fn(), extern "C" fn(Object, Object) -> T>(objc_msgSend) };
    send(object, selector(name))
}

/// The same with one value to go by.
fn ask_with<A, T>(object: Object, name: &CStr, value: A) -> T {
    // SAFETY: as in `ask`, and each of the names above takes one value of the type it is sent.
    let send = unsafe { transmute::<unsafe extern "C" fn(), extern "C" fn(Object, Object, A) -> T>(objc_msgSend) };
    send(object, selector(name), value)
}

fn selector(name: &CStr) -> Object {
    // SAFETY: a whole C string.
    unsafe { sel_registerName(name.as_ptr()) }
}

/// Sends a window a message with one value.
fn tell<A>(window: Object, name: &CStr, value: A) {
    ask_with::<A, ()>(window, name, value);
}
