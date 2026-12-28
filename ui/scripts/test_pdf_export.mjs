import assert from "node:assert/strict";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const coreDir = path.join(__dirname, "..", "src", "lib", "pdfExport", "core");

const textPdf = require(path.join(coreDir, "text-pdf.js"));

const sampleMd = [
  "# Тестовый документ (Кириллица)",
  "",
  "Проверка жирного текста, *курсива* и `inline code`.",
  "",
  "| Параметр | Значение | Статус |",
  "| --- | --- | --- |",
  "| Тема | Светлая | Готово |",
  "| Кодировка | UTF-8 | OK |",
  "",
  "```js",
  "function greet(name) {",
  "  return `Привет, ${name}!`;",
  "}",
  "```",
  "",
  "## Чек-лист",
  "",
  "- [x] Первый пункт выполнен",
  "- [ ] Второй пункт открыт",
].join("\n");

const themes = ["light", "studio", "dark", "note"];

for (const theme of themes) {
  const conv = {
    isNote: true,
    title: `Проверка PDF — ${theme}`,
    listName: "NOTES",
    tags: ["рефлексия", "pdf"],
    exportedAt: "2026-12-28T12:00:00Z",
    messages: [
      {
        id: "note-1",
        role: "note",
        content: sampleMd,
        markdown: sampleMd,
        timestamp: "2026-12-28T12:00:00Z",
      },
    ],
  };

  const res = await textPdf.buildTextPdf(conv, {
    isNote: true,
    template: theme,
    includeMetadata: true,
    includeBranding: false,
    watermark: false,
    isPro: true,
    pageSize: "A4",
    orientation: "portrait",
    language: "ru",
    timeZone: "UTC",
    toc: "auto",
    pageNumbers: true,
    runningHeader: true,
    pdfDetailsAppendix: "off",
    pdfMessageMetadata: "minimal",
  });

  assert.equal(res.ok, true, `theme=${theme} failed: ${JSON.stringify(res)}`);
  assert.ok(res.bytes instanceof Uint8Array || Buffer.isBuffer(res.bytes), "bytes missing");
  assert.ok(res.bytes.length > 5000, `theme=${theme} PDF too small: ${res.bytes.length}`);
  const header = Buffer.from(res.bytes.slice(0, 8)).toString("latin1");
  assert.ok(header.startsWith("%PDF-1."), `theme=${theme} invalid PDF header: ${header}`);
  const rawAscii = Buffer.from(res.bytes).toString("latin1");
  assert.equal(/noxport|ticklite/i.test(rawAscii), false, `theme=${theme} leaked brand string!`);
  console.log(`PASS theme=${theme} bytes=${res.bytes.length} pages=${res.pageCount ?? "?"} header=${header.trim()}`);
}

console.log("ALL 4 PDF THEMES PASSED WITH ZERO BRANDING.");
