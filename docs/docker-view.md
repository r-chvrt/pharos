# Vue Docker en lecture seule

Vue des conteneurs d'une source Prometheus, à partir des métriques **cAdvisor**.
Aucune action, aucun accès au socket Docker, aucune commande `docker` par SSH.

## Ce qui est lu

Pour chaque source Prometheus activée, Pharos interroge `/api/v1/query` avec
l'authentification déjà configurée pour cette source :

| Colonne            | Requête PromQL (résumé)                                                         |
| ------------------ | ------------------------------------------------------------------------------- |
| présence cAdvisor  | `count(container_memory_working_set_bytes)`                                      |
| nom, image, CPU    | `sum by (instance, server, job, name, image) (rate(container_cpu_usage_seconds_total{name!="",name!~".*[.]slice"}[2m])) * 100` |
| mémoire utilisée   | `sum by (instance, server, job, name) (container_memory_working_set_bytes{name!="",name!~".*[.]slice"})` |
| limite mémoire     | `max by (instance, server, job, name) (container_spec_memory_limit_bytes{name!="",name!~".*[.]slice"})` |
| uptime             | `max by (instance, server, job, name) (time() - container_start_time_seconds{name!="",name!~".*[.]slice"})` |
| dernier vu, image  | `max by (instance, server, job, name, image) (time() - container_last_seen{name!="",name!~".*[.]slice"})` |
| redémarrages       | `max by (instance, server, job, name) (container_restart_count{name!="",name!~".*[.]slice"})` (optionnel) |

Le filtre `.*[.]slice` écarte les cgroups systemd sans utiliser l'échappement
`\.`, que Prometheus refuse (« unknown escape sequence »). Un conteneur Docker
littéralement nommé `quelque.chose.slice` serait masqué (cas marginal).

Les requêtes regroupent par `instance`, `server` et `job` : une source de type
promxy qui agrège plusieurs hôtes garde deux conteneurs homonymes séparés, même
si tous deux sont scrapés à la même adresse `cadvisor:8080`. La colonne
« Hôte » affiche `server` quand il existe, sinon `instance`.

## Règles d'affichage

- **cAdvisor absent** : la requête de présence ne renvoie **aucune série** (et
  non `0`) ; la source est marquée « cAdvisor non disponible ». Un source sans
  cAdvisor n'est jamais confondue avec un hôte sans conteneur.
- **Vide** : cAdvisor répond mais ne voit aucun conteneur → « aucun conteneur ».
- **Partiel** : si une ou plusieurs requêtes par conteneur échouent (refus,
  délai, authentification), la source passe en « Partiel » et la liste des
  métriques manquantes est affichée. Les colonnes concernées montrent `—`.
  Si **toutes** les requêtes échouent, la source est en erreur, pas vide. Le
  premier message d'erreur Prometheus reste affiché pour le diagnostic. Une
  limite mémoire dont la requête a échoué s'affiche `—`, jamais « sans
  limite ». L'image est prise sur la requête CPU et, à défaut, sur « dernier
  vu » : une panne du CPU ne la fait pas disparaître sans explication.
- **Champ manquant** : affiché `—`, jamais `0`.
- **Limite mémoire** `0` ou au-delà de `1e18` (sentinelle « illimitée ») →
  « sans limite ».
- **CPU** : pourcentage d'un cœur, donc `250 %` = 2,5 cœurs. Ce n'est pas un
  pourcentage de l'hôte.
- **État** : cAdvisor n'expose pas l'état Docker. Pharos utilise l'âge calculé
  **par Prometheus** (`time() - container_last_seen`) : « actif » à moins de
  120 s, « arrêté » au-delà, « inconnu » si la métrique manque. L'horloge du PC
  n'intervient pas, donc un décalage avec le serveur ne fausse pas l'état. Un
  conteneur arrêté depuis longtemps peut disparaître complètement des séries
  cAdvisor : il n'apparaît alors plus.
- **Redémarrages** : cAdvisor standard ne publie pas de compteur de
  redémarrages. La colonne reste `—` sauf si la source expose
  `container_restart_count`.
- **Gros parc** : au-delà de **250 conteneurs** par source, seuls les 250
  premiers du tri courant sont affichés, avec un bandeau explicite ; le filtre
  texte permet d'atteindre les autres.

## Erreurs

Chaque source est indépendante : une source injoignable ou en erreur HTTP
affiche son message sans cacher les autres. Les erreurs d'authentification sont
celles du client Prometheus existant.

## Prévisualisation

`bun run dev` puis <http://localhost:1420/docker.html>. Hors application Tauri,
la page utilise un jeu de données de démonstration (badge « Démonstration »).
Elle n'applique pas encore le thème choisi : le branchement dans le rail, en P1,
la fera passer par le même `appearance()` que les fenêtres de l'application.

## Limites connues

- Le rendu dépend de l'intervalle de scrape : un conteneur très récent peut
  manquer au premier rafraîchissement.
- Pas d'historique, pas de journaux, pas de statistiques par cœur ou par réseau.
- Le backend lit les séries sur une fenêtre de 2 minutes pour le CPU ; un hôte
  avec beaucoup de conteneurs fait autant de séries que cAdvisor en publie.
- Les labels `name`/`image`/`server` viennent de cAdvisor et de la configuration
  de scrape ; un exporteur qui les nomme autrement n'est pas couvert.
