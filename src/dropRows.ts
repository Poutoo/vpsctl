/**
 * États affichés d'un dépôt dans le panneau des transferts (Planche VIII) :
 * en-tête de lot et lignes des éléments. Fonctions pures.
 */
import type { DropGroup } from "./bindings/DropGroup";
import { count, files as filesText, groupName } from "./dropText";
import { formatBytes } from "./format";
import type { DropBatch, Transfer } from "./stores/transfers";

export type BatchState =
  "running" | "suspended" | "partial" | "done" | "cancelled" | "failed";

export interface BatchView {
  state: BatchState;
  tag: string;
  text: string;
  failures: number;
  pending: boolean;
}

function isPending(item: Transfer): boolean {
  return item.status === "queued" || item.status === "active";
}

/** Horloge « 14:41:52 ». */
function clock(millis: number): string {
  return new Date(millis).toLocaleTimeString("fr-FR", { hour12: false });
}

export function batchView(batch: DropBatch, rows: Transfer[]): BatchView {
  const failures = rows.reduce(
    (sum, item) => sum + (item.drop?.failures.length ?? 0),
    0,
  );
  const sent = rows.reduce(
    (sum, item) => sum + (item.drop?.confirmed.length ?? 0),
    0,
  );
  const pending = rows.some(isPending);
  const failedText = `${count(failures)} ${failures === 1 ? "échec" : "échecs"}`;
  if (pending && batch.suspendedAt !== null) {
    return {
      state: "suspended",
      tag: "File suspendue",
      text: `Liaison perdue à ${clock(batch.suspendedAt)}. Rien ne repart seul, même au retour de la liaison.`,
      failures,
      pending,
    };
  }
  if (pending) {
    const bytesDone = rows.reduce((sum, item) => sum + item.transferred, 0);
    return {
      state: "running",
      tag: "En cours",
      text: `${count(Math.min(sent, batch.files))} sur ${filesText(batch.files)} · ${formatBytes(Math.min(bytesDone, batch.bytes))} sur ${formatBytes(batch.bytes)} · vers ${batch.target}`,
      failures,
      pending,
    };
  }
  const kept = `${count(sent)} sur ${filesText(batch.files)} envoyés et conservés sur le serveur`;
  if (failures > 0) {
    return {
      state: "partial",
      tag: "Partiel",
      text: `${kept} · ${failedText}`,
      failures,
      pending,
    };
  }
  if (rows.every((item) => item.status === "cancelled")) {
    return { state: "cancelled", tag: "Annulé", text: kept, failures, pending };
  }
  if (
    rows.some((item) => item.status === "error" || item.status === "cancelled")
  ) {
    return {
      state: "failed",
      tag: "Interrompu",
      text: kept,
      failures,
      pending,
    };
  }
  return {
    state: "done",
    tag: "Terminé",
    text: `${filesText(sent)} · vers ${batch.target}`,
    failures,
    pending,
  };
}

export type RowState =
  | "queued"
  | "suspended"
  | "active"
  | "partial"
  | "done"
  | "cancelled"
  | "error";

/** État d'une ligne de dépôt. */
export function rowState(item: Transfer): RowState {
  const row = item.drop;
  if (item.status === "queued") {
    return item.held === "loss" && item.transferred > 0
      ? "suspended"
      : "queued";
  }
  if (item.status === "done" && row && row.failures.length > 0) {
    return "partial";
  }
  return item.status;
}

export function rowLabel(item: Transfer): string {
  switch (rowState(item)) {
    case "queued":
      return "En attente";
    case "suspended":
      return "Suspendu";
    case "active":
      return `${percent(item)} %`;
    case "partial":
      return "Partiel";
    case "done":
      return "Envoyé";
    case "cancelled":
      return "Annulé";
    case "error":
      return "Interrompu";
  }
}

function percent(item: Transfer): number {
  return item.total ? Math.floor((item.transferred / item.total) * 100) : 0;
}

export function rowDetail(item: Transfer): string {
  const row = item.drop;
  const bytes = `${formatBytes(item.transferred, true)} / ${formatBytes(item.total ?? 0, true)}`;
  switch (rowState(item)) {
    case "active":
      return item.rate !== null && item.rate > 0
        ? `${bytes} · ${formatBytes(item.rate, true)}/s`
        : bytes;
    case "suspended":
      return `${bytes} · ${percent(item)} %`;
    case "partial": {
      const failures = row?.failures.length ?? 0;
      return `${count(row?.confirmed.length ?? 0)} / ${count(row?.filesTotal ?? 0)} · ${failures} ${failures === 1 ? "échec" : "échecs"}`;
    }
    case "done":
      return row && row.skipped > 0
        ? `${formatBytes(item.total ?? 0)} · ${count(row.skipped)} déjà présents`
        : formatBytes(item.total ?? 0);
    case "cancelled":
    case "error":
      return `${filesText(row?.confirmed.length ?? 0)} envoyés et conservés`;
    case "queued":
      return "—";
  }
}

/** Trajet de la ligne : « LOCAL → app/ · 1 842 fichiers ». */
export function rowRoute(item: Transfer, target: string): string {
  const folder = target.split("/").filter(Boolean).pop() ?? "/";
  return `Local → ${folder}/ · ${filesText(item.drop?.filesTotal ?? 0)}`;
}

/** Avancement d'un sous-dossier. */
export function groupText(group: DropGroup, suspended: boolean): string {
  if (group.failed > 0) {
    return `${count(group.done)} / ${count(group.total)} · ${group.failed} ${group.failed === 1 ? "échec" : "échecs"}`;
  }
  if (group.done === 0) return "en attente";
  const base = `${count(group.done)} / ${count(group.total)}`;
  return suspended && group.done < group.total ? `${base} · suspendu` : base;
}

export { groupName };
