# Development history

This file covers Pharos 0.2.0 to 0.7.0, the versions developed before the first
GitHub release. Their tags and packages are not published in this repository.

For 0.7.1 and later, see the [changelog](CHANGELOG.md).

## [0.7.0] - 2026-12-13

### Changed

- Console feedback now appears in dismissible toasts. Success messages expire automatically. Errors and Docker alerts can be dismissed individually.
- Settings have dedicated sections, native appearance selectors and a warning before leaving unsaved changes. SSH validation focuses the field to correct.
- Open, switch, reconnect, disconnect or close SSH sessions from the Connections sidebar. Tools stay in a horizontal row and each open session keeps its selected tool. Terminal controls are shown only on the Terminal tab. Opening a server from the event log now exits multi-container logs.
- Clearing the event log requires confirmation. Group commands focus Cancel first.

### Fixed

- SFTP explains empty roots and returns focus after preview. Cached metrics are labelled and log search distinguishes empty logs, unmatched filters and failed reads.
- Settings, the SSH form, Files and Metrics use consistent horizontal spacing.
- Docker adapts to narrow workspaces. Long command headers wrap and SSH warnings keep their contrast across themes.
- Late Docker responses no longer replace a newer selection or trigger alerts from a closed view.
- Locking the console blocks access to the event drawer and any open dialog.
- If settings fail to load at startup, the console explains the failure and offers a retry.

## [0.6.1] - 2026-12-11

### Changed

- The console event log now uses flat rows with severity bars, matching the server sidebar.
- Documentation: the README is back to a full presentation (badges, console screenshot first, smaller tray screenshot, features, install table), the GitHub Pages guide has a header, section cards and a light and dark theme, and both guides gain a “New in 0.6” section.
- Documentation: the console screenshots are retaken in the installed 0.6.0 app, with sample data: SSH session tabs and the Docker tab.

### Fixed

- An unexpected error no longer shows a raw `{code}` placeholder (“Unexpected error ({code}) (…)”): the original message is shown as is.
- Errors that no code handled (a rejected background request, an exception in an event handler) are now logged once with a readable message in the developer console, instead of being lost or reported twice.
- Settings: the sections of each tab no longer touch each other, they are spaced like the rest of the console.
- Settings, Terminal & files: the “Blinking cursor” checkbox sits next to its label, aligned with the fields, instead of being centred above it.
- SFTP: a late response can no longer replace the last selected folder.
- Server metrics: a failed refresh hides readings that are at least one hour old.
- Docker logs: copying filtered lines shows an error if the clipboard is unavailable or rejects the copy.

## [0.6.0] - 2026-12-09

### Added

