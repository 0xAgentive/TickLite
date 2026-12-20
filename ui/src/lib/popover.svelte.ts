// Unified popover & dropdown controller (`BL-021`):
// Ensures clicking outside ANY open popover or pressing Escape closes it,
// and opening a new popover automatically dismisses any previously open one.

class PopoverManager {
  activeId = $state<string | null>(null);
  private closeHandlers = new Map<string, () => void>();
  private initialized = false;

  ensureListeners() {
    if (this.initialized || typeof window === "undefined") return;
    this.initialized = true;

    window.addEventListener(
      "pointerdown",
      (e) => {
        if (!this.activeId) return;
        const target = e.target as Element | null;
        if (target?.closest(`[data-popover-id="${this.activeId}"]`)) {
          return;
        }
        this.close(this.activeId);
      },
      { capture: true },
    );

    window.addEventListener(
      "keydown",
      (e) => {
        if (e.key === "Escape" && this.activeId) {
          this.close(this.activeId);
        }
      },
      { capture: true },
    );
  }

  register(id: string, onClose: () => void) {
    this.ensureListeners();
    this.closeHandlers.set(id, onClose);
  }

  unregister(id: string) {
    this.closeHandlers.delete(id);
    if (this.activeId === id) {
      this.activeId = null;
    }
  }

  open(id: string) {
    this.ensureListeners();
    if (this.activeId && this.activeId !== id) {
      const prev = this.activeId;
      this.activeId = null;
      this.closeHandlers.get(prev)?.();
    }
    this.activeId = id;
  }

  close(id?: string) {
    const target = id ?? this.activeId;
    if (!target) return;
    if (this.activeId === target) {
      this.activeId = null;
    }
    this.closeHandlers.get(target)?.();
  }

  toggle(id: string): boolean {
    if (this.activeId === id) {
      this.close(id);
      return false;
    }
    this.open(id);
    return true;
  }

  isOpen(id: string): boolean {
    return this.activeId === id;
  }
}

export const popoverMgr = new PopoverManager();

/**
 * Svelte action placed on any popover trigger+panel container:
 *   <div use:popoverScope={{ id: "detail-rem", open: remPickerOpen, close: () => (remPickerOpen = false) }}>
 */
export function popoverScope(
  node: HTMLElement,
  opts: { id: string; open: boolean; close: () => void },
) {
  let currentId = opts.id;
  let currentClose = opts.close;
  node.setAttribute("data-popover-id", currentId);
  popoverMgr.register(currentId, () => currentClose());
  if (opts.open) popoverMgr.open(currentId);

  return {
    update(next: { id: string; open: boolean; close: () => void }) {
      if (next.id !== currentId) {
        popoverMgr.unregister(currentId);
        currentId = next.id;
        node.setAttribute("data-popover-id", currentId);
      }
      currentClose = next.close;
      popoverMgr.register(currentId, () => currentClose());
      if (next.open) {
        popoverMgr.open(currentId);
      } else if (popoverMgr.isOpen(currentId)) {
        popoverMgr.activeId = null;
      }
    },
    destroy() {
      popoverMgr.unregister(currentId);
    },
  };
}

/**
 * Measures a fixed-position menu element after render and clamps `(x, y)` inside the viewport
 * with `>= margin` px padding on all edges (`BL-019`).
 */
export function clampFixedMenu(
  el: HTMLElement | undefined | null,
  x: number,
  y: number,
  margin = 8,
): { x: number; y: number } {
  if (typeof window === "undefined" || !el) return { x, y };
  const rect = el.getBoundingClientRect();
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const w = rect.width || 240;
  const h = rect.height || 300;
  const maxX = Math.max(margin, vw - w - margin);
  const maxY = Math.max(margin, vh - h - margin);
  return {
    x: Math.max(margin, Math.min(x, maxX)),
    y: Math.max(margin, Math.min(y, maxY)),
  };
}
