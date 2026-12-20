// Zero-dependency Web Audio synthesizer + custom audio file playback for Desktop/Mobile alerts
import { api } from "./api";

export interface RingtoneOption {
  id: string;
  labelRu: string;
  labelEn: string;
}

export const RINGTONE_OPTIONS: RingtoneOption[] = [
  { id: "default", labelRu: "Классический пинг", labelEn: "Classic Ping" },
  { id: "chime", labelRu: "Аккорд (Chime)", labelEn: "Chime Chord" },
  { id: "bell", labelRu: "Колокольчик", labelEn: "Bell" },
  { id: "soft", labelRu: "Мягкий тон", labelEn: "Soft Tone" },
  { id: "digital", labelRu: "Цифровой сигнал", labelEn: "Digital Beep" },
  { id: "marimba", labelRu: "Маримба", labelEn: "Marimba" },
  { id: "crystal", labelRu: "Кристалл", labelEn: "Crystal" },
  { id: "zen", labelRu: "Дзен-гонг", labelEn: "Zen Bowl" },
  { id: "mute", labelRu: "Без звука", labelEn: "Mute" },
];

export const COMPLETION_SOUND_OPTIONS: RingtoneOption[] = [
  { id: "chime", labelRu: "Звон", labelEn: "Chime" },
  { id: "pop", labelRu: "Щелчок", labelEn: "Pop" },
  { id: "crystal", labelRu: "Кристалл", labelEn: "Crystal" },
  { id: "marimba", labelRu: "Маримба", labelEn: "Marimba" },
  { id: "mute", labelRu: "Без звука", labelEn: "Mute" },
];

export function formatRingtoneLabel(id: string | null | undefined, en: boolean): string {
  if (!id) return en ? "Classic Ping" : "Классический пинг";
  if (id.startsWith("custom:")) {
    const clean = id.slice(7).replace(/^custom_/, "");
    return en ? `Custom: ${clean}` : `Свой файл: ${clean}`;
  }
  const found = RINGTONE_OPTIONS.find((x) => x.id === id);
  if (found) return en ? found.labelEn : found.labelRu;
  return id;
}

let sharedCtx: AudioContext | null = null;
let lastPlayedSig = "";
let lastPlayedAt = 0;

function ctx(): AudioContext | null {
  if (typeof window === "undefined") return null;
  if (!sharedCtx) {
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (AudioCtx) {
      sharedCtx = new AudioCtx();
    }
  }
  if (sharedCtx?.state === "suspended") {
    sharedCtx.resume().catch(() => {});
  }
  return sharedCtx;
}

function playTone(freq: number, durationSec: number, gainPeak: number, delaySec = 0, type: OscillatorType = "sine") {
  const ac = ctx();
  if (!ac || gainPeak <= 0.001) return;
  const t0 = ac.currentTime + delaySec;
  const osc = ac.createOscillator();
  const gain = ac.createGain();
  osc.type = type;
  osc.frequency.setValueAtTime(freq, t0);
  gain.gain.setValueAtTime(0.0001, t0);
  gain.gain.exponentialRampToValueAtTime(gainPeak, t0 + 0.015);
  gain.gain.exponentialRampToValueAtTime(0.0001, t0 + durationSec);
  osc.connect(gain);
  gain.connect(ac.destination);
  osc.start(t0);
  osc.stop(t0 + durationSec + 0.02);
}

const customUrlCache = new Map<string, string>();

async function playCustomFile(soundId: string, volumePct: number): Promise<boolean> {
  try {
    let url = customUrlCache.get(soundId);
    if (!url) {
      const loaded = await api.readCustomRingtoneDataUrl(soundId);
      if (!loaded) return false;
      url = loaded;
      if (customUrlCache.size > 6) {
        const first = customUrlCache.keys().next().value;
        if (first) customUrlCache.delete(first);
      }
      customUrlCache.set(soundId, url);
    }
    const audio = new Audio(url);
    audio.volume = Math.min(1, Math.max(0, volumePct / 100));
    await audio.play();
    return true;
  } catch {
    return false;
  }
}

export function playUnifiedTone(kind: string, volumePct: number, dedupKey?: string) {
  if (!kind || kind === "mute" || volumePct <= 0) return;
  if (dedupKey) {
    const now = Date.now();
    if (dedupKey === lastPlayedSig && now - lastPlayedAt < 1200) {
      return;
    }
    lastPlayedSig = dedupKey;
    lastPlayedAt = now;
  }
  if (kind.startsWith("custom:")) {
    void playCustomFile(kind, volumePct).then((ok) => {
      if (!ok) playSynthTone("chime", volumePct);
    });
    return;
  }
  playSynthTone(kind, volumePct);
}

function playSynthTone(kind: string, volumePct: number) {
  const vol = Math.min(1, Math.max(0, volumePct / 100)) * 0.24;
  switch (kind) {
    case "chime":
      playTone(523.25, 0.14, vol, 0);
      playTone(659.25, 0.16, vol * 0.9, 0.11);
      playTone(783.99, 0.3, vol * 0.85, 0.22);
      break;
    case "bell":
      playTone(784.0, 0.28, vol, 0);
      playTone(1046.5, 0.36, vol * 0.9, 0.14);
      break;
    case "soft":
      playTone(440.0, 0.22, vol * 0.75, 0, "triangle");
      playTone(554.37, 0.3, vol * 0.7, 0.14, "triangle");
      break;
    case "digital":
      playTone(880.0, 0.09, vol * 0.72, 0, "square");
      playTone(880.0, 0.09, vol * 0.72, 0.13, "square");
      playTone(1174.66, 0.18, vol * 0.78, 0.26, "square");
      break;
    case "marimba":
      playTone(392.0, 0.12, vol, 0, "triangle");
      playTone(493.88, 0.12, vol * 0.95, 0.08, "triangle");
      playTone(587.33, 0.18, vol * 0.9, 0.16, "triangle");
      playTone(783.99, 0.24, vol * 0.8, 0.24, "sine");
      break;
    case "crystal":
      playTone(1046.5, 0.22, vol * 0.7, 0, "sine");
      playTone(1318.5, 0.26, vol * 0.65, 0.09, "sine");
      playTone(1567.98, 0.38, vol * 0.55, 0.18, "sine");
      break;
    case "zen":
      playTone(220.0, 0.9, vol * 0.95, 0, "sine");
      playTone(440.0, 0.75, vol * 0.35, 0.02, "sine");
      playTone(659.25, 0.5, vol * 0.18, 0.04, "sine");
      break;
    default:
      playTone(659.25, 0.14, vol, 0);
      playTone(987.77, 0.24, vol * 0.9, 0.10);
      break;
  }
}

export function playNotificationRingtone(kind: string, volumePct: number, dedupKey?: string) {
  playUnifiedTone(kind, volumePct, dedupKey);
}

export function playCompletionSound(kind: string, volumePct: number) {
  if (!kind || kind === "mute" || volumePct <= 0) return;
  if (kind.startsWith("custom:") || kind === "crystal" || kind === "marimba") {
    playUnifiedTone(kind, volumePct);
    return;
  }
  const vol = Math.min(1, Math.max(0, volumePct / 100)) * 0.18;
  if (kind === "pop") {
    playTone(720, 0.07, vol, 0, "triangle");
  } else {
    playTone(523.25, 0.1, vol, 0);
    playTone(783.99, 0.18, vol * 0.85, 0.07);
  }
}

export function playPomoSound(kind: string, volumePct: number, dedupKey?: string) {
  playUnifiedTone(kind, volumePct, dedupKey);
}
