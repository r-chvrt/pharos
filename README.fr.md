<div align="center">

# Pharos

**Un client de bureau pour Windows et Linux qui réunit tes serveurs Linux dans une fenêtre : une application de zone de notification pour la santé via Prometheus, et une console SSH avec SFTP, Docker et commandes multi-serveurs.**

[![CI](https://img.shields.io/github/actions/workflow/status/r-chvrt/pharos/ci.yml?branch=main&label=CI&logo=github)](https://github.com/r-chvrt/pharos/actions/workflows/ci.yml)
[![Dernière version](https://img.shields.io/github/v/release/r-chvrt/pharos?sort=semver&label=version)](https://github.com/r-chvrt/pharos/releases/latest)
[![Téléchargements](https://img.shields.io/github/downloads/r-chvrt/pharos/total)](https://github.com/r-chvrt/pharos/releases)
[![Licence : GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue.svg)](LICENSE)
[![Plateforme](https://img.shields.io/badge/plateforme-Windows%20%7C%20Linux-0078D6)](#installation)
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](#technologies)
[![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)](#technologies)
[![Rust](https://img.shields.io/badge/Rust-stable-000000?logo=rust&logoColor=white)](#technologies)
[![Bun](https://img.shields.io/badge/Bun-1.3+-f472b6?logo=bun&logoColor=white)](#technologies)

[English](README.md) · [Guide utilisateur](https://r-chvrt.github.io/pharos/fr.html) · [Journal des versions](CHANGELOG.md) · [Anomalies](https://github.com/r-chvrt/pharos/issues)

<img src="docs/screenshots/console-fr.png" alt="Démonstration de Pharos avec deux sessions SSH dans la colonne Connexions et l’onglet Docker ouvert" width="100%">

</div>

Pharos remplit deux rôles dans une seule petite application de bureau. Elle montre d'un coup d'œil l'état de vos machines, à partir de Prometheus et `node_exporter`, et garde une console serveur à un clic : terminal SSH, navigateur SFTP, vue Docker et commandes groupées.

Aucun agent à installer sur les serveurs, aucune base de données, aucun compte dans le cloud. Pharos n'ouvre que les connexions HTTP et SSH que vous configurez.

## Fonctions

### Supervision depuis la zone de notification

<img src="docs/screenshots/tray-fr.png" alt="Fenêtre de la zone de notification de Pharos : état global, puis une carte par serveur avec CPU, RAM, charge, réseau et disques" width="220" align="right">

- **Icône** dont la couleur donne l'état global : OK, avertissement, critique ou hors ligne.
- **Aperçu rapide** avec une carte par serveur : CPU, mémoire, charge, réseau et disques, avec des courbes sur 15 min, 1 h ou 6 h.
- **Widget de bureau** qui reste à l'écran, avec l'état seul ou les métriques des serveurs choisis.
- **Plusieurs sources Prometheus**, ou un seul agrégateur comme promxy. Les serveurs sont découverts, puis renommés ou masqués.
- **Règles de santé** calculées en Rust. Un serveur que Prometheus ne remonte plus est affiché hors ligne, jamais supposé sain.

<br clear="right">

### Console serveur

Ouvrez et gérez vos sessions dans la colonne Connexions, puis choisissez un outil dans la barre horizontale. Chaque session ouverte garde son outil actif. Les notifications apparaissent en bas à droite.

- **Terminal SSH** avec plusieurs sessions simultanées, gérées dans la colonne de gauche, et des raccourcis clavier.
- **Navigateur SFTP** : parcourir, télécharger, prévisualiser du texte et du JSON jusqu'à 1 Mio. L'envoi, glisser-déposer compris, seulement s'il est activé pour le serveur.
- **Docker** : état, santé et journaux des conteneurs, démarrer / arrêter / redémarrer après confirmation, et les journaux de 12 conteneurs au plus réunis dans une seule vue.
- **Vue Métriques** pour un serveur relié à une sonde Prometheus : CPU, mémoire et réseau sur 1 h, 6 h ou 24 h.
- **Commandes groupées** : une commande, un résultat par serveur, des groupes de serveurs enregistrés, la relance sur les seuls échecs, un historique local.
- **Journal d'événements** qui liste les alertes Docker, de supervision et SSH récentes en lignes compactes.
- **Import depuis `~/.ssh/config`** : vous relisez et cochez chaque serveur avant sa création.
- **Serveurs de rebond (ProxyJump)** : joindre un serveur en passant par quatre autres fiches au plus, dans l'ordre. Désactivé par défaut.

### Sécurité

- Mots de passe, phrases de passe et jetons sont dans le coffre du système (Gestionnaire d'identification Windows, Secret Service sous Linux), jamais dans le fichier de configuration.
- La clé d'hôte SSH est confirmée à la première connexion, puis épinglée ; une clé différente est refusée. Derrière un rebond, chaque clé doit déjà être épinglée, et un compte root ne peut pas servir de rebond.
- La connexion `root` est désactivée par défaut et journalisée. Les actions Docker ne sont jamais proposées sur un compte root. `sudo` s'utilise sur un serveur à la fois, avec le mot de passe saisi à chaque fois et jamais conservé.
- Verrouillage facultatif de la console, export sans secret, ni transfert d'agent, ni X11, ni redirection de port.
- Mise à jour dans l'app, facultative : le paquet vient de la dernière version GitHub et n'est installé que si son SHA-256 correspond à `SHA256SUMS.txt`, après votre clic.

Interface en français, anglais, espagnol, allemand, portugais du Brésil, italien et néerlandais.

## Installation

Téléchargez le fichier de votre système depuis la [dernière version](https://github.com/r-chvrt/pharos/releases/latest) et vérifiez-le avec `SHA256SUMS.txt`. Les versions suivantes peuvent être téléchargées et vérifiées depuis **Paramètres → Général**, une fois le signalement des nouvelles versions activé.

| Système | Fichier | Remarques |
|---|---|---|
| Windows 10 / 11, x64 | `Pharos_x.y.z_x64-setup.exe` | Installation par utilisateur, sans droits administrateur |
| Debian 12, Ubuntu 22.04 ou plus récent | `Pharos_x.y.z_amd64.deb` | `sudo apt install ./Pharos_x.y.z_amd64.deb` |
| Autre Linux, x64 | `Pharos_x.y.z_amd64.AppImage` | `chmod +x`, puis lancez-le |

Sous Linux, Pharos a besoin de WebKitGTK 4.1, d'un Secret Service (GNOME Keyring ou KWallet) et d'une zone de notification compatible AppIndicator. La supervision demande un point d'accès Prometheus avec `node_exporter` ; la console n'a besoin que de SSH.

**Pour commencer :** ouvrez **Paramètres** depuis l'icône, ajoutez une source Prometheus pour superviser, ou un serveur SSH pour ouvrir la console. Le [guide utilisateur](https://r-chvrt.github.io/pharos/fr.html) détaille chaque étape.

## Technologies

| Couche | Technologie |
|---|---|
| Application de bureau | [Tauri 2](https://tauri.app) : zone de notification, fenêtres, démarrage automatique |
| Interface | [Svelte 5](https://svelte.dev), TypeScript (strict), CSS écrit à la main, [xterm.js](https://xtermjs.org) |
| Cœur | Crate Rust `pharos-core` : `reqwest` pour Prometheus, `russh` et `russh-sftp` pour SSH et SFTP, `tokio` |
| Secrets | `keyring`, sur le Gestionnaire d'identification Windows ou le Secret Service Linux |
| Build et tests | Bun, `bun test`, `cargo test`, GitHub Actions pour la CI et les versions |

## Comment ce projet est construit

Pharos est un projet piloté par l'IA, pas une application « vibe-codée ». Je suis ingénieur DevOps : j'écris une partie du code moi-même et j'orchestre le reste, développé par des agents IA sous ma direction. Rien n'arrive sur `main` sans merge request, relecture du code, tests automatisés et compilation en CI sous Windows et Linux.

## Contribuer et licence

Consulte le [guide de contribution](CONTRIBUTING.md) pour [signaler un bug](https://github.com/r-chvrt/pharos/issues/new?template=bug_report.yml), [proposer une fonctionnalité](https://github.com/r-chvrt/pharos/issues/new?template=feature_request.yml) ou [préparer une pull request](.github/PULL_REQUEST_TEMPLATE.md). Le [guide de développement](docs/development.md) explique comment compiler et tester Pharos.

Signale toute faille en privé en suivant les consignes de [SECURITY.md](SECURITY.md).

[GNU GPL v3.0 ou ultérieure](LICENSE).
