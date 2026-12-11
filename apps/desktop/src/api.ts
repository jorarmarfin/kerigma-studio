/** Contratos con el backend Rust. */
import { invoke } from "@tauri-apps/api/core";

export type Device = { id: string; name: string };
export type Devices = { cameras: Device[]; microphones: Device[]; screens: Device[]; windows: Device[] };
export type Setup = {
  camera: string | null;
  microphone: string | null;
  encoder: string;
  screen: string | null;
};
export type Texts = {
  title: string;
  guest: string;
  show_guest: boolean;
  message: string;
  logo: string | null;
};
export type Destination = { name: string; server: string; key: string };
export type OutputView = { name: string; state: string; dropped: number; reconnects: number };
export type Snapshot = {
  session: number;
  timestamp_ms: number;
  scene: number;
  screen: boolean;
  muted: boolean;
  fps: number;
  recording_secs: number | null;
  streaming_secs: number | null;
  captures: { name: string; live: boolean; restarts: number }[];
  destinations: OutputView[];
  recording: OutputView | null;
  error: string | null;
};

export const api = {
  listDevices: () => invoke<Devices>("list_devices"),
  openStudio: (setup: Setup) => invoke<string>("open_studio", { setup }),
  setScene: (scene: number) => invoke<void>("set_scene", { scene }),
  setTexts: (texts: Texts) => invoke<void>("set_texts", { texts }),
  setAudio: (muted: boolean) => invoke<void>("set_audio", { muted }),
  startRecording: () => invoke<string>("start_recording"),
  stopRecording: () => invoke<void>("stop_recording"),
  startStream: (destinations: Destination[]) => invoke<void>("start_stream", { destinations }),
  stopStream: () => invoke<void>("stop_stream"),
};
