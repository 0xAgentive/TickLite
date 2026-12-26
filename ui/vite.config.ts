import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

let appVersion = "0.7.1";
try {
  const conf = JSON.parse(
    readFileSync(resolve(__dirname, "../src-tauri/tauri.conf.json"), "utf8"),
  ) as { version?: string };
  if (conf.version) appVersion = conf.version;
} catch (err) {
  console.warn("[vite] failed to read tauri.conf.json version:", err);
}

export default defineConfig({
  plugins: [svelte()],
  define: {
    __APP_VERSION__: JSON.stringify(appVersion),
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
  },
  build: {
    target: "es2022",
    minify: "esbuild",
    sourcemap: false,
  },
});
