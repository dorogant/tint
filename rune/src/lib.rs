//! Tint's interface in Rune: one window tree for the Mac and for Windows.
//!
//! `app` holds the window's state and the `Backend` every command goes to;
//! `model` and `player` are what the views read; the rest are the views. Nothing
//! here opens a socket, a file or an audio device.

pub mod app;
pub mod appearance;
pub mod backdrop;
pub mod components;
pub mod connect;
pub mod controls;
#[doc(hidden)]
pub mod cut;
pub mod faces;
pub mod form;
pub mod fx;
pub mod growth;
pub mod icons;
pub mod library;
pub mod looks;
mod menus;
pub mod model;
mod motion;
pub mod navigation;
mod pace;
pub mod player;
pub mod playing;
pub mod preferences;
pub mod relief;
mod said;
pub mod search;
pub mod settings;
#[cfg(feature = "spotify")]
pub mod spotify;
pub mod stats;
pub mod theme;
pub mod toolbar;
pub mod transport;
pub mod updates;
pub mod visualizer;
pub mod visuals;
pub mod welcome;
pub mod words;
pub mod youtube;
