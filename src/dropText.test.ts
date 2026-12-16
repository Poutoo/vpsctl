import { describe, expect, it } from "vitest";
import type { DropPlan } from "./bindings/DropPlan";
import {
  baseName,
  count,
  deniedText,
  estimate,
  failureText,
  groupName,
  ignoredTitle,
  itemDetail,
  largeWarning,
  mergeText,
  planTitle,
  policyText,
  refusedWhy,
  sendLabel,
  shortPath,
} from "./dropText";

/** Espaces insécables du français ramenées à des espaces simples. */
const plain = (text: string | null) => text?.replace(/\s/g, " ") ?? null;

function plan(overrides: Partial<DropPlan> = {}): DropPlan {
  return {
    scanId: "s1",
    target: "/home/deploy/app",
    dropped: 3,
    items: [],
    files: 1844,
    dirs: 12,
    bytes: 414_600_000,
    ignored: [],
    refused: [],
    existing: [],
    freeBytes: null,
    large: false,
    ssh: false,
    ...overrides,
  };
}

const stamp = { size: 4200, modified: 1_760_000_000_000 };
const existing = (n: number) =>
  Array.from({ length: n }, (_, i) => ({
    path: `css/${i}.css`,
    local: stamp,
    remote: stamp,
  }));

describe("textes du dépôt", () => {
  it("sépare les milliers et nomme les chemins", () => {
    expect(plain(count(1844))).toBe("1 844");
    expect(baseName("/home/deploy/app")).toBe("app");
    expect(baseName("/")).toBe("/");
    expect(shortPath("/home/deploy/app", "/home/deploy")).toBe("~/app");
    expect(shortPath("/home/deployer", "/home/deploy")).toBe("/home/deployer");
  });

  it("explique un refus au survol", () => {
    const target = {
      path: "/srv/releases",
      writable: false,
      owner: { uid: 0, gid: 0, user: "root", group: "root" },
      permissions: "drwxr-xr-x",
      ssh: false,
    };
    expect(deniedText(target, "deploy")).toBe(
      "Propriétaire root:root, droits drwxr-xr-x. L'utilisateur deploy ne peut pas y écrire.",
    );
  });

  it("titre la synthèse selon la destination", () => {
    expect(planTitle(plan(), "/home/deploy")).toBe(
      "Déposer 3 éléments sur le serveur",
    );
    expect(
      planTitle(
        plan({ dropped: 1, target: "/home/deploy/.ssh" }),
        "/home/deploy",
      ),
    ).toBe("Déposer 1 élément dans ~/.ssh");
  });

  it("décrit les éléments et la fusion", () => {
    const dir = {
      name: "urbanflow-assets",
      kind: "dir" as const,
      files: 1842,
      dirs: 1,
      bytes: 1,
      merge: true,
    };
    expect(plain(itemDetail(dir))).toBe("1 842 fichiers · 1 sous-dossier");
    expect(itemDetail({ ...dir, kind: "file" })).toBe("fichier");
    expect(mergeText([dir])).toBe(
      "urbanflow-assets existe déjà sur le serveur : les contenus seront fusionnés.",
    );
    expect(mergeText([{ ...dir, merge: false }])).toBeNull();
  });

  it("nomme les ignorés et les refusés", () => {
    expect(
      ignoredTitle({ reason: "symlink", count: 1, example: "current" }),
    ).toBe("1 lien symbolique");
    expect(
      ignoredTitle({ reason: "unreadable", count: 2, example: "cert.p12" }),
    ).toBe("2 éléments illisibles");
    expect(
      refusedWhy({ path: "fonts", dir: true, reason: "typeConflict" }),
    ).toContain("dossier local");
    expect(
      refusedWhy({
        path: "authorized_keys",
        dir: false,
        reason: "authorizedKeys",
      }),
    ).toContain("vérifications de l'éditeur");
  });

  it("compte les fichiers envoyés selon le choix pour les existants", () => {
    const withConflicts = plan({ existing: existing(14) });
    expect(plain(sendLabel(withConflicts, "skip"))).toBe(
      "Envoyer 1 830 fichiers",
    );
    expect(sendLabel(withConflicts, "replace")).toBe("Écraser 14 fichiers…");
    expect(sendLabel(plan(), "replace")).toMatch(/^Envoyer/);
    expect(plain(policyText(withConflicts, "skip"))).toBe(
      "Les 14 fichiers du serveur restent intacts. 1 830 fichiers sont envoyés.",
    );
    const single = plan({ files: 3, existing: existing(1) });
    expect(policyText(single, "skip")).toBe(
      "Le fichier du serveur reste intact. 2 fichiers sont envoyés.",
    );
    expect(policyText(single, "replace")).toBe(
      "Le fichier du serveur est remplacé. Confirmation GO / NO GO.",
    );
  });

  it("estime la durée d'un gros envoi", () => {
    expect(estimate(1_000, 1_000)).toBe("moins d'une minute");
    expect(estimate(540_000, 1_000)).toBe("près de 9 min");
    expect(estimate(4_500_000, 1_000)).toBe("près de 1 h 15");
    const warning = largeWarning(plan({ files: 12_000, large: true }), null);
    expect(plain(warning.title)).toBe(
      "12 000 fichiers, soit plus du double du seuil de 5 000.",
    );
    expect(warning.text).not.toContain("peut durer");
    expect(largeWarning(plan({ large: true }), 1_000_000).text).toContain(
      "peut durer",
    );
  });

  it("explique un échec et nomme un groupe", () => {
    expect(
      failureText({ path: "a", reason: "permissionDenied", message: null }),
    ).toBe("Permission refusée sur le serveur");
    expect(failureText({ path: "a", reason: "other", message: "disque" })).toBe(
      "disque",
    );
    expect(groupName("")).toBe("fichiers à la racine");
    expect(groupName("css")).toBe("css/");
  });
});
