/**
 * Dépôt de fichiers et de dossiers pour les specs du jalon 14 : arborescence
 * du poste (`e2e/.cache/depot-test/`), dossiers de la cible, glisser du
 * système simulé par l'événement de dépôt de Tauri, fenêtre et lot.
 *
 * WebDriver ne sait pas produire le geste de glisser du système : les specs
 * émettent `tauri://drag-enter|over|drop|leave` vers la fenêtre, comme le
 * fait Tauri (positions physiques). Seul le build de test y est autorisé
 * (`tauri.e2e.conf.json`).
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { $, browser } from "@wdio/globals";
import { CACHE_DIR, TARGET } from "./env.ts";
import { noteFile } from "./failures.ts";
import { sh } from "./target.ts";
import { textOf } from "./ui.ts";

type ChainableElement = ReturnType<typeof $>;

export const LOCAL = path.join(CACHE_DIR, "depot-test");
export const ASSETS = path.join(LOCAL, "urbanflow-assets");
export const REPORT = path.join(LOCAL, "rapport-2026-10.pdf");
export const NOTES = path.join(LOCAL, "notes.md");
export const MONOREPO = path.join(LOCAL, "monorepo");
export const PUBLIC_KEY = path.join(LOCAL, "id_deploy.pub");
export const AUTHORIZED_KEYS = path.join(LOCAL, "authorized_keys");

export const APP = `${TARGET.home}/app`;
export const DEPOT = `${TARGET.home}/depot`;
export const SSH_DIR = `${TARGET.home}/.ssh`;

/**
 * Fichiers de `urbanflow-assets/` par sous-dossier : comptes réduits par
 * rapport au test manuel (1 842 fichiers), même structure.
 */
export const ASSETS_FILES = {
  css: 4,
  js: 6,
  "js/locked": 2,
  img: 12,
  fonts: 2,
  vendor: 3,
} as const;
export const ASSETS_TOTAL = Object.values(ASSETS_FILES).reduce(
  (sum, n) => sum + n,
  0,
);
/** Fichiers de `monorepo/` : au-delà du seuil de 5 000. */
export const MONOREPO_FILES = 5_001;

const UNREADABLE = path.join(ASSETS, "private", "cert.p12");

function write(file: string, content: string | Buffer): void {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, content);
}

/** Lecture refusée au compte du poste (Windows : ACL de refus). */
function denyRead(file: string): void {
  execFileSync("icacls", [file, "/deny", `${os.userInfo().username}:(R)`], {
    stdio: "ignore",
  });
}

function allowRead(file: string): void {
  if (!fs.existsSync(file)) return;
  execFileSync("icacls", [file, "/remove:d", os.userInfo().username], {
    stdio: "ignore",
  });
}

/**
 * Recrée l'arborescence du poste (section 0), sauf `monorepo/`, gardé d'un
 * lancement à l'autre tant qu'il a le bon nombre de fichiers.
 */
export function seedLocal(): void {
  allowRead(UNREADABLE);
  for (const entry of fs.existsSync(LOCAL) ? fs.readdirSync(LOCAL) : []) {
    if (entry !== "monorepo") {
      fs.rmSync(path.join(LOCAL, entry), { recursive: true, force: true });
    }
  }
  for (const [dir, n] of Object.entries(ASSETS_FILES)) {
    for (let i = 0; i < n; i++) {
      const name = dir === "css" && i === 0 ? "main.css" : `f${i}.txt`;
      write(path.join(ASSETS, dir, name), `${dir}/${name} local\n`);
    }
  }
  fs.mkdirSync(path.join(ASSETS, "vide"), { recursive: true });
  // Lien vers un dossier : jonction, sans le mode développeur de Windows.
  fs.symlinkSync(
    path.join(ASSETS, "img"),
    path.join(ASSETS, "current"),
    "junction",
  );
  write(UNREADABLE, "certificat");
  denyRead(UNREADABLE);
  write(REPORT, Buffer.alloc(2 * 1024 * 1024, 7));
  write(NOTES, "# notes\n");
  write(PUBLIC_KEY, "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE2e2e deploy@e2e\n");
  write(AUTHORIZED_KEYS, "ssh-ed25519 AAAA remplacement\n");
  seedMonorepo();
}

function seedMonorepo(): void {
  const marker = path.join(MONOREPO, ".complet");
  if (fs.existsSync(marker)) return;
  fs.rmSync(MONOREPO, { recursive: true, force: true });
  for (let i = 0; i < MONOREPO_FILES - 1; i++) {
    write(
      path.join(MONOREPO, "node_modules", `p${Math.floor(i / 100)}`, `${i}.js`),
      `module.exports = ${i};\n`,
    );
  }
  write(marker, "");
}

