# Kerygma Studio — SPEC técnico y funcional

**Versión:** 0.2 · **Fecha:** 2026-12-09 · **Estado:** propuesta para implementación

## 1. Visión
Crear un estudio de transmisión local-first, sencillo y eficiente, inspirado funcionalmente en OBS, Midulive y StreamYard, con implementación independiente. Usuarios piloto: Luis (Ubuntu), amigo misionero (Windows, gratuito) y Padres Peruanos (evaluación voluntaria; puede disponer ya de OBS y estudio propio). Meta: demostración tecnológica pública antes del 31 de diciembre de 2026. Nombre provisional, sin verificación de marca o dominio.

## 2. Objetivos y alcance
- Evitar la suscripción a StreamYard para transmisiones locales de la iglesia.
- Ejecutar captura, composición, codificación y grabación en el equipo del anfitrión.
- Permitir transmitir a YouTube y Facebook mediante claves RTMP/RTMPS proporcionadas por el usuario, sujeto a elegibilidad de sus cuentas.
- Ofrecer escenas simples y textos útiles para liturgia, evangelización y entrevistas.
- Validar rendimiento antes de incorporar servicios cloud comerciales.
- Ubuntu primero; Windows como segundo objetivo. macOS y móviles fuera del MVP.

No objetivos del MVP: editor de vídeo, plugins de terceros, OAuth social, chat integrado, eliminación de fondo por IA, invitados remotos, grabación cloud, facturación y equivalencia completa con OBS. Si el primer piloto exige entrevistas remotas, adelantar la fase LiveKit; el MVP local no sustituye esa función de StreamYard.

## 3. Arquitectura

```mermaid
flowchart TD
    UI[React / TypeScript - Tauri] --> IPC[Comandos y eventos Rust]
    IPC --> ENG[Motor multimedia GStreamer]
    IPC --> DB[(SQLite)]
    CAM[Camara] --> ENG
    MIC[Microfono] --> ENG
    SCR[Pantalla / Imagen / Texto] --> ENG
    ENG --> ENC[H264 + AAC]
    ENC --> TEE[Distribucion de paquetes]
    TEE --> YT[RTMPS YouTube]
    TEE --> FB[RTMPS Facebook]
    TEE --> REC[Grabacion local]
```

El motor es dueño del pipeline. La interfaz no transporta fotogramas crudos por IPC. Probar una superficie de vídeo nativa o un preview local de baja resolución; no enviar imágenes base64 a React. No asumir zero-copy ni aceleración GPU hasta medirlas. La salida principal utiliza una sola codificación compatible con ambos destinos y la grabación; formatos o bitrates incompatibles exigirán otro encoder o restricciones de configuración.

### Stack
Tauri 2, React, TypeScript, Rust estable, GStreamer 1.x y gstreamer-rs, SQLite con migraciones. Seleccionar versiones compatibles y fijarlas con lockfiles después del spike. Ubuntu 24.04 LTS como objetivo inicial propuesto; Windows 11 después. VAAPI/NVENC/QSV según hardware y plugins; fallback software H.264 con configuración moderada. Verificar plugins AAC, H.264, RTMPS y muxers en cada distribución. El empaquetado de codecs requiere revisión de licencias y patentes según jurisdicción.

## 4. Prueba de concepto obligatoria (P0)

### 4.1 Diagnóstico en Ubuntu
```bash
sudo apt update
sudo apt install -y build-essential pkg-config libssl-dev libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-tools gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly gstreamer1.0-libav
# Comprobar individualmente; la presencia depende de los paquetes y hardware.
for e in x264enc vah264enc nvh264enc qsvh264enc voaacenc avenc_aac flvmux rtmpsink rtmp2sink splitmuxsink pipewiresrc; do
  gst-inspect-1.0 "$e" >/dev/null 2>&1 && echo "$e OK" || echo "$e no disponible"
done
```
Instalar Rust y Node LTS desde sus canales oficiales. Validar dependencias Tauri de la distribución, drivers GPU, permisos de cámara/audio y sesión Wayland/X11. No ejecutar la app como root. Los comandos son un punto de partida, no han sido ejecutados en el equipo del usuario.

