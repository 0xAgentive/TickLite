import { EditorView } from "@codemirror/view";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";

export const precisionObsidianTheme = EditorView.theme(
  {
    "&": {
      color: "var(--ink-primary)",
      backgroundColor: "var(--bg-canvas)",
      fontFamily: "var(--font-sans)",
    },
    ".cm-content": {
      caretColor: "var(--accent-text)",
      padding: "12px 14px",
    },
    ".cm-cursor, .cm-dropCursor": {
      borderLeftColor: "var(--accent-text)",
      borderLeftWidth: "2px",
    },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection":
      {
        backgroundColor: "var(--accent-soft)",
      },
    ".cm-activeLine": {
      backgroundColor: "rgba(255, 255, 255, 0.03)",
    },
    ".cm-gutters": {
      backgroundColor: "var(--bg-canvas)",
      color: "var(--ink-muted)",
      border: "none",
      borderRight: "1px solid var(--border-subtle)",
    },
    ".cm-activeLineGutter": {
      backgroundColor: "var(--accent-soft)",
      color: "var(--ink-primary)",
    },
    ".cm-foldPlaceholder": {
      backgroundColor: "var(--bg-elevated)",
      border: "1px solid var(--border-default)",
      color: "var(--ink-secondary)",
    },
  },
  { dark: true },
);

export const precisionObsidianHighlight = HighlightStyle.define([
  { tag: t.heading, color: "var(--ink-primary)", fontWeight: "700" },
  { tag: t.strong, color: "var(--ink-primary)", fontWeight: "700" },
  { tag: t.emphasis, color: "var(--accent-text)", fontStyle: "italic" },
  { tag: t.strikethrough, textDecoration: "line-through", color: "var(--ink-muted)" },
  { tag: t.link, color: "var(--accent-text)", textDecoration: "underline" },
  { tag: t.url, color: "var(--info)" },
  { tag: t.quote, color: "var(--ink-secondary)", fontStyle: "italic" },
  { tag: t.monospace, fontFamily: "var(--font-mono)", color: "var(--accent-text)" },
  { tag: t.list, color: "var(--accent-text)", fontWeight: "700" },
  { tag: t.meta, color: "var(--ink-muted)" },
  { tag: t.keyword, color: "var(--accent-text)" },
  { tag: t.string, color: "var(--ok)" },
  { tag: t.comment, color: "var(--ink-muted)", fontStyle: "italic" },
]);

export const precisionEditorExtensions = [
  precisionObsidianTheme,
  syntaxHighlighting(precisionObsidianHighlight),
];
