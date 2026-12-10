//! Un fallo de cámara o micrófono no debe detener la codificación.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use media_engine::{Config, Encoder, Engine, Media, Pattern};

fn run(engine: &Engine, secs: u64) {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        engine.tick();
        assert_eq!(engine.poll_error(), None);
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn encoding_survives_capture_failures_and_recovers() {
    gst::init().unwrap();
    let audio = Arc::new(AtomicU64::new(0));
    let counter = audio.clone();
    let config = Config {
        width: 640,
        height: 360,
        fps: 30,
        video_kbps: 800,
        audio_kbps: 128,
        encoder: Encoder::X264,
        camera: None,
        microphone: None,
        pattern: Pattern::Ball,
        title: "prueba".into(),
        preview: false,
    };
    let engine = Engine::new(&config, move |media, _| {
        if matches!(media, Media::Audio) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    })
    .unwrap();
    engine.start().unwrap();
    run(&engine, 3);

    engine.simulate_capture_failure(0);
    engine.simulate_capture_failure(1);
    let (video_before, audio_before) = (engine.video_frames(), audio.load(Ordering::Relaxed));
    run(&engine, 6);

    // 6 s a 30 fps = 180 frames; AAC a 48 kHz = ~281 paquetes.
    let video = engine.video_frames() - video_before;
    let audio = audio.load(Ordering::Relaxed) - audio_before;
    assert!(video > 160, "vídeo detenido: {video}");
    assert!(audio > 250, "audio detenido: {audio}");
    for capture in engine.capture_status() {
        assert!(capture.live, "{} no se recuperó", capture.name);
        assert_eq!(capture.restarts, 1);
    }
    engine.stop();
}
