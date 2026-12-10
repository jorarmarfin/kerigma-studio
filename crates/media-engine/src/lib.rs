//! Captura, composición y codificación única (H.264 + AAC).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use gst::prelude::*;
use gst_app::{AppSink, AppSinkCallbacks};

#[derive(Clone, Copy, Debug)]
pub enum Encoder {
    X264,
    Nvenc,
    Vaapi,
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
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Camera,
    CameraTitle,
    Card,
}

#[derive(Clone, Copy)]
pub enum Media {
    Video,
    Audio,
}

pub struct Engine {
    pipeline: gst::Pipeline,
    video_frames: Arc<AtomicU64>,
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
        if let Some(device) = &config.camera {
            probe_camera(device)?;
        }
        let gop = fps * 2;
        let raw = format!("video/x-raw,width={width},height={height},framerate={fps}/1");

        let camera = if config.camera.is_some() {
            format!("v4l2src name=camera ! image/jpeg,width={width},height={height},framerate={fps}/1 ! jpegdec")
        } else {
            "videotestsrc name=camera is-live=true pattern=ball".to_string()
        };
        let microphone = if config.microphone.is_some() {
            "pulsesrc name=mic"
        } else {
            "audiotestsrc name=mic is-live=true wave=ticks"
        };
        let encoder = match config.encoder {
            Encoder::X264 => format!("x264enc tune=zerolatency speed-preset=veryfast bitrate={video_kbps} key-int-max={gop}"),
            Encoder::Nvenc => format!("nvh264enc bitrate={video_kbps} gop-size={gop} rc-mode=cbr preset=low-latency-hq zerolatency=true"),
            Encoder::Vaapi => format!("vah264enc bitrate={video_kbps} key-int-max={gop} rate-control=cbr b-frames=0"),
        };

        let description = format!(
            "compositor name=comp background=black ! {raw} \
               ! textoverlay name=title valignment=bottom halignment=left shaded-background=true font-desc=\"Sans 28\" \
               ! videoconvert ! video/x-raw,format=NV12 ! queue ! {encoder} \
               ! h264parse config-interval=-1 ! video/x-h264,stream-format=avc,alignment=au \
               ! appsink name=vsink sync=false \
             {camera} ! videoconvert ! videoscale ! videorate ! {raw} ! queue ! comp.sink_0 \
             videotestsrc is-live=true pattern=solid-color foreground-color=0xff1b2a4a ! {raw} ! queue ! comp.sink_1 \
             {microphone} ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2 \
               ! volume name=volume ! queue ! avenc_aac bitrate={audio_bps} ! aacparse \
               ! audio/mpeg,mpegversion=4,stream-format=raw ! appsink name=asink sync=false",
            audio_bps = audio_kbps * 1000,
        );

        let pipeline = gst::parse::launch(&description)?
            .downcast::<gst::Pipeline>()
            .ok()
            .context("la descripción no es un pipeline")?;
        let element = |name: &str| {
            pipeline
                .by_name(name)
                .with_context(|| format!("falta {name}"))
        };

        // Valores del usuario: siempre por propiedad, nunca concatenados.
        if let Some(device) = &config.camera {
            element("camera")?.set_property("device", device);
        }
        if let Some(device) = &config.microphone {
            if device != "default" {
                element("mic")?.set_property("device", device);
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

        let engine = Self {
            pipeline,
            video_frames,
        };
        engine.element("title")?.set_property("text", &config.title);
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
        let comp = self.element("comp")?;
        for (pad, visible) in [
            ("sink_0", scene != Scene::Card),
            ("sink_1", scene == Scene::Card),
        ] {
            let pad = comp.static_pad(pad).context("falta pad del compositor")?;
            pad.set_property("alpha", if visible { 1.0f64 } else { 0.0 });
        }
        self.element("title")?
            .set_property("silent", scene == Scene::Camera);
        Ok(())
    }

    pub fn set_muted(&self, muted: bool) -> Result<()> {
        self.element("volume")?.set_property("mute", muted);
        Ok(())
    }

    pub fn start(&self) -> Result<()> {
        self.pipeline.set_state(gst::State::Playing)?;
        Ok(())
    }

    /// Error fatal del motor, si lo hubo.
    pub fn poll_error(&self) -> Option<String> {
        let bus = self.pipeline.bus()?;
        while let Some(message) = bus.pop() {
            if let gst::MessageView::Error(e) = message.view() {
                let from = e.src().map(|s| s.name().to_string()).unwrap_or_default();
                return Some(format!("{from}: {}", e.error()));
            }
        }
        None
    }

    pub fn video_frames(&self) -> u64 {
        self.video_frames.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Algunas webcams fallan en la primera apertura en frío; se reintenta antes
/// de montar el pipeline principal.
fn probe_camera(device: &str) -> Result<()> {
    for attempt in 1..=3 {
        let pipeline = gst::parse::launch("v4l2src name=camera num-buffers=1 ! fakesink")?;
        let bin = pipeline
            .downcast_ref::<gst::Pipeline>()
            .context("no es un pipeline")?;
        bin.by_name("camera")
            .context("falta camera")?
            .set_property("device", device);
        let bus = pipeline.bus().context("pipeline sin bus")?;
        let _ = pipeline.set_state(gst::State::Playing);
        let message = bus.timed_pop_filtered(
            gst::ClockTime::from_seconds(5),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        );
        let _ = pipeline.set_state(gst::State::Null);
        if message.is_some_and(|m| m.type_() == gst::MessageType::Eos) {
            return Ok(());
        }
        eprintln!("cámara {device}: intento {attempt}/3 fallido");
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    bail!("no se pudo abrir la cámara {device}")
}
