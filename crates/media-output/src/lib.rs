//! Salidas (RTMP/RTMPS y archivo) aisladas entre sí: cada una es un pipeline
//! propio alimentado por appsrc, con su bus, sus colas y su reconexión.

mod gate;

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use gst::prelude::*;
use gst_app::AppSrc;

pub use gate::{Gate, Track};

const MAX_QUEUED: u64 = 3_000_000_000; // 3 s por pista
const STALL_LIMIT: Duration = Duration::from_secs(8);
const MAX_BACKOFF: u64 = 10;

#[derive(Clone)]
pub enum Target {
    /// URL completa, incluida la clave. Nunca se imprime.
    Rtmp(String),
    File(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connecting,
    Live,
    Reconnecting,
    Stopped,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub name: String,
    pub state: State,
    pub video_sent: u64,
    pub video_dropped: u64,
    pub reconnects: u32,
}

struct Active {
    pipeline: gst::Pipeline,
    video: AppSrc,
    audio: AppSrc,
    gate: Gate,
}

struct Inner {
    active: Option<Active>,
    state: State,
    retry_at: Instant,
    failures: u32,
    full_since: Option<Instant>,
    video_sent: u64,
    video_dropped: u64,
    reconnects: u32,
}

/// Quita la URL completa y su último segmento (la clave).
fn redact_url(text: &str, url: &str) -> String {
    let mut clean = text.replace(url, "<destino>");
    if let Some(key) = url.rsplit('/').next().filter(|k| k.len() >= 4) {
        clean = clean.replace(key, "<clave>");
    }
    clean
}

impl Inner {
    /// La espera del primer keyframe no es una pérdida: la salida aún no empezó.
    fn count_dropped(&mut self) {
        if self.video_sent > 0 {
            self.video_dropped += 1;
        }
    }
}

pub struct Output {
    name: String,
    target: Target,
    inner: Mutex<Inner>,
}

impl Output {
    pub fn new(name: impl Into<String>, target: Target) -> Self {
        Self {
            name: name.into(),
            target,
            inner: Mutex::new(Inner {
                active: None,
                state: State::Connecting,
                retry_at: Instant::now(),
                failures: 0,
                full_since: None,
                video_sent: 0,
                video_dropped: 0,
                reconnects: 0,
            }),
        }
    }

    /// Entrega una muestra codificada. No bloquea.
    pub fn push(&self, track: Track, sample: &gst::Sample) {
        let Some(buffer) = sample.buffer() else {
            return;
        };
        let Some(segment) = sample
            .segment()
            .and_then(|s| s.downcast_ref::<gst::ClockTime>())
        else {
            return;
        };
        // Running time: iguala audio y vídeo aunque el encoder use otro origen.
        let Some(pts) = segment.to_running_time(buffer.pts()) else {
            return;
        };
        let dts = segment.to_running_time(buffer.dts()).unwrap_or(pts);
        let keyframe = !buffer.flags().contains(gst::BufferFlags::DELTA_UNIT);

        let mut inner = self.inner.lock().unwrap();
        let Some(active) = inner.active.as_mut() else {
            if track == Track::Video {
                inner.count_dropped();
            }
            return;
        };
        let src = match track {
            Track::Video => active.video.clone(),
            Track::Audio => active.audio.clone(),
        };
        let full = src.property::<u64>("current-level-time") > MAX_QUEUED;
        let base = active.gate.admit(track, keyframe, pts.nseconds(), full);

        if full {
            inner.full_since.get_or_insert_with(Instant::now);
        } else {
            inner.full_since = None;
        }
        let Some(base) = base else {
            if track == Track::Video {
                inner.count_dropped();
            }
            return;
        };
        let base = gst::ClockTime::from_nseconds(base);

        let mut copy = buffer.copy();
        {
            let copy = copy.make_mut();
            copy.set_pts(pts.saturating_sub(base));
            copy.set_dts(dts.saturating_sub(base));
        }
        if let Some(caps) = sample.caps() {
            if src.caps().as_ref().map(|c| c.as_ref()) != Some(caps) {
                src.set_caps(Some(&caps.to_owned()));
            }
        }
        if src.push_buffer(copy).is_ok() && track == Track::Video {
            inner.video_sent += 1;
        }
    }

