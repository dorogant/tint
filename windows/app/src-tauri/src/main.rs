// A release build is a window app: without this Windows opens a console beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backdrop;
mod journal;

use backdrop::Backdrop;
use serde::Serialize;
use tauri::{Manager, RunEvent, State, WindowEvent};

/// What the page shows about the picture drawn behind it. For now this is how the
/// build on GitHub's Windows machine proves the page can reach the app and that
/// frames are being drawn.
#[derive(Serialize)]
struct About {
    adapter: String,
    backend: String,
    frames: u64,
}

#[tauri::command]
fn about(backdrop: State<'_, Backdrop>) -> About {
    About { adapter: backdrop.adapter().to_owned(), backend: backdrop.backend().to_owned(), frames: backdrop.frames() }
}

#[tauri::command]
fn page_ready() {
    journal::note("page: ready");
}

fn main() {
    journal::note(&format!("tint {} starting", env!("CARGO_PKG_VERSION")));
    let app = tauri::Builder::default()
        .setup(|app| {
            let window = app.get_webview_window("main").ok_or("the main window is missing")?;
            let backdrop = Backdrop::start(window)?;
            app.manage(backdrop);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![about, page_ready])
        .build(tauri::generate_context!())
        .expect("Tint could not start");

    app.run(|app, event| {
        if let RunEvent::WindowEvent { label, event, .. } = event {
            if label != "main" {
                return;
            }
            let Some(backdrop) = app.try_state::<Backdrop>() else { return };
            match event {
                WindowEvent::Resized(size) => backdrop.resize(size.width, size.height),
                WindowEvent::Destroyed => backdrop.stop(),
                _ => {}
            }
        }
    });
}
