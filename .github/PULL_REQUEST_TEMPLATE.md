## Summary
<!-- Briefly describe what this PR changes and why -->

## Affected Areas
- [ ] Rust core / sync proto / sync server / CLI
- [ ] Desktop shell (Tauri / Windows)
- [ ] Android native layer (Kotlin / XML / Gradle)
- [ ] Svelte 5 UI
- [ ] Docs (EN + RU mirror)

## Verification Checklist
- [ ] `cargo test --workspace --exclude ticklite --no-fail-fast` passes
- [ ] `npm --prefix ui run check` and `npm --prefix ui run build` pass
- [ ] UI strings updated in both EN and RU (if applicable)
- [ ] AI safety invariants preserved (`Core Delete Ban`, `ai_protected`, Proposal-First Diff)
- [ ] No personal data, tokens, `*.db`, `*.apk`, `*.jks`, or local paths added
