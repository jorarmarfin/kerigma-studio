import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { api, type Devices, type Setup, type Snapshot, type Texts } from "./api";
import { t } from "./strings";

type Target = { name: string; server: string; key: string; enabled: boolean };
type Question = { title: string; body: string; accept: () => void };

const SETTINGS = "kerygma.settings";
const DEFAULT_TARGETS: Target[] = [
  { name: "YouTube", server: "rtmps://a.rtmps.youtube.com/live2", key: "", enabled: false },
  { name: "Facebook", server: "rtmps://live-api-s.facebook.com:443/rtmp", key: "", enabled: false },
];

/** Preferencias sin secretos. Provisional hasta tener SQLite. */
function loadSettings(): { setup: Setup; texts: Texts; targets: Target[] } {
  const base = {
    setup: { camera: null, microphone: null, encoder: "x264", screen: null },
    texts: { title: "Kerygma Studio", guest: "", show_guest: false, message: "", logo: null },
    targets: DEFAULT_TARGETS,
  };
  try {
    const saved = JSON.parse(localStorage.getItem(SETTINGS) ?? "null");
    if (!saved) return base;
    return {
      setup: { ...base.setup, ...saved.setup },
      texts: { ...base.texts, ...saved.texts },
      targets: base.targets.map((target, i) => ({ ...target, ...saved.targets?.[i], key: "" })),
    };
  } catch {
    return base;
  }
}

const clock = (secs: number) =>
  [secs / 3600, (secs / 60) % 60, secs % 60]
    .map((n) => String(Math.floor(n)).padStart(2, "0"))
    .join(":");

