# Tests E2E (Windows)

WebdriverIO pilote l'application réelle par `tauri-driver` et `msedgedriver`
([doc Tauri](https://v2.tauri.app/develop/tests/webdriver/)). Les specs
traduisent `docs/tests-jalon-N.md`, un dossier par jalon (`specs/jalon-11/`,
`specs/jalon-12/`) et un fichier par section.

Les tests ne se connectent **jamais** au VPS : ils visent une cible Docker
locale (`e2e/target/`), avec une configuration d'Atlas séparée.

## Prérequis

- Docker Desktop démarré (la cible tourne en conteneur privilégié).
- `cargo install tauri-driver --locked`
- `ssh-keygen` (OpenSSH de Windows).
- msedgedriver : téléchargé automatiquement dans `e2e/.cache/`, à la version
  exacte du runtime WebView2 installé (lue dans le registre).

## Commandes

| Commande                                                   | Effet                                    |
| ---------------------------------------------------------- | ---------------------------------------- |
| `npm run test:e2e`                                         | build debug de test, puis tous les tests |
| `npm run e2e:build`                                        | build seul (`src-tauri/target/e2e/`)     |
| `npm run e2e:run`                                          | tests seuls, sur le dernier build        |
| `npm run e2e:run -- --spec e2e/specs/jalon-11/05-*.e2e.ts` | une section                              |
| `npm run e2e:run -- --spec e2e/specs/jalon-12/*.e2e.ts`    | un jalon                                 |
| `npm run e2e:typecheck`                                    | typage des specs                         |

Le build est sauté quand le binaire existe et qu'aucun fichier qui le compose
n'a changé depuis le dernier build réussi : fichiers suivis et nouveaux
fichiers non ignorés, hors `docs/`, `e2e/` (sauf `tauri.e2e.conf.json` et
`scripts/build.ts`), `.github/`, `.vscode/` et les `.md` de la racine.
`E2E_FORCE_BUILD=1` reconstruit quand même. Le frontend y est construit par
`vite build` seul : le typage (`npm run typecheck`) reste un critère de fin à
part.

`E2E_KEEP_TARGET=1` garde la cible démarrée après les tests (relances plus
rapides) ; `docker compose -f e2e/target/compose.yaml down -v` la supprime avec
ses données. `E2E_SSH_PORT` change le port local (2222 par défaut).

## Exécution sélective

La suite complète dure environ 18 minutes : on ne la lance pas par défaut.
Les E2E ne servent que si le changement touche le code de l'application
(`src/`, `src-tauri/`, `e2e/`, `index.html`, `vite.config.ts`, `package.json`
et les fichiers de verrouillage). Rien à lancer pour `docs/`, `.github/`,
`.vscode/` ou les `.md`. Sinon, avant le commit, on lance seulement les specs
liées au code modifié :

- les specs du jalon en cours ;
- les specs des parties touchées : jalon 11 pour les projets compose, le
  tableau de bord Docker et les commandes compose de la télémétrie
  (`src-tauri/src/compose/`, `src-tauri/src/docker.rs`,
  `src/stores/compose*.ts`), jalon 12 pour l'éditeur et l'explorateur
  (`src-tauri/src/editor/`, `src-tauri/src/sftp/`, `src/stores/editor.ts`,
  `src/stores/files.ts`), jalon 13 pour les ressources
  (`src-tauri/src/resources/`, `src/stores/resources.ts`), jalon 14 pour le
  dépôt et le panneau des transferts (`src-tauri/src/sftp/drop/`,
  `src-tauri/src/sftp/transfer.rs`, `src/stores/drop.ts`,
  `src/stores/transfers.ts`, `src/components/features/TransferPanel.vue`),
  jalon 15 pour l'accès pour Claude (`src-tauri/src/mcp/`, `src-tauri/mcp/`,
  `src/stores/mcp.ts`, `src/components/features/Mcp*.vue`,
  `src/components/layout/ClaudeIndicator.vue`) ;
- toute spec modifiée.

Code sans spec E2E (parties des jalons 1 à 10 non citées ci-dessus) : rien à
lancer. La suite complète ne sert que si change ce qui sert à toutes les
specs : `e2e/support/`, `e2e/target/`, `e2e/scripts/`,
`e2e/wdio.conf.ts`, `e2e/tauri.e2e.conf.json` ; la liaison et l'état partagé
(`src-tauri/src/ssh/`, `state.rs`, `stream.rs`, `lib.rs`, `error.rs`,
`config.rs`, `src/stores/connection.ts`, `src/stores/telemetry.ts`,
`src/stores/profiles.ts`, `src/api/invoke.ts`, `src/api/errors.ts`) ; la
navigation et les composants communs (`src/router/`,
`src/components/layout/`, `src/components/ui/`, `src/styles/`) ; les
dépendances (`package-lock.json`, `src-tauri/Cargo.lock`) et
`src-tauri/tauri.conf.json`.

```sh
# Motif sans guillemets : c'est le shell (bash) qui le développe.
npm run e2e:build
npm run e2e:run -- --spec e2e/specs/jalon-13/*.e2e.ts
```

Aucune suite complète n'est exigée avant un push, pour clore un jalon ou pour
préparer une version (CLAUDE.md, « Commits ») : la sélection ci-dessus suffit.

## Captures d'échec

Chaque test ou hook en échec laisse un dossier
`e2e/.cache/echecs/<date>-<spec>/<test>/`, gardé d'un lancement à l'autre
(le chemin est affiché dans la sortie) :

- `erreur.txt` : le message et la pile de l'échec ;
- `fenetre.png` : la fenêtre de l'application ;
- `ecran.json` : adresse, titre et surtitre, bandeau et barre de l'éditeur,
  barre d'état, fenêtres ouvertes (GO / NO GO, conflit), notifications,
  élément qui a le focus ;
- `journal.json` : journal de l'application, tenu dans la page faute de
  journal propre (`support/failures.ts`) : chaque appel au backend avec sa
  réussite ou son erreur, les erreurs et avertissements de la console ;
- `fichiers.txt` : les fichiers de la cible notés par le test (`noteFile`,
  appelé par `openEditor`), avec leurs droits et leurs octets (`od -c`).

## Isolation

- Build avec `e2e/tauri.e2e.conf.json` : identifiant `dev.poutoo.atlas.e2e`,
  donc profils, projets mémorisés et données WebView2 dans
  `%APPDATA%\dev.poutoo.atlas.e2e` et `%LOCALAPPDATA%\dev.poutoo.atlas.e2e`,
  recréés à chaque fichier de spec.
- Le lanceur refuse un binaire sans cet identifiant, et tout profil dont
  l'hôte n'est pas la boucle locale.
- Trousseau : le service est l'identifiant de l'application, donc
  `dev.poutoo.atlas.e2e` ; les passphrases d'Atlas ne sont jamais lues. La clé
  SSH de test n'a d'ailleurs pas de passphrase (`e2e/.cache/ssh/`) : rien n'est
  écrit dans le trousseau.
- Clavier du poste : la fenêtre de test s'ouvre sans prendre le focus
  (`"focus": false` dans `tauri.e2e.conf.json`, la fenêtre étant redéfinie en
  entier). WebDriver tape dans la page sans passer par le clavier du système ;
  ce que l'on tape ailleurs pendant les tests ne doit pas y arriver. Ne pas
  cliquer dans la fenêtre de test pendant une exécution : elle prendrait alors
  les frappes.
- Écran : la fenêtre de test s'ouvre au centre de l'écran secondaire (ACER
  KG242Y, à droite de l'écran principal, origine 1920, -48 en 1920×1080 à
  100 %), par `"x"` et `"y"` dans `tauri.e2e.conf.json`. Si la disposition des
  écrans change, recalculer ces deux valeurs : sans cet écran, la fenêtre
  s'ouvrirait hors de la zone visible.

## Échecs intermittents connus

- **j12/05, 7 novembre 2026** : « BOM conservé » (bandeau jamais
  « ENREGISTRÉ À ») dans une suite complète, puis une fois sur vingt
  lancements de j12/05 seul, « droits conservés » (curseur jamais placé au
  début du texte). La capture du second montre `éé&éééééééA=1` en tête de
  `droits.conf` dans l'éditeur, fichier intact sur la cible : des frappes
  hors de WebDriver, pendant `openEditor` qui n'en envoie aucune. `é` et `&`
  sont les touches 2 et 1 d'un clavier AZERTY, que WebDriver ne produit pas (il
  écrit bien `2` au test précédent). Cause retenue : des frappes du poste
  (une autre application était au premier plan) arrivées dans la fenêtre de
  test, qui prenait le focus à chaque lancement. Corrigé par l'ouverture sans
  focus ; après correction, aucune fenêtre de test au premier plan relevée
  pendant les specs du jalon 12. Si cela revient : la capture d'échec montre
  le texte de l'éditeur et les octets du fichier.

