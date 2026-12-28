<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, isTauriRuntime, type NoteFolderPreviewDto, type NoteImportSummaryDto } from "../api";
  import { isEn, t } from "../i18n.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    listUid?: string | null;
    folderUid?: string | null;
    onClose: () => void;
    onImported?: (summary: NoteImportSummaryDto | null) => void;
  }

  let { listUid = null, folderUid = null, onClose, onImported }: Props = $props();

  let tab = $state<"files" | "folder" | "paste">("files");
  let selectedFiles = $state<string[]>([]);
  let selectedFolder = $state("");
  let folderPreview = $state<NoteFolderPreviewDto | null>(null);
  let dupPolicy = $state<"skip" | "overwrite" | "copy">("skip");
  let extraTagsRaw = $state("");
  let pasteTitle = $state("");
  let pasteBody = $state("");
  let targetListUid = $state<string>("");
  let busy = $state(false);
  let errorMsg = $state<string | null>(null);

  let noteLists = $derived((store.sidebar?.lists ?? []).filter((l) => l.kind === "note"));

  $effect(() => {
    if (!targetListUid) {
      targetListUid = listUid || noteLists[0]?.uid || "";
    }
  });

  function parseExtraTags(): string[] {
    return extraTagsRaw
      .split(/[\s,]+/)
      .map((s) => s.trim().replace(/^#/, ""))
      .filter(Boolean);
  }

  async function pickFiles() {
    if (!isTauriRuntime()) return;
    errorMsg = null;
    const picked = await open({
      multiple: true,
      filters: [{ name: "Notes (MD, TXT, PDF)", extensions: ["md", "markdown", "txt", "pdf"] }],
    });
    if (!picked) return;
    selectedFiles = Array.isArray(picked) ? picked : [picked];
  }

  async function pickFolder() {
    if (!isTauriRuntime()) return;
    errorMsg = null;
    const picked = await open({ directory: true, multiple: false });
    if (!picked || typeof picked !== "string") return;
    selectedFolder = picked;
    busy = true;
    try {
      folderPreview = await api.previewNoteFolderImport(picked);
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
      folderPreview = null;
    } finally {
      busy = false;
    }
  }

  async function runImport() {
    if (busy) return;
    busy = true;
    errorMsg = null;
    try {
      const tags = parseExtraTags();
      const luid = targetListUid || null;
      if (tab === "files") {
        if (selectedFiles.length === 0) {
          errorMsg = isEn() ? "Pick at least one file" : "Выберите хотя бы один файл";
          busy = false;
          return;
        }
        const sum = await api.importNoteFiles({
          filePaths: selectedFiles,
          listUid: luid,
          folderUid,
          extraTags: tags,
          dupPolicy,
        });
        await store.refreshNoteFolders(sum.target_list_uid);
        await store.refreshAfterMutation(sum.created_uids[0] ?? undefined);
        store.showToast(
          isEn()
            ? `Imported ${sum.notes_created} notes (${sum.pdfs_imported} PDF, ${sum.skipped} skipped)`
            : `Импортировано заметок: ${sum.notes_created} (PDF: ${sum.pdfs_imported}, пропущено: ${sum.skipped})`
        );
        onImported?.(sum);
        onClose();
      } else if (tab === "folder") {
        if (!selectedFolder) {
          errorMsg = isEn() ? "Pick a folder first" : "Сначала выберите папку";
          busy = false;
          return;
        }
        const sum = await api.importNoteFolder({
          dirPath: selectedFolder,
          listUid: luid,
          parentFolderUid: folderUid,
          extraTags: tags,
          dupPolicy,
        });
        await store.refreshNoteFolders(sum.target_list_uid);
        await store.refreshAfterMutation(sum.created_uids[0] ?? undefined);
        store.showToast(
          isEn()
            ? `Imported ${sum.folders_created} folders, ${sum.notes_created} notes (${sum.pdfs_imported} PDF)`
            : `Создано папок: ${sum.folders_created}, заметок: ${sum.notes_created} (PDF: ${sum.pdfs_imported})`
        );
        onImported?.(sum);
        onClose();
      } else {
        if (!pasteBody.trim()) {
          errorMsg = isEn() ? "Paste Markdown or text first" : "Вставьте текст или Markdown";
          busy = false;
          return;
        }
        const saved = await api.importNoteText({
          title: pasteTitle.trim() || null,
          rawText: pasteBody,
          listUid: luid,
          folderUid,
          extraTags: tags,
        });
        await store.refreshAfterMutation(saved.uid);
        store.showToast(isEn() ? "Note created" : "Заметка создана");
        onImported?.(null);
        onClose();
      }
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }
</script>

<div
  class="ni-backdrop"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget && !busy) onClose();
  }}
