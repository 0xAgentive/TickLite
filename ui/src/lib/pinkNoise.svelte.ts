import { api, type FocusSnapshot } from "./api";

const AUDIO_SRC = "/audio/pink_noise.mp3";

/**
 * Pure Web Audio API pink-noise engine (no HTMLAudioElement).
 * Ensures WebView2 / Chromium NEVER registers a phantom Windows SMTC media session
 * ("Microsoft Edge: TickLite") in the Notification Center or MediaControlCard (BL-108).
 */
class PinkNoiseEngine {
  playing = $state(false);
  volume = $state(45);
  error = $state<string | null>(null);

  private ctx: AudioContext | null = null;
  private gain: GainNode | null = null;
  private buffer: AudioBuffer | null = null;
  private source: AudioBufferSourceNode | null = null;
  private loadPromise: Promise<AudioBuffer | null> | null = null;
  private manualOverride: "none" | "playing" | "paused" = "none";
  private pauseExternalOnPlay = false;
  private lastSig = "";
  private pauseTimer: ReturnType<typeof setTimeout> | undefined;
  private suspendPromise: Promise<void> | null = null;
  private playGen = 0;
  private unloadBound = false;

  private bindUnload() {
    if (this.unloadBound || typeof window === "undefined") return;
    this.unloadBound = true;
    window.addEventListener("beforeunload", () => {
      this.stopSourceNode();
      if (this.ctx) {
        void this.ctx.close().catch(() => {});
        this.ctx = null;
        this.gain = null;
      }
    });
  }

  private suspendContext() {
    const cur = this.ctx;
    if (cur && cur.state === "running") {
      this.suspendPromise = cur
        .suspend()
        .catch(() => {})
        .finally(() => {
          this.suspendPromise = null;
        });
    }
  }

