# Kerygma Studio

Estudio de transmisión local-first. Fase actual: **P1** (app de escritorio) con pruebas reales de P0 pendientes.
Especificación: [Kerygma-Studio-SPEC-v0.2.md](Kerygma-Studio-SPEC-v0.2.md).

## Requisitos (Ubuntu 24.04)
Los paquetes de la sección 4.1 del SPEC, Rust estable y Docker (solo para pruebas).

```bash
./scripts/diagnose.sh
```

## Probar
```bash
./run.sh app      # aplicación de escritorio (Node 24 y Rust)
./run.sh          # motor en terminal, con ventana de vista previa
./run.sh camara   # webcam y micrófono reales
```
Grabar la pantalla o una ventana (X11): en **Fuentes → Pantalla o ventana**
elige, pulsa
**Aplicar**, cambia a la escena **4** y pulsa **Grabar**.

En la terminal: `1`, `2`, `3` y `4` con `--screen` (escenas), `m` (silenciar), `q` (salir), cada una con Enter.
Solo usa receptores locales; la grabación queda en `out/`.

## Uso directo
```bash
cargo build --release

# Sintético a archivo
./target/release/kerygma-cli --record prueba.mkv --duration 30

# Dos destinos locales + archivo
./scripts/receivers.sh up
./target/release/kerygma-cli --record prueba.mkv \
  --rtmp rtmp://127.0.0.1:1935/live/a --rtmp rtmp://127.0.0.1:1936/live/b
./scripts/receivers.sh down

# Cámara y micrófono reales
./target/release/kerygma-cli --camera /dev/video0 --mic default --record prueba.mkv
```

Mientras corre: `1` cámara, `2` cámara + título, `3` aviso, `m` silenciar, `q` salir.
Opciones: `--help`.

Claves reales: pasarlas por la variable `KERYGMA_RTMP` (URLs separadas por
espacio), no como argumento, para que no queden en el historial ni en `ps`.

## Pruebas
```bash
cargo test                    # crates (sin la app)
cd apps/desktop && npm run build && cargo clippy -p kerygma-desktop
./scripts/test-failover.sh   # tumba un destino en plena emisión
```

## Estructura
- `crates/media-engine`: captura, composición, codificación.
- `crates/media-output`: salidas aisladas, grabación, reconexión.
- `crates/studio`: sesión (preview, grabar, emitir) sin dependencias de interfaz.
- `crates/kerygma-cli`: línea de comandos de P0.
- `apps/desktop`: interfaz Tauri 2 + React.
- `docs/adr/`: decisiones. `docs/p0-resultados.md`: mediciones.
