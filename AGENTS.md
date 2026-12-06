# Conventions du dépôt `pharos`

## Structure du workspace

- `crates/pharos-core/` : logique pure Rust (modèles, configuration, validation d'URL, évaluation de santé, client Prometheus + tests avec serveur HTTP mock). Doit compiler et passer tous les tests sous Linux sans dépendance graphique ni Windows.
- `src-tauri/` : coquille Tauri v2 Windows (tray icon, positionnement flyout, coffre Windows via `keyring`, autostart, commandes IPC).
- `src/` : interface Svelte 5 + TypeScript strict + CSS natif léger (aucun framework CSS ni bibliothèque de graphiques).
- `scripts/generate-icons.py` : générateur reproductible des icônes PNG/ICO sans dépendance externe.

## Règles de qualité

- Code, identifiants et commentaires en **anglais** ; textes UI, commits, MR et documentation en **français**.
- Aucun secret en clair dans `config.json`, les logs ou les commits.
- Toute modification doit passer avant MR :
  - `bun run check`, `bun test`, `bun run build`
  - `cargo fmt --all -- --check`
  - `cargo clippy -p pharos-core --all-targets -- -D warnings` et `cargo test -p pharos-core`
  - Pipeline CI complet, y compris `windows-build` (`cargo xwin clippy` + `cargo tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis`).
