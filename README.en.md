# LONGWAVE

*English | [中文](README.md)*

**Minimal, local-first, cross-platform AI terminal.** Powered by Tauri + Rust, with a self-hosted Longwave Station for seamless multi-device sync.

> Website: <https://longwave.buliugu.cloud> · Source: <https://github.com/buliugu-labs/LONGWAVE>

## Two Lines

| Line | What it is | Directory |
|---|---|---|
| **Longwave Terminal** | Cross-platform AI client for Windows desktop (Tauri + Rust) and Android. Minimal UI, local-first — your data stays yours | `terminal/` |
| **Longwave Station** | Self-hosted data hub (Rust): WebDAV sync, admin console, AI proxy, account engine. One small host or NAS is enough | `station/` |

## Features

- **Multi-device sync**: Terminal ↔ Station LiveSync over WebDAV — push, pull and conflict handling out of the box
- **Local-first, data sovereignty**: conversations, settings and attachments live on your own server, physically isolated per account
- **AI proxy**: provider keys stay on the station; terminals never hold them. `/v1` speaks the OpenAI chat dialect + SSE streaming
- **Admin console**: `/admin` for users, tokens, files, logs and AI engines; first-run web registration for the first administrator
- **Account engine**: in LW terminal mode, conversation trees, MCP tools, memory and attachments all run on the station — the terminal is just UI
- **One-command deployment**: Windows MSI, Debian package and Docker image — install and go

## Quick Start

**Terminal**: grab the package for your platform (Windows / Android) from [Releases](https://github.com/buliugu-labs/LONGWAVE/releases). Then enter your station address and access token under Settings → Account.

**Station**:

```bash
# Debian / Ubuntu
sudo dpkg -i longwave-station_<version>_amd64.deb

# or Docker
docker run -d --name longwave-station -p 19080:19080 -v /path/to/data:/data longwave-station:<version>
```

For detailed deployment (HTTPS reverse proxy, NAS, auto-start), see [station/README.md](station/README.md).

## Repository Layout

| Directory | Contents |
|---|---|
| `station/` | Longwave Station server (Rust): WebDAV `/dav`, admin console `/admin`, AI proxy `/v1`, account engine `/api`; packaging scripts under `station/scripts/` |
| `terminal/` | Longwave Terminal client: `longwave/` is the Rust workspace (engine crates + web-ui + android), `src-tauri/` the desktop shell, `tools/` auxiliary tools |
| `site/` | Static website (zero dependencies, zero build — copy the directory to deploy) |

## Docs

- [station/README.md](station/README.md) — deployment, configuration, admin / AI proxy / engine / WebDAV APIs
- [station/STATION_PLAN.md](station/STATION_PLAN.md) — roadmap and decision records (D1–D23)
- [station/LIVE_SYNC_PROTOCOL.md](station/LIVE_SYNC_PROTOCOL.md) — LiveSync protocol

## License

MIT (see [LICENSE](LICENSE) / [NOTICE](NOTICE)). Engine snapshots under `station/vendor/lw-*` are MIT-licensed upstream snapshots; attribution lives in each directory.
