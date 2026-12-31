//! A playlist's owner can choose a picture or drop one on its cover. The square shown here and the
//! picture sent to Spotify are cut from the same frame.

use super::{Action, CoverFile};
use crate::app::{Intent, Tint};
use crate::components::waits;
use crate::controls::{Kit, slider};
use crate::form;
use crate::icons::BACKDROP;
use crate::model::{CoverEdit, CoverStage};
use crate::theme::{BLACK, SECONDARY, WHITE};
use crate::words::t;
use rune::{Cursor, Drag, El, FileDialogOptions, FileHandle, Key, KeyEvent, Phase, Tx, col, el, row, spacer};

const TYPES: &[&str] = &["jpg", "jpeg", "png"];

fn choose(app: &mut Tint, tx: &mut Tx, playlist: String, file: FileHandle) {
    if app.nav.current().uri(app.nav.service()).as_ref() == Some(&playlist) && app.library.cover_edit.is_none() {
        app.send(tx, Intent::Library(Action::ChooseCover { playlist, file: CoverFile(file.into()) }));
    }
}

pub(super) fn change(app: &Tint, uri: &str, side: f32, radius: f32) -> El {
    let s = app.scale();
    let (pick, drop) = (uri.to_owned(), uri.to_owned());
    let hint = col()
        .size(side, side)
        .center()
        .radius(radius)
        .fill(BLACK.alpha(0.65))
        .group_opacity(if app.browse.over_cover { 1.0 } else { 0.0 }, 1.0)
        .child(s.symbol(&BACKDROP, 28.0, 1.0))
        .child(s.label(t("Change cover"), 13.0, 650.0, 1.0).mt(s.px(6.0)))
        .child(s.label(t("JPG or PNG"), 11.0, 500.0, SECONDARY).mt(s.px(3.0)));
    el().key("change-cover")
        .absolute(0.0, 0.0)
        .size(side, side)
        .radius(radius)
        .role("button")
        .label(t("Change cover"))
        .focusable(true)
        .hover_group()
        .child(hint)
        .on_press(move |_: &mut Tint, tx: &mut Tx| {
            let playlist = pick.clone();
            let options = FileDialogOptions { title: t("Change cover").into(), ..Default::default() };
            tx.pick_file(options.filter(t("JPG or PNG"), TYPES), move |app: &mut Tint, result, tx| match result {
                Ok(Some(file)) => choose(app, tx, playlist, file),
                Ok(None) => {}
                Err(_) => app.say(t("Couldn't open the file picker."), true),
            });
        })
        .accepts_extensions(TYPES)
        .on_drop_hover(|app: &mut Tint, over, _| app.browse.over_cover = over)
        .on_drop_file_handles(move |app: &mut Tint, files, tx| {
            app.browse.over_cover = false;
            if let Some(file) = files.first() {
                choose(app, tx, drop.clone(), file.clone());
            }
        })
}

fn cancel(app: &mut Tint, tx: &mut Tx) {
    if app.library.cover_edit.as_ref().is_some_and(|edit| edit.stage != CoverStage::Saving) {
        app.send(tx, Intent::Library(Action::CancelCover));
    }
}

