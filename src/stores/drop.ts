import { computed, reactive, ref } from "vue";
import { defineStore } from "pinia";
import * as api from "../api/drop";
import { errorMessage, toAppError } from "../api/errors";
import type { DropPlan } from "../bindings/DropPlan";
import type { DropTarget } from "../bindings/DropTarget";
import type { ExistingPolicy } from "../bindings/ExistingPolicy";
import { useConfirm } from "../composables/useConfirm";
import { useNotify } from "../composables/useNotify";
import { count, files as filesText, ignoredTitle } from "../dropText";
import { useConnectionStore } from "./connection";
import { useFilesStore } from "./files";
import { useTransfersStore } from "./transfers";

/** Cible survolée : le dossier affiché (`list`) ou un sous-dossier (`row`). */
export interface DropHover {
  zone: "list" | "row";
  path: string;
  /** `null` tant que le dossier n'est pas examiné. */
  target: DropTarget | null;
  /** Position du pointeur, en pixels de la page. */
  x: number;
  y: number;
}

/** Fenêtre du dépôt : analyse, puis synthèse. */
export interface DropDialog {
  phase: "scan" | "summary";
  scanId: string | null;
  localPaths: string[];
  target: string;
  /** Avancement de l'analyse. */
  step: "local" | "remote";
  found: number;
  ignored: number;
  checked: number;
  total: number;
  plan: DropPlan | null;
  policy: ExistingPolicy;
  largeAck: boolean;
  sshAck: boolean;
}

/**
 * Dépôt de fichiers et de dossiers du poste sur l'écran Fichiers : cible
 * survolée (examinée une fois par dossier chargé), analyse, synthèse,
 * GO / NO GO avant d'écraser, puis mise en file d'un lot.
 */
