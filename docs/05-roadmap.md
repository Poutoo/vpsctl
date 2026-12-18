# Roadmap

## Préparation

- [x] Cadrer le périmètre du MVP
- [x] Préparer le VPS
- [x] Découper les modules Rust
- [x] Écrire le contrat des commandes Tauri
- [x] Structurer le frontend Vue (stores, routes, composants, approche UI)
- [x] Maquetter les écrans : connexion, tableau de bord des services, logs, explorateur, scripts

## Initialisation

- [x] Créer le projet avec `create-tauri-app` (Tauri 2, Vue, TypeScript)
- [x] Configurer ESLint et Prettier côté Vue, rustfmt et clippy côté Rust
- [x] Mettre en place `ts-rs`
- [x] Installer Reka UI et @tanstack/vue-virtual
- [x] CI GitHub Actions : build Windows et Linux via `tauri-action`
- [x] Lancer le squelette sur les deux machines

## Jalons de développement

Chaque jalon doit produire quelque chose d'utilisable.

- [x] Jalon 1 : connexion SSH avec vérification de la clé hôte et passphrase dans le keyring
- [x] Jalon 2 : lister les services Docker et systemd (lecture seule)
- [x] Jalon 3 : piloter les services (start/stop/restart avec confirmation) et logs en direct
- [x] Jalon 4 : explorateur SFTP
- [x] Jalon 5 : scripts personnalisés
- [x] Jalon 6 : créer et supprimer des services systemd
- [x] Jalon 7 : packaging et utilisation quotidienne sur les deux machines

## v1.1

Maquettes : `docs/design/planche III/`.

- [x] Jalon 8 : fondations
  - [x] Tests frontend (Vitest) : stores, validations, formatage, transitions d'état ; exécutés par la CI
  - [x] Cas partagés entre Rust et TypeScript pour les règles présentes des deux côtés (`tests/shared/`)
  - [x] Détection immédiate d'une perte de liaison : keepalive SSH, événement unique émis par le backend, état LOS dans toute l'appli, reconnexion manuelle
- [x] Jalon 9 : confort
  - [x] Filtre de recherche dans les listes
  - [x] Activer / désactiver un service au démarrage
  - [x] Détection des conteneurs tués par manque de mémoire (`OOMKilled`)
  - [x] Papillon dans la barre de titre

## v1.2 « Préférences »

Maquettes : `docs/design/planche VI/`.

- [x] Jalon 10 : préférences
  - [x] Fichier de préférences séparé des profils, lecture tolérante ; onglets Profils / Préférences dans les Réglages
  - [x] Fond d'écran personnalisable : image PNG, JPEG ou WebP copiée dans le dossier de configuration, assombrissement réglable, couleurs d'origine, retour au fond fourni
  - [x] Discord Rich Presence : désactivée par défaut, état « En liaison » ou « Au sol », uniquement dans l'application installée

## v1.3

- [x] Jalon 11 : gestion `docker compose` (up/down sur un dossier de projet)
- [x] Jalon 12 : édition de fichiers texte

## v1.4 « Ressources »

Maquettes : `docs/design/planche VII/`.

- [ ] Jalon 13 : ressources du serveur
  - [ ] Écran IV « Ressources » (Réglages passe en V) : CPU, mémoire et swap, charge par cœur, réseau, espace disque par point de montage, conteneurs (CPU, mémoire et limite). Lecture de `/proc` et `statvfs` par SFTP, rien d'installé ni de stocké sur le serveur
  - [ ] Relevés : toutes les 5 s écran affiché, disque et mémoire chaque minute hors de l'écran ; historique de 30 minutes en mémoire, courbes en SVG
  - [ ] Seuils d'alerte propres à chaque profil, avec hystérésis ; alertes dans l'application et repère sur l'entrée de navigation
  - [ ] Cause probable d'un disque plein (point de montage de Docker) : répartition par catégorie, analyse des volumes à la demande

## v2

Publiée en versions mineures (1.5, 1.6, 1.7) : aucun jalon n'est incompatible pour l'utilisateur (règles en tête de `CHANGELOG.md`). Maquettes, contrat et `docs/tests-jalon-N.md` de chaque jalon à écrire avant le code.

### v1.5 « Dossiers »

Maquettes : `docs/design/planche VIII/` (source : « Atlas Celeste - Planche VIII Depot »). Contrat : `docs/04-contrat-commandes.md`, « Dépôt de fichiers et de dossiers ». Tests : `docs/tests-jalon-14.md`.