### 4.2 Pipeline sintético local
```bash
gst-launch-1.0 -e videotestsrc is-live=true ! video/x-raw,width=1280,height=720,framerate=30/1 ! videoconvert ! x264enc tune=zerolatency speed-preset=veryfast bitrate=2500 key-int-max=60 ! h264parse ! mp4mux ! filesink location=spike.mp4
```
Detener con Ctrl+C para finalizar el MP4. Este ejemplo no incluye audio ni RTMP; prueba únicamente captura sintética, codificación y escritura. Después sustituir fuente por cámara, agregar audio AAC y composición de texto. Probar hardware encoder con parámetros propios de cada plugin.

### 4.3 Fan-out y prueba real
- Usar servidor RTMP local de pruebas antes de redes sociales; opcionalmente MediaMTX o un receptor equivalente, verificando compatibilidad.
- Construir pipeline Rust con tees de H.264 y AAC después de codificar; colas independientes por salida y muxer FLV por destino, muxer de archivo por grabación. Configurar AVC/AAC compatibles con muxers y keyframes de 2 s como punto de partida.
- Aislar destinos lentos: colas acotadas, desconexión/reconexión por rama, esperar keyframe al reconectar; nunca bloquear todo el pipeline. Mantener timestamps coherentes. Probar dinámicamente agregar/quitar ramas.
- Probar YouTube no listado y Facebook en modalidad de prueba cuando disponible. Nunca publicar sin confirmación del operador.
- Ejecutar 60 minutos a 720p30 con dos destinos y grabación. Luego prueba de 2 horas. Medir CPU/GPU/RAM, pérdida de frames, sincronía AV, temperatura, bitrate y ancho de banda. Comparar OBS con misma escena, hardware y configuración.
- Gate: grabación reproducible, audio sincronizado (objetivo desfase absoluto <150 ms), sin crecimiento sostenido de memoria, frames perdidos <1% en red estable, recuperación de un destino caído sin cortar el otro. Umbrales propuestos, no resultados medidos. Si no se cumplen, resolver antes de UI completa.

## 5. Requisitos funcionales MVP

| ID | Requisito | Criterio de aceptación |
|---|---|---|
| F01 | Selección de cámara y micrófono | Enumerar dispositivos, elegir y previsualizar sin transmitir |
| F02 | Fuentes | Cámara, imagen, texto, pantalla; respetar permisos y portal en Wayland |
| F03 | Escenas | Crear, renombrar, duplicar, ordenar y activar escenas sin reiniciar stream |
| F04 | Composición | Posición, tamaño, recorte básico, orden Z, visibilidad y logo |
| F05 | Audio | Mute, ganancia, medidor y prevención básica de clipping |
| F06 | Destinos | RTMP/RTMPS personalizado, presets YouTube/Facebook, habilitación individual |
| F07 | Grabación | Local, independiente del estado de transmisión, con aviso de espacio |
| F08 | Textos | Nombre de invitado, título, cita bíblica introducida manualmente, banners |
| F09 | Control | Iniciar/detener, confirmar salida pública, temporizador y estado por destino |
| F10 | Persistencia | Restaurar escenas, preferencias y rutas tras reinicio |
| F11 | Diagnóstico | Bitrate, FPS, frames perdidos, errores y encoder activo |
| F12 | Modo seguro | Detección de micrófono silenciado, espacio insuficiente y destino inválido |

### Escenas iniciales
Iglesia: celebrante a pantalla completa, cámara + título, aviso de inicio, texto bíblico, cierre. Padres Peruanos: presentador, pantalla compartida, logo, nombre de entrevistado, titular. La escena de entrevista remota se habilita en fase 2. El sistema debe ser neutral y permitir branding configurable. No incluir traducciones bíblicas completas sin autorización de sus titulares.

## 6. UX
Ventana única: escenas a la izquierda, preview al centro, fuentes y audio abajo, destinos/estado a la derecha. Botones grandes para iniciar y detener. Diferenciar claramente previsualización, grabación y emisión. Confirmación para iniciar emisión pública y detener durante una transmisión. Atajos configurables para cambiar escena y silenciar. Interfaz inicialmente en español, cadenas preparadas para i18n. No depender del color exclusivamente para estados.

