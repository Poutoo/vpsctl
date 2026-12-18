# Prompt pour Claude Design : planche IX « Accès pour Claude »

À coller dans le projet de design Atlas (celui qui contient « Atlas Celeste - Systeme de design » et les planches précédentes). Le résultat est vérifié à la main avant d'être codé : les captures validées vont dans ce dossier (`docs/design/planche IX/1280/` et `1024/`).

---

## Le prompt

Crée la **Planche IX « Accès pour Claude »** de l'application Atlas, dans un nouveau fichier `Atlas Celeste - Planche IX Claude.dc.html`. Suis exactement le format de `Atlas Celeste - Planche VIII Depot.dc.html` : en-tête « PLANCHE IX · Accès pour Claude depuis Claude Desktop et Claude Code », sélecteurs d'état en haut (groupes de boutons radio), puis la fenêtre de l'application rendue en entier (barre de titre, navigation, écran, barre d'état) à la largeur choisie.

Sources à respecter, dans cet ordre de priorité : `Atlas Celeste - Systeme de design` (tokens, composants, interdits), `Atlas Celeste - Planche VI Preferences` (écran Réglages, onglets, panneaux, interrupteur, panneau Discord Rich Presence), `Atlas Celeste - Application` (barre d'état, navigation, notifications, GO / NO GO), `Atlas Celeste - Planche VIII Depot` (format de la planche). Ne crée **aucun** nouveau token ni composant si un existant convient ; si un nouveau est indispensable, liste-le dans une note en bas de la planche avec sa raison.

### Ce que fait la fonction

Atlas pilote un VPS par une seule connexion SSH. La fonction « Accès pour Claude » permet à Claude Desktop ou Claude Code d'interroger ce serveur **à travers Atlas déjà ouvert** : un petit programme `atlas-mcp`, lancé par Claude, parle à Atlas par un canal local réservé au compte de l'utilisateur (aucun port réseau). Atlas garde la connexion SSH, les garde-fous et les confirmations. Claude n'agit que sur le serveur auquel Atlas est connecté, et seulement si ce profil est exposé.

Dans cette version, Claude ne peut que **consulter l'état** (liaison, profil connecté, périmètre d'accès). La lecture de fichiers et de services viendra ensuite, puis les actions avec GO / NO GO. La planche doit laisser la place à ces lignes futures sans les montrer comme disponibles.

### Où cela s'affiche

