//! Región de la pantalla a capturar y su sitio en la composición (X11).

use std::str::FromStr;

use anyhow::{bail, Context, Result};

/// Rectángulo del escritorio, escrito `ANCHOxALTO+X+Y` (como en X11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl FromStr for Region {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let parse = || {
            let (size, position) = text.split_once('+')?;
            let (width, height) = size.split_once('x')?;
            let (x, y) = position.split_once('+')?;
            Some(Region {
                x: x.parse().ok()?,
                y: y.parse().ok()?,
                width: width.parse().ok()?,
                height: height.parse().ok()?,
            })
        };
        let region = parse().with_context(|| format!("pantalla no válida: {text}"))?;
        let sides = [region.x, region.y, region.width, region.height];
        if region.width == 0 || region.height == 0 || sides.iter().any(|v| *v > 32_767) {
            bail!("pantalla no válida: {text}");
        }
        Ok(region)
    }
}

impl Region {
    /// Cadena de captura, escalada al lienzo con bandas si la proporción difiere.
    pub(crate) fn description(&self, fps: u32, raw: &str) -> String {
        let Region {
            x,
            y,
            width,
            height,
        } = *self;
        format!(
            "ximagesrc name=source use-damage=false show-pointer=true \
             startx={x} starty={y} endx={} endy={} ! video/x-raw,framerate={fps}/1 \
             ! videoscale add-borders=true ! videoconvert ! videorate ! {raw},pixel-aspect-ratio=1/1",
            x + width - 1,
            y + height - 1,
        )
    }
}

/// Recuadro de la cámara sobre la pantalla: `(x, y, ancho, alto)`.
pub(crate) fn corner(width: u32, height: u32) -> (i32, i32, i32, i32) {
    let even = |v: u32| (v & !1) as i32;
    let (w, h) = (even(width * 28 / 100), even(height * 28 / 100));
    let margin = (height / 30) as i32;
    (width as i32 - w - margin, height as i32 - h - margin, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_x11_geometry() {
        let region: Region = "1366x768+1920+0".parse().unwrap();
        assert_eq!((region.x, region.width, region.height), (1920, 1366, 768));
        for bad in ["", "1920x1080", "0x1080+0+0", "ax1+0+0", "99999x1+0+0"] {
            assert!(bad.parse::<Region>().is_err(), "{bad}");
        }
    }

    #[test]
    fn camera_corner_stays_inside() {
        assert_eq!(corner(1280, 720), (898, 496, 358, 200));
    }
}
