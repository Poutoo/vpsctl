import { computed, ref } from "vue";
import { defineStore } from "pinia";
import * as dropApi from "../api/drop";
import { errorMessage, toAppError } from "../api/errors";
import * as api from "../api/files";
import { revealLocalFile } from "../api/local";
import type { AppError } from "../bindings/AppError";
import type { DropFailure } from "../bindings/DropFailure";
import type { DropGroup } from "../bindings/DropGroup";
import type { DropItemKind } from "../bindings/DropItemKind";
import type { DropPlan } from "../bindings/DropPlan";
import type { DropProgress } from "../bindings/DropProgress";
import type { ExistingPolicy } from "../bindings/ExistingPolicy";
import type { Progress } from "../bindings/Progress";
import { files as filesText } from "../dropText";
import { useNotify } from "../composables/useNotify";
import { parentPath } from "../remoteFiles";
import { useConnectionStore } from "./connection";
import { useFilesStore } from "./files";

export type TransferDirection = "upload" | "download";
export type TransferStatus =
  "queued" | "active" | "done" | "cancelled" | "error";

export interface Transfer {
  key: number;
  direction: TransferDirection;
  /** Nom du fichier transféré. */
  name: string;
  localPath: string;
  remotePath: string;
  /** Envoi : remplacer la cible existante (confirmé par un GO). */
  overwrite: boolean;
  status: TransferStatus;
  transferred: number;
  /** Taille totale, connue au premier événement de progression. */
  total: number | null;
  /** Débit lissé sur les dernières secondes, en octets par seconde. */
  rate: number | null;
  error: AppError | null;
  /** Horodatages `Date.now()`. */
  startedAt: number | null;
  finishedAt: number | null;
  /** Identifiant du backend, tant que le transfert est actif. */
  transferId: string | null;
  /** Annulation demandée avant que l'identifiant soit connu. */
  cancelRequested: boolean;
  /**
   * Retenu en attente : par un LOS, ou par l'erreur de transport du
   * transfert précédent. Ne repart que par « Reprendre la file ».
   */
  held: HoldReason | null;
  /** Élément d'un dépôt (jalon 14) ; `null` pour un fichier seul. */
  drop: DropRow | null;
}

export type HoldReason = "loss" | "network";

/** Dépôt : ses éléments forment un lot dans la file. */
export interface DropBatch {
  id: number;
  /** Plan du backend ; `null` après une perte de liaison (à refaire). */
  scanId: string | null;
  localPaths: string[];
  target: string;
  policy: ExistingPolicy;
  files: number;
  bytes: number;
  /** Heure de la perte de liaison qui a suspendu le lot. */
  suspendedAt: number | null;
}

/** Avancement d'un élément déposé. */
export interface DropRow {
  batch: number;
  item: string;
  kind: DropItemKind;
  /** Chemins à envoyer (relance des échecs) ; `null` : tous. */
  only: string[] | null;
  /** Fichiers confirmés sur le serveur, jamais renvoyés à la reprise. */
  confirmed: string[];
  /** Fichiers de l'élément d'après l'analyse. */
  filesTotal: number;
  /** Sous-dossiers, cumulés sur les envois successifs (reprise, relance). */
  groups: DropGroup[];
  /** Avancement au début de l'envoi en cours. */
  base: { bytes: number; groups: DropGroup[] };
  failures: DropFailure[];
  sent: number;
  skipped: number;
}

export type TransferSpec = Pick<
  Transfer,
  "direction" | "name" | "localPath" | "remotePath" | "overwrite"
> & { drop?: DropRow | null };

/** Fenêtre de calcul du débit. */
const RATE_WINDOW_MS = 3_000;

/** Échec dû à la perte de liaison : signalé par le LOS, pas par une notification. */
export function cutByLoss(item: Transfer): boolean {
  return item.status === "error" && item.error?.kind === "LinkLost";
}

/**
 * Erreur de transport : la liaison ne répond plus, ou plus correctement.
 * Lancer le transfert suivant le ferait échouer de la même façon.
 */
function isTransportError(error: AppError | null): boolean {
  return error?.kind === "Network" || error?.kind === "LinkLost";
}

/**
 * File d'attente des transferts : un seul transfert actif à la fois, le
 * suivant démarre à la fin du précédent. Le store survit au changement
 * d'écran : un transfert continue pendant la navigation. Après un LOS, rien
 * ne repart seul : le transfert coupé se relance depuis le début
 * (« Réessayer »), la file retenue par « Reprendre la file ».
 */
