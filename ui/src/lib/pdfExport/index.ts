export type PdfThemeId = "light" | "studio" | "dark" | "note";

export interface PdfExportOptions {
  theme: PdfThemeId;
  includeMetadata?: boolean;
  pageSize?: "A4" | "Letter";
  orientation?: "portrait" | "landscape";
  language?: "ru" | "en";
  timeZone?: string;
}

export interface PdfNoteInput {
  title: string;
  content: string;
  listName?: string;
  tags?: string[];
  checklist?: Array<{ title: string; completed: boolean }>;
  subtasks?: Array<{ title: string; status: string; dueAt?: string; priority?: string }>;
  dueAt?: string;
  priority?: string;
  kind?: string;
  createdAt?: string;
  updatedAt?: string;
}

export interface PdfExportResult {
  bytes: Uint8Array;
  pageCount: number;
  warnings: string[];
  missingCodePointCount: number;
}

let loadCorePromise: Promise<any> | null = null;

async function loadPdfCore(): Promise<any> {
  if (loadCorePromise) return loadCorePromise;
  loadCorePromise = (async () => {
    const g = globalThis as any;
    const unwrap = (m: any) => (m && typeof m === "object" && "default" in m && m.default ? m.default : m);
    // Load strictly in topological order and populate `globalThis.DocPdf*` from Vite CJS `.default`
    // exports so browser/WebView ESM bundles never rely on Node `require()` or UMD `else` branches.
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfFontVectors = g.DocPdfFontVectors ?? unwrap(await import("./core/pdf-font-vectors.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfBranding = g.DocPdfBranding ?? unwrap(await import("./core/branding.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfDocumentThemes = g.DocPdfDocumentThemes ?? unwrap(await import("./core/document-themes.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfContentFidelity = g.DocPdfContentFidelity ?? unwrap(await import("./core/content-fidelity.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfFormat = g.DocPdfFormat ?? unwrap(await import("./core/format.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfFidelityMarkdown = g.DocPdfFidelityMarkdown ?? unwrap(await import("./core/fidelity-markdown.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfDocumentModel = g.DocPdfDocumentModel ?? unwrap(await import("./core/document-model.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfDocumentPresentation = g.DocPdfDocumentPresentation ?? unwrap(await import("./core/document-presentation.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfCodeHighlight = g.DocPdfCodeHighlight ?? unwrap(await import("./core/code-highlight.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfCodeLineFragments = g.DocPdfCodeLineFragments ?? unwrap(await import("./core/code-line-fragments.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfOpenTypeFont = g.DocPdfOpenTypeFont ?? unwrap(await import("./core/pdf-opentype-font.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfPdfCompositeFont = g.DocPdfPdfCompositeFont ?? unwrap(await import("./core/pdf-composite-font.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    g.DocPdfPdfPaginationGate = g.DocPdfPdfPaginationGate ?? unwrap(await import("./core/pdf-pagination-gate.js"));
    // @ts-expect-error untyped pure-JS PDF core module
    const textPdfMod = unwrap(await import("./core/text-pdf.js"));
    const api = textPdfMod?.buildTextPdf ? textPdfMod : g.DocPdfTextPdf;
    if (!api || !api.buildTextPdf) {
      throw new Error("PDF engine failed to initialize");
    }
    if (!g.DocPdfTextPdf) {
      g.DocPdfTextPdf = api;
    }
    return api;
  })();
  return loadCorePromise;
}

function formatShortDate(raw: string | undefined, timeZone: string): string {
  if (!raw) return "";
  const d = new Date(raw);
  if (!Number.isFinite(d.getTime())) return "";
  try {
    const parts = new Intl.DateTimeFormat("en-CA", {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
    }).formatToParts(d);
    const p = Object.fromEntries(parts.map((i) => [i.type, i.value]));
    return `${p.year}-${p.month}-${p.day}`;
  } catch {
    return d.toISOString().slice(0, 10);
  }
}

function formatPriorityLabel(priority: string | undefined, lang: "ru" | "en"): string {
  if (!priority || priority === "none") return "";
  if (lang === "ru") {
    if (priority === "high") return "Высокий";
    if (priority === "medium") return "Средний";
    if (priority === "low") return "Низкий";
    return "";
  }
  if (priority === "high") return "High";
  if (priority === "medium") return "Medium";
  if (priority === "low") return "Low";
  return "";
}

function buildMarkdownWithChecklist(note: PdfNoteInput, lang: "ru" | "en", timeZone: string): string {
  const parts: string[] = [];
  const body = String(note.content || "").trim();
  const hasChecklist = Boolean(note.checklist && note.checklist.length > 0);
  const hasSubtasks = Boolean(note.subtasks && note.subtasks.length > 0);

  if (body) {
    if (hasChecklist || hasSubtasks) {
      parts.push(`## ${lang === "ru" ? "Описание" : "Notes"}\n\n${body}`);
    } else {
      parts.push(body);
    }
  }
  if (hasChecklist) {
    if (parts.length > 0) parts.push("---");
    const list = note.checklist!;
    const doneCount = list.filter((c) => c.completed).length;
    const lines = list.map(
      (c) => `${c.completed ? "☑" : "☐"} ${String(c.title || "").trim()}`
    );
    const head = lang === "ru" ? `Чек-лист (${doneCount}/${list.length})` : `Checklist (${doneCount}/${list.length})`;
    parts.push(`## ${head}\n\n${lines.join("\n\n")}`);
  }
  if (hasSubtasks) {
    if (parts.length > 0) parts.push("---");
    const subs = note.subtasks!;
    const doneCount = subs.filter((s) => s.status === "completed").length;
    const lines = subs.map((s) => {
      const done = s.status === "completed";
      const due = formatShortDate(s.dueAt, timeZone);
      const prio = formatPriorityLabel(s.priority, lang);
      const meta = [due, prio].filter(Boolean).join(" · ");
      return `${done ? "☑" : "☐"} ${String(s.title || "").trim()}${meta ? ` (${meta})` : ""}`;
    });
    const head = lang === "ru" ? `Подзадачи (${doneCount}/${subs.length})` : `Subtasks (${doneCount}/${subs.length})`;
    parts.push(`## ${head}\n\n${lines.join("\n\n")}`);
  }
  return parts.join("\n\n").trim() || " ";
}

function buildHeaderFields(note: PdfNoteInput, lang: "ru" | "en", timeZone: string, exportedAt: string): Array<[string, string]> {
  const fields: Array<[string, string]> = [];
  if (note.listName) {
    fields.push([lang === "ru" ? "СПИСОК" : "LIST", String(note.listName)]);
  }
  const dueStr = formatShortDate(note.dueAt, timeZone);
  if (dueStr) {
    fields.push([lang === "ru" ? "СРОК" : "DUE", dueStr]);
  }
  const prioStr = formatPriorityLabel(note.priority, lang);
  if (prioStr) {
    fields.push([lang === "ru" ? "ПРИОРИТЕТ" : "PRIORITY", prioStr]);
  }
  if (Array.isArray(note.tags) && note.tags.length > 0) {
    fields.push([lang === "ru" ? "МЕТКИ" : "TAGS", note.tags.map((tg) => `#${tg}`).join(" ")]);
  }
  const dateStr = formatShortDate(exportedAt, timeZone);
  if (dateStr) {
    fields.push([lang === "ru" ? "ДАТА" : "DATE", dateStr]);
  }
  return fields;
}

export async function exportNoteToPdf(
  note: PdfNoteInput,
  options: PdfExportOptions
): Promise<PdfExportResult> {
  const textPdf = await loadPdfCore();
  const lang: "ru" | "en" = options.language === "en" ? "en" : "ru";
  const timeZone = options.timeZone || Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  const title = String(note.title || "Untitled").trim() || "Untitled";
  const markdown = buildMarkdownWithChecklist(note, lang, timeZone);
  const exportedAt = note.updatedAt || note.createdAt || new Date().toISOString();
  const includeMeta = options.includeMetadata !== false;
  const conversation = {
    isNote: true,
    title,
    site: note.listName || (lang === "ru" ? "Заметки" : "Notes"),
    listName: note.listName || (lang === "ru" ? "Заметки" : "Notes"),
    tags: Array.isArray(note.tags) ? note.tags : [],
    headerFields: includeMeta ? buildHeaderFields(note, lang, timeZone, exportedAt) : [],
    exportedAt,
    messages: [
      {
        id: "note-1",
        role: "note",
        content: markdown,
        markdown,
        timestamp: exportedAt,
      },
    ],
  };

  const res = await textPdf.buildTextPdf(conversation, {
    isNote: true,
    template: options.theme || "light",
    includeMetadata: includeMeta,
    includeBranding: false,
    watermark: false,
    isPro: true,
    pageSize: options.pageSize || "A4",
    orientation: options.orientation || "portrait",
    language: lang,
    timeZone,
    toc: "off",
    pageNumbers: true,
    runningHeader: true,
    pdfDetailsAppendix: "off",
    pdfMessageMetadata: "minimal",
  });

  if (!res || res.ok === false || !res.bytes) {
    throw new Error(res?.error || res?.code || "PDF generation failed");
  }
  return {
    bytes: res.bytes instanceof Uint8Array ? res.bytes : new Uint8Array(res.bytes),
    pageCount: Number(res.pageCount || res.pages || 0),
    warnings: Array.isArray(res.warnings) ? res.warnings : [],
    missingCodePointCount: Number(res.missingCodePointCount || 0),
  };
}
