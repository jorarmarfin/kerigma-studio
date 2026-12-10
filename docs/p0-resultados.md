# P0 — resultados (2026-12-10)

Equipo: Ubuntu 24.04.5, X11, 8 hilos, 23 GB, RTX 3060 Ti + Intel integrada,
GStreamer 1.24.2. Perfil 720p30, 2500 kbps + AAC 128 kbps.

## Verificado
- Sintético → MKV + 2 receptores MediaMTX locales, 15 s: 450/450 frames, 0 descartes.
- Caída de un destino (`scripts/test-failover.sh`, 45 s): el otro destino y la
  grabación 1350/1350 sin descartes; el caído reconectó solo (480 frames perdidos).
- Cambio de escena en caliente, comprobado en fotogramas extraídos.
- Cámara real (MJPG 720p30) a MKV, 60 s: 1798 frames con x264 y VAAPI.

| Encoder (sintético, 60 s) | Frames | CPU del proceso (100% = 1 hilo) | RSS máx. |
|---|---|---|---|
| x264 | 1800 | 225% | 223 MB |
| NVENC | 1799 | 173% | 312 MB |
| VAAPI | 1800 | 209% | 217 MB |

Estas cifras **no son un benchmark**: la imagen es casi negra (~0,3 Mbps reales) y
una sola corrida por encoder.

## Estabilidad 60 min (`scripts/test-soak.sh 60`)
Fuente de ruido y tono sintéticos, x264, 720p30, MKV + 2 receptores locales,
cambio de escena cada 60 s.

- 108000/108000 frames en las tres salidas; 0 descartes, 0 reconexiones.
- Final de pistas: vídeo 3599,967 s, audio 3599,957 s (10 ms). Descarta deriva
  entre pistas, **no** mide sincronía real boca-sonido.
- RSS: 125,6 MB al inicio, 127,9 MB a los 5 min, 130,0 MB al final (~2 MB/h tras
  calentar). Conviene confirmarlo en la prueba de 2 h.
- CPU media 164% (1,6 de 8 hilos). Archivo de 784 MB, 1,74 Mbps de media.

## Fallos y bloqueos
1. Webcam Creative Live! Cam Sync 4K: se desconectó del USB 3 veces durante las
   pruebas (registro del kernel) y a menudo falla al abrir con «Failed to
   allocate required memory». NVENC con cámara real no se pudo verificar.
2. La webcam entrega imagen negra y su micrófono silencio digital, también fuera
   de esta app. Posible tapa de privacidad y botón de silencio: sin confirmar.
3. ~~Un fallo de cámara detenía todo el motor.~~ Resuelto (ADR 0006): test
   automático de fallo de cámara y micrófono; con `--camera` inexistente la
   grabación continúa. Falta probar un desenchufe físico intencional. En una
   corrida de 40 s la webcam no entregó ningún frame y la emisión siguió (imagen
   negra, con audio); en la siguiente, de 25 s, capturó sin reinicios.
4. QSV aborta el proceso.

## Pendiente del gate
Sincronía AV real (<150 ms) con cámara y micrófono, 2 h, 60 min con dispositivos
reales, GPU/temperatura, red lenta (no solo caída), RTMPS real, comparación con
OBS, YouTube no listado y Facebook de prueba.

**Decisión go/no-go P1:** pendiente. Fan-out, reconexión y estabilidad sintética de
1 h cumplen; falta validar con dispositivos y plataformas reales.
