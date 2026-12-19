# Architecture

Statut : backend et frontend définis.

## Vue d'ensemble

Le dépôt Rust est un espace de travail Cargo : l'application (`src-tauri/`) et `src-tauri/mcp/` (crate `atlas-mcp`). Ce dernier fournit une bibliothèque partagée (protocole entre le relais et Atlas, nom et vérification du canal local) et le binaire `atlas-mcp`, relais MCP sur stdio lancé par Claude Desktop ou Claude Code. Le relais ne dépend ni de Tauri, ni de SSH : il transmet les appels d'outils à Atlas en cours d'exécution, seul à détenir la liaison (voir `docs/04-contrat-commandes.md`, « Accès pour Claude (MCP) »).

```
Frontend Vue
   │  invoke() et Channel
commands/            adaptateurs Tauri, très fins
   │
Modules métier       sftp, docker, systemd, scripts, resources (sans dépendance à Tauri)
   │
ssh                  connexion unique, canaux multiplexés
secrets, config      keyring, profils et scripts en JSON local
   │
VPS (SSH, port 22)
```

## Arborescence Rust

```
src-tauri/src/
├── lib.rs            point d'entrée Tauri 2 : enregistrement des commandes et de l'état
├── error.rs          enum AppError unique (thiserror), sérialisable vers le frontend
├── state.rs          AppState : connexion active + registres des flux et des transferts en cours
├── run_state.rs      RunState : état affiché d'un conteneur ou d'un service
├── ssh/
│   ├── mod.rs        connect, exec, open_stream
│   ├── host_key.rs   vérification de l'empreinte de la clé hôte
│   └── link.rs       perte de la liaison : réglages du keepalive, cause, signal unique
├── sftp/
│   ├── mod.rs        session partagée, reprise après erreur de transport, classement des erreurs, remplacement atomique
│   ├── path.rs       fonctions pures : chemins, noms, droits, temporaires, résidus, accès SSH
│   ├── fs.rs         trait RemoteFs et son implémentation SFTP
│   ├── ops.rs        lister, créer, renommer, supprimer
│   ├── walk.rs       parcours d'une arborescence sans suivre les liens : décompte et suppression
│   └── transfer.rs   envoi et téléchargement par blocs, temporaires, annulation
├── editor/
│   ├── mod.rs        ouverture et enregistrement d'un fichier texte (RemoteFs), conflit, vérification après écriture
│   ├── text.rs       fonctions pures : refus, BOM, fins de ligne, encodage, empreinte SHA-256
│   ├── access.rs     fonctions pures : compte connecté (/etc/passwd), noms des propriétaires, lecture seule
│   └── authorized_keys.rs  fonctions pures : lecture d'authorized_keys et vérifications avant enregistrement
├── stream.rs         flux de lignes : LogEvent, découpage, lots, boucle de lecture, arrêt
├── docker.rs
├── compose/
│   ├── mod.rs        détection du plugin, liste des projets, oubli
│   ├── labels.rs     fonctions pures : validation des étiquettes, regroupement, état agrégé
│   ├── check.rs      dossier et fichiers d'un projet vérifiés par SFTP (RemoteFs)
│   ├── command.rs    fonctions pures : ligne de commande de chaque action, valeurs validées et échappées
│   ├── down.rs       fonctions pures : lectures du GO / NO GO de down et leurs sorties
│   └── memory.rs     projets mémorisés par profil (compose-projects.json), lecture tolérante
├── systemd/
│   ├── mod.rs        liste, filtrage, états, actions, logs
│   ├── unit.rs       fonctions pures : validation de ServiceDef et texte du fichier d'unité
│   └── manage.rs     séquences de création et de suppression d'un service
├── scripts.rs
├── config.rs
├── preferences.rs  préférences de l'interface (preferences.json), lecture tolérante, copie de l'image de fond
├── background.rs   fonctions pures : contrôle d'une image (taille, signature, dimensions de l'en-tête)
├── presence/
│   ├── mod.rs        tâche de présence Discord : connexion, relances, limite de fréquence, effacement
│   ├── activity.rs   fonctions pures : contenu envoyé (phase et durée uniquement)
│   ├── frame.rs      trames de l'IPC locale de Discord
│   └── socket.rs     tube nommé (Windows) ou socket Unix (Linux, Flatpak, Snap)
├── resources/
│   ├── mod.rs        ResourceHub : mode d'avant-plan, dernier relevé, niveaux d'alerte, seuils ; constantes de cadence
│   ├── monitor.rs    tâche de relevé d'une liaison (trait Probe) : cadences, échéance, répartition Docker automatique
│   ├── proc.rs       fonctions pures : /proc/stat, meminfo, loadavg, net/dev, mounts, statvfs
│   ├── containers.rs fonctions pures : docker stats, docker info, docker system df (avec et sans -v), tailles go-units
│   ├── alerts.rs     fonctions pures : hystérésis (next_level) et niveaux d'un relevé
│   ├── settings.rs   seuils par profil (resource-thresholds.json), validation, lecture tolérante
│   └── analysis.rs   analyse Docker à la demande sur le registre des flux : collecte de la sortie, résultat
├── secrets.rs
├── mcp/
│   ├── mod.rs        McpHub : canal local ouvert tant que l'accès est activé, relais reliés, appels d'outils
│   ├── settings.rs   réglages (mcp.json), profils exposés, validation des dossiers accessibles (fonctions pures)
│   ├── journal.rs    journal des appels (mcp-journal.jsonl) : ajout, rétention, lecture tolérante
│   └── tools.rs      exécution des outils (atlas_status), sans dépendance au canal
└── commands/
    ├── compose.rs
    ├── connection.rs
    ├── editor.rs
    ├── files.rs
    ├── docker.rs
    ├── systemd.rs
    ├── logs.rs
    ├── preferences.rs
    ├── presence.rs
    ├── resources.rs
    └── scripts.rs
```

## Responsabilités

**Perte de la liaison** : `ssh/link.rs` règle le keepalive de russh et publie la cause de la perte une seule fois par liaison ; `state.rs` la surveille, passe à l'état « perdu » et émet `link-lost` (voir `docs/04-contrat-commandes.md`, « Perte de la liaison »). Testé contre un serveur russh local derrière un relais TCP qu'on coupe (`tests/link_loss.rs`).

**ssh** : ouvre et maintient une seule connexion SSH. Les autres modules ouvrent des canaux dessus. Expose deux primitives : exécuter une commande et récupérer sa sortie, ouvrir un canal en streaming. Implémente la vérification de la clé hôte. Une commande a une échéance : au-delà, elle est interrompue (SIGTERM si le serveur accepte les signaux) et son canal est fermé, pour qu'aucun canal abandonné ne s'accumule.

**stream** : flux de lignes, partagé par les logs et les scripts. Types `LogEvent` et `LogLine`, découpage des données reçues en lignes (une mémoire par flux de sortie, une ligne pouvant être coupée entre deux paquets SSH), retrait des séquences d'échappement ANSI du texte de chaque ligne (fonction pure `strip_ansi`, appliquée après l'analyse propre à la source), regroupement par lots, limite de débit, boucle de lecture d'un canal et séquence d'arrêt. Construit le script de surveillance qui enveloppe la commande (voir « Arrêt des flux »). Le registre des flux en cours est dans `state.rs`. Sans dépendance à Tauri : les événements partent vers une fonction de rappel, que la couche `commands` relie au `Channel`.

**sftp** : ouvre le sous-système SFTP sur un canal (`russh-sftp`) et réalise toutes les opérations sur les fichiers. Aucune commande shell. Une seule session SFTP est gardée ouverte sur la liaison (dans `Connection`) et recréée uniquement si elle s'est fermée : après une erreur de transport, la session est recréée et l'opération retentée une seule fois avant de remonter l'erreur. Toutes les opérations la partagent (lecture du dossier des unités systemd, explorateur, transferts).

