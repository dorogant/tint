//! A playlist's owner can give it another name, in the place of the old one on its page.

use super::{Action, sidebar};
use crate::app::{Intent, Tint};
use crate::form;
use crate::icons::{CHECK, CLOSE};
use rune::{El, Key, KeyEvent, TextEdit, Tx, row};

/// Whether the name of the playlist at `uri` is being typed.
pub(super) fn is_open(app: &Tint, uri: &str) -> bool {
    app.browse.naming.as_deref() == Some(uri)
}

/// Opens the field with the whole name selected, so that typing replaces it.
pub(super) fn open(app: &mut Tint, tx: &mut Tx, uri: &str, name: &str) {
    app.browse.name = TextEdit::new(name);
    app.browse.name.set_selection(0, name.len());
    app.browse.naming = Some(uri.to_owned());
    tx.focus("rename-name", false);
}

impl Tint {
    /// The name of the playlist at `uri` being typed, for a picture of it.
    #[doc(hidden)]
    pub fn pose_rename(&mut self, uri: &str, name: &str) {
        (self.browse.naming, self.browse.name) = (Some(uri.to_owned()), TextEdit::new(name));
    }
}

fn close(app: &mut Tint, tx: &mut Tx) {
    (app.browse.naming, app.browse.name) = (None, TextEdit::default());
    tx.focus("collection-rename", tx.focus_visible());
}

/// A field that was emptied keeps the old name: Spotify has none without one.
fn save(app: &mut Tint, tx: &mut Tx) {
    let name = app.browse.name.text.trim().to_owned();
    let playlist = app.browse.naming.clone();
    close(app, tx);
    if let Some(playlist) = playlist.filter(|_| !name.is_empty()) {
        app.send(tx, Intent::Library(Action::Rename { playlist, name }));
    }
}

fn escapes(app: &mut Tint, event: &KeyEvent, tx: &mut Tx) -> bool {
    let leaves = event.key == Key::Escape && !app.browse.name.is_composing();
    if leaves {
        close(app, tx);
    }
    leaves
}

pub(super) fn field(app: &Tint, width: f32) -> El {
    let s = app.scale();
    let field = form::field(app, "rename-name", "Name of the playlist", false, |app| &mut app.browse.name, &app.browse.name, save);
    let button = |key, name, glyph, on| sidebar::icon_button(app, key, name, glyph, on);
    row().key("rename").w(width.min(s.px(460.0))).center_y().gap(s.px(4.0)).on_key_preview(escapes)
        .child(field)
        .child(button("rename-save", "Save", &CHECK, true).on_press(save))
        .child(button("rename-close", "Cancel", &CLOSE, false).on_press(close))
}
