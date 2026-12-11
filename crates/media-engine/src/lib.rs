//! Composición y codificación única (H.264 + AAC).

mod capture;
mod overlay;
mod screen;
mod window;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use gst::prelude::*;
use gst_app::{AppSink, AppSinkCallbacks, AppSrc};

use capture::Capture;
pub use capture::CaptureStatus;
pub use overlay::Overlays;
pub use screen::{Region, ScreenSource};
pub use window::{list_windows, Window};

/// Margen para que lleguen los datos de captura antes de componer o mezclar.
const LATENCY_NS: u64 = 200_000_000;

#[derive(Clone, Copy, Debug)]
pub enum Encoder {
    X264,
    Nvenc,
    Vaapi,
}

#[derive(Clone, Copy, Debug)]
pub enum Pattern {
    Ball,
    /// Ruido: peor caso para el encoder.
    Snow,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub video_kbps: u32,
    pub audio_kbps: u32,
    pub encoder: Encoder,
    /// `None`: patrón sintético.
    pub camera: Option<String>,
    /// `None`: tono sintético.
    pub microphone: Option<String>,
    /// Monitor o ventana; habilita la escena `Screen`.
    pub screen: Option<ScreenSource>,
    /// Genera además JPEG reducidos para la vista previa.
    pub preview: bool,
    /// Patrón de `videotestsrc` cuando no hay cámara (`ball`, `snow`...).
    pub pattern: Pattern,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Camera,
    CameraTitle,
    Card,
    /// Pantalla completa con la cámara en una esquina.
    Screen,
}

#[derive(Clone, Copy)]
pub enum Media {
    Video,
    Audio,
}

pub const SILENCE_DB: f64 = -90.0;

/// Canal más fuerte del mensaje de `level`.
fn peak_db(structure: &gst::StructureRef) -> Option<f64> {
    if structure.name() != "level" {
        return None;
    }
    let peaks = structure.get::<gst::glib::ValueArray>("peak").ok()?;
    let peak = peaks
        .iter()
        .filter_map(|v| v.get::<f64>().ok())
        .fold(SILENCE_DB, f64::max);
    Some(peak)
}

pub struct Engine {
    pipeline: gst::Pipeline,
    video_frames: Arc<AtomicU64>,
    clock: gst::Clock,
    /// Cámara, micrófono y, si se configuró, pantalla.
    captures: Vec<Capture>,
    size: (u32, u32),
    has_screen: bool,
    level_db: Mutex<f64>,
    look: Mutex<(Scene, Overlays)>,
}