/** Remet les droits de lecture, pour que le dossier puisse être supprimé. */
export function cleanLocal(): void {
  allowRead(UNREADABLE);
}

/**
 * Dossiers de la cible (section 0) : `~/app` (sous-dossier `data`, dossier
 * `releases` de root, lien `lien-data`) et `~/depot` (fusion : fichier
 * existant, conflit de type, lien, dossier non inscriptible).
 */
export function seedRemote(): void {
  sh(
    [
      `chmod -R u+w ${APP} ${DEPOT} 2>/dev/null || true`,
      `rm -rf ${APP} ${DEPOT} ${SSH_DIR}/id_deploy.pub`,
      `mkdir -p ${APP}/data ${DEPOT}/urbanflow-assets/css ${DEPOT}/urbanflow-assets/js`,
      `ln -s data ${APP}/lien-data`,
      `printf ancien > ${DEPOT}/urbanflow-assets/css/main.css`,
      `chmod 640 ${DEPOT}/urbanflow-assets/css/main.css`,
      `printf x > ${DEPOT}/urbanflow-assets/fonts`,
      `ln -s /tmp ${DEPOT}/urbanflow-assets/vendor`,
      `mkdir ${DEPOT}/urbanflow-assets/js/locked`,
      `chmod 555 ${DEPOT}/urbanflow-assets/js/locked`,
    ].join(" && "),
  );
  sh(`mkdir -p ${APP}/releases && chown root:root ${APP}/releases`, {
    user: "root",
  });
  noteFile(`${DEPOT}/urbanflow-assets/css/main.css`);
}

/** Fichiers ordinaires sous un dossier de la cible (temporaires exclus). */
export function remoteFiles(dir: string): number {
  return Number(
    sh(`find ${dir} -type f ! -name '*.part' | wc -l`).trim() || "0",
  );
}

/** Temporaires d'envoi `.part` restant sous un dossier de la cible. */
export function remoteTemporaries(dir: string): string[] {
  return sh(`find ${dir} -name '*.part'`).split("\n").filter(Boolean);
}

// --- Glisser du système ---------------------------------------------------

/** Où le pointeur se trouve : la liste du dossier, ou la ligne d'un nom. */
export type Spot = "list" | { row: string };

export function fileRow(name: string): ChainableElement {
  return $(
    `//div[@role="row"][.//*[contains(@class,"name") and normalize-space()="${name}"]]`,
  );
}

/** Position physique (pixels de l'écran) du point visé dans la fenêtre. */
async function positionOf(spot: Spot): Promise<{ x: number; y: number }> {
  // Liste : l'en-tête des colonnes, qui n'est la ligne d'aucun dossier.
  const element =
    spot === "list" ? $('[role="grid"] .head') : fileRow(spot.row);
  await element.waitForDisplayed();
  return browser.execute(
    (el: HTMLElement) => {
      const rect = el.getBoundingClientRect();
      const scale = window.devicePixelRatio || 1;
      return {
        x: Math.round((rect.left + rect.width / 3) * scale),
        y: Math.round((rect.top + rect.height / 2) * scale),
      };
    },
    (await element.getElement()) as unknown as HTMLElement,
  );
}

