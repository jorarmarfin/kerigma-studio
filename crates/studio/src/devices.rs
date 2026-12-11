//! Cámaras, micrófonos, pantallas y ventanas disponibles (Linux).

use gst::prelude::*;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Devices {
    pub cameras: Vec<Device>,
    pub microphones: Vec<Device>,
    pub screens: Vec<Device>,
    pub windows: Vec<Device>,
}

pub fn list() -> Devices {
    // Se llama antes de abrir el estudio; repetir la inicialización es inocuo.
    if gst::init().is_err() {
        return Devices {
            cameras: cameras(),
            microphones: Vec::new(),
            screens: screens(),
            windows: windows(),
        };
    }
    Devices {
        cameras: cameras(),
        microphones: microphones(),
        screens: screens(),
        windows: windows(),
    }
}

/// Rutas `by-id`: no cambian si la cámara se reconecta como otro `videoN`.
fn cameras() -> Vec<Device> {
    let Ok(entries) = std::fs::read_dir("/dev/v4l/by-id") else {
        return Vec::new();
    };
    let mut found: Vec<Device> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with("-video-index0"))
        .filter_map(|path| {
            let node = std::fs::canonicalize(&path).ok()?;
            let sys = format!(
                "/sys/class/video4linux/{}/name",
                node.file_name()?.to_str()?
            );
            let name = std::fs::read_to_string(sys).ok()?;
            Some(Device {
                id: path.to_string_lossy().into_owned(),
                name: name.trim().to_string(),
            })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn microphones() -> Vec<Device> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Source"), None);
    if monitor.start().is_err() {
        return Vec::new();
    }
    let found = monitor
        .devices()
        .into_iter()
        .filter_map(|device| {
            let id = device.properties()?.get::<String>("node.name").ok()?;
            (!id.ends_with(".monitor")).then(|| Device {
                id,
                name: device.display_name().to_string(),
            })
        })
        .collect();
    monitor.stop();
    found
}

fn wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland")
}

fn windows() -> Vec<Device> {
    if wayland() {
        return Vec::new();
    }
    media_engine::list_windows()
        .into_iter()
        .map(|w| Device {
            id: format!("window:{}", w.id),
            name: w.title.chars().take(60).collect(),
        })
        .collect()
}

/// Monitores de X11. En Wayland no hay lista: requiere el portal (pendiente).
fn screens() -> Vec<Device> {
    if wayland() {
        return Vec::new();
    }
    std::process::Command::new("xrandr")
        .arg("--listmonitors")
        .output()
        .map(|o| parse_monitors(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// Líneas como ` 0: +*HDMI-0 1920/477x1080/268+0+0  HDMI-0`.
fn parse_monitors(listing: &str) -> Vec<Device> {
    listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace().skip(2);
            let geometry = fields.next()?;
            let output = fields.next()?;
            let (size, position) = geometry.split_once('+')?;
            let (width, height) = size.split_once('x')?;
            let width = width.split('/').next()?;
            let height = height.split('/').next()?;
            Some((output, width, height, position))
        })
        .enumerate()
        .map(|(i, (output, width, height, position))| Device {
            id: format!("{width}x{height}+{position}"),
            name: format!("Pantalla {}: {output} ({width}×{height})", i + 1),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_xrandr_monitors() {
        let found = parse_monitors(
            "Monitors: 2\n 0: +*HDMI-0 1920/477x1080/268+0+0  HDMI-0\n \
             1: +HDMI-1-1 1366/410x768/230+1920+0  HDMI-1-1\n",
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, "1920x1080+0+0");
        assert_eq!(found[1].id, "1366x768+1920+0");
        assert_eq!(found[1].name, "Pantalla 2: HDMI-1-1 (1366×768)");
    }
}
