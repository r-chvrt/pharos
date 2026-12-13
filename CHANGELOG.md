# Changelog

All notable changes to Pharos are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to [Semantic Versioning](https://semver.org).

Versions 0.2.0 to 0.7.0, before the first GitHub release, are in the
[development history](CHANGELOG-HISTORY.md).

## [Unreleased]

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

[Unreleased]: https://github.com/r-chvrt/pharos/compare/v0.7.1...HEAD
[0.7.1]: https://github.com/r-chvrt/pharos/releases/tag/v0.7.1
