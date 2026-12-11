//! Textos y logo sobre la imagen compuesta.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use gst::prelude::*;
use gst_app::AppSink;

use crate::Scene;

/// Caja máxima del logo en el lienzo de 720p.
const LOGO_BOX: (u32, u32) = (240, 120);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overlays {
    /// Abajo a la izquierda, en las escenas «cámara y título» y «aviso».
    pub title: String,
    /// Nombre del invitado, sobre el título, en las escenas con cámara.
    pub guest: String,
    pub show_guest: bool,
    /// Texto central del aviso: cita bíblica, anuncio, despedida.
    pub message: String,
    /// Arriba a la derecha, en todas las escenas.
    pub logo: Option<PathBuf>,
}

/// Qué texto se ve: `(elemento, texto)`; vacío significa oculto.
pub(crate) fn visible_texts(scene: Scene, overlays: &Overlays) -> [(&'static str, &str); 3] {
    let when = |show: bool, text: &'_ str| if show { text.trim().len() } else { 0 };
    let pick = |show: bool, text| if when(show, text) > 0 { text } else { "" };
    [
        (
            "title",
            pick(
                matches!(scene, Scene::CameraTitle | Scene::Card),
                &overlays.title,
            ),
        ),
        (
            "guest",
            pick(overlays.show_guest && scene != Scene::Card, &overlays.guest),
        ),
        ("message", pick(scene == Scene::Card, &overlays.message)),
    ]
}

pub(crate) fn apply_texts(
    pipeline: &gst::Pipeline,
    scene: Scene,
    overlays: &Overlays,
) -> Result<()> {
    for (name, text) in visible_texts(scene, overlays) {
        let element = pipeline.by_name(name).context("falta el texto")?;
        // `textoverlay` interpreta marcado Pango: un «&» sin escapar lo rompe.
        element.set_property("text", gst::glib::markup_escape_text(text).as_str());
        element.set_property("silent", text.is_empty());
    }
    Ok(())
}

/// Decodifica la imagen completa antes de usarla: un archivo dañado dentro del
/// pipeline principal detendría la emisión.
fn image_size(path: &Path) -> Result<(u32, u32)> {
    let pipeline = gst::parse::launch(
        "filesrc name=file ! decodebin ! videoconvert ! appsink name=out sync=false",
    )?
    .downcast::<gst::Pipeline>()
    .ok()
    .context("no es un pipeline")?;
    pipeline
        .by_name("file")
        .context("falta filesrc")?
        .set_property("location", path.to_str().context("ruta no UTF-8")?);
    let sink = pipeline
        .by_name("out")
        .and_then(|e| e.downcast::<AppSink>().ok())
        .context("falta appsink")?;
    let size = pipeline
        .set_state(gst::State::Playing)
        .ok()
        .and_then(|_| sink.try_pull_preroll(gst::ClockTime::from_seconds(3)))
        .and_then(|sample| {
            let caps = sample.caps()?.structure(0)?.to_owned();
            let width = caps.get::<i32>("width").ok()?;
            let height = caps.get::<i32>("height").ok()?;
            Some((width as u32, height as u32))
        });
    let _ = pipeline.set_state(gst::State::Null);
    size.context("no se pudo leer la imagen")
}

/// Encaja la imagen en la caja sin deformarla ni ampliarla.
fn fit((width, height): (u32, u32), (max_w, max_h): (u32, u32)) -> (i32, i32) {
    let scale = (f64::from(max_w) / f64::from(width))
        .min(f64::from(max_h) / f64::from(height))
        .min(1.0);
    let side = |v: u32| (f64::from(v) * scale).round().max(1.0) as i32;
    (side(width), side(height))
}

pub(crate) fn apply_logo(pipeline: &gst::Pipeline, logo: Option<&Path>) -> Result<()> {
    let element = pipeline.by_name("logo").context("falta el logo")?;
    let Some(path) = logo else {
        // Vaciar `location` provoca aserciones en el elemento: se oculta.
        element.set_property("alpha", 0.0f64);
        return Ok(());
    };
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !matches!(extension.as_deref(), Some("png" | "jpg" | "jpeg")) {
        bail!("el logo debe ser PNG o JPG");
    }
    let (width, height) = fit(image_size(path)?, LOGO_BOX);
    element.set_property("overlay-width", width);
    element.set_property("overlay-height", height);
    element.set_property("location", path.to_str().context("ruta no UTF-8")?);
    element.set_property("alpha", 1.0f64);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(scene: Scene, overlays: &Overlays) -> Vec<&'static str> {
        visible_texts(scene, overlays)
            .iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(name, _)| *name)
            .collect()
    }

    #[test]
    fn each_scene_shows_its_texts() {
        let all = Overlays {
            title: "T".into(),
            guest: "G".into(),
            show_guest: true,
            message: "M".into(),
            logo: None,
        };
        assert_eq!(names(Scene::Camera, &all), ["guest"]);
        assert_eq!(names(Scene::CameraTitle, &all), ["title", "guest"]);
        assert_eq!(names(Scene::Card, &all), ["title", "message"]);
        assert_eq!(names(Scene::Screen, &all), ["guest"]);
        let hidden = Overlays {
            show_guest: false,
            title: "  ".into(),
            ..all
        };
        assert!(names(Scene::CameraTitle, &hidden).is_empty());
    }

    #[test]
    fn logo_keeps_aspect_and_never_grows() {
        assert_eq!(fit((600, 200), LOGO_BOX), (240, 80));
        assert_eq!(fit((500, 500), LOGO_BOX), (120, 120));
        assert_eq!(fit((60, 40), LOGO_BOX), (60, 40));
    }
}
