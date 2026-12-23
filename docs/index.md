---
title: Pharos user guide
lang: en
other_language: /fr.html
---

# Pharos user guide

[Français](fr.md) · [Development](development.md) · [Releases](https://github.com/r-chvrt/pharos/releases)

- [Installation](#installation)
- [Monitoring](#monitoring)
- [Server console](#server-console)
- [Security and backups](#security-and-backups)
- [Troubleshooting](#troubleshooting)
- [New in 0.8](#new-in-08)
- [New in 0.7](#new-in-07)
- [New in 0.6](#new-in-06)
- [New in 0.5](#new-in-05)

![Pharos demo with two SSH sessions in the Connections sidebar and the Docker tab open](screenshots/console-en.png)

## Installation

Download the package and `SHA256SUMS.txt` from the [same release](https://github.com/r-chvrt/pharos/releases/latest).

- **Windows 10 or 11, x64.** Run the `.exe` installer. Installation is per user. Pharos uses WebView2, which the installer can install on Windows 10.
- **Debian or Ubuntu, x64.** Run `sudo apt install ./Pharos_x.y.z_amd64.deb` with the downloaded filename. Use a distribution that provides WebKitGTK 4.1.
- **Other Linux distributions, x64.** Give the downloaded AppImage execute permission with `chmod +x Pharos_x.y.z_amd64.AppImage`, then run it. An AppIndicator-compatible notification area and an unlocked Secret Service are needed for the tray and saved credentials, respectively.

Before installing, compare the SHA-256 hash with the line for your package in `SHA256SUMS.txt`. A mismatch means you should download the file again before installing.

```powershell
Get-FileHash -Algorithm SHA256 .\Pharos_x.y.z_x64-setup.exe
```

```sh
sha256sum Pharos_x.y.z_amd64.deb
```

Replace the example filenames with the package you downloaded.

## Monitoring

1. Set up Prometheus to scrape `node_exporter` on the machines you want to monitor.
2. Open **Settings** from the Pharos tray menu. Add the URL of the Prometheus server or compatible aggregator, such as promxy, under **Prometheus sources**.
3. Test the connection and discover the servers. Give each machine a recognizable name and hide entries you do not need.
4. Enable the desktop widget if you want to keep monitoring visible. Use the tray menu to open the quick overview and see the recent metrics.

Pharos uses the collector’s data for availability, CPU, load, memory, disk and network. Missing targets are shown as offline. Monitoring and SSH are configured separately.

## Server console

If settings cannot be read at startup, choose **Reload** to try again without restarting. Locking the console also blocks access to the event log.

Select a server in the **Connections** sidebar to open or show its session. In the expanded sidebar, select the gear icon to the right of the server name to edit its SSH settings. The same row offers reconnect, disconnect and close. Disconnect keeps the session open. Closing also clears its terminal and selected tool. Choose a tool from the horizontal row in the workspace. Each open session keeps its active tool. **Settings** is below **Events** at the bottom of the sidebar. To erase the entire event log, confirm the action even if a filter is active.

If SFTP shows no accessible folder, check the server’s allowed roots and refresh. Escape returns from a text preview to its file. After a metrics refresh failure, the time of the last available sample stays visible for data under an hour old. Docker log search distinguishes an empty log, a filter with no matches and a failed read.

- **SSH.** Add a server with its hostname, port, account and authentication method, or use **Settings → SSH Servers → Import from `~/.ssh/config`** to review and confirm candidate entries (`HostName`, `Port`, `User`, key inside `~/.ssh`) from your local OpenSSH config. Nothing is imported automatically; root access and SFTP uploads stay off by default, and secrets remain in the system vault. Compare the host fingerprint with the one supplied by the administrator before accepting it. Open the server to start a terminal. Use `Ctrl+Shift+C` and `Ctrl+Shift+V` for terminal copy and paste, or the mouse as in PuTTY: selecting copies, the middle button pastes and the right button extends the selection. **Settings → Terminal** changes the button layout (xterm, Compromise, Windows) and the automatic copy, along with other PuTTY options: remote mouse use, Backspace code, scrollback, bell, and closing sessions. Hold `Shift` when a remote program such as vim or tmux uses the mouse; `Ctrl` + right click always opens the menu.
- **Session recording.** In a connected terminal, select **Record** to save what it displays to a text file. Each recording starts with a warning to acknowledge: the file is not encrypted and can contain passwords or tokens shown on screen or typed in a command. Hidden input, such as a password prompt, is not recorded. Colors are removed and line edits are applied; full-screen programs such as vim or htop only leave fragments. A red dot marks the server until you select **Stop recording** or the connection ends. Reconnecting does not resume a recording.
- **Jump servers (ProxyJump).** When a server is only reachable through a bastion, add up to four other saved servers under **Jump servers** in its form, in connection order. Each jump server and the destination must have a pinned fingerprint first: Pharos never offers to trust a key behind a jump server, so connect to each one directly once, or type the fingerprint from the administrator. Root accounts cannot serve as jump servers. A failing jump server is named in the error (for example “Jump server 2: …”). The chain stays on this computer: importing a backup does not bring it.
- **SFTP.** Browse, download and preview text files up to 1 MiB (with pretty-printed JSON toggle, line numbers, match counts and explicit refusal above 1 MiB). To upload, enable uploads for the server and use a non-root session; you can pick files or drag-and-drop them into the current folder. Uploads always ask for confirmation before overwriting existing files and use a temporary file before renaming it to the destination. If you change folders while a listing loads, Pharos uses the folder you selected last.
- **Docker.** In an SSH session, open the Docker view to read container states, health and logs, and to start, stop or restart a container. Each action asks for confirmation and shows the exact command first. The SSH account needs access to Docker. Actions are not available on a root account. From the console sidebar, **Docker logs** also lets you select containers across connected servers, load recent lines, filter by text/server/container and see each line labeled with its server and container. Use **Copy** to copy the filtered lines. Pharos shows an error if it cannot write to the clipboard. The separate cAdvisor metrics view uses Prometheus and estimates activity from the last observation.
- **Event log.** Open the **Events** drawer from the console sidebar to review recent Docker container alerts, Prometheus monitoring threshold transitions and SSH port or host-key changes, even after dismissing a notification. The left bar on each row shows the severity. Entries are stored locally (capped, never exported), can be marked read or cleared, and are also cleared when erasing local history.
- **Metrics.** When a server entry has a Prometheus probe, the **Metrics** tab shows CPU, memory and network in/out over 1 h, 6 h or 24 h, with the current, average and maximum values. If a refresh fails, Pharos shows the error and hides readings that are at least one hour old. Without a probe, the tab is hidden and nothing is requested.
- **Commands across servers.** Select the servers (or toggle a saved server group in one click; you can save, rename and delete groups directly in the selector), enter a single-line command and review the confirmation. Each server has its own status, exit code, output and duration. Pharos can reuse an open terminal connection. A command may continue on the server after Pharos stops waiting for it.
- **sudo.** Pharos offers this for one server at a time when the SSH account belongs to `sudo` or `wheel`. Enter the password for each run.

## Security and backups

- SSH passwords, passphrases and Prometheus tokens are stored in Windows Credential Manager or Linux Secret Service. Keep the system vault unlocked when Pharos needs to fetch saved credentials.
- Pharos remembers the SSH host key after validation and refuses a different key. Verify an expected key change through a trusted channel before updating the fingerprint.
- Root SSH requires opt-in for the server, key authentication and an advance fingerprint. Root connections and every Docker action are written to the audit log. Docker and group commands have separate permissions. Group commands never preselect root servers.
- Use **Settings → Import / Export** to back up SSH entries, application settings or both. Exports omit secrets and SSH keys. **Merge** adds or updates entries. **Replace** also removes entries absent from the file. Imports cannot grant new root or upload permissions.

## Troubleshooting

- **Tray icon missing on Linux.** Check your desktop’s AppIndicator support. On GNOME, use an AppIndicator-compatible extension. If a click on the icon does nothing, use its context menu.
- **Saved credentials unavailable.** On Windows, check that you are using the same account that saved them in Credential Manager. On Linux, unlock your desktop Secret Service, such as GNOME Keyring or KWallet.
- **AppImage fails to start.** Check WebKitGTK 4.1 and FUSE support. On Debian or Ubuntu, you can use the `.deb` instead.
- **No monitoring data.** From the same computer, check the collector URL, authentication and target status in Prometheus. Check that the collector is scraping `node_exporter`.
- **Docker access denied.** Check the SSH account’s Docker permissions with the server administrator.
- **SSH key changed.** Compare the reported fingerprint with the administrator’s before editing the server entry.

## New in 0.8

This release refreshes the interface and adds two opt-in features. Everyday workflows are described in [Server console](#server-console).

- **Refreshed interface.** Inter Tight is the default font for new installs and reset settings; a font you already chose is kept, and Manrope stays available in **Settings → Appearance**. Group commands (**Run on servers**) and the session tabs (Terminal, Files, Commands, Docker, Metrics) are more compact, Settings and the command library are redesigned, icons are unified across the app and the Files view follows the same style. The order of menus and settings is unchanged.
- **Jump servers (ProxyJump).** A server can be reached through up to four other saved servers, in order. The feature is off by default: a server uses no jump server until you add some to its form. Every jump server and the destination must have a pinned fingerprint, and root accounts cannot serve as jump servers. Importing a backup does not bring the chain.
- **In-app update (optional).** With **Notify me about new Pharos versions** on in **Settings → General**, Pharos can download the package for your installation from the latest stable GitHub release. It keeps the file only if its SHA-256 matches the release’s `SHA256SUMS.txt`, and refuses the update if the package or its fingerprint does not match. Nothing is installed until you click and confirm. A `.deb` package is saved in your Downloads folder with the install command to copy. Turn the notice off to disable the check and the download.

## New in 0.7

These changes streamline the console layout and polish the desktop client flows. Each workflow is also covered in [Server console](#server-console).

- **SSH sessions in the Connections sidebar.** Each server appears once: clicking it opens or switches to its session, and the same row offers reconnect, disconnect and close, including when the sidebar is collapsed. Server tools stay in a horizontal row, each open session remembers its active tool, and terminal controls appear only on the Terminal tab. Opening a server from the event log now exits multi-container logs.
- **Dismissible toast notifications.** Console feedback appears in the lower right: success messages expire after five seconds (pausing on hover or focus), while errors and Docker alerts remain visible and can be dismissed individually.
- **Settings and forms.** Settings use dedicated sections, native keyboard-accessible appearance selectors, a warning before leaving unsaved changes, and automatic focus on the first invalid SSH field.
- **Safety and startup recovery.** Clearing the entire event log asks for confirmation even when filtered, group commands focus **Cancel** first, locking the console also blocks the event drawer and open dialogs, and a **Reload** button lets you retry if settings fail to load at startup.
- **Clearer states and narrow windows.** Late Docker responses from a previous server or closed view are ignored. SFTP explains empty roots and returns focus after preview, cached metrics are labelled, and Docker log search distinguishes empty logs, unmatched filters and failed reads. Views and horizontal spacing adapt to 960 px windows, and SSH warning badges keep their contrast across all three themes.

## New in 0.6

These features were added in version 0.6. Most are described in the sections above; this list is a quick tour.

- **Docker actions.** Start, stop or restart a container from the Docker view, after a confirmation that shows the exact command. Not available on a root account. See [Server console](#server-console).
- **Docker logs across containers.** **Docker logs** in the console sidebar merges recent lines from up to 12 containers on connected servers, with text, server and container filters.
- **SFTP drag and drop.** Drop files into the current folder when uploads are enabled; the preview gains a JSON toggle and a numbered search.
- **Event log.** The **Events** drawer keeps recent Docker, monitoring and SSH alerts, even after a notification is closed.
- **Metrics tab.** CPU, memory and network over 1 h, 6 h or 24 h for a server linked to a Prometheus probe.
- **Server groups.** Save a selection of servers in **Run on servers** and tick the whole group in one click.
- **Import from `~/.ssh/config`.** **Settings → SSH Servers** lists the hosts of your local SSH config; you choose which ones to create.
- **Alias management.** In the command library, **✎** edits an alias (label and command), **×** deletes it after confirmation, and **+** copies a built-in example into **My commands**.
- **Retry on failed servers.** If some servers failed, **Retry on the failed servers** fills in the same command for only those servers and shows the confirmation again. Not offered after a `sudo` run, where the password is not kept.
- **SSH sessions.** Close a session with **×** or a middle click on its server in the sidebar, or use `Ctrl+Shift+W` for the displayed session. `Ctrl+W` alone goes to the remote shell. Open sessions end when Pharos restarts.

## New in 0.5

These features were added in version 0.5. The sections above describe the rest of the application.

- **Settings → Monitoring** groups the Prometheus collector, collection interval, and alert thresholds. **Companion** contains the widget settings. The **Monitored servers** table controls widget visibility and alerts independently. Fill in **Prometheus probe** on an SSH server’s entry to associate it with the collector’s metrics.
- **General** controls language and startup. **Appearance**, **Security**, **Transfers** and **Import / Export** have separate tabs. Use the arrow keys to select an appearance option. Errors appear in the lower right with a close button. Success messages disappear after five seconds unless you hover or focus them. When saving an SSH server, the first invalid field receives focus.
- **Settings → Security** can lock the console at startup, on demand and after inactivity. The system vault holds an Argon2id password hash. The tray overview and widget remain visible while the console is locked. The lock controls access to the console and leaves local files unencrypted.
- In the command library, choose a built-in example or an alias to fill in the command. Review it before running. For aliases or functions that need a shell startup file, enable **Load shell configuration** for the command. To keep a command you typed, click **Save as alias** under the command field and give it a label: it joins **My commands** here and in each server’s Commands tab. Aliases are stored in plain text, so never include a password or token.
- After running a multi-server command, use **Copy all** or **Save (.txt)** to export every server’s status, failure marker and output in one plain-text report. Review the output before sharing it.
- **Multi-server command history.** In **Run on servers**, the **Local history** tab (next to **Command**) lists the recent runs that Pharos stores locally (`multi-exec-history.json`, never exported) with timestamp, command and per-server outcomes. Choose the retention period (disabled, 1, 7, 30 or 90 days), delete individual entries or clear the full history from the interface. Commands or outputs that appear to contain secrets are excluded from recording.
- On connected SSH servers with Docker access, Pharos checks container state and health in the background and alerts locally once when a container stops or becomes `unhealthy`, even if the Docker view is not open. Toggle **Container alerts** in the Docker view to disable or re-enable notifications.
- **SSH key and port change alerts.** Pharos remembers the port and host key fingerprint of the last verified connection on this machine (never exported). When a server’s configured port or fingerprint changes, Pharos highlights it in the sidebar and server form and pauses automatic terminal connection until you review the change. On a detected host key mismatch, the terminal and connection test display expected and received fingerprints side by side and continue to refuse the connection.
- **Keyboard shortcuts.** `Ctrl+Tab` / `Ctrl+Shift+Tab` (or `Ctrl+PageDown` / `Ctrl+PageUp`) switch between open SSH sessions in sidebar order, `Ctrl+Shift+1` to `9` open the matching server of the list, and `Ctrl+Shift+PageDown` / `Ctrl+Shift+PageUp` switch tool tabs (Terminal, Files, Commands, Docker, Metrics). They work from the terminal without reaching the server. The list is in **Settings → Terminal**.
- **Update indicator (optional, off by default).** In **Settings → General**, enable **Notify me about new Pharos versions**. Once a day, while the console is open, Pharos sends one anonymous HTTPS request to `api.github.com` to read the latest published version number. When a newer version exists, a marker appears at the bottom of the sidebar and opens the GitHub release page. Nothing is downloaded or installed automatically.
  - **Download and verify** (in the same setting) fetches the package for your installation from the latest stable GitHub release only. Pharos keeps it only if its size and SHA-256 match the release's `SHA256SUMS.txt`; otherwise the update is refused and the file deleted.
  - The install needs a second click and checks the file again first. **Windows:** the installer starts, then Pharos closes. **AppImage:** the new file replaces the current one, the previous one stays next to it as `<name>.old`, then Pharos restarts. **`.deb`:** the checked package is saved in your Downloads folder; copy the `sudo apt install` command shown and run it in a terminal.
  - Turn off **Notify me about new Pharos versions** to stop the check and the download offer.
