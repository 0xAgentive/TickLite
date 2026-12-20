<script lang="ts">
  import { isEn } from "../i18n.svelte";

  interface Props {
    onDelta: (dx: number) => void;
    onReset?: () => void;
    label?: string;
  }

  let { onDelta, onReset, label }: Props = $props();
  let dragging = $state(false);
  let lastX = 0;

  function onPointerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    lastX = e.clientX;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function onPointerMove(e: PointerEvent) {
    if (!dragging) return;
    const dx = e.clientX - lastX;
    if (dx !== 0) {
      lastX = e.clientX;
      onDelta(dx);
    }
  }

  function onPointerUp(e: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    try {
      (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    } catch {
      // ignore if already released
    }
  }
</script>

<div
  class="resize-handle"
  class:dragging
  role="separator"
  aria-orientation="vertical"
  aria-label={label ?? (isEn() ? "Resize panel" : "Изменить ширину панели")}
  tabindex="-1"
  onpointerdown={onPointerDown}
  onpointermove={onPointerMove}
  onpointerup={onPointerUp}
  onpointercancel={onPointerUp}
  ondblclick={() => onReset?.()}
  title={isEn() ? "Drag to resize (double-click to reset)" : "Потяните для изменения ширины (двойной клик — сброс)"}
></div>

<style>
  .resize-handle {
    width: 5px;
    margin-left: -2px;
    margin-right: -2px;
    cursor: col-resize;
    position: relative;
    z-index: 20;
    flex-shrink: 0;
    background: transparent;
    touch-action: none;
  }
  .resize-handle::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 2px;
    width: 1px;
    background: var(--border-subtle);
    transition: width 0.12s, background 0.12s;
  }
  .resize-handle:hover::after,
  .resize-handle.dragging::after {
    left: 1px;
    width: 3px;
    background: var(--accent);
  }
  @media (max-width: 768px) {
    .resize-handle {
      display: none;
    }
  }
</style>