async function emit(event: string, payload: unknown): Promise<void> {
  await browser.execute(
    async (name: string, data: unknown) => {
      const tauri = (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (cmd: string, args: unknown) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__;
      await tauri.invoke("plugin:event|emit_to", {
        target: { kind: "Webview", label: "main" },
        event: name,
        payload: data,
      });
    },
    event,
    payload,
  );
}

/** Le glisser entre dans la fenêtre et survole `spot`. */
export async function hover(paths: string[], spot: Spot): Promise<void> {
  const position = await positionOf(spot);
  await emit("tauri://drag-enter", { paths, position });
  await emit("tauri://drag-over", { position });
}

/** Relâche les éléments sur `spot` (survol compris). */
export async function release(paths: string[], spot: Spot): Promise<void> {
  await hover(paths, spot);
  await emit("tauri://drag-drop", { paths, position: await positionOf(spot) });
}

/** Relâche au milieu de la fenêtre, quel que soit l'écran affiché. */
export async function releaseAnywhere(paths: string[]): Promise<void> {
  const position = await browser.execute(() => {
    const scale = window.devicePixelRatio || 1;
    return {
      x: Math.round((window.innerWidth / 2) * scale),
      y: Math.round((window.innerHeight / 2) * scale),
    };
  });
  await emit("tauri://drag-enter", { paths, position });
  await emit("tauri://drag-over", { position });
  await emit("tauri://drag-drop", { paths, position });
}

/** Le refus n'emploie pas la couleur de danger (bordure de l'étiquette). */
export async function calloutUsesDanger(): Promise<boolean> {
  return browser.execute((selector: string) => {
    const element = document.querySelector(selector);
    if (!element) return false;
    const probe = document.createElement("span");
    probe.style.color = "var(--color-danger)";
    document.body.append(probe);
    const danger = getComputedStyle(probe).color;
    probe.remove();
    return getComputedStyle(element).borderTopColor === danger;
  }, CALLOUT);
}

export async function leave(): Promise<void> {
  await emit("tauri://drag-leave", null);
}

export const CALLOUT = '[data-testid="drop-callout"]';
export const LISTING = '[data-testid="files-listing"]';

export async function callout(): Promise<{
  tag: string;
  title: string;
  text: string;
}> {
  await $(CALLOUT).waitForDisplayed();
  return {
    tag: await textOf(`${CALLOUT} .callout-tag`),
    title: await textOf(`${CALLOUT} .callout-title`),
    text: await textOf(`${CALLOUT} .callout-text`),
  };
}

// --- Fenêtre du dépôt -----------------------------------------------------

export const DROP_DIALOG = '[data-testid="drop-dialog"]';

/**
 * Note les phases et les titres affichés par la fenêtre du dépôt : l'analyse
 * d'une petite arborescence dure moins qu'un aller-retour WebDriver.
 */
export async function watchDialog(): Promise<void> {
  await browser.execute(() => {
    const w = window as unknown as {
      __e2eDrop?: string[];
      __e2eDropObserver?: MutationObserver;
    };
    w.__e2eDrop = [];
    w.__e2eDropObserver?.disconnect();
    const note = () => {
      const dialog = document.querySelector('[data-testid="drop-dialog"]');
      if (!dialog) return;
      const line = `${dialog.getAttribute("data-phase")} · ${
        dialog.querySelector(".title")?.textContent?.trim() ?? ""
      }`;
      const seen = w.__e2eDrop ?? [];
      if (seen[seen.length - 1] !== line) seen.push(line);
    };
    w.__e2eDropObserver = new MutationObserver(note);
    w.__e2eDropObserver.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      characterData: true,
    });
  });
}

export async function dialogSeen(): Promise<string[]> {
  return browser.execute(
    () => (window as unknown as { __e2eDrop?: string[] }).__e2eDrop ?? [],
  );
}

export async function waitSummary(): Promise<void> {
  await $(`${DROP_DIALOG}[data-phase="summary"]`).waitForDisplayed({
    timeout: 60_000,
  });
}

export async function summaryTitle(): Promise<string> {
  return textOf(`${DROP_DIALOG} .title`);
}

export async function sendButton(): Promise<ChainableElement> {
  return $('[data-testid="drop-send"]');
}

/** Dépose `paths` sur `spot` et attend la synthèse. */
export async function dropAndSummarize(
  paths: string[],
  spot: Spot,
): Promise<void> {
  await watchDialog();
  await release(paths, spot);
  await waitSummary();
}

export async function closeDialog(): Promise<void> {
  await $('[data-testid="drop-cancel"]').click();
  await $(DROP_DIALOG).waitForDisplayed({ reverse: true });
}

// --- Lot dans le panneau des transferts -----------------------------------

export const BATCH = '[data-testid="drop-batch"]';
export const ROW = '[data-testid="drop-row"]';
/** Boutons-icônes, repérés par leur libellé accessible. */
export const EXPAND = 'button[aria-label^="Sous-dossiers de"]';
export const COLLAPSE = 'button[aria-label$="les transferts"]';

/** Ligne `n` du lot (à partir de 1). */
export function rowAt(n: number): ChainableElement {
  return $(`(//li[@data-testid="drop-row"])[${n}]`);
}

export async function batchState(): Promise<string | null> {
  const batch = $(BATCH);
  return (await batch.isExisting()) ? batch.getAttribute("data-state") : null;
}

/** Attend la fin du lot (aucun élément en attente ni en cours). */
export async function waitBatchEnd(timeout = 180_000): Promise<string> {
  let state: string | null = null;
  await browser.waitUntil(
    async () => {
      state = await batchState();
      return state !== null && state !== "running" && state !== "suspended";
    },
    { timeout, interval: 250, timeoutMsg: `lot toujours ${state}` },
  );
  return state as unknown as string;
}

export async function batchText(): Promise<string> {
  return textOf(`${BATCH} .batch-text`);
}

export async function batchTag(): Promise<string> {
  return textOf(`${BATCH} .batch-tag`);
}

/** Retire les lots terminés du panneau. */
export async function clearBatches(): Promise<void> {
  for (;;) {
    const remove = $(
      `${BATCH} button[aria-label="Retirer le dépôt de la file"]`,
    );
    if (!(await remove.isExisting())) return;
    await remove.click();
  }
}
