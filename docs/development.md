---
title: Développement de Pharos
lang: fr
---

# Développement de Pharos

[Guide utilisateur](fr.md) · [User guide](index.md)

## Construire et tester

Installe Rust stable, Bun 1.3 ou ultérieur et les [prérequis Tauri](https://tauri.app/start/prerequisites/). Sous Linux, la CI utilise notamment les paquets de développement WebKitGTK 4.1, Ayatana AppIndicator, librsvg, D-Bus et OpenSSL. Sous Windows, elle utilise les outils de compilation MSVC.

```sh
bun install --frozen-lockfile
bun run dev        # Aperçu dans le navigateur
bun tauri dev      # Application de bureau
bun tauri build    # Paquets dans target/release/bundle
```

L’aperçu web expose aussi `/docker.html`, une page de développement avec des données de démonstration pour la vue cAdvisor. Dans l’application, la vue s’appuie sur les [métriques cAdvisor collectées par Prometheus](docker-view.md). Pour les états et les journaux fournis par Docker, utilise l’onglet Docker de la console SSH.

```sh
bun run check
bun test
bun run build
cargo fmt --all -- --check
cargo clippy -p pharos-core --all-targets -- -D warnings
cargo test -p pharos-core
```

L’interface est dans `src/` (Svelte et TypeScript), l’intégration au bureau dans `src-tauri/` (Tauri et Rust) et le cœur indépendant de l’interface dans `crates/pharos-core/`.

## Mettre à jour la documentation

Pour une évolution visible, mets à jour `CHANGELOG.md` et les passages concernés dans les deux guides, `docs/index.md` et `docs/fr.md`. Adapte les README si la présentation, l’installation rapide ou les captures changent. Utilise des données de démonstration pour les captures. Avant une publication, vérifie que les guides décrivent les menus et le comportement de la version publiée.

Dans GitHub Pages, la source du site est la branche `main`, dossier `/docs`, en mode **Deploy from a branch**. GitHub construit les pages avec Jekyll une fois le dossier reçu par le miroir. Après publication, vérifie les deux guides depuis [la page d’accueil](https://r-chvrt.github.io/pharos/), y compris les liens de langue et la recherche.

## Versions

Pharos suit le [versionnage sémantique](https://semver.org/lang/fr/). Avant de poser un tag, mets à jour le journal des changements et fais correspondre la version de `package.json` et celle de `src-tauri/Cargo.toml`. Une version candidate utilise un suffixe tel que `-rc.1`.

La CI doit passer sous Windows et Linux avant de créer le tag `v<version>` sur le commit validé. Le workflow de publication vérifie que le tag correspond à `package.json` et publie les paquets avec `SHA256SUMS.txt` et les notes tirées du journal des changements.