- [ ] Jalon 14 : dépôt de fichiers et de dossiers
  - [ ] Glisser-déposer depuis le poste dans le dossier affiché ou sur la ligne d'un sous-dossier ; refus au survol d'un dossier non inscriptible, avec propriétaire et droits
  - [ ] Analyse avant envoi, annulable : parcours du poste sans suivre les liens, puis vérification sur le serveur (fusion, conflits de type, liens, `authorized_keys`)
  - [ ] Synthèse : nombres, taille, éléments ignorés et refusés avec leur raison ; existants ignorés par défaut, écrasement après un GO / NO GO qui annonce le nombre de remplacements ; cases à cocher au-delà de 5 000 fichiers et pour `~/.ssh`
  - [ ] Envoi par le backend, 4 fichiers en parallèle, chacun atomique ; une ligne par élément déposé dans un lot, dépliable par sous-dossier ; annulation
  - [ ] Échecs partiels conservés et relançables seuls ; liaison perdue : file suspendue, reprise manuelle des seuls fichiers non confirmés
- [ ] Téléchargement d'un dossier vers le poste : écarté du jalon 14, à reprendre dans un jalon ultérieur

### v1.6 « Accès pour Claude » (lecture)

Maquettes : `docs/design/planche IX/` (prompt de la planche dans `prompt-claude-design.md`, captures validées à la main). Contrat : `docs/04-contrat-commandes.md`, « Accès pour Claude (MCP) ». Tests : `docs/tests-jalon-15.md`.

- [ ] Jalon 15 : fondations du serveur MCP
  - [ ] Architecture : petit serveur MCP lancé par le client (stdio), qui ne parle qu'à Atlas en cours d'exécution par un canal local réservé au compte (tube nommé sous Windows, socket Unix sous Linux) ; Atlas garde l'unique connexion SSH, les garde-fous et les confirmations. Aucun port réseau. Atlas fermé ou hors liaison : erreur claire côté Claude
  - [ ] Désactivé par défaut, activé dans les Réglages ; profils exposés choisis un par un ; repère « Claude connecté » dans la barre d'état
  - [ ] Périmètre d'accès par profil : dossiers accessibles, `~/.ssh` toujours exclu ; services visibles
  - [ ] Journal de toutes les actions MCP (heure, outil, arguments, résultat), conservé localement et consultable dans l'application
  - [ ] Installation documentée pour Claude Desktop et Claude Code
- [ ] Jalon 16 : outils en lecture
  - [ ] Lister un dossier, lire un fichier texte (mêmes refus que l'éditeur : clé privée, binaire, taille), état des services Docker, systemd et compose, dernières lignes de logs (pas de flux continu), ressources du serveur
  - [ ] Réponses bornées en taille ; contenu lu sur le serveur renvoyé comme donnée, jamais comme consigne

### v1.7 « Accès pour Claude » (écriture)

- [ ] Jalon 17 : actions avec GO / NO GO
  - [ ] Toute demande d'écriture ouvre un GO / NO GO dans Atlas (fenêtre ramenée au premier plan) ; sans réponse avant le délai, NO GO
  - [ ] Écrire un fichier (différence avant / après dans la confirmation), créer, renommer, supprimer (récapitulatif comme la suppression récursive actuelle)
  - [ ] Démarrer, arrêter, redémarrer un service ; `up` / `down` d'un projet compose ; lancer un script déjà enregistré, avec sa propre confirmation. Aucune commande arbitraire
  - [ ] Droits par type d'action et par profil (par exemple : suppressions interdites)
  - [ ] Tests : une consigne cachée dans un fichier ou un log lu ne déclenche rien sans GO

### Accès pour Claude : principes (jalons 15 à 17)

Exposer les modules métier existants comme outils MCP, utilisables par Claude Desktop ou Claude Code, en réutilisant les modules sans dépendance à Tauri.

Prérequis : MVP terminé et utilisé ; écriture de fichiers disponible (jalon 12).

Principes de sécurité non négociables :
- Lecture libre (lister, lire un fichier, état des services, logs) ; toute écriture, suppression ou action sur un service exige un GO / NO GO validé dans l'application par l'utilisateur.
- Écriture d'un fichier existant : afficher la différence avant / après dans la confirmation.
- Aucune exécution de commande arbitraire : `script_run` n'est pas exposé tel quel ; au plus, lancer un script déjà enregistré, avec la confirmation prévue pour ce script.
- Les garde-fous existants s'appliquent sans exception (validation, protection de `~/.ssh` et du dossier personnel, écriture atomique).
- Le contenu lu sur le serveur (fichiers, logs) est une donnée, jamais une instruction : la confirmation humaine sur chaque écriture est la protection contre l'injection de consignes.
- Serveur MCP strictement local, jamais exposé sur le réseau.
- Journal de toutes les actions effectuées via MCP, consultable dans l'application.

# Écarté de la v2

- Terminal intégré
- Mise à jour automatique de l'application
