//! Sesión del estudio: el motor corre siempre (vista previa) y la grabación y
//! la emisión se agregan o quitan en caliente. Sin dependencias de interfaz.

mod devices;
mod preview;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use media_engine::{Config, Engine, Media, Overlays, Pattern, Scene, ScreenSource};
use media_output::{Output, Target, Track};
use serde::{Deserialize, Serialize};

pub use devices::{list as list_devices, Device, Devices};
pub use media_engine::Encoder;
use preview::PreviewServer;

const RECORDING: &str = "grabacion";
const MIN_FREE_BYTES: u64 = 2_000_000_000;

#[derive(Clone, Debug, Deserialize)]
pub struct Setup {
    /// `None`: fuente de prueba.
    pub camera: Option<String>,
    pub microphone: Option<String>,
    pub encoder: String,
    /// Monitor (`ANCHOxALTO+X+Y`) o ventana (`window:N`) a capturar.
    #[serde(default)]
    pub screen: Option<String>,
}

/// Textos y logo, tal como llegan de la interfaz.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Texts {
    pub title: String,
    pub guest: String,
    pub show_guest: bool,
    pub message: String,
    pub logo: Option<String>,
}

/// Destino de emisión. No implementa `Debug` a propósito: la clave es secreta.
#[derive(Clone, Deserialize)]
pub struct Destination {
    pub name: String,
    pub server: String,
    pub key: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CaptureView {
    pub name: String,
    pub live: bool,
    pub restarts: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct OutputView {
    pub name: String,
    pub state: String,
    pub dropped: u64,
    pub reconnects: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub session: u64,
    pub timestamp_ms: u64,
    pub scene: u8,
    /// Hay pantalla abierta (escena 4 disponible).
    pub screen: bool,
    pub muted: bool,
    pub fps: f64,
    pub recording_secs: Option<u64>,
    pub streaming_secs: Option<u64>,
    pub captures: Vec<CaptureView>,
    pub destinations: Vec<OutputView>,
    pub recording: Option<OutputView>,
    pub error: Option<String>,
}

struct Mutable {
    scene: u8,
    muted: bool,
    recording_since: Option<Instant>,
    streaming_since: Option<Instant>,
    /// (instante, frames) de la muestra anterior, para calcular fps.
    sample: (Instant, u64),
    fps: f64,
    error: Option<String>,
}

pub struct Studio {
    engine: Engine,
    outputs: Arc<RwLock<Vec<Arc<Output>>>>,
    preview: PreviewServer,
    screen: bool,
    session: u64,
    state: Mutex<Mutable>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn rtmp_url(destination: &Destination) -> Result<String> {
    let server = destination.server.trim().trim_end_matches('/');
    let key = destination.key.trim();
    let name = &destination.name;
    if !(server.starts_with("rtmp://") || server.starts_with("rtmps://")) {
        bail!("{name}: el servidor debe empezar con rtmp:// o rtmps://");
    }
    if key.is_empty() {
        bail!("{name}: falta la clave de transmisión");
    }
    if server.chars().chain(key.chars()).any(char::is_whitespace) {
        bail!("{name}: el servidor y la clave no pueden tener espacios");
    }
    Ok(format!("{server}/{key}"))
}

fn view(output: &Output) -> OutputView {
    let status = output.status();
    OutputView {
        name: status.name,
        state: format!("{:?}", status.state),
        dropped: status.video_dropped,
        reconnects: status.reconnects,
    }
}

impl Studio {
    /// Abre los dispositivos y la vista previa. No graba ni transmite.
    pub fn open(setup: &Setup) -> Result<Self> {
        gst::init()?;
        let encoder = match setup.encoder.as_str() {
            "x264" => Encoder::X264,
            "nvenc" => Encoder::Nvenc,
            "vaapi" => Encoder::Vaapi,
            other => bail!("encoder desconocido: {other}"),
        };
        let screen = setup
            .screen
            .as_deref()
            .map(str::parse::<ScreenSource>)
            .transpose()?;
        let config = Config {
            screen,
            width: 1280,
            height: 720,
            fps: 30,
            video_kbps: 2500,
            audio_kbps: 128,
            encoder,
            camera: setup.camera.clone(),
            microphone: setup.microphone.clone(),
            preview: true,
            pattern: Pattern::Ball,
        };
        let outputs: Arc<RwLock<Vec<Arc<Output>>>> = Arc::default();
        let sinks = outputs.clone();
        let engine = Engine::new(&config, move |media, sample| {
            let track = match media {
                Media::Video => Track::Video,
                Media::Audio => Track::Audio,
            };
            for output in sinks.read().unwrap().iter() {
                output.push(track, sample);
            }
        })?;
        let preview = PreviewServer::start()?;
        let frames = preview.sink();
        engine.on_preview(move |jpeg| frames.push(jpeg))?;
        engine.start()?;
        Ok(Self {
            engine,
            outputs,
            preview,
            screen: screen.is_some(),
            session: now_ms(),
            state: Mutex::new(Mutable {
                scene: 2,
                muted: false,
                recording_since: None,
                streaming_since: None,
                sample: (Instant::now(), 0),
                fps: 0.0,
                error: None,
            }),
        })
    }

    pub fn preview_url(&self) -> String {
        self.preview.url()
    }

    /// Supervisa capturas y salidas; llamar unas 10 veces por segundo.
    pub fn tick(&self) {
        let error = self.engine.poll_error();
        self.engine.tick();
        let outputs = self.outputs.read().unwrap().clone();
        outputs.iter().for_each(|o| o.tick());

        let mut state = self.state.lock().unwrap();
        if error.is_some() {
            state.error = error;
        }
        let elapsed = state.sample.0.elapsed().as_secs_f64();
        if elapsed >= 1.0 {
            let frames = self.engine.video_frames();
            state.fps = (frames - state.sample.1) as f64 / elapsed;
            state.sample = (Instant::now(), frames);
        }
    }

    pub fn audio_level_db(&self) -> f64 {
        self.engine.audio_level_db()
    }

    /// 1 cámara, 2 cámara con título, 3 aviso, 4 pantalla con cámara.
    pub fn set_scene(&self, scene: u8) -> Result<()> {
        let target = match scene {
            1 => Scene::Camera,
            2 => Scene::CameraTitle,
            3 => Scene::Card,
            4 => Scene::Screen,
            _ => bail!("escena desconocida: {scene}"),
        };
        self.engine.set_scene(target)?;
        self.state.lock().unwrap().scene = scene;
        Ok(())
    }

    pub fn set_texts(&self, texts: &Texts) -> Result<()> {
        let limit = |text: &str, max: usize| text.chars().take(max).collect::<String>();
        self.engine.set_overlays(&Overlays {
            title: limit(&texts.title, 60),
            guest: limit(&texts.guest, 60),
            show_guest: texts.show_guest,
            message: limit(&texts.message, 280),
            logo: texts.logo.as_ref().map(PathBuf::from),
        })
    }

    pub fn set_muted(&self, muted: bool) -> Result<()> {
        self.engine.set_muted(muted)?;
        self.state.lock().unwrap().muted = muted;
        Ok(())
    }

    /// Hay grabación o emisión en curso.
    pub fn busy(&self) -> bool {
        !self.outputs.read().unwrap().is_empty()
    }

    pub fn start_recording(&self, folder: &Path) -> Result<PathBuf> {
        let mut state = self.state.lock().unwrap();
        if state.recording_since.is_some() {
            bail!("ya se está grabando");
        }
        std::fs::create_dir_all(folder).context("no se pudo crear la carpeta de grabación")?;
        if fs2::available_space(folder)? < MIN_FREE_BYTES {
            bail!("quedan menos de 2 GB libres en el disco");
        }
        let path = folder.join(format!("kerygma-{}.mkv", now_ms()));
        let output = Arc::new(Output::new(RECORDING, Target::File(path.clone())));
        output.tick();
        self.outputs.write().unwrap().push(output);
        state.recording_since = Some(Instant::now());
        Ok(path)
    }

    pub fn stop_recording(&self) {
        self.remove(|name| name == RECORDING);
        self.state.lock().unwrap().recording_since = None;
    }

    pub fn start_stream(&self, destinations: &[Destination]) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if state.streaming_since.is_some() {
            bail!("ya se está transmitiendo");
        }
        if destinations.is_empty() {
            bail!("activa al menos un destino");
        }
        // Validar todos antes de abrir ninguno.
        let mut outputs = Vec::new();
        for destination in destinations {
            if destination.name == RECORDING {
                bail!("nombre de destino reservado");
            }
            let target = Target::Rtmp(rtmp_url(destination)?);
            outputs.push(Arc::new(Output::new(destination.name.clone(), target)));
        }
        outputs.iter().for_each(|o| o.tick());
        self.outputs.write().unwrap().extend(outputs);
        state.streaming_since = Some(Instant::now());
        Ok(())
    }

    pub fn stop_stream(&self) {
        self.remove(|name| name != RECORDING);
        self.state.lock().unwrap().streaming_since = None;
    }

    fn remove(&self, matches: impl Fn(&str) -> bool) {
        let removed: Vec<Arc<Output>> = {
            let mut outputs = self.outputs.write().unwrap();
            let (removed, kept) = outputs.drain(..).partition(|o| matches(&o.status().name));
            *outputs = kept;
            removed
        };
        // Fuera del candado: cerrar puede tardar y el motor no debe esperar.
        removed.iter().for_each(|o| o.stop());
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.state.lock().unwrap();
        let outputs = self.outputs.read().unwrap();
        let named = |recording: bool| {
            outputs
                .iter()
                .map(|o| view(o))
                .filter(move |v| (v.name == RECORDING) == recording)
        };
        Snapshot {
            session: self.session,
            timestamp_ms: now_ms(),
            scene: state.scene,
            screen: self.screen,
            muted: state.muted,
            fps: state.fps,
            recording_secs: state.recording_since.map(|t| t.elapsed().as_secs()),
            streaming_secs: state.streaming_since.map(|t| t.elapsed().as_secs()),
            captures: self
                .engine
                .capture_status()
                .into_iter()
                .map(|c| CaptureView {
                    name: c.name.to_string(),
                    live: c.live,
                    restarts: c.restarts,
                })
                .collect(),
            destinations: named(false).collect(),
            recording: named(true).next(),
            error: state.error.clone(),
        }
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        // Finaliza la grabación antes de apagar el motor.
        self.remove(|_| true);
        self.engine.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn destination(server: &str, key: &str) -> Destination {
        Destination {
            name: "YouTube".into(),
            server: server.into(),
            key: key.into(),
        }
    }

    #[test]
    fn builds_and_validates_rtmp_urls() {
        let ok = rtmp_url(&destination(" rtmps://a.example/live2/ ", "abc ")).unwrap();
        assert_eq!(ok, "rtmps://a.example/live2/abc");
        assert!(rtmp_url(&destination("https://a.example", "abc")).is_err());
        assert!(rtmp_url(&destination("rtmp://a.example", "")).is_err());
        assert!(rtmp_url(&destination("rtmp://a.example", "a b")).is_err());
    }
}
