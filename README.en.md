# LONGWAVE

*English | [中文](README.md)*

**Minimal, local-first, cross-platform AI terminal.** Powered by Tauri + Rust, with a self-hosted Longwave Station for seamless multi-device sync.

> Website: <https://longwave.buliugu.asia> (IPv6 backup: <https://longwave.buliugu.cloud:8080>) · Source: <https://github.com/buliugu-labs/LONGWAVE>

## Versioning

Version numbers follow `X.Y.Z`:

- **X**: protocol changes
- **Y**: major features, critical fixes
- **Z**: minor features, minor-to-moderate bug fixes

Digits only ever go up and accumulate: when X or Y is bumped, the lower digits are kept as-is rather than reset to zero (e.g., after 1.6.13, the next Y bump is 1.7.13, not 1.7.0).

Increments can accumulate across releases: version bumps from multiple changes may be rolled into the next release, and intermediate versions need not each be shipped (skip-release precedent: 1.0.0→1.2.4→1.6.12→1.8.14→1.9.14→1.9.18).

## Two Lines

| Line | What it is | Directory |
|---|---|---|
| **Longwave Terminal** | Cross-platform AI client for Windows desktop (Tauri + Rust) and Android. Two modes: **Terminal mode** (the primary one — connects to the station for real-time sync and multi-device sharing) and **ONLY mode** (fully standalone — everything except station connection and real-time sync; data stays on your machine) | `terminal/` |
| **Longwave Station** | Self-hosted data hub (Rust): WebDAV sync, admin console, AI proxy, account engine. One small host or NAS is enough | `station/` |

## Features

- **Multi-device sync**: Terminal ↔ Station LiveSync over WebDAV — push, pull and conflict handling out of the box
- **Local-first, data sovereignty**: conversations, settings and attachments live on your own server, physically isolated per account
- **AI proxy**: provider keys stay on the station; terminals never hold them. `/v1` speaks the OpenAI chat dialect + SSE streaming
- **Admin console**: `/admin` for users, tokens, files, logs and AI engines; first-run web registration for the first administrator
- **Account engine**: in Terminal mode, conversation trees, MCP tools, memory and attachments all run on the station — the terminal is just UI
- **Two modes**: Terminal mode connects to your station (real-time sync, shared across devices, engine runs server-side); ONLY mode runs fully standalone with all data local
- **One-command deployment**: Windows MSI, Debian package and Docker image — install and go

## Quick Start

**Terminal**: grab the package for your platform (Windows / Android) from [Releases](https://github.com/buliugu-labs/LONGWAVE/releases). No station required — ONLY mode runs standalone; to sync across devices, enter your station address and access token under Settings → Account to switch to Terminal mode.

**Station**:

```bash
# Debian / Ubuntu
sudo dpkg -i longwave-station_<version>_amd64.deb
```

For Docker (NAS / VPS) deployment and detailed configuration (HTTPS reverse proxy, auto-start), see [station/README.md](station/README.md).

## Repository Layout

| Directory | Contents |
|---|---|
| `station/` | Longwave Station server (Rust): WebDAV `/dav`, admin console `/admin`, AI proxy `/v1`, account engine `/api`; packaging scripts under `station/scripts/` |
| `terminal/` | Longwave Terminal client: `longwave/` is the Rust workspace (engine crates + web-ui + android), `src-tauri/` the desktop shell, `tools/` auxiliary tools |

## Docs

- [station/README.md](station/README.md) — deployment, configuration, admin / AI proxy / engine / WebDAV APIs
- [station/STATION_PLAN.md](station/STATION_PLAN.md) — roadmap and decision records (D1–D23)
- [station/LIVE_SYNC_PROTOCOL.md](station/LIVE_SYNC_PROTOCOL.md) — LiveSync protocol

## License

MIT (see [LICENSE](LICENSE) / [NOTICE](NOTICE)). Engine snapshots under `station/vendor/lw-*` are MIT-licensed upstream snapshots; attribution lives in each directory.