## 7. Configuración de salida y almacenamiento
720p30: H.264 ~2500 kbps de vídeo + AAC 128 kbps, GOP ~2 s; 1080p30 opcional: ~5000 kbps + AAC 128 kbps. CBR o control equivalente según encoder. Son presets iniciales, verificar requisitos actuales de cada destino. Utilizar el formato común admitido por todos los destinos seleccionados.

GB/h = bitrate total Mbps × 0.45 (GB decimales, sin overhead). 720p: ~1.18 GB/h; 1080p: ~2.31 GB/h. Dos destinos a 720p: ~5.26 Mbps de subida más overhead; recomendar al menos ~8–10 Mbps de subida estable como punto de partida. Grabación local no añade subida. Advertir sobre capacidad de disco; reservar al menos 2 GB o un umbral configurable. Preferir MKV o MP4 segmentado/fragmentado con pruebas de recuperación; ofrecer remux a MP4 sin recodificar. No prometer recuperación de todos los fotogramas ante corte eléctrico.

## 8. Contratos internos
Comandos Tauri: `list_devices`, `get_capabilities`, `load_project`, `save_project`, `set_scene`, `update_source`, `set_audio`, `start_stream`, `stop_stream`, `start_recording`, `stop_recording`, `get_status`, `test_destination`, `get_diagnostics`. Validar parámetros en Rust. No exponer shell arbitrario.

Eventos: `engine:state`, `destination:state`, `engine:stats`, `audio:levels`, `recording:state`, `engine:error`. Publicar estadísticas a 1 Hz; medidores con frecuencia acotada. Todos los eventos incluyen timestamp, ID de sesión y datos versionados cuando corresponda.

Estados de motor: Idle → Preparing → Running → Stopping → Idle, con Error recuperable. Transmisión y grabación son subestados independientes. Destino: Disabled, Connecting, Live, Reconnecting, Failed, Stopped. Operaciones idempotentes y serializadas; timeout de parada y teardown seguro.

## 9. Modelo de datos local
- `projects(id, name, created_at, updated_at)`
- `scenes(id, project_id, name, sort_order)`
- `sources(id, scene_id, type, name, settings_json, transform_json, z_index, visible)`
- `destinations(id, project_id, name, endpoint, credential_ref, enabled)`
- `output_profiles(id, project_id, width, height, fps, video_bitrate, audio_bitrate, encoder)`
- `recordings(id, project_id, path, started_at, ended_at, size_bytes, status)`
- `settings(key, value_json)`

UUID, claves foráneas, transacciones, versionado de schema. Los secretos se guardan en almacén seguro del SO (Secret Service/Windows Credential Manager o solución auditada); SQLite conserva referencia, nunca clave en texto plano. Si no hay almacén seguro, pedir clave por sesión y no persistirla. Rutas locales normalizadas y validadas. Exportar configuración sin secretos.

## 10. Estructura de repositorio
```text
kerygma-studio/
  README.md
  SPEC.md
  docs/adr/
  apps/desktop/
    src/                  # React
    src-tauri/            # IPC, persistencia y empaquetado
  crates/
    media-engine/         # pipeline y composición
    media-output/         # fan-out, RTMP, grabación
    domain/               # escenas, estados, contratos
  tests/fixtures/
  scripts/               # diagnóstico, pruebas y empaquetado
  .github/workflows/     # CI por plataforma
  Cargo.toml
```
Monorepo inicial. El backend Laravel y los servicios cloud se crean cuando exista necesidad validada. El motor multimedia debe poder probarse sin UI. CI: fmt, clippy, tests Rust, lint/typecheck TS, tests de frontend, build en runners con dependencias nativas y pruebas sintéticas; pruebas GPU en equipos físicos.

## 11. Fases de entrega

