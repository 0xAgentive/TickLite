<script lang="ts">
  import type { EditorView } from "@codemirror/view";
  import { formatDateTimeByPrefs } from "../dateFormat";
  import { isEn } from "../i18n.svelte";
  import { popoverScope } from "../popover.svelte";
  import { store } from "../store.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    editorView: EditorView | undefined;
    isFullscreen: boolean;
    onToggleFullscreen: () => void;
    onAttachFile: () => void;
    onCollapse?: () => void;
  }

  let { editorView, isFullscreen, onToggleFullscreen, onAttachFile, onCollapse }: Props = $props();
  let headingMenuOpen = $state(false);

  function wrapSelection(before: string, after = before, placeholder = isEn() ? "text" : "текст") {
    if (!editorView) return;
    const { from, to } = editorView.state.selection.main;
    const selected = editorView.state.sliceDoc(from, to);
    const body = selected || placeholder;
    const insert = `${before}${body}${after}`;
    editorView.dispatch({
      changes: { from, to, insert },
      selection: {
        anchor: from + before.length,
        head: from + before.length + body.length,
      },
    });
    editorView.focus();
  }

  function prefixLines(prefix: string, numbered = false) {
    if (!editorView) return;
    const { from, to } = editorView.state.selection.main;
    const startLine = editorView.state.doc.lineAt(from);
    const endLine = editorView.state.doc.lineAt(to);
    const changes: { from: number; to: number; insert: string }[] = [];
    let num = 1;
    for (let ln = startLine.number; ln <= endLine.number; ln++) {
      const line = editorView.state.doc.line(ln);
      const p = numbered ? `${num++}. ` : prefix;
      changes.push({ from: line.from, to: line.from, insert: p });
    }
    editorView.dispatch({ changes });
    editorView.focus();
  }

  function insertHeading(level: number) {
    headingMenuOpen = false;
    prefixLines("#".repeat(level) + " ");
  }

  function insertText(snippet: string) {
    if (!editorView) return;
    const { from, to } = editorView.state.selection.main;
    editorView.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + snippet.length },
    });
    editorView.focus();
  }

  function insertNow() {
    const stamp = formatDateTimeByPrefs(new Date(), false, store.appPrefs.date_time);
    insertText(stamp + " ");
  }

  function insertCode() {
    if (!editorView) return;
    const { from, to } = editorView.state.selection.main;
    const sel = editorView.state.sliceDoc(from, to);
    if (sel.includes("\n")) {
      wrapSelection("\n```\n", "\n```\n", isEn() ? "code" : "код");
    } else {
      wrapSelection("`", "`", "code");
    }
  }
</script>

