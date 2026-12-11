//! Captura de una ventana de X11.
//!
//! No usa `ximagesrc xid=`: al cerrarse la ventana, Xlib termina el proceso
//! entero (`BadWindow`). Con `x11rb` ese fallo es un error que se puede tratar.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use gst::prelude::*;
use gst_app::AppSrc;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, ImageFormat};
use x11rb::protocol::ErrorKind;
use x11rb::rust_connection::RustConnection;

use crate::capture::Feed;

#[derive(Clone, Debug)]
pub struct Window {
    pub id: u32,
    pub title: String,
}

struct Display {
    connection: RustConnection,
    root: u32,
}

impl Display {
    fn open() -> Result<Self> {
        let (connection, screen) = x11rb::connect(None).context("no hay un servidor X11")?;
        let root = connection.setup().roots[screen].root;
        Ok(Self { connection, root })
    }

    fn atom(&self, name: &str) -> Result<u32> {
        Ok(self
            .connection
            .intern_atom(false, name.as_bytes())?
            .reply()?
            .atom)
    }

    /// Propiedad de 32 bits (ventanas, cardinales, átomos).
    fn numbers(&self, window: u32, name: &str) -> Result<Vec<u32>> {
        let reply = self
            .connection
            .get_property(false, window, self.atom(name)?, AtomEnum::ANY, 0, 4096)?
            .reply()?;
        Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
    }

    fn title(&self, window: u32) -> Result<String> {
        for name in [self.atom("_NET_WM_NAME")?, AtomEnum::WM_NAME.into()] {
            let reply = self
                .connection
                .get_property(false, window, name, AtomEnum::ANY, 0, 256)?
                .reply()?;
            if !reply.value.is_empty() {
                return Ok(String::from_utf8_lossy(&reply.value).into_owned());
            }
        }
        Ok(String::new())
    }
}

/// Ventanas abiertas, sin las propias, el escritorio ni los paneles.
pub fn list_windows() -> Vec<Window> {
    let list = || -> Result<Vec<Window>> {
        let display = Display::open()?;
        let skip = [
            display.atom("_NET_WM_WINDOW_TYPE_DESKTOP")?,
            display.atom("_NET_WM_WINDOW_TYPE_DOCK")?,
        ];
        let found = display
            .numbers(display.root, "_NET_CLIENT_LIST")?
            .into_iter()
            .filter_map(|id| {
                // Una ventana puede cerrarse mientras se recorre la lista.
                let own = display.numbers(id, "_NET_WM_PID").ok()?;
                let kinds = display.numbers(id, "_NET_WM_WINDOW_TYPE").ok()?;
                let title = display.title(id).ok()?.trim().to_string();
                let hidden = own.first() == Some(&std::process::id())
                    || kinds.iter().any(|k| skip.contains(k))
                    || title.is_empty();
                (!hidden).then_some(Window { id, title })
            })
            .collect();
        Ok(found)
    };
    list().unwrap_or_default()
}

struct Frame {
    width: u32,
    height: u32,
    /// BGRx.
    data: Vec<u8>,
}

enum Failure {
    /// La ventana ya no existe: no reintentar, su número puede reutilizarse.
    Gone,
    Other(anyhow::Error),
}

impl From<ReplyError> for Failure {
    fn from(error: ReplyError) -> Self {
        match &error {
            ReplyError::X11Error(e)
                if matches!(e.error_kind, ErrorKind::Window | ErrorKind::Drawable) =>
            {
                Failure::Gone
            }
            _ => Failure::Other(error.into()),
        }
    }
}

impl From<x11rb::errors::ConnectionError> for Failure {
    fn from(error: x11rb::errors::ConnectionError) -> Self {
        Failure::Other(error.into())
    }
}

fn grab(display: &Display, window: u32) -> std::result::Result<Frame, Failure> {
    let c = &display.connection;
    let geometry = c.get_geometry(window)?.reply()?;
    // Las ventanas GTK reservan un margen transparente para la sombra.
    let extents = display
        .numbers(window, "_GTK_FRAME_EXTENTS")
        .unwrap_or_default();
    let side = |i: usize| extents.get(i).map_or(0, |v| (*v).min(512) as u16);
    let (left, right, top, bottom) = (side(0), side(1), side(2), side(3));
    let width = geometry.width.saturating_sub(left + right);
    let height = geometry.height.saturating_sub(top + bottom);
    if width == 0 || height == 0 {
        return Err(Failure::Other(anyhow::anyhow!("ventana sin tamaño")));
    }
    let image = c
        .get_image(
            ImageFormat::Z_PIXMAP,
            window,
            left as i16,
            top as i16,
            width,
            height,
            !0,
        )?
        .reply()?;
    let mut data = image.data;
    if data.len() != usize::from(width) * usize::from(height) * 4 {
        return Err(Failure::Other(anyhow::anyhow!(
            "formato de color no admitido"
        )));
    }
    // El puntero es opcional: sin XFixes se captura igual.
    let origin = c.translate_coordinates(window, display.root, left as i16, top as i16)?;
    if let (Ok(origin), Ok(Ok(cursor))) = (
        origin.reply(),
        c.xfixes_get_cursor_image().map(|r| r.reply()),
    ) {
        let x = i32::from(cursor.x) - i32::from(cursor.xhot) - i32::from(origin.dst_x);
        let y = i32::from(cursor.y) - i32::from(cursor.yhot) - i32::from(origin.dst_y);
        blend(
            &mut data,
            (i32::from(width), i32::from(height)),
            &cursor.cursor_image,
            (i32::from(cursor.width), i32::from(cursor.height)),
            (x, y),
        );
    }
    Ok(Frame {
        width: width.into(),
        height: height.into(),
        data,
    })
}

