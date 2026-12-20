import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";

// BL-024: Suppress native WebView2 browser context menu globally across ALL TickLite windows
// (main, popout_*, window_dock, pomo-mini). Component `oncontextmenu` handlers call `e.preventDefault()`
// themselves and still receive events before bubble completion.
if (typeof window !== "undefined") {
  window.addEventListener("contextmenu", (e) => {
    e.preventDefault();
  });
}

mount(App, {
  target: document.getElementById("app")!,
});
