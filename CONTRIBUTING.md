# Contributing to TickLite

Thank you for your interest in contributing! TickLite is a local-first, privacy-focused workspace built across Rust, Tauri v2, Svelte 5, and Android Kotlin.

## Prerequisites
- **Rust** (`stable >= 1.82`) with `cargo`
- **Node.js** (`>= 20 LTS`) and `npm`
- **Windows Desktop:** Visual Studio Build Tools (C++) + WebView2 Runtime
- **Android (optional):** JDK 17+, Android SDK (`build-tools;36.0.0`, `platforms;android-36`), NDK `27.x`, and `rustup target add aarch64-linux-android`

## Workspace Layout
- `crates/ticklite-sync-proto/` — HLC timestamps, `SyncOp`, HTTP sync & AI Relay contracts
- `crates/ticklite-core/` — OS-agnostic SQLite WAL/FTS5 core, AI safety validator, MCP, Recurrence, SmartDate, Vault, Stats
- `crates/ticklite-sync-server/` — Multi-account Axum sync server
- `crates/ticklite-cli/` — CLI utilities & MCP `stdio` server
- `src-tauri/` — Tauri v2 shell (Windows Desktop + Android Rust bridge + Kotlin layer under `gen/android/app/src/main/java/app/ticklite/client/`)
- `ui/` — Svelte 5 (runes) + TypeScript + Vite frontend

## Local Verification
Run these checks before opening a pull request:

```bash
# Rust tests (core, proto, sync server, CLI)
cargo test --workspace --exclude ticklite --no-fail-fast

# Frontend typecheck and production build
npm --prefix ui ci
npm --prefix ui run check
npm --prefix ui run build
```

On Windows with WebView2 / MSVC installed, you can run the full workspace suite:
```powershell
cargo test --workspace --no-fail-fast
```

## Pull Request Checklist
1. Keep changes focused on a single feature or fix.
2. Follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`).
3. Maintain bilingual UI parity (English + Russian in `ui/src/lib/i18n.svelte.ts` and Android `res/values*/strings.xml`) for user-facing strings.
4. Preserve AI safety invariants (`Core Delete Ban`, `ai_protected` Shield, Proposal-First Diff, atomic undo snapshots).
5. Never commit personal data, tokens, `.env`, `*.db`, `*.apk`, `*.jks`, or local machine paths.
6. Verify CI passes on `rust-core` and `ui-check`.

By contributing, you agree to abide by the [Code of Conduct](CODE_OF_CONDUCT.md).
