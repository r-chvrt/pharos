<div align="center">

# Pharos

**A native tray app for Windows and Linux that watches your Linux servers through Prometheus, with an SSH console built in.**

[![CI](https://img.shields.io/github/actions/workflow/status/r-chvrt/pharos/ci.yml?branch=main&label=CI&logo=github)](https://github.com/r-chvrt/pharos/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/r-chvrt/pharos?sort=semver&label=release)](https://github.com/r-chvrt/pharos/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/r-chvrt/pharos/total)](https://github.com/r-chvrt/pharos/releases)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-0078D6)](#requirements)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](#tech-stack)
[![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)](#tech-stack)
[![Rust](https://img.shields.io/badge/Rust-stable-000000?logo=rust&logoColor=white)](#tech-stack)
[![Bun](https://img.shields.io/badge/Bun-1.3-f472b6?logo=bun&logoColor=white)](#tech-stack)

[Français](README.fr.md) · [Changelog](CHANGELOG.md) · [Issues](https://github.com/r-chvrt/pharos/issues)

</div>

Pharos lives in the Windows or Linux notification area and does two jobs in one small app: it shows the health of your machines at a glance, fed by Prometheus and `node_exporter`, and it keeps a server console — SSH terminal, SFTP browser, Docker view — one click away.

It is a single-user desktop tool: no agent to install on the servers, no database, no cloud account. Nothing leaves your network except the HTTP and SSH connections you configure yourself.

<p align="center">
  <img src="docs/screenshots/tray-en.png" alt="Pharos notification area window: overall status, then one card per server with CPU, RAM, load, network and disks" width="396">
</p>

## How this project is built

Pharos is an AI-driven project, not a vibe-coded app. I'm a DevOps engineer: I write part of the code myself and orchestrate the rest, built by AI agents under my direction. Nothing reaches `main` without a merge request, a code review, automated tests and a CI build on Windows and Linux.

## Features

### Monitoring at a glance

- **Tray icon** with a coloured dot for the overall state (OK, warning, critical, offline) and a tooltip summary. Right-click for *Open*, *Show/hide widget*, *Settings*, *Refresh*, *Quit*.
- **Lightweight flyout** that closes when it loses focus, unless you pin it. Sparklines over 15 minutes, 1 hour or 6 hours, drawn in SVG.
- **Desktop widget**: a small floating window you can drag anywhere; its position is remembered. Two modes — status only, or CPU / RAM / disk per selected host — plus always-on-top.
- **Multiple Prometheus sources**: add, enable, test and remove endpoints; `node_exporter` instances are discovered automatically, then renamed with aliases or hidden.
- **Health rules** evaluated in Rust from `up`, CPU, load, memory, filesystems and network counters. A host that Prometheus does not report is shown offline, never assumed healthy.

### Server console

- **SSH terminal** (xterm.js): one tab per server, resize, reconnect, Ctrl+Shift+C / Ctrl+Shift+V, no agent or X11 forwarding.
- **SFTP browser**, read-only by default: list, sort, breadcrumbs, download to a path you pick. Uploads exist only if you switch them on per server, never on a `root` session; the file is written to a temporary name and renamed at the end, so a failed transfer leaves the original intact.
- **Text preview** for `.env`, `.md`, `.yml`, `.json`, `.toml`, `.ini`, `.conf`, `.log`, `.sh`, `.xml`, `.csv`, `Dockerfile`, `Caddyfile`, `Makefile` and similar files: plain `<pre>`, no HTML rendering, searchable, capped at 1 MiB, never written to disk or local storage.
- **Docker tab**: container list with state, health and image, counters for running / stopped / healthy / unhealthy, and on-demand logs (100 to 1000 lines) fetched over the SSH session you already have. Read-only.
- **Group command**: one single-line command sent to the servers you tick, three at a time; an open terminal lends its connection, otherwise Pharos connects for the command (pinned host key and stored secret required) and disconnects right after, with a timeout per server (10 s to 5 min). A confirmation lists the servers first; each server gets its own result: status, exit code, output (last 256 KiB) and duration. No `root` account by default: an opt-in setting offers root servers that already meet the root policy (allowed, key only, pinned host key), never pre-selected, flagged in the confirmation and audited (never the command); without an open root terminal it needs the option that skips the 5-second countdown. A typed `sudo` is refused as a guard against mistakes, not as a security boundary (the account's rights on the server decide). After a timeout Pharos stops waiting, but the command may keep running on the server. Limits, identical in the interface and in Rust: a command is at most 4096 UTF-8 bytes, a saved command alias label at most 60 Unicode code points, and at most 50 aliases.
- **sudo, one server at a time**: offered only when `id -nG` lists the account in `sudo` or `wheel`. The password is asked on every run, sent to `sudo -S` on stdin (never on a command line), then wiped; it is never stored, logged or kept between runs (`sudo -k`). A wrong password ends the run, no retry loop.

### Security model

| Concern | How Pharos handles it |
|---|---|
| Secrets | SSH passphrases, SSH passwords and Prometheus tokens live in the system secret store (**Windows Credential Manager**, Secret Service on Linux: GNOME Keyring or KWallet), never in the config file, the logs or the frontend |
| Host identity | The server fingerprint is shown and must be confirmed on first connection, then pinned; a different key is **refused** with a side-by-side comparison |
| `root` login | Refused by default. Opt-in per server, key only, fingerprint entered in advance, 5-second countdown on every connection. An option can skip the countdown, never the rest. Every attempt is written to `audit.log` |
| Webview | Strict CSP, no `fs` or `dialog` capability: file dialogs and writes happen in Rust |
| Privileges | Docker access needs the SSH account to be in the `docker` group; Pharos never adds anyone to a group; `sudo` runs only on demand, with the password typed each time |
| Network | No agent forwarding, no X11 forwarding, no tunnels |

### Look and feel

- Manrope (bundled, no download), Inter, or the system font; four text sizes shared by every window and applied live.
- A self-drawn title bar blended into the theme (minimise, maximise, close) while the window edges stay resizable.
- Per-user NSIS installer, no administrator rights needed; installer available in French and English.

## Tech stack

| Layer | Technology |
|---|---|
| Desktop shell | [Tauri 2](https://tauri.app) — tray icon, window positioning, autostart, dialogs |
| Interface | [Svelte 5](https://svelte.dev) runes, TypeScript (strict), [Vite](https://vite.dev), hand-written CSS, no UI framework, no chart library |
| Terminal | [xterm.js](https://xtermjs.org) with the fit addon |
| Core (Rust) | `pharos-core` crate: `reqwest` for Prometheus, `russh` + `russh-sftp` for SSH and SFTP, `tokio`, `serde`, `thiserror` |
| Secrets | `keyring` crate over the Windows Credential Manager or the Linux Secret Service |
| Tests | `bun test` for the frontend, `cargo test` for the core (with a mock Prometheus HTTP server) |
| Build | Bun for the frontend, `cargo tauri build` and NSIS for the installer, GitHub Actions for CI and releases |

## Requirements

- **Windows 10 or 11, x64.** WebView2 is preinstalled on Windows 11 and installed by the installer on Windows 10.
- **Linux x64** (`.deb` package for Debian 12, Ubuntu 22.04 and later; AppImage for other distributions): WebKitGTK 4.1, a secret service (GNOME Keyring or KWallet) to keep passwords, and an AppIndicator-compatible tray. On GNOME, install the "AppIndicator and KStatusNotifierItem Support" extension.
- A **Prometheus** (or compatible) endpoint exposing `node_exporter` metrics, if you want monitoring. The server console only needs SSH.
- To build from source: Rust stable, Bun 1.3+, the [Tauri prerequisites](https://tauri.app/start/prerequisites/) (MSVC build tools) and NSIS, which `cargo tauri build` fetches for you. On Linux: `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libdbus-1-dev`, `libssl-dev`.

## Install

The files are attached to the [latest release](https://github.com/r-chvrt/pharos/releases/latest), with their checksums in `SHA256SUMS.txt`.

- **Windows**: run `Pharos_x.y.z_x64-setup.exe`. The install is per user, no administrator rights.
- **Debian, Ubuntu**: `sudo apt install ./Pharos_x.y.z_amd64.deb`.
- **Other distributions**: `chmod +x Pharos_x.y.z_amd64.AppImage`, then run it.

### Getting started

Open Pharos from the notification area, then open **Settings**.

1. In **Monitoring**, add a Prometheus source and test the connection to discover servers. One address is enough when an aggregator such as promxy combines several sources. Under **Monitored servers**, choose which servers appear in the widget and which contribute alerts to the summary.
2. In **SSH servers**, add a server. On first connection, check the host key fingerprint against a trusted source before saving it. If Prometheus reports this server, select its **Prometheus probe** in the server settings.
3. **General** includes language, appearance, security and import/export. French, English, Spanish, German, Brazilian Portuguese, Italian and Dutch are available. The notification area menu follows that choice.
4. **Terminal & files** contains terminal and SFTP transfer settings.

> **Updating from a build older than the published 0.2.0**: the application identifier changed once, before the first release (`io.github.r-chvrt.pharos`). Uninstall the previous build first: the configuration starts from a new folder and SSH passwords or passphrases must be entered again once.

## Build from source

```sh
bun install
bun run dev        # web preview on http://localhost:1420
bun tauri dev      # desktop app with the tray icon
bun tauri build    # NSIS installer (Windows) or deb and AppImage packages (Linux) in target/release/bundle
```

Checks, the same ones CI runs:

```sh
bun run check
bun test
cargo fmt --all -- --check
cargo clippy -p pharos-core --all-targets -- -D warnings
cargo test -p pharos-core
```

## Configuration

- Settings are stored in `config.json` inside the application folder (`%APPDATA%\io.github.r-chvrt.pharos` on Windows, `~/.config/io.github.r-chvrt.pharos` on Linux): Prometheus sources, SSH servers, widget position, theme.
- Secrets are **not** in that file: they are read from the system secret store (Windows Credential Manager or Linux Secret Service) under a per-server key.
- `audit.log`, next to the configuration, records `root` connection attempts (date, server, host — never a command, a path or a secret).
- **Export / import**: the SSH servers, the app settings or both, as JSON, YAML or plain `path = value` text (1 MiB max). No secret is ever exported (passwords, passphrases, tokens and keys stay in the Credential Manager). An import never grants anything: root access, the root confirmation skip and uploads are kept only when the same server already has them on this PC, the global root options are neither exported nor imported, and a root server not already allowed is left out and listed. *Merge* adds and updates; *Replace* also removes the servers, sources and aliases missing from the file.

## Versioning and releases

Pharos follows [Semantic Versioning](https://semver.org): `MAJOR.MINOR.PATCH`.

**One source of truth.** The `version` field in `package.json` is the only place a version is written. `src-tauri/tauri.conf.json` reads it directly and `src-tauri/Cargo.toml` mirrors it.

**A tag is a release.** Pushing a tag named `v` followed by the exact `package.json` version is what publishes a version:

| Tag | Meaning |
|---|---|
| `v0.3.0` | New features |
| `v0.3.1` | Bug fixes only |
| `v1.0.0` | First stable release |
| `v0.4.0-rc.1` | Release candidate, published as a pre-release |

Steps for a release:

```sh
# 1. bump the version in package.json and in src-tauri/Cargo.toml
# 2. update CHANGELOG.md
git add package.json src-tauri/Cargo.toml CHANGELOG.md
git commit -m "chore(release): v0.3.0"
git tag -a v0.3.0 -m "Pharos v0.3.0"
git push origin main v0.3.0
```

The **Release** workflow then refuses a tag that does not match `package.json`, builds the NSIS installer and publishes a GitHub Release with the installer attached and the notes generated from the commits. Builds that are not tagged are versioned `X.Y.Z+<build number>` and stay as CI artifacts.

## Project layout

| Path | Content |
|---|---|
| `src/` | Svelte 5 and TypeScript interface, one component tree for the flyout, the widget and the console |
| `src-tauri/` | Tauri shell: tray, windows, IPC commands, Windows and Linux integration |
| `crates/pharos-core/` | Platform-independent Rust: configuration, Prometheus client, health rules, SSH and SFTP, Docker commands — compiles and tests on Linux |
| `scripts/generate-icons.py` | Reproducible PNG/ICO icon generator, no external dependency |
| `.github/workflows/` | CI on push and pull request, release on tag |

## Contributing

Issues and pull requests are welcome. Keep identifiers and comments in English, follow the existing layout, and run the checks above before opening a pull request. A new behaviour comes with a test; a user-visible change updates `CHANGELOG.md`.

## License

[GNU GPL v3.0 or later](LICENSE). Any modified version you distribute must stay under the same license, with its source code.
