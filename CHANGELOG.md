# Changelog

All notable changes to Pharos are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to [Semantic Versioning](https://semver.org).

Versions 0.2.0 to 0.7.0, before the first GitHub release, are in the
[development history](CHANGELOG-HISTORY.md).

## [Unreleased]

## [0.8.2] - 2026-12-23

### Added

- Terminal: copy and paste with the mouse, as in PuTTY. Selected text is copied automatically, the middle button pastes and the right button extends the selection. **Settings → Terminal** offers PuTTY's three button layouts (xterm, Compromise, Windows) and turns the automatic copy off. Ctrl + right click always opens the menu, and Shift keeps the mouse for Pharos when a remote program uses it.
- More PuTTY options in **Settings → Terminal**, now sorted into groups: keep the mouse away from remote programs, choose the characters that end a double-click selection, bold text in bright colors, the code sent by Backspace, return to the bottom of the scrollback on key press or output, terminal bell (none, sound, flash), close the session when the shell exits, and ask before closing a connected session. The defaults keep the previous behavior.
- Terminal: record a session to a text file with the **Record** button. A warning explains that the file can hold secrets in plain text and must be acknowledged before each recording. Only what the terminal displays is written, without colors, never hidden input such as a password prompt. A red dot marks recorded sessions, and the recording stops with the connection.

### Fixed

- German and Italian: the **Cancel** and **Reset terminal** buttons are now translated correctly.
- Terminal copy and paste (`Ctrl+Shift+C` / `Ctrl+Shift+V`) no longer depend on a webview permission, which could show a prompt on Windows and block both silently on Linux.
- Escape characters are removed from pasted text, so it cannot end a protected paste early and run commands.

## [0.8.1] - 2026-12-21

### Fixed

- A setting, server or source that cannot be written to disk (full disk, denied access) is no longer kept in memory and written later by an unrelated save: every save now changes memory only once the file is written.
- The configuration file is flushed to disk before it replaces the previous one, so a power cut can no longer leave an empty file and reset the settings.
- Removing the console password when the configuration cannot be saved no longer leaves the console locked without a usable password.
- While the console is locked, adding, editing or deleting an SSH server, pinning a host key, listing SSH keys and testing a source are refused, like the other console commands.
- Three errors shown as raw or French text (lost SSH connection, oversized terminal input, unknown server in Files) are now translated, and four badly translated messages are corrected in German, Italian, Dutch and Brazilian Portuguese.
- A command that times out (for example a hung Docker daemon) now closes its SSH channel. Unclosed channels could reach the server's session limit and make Docker and Files unavailable until the terminal was reconnected.
- Fast typing or typing right after a large paste can no longer reach the remote shell out of order.
- When two servers ask to approve a host key at the same time, the second request waits for the first one instead of replacing the fingerprint on screen.
- A short Prometheus outage no longer logs again, in the event log, the incidents that were already in progress.
- Background container checks no longer pile up when a server answers slowly, and one slow server no longer delays the others.
- In the multi-container logs, an older container search can no longer overwrite a newer one.
- On Linux, the SSH keys folder is shown as `~/.ssh` instead of its Windows name.
- Importing `~/.ssh/config` now applies the user, port and key set before the first `Host` to every entry. They were ignored.

### Changed

- Files: folders with many symbolic links open faster, links are now resolved 16 at a time.
- Multi-container logs are read from all servers in parallel.
- With root Docker access enabled, the audit log gets one `root_docker` line per SSH connection instead of one per background check, which pushed out useful lines. An access that cannot be audited is still refused.

## [0.8.0] - 2026-12-21

### Added

- SSH jump servers (ProxyJump, #22): a server can go through up to four other saved servers, in order, set in its server form. Each jump server and the destination need a pinned host fingerprint: behind a jump server, no key is offered for approval, and a failing jump server is named in the error. Root accounts cannot be used as jump servers, and every checked or refused chain is written to the audit log. Off by default; a backup import never brings a chain.
- **In-app update (#24).** When the update indicator finds a newer version, **Settings → General** offers **Download and verify**. Pharos downloads the package for your installation only from the latest stable GitHub release, over HTTPS with redirects limited to GitHub, and keeps it only if its size and SHA-256 match that release's `SHA256SUMS.txt`. A wrong checksum, size, file name or address, or a package or checksum listed twice, refuses the update and deletes the file. Nothing is installed without a second click, and the file is checked again first. Windows: the installer starts, then Pharos closes. AppImage: the new file replaces the running one on the same disk, the previous one is kept as `<name>.old`, then Pharos restarts. `.deb`: the checked package is saved in Downloads with the `sudo apt install` command to copy; installation stays manual. Turning off the update indicator turns all of this off.

### Fixed

- Deleting a jump server removes it from all chains. Recreating or importing a server with the same ID cannot silently restore the route.
- Downloads and installations now share a lock to prevent overlapping updates.

### Changed

- Switches are now limited to Settings. In the server selector, keyboard focus reveals the open terminal label next to the server.
- UI polish: restored uniform label size, semi-bold weight and pointer cursor on action buttons, kept title-bar window controls square on hover, and arranged the four font choices in a 2×2 grid in Settings > Appearance.
- Interface refresh, first step of the UI/UX iterations leading to 0.8: Inter Tight is now the default font (bundled with the app, SIL OFL 1.1 licence included), Manrope stays available in Settings > Appearance. A font you already chose is kept: only new installs and reset settings get Inter Tight.
- "Run on servers" redesigned: two-column layout (servers, then command and library), command field with a prompt, send button with an icon, commands library as tiles with a filter, cleaner results and history cards. The order of the menus is unchanged.
- "Run on servers" is more compact: the description moves into an info tooltip next to the title, and the local history now has its own "Local history" tab next to "Command" instead of sitting below the results.
- The session tabs (Terminal, Files, Commands, Docker, Metrics) follow the new pill style.
- Settings redesigned: pill-shaped category tabs, cards with softer shadows and borders, switches instead of checkboxes for on/off options, clearer selected states for themes, accents, backgrounds and fonts. The order of the settings is unchanged.
- Rounded corners, shadows, inputs, buttons and focus rings are harmonised across the app.
- Docker, Metrics, Commands and Terminal views follow the new design: rounded cards with soft shadows, pill-shaped time ranges for metrics, tinted hover and selected states, search fields no longer stretch over the full row. The terminal host-key warning no longer uses a coloured left bar.
- Sidebar restyled without changing its layout: the active server is a raised card, rounded entries, same behaviour when collapsed.
- Dialogs (change warning, root confirmation, event log, lock screen, Docker and Commands dialogs) share the same radii, shadows and backdrop.
- Checked in the midnight theme, at a narrow width and in long languages. Fixed German and Brazilian Portuguese strings that were machine-translated badly, and the missing "s" unit on timeouts in German and Italian.
- More compact "Run on servers" and session tabs: the command card fits on fewer rows (timeout, shell option and send button share a row), the library hint sits next to its title, tiles, server rows and result rows are tighter, an open terminal is shown by a green dot, and the Terminal / Files / Commands / Docker / Metrics bar is lower.
- Uniform rounded corners: every button (primary, secondary, ghost, plain `button`) and text area now takes the shared radius token, so "Verify and send…", "Copy all", "Save (.txt)" and "Back to client" are no longer square. Remaining hard-coded pixel radii (widgets, SSH config import, badges) use the same tokens, and a test keeps new ones out.
- Visual harmonisation: updated the Files view (icons, rounded table and preview cards), unified remaining sidebar, drawer, Docker, toast and widget icons with the shared vector set, and aligned secondary screens (multi-container logs, SSH server form, lock screen, toasts, widget and command aliases) to the new cards and shadows.

## [0.7.1] - 2026-12-13

### First GitHub Release

Pharos is a desktop client for Windows and Linux that keeps your Linux servers in one window: Prometheus health in the tray, and an SSH console with SFTP, Docker and commands across servers. There is no agent to install on the servers, no database and no cloud account.

**Monitoring**

- Tray icon with the overall state, and a quick overview of CPU, memory, load, network and disks for each server.
- Optional desktop widget, alerts per server, and one or more Prometheus sources with automatic server discovery.

**Server console**

- SSH terminal with several sessions at once and keyboard shortcuts.
- SFTP browser with downloads and text or JSON preview. Uploads are enabled server by server.
- Docker container states, health and logs, with start, stop and restart after confirmation. Logs from up to 12 containers can be read in one view.
- One command sent to several servers, with saved groups, command aliases, retry on failures and local history.
- CPU, memory and network charts over 1, 6 or 24 hours, and an event log for Docker, monitoring and SSH alerts.
- Guided import from `~/.ssh/config`.

**Security**

- Passwords, passphrases and tokens stay in the system vault, never in the configuration file or exports.
- SSH host keys are confirmed on first connection, then pinned. Root login is off by default.
- Optional console lock with a password.

The interface is available in English, French, Spanish, German, Brazilian Portuguese, Italian and Dutch. Installation steps are in the [user guide](https://r-chvrt.github.io/pharos/).

### Fixed since 0.7.0

- The SSH settings button now sits beside each server name in the Connections sidebar, instead of on a separate row.
- Events and Settings now use the same straight selection marker as server rows, and Events is highlighted while its panel is open.

### Other changes since 0.7.0

- Added a contribution guide, a security policy, and templates for bug reports, feature requests and pull requests.
- The development guide and the Docker metrics notes are now in English.
- The README and package descriptions present Pharos as a full desktop client, with the tray as its entry point.

Earlier versions are described in the [development history](https://github.com/r-chvrt/pharos/blob/main/CHANGELOG-HISTORY.md).

[Unreleased]: https://github.com/r-chvrt/pharos/compare/v0.8.2...HEAD
[0.8.2]: https://github.com/r-chvrt/pharos/compare/v0.8.1...v0.8.2
[0.8.1]: https://github.com/r-chvrt/pharos/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/r-chvrt/pharos/compare/v0.7.1...v0.8.0
[0.7.1]: https://github.com/r-chvrt/pharos/releases/tag/v0.7.1
