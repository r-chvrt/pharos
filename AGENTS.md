# Conventions du dépôt `pharos`

## Structure du workspace

- `crates/pharos-core/` : logique pure Rust (modèles, configuration, validation d'URL, évaluation de santé, client Prometheus + tests avec serveur HTTP mock). Doit compiler et passer tous les tests sous Linux sans dépendance graphique ni Windows.
- `src-tauri/` : coquille Tauri v2 Windows et Linux (tray icon, positionnement flyout, coffre système via `keyring-core`, autostart, commandes IPC, textes natifs du tray dans `i18n.rs`).
- `src/` : interface Svelte 5 + TypeScript strict + CSS natif léger (aucun framework CSS ni bibliothèque de graphiques).
- `scripts/generate-icons.py` : générateur reproductible des icônes PNG/ICO sans dépendance externe.
- `src-tauri/windows/installer.nsi` : copie du modèle NSIS de tauri-cli 2.13.0 (mise à jour en une étape, sans page de désinstallation). Les changements sont marqués `Pharos:`. Toute montée de tauri-cli (package.json et `.gitlab-ci.yml`, version exacte) impose de resynchroniser ce fichier avec le modèle de la nouvelle version. Les bitmaps de l'installateur sortent de `scripts/generate-icons.py`.

## Règles de qualité

- Code, identifiants et commentaires en **anglais** ; commits, MR et documentation en **français**.
- Textes d'interface : jamais en dur. Chaque clé naît dans `src/lib/i18n/fr.ts` (source), puis `en.ts` et `es.ts` (complets, imposés par le type `Dictionary` et `i18n.test.ts`). Dans un composant : `t("clé", { param })`, `tn("clé", n)` pour un pluriel `{ one, other }`, `dateLocale()` pour les dates et nombres (tous depuis `src/lib/locale.ts`, utilisables aussi hors composant et dans les tests). Les erreurs Rust remontent des codes stables, traduits côté interface. `src/lib/i18n.test.ts` vérifie la couverture et les paramètres.
- Aucun secret en clair dans `config.json`, les logs ou les commits.
- Toute modification doit passer avant MR :
  - `bun run check`, `bun run lint`, `bun test`, `bun run build`
  - `cargo fmt --all -- --check`
  - `cargo clippy -p pharos-core --all-targets -- -D warnings` et `cargo test -p pharos-core`
  - Pipeline CI complet, y compris `windows-build` (`cargo xwin clippy` + `cargo tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis`).
