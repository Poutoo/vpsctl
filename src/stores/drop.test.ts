import { flushPromises } from "@vue/test-utils";
import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../api/drop";
import type { DropPlan } from "../bindings/DropPlan";
import type { DropTarget } from "../bindings/DropTarget";
import type { ScanProgress } from "../bindings/ScanProgress";
import { useConfirm } from "../composables/useConfirm";
import { useNotify } from "../composables/useNotify";
import { lastToast, linked, lossEvent } from "../testUtils";
import { useDropStore } from "./drop";
import { useFilesStore } from "./files";
import { useTransfersStore } from "./transfers";

vi.mock("../api/drop");
vi.mock("../api/files");
vi.mock("../api/connection");

function target(path: string, writable: boolean | null = true): DropTarget {
  return {
    path,
    writable,
    owner: { uid: 0, gid: 0, user: "root", group: "root" },
    permissions: "drwxr-xr-x",
    ssh: false,
  };
}

function plan(overrides: Partial<DropPlan> = {}): DropPlan {
  return {
    scanId: "s1",
    target: "/home/deploy/app",
    dropped: 1,
    items: [
      {
        name: "assets",
        kind: "dir",
        files: 3,
        dirs: 2,
        bytes: 300,
        merge: false,
      },
    ],
    files: 3,
    dirs: 2,
    bytes: 300,
    ignored: [],
    refused: [],
    existing: [],
    freeBytes: null,
    large: false,
    ssh: false,
    ...overrides,
  };
}

/** Rappel de progression de la dernière analyse lancée. */
let scanProgress: (event: ScanProgress) => void;

beforeEach(() => {
  setActivePinia(createPinia());
  useNotify().items.splice(0);
  vi.mocked(api.dropTarget).mockImplementation(async (path) =>
    target(path, path !== "/home/deploy/app/locked"),
  );
  vi.mocked(api.dropScan).mockImplementation(
    async (_paths, _dir, onProgress) => {
      scanProgress = onProgress;
      return "s1";
    },
  );
  vi.mocked(api.dropScanCancel).mockResolvedValue();
  vi.mocked(api.dropForget).mockResolvedValue();
  vi.mocked(api.dropSend).mockResolvedValue("t1");
  linked();
  useFilesStore().loadedPath = "/home/deploy/app";
});

describe("survol", () => {
  it("vise le dossier affiché ou un sous-dossier, examiné une seule fois", async () => {
    const drop = useDropStore();
    drop.over(null, 10, 20);
    await flushPromises();
    expect(drop.hover).toMatchObject({
      zone: "list",
      path: "/home/deploy/app",
      target: { writable: true },
    });

    drop.over("/home/deploy/app/data", 10, 40);
    drop.over("/home/deploy/app/data", 12, 42);
    await flushPromises();
    drop.over("/home/deploy/app/data", 14, 44);
    expect(drop.hover).toMatchObject({ zone: "row", x: 14, y: 44 });
    expect(api.dropTarget).toHaveBeenCalledTimes(2);

    drop.leave();
    expect(drop.hover).toBeNull();
  });

  it("refuse un dossier non inscriptible, même au relâcher", async () => {
    const drop = useDropStore();
    drop.over("/home/deploy/app/locked", 0, 0);
    await flushPromises();
    expect(drop.denied(drop.hover?.target ?? null)).toBe(true);

    await drop.drop(["C:\\depot\\notes.md"], "/home/deploy/app/locked");
    expect(api.dropScan).not.toHaveBeenCalled();
    expect(drop.dialog).toBeNull();
  });

  it("n'accepte rien pendant une perte de liaison", async () => {
    const drop = useDropStore();
    const connection = linked();
    connection.linkLost(lossEvent());
    drop.over(null, 0, 0);
    expect(drop.hover).toBeNull();
    await drop.drop(["C:\\depot\\notes.md"], null);
    expect(api.dropScan).not.toHaveBeenCalled();
  });
});

describe("analyse et synthèse", () => {
  it("suit les phases puis ouvre la synthèse", async () => {
    const drop = useDropStore();
    await drop.drop(["C:\\depot\\assets"], null);
    expect(api.dropScan).toHaveBeenCalledWith(
      ["C:\\depot\\assets"],
      "/home/deploy/app",
      expect.any(Function),
    );
    expect(drop.dialog).toMatchObject({ phase: "scan", scanId: "s1" });

    scanProgress({ type: "local", found: 12, ignored: 1 });
    expect(drop.dialog).toMatchObject({ step: "local", found: 12, ignored: 1 });
    scanProgress({ type: "remote", checked: 2, total: 3 });
    expect(drop.dialog).toMatchObject({ step: "remote", checked: 2 });
    scanProgress({ type: "done", plan: plan() });
    expect(drop.dialog).toMatchObject({ phase: "summary", policy: "skip" });
    expect(drop.ready).toBe(true);
  });

  it("annule l'analyse et oublie le plan", async () => {
    const drop = useDropStore();
    await drop.drop(["C:\\depot\\assets"], null);
    drop.close();
    expect(drop.dialog).toBeNull();
    expect(api.dropScanCancel).toHaveBeenCalledWith("s1");
    expect(api.dropForget).toHaveBeenCalledWith("s1");
  });

  it("signale un refus de l'analyse", async () => {
    const drop = useDropStore();
    await drop.drop(["C:\\depot\\monorepo"], null);
    scanProgress({
      type: "error",
      error: { kind: "InvalidInput", message: "Plus de 100 000 éléments" },
    });
    expect(drop.dialog).toBeNull();
    expect(lastToast()).toMatchObject({
      tone: "error",
      title: "Analyse du dépôt impossible",
    });
  });

  it("exige les cases des avertissements", async () => {
    const drop = useDropStore();
    await drop.drop(["C:\\depot\\monorepo"], null);
    scanProgress({ type: "done", plan: plan({ large: true, ssh: true }) });
    expect(drop.ready).toBe(false);
    drop.dialog!.largeAck = true;
    expect(drop.ready).toBe(false);
    drop.dialog!.sshAck = true;
    expect(drop.ready).toBe(true);
  });

  it("met le lot en file, et demande un GO avant d'écraser", async () => {
    const drop = useDropStore();
    const transfers = useTransfersStore();
    const { state, settle } = useConfirm();
    await drop.drop(["C:\\depot\\assets"], null);
    const stamp = { size: 1, modified: null };
    scanProgress({
      type: "done",
      plan: plan({
        existing: [{ path: "assets/a.css", local: stamp, remote: stamp }],
      }),
    });
    drop.dialog!.policy = "replace";

    const sending = drop.send();
    await flushPromises();
    expect(state).toMatchObject({
      open: true,
      title: "Remplacer 1 fichier sur le serveur ?",
      danger: true,
    });
    settle(false);
    await sending;
    expect(drop.dialog).toMatchObject({ phase: "summary", policy: "replace" });
    expect(transfers.items).toHaveLength(0);

    const again = drop.send();
    await flushPromises();
    settle(true);
    await again;
    expect(drop.dialog).toBeNull();
    expect(transfers.batches).toMatchObject([
      { scanId: "s1", policy: "replace", target: "/home/deploy/app" },
    ]);
    expect(transfers.items[0]).toMatchObject({
      name: "assets",
      localPath: "C:\\depot\\assets",
      remotePath: "/home/deploy/app/assets",
    });
  });
});
