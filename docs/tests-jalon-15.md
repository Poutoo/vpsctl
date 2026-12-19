# Tests manuels du jalon 15 : fondations de l'accès pour Claude

À dérouler sur Windows puis sur Linux, avec un build local (`npm run bundle`) installé, sauf mention contraire. Chaque test indique l'action et le résultat attendu ; cocher au fur et à mesure.

Maquettes de référence : `docs/design/planche IX/` (1280 et 1024 px ; source « Atlas Celeste - Planche IX Claude »). Règles : `docs/04-contrat-commandes.md`, « Accès pour Claude (MCP) ».

Les tests E2E (`e2e/specs/jalon-15/`) automatisent ces cas sous Windows, contre la cible Docker locale : ils lancent eux-mêmes `atlas-mcp` comme le ferait Claude et lui parlent en JSON-RPC sur stdio. Ce qui demande un vrai Claude, un autre compte du système ou Linux est marqué **Manuel**, avec la raison.

## 0. Préparation

- Deux profils : `vps` (le VPS) et `autre` (n'importe quel serveur joignable, ou le même avec un autre nom).
- Claude Code installé (`claude --version`) ; Claude Desktop installé.
- Pour revenir à l'état initial : fermer Atlas, supprimer `mcp.json` et `mcp-journal.jsonl` du dossier de configuration (`%APPDATA%\dev.poutoo.atlas\`, `~/.config/dev.poutoo.atlas/`), retirer le serveur `atlas` de Claude Code (`claude mcp remove --scope user atlas`) et de `claude_desktop_config.json`.

## 1. Tests automatisés

- [ ] `cargo test` (réglages, dossiers accessibles, journal et sa rétention, protocole du relais, `atlas_status`), `npm test`, `npm run typecheck`, `npm run lint` passent.

## 2. Activation

- [ ] Premier lancement : Réglages › Claude, badge `DÉSACTIVÉ`, interrupteur éteint, aucun repère dans la barre d'état.
- [ ] Interrupteur éteint : le canal n'existe pas (Windows : `[System.IO.Directory]::GetFiles("\\.\pipe\") | Select-String atlas` ne renvoie rien ; Linux : pas de `$XDG_RUNTIME_DIR/atlas-vps/mcp.sock`).
- [ ] Activer : badge `EN ATTENTE`, le canal existe. Redémarrer Atlas : toujours activé.
- [ ] Désactiver avec un client relié : badge `DÉSACTIVÉ`, repère retiré, canal supprimé ; un appel suivant de Claude reçoit « Atlas n'est pas ouvert, ou l'accès pour Claude est désactivé (Réglages › Claude). »

## 3. Canal local

- [ ] Deux fenêtres d'Atlas, accès activé dans les deux : la seconde affiche `CANAL INDISPONIBLE` avec le message ; fermer la première puis « Réessayer » dans la seconde : `EN ATTENTE`.
- [ ] **Manuel (Linux)** : dossier `atlas-vps` en `0700`, socket en `0600` (`ls -la $XDG_RUNTIME_DIR/atlas-vps`). Tuer Atlas (`kill -9`) puis le relancer : la socket restante est remplacée, `EN ATTENTE`.
- [ ] **Manuel (Linux)** : lancer Atlas sans `XDG_RUNTIME_DIR` (`env -u XDG_RUNTIME_DIR atlas-vps`) et activer : `CANAL INDISPONIBLE`, message qui nomme la variable.
- [ ] **Manuel** (demande un second compte du système) : depuis un autre compte, lancer `atlas-mcp` et appeler `atlas_status` : refus, rien dans le journal.
- [ ] Neuf relais lancés en même temps : le neuvième est refusé, les huit autres sont listés.

## 4. Profils exposés et périmètre

- [ ] Aucun profil n'est exposé au départ. Exposer `vps` : dossiers `~`, trois familles cochées.
- [ ] Dossiers : ajouter `~/app`, `/srv/www/` (enregistré `/srv/www`), `~/app` une seconde fois (ignoré). Refusés avec leur message : `/`, `~/.ssh`, `~/.ssh/deploy`, `relatif`, `~/app/../etc`. La ligne `~/.ssh · toujours exclu` ne se retire pas.
- [ ] Décocher « Projets compose », redémarrer Atlas : réglage conservé.
- [ ] Retirer l'exposition de `vps` puis la remettre : le périmètre est inchangé.
- [ ] Supprimer le profil `autre` après l'avoir exposé : son entrée disparaît de `mcp.json`.
- [ ] Profil non exposé sélectionné : périmètre grisé, mention « Exposez le profil pour régler son périmètre. »

## 5. Installation

- [ ] Le panneau donne le chemin de `atlas-mcp` à côté d'Atlas ; « Copier » place la commande Claude Code, puis l'extrait Claude Desktop, dans le presse-papiers (notification « Commande copiée »).
- [ ] **Manuel (Linux)** : lancé depuis l'AppImage, l'avertissement ambre s'affiche ; lancé depuis le .deb, `/usr/bin/atlas-mcp` sans avertissement.

## 6. Claude, de bout en bout

- [ ] **Manuel** (demande un vrai Claude) : exécuter la commande copiée, puis dans Claude Code `/mcp` : serveur `atlas` connecté, outil `atlas_status`. Demander « Quel est l'état d'Atlas ? » : Claude appelle l'outil et répond avec la liaison, le profil `vps` et ses dossiers. Le repère `CLAUDE CONNECTÉ` apparaît dans Atlas, le client « claude-code » dans le panneau.
- [ ] **Manuel** : même chose avec Claude Desktop (extrait ajouté, Claude Desktop redémarré). Avec les deux : `CLAUDE CONNECTÉ · 2`.
- [ ] Relais lancé avant Atlas : dans les 5 s qui suivent l'ouverture d'Atlas (accès activé), le client apparaît sans rien relancer.

## 7. Réponses de `atlas_status`

- [ ] Profil `vps` connecté et exposé : `link: "connected"`, `exposed: true`, nom, utilisateur, hôte, dossiers, `excluded: ["~/.ssh"]`, familles.
- [ ] Profil connecté non exposé : `exposed: false`, `profile`, `folders` et `services` vides ; ni nom ni hôte dans la réponse.
- [ ] Aucune liaison (écran de connexion) : `link: "none"`.
- [ ] Liaison perdue (couper le réseau ou arrêter la cible) : `link: "lost"`, `lostSince` à l'heure de la perte (ISO 8601 UTC).
- [ ] Argument inconnu (`{"x": 1}`) : refus. Outil inconnu (`atlas_lire`) : « Outil inconnu : atlas_lire. »
- [ ] Atlas fermé : « Atlas n'est pas ouvert, ou l'accès pour Claude est désactivé (Réglages › Claude). »
- [ ] Versions différentes (test Rust du protocole) : refus avec « Versions différentes d'Atlas et d'atlas-mcp… ».

## 8. Repère et clients

- [ ] Repère `CLAUDE CONNECTÉ` présent tant qu'un relais est relié, retiré quand le dernier se ferme (fermer Claude Code).
- [ ] Infobulle : une ligne par client avec l'heure de connexion ; clic : Réglages › Claude.
- [ ] 1024 px : libellé complet `CLAUDE CONNECTÉ · 2` (choix de la planche IX), dans la fenêtre, infobulle complète.

## 9. Journal

- [ ] Chaque appel ajoute une ligne en haut, sans recharger l'écran : heure, client, profil, outil, arguments, résultat, durée.
- [ ] Refus et erreurs (outil inconnu, argument inconnu) : résultat `REFUSÉE` avec la cause.
- [ ] Arguments de plus de 1 024 caractères : tronqués, texte complet en infobulle.
- [ ] `mcp-journal.jsonl` ne contient aucune réponse renvoyée à Claude (ni hôte, ni dossier de la réponse).
- [ ] Filtres par profil et par résultat.
- [ ] « Effacer le journal » : GO / NO GO avec le nombre d'entrées, focus sur NO GO ; GO : journal vide, état vide affiché, fichier supprimé.
- [ ] Rétention (test Rust) : entrées de plus de 30 jours et au-delà des 5 000 plus récentes retirées au démarrage.

## 10. Fermeture et reprise

- [ ] Fermer Atlas pendant que Claude est relié : l'appel suivant reçoit le message « Atlas n'est pas ouvert… » ; rouvrir Atlas : le relais se relie de lui-même (repère revenu dans les 5 s).
- [ ] Couper la liaison SSH puis se reconnecter à `autre` (non exposé) : `atlas_status` répond `exposed: false`.

## 11. Rendu

- [ ] 1280 et 1024 px, comparés aux captures de la planche IX : onglet Claude dans ses états (désactivé, en attente, connecté, périmètre refusé, profil non exposé, canal indisponible, GO / NO GO d'effacement), repère de la barre d'état et son infobulle.
- [ ] **Manuel (Linux)** : même rendu sous WebKitGTK.