>
  <div class="ni-card" role="dialog" aria-modal="true" aria-label={t("importNotes")}>
    <div class="ni-head">
      <div class="ni-title">{t("importNotes")}</div>
      <button type="button" class="ni-close" onclick={onClose} disabled={busy} aria-label={t("close")}>
        <Icon name="close" size={14} />
      </button>
    </div>

    <div class="ni-tabs">
      <button type="button" class:active={tab === "files"} onclick={() => (tab = "files")}>
        {isEn() ? "Files (.md/.txt/.pdf)" : "Файлы (.md/.txt/.pdf)"}
      </button>
      <button type="button" class:active={tab === "folder"} onclick={() => (tab = "folder")}>
        {isEn() ? "Folder (recursive)" : "Папка (рекурсивно)"}
      </button>
      <button type="button" class:active={tab === "paste"} onclick={() => (tab = "paste")}>
        {isEn() ? "Paste Markdown" : "Вставить текст"}
      </button>
    </div>

    {#if noteLists.length > 0}
      <label class="ni-row">
        <span>{isEn() ? "Target note list" : "Список заметок"}</span>
        <select bind:value={targetListUid} disabled={busy}>
          {#each noteLists as nl (nl.uid)}
            <option value={nl.uid}>{nl.name}</option>
          {/each}
        </select>
      </label>
    {/if}

    {#if tab === "files"}
      <div class="ni-drop">
        <button type="button" class="ni-btn" onclick={() => void pickFiles()} disabled={busy}>
          <Icon name="paperclip" size={13} />
          <span>{isEn() ? "Choose .md / .txt / .pdf files" : "Выбрать файлы .md / .txt / .pdf"}</span>
        </button>
        {#if selectedFiles.length > 0}
          <div class="ni-preview-list">
            {#each selectedFiles.slice(0, 8) as fp (fp)}
              <div class="ni-preview-item">{fp.split(/[\\/]/).pop()}</div>
            {/each}
            {#if selectedFiles.length > 8}
              <div class="ni-preview-item muted">+{selectedFiles.length - 8}</div>
            {/if}
          </div>
        {/if}
      </div>
    {:else if tab === "folder"}
      <div class="ni-drop">
        <button type="button" class="ni-btn" onclick={() => void pickFolder()} disabled={busy}>
          <Icon name="folder" size={13} />
          <span>{isEn() ? "Choose folder" : "Выбрать папку"}</span>
        </button>
        {#if folderPreview}
          <div class="ni-stats">
            <span>{isEn() ? "Folders" : "Папок"}: <b>{folderPreview.folder_count}</b></span>
            <span>MD: <b>{folderPreview.md_count}</b></span>
            <span>TXT: <b>{folderPreview.txt_count}</b></span>
            <span>PDF: <b>{folderPreview.pdf_count}</b></span>
            {#if folderPreview.skipped_count > 0}
              <span class="muted">{isEn() ? "Skipped" : "Пропуск"}: {folderPreview.skipped_count}</span>
            {/if}
          </div>
          {#if folderPreview.sample_paths.length > 0}
            <div class="ni-preview-list">
              {#each folderPreview.sample_paths.slice(0, 6) as sp (sp)}
                <div class="ni-preview-item">{sp}</div>
              {/each}
            </div>
          {/if}
        {/if}
      </div>
    {:else}
      <div class="ni-paste">
        <input
          type="text"
          bind:value={pasteTitle}
          placeholder={isEn() ? "Title (optional, auto-detected from first heading)" : "Заголовок (необязательно, берётся из 1-й строки)"}
          disabled={busy}
        />
        <textarea
          bind:value={pasteBody}
          rows={7}
          placeholder={isEn() ? "Paste Markdown content here..." : "Вставьте Markdown-текст заметки..."}
          disabled={busy}
        ></textarea>
      </div>
    {/if}

    <div class="ni-opts">
      <label class="ni-row inline">
        <span>{isEn() ? "Extra tags" : "Доп. метки"}</span>
        <input type="text" bind:value={extraTagsRaw} placeholder="docs, archive" disabled={busy} />
      </label>
      {#if tab !== "paste"}
        <label class="ni-row inline">
          <span>{isEn() ? "Duplicates" : "Дубликаты"}</span>
          <select bind:value={dupPolicy} disabled={busy}>
            <option value="skip">{isEn() ? "Skip" : "Пропускать"}</option>
            <option value="overwrite">{isEn() ? "Overwrite" : "Обновлять"}</option>
            <option value="copy">{isEn() ? "Create copy" : "Создать копию"}</option>
          </select>
        </label>
      {/if}
    </div>

    {#if errorMsg}
      <div class="ni-err">{errorMsg}</div>
    {/if}

    <div class="ni-foot">
      <button type="button" class="ni-btn" onclick={onClose} disabled={busy}>{t("cancel")}</button>
      <button type="button" class="ni-btn primary" onclick={() => void runImport()} disabled={busy}>
        {busy ? (isEn() ? "Importing..." : "Импорт...") : (isEn() ? "Import" : "Импортировать")}
      </button>
    </div>
  </div>
</div>

<style>
  .ni-backdrop {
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
  .ni-card {
    width: min(560px, 100%);
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--border-default);
    border-radius: 14px;
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .ni-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .ni-title {
    font-size: 16px;
    font-weight: 700;
    color: var(--ink-primary);
  }
  .ni-close {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--ink-muted);
    cursor: pointer;
    display: grid;
    place-items: center;
  }
  .ni-close:hover {
    background: var(--bg-hover);
    color: var(--ink-primary);
  }
  .ni-tabs {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
  }
  .ni-tabs button {
    padding: 7px 8px;
    font-size: 12px;
    font-weight: 500;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-canvas);
    color: var(--ink-secondary);
    cursor: pointer;
  }
  .ni-tabs button.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }
  .ni-drop {
    border: 1px dashed var(--border-strong, var(--border-default));
    border-radius: 10px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    background: var(--bg-canvas);
  }
  .ni-stats {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .ni-preview-list {
    display: flex;
    flex-direction: column;
    gap: 3px;
    max-height: 130px;
    overflow-y: auto;
    font-size: 11.5px;
    color: var(--ink-secondary);
    font-family: var(--font-mono);
  }
  .ni-preview-item.muted,
  .muted {
    color: var(--ink-muted);
  }
  .ni-paste {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .ni-paste input,
  .ni-paste textarea,
  .ni-row input,
  .ni-row select {
    padding: 7px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-canvas);
    color: var(--ink-primary);
    font-size: 12.5px;
  }
  .ni-paste textarea {
    font-family: var(--font-mono);
    resize: vertical;
  }
  .ni-opts {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  .ni-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .ni-row.inline {
    flex: 1 1 200px;
  }
  .ni-row input,
  .ni-row select {
    min-width: 140px;
  }
  .ni-err {
    font-size: 12px;
    color: var(--danger);
    padding: 8px 10px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--danger) 12%, transparent);
    border: 1px solid color-mix(in srgb, var(--danger) 35%, transparent);
  }
  .ni-foot {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .ni-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 7px 12px;
    border-radius: 8px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }
  .ni-btn.primary {
    background: var(--btn-primary-bg);
    border-color: var(--btn-primary-border);
    color: var(--btn-primary-fg);
  }
  .ni-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
