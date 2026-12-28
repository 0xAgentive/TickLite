import { splitTextWithLinks } from "./linkParser";

export function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function formatInlineMarkdown(raw: string): string {
  // BL-176: Replace inline `code` spans with unique sentinels FIRST so emphasis markers
  // (e.g. **обе открытые анкеты на `hh.ru`**) span cleanly across inline code tokens.
  const codeTokens: string[] = [];
  let markerBase = "\uE000TLCODE";
  while (raw.includes(markerBase)) {
    markerBase += "X";
  }
  const masked = raw.replace(/`([^`\n]+)`/g, (_all, codeText: string) => {
    const idx = codeTokens.length;
    codeTokens.push(`<code class="md-inline-code">${escapeHtml(codeText)}</code>`);
    return `${markerBase}${idx}\uE001`;
  });
  const rich = applyRichInline(masked);
  if (codeTokens.length === 0) return rich;
  const restoreRe = new RegExp(`${markerBase}(\\d+)\uE001`, "g");
  return rich.replace(restoreRe, (_all, idxStr: string) => codeTokens[Number(idxStr)] ?? "");
}

function applyRichInline(raw: string): string {
  // Split around markdown links & bare URLs/paths BEFORE applying emphasis markers so URLs containing `_` stay intact
  const segs = splitTextWithLinks(raw);
  return segs
    .map((seg) => {
      if (seg.kind !== "text") {
        const cls = seg.kind === "url" ? "md-ext-link" : "md-path-link";
        const icon = seg.kind === "url" ? "↗ " : "📁 ";
        const safeTarget = escapeHtml(seg.target);
        const copySvg = `<svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>`;
        return `<span class="md-link-with-copy"><a href="#" class="${cls}" data-link-kind="${seg.kind}" data-link-target="${safeTarget}" title="${safeTarget}">${icon}${escapeHtml(seg.label)}</a><button type="button" class="md-copy-link" data-copy-target="${safeTarget}" title="${safeTarget}" aria-label="Copy link">${copySvg}</button></span>`;
      }
      let h = escapeHtml(seg.text);
      h = h.replace(/==([^=\n]+)==/g, '<mark class="md-mark">$1</mark>');
      h = h.replace(/~~([^~\n]+)~~/g, "<del>$1</del>");
      h = h.replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>");
      h = h.replace(/(^|[\s(])__([^_\n]+)__([\s.,;:!?)]|$)/g, "$1<strong>$2</strong>$3");
      h = h.replace(/\*([^*\n]+)\*/g, "<em>$1</em>");
      h = h.replace(/(^|[\s(])_([^_\n]+)_([\s.,;:!?)]|$)/g, "$1<em>$2</em>$3");
      return h;
    })
    .join("");
}

function isTableSeparator(line: string): boolean {
  const t = line.trim();
  return /^\|?(\s*:?-+:?\s*\|)+\s*:?-+:?\s*\|?$/.test(t);
}

function splitTableRow(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, "")
    .replace(/\|$/, "")
    .split("|")
    .map((c) => c.trim());
}

/**
 * Obsidian-style Read Mode Markdown renderer (`BL-020`).
 * Strictly escapes HTML, leaves zero raw Markdown tokens, renders headings, lists,
 * interactive task checkboxes (`data-md-line`), quotes, fenced code, tables, and clickable links/paths (`BL-009`).
 */
export function renderMarkdownReadHtml(src: string | null | undefined): string {
  const text = (src ?? "").replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  if (!text.trim()) {
    return '<p class="md-empty">Описание отсутствует. Нажмите «Редактировать» или дважды кликните…</p>';
  }

  const lines = text.split("\n");
  const out: string[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i += 1;
      continue;
    }

    // Fenced code / text block ``` -> structured collapsible card with Copy & line-wrap (BL-176)
    if (trimmed.startsWith("```")) {
      const langRaw = trimmed.slice(3).trim();
      const langLow = langRaw.toLowerCase();
      const displayLang =
        !langRaw || langLow === "text" || langLow === "txt" || langLow === "plain"
          ? "Text"
          : langRaw;
      const isProseWrap =
        !langRaw || langLow === "text" || langLow === "txt" || langLow === "plain" || langLow === "md" || langLow === "markdown";
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) i += 1;
      const safeCode = escapeHtml(codeLines.join("\n"));
      const copySvg = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>`;
      const chevSvg = `<svg class="md-code-chev" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>`;
      const codeIconSvg = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m16 18 6-6-6-6"/><path d="m8 6-6 6 6 6"/></svg>`;
      out.push(
        `<div class="md-code-card${isProseWrap ? " is-wrap" : ""}">` +
          `<div class="md-code-hdr">` +
            `<span class="md-code-lang-pill">${codeIconSvg}<span>${escapeHtml(displayLang)}</span></span>` +
            `<div class="md-code-actions">` +
              `<button type="button" class="md-code-btn md-code-copy" title="Copy" aria-label="Copy">${copySvg}<span class="md-code-copy-lbl">Copy</span></button>` +
              `<button type="button" class="md-code-btn md-code-toggle" aria-expanded="true" title="Collapse / Expand" aria-label="Collapse / Expand">${chevSvg}</button>` +
            `</div>` +
          `</div>` +
          `<pre class="md-pre md-code-body"><code>${safeCode}</code></pre>` +
        `</div>`,
      );
      continue;
    }

    // Horizontal rule
    if (/^(---|\*\*\*|___)\s*$/.test(trimmed)) {
      out.push('<hr class="md-hr" />');
      i += 1;
      continue;
    }

    // Heading h1..h6
    const hMatch = line.match(/^\s{0,3}(#{1,6})\s+(.+)$/);
    if (hMatch) {
      const lvl = Math.min(6, hMatch[1].length);
      out.push(`<h${lvl} class="md-h md-h${lvl}">${formatInlineMarkdown(hMatch[2].trim())}</h${lvl}>`);
      i += 1;
      continue;
    }

    // Blockquote
    if (trimmed.startsWith(">")) {
      const qLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith(">")) {
        qLines.push(lines[i].trim().replace(/^>\s?/, ""));
        i += 1;
      }
      out.push(`<blockquote class="md-quote">${qLines.map(formatInlineMarkdown).join("<br/>")}</blockquote>`);
      continue;
    }

    // GFM Table
    if (trimmed.includes("|") && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      const headers = splitTableRow(line);
      i += 2;
      const bodyRows: string[][] = [];
      while (i < lines.length && lines[i].trim().includes("|") && lines[i].trim() !== "") {
        bodyRows.push(splitTableRow(lines[i]));
        i += 1;
      }
      const ths = headers.map((h) => `<th>${formatInlineMarkdown(h)}</th>`).join("");
      const trs = bodyRows
        .map(
          (row) =>
            `<tr>${headers.map((_, idx) => `<td>${formatInlineMarkdown(row[idx] ?? "")}</td>`).join("")}</tr>`,
        )
        .join("");
      out.push(`<div class="md-table-wrap"><table class="md-table"><thead><tr>${ths}</tr></thead><tbody>${trs}</tbody></table></div>`);
      continue;
    }

    // Bullet / task list (`- `, `* `, `+ `, `- [ ] `, `- [x] `)
    const ulMatch = line.match(/^(\s*)[-*+]\s+(.*)$/);
    if (ulMatch) {
      const items: string[] = [];
      while (i < lines.length) {
        const m = lines[i].match(/^(\s*)[-*+]\s+(.*)$/);
        if (!m) break;
        const spaces = m[1].replace(/\t/g, "  ").length;
        const depth = Math.min(6, Math.floor(spaces / 2));
        const indentAttr = depth > 0 ? ` style="margin-left:${depth * 18}px"` : "";
        const rawItem = m[2];
        const chk = rawItem.match(/^\[( |x|X)\]\s+(.*)$/);
        if (chk) {
          const checked = chk[1].toLowerCase() === "x";
          items.push(
            `<li class="md-task-li"${indentAttr}><label class="md-task-lbl"><input type="checkbox" class="md-task-chk" data-md-line="${i}" ${checked ? "checked" : ""} /><span class="${checked ? "done" : ""}">${formatInlineMarkdown(chk[2])}</span></label></li>`,
          );
        } else {
          items.push(`<li${indentAttr}>${formatInlineMarkdown(rawItem)}</li>`);
        }
        i += 1;
      }
      out.push(`<ul class="md-ul">${items.join("")}</ul>`);
      continue;
    }

    // Ordered list (`1. `, `2) `)
    const olMatch = line.match(/^(\s*)\d+[.)]\s+(.*)$/);
    if (olMatch) {
      const items: string[] = [];
      while (i < lines.length) {
        const m = lines[i].match(/^(\s*)\d+[.)]\s+(.*)$/);
        if (!m) break;
        const spaces = m[1].replace(/\t/g, "  ").length;
        const depth = Math.min(6, Math.floor(spaces / 2));
        const indentAttr = depth > 0 ? ` style="margin-left:${depth * 18}px"` : "";
        items.push(`<li${indentAttr}>${formatInlineMarkdown(m[2])}</li>`);
        i += 1;
      }
      out.push(`<ol class="md-ol">${items.join("")}</ol>`);
      continue;
    }

    // Paragraph (consume consecutive non-block lines)
    const pLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() !== "" &&
      !lines[i].trim().startsWith("```") &&
      !lines[i].trim().startsWith(">") &&
      !/^\s{0,3}#{1,6}\s+/.test(lines[i]) &&
      !/^\s*[-*+]\s+/.test(lines[i]) &&
      !/^\s*\d+[.)]\s+/.test(lines[i]) &&
      !/^(---|\*\*\*|___)\s*$/.test(lines[i].trim())
    ) {
      pLines.push(lines[i]);
      i += 1;
    }
    out.push(`<p class="md-p">${pLines.map(formatInlineMarkdown).join("<br/>")}</p>`);
  }

  return out.join("\n");
}

export function toggleCheckboxOnLine(markdown: string, lineIndex: number): string {
  const normalized = markdown.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  const lines = normalized.split("\n");
  if (lineIndex < 0 || lineIndex >= lines.length) return markdown;
  lines[lineIndex] = lines[lineIndex].replace(
    /^(\s*[-*+]\s+)\[( |x|X)\](\s+)/,
    (_all, pre, mark, post) => `${pre}[${mark === " " ? "x" : " "}]${post}`,
  );
  return lines.join("\n");
}
