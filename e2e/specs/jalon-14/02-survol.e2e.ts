/**
 * docs/tests-jalon-14.md, section 2 : cible du dépôt au survol (dossier
 * affiché, sous-dossier, refus), et dépôt ignoré hors de l'écran Fichiers ou
 * pendant une perte de liaison. Le geste du système reste manuel.
 */
import { $, browser, expect } from "@wdio/globals";
import {
  APP,
  CALLOUT,
  LISTING,
  NOTES,
  callout,
  calloutUsesDanger,
  cleanLocal,
  fileRow,
  hover,
  leave,
  release,
  releaseAnywhere,
  seedLocal,
  seedRemote,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { TARGET } from "../../support/env.ts";
import { freezeTarget, thawTarget } from "../../support/target.ts";
import {
  button,
  connect,
  dismissToasts,
  goDashboard,
  invokeCalls,
  recordInvokes,
} from "../../support/ui.ts";

async function hasClass(selector: string | ReturnType<typeof $>, name: string) {
  const element = typeof selector === "string" ? $(selector) : selector;
  return ((await element.getAttribute("class")) ?? "")
    .split(/\s+/)
    .includes(name);
}

describe("Jalon 14 · 2. Survol", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
  });

  after(() => cleanLocal());

  afterEach(async () => {
    await leave();
  });

  it.skip(
    "geste réel depuis l'explorateur du système — Manuel : WebDriver ne produit pas le glisser du système",
  );

  it("au-dessus de la liste : cadre autour de la liste, « Déposer dans app »", async () => {
    await openFolder(APP);
    await hover([NOTES], "list");
    const shown = await callout();
    expect(shown.tag).toMatch(/^ZONE DE DÉPÔT$/i);
    expect(shown.title).toBe("Déposer dans app");
    expect(shown.text).toBe("~/app");
    expect(await hasClass(LISTING, "drop-zone")).toBe(true);
  });

  it("au-dessus de data : seule sa ligne s'allume, les autres s'atténuent", async () => {
    await openFolder(APP);
    await hover([NOTES], { row: "data" });
    const shown = await callout();
    expect(shown.tag).toMatch(/SOUS-DOSSIER/i);
    expect(shown.title).toBe("Déposer dans data");
    expect(shown.text).toBe("~/app/data");
    expect(await hasClass(fileRow("data"), "drop-target")).toBe(true);
    expect(await hasClass(fileRow("lien-data"), "drop-dimmed")).toBe(true);
    expect(await hasClass(LISTING, "drop-zone")).toBe(false);
  });

  it("dossier non inscriptible : refus avec propriétaire et droits, relâcher ne fait rien", async () => {
    await openFolder(APP);
    await recordInvokes();
    await hover([NOTES], { row: "releases" });
    await browser.waitUntil(
      async () => /REFUSÉ/i.test(await $(CALLOUT).getText()),
      { timeoutMsg: "refus jamais affiché" },
    );
    const shown = await callout();
    expect(shown.tag).toMatch(/^DÉPÔT REFUSÉ · NON INSCRIPTIBLE$/i);
    expect(shown.title).toBe("releases n'est pas inscriptible.");
    expect(shown.text).toBe(
      `Propriétaire root:root, droits drwxr-xr-x. L'utilisateur ${TARGET.user} ne peut pas y écrire.`,
    );
    expect(await hasClass(fileRow("releases"), "drop-denied")).toBe(true);
    // Aucun rouge : le refus n'est pas un danger.
    expect(await calloutUsesDanger()).toBe(false);

    await release([NOTES], { row: "releases" });
    await browser.pause(500);
    expect(await $('[data-testid="drop-dialog"]').isExisting()).toBe(false);
    expect(
      (await invokeCalls()).filter((c) => c.includes("drop_scan")),
    ).toEqual([]);
  });

  it("au-dessus d'un lien vers un dossier : la cible est le dossier affiché", async () => {
    await openFolder(APP);
    await hover([NOTES], { row: "lien-data" });
    const shown = await callout();
    expect(shown.title).toBe("Déposer dans app");
    expect(await hasClass(LISTING, "drop-zone")).toBe(true);
  });

  it("/ et /home refusés, dossier personnel accepté", async () => {
    for (const dir of ["/", "/home"]) {
      await openFolder(dir);
      await hover([NOTES], "list");
      await browser.waitUntil(
        async () => /REFUSÉ/i.test(await $(CALLOUT).getText()),
        { timeoutMsg: `${dir} : refus jamais affiché` },
      );
      await leave();
    }
    await openFolder(TARGET.home);
    await hover([NOTES], "list");
    expect((await callout()).title).toBe(`Déposer dans ${TARGET.user}`);
  });

  it("sortir de la fenêtre : l'étiquette et le cadre disparaissent", async () => {
    await openFolder(APP);
    await hover([NOTES], "list");
    await $(CALLOUT).waitForDisplayed();
    await leave();
    await $(CALLOUT).waitForDisplayed({ reverse: true });
    expect(await hasClass(LISTING, "drop-zone")).toBe(false);
  });

  it("un autre écran ignore le dépôt", async () => {
    await openFolder(APP);
    await goDashboard();
    await recordInvokes();
    await releaseAnywhere([NOTES]);
    await browser.pause(500);
    expect(await $(CALLOUT).isExisting()).toBe(false);
    expect(await $('[data-testid="drop-dialog"]').isExisting()).toBe(false);
    expect((await invokeCalls()).filter((c) => c.includes("drop_"))).toEqual(
      [],
    );
  });

  it("liaison perdue : aucun dépôt possible", async () => {
    await openFolder(APP);
    freezeTarget();
    try {
      await $("p*=Liaison perdue avec").waitForDisplayed({ timeout: 45_000 });
      await recordInvokes();
      await hover([NOTES], "list");
      await browser.pause(500);
      expect(await $(CALLOUT).isExisting()).toBe(false);
      await release([NOTES], "list");
      await browser.pause(500);
      expect(await $('[data-testid="drop-dialog"]').isExisting()).toBe(false);
      expect(
        (await invokeCalls()).filter((c) => c.includes("drop_scan")),
      ).toEqual([]);
    } finally {
      thawTarget();
    }
    await button("Rétablir la liaison").click();
    await $("p*=Liaison perdue avec").waitForDisplayed({
      reverse: true,
      timeout: 60_000,
    });
    await dismissToasts();
  });
});
