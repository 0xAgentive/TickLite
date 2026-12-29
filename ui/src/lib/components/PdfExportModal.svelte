<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import { api, isTauriRuntime, type ItemDetailDto } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import type { PdfThemeId } from "../pdfExport";
  import Icon from "./Icon.svelte";

  interface Props {
    item: ItemDetailDto;
    onClose: () => void;
  }

  let { item, onClose }: Props = $props();

  const THEMES: Array<{
    id: PdfThemeId;
    nameRu: string;
    nameEn: string;
    descRu: string;
    descEn: string;
    bg: string;
    card: string;
    accent: string;
    fg: string;
  }> = [
    {
      id: "light",
      nameRu: "Светлая",
      nameEn: "Light",
      descRu: "Чистый печатный макет A4",
      descEn: "Clean official A4 print",
      bg: "#FFFFFF",
      card: "#F1F5F9",
      accent: "#1E3A8A",
      fg: "#0F172A",
    },
    {
      id: "studio",
      nameRu: "Студия",
      nameEn: "Studio",
      descRu: "Контрастный редакционный стиль",
      descEn: "Editorial high-contrast layout",
      bg: "#F8FAFC",
      card: "#090A0F",
      accent: "#1A73E8",
      fg: "#0F172A",
    },
    {
      id: "dark",
      nameRu: "Тёмная",
      nameEn: "Dark",
      descRu: "Комфортное чтение с экрана",
      descEn: "Screen-first dark reading",
      bg: "#090A0F",
      card: "#12151E",
      accent: "#38BDF8",
      fg: "#F3F4F6",
    },
    {
      id: "note",
      nameRu: "Заметки (Корнелл)",
      nameEn: "Notes (Cornell)",
      descRu: "Тёплый конспект с полями",
      descEn: "Warm compact study sheet",
      bg: "#FBFBF9",
      card: "#F3F4F1",
      accent: "#0F766E",
      fg: "#1C1917",
    },
  ];

  const PDF_THEME_STORAGE_KEY = "ticklite_pdf_export_theme_v1";
  const savedTheme = (() => {
    try {
      const v = typeof localStorage !== "undefined" ? localStorage.getItem(PDF_THEME_STORAGE_KEY) : null;
      if (v === "light" || v === "studio" || v === "dark" || v === "note") return v;
    } catch {
      // ignore storage errors
    }
    return "light";
  })();
  let selectedTheme = $state<PdfThemeId>(savedTheme);
  $effect(() => {
    try {
      if (typeof localStorage !== "undefined") {
        localStorage.setItem(PDF_THEME_STORAGE_KEY, selectedTheme);
      }
    } catch {
      // ignore storage errors
    }
  });
  let includeMetadata = $state(true);
  let orientation = $state<"portrait" | "landscape">("portrait");
  let busy = $state(false);
  let errorMsg = $state<string | null>(null);

  async function doExport() {
    if (busy) return;
    busy = true;
    errorMsg = null;
    try {
      const { exportNoteToPdf } = await import("../pdfExport");
      const res = await exportNoteToPdf(
        {
          title: item.title,
          content: item.content || item.desc || "",
          listName: item.list_name || undefined,
          tags: item.tags || [],
          checklist: (item.checklist || []).map((c) => ({ title: c.title, completed: c.completed })),
          subtasks: (item.subtasks || []).map((s) => ({
            title: s.title,
            status: s.status,
            dueAt: s.due_at || undefined,
            priority: s.priority || undefined,
          })),
          dueAt: item.due_at || undefined,
          priority: item.priority || undefined,
          kind: item.kind,
          createdAt: item.created_at || undefined,
          updatedAt: item.updated_at || undefined,
        },
        {
          theme: selectedTheme,
          includeMetadata,
          orientation,
          language: isEn() ? "en" : "ru",
        }
      );

      const safeName = (item.title || "note").replace(/[\\/:*?"<>|]+/g, "_").trim().slice(0, 64) || "note";
      const fileName = `${safeName}.pdf`;

      if (isTauriRuntime()) {
        const path = await save({
          defaultPath: fileName,
          filters: [{ name: "PDF Document", extensions: ["pdf"] }],
        });
        if (!path) {
          busy = false;
          return;
        }
        await api.writeBinaryFile(path, res.bytes);
        const savedPath = path;
        store.showToast(
          isEn()
            ? `PDF saved (${res.pageCount}p): ${fileName}`
            : `PDF сохранён (${res.pageCount} стр.): ${fileName}`,
          [
            {
              label: isEn() ? "Open PDF" : "Открыть PDF",
              onClick: () => void api.openFileDirectly(savedPath).catch((err) => store.showToast(String(err))),
            },
            {
              label: isEn() ? "Show in folder" : "Показать в папке",
              onClick: () => void api.openLocalPath(savedPath).catch((err) => store.showToast(String(err))),
            },
          ],
          10000,
        );
      } else {
        const blob = new Blob([new Uint8Array(res.bytes)], { type: "application/pdf" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = fileName;
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 5000);
        store.showToast(isEn() ? `PDF downloaded (${res.pageCount}p)` : `PDF скачан (${res.pageCount} стр.)`);
      }
      onClose();
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }
</script>

<div
  class="pdf-exp-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget && !busy) onClose();
  }}
>
  <div class="pdf-exp-card" role="dialog" aria-modal="true" aria-label={t("exportPdf")}>
    <div class="pe-head">
      <div>
        <div class="pe-title">{t("exportPdf")}</div>
        <div class="pe-sub">{item.title || (isEn() ? "Untitled" : "Без названия")}</div>
      </div>
      <button type="button" class="pe-close" onclick={onClose} disabled={busy} aria-label={t("close")}>
        <Icon name="close" size={14} />
      </button>
    </div>

    <div class="pe-grid">
      {#each THEMES as th (th.id)}
        <button
          type="button"
          class="pe-swatch"
          class:active={selectedTheme === th.id}
          onclick={() => (selectedTheme = th.id)}
          disabled={busy}
        >
          <div class="pe-preview" style="background: {th.bg}; border-color: {th.accent};">
            <div class="pe-bar" style="background: {th.card};"></div>
            <div class="pe-line" style="background: {th.fg}; width: 68%;"></div>
            <div class="pe-line muted" style="background: {th.fg}; width: 88%;"></div>
            <div class="pe-line accent" style="background: {th.accent}; width: 42%;"></div>
          </div>
          <div class="pe-name">{isEn() ? th.nameEn : th.nameRu}</div>
          <div class="pe-desc">{isEn() ? th.descEn : th.descRu}</div>
        </button>
      {/each}
    </div>

    <div class="pe-opts">
      <label class="pe-check">
        <input type="checkbox" bind:checked={includeMetadata} disabled={busy} />
        <span>{isEn() ? "Include list, date & tags header" : "Включить шапку (список, дата, метки)"}</span>
      </label>
      <div class="pe-orient">
        <button
          type="button"
          class="pe-pill"
          class:active={orientation === "portrait"}
          onclick={() => (orientation = "portrait")}
          disabled={busy}
        >{isEn() ? "▯ Vertical (Portrait)" : "▯ Вертикальная (Книжная)"}</button>
        <button
          type="button"
          class="pe-pill"
          class:active={orientation === "landscape"}
          onclick={() => (orientation = "landscape")}
          disabled={busy}
        >{isEn() ? "▭ Horizontal (Landscape)" : "▭ Горизонтальная (Альбомная)"}</button>
      </div>
    </div>

    {#if errorMsg}
      <div class="pe-err">{errorMsg}</div>
    {/if}

    <div class="pe-foot">
      <button type="button" class="pe-btn" onclick={onClose} disabled={busy}>{t("cancel")}</button>
      <button type="button" class="pe-btn primary" onclick={() => void doExport()} disabled={busy}>
        {busy ? (isEn() ? "Rendering PDF..." : "Генерация PDF...") : t("exportPdf")}
      </button>
    </div>
  </div>
</div>

<style>
  .pdf-exp-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(8, 8, 14, 0.62);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 1300;
    padding: 16px;
  }
  .pdf-exp-card {
    width: min(560px, 100%);
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--border-default);
    border-radius: 14px;
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .pe-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 10px;
  }
  .pe-title {
    font-size: 16px;
    font-weight: 700;
    color: var(--ink-primary);
  }
  .pe-sub {
    font-size: 12px;
    color: var(--ink-muted);
    margin-top: 2px;
    max-width: 440px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pe-close {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: grid;
    place-items: center;
    color: var(--ink-muted);
    background: transparent;
    border: none;
    cursor: pointer;
  }
  .pe-close:hover {
    background: var(--bg-hover);
    color: var(--ink-primary);
  }
  .pe-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
  .pe-swatch {
    text-align: left;
    padding: 10px;
    border-radius: 10px;
    border: 1px solid var(--border-default);
    background: var(--bg-canvas);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: border-color 0.14s ease;
  }
  .pe-swatch.active {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .pe-preview {
    height: 54px;
    border-radius: 6px;
    border: 1px solid;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    justify-content: center;
  }
  .pe-bar {
    height: 10px;
    width: 100%;
    border-radius: 3px;
  }
  .pe-line {
    height: 4px;
    border-radius: 2px;
  }
  .pe-line.muted {
    opacity: 0.35;
  }
  .pe-name {
    font-size: 13px;
    font-weight: 600;
    color: var(--ink-primary);
  }
  .pe-desc {
    font-size: 11px;
    color: var(--ink-muted);
  }
  .pe-opts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .pe-check {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--ink-secondary);
    cursor: pointer;
  }
  .pe-orient {
    display: inline-flex;
    gap: 4px;
  }
  .pe-pill {
    padding: 4px 10px;
    font-size: 11.5px;
    border-radius: 7px;
    border: 1px solid var(--border-default);
    background: var(--bg-canvas);
    color: var(--ink-secondary);
    cursor: pointer;
  }
  .pe-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .pe-err {
    font-size: 12px;
    color: var(--danger);
    padding: 8px 10px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--danger) 12%, transparent);
    border: 1px solid color-mix(in srgb, var(--danger) 35%, transparent);
  }
  .pe-foot {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .pe-btn {
    padding: 7px 14px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }
  .pe-btn.primary {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .pe-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
