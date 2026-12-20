# Security Policy

## Local-First Threat Model
TickLite is designed so user data remains under owner control:
- **Local storage:** SQLite databases stay on-device (`%LOCALAPPDATA%\app.ticklite.client\ticklite.db` on Windows, internal app storage on Android).
- **Optional VPS sync:** runs strictly on a loopback port (`127.0.0.1:3202`) behind a TLS reverse proxy, with isolated per-tenant databases, token hashing (`SHA-256`), hardened `systemd` sandboxing (`NoNewPrivileges=true`, `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`), and memory caps (`48M`/`96M`).
- **AI Agent safety:** operates strictly in **Proposal-First** mode — models cannot directly execute database writes. A deterministic Rust validator enforces the **Core Delete Ban** (blocking 11 destructive operation types), **`ai_protected` Shield** (excluding protected lists, tags, and tasks from model context and mutations), and **atomic rollback snapshots** (`agent_run_snapshots`).
- **MCP HTTP endpoint:** binds exclusively to `127.0.0.1:38451`, defaults to read-only, and supports Bearer authentication.
- **Zero-secret repository policy:** no passwords, API keys, Bearer tokens, signing keystores (`*.jks`), or user databases are stored in Git.

## Reporting a Vulnerability
Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories**:
1. Go to the **Security** tab of `https://github.com/0xAgentive/TickLite`.
2. Click **Report a vulnerability**.
3. Include a clear description, affected component/version, reproduction steps, and potential impact.

Do not include real user data, private tokens, or live VPS credentials in your report.

## Supported Versions
| Version | Supported |
|---|---|
| `0.1.x` | Yes |
