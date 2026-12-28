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

function buildMarkdownWithChecklist(note: PdfNoteInput): string {
  const parts: string[] = [];
  const body = String(note.content || "").trim();
  if (body) parts.push(body);
  if (note.checklist && note.checklist.length > 0) {
    const lines = note.checklist.map(
      (c) => `- [${c.completed ? "x" : " "}] ${String(c.title || "").trim()}`
    );
    parts.push(`## Чек-лист\n\n${lines.join("\n")}`);
  }
  return parts.join("\n\n").trim() || " ";
}

export async function exportNoteToPdf(
  note: PdfNoteInput,
  options: PdfExportOptions
): Promise<PdfExportResult> {
  const textPdf = await loadPdfCore();
  const title = String(note.title || "Untitled").trim() || "Untitled";
  const markdown = buildMarkdownWithChecklist(note);
  const exportedAt = note.updatedAt || note.createdAt || new Date().toISOString();
  const conversation = {
    isNote: true,
    title,
    site: note.listName || "Notes",
    listName: note.listName || "Notes",
    tags: Array.isArray(note.tags) ? note.tags : [],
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
    includeMetadata: options.includeMetadata !== false,
    includeBranding: false,
    watermark: false,
    isPro: true,
    pageSize: options.pageSize || "A4",
    orientation: options.orientation || "portrait",
    language: options.language || "ru",
    timeZone: options.timeZone || Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
    toc: "auto",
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
