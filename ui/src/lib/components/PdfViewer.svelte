<script lang="ts">
  import { onDestroy } from "svelte";
  import { api, isTauriRuntime } from "../api";
  import { isEn } from "../i18n.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    itemUid: string;
    attId: string;
    fileName: string;
  }

  let { itemUid, attId, fileName }: Props = $props();

  let canvasEl: HTMLCanvasElement | undefined = $state();
  let loading = $state(false);
  let errorMsg = $state<string | null>(null);
  let pageNum = $state(1);
  let totalPages = $state(0);
  let scale = $state(1.25);
  let pdfDoc: { numPages: number; getPage: (n: number) => Promise<any> } | null = null;
  let loadingTask: { destroy: () => Promise<void> } | null = null;
  let loadedKey = "";
  let disposed = false;

  async function cleanupDoc() {
    const oldTask = loadingTask;
    loadingTask = null;
    pdfDoc = null;
    if (oldTask) {
      try {
        await oldTask.destroy();
      } catch {
        // ignore cleanup errors
      }
    }
  }

  async function renderCurrentPage() {
    if (!pdfDoc || !canvasEl || disposed) return;
    try {
      const page = await pdfDoc.getPage(pageNum);
      if (disposed || !canvasEl) return;
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const viewport = page.getViewport({ scale });
      canvasEl.width = Math.floor(viewport.width * dpr);
      canvasEl.height = Math.floor(viewport.height * dpr);
      canvasEl.style.width = `${Math.floor(viewport.width)}px`;
      canvasEl.style.height = `${Math.floor(viewport.height)}px`;
      const ctx = canvasEl.getContext("2d");
      if (!ctx) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      await page.render({ canvasContext: ctx, viewport }).promise;
    } catch (err) {
      if (!disposed) {
        errorMsg = err instanceof Error ? err.message : String(err);
      }
    }
  }

  async function loadPdf(uid: string, aid: string) {
    if (!isTauriRuntime()) return;
    const key = `${uid}:${aid}`;
    if (key === loadedKey && pdfDoc) return;
    loadedKey = key;
    loading = true;
    errorMsg = null;
    await cleanupDoc();
    try {
      const bytes = await api.readAttachmentBytes(uid, aid);
      if (disposed) return;
      const pdfjs = await import("pdfjs-dist");
      if (!pdfjs.GlobalWorkerOptions.workerSrc) {
        const workerUrlMod = await import("pdfjs-dist/build/pdf.worker.mjs?url");
        pdfjs.GlobalWorkerOptions.workerSrc = workerUrlMod.default;
      }
      const task = pdfjs.getDocument({ data: bytes });
      loadingTask = task;
      const doc = await task.promise;
      if (disposed || loadingTask !== task) {
        await task.destroy();
        return;
      }
      pdfDoc = doc;
      totalPages = doc.numPages;
      pageNum = 1;
      await renderCurrentPage();
    } catch (err) {
      if (!disposed) {
        errorMsg = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (!disposed) loading = false;
    }
  }

  $effect(() => {
    const uid = itemUid;
    const aid = attId;
    if (uid && aid) {
      void loadPdf(uid, aid);
    }
  });

  $effect(() => {
    void pageNum;
    void scale;
    if (pdfDoc && canvasEl) {
      void renderCurrentPage();
    }
  });

  onDestroy(() => {
    disposed = true;
    void cleanupDoc();
  });
</script>

<div class="pdfv-wrap">
  <div class="pdfv-bar">
    <span class="pdfv-name" title={fileName}>{fileName}</span>
    <div class="pdfv-controls">
      <button type="button" class="pdfv-btn" disabled={pageNum <= 1 || loading} onclick={() => (pageNum = Math.max(1, pageNum - 1))}>‹</button>
      <span class="pdfv-page tabular">{pageNum} / {totalPages || "—"}</span>
      <button type="button" class="pdfv-btn" disabled={pageNum >= totalPages || loading} onclick={() => (pageNum = Math.min(totalPages, pageNum + 1))}>›</button>
      <button type="button" class="pdfv-btn" disabled={scale <= 0.6} onclick={() => (scale = Math.max(0.6, +(scale - 0.2).toFixed(2)))}>−</button>
      <span class="pdfv-zoom tabular">{Math.round(scale * 100)}%</span>
      <button type="button" class="pdfv-btn" disabled={scale >= 2.6} onclick={() => (scale = Math.min(2.6, +(scale + 0.2).toFixed(2)))}>+</button>
      <button
        type="button"
        class="pdfv-btn"
        title={isEn() ? "Open externally" : "Открыть во внешнем просмотрщике"}
        onclick={() => void api.openAttachment(itemUid, attId)}
      >
        <Icon name="external-link" size={12} />
      </button>
    </div>
  </div>

  <div class="pdfv-stage">
    {#if loading}
      <div class="pdfv-msg">{isEn() ? "Loading PDF..." : "Загрузка PDF..."}</div>
    {:else if errorMsg}
      <div class="pdfv-msg err">{errorMsg}</div>
    {/if}
    <canvas bind:this={canvasEl} class="pdfv-canvas" class:hidden={loading || Boolean(errorMsg)}></canvas>
  </div>
</div>

<style>
  .pdfv-wrap {
    border: 1px solid var(--border-default);
    border-radius: 10px;
    background: var(--bg-canvas);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    margin-top: 8px;
  }
  .pdfv-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border-default);
    flex-wrap: wrap;
  }
  .pdfv-name {
    font-size: 12px;
    font-weight: 600;
    color: var(--ink-primary);
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pdfv-controls {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .pdfv-btn {
    min-width: 24px;
    height: 24px;
    border-radius: 6px;
    border: 1px solid var(--border-default);
    background: var(--bg-interactive);
    color: var(--ink-primary);
    font-size: 12px;
    cursor: pointer;
    display: grid;
    place-items: center;
  }
  .pdfv-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .pdfv-page,
  .pdfv-zoom {
    font-size: 11.5px;
    color: var(--ink-secondary);
    min-width: 44px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .pdfv-stage {
    max-height: 520px;
    overflow: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    align-items: center;
    background: var(--bg-void, #0d0d12);
  }
  .pdfv-canvas {
    background: #fff;
    border-radius: 4px;
    max-width: 100%;
    height: auto;
  }
  .pdfv-canvas.hidden {
    display: none;
  }
  .pdfv-msg {
    font-size: 12px;
    color: var(--ink-muted);
    padding: 20px;
  }
  .pdfv-msg.err {
    color: var(--danger);
  }
</style>