export const useTransfersStore = defineStore("transfers", () => {
  const connection = useConnectionStore();
  const files = useFilesStore();
  const { notify } = useNotify();

  const items = ref<Transfer[]>([]);
  const batches = ref<DropBatch[]>([]);
  let nextKey = 1;
  let nextBatch = 1;
  /** Dernier débit mesuré d'un envoi, pour estimer la durée d'un dépôt. */
  const lastRate = ref<number | null>(null);
  /** Mesures récentes du transfert actif, pour le débit. */
  let samples: { at: number; bytes: number }[] = [];

  const counts = computed(() => {
    const result = { queued: 0, active: 0, done: 0, cancelled: 0, error: 0 };
    for (const item of items.value) result[item.status] += 1;
    return result;
  });

  function find(key: number): Transfer | undefined {
    return items.value.find((item) => item.key === key);
  }

  function enqueue(spec: TransferSpec) {
    items.value.push({
      ...spec,
      drop: spec.drop ?? null,
      key: nextKey++,
      status: "queued",
      transferred: 0,
      total: null,
      rate: null,
      error: null,
      startedAt: null,
      finishedAt: null,
      transferId: null,
      cancelRequested: false,
      held: null,
    });
    pump();
  }

  const held = computed(() =>
    items.value.some((item) => item.status === "queued" && item.held !== null),
  );

  function holdQueue(reason: HoldReason) {
    for (const item of items.value) {
      if (item.status === "queued") item.held = reason;
    }
  }

  /** Démarre le premier transfert en attente si aucun n'est actif. */
  function pump() {
    if (connection.lost) return;
    if (items.value.some((item) => item.status === "active")) return;
    const next = items.value.find(
      (item) => item.status === "queued" && item.held === null,
    );
    if (next) void start(next.key);
  }

  async function start(key: number) {
    const item = find(key);
    if (!item) return;
    Object.assign(item, {
      status: "active",
      // Un dépôt repris ou relancé garde ce qui est déjà sur le serveur.
      transferred: item.drop ? item.transferred : 0,
      rate: null,
      error: null,
      startedAt: Date.now(),
      finishedAt: null,
      transferId: null,
      cancelRequested: false,
    });
    samples = [];
    if (item.drop) {
      await startDrop(key, item.drop);
      return;
    }
    const onProgress = (event: Progress) => handle(key, event);
    try {
      const id =
        item.direction === "upload"
          ? await api.upload(
              item.localPath,
              item.remotePath,
              item.overwrite,
              onProgress,
            )
          : await api.download(item.remotePath, item.localPath, onProgress);
      const current = find(key);
      if (current?.status !== "active") return;
      current.transferId = id;
      if (current.cancelRequested) await api.cancelTransfer(id);
    } catch (raw) {
      finish(key, "error", toAppError(raw));
    }
  }

  /** Événement du backend (les événements peuvent précéder l'identifiant). */
  function handle(key: number, event: Progress) {
    const item = find(key);
    if (item?.status !== "active") return;
    switch (event.type) {
      case "progress":
        item.transferred = event.transferred;
        item.total = event.total;
        item.rate = measureRate(event.transferred);
        break;
      case "done":
        item.transferred = item.total ?? item.transferred;
        finish(key, "done");
        break;
      case "cancelled":
        finish(key, "cancelled");
        break;
      case "error":
        finish(key, "error", event.error);
        break;
    }
  }

  function measureRate(bytes: number): number | null {
    const at = performance.now();
    samples.push({ at, bytes });
    samples = samples.filter((sample) => at - sample.at <= RATE_WINDOW_MS);
    const first = samples[0];
    const span = (at - first.at) / 1000;
    const rate = span >= 0.5 ? (bytes - first.bytes) / span : null;
    if (rate !== null && rate > 0) lastRate.value = rate;
    return rate;
  }

  // --- Dépôts ------------------------------------------------------------------

  function batchOf(row: DropRow): DropBatch | undefined {
    return batches.value.find((batch) => batch.id === row.batch);
  }

  /** Lignes d'un lot, dans l'ordre du dépôt. */
  function batchItems(id: number): Transfer[] {
    return items.value.filter((item) => item.drop?.batch === id);
  }

  /**
   * Met en file les éléments d'un dépôt analysé (un par ligne). Le plan
   * reste au backend jusqu'au retrait du lot.
   */
  function enqueueDrop(
    plan: DropPlan,
    localPaths: string[],
    policy: ExistingPolicy,
  ) {
    const id = nextBatch++;
    batches.value.push({
      id,
      scanId: plan.scanId,
      localPaths,
      target: plan.target,
      policy,
      files: plan.files,
      bytes: plan.bytes,
      suspendedAt: null,
    });
    for (const item of plan.items) {
      const localPath =
        localPaths.find((path) => path.split(/[\\/]/).pop() === item.name) ??
        item.name;
      enqueue({
        direction: "upload",
        name: item.name,
        localPath,
        remotePath: `${plan.target === "/" ? "" : plan.target}/${item.name}`,
        overwrite: false,
        drop: {
          batch: id,
          item: item.name,
          kind: item.kind,
          only: null,
          confirmed: [],
          filesTotal: item.files,
          groups: [],
          base: { bytes: 0, groups: [] },
          failures: [],
          sent: 0,
          skipped: 0,
        },
      });
      const added = items.value[items.value.length - 1];
      added.total = item.bytes;
    }
  }

  /** Analyse à nouveau un lot dont le plan a été oublié (perte de liaison). */
  function rescan(batch: DropBatch): Promise<DropPlan> {
    return new Promise((resolve, reject) => {
      dropApi
        .dropScan(batch.localPaths, batch.target, (event) => {
          if (event.type === "done") resolve(event.plan);
          else if (event.type === "error") reject(event.error);
          else if (event.type === "cancelled") reject({ kind: "Cancelled" });
        })
        .catch((raw) => reject(toAppError(raw)));
    });
  }

  async function startDrop(key: number, row: DropRow) {
    const batch = batchOf(row);
    try {
      if (!batch) throw toAppError("lot de dépôt introuvable");
      let scanId = batch.scanId;
      if (scanId === null) {
        const plan = await rescan(batch);
        scanId = plan.scanId;
        batch.scanId = scanId;
        // Plus rien à envoyer pour cet élément (devenu refusé entre-temps).
        if (!plan.items.some((item) => item.name === row.item)) {
          finishDrop(key, "done");
          return;
        }
      }
      row.base = { bytes: find(key)?.transferred ?? 0, groups: row.groups };
      const id = await dropApi.dropSend(
        scanId,
        row.item,
        batch.policy,
        row.only,
        [...row.confirmed],
        (event) => handleDrop(key, event),
      );
      const current = find(key);
      if (current?.status !== "active") return;
      current.transferId = id;
      if (current.cancelRequested) await api.cancelTransfer(id);
    } catch (raw) {
      finishDrop(key, "error", toAppError(raw));
    }
  }

  function handleDrop(key: number, event: DropProgress) {
    const item = find(key);
    const row = item?.drop;
    if (!item || !row || item.status !== "active") return;
    switch (event.type) {
      case "progress":
        row.groups = mergeGroups(row.base.groups, event.groups);
        row.confirmed.push(...event.confirmed);
        item.transferred = row.base.bytes + event.bytesDone;
        item.total = row.base.bytes + event.bytesTotal;
        item.rate = measureRate(event.bytesDone);
        break;
      case "done":
        row.sent += event.sent;
        row.skipped += event.skipped;
        row.failures = event.failures;
        finishDrop(key, "done");
        break;
      case "cancelled":
        row.sent += event.sent;
        row.failures = event.failures;
        finishDrop(key, "cancelled");
        break;
      case "error":
        row.sent += event.sent;
        row.failures = event.failures;
        finishDrop(key, "error", event.error);
        break;
    }
  }

  /** Ajoute l'avancement d'un envoi à celui des envois précédents. */
  function mergeGroups(base: DropGroup[], run: DropGroup[]): DropGroup[] {
    return run.map((group) => {
      const before = base.find((candidate) => candidate.name === group.name);
      return before
        ? { ...group, done: before.done + group.done, total: before.total }
        : group;
    });
  }

  function finishDrop(
    key: number,
    status: "done" | "cancelled" | "error",
    error: AppError | null = null,
  ) {
    const item = find(key);
    const row = item?.drop;
    if (!item || !row || item.status !== "active") return;
    Object.assign(item, {
      status,
      error,
      rate: null,
      finishedAt: Date.now(),
      transferId: null,
    });
    if (error?.kind === "LinkLost") {
      holdQueue("loss");
      return;
    }
    const batch = batchOf(row);
    if (batch) files.refreshIfShowing(batch.target);
    if (batch && !batchItems(batch.id).some(isPending)) notifyBatch(batch);
    if (isTransportError(error)) holdQueue("network");
    else pump();
  }

  function isPending(item: Transfer): boolean {
    return item.status === "queued" || item.status === "active";
  }

  /** Fin d'un lot : une notification pour tout le dépôt. */
  function notifyBatch(batch: DropBatch) {
    const rows = batchItems(batch.id);
    if (rows.every((item) => item.status === "cancelled")) return;
    const sent = rows.reduce(
      (sum, item) => sum + (item.drop?.confirmed.length ?? 0),
      0,
    );
    const failed = rows.reduce(
      (sum, item) => sum + (item.drop?.failures.length ?? 0),
      0,
    );
    const error = rows.find((item) => item.error)?.error ?? null;
    if (failed === 0 && error === null) {
      notify({
        tone: "success",
        title: "Dépôt terminé",
        detail: `${filesText(sent)} · ${batch.target}`,
      });
    } else {
      notify({
        tone: "error",
        title: failed > 0 ? "Dépôt partiel" : "Dépôt interrompu",
        detail: `${filesText(sent)} envoyés · ${failed} ${failed === 1 ? "échec" : "échecs"}`,
        message: error ? errorMessage(error) : undefined,
      });
    }
  }

  /** « Annuler le dépôt » : l'élément en cours s'arrête, les suivants aussi. */
  async function cancelBatch(id: number) {
    const rows = batchItems(id);
    for (const item of rows) {
      if (item.status === "queued") {
        Object.assign(item, {
          status: "cancelled",
          held: null,
          finishedAt: Date.now(),
        });
      }
    }
    const active = rows.find((item) => item.status === "active");
    if (active) await cancel(active.key);
    pump();
  }

  /** « Relancer les échecs » : seuls les fichiers en échec repartent. */
  function retryFailures(id: number) {
    if (connection.lost) return;
    for (const item of batchItems(id)) {
      const row = item.drop;
      if (!row || row.failures.length === 0 || isPending(item)) continue;
      Object.assign(item, {
        status: "queued",
        rate: null,
        error: null,
        finishedAt: null,
        held: null,
      });
      Object.assign(row, {
        only: row.failures.map((failure) => failure.path),
        failures: [],
      });
    }
    pump();
  }

  /** Retire un lot terminé et oublie son plan. */
  function removeBatch(id: number) {
    const rows = batchItems(id);
    if (rows.some(isPending)) return;
    items.value = items.value.filter((item) => item.drop?.batch !== id);
    forgetBatch(id);
  }

  function forgetBatch(id: number) {
    const batch = batches.value.find((candidate) => candidate.id === id);
    if (!batch) return;
    batches.value = batches.value.filter((candidate) => candidate.id !== id);
    if (batch.scanId !== null)
      void dropApi.dropForget(batch.scanId).catch(() => undefined);
  }

  function finish(
    key: number,
    status: "done" | "cancelled" | "error",
    error: AppError | null = null,
  ) {
    const item = find(key);
    if (item?.status !== "active") return;
    Object.assign(item, {
      status,
      error,
      finishedAt: Date.now(),
      transferId: null,
    });
    // Coupé par un LOS : le bandeau le signale, la file attend.
    if (error?.kind === "LinkLost") {
      holdQueue("loss");
      return;
    }
    if (item.direction === "upload" && status !== "cancelled") {
      // Envoi terminé, ou temporaire éventuel à faire apparaître.
      files.refreshIfShowing(parentPath(item.remotePath) ?? "/");
    }
    if (status === "done") {
      notify({
        tone: "success",
        title: item.direction === "upload" ? "Envoyé" : "Téléchargé",
        detail: item.name,
        action:
          item.direction === "download"
            ? { label: "Afficher", run: () => void reveal(item.key) }
            : undefined,
      });
    } else if (status === "error" && error) {
      notify({
        tone: "error",
        title:
          item.direction === "upload"
            ? "Envoi interrompu"
            : "Téléchargement interrompu",
        detail: item.name,
        message: errorMessage(error),
      });
    }
    // Pas d'enchaînement en cascade sur une liaison qui ne répond plus ; une
    // erreur propre au fichier (cible existante, accès refusé…) laisse la
    // file continuer.
    if (isTransportError(error)) holdQueue("network");
    else pump();
  }

  /** Annule le transfert actif ; rend la main une fois le nettoyage fait. */
  async function cancel(key: number) {
    const item = find(key);
    if (item?.status !== "active") return;
    item.cancelRequested = true;
    if (item.transferId !== null) await api.cancelTransfer(item.transferId);
  }

  /** Retire un transfert qui n'est pas actif. */
  function remove(key: number) {
    const index = items.value.findIndex((item) => item.key === key);
    if (index < 0 || items.value[index].status === "active") return;
    const [removed] = items.value.splice(index, 1);
    const batch = removed.drop?.batch;
    if (batch !== undefined && batchItems(batch).length === 0) {
      forgetBatch(batch);
    }
  }

  /** Remet en attente un transfert annulé ou en erreur. */
  function retry(key: number, overwrite?: boolean) {
    if (connection.lost) return;
    const item = find(key);
    if (!item || (item.status !== "cancelled" && item.status !== "error")) {
      return;
    }
    Object.assign(item, {
      status: "queued",
      transferred: 0,
      total: null,
      rate: null,
      error: null,
      finishedAt: null,
      overwrite: overwrite ?? item.overwrite,
      held: null,
    });
    pump();
  }

  /**
   * « Reprendre la file » : les transferts retenus repartent. Un écrasement
   * confirmé avant la coupure ne vaut plus : la cible a pu changer, une cible
   * existante est refusée et « Réessayer » redemande le GO / NO GO.
   */
  function resumeQueue() {
    if (connection.lost) return;
    for (const item of items.value) {
      if (item.held === null) continue;
      item.held = null;
      if (item.direction === "upload") item.overwrite = false;
      // Dépôt : les existants ne sont plus écrasés sans un nouveau GO.
      const batch = item.drop ? batchOf(item.drop) : undefined;
      if (batch) {
        batch.policy = "skip";
        batch.suspendedAt = null;
      }
    }
    pump();
  }

  /** Ouvre le dossier local d'un fichier téléchargé. */
  async function reveal(key: number) {
    const item = find(key);
    if (!item) return;
    try {
      await revealLocalFile(item.localPath);
    } catch (raw) {
      notify({
        tone: "error",
        title: "Affichage impossible",
        detail: item.localPath,
        message: errorMessage(toAppError(raw)),
      });
    }
  }

  /**
   * LOS : le transfert actif échoue (le backend l'a arrêté, son temporaire
   * distant reste en résidu) ; un échec réseau survenu après le dernier
   * échange avec le serveur est rattaché à la perte. Un transfert qui n'avait
   * encore rien transféré n'a pas échoué : il est remis en attente, comme
   * ceux qui y étaient déjà, tous retenus.
   */
  function freeze() {
    const lastReceivedAt = connection.loss?.lastReceivedAt ?? null;
    const cutAfterLastExchange = (item: Transfer) =>
      item.status === "error" &&
      item.error?.kind === "Network" &&
      lastReceivedAt !== null &&
      item.finishedAt !== null &&
      item.finishedAt >= lastReceivedAt;

    // Dépôts : plans oubliés par le backend, lots suspendus. L'élément en
    // cours garde son avancement et repartira de ses fichiers non confirmés.
    for (const batch of batches.value) {
      batch.scanId = null;
      if (batchItems(batch.id).some(isPending)) {
        batch.suspendedAt = connection.loss?.since ?? Date.now();
      }
    }
    for (const item of items.value) {
      if (item.drop) {
        if (item.status === "active") {
          Object.assign(item, {
            status: "queued",
            rate: null,
            transferId: null,
          });
        }
        continue;
      }
      const cut = item.status === "active" || cutAfterLastExchange(item);
      if (cut && item.transferred === 0) {
        Object.assign(item, {
          status: "queued",
          total: null,
          rate: null,
          error: null,
          startedAt: null,
          finishedAt: null,
          transferId: null,
        });
      } else if (cut) {
        Object.assign(item, {
          status: "error",
          error: { kind: "LinkLost" },
          rate: null,
          finishedAt: item.finishedAt ?? Date.now(),
          transferId: null,
        });
      }
    }
    holdQueue("loss");
  }

  connection.on("lost", freeze);
  // Fin de session : le backend a annulé les transferts, la file est vidée.
  connection.on("ended", () => {
    items.value = [];
    batches.value = [];
  });

  return {
    items,
    batches,
    counts,
    held,
    lastRate,
    batchItems,
    enqueueDrop,
    cancelBatch,
    retryFailures,
    removeBatch,
    enqueue,
    cancel,
    remove,
    retry,
    resumeQueue,
    reveal,
  };
});