1. **Réglages, troisième onglet « Claude »** après « Profils » et « Préférences » (même sélecteur d'onglets que la planche VI ; surtitre de page `V · Claude`, titre « Réglages »).
2. **Barre d'état** (bas de fenêtre) : un repère « Claude connecté » quand au moins un client est relié.

### Contenu de l'onglet « Claude »

Quatre panneaux (`PanelCard` de la planche VI : surtitre en mono capitales, contenu, éventuel badge à droite du surtitre). Disposition à 1280 px : deux colonnes en haut (gauche : « Accès pour Claude » puis « Installation » ; droite : « Profils exposés »), « Journal » sur toute la largeur en dessous. À 1024 px : propose la disposition qui garde le journal lisible (une colonne si deux colonnes deviennent trop serrées) ; la navigation est réduite aux numéraux.

**1. Panneau « Accès pour Claude »**
- Badge à droite du surtitre, selon l'état (forme + texte, jamais la couleur seule) :
  - `DÉSACTIVÉ` (cercle vide, texte secondaire)
  - `EN ATTENTE` (cercle vide ambre) : activé, aucun client relié
  - `CONNECTÉ · 2` (cercle plein vert-de-gris) : nombre de clients reliés
  - `CANAL INDISPONIBLE` (triangle d'alerte rouge) : le canal local n'a pas pu être ouvert
- Interrupteur « Autoriser Claude à consulter ce serveur via Atlas ». Désactivé par défaut.
- Texte : « Claude Desktop ou Claude Code passent par Atlas ouvert : la liaison SSH, les garde-fous et les confirmations restent dans Atlas. Aucun port réseau n'est ouvert. »
- Deux listes côte à côte, comme « Partagé / Jamais partagé » du panneau Discord :
  - « Permis » : « État de la liaison et profil connecté », « Périmètre d'accès du profil ». Ajoute une ligne grisée « Lecture des dossiers et des services · prochaine version ».
  - « Jamais » : « `~/.ssh` et les clés », « Profils non exposés », « Commande arbitraire », « Écriture sans GO / NO GO dans Atlas ».
- État `CANAL INDISPONIBLE` : boîte d'erreur (style `NoticeBox` danger) « Le canal local est déjà utilisé, probablement par une autre fenêtre d'Atlas. Fermez-la puis réactivez l'accès. » et bouton secondaire « Réessayer ».
- Clients reliés (état `CONNECTÉ`) : petite liste en mono, une ligne par client : `Claude Code 2.4 · depuis 14:02:11`, `Claude Desktop 1.9 · depuis 09:15:40`.

**2. Panneau « Installation »**
- Texte : « Ajoutez Atlas comme serveur MCP dans Claude, une seule fois par poste. »
- Bloc « Claude Code » : commande sur une ligne dans un champ en lecture seule (mono, fond `--color-field`), bouton icône « Copier » avec infobulle :
  `claude mcp add atlas -- "C:\Users\deploy\AppData\Local\Atlas\atlas-mcp.exe"`
- Bloc « Claude Desktop » : extrait JSON en lecture seule (4 à 8 lignes, mono), bouton « Copier », et la mention « À ajouter dans `claude_desktop_config.json`, puis redémarrer Claude Desktop. » :
  ```json
  { "mcpServers": { "atlas": { "command": "C:\\Users\\deploy\\AppData\\Local\\Atlas\\atlas-mcp.exe" } } }
  ```
- Ligne « Programme » : chemin de `atlas-mcp` détecté, en mono.
- Variante Linux AppImage (dans l'état dédié) : avertissement ambre « Lancé depuis une AppImage : le chemin change à chaque démarrage. Installez le paquet .deb pour un chemin stable. »
- Retour de copie : la notification de succès habituelle « Commande copiée » (fermée après 5 s).

**3. Panneau « Profils exposés »**
- Texte : « Claude n'agit que sur le profil auquel Atlas est connecté, et seulement s'il est exposé ici. »
- Liste des profils (lignes de tableau, hauteur `--row-height`) : nom (Garamond ou UI selon la liste des profils existante), `user@hôte` en mono, repère `CONNECTÉ` sur le profil de la liaison en cours, interrupteur « Exposé » à droite. Exemple : `vps-prod-01 · deploy@51.178.42.17` (connecté, exposé), `staging · deploy@51.178.42.30` (exposé), `perso · thibault@192.168.1.20` (non exposé).
- Sélection d'une ligne (fond `--color-selection` + trait d'action de 2 px) : sous la liste, le **périmètre** du profil sélectionné :
  - « Dossiers accessibles » : liste de chemins en mono, chacun avec une icône de retrait (pas `×`, infobulle « Retirer »). Exemple : `~` … ou `~/app`, `~/depot`, `/srv/www`. Ligne fixe en bas, non retirable, avec un cadenas : `~/.ssh · toujours exclu`.
  - Champ « Ajouter un dossier » (mono, placeholder `/srv/www`) + bouton secondaire « Ajouter ». Erreur sous le champ (texte `--color-danger-text`) dans l'état dédié : « `~/.ssh` est toujours exclu. » ou « `/` est trop large : choisissez un dossier. »
  - « Services visibles » : trois cases à cocher « Conteneurs Docker », « Services systemd », « Projets compose ».
  - Profil non exposé sélectionné : le périmètre est affiché grisé (désactivé, contour pointillé sur les contrôles) avec la mention « Exposez le profil pour régler son périmètre. »

**4. Panneau « Journal »** (pleine largeur)
- Surtitre « Journal », à droite : filtre profil (menu « Tous les profils »), filtre résultat (menu « Tous les résultats » / « Réussies » / « Refusées » / « En erreur »), bouton destructif « Effacer le journal ».
- Tableau, plus récent en haut, colonnes : Heure (`14:02:13`, mono), Client (`Claude Code`), Profil (`vps-prod-01`), Outil (`atlas_status`, mono), Arguments (mono, tronqué avec infobulle, `{}`), Résultat (état : cercle plein vert-de-gris `RÉUSSIE` ; triangle rouge `EN ERREUR` avec la cause en texte secondaire ; cercle barré ambre `REFUSÉE` avec la cause : « profil non exposé », « aucune liaison »), Durée (`12 ms`).
- Pied du tableau : « Conservé 30 jours sur ce poste, 5 000 entrées au plus. Le contenu renvoyé à Claude n'est jamais enregistré. »
- Les nouvelles lignes arrivent pendant que l'écran est ouvert : fondu d'apparition `--dur-base`, pas d'autre animation.
- État vide : composant d'état vide existant, « Aucune action de Claude pour l'instant. »
- « Effacer le journal » ouvre un GO / NO GO (composant existant) : titre « Effacer le journal de Claude ? », conséquence « Les 128 entrées sont supprimées de ce poste. Cette action est définitive. », focus sur NO GO.

### Barre d'état

- À droite, avant « Atlas 1.6.0 » : repère `CLAUDE CONNECTÉ` en mono capitales espacées, précédé d'un cercle plein vert-de-gris, séparé par « · ». Avec plusieurs clients : `CLAUDE CONNECTÉ · 2`.
- Infobulle au survol : une ligne par client (`Claude Code 2.4 · depuis 14:02:11`) et « Ouvrir le journal ». Clic : Réglages, onglet Claude.
- Absent quand l'accès est désactivé ou qu'aucun client n'est relié.
- À 1024 px, si la place manque : `CLAUDE · 2`, l'infobulle garde le texte complet.

### Sélecteurs de la planche et états à dessiner

Groupes : « LARGEUR » (1280 / 1024), « ÉTAT » (les états ci-dessous), « SURVOL » quand un état a une infobulle.

| # | État | Ce qui est visible |
|---|---|---|
| 01 | Désactivé (premier affichage) | Badge `DÉSACTIVÉ`, interrupteur éteint, profils exposés et journal visibles mais vides ; aucun repère dans la barre d'état |
| 02 | En attente | Accès activé, `vps-prod-01` exposé et sélectionné, périmètre `~/app`, `~/depot`, `/srv/www`, les trois familles cochées ; journal vide (état vide) |
| 03 | Claude connecté | Badge `CONNECTÉ · 2`, deux clients listés, repère dans la barre d'état, journal d'une dizaine de lignes mêlant réussies, refusées (« profil non exposé », « aucune liaison ») et une en erreur (« Liaison perdue ») |
| 04 | Repère survolé | État 03 avec l'infobulle du repère de la barre d'état ouverte |
| 05 | Périmètre refusé | Champ « Ajouter un dossier » contenant `~/.ssh/deploy`, erreur sous le champ |
| 06 | Profil non exposé sélectionné | `perso` sélectionné, périmètre grisé avec sa mention |
| 07 | Canal indisponible | Badge rouge, boîte d'erreur et « Réessayer » |
| 08 | Effacer le journal | GO / NO GO ouvert par-dessus l'état 03 |
| 09 | Installation AppImage | Panneau « Installation » en variante Linux (chemin `/tmp/.mount_atlasXy12/usr/bin/atlas-mcp`) avec l'avertissement ambre |

Exporte chaque état en PNG aux deux largeurs (fenêtre 1280 × 800 et 1024 × 680, comme les planches précédentes), nommés `1280/01-desactive.png`, `1280/02-en-attente.png`, `1280/03-claude-connecte.png`, `1280/04-repere-survole.png`, `1280/05-perimetre-refuse.png`, `1280/06-profil-non-expose.png`, `1280/07-canal-indisponible.png`, `1280/08-effacer-journal.png`, `1280/09-installation-appimage.png`, et de même sous `1024/`.

### Règles à ne pas enfreindre

- Interdits du système de design : pas de dégradé, de lueur, de glassmorphism, d'emoji, de spinner, de mise en page centrée ; aucune police hors EB Garamond (titres), IBM Plex Sans (interface), IBM Plex Mono (données, chemins, étiquettes en capitales).
- Pas de logo ni de couleur de marque d'Anthropic ou de Claude : « Claude » est écrit en texte, comme un nom de client.
- Un état n'est jamais porté par la couleur seule (forme + texte). `--color-danger` uniquement pour les formes ; le texte d'erreur en `--color-danger-text`.
- Les tableaux, listes et blocs de code reposent sur une surface opaque, jamais directement sur l'image de fond.
- Boutons désactivés : contour pointillé. Actions en icônes : infobulle et `aria-label`. Suppression et retrait : icône distincte, pas `×`.
- Textes en français, exactement ceux de ce prompt quand ils sont donnés ; n'invente pas de fonction absente (pas de lecture de fichier, pas d'écriture, pas de choix du modèle Claude).