## Projets compose (jalon 11)

`e2e/target/seed.sh`, lancé en root par les specs (`seed()`), remet les
projets de `e2e/target/projects/` dans l'état du tableau « Préparation » de
`docs/tests-jalon-11.md`. Chaque projet semé laisse une empreinte (conteneurs
et leur état, montages, réseaux, volumes, dossier du projet et sa copie
`.bak` : chemins, droits, propriétaires, contenus) ; au semis suivant, seuls
les projets dont l'empreinte a changé sont recréés. Le lancement de la suite
sème tout (`seedFull()`), et `seed("nominal")` recrée un projet sans
vérification. Les empreintes vivent dans le conteneur, hors du volume
Docker : une cible recréée repart d'un semis complet.

## Fichiers de l'éditeur (jalon 12)

`e2e/target/seed-editor.sh`, lancé en root par les specs (`seedEditor()`),
recrée `~/atlas-tests/editeur/` (fichiers de la « Préparation » de
`docs/tests-jalon-12.md`, plus `autre.conf`, propriété du second compte
`autre`, sans connexion possible) et `~/.ssh/authorized_keys` : la clé de test,
une seconde clé, une ligne avec options, un certificat signé par une autorité
de test et une ligne illisible (clés jetables, générées dans la cible). Les
conflits sont provoqués en modifiant les fichiers dans la cible (`sh`) pendant
l'édition ; chaque test d'`authorized_keys` remet le fichier en place, pour que
la clé de test reste autorisée.

