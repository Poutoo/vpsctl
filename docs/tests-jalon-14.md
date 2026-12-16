# Tests manuels du jalon 14 : dépôt de fichiers et de dossiers

À dérouler sur Windows puis sur Linux, avec un build local (`npm run tauri build`) installé, sauf mention contraire. Chaque test indique l'action et le résultat attendu ; cocher au fur et à mesure.

Maquettes de référence : `docs/design/planche VIII/` (1280 et 1024 px ; source « Atlas Celeste - Planche VIII Depot »). Règles : `docs/04-contrat-commandes.md`, « Dépôt de fichiers et de dossiers ». Écart voulu avec les maquettes : la file garde un seul transfert actif à la fois (la planche montre un dossier et un fichier en cours en même temps).

Les tests E2E (`e2e/specs/jalon-14/`) automatisent ces cas sous Windows, contre la cible Docker locale. WebDriver ne sait pas produire le geste de glisser du système : les specs injectent l'événement de dépôt de Tauri (chemins et position) ; le geste réel reste **Manuel**, une fois par section où il compte. Les autres cas manuels sont marqués **Manuel**, avec la raison.

## 0. Préparation

Sur le poste, un dossier `depot-test/` :

```text
depot-test/
  urbanflow-assets/        css/ (48 fichiers), js/ (212), img/ (1 164), fonts/ (18), vendor/ (400), vide/ (aucun fichier)
    current                lien symbolique vers img/ (Linux : ln -s ; Windows : mklink /D, mode développeur)
    private/cert.p12       illisible (Linux : chmod 000 ; Windows : lecture refusée au compte dans les propriétés)
  rapport-2026-10.pdf      environ 20 Mo
  notes.md
  monorepo/                plus de 5 000 fichiers (par exemple un node_modules)
  id_deploy.pub            clé publique quelconque
  authorized_keys          fichier texte quelconque
```

Sur le VPS, avec le compte de l'application :

```sh
mkdir -p ~/app/data ~/depot
# Dossier non inscriptible : n'importe quel dossier de root, par exemple /opt.
# Fusion : une partie de urbanflow-assets existe déjà, dont un conflit de type et un lien.
mkdir -p ~/depot/urbanflow-assets/css ~/depot/urbanflow-assets/js
printf ancien > ~/depot/urbanflow-assets/css/main.css      # fichier existant
printf x > ~/depot/urbanflow-assets/fonts                   # fichier à la place d'un dossier local
ln -s /tmp ~/depot/urbanflow-assets/vendor                  # lien à la place d'un dossier local
mkdir ~/depot/urbanflow-assets/js/locked && chmod 555 ~/depot/urbanflow-assets/js/locked
```

Pour les échecs de droits, placer quelques fichiers de `js/` dans un sous-dossier `locked/` côté poste. À la fin des tests : `chmod -R u+w ~/depot && rm -rf ~/depot`.

## 1. Tests automatisés

### Windows

