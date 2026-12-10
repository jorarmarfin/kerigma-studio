# Kerygma Studio

Estudio de transmisión local-first. Fase actual: **P0** (motor headless, sin UI).
Especificación: [Kerygma-Studio-SPEC-v0.2.md](Kerygma-Studio-SPEC-v0.2.md).

## Requisitos (Ubuntu 24.04)
Los paquetes de la sección 4.1 del SPEC, Rust estable y Docker (solo para pruebas).

```bash
./scripts/diagnose.sh
```

## Uso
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
cargo test
./scripts/test-failover.sh   # tumba un destino en plena emisión
```

## Estructura
- `crates/media-engine`: captura, composición, codificación.
- `crates/media-output`: salidas aisladas, grabación, reconexión.
- `crates/kerygma-cli`: línea de comandos de P0.
- `docs/adr/`: decisiones. `docs/p0-resultados.md`: mediciones.