<div class="editor-toolbar" role="toolbar" aria-label={isEn() ? "Markdown formatting toolbar" : "Панель форматирования Markdown"}>
  <button
    class="tb-btn"
    class:active={isFullscreen}
    onclick={onToggleFullscreen}
    title={isEn() ? "Fullscreen mode" : "Полноэкранный режим"}
  >
    <Icon name={isFullscreen ? "minimize" : "maximize"} size={14} />
  </button>

  <span class="tb-sep"></span>

  <div
    class="tb-pop-wrap"
    use:popoverScope={{
      id: "editor-heading-pop",
      open: headingMenuOpen,
      close: () => (headingMenuOpen = false),
    }}
  >
    <button
      class="tb-btn"
      onclick={() => (headingMenuOpen = !headingMenuOpen)}
      title={isEn() ? "Heading (H1–H3)" : "Заголовок (H1–H3)"}
    >
      <b>H</b>
    </button>
    {#if headingMenuOpen}
      <div class="heading-pop hairline-panel">
        <button onclick={() => insertHeading(1)}>H1 · {isEn() ? "Large" : "Крупный"}</button>
        <button onclick={() => insertHeading(2)}>H2 · {isEn() ? "Section" : "Раздел"}</button>
        <button onclick={() => insertHeading(3)}>H3 · {isEn() ? "Subsection" : "Подраздел"}</button>
      </div>
    {/if}
  </div>

  <button class="tb-btn" onclick={() => wrapSelection("**")} title={isEn() ? "Bold" : "Жирный"}><b>B</b></button>
  <button class="tb-btn mark-btn" onclick={() => wrapSelection("==")} title={isEn() ? "Highlight" : "Выделить цветом (маркер)"}>
    <span>A</span>
  </button>

  <span class="tb-sep"></span>

  <button class="tb-btn" onclick={() => prefixLines("- [ ] ")} title={isEn() ? "Checklist" : "Чек-лист"}><Icon name="check-square" size={14} /></button>
  <button class="tb-btn" onclick={() => prefixLines("- ")} title={isEn() ? "Bulleted list" : "Маркированный список"}><Icon name="list" size={14} /></button>
  <button class="tb-btn" onclick={() => prefixLines("", true)} title={isEn() ? "Numbered list" : "Нумерованный список"}>1.</button>

  <span class="tb-sep"></span>

  <button class="tb-btn" onclick={() => wrapSelection("*")} title={isEn() ? "Italic" : "Курсив"}><i>I</i></button>
  <button class="tb-btn" onclick={() => wrapSelection("<u>", "</u>")} title={isEn() ? "Underline" : "Подчёркнутый"}><u>U</u></button>
  <button class="tb-btn" onclick={() => wrapSelection("~~")} title={isEn() ? "Strikethrough" : "Зачёркнутый"}><s>S</s></button>
  <button class="tb-btn" onclick={() => insertText("\n---\n")} title={isEn() ? "Divider" : "Разделитель"}>—</button>
  <button class="tb-btn" onclick={insertNow} title={isEn() ? "Insert date and time" : "Вставить дату и время"}><Icon name="clock" size={14} /></button>

  <span class="tb-sep"></span>

  <button class="tb-btn" onclick={() => wrapSelection("[", "](https://)", isEn() ? "link" : "ссылка")} title={isEn() ? "Link" : "Ссылка"}><Icon name="link" size={14} /></button>
  <button class="tb-btn mono" onclick={insertCode} title={isEn() ? "Code" : "Код"}>&lt;/&gt;</button>
  <button class="tb-btn" onclick={() => prefixLines("> ")} title={isEn() ? "Quote" : "Цитата"}>❞</button>

  <span class="tb-sep"></span>

  <button class="tb-btn" onclick={onAttachFile} title={isEn() ? "Attach file" : "Прикрепить файл"}><Icon name="paperclip" size={14} /></button>
  {#if onCollapse}
    <span class="tb-sep"></span>
    <button
      type="button"
      class="tb-btn"
      onclick={onCollapse}
      title={isEn() ? "Collapse formatting toolbar (all tabs)" : "Свернуть панель форматирования (во всех вкладках)"}
      aria-label={isEn() ? "Collapse formatting toolbar" : "Свернуть панель форматирования"}
    >
      <Icon name="chevron-down" size={14} />
    </button>
  {/if}
</div>

<style>
  .editor-toolbar {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-wrap: wrap;
    background: var(--bg-overlay);
    border: 1px solid var(--border-default);
    border-radius: 10px;
    padding: 4px 6px;
    box-shadow: var(--specular-shadow);
    position: relative;
  }
  .tb-btn {
    min-width: 26px;
    height: 26px;
    padding: 0 5px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--ink-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: background 0.12s, color 0.12s;
  }
  .tb-btn:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  .tb-btn.active {
    background: var(--accent-soft);
    color: var(--accent);
    border: 1px solid var(--accent-border);
  }
  .tb-btn.mono {
    font-family: var(--font-mono);
    font-size: 11px;
  }
  .mark-btn span {
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--ink-primary);
    padding: 0 4px;
    border-radius: 3px;
    font-weight: 700;
  }
  .tb-sep {
    width: 1px;
    height: 15px;
    background: var(--border-default);
    margin: 0 3px;
  }
  .tb-pop-wrap {
    position: relative;
  }
  .heading-pop {
    position: absolute;
    bottom: 32px;
    left: 0;
    z-index: 40;
    border-radius: 8px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    min-width: 136px;
  }
  .heading-pop button {
    text-align: left;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--ink-secondary);
  }
  .heading-pop button:hover {
    background: var(--bg-interactive);
    color: var(--ink-primary);
  }
  :global(html.is-mobile-ui) .editor-toolbar {
    width: 100%;
    max-width: 100%;
    flex-wrap: nowrap;
    overflow-x: auto;
    scrollbar-width: none;
    padding: 5px 6px;
    border-radius: 12px;
    border-color: var(--accent-border);
    background: var(--bg-elevated);
    box-shadow: 0 -2px 14px rgba(0, 0, 0, 0.4), 0 0 12px rgba(var(--accent-rgb), 0.22);
    gap: 2px;
    -webkit-overflow-scrolling: touch;
  }
  :global(html.is-mobile-ui) .editor-toolbar::-webkit-scrollbar {
    display: none;
  }
  :global(html.is-mobile-ui) .tb-btn {
    min-width: 34px;
    height: 34px;
    flex-shrink: 0;
    font-size: 13px;
  }
</style>
