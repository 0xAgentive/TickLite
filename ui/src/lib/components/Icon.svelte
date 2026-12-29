<script lang="ts">
  interface Props {
    name: string;
    size?: number;
    strokeWidth?: number;
    color?: string;
    filled?: boolean;
    className?: string;
  }

  let {
    name,
    size = 16,
    strokeWidth = 1.6,
    color = "currentColor",
    filled = false,
    className = "",
  }: Props = $props();
</script>

<svg
  class="tl-icon {className}"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill={filled ? color : "none"}
  stroke={color}
  stroke-width={strokeWidth}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#if name === "check-square"}
    <rect x="3.5" y="3.5" width="17" height="17" rx="4" />
    <path d="M8.5 12.2l2.4 2.4 4.8-5.1" fill="none" stroke={filled ? "var(--bg-canvas)" : color} />
  {:else if name === "calendar"}
    <rect x="3.5" y="4.5" width="17" height="16" rx="3" />
    <path d="M3.5 9.5h17M8 2.8v3.2M16 2.8v3.2" />
  {:else if name === "calendar-week"}
    <rect x="3.5" y="4.5" width="17" height="16" rx="3" />
    <path d="M3.5 9.5h17M8 2.8v3.2M16 2.8v3.2M8 14h2M14 14h2M8 17.5h5" />
  {:else if name === "calendar-plus"}
    <rect x="3.5" y="4.5" width="17" height="16" rx="3" />
    <path d="M3.5 9.5h17M8 2.8v3.2M16 2.8v3.2M12 12.5v5M9.5 15h5" />
  {:else if name === "pomodoro" || name === "focus"}
    <circle cx="12" cy="13" r="8" />
    <path d="M12 9.5v4l2.6 1.5M9.5 3.5h5M12 3.5v1.5" />
  {:else if name === "habits" || name === "repeat"}
    <path d="M17 2.5l3 3-3 3" />
    <path d="M4 11V9a3.5 3.5 0 0 1 3.5-3.5H20" />
    <path d="M7 21.5l-3-3 3-3" />
    <path d="M20 13v2a3.5 3.5 0 0 1-3.5 3.5H4" />
  {:else if name === "search"}
    <circle cx="11" cy="11" r="6.8" />
    <path d="M16.2 16.2L20.5 20.5" />
  {:else if name === "settings"}
    <circle cx="12" cy="12" r="3.2" />
    <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
  {:else if name === "sun"}
    <circle cx="12" cy="12" r="4.2" />
    <path d="M12 2.5v2M12 19.5v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2.5 12h2M19.5 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
  {:else if name === "sunrise"}
    <path d="M12 3v5M5.2 10.2l1.4 1.4M18.8 10.2l-1.4 1.4M3 16.5h18M7 20h10" />
    <path d="M8 16.5a4 4 0 0 1 8 0" />
  {:else if name === "moon"}
    <path d="M20.2 14.5A8.2 8.2 0 0 1 9.5 3.8a8.5 8.5 0 1 0 10.7 10.7z" />
  {:else if name === "inbox"}
    <path d="M4 13h4.5l1.5 2.5h4l1.5-2.5H20" />
    <path d="M5.4 5.5A2 2 0 0 1 7.3 4h9.4a2 2 0 0 1 1.9 1.5L20 13v5.5A2 2 0 0 1 18 20.5H6a2 2 0 0 1-2-2V13l1.4-7.5z" />
  {:else if name === "note" || name === "file-text"}
    <path d="M6.5 3.5h8l4 4V19a1.5 1.5 0 0 1-1.5 1.5h-10A1.5 1.5 0 0 1 5.5 19V5A1.5 1.5 0 0 1 7 3.5z" />
    <path d="M14 3.5v4.5h4.5M8.5 12h7M8.5 15.5h5" />
  {:else if name === "layers"}
    <path d="M12 3.5L3.5 8 12 12.5 20.5 8 12 3.5z" />
    <path d="M3.5 12.5L12 17l8.5-4.5M3.5 16.8L12 21l8.5-4.2" />
  {:else if name === "list"}
    <path d="M8.5 6.5h12M8.5 12h12M8.5 17.5h12M4 6.5h.5M4 12h.5M4 17.5h.5" />
  {:else if name === "tag"}
    <path d="M20.2 12.6L12.6 20.2a2 2 0 0 1-2.8 0L3.5 13.9V4.5a1 1 0 0 1 1-1h9.4l6.3 6.3a2 2 0 0 1 0 2.8z" />
    <circle cx="8" cy="8" r="1.2" fill={color} stroke="none" />
  {:else if name === "pin"}
    <path d="M14.5 3.5l6 6-3 3-1 4.5-3.5-3.5-5.5 5.5L6.5 18l5.5-5.5L8.5 9l4.5-1 1.5-4.5z" />
  {:else if name === "check-circle"}
    <circle cx="12" cy="12" r="8.5" />
    <path d="M8.5 12.2l2.4 2.4 4.8-5.1" />
  {:else if name === "x-circle" || name === "ban"}
    <circle cx="12" cy="12" r="8.5" />
    <path d="M6.2 6.2l11.6 11.6" />
  {:else if name === "trash"}
    <path d="M4.5 6.5h15M9.5 6.5V4.5a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v2M6.5 6.5l1 13a1.5 1.5 0 0 0 1.5 1.5h6a1.5 1.5 0 0 0 1.5-1.5l1-13M10 10.5v6M14 10.5v6" />
  {:else if name === "chevron-right"}
    <path d="M9 6l6 6-6 6" />
  {:else if name === "chevrons-right"}
    <path d="M6 7l5 5-5 5M13 7l5 5-5 5" />
  {:else if name === "chevrons-left"}
    <path d="M18 7l-5 5 5 5M11 7l-5 5 5 5" />
  {:else if name === "chevron-down"}
    <path d="M6 9l6 6 6-6" />
  {:else if name === "chevron-left"}
    <path d="M15 6l-6 6 6 6" />
  {:else if name === "chevron-up"}
    <path d="M6 15l6-6 6 6" />
  {:else if name === "flag"}
    <path d="M5.5 21V4.5m0 0h11l-2.2 4.2 2.2 4.3h-11" />
  {:else if name === "subtask"}
    <path d="M6 4v10a2 2 0 0 0 2 2h9" />
    <path d="M14 13l3 3-3 3" />
  {:else if name === "link"}
    <path d="M10 13a5 5 0 0 0 7.1.2l2-2a5 5 0 0 0-7.1-7.1l-1.1 1.1" />
    <path d="M14 11a5 5 0 0 0-7.1-.2l-2 2a5 5 0 0 0 7.1 7.1l1.1-1.1" />
  {:else if name === "folder"}
    <path d="M3.5 6.5A1.5 1.5 0 0 1 5 5h4.2l1.8 2H19a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5v-11z" />
  {:else if name === "copy"}
    <rect x="8.5" y="8.5" width="11" height="11" rx="2" />
    <path d="M15.5 8.5V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7.5a2 2 0 0 0 2 2h2.5" />
  {:else if name === "external-link"}
    <path d="M14.5 4.5H19.5V9.5M10 14L19.5 4.5" />
    <path d="M18.5 13.5v4.5a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18V7A1.5 1.5 0 0 1 6 5.5h4.5" />
  {:else if name === "download"}
    <path d="M12 4v11M7.5 11.5L12 16l4.5-4.5M4.5 19.5h15" />
  {:else if name === "paperclip"}
    <path d="M21 11.2l-8.6 8.6a5 5 0 0 1-7.1-7.1l8.6-8.6a3.3 3.3 0 0 1 4.7 4.7l-8.6 8.6a1.7 1.7 0 0 1-2.4-2.4l8-8" />
  {:else if name === "sort"}
    <path d="M7.5 5v14M4 15.5L7.5 19l3.5-3.5M16.5 19V5M13 8.5L16.5 5 20 8.5" />
  {:else if name === "more-horizontal"}
    <circle cx="6" cy="12" r="1.2" fill={color} stroke="none" />
    <circle cx="12" cy="12" r="1.2" fill={color} stroke="none" />
    <circle cx="18" cy="12" r="1.2" fill={color} stroke="none" />
  {:else if name === "plus"}
    <path d="M12 5v14M5 12h14" />
  {:else if name === "close"}
    <path d="M6 6l12 12M18 6L6 18" />
  {:else if name === "clock"}
    <circle cx="12" cy="12" r="8.5" />
    <path d="M12 7.5v5l3.2 2" />
  {:else if name === "bell"}
    <path d="M18 9a6 6 0 1 0-12 0c0 5-2 6.5-2 6.5h16s-2-1.5-2-6.5" />
    <path d="M10.3 19.5a2 2 0 0 0 3.4 0" />
  {:else if name === "sliders"}
    <path d="M4 7h16M4 12h16M4 17h16" />
    <circle cx="9" cy="7" r="2" fill="var(--bg-elevated, #26242A)" />
    <circle cx="15" cy="12" r="2" fill="var(--bg-elevated, #26242A)" />
    <circle cx="10" cy="17" r="2" fill="var(--bg-elevated, #26242A)" />
  {:else if name === "palette"}
    <circle cx="12" cy="12" r="8.5" />
    <circle cx="9" cy="10" r="1" fill={color} stroke="none" />
    <circle cx="13.5" cy="8.5" r="1" fill={color} stroke="none" />
    <circle cx="15.5" cy="12.5" r="1" fill={color} stroke="none" />
    <circle cx="10" cy="14.8" r="1" fill={color} stroke="none" />
  {:else if name === "cloud"}
    <path d="M6.8 18.5h10.7a4 4 0 0 0 .5-8 5.5 5.5 0 0 0-10.7-1.4A4 4 0 0 0 6.8 18.5z" />
  {:else if name === "refresh"}
    <path d="M20 5v5h-5M4 19v-5h5" />
    <path d="M19.3 10A7.8 7.8 0 0 0 5.5 7.5L4 10M4.7 14a7.8 7.8 0 0 0 13.8 2.5L20 14" />
  {:else if name === "keyboard"}
    <rect x="3" y="6" width="18" height="12" rx="2.5" />
    <path d="M7 10h.5M10.5 10h.5M14 10h.5M17.5 10h.5M8 14h8" />
  {:else if name === "info"}
    <circle cx="12" cy="12" r="8.5" />
    <path d="M12 11.5v4.5M12 8h.01" />
  {:else if name === "maximize"}
    <path d="M15 4.5h4.5V9M9 19.5H4.5V15M19.5 4.5L14 10M4.5 19.5L10 14" />
  {:else if name === "minimize"}
    <path d="M4.5 9.5H9V5M19.5 14.5H15V19M9.5 9.5L4.5 4.5M14.5 14.5L19.5 19.5" />
  {:else if name === "play"}
    <polygon points="7,5 19,12 7,19" fill={color} stroke="none" />
  {:else if name === "pause"}
    <path d="M8.5 6v12M15.5 6v12" />
  {:else if name === "layout-list"}
    <path d="M9 6h11M9 12h11M9 18h11" />
    <rect x="4" y="5" width="2" height="2" rx="0.5" />
    <rect x="4" y="11" width="2" height="2" rx="0.5" />
    <rect x="4" y="17" width="2" height="2" rx="0.5" />
  {:else if name === "layout-kanban"}
    <rect x="4" y="5" width="4.5" height="14" rx="1" />
    <rect x="10" y="5" width="4.5" height="9" rx="1" />
    <rect x="16" y="5" width="4.5" height="12" rx="1" />
  {:else if name === "check"}
    <path d="M5 12.5l4.5 4.5L19 7" />
  {:else if name === "menu"}
    <path d="M4 7h16M4 12h16M4 17h16" />
  {:else if name === "arrow-up"}
    <path d="M12 19V5M6 11l6-6 6 6" />
  {:else if name === "arrow-down"}
    <path d="M12 5v14M6 13l6 6 6-6" />
  {:else if name === "arrow-left"}
    <path d="M19 12H5M11 6l-6 6 6 6" />
  {:else if name === "arrow-right"}
    <path d="M5 12h14M13 6l6 6-6 6" />
  {:else if name === "book"}
    <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" />
    <path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z" />
  {:else if name === "edit"}
    <path d="M12 20h9" />
    <path d="M16.5 3.5a2.12 2.12 0 1 1 3 3L7 19l-4 1 1-4 12.5-12.5z" />
  {:else if name === "terminal" || name === "cpu"}
    <polyline points="4 17 10 11 4 5" />
    <line x1="12" y1="19" x2="20" y2="19" />
  {:else if name === "window-group"}
    <rect x="3" y="4" width="12" height="10" rx="2" />
    <path d="M9 14v4a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2v-8a2 2 0 0 0-2-2h-4" />
  {:else if name === "shield"}
    <path d="M12 3.2L4.5 6.3v5.4c0 4.6 3.2 8.7 7.5 9.8 4.3-1.1 7.5-5.2 7.5-9.8V6.3L12 3.2z" />
  {:else if name === "sparkles" || name === "ai"}
    <path d="M12 3l1.7 4.6L18.3 9.3l-4.6 1.7L12 15.6l-1.7-4.6L5.7 9.3l4.6-1.7L12 3z" />
    <path d="M18.5 15.5l.8 2.1 2.1.8-2.1.8-.8 2.1-.8-2.1-2.1-.8 2.1-.8.8-2.1z" />
  {:else if name === "lock"}
    <rect x="4.5" y="10.5" width="15" height="10" rx="2.5" />
    <path d="M8 10.5V7.5a4 4 0 0 1 8 0v3" />
  {:else if name === "collapse-all"}
    <path d="M4 6h16M8 11l4 3 4-3M8 19l4-3 4 3" />
  {:else if name === "expand-all"}
    <path d="M4 12h16M8 8l4-3 4 3M8 16l4 3 4-3" />
  {:else if name === "rotate-ccw"}
    <path d="M3 10v5h5" />
    <path d="M3.5 14a8.5 8.5 0 1 0 2.5-6.5L3 10" />
  {:else if name === "bar-chart"}
    <path d="M4 20h16" />
    <rect x="5.5" y="12" width="3" height="6" rx="0.8" />
    <rect x="10.5" y="7" width="3" height="11" rx="0.8" />
    <rect x="15.5" y="4" width="3" height="14" rx="0.8" />
  {:else if name === "volume-2"}
    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
    <path d="M15.5 8.5a5 5 0 0 1 0 7M18.5 6a9 9 0 0 1 0 12" />
  {:else if name === "volume-x"}
    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
    <path d="M21 9l-6 6M15 9l6 6" />
  {:else if name === "headphones"}
    <path d="M3 18v-6a9 9 0 0 1 18 0v6" />
    <path d="M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z" />
  {:else if name === "archive"}
    <rect x="3" y="4" width="18" height="4" rx="1" />
    <path d="M5 8v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8M10 12h4" />
  {:else if name === "book-open"}
    <path d="M2 4.5h6a4 4 0 0 1 4 4V20a3 3 0 0 0-3-3H2z" />
    <path d="M22 4.5h-6a4 4 0 0 0-4 4V20a3 3 0 0 1 3-3h7z" />
  {:else if name === "folder-plus"}
    <path d="M3.5 6.5A1.5 1.5 0 0 1 5 5h4.2l1.8 2H19a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5v-11z" />
    <path d="M12 10.5v5M9.5 13h5" />
  {:else if name === "save"}
    <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" />
    <polyline points="17 21 17 13 7 13 7 21" />
    <polyline points="7 3 7 8 15 8" />
  {:else if name === "skip-forward"}
    <polygon points="5,5 15,12 5,19" fill={filled ? color : "none"} />
    <line x1="19" y1="5" x2="19" y2="19" />
  {:else if name === "square"}
    <rect x="6" y="6" width="12" height="12" rx="2" fill={filled ? color : "none"} />
  {:else if name === "crosshair"}
    <circle cx="12" cy="12" r="7" />
    <circle cx="12" cy="12" r="1.5" fill={color} stroke="none" />
    <path d="M12 2v4M12 18v4M2 12h4M18 12h4" />
  {:else if name === "camera"}
    <path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z" />
    <circle cx="12" cy="13" r="4" />
  {:else if name === "logout"}
    <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" />
    <polyline points="16 17 21 12 16 7" />
    <line x1="21" y1="12" x2="9" y2="12" />
  {:else if name === "panel-top"}
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <line x1="3" y1="9" x2="21" y2="9" />
  {:else if name === "jedi"}
    <path d="M19.5 4.5L10.2 13.8" stroke-width="2.1" />
    <path d="M19.5 4.5L10.2 13.8" stroke-width="0.9" opacity="0.55" />
    <path d="M7.2 12.6L11.4 16.8" />
    <path d="M9.1 14.9L4.7 19.3" stroke-width="2.2" />
    <circle cx="5.2" cy="5.6" r="1.2" fill={color} stroke="none" />
  {/if}
</svg>

<style>
  .tl-icon {
    display: inline-block;
    flex-shrink: 0;
    vertical-align: middle;
  }
</style>