| Fase | Entregable | Gate |
|---|---|---|
| P0 | Spike Rust/GStreamer headless | Dos destinos y archivo estable |
| P1 | Desktop, cámara, micrófono, preview y escenas | Operador no técnico puede usarlo |
| P2 | Grabación, perfiles, reconexión y diagnóstico | Ensayo privado de 2 h |
| P3 | Piloto iglesia y versión Windows | Tres emisiones exitosas; registro de incidencias |
| P4 | Invitados por enlace (LiveKit) | Dos invitados remotos, control de audio y consentimiento |
| P5 | Relay multistream, Atlas y suscripciones | Costos medidos, cuotas y aislamiento multiusuario |

Las fechas son objetivos, no compromisos. Fases P4/P5 no forman parte del MVP local. No implementar licencias, activaciones, pagos, backend Laravel, Atlas ni suscripciones durante diciembre.

## 12. Invitados remotos (fase 2)
Laravel emite tokens LiveKit de corta duración con permisos limitados. Invitados entran desde enlace expirable en navegador, lobby, autorización de cámara/micrófono y consentimiento de emisión. Desktop anfitrión recibe pistas remotas mediante SDK/integración WebRTC validada en un spike específico. Mezcla local con mix-minus o equivalente para evitar eco. TURN cuando sea necesario; prever tráfico y costos. LiveKit no codifica la salida final salvo servicio cloud explícito. La iglesia puede seguir transmitiendo sin LiveKit cuando no tenga invitados.

## 13. Comercialización y costos
Desktop local: gratuito para el amigo misionero y uso propio; ofrecer prueba gratuita a Padres Peruanos sin asumir una compra. Precio comercial futuro tentativo: S/ 149 por licencia de la versión adquirida, pago único; validar demanda y soporte antes de implementar activaciones. Repositorio privado inicialmente. Cloud: cobro recurrente solo cuando se presta servicio recurrente (invitados, relay, almacenamiento). No fijar precios definitivos hasta medir tráfico, soporte, horas de concurrencia y costos de distribución. Cuotas cloud por GB, tráfico y/o horas de sala/relay; impedir consumos que excedan límites de forma previsible y con aviso. Atlas puede ofrecer almacenamiento S3 compatible en fase posterior. Para grabaciones cloud usar enlaces firmados, borrado, retención configurable y control de acceso. No presupuestar costo cero total: equipo, energía, internet, soporte y distribución siguen existiendo.

## 14. Seguridad, privacidad y licencias
No registrar stream keys, tokens ni URLs con credenciales; redactar logs y errores. TLS para destinos compatibles y API. Validar URLs y evitar comandos concatenados. Actualizaciones firmadas, distribución verificable, mínimos permisos. Solicitar consentimiento a participantes y especial cuidado al captar menores en actividades de iglesia. Definir política de retención y acceso antes de grabaciones cloud. Revisar derechos de música, imágenes y vídeo transmitidos. La implementación independiente no copiará código GPL de Midulive/OBS; cualquier reutilización requerirá revisión y cumplimiento GPL, atribución y marcas. Revisar GStreamer, plugins, codecs, dependencias transitivas y obligaciones de distribución (LGPL/GPL/patentes) antes de vender; generar SBOM y avisos de licencias. No afirmar que toda compilación de GStreamer permite software cerrado sin revisión.

## 15. Riesgos y decisiones pendientes
- R1: captura Wayland y permisos portal; prueba temprana en equipo real.
- R2: previsualización GPU Tauri/GStreamer; diseñar integración nativa, benchmark.
- R3: soporte variable de hardware encoders; matriz de equipos y fallback.
- R4: sincronización AV, recuperación de ramas y grabación ante fallos; pruebas de inyección.
- R5: subida insuficiente para dos destinos; reducir bitrate o relay cloud opcional.
- R6: licencias/codecs y empaquetado multiplataforma; revisión antes de comercializar.
- R7: cámaras/capturadoras reales de la iglesia desconocidas; inventario antes de piloto.
- R8: elegibilidad RTMP de cuentas y cambios de plataformas; verificar antes de emitir.
- R9: integración WebRTC remota no validada; spike separado, no prometer equivalencia StreamYard.

