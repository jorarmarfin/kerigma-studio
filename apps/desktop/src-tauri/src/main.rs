//! Capa fina entre la interfaz y `studio`. No expone shell ni rutas libres.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use studio::{Destination, Devices, Setup, Studio, Texts};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};

#[derive(Default, Clone)]
struct App {
    studio: Arc<Mutex<Option<Arc<Studio>>>>,
    /// Serializa abrir/cambiar dispositivos.
    opening: Arc<Mutex<()>>,
}

impl App {
    fn current(&self) -> Result<Arc<Studio>, String> {
        self.studio
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "el estudio todavía no está abierto".to_string())
    }
}

#[derive(Serialize, Clone)]
struct Levels {
    timestamp_ms: u64,
    session: u64,
    peak_db: f64,
}

fn text(error: impl std::fmt::Display) -> String {
    format!("{error:#}")
}

/// Las órdenes que tocan dispositivos o disco no deben bloquear la interfaz.
async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(text)?
}

#[tauri::command]
async fn list_devices() -> Result<Devices, String> {
    blocking(|| Ok(studio::list_devices())).await
}

#[tauri::command]
async fn open_studio(app: State<'_, App>, setup: Setup) -> Result<String, String> {
    let app = app.inner().clone();
    blocking(move || {
        let _opening = app.opening.lock().unwrap();
        if app.current().is_ok_and(|s| s.busy()) {
            return Err("detén la grabación y la emisión antes de cambiar".into());
        }
        // Soltar el anterior primero libera la cámara.
        let previous = app.studio.lock().unwrap().take();
        drop(previous);
        let studio = Arc::new(Studio::open(&setup).map_err(text)?);
        let url = studio.preview_url();
        *app.studio.lock().unwrap() = Some(studio);
        Ok(url)
    })
    .await
}

#[tauri::command]
fn set_scene(app: State<'_, App>, scene: u8) -> Result<(), String> {
    app.current()?.set_scene(scene).map_err(text)
}

#[tauri::command]
async fn set_texts(app: State<'_, App>, texts: Texts) -> Result<(), String> {
    let studio = app.current()?;
    blocking(move || studio.set_texts(&texts).map_err(text)).await
}

#[tauri::command]
fn set_audio(app: State<'_, App>, muted: bool) -> Result<(), String> {
    app.current()?.set_muted(muted).map_err(text)
}

#[tauri::command]
async fn start_recording(handle: AppHandle, app: State<'_, App>) -> Result<String, String> {
    let studio = app.current()?;
    let folder = handle
        .path()
        .video_dir()
        .map_err(text)?
        .join("Kerygma Studio");
    blocking(move || {
        let path = studio.start_recording(&folder).map_err(text)?;
        Ok(path.display().to_string())
    })
    .await
}

#[tauri::command]
async fn stop_recording(app: State<'_, App>) -> Result<(), String> {
    let studio = app.current()?;
    blocking(move || {
        studio.stop_recording();
        Ok(())
    })
    .await
}

#[tauri::command]
async fn start_stream(app: State<'_, App>, destinations: Vec<Destination>) -> Result<(), String> {
    let studio = app.current()?;
    blocking(move || studio.start_stream(&destinations).map_err(text)).await
}

#[tauri::command]
async fn stop_stream(app: State<'_, App>) -> Result<(), String> {
    let studio = app.current()?;
    blocking(move || {
        studio.stop_stream();
        Ok(())
    })
    .await
}

/// Supervisa el motor y publica niveles (10 Hz) y estado (1 Hz).
fn supervise(handle: AppHandle, app: App) {
    std::thread::spawn(move || {
        let mut count = 0u64;
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let Ok(studio) = app.current() else { continue };
            studio.tick();
            let snapshot = studio.snapshot();
            let _ = handle.emit(
                "audio:levels",
                Levels {
                    timestamp_ms: snapshot.timestamp_ms,
                    session: snapshot.session,
                    peak_db: studio.audio_level_db(),
                },
            );
            count += 1;
            if count.is_multiple_of(10) {
                let _ = handle.emit("engine:stats", snapshot);
            }
        }
    });
}

fn main() {
    let app = App::default();
    let on_exit = app.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app.clone())
        .setup(move |tauri_app| {
            supervise(tauri_app.handle().clone(), app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_devices,
            open_studio,
            set_scene,
            set_texts,
            set_audio,
            start_recording,
            stop_recording,
            start_stream,
            stop_stream
        ])
        .build(tauri::generate_context!())
        .expect("no se pudo iniciar Kerygma Studio")
        .run(move |_, event| {
            if let RunEvent::Exit = event {
                // Cierra las salidas para que la grabación quede finalizada.
                let studio = on_exit.studio.lock().unwrap().take();
                drop(studio);
            }
        });
}
