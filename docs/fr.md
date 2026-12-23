---
title: Guide utilisateur de Pharos
lang: fr
other_language: /
---

# Guide utilisateur de Pharos

[English](index.md) · [Développement](development.md) · [Versions](https://github.com/r-chvrt/pharos/releases)

- [Installation](#installation)
- [Supervision](#supervision)
- [Console serveur](#console-serveur)
- [Sécurité et sauvegardes](#sécurité-et-sauvegardes)
- [Dépannage](#dépannage)
- [Nouveautés de la 0.8](#nouveautés-de-la-08)
- [Nouveautés de la 0.7](#nouveautés-de-la-07)
- [Nouveautés de la 0.6](#nouveautés-de-la-06)
- [Nouveautés de la 0.5](#nouveautés-de-la-05)

![Démonstration de Pharos avec deux sessions SSH dans la colonne Connexions et l’onglet Docker ouvert](screenshots/console-fr.png)

## Installation

Télécharge le paquet et le fichier `SHA256SUMS.txt` depuis la [même version](https://github.com/r-chvrt/pharos/releases/latest).

- **Windows 10 ou 11, x64.** Lance l’installateur `.exe`. L’installation se fait pour ton compte. Pharos utilise WebView2, que l’installateur peut installer sous Windows 10.
- **Debian ou Ubuntu, x64.** Lance `sudo apt install ./Pharos_x.y.z_amd64.deb` avec le nom du fichier téléchargé. Utilise une distribution qui fournit WebKitGTK 4.1.
- **Autres distributions Linux, x64.** Rends l’AppImage exécutable avec `chmod +x Pharos_x.y.z_amd64.AppImage`, puis lance-la. Il faut une zone de notification compatible AppIndicator pour l’icône et un service Secret Service déverrouillé pour retrouver les identifiants enregistrés.

Avant l’installation, compare l’empreinte SHA-256 avec la ligne du paquet dans `SHA256SUMS.txt`. Si elle diffère, télécharge à nouveau le fichier avant de l’installer.

```powershell
Get-FileHash -Algorithm SHA256 .\Pharos_x.y.z_x64-setup.exe
```

```sh
sha256sum Pharos_x.y.z_amd64.deb
```

Remplace les noms d’exemple par celui du paquet téléchargé.

## Supervision

1. Configure Prometheus pour collecter les métriques de `node_exporter` sur les machines à surveiller.
2. Ouvre les **Paramètres** depuis l’icône Pharos. Ajoute l’URL du serveur Prometheus ou d’un agrégateur compatible comme promxy dans **Sources Prometheus**.
3. Teste la connexion et lance la découverte des serveurs. Donne un nom reconnaissable à chaque machine et masque les entrées inutiles.
4. Active le widget si tu veux garder les indicateurs à l’écran. Le menu de l’icône ouvre aussi l’aperçu des métriques récentes.

Pharos utilise les données du collecteur pour l’état des hôtes, le CPU, la charge, la mémoire, les disques et le réseau. Une cible absente est affichée hors ligne. La configuration SSH est indépendante de la supervision.

## Console serveur

Si les paramètres sont illisibles au démarrage, sélectionne **Recharger** pour réessayer sans redémarrer. Le verrouillage de la console bloque aussi l’accès au journal.

Choisis un serveur dans la colonne **Connexions** pour ouvrir ou afficher sa session. Dans la colonne déployée, clique sur l’icône d’engrenage à droite du nom pour modifier les réglages SSH. La même ligne permet de reconnecter, déconnecter et fermer la session. Déconnecter garde la session ouverte. Fermer vide aussi son terminal et réinitialise l’outil sélectionné. Choisis ensuite un outil dans la barre horizontale. Chaque session ouverte garde son outil actif. **Paramètres** se trouve sous **Événements**, au bas de la colonne. Effacer le journal demande confirmation et concerne tous les événements, même sous filtre.

Si SFTP ne trouve aucun dossier accessible, vérifie les racines autorisées du serveur puis actualise. Échap ramène de l’aperçu au fichier. Si les métriques ne répondent plus, l’heure des dernières données reste visible pour les relevés de moins d’une heure. Les logs Docker distinguent un journal vide, un filtre sans résultat et une lecture impossible.

- **SSH.** Ajoute un serveur avec son nom d’hôte, son port, son compte et le mode d’authentification, ou utilise **Paramètres → Serveurs SSH → Importer depuis `~/.ssh/config`** pour relire et confirmer des fiches proposées (`HostName`, `Port`, `User`, clé dans `~/.ssh`) depuis ta configuration OpenSSH locale. Aucun import automatique ; l’accès root et l’envoi SFTP restent désactivés par défaut, et les secrets restent dans le coffre système. Avant d’accepter la clé, compare son empreinte avec celle fournie par l’administrateur. Ouvre le serveur pour lancer un terminal. Utilise `Ctrl+Maj+C` et `Ctrl+Maj+V` pour copier et coller dans le terminal, ou la souris comme dans PuTTY : sélectionner copie, la molette colle et le clic droit étend la sélection. **Paramètres → Terminal** change le rôle des boutons (xterm, Compromis, Windows) et la copie automatique, avec d’autres options de PuTTY : souris des programmes distants, code de Retour arrière, historique, sonnette et fermeture des sessions. Maintiens `Maj` quand un programme distant comme vim ou tmux utilise la souris ; `Ctrl` + clic droit ouvre toujours le menu.
- **Enregistrement de session.** Dans un terminal connecté, clique sur **Enregistrer** pour écrire ce qu’il affiche dans un fichier texte. Chaque enregistrement commence par un avertissement à accepter : le fichier n’est pas chiffré et peut contenir des mots de passe ou des jetons affichés à l’écran ou tapés dans une commande. Une saisie masquée, comme une demande de mot de passe, n’est pas enregistrée. Les couleurs sont retirées et les corrections de ligne appliquées ; les programmes plein écran comme vim ou htop ne laissent que des fragments. Un point rouge signale le serveur jusqu’à **Arrêter l’enregistrement** ou la fin de la connexion. Une reconnexion ne reprend pas l’enregistrement.
- **Serveurs de rebond (ProxyJump).** Si un serveur n’est joignable que par un bastion, ajoute jusqu’à quatre autres fiches dans **Serveurs de rebond** de sa fiche, dans l’ordre de connexion. Chaque rebond et la destination doivent d’abord avoir une empreinte épinglée : Pharos ne propose jamais d’approuver une clé derrière un rebond, donc connecte-toi une fois directement à chacun, ou saisis l’empreinte fournie par l’administrateur. Un compte root ne peut pas servir de rebond. Un rebond en échec est nommé dans l’erreur (par exemple « Rebond 2 : … »). La chaîne reste sur cet ordinateur : l’import d’une sauvegarde ne la reprend pas.
- **SFTP.** Parcours les fichiers, télécharge-les et prévisualise les fichiers texte jusqu’à 1 Mio (JSON indenté avec bascule brut, recherche numérotée avec compteur de lignes et refus explicite au-delà de 1 Mio). Pour envoyer des fichiers, active cette option dans la fiche du serveur et utilise une session sans root : tu peux sélectionner des fichiers ou les glisser-déposer dans le dossier courant. L’envoi demande toujours confirmation avant un écrasement et passe par un fichier temporaire, renommé à la fin. Si tu changes de dossier pendant un chargement, Pharos affiche le dernier dossier sélectionné.
- **Docker.** Dans une session SSH, ouvre la vue Docker pour lire l’état des conteneurs et leurs journaux, et pour démarrer, arrêter ou redémarrer un conteneur. Chaque action demande une confirmation et affiche d’abord la commande exacte. Le compte SSH doit avoir accès à Docker. Les actions ne sont pas disponibles sur un compte root. Depuis la barre latérale de la console, **Logs Docker** permet aussi de sélectionner plusieurs conteneurs sur des serveurs connectés, de lire leurs lignes récentes, de filtrer par texte/serveur/conteneur et d’identifier chaque ligne par serveur et conteneur. Utilise **Copier** pour copier les lignes filtrées. Pharos signale un échec si le presse-papiers est inaccessible. La vue des métriques cAdvisor utilise Prometheus et estime l’activité à partir de la dernière observation.
- **Journal d’événements.** Ouvre le tiroir **Événements** depuis la barre latérale de la console pour retrouver les alertes récentes (conteneurs Docker arrêtés ou `unhealthy`, seuils de supervision Prometheus, changements de clé ou de port SSH), même après avoir fermé une notification. La barre à gauche de chaque ligne indique la gravité. Le journal est stocké localement (plafonné, jamais exporté), permet de marquer comme lu ou d’effacer, et est aussi vidé lors de l’effacement de l’historique local.
- **Métriques.** Quand la fiche d’un serveur a une sonde Prometheus, l’onglet **Métriques** affiche le CPU, la mémoire et le réseau entrant et sortant sur 1 h, 6 h ou 24 h, avec les valeurs actuelle, moyenne et maximale. Si l’actualisation échoue, Pharos affiche l’erreur et masque les mesures qui datent d’au moins une heure. Sans sonde, l’onglet est masqué et rien n’est demandé.
- **Commandes groupées.** Sélectionne les serveurs (ou coche/décoche un groupe de serveurs enregistré en un clic ; tu peux créer, renommer et supprimer tes groupes directement depuis le sélecteur) et saisis une commande sur une ligne. Vérifie la liste dans la confirmation. Chaque serveur affiche un statut, un code de sortie, une sortie et une durée. Pharos peut réutiliser une session ouverte. Une commande peut continuer côté serveur après l’expiration du délai d’attente dans Pharos.
- **sudo.** Pharos le propose sur un serveur à la fois lorsque le compte SSH appartient à `sudo` ou `wheel`. Saisis le mot de passe à chaque exécution.

## Sécurité et sauvegardes

- Le Gestionnaire d’identification Windows ou le service Secret Service de Linux conserve les mots de passe et phrases secrètes SSH ainsi que les jetons Prometheus. Déverrouille le coffre système lorsque Pharos doit relire un identifiant.
- Pharos mémorise la clé d’hôte SSH après validation et refuse une autre clé. Si un changement est prévu, vérifie la nouvelle empreinte par un canal de confiance avant de la remplacer.
- L’accès SSH root exige une autorisation par serveur, une authentification par clé et une empreinte renseignée à l’avance. Les connexions root et chaque action Docker sont journalisées. Docker et les commandes groupées ont des autorisations distinctes. Les serveurs root sont décochés par défaut pour les commandes groupées.
- Utilise **Paramètres → Import / Export** pour sauvegarder les fiches SSH, les réglages ou les deux. L’export exclut les secrets et les clés SSH. **Fusionner** ajoute ou met à jour les entrées. **Remplacer** supprime aussi les entrées absentes du fichier. Un import ne peut accorder de nouveaux droits root ou d’envoi SFTP.

## Dépannage

- **Icône absente sous Linux.** Vérifie la prise en charge d’AppIndicator par le bureau. Sous GNOME, utilise une extension compatible. Si le clic sur l’icône n’ouvre rien, passe par son menu contextuel.
- **Identifiants indisponibles.** Sous Windows, vérifie que tu utilises le compte qui les a enregistrés dans le Gestionnaire d’identification. Sous Linux, déverrouille le service Secret Service du bureau, par exemple GNOME Keyring ou KWallet.
- **L’AppImage ne démarre pas.** Vérifie la disponibilité de WebKitGTK 4.1 et de FUSE. Sous Debian ou Ubuntu, tu peux utiliser le paquet `.deb`.
- **Aucune métrique.** Depuis le même ordinateur, vérifie l’URL du collecteur, l’authentification et l’état des cibles dans Prometheus. Vérifie que le collecteur interroge `node_exporter`.
- **Accès Docker refusé.** Vérifie les droits du compte SSH avec l’administrateur du serveur.
- **Clé SSH modifiée.** Compare l’empreinte affichée avec celle de l’administrateur avant de modifier la fiche.

## Nouveautés de la 0.8

Cette version rafraîchit l’interface et ajoute deux fonctions à activer soi-même. Les parcours habituels sont décrits dans [Console serveur](#console-serveur).

- **Interface rafraîchie.** Inter Tight est la police par défaut des nouvelles installations et des réglages réinitialisés ; une police déjà choisie est conservée, et Manrope reste disponible dans **Paramètres → Apparence**. La **Commande groupée** et les onglets de session (Terminal, Fichiers, Commandes, Docker, Métriques) sont plus compacts, les Paramètres et le répertoire de commandes sont redessinés, les icônes sont unifiées et la vue Fichiers suit le même style. L’ordre des menus et des réglages ne change pas.
- **Serveurs de rebond (ProxyJump).** Un serveur peut être joint par jusqu’à quatre autres fiches enregistrées, dans l’ordre. La fonction est désactivée par défaut : un serveur n’utilise aucun rebond tant que tu n’en ajoutes pas dans sa fiche. Chaque rebond et la destination doivent avoir une empreinte épinglée, et un compte root ne peut pas servir de rebond. L’import d’une sauvegarde ne reprend pas la chaîne.
- **Mise à jour dans l’app (facultative).** Avec **Signaler les nouvelles versions de Pharos** activé dans **Paramètres → Général**, Pharos peut télécharger le paquet de ton installation depuis la dernière version stable publiée sur GitHub. Il ne le garde que si son empreinte SHA-256 correspond au `SHA256SUMS.txt` de la version, et refuse la mise à jour si le paquet ou l’empreinte ne correspond pas. Rien n’est installé sans ton clic et ta confirmation. Un paquet `.deb` est enregistré dans ton dossier Téléchargements avec la commande d’installation à copier. Désactive le signalement pour couper la vérification et le téléchargement.

## Nouveautés de la 0.7

Ces changements réorganisent la console et fiabilisent les vues du client complet. Le détail de chaque parcours figure dans [Console serveur](#console-serveur).

- **Sessions SSH regroupées dans la colonne Connexions.** Un clic sur un serveur ouvre ou affiche sa session ; la même ligne permet de reconnecter, déconnecter et fermer la session, y compris en mode replié. Les outils restent en ligne horizontale, chaque session conserve son outil actif et les contrôles du terminal n’apparaissent que dans l’onglet Terminal. Ouvrir un serveur depuis le journal d’événements quitte désormais les logs multi-conteneurs.
- **Notifications en toasts.** Les retours et alertes apparaissent en bas à droite : les confirmations disparaissent après cinq secondes (avec pause au survol ou au focus), tandis que les erreurs et alertes Docker restent visibles et se ferment une par une.
- **Paramètres et formulaires.** Les réglages sont regroupés par sections dédiées avec des sélecteurs d’apparence utilisables au clavier, un avertissement avant de quitter des modifications non enregistrées et le focus automatique sur le premier champ SSH invalide.
- **Sécurité et démarrage.** Effacer tout le journal d’événements demande confirmation même sous filtre, les commandes groupées placent le focus initial sur **Annuler**, le verrouillage bloque aussi le tiroir d’événements et les dialogues ouverts, et un bouton **Recharger** permet de réessayer si la configuration ne peut pas être lue au démarrage.
- **États, lisibilité et petites fenêtres.** Les réponses Docker tardives d’une ancienne sélection ou d’une vue fermée sont ignorées. SFTP explique les racines vides et rend le focus après l’aperçu ; les métriques en cache sont signalées ; les logs Docker distinguent un journal vide, un filtre sans résultat et une lecture impossible. Les vues et marges s’adaptent aux petites fenêtres (960 px) et le repère d’alerte SSH garde son contraste sur les trois thèmes.

## Nouveautés de la 0.6

Ces fonctions sont arrivées avec la version 0.6. La plupart sont décrites dans les sections précédentes ; cette liste en fait le tour.

- **Actions Docker.** Démarre, arrête ou redémarre un conteneur depuis la vue Docker, après une confirmation qui affiche la commande exacte. Indisponible sur un compte root. Voir [Console serveur](#console-serveur).
- **Logs de plusieurs conteneurs.** **Logs Docker**, dans la barre latérale de la console, réunit les lignes récentes de 12 conteneurs au plus sur les serveurs connectés, avec des filtres par texte, serveur et conteneur.
- **Glisser-déposer SFTP.** Dépose des fichiers dans le dossier courant quand l’envoi est activé ; l’aperçu gagne une bascule JSON et une recherche numérotée.
- **Journal d’événements.** Le tiroir **Événements** garde les alertes Docker, de supervision et SSH récentes, même après la fermeture d’une notification.
- **Onglet Métriques.** CPU, mémoire et réseau sur 1 h, 6 h ou 24 h pour un serveur relié à une sonde Prometheus.
- **Groupes de serveurs.** Enregistre une sélection de serveurs dans **Commande groupée** et coche tout le groupe en un clic.
- **Import depuis `~/.ssh/config`.** **Paramètres → Serveurs SSH** liste les hôtes de ta configuration SSH locale ; tu choisis ceux à créer.
- **Gestion des alias.** Dans le répertoire de commandes, **✎** modifie un alias (libellé et commande), **×** le supprime après confirmation et **+** copie un exemple intégré dans **Mes commandes**.
- **Relance des échecs.** Si des serveurs ont échoué, **Relancer sur les serveurs en échec** reprend la même commande pour ces seuls serveurs et réaffiche la confirmation. Non proposé après une commande `sudo`, dont le mot de passe n’est pas conservé.
- **Sessions SSH.** Ferme une session avec **×** ou un clic molette sur son serveur dans la colonne, ou utilise `Ctrl+Maj+W` pour la session affichée. `Ctrl+W` seul reste au shell distant. Les sessions ouvertes se terminent au redémarrage de Pharos.

## Nouveautés de la 0.5

Ces fonctions sont arrivées avec la version 0.5. Les sections précédentes décrivent le reste de l’application.

- **Paramètres → Supervision** regroupe le collecteur Prometheus, la fréquence de collecte et les seuils. **Compagnon** contient les réglages du widget. Le tableau **Serveurs suivis** règle séparément la présence dans le widget et les alertes. Renseigne **Sonde Prometheus** dans une fiche SSH pour la relier aux métriques du collecteur.
- **Général** regroupe la langue et le démarrage. **Apparence**, **Sécurité**, **Transferts** et **Import / Export** ont chacun un onglet. Utilise les flèches pour changer une option d’apparence. Les erreurs apparaissent en bas à droite avec un bouton de fermeture. Les confirmations disparaissent après cinq secondes, sauf au survol ou quand elles ont le focus. À l’enregistrement d’un serveur SSH, le premier champ invalide reçoit le focus.
- **Paramètres → Sécurité** permet de verrouiller la console au démarrage, à la demande ou après une période d’inactivité. Le coffre système conserve une empreinte Argon2id du mot de passe. L’aperçu et le widget restent visibles pendant le verrouillage. Le verrou protège l’accès à la console et laisse les fichiers locaux en clair.
- Dans le répertoire de commandes, choisis un exemple intégré ou un alias pour préremplir le champ. Relis-le avant de l’exécuter. Si l’alias ou la fonction dépend d’un fichier d’initialisation du shell, active **Charger la configuration du shell** pour la commande. Pour garder une commande saisie, clique sur **Enregistrer comme alias** sous le champ et donne-lui un libellé : elle rejoint **Mes commandes**, ici et dans l’onglet Commandes de chaque serveur. Les alias sont stockés en clair : n’y mets jamais de mot de passe ni de jeton.
- Après une commande groupée, utilise **Copier tout** ou **Enregistrer (.txt)** pour réunir les statuts, les échecs et les sorties de chaque serveur dans un texte brut. Relis le contenu avant de le partager.
- **Historique local des commandes multi-serveurs.** Dans **Commande groupée**, l’onglet **Historique local** (à côté de **Commande**) liste les exécutions récentes que Pharos conserve localement (`multi-exec-history.json`, jamais exporté) avec la date, la commande et les résultats par serveur. Tu peux régler la durée de conservation (désactivé, 1, 7, 30 ou 90 jours), supprimer une entrée ou effacer tout l’historique depuis l’interface. Les commandes ou sorties semblant contenir des secrets sont exclues de l’enregistrement.
- Sur les serveurs SSH connectés autorisés pour Docker, Pharos surveille l’état et la santé des conteneurs en arrière-plan et avertit localement une seule fois lorsqu’un conteneur s’arrête ou devient `unhealthy`, même si la vue Docker est fermée. L’option **Alertes conteneurs** dans la vue Docker permet de désactiver ou réactiver ces alertes.
- **Signalement des changements de clé ou de port SSH.** Pharos mémorise localement le port et l’empreinte de la dernière connexion vérifiée (jamais exportés). Si le port ou l’empreinte configurée change, un repère apparaît dans la liste des serveurs et la fiche, et le terminal demande une vérification avant d’ouvrir la session. En cas de clé d’hôte différente détectée, l’empreinte attendue et l’empreinte reçue sont affichées côte à côte et la connexion reste refusée.
- **Raccourcis clavier.** `Ctrl+Tab` / `Ctrl+Maj+Tab` (ou `Ctrl+Page suiv.` / `Ctrl+Page préc.`) passent d’une session SSH ouverte à l’autre, dans l’ordre de la liste des serveurs. `Ctrl+Maj+1` à `9` ouvrent le serveur correspondant de la liste, et `Ctrl+Maj+Page suiv.` / `Ctrl+Maj+Page préc.` changent d’outil (Terminal, Fichiers, Commandes, Docker, Métriques). Ils marchent depuis le terminal sans être envoyés au serveur. La liste est dans **Paramètres → Terminal**.
- **Indicateur de mise à jour (facultatif, désactivé par défaut).** Dans **Paramètres → Général**, active **Signaler les nouvelles versions de Pharos**. Une fois par jour, quand la console est ouverte, Pharos envoie une requête HTTPS anonyme à `api.github.com` pour lire le numéro de la dernière version publiée. Si une version plus récente existe, un repère apparaît en bas de la barre latérale et ouvre la page GitHub de la version. Rien n’est téléchargé ni installé automatiquement.
  - **Télécharger et vérifier** (dans le même réglage) récupère le paquet de ton installation, uniquement depuis la dernière version stable publiée sur GitHub. Pharos ne le garde que si sa taille et son empreinte SHA-256 correspondent au `SHA256SUMS.txt` de cette version ; sinon la mise à jour est refusée et le fichier supprimé.
  - L’installation demande un second clic et revérifie le fichier avant. **Windows :** l’installateur se lance, puis Pharos se ferme. **AppImage :** le nouveau fichier remplace l’actuel, l’ancien reste à côté sous le nom `<nom>.old`, puis Pharos redémarre. **`.deb` :** le paquet vérifié est enregistré dans ton dossier Téléchargements ; copie la commande `sudo apt install` affichée et lance-la dans un terminal.
  - Désactive **Signaler les nouvelles versions de Pharos** pour couper la vérification et la proposition de téléchargement.
