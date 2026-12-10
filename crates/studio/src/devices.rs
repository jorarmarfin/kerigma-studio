//! Cámaras y micrófonos disponibles (Linux).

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
}

pub fn list() -> Devices {
    // Se llama antes de abrir el estudio; repetir la inicialización es inocuo.
    if gst::init().is_err() {
        return Devices {
            cameras: cameras(),
            microphones: Vec::new(),
        };
    }
    Devices {
        cameras: cameras(),
        microphones: microphones(),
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
