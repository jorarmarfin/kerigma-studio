//! Vista previa, grabación en caliente y cierre, sin interfaz ni hardware.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use studio::{Setup, Studio, Texts};

fn run(studio: &Studio, secs: u64) {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        studio.tick();
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn get(url: &str, path_suffix: &str, bytes: usize) -> Vec<u8> {
    let rest = url.strip_prefix("http://").unwrap();
    let (address, path) = rest.split_once('/').unwrap();
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "GET /{path}{path_suffix} HTTP/1.1\r\nHost: x\r\n\r\n"
    )
    .unwrap();
    let mut data = vec![0; bytes];
    let mut filled = 0;
    while filled < bytes {
        match stream.read(&mut data[filled..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => filled += n,
        }
    }
    data.truncate(filled);
    data
}

#[test]
fn preview_then_record_without_restarting() {
    let studio = Studio::open(&Setup {
        camera: None,
        microphone: None,
        encoder: "x264".into(),
        screen: None,
    })
    .unwrap();
    run(&studio, 2);

    // Un logo ilegible se rechaza sin detener el motor; uno válido se acepta.
    let broken = std::env::temp_dir().join(format!("kerygma-roto-{}.png", std::process::id()));
    std::fs::write(&broken, b"no es una imagen").unwrap();
    let mut texts = Texts {
        title: "Misa & <Vísperas>".into(),
        guest: "P. José".into(),
        show_guest: true,
        message: "«Id por todo el mundo»".into(),
        logo: Some(broken.to_string_lossy().into_owned()),
    };
    assert!(studio.set_texts(&texts).is_err());
    texts.logo = Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/logo.png").into());
    studio.set_texts(&texts).unwrap();
    studio.set_scene(3).unwrap();
    run(&studio, 1);
    texts.logo = None;
    studio.set_texts(&texts).unwrap();
    run(&studio, 1);
    assert_eq!(studio.snapshot().error, None);
    std::fs::remove_file(broken).unwrap();

    let stream = get(&studio.preview_url(), "", 6000);
    assert!(stream.starts_with(b"HTTP/1.1 200"));
    assert!(
        stream.windows(3).any(|w| w == [0xff, 0xd8, 0xff]),
        "sin JPEG"
    );
    assert!(get(&studio.preview_url(), "x", 100).starts_with(b"HTTP/1.1 404"));

    let folder = std::env::temp_dir().join(format!("kerygma-test-{}", std::process::id()));
    let path = studio.start_recording(&folder).unwrap();
    assert!(studio.start_recording(&folder).is_err());
    run(&studio, 4);

    let snapshot = studio.snapshot();
    assert_eq!(snapshot.recording.unwrap().state, "Live");
    assert!(snapshot.fps > 25.0, "fps {}", snapshot.fps);
    // El tono de prueba son pitidos cortos: mirar el máximo de 2 s.
    let mut loudest = f64::MIN;
    for _ in 0..40 {
        studio.tick();
        loudest = loudest.max(studio.audio_level_db());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(loudest > -60.0, "sin nivel de audio: {loudest}");

    studio.stop_recording();
    assert!(!studio.busy());
    assert!(std::fs::metadata(&path).unwrap().len() > 10_000);
    std::fs::remove_dir_all(folder).unwrap();
}
