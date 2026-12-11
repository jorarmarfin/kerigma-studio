//! Captura aislada: cada cámara o micrófono corre en su propio pipeline y
//! entrega al motor por un appsrc. Si falla, el motor sigue emitiendo.
//! Ambos pipelines comparten reloj y base de tiempo, así que las marcas de
//! tiempo de captura se conservan.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use gst::prelude::*;
use gst_app::{AppSink, AppSinkCallbacks, AppSrc};

const STALL_LIMIT: Duration = Duration::from_secs(5);
/// Arranca quien alimenta un origen `appsrc`, tras poner la captura en marcha.
pub(crate) type Feed = Box<dyn Fn(gst::Element) -> Result<()> + Send + Sync>;

/// Espera creciente: reabrir sin pausa una webcam inestable la empeora.
fn backoff(failures: u32) -> Duration {
    Duration::from_secs((2u64 << failures.min(3)).min(10))
}

#[derive(Clone, Debug)]
pub struct CaptureStatus {
    pub name: &'static str,
    pub live: bool,
    pub restarts: u32,
}

struct Inner {
    pipeline: Option<gst::Pipeline>,
    started: Instant,
    retry_at: Instant,
    seen: u64,
    seen_at: Instant,
    live: bool,
    restarts: u32,
    /// Fallos seguidos desde la última captura buena.
    failures: u32,
}

pub(crate) struct Capture {
    name: &'static str,
    /// Descripción hasta antes del appsink; el origen se llama `source`.
    description: String,
    device: Option<String>,
    feed: Option<Feed>,
    target: AppSrc,
    samples: Arc<AtomicU64>,
    inner: Mutex<Inner>,
}

impl Capture {
    pub(crate) fn new(
        name: &'static str,
        description: String,
        device: Option<String>,
        target: AppSrc,
    ) -> Self {
        let now = Instant::now();
        Self {
            name,
            description,
            device,
            feed: None,
            target,
            samples: Arc::new(AtomicU64::new(0)),
            inner: Mutex::new(Inner {
                pipeline: None,
                started: now,
                retry_at: now,
                seen: 0,
                seen_at: now,
                live: false,
                restarts: 0,
                failures: 0,
            }),
        }
    }

    pub(crate) fn fed_by(mut self, feed: Feed) -> Self {
        self.feed = Some(feed);
        self
    }

    /// Arranca, detecta fallos o silencios del origen y reinicia.
    pub(crate) fn tick(&self, clock: &gst::Clock, base_time: gst::ClockTime) {
        let mut inner = self.inner.lock().unwrap();
        let Some(pipeline) = inner.pipeline.clone() else {
            if Instant::now() >= inner.retry_at {
                match self.build(clock, base_time) {
                    Ok(pipeline) => {
                        inner.pipeline = Some(pipeline);
                        inner.started = Instant::now();
                        inner.seen_at = Instant::now();
                    }
                    Err(error) => {
                        eprintln!("[{}] no se pudo abrir: {error}", self.name);
                        inner.retry_at = Instant::now() + backoff(inner.failures);
                        inner.failures += 1;
                        inner.restarts += 1;
                    }
                }
            }
            return;
        };

        let mut failure = None;
        if let Some(bus) = pipeline.bus() {
            while let Some(message) = bus.pop() {
                match message.view() {
                    gst::MessageView::Error(e) => failure = Some(e.error().to_string()),
                    gst::MessageView::Eos(_) => failure = Some("fin inesperado".into()),
                    _ => {}
                }
            }
        }
        let seen = self.samples.load(Ordering::Relaxed);
        if seen != inner.seen {
            inner.seen = seen;
            inner.seen_at = Instant::now();
            if !inner.live && failure.is_none() {
                inner.live = true;
                eprintln!("[{}] capturando", self.name);
            }
            if inner.live && inner.started.elapsed() > Duration::from_secs(10) {
                inner.failures = 0;
            }
        } else if inner.seen_at.elapsed() > STALL_LIMIT {
            failure.get_or_insert_with(|| "sin datos".into());
        }

        if let Some(reason) = failure {
            eprintln!("[{}] {reason}; reintentando", self.name);
            inner.pipeline = None;
            inner.live = false;
            inner.restarts += 1;
            inner.retry_at = Instant::now() + backoff(inner.failures);
            inner.failures += 1;
            std::thread::spawn(move || {
                let _ = pipeline.set_state(gst::State::Null);
            });
        }
    }

    fn build(&self, clock: &gst::Clock, base_time: gst::ClockTime) -> Result<gst::Pipeline> {
        let description = format!(
            "{} ! appsink name=out sync=false max-buffers=8 drop=true",
            self.description
        );
        let pipeline = gst::parse::launch(&description)?
            .downcast::<gst::Pipeline>()
            .ok()
            .context("la descripción no es un pipeline")?;
        if let Some(device) = &self.device {
            pipeline
                .by_name("source")
                .context("falta source")?
                .set_property("device", device);
        }
        let sink = pipeline
            .by_name("out")
            .and_then(|e| e.downcast::<AppSink>().ok())
            .context("falta appsink")?;
        let target = self.target.clone();
        let samples = self.samples.clone();
        sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let (Some(buffer), Some(segment)) = (
                        sample.buffer(),
                        sample
                            .segment()
                            .and_then(|s| s.downcast_ref::<gst::ClockTime>()),
                    ) else {
                        return Ok(gst::FlowSuccess::Ok);
                    };
                    let mut copy = buffer.copy();
                    copy.make_mut()
                        .set_pts(segment.to_running_time(buffer.pts()));
                    samples.fetch_add(1, Ordering::Relaxed);
                    let _ = target.push_buffer(copy);
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        pipeline.use_clock(Some(clock));
        pipeline.set_start_time(gst::ClockTime::NONE);
        pipeline.set_base_time(base_time);
        pipeline.set_state(gst::State::Playing)?;
        if let Some(feed) = &self.feed {
            let started = pipeline
                .by_name("source")
                .context("falta source")
                .and_then(feed);
            if let Err(error) = started {
                let _ = pipeline.set_state(gst::State::Null);
                return Err(error);
            }
        }
        Ok(pipeline)
    }

    /// Provoca el mismo camino que un fallo real del dispositivo (pruebas).
    pub(crate) fn simulate_failure(&self) {
        let inner = self.inner.lock().unwrap();
        if let Some(source) = inner.pipeline.as_ref().and_then(|p| p.by_name("source")) {
            gst::element_error!(source, gst::ResourceError::Read, ["fallo simulado"]);
        }
    }

    pub(crate) fn stop(&self) {
        if let Some(pipeline) = self.inner.lock().unwrap().pipeline.take() {
            let _ = pipeline.set_state(gst::State::Null);
        }
    }

    pub(crate) fn status(&self) -> CaptureStatus {
        let inner = self.inner.lock().unwrap();
        CaptureStatus {
            name: self.name,
            live: inner.live,
            restarts: inner.restarts,
        }
    }
}
