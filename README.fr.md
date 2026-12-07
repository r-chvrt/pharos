<div align="center">

# Pharos

**Une application native de la zone de notification, pour Windows et Linux, qui surveille des serveurs Linux via Prometheus, avec une console SSH intégrée.**

[![CI](https://img.shields.io/github/actions/workflow/status/r-chvrt/pharos/ci.yml?branch=main&label=CI&logo=github)](https://github.com/r-chvrt/pharos/actions/workflows/ci.yml)
[![Dernière version](https://img.shields.io/github/v/release/r-chvrt/pharos?sort=semver&label=version)](https://github.com/r-chvrt/pharos/releases/latest)
[![Téléchargements](https://img.shields.io/github/downloads/r-chvrt/pharos/total)](https://github.com/r-chvrt/pharos/releases)
[![Licence : GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue.svg)](LICENSE)
[![Plateforme](https://img.shields.io/badge/plateforme-Windows%20%7C%20Linux-0078D6)](#pr%C3%A9requis)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](#technologies)
[![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)](#technologies)
[![Rust](https://img.shields.io/badge/Rust-stable-000000?logo=rust&logoColor=white)](#technologies)
[![Bun](https://img.shields.io/badge/Bun-1.3-f472b6?logo=bun&logoColor=white)](#technologies)

[English](README.md) · [Journal des versions](CHANGELOG.md) · [Anomalies](https://github.com/r-chvrt/pharos/issues)

</div>

Pharos vit dans la zone de notification de Windows ou de Linux et remplit deux rôles dans une seule petite application : montrer d'un coup d'œil l'état de vos machines, alimenté par Prometheus et `node_exporter`, et garder à un clic une console serveur — terminal SSH, navigateur SFTP, vue Docker.

C'est un outil de bureau pour un seul utilisateur : aucun agent à installer sur les serveurs, aucune base de données, aucun compte dans le cloud. Rien ne quitte votre réseau hormis les connexions HTTP et SSH que vous configurez vous-même.

<p align="center">
  <img src="docs/screenshots/tray-fr.png" alt="Fenêtre de la zone de notification de Pharos : état global, puis une carte par serveur avec CPU, RAM, charge, réseau et disques" width="396">
</p>

## Comment ce projet est construit

Pharos est un projet piloté par l'IA, pas une application « vibe-codée ». Je suis ingénieur DevOps : j'écris une partie du code moi-même et j'orchestre le reste, développé par des agents IA sous ma direction. Rien n'arrive sur `main` sans merge request, relecture du code, tests automatisés et compilation en CI sous Windows et Linux.

## Fonctionnalités

### Surveillance d'un coup d'œil

- **Icône dans la zone de notification** : pastille colorée selon l'état global (OK, attention, critique, hors ligne) et infobulle récapitulative. Clic droit pour *Ouvrir*, *Afficher / masquer le widget*, *Paramètres*, *Rafraîchir*, *Quitter*.
- **Flyout léger** qui se ferme à la perte de focus, sauf si vous l'épinglez. Courbes SVG sur 15 minutes, 1 heure ou 6 heures.
- **Widget de bureau** : petite fenêtre flottante déplaçable, position mémorisée. Deux modes — état seul, ou CPU / RAM / disque pour les hôtes choisis — et option *Toujours au premier plan*.
- **Plusieurs sources Prometheus** : ajout, activation, test et suppression ; les instances `node_exporter` sont découvertes automatiquement, puis renommées par alias ou masquées.
- **Règles de santé** évaluées en Rust à partir de `up`, du CPU, de la charge, de la mémoire, des systèmes de fichiers et des compteurs réseau. Un hôte absent de Prometheus est affiché hors ligne, jamais supposé sain.

### Console serveur

- **Terminal SSH** (xterm.js) : un onglet par serveur, redimensionnement, reconnexion, Ctrl+Maj+C / Ctrl+Maj+V, sans forwarding d'agent ni X11.
- **Navigateur SFTP**, en lecture seule par défaut : liste, tri, fil d'Ariane, téléchargement vers le chemin que vous choisissez. L'envoi n'existe que si vous l'activez serveur par serveur, jamais sur une session `root` ; le fichier passe par un nom temporaire puis un renommage, donc un transfert échoué laisse l'original intact.
- **Aperçu texte** pour `.env`, `.md`, `.yml`, `.json`, `.toml`, `.ini`, `.conf`, `.log`, `.sh`, `.xml`, `.csv`, `Dockerfile`, `Caddyfile`, `Makefile` et fichiers voisins : `<pre>` brut, aucun rendu HTML, recherche, limite à 1 Mio, jamais écrit sur disque ni dans le stockage local.
- **Onglet Docker** : liste des conteneurs avec état, santé et image, compteurs en marche / arrêtés / sains / malsains, et journaux à la demande (100 à 1000 lignes) par la session SSH déjà ouverte. Lecture seule.

### Modèle de sécurité

| Point | Traitement |
|---|---|
| Secrets | Phrases de passe SSH, mots de passe SSH et jetons Prometheus dans le coffre du système (**Gestionnaire d'identifiants Windows**, Secret Service sous Linux : GNOME Keyring ou KWallet), jamais dans le fichier de configuration, les journaux ou l'interface |
| Identité du serveur | L'empreinte est affichée et doit être confirmée à la première connexion, puis épinglée ; une clé différente est **refusée** avec la comparaison côte à côte |
| Connexion `root` | Refusée par défaut. Activation serveur par serveur, clé uniquement, empreinte saisie à l'avance, compte à rebours de 5 s à chaque connexion. Une option peut sauter le compte à rebours, jamais le reste. Chaque tentative est inscrite dans `audit.log` |
| Webview | CSP stricte, aucune capacité `fs` ni `dialog` : les dialogues de fichiers et les écritures passent par Rust |
| Privilèges | L'accès Docker exige que le compte SSH soit dans le groupe `docker` ; Pharos n'ajoute personne à un groupe et n'appelle jamais `sudo` |
| Réseau | Pas de forwarding d'agent, pas de X11, pas de tunnel |

### Apparence

- Manrope (embarquée, aucun téléchargement), Inter, ou la police du système ; quatre tailles de texte partagées par toutes les fenêtres et appliquées en direct.
- Une barre de titre dessinée par l'application et fondue dans le thème (réduire, agrandir, fermer), les bords restant redimensionnables.
- Installateur NSIS par utilisateur, sans droits administrateur ; installateur en français et en anglais.

## Technologies

| Couche | Technologie |
|---|---|
| Coquille de bureau | [Tauri 2](https://tauri.app) — icône de notification, positionnement des fenêtres, démarrage automatique, dialogues |
| Interface | [Svelte 5](https://svelte.dev) (runes), TypeScript strict, [Vite](https://vite.dev), CSS écrit à la main, aucun framework d'interface, aucune bibliothèque de graphiques |
| Terminal | [xterm.js](https://xtermjs.org) avec l'extension *fit* |
| Cœur (Rust) | Crate `pharos-core` : `reqwest` pour Prometheus, `russh` + `russh-sftp` pour SSH et SFTP, `tokio`, `serde`, `thiserror` |
| Secrets | Crate `keyring` sur le Gestionnaire d'identifiants Windows ou le Secret Service Linux |
| Tests | `bun test` pour l'interface, `cargo test` pour le cœur (avec un serveur HTTP Prometheus simulé) |
| Compilation | Bun pour l'interface, `cargo tauri build` et NSIS pour l'installateur, GitHub Actions pour la CI et les versions |

## Prérequis

- **Windows 10 ou 11, x64.** WebView2 est présent sur Windows 11 et installé par l'installateur sur Windows 10.
- **Linux x64** (paquet `.deb` pour Debian 12, Ubuntu 22.04 et suivantes ; AppImage pour les autres distributions) : WebKitGTK 4.1, un service de secrets (GNOME Keyring ou KWallet) pour garder les mots de passe, et une zone de notification compatible AppIndicator. Sous GNOME, il faut l'extension « AppIndicator and KStatusNotifierItem Support ».
- Un point d'accès **Prometheus** (ou compatible) exposant les métriques `node_exporter`, si vous voulez la surveillance. La console serveur ne demande que SSH.
- Pour compiler : Rust stable, Bun 1.3+, les [prérequis Tauri](https://tauri.app/start/prerequisites/) (outils de compilation MSVC) et NSIS, que `cargo tauri build` récupère seul. Sous Linux : `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libdbus-1-dev`, `libssl-dev`.

## Installation

Les fichiers sont joints à la [dernière version](https://github.com/r-chvrt/pharos/releases/latest), avec leurs empreintes dans `SHA256SUMS.txt`.

- **Windows** : lancez `Pharos_x.y.z_x64-setup.exe`. L'installation est par utilisateur, sans droits administrateur.
- **Debian, Ubuntu** : `sudo apt install ./Pharos_x.y.z_amd64.deb`.
- **Autres distributions** : `chmod +x Pharos_x.y.z_amd64.AppImage`, puis lancez-le.

### Premiers pas

Ouvrez Pharos depuis la zone de notification, puis ouvrez les **Paramètres**.

1. **Supervision** permet d’ajouter une source Prometheus et de tester la connexion pour découvrir les serveurs. Une adresse suffit si un agrégateur comme promxy regroupe plusieurs sources. Dans **Serveurs suivis**, choisissez les machines à afficher dans le widget et celles dont les alertes comptent dans le résumé.
2. **Serveurs SSH** permet d’ajouter un serveur. À la première connexion, vérifiez l’empreinte de sa clé via une source de confiance avant de l’enregistrer. Si Prometheus remonte ce serveur, choisissez la **Sonde Prometheus** dans sa fiche.
3. **Général** regroupe la langue, l’apparence, la sécurité et l’import/export. Le français, l’anglais, l’espagnol, l’allemand, le portugais brésilien, l’italien et le néerlandais sont disponibles. Le menu de la zone de notification suit ce réglage.
4. **Terminal et fichiers** regroupe les réglages du terminal et des transferts SFTP.

> **Mise à jour depuis une version antérieure à la 0.2.0 publiée** : l'identifiant de l'application a changé une seule fois, avant la première publication (`io.github.r-chvrt.pharos`). Désinstallez l'ancienne version avant d'installer celle-ci : la configuration repart d'un dossier neuf et les mots de passe ou phrases de passe SSH sont à ressaisir une fois.

## Compiler depuis les sources

```sh
bun install
bun run dev        # aperçu web sur http://localhost:1420
bun tauri dev      # application de bureau avec l'icône de notification
bun tauri build    # installateur NSIS (Windows) ou paquets deb et AppImage (Linux) dans target/release/bundle
```

Contrôles, les mêmes que la CI :

```sh
bun run check
bun test
cargo fmt --all -- --check
cargo clippy -p pharos-core --all-targets -- -D warnings
cargo test -p pharos-core
```

## Configuration

- Les réglages sont dans `config.json`, dans le dossier de l'application (`%APPDATA%\io.github.r-chvrt.pharos` sous Windows, `~/.config/io.github.r-chvrt.pharos` sous Linux) : sources Prometheus, serveurs SSH, position du widget, thème.
- Les secrets ne sont **pas** dans ce fichier : ils sont lus dans le coffre du système (Gestionnaire d'identifiants Windows ou Secret Service Linux), sous une clé par serveur.
- `audit.log`, à côté de la configuration, garde la trace des tentatives de connexion `root` (date, serveur, hôte — jamais une commande, un chemin ou un secret).

## Versionnage et publications

Pharos suit le [versionnage sémantique](https://semver.org/lang/fr/) : `MAJEUR.MINEUR.CORRECTIF`.

**Une seule source de vérité.** Le champ `version` de `package.json` est le seul endroit où une version est écrite. `src-tauri/tauri.conf.json` le lit directement et `src-tauri/Cargo.toml` le reprend.

**Un tag est une publication.** Pousser un tag nommé `v` suivi de la version exacte de `package.json` publie la version :

| Tag | Signification |
|---|---|
| `v0.3.0` | Nouvelles fonctionnalités |
| `v0.3.1` | Corrections seulement |
| `v1.0.0` | Première version stable |
| `v0.4.0-rc.1` | Version candidate, publiée en pré-version |

Étapes d'une publication :

```sh
# 1. mettre à jour la version dans package.json et src-tauri/Cargo.toml
# 2. mettre à jour CHANGELOG.md
git add package.json src-tauri/Cargo.toml CHANGELOG.md
git commit -m "chore(release): v0.3.0"
git tag -a v0.3.0 -m "Pharos v0.3.0"
git push origin main v0.3.0
```

Le workflow **Release** refuse alors un tag qui ne correspond pas à `package.json`, compile l'installateur NSIS et publie une version GitHub avec l'installateur joint et des notes générées depuis les commits. Une compilation sans tag est versionnée `X.Y.Z+<numéro de build>` et reste un artefact de CI.

## Structure du dépôt

| Chemin | Contenu |
|---|---|
| `src/` | Interface Svelte 5 et TypeScript, une seule arborescence de composants pour le flyout, le widget et la console |
| `src-tauri/` | Coquille Tauri : icône de notification, fenêtres, commandes IPC, intégration Windows et Linux |
| `crates/pharos-core/` | Rust indépendant de la plateforme : configuration, client Prometheus, règles de santé, SSH et SFTP, commandes Docker — compile et se teste sous Linux |
| `scripts/generate-icons.py` | Générateur reproductible d'icônes PNG/ICO, sans dépendance externe |
| `.github/workflows/` | CI sur push et demande de fusion, publication sur tag |

## Contribuer

Les anomalies et les demandes de fusion sont bienvenues. Gardez les identifiants et les commentaires en anglais, respectez la structure existante et lancez les contrôles ci-dessus avant d'ouvrir une demande de fusion. Un nouveau comportement vient avec un test ; un changement visible met à jour `CHANGELOG.md`.

## Licence

[GNU GPL v3.0 ou ultérieure](LICENSE). Toute version modifiée que vous distribuez reste sous la même licence, avec son code source.