  private ensureContext(): AudioContext | null {
    if (typeof window === "undefined") return null;
    this.bindUnload();
    if (!this.ctx) {
      const Ctor =
        window.AudioContext ??
        (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (!Ctor) return null;
      this.ctx = new Ctor();
      const g = this.ctx.createGain();
      g.gain.setValueAtTime(Math.max(0.0001, this.volume / 100), this.ctx.currentTime);
      g.connect(this.ctx.destination);
      this.gain = g;
    }
    return this.ctx;
  }

  private async ensureBuffer(ctx: AudioContext): Promise<AudioBuffer | null> {
    if (this.buffer) return this.buffer;
    if (this.loadPromise) return this.loadPromise;
    this.loadPromise = (async () => {
      try {
        const res = await fetch(AUDIO_SRC);
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        const raw = await res.arrayBuffer();
        const decoded = await ctx.decodeAudioData(raw);
        this.buffer = decoded;
        return decoded;
      } catch (e) {
        // Fallback: synthesize smooth procedural pink noise buffer (4s seamless loop)
        try {
          const sampleRate = ctx.sampleRate || 44100;
          const length = sampleRate * 4;
          const out = ctx.createBuffer(1, length, sampleRate);
          const data = out.getChannelData(0);
          let b0 = 0, b1 = 0, b2 = 0, b3 = 0, b4 = 0, b5 = 0, b6 = 0;
          for (let i = 0; i < length; i++) {
            const white = Math.random() * 2 - 1;
            b0 = 0.99886 * b0 + white * 0.0555179;
            b1 = 0.99332 * b1 + white * 0.0750759;
            b2 = 0.96900 * b2 + white * 0.1538520;
            b3 = 0.86650 * b3 + white * 0.3104856;
            b4 = 0.55000 * b4 + white * 0.5329522;
            b5 = -0.7616 * b5 - white * 0.0168980;
            data[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.04;
            b6 = white * 0.115926;
          }
          this.buffer = out;
          this.error = null;
          return out;
        } catch {
          this.error = e instanceof Error ? e.message : "Не удалось загрузить pink_noise.mp3";
          return null;
        }
      } finally {
        this.loadPromise = null;
      }
    })();
    return this.loadPromise;
  }

  private stopSourceNode() {
    if (this.source) {
      try {
        this.source.stop();
        this.source.disconnect();
      } catch (_err) {
        this.source = null;
      }
      this.source = null;
    }
  }

  private applyGain(targetRatio: number, rampMs = 280) {
    const clamped = Math.max(0.0001, Math.min(1, targetRatio));
    if (this.ctx && this.gain) {
      try {
        if (this.ctx.state === "suspended") {
          void this.ctx.resume().catch(() => {});
        }
        const now = this.ctx.currentTime;
        this.gain.gain.cancelScheduledValues(now);
        this.gain.gain.setValueAtTime(Math.max(0.0001, this.gain.gain.value), now);
        this.gain.gain.linearRampToValueAtTime(clamped, now + rampMs / 1000);
      } catch (err) {
        this.error = err instanceof Error ? err.message : "Audio gain update failed";
      }
    }
  }

  setVolume(vol: number) {
    const next = Math.max(0, Math.min(100, Math.round(vol)));
    this.volume = next;
    if (this.playing) {
      this.applyGain(next / 100, 120);
    }
  }

  async play(vol?: number, pauseExternal?: boolean) {
    if (typeof vol === "number") {
      this.volume = Math.max(0, Math.min(100, Math.round(vol)));
    }
    const shouldPauseExternal = pauseExternal ?? this.pauseExternalOnPlay;
    const gen = ++this.playGen;
    clearTimeout(this.pauseTimer);
    const ctx = this.ensureContext();
    if (!ctx || !this.gain) return;
    this.error = null;
    try {
      if (this.suspendPromise) {
        await this.suspendPromise;
      }
      if (gen !== this.playGen) return;
      if (ctx.state === "suspended") {
        await ctx.resume();
      }
      if (gen !== this.playGen) return;
      const buf = await this.ensureBuffer(ctx);
      if (gen !== this.playGen) return;
      if (!buf) {
        this.playing = false;
        this.suspendContext();
        return;
      }
      if (ctx.state !== "running") {
        await ctx.resume();
      }
      if (gen !== this.playGen) return;
      this.stopSourceNode();
      const src = ctx.createBufferSource();
      src.buffer = buf;
      src.loop = true;
      src.connect(this.gain);
      this.gain.gain.setValueAtTime(0.0001, ctx.currentTime);
      src.start(0);
      this.source = src;
      this.playing = true;
      this.applyGain(this.volume / 100, 320);
      if (shouldPauseExternal) {
        void api.pauseExternalMedia();
      }
    } catch (e) {
      if (gen === this.playGen) {
        this.error = e instanceof Error ? e.message : String(e);
        this.playing = false;
        this.suspendContext();
      }
    }
  }

  pause(fade = true) {
    this.playGen += 1;
    clearTimeout(this.pauseTimer);
    if (!this.source) {
      this.playing = false;
      this.suspendContext();
      return;
    }
    this.playing = false;
    const gen = this.playGen;
    if (fade && this.ctx && this.gain) {
      this.applyGain(0.0001, 240);
      this.pauseTimer = setTimeout(() => {
        if (gen === this.playGen && !this.playing) {
          this.stopSourceNode();
          this.suspendContext();
        }
      }, 260);
    } else {
      this.stopSourceNode();
      this.suspendContext();
    }
  }

  async toggleManual(vol?: number) {
    if (this.playing) {
      this.manualOverride = "paused";
      this.pause(true);
    } else {
      this.manualOverride = "playing";
      await this.play(vol);
    }
  }

  syncWithFocus(snap: FocusSnapshot | null) {
    if (!snap) return;
    const cfg = snap.config;
    this.pauseExternalOnPlay = Boolean(cfg.pause_external_media_on_noise);
    const vol = typeof cfg.pink_noise_volume === "number" ? cfg.pink_noise_volume : 45;
    if (vol !== this.volume) {
      this.setVolume(vol);
    }
    const sig = `${snap.phase}:${snap.running ? 1 : 0}:${cfg.pink_noise_auto ? 1 : 0}:${cfg.pink_noise_pause_on_break ?? true ? 1 : 0}`;
    if (sig === this.lastSig) return;
    const prevSig = this.lastSig;
    this.lastSig = sig;
    if (!prevSig) {
      if (cfg.pink_noise_auto && snap.running && (snap.phase === "focus" || snap.phase === "stopwatch")) {
        void this.play(vol);
      }
      return;
    }

    const isWorking = snap.running && (snap.phase === "focus" || snap.phase === "stopwatch");
    if (isWorking) {
      if (cfg.pink_noise_auto && this.manualOverride !== "paused" && !this.playing) {
        void this.play(vol);
      }
    } else {
      if (this.playing && (cfg.pink_noise_pause_on_break ?? true) && this.manualOverride !== "playing") {
        this.pause(true);
      }
      if (snap.phase === "idle") {
        this.manualOverride = "none";
      }
    }
  }
}

export const pinkNoise = new PinkNoiseEngine();
