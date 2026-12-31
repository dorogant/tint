//! A playlist's cover, changed by whoever owns it: the picture is read and made smaller off the window's thread,
//! cut to the square that was chosen and sent as a JPEG within Spotify's 256 KB, which counts the Base64.
//!
//! It takes a permission that signing in doesn't ask for. The first Save asks in the browser, beside the sign-in
//! in use, the way following does. Spotify takes a while to list a new cover, so the picture that was sent
//! stands in for it (`Library::uploaded`) until the listed one changes.

use super::{Loaded, Session};
use crate::connect;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageBuffer, ImageDecoder, ImageReader, Limits, Rgba, imageops};
use rune::Pixels;
use std::io::{Cursor, Read};
use tint_ui::app::State;
use tint_ui::library::CoverFile;
use tint_ui::model::{ArtId, CoverEdit, CoverStage, Crop};
use tint_ui::words::{relay, t};
use tint_web::ApiError;
use tint_web::uri::{self, Kind};

const BAD_IMAGE: &str = "Choose a JPEG or PNG image up to 24 MB and 32 megapixels.";
const MAX_FILE: u64 = 24 * 1024 * 1024;
const MAX_JPEG: usize = 256_000 / 4 * 3;

fn read(file: CoverFile) -> Option<Pixels> {
    let mut bytes = Vec::new();
    file.0.reader().ok()?.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_FILE {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if width * height > 32_000_000 || decoder.total_bytes() > 128 * 1024 * 1024 {
        return None;
    }
    let orientation = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if width.max(height) > 1920 {
        picture = picture.thumbnail(1920, 1920);
    }
    picture.apply_orientation(orientation);
    let mut image = picture.into_rgba8();
    for pixel in image.pixels_mut().filter(|pixel| pixel[3] != 255) {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
        pixel[3] = 255;
    }
    Some(Pixels::from_rgba(image.width(), image.height(), image.into_raw()))
}

fn square(image: &Pixels, crop: Crop) -> Option<(Vec<u8>, Pixels)> {
    image.with_rgba(|width, height, rgba| {
        let source = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, rgba)?;
        let side = (width.min(height) as f32 / crop.zoom.clamp(1.0, 3.0)).round().max(1.0) as u32;
        let [left, top, ..] = crop.frame((width, height), side as f32);
        let start = |offset: f32, length: u32| ((-offset).round() as u32).min(length - side);
        let area = imageops::crop_imm(&source, start(left, width), start(top, height), side, side);
        let mut size = side.min(640);
        for quality in [90, 78, 64, 50] {
            if quality == 50 {
                size = size.min(320);
            }
            let scaled = imageops::resize(&*area, size, size, imageops::FilterType::Triangle);
            let rgb = DynamicImage::ImageRgba8(scaled).into_rgb8();
            let mut jpeg = Vec::new();
            JpegEncoder::new_with_quality(&mut jpeg, quality).encode_image(&rgb).ok()?;
            if jpeg.len() <= MAX_JPEG {
                let pixels = DynamicImage::ImageRgb8(rgb).into_rgba8().into_raw();
                return Some((jpeg, Pixels::from_rgba(size, size, pixels)));
            }
        }
        None
    })?
}

impl Session {
    fn owns_cover(&self, playlist: &str) -> bool {
        let Some(list) = self.lists.get(playlist).and_then(|listed| listed.playlist.as_ref()) else { return false };
        self.showing.as_deref() == Some(playlist) && self.library.profile().is_some_and(|me| me.id == list.owner.id)
    }

    pub(super) fn choose_cover(&mut self, state: &mut State, playlist: String, file: CoverFile) {
        if !self.owns_cover(&playlist) || state.library.cover_edit.as_ref().is_some_and(|edit| edit.stage != CoverStage::Ready) {
            return;
        }
        let ticket = self.revision();
        self.cover_ticket = ticket;
        state.library.cover_edit = Some(CoverEdit {
            playlist, image: None, crop: Crop::default(), stage: CoverStage::Reading,
            needs_permission: !self.client.tokens().has_covers(), error: None,
        });
        self.run(move |_| Loaded::CoverRead(ticket, read(file)));
    }

    pub(super) fn cover_read(&mut self, state: &mut State, ticket: u64, image: Option<Pixels>) -> bool {
        let Some(edit) = state.library.cover_edit.as_mut().filter(|_| self.cover_ticket == ticket) else { return false };
        if let Some(image) = image {
            edit.image = Some(image);
            edit.stage = CoverStage::Ready;
        } else {
            state.library.cover_edit = None;
            state.say(BAD_IMAGE, true);
        }
        true
    }

    pub(super) fn cancel_cover(&mut self, state: &mut State) {
        if state.library.cover_edit.take_if(|edit| edit.stage != CoverStage::Saving).is_some() {
            self.cancel_cover_permission();
        }
    }

    pub fn save_cover(&mut self, state: &mut State, browse: impl Fn(&str) -> bool + Send + 'static) {
        let Some(edit) = &mut state.library.cover_edit else { return };
        if !matches!(edit.stage, CoverStage::Ready | CoverStage::Asking) {
            return;
        }
        if !self.client.tokens().has_covers() || edit.stage == CoverStage::Asking {
            if self.request_permission(true, browse) {
                edit.stage = CoverStage::Asking;
                edit.error = None;
            } else {
                edit.error = Some(t("The Spotify callback port is in use. Finish the other sign-in and try again.").into());
            }
            return;
        }
        self.upload_cover(state);
    }

    pub(super) fn cover_allowed(&mut self, state: &mut State, answer: Result<(), String>) -> bool {
        let Some(edit) = &mut state.library.cover_edit else { return false };
        if let Err(message) = answer {
            edit.stage = CoverStage::Ready;
            edit.error = Some(relay(&message));
        } else {
            self.upload_cover(state);
        }
        true
    }

    fn upload_cover(&mut self, state: &mut State) {
        let Some(edit) = &mut state.library.cover_edit else { return };
        if !self.owns_cover(&edit.playlist) {
            self.cancel_cover(state);
            state.say("Only the playlist owner can change its cover.", true);
            return;
        }
        let Some(id) = uri::id(&edit.playlist, Kind::Playlist).map(str::to_owned) else { return };
        let Some(image) = edit.image.clone() else { return };
        let (ticket, crop) = (self.cover_ticket, edit.crop);
        edit.stage = CoverStage::Saving;
        edit.needs_permission = false;
        edit.error = None;
        self.run(move |client| {
            let result = square(&image, crop).ok_or_else(|| ApiError::Decode(BAD_IMAGE.into())).and_then(|(jpeg, pixels)| {
                client.upload_playlist_cover(&id, &jpeg).map(|()| pixels)
            });
            Loaded::CoverSaved(ticket, result)
        });
    }

    pub(super) fn cover_saved(&mut self, state: &mut State, ticket: u64, result: Result<Pixels, ApiError>) -> bool {
        let Some(edit) = state.library.cover_edit.as_mut().filter(|_| self.cover_ticket == ticket) else { return false };
        match result {
            Ok(image) => {
                let id = ArtId::from(format!("upload:{}:{ticket}", edit.playlist));
                state.art.insert(id.clone(), image);
                state.library.uploaded.insert(edit.playlist.clone(), id);
                state.library.cover_edit = None;
                state.say("Playlist cover updated.", false);
            }
            Err(error) => {
                self.heard(&error);
                edit.stage = CoverStage::Ready;
                edit.needs_permission = !self.client.tokens().has_covers();
                edit.error = Some(relay(&connect::message(&error)));
            }
        }
        true
    }
}
