import type { AppPrefsDto } from "./api";

export interface ThemePresetMeta {
  id: AppPrefsDto["theme"];
  name: string;
  desc: string;
  bg: string;
  fg: string;
  accent: string;
  swatches: [string, string, string, string];
}

export const THEME_PRESETS: ThemePresetMeta[] = [
  {
    id: "obsidian-neon",
    name: "Antigravity Neon",
    desc: "Глубокий чёрный #070708, чистый #FFFFFF текст и неоново-фиолетовый акцент #8A04ED",
    bg: "#070708",
    fg: "#FFFFFF",
    accent: "#8A04ED",
    swatches: ["#070708", "#111116", "#1B1B24", "#8A04ED"],
  },
  {
    id: "plum",
    name: "Plum",
    desc: "Спокойный сливово-графитовый фон #1B191C с мягким лавандовым акцентом #9B7ED9",
    bg: "#1B191C",
    fg: "#E5E5EA",
    accent: "#9B7ED9",
    swatches: ["#372C57", "#211E29", "#1B191C", "#9B7ED9"],
  },
];

export const CURATED_ACCENTS: { hex: string; label: string }[] = [
  { hex: "#8A04ED", label: "Antigravity Neon" },
  { hex: "#9B7ED9", label: "Soft Lavender" },
  { hex: "#BC13FE", label: "Electric Violet" },
  { hex: "#6366F1", label: "Indigo" },
  { hex: "#10B981", label: "Emerald" },
  { hex: "#F59E0B", label: "Amber" },
  { hex: "#EC4899", label: "Magenta" },
  { hex: "#E11D48", label: "Crimson" },
];

export function normalizeHex(raw: string | null | undefined): string | null {
  if (!raw) return null;
  let clean = raw.trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{3}$/.test(clean)) {
    clean = clean
      .split("")
      .map((c) => c + c)
      .join("");
  }
  if (!/^[0-9a-fA-F]{6}$/.test(clean)) return null;
  return `#${clean.toUpperCase()}`;
}