- Les opérations de l'explorateur et des transferts passent par le trait `RemoteFs` (`lstat`, `read_dir`, `rename`…), implémenté sur la session SFTP. Le parcours d'arborescence et les transferts sont ainsi testés sur un système de fichiers simulé en mémoire, sans réseau.
- Les fonctions pures de `path.rs` (validation des chemins et des noms, jointure, chaîne de droits `drwxr-xr-x`, noms des temporaires, reconnaissance des résidus, chemins critiques pour l'accès SSH) sont couvertes par des tests unitaires.
- Le parcours (`walk.rs`) lit toute l'arborescence avant de supprimer quoi que ce soit, n'entre jamais dans un lien symbolique (les attributs de `readdir` sont ceux de `lstat`), et limite les requêtes en parallèle à 16.
- Les transferts (`transfer.rs`) copient par blocs entre un `AsyncRead` et un `AsyncWrite` (le `File` de russh-sftp envoie déjà plusieurs requêtes à la fois), avec un temporaire renommé à la fin. Chaque transfert est enregistré dans `state.rs` avec son signal d'annulation, comme un flux.
- Remplacement atomique (`RemoteFs::replace`, utilisé par l'éditeur) : `posix-rename@openssh.com`, que russh-sftp n'expose pas sur `SftpSession`. Seule exception à la session unique : une session SFTP brute (`Connection::raw_sftp`) est ouverte sur un canal le temps de cette requête, puis abandonnée. Serveur sans l'extension : refus.

**editor** : édition de fichiers texte, entièrement par SFTP (aucune commande shell). `open` et `save` sont génériques sur `RemoteFs` et testés sur `MemFs` (refus, lecture seule, CRLF et BOM conservés, droits, conflit, recréation, échecs du temporaire et du remplacement, serveur sans `posix-rename`). Les fonctions pures de `text.rs` (refus, fins de ligne, encodage, empreinte), `access.rs` (compte et droits) et `authorized_keys.rs` (lecture du fichier comme sshd, présence de la clé de la liaison, clés ajoutées et retirées) ont leurs tests unitaires. L'empreinte est une SHA-256 (crate `sha2`, déjà présente par russh) des octets bruts ; l'interface ne fait que renvoyer l'instantané de l'ouverture. Le compte connecté et la clé publique de la liaison sont gardés dans `Connection` à la connexion. Contrat, séquence d'enregistrement et limites : `docs/04-contrat-commandes.md`, « Édition de fichiers ».

**docker** : exécute `docker ps -a --no-trunc` avec un gabarit qui produit un objet JSON par conteneur (ligne de `{{json .}}` et étiquettes compose lues par `.Label`, voir `docs/04-contrat-commandes.md`, « Docker compose ») et désérialise chaque ligne avec `serde`. Gère start, stop, restart, rm et le flux `docker logs -f`.

- `--no-trunc` donne l'ID complet (64 caractères hexadécimaux), utilisé pour les actions. Il a deux effets de bord, corrigés par des fonctions pures : `Names` contient aussi les anciens alias `--link` (`autre/alias`, séparés par des virgules) et on garde le premier nom sans `/` ; `Image` peut contenir un digest (`nginx@sha256:…`), retiré, ou être un identifiant d'image sans nom (`sha256:<64 hex>`), raccourci à 12 caractères.
- Une ligne illisible (JSON invalide, ID non hexadécimal) est exclue sans invalider les autres ; leur nombre est renvoyé (`skipped`) et affiché en avertissement dans la section Docker.
- Le code de sortie est extrait du champ `Status` (`Exited (137) 4 days ago`, `Restarting (1) 5 seconds ago`).
- La durée est extraite du champ `Status` et traduite en français : « depuis 3 heures » pour un conteneur en cours, « il y a 4 jours » pour un conteneur sorti ou en redémarrage. Les formes possibles sont celles de `HumanDuration` (`docker/go-units`) : `Less than a second`, `1 second`, `N seconds`, `About a minute`, `N minutes`, `About an hour`, `N hours`, `N days`, `N weeks`, `N months`, `N years`. Une forme non reconnue est affichée telle quelle.
- Erreurs : commande introuvable (code 127) → `DockerNotInstalled` ; accès au socket refusé (utilisateur hors du groupe `docker`) → `DockerPermissionDenied` ; tout autre échec → `Remote`.

Correspondance des états Docker vers les états de l'interface (calculée dans le backend) :

| État Docker | État affiché |
|---|---|
| `running` | Nominal |
| `exited` avec code 137 et `OOMKilled` | En échec, mention MÉMOIRE (cause et limite en infobulle) |
| `exited` avec code 0, 137 (sans `OOMKilled`) ou 143 | Arrêté (code affiché) |
| `exited` avec tout autre code, ou code illisible | En échec (code affiché) |
| `created`, `paused` | Arrêté |
| `restarting`, `removing` | En transition |
| `dead` | En échec |
| tout autre état | En échec (état brut en infobulle) |

Manque de mémoire : le code 137 seul signifie SIGKILL (`docker stop` qui dépasse son délai, `kill -9`, ou le noyau à court de mémoire). Après `docker ps`, les conteneurs `exited` avec le code 137, et ceux `running` depuis moins de 10 s (durée lue dans `Status`), sont inspectés en **un seul appel**, dans le délai de `docker_list` ; aucun appel s'il n'y en a pas, et pas de cache : chaque rafraîchissement relit leur état (fonctions pures `inspect_ids`, `uptime_seconds`, `inspect_command`, `parse_inspect_output`, `apply_inspect`).

```sh
docker inspect --type container --format '{{.Id}} {{.State.OOMKilled}} {{.HostConfig.Memory}} {{.RestartCount}}' -- '<id>' '<id>'…
```

Boucle de redémarrage entre deux sorties : un conteneur `running` depuis moins de 10 s avec `RestartCount` non nul (redémarré par sa politique, pas à la main) est marqué `restart_loop`, champ interne lu par `compose` pour l'état agrégé ; son propre état reste « Nominal ». 10 s est le seuil de Docker, qui considère au-delà le conteneur stable et remet son délai de redémarrage à zéro. Conséquence : un conteneur qui a planté une fois puis repart normalement compte encore en échec pendant ses 10 premières secondes de marche.

- Le code de retour n'est pas consulté : un conteneur supprimé entre `docker ps` et `docker inspect` fait échouer la commande, qui répond quand même pour les autres. Une ligne absente ou illisible laisse le conteneur dans l'état déduit de son code (« Arrêté »).
- `OOMKilled` vrai : « En échec » avec la mention MÉMOIRE, la limite (`HostConfig.Memory`, 0 sans limite) dans l'infobulle. Faux : « Arrêté · code 137 », l'infobulle dit qu'il s'agit d'un SIGKILL sans manque de mémoire.
- Limite : un conteneur en `restarting` (redémarré par sa politique après un manque de mémoire) n'est pas inspecté.
- Pendant un LOS, les données figées gardent le dernier verdict affiché ; la liste suivante, après le rétablissement, relit l'état.

**compose** : projets docker compose. Détection du plugin pour `server_info`. `compose::list` complète la liste de `docker` : regroupement par projet et état agrégé (fonctions pures de `labels.rs`, testées sur des conteneurs construits en dur), projets descendus tirés de la mémoire du profil, mémorisation des projets vus. La vérification du dossier et des fichiers (`check.rs`) passe par le trait `RemoteFs` : testée sur `MemFs`. Les commandes (`compose_run`) sont préparées par `compose::prepare` (projet relu, fichiers vérifiés, ligne de `command.rs`) puis lancées par le registre des flux de `state.rs` avec le propriétaire `StreamOwner::Compose(projet)`, qui assure une seule commande à la fois par projet comme `StreamOwner::Script` pour les scripts. La mémoire (`memory.rs`, `ProjectMemory`, gérée par `AppState`) suit le modèle des préférences : lecture tolérante, écriture atomique avant la mise à jour en mémoire, rien d'écrit si rien ne change. Règles : `docs/04-contrat-commandes.md`, « Docker compose ».

**systemd** : `systemctl --user` en sortie JSON, actions sur les services, flux `journalctl --user -f`. Génère et supprime les fichiers d'unité dans `~/.config/systemd/user/`, suivis de `systemctl --user daemon-reload`.

Liste des services : `systemctl --user list-units --type=service --all --output=json --no-pager` (unités en mémoire) et lecture par SFTP du dossier `~/.config/systemd/user/` (fichiers d'unité), en parallèle. La sortie JSON ne donne pas le chemin du fichier d'unité et ne contient pas les unités que systemd n'a pas chargées : la lecture du dossier est donc nécessaire.

Règle de filtrage (fonction pure) :

- Seuls les services dont le fichier d'unité est dans `~/.config/systemd/user/` sont affichés. Les services fournis par le système (`dbus.service`, etc.) sont exclus.
- Un fichier `x.service` du dossier retient l'unité `x.service`. S'il n'est pas en mémoire (jamais démarré, désactivé), le service est tout de même affiché : « Arrêté », sans description.
- Un gabarit `bot@.service` du dossier retient ses instances en mémoire (`bot@1.service`). Le gabarit lui-même n'est pas affiché (il ne peut pas être démarré). Limite : une instance que systemd n'a pas en mémoire (jamais démarrée) n'apparaît pas.
- Une unité dont le chargement a échoué (`not-found`, `bad-setting`, `error`…) est exclue, sauf si son fichier est dans le dossier : elle est alors affichée « En échec ».
- Une unité masquée (`load` = `masked`, ou lien vers `/dev/null` dans le dossier, lu par SFTP) est affichée avec la mention « masqué » et n'est pas pilotable. Son état suit le champ `active` : « Arrêté » en pratique, sauf si elle a été masquée pendant qu'elle tournait.
- Les sous-dossiers (`default.target.wants/`, `x.service.d/`) sont ignorés. Si le dossier n'existe pas, la liste est vide.

Correspondance des états systemd vers les états de l'interface (champ `active`, calculée dans le backend) :

| État systemd | État affiché |
|---|---|
| `active` (quel que soit `sub` : `running`, `exited`…) | Nominal |
| `inactive` | Arrêté |
| `failed` | En échec |
| `activating`, `deactivating`, `reloading`, `refreshing`, `maintenance` | En transition |
| chargement échoué (fichier dans le dossier) | En échec |
| tout autre état | En échec (`active`/`sub` bruts en infobulle) |

Un service dont le nom ne respecte pas `^[a-zA-Z0-9@._-]+\.service$` (ex. nom échappé `a\x2db.service`) est affiché mais marqué non pilotable : il ne reçoit aucune action.

Suppression possible (`Service.deleteBlock`, fonction pure) : uniquement pour un service dont le fichier d'unité est un fichier ordinaire du dossier utilisateur. Sinon, la raison est donnée, dans cet ordre de priorité :

| Cas | `deleteBlock` |
|---|---|
| Nom hors de `^[a-zA-Z0-9@._-]+\.service$` | `invalidName` |
| Unité masquée | `masked` |
| Instance d'un gabarit, sans fichier propre | `templateInstance` |
| Lien symbolique vers autre chose que `/dev/null` (`systemctl link`) : supprimer le lien ne supprimerait pas le vrai fichier | `linked` |

L'état d'exécution n'entre pas en compte : un service « en transition » (qui redémarre en boucle, par exemple) peut être supprimé.

Activation au démarrage (`Service.startup`, `Service.startupBlock`, fonctions pures `parse_unit_file_states`, `apply_startup`, `startup_block`) : lue en parallèle de la liste par `systemctl --user list-unit-files --type=service --output=json --no-pager`.

- La page de manuel de systemd 259 ne documente `--output=` que pour `status`, mais le code de `systemctl` (v259, `systemctl-util.c`, `output_table`) imprime en JSON tous ses tableaux, dont celui de `list-unit-files` : `[{"unit_file": …, "state": …, "preset": …}]` (`preset` à `null` pour les états qui n'en ont pas). À vérifier sur le VPS (`docs/tests-jalon-9.md`).
- Lu sur le disque, sans argument ni unité chargée en mémoire (`systemctl show` chargerait les unités absentes de la mémoire, ce qui changerait la sortie de `list-units` d'un rafraîchissement à l'autre ; `is-enabled u1 u2…` s'arrête à la première unité en erreur).
- Le code de retour n'est pas consulté : aucun fichier donne `[]` et un code non nul (`-ENOENT`) ; un vrai échec n'écrit rien de valide. Sortie illisible : état inconnu pour tous les services (lecture seule), la liste reste affichée. Une erreur de transport fait échouer la liste comme les deux autres lectures.
- Instances de gabarit : `list-unit-files` ne liste que des fichiers, elles n'y figurent pas.

L'interrupteur n'est actif (`startupBlock` à `null`) que si l'état est `enabled` ou `disabled` et que le service peut être supprimé (`deleteBlock` à `null`). Sinon, par ordre de priorité :

| Cas | `startupBlock` |
|---|---|
| Nom hors de `^[a-zA-Z0-9@._-]+\.service$` | `invalidName` |
| Unité masquée | `masked` |
| Instance d'un gabarit | `templateInstance` |
| Lien (`systemctl link`) : `disable` supprimerait aussi le lien et le service disparaîtrait de la liste | `linked` |
| État illisible | `unknown` |
| Tout autre état (`static`, `indirect`, `generated`, `transient`, `alias`, `enabled-runtime`, `bad`…) | `otherState` |

Les services créés par l'application ont une section `[Install]` (`WantedBy=default.target`) : ils sont `enabled` ou `disabled`. Un fichier écrit à la main sans cette section est `static`.

Création et suppression (`manage.rs`) : séquences décrites dans `docs/04-contrat-commandes.md`. Elles sont génériques sur un petit trait qui fournit l'exécution d'une commande et un `RemoteFs`, pour tester l'ordre des étapes et l'arrêt au premier échec sans réseau (`MemFs` et une exécution simulée qui enregistre les commandes).

**scripts** : type `Script`, validation et règles d'enregistrement (fonctions pures), fichier `scripts.json` (écriture atomique fournie par `config`), construction de la commande d'exécution et enregistrement de `lastRun`. L'exécution passe par le registre des flux de `state.rs`, comme les logs.

- La commande est lancée dans le shell de connexion de l'utilisateur : `"${SHELL:-/bin/sh}" -l -c '<commande>'`, la commande échappée par `shell::quote` en un seul argument, le tout enveloppé dans le script de surveillance. Détail et limites (`~/.bashrc` non chargé) : voir `docs/04-contrat-commandes.md`.
- Chaque ligne est horodatée à sa réception par le backend.
- `stream::run` renvoie l'issue du flux ; à la fin de la tâche, une fonction enregistre `lastRun` (début de l'exécution, code de sortie ou `null`).

**config** : lit et écrit les profils de connexion en JSON dans le dossier de configuration de l'application, et fournit l'écriture atomique (temporaire puis renommage) utilisée aussi pour les scripts.

**preferences** : préférences de l'interface (image de fond, assombrissement et couleurs) dans `preferences.json`, séparé des profils, et copie de l'image personnalisée (`background`). Lecture tolérante au démarrage, champ par champ (fonction pure `parse`) : un fichier absent ou invalide ne bloque jamais l'application. Chaque modification est écrite atomiquement avant d'être appliquée en mémoire. L'état est géré à part d'`AppState` (`PreferenceStore`), sans lien avec la liaison SSH. Import d'une image en deux temps (contrôles et attente, puis enregistrement après décodage par la webview) et vérification de la copie au démarrage : voir `docs/04-contrat-commandes.md`, « Image de fond ».

**background** : fonctions pures de contrôle d'une image choisie : taille, format d'après la signature, dimensions lues dans l'en-tête PNG, JPEG ou WebP et fin de fichier présente, par un analyseur maison (aucune crate de décodage : le décodage réel est fait par la webview), limites, nom affiché. Testées sur des en-têtes construits octet par octet.

**presence** : présence Discord (Rich Presence), implémentation maison du protocole IPC local plutôt qu'une crate : aucune dépendance ajoutée (tokio fournit le tube nommé et le socket Unix), tâche tokio arrêtée proprement, relances silencieuses et limite de fréquence maîtrisées. Écartées : `discord-rich-presence` 1.1.0 (E/S bloquantes, dépend d'`uuid` 0.8 en doublon) et `discord-presence` 3.2.0 (treize dépendances, son propre fil et ses propres relances). Une tâche unique (`Presence`, gérée à part d'`AppState`) suit l'interrupteur et la phase de la liaison publiée par `AppState` (`watch`), et publie son statut par une fonction de rappel que `lib.rs` relie à l'événement `presence-status`. La lecture des trames se fait dans une tâche séparée, pour qu'aucune trame lue à moitié ne soit perdue quand une autre branche de `select!` l'emporte. Testée avec un faux Discord (`tokio::io::duplex`) en temps virtuel (`tokio` `test-util`, dépendance de test) : poignée de main, phases, limite de fréquence, effacement, absence, relances, fermeture. Contrat : `docs/04-contrat-commandes.md`, « Présence Discord ».

**resources** : ressources du serveur (planche VII), sans agent ni stockage sur le serveur. Contrat, sources et règles : `docs/04-contrat-commandes.md`, « Ressources du serveur ».

- `ResourceHub` (géré par `AppState`) garde ce qui dure au-delà d'une liaison : le mode demandé par l'interface (`watch`), le profil de la session, le dernier relevé, les niveaux d'alerte (hystérésis), les seuils (`settings.rs`, sur le modèle de `compose/memory.rs`) et la fonction de rappel que `lib.rs` relie à l'événement `resources-update`. Niveaux et dernier relevé survivent à une perte de liaison et sont vidés à la déconnexion et au changement de profil.
- `monitor.rs` : une tâche par liaison, lancée par `start_active` à côté de la mesure de latence et arrêtée avec elle (perte, déconnexion). Une seule boucle « relevé puis attente » : deux relevés ne se chevauchent jamais. Les accès passent par le trait `Probe` (lecture d'un fichier, `statvfs`, `stat`, `realpath` sur la session SFTP partagée, exécution d'une commande fixe) : cadences, changement de mode, échéance et espacement de la répartition sont testés avec une sonde simulée en temps virtuel (`tokio` `test-util`).
- Calcul des alertes dans le backend : le relevé d'arrière-plan doit alimenter le repère de navigation même quand l'écran n'est pas affiché. Les bandeaux et le repère sont composés par l'interface à partir des niveaux.
- Fonctions pures testées sur des sorties en dur : `proc.rs`, `containers.rs`, `alerts.rs` (hystérésis, pas de clignotement autour du seuil), `settings.rs` (validation, cas partagés).
- `analysis.rs` : `docker_analyze` passe par `start_stream` (script de surveillance, limite de 4, propriétaire exclusif `StreamOwner::DockerAnalysis`) avec un analyseur de lignes sans la limite de 16 Kio ; une fonction de rappel collecte la sortie et produit le résultat à la fin (`ended` avec le code 0), puis rattache les volumes à leurs conteneurs par un `docker ps`. Annulation : `stop_stream` (TERM au groupe). `dockerd` peut finir son parcours des volumes après l'arrêt de la commande.

**secrets** : surcouche de la crate `keyring` pour la passphrase de la clé SSH (Credential Manager sous Windows, Secret Service sous Linux). Le service du trousseau est l'identifiant de l'application, lu au démarrage : le build des tests E2E (`dev.poutoo.atlas.e2e`) a le sien.

**commands** : fonctions `#[tauri::command]` sans logique propre. Streaming via `tauri::ipc::Channel`.

## Points critiques

### Injection de commandes

Toute valeur saisie dans l'interface et insérée dans une commande shell est validée par une expression stricte, puis échappée. Exemple de risque : un service nommé `bot; rm -rf ~` exécuterait les deux commandes.

### Origine des lignes de logs

- `docker logs` et les scripts : SSH transmet séparément la sortie standard et la sortie d'erreur, on conserve donc l'origine `stdout` / `stderr`. Exception : un conteneur lancé avec un TTY mélange les deux flux.
- `journalctl` : le journal ne conserve pas, par défaut, de quel flux vient une ligne. On récupère à la place la priorité syslog de chaque message (`journalctl --user -o json`, champ `PRIORITY`). L'interface affiche `ERR` pour une priorité inférieure ou égale à 3 (err, crit, alert, emerg).
- Horodatages : `docker logs --timestamps` et le champ `__REALTIME_TIMESTAMP` du JSON de `journalctl`. Tous deux sont normalisés en ISO 8601 UTC à la milliseconde (`2026-10-16T09:13:46.900Z`) : Docker en donne 9 décimales, que `Date.parse` ne garantit pas sous WebKitGTK.
- Champ `MESSAGE` de `journalctl -o json` : chaîne, tableau d'octets (message non UTF-8, décodé avec remplacement), `null` (champ trop long sans `--all` ; l'option est passée) ou absent (« [sans message] », affiché en texte discret). Un message sur plusieurs lignes donne plusieurs lignes de console.

### Vérification après une action sur un service

Le code de retour d'une commande ne suffit pas à savoir si un service a démarré. Pour un service systemd de type `simple` (le type par défaut), `systemctl --user start` réussit dès que le processus est lancé, même s'il plante juste après. `docker start` se comporte de la même façon.

Après un démarrage ou un redémarrage :
1. Le service passe en état « En transition ».
2. Son état est relu après un court délai (2 à 3 secondes).
3. Seulement alors, l'état réel est affiché, avec une notification d'échec si besoin.

Mise en œuvre (store `services`) :

- Pendant l'action, la ligne est marquée « en attente » dans le store. Elle s'affiche « En transition » avec le chrono de l'action, quel que soit l'état renvoyé par les rafraîchissements automatiques : seule la vérification lève cette marque.
- Relecture à 2,5 s après toute action systemd (`--no-block` rend la main avant le résultat) et après un démarrage ou redémarrage Docker. L'arrêt Docker est synchrone : relecture immédiate. La suppression retire la ligne à la relecture suivante.
- Démarrage ou redémarrage : « Nominal » à la relecture donne une notification de succès ; « Arrêté » ou « En échec » une notification d'erreur persistante avec « Voir la télémétrie », qui ouvre les logs du service. Encore « En transition » (service lent) : l'état réel est affiché sans verdict.
- L'animation de changement d'état n'est jouée qu'à cette relecture, jamais lors d'un rafraîchissement automatique.

### Arrêt des flux

Chaque flux (logs, exécution de script, commande compose, analyse Docker) reçoit un identifiant et est enregistré dans `state.rs` (4 au maximum). Il est arrêté par `logs_stop`, `script_stop`, `compose_stop` ou `docker_analyze_stop`, à la déconnexion, à la fermeture de l'application, au chargement d'une page (rechargement de l'interface : les `Channel` de l'ancienne page sont morts, sans que leur envoi échoue forcément), et de lui-même si un envoi vers son `Channel` échoue.

Fermer le canal ne suffit pas à terminer le processus distant. Dans OpenSSH (`session.c`), une session sans terminal n'est pas tuée à la fermeture de son canal : sshd ferme seulement ses tubes, et le processus ne meurt qu'à sa prochaine écriture (SIGPIPE). `docker logs -f` sur un conteneur silencieux ou `journalctl -f` sur un service calme survivraient indéfiniment. Un terminal (PTY) réglerait la question par SIGHUP, mais il fusionne stdout et stderr : exclu.

Deux mécanismes complémentaires :

1. **Arrêt demandé** : requête SSH `signal` TERM (`Channel::signal` de russh), puis fin d'émission et fermeture du canal, en 3 s au plus. sshd crée une nouvelle session pour la commande (`setsid()` dans `do_exec_no_pty`) et transmet le signal à tout son groupe de processus (`killpg`) : le shell et la commande le reçoivent.
2. **Filet de sécurité côté serveur**, pour un signal refusé, une liaison coupée ou une application tuée. La commande est enveloppée dans un script POSIX dont le texte est fixe (seuls les arguments validés et échappés y entrent) :

   ```sh
   exec 3<&0 </dev/null; <commande> 3<&- & p=$!; { while read -r l; do :; done; kill -TERM 0; } <&3 >/dev/null 2>&1 & w=$!; exec 3<&-; wait "$p"; s=$?; kill "$w" 2>/dev/null; exit "$s"
   ```

   - La commande tourne en arrière-plan, l'entrée standard sur `/dev/null`.
   - Le surveillant lit l'entrée standard du canal (gardée sur le descripteur 3, car une commande en arrière-plan reçoit `/dev/null`). Quand sshd ferme le canal, il ferme ce tube : la lecture se termine et `kill -TERM 0` arrête tout le groupe de processus de la session. `read` est dans une boucle : une ligne reçue sur l'entrée relance la lecture, seule la fin de l'entrée déclenche l'arrêt. La variable s'appelle `l` et non `_`, paramètre spécial de bash et de zsh.
   - `kill 0` vise le groupe de processus, pas un PID : ce groupe existe tant que le surveillant en fait partie, son identifiant ne peut donc pas être réattribué. Aucun processus étranger ne peut être atteint.
   - Le surveillant est un seul processus : la lecture utilise `read`, intégré au shell, et non `cat`. Quand la commande se termine d'elle-même, `kill "$w"` le termine entièrement ; `$w` est un enfant non encore attendu du shell principal, son PID ne peut pas être réattribué. Le code de sortie de la commande est remonté.
   - Application tuée : le système ferme la connexion TCP, sshd ferme le canal aussitôt et le surveillant se déclenche. Après une coupure réseau sans fermeture, le délai dépend de `ClientAliveInterval` côté serveur.
   - Hypothèse : le shell de connexion du compte est compatible POSIX (bash, dash, zsh).

### Vérification de la clé hôte en deux temps

1. Première connexion : l'empreinte est inconnue, `connect` renvoie `UnknownHostKey` avec l'empreinte reçue.
2. L'interface l'affiche, l'utilisateur la compare à celle notée sur le VPS.
3. Après validation, `trust_host_key` l'enregistre dans le profil.
4. Connexions suivantes : toute différence renvoie `HostKeyMismatch` et bloque la connexion.

### Fichiers d'unité systemd

Le texte du fichier est produit uniquement par le backend, par une fonction pure (`systemd/unit.rs`). L'aperçu du formulaire l'obtient par `service_unit_preview` : il est toujours identique au fichier écrit.

Gabarit généré :

```ini
[Unit]
Description=<description>

[Service]
Type=simple
WorkingDirectory=<dossier>
ExecStart=<commande>
Restart=<no|on-failure|always>
RestartSec=5
Environment="CLE=valeur"

[Install]
WantedBy=default.target
```

- Pas de `After=network-online.target` : cette cible appartient au gestionnaire système, elle n'a pas d'effet dans un service utilisateur.
- La ligne `Description=` est omise si la description est vide (systemd affiche alors le nom de l'unité). Une ligne `Environment=` par variable, dans l'ordre saisi ; aucune s'il n'y en a pas.
- Le fichier se termine par un retour à la ligne.

Règles de lecture de systemd prises en compte (vérifiées dans le source de systemd 259 : `conf-parser.c`, `load-fragment.c`, `extract-word.c`) :

- Une ligne se termine par `\n`, `\r` ou un caractère nul ; une ligne qui finit par un nombre impair de `\` est jointe à la suivante. Les espaces au début et à la fin d'une valeur sont retirés.
- **Spécificateurs `%`** (`%h`, `%n`…) : résolus dans `Description=`, `WorkingDirectory=`, `ExecStart=` et `Environment=`. Un spécificateur inconnu (`%Y`) fait ignorer la directive (`Description=`, `Environment=`) ou met l'unité en erreur (`ExecStart=`, `WorkingDirectory=`). `%%` donne `%`.
- **`ExecStart=`** : les mots sont séparés par des espaces, `'…'` et `"…"` les regroupent, les échappements C (`\n`, `\x2d`, `\\`…) sont traités, y compris entre apostrophes. Puis les spécificateurs sont résolus. Préfixes reconnus en tête du premier mot, après retrait des guillemets : `-` (échec ignoré), `@` (argv[0] séparé), `:` (pas de substitution), `+`, `!` (privilèges), `|` (lancé par le shell) ; `!!` est ignoré depuis la v258. Un `;` isolé hors guillemets sépare deux commandes. Le programme doit être un chemin absolu ou un simple nom (cherché dans un PATH fixe) ; `~` n'est pas développé. À l'exécution, `$VAR` et `${VAR}` sont remplacés (variable inconnue : chaîne vide), `$$` donne `$`.
- **`Environment=`** : retrait des guillemets et échappements C, puis spécificateurs. `$` n'a aucun sens particulier.
- **`WorkingDirectory=`** : ni guillemets ni échappements, spécificateurs seulement. `~` désigne le dossier personnel ; un préfixe `-` tolère un dossier absent ; le chemin doit être absolu et normalisé (sans `.` ni `..`).

Validation (`InvalidInput`, le message nomme le champ) et écriture de chaque champ. Pour tous : aucun caractère de contrôle (retours à la ligne, `\r`, caractère nul, tabulation…), ce qui empêche d'insérer des directives supplémentaires.

| Champ | Validation | Écriture |
|---|---|---|
| `name` | Saisi sans `.service` : `^[a-z0-9][a-z0-9-]*$`, 64 caractères au plus | `<name>.service` |
| `description` | Facultative ; espaces de bord retirés ; 256 caractères au plus ; ne finit pas par `\` | `%` → `%%` |
| `execStart` | Requise ; espaces de bord retirés ; 4 096 octets au plus ; ne finit pas par `\` ; guillemets équilibrés ; aucun `;` isolé hors guillemets ; le premier mot n'est pas vide, ne commence pas par `-`, `@`, `:`, `+`, `!`, `\|`, `~` ni `;`, ne contient pas `\`, et est un chemin absolu ou un nom sans `/` | `%` → `%%`, `$` → `$$` |
| `workingDir` | Requis (pré-rempli avec `~`) ; espaces de bord retirés ; `~`, `~/chemin` ou chemin absolu ; sans `\` ; sans composant `.` ou `..` ; 4 096 octets au plus | `~` tel quel ; `~/chemin` → `%h/chemin` ; `%` → `%%` (le `%h` de la conversion est le seul spécificateur produit) |
| `restart` | `no`, `on-failure` ou `always` | tel quel |
| `env` | 32 variables au plus ; clé `^[A-Za-z_][A-Za-z0-9_]*$`, 128 caractères au plus, sans doublon ; valeur de 4 096 octets au plus (espaces conservés) | `Environment="CLE=valeur"` avec `\` → `\\`, `"` → `\"`, `%` → `%%` |

Choix pour `ExecStart=` : la syntaxe de systemd (guillemets, échappements) est conservée, mais aucune substitution n'a lieu : `%` et `$` arrivent tels quels au programme. Les variables d'environnement restent transmises au processus ; pour les utiliser dans les arguments, passer par un shell (`/bin/sh -c '… $VAR …'`), qui les développe. Les préfixes spéciaux sont refusés : `-` neutraliserait `Restart=on-failure`, `@` et `|` changent l'interprétation de la ligne, `+` et `!` n'ont pas d'usage dans un service utilisateur.

Exemple :

```ini
[Unit]
Description=Sauvegarde 100%% locale

[Service]
Type=simple
WorkingDirectory=%h/backup
ExecStart=/bin/sh -c 'tar czf "a-$$(date +%%Y).tgz" data'
Restart=on-failure
RestartSec=5
Environment="TOKEN=a\"b\\c"

[Install]
WantedBy=default.target
```

## Frontend

### Approche visuelle : design maison, comportements empruntés

- Le design est entièrement maison : aucune librairie de composants stylés.
- Les comportements complexes viennent de librairies **headless** (sans style) :
  - **Reka UI** (anciennement Radix Vue) : modale de confirmation, menus déroulants, menu contextuel (focus, clavier, positionnement).
  - **@tanstack/vue-virtual** : virtualisation de la console de logs.
- Les composants simples (boutons, champs, badges, tableaux, notifications, barre de progression) sont codés entièrement à la main.
- Style : variables CSS comme design tokens (couleurs, espacements, rayons, typographie), thème clair et sombre, CSS scoped dans chaque composant. Pas de Tailwind.

### Arborescence

```
src/
├── bindings/          types générés par ts-rs (jamais modifiés à la main)
├── api/               une fonction typée par commande Tauri, regroupées par domaine
├── stores/            Pinia : connection, profiles, preferences, files, editor, transfers, services, scripts, telemetry, resources
├── composables/       logSession, useDockedStream, useConfirm, useNotify, useVisiblePolling, useEditorActions
├── router/            routes + garde « connexion requise »
├── styles/            tokens.css, base.css
├── components/
│   ├── ui/            design system (Button, Modal, Console, Toast…)
│   └── features/      FileBrowser, ServiceList, ServiceForm, ScriptList…
└── views/             ConnectView, DashboardView, FilesView, ScriptsView, ResourcesView, SettingsView
```

### Règles

- **Aucun `invoke()` en dehors de `api/`.** Stores et composants appellent des fonctions typées (`docker.list()`, etc.).
- **Sessions de flux** : `createLogSession` porte l'état d'un flux (logs, script ou commande compose) : démarrage, mémoire tampon limitée (5 000 lignes par défaut, les plus anciennes sont supprimées), compteurs, arrêt, relance. Elle ne dépend d'aucun composant : son `Channel` reste vivant tant que la page existe. Toutes les sessions appartiennent au store `telemetry` :
  - **onglets de l'écran Télémétrie** (sortie de script ou de commande compose, logs) : un flux vit jusqu'à la fermeture de son onglet, la déconnexion ou la fermeture de l'application. Quitter l'écran, changer d'onglet ou de section ne l'interrompt pas, et sa sortie continue d'être collectée. Fermer l'onglet d'un script ou d'une commande compose en cours, l'interrompre, couper la liaison ou fermer l'application pendant l'un d'eux demande un GO / NO GO (`useScriptGuards`) ;
  - **panneau ancré du tableau de bord** : `useDockedStream` arrête son flux quand on quitte le tableau de bord (démontage) et le relance au retour, la source choisie étant gardée ; Fermer l'arrête. « Plein écran » transfère la session vers un nouvel onglet, sans redémarrer le flux ni perdre la mémoire tampon.
- **Perte de liaison (LOS)** (planche III) : un seul point d'entrée, `connection.linkLost`, appelé par l'événement `link-lost` (ou, à défaut, par le sondage de 30 s qui trouve la liaison absente). Il fait passer l'application en LOS puis annonce le moment `lost` ; les stores y réagissent (`connection.on`). La session reste ouverte (`hasSession`) : on reste sur l'écran affiché.
  - Bandeau au-dessus du contenu (`LinkBanner`), non refermable : durée qui défile, dernier échange, cause, seul bouton « Rétablir la liaison ». Jamais de reconnexion automatique : chaque clic est une tentative, qui rejoue la séquence normale (passphrase non mémorisée : son panneau s'ouvre par-dessus ; empreinte différente : écran d'alerte, la session se termine). Rétablie : bandeau vert 5 s (moment `restored`).
  - Données figées : tableaux et explorateur gardent leur dernière lecture réussie, contour pointillé, contenu atténué, pastille FIGÉ et heure. Les commandes qui demandent la liaison sont désactivées. Les relectures et la vérification à 2,5 s en attente sont abandonnées sans verdict ; une erreur `LinkLost` n'est jamais notifiée comme l'échec d'une action.
  - Flux : chaque session en cours passe à `lost`, sans appel au backend ; son onglet porte la pastille « INTERROMPU » (logs) ou « ISSUE INCONNUE » (script). Logs : « Reprendre » rouvre le flux sans historique (`tail` 0), à la suite des lignes gardées, avec un avis qui marque le trou. Script : « Liaison perdue · issue inconnue » et invitation à vérifier l'état du serveur ; « Relancer » seulement après rétablissement. Le panneau ancré ne se relance pas seul au retour sur le tableau de bord.
  - Transferts : l'actif passe en erreur (« Réessayer » repart du début, une fois la liaison rétablie), ou revient en attente s'il n'avait encore rien transféré ; un échec réseau survenu après le dernier échange avec le serveur (`lastReceivedAt`) est rattaché à la perte ; ceux en attente sont retenus jusqu'à « Reprendre la file ». À la reprise, un écrasement confirmé avant la coupure ne vaut plus : une cible existante est refusée et « Réessayer » redemande le GO / NO GO. Un nouveau transfert après rétablissement part normalement.
  - Déconnexion volontaire (« Couper la liaison », y compris pendant un LOS) : moment `ended`, tout est vidé et retour à l'écran de connexion.
- **Indicateur de télémétrie** : hors de l'écran Télémétrie, la navigation signale les procédures en cours (forme « En transition » et chrono T+), ou à défaut le nombre de flux ouverts, avec un lien vers l'onglet. Les commandes compose en cours sont signalées à côté de Tableau de bord (demi-disque et nombre), sur tous les écrans.
- **Commandes compose** (maquettes `docs/design/docker-compose/`) : `useComposeActions` (GO / NO GO de down, construit par `downConfirmation` de `src/composeActions.ts` d'après `compose_down_info`), store `compose` (lancement, verdict à la fin, interruption, relecture de la liste et des fichiers après chaque commande, dernier échec par projet), store `telemetry` (onglets). Un onglet par verbe et par projet, « up · projet » ; relancer la même commande remplace son onglet terminé ; 6 onglets compose au plus (`MAX_COMPOSE_TABS`), le plus ancien terminé est fermé à l'ouverture d'un septième. Une seule commande à la fois par projet : ses actions et celles de ses conteneurs (sauf les logs) sont indisponibles, l'en-tête montre le verbe et son chrono, les conteneurs concernés « Démarrage », « Redémarrage » ou « Arrêt ». Fin : notification de succès (5 s) ou d'échec persistante avec « Voir la sortie », et « pull · exit 1 · voir » dans la colonne Détail jusqu'à la commande suivante ; une interruption est notée « interrompue », un LOS « issue inconnue ». Disponibilité des actions : `projectActionReasons` (infobulle à deux lignes, maquette 10).
- **Transferts** : file d'attente gérée dans le store `transfers`, un seul transfert actif à la fois. Après une erreur de transport (`Network`, `LinkLost`), la file est suspendue (« Reprendre la file ») au lieu d'enchaîner : sur une liaison qui ne répond plus, chaque transfert échouerait à son tour. Une erreur propre au fichier (cible existante, accès refusé, chemin invalide) laisse la file continuer. Chaque transfert a un identifiant et peut être annulé. « Afficher » ouvre le dossier local du fichier téléchargé via le plugin officiel opener de Tauri (`revealItemInDir`). Le store vit au-delà de l'écran Fichiers : un transfert continue pendant la navigation vers une autre section.
- **Explorateur** : la liste est virtualisée (`@tanstack/vue-virtual`), triée côté Vue, dossiers (et liens vers un dossier) en premier. Les fenêtres de sélection de fichiers viennent du plugin officiel dialog (`open`, `save`). Avant une action qui peut couper l'accès SSH (`FileEntry.sshAccess`), le GO / NO GO affiche un avertissement et exige une case à cocher. Les résidus de transfert (`FileEntry.residue`) sont signalés dans la liste.
- **Éditeur de fichiers** (maquettes `docs/design/editeur/`) : `FileEditor` remplace la liste dans `FilesView` quand la route porte `?edition` (`/files/<chemin du fichier>?edition`, `editorRoute`) ; l'itinéraire garde le chemin, sa dernière étape est le fichier (ÉDITION ou REFUSÉ). Ouverture par « Modifier » (menu d'un fichier), double-clic ou Entrée sur un fichier ; c'est le backend qui décide entre texte, lecture seule et refus.
  - Zone d'édition (`CodeArea`) : une zone de texte native (annuler, saisie avec accents, accessibilité du moteur web), `wrap="off"`, gouttière dont seuls les numéros visibles sont rendus. Tab insère une tabulation par `execCommand("insertText")`, qui reste dans l'historique d'annulation ; Échap arme la sortie, le Tab suivant quitte la zone (pas de piège au clavier). Pas de coloration syntaxique. Écartée : CodeMirror 6 (styles injectés à valider avec la CSP sous WebView2 et WebKitGTK, dépendances à suivre) pour ce que la zone native fait déjà.
  - Store `editor` : document lu, texte de l'ouverture ou du dernier enregistrement (`base`), texte en cours, instantané renvoyé tel quel à `file_save`, conflit. « Aucune modification » tant que le texte égale `base` ; « identique au serveur » seulement après un enregistrement dont la relecture a été vérifiée. Vidé à la fin de la session.
  - `useEditorActions` : enregistrement, fenêtre de conflit (Annuler, Recharger, Écraser avec l'instantané du serveur vu dans la fenêtre), sorties. Le GO / NO GO partagé (`useConfirm`) accepte des constats à forme (✓, !, ▲, –), un encadré d'alerte, une case détaillée et un second choix (`choose`).
  - Différences (`src/textDiff.ts`, fonctions pures) : Myers ligne à ligne, après retrait du début et de la fin communs ; au-delà de 2 000 modifications, la partie différente forme un seul bloc. Compteurs « +2 −1 » et marques de la gouttière, recalculés 150 ms après la dernière frappe. Comparaison à trois versions (`threeWay` : ouverture, serveur, vous) pour la fenêtre de conflit ; résumés (`src/editorDiff.ts`) : noms de clés pour un `.env` (`.env`, `.env.*`, `*.env`), numéros de ligne sinon.
  - Vue Différence (`EditorDiff`, depuis la fenêtre de conflit) : lecture seule, version du serveur (−, teinte ambre) contre la vôtre (+, vert-de-gris), les signes et l'étiquette SERVEUR / VOUS doublant la couleur. `buildDiff` découpe en régions à trois versions ; chaque ligne est attribuée d'après la version d'ouverture (ligne d'ouverture absente de votre version : vous l'avez retirée ; absente du serveur : le serveur l'a retirée). Une seule action par bloc du serveur : « Prendre la version du serveur » (ligne modifiée), « Reprendre » (ajoutée sur le serveur), « Retirer » (supprimée sur le serveur). Bloc mixte : « Prendre la version du serveur · efface vos lignes … », qui nomme vos lignes effacées. Les actions remplacent vos lignes dans la zone d'édition par `execCommand("insertText")` : la zone reste montée sous la vue, Ctrl+Z annule l'action. « Enregistrer… » écrase avec l'instantané du serveur vu dans le conflit, après un GO / NO GO qui dit ce qui serait encore perdu.
  - `~/.ssh` (`TextDocument.sshFile`) : bandeau permanent tant que le fichier est ouvert. `authorized_keys` : avant chaque enregistrement (et avant un écrasement après conflit, par rapport à la version du serveur), `authorized_keys_check` puis le GO / NO GO de `src/sshConfirmation.ts` (fonction pure, maquettes 09 à 11) : clé de la liaison conservée (ligne et options), retirée (encadré « Liaison en cours menacée », case encadrée de rouge) ou absente avant comme après (constat neutre) ; clés reconnues, lignes non reconnues par Atlas, clés ajoutées et retirées, droits. La case « autre moyen d'accès » est requise dans tous les cas ; `ConfirmDialog` la décoche à chaque ouverture. Les autres fichiers de `~/.ssh` n'ont que le bandeau.
  - Ctrl+S est intercepté en phase de capture pendant l'édition (`preventDefault`), qu'il y ait ou non quelque chose à enregistrer, et ignoré sous une fenêtre GO / NO GO.
  - Sorties : garde du routeur dans `FileEditor` (`onBeforeRouteLeave`, `onBeforeRouteUpdate` : Fermer, étape de l'itinéraire, autre écran) et `useScriptGuards.confirmLeave` (Couper la liaison, fermeture de la fenêtre), qui demande d'abord pour le fichier modifié puis pour les procédures en cours. Un GO abandonne les modifications.
  - LOS : texte conservé, enregistrement désactivé, cadre en pointillé ; au rétablissement, l'enregistrement repasse par la comparaison d'empreinte comme toujours.
- **Création d'un service** (écran ouvert depuis le tableau de bord) : validation instantanée de chaque champ avec les mêmes règles que le backend (`src/serviceRules.ts`, voir « Fichiers d'unité systemd ») ; aperçu du fichier obtenu du backend (`service_unit_preview`), 300 ms après la dernière saisie ; avertissement si le lingering n'est pas actif (`user_linger`). Après la création, retour au tableau de bord : la ligne est « en transition » puis vérifiée à 2,5 s, comme après un démarrage.
- **Activation au démarrage** : colonne « Au démarrage » (planche III, cadre II) entre État et Description, interrupteur de la planche II sans GO / NO GO (`enable` et `disable` sont réversibles et n'arrêtent rien). En cours : curseur à mi-course, ACTIVATION ou DÉSACTIVATION, jusqu'à une relecture de la liste partie après la commande (un rafraîchissement lancé avant ne ramène pas l'ancien état). Pas de notification de succès ; un échec, ou un état relu différent de celui demandé, donne une notification d'erreur. Non modifiable (`startupBlock`) : cadenas, cause et explication en infobulle (`components/features/startup.ts`). LOS : interrupteur indisponible (« liaison perdue ») ; une demande coupée n'est pas notifiée, l'interrupteur revient à la valeur figée et l'état réel s'affiche après le rétablissement.
- **Suppression d'un service** : action isolée par un séparateur, désactivée avec sa raison (`deleteBlock`) en infobulle. Le GO / NO GO liste les conséquences d'après `service_delete_info`. La liste est relue dès la fin de la séquence.
- **Filtre des listes** (planche III, cadre IV) : purement côté interface, sur le tableau de bord (un seul champ pour Docker et systemd : nom et image, unité et description) et dans l'explorateur (noms du dossier courant). `src/listFilter.ts` (fonctions pures) cherche une sous-chaîne sans casse ni accents (décomposition NFD, marques retirées) et ramène les correspondances sur le texte d'origine pour le surlignage. Le filtre est appliqué avant la virtualisation : l'explorateur reçoit la liste triée puis filtrée, et le clavier ne parcourt que les lignes affichées ; le contrôle d'un nom déjà pris porte sur tout le dossier.
  - Le compteur passe à « 2 sur 4 ». Liste vide : état vide habituel ; filtre sans résultat : une seule ligne sous les en-têtes, avec « Effacer le filtre ».
  - Ctrl+F (`findShortcut.ts`, écouteur en phase de capture, en développement comme en production) est toujours intercepté, pour que la barre de recherche de WebView2 ne s'ouvre jamais ; il place le curseur dans le filtre de l'écran affiché et sélectionne son texte, sauf si une fenêtre modale est ouverte ou pendant une saisie de nom dans l'explorateur. Échap dans le champ le vide, puis, une seconde fois, rend le focus à la liste.
  - Texte conservé dans les stores : celui du tableau de bord survit au changement d'écran ; celui de l'explorateur est vidé au changement de dossier. Les deux restent pendant un LOS (filtre utilisable sur les données figées) et sont vidés à la fin de la session. Une création vide le filtre, comme un renommage dont le nouveau nom n'y correspond plus : l'élément reste visible.
- **Projets compose** (maquettes `docs/design/docker-compose/`) : la section Docker groupe les conteneurs par projet (`src/composeView.ts`, fonctions pures). L'en-tête d'un projet, repliable, porte son nom, son dossier, son état agrégé (`ProjectStateLabel` : forme, libellé, `n/N`), ses fichiers dans la colonne Détail (chemins complets en infobulle) et ses actions ; ses conteneurs gardent les leurs, reliés à l'en-tête par un trait. Les conteneurs sans étiquette de projet forment le dernier groupe, « Hors compose », jamais replié. Filtre : un projet dont le nom ou le dossier correspond montre tout son groupe, sinon seulement les conteneurs qui correspondent. Projet descendu : « Descendu · 0/N », une ligne d'explication et « Oublier ce projet » (GO / NO GO simple). Dossier et fichiers : store `compose`, `compose_check` toutes les 30 s (second `useVisiblePolling` du tableau de bord), dès qu'un projet non vérifié apparaît et sur « Actualiser » ; un dossier ou un fichier en défaut teinte l'en-tête et ajoute une ligne d'explication. Plugin absent (`serverInfo.compose`) : avis au-dessus du tableau, actions de projet masquées. En fenêtre étroite, la colonne Détail passe sous l'état (« État · Détail »). Les groupes repliés sont gardés dans le store `services` jusqu'à la fin de la session.
- **Ressources du serveur** (planche VII, écran IV) : store `resources`, initialisé à l'ouverture de la session (`resources_state`, puis l'événement `resources-update`). `ResourcesView` appelle `resources_watch(true)` tant qu'elle est affichée et la fenêtre visible (`watchWindowVisibility`), `false` sinon : le relevé complet et `docker stats` ne tournent qu'à ces conditions.
  - Historique : 30 minutes de séries datées et bornées (360 points par série) dans le store, alimentées par chaque relevé ; perdues à la déconnexion, au changement de profil et à la fermeture. Les mesures non relevées hors de l'écran (CPU, charge, réseau) laissent un trou : la ligne est interrompue. Les pertes de liaison sont gardées comme intervalles, hachurés « sans relevé ».
  - Courbes en SVG maison (`ResourceChart`, tracés calculés par les fonctions pures de `src/resourceChart.ts`) : quelques centaines de points rafraîchis toutes les 5 s ne justifient pas de dépendance. Couleurs par classes CSS et tokens ; hachures par `<pattern>`, seuils par `stroke-dasharray`. Les attributs `d` et `points` sont posés par le DOM : rien n'est bloqué par la CSP. Écartées : uPlot et Chart.js (canevas, couleurs à relire dans les tokens et à redessiner au changement de thème, hachures à dessiner à la main).
  - Bandeaux (`src/resourceText.ts`) par ordre de priorité : disque, mémoire, charge. L'alerte mémoire nomme le plus gros consommateur quand les conteneurs sont relevés ; « Voir <conteneur> » fait défiler jusqu'à sa ligne du tableau, surlignée quelques secondes.
  - Repère de navigation (icônes SVG d'attention et de critique) sur l'entrée IV, visible depuis tous les écrans : pire niveau du disque et de la mémoire, plus la charge quand l'écran est affiché.
  - Seuils : saisie contrôlée par `src/resourceRules.ts` (mêmes règles que le backend), enregistrée 300 ms après la dernière frappe.
  - **Écart à la règle des sessions de flux** : l'analyse Docker (`docker_analyze`) passe par le registre des flux du backend (arrêt, limite de 4, vidage à la perte et à la déconnexion) mais n'est pas une session `createLogSession` du store `telemetry` : ce n'est ni un log ni un script, sa sortie est un résultat analysé à la fin et affiché dans l'écran Ressources. Son état est gardé dans le store `resources` : quitter l'écran ne l'interrompt pas.
  - LOS : valeurs figées avec l'heure du dernier relevé, zone hachurée jusqu'à « maintenant », bandeaux complétés ; au rétablissement, l'historique est gardé et les relevés reprennent.
- **Rafraîchissement des services** : toutes les 5 secondes uniquement quand le tableau de bord est affiché et la fenêtre visible : document visible (`document.visibilityState`) et fenêtre non réduite (`isMinimized` de Tauri, relu à chaque redimensionnement et changement de focus, car WebView2 ne masque pas le document quand la fenêtre est réduite), plus un bouton d'actualisation manuelle. Le rafraîchissement suivant est programmé 5 secondes après la fin du précédent, et un rafraîchissement manuel pendant qu'un autre est en cours réutilise celui-ci : deux rafraîchissements ne se chevauchent jamais. Docker et systemd sont appelés indépendamment : l'échec de l'un n'empêche pas l'affichage de l'autre.
- **Sortie d'erreur ≠ erreur** : beaucoup de programmes écrivent tous leurs logs sur la sortie d'erreur (Caddy, le module `logging` de Python par défaut). Une ligne `stderr` est donc marquée de façon neutre (étiquette discrète, sans fond rouge). Le style d'erreur rouge est réservé aux messages systemd de priorité ≤ 3.
- **Console** : un seul composant console, utilisé à l'identique dans l'écran Télémétrie (logs et sortie des scripts) et le panneau ancré du tableau de bord (défilement automatique, indicateur de nouvelles lignes, bannière LOS). Le panneau ancré réduit la zone du tableau au-dessus de lui, il ne la recouvre pas.
- **Barre de titre personnalisée** : la barre native est désactivée (`decorations: false`). La zone de déplacement utilise `data-tauri-drag-region`, les boutons réduire, agrandir et fermer appellent l'API de fenêtre de Tauri, avec les permissions correspondantes dans les capabilities. Le double-clic sur la barre agrandit la fenêtre. Le symbole de la marque est importé avec `?no-inline` : Vite ne le transforme jamais en URI `data:`, que la CSP (`img-src 'self'`) bloquerait ; `draggable="false"` évite qu'un glisser sur lui déplace une image au lieu de la fenêtre. Limite connue : sous Windows, le menu d'ancrage (Snap Layouts) au survol du bouton agrandir n'est pas disponible ; sous Linux, le comportement est à tester selon le gestionnaire de fenêtres.
- **Build de production** (`productionGuards.ts`) : F5, Ctrl+R et Ctrl+Maj+R sont bloqués (un rechargement interromprait sans confirmation les scripts en cours), ainsi que le menu contextuel du moteur web, sauf dans un champ de saisie (couper, copier, coller). Les menus de l'application ne sont pas touchés. En développement, rien ne change.
- **Préférences** (planche VI) : store `preferences`, lu une fois au lancement par `App.vue` (écran de connexion compris). `BackgroundLayer` pose `--bg-opacity` (1 − assombrissement) et `--bg-filter` (`--bg-filter-original` pour les couleurs d'origine, sinon la désaturation) sur la racine du document : le fond, la vignette et l'aperçu en direct des Réglages suivent les mêmes variables. Avant la lecture, l'image n'est pas affichée (opacité 0), pour ne pas montrer un fond qui changerait aussitôt. Image personnalisée : octets lus par `background_image`, URL `blob:` (`src/imageUrl.ts`) posée dans `--bg-image`, décodée (`img.decode()`) avant d'être affichée ; refusée au lancement, elle est abandonnée pour le fond d'origine avec un avis persistant. Un import ne remplace l'URL affichée qu'après `background_commit` ; un refus s'affiche dans le panneau jusqu'au choix suivant (`src/backgroundText.ts`). Le curseur applique la valeur tout de suite et l'enregistre 300 ms après le dernier mouvement ; un échec d'enregistrement est notifié, la valeur reste celle choisie pour la session.
- **Présence Discord** (planche VI) : store `presence`, initialisé à l'ouverture des préférences (statut lu puis suivi par l'événement `presence-status`). L'interrupteur est enregistré dans les préférences ; indisponible (`devUnavailable`, `notConfigured`), il est désactivé. Discord absent n'est jamais notifié : le panneau l'affiche, avec « Réessayer ». L'aperçu de la carte s'ouvre sur la phase réelle ; la durée, comptée depuis le lancement d'Atlas, est la même dans les deux onglets. Textes par état : `src/presenceText.ts`.
- **Barre d'état** : affiche `server_info` (système, Docker, plugin compose, systemd), récupéré une fois après la connexion (`src/serverSummary.ts`). Compose : « Compose 5.3.1 », « Compose absent », rien si la détection n'a pas répondu.
- **Erreurs** : chaque `kind` de `AppError` est traduit en message clair. `HostKeyMismatch` redirige vers un écran d'alerte dédié, jamais une simple notification.

### Permissions (capabilities)

`src-tauri/capabilities/default.json` n'accorde que ce que le frontend appelle ; pas de `core:default` (menus, barre système, images, émission d'événements… inutilisés). Les commandes de l'application ne sont pas soumises aux permissions (pas de manifeste d'application), ni la récupération des messages d'un `Channel` (exception explicite de Tauri). Le presse-papiers passe par `navigator.clipboard`, hors permissions.

| Permission | Usage |
|---|---|
| `core:app:allow-version` | version dans la barre d'état (`getVersion`) |
| `core:event:allow-listen`, `core:event:allow-unlisten` | `onResized`, `onFocusChanged`, `onCloseRequested`, événements `link-lost`, `presence-status` et `resources-update` |
| `core:path:allow-resolve-directory`, `core:path:allow-join` | dossier Téléchargements proposé à l'enregistrement (`downloadDir`, `join`) |
| `core:window:allow-is-minimized`, `core:window:allow-is-maximized` | visibilité réelle de la fenêtre, état agrandi |
| `core:window:allow-start-dragging`, `core:window:allow-internal-toggle-maximize` | `data-tauri-drag-region` : déplacement et double-clic |
| `core:window:allow-minimize`, `core:window:allow-toggle-maximize`, `core:window:allow-close` | boutons de la barre de titre |
| `core:window:allow-destroy` | fermeture après le GO / NO GO (`onCloseRequested` ferme par `destroy()`) |
| `core:webview:allow-internal-toggle-devtools` | Ctrl+Maj+I en développement (sous Linux, l'inspecteur n'a pas d'autre raccourci) ; sans effet en production, où l'inspecteur n'est pas compilé |
| `dialog:allow-open`, `dialog:allow-save` | fichiers à envoyer, emplacement d'un téléchargement |
| `opener:allow-reveal-item-in-dir` | « Afficher » après un téléchargement |

Une nouvelle API de Tauri utilisée dans `src/api/` demande d'ajouter sa permission ici et dans le fichier.

### Politique de sécurité du contenu (CSP)

Définie dans `tauri.conf.json` (`app.security.csp`) : tout vient de l'application elle-même, rien d'autre n'est autorisé.

| Directive | Valeur | Raison |
|---|---|---|
| `default-src`, `script-src` | `'self'` | modules JS du build, aucun script en ligne |
| `style-src` | `'self'` | feuilles CSS du build ; pas de `'unsafe-inline'` |
| `img-src` | `'self' blob:` | image de fond fournie ; image personnalisée affichée par une URL `blob:` créée par l'application |
| `font-src` | `'self'` | polices embarquées |
| `connect-src` | `ipc: http://ipc.localhost` | IPC de Tauri (`ipc:` sous Linux, `http://ipc.localhost` sous Windows) |
| `object-src`, `base-uri`, `form-action`, `frame-src` | `'none'` | inutilisés |

- Les styles calculés (`:style` de Vue : console virtualisée, radar, orbite) passent par l'API de style du DOM, que la CSP ne bloque pas. Un `<style>` ou un attribut `style="…"` inséré dans le HTML serait bloqué : à éviter (Reka UI n'en insère que dans son Splitter, non utilisé).
- Vite intègre en URI `data:` les fichiers importés de moins de 4 Ko : un tel import serait bloqué par `img-src` ou `font-src`. Aujourd'hui, aucun fichier n'est dans ce cas.
- `blob:` est la source la plus étroite pour afficher une image locale : seules les URL créées par la page elle-même, dans sa propre origine, sont concernées (et `script-src` n'autorise aucun script en ligne). Écartés : le protocole `asset` de Tauri (fonction `protocol-asset`, portée de fichiers à ouvrir, chemin local visible dans l'URL) et `data:` (toute image en base64 dans le HTML ou le CSS, 13,3 Mo de texte dans une variable CSS pour une image de 10 Mo). Aucune permission ni fonction de Tauri n'est ajoutée : les octets arrivent par une commande.
- Pas de `frame-ancestors` : ignorée dans une balise meta, forme sous laquelle Tauri injecte la CSP sous Linux.
- **La CSP n'est pas appliquée en `tauri dev`** sur ordinateur : la webview charge directement le serveur de Vite (le relais de Tauri n'existe que sur mobile). Pour la vérifier avec l'inspecteur : `npm run tauri build -- --debug --no-bundle`, puis lancer `src-tauri/target/debug/atlas-vps` (fichiers embarqués, vraie CSP, inspecteur disponible).

### Routes

| Route | Vue | Connexion requise |
|---|---|---|
| `/connect` | ConnectView | non |
| `/dashboard` | DashboardView (Docker + systemd) | oui |
| `/dashboard/new-service` | ServiceCreateView (création d'un service ; Tableau de bord surligné) | oui |
| `/files/:path*` | FilesView (chemin absolu ; `/files` = racine ; avec `?edition`, le chemin est un fichier ouvert dans l'éditeur) | oui |
| `/scripts` | ScriptsView | oui |
| `/resources` | ResourcesView (écran IV, planche VII) | oui |
| `/telemetry/:tab?` | TelemetryView (onglets des flux ; section d'origine surlignée : Scripts ou Tableau de bord) | oui |
| `/settings` | SettingsView, onglet Profils | non |
| `/settings/preferences` | SettingsView, onglet Préférences (planche VI) | non |

## Tests

- **Backend** : `cargo test`, sans réseau ni VPS (fonctions pures, `MemFs`, exécutions simulées). `tests/ssh_integration.rs` vise un vrai serveur et reste ignoré par défaut.
- **Frontend** : Vitest (`npm test`), environnement `happy-dom`, fichiers `src/**/*.test.ts`. Les modules de `src/api/` sont remplacés par des simulations (`vi.mock`) : aucun `invoke` réel. Ciblent la logique : stores, `logSession`, validations, formats. `@vue/test-utils` sert uniquement aux composables liés au cycle de vie d'un composant (`useDockedStream`). Pas de tests d'instantané.
- **E2E** : WebdriverIO pilote l'application réelle (`tauri-driver`) contre une cible Docker locale (`e2e/`, voir `e2e/README.md`), jamais le VPS ; une spec par section de `docs/tests-jalon-N.md`, les cas non automatisables y étant marqués manuels. Build et dossier de configuration séparés (`dev.poutoo.atlas.e2e`), trousseau compris.

### Cas partagés Rust / TypeScript

`tests/shared/*.json` : entrée, verdict ou résultat attendu, justification (format dans `tests/shared/README.md`). Chaque fichier est lu par `cargo test` (`include_str!`, module `shared_cases`) et par `npm test` (`src/sharedCases.test.ts`). Le backend fait foi.

| Fichier | Rust | TypeScript |
|---|---|---|
| `service-name.json` | `systemd::unit::unit_name` | `serviceRules.nameProblem` |
| `service-description.json`, `service-working-dir.json`, `service-exec-start.json`, `service-env.json` | `systemd::unit::render_unit` (un champ varié) | `serviceRules.*Problem`, `envProblems` |
| `remote-name.json` | `sftp::path::validate_name` | `remoteFiles.nameProblem` |
| `remote-join.json`, `remote-parent.json` | `sftp::path::join`, `split` | `remoteFiles.joinPath`, `parentPath` |
| `script-fields.json` | `scripts::normalize` (nom requis et longueur, commande requise) | `scriptRules.scriptProblems` |
| `profile-fields.json` | `config::normalize` (champs requis, port) | `profileRules.profileProblems` |
| `resource-thresholds.json` | `resources::settings::validate` | `resourceRules.thresholdProblems` |

- Espaces de bord et longueurs : `src/text.ts` reproduit `str::trim` (propriété Unicode White_Space, différente de `String.prototype.trim` pour U+0085 et U+FEFF) et `chars().count()` (points de code, pas unités UTF-16).
- Règles présentes d'un seul côté, donc sans cas partagés :
  - backend seul : regex large des unités (`^[a-zA-Z0-9@._-]+\.service$`, l'interface reçoit `controllable`), états Docker et systemd (`RunState`), texte du fichier d'unité (échappements de `ExecStart=`, `WorkingDirectory=`, `Environment=` ; l'aperçu vient de `service_unit_preview`), IDs Docker, résidus, `sshAccess`, séquences ANSI, durées Docker, contrôles des profils et scripts au-delà des champs requis ;
  - interface seule : tri de l'explorateur, filtre des listes, formats d'affichage, ligne d'erreur du journal (priorité ≤ 3).

## Packaging

Installateurs produits par `npm run bundle` (`bundle.targets`) : NSIS sous Windows, .deb et AppImage sous Linux. Publication par `.github/workflows/release.yml` (voir README).

| | Valeur | Où |
|---|---|---|
| Nom affiché | « Atlas » (fenêtre, menu Démarrer, menu des applications) | `productName`, `Name=` du modèle `src-tauri/linux/atlas-vps.desktop` |
| Exécutable | `atlas-vps` (`atlas-vps.exe`) | `mainBinaryName` |
| Paquet .deb, fichiers .deb et AppImage, `.desktop`, icônes `hicolor` | `atlas-vps` | `src-tauri/tauri.linux.conf.json` (`productName`, fusionné sous Linux) |
| Identifiant, dossier de configuration, service du trousseau | `dev.poutoo.atlas` | `identifier`, lu au démarrage et passé à `secrets::Keyring` (un test vérifie qu'il reste `dev.poutoo.atlas`, sous lequel sont les passphrases déjà enregistrées) |

- Le bundler de Tauri dérive le nom du paquet .deb, des fichiers produits et du `.desktop` de `productName`, sans option dédiée : d'où la surcharge de `productName` sous Linux, et le modèle `.desktop` qui garde « Atlas » comme nom affiché. Le reste de l'application n'utilise pas `productName` (titre de fenêtre fixé dans `app.windows`, dossiers et trousseau tirés de l'identifiant).
- Sous Linux, la fenêtre est rattachée à son entrée de menu par le nom de l'exécutable (GTK sans identifiant d'application, `StartupWMClass=atlas-vps`).
- NSIS : installation pour l'utilisateur courant (`%LOCALAPPDATA%\Atlas`), en français, icône de l'installateur et du désinstalleur `icons/icon.ico`.
- .deb : Tauri déclare `libwebkit2gtk-4.1-0` et `libgtk-3-0` ; `libdbus-1-3` (lié par `tao`) est ajouté. `gnome-keyring | org.freedesktop.secrets` est recommandé : sans service Secret Service, la passphrase ne peut pas être mémorisée.
- `atlas-mcp` est livré à côté de l'exécutable (`bundle.externalBin`) : `npm run build:mcp` le compile en release et le copie dans `src-tauri/binaries/` sous le nom suffixé de la cible attendu par Tauri. `bundle.externalBin` n'est déclaré que dans `src-tauri/tauri.bundle.conf.json`, fusionné par `npm run bundle` et par le workflow de publication : tauri-build exige le binaire à chaque compilation, ce qui casserait `cargo test` et `tauri dev`. En développement, `cargo build -p atlas-mcp` le place à côté de `atlas-vps` dans `target/debug/`.
- Icônes : `npm run icons` (voir `scripts/icons.js`) ; l'entrée 16 × 16 du .ico et `16x16.png` viennent de `atlas-icone-16.svg`. Le .deb installe les PNG de `bundle.icon` dans `hicolor/<taille>/apps/atlas-vps.png` ; `icon.png` (512 px) y figure car Tauri range `128x128@2x.png` dans `256x256@2`, dossier que les thèmes d'icônes ne lisent pas.
- Profil `release` : `opt-level = 3`, LTO, une seule unité de compilation, symboles retirés ; pas de `panic = "abort"` (une panique n'arrête que sa tâche).