impl Engine {
    pub fn new<F>(config: &Config, on_sample: F) -> Result<Self>
    where
        F: Fn(Media, &gst::Sample) + Send + Sync + 'static,
    {
        let Config {
            width,
            height,
            fps,
            video_kbps,
            audio_kbps,
            ..
        } = *config;
        if width == 0 || height == 0 || fps == 0 || video_kbps == 0 || audio_kbps == 0 {
            bail!("dimensiones, fps y bitrates deben ser mayores que cero");
        }
        let gop = fps * 2;
        let raw =
            format!("video/x-raw,format=I420,width={width},height={height},framerate={fps}/1");
        let pcm = "audio/x-raw,format=S16LE,layout=interleaved,rate=48000,channels=2";

        let camera = if config.camera.is_some() {
            format!("v4l2src name=source ! image/jpeg,width={width},height={height},framerate={fps}/1 ! jpegdec")
        } else {
            let pattern = match config.pattern {
                Pattern::Ball => "ball",
                Pattern::Snow => "snow",
            };
            format!("videotestsrc name=source is-live=true pattern={pattern} ! {raw}")
        };
        let camera = format!("{camera} ! videoconvert ! videoscale ! videorate ! {raw}");
        let microphone = if config.microphone.is_some() {
            "pulsesrc name=source"
        } else {
            "audiotestsrc name=source is-live=true wave=ticks"
        };
        let microphone = format!("{microphone} ! audioconvert ! audioresample ! {pcm}");
        let encoder = match config.encoder {
            Encoder::X264 => format!("x264enc tune=zerolatency speed-preset=veryfast bitrate={video_kbps} key-int-max={gop}"),
            Encoder::Nvenc => format!("nvh264enc bitrate={video_kbps} gop-size={gop} rc-mode=cbr preset=low-latency-hq zerolatency=true"),
            Encoder::Vaapi => format!("vah264enc bitrate={video_kbps} key-int-max={gop} rate-control=cbr b-frames=0"),
        };

        let input = "is-live=true format=time max-bytes=0 max-buffers=0 max-time=500000000 leaky-type=downstream";
        let description = format!(
            "compositor name=comp background=black latency={LATENCY_NS} ! {raw} \
               ! gdkpixbufoverlay name=logo offset-x=-28 offset-y=24 \
               ! textoverlay name=message auto-resize=false halignment=center valignment=center line-alignment=center xpad=80 font-desc=\"Sans 44px\" \
               ! textoverlay name=guest auto-resize=false halignment=left valignment=bottom xpad=32 ypad=112 shaded-background=true font-desc=\"Sans 30px\" \
               ! textoverlay name=title auto-resize=false halignment=left valignment=bottom xpad=32 ypad=40 shaded-background=true font-desc=\"Sans Bold 40px\" \
               ! tee name=composed ! queue \
               ! videoconvert ! video/x-raw,format=NV12 ! queue ! {encoder} \
               ! h264parse config-interval=-1 ! video/x-h264,stream-format=avc,alignment=au \
               ! appsink name=vsink sync=false \
             appsrc name=camera_in {input} caps={raw} ! queue ! comp.sink_0 \
             videotestsrc is-live=true pattern=solid-color foreground-color=0xff1b2a4a ! {raw} ! queue ! comp.sink_1 \
             audiomixer name=amix latency={LATENCY_NS} ! {pcm} ! audioconvert ! volume name=volume ! level name=meter interval=100000000 post-messages=true ! queue \
               ! avenc_aac bitrate={audio_bps} ! aacparse \
               ! audio/mpeg,mpegversion=4,stream-format=raw ! appsink name=asink sync=false \
             audiotestsrc is-live=true wave=silence ! {pcm} ! queue ! amix. \
             appsrc name=mic_in {input} caps=\"{pcm}\" ! queue ! amix.",
            audio_bps = audio_kbps * 1000,
        );
        let description = if config.screen.is_some() {
            format!("{description} appsrc name=screen_in {input} caps={raw} ! queue ! comp.sink_2")
        } else {
            description
        };
        // La rama de preview descarta antes que frenar la codificación.
        let description = if config.preview {
            format!(
                "{description} composed. ! queue leaky=downstream max-size-buffers=1 max-size-bytes=0 max-size-time=0 \
                 ! videorate drop-only=true ! videoscale ! video/x-raw,width=640,height=360,framerate=15/1 \
                 ! videoconvert ! jpegenc quality=75 ! appsink name=preview sync=false max-buffers=1 drop=true"
            )
        } else {
            description
        };

        let pipeline = gst::parse::launch(&description)?
            .downcast::<gst::Pipeline>()
            .ok()
            .context("la descripción no es un pipeline")?;
        let element = |name: &str| {
            pipeline
                .by_name(name)
                .with_context(|| format!("falta {name}"))
        };

        let app = |name: &str| -> Result<AppSrc> {
            element(name)?
                .downcast::<AppSrc>()
                .ok()
                .context("no es appsrc")
        };
        // Valores del usuario: siempre por propiedad, nunca concatenados.
        let mic_device = config.microphone.clone().filter(|d| d != "default");
        let mut captures = vec![
            Capture::new("camara", camera, config.camera.clone(), app("camera_in")?),
            Capture::new("microfono", microphone, mic_device, app("mic_in")?),
        ];
        if let Some(source) = config.screen {
            let target = app("screen_in")?;
            let capture = |description| Capture::new("pantalla", description, None, target);
            captures.push(match source {
                ScreenSource::Monitor(region) => capture(region.description(fps, &raw)),
                ScreenSource::Window(id) => {
                    capture(window::description(&raw)).fed_by(window::feed(id, fps))
                }
            });
        }
        // La pantalla va al fondo; cámara y aviso, encima.
        let comp = element("comp")?;
        for (pad, zorder, live) in [
            ("sink_2", 0u32, true),
            ("sink_0", 1, true),
            ("sink_1", 2, false),
        ] {
            let Some(pad) = comp.static_pad(pad) else {
                continue;
            };
            pad.set_property("zorder", zorder);
            // Sin señal, a negro tras 1 s en vez de congelar la imagen.
            if live {
                pad.set_property("max-last-buffer-repeat", 1_000_000_000u64);
            }
        }

        let video_frames = Arc::new(AtomicU64::new(0));
        let on_sample = Arc::new(on_sample);
        for (name, media) in [("vsink", Media::Video), ("asink", Media::Audio)] {
            let sink = element(name)?
                .downcast::<AppSink>()
                .ok()
                .context("no es appsink")?;
            let on_sample = on_sample.clone();
            let frames = video_frames.clone();
            sink.set_callbacks(
                AppSinkCallbacks::builder()
                    .new_sample(move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        if matches!(media, Media::Video) {
                            frames.fetch_add(1, Ordering::Relaxed);
                        }
                        on_sample(media, &sample);
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            );
        }

        let clock = gst::SystemClock::obtain();
        pipeline.use_clock(Some(&clock));
        let engine = Self {
            pipeline,
            video_frames,
            clock,
            captures,
            size: (width, height),
            has_screen: config.screen.is_some(),
            level_db: Mutex::new(SILENCE_DB),
            look: Mutex::new((Scene::CameraTitle, Overlays::default())),
        };
        engine.set_scene(Scene::CameraTitle)?;
        Ok(engine)
    }

    fn element(&self, name: &str) -> Result<gst::Element> {
        self.pipeline
            .by_name(name)
            .with_context(|| format!("falta {name}"))
    }

    /// Cambia de escena en caliente, sin reiniciar el pipeline.
    pub fn set_scene(&self, scene: Scene) -> Result<()> {
        if scene == Scene::Screen && !self.has_screen {
            bail!("elige una pantalla o ventana en Fuentes y pulsa Aplicar");
        }
        let comp = self.element("comp")?;
        let pad = |name: &str| comp.static_pad(name).context("falta pad del compositor");
        let show = |pad: &gst::Pad, visible: bool| {
            pad.set_property("alpha", if visible { 1.0f64 } else { 0.0 });
        };
        let camera = pad("sink_0")?;
        // Ancho y alto 0: tamaño original de la cámara (todo el lienzo).
        let (x, y, w, h) = if scene == Scene::Screen {
            screen::corner(self.size.0, self.size.1)
        } else {
            (0, 0, 0, 0)
        };
        for (property, value) in [("xpos", x), ("ypos", y), ("width", w), ("height", h)] {
            camera.set_property(property, value);
        }
        show(&camera, scene != Scene::Card);
        show(&pad("sink_1")?, scene == Scene::Card);
        if self.has_screen {
            show(&pad("sink_2")?, scene == Scene::Screen);
        }
        let mut look = self.look.lock().unwrap();
        look.0 = scene;
        overlay::apply_texts(&self.pipeline, scene, &look.1)
    }

    /// Cambia textos y logo. Si el logo falla, los textos quedan aplicados y se
    /// conserva el logo anterior.
    pub fn set_overlays(&self, overlays: &Overlays) -> Result<()> {
        let mut look = self.look.lock().unwrap();
        let logo = std::mem::replace(&mut look.1, overlays.clone()).logo;
        overlay::apply_texts(&self.pipeline, look.0, &look.1)?;
        if logo != overlays.logo {
            if let Err(error) = overlay::apply_logo(&self.pipeline, overlays.logo.as_deref()) {
                look.1.logo = logo;
                return Err(error);
            }
        }
        Ok(())
    }

    /// Recibe cada JPEG de la vista previa. Requiere `Config::preview`.
    pub fn on_preview<F: Fn(&[u8]) + Send + 'static>(&self, f: F) -> Result<()> {
        let sink = self
            .element("preview")?
            .downcast::<AppSink>()
            .ok()
            .context("no es appsink")?;
        sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    if let Some(map) = sample.buffer().and_then(|b| b.map_readable().ok()) {
                        f(map.as_slice());
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        Ok(())
    }

    /// Pico del audio emitido, en dBFS (después del silencio).
    pub fn audio_level_db(&self) -> f64 {
        *self.level_db.lock().unwrap()
    }

    pub fn set_muted(&self, muted: bool) -> Result<()> {
        self.element("volume")?.set_property("mute", muted);
        Ok(())
    }

    pub fn start(&self) -> Result<()> {
        self.pipeline.set_start_time(gst::ClockTime::NONE);
        self.pipeline.set_base_time(self.clock.time());
        self.pipeline.set_state(gst::State::Playing)?;
        self.tick();
        Ok(())
    }

    /// Supervisa las capturas; llamar periódicamente.
    pub fn tick(&self) {
        if let Some(base_time) = self.pipeline.base_time() {
            self.captures
                .iter()
                .for_each(|c| c.tick(&self.clock, base_time));
        }
    }

    pub fn capture_status(&self) -> Vec<CaptureStatus> {
        self.captures.iter().map(Capture::status).collect()
    }

    /// Prueba de fallos: `0` cámara, `1` micrófono, `2` pantalla.
    pub fn simulate_capture_failure(&self, index: usize) {
        if let Some(capture) = self.captures.get(index) {
            capture.simulate_failure();
        }
    }

    /// Vacía el bus: actualiza el medidor y devuelve el error fatal, si lo hubo.
    pub fn poll_error(&self) -> Option<String> {
        let bus = self.pipeline.bus()?;
        while let Some(message) = bus.pop() {
            match message.view() {
                gst::MessageView::Error(e) => {
                    let from = e.src().map(|s| s.name().to_string()).unwrap_or_default();
                    return Some(format!("{from}: {}", e.error()));
                }
                gst::MessageView::Element(e) => {
                    if let Some(peak) = e.structure().and_then(peak_db) {
                        *self.level_db.lock().unwrap() = peak;
                    }
                }
                _ => {}
            }
        }
        None
    }

    pub fn video_frames(&self) -> u64 {
        self.video_frames.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.captures.iter().for_each(Capture::stop);
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}
