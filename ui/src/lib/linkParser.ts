import { api } from "./api";
import { platform } from "./platform.svelte";
import { store } from "./store.svelte";

export type ParsedLinkKind = "url" | "path";

export interface ParsedLinkSegment {
  kind: "text" | ParsedLinkKind;
  text: string;
  target: string;
  label: string;
}

export interface ParsedLinkChip {
  kind: ParsedLinkKind;
  target: string;
  label: string;
}

// Unquoted Windows paths support spaces and Cyrillic segments (e.g. C:\Users\Alex\Drive\Projects\Q4 Report\Brief_01)
// stopping cleanly before newlines, double spaces, URLs, or closing delimiters.
const COMBINED_LINK_RE =
  /\[([^\]\n]{1,160})\]\((https?:\/\/[^\s)<>"]+)\)|"(?:([A-Za-z]:\\[^"\r\n]+|\\\\[^\\\/\r\n"\s]+\\[^"\r\n]+))"|(https?:\/\/[^\s<>"'`\])]+)|((?:[A-Za-z]:\\|\\\\[A-Za-z0-9._-]+\\)(?:(?!(?:https?:\/\/|\s{2,}|[\r\n<>|"*?()\]"']))[^\r\n])+)/g;

function trimTrailingPunct(s: string, kind: ParsedLinkKind): string {
  let out = s.trimEnd();
  while (out.length > 0) {
    const last = out[out.length - 1];
    if (last === "." || last === "," || last === ";" || last === "!" || last === "?" || last === " ") {
      out = out.slice(0, -1);
    } else if (last === ")" && kind === "url") {
      const opens = (out.match(/\(/g) ?? []).length;
      const closes = (out.match(/\)/g) ?? []).length;
      if (closes > opens) out = out.slice(0, -1);
      else break;
    } else {
      break;
    }
  }
  if (kind === "path" && out.length > 3) {
    out = out.replace(/[\\\s]+$/, "");
  }
  return out;
}

export function splitTextWithLinks(input: string): ParsedLinkSegment[] {
  if (!input) return [];
  const out: ParsedLinkSegment[] = [];
  let lastIdx = 0;
  COMBINED_LINK_RE.lastIndex = 0;
  let m: RegExpExecArray | null;

  while ((m = COMBINED_LINK_RE.exec(input)) !== null) {
    if (m.index > lastIdx) {
      out.push({
        kind: "text",
        text: input.slice(lastIdx, m.index),
        target: "",
        label: "",
      });
    }
    if (m[1] && m[2]) {
      const target = trimTrailingPunct(m[2], "url");
      out.push({ kind: "url", text: m[0], target, label: m[1].trim() || target });
    } else if (m[3]) {
      const target = m[3].trim();
      out.push({ kind: "path", text: m[0], target, label: shortenPathLabel(target) });
    } else if (m[4]) {
      const target = trimTrailingPunct(m[4], "url");
      const tailLen = m[4].length - target.length;
      out.push({ kind: "url", text: target, target, label: shortenUrlLabel(target) });
      if (tailLen > 0) {
        out.push({
          kind: "text",
          text: m[4].slice(target.length),
          target: "",
          label: "",
        });
      }
    } else if (m[5]) {
      const target = trimTrailingPunct(m[5], "path");
      const tailLen = m[5].length - target.length;
      out.push({ kind: "path", text: target, target, label: shortenPathLabel(target) });
      if (tailLen > 0) {
        out.push({
          kind: "text",
          text: m[5].slice(target.length),
          target: "",
          label: "",
        });
      }
    }
    lastIdx = m.index + m[0].length;
  }

  if (lastIdx < input.length) {
    out.push({
      kind: "text",
      text: input.slice(lastIdx),
      target: "",
      label: "",
    });
  }
  return out;
}

export function extractUniqueLinks(input: string): ParsedLinkChip[] {
  const seen = new Set<string>();
  const chips: ParsedLinkChip[] = [];
  for (const seg of splitTextWithLinks(input)) {
    if (seg.kind === "text") continue;
    const key = `${seg.kind}:${seg.target}`;
    if (!seen.has(key)) {
      seen.add(key);
      chips.push({ kind: seg.kind, target: seg.target, label: seg.label });
    }
  }
  return chips;
}

function shortenUrlLabel(url: string): string {
  try {
    const u = new URL(url);
    const p = u.pathname && u.pathname !== "/" ? u.pathname : "";
    const joined = `${u.hostname}${p}`;
    return joined.length > 42 ? `${joined.slice(0, 39)}...` : joined;
  } catch {
    return url.length > 42 ? `${url.slice(0, 39)}...` : url;
  }
}

function shortenPathLabel(p: string): string {
  const cleaned = p.trim().replace(/[\\\s]+$/, "");
  if (cleaned.length <= 48) return cleaned || p.trim();
  const parts = cleaned
    .split(/\\+/)
    .map((x) => x.trim())
    .filter(Boolean);
  if (parts.length <= 3) return cleaned;
  if (parts.length === 4) return `${parts[0]}\\${parts[1]}\\...\\${parts[3]}`;
  return `${parts[0]}\\${parts[1]}\\...\\${parts[parts.length - 2]}\\${parts[parts.length - 1]}`;
}

export async function openParsedTarget(kind: ParsedLinkKind, target: string) {
  try {
    if (kind === "url") {
      await api.openExternalUrl(target);
    } else if (platform.caps.is_mobile) {
      await navigator.clipboard?.writeText(target);
      const isEn = typeof document !== "undefined" && document.documentElement.lang === "en";
      store.showToast(isEn ? `Path copied: ${shortenPathLabel(target)}` : `Путь скопирован: ${shortenPathLabel(target)}`);
    } else {
      await api.openLocalPath(target);
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    const isEn = typeof document !== "undefined" && document.documentElement.lang === "en";
    store.showToast(msg || (isEn ? "Failed to open link" : "Не удалось открыть ссылку"));
  }
}
