import { api, type FocusSnapshot } from "./api";

const AUDIO_SRC = "/audio/pink_noise.mp3";

class PinkNoiseEngine {
  playing = $state(false);
  volume = $state(45);
  error = $state<string | null>(null);

  private audio: HTMLAudioElement | null = null;
  private ctx: AudioContext | null = null;
  private gain: GainNode | null = null;
  private sourceAttached = false;
  private manualOverride: "none" | "playing" | "paused" = "none";
  private pauseExternalOnPlay = false;
  private lastSig = "";
  private pauseTimer: ReturnType<typeof setTimeout> | undefined;

  private ensureAudio(): HTMLAudioElement | null {
    if (typeof window === "undefined" || typeof Audio === "undefined") return null;
    if (!this.audio) {
      const el = new Audio(AUDIO_SRC);
      el.loop = true;
      el.preload = "auto";
      el.volume = Math.max(0, Math.min(1, this.volume / 100));
      el.addEventListener("ended", () => {
        // Extra safety in case WebView ever ignores loop
        el.currentTime = 0;
        void el.play().catch(() => {});
      });
      el.addEventListener("error", () => {
        this.error = "Не удалось загрузить pink_noise.mp3";
        this.playing = false;
      });
      this.audio = el;
    }
    return this.audio;
  }

  private ensureGraph(el: HTMLAudioElement) {
    if (this.sourceAttached || typeof window === "undefined") return;
    const Ctor =
      window.AudioContext ??
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Ctor) return;
    try {
      const ctx = new Ctor();
      const src = ctx.createMediaElementSource(el);
      const gain = ctx.createGain();
      gain.gain.setValueAtTime(Math.max(0.0001, this.volume / 100), ctx.currentTime);
      src.connect(gain);
      gain.connect(ctx.destination);
      el.volume = 1;
      this.ctx = ctx;
      this.gain = gain;
      this.sourceAttached = true;
    } catch {
      // Fallback to direct HTMLAudioElement volume control
    }
  }

  private applyGain(targetRatio: number, rampMs = 280) {
    const clamped = Math.max(0, Math.min(1, targetRatio));
    if (this.ctx && this.gain) {
      try {
        if (this.ctx.state === "suspended") {
          void this.ctx.resume().catch(() => {});
        }
        const now = this.ctx.currentTime;
        this.gain.gain.cancelScheduledValues(now);
        this.gain.gain.setValueAtTime(this.gain.gain.value, now);
        this.gain.gain.linearRampToValueAtTime(clamped, now + rampMs / 1000);
        return;
      } catch {
        // fallback below
      }
    }
    if (this.audio) {
      this.audio.volume = clamped;
    }
  }

  setVolume(vol: number) {
    const next = Math.max(0, Math.min(100, Math.round(vol)));
    this.volume = next;
    if (this.playing) {
      this.applyGain(next / 100, 120);
    } else if (this.audio && !this.sourceAttached) {
      this.audio.volume = next / 100;
    }
  }

  async play(vol?: number, pauseExternal?: boolean) {
    if (typeof vol === "number") {
      this.volume = Math.max(0, Math.min(100, Math.round(vol)));
    }
    const shouldPauseExternal = pauseExternal ?? this.pauseExternalOnPlay;
    clearTimeout(this.pauseTimer);
    const el = this.ensureAudio();
    if (!el) return;
    this.ensureGraph(el);
    this.error = null;
    try {
      if (this.ctx && this.ctx.state === "suspended") {
        await this.ctx.resume();
      }
      if (this.gain && this.ctx) {
        this.gain.gain.setValueAtTime(0.001, this.ctx.currentTime);
      } else {
        el.volume = Math.max(0, Math.min(1, this.volume / 100));
      }
      await el.play();
      this.playing = true;
      this.applyGain(this.volume / 100, 350);
      if (shouldPauseExternal) {
        void api.pauseExternalMedia();
      }
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
      this.playing = false;
    }
  }

  pause(fade = true) {
    clearTimeout(this.pauseTimer);
    if (!this.audio) {
      this.playing = false;
      return;
    }
    this.playing = false;
    if (fade && this.ctx && this.gain) {
      this.applyGain(0, 260);
      this.pauseTimer = setTimeout(() => {
        if (!this.playing) {
          this.audio?.pause();
        }
      }, 280);
    } else {
      this.audio.pause();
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
      // Initial snapshot hydration: start automatically only if actively running focus with auto-enabled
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