## Ressources du serveur (jalon 13)

`e2e/target/seed-resources.sh`, lancé en root par les specs
(`seedResources()`), prépare la section 1 de `docs/tests-jalon-13.md` : volume
`atlas-gros` aux nombreux petits fichiers (rempli une fois, gardé entre deux
lancements ; il allonge l'analyse des volumes), conteneurs `atlas-limite`
(256 Mo) et `atlas-libre` (sans limite). Il rétablit aussi l'état normal
après un test : accès au socket Docker, disque de test démonté, conteneur de
mémoire et processus de charge arrêtés.

Les projets de test sont copiés dans l'image de la cible (`COPY projects`)
plutôt que montés depuis le poste : un dossier monté (9p) apparaîtrait comme
un disque du serveur, avec l'occupation du disque de Windows. Le seul vrai
disque de la cible est le volume `docker-data`, monté sur `/var/lib/docker` :
c'est le point de montage de la racine Docker.

## Dépôt de fichiers et de dossiers (jalon 14)

WebDriver ne produit pas le glisser du système : `support/drop.ts` émet
l'événement de dépôt de Tauri (`tauri://drag-enter|over|drop|leave`, chemins
et position physique) vers la fenêtre, comme le fait Tauri. Seul le build de
test a la permission d'émettre (`core:event:allow-emit-to`, capacité ajoutée
par `tauri.e2e.conf.json`) ; l'application livrée ne l'a pas.

`seedLocal()` recrée sur le poste `e2e/.cache/depot-test/` (section 0 de
`docs/tests-jalon-14.md`, comptes réduits) : le lien vers un dossier est une
jonction (sans le mode développeur de Windows), l'élément illisible un fichier
dont la lecture est refusée par une ACL. `monorepo/` (5 001 fichiers) est
gardé d'un lancement à l'autre. `seedRemote()` recrée `~/app` et `~/depot`
dans la cible.

## Écarts avec le test manuel

- « Up long avec téléchargement » : projet `slow` (attente d'un healthcheck de
  40 s, image `busybox:1.36` retirée avant) au lieu de `postgres:17`. Les
  autres up longs (une commande à la fois, interruption, demi-disque du rendu)
  ramènent cette attente à 15 s (`setSlowDelay`) ; la perte de liaison garde
  40 s, l'up devant encore tourner à la relance qui suit le gel.
- Perte de liaison : la cible est gelée (`docker pause`) au lieu de couper le
  réseau du poste.
- Section 2 (tests automatisés) et rendu Linux : marqués `skip`.
- Jalon 12 : fichier d'un autre compte `autre.conf` (compte `autre` de la
  cible) au lieu de `/etc/hosts` ; compte de la liaison `atlas`. Restent
  manuels, avec leur raison dans `docs/tests-jalon-12.md` : Ctrl+S au vrai
  clavier (WebDriver injecte les touches dans la page, sans passer par les
  raccourcis du moteur web), la fenêtre d'enregistrement de « Télécharger »,
  la saisie avec touches mortes et tout le rendu sous Linux.
- Jalon 13 : alertes provoquées en abaissant les seuils depuis l'interface ;
  charge montée par des processus `yes` dans la cible ; mémoire montée hors de
  l'écran par un conteneur qui remplit un tmpfs ; disque indisponible par un
  système de fichiers monté en boucle sous un dossier fermé (test ignoré si
  l'hôte Docker refuse le montage) ; hystérésis de la mémoire observée 30 s
  au lieu de 2 minutes (règle couverte par les tests Rust de `next_level`).
  Restent manuels, avec leur raison dans
  `docs/tests-jalon-13.md` : CPU, mémoire, charge et réseau indisponibles (le
  noyau fournit toujours leurs fichiers), la fenêtre réduite et tout le rendu
  sous Linux.
- Jalon 14 : `urbanflow-assets` réduit à 29 fichiers ; dossier non
  inscriptible `~/app/releases` (de root) ; cible supprimée avant l'analyse
  plutôt que pendant. Plus de 100 000 éléments : couvert par le test Rust
  `too_many_entries_are_refused`. Restent manuels, avec leur raison : le geste
  réel du système, le disque plein, le fichier modifié pendant son envoi, le
  temporaire laissé par une coupure et le rendu sous Linux.