/// Pinta el puntero (ARGB premultiplicado) sobre la imagen BGRx.
fn blend(
    image: &mut [u8],
    (width, height): (i32, i32),
    cursor: &[u32],
    (cursor_w, cursor_h): (i32, i32),
    (x, y): (i32, i32),
) {
    for row in 0..cursor_h {
        for column in 0..cursor_w {
            let (px, py) = (x + column, y + row);
            if px < 0 || py < 0 || px >= width || py >= height {
                continue;
            }
            let Some(&argb) = cursor.get((row * cursor_w + column) as usize) else {
                return;
            };
            let [b, g, r, a] = argb.to_le_bytes();
            let at = (py * width + px) as usize * 4;
            for (pixel, over) in image[at..at + 3].iter_mut().zip([b, g, r]) {
                let under = u16::from(*pixel) * u16::from(255 - a) / 255;
                *pixel = over.saturating_add(under as u8);
            }
        }
    }
}

fn pump(display: Display, window: u32, fps: u32, source: AppSrc, gone: Arc<AtomicBool>) {
    let period = Duration::from_secs(1) / fps;
    let mut next = Instant::now();
    let mut size = (0, 0);
    loop {
        let frame = match grab(&display, window) {
            Ok(frame) => frame,
            Err(failure) => {
                let reason = match failure {
                    Failure::Gone => {
                        gone.store(true, Ordering::SeqCst);
                        "la ventana se cerró".to_string()
                    }
                    Failure::Other(error) => format!("no se puede leer la ventana: {error}"),
                };
                gst::element_error!(source, gst::ResourceError::Read, ["{reason}"]);
                return;
            }
        };
        if size != (frame.width, frame.height) {
            size = (frame.width, frame.height);
            source.set_caps(Some(
                &gst::Caps::builder("video/x-raw")
                    .field("format", "BGRx")
                    .field("width", frame.width as i32)
                    .field("height", frame.height as i32)
                    .field("framerate", gst::Fraction::new(fps as i32, 1))
                    .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                    .build(),
            ));
        }
        // Falla cuando la captura se detiene: termina el hilo.
        if source
            .push_buffer(gst::Buffer::from_mut_slice(frame.data))
            .is_err()
        {
            return;
        }
        next = (next + period).max(Instant::now());
        std::thread::sleep(next - Instant::now().min(next));
    }
}

/// Cadena de captura; los cuadros los entrega [`feed`].
pub(crate) fn description(raw: &str) -> String {
    format!(
        "appsrc name=source is-live=true format=time do-timestamp=true max-buffers=2 max-bytes=0 leaky-type=downstream \
         ! videoscale add-borders=true ! videoconvert ! videorate ! {raw},pixel-aspect-ratio=1/1"
    )
}

pub(crate) fn feed(window: u32, fps: u32) -> Feed {
    let gone = Arc::new(AtomicBool::new(false));
    Box::new(move |source: gst::Element| {
        if gone.load(Ordering::SeqCst) {
            bail!("la ventana se cerró; elige otra");
        }
        let display = Display::open()?;
        display.connection.xfixes_query_version(5, 0)?.reply().ok();
        let source = source.downcast::<AppSrc>().ok().context("no es appsrc")?;
        let gone = gone.clone();
        std::thread::spawn(move || pump(display, window, fps, source, gone));
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_blends_and_clips() {
        let mut image = vec![100u8; 2 * 2 * 4];
        // Opaco, transparente, opaco fuera de la imagen.
        let cursor = [0xff0000ff, 0x00000000, 0xff00ff00];
        blend(&mut image, (2, 2), &cursor, (3, 1), (0, 0));
        assert_eq!(image[..3], [255, 0, 0]);
        assert_eq!(image[4..7], [100, 100, 100]);
        assert_eq!(image[8..11], [100, 100, 100]);
    }
}