## 16. Instrucciones para agente de código
Leer SPEC completo. Implementar P0 solamente al inicio, sin crear backend ni diseñar toda la UI. Primero inspeccionar OS, drivers, GStreamer y plugins sin revelar secretos. Crear ADRs para encoder, composición, preview, grabación y fan-out. Producir CLI con fuentes sintéticas y parámetros explícitos; añadir audio, cámara, texto, grabación y destinos paso a paso. Usar pruebas locales antes de claves reales. Documentar comandos reproducibles, resultados y fallos. No declarar aceleración hardware o mejor rendimiento que OBS sin mediciones. No copiar código GPL. Mantener cambios pequeños, tests y commits descriptivos. Si un requisito depende de hardware/servicio ausente, documentar bloqueo y entregar las partes verificables. Al completar P0 presentar métricas y decisión go/no-go para P1.

## 17. Referencias técnicas
- https://github.com/midudev/midulive — referencia arquitectónica, no fuente de código a copiar.
- https://github.com/midudev/midulive/blob/main/docs/DEVELOPMENT.md
- https://gstreamer.freedesktop.org/documentation/
- https://github.com/GStreamer/gstreamer-rs
- https://v2.tauri.app/
- https://docs.livekit.io/
- https://github.com/obsproject/obs-studio

Este documento es una especificación propuesta, no una implementación ni un benchmark ejecutado. Confirmar requisitos de plataformas, versiones y dependencias en el entorno real antes de iniciar el piloto.

## 18. Sprint de diciembre y demostración pública

| Fechas (2026) | Objetivo | Resultado mínimo |
|---|---|---|
| 9–12 dic | P0: diagnóstico y motor | Fuente sintética, H.264/AAC, archivo y dos receptores locales |
| 13–16 dic | Captura real y salida | Cámara, micrófono, grabación, RTMP y prueba privada |
| 17–20 dic | Interfaz mínima | Preview, selección de dispositivos y controles |
| 21–23 dic | Escenas y multistream | Logo, título, dos destinos, indicadores y recuperación básica |
| 24–25 dic | Navidad | Sin trabajo planificado |
| 26–28 dic | Distribución | Instalador Ubuntu y candidato Windows probado en equipo real |
| 29–31 dic | Demostración | Vídeo corto para TikTok y ensayo de transmisión privada |

### Alcance reducido si el calendario se complica
Priorizar cámara, micrófono, título/logo, una salida RTMP y grabación local estable. Añadir segundo destino antes de funciones cosméticas. No bloquear la demo por instalador Windows, chat, vídeo vertical, invitados remotos, editor de escenas avanzado ni optimizaciones zero-copy. Windows sigue siendo obligatorio para entregar al misionero, pero no para grabar la primera demo en Ubuntu.

### Definition of done para la demo
- Aplicación inicia y permite seleccionar dispositivos sin editar archivos manualmente.
- Prueba privada de al menos 30 minutos sin fallo crítico; guardar métricas y limitaciones. Para entregar al misionero, completar además los gates de P2/P3.
- Grabación reproducible y emisión de prueba verificadas; no declarar capacidades no demostradas.
- Ocultar claves RTMP, tokens y datos personales en la captura de pantalla.
- Mostrar un cambio de escena o título y el estado de grabación/transmisión.
- Grabar un TikTok de 30–60 segundos sobre el problema, la solución y el resultado real. Puede editarse y publicarse como vídeo normal; LIVE vertical de TikTok no es requisito del MVP.

### Backlog inmediato para el agente
1. Inicializar repositorio privado, workspace Rust, README, ADR y script de diagnóstico.
2. Crear CLI headless para fuente sintética y grabación reproducible.
3. Agregar audio, cámara y overlay; luego fan-out RTMP con receptores locales.
4. Registrar benchmarks y corregir bloqueos; solo entonces crear Tauri/React.
5. Entregar cambios en commits pequeños con comandos de prueba, resultados reales y pendientes.

No asumir ventas ni infraestructura cloud adicional. La prioridad es utilidad real y una demostración honesta; el calendario no sustituye las pruebas de estabilidad.
