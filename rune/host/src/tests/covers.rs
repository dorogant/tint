use super::following::{come_back, is_code, token};
use super::*;
use base64::prelude::{BASE64_STANDARD, Engine};
use image::{ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;
use tint_ui::library::CoverFile;
use tint_ui::model::CoverStage;

fn open(mut host: Host) -> Host {
    host.rest();
    host.show(Route::Playlist(id("Mine")));
    host.rest();
    host
}

fn choose(image: RgbaImage) -> Action {
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, ImageFormat::Png).unwrap();
    let file = CoverFile(Arc::new(rune::FileHandle::from_bytes("photo.png", bytes.into_inner())));
    Action::ChooseCover { playlist: mine().1, file }
}

fn photo() -> Action {
    choose(RgbaImage::from_fn(160, 80, |column, _| {
        if column < 80 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) }
    }))
}

fn uploads(host: &Host) -> Vec<Request> {
    host.to("PUT", &format!("/v1/playlists/{}/images", id("Mine")))
}

#[test]
fn only_the_first_save_asks_and_spotify_gets_the_selected_square() {
    let mut host = open(Host::start(|request| {
        if is_code(request) { token(&format!("{SCOPE} user-follow-read user-follow-modify ugc-image-upload"), 3600) }
        else { None }
    }));
    assert!(host.collection(&mine().1).unwrap().owned);
    host.act(photo());
    host.rest();
    assert!(uploads(&host).is_empty());
    let edit = host.state.library.cover_edit.as_mut().unwrap();
    assert!(edit.needs_permission);
    edit.crop.x = 1.0;
    edit.crop.zoom = 2.0;
    host.session.save_cover(&mut host.state, |page| {
        let url = url::Url::parse(page).unwrap();
        assert!(url.query_pairs().any(|(key, value)| key == "scope" && value.split(' ').any(|scope| scope == "ugc-image-upload")));
        come_back("code=made-up")(page)
    });
    assert_eq!(host.state.library.cover_edit.as_ref().unwrap().stage, CoverStage::Asking);
    host.rest();
    assert!(host.state.library.cover_edit.is_none(), "{:?}", host.state.library.cover_edit.as_ref().unwrap().error);
    assert_eq!(host.state.library.uploaded.len(), 1);
    assert!(host.state.library.uploaded.contains_key(&mine().1));
    let sent = uploads(&host);
    assert_eq!(sent.len(), 1);
    let jpeg = BASE64_STANDARD.decode(&sent[0].body).unwrap();
    let saved = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).unwrap().to_rgb8();
    assert_eq!(saved.dimensions(), (40, 40));
    assert!(saved.pixels().all(|pixel| pixel[2] > 245 && pixel[0] < 10));
    host.act(photo());
    host.rest();
    assert!(!host.state.library.cover_edit.as_ref().unwrap().needs_permission);
    for _ in 0..2 {
        host.session.save_cover(&mut host.state, |_| panic!("already allowed"));
    }
    host.rest();
    assert_eq!(uploads(&host).len(), 2);
}

#[test]
fn missing_permission_keeps_the_preview_and_the_previous_sign_in() {
    let mut host = open(Host::start(|request| {
        if is_code(request) { token(&format!("{SCOPE} user-follow-modify"), 3600) } else { None }
    }));
    host.act(photo());
    host.rest();
    for answer in ["error=access_denied", "code=made-up"] {
        host.session.save_cover(&mut host.state, come_back(answer));
        host.rest();
        let edit = host.state.library.cover_edit.as_ref().unwrap();
        assert_eq!(edit.stage, CoverStage::Ready);
        assert!(edit.error.is_some() && edit.image.is_some() && edit.needs_permission);
        assert!(uploads(&host).is_empty() && !host.session.expired());
    }
    host.act(Action::CancelCover);
    assert!(host.state.library.cover_edit.is_none());
}

#[test]
fn a_collaborator_can_edit_songs_but_not_the_picture() {
    let mut host = open(Host::start(|request| {
        if request.path != "/v1/me/playlists" { return None }
        let list = playlist("Mine", "other").replace("\"collaborative\":false", "\"collaborative\":true");
        Reply::json(page(&[list], 1, 0, false))
    }));
    let list = host.collection(&mine().1).unwrap();
    assert!(list.editable && !list.owned);
    host.act(photo());
    assert!(host.state.library.cover_edit.is_none());
}

#[test]
fn invalid_files_and_late_reads_never_open_the_editor() {
    let mut host = open(Host::start(|_| None));
    let file = CoverFile(Arc::new(rune::FileHandle::from_bytes("photo.jpg", b"not an image".to_vec())));
    host.act(Action::ChooseCover { playlist: mine().1, file });
    host.rest();
    assert!(host.state.library.cover_edit.is_none() && host.state.saying().is_some());
    host.act(photo());
    assert_eq!(host.state.library.cover_edit.as_ref().unwrap().stage, CoverStage::Reading);
    host.show(Route::Home);
    host.rest();
    assert!(host.state.library.cover_edit.is_none());
    assert!(uploads(&host).is_empty());
}