- Run on servers: full alias management from the command library. Edit (✎) the label and command of an alias, delete it (×) after confirmation, or copy a built-in example (+) into “My commands”. Same store and same rules as the Commands tab (single line, no `sudo`, 50 aliases at most); an example already saved is marked as such.
- Docker actions over SSH: in a server's Docker tab, start a stopped container, or stop or restart a running one. Each action asks for confirmation and shows the exact command (`docker start|stop|restart <id>`) before it runs; only these three verbs exist, the container id is checked, and nothing uses sudo. Actions are never offered or accepted on a root account, even when root may read Docker. Every action is written to the local audit log first, and an action that cannot be logged does not run.
- SFTP comfort: drag-and-drop files into the current remote directory when uploads are enabled (always confirming before overwriting existing files), pretty-printed JSON preview with raw toggle, line-numbered text search with match counts, and explicit refusal above the 1 MiB preview limit.
- Unified event log drawer in the console: lists recent Docker container alerts (stopped / `unhealthy`), Prometheus monitoring threshold/offline transitions, and SSH port or host-key changes, with source filters, unread badge, mark-as-read, clear (also cleared when erasing local history), and capped local storage (never exported, no secrets).
- Multi-container Docker log search (`Docker logs` in the console sidebar): select up to 12 containers across connected SSH servers, load a bounded number of recent lines per container, merge chronologically, filter by text, server or container, identify every line by server and container, and copy the filtered view.
- Metrics tab on an SSH server linked to a Prometheus probe: CPU, memory and network in/out over 1 h, 6 h or 24 h, with the current, average and maximum values. It reuses the probe set in the server entry; the tab does not appear and nothing is requested for a server without a probe. Only the linked instance is queried, with its label escaped, at most once a minute.
- Reusable server groups in **Run on servers**: save the current server selection as a named group (`prod`, `home`, `db`…), rename or delete groups, and select or deselect an entire group in one click. Groups are stored locally and included in Settings Import/Export (no secrets).
- Run on servers: after a run, **Retry on the failed servers** reuses the same command on only the servers that failed or timed out. The target list is shown and must be confirmed, through the same send path and safeguards as a normal run (root rules, confirmation); a run with `sudo` is not offered, and servers that cannot be reached right now are listed instead of retried.
- Console: open SSH sessions now have a tab bar above the tool tabs, in sidebar order, with the connection color under each tab. A tab closes with its **×**, a middle click or `Ctrl+Shift+W` (which disconnects that session); `Ctrl+W` alone still reaches the remote shell, where it deletes the previous word. When tabs no longer fit, a **⌄** menu lists every open session. Tabs are not restored after a restart.
- SSH config import assistant (**Settings → SSH Servers → Import from `~/.ssh/config`**): reads concrete `Host` entries (`HostName`, `Port`, `User`, `IdentityFile` inside `~/.ssh`) from the local `~/.ssh/config` file and lets you check which server sheets to create. No automatic import; duplicates and `root` entries stay unchecked by default, `allowRoot` and SFTP uploads remain off, and secrets stay in the system keyring.

### Fixed

- Italian translation: replaced the erroneous timeout label (`E' ora.`) with `Tempo scaduto`.

## [0.5.1] - 2026-12-08

### Added

- Run on servers: **Save as alias** stores the typed command as one of “My commands” with a label, without going through a server’s Commands tab. Same rules as the Commands tab (single line, no `sudo`, 50 aliases at most); a command that is already saved is shown as such.

### Changed

- Console sidebar: the status dot next to each server is removed; the colored connection bar (green connected, amber connecting, red otherwise) already shows the same state, expanded or collapsed. The title bar keeps its dot for the open session.

## [0.5.0] - 2026-12-07

### Added

- Keyboard shortcuts in the console: `Ctrl+Tab` / `Ctrl+Shift+Tab` (or `Ctrl+PageDown` / `Ctrl+PageUp`) cycle through open SSH sessions, `Ctrl+Shift+1`–`9` open the matching server of the sidebar, and `Ctrl+Shift+PageDown` / `Ctrl+Shift+PageUp` switch tool tabs. They are caught before the terminal, so they never reach the remote shell; AltGr combinations stay untouched. The list is shown in Settings → Terminal.
- Optional update indicator (off by default, Settings → General): once a day, one anonymous HTTPS request to the GitHub releases API reads the latest published version; a newer version shows a marker in the console sidebar that opens the GitHub release page. Nothing is downloaded or installed automatically.
- Export of multi-server command results: copy all server outputs at once or save them to a `.txt` file with per-server status, failure markers, exit codes, duration and a reminder to review output before sharing.
- Local history for multi-server commands (`multi-exec-history.json`, never exported): records date, command, servers and per-server outcomes with configurable retention (disabled, 1, 7, 30 or 90 days), per-entry deletion and full clear from the interface. Runs whose command or output appears to contain secrets (tokens, passwords, private keys, credentials in URLs) are excluded from recording.
- Local Docker container alerts: notifies once on state transition when a container on a connected SSH server stops or becomes `unhealthy`, even when the Docker tab is closed, with an in-app banner and OS notification when permitted. Can be toggled from the Docker toolbar.
- SSH key and port change alerts: Pharos records the last verified SSH port and host key per server (never exported), flags configured port or fingerprint changes in the sidebar, server sheet and terminal before auto-connecting, and displays expected vs received fingerprints on a host key mismatch while keeping strict fingerprint validation unchanged.
- German, Brazilian Portuguese, Italian and Dutch interface translations, including the notification area menu, status summary, file dialogs and Windows installer.
- Appearance settings: subtle UI animations (view/tab transitions, staggered server cards, smooth metric bars, connecting pulse, modal zoom, sliding tab underline) with System / Enabled / Disabled control (`prefers-reduced-motion`), 6 WCAG-checked accent color presets, and 3 application background modes (solid, subtle gradient, subtle pattern).
- Command library in Run on servers and Commands tabs: lists saved aliases alongside 9 built-in read-only examples (`uptime`, `df -h`, `free -h`, `uname -a`, `ip -br address`, `who`, `systemctl --failed --no-pager`, `journalctl -p err -n 20 --no-pager`, `docker ps --format '{{.Names}}\t{{.Status}}'`) with shared text filtering and "Add to my commands".
- Alerts per server: in Settings › Monitoring, each server reported by the collector can be shown in the widget or not and have its alerts turned on or off. A server with alerts off keeps its metrics but no longer changes the tray icon or the summary.
- SSH server sheet: the "Prometheus probe" field suggests the servers the collector knows and tells which one the sheet is linked to.
- Optional password lock of the console (Settings › General › Security). When a password is set, the console starts locked, can be locked on demand or after 1 to 60 minutes of inactivity, and its actions (terminal, files, commands, settings changes) are refused by the backend until it is unlocked. Only an Argon2id hash is kept, in the system vault; it is never exported. Repeated wrong passwords make the next attempt wait (5 s, doubling, up to 5 min). The widget and the companion stay visible.