    /// Supervisión periódica: arranca, detecta fallos y reconecta.
    pub fn tick(&self) {
        let mut inner = self.inner.lock().unwrap();
        if inner.state == State::Stopped {
            return;
        }
        if inner.active.is_none() {
            if Instant::now() >= inner.retry_at {
                match self.build() {
                    Ok(active) => inner.active = Some(active),
                    Err(error) => {
                        eprintln!("[{}] no se pudo abrir la salida: {error}", self.name);
                        Self::schedule_retry(&mut inner);
                    }
                }
            }
            return;
        }

        let active = inner.active.as_ref().unwrap();
        let bus = active.pipeline.bus().expect("pipeline sin bus");
        let mut failure = None;
        while let Some(message) = bus.pop() {
            match message.view() {
                gst::MessageView::Error(e) => {
                    let from = e.src().map(|s| s.name().to_string()).unwrap_or_default();
                    failure = Some(self.redact(&format!("{from}: {}", e.error())));
                }
                gst::MessageView::Eos(_) => failure = Some("fin inesperado".into()),
                _ => {}
            }
        }
        if inner.full_since.is_some_and(|t| t.elapsed() > STALL_LIMIT) {
            failure = Some("salida atascada".into());
        }

        if let Some(reason) = failure {
            eprintln!("[{}] {reason}; reconectando", self.name);
            let old = inner.active.take().unwrap();
            // Fuera del hilo supervisor: un socket colgado no debe frenar al resto.
            std::thread::spawn(move || {
                let _ = old.pipeline.set_state(gst::State::Null);
            });
            Self::schedule_retry(&mut inner);
        } else if inner.state != State::Live
            && inner.video_sent > 0
            && active.pipeline.current_state() == gst::State::Playing
        {
            inner.state = State::Live;
            inner.failures = 0;
            eprintln!("[{}] activa", self.name);
        }
    }

    /// Los mensajes de GStreamer pueden incluir la URL con la clave.
    fn redact(&self, text: &str) -> String {
        match &self.target {
            Target::Rtmp(url) => redact_url(text, url),
            Target::File(_) => text.to_string(),
        }
    }

    fn schedule_retry(inner: &mut Inner) {
        let wait = (1u64 << inner.failures.min(4)).min(MAX_BACKOFF);
        inner.failures += 1;
        inner.reconnects += 1;
        inner.full_since = None;
        inner.state = State::Reconnecting;
        inner.retry_at = Instant::now() + Duration::from_secs(wait);
    }

    fn build(&self) -> Result<Active> {
        // Pads explícitos: sin caps al enlazar, el audio caería en un pad de vídeo.
        let (mux, sink, video_pad, audio_pad) = match self.target {
            Target::Rtmp(_) => (
                "flvmux name=mux streamable=true",
                "rtmp2sink name=sink",
                "video",
                "audio",
            ),
            Target::File(_) => (
                "matroskamux name=mux",
                "filesink name=sink",
                "video_0",
                "audio_0",
            ),
        };
        let description = format!(
            "{mux} ! {sink} \
             appsrc name=video is-live=true format=time max-bytes=0 ! queue ! mux.{video_pad} \
             appsrc name=audio is-live=true format=time max-bytes=0 ! queue ! mux.{audio_pad}"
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
        match &self.target {
            Target::Rtmp(url) => element("sink")?.set_property("location", url),
            Target::File(path) => {
                element("sink")?.set_property("location", path.to_str().context("ruta no UTF-8")?)
            }
        }
        let app = |name: &str| -> Result<AppSrc> {
            element(name)?
                .downcast::<AppSrc>()
                .ok()
                .context("no es appsrc")
        };
        let (video, audio) = (app("video")?, app("audio")?);
        pipeline.set_state(gst::State::Playing)?;
        Ok(Active {
            pipeline,
            video,
            audio,
            gate: Gate::default(),
        })
    }

    /// Cierre ordenado: EOS para que el archivo quede finalizado.
    pub fn stop(&self) {
        let active = {
            let mut inner = self.inner.lock().unwrap();
            inner.state = State::Stopped;
            inner.active.take()
        };
        let Some(active) = active else { return };
        let _ = active.video.end_of_stream();
        let _ = active.audio.end_of_stream();
        if let Some(bus) = active.pipeline.bus() {
            bus.timed_pop_filtered(
                gst::ClockTime::from_seconds(5),
                &[gst::MessageType::Eos, gst::MessageType::Error],
            );
        }
        let _ = active.pipeline.set_state(gst::State::Null);
    }

    pub fn status(&self) -> Status {
        let inner = self.inner.lock().unwrap();
        Status {
            name: self.name.clone(),
            state: inner.state,
            video_sent: inner.video_sent,
            video_dropped: inner.video_dropped,
            reconnects: inner.reconnects,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::redact_url;

    #[test]
    fn never_leaks_url_or_key() {
        let url = "rtmps://a.example/live2/abcd-efgh";
        let out = redact_url(&format!("fallo en {url} clave abcd-efgh"), url);
        assert_eq!(out, "fallo en <destino> clave <clave>");
    }
}