export const useDropStore = defineStore("drop", () => {
  const files = useFilesStore();
  const connection = useConnectionStore();
  const transfers = useTransfersStore();
  const { confirm } = useConfirm();
  const { notify } = useNotify();

  const hover = ref<DropHover | null>(null);
  const dialog = ref<DropDialog | null>(null);
  /** GO / NO GO ouvert : la synthèse s'efface le temps de la réponse. */
  const confirming = ref(false);

  /** Dossiers examinés, valables jusqu'au rechargement du dossier affiché. */
  const targets = reactive(new Map<string, DropTarget>());
  let targetsOf: string | null = null;

  /** Le dépôt est possible : dossier affiché, liaison établie, rien en cours. */
  const accepting = computed(
    () =>
      files.loadedPath !== null &&
      files.error === null &&
      !connection.lost &&
      connection.isConnected &&
      dialog.value === null,
  );

  async function examine(path: string): Promise<DropTarget | null> {
    if (targetsOf !== files.loadedPath) {
      targets.clear();
      targetsOf = files.loadedPath;
    }
    const known = targets.get(path);
    if (known) return known;
    try {
      const target = await api.dropTarget(path);
      targets.set(path, target);
      return target;
    } catch {
      return null;
    }
  }

  /** Le glisser survole `path` (sous-dossier, ou `null` : dossier affiché). */
  function over(row: string | null, x: number, y: number) {
    if (!accepting.value || files.loadedPath === null) {
      hover.value = null;
      return;
    }
    const path = row ?? files.loadedPath;
    const zone = row === null ? "list" : "row";
    if (hover.value?.path === path) {
      Object.assign(hover.value, { x, y });
      return;
    }
    hover.value = { zone, path, target: targets.get(path) ?? null, x, y };
    void examine(path).then((target) => {
      if (hover.value?.path === path) hover.value.target = target;
    });
  }

  function leave() {
    hover.value = null;
  }

  /** Le dossier refuse le dépôt (non inscriptible). */
  function denied(target: DropTarget | null): boolean {
    return target?.writable === false;
  }

  /** Dépôt relâché sur `row` (ou le dossier affiché) : analyse. */
  async function drop(paths: string[], row: string | null) {
    hover.value = null;
    if (!accepting.value || files.loadedPath === null || paths.length === 0) {
      return;
    }
    const path = row ?? files.loadedPath;
    const target = await examine(path);
    if (denied(target)) return;
    await scan(paths, path);
  }

  async function scan(localPaths: string[], target: string) {
    const current: DropDialog = reactive({
      phase: "scan",
      scanId: null,
      localPaths,
      target,
      step: "local",
      found: 0,
      ignored: 0,
      checked: 0,
      total: 0,
      plan: null,
      policy: "skip",
      largeAck: false,
      sshAck: false,
    });
    dialog.value = current;
    try {
      current.scanId = await api.dropScan(localPaths, target, (event) => {
        if (dialog.value !== current) return;
        switch (event.type) {
          case "local":
            Object.assign(current, {
              step: "local",
              found: event.found,
              ignored: event.ignored,
            });
            break;
          case "remote":
            Object.assign(current, {
              step: "remote",
              checked: event.checked,
              total: event.total,
            });
            break;
          case "done":
            Object.assign(current, { phase: "summary", plan: event.plan });
            break;
          case "cancelled":
            dialog.value = null;
            break;
          case "error":
            dialog.value = null;
            notify({
              tone: "error",
              title: "Analyse du dépôt impossible",
              detail: target,
              message: errorMessage(event.error),
            });
            break;
        }
      });
    } catch (raw) {
      if (dialog.value === current) dialog.value = null;
      notify({
        tone: "error",
        title: "Analyse du dépôt impossible",
        detail: target,
        message: errorMessage(toAppError(raw)),
      });
    }
  }

  /** Échap ou « Annuler » : l'analyse s'arrête, le plan est oublié. */
  function close() {
    const current = dialog.value;
    if (!current) return;
    dialog.value = null;
    if (current.scanId === null) return;
    if (current.phase === "scan") void api.dropScanCancel(current.scanId);
    void api.dropForget(current.scanId).catch(() => undefined);
  }

  /** Cases requises cochées. */
  const ready = computed(() => {
    const plan = dialog.value?.plan;
    if (!plan || plan.items.length === 0) return false;
    return (
      (!plan.large || dialog.value?.largeAck === true) &&
      (!plan.ssh || dialog.value?.sshAck === true)
    );
  });

  /** Envoi confirmé : GO / NO GO si des fichiers sont écrasés, puis file. */
  async function send() {
    const current = dialog.value;
    const plan = current?.plan;
    if (!current || !plan || !ready.value) return;
    if (current.policy === "replace" && plan.existing.length > 0) {
      confirming.value = true;
      const go = await confirm(overwriteConfirmation(plan));
      confirming.value = false;
      if (!go || dialog.value !== current) return;
    }
    dialog.value = null;
    transfers.enqueueDrop(plan, current.localPaths, current.policy);
  }

  function overwriteConfirmation(plan: DropPlan) {
    const replaced = plan.existing.length;
    const added = plan.files - replaced;
    const ignored = plan.ignored.reduce((sum, group) => sum + group.count, 0);
    return {
      title: `Remplacer ${filesText(replaced)} sur le serveur ?`,
      kicker: "Confirmation requise",
      aside: "Écrasement",
      subject: plan.target,
      items: [
        {
          tone: "warn" as const,
          label: `${filesText(replaced)} du serveur ${replaced === 1 ? "sera remplacé" : "seront remplacés"} par les versions locales.`,
        },
        {
          tone: "danger" as const,
          label:
            "Le remplacement est définitif : le serveur ne garde aucune copie des anciennes versions.",
        },
        ...(added > 0
          ? [
              {
                tone: "ok" as const,
                label: `${count(added)} ${added === 1 ? "autre fichier est ajouté" : "autres fichiers sont ajoutés"} sans conflit.`,
              },
            ]
          : []),
        ...(ignored > 0
          ? [
              {
                tone: "neutral" as const,
                label: `Les ${plan.ignored.map(ignoredTitle).join(" et ")} ne sont pas envoyés.`,
              },
            ]
          : []),
      ],
      consequences: [],
      confirmLabel: `Remplacer ${filesText(replaced)}`,
      danger: true,
    };
  }

  connection.on("lost", () => {
    hover.value = null;
    dialog.value = null;
  });
  connection.on("ended", () => {
    hover.value = null;
    dialog.value = null;
    targets.clear();
  });

  return {
    hover,
    dialog,
    confirming,
    accepting,
    ready,
    over,
    leave,
    denied,
    drop,
    close,
    send,
  };
});