### Changed

- Settings reorganized into four tabs. General: language, start at login, appearance, security (root options), import/export. SSH servers. Monitoring: the Prometheus collector (one entry point such as promxy is enough), collection and alert thresholds, desktop widget, monitored servers. Terminal & files: terminal and SFTP transfers.
- Server list: the bar next to each server now shows its connection (green when connected, amber while connecting, red when not connected). It used to be red for every root account, which read as an error. Root accounts keep their tinted background.

### Fixed

- Commands sent to several servers (and saved commands) can load the shell configuration (`.zshrc`, `.bashrc`), so aliases and functions defined there work like in the terminal. Whatever those files print at startup is removed from the result. A "command not found" (exit code 127) without this option now explains it.

### Documentation

- Shorter English and French README files, with bilingual user guides in `docs/` prepared for GitHub Pages.

## [0.4.0] - 2026-12-07

### Added

- Interface language setting in Settings › General: system language (default), French, English or Spanish. The notification area menu follows it.
- Full French, English and Spanish translations for all screens (main console, flyout, widget, settings, files, Docker, multi-server commands, and aliases) with locale-aware date and number formatting.

### Changed

- Error messages follow the interface language: the backend sends stable error codes (plus raw details such as a path or a library message) and the interface turns them into sentences. File dialogs and the tray tooltip summary are translated too.
- Windows installer: an update is now a single step. The installer closes Pharos if it is running, removes the previous version silently (shortcuts, autostart, settings and saved passwords are kept) and installs the new one, without the uninstall choice page or the folder page.
- Windows installer look: Pharos sidebar and header images, Pharos icon, product name and version at the bottom of the window. It now speaks English, French and Spanish, following the Windows display language (English otherwise).
- Desktop widget window is now created only when enabled and destroyed when disabled instead of staying hidden in memory.

## [0.3.0] - 2026-12-07

### Added

- Linux x64 packages: `.deb` (Debian 12, Ubuntu 22.04 and later) and AppImage. Secrets go to the Secret Service (GNOME Keyring, KWallet); the tray needs AppIndicator support.
- Import / Export screen in Settings › General: servers, app settings or both; JSON, YAML or plain text; merge or replace. Skipped root servers are listed, a warning explains that *Replace* removes what the file lacks, and no secret or SSH key is ever exported.
- Per-node "Ignore network" (`hideNetwork`) checkbox in Settings › Prometheus sources.
- Release notes are taken from this changelog, and each release lists the SHA-256 of its files in `SHA256SUMS.txt`.

