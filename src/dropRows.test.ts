import { describe, expect, it } from "vitest";
import {
  batchView,
  groupText,
  rowDetail,
  rowLabel,
  rowState,
} from "./dropRows";
import type { DropBatch, DropRow, Transfer } from "./stores/transfers";

const plain = (text: string) => text.replace(/\s/g, " ");

const batch: DropBatch = {
  id: 1,
  scanId: "s1",
  localPaths: ["C:\\depot\\assets"],
  target: "/home/deploy/app",
  policy: "skip",
  files: 1842,
  bytes: 400_000_000,
  suspendedAt: null,
};

function row(overrides: Partial<DropRow> = {}): DropRow {
  return {
    batch: 1,
    item: "assets",
    kind: "dir",
    only: null,
    confirmed: [],
    filesTotal: 1842,
    groups: [],
    base: { bytes: 0, groups: [] },
    failures: [],
    sent: 0,
    skipped: 0,
    ...overrides,
  };
}

function item(
  overrides: Partial<Transfer> = {},
  drop: Partial<DropRow> = {},
): Transfer {
  return {
    key: 1,
    direction: "upload",
    name: "assets",
    localPath: "C:\\depot\\assets",
    remotePath: "/home/deploy/app/assets",
    overwrite: false,
    status: "active",
    transferred: 0,
    total: 400_000_000,
    rate: null,
    error: null,
    startedAt: 1,
    finishedAt: null,
    transferId: "d1",
    cancelRequested: false,
    held: null,
    drop: row(drop),
    ...overrides,
  };
}

const confirmed = (n: number) => Array.from({ length: n }, (_, i) => `f${i}`);
const failures = (n: number) =>
  Array.from({ length: n }, (_, i) => ({
    path: `js/locked/${i}.js`,
    reason: "permissionDenied" as const,
    message: null,
  }));

describe("en-tête du lot", () => {
  it("compte les fichiers confirmés pendant l'envoi", () => {
    const view = batchView(batch, [
      item({ transferred: 200_000_000 }, { confirmed: confirmed(874) }),
    ]);
    expect(view.state).toBe("running");
    expect(plain(view.text)).toMatch(
      /^874 sur 1 842 fichiers · .* sur .* · vers \/home\/deploy\/app$/,
    );
  });

  it("signale la file suspendue avec l'heure de la perte", () => {
    const view = batchView({ ...batch, suspendedAt: Date.now() }, [
      item({ status: "queued", held: "loss", transferred: 10 }),
    ]);
    expect(view).toMatchObject({ state: "suspended", tag: "File suspendue" });
    expect(view.text).toMatch(
      /^Liaison perdue à \d\d:\d\d:\d\d\. Rien ne repart seul/,
    );
  });

  it("passe partiel quand des fichiers ont échoué", () => {
    const view = batchView(batch, [
      item(
        { status: "done" },
        { confirmed: confirmed(1836), failures: failures(6) },
      ),
    ]);
    expect(view).toMatchObject({
      state: "partial",
      failures: 6,
      pending: false,
    });
    expect(plain(view.text)).toBe(
      "1 836 sur 1 842 fichiers envoyés et conservés sur le serveur · 6 échecs",
    );
  });

  it("termine sans échec", () => {
    expect(
      batchView(batch, [
        item({ status: "done" }, { confirmed: confirmed(1842) }),
      ]),
    ).toMatchObject({ state: "done", tag: "Terminé" });
  });
});

describe("ligne d'un élément", () => {
  it("donne l'état, le libellé et le détail", () => {
    const partial = item(
      { status: "done" },
      { confirmed: confirmed(1836), failures: failures(6) },
    );
    expect(rowState(partial)).toBe("partial");
    expect(rowLabel(partial)).toBe("Partiel");
    expect(plain(rowDetail(partial))).toBe("1 836 / 1 842 · 6 échecs");

    const suspended = item({ status: "queued", held: "loss", transferred: 5 });
    expect(rowLabel(suspended)).toBe("Suspendu");
    expect(rowLabel(item({ transferred: 100_000_000 }))).toBe("25 %");
    expect(rowLabel(item({ status: "queued" }))).toBe("En attente");
  });

  it("décrit l'avancement d'un sous-dossier", () => {
    const group = { name: "img", done: 612, total: 1164, failed: 0 };
    expect(plain(groupText(group, false))).toBe("612 / 1 164");
    expect(groupText({ ...group, done: 0 }, false)).toBe("en attente");
    expect(plain(groupText({ ...group, failed: 6 }, false))).toBe(
      "612 / 1 164 · 6 échecs",
    );
  });
});
