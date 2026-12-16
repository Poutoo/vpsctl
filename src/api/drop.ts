import { Channel } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { DropProgress } from "../bindings/DropProgress";
import type { DropTarget } from "../bindings/DropTarget";
import type { ExistingPolicy } from "../bindings/ExistingPolicy";
import type { ScanProgress } from "../bindings/ScanProgress";
import { call } from "./invoke";

// Dépôt de fichiers et de dossiers du poste (docs/04-contrat-commandes.md,
// « Dépôt de fichiers et de dossiers »).

/** Dossier visé : inscriptible ou non, propriétaire, droits, sous ~/.ssh. */
export function dropTarget(path: string): Promise<DropTarget> {
  return call("drop_target", { path });
}

/**
 * Lance l'analyse d'un dépôt (lecture seule). Renvoie son identifiant ;
 * l'avancement et le plan arrivent par `onProgress`.
 */
export function dropScan(
  localPaths: string[],
  remoteDir: string,
  onProgress: (event: ScanProgress) => void,
): Promise<string> {
  const channel = new Channel<ScanProgress>();
  channel.onmessage = onProgress;
  return call("drop_scan", { localPaths, remoteDir, onProgress: channel });
}

/** Arrête une analyse en cours ; elle émet `cancelled`. */
export function dropScanCancel(scanId: string): Promise<void> {
  return call("drop_scan_cancel", { scanId });
}

/**
 * Lance l'envoi d'un élément d'un dépôt analysé. `only` : chemins à envoyer
 * (relance des échecs) ; `exclude` : chemins déjà confirmés (reprise).
 * Renvoie l'identifiant du transfert, annulable par `cancelTransfer`.
 */
export function dropSend(
  scanId: string,
  item: string,
  existing: ExistingPolicy,
  only: string[] | null,
  exclude: string[],
  onProgress: (event: DropProgress) => void,
): Promise<string> {
  const channel = new Channel<DropProgress>();
  channel.onmessage = onProgress;
  return call("drop_send", {
    scanId,
    item,
    existing,
    only,
    exclude,
    onProgress: channel,
  });
}

/** Oublie le plan d'une analyse. */
export function dropForget(scanId: string): Promise<void> {
  return call("drop_forget", { scanId });
}

/** Glisser depuis le système, en pixels CSS relatifs à la page. */
export type DragEvent =
  | { type: "enter"; paths: string[]; x: number; y: number }
  | { type: "over"; x: number; y: number }
  | { type: "drop"; paths: string[]; x: number; y: number }
  | { type: "leave" };

/** Suit les glisser-déposer de fichiers du système sur la fenêtre. */
export function onDragDrop(
  handler: (event: DragEvent) => void,
): Promise<() => void> {
  return getCurrentWebview().onDragDropEvent(({ payload }) => {
    if (payload.type === "leave") {
      handler({ type: "leave" });
      return;
    }
    const scale = window.devicePixelRatio || 1;
    const x = payload.position.x / scale;
    const y = payload.position.y / scale;
    handler(
      payload.type === "over"
        ? { type: "over", x, y }
        : { type: payload.type, paths: payload.paths, x, y },
    );
  });
}
