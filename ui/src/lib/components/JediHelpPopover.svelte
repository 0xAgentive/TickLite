<script lang="ts">
  import { tick } from "svelte";
  import { isEn } from "../i18n.svelte";
  import { JEDI_HELP_ENTRIES, jediHelp } from "../jediHelp.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  let cardEl = $state<HTMLDivElement | undefined>();
  let posStyle = $state("");
  let isBottomSheet = $state(false);

  let entry = $derived.by(() => {
    if (!jediHelp.openKey) return null;
    const raw = JEDI_HELP_ENTRIES[jediHelp.openKey];
    return isEn() ? raw.en : raw.ru;
  });

  function recomputePosition() {
    if (!jediHelp.openKey || !jediHelp.anchorRect || typeof window === "undefined") {
      posStyle = "";
      return;
    }
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    if (vw <= 640 || document.documentElement.classList.contains("is-mobile-ui")) {
      isBottomSheet = true;
      posStyle = "";
      return;
    }
    isBottomSheet = false;
    const rect = jediHelp.anchorRect;
    const w = cardEl?.offsetWidth || 292;
    const h = cardEl?.offsetHeight || 168;
    const margin = 12;
    const gap = 8;

    let left = rect.left;
    if (left + w > vw - margin) left = vw - w - margin;
    if (left < margin) left = margin;

    let top = rect.bottom + gap;
    if (top + h > vh - margin && rect.top - gap - h >= margin) {
      top = rect.top - gap - h;
    } else if (top + h > vh - margin) {
      top = Math.max(margin, vh - h - margin);
    }
    posStyle = `left:${Math.round(left)}px;top:${Math.round(top)}px;`;
  }

  $effect(() => {
    const _k = jediHelp.openKey;
    const _r = jediHelp.anchorRect;
    void _k;
    void _r;
    if (!_k) return;
    recomputePosition();
    void tick().then(recomputePosition);
  });

  $effect(() => {
    if (!jediHelp.openKey) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        jediHelp.close();
      }
    };
    const onDown = (e: PointerEvent) => {
      if (!jediHelp.pinned) return;
      const t = e.target as Node | null;
      if (cardEl && t && cardEl.contains(t)) return;
      if (jediHelp.anchorEl && t && jediHelp.anchorEl.contains(t)) return;
      jediHelp.close();
    };
    const onScroll = () => {
      if (!jediHelp.pinned) jediHelp.close();
    };
    const popBack = store.pushBackHandler(() => {
      if (!jediHelp.openKey) return false;
      jediHelp.close();
      return true;
    });
    window.addEventListener("keydown", onKey);
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("resize", recomputePosition);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      popBack();
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("resize", recomputePosition);
      window.removeEventListener("scroll", onScroll, true);
    };
  });
</script>

{#if entry}
  <div
    bind:this={cardEl}
    class="jh-pop hairline-panel"
    class:sheet={isBottomSheet}
    role="tooltip"
    style={posStyle}
    onmouseenter={() => jediHelp.cancelClose()}
    onmouseleave={() => jediHelp.scheduleHoverClose()}
  >
    <div class="jh-head">
      <strong class="jh-title">{entry.title}</strong>
      {#if jediHelp.pinned || isBottomSheet}
        <button
          type="button"
          class="jh-close"
          aria-label={isEn() ? "Close help" : "Закрыть справку"}
          onclick={() => jediHelp.close()}
        >
          <Icon name="close" size={13} />
        </button>
      {/if}
    </div>
    <div class="jh-rows">
      <div class="jh-row">
        <span class="jh-lbl">{isEn() ? "What it does:" : "Что делает:"}</span>
        <span class="jh-txt">{entry.what}</span>
      </div>
      <div class="jh-row">
        <span class="jh-lbl">{isEn() ? "Why it helps:" : "Зачем:"}</span>
        <span class="jh-txt">{entry.why}</span>
      </div>
      <div class="jh-row">
        <span class="jh-lbl">{isEn() ? "How to use:" : "Как применять:"}</span>
        <span class="jh-txt">{entry.how}</span>
      </div>
    </div>
  </div>
{/if}

<style>
  .jh-pop {
    position: fixed;
    z-index: 260;
    width: min(304px, calc(100vw - 24px));
    padding: 11px 13px;
    border-radius: 12px;
    background: var(--bg-overlay, var(--bg-elevated));
    border: 1px solid var(--accent-border, var(--border-default));
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    display: flex;
    flex-direction: column;
    gap: 7px;
    pointer-events: auto;
  }
  .jh-pop.sheet {
    left: 12px;
    right: 12px;
    bottom: calc(70px + var(--mobile-safe-bottom, env(safe-area-inset-bottom, 0px)));
    width: auto;
  }
  @media (prefers-reduced-motion: no-preference) {
    .jh-pop {
      animation: jhFadeIn 0.14s ease-out;
    }
  }
  @keyframes jhFadeIn {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }
  .jh-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .jh-title {
    font-size: 12.5px;
    font-weight: 700;
    color: var(--accent-text, var(--ink-primary));
  }
  .jh-close {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: inline-grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .jh-close:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .jh-rows {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 11.5px;
    line-height: 1.42;
  }
  .jh-row {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .jh-lbl {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--ink-muted);
  }
  .jh-txt {
    color: var(--ink-primary);
  }
</style>
