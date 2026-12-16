/**
 * docs/tests-jalon-14.md, section 4 : synthèse d'un dossier absent du
 * serveur ; éléments ignorés ; Annuler n'envoie rien.
 */
import { $, expect } from "@wdio/globals";
import {
  APP,
  ASSETS,
  ASSETS_TOTAL,
  DROP_DIALOG,
  cleanLocal,
  closeDialog,
  dropAndSummarize,
  seedLocal,
  seedRemote,
  sendButton,
  summaryTitle,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { sh } from "../../support/target.ts";
import { connect, textOf } from "../../support/ui.ts";

const plain = (text: string) => text.replace(/\s/g, " ");

describe("Jalon 14 · 4. Synthèse sans conflit", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
  });

  after(() => cleanLocal());

  it("dossier absent : titre, destination, nombres et ligne de l'élément", async () => {
    await openFolder(APP);
    await dropAndSummarize([ASSETS], "list");
    expect(await summaryTitle()).toBe("Déposer 1 élément sur le serveur");
    expect(await textOf(`${DROP_DIALOG} .dest`)).toBe(APP);
    expect(plain(await textOf('[data-testid="drop-files"]'))).toBe(
      String(ASSETS_TOTAL),
    );
    // urbanflow-assets, css, js, js/locked, img, fonts, vendor, vide, private.
    expect(await textOf('[data-testid="drop-dirs"]')).toBe("9");
    const item = plain(await textOf('[data-testid="drop-item"]'));
    expect(item).toContain("urbanflow-assets");
    expect(item).toContain(`${ASSETS_TOTAL} fichiers · 8 sous-dossiers`);
    expect(await $('[data-testid="drop-merge"]').isExisting()).toBe(false);
    expect(await $('[data-testid="drop-conflicts"]').isExisting()).toBe(false);
  });

  it("ignorés : un lien et un illisible, avec un exemple chacun", async () => {
    const symlink = await textOf(
      '[data-testid="drop-ignored"] [data-reason="symlink"]',
    );
    expect(symlink).toMatch(/^1 lien symbolique · jamais suivi/);
    expect(symlink).toContain("ex. urbanflow-assets/current");
    const unreadable = await textOf(
      '[data-testid="drop-ignored"] [data-reason="unreadable"]',
    );
    expect(unreadable).toMatch(/^1 élément illisible/);
    expect(unreadable).toContain("ex. urbanflow-assets/private/cert.p12");
  });

  it("« Envoyer N fichiers », et Annuler ferme sans rien envoyer", async () => {
    const send = await sendButton();
    expect(plain(await send.getText())).toBe(
      `Envoyer ${ASSETS_TOTAL} fichiers`,
    );
    expect(await send.isEnabled()).toBe(true);
    await closeDialog();
    expect(sh(`ls ${APP}`).split("\n")).not.toContain("urbanflow-assets");
    expect(await $('[data-testid="drop-batch"]').isExisting()).toBe(false);
  });
});
