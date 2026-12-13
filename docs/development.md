---
title: Pharos development guide
lang: en
---

# Pharos development guide

[User guide](index.md) · [User guide in French](fr.md)

## Build and test

Install stable Rust, Bun 1.3 or later and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform. On Linux, the build environment includes development packages for WebKitGTK 4.1, Ayatana AppIndicator, librsvg, D-Bus and OpenSSL. On Windows, use the MSVC build tools.

From the repository root, install the dependencies.

```sh
bun install --frozen-lockfile
```

Choose the command that matches what you want to run. Stop the development server before switching modes.

```sh
bun run dev        # Preview the interface in a browser
bun tauri dev      # Run the desktop app
bun tauri build    # Build packages in target/release/bundle
```

The Docker tab in the SSH console gets container states and logs from Docker. Its CPU and memory columns use cAdvisor metrics collected by Prometheus. See the [Docker metrics setup notes](docker-view.md) for details.

Run these checks before opening a pull request.

```sh
bun run check
bun run lint
bun test
bun run build
cargo fmt --all -- --check
cargo clippy -p pharos-core --all-targets -- -D warnings
cargo test -p pharos-core
```

The Svelte and TypeScript interface lives in `src/`. Desktop integration uses Tauri and Rust in `src-tauri/`. The Rust core in `crates/pharos-core/` runs independently of the interface.

## Update the documentation

For user-visible changes, update `CHANGELOG.md` and the relevant sections of both user guides ([English](index.md) and [French](fr.md)). Update both READMEs if the overview, installation steps or screenshots change. Use demo data for screenshots. Before a release, check that the guides match the menus and behaviour of the version being released.

GitHub Pages uses **Deploy from a branch** with the `/docs` folder on `main`. GitHub builds the site with Jekyll when changes reach that branch. After deployment, open both guides from the [home page](https://r-chvrt.github.io/pharos/) and check the language links and search.

## Releases

Pharos follows [Semantic Versioning](https://semver.org/). Before tagging a release, update the changelog and make sure the version matches across `package.json`, `src-tauri/Cargo.toml`, `crates/pharos-core/Cargo.toml` and `Cargo.lock`. Use a suffix such as `-rc.1` for a release candidate.

This repository receives one commit per released version. Wait for the Windows and Linux CI checks to pass, then tag the tested commit as `v<version>`. The release workflow checks the tag against `package.json` and publishes the packages, `SHA256SUMS.txt` and release notes from the changelog.