- [ ] `npm ci` puis `npm test` : tous les tests passent (dont `drop`, `transfers`).
- [ ] `cd src-tauri && cargo test` : tous les tests passent (dont `sftp::drop`).
- [ ] `npm run lint`, `npm run typecheck`, `npx prettier --check .`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` : rien à signaler.
- [ ] Specs E2E du jalon 14 et des parties touchées (`e2e/README.md`, « Exécution sélective ») : toutes passent.
- [ ] `npm run tauri build` réussit.

### Linux

- [ ] Mêmes commandes, sauf les E2E (ils ne tournent que sous Windows), mêmes résultats.

## 2. Survol

- [ ] **Manuel** (geste du système) : glisser `notes.md` depuis l'explorateur du système au-dessus de la liste de `~/app` : cadre ambre autour de la liste, étiquette « ZONE DE DÉPÔT · Déposer dans app » avec le chemin complet (maquette `survol-liste`).
- [ ] Au-dessus de la ligne `data` : seule cette ligne s'allume, les autres s'atténuent, étiquette « DÉPOSER DANS DATA », chemin `~/app/data`.
- [ ] Au-dessus d'un dossier non inscriptible : « DÉPÔT REFUSÉ · NON INSCRIPTIBLE », propriétaire et droits ; aucun rouge. Relâcher : rien ne se passe.
- [ ] Au-dessus d'un lien vers un dossier : la cible est le dossier affiché, pas la cible du lien.
- [ ] `/` et `/home` affichés : dépôt refusé (non inscriptible) ; dossier personnel : accepté.
- [ ] Glisser au-dessus d'un autre écran (Tableau de bord, Ressources) : aucun cadre, le dépôt est ignoré.
- [ ] Liaison perdue, écran Fichiers : aucun dépôt possible.
- [ ] Sortir de la fenêtre pendant le glisser : le cadre disparaît.

## 3. Analyse

- [ ] Déposer `urbanflow-assets`, `rapport-2026-10.pdf` et `notes.md` dans `~/depot` : fenêtre « Analyse de 3 éléments… », phase « Parcours local » puis « Vérification sur le serveur », compteur d'éléments examinés (maquette `analyse`).
- [ ] Échap ou « Annuler l'analyse » : la fenêtre se ferme, rien n'est envoyé, rien n'a changé sur le serveur.
- [ ] Dossier de plus de 100 000 éléments : refus « Plus de 100 000 éléments… », rien n'est envoyé (E2E : couvert par le test Rust `too_many_entries_are_refused`, 100 000 fichiers étant trop longs à créer).
- [ ] Dossier cible supprimé sur le serveur pendant l'analyse : refus, rien n'est envoyé.

## 4. Synthèse sans conflit

- [ ] Déposer `urbanflow-assets` dans `~/app` (absent du serveur) : synthèse « Déposer 1 élément sur le serveur », destination, nombres de fichiers et de dossiers, taille, ligne de l'élément (fichiers, sous-dossiers, taille) (maquette `synthese`).
- [ ] Éléments ignorés : « 1 lien symbolique · jamais suivi » et « 1 élément illisible », avec un exemple chacun ; ils ne sont pas comptés dans les nombres.
- [ ] Bouton « Envoyer N fichiers » avec le bon nombre ; « Annuler » ferme sans rien envoyer.

## 5. Fusion et conflits

- [ ] Déposer `urbanflow-assets` dans `~/depot` : « urbanflow-assets existe déjà sur le serveur : les contenus seront fusionnés. »
- [ ] Refusés, avec leur raison : `urbanflow-assets/fonts` (dossier local, fichier sur le serveur), `urbanflow-assets/vendor` (lien sur le serveur, jamais suivi) ; leur contenu n'est pas compté.
- [ ] Fichiers existants listés avec taille et date des deux côtés (`css/main.css`) ; « Ignorer les existants » sélectionné par défaut, nombre de fichiers envoyés en conséquence.
- [ ] « Écraser les existants » : le bouton devient « Écraser N fichiers… » ; GO / NO GO « Remplacer N fichiers sur le serveur ? » avec le nombre exact, « remplacement définitif », les fichiers ajoutés et les ignorés (maquette `go-no-go`). NO GO : retour à la synthèse, choix conservé.
- [ ] Après envoi avec « Ignorer » : `css/main.css` contient toujours `ancien`. Avec « Écraser » : il contient la version locale, ses droits sont conservés.

## 6. Garde-fous

- [ ] Déposer `monorepo` : avertissement « TRÈS GROSSE ARBORESCENCE », durée estimée, case à cocher ; bouton d'envoi inactif tant qu'elle n'est pas cochée (maquette `grosse-arborescence`).
- [ ] Déposer `id_deploy.pub` et `authorized_keys` dans `~/.ssh` : avertissement « DESTINATION SENSIBLE · ~/.ssh » et case à cocher ; `authorized_keys` refusé (« contournerait les vérifications de l'éditeur »), seul `id_deploy.pub` est envoyé (maquette `ssh`).
- [ ] `~/.ssh/authorized_keys` du serveur inchangé après le dépôt ; la reconnexion fonctionne.
- [ ] **Manuel** (impossible de remplir le disque de la cible) : dépôt plus gros que l'espace libre : refus `InsufficientSpace` à l'analyse, rien n'est envoyé.

## 7. Envoi

- [ ] Panneau des transferts : une ligne par élément déposé, sous un en-tête de lot (« N sur M fichiers · taille · vers … », « Annuler le dépôt ») (maquette `envoi`).
- [ ] La ligne d'un dossier se déplie par sous-dossier de premier niveau, avec « fait / total » ou « en attente ».
- [ ] Un seul transfert actif à la fois : la ligne suivante démarre à la fin de la précédente.
- [ ] Fin : sur le serveur, l'arborescence est identique (nombre de fichiers, tailles, dossier vide `vide/` créé) ; aucun temporaire `.part` restant.
- [ ] Pendant l'envoi, dans la liste du serveur : aucun fichier incomplet sous son nom définitif (seuls des temporaires `.part`).
- [ ] Notification de fin du lot ; le dossier affiché se met à jour s'il est concerné.

## 8. Échecs partiels

- [ ] Dossier `js/locked/` non inscriptible sur le serveur : ses fichiers échouent (« Permission refusée sur le serveur »), les autres sont envoyés ; ligne « PARTIEL », « N / M · K échecs », liste des échecs dans la ligne, sous-dossiers concernés en ambre (maquette `echec-partiel`).
- [ ] En-tête du lot : « … envoyés et conservés sur le serveur · K échecs », « Relancer les K échecs ». Après `chmod 755` sur le serveur, la relance n'envoie que ces fichiers.
- [ ] **Manuel** (modifier un fichier au bon moment) : modifier `rapport-2026-10.pdf` sur le poste pendant son envoi : échec « Modifié pendant l'envoi », aucun fichier partiel sur le serveur.

## 9. Annulation

- [ ] « Annuler le dépôt » pendant l'envoi : la ligne passe « Annulé » ; sur le serveur, fichiers déjà envoyés et dossiers créés conservés, aucun temporaire `.part`.
- [ ] Les lignes suivantes du lot ne partent pas.

## 10. Liaison perdue

- [ ] Couper la liaison pendant un dépôt (pare-feu, ou arrêt du conteneur de la cible) : lignes « SUSPENDU », en-tête « FILE SUSPENDUE · Liaison perdue à HH:MM:SS. Rien ne repart seul » (maquette `liaison-perdue`).
- [ ] « Reprendre la file » inactif tant que la liaison n'est pas rétablie. Après reconnexion : nouvelle analyse, puis envoi des seuls fichiers non confirmés ; arborescence finale complète, aucun fichier envoyé deux fois avec « Ignorer ».
- [ ] **Manuel** (il n'en reste un que si la coupure tombe pendant l'écriture d'un fichier) : un temporaire `.part` laissé par la coupure est signalé comme résidu dans l'explorateur.

## 11. Rendu

- [ ] Fenêtre 1280 × 800 : conforme aux maquettes `1280-*`.
- [ ] Fenêtre 1024 × 680 : synthèse plus étroite, panneau des transferts repliable, conforme aux maquettes `1024-*`.
- [ ] **Manuel** sous Linux (WebKitGTK) : dépôt depuis le gestionnaire de fichiers (Nautilus ou Dolphin), mêmes écrans ; icônes SVG, aucun caractère symbole.