export default function App() {
  const [initial] = useState(loadSettings);
  const [setup, setSetup] = useState<Setup>(initial.setup);
  const [texts, setTexts] = useState<Texts>(initial.texts);
  const [textError, setTextError] = useState("");
  const [targets, setTargets] = useState<Target[]>(initial.targets);
  const [devices, setDevices] = useState<Devices>({ cameras: [], microphones: [], screens: [], windows: [] });
  const [previewUrl, setPreviewUrl] = useState("");
  const [status, setStatus] = useState<Snapshot | null>(null);
  const [level, setLevel] = useState(-90);
  const [message, setMessage] = useState("");
  const [question, setQuestion] = useState<Question | null>(null);
  const [working, setWorking] = useState(false);
  const opened = useRef(false);

  const streaming = status?.streaming_secs != null;
  const recording = status?.recording_secs != null;
  const busy = streaming || recording;
  const busyRef = useRef(busy);
  busyRef.current = busy;

  /** Ejecuta una orden y muestra el error si falla. */
  const run = useCallback(async (action: () => Promise<unknown>) => {
    setWorking(true);
    setMessage("");
    try {
      await action();
    } catch (error) {
      setMessage(String(error));
    } finally {
      setWorking(false);
    }
  }, []);

  const open = (next: Setup) =>
    run(async () => {
      setPreviewUrl("");
      setStatus(null);
      setPreviewUrl(await api.openStudio(next));
    });

  useEffect(() => {
    const stats = listen<Snapshot>("engine:stats", (e) => setStatus(e.payload));
    const levels = listen<{ peak_db: number }>("audio:levels", (e) => setLevel(e.payload.peak_db));
    const closing = getCurrentWindow().onCloseRequested((event) => {
      if (!busyRef.current) return;
      event.preventDefault();
      setQuestion({
        title: t.confirmCloseTitle,
        body: t.confirmClose,
        accept: () => void getCurrentWindow().destroy(),
      });
    });
    if (!opened.current) {
      opened.current = true;
      void api.listDevices().then((found) => {
        setDevices(found);
        // Un monitor que ya no está no debe capturar otra zona del escritorio.
        const known = found.screens.some((s) => s.id === initial.setup.screen);
        const next = { ...initial.setup, screen: known ? initial.setup.screen : null };
        setSetup(next);
        void open(next);
      });
    }
    return () => {
      for (const unlisten of [stats, levels, closing]) void unlisten.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const safe = targets.map(({ key: _, ...rest }) => rest);
    localStorage.setItem(SETTINGS, JSON.stringify({ setup, texts, targets: safe }));
  }, [setup, texts, targets]);

  // Se aplican al abrir el estudio y con cada cambio.
  useEffect(() => {
    if (!previewUrl) return;
    api.setTexts(texts).then(
      () => setTextError(""),
      (error) => setTextError(String(error)),
    );
  }, [previewUrl, texts]);

  /** Las ventanas abren y cierran: la lista se pide de nuevo. */
  const refreshDevices = () =>
    run(async () => {
      const found = await api.listDevices();
      setDevices(found);
      const all = [...found.screens, ...found.windows];
      setSetup((current) => ({
        ...current,
        screen: all.some((s) => s.id === current.screen) ? current.screen : null,
      }));
    });

  const chooseLogo = () =>
    run(async () => {
      const path = await openDialog({
        multiple: false,
        directory: false,
        filters: [{ name: t.images, extensions: ["png", "jpg", "jpeg"] }],
      });
      if (path) setTexts((current) => ({ ...current, logo: path }));
    });

  const toggleMute = () => run(() => api.setAudio(!status?.muted));

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).closest("input, select, textarea");
      if (typing || question || e.ctrlKey || e.altKey || e.metaKey) return;
      if (["1", "2", "3", "4"].includes(e.key) && (e.key !== "4" || status?.screen)) void run(() => api.setScene(Number(e.key)));
      if (e.key.toLowerCase() === "m") void toggleMute();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const updateTarget = (index: number, change: Partial<Target>) =>
    setTargets((all) => all.map((x, i) => (i === index ? { ...x, ...change } : x)));

  const askStart = () => {
    const chosen = targets.filter((x) => x.enabled);
    setQuestion({
      title: t.confirmStartTitle,
      body: t.confirmStart(chosen.map((x) => x.name).join(" y ")),
      accept: () =>
        void run(() =>
          api.startStream(chosen.map(({ name, server, key }) => ({ name, server, key }))),
        ),
    });
  };

  const askStop = () =>
    setQuestion({
      title: t.confirmStopTitle,
      body: t.confirmStop,
      accept: () => void run(api.stopStream),
    });

  const warnings = [
    status?.error,
    textError || null,
    status?.muted ? t.muted : null,
    ...(status?.captures ?? [])
      .filter((c) => !c.live)
      .map((c) => t.captureDown(t.captureNames[c.name] ?? c.name)),
  ].filter(Boolean);

  const select = (
    label: string,
    value: string | null,
    options: Devices["cameras"],
    onChange: (value: string | null) => void,
    empty = t.testSource,
  ) => (
    <label>
      {label}
      <select value={value ?? ""} disabled={busy} onChange={(e) => onChange(e.target.value || null)}>
        <option value="">{empty}</option>
        {options.map((d) => (
          <option key={d.id} value={d.id}>
            {d.name}
          </option>
        ))}
      </select>
    </label>
  );

  return (
    <div className="app">
      <header>
        <strong>Kerygma Studio</strong>
        <div className="badges">
          {streaming && (
            <span className="badge live">
              ● {t.onAir} {clock(status!.streaming_secs!)}
            </span>
          )}
          {recording && (
            <span className="badge rec">
              ■ {t.recordingNow} {clock(status!.recording_secs!)}
            </span>
          )}
          {!busy && <span className="badge">{t.idle}</span>}
          <span className="fps">{status ? `${status.fps.toFixed(0)} fps` : ""}</span>
        </div>
      </header>

      <nav>
        <h2>{t.scenes}</h2>
        {t.sceneNames.map((name, i) => (
          <button
            key={name}
            className="scene"
            aria-pressed={status?.scene === i + 1}
            disabled={i === 3 && !status?.screen}
            title={i === 3 && !status?.screen ? t.screenSceneHint : undefined}
            onClick={() => run(() => api.setScene(i + 1))}
          >
            <kbd>{i + 1}</kbd> {name}
          </button>
        ))}
      </nav>

      <main>
        <div className={`screen ${streaming ? "is-live" : ""}`}>
          {previewUrl ? <img src={previewUrl} alt={t.preview} /> : <span>…</span>}
        </div>
        <div className="warnings" role="status">
          {warnings.map((w) => (
            <p key={w}>⚠ {w}</p>
          ))}
          {message && <p>{message}</p>}
        </div>
      </main>

      <aside>
        <h2>{t.destinations}</h2>
        {targets.map((target, i) => {
          const state = status?.destinations.find((d) => d.name === target.name);
          return (
            <fieldset key={target.name} disabled={streaming} aria-label={target.name}>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={target.enabled}
                    onChange={(e) => updateTarget(i, { enabled: e.target.checked })}
                  />
                  {target.name}
                </label>
              {target.enabled && (
                <>
                  <label>
                    {t.server}
                    <input
                      value={target.server}
                      onChange={(e) => updateTarget(i, { server: e.target.value })}
                    />
                  </label>
                  <label>
                    {t.key}
                    <input
                      type="password"
                      autoComplete="off"
                      value={target.key}
                      onChange={(e) => updateTarget(i, { key: e.target.value })}
                    />
                  </label>
                </>
              )}
              {state && (
                <p className="state">
                  {t.states[state.state] ?? state.state} · {state.dropped} {t.dropped}
                </p>
              )}
            </fieldset>
          );
        })}
        <p className="note">{t.keyNote}</p>

        <div className="actions">
          {streaming ? (
            <button className="big danger" disabled={working} onClick={askStop}>
              {t.stopStream}
            </button>
          ) : (
            <button
              className="big primary"
              disabled={working || !previewUrl || !targets.some((x) => x.enabled)}
              onClick={askStart}
            >
              {t.startStream}
            </button>
          )}
          <button
            className="big"
            disabled={working || !previewUrl}
            onClick={() =>
              run(async () => {
                if (recording) await api.stopRecording();
                else setMessage(t.saved(await api.startRecording()));
              })
            }
          >
            {recording ? t.stopRecording : t.startRecording}
          </button>
        </div>
      </aside>

      <footer>
        <section>
          <h2>{t.sources}</h2>
          <div className="fields">
            {select(t.camera, setup.camera, devices.cameras, (camera) =>
              setSetup({ ...setup, camera }),
            )}
            {select(t.microphone, setup.microphone, devices.microphones, (microphone) =>
              setSetup({ ...setup, microphone }),
            )}
            <label>
              {t.screen}
              <select
                value={setup.screen ?? ""}
                disabled={busy}
                onChange={(e) => setSetup({ ...setup, screen: e.target.value || null })}
              >
                <option value="">{t.noScreen}</option>
                {[
                  { label: t.monitors, options: devices.screens },
                  { label: t.windows, options: devices.windows },
                ].map((group) => (
                  <optgroup key={group.label} label={group.label}>
                    {group.options.map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </select>
            </label>
            <label>
              {t.encoder}
              <select
                value={setup.encoder}
                disabled={busy}
                onChange={(e) => setSetup({ ...setup, encoder: e.target.value })}
              >
                <option value="x264">x264 (CPU)</option>
                <option value="nvenc">NVIDIA</option>
                <option value="vaapi">VAAPI</option>
              </select>
            </label>
            <button disabled={busy || working} onClick={() => open(setup)}>
              {t.applyDevices}
            </button>
            <button disabled={busy || working} onClick={refreshDevices}>
              {t.refresh}
            </button>
          </div>
          {setup.screen && <p className="note">{t.screenNote}</p>}
          {busy && <p className="note">{t.devicesLocked}</p>}
        </section>
        <section className="texts">
          <h2>{t.texts}</h2>
          <label>
            {t.title}
            <input
              value={texts.title}
              maxLength={60}
              onChange={(e) => setTexts({ ...texts, title: e.target.value })}
            />
          </label>
          <div className="row">
            <label>
              {t.guest}
              <input
                value={texts.guest}
                maxLength={60}
                onChange={(e) => setTexts({ ...texts, guest: e.target.value })}
              />
            </label>
            <label className="check">
              <input
                type="checkbox"
                checked={texts.show_guest}
                onChange={(e) => setTexts({ ...texts, show_guest: e.target.checked })}
              />
              {t.showGuest}
            </label>
          </div>
          <label>
            {t.message}
            <textarea
              rows={2}
              value={texts.message}
              maxLength={280}
              onChange={(e) => setTexts({ ...texts, message: e.target.value })}
            />
          </label>
          <div className="row logo">
            <button onClick={chooseLogo}>{t.chooseLogo}</button>
            {texts.logo && (
              <button onClick={() => setTexts({ ...texts, logo: null })}>{t.removeLogo}</button>
            )}
            <span className="note">{texts.logo?.split(/[\\/]/).pop() ?? t.noLogo}</span>
          </div>
        </section>
        <section className="audio">
          <h2>{t.audio}</h2>
          <meter min={-60} max={0} low={-30} high={-6} optimum={-18} value={Math.max(level, -60)} />
          <span className="db">{level <= -60 ? "—" : `${level.toFixed(0)} dB`}</span>
          <button aria-pressed={status?.muted ?? false} onClick={toggleMute}>
            <kbd>M</kbd> {status?.muted ? t.unmute : t.mute}
          </button>
        </section>
      </footer>

      {question && (
        <div className="modal">
          <div role="alertdialog" aria-modal="true" aria-label={question.title}>
            <h2>{question.title}</h2>
            <p>{question.body}</p>
            <div className="row">
              <button autoFocus onClick={() => setQuestion(null)}>
                {t.cancel}
              </button>
              <button
                className="primary"
                onClick={() => {
                  setQuestion(null);
                  question.accept();
                }}
              >
                {t.confirm}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