pub(crate) fn editor(app: &Tint, width: f32, height: f32) -> Option<El> {
    let edit = app.library.cover_edit.as_ref()?;
    let s = app.scale();
    let (pad, wide) = (s.px(20.0), s.px(266.0));
    let side = s.px(304.0).min(width - wide - 5.0 * pad).min(height - s.px(90.0));
    let ready = edit.stage == CoverStage::Ready && edit.image.is_some();
    let asking = edit.stage == CoverStage::Asking;
    let saving = edit.stage == CoverStage::Saving;
    let mut controls = col().w(wide).min_h(side).gap(s.px(12.0))
        .child(s.label(t("Change cover"), 20.0, 700.0, 1.0).role("heading"));
    if ready {
        let help = t("Drag the picture or use the arrow keys to position it.");
        controls = controls.child(s.label(help, 13.0, 400.0, SECONDARY).key("cover-help").wrap())
            .child(zoom(app, edit.crop.zoom, wide));
    }
    controls = controls.child(spacer().key("cover-space"));
    if let Some(error) = &edit.error {
        controls = controls.child(form::trouble(app, "cover-error", error));
    } else {
        let note = match edit.stage {
            CoverStage::Reading => Some("Loading…"),
            CoverStage::Asking => Some("Finish signing in to Spotify in your browser."),
            CoverStage::Saving => Some("Saving…"),
            CoverStage::Ready if edit.needs_permission => {
                Some("The first time you save a cover, Spotify will ask for permission in your browser.")
            }
            CoverStage::Ready => None,
        };
        if let Some(note) = note {
            controls = controls.child(s.label(t(note), 12.0, 400.0, SECONDARY).key("cover-note").wrap());
        }
    }
    let save = if asking { "Open the browser again" } else { "Save" };
    let buttons = row().key("cover-buttons").w_full().gap(s.px(8.0))
        .child(spacer())
        .child(form::push(app, "cover-cancel", "Cancel", !saving, cancel))
        .child(form::chief(app, "cover-save", save, ready || asking, |app: &mut Tint, tx: &mut Tx| {
            app.send(tx, Intent::Library(Action::SaveCover));
        }));
    let panel = s.popover().key("cover-editor").role("dialog").label(t("Change cover"))
        .px(pad).py(pad).modal_tx(false, cancel)
        .child(row().center_y().gap(pad).child(preview(app, edit, side)).child(controls.child(buttons)));
    Some(el().key("cover-over").absolute(0.0, 0.0).size(width, height).center().fill(BLACK.alpha(0.5)).child(panel))
}

fn zoom(app: &Tint, value: f32, width: f32) -> El {
    let s = app.scale();
    let slide = app.preferences.slides.of("cover-zoom");
    let change = |app: &mut Tint, share: f32, _: bool, _: &mut Tx| {
        if let Some(edit) = app.library.cover_edit.as_mut() {
            edit.crop.zoom = 1.0 + 2.0 * share.clamp(0.0, 1.0);
        }
    };
    let percent = format!("{:.0}%", value * 100.0);
    let track = slider(Kit::of(app), "cover-zoom", t("Zoom"), &slide, (value - 1.0) / 2.0, width, change);
    let label = row().w_full().center_y().child(s.label(t("Zoom"), 13.0, 600.0, 1.0))
        .child(spacer()).child(s.digits(&percent, 12.0, 500.0, SECONDARY));
    col().key("cover-scale").gap(s.px(4.0)).child(label).child(track.a11y_value(percent))
}

fn preview(app: &Tint, edit: &CoverEdit, side: f32) -> El {
    let frame = el().key("cover-preview").size(side, side).clip_rounded(app.scale().px(8.0)).fill(WHITE.alpha(0.05));
    let Some(image) = &edit.image else {
        return if edit.stage == CoverStage::Reading { frame.center().child(waits(app)) } else { frame };
    };
    let [left, top, width, height] = edit.crop.frame(image.size(), side);
    let picture = el().key("cover-image").absolute(left, top).size(width, height).pixels(image);
    let frame = frame.child(picture).role("img").label(t("Cover preview"));
    if edit.stage != CoverStage::Ready {
        return frame;
    }
    let shift = move |start: f32, travel: f32, length: f32| {
        if length - side < 0.01 { start } else { (start - travel / (length - side)).clamp(0.0, 1.0) }
    };
    frame.focusable(true).cursor(Cursor::Grab)
        .on_drag(move |app: &mut Tint, drag: &mut Drag, _| {
            let Some(edit) = app.library.cover_edit.as_mut() else { return };
            let crop = &mut edit.crop;
            if drag.phase == Phase::Down {
                drag.set_data_xy([crop.x, crop.y]);
            }
            let [across, down] = drag.data_xy();
            if drag.cancelled() {
                (crop.x, crop.y) = (across, down);
            } else {
                crop.x = shift(across, drag.dx, width);
                crop.y = shift(down, drag.dy, height);
            }
        })
        .on_key(move |app: &mut Tint, event: &KeyEvent, _| {
            let Some(edit) = app.library.cover_edit.as_mut() else { return false };
            let crop = &mut edit.crop;
            let step = side / 30.0;
            match event.key {
                Key::Left => crop.x = shift(crop.x, -step, width),
                Key::Right => crop.x = shift(crop.x, step, width),
                Key::Up => crop.y = shift(crop.y, -step, height),
                Key::Down => crop.y = shift(crop.y, step, height),
                _ => return false,
            }
            true
        })
}