export function isValidHex(raw: string): boolean {
  return normalizeHex(raw) !== null;
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace("#", "");
  const n = parseInt(clean, 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function rgbToHex(r: number, g: number, b: number): string {
  const cl = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return `#${[cl(r), cl(g), cl(b)].map((v) => v.toString(16).padStart(2, "0")).join("").toUpperCase()}`;
}

function mixHex(a: string, b: string, weightB: number): string {
  const [ar, ag, ab] = hexToRgb(a);
  const [br, bg, bb] = hexToRgb(b);
  const w = Math.max(0, Math.min(1, weightB));
  return rgbToHex(ar + (br - ar) * w, ag + (bg - ag) * w, ab + (bb - ab) * w);
}

function rgba(hex: string, alpha: number): string {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

const CUSTOM_CSS_KEYS = [
  "--bg-void",
  "--bg-rail",
  "--bg-canvas",
  "--bg-sidebar",
  "--bg-modal",
  "--bg-elevated",
  "--bg-card",
  "--bg-interactive",
  "--bg-overlay",
  "--bg-active",
  "--ink-primary",
  "--ink-secondary",
  "--ink-muted",
  "--accent",
  "--accent-rgb",
  "--accent-solid",
  "--accent-hover",
  "--accent-pressed",
  "--accent-soft",
  "--accent-border",
  "--accent-text",
  "--accent-btn-grad",
  "--accent-glow",
  "--accent-glow-sm",
  "--accent-glow-md",
  "--focus-ring",
  "--chart-l1",
  "--chart-l2",
  "--chart-l3",
  "--chart-l4",
  "--pill-date-bg",
  "--pill-date-fg",
  "--pill-date-border",
  "--pomo-focus-bg",
  "--pomo-focus-border",
  "--pomo-focus-fg",
  "--rail-ring-track",
  "--rail-ring-fill",
  "--rail-badge-bg",
  "--rail-badge-border",
  "--rail-badge-fg",
  "--due-color",
  "--btn-primary-bg",
  "--btn-primary-hover",
  "--btn-primary-border",
  "--btn-primary-fg",
  "--chk-done-bg",
  "--chk-done-border",
];

export function normalizeThemeId(raw: string | null | undefined): AppPrefsDto["theme"] {
  if (raw === "plum" || raw === "ticktick-plum") return "plum";
  return "obsidian-neon";
}

export function getPresetMeta(themeId: AppPrefsDto["theme"] | string): ThemePresetMeta {
  const norm = normalizeThemeId(themeId);
  return THEME_PRESETS.find((p) => p.id === norm) ?? THEME_PRESETS[0];
}

export function applyThemeVariables(prefs: AppPrefsDto) {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const theme = normalizeThemeId(prefs.theme);
  root.dataset.theme = theme;
  root.dataset.density = prefs.display_density ?? "compact";
  root.dataset.fontScale = prefs.font_scale ?? "normal";
  root.lang = prefs.language === "en" ? "en" : "ru";

  const fontChoice = prefs.ui_font ?? "default";
  const fontStack =
    fontChoice === "inter"
      ? '"Inter", "Segoe UI Variable", system-ui, -apple-system, sans-serif'
      : fontChoice === "google-sans"
        ? '"Google Sans", "Product Sans", "Inter", "Segoe UI Variable", system-ui, sans-serif'
        : fontChoice === "system"
          ? 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif'
          : '"Segoe UI Variable", "Segoe UI", "Inter", system-ui, -apple-system, sans-serif';
  root.style.setProperty("--font-sans", fontStack);

  const preset = getPresetMeta(theme);
  const cBg = normalizeHex(prefs.custom_background);
  const cFg = normalizeHex(prefs.custom_foreground);
  const cAcc = normalizeHex(prefs.custom_accent);

  // Clear previously applied inline overrides first so switching preset stays clean
  for (const k of CUSTOM_CSS_KEYS) {
    root.style.removeProperty(k);
  }

  const effBg = cBg ?? preset.bg;
  const effFg = cFg ?? preset.fg;
  const effAcc = cAcc ?? preset.accent;
  const effVoid = cBg ? mixHex(effBg, "#000000", 0.25) : theme === "plum" ? "#161419" : "#040405";
  const [bgr, bgg, bgb] = hexToRgb(effBg);
  const bgLum = (0.2126 * bgr + 0.7152 * bgg + 0.0722 * bgb) / 255;
  const isLightBar = bgLum > 0.55;

  if (cBg) {
    root.style.setProperty("--bg-canvas", effBg);
    root.style.setProperty("--bg-void", mixHex(effBg, "#000000", 0.25));
    root.style.setProperty("--bg-rail", effBg);
    root.style.setProperty("--bg-sidebar", mixHex(effBg, "#FFFFFF", 0.02));
    root.style.setProperty("--bg-modal", mixHex(effBg, "#FFFFFF", 0.032));
    root.style.setProperty("--bg-elevated", mixHex(effBg, "#FFFFFF", 0.045));
    root.style.setProperty("--bg-card", mixHex(effBg, "#FFFFFF", 0.062));
    root.style.setProperty("--bg-interactive", mixHex(effBg, "#FFFFFF", 0.088));
    root.style.setProperty("--bg-overlay", mixHex(effBg, "#FFFFFF", 0.056));
  }

  if (cFg) {
    root.style.setProperty("--ink-primary", effFg);
    root.style.setProperty("--ink-secondary", mixHex(effFg, effBg, 0.34));
    root.style.setProperty("--ink-muted", mixHex(effFg, effBg, 0.56));
  }

  if (cAcc) {
    const accentText = mixHex(effAcc, "#FFFFFF", 0.56);
    const elevatedBase = cBg ? mixHex(effBg, "#FFFFFF", 0.045) : theme === "plum" ? "#26242A" : "#111116";
    const btnBg = mixHex(elevatedBase, effAcc, 0.24);
    const btnHover = mixHex(elevatedBase, effAcc, 0.34);
    const btnPressed = mixHex(elevatedBase, effAcc, 0.18);
    const dueColor = theme === "plum" ? "#9C9BA8" : "#9E9EAB";
    const [ar, ag, ab] = hexToRgb(effAcc);
    root.style.setProperty("--accent", effAcc);
    root.style.setProperty("--accent-rgb", `${ar}, ${ag}, ${ab}`);
    root.style.setProperty("--accent-solid", btnBg);
    root.style.setProperty("--accent-hover", btnHover);
    root.style.setProperty("--accent-pressed", btnPressed);
    root.style.setProperty("--accent-soft", rgba(effAcc, 0.15));
    root.style.setProperty("--accent-border", rgba(accentText, 0.42));
    root.style.setProperty("--accent-text", accentText);
    root.style.setProperty("--accent-btn-grad", `linear-gradient(135deg, ${btnHover}, ${btnBg})`);
    root.style.setProperty("--accent-glow", `0 0 10px rgba(${ar}, ${ag}, ${ab}, 0.18)`);
    root.style.setProperty("--accent-glow-sm", `0 0 6px rgba(${ar}, ${ag}, ${ab}, 0.18)`);
    root.style.setProperty("--accent-glow-md", `0 0 12px rgba(${ar}, ${ag}, ${ab}, 0.22)`);
    root.style.setProperty("--bg-active", rgba(effAcc, 0.16));
    root.style.setProperty("--focus-ring", `0 0 0 2px ${rgba(effAcc, 0.34)}`);
    root.style.setProperty("--chart-l1", rgba(effAcc, 0.20));
    root.style.setProperty("--chart-l2", rgba(effAcc, 0.36));
    root.style.setProperty("--chart-l3", rgba(effAcc, 0.56));
    root.style.setProperty("--chart-l4", rgba(accentText, 0.78));
    root.style.setProperty("--pill-date-bg", rgba(effAcc, 0.14));
    root.style.setProperty("--pill-date-fg", accentText);
    root.style.setProperty("--pill-date-border", rgba(accentText, 0.38));
    root.style.setProperty("--pomo-focus-bg", rgba(effAcc, 0.15));
    root.style.setProperty("--pomo-focus-border", rgba(accentText, 0.42));
    root.style.setProperty("--pomo-focus-fg", effFg);
    root.style.setProperty("--rail-ring-track", rgba(accentText, 0.20));
    root.style.setProperty("--rail-ring-fill", accentText);
    root.style.setProperty("--rail-badge-bg", btnBg);
    root.style.setProperty("--rail-badge-border", rgba(accentText, 0.48));
    root.style.setProperty("--rail-badge-fg", accentText);
    root.style.setProperty("--due-color", dueColor);
    root.style.setProperty("--btn-primary-bg", btnBg);
    root.style.setProperty("--btn-primary-hover", btnHover);
    root.style.setProperty("--btn-primary-border", rgba(accentText, 0.48));
    root.style.setProperty("--btn-primary-fg", "#FFFFFF");
    root.style.setProperty("--chk-done-bg", "rgba(161, 161, 170, 0.16)");
    root.style.setProperty("--chk-done-border", "rgba(161, 161, 170, 0.42)");
  }

  try {
    (window as unknown as {
      TickLiteAndroid?: {
        setSystemBarColors?: (statusHex: string, navHex: string, isLight: boolean) => void;
      };
    }).TickLiteAndroid?.setSystemBarColors?.(effBg, effVoid, isLightBar);
  } catch {
    // ignore outside Android WebView
  }
}
