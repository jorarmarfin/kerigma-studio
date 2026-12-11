use std::io::BufRead;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use clap::{Parser, ValueEnum};
use media_engine::{Config, Encoder, Engine, Media, Overlays, Pattern, Scene, ScreenSource};
use media_output::{Output, Target, Track};

#[derive(Clone, Copy, ValueEnum)]
enum EncoderArg {
    X264,
    Nvenc,
    Vaapi,
}

/// Motor headless de Kerygma Studio (P0).
///
/// Comandos por stdin: 1 cámara, 2 cámara+título, 3 aviso, 4 pantalla, m silenciar, q salir.
#[derive(Parser)]
struct Args {
    #[arg(long, default_value_t = 1280)]
    width: u32,
    #[arg(long, default_value_t = 720)]
    height: u32,
    #[arg(long, default_value_t = 30)]
    fps: u32,
    #[arg(long, default_value_t = 2500)]
    video_kbps: u32,
    #[arg(long, default_value_t = 128)]
    audio_kbps: u32,
    #[arg(long, value_enum, default_value_t = EncoderArg::X264)]
    encoder: EncoderArg,
    /// Dispositivo V4L2, p. ej. /dev/video0. Sin esto: patrón sintético.
    #[arg(long)]
    camera: Option<String>,
    /// Fuente PulseAudio/PipeWire o "default". Sin esto: tono sintético.
    #[arg(long)]
    mic: Option<String>,
    /// Monitor (1920x1080+0+0) o ventana (window:0x1234) a capturar (X11).
    #[arg(long)]
    screen: Option<ScreenSource>,
    /// Fuente sintética de ruido (peor caso para el encoder).
    #[arg(long)]
    noise: bool,
    #[arg(long, default_value = "Kerygma Studio")]
    title: String,
    /// Nombre del invitado.
    #[arg(long, default_value = "")]
    guest: String,
    /// Texto central del aviso (escena 3).
    #[arg(long, default_value = "")]
    message: String,
    /// Logo PNG o JPG.
    #[arg(long)]
    logo: Option<PathBuf>,
    /// Grabación local (.mkv).
    #[arg(long)]
    record: Option<PathBuf>,
    /// Destino RTMP/RTMPS (repetible). Para claves reales usar KERYGMA_RTMP.
    #[arg(
        long = "rtmp",
        env = "KERYGMA_RTMP",
        value_delimiter = ' ',
        hide_env_values = true
    )]
    rtmp: Vec<String>,
    /// Segundos de ejecución; 0 = hasta Ctrl+C.
    #[arg(long, default_value_t = 0)]
    duration: u64,
    /// Rota de escena cada N segundos (prueba).
    #[arg(long, default_value_t = 0)]
    scene_every: u64,
}

fn main() -> Result<()> {
    let args = Args::parse();
    gst::init()?;

    let mut outputs = Vec::new();
    if let Some(path) = &args.record {
        if path.exists() {
            bail!(
                "ya existe {}; no se sobrescriben grabaciones",
                path.display()
            );
        }
        outputs.push(Output::new("grabacion", Target::File(path.clone())));
    }
    for (i, url) in args.rtmp.iter().filter(|u| !u.is_empty()).enumerate() {
        if !(url.starts_with("rtmp://") || url.starts_with("rtmps://")) {
            bail!("el destino {} debe empezar con rtmp:// o rtmps://", i + 1);
        }
        outputs.push(Output::new(
            format!("destino{}", i + 1),
            Target::Rtmp(url.clone()),
        ));
    }
    if outputs.is_empty() {
        bail!("indica --record y/o --rtmp");
    }
    let outputs = Arc::new(outputs);

    let config = Config {
        width: args.width,
        height: args.height,
        fps: args.fps,
        video_kbps: args.video_kbps,
        audio_kbps: args.audio_kbps,
        encoder: match args.encoder {
            EncoderArg::X264 => Encoder::X264,
            EncoderArg::Nvenc => Encoder::Nvenc,
            EncoderArg::Vaapi => Encoder::Vaapi,
        },
        camera: args.camera,
        microphone: args.mic,
        pattern: if args.noise {
            Pattern::Snow
        } else {
            Pattern::Ball
        },
        preview: false,
        screen: args.screen,
    };
    let sinks = outputs.clone();
    let engine = Engine::new(&config, move |media, sample| {
        let track = match media {
            Media::Video => Track::Video,
            Media::Audio => Track::Audio,
        };
        sinks.iter().for_each(|o| o.push(track, sample));
    })?;

    engine.set_overlays(&Overlays {
        title: args.title,
        show_guest: !args.guest.is_empty(),
        guest: args.guest,
        message: args.message,
        logo: args.logo,
    })?;

    let quit = Arc::new(AtomicBool::new(false));
    let flag = quit.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))?;

    let (tx, commands) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    outputs.iter().for_each(Output::tick);
    engine.start()?;

    let started = Instant::now();
    let mut reported = Instant::now();
    let mut rotated = Instant::now();
    let mut scene = 1usize;
    let mut muted = false;
    let mut scenes = vec![Scene::Camera, Scene::CameraTitle, Scene::Card];
    if args.screen.is_some() {
        scenes.push(Scene::Screen);
    }
    let mut failure = None;

    while !quit.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(200));
        outputs.iter().for_each(Output::tick);
        engine.tick();
        if let Some(error) = engine.poll_error() {
            failure = Some(error);
            break;
        }
        for command in commands.try_iter() {
            match command.trim() {
                "q" => quit.store(true, Ordering::SeqCst),
                "m" => {
                    muted = !muted;
                    engine.set_muted(muted)?;
                    eprintln!("micrófono {}", if muted { "silenciado" } else { "activo" });
                }
                n @ ("1" | "2" | "3" | "4") if n.parse::<usize>()? <= scenes.len() => {
                    scene = n.parse::<usize>()? - 1;
                    engine.set_scene(scenes[scene])?;
                    eprintln!("escena {:?}", scenes[scene]);
                }
                _ => eprintln!("comandos: 1 2 3 4 (con --screen) m q"),
            }
        }
        if args.scene_every > 0 && rotated.elapsed().as_secs() >= args.scene_every {
            rotated = Instant::now();
            scene = (scene + 1) % scenes.len();
            engine.set_scene(scenes[scene])?;
            eprintln!("escena {:?}", scenes[scene]);
        }
        if reported.elapsed() >= Duration::from_secs(5) {
            reported = Instant::now();
            report(&engine, &outputs, started);
        }
        if args.duration > 0 && started.elapsed().as_secs() >= args.duration {
            break;
        }
    }

    report(&engine, &outputs, started);
    engine.stop();
    outputs.iter().for_each(Output::stop);
    match failure {
        Some(error) => bail!("fallo del motor: {error}"),
        None => Ok(()),
    }
}

fn report(engine: &Engine, outputs: &[Output], started: Instant) {
    let secs = started.elapsed().as_secs_f64();
    let frames = engine.video_frames();
    eprintln!(
        "t={secs:.0}s frames={frames} fps={:.1}",
        frames as f64 / secs
    );
    for c in engine.capture_status() {
        let state = if c.live { "activa" } else { "caída" };
        eprintln!("  {}: {state} reinicios={}", c.name, c.restarts);
    }
    for output in outputs {
        let s = output.status();
        eprintln!(
            "  {}: {:?} encolados={} descartados={} reconexiones={}",
            s.name, s.state, s.video_sent, s.video_dropped, s.reconnects
        );
    }
}
