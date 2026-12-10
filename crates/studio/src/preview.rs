//! Vista previa como MJPEG en 127.0.0.1, protegida por un token. Evita pasar
//! imágenes por el IPC de la interfaz.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use anyhow::Result;

#[derive(Default)]
struct Latest {
    sequence: u64,
    jpeg: Arc<Vec<u8>>,
}

#[derive(Default)]
struct Shared {
    latest: Mutex<Latest>,
    changed: Condvar,
    closed: AtomicBool,
}

pub struct PreviewServer {
    shared: Arc<Shared>,
    address: std::net::SocketAddr,
    path: String,
}

/// Entrada de fotogramas; se puede clonar al callback del motor.
#[derive(Clone)]
pub struct FrameSink(Arc<Shared>);

impl FrameSink {
    pub fn push(&self, jpeg: &[u8]) {
        let mut latest = self.0.latest.lock().unwrap();
        latest.sequence += 1;
        latest.jpeg = Arc::new(jpeg.to_vec());
        self.0.changed.notify_all();
    }
}

impl PreviewServer {
    pub fn start() -> Result<Self> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|e| anyhow::anyhow!("sin aleatorios: {e}"))?;
        let path: String = std::iter::once("/".to_string())
            .chain(random.iter().map(|b| format!("{b:02x}")))
            .collect();

        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared::default());
        let (accept_shared, accept_path) = (shared.clone(), path.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if accept_shared.closed.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (shared, path) = (accept_shared.clone(), accept_path.clone());
                std::thread::spawn(move || {
                    let _ = serve(stream, &path, &shared);
                });
            }
        });
        Ok(Self {
            shared,
            address,
            path,
        })
    }

    pub fn url(&self) -> String {
        format!("http://{}{}", self.address, self.path)
    }

    pub fn sink(&self) -> FrameSink {
        FrameSink(self.shared.clone())
    }
}

impl Drop for PreviewServer {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        self.shared.changed.notify_all();
        // Despierta a `accept` para que el hilo termine.
        let _ = TcpStream::connect(self.address);
    }
}

fn serve(mut stream: TcpStream, path: &str, shared: &Shared) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut request = String::new();
    let mut reader = BufReader::new(std::io::Read::take(stream.try_clone()?, 4096));
    reader.read_line(&mut request)?;
    if request.split_whitespace().nth(1) != Some(path) {
        return stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    }
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header == "\r\n" {
            break;
        }
    }
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nConnection: close\r\n\
          Content-Type: multipart/x-mixed-replace; boundary=frame\r\n\r\n",
    )?;
    let mut sent = 0;
    while !shared.closed.load(Ordering::SeqCst) {
        let jpeg = {
            let latest = shared.latest.lock().unwrap();
            let (latest, _) = shared
                .changed
                .wait_timeout_while(latest, Duration::from_secs(1), |l| l.sequence == sent)
                .unwrap();
            if latest.sequence == sent {
                continue;
            }
            sent = latest.sequence;
            latest.jpeg.clone()
        };
        write!(
            stream,
            "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
            jpeg.len()
        )?;
        stream.write_all(&jpeg)?;
        stream.write_all(b"\r\n")?;
    }
    Ok(())
}