### Changed

- Settings reorganized: SFTP transfers and a "Security — root access" section move into General; an "Enable the widget" box comes first and greys out the widget options when off.
- Interface texts no longer assume Windows: "system secret store", "start at login".

### Fixed

- In the sidebar, the active root server is clearly distinct from hover, expanded and collapsed.
- Command alias dialogs only use `display: grid` when open.

### Security

- Dependencies updated: `serde_json` 1.0.157 (RUSTSEC-2026-0649, RUSTSEC-2026-0650), `curve25519-dalek` 5.1.0 (RUSTSEC-2026-0620), `russh` 0.66.1 (certificate type checks), Tauri 2.13, TypeScript 6. `cargo audit` and `bun audit` report no vulnerability.
- The system secret store now goes through `keyring-core` and its native stores, instead of `keyring` 3 which pulled unmaintained D-Bus crates on Linux. Secrets saved by 0.2.0 on Windows stay readable.
- GitHub Actions run on Node 24 (`checkout` v7, `upload-artifact` v7, `download-artifact` v8, `action-gh-release` v3).

## [0.2.0] - 2026-12-07

### Added

- Settings export and import (servers, app settings or both; JSON, YAML or plain text), without any secret; an import never grants root or upload rights.
- Tray icon with an overall state colour (OK, warning, critical, offline), a tooltip summary and a context menu.
- Flyout with SVG sparklines over 15 minutes, 1 hour and 6 hours, following the system light or dark theme, with a pin to keep it open.
- Desktop widget with two modes: status only, or CPU / RAM / disk for the hosts you select. Position remembered, optional always-on-top.
- Prometheus sources: add, enable, test and remove endpoints, discover `node_exporter` instances automatically, rename them with aliases and hide the ones you do not want.
- Health rules evaluated in Rust from `up`, CPU, load, memory, filesystems and network counters.
- SSH console in its own window with one terminal tab per server (xterm.js), reconnect and a configurable keepalive.
- Group command: one command sent to several servers (open terminal or dedicated connection), three at a time, with a timeout per server, a confirmation listing the servers and a result per server. `root` accounts are refused unless the "group commands on root" setting is on and the server meets the root policy; each root run is audited.
- sudo on one server when the account is in `sudo` or `wheel`: password asked every time, sent on stdin, never stored.
- Host key fingerprint confirmation on first connection, then pinning; a changed key is refused with the comparison shown.
- Secrets kept in the Windows Credential Manager: SSH passphrase or password per server, Prometheus bearer or basic token.
- SFTP browser, read-only by default: listing, sorting, download. Writes are opt-in per server, never on a `root` session, and go through a temporary file and a rename.
- Text preview panel for source and configuration files, read-only, capped at 1 MiB, never persisted.
- Docker tab: container list with state, health and image, running / stopped / healthy / unhealthy counters and on-demand logs over the existing SSH session.
- Optional `root` login, key only, with a 5-second countdown, an audit log and an opt-out of the countdown.
- Font choices (Manrope, Inter, system) and four text sizes shared by every window; self-drawn title bar.
- Autostart with Windows, per-user NSIS installer in French and English.

### Changed

- Application identifier changed from the old private one to `io.github.r-chvrt.pharos`, before the first public release. There is no migration: the configuration (servers, sources, pinned host keys, audit log) starts from a new `%APPDATA%\io.github.r-chvrt.pharos` folder, the terminal preferences start from their defaults, and the SSH passwords and passphrases must be entered again once. Uninstall the previous build before installing this one. This change happens only once.
- The installer publisher is set explicitly to `Pharos` instead of being derived from the identifier.
- Default SSH port is 22.
- No built-in display aliases for particular hosts: a discovered node is named after its hostname until you rename it.
- Per-node `hideNetwork` option drops the network rates of an exporter that reports container interfaces instead of the host's.

### Security

- Strict content security policy, no filesystem or dialog capability in the webview: file dialogs and writes happen in Rust.
- No agent forwarding, no X11 forwarding, no tunnels.
