export type HapticKind = "complete" | "drag" | "swipe" | "pomo" | "tap";
export type HapticIntensity = "off" | "light" | "medium" | "strong";

interface TickLiteAndroidHapticBridge {
  haptic?: (kind: string, intensity: string) => void;
}

let cachedEnabled = true;
let cachedIntensity: HapticIntensity = "medium";

export function configureHaptics(enabled: boolean, intensity?: string | null) {
  cachedEnabled = enabled;
  if (intensity === "off" || intensity === "light" || intensity === "medium" || intensity === "strong") {
    cachedIntensity = intensity;
  }
}

export function triggerHaptic(kind: HapticKind = "tap", overrideIntensity?: HapticIntensity) {
  const intensity = overrideIntensity ?? (cachedEnabled ? cachedIntensity : "off");
  if (intensity === "off" || typeof window === "undefined") return;
  try {
    const bridge = (window as unknown as { TickLiteAndroid?: TickLiteAndroidHapticBridge }).TickLiteAndroid;
    if (bridge && typeof bridge.haptic === "function") {
      bridge.haptic(kind, intensity);
      return;
    }
    if (typeof navigator !== "undefined" && typeof navigator.vibrate === "function") {
      const base = kind === "complete" ? 20 : kind === "drag" ? 26 : kind === "pomo" ? 28 : 10;
      const mult = intensity === "light" ? 0.6 : intensity === "strong" ? 1.5 : 1;
      navigator.vibrate(Math.max(6, Math.round(base * mult)));
    }
  } catch (err) {
    console.debug("[haptics] unavailable:", err);
  }
}
