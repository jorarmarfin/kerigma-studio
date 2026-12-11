# Kerygma Studio — plan y estado

**Última actualización:** 2026-12-10 · Spec: `Kerygma-Studio-SPEC-v0.2.md` ·
Remoto: `git@github.com:jorarmarfin/kerigma-studio.git` (rama `master`)

## Cómo retomar
1. Leer este archivo, `docs/p0-resultados.md` y `docs/p1-estado.md`.
2. `./scripts/diagnose.sh` y `cargo test` para confirmar el punto de partida.
3. `./run.sh app` abre la aplicación.
4. Seguir por «Siguiente».

## Fases

| Fase | Estado | Gate del spec |
|---|---|---|
| P0 motor headless | Funciona; **gate sin cerrar** (faltan pruebas reales) | Dos destinos y archivo estable |
| P1 app de escritorio | **En curso** | Operador no técnico puede usarlo |
| P2 grabación, perfiles, reconexión, diagnóstico | Adelantado en parte (reconexión, MKV, aviso de 2 GB) | Ensayo privado de 2 h |
| P3 piloto iglesia y Windows | Pendiente | Tres emisiones exitosas |
| P4 invitados (LiveKit) | Fuera del MVP | — |
| P5 relay, Atlas, suscripciones | Fuera del MVP | — |

Calendario del spec: captura real 13–16 dic · interfaz 17–20 · escenas y
multistream 21–23 · instalador y Windows 26–28 · demo y TikTok 29–31.

## Hecho
- [x] P0: x264/NVENC/VAAPI, H.264 + AAC codificado una vez, MKV y 2 destinos RTMP.
- [x] Salidas aisladas con reconexión (ADR 0005); capturas aisladas (ADR 0006).
- [x] Estabilidad 60 min sintética: 108000 frames, 0 descartes, 128→130 MB.
- [x] P1: app Tauri + React con vista previa MJPEG local (ADR 0003).
- [x] 3 escenas, confirmación antes de emitir, grabar, silenciar, medidor.
- [x] Título, nombre del invitado, texto de aviso/cita y logo PNG/JPG.
- [x] Escena 4: pantalla (X11, un monitor) con cámara en la esquina. Probada en
      Xephyr; 1080p sintético a 30 fps sin descartes.
- [x] Escena 4 también con una sola ventana (ADR 0007). Tapada, redimensionada,
      minimizada y cerrada: probado en GNOME; 1600x900 a 30 fps.

## Siguiente (orden sugerido)
- [ ] Pruebas reales (las hace Luis, ver abajo) y corregir lo que salga.
- [ ] Persistencia en SQLite (hoy `localStorage`, sin claves).
- [ ] Volumen/ganancia del micrófono (F05).
- [ ] Fuente de imagen; pantalla en Wayland (portal) y Windows.
- [ ] Composición: posición, tamaño, recorte (F04); crear/duplicar escenas (F03).
- [ ] Diagnóstico visible: bitrate, encoder activo, espacio en disco (F11, F12).
- [ ] Prueba de 2 h (`./scripts/test-soak.sh 120`) y confirmar la memoria.
- [ ] Instalador Ubuntu; candidato Windows (la captura y la lista de
      dispositivos son específicas de Linux: `v4l2src`, `pulsesrc`, `/dev/v4l`).

## Requiere a Luis
- [ ] Cámara y micrófono reales desde la app.
- [ ] Grabar la pantalla real (2 monitores) y ventanas reales (navegador,
      presentación).
- [ ] Sincronía labial: grabar aplaudiendo (objetivo <150 ms).
- [ ] YouTube **no listado** por RTMPS (nunca probado). La clave no va al chat.
- [ ] Facebook en modo de prueba.
- [ ] Aviso al cerrar la ventana mientras emite o graba.
- [ ] Inventario de cámaras/capturadoras de la iglesia (R7).
- [ ] Decidir nombre: repo y carpeta usan «kerigma», spec y código «Kerygma».

## Problemas conocidos
- Webcam Creative Live! Cam Sync 4K inestable: desconexiones USB, falla al abrir,
  a veces imagen negra; su micrófono dio silencio digital. Hipótesis sin
  confirmar: tapa/botón de silencio, cable, ahorro de energía USB.
- Riesgo sin probar: desconectar o cambiar la resolución de un monitor mientras
  se captura podría cerrar la app (`ximagesrc` termina el proceso ante errores
  de X). Solución: capturar monitores también con `x11rb` (`window.rs`).
- `ximagesrc` no falla con una región fuera del escritorio: la app descarta al
  abrir un monitor guardado que ya no exista.
- Sin carpeta de Videos configurada (`user-dirs.dirs`), «Grabar» responde
  «unknown path».
- `qsvh264enc` aborta el proceso: excluido.
- No hay CI (`.github/workflows` del spec) ni SBOM/avisos de licencias.

## Mapa del código
- `crates/media-engine`: composición, codificación, capturas, textos y logo.
- `crates/media-output`: grabación, RTMP, reconexión.
- `crates/studio`: sesión sin interfaz (preview, dispositivos, grabar, emitir).
- `crates/kerygma-cli`: motor por terminal.
- `apps/desktop`: Tauri 2 (`src-tauri`) + React (`src`).
- `scripts/`: `diagnose`, `receivers`, `test-failover`, `test-soak`.

## Forma de trabajo acordada
- Respuestas en español y breves.
- Luis ha ido pidiendo «push y continúa»: commits pequeños y push a `master`.
- Probar con receptores locales; nunca publicar en redes sin confirmación.
- No usar `rm` con variables en rutas (lo bloquea el control de seguridad).
- Probar la interfaz sin tomar el escritorio: `Xephyr :9` + `xdotool`, con
  `XDG_CONFIG_HOME`, `XDG_DATA_HOME` y `XDG_CACHE_HOME` aislados.
