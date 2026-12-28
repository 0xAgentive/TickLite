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
  { id: "soft-bell", labelRu: "Мягкий колокольчик", labelEn: "Soft Bell" },
  { id: "marimba", labelRu: "Маримба", labelEn: "Marimba" },
  { id: "waterdrop", labelRu: "Капля воды", labelEn: "Waterdrop" },
  { id: "chime", labelRu: "Аккорд (Chime)", labelEn: "Chime" },
  { id: "crystal", labelRu: "Кристалл", labelEn: "Crystal" },
  { id: "pop", labelRu: "Щелчок (Pop)", labelEn: "Pop" },
  { id: "none", labelRu: "Без звука", labelEn: "None" },
];

export function formatRingtoneLabel(id: string | null | undefined, en: boolean): string {
  if (!id) return en ? "Classic Ping" : "Классический пинг";
  if (id.startsWith("custom:")) {
    const clean = id.slice(7).replace(/^custom_/, "");
    return en ? `Custom: ${clean}` : `Свой файл: ${clean}`;
  }
  const found = RINGTONE_OPTIONS.find((x) => x.id === id) ?? COMPLETION_SOUND_OPTIONS.find((x) => x.id === id);
  if (found) return en ? found.labelEn : found.labelRu;
  return id;
}

let sharedCtx: AudioContext | null = null;
let lastPlayedSig = "";
let lastPlayedAt = 0;
let scheduledUntil = 0;
let suspendTimer: ReturnType<typeof setTimeout> | undefined;
let suspendPromise: Promise<void> | null = null;
let unloadBound = false;

function scheduleIdleSuspend(durationSec: number) {
  const ac = sharedCtx;
  if (!ac) return;
  const targetEnd = ac.currentTime + Math.max(0.05, durationSec);
  if (targetEnd > scheduledUntil) {
    scheduledUntil = targetEnd;
  }
  clearTimeout(suspendTimer);
  const waitMs = Math.max(1500, Math.ceil((scheduledUntil - ac.currentTime) * 1000) + 1500);
  suspendTimer = setTimeout(() => {
    const cur = sharedCtx;
    if (!cur || cur.state !== "running") return;
    if (cur.currentTime + 0.05 < scheduledUntil) {
      scheduleIdleSuspend(scheduledUntil - cur.currentTime);
      return;
    }
    suspendPromise = cur
      .suspend()
      .catch(() => {})
      .finally(() => {
        suspendPromise = null;
      });
  }, waitMs);
}

function ctx(): AudioContext | null {
  if (typeof window === "undefined") return null;
  if (!unloadBound) {
    unloadBound = true;
    window.addEventListener("beforeunload", () => {
      clearTimeout(suspendTimer);
      if (sharedCtx) {
        void sharedCtx.close().catch(() => {});
        sharedCtx = null;
      }
    });
  }
  if (!sharedCtx) {
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (AudioCtx) {
      sharedCtx = new AudioCtx();
      scheduledUntil = 0;
    }
  }
  clearTimeout(suspendTimer);
  if (sharedCtx) {
    if (suspendPromise) {
      void suspendPromise.then(() => {
        if (sharedCtx?.state === "suspended") {
          void sharedCtx.resume().catch(() => {});
        }
      });
    } else if (sharedCtx.state === "suspended") {
      void sharedCtx.resume().catch(() => {});
    }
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
  scheduleIdleSuspend(delaySec + durationSec + 0.08);
}

const customBufCache = new Map<string, AudioBuffer>();

async function playCustomFile(soundId: string, volumePct: number): Promise<boolean> {
  try {
    const ac = ctx();
    if (!ac) return false;
    let buf = customBufCache.get(soundId);
    if (!buf) {
      const loaded = await api.readCustomRingtoneDataUrl(soundId);
      if (!loaded) return false;
      const res = await fetch(loaded);
      const ab = await res.arrayBuffer();
      buf = await ac.decodeAudioData(ab);
      if (customBufCache.size > 6) {
        const first = customBufCache.keys().next().value;
        if (first) customBufCache.delete(first);
      }
      customBufCache.set(soundId, buf);
    }
    clearTimeout(suspendTimer);
    if (suspendPromise) await suspendPromise;
    if (ac.state !== "running") {
      await ac.resume().catch(() => {});
    }
    const src = ac.createBufferSource();
    src.buffer = buf;
    const gain = ac.createGain();
    gain.gain.value = Math.min(1, Math.max(0, volumePct / 100));
    src.connect(gain);
    gain.connect(ac.destination);
    src.start(0);
    scheduleIdleSuspend((buf.duration || 2.0) + 0.15);
    return true;
  } catch (err) {
    console.warn("[sound] custom ringtone decode/play failed:", err);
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

export function playCompletionSound(kind: string, volumePct: number, enabled = true) {
  if (!enabled || !kind || kind === "mute" || kind === "none" || volumePct <= 0) return;
  if (kind.startsWith("custom:")) {
    playUnifiedTone(kind, volumePct);
    return;
  }
  const vol = Math.min(1, Math.max(0, volumePct / 100)) * 0.2;
  switch (kind) {
    case "soft-bell":
      playTone(587.33, 0.22, vol * 0.85, 0, "sine");
      playTone(880.0, 0.34, vol * 0.55, 0.06, "sine");
      playTone(1174.66, 0.38, vol * 0.22, 0.11, "sine");
      break;
    case "waterdrop": {
      const ac = ctx();
      if (!ac) return;
      const t0 = ac.currentTime;
      const osc = ac.createOscillator();
      const gain = ac.createGain();
      osc.type = "sine";
      osc.frequency.setValueAtTime(420, t0);
      osc.frequency.exponentialRampToValueAtTime(1080, t0 + 0.09);
      gain.gain.setValueAtTime(0.0001, t0);
      gain.gain.exponentialRampToValueAtTime(vol * 0.9, t0 + 0.012);
      gain.gain.exponentialRampToValueAtTime(0.0001, t0 + 0.18);
      osc.connect(gain);
      gain.connect(ac.destination);
      osc.start(t0);
      osc.stop(t0 + 0.2);
      scheduleIdleSuspend(0.28);
      break;
    }
    case "pop":
      playTone(620, 0.065, vol * 0.85, 0, "triangle");
      playTone(930, 0.09, vol * 0.55, 0.045, "sine");
      break;
    case "crystal":
    case "marimba":
    case "chime":
      playUnifiedTone(kind, volumePct);
      break;
    default:
      playTone(587.33, 0.22, vol * 0.85, 0, "sine");
      playTone(880.0, 0.34, vol * 0.55, 0.06, "sine");
      break;
  }
}

export function playPomoSound(kind: string, volumePct: number, dedupKey?: string) {
  playUnifiedTone(kind, volumePct, dedupKey);
}
