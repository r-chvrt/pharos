<div align="center">

# Pharos

**A desktop client for Windows and Linux that keeps your Linux servers in one window: a tray app for Prometheus health, and an SSH console with SFTP, Docker and commands across servers.**

[![CI](https://img.shields.io/github/actions/workflow/status/r-chvrt/pharos/ci.yml?branch=main&label=CI&logo=github)](https://github.com/r-chvrt/pharos/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/r-chvrt/pharos?sort=semver&label=release)](https://github.com/r-chvrt/pharos/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/r-chvrt/pharos/total)](https://github.com/r-chvrt/pharos/releases)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-0078D6)](#install)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](#tech-stack)
[![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)](#tech-stack)
[![Rust](https://img.shields.io/badge/Rust-stable-000000?logo=rust&logoColor=white)](#tech-stack)
[![Bun](https://img.shields.io/badge/Bun-1.3+-f472b6?logo=bun&logoColor=white)](#tech-stack)

[Français](README.fr.md) · [User guide](https://r-chvrt.github.io/pharos/) · [Changelog](CHANGELOG.md) · [Issues](https://github.com/r-chvrt/pharos/issues)

<img src="docs/screenshots/console-en.png" alt="Pharos demo with two SSH sessions in the Connections sidebar and the Docker tab open" width="100%">

</div>

Pharos does two jobs in one small desktop app. It shows the health of your machines at a glance, fed by Prometheus and `node_exporter`, and it keeps a server console one click away: SSH terminal, SFTP browser, Docker view and commands across servers.

No agent to install on the servers, no database, no cloud account. Pharos only opens the HTTP and SSH connections you configure.

## Features

### Monitoring from the tray

<img src="docs/screenshots/tray-en.png" alt="Pharos tray window: overall status, then one card per server with CPU, RAM, load, network and disks" width="220" align="right">

- **Tray icon** whose color gives the overall state: OK, warning, critical or offline.
- **Quick overview** with one card per server: CPU, memory, load, network and disks, with 15 min, 1 h or 6 h sparklines.
- **Desktop widget** that stays on screen, with the status only or the metrics of the servers you pick.
- **Several Prometheus sources**, or one aggregator such as promxy. Servers are discovered, then renamed or hidden.
- **Health rules** computed in Rust. A server that Prometheus no longer reports is shown offline, never assumed healthy.

<br clear="right">

### Server console

Open and manage your sessions in the Connections sidebar, then choose a tool in the horizontal row. Each open session keeps its active tool. Notifications appear in the lower right.

- **SSH terminal** with several simultaneous sessions, managed from the sidebar, and keyboard shortcuts.
- **SFTP browser**: browse, download, preview text and JSON up to 1 MiB. Uploads, including drag and drop, only when enabled for the server.
- **Docker**: container states, health and logs, start / stop / restart after confirmation, and logs of up to 12 containers merged in one view.
- **Metrics view** for a server linked to a Prometheus probe: CPU, memory and network over 1 h, 6 h or 24 h.
- **Commands across servers**: one command, one result per server, saved server groups, retry on the failed servers, local history.
- **Event log** that lists recent Docker, monitoring and SSH alerts in compact rows.
- **Import from `~/.ssh/config`**: you review and tick each server before it is created.
- **Jump servers (ProxyJump)**: reach a server through up to four other saved servers, in order. Off by default.

### Security

- Passwords, passphrases and tokens live in the system vault (Windows Credential Manager, Secret Service on Linux), never in the config file.
- The SSH host key is confirmed on first connection, then pinned; a different key is refused. Behind a jump server, every key must already be pinned, and root accounts cannot be jump servers.
- `root` login is off by default and audited. Docker actions are never offered on a root account. `sudo` runs on one server at a time, with the password typed each time and never stored.
- Optional console lock, export without secrets, no agent forwarding, X11 or port forwarding.
- Optional in-app update: the package comes from the latest GitHub release and is installed only if its SHA-256 matches `SHA256SUMS.txt`, after your click.

Interface in English, French, Spanish, German, Brazilian Portuguese, Italian and Dutch.

## Install

Download the file for your system from the [latest release](https://github.com/r-chvrt/pharos/releases/latest), and check it against `SHA256SUMS.txt`. Later versions can be downloaded and checked from **Settings → General** once update notices are on.

| System | File | Notes |
|---|---|---|
| Windows 10 / 11, x64 | `Pharos_x.y.z_x64-setup.exe` | Per-user install, no administrator rights |
| Debian 12, Ubuntu 22.04 or later | `Pharos_x.y.z_amd64.deb` | `sudo apt install ./Pharos_x.y.z_amd64.deb` |
| Other Linux, x64 | `Pharos_x.y.z_amd64.AppImage` | `chmod +x`, then run it |

On Linux, Pharos needs WebKitGTK 4.1, a Secret Service (GNOME Keyring or KWallet) and a tray with AppIndicator support. Monitoring needs a Prometheus endpoint with `node_exporter`; the console only needs SSH.

**Getting started:** open **Settings** from the tray icon, add a Prometheus source to start monitoring, or an SSH server to open the console. The [user guide](https://r-chvrt.github.io/pharos/) covers each step.

## Tech stack

| Layer | Technology |
|---|---|
| Desktop shell | [Tauri 2](https://tauri.app): tray, windows, autostart |
| Interface | [Svelte 5](https://svelte.dev), TypeScript (strict), hand-written CSS, [xterm.js](https://xtermjs.org) |
| Core | Rust crate `pharos-core`: `reqwest` for Prometheus, `russh` and `russh-sftp` for SSH and SFTP, `tokio` |
| Secrets | `keyring`, over the Windows Credential Manager or the Linux Secret Service |
| Build and tests | Bun, `bun test`, `cargo test`, GitHub Actions for CI and releases |

## How this project is built

Pharos is an AI-driven project, not a vibe-coded app. I'm a DevOps engineer: I write part of the code myself and orchestrate the rest, built by AI agents under my direction. Nothing reaches `main` without a merge request, a code review, automated tests and a CI build on Windows and Linux.

## Contributing and license

Read the [contribution guide](CONTRIBUTING.md) before you [report a bug](https://github.com/r-chvrt/pharos/issues/new?template=bug_report.yml), [suggest a feature](https://github.com/r-chvrt/pharos/issues/new?template=feature_request.yml) or [prepare a pull request](.github/PULL_REQUEST_TEMPLATE.md). See the [development guide](docs/development.md) for build and test instructions.

Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md).

[GNU GPL v3.0 or later](LICENSE).
