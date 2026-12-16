/**
 * docs/tests-jalon-14.md, section 9 : « Annuler le dépôt » arrête l'élément
 * en cours et les suivants ; ce qui est déjà envoyé reste sur le serveur.
 */
import { $, $$, browser, expect } from "@wdio/globals";
import {
  APP,
  MONOREPO,
  MONOREPO_FILES,
  NOTES,
  ROW,
  clearBatches,
  cleanLocal,
  dropAndSummarize,
  remoteFiles,
  remoteTemporaries,
  rowAt,
  seedLocal,
  seedRemote,
  sendButton,
  waitBatchEnd,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { sh } from "../../support/target.ts";
import { connect, dismissToasts, textOf } from "../../support/ui.ts";

describe("Jalon 14 · 9. Annulation", () => {
  let sent = 0;

  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
  });

  after(() => {
    cleanLocal();
    seedRemote();
  });

  it("pendant l'envoi : la ligne passe « Annulé », envoyés conservés, aucun temporaire", async () => {
    await openFolder(APP);
    await dropAndSummarize([MONOREPO, NOTES], "list");
    await $('[data-testid="drop-ack-large"]').click();
    await (await sendButton()).click();
    await browser.waitUntil(() => remoteFiles(`${APP}/monorepo`) > 50, {
      timeout: 60_000,
      interval: 200,
      timeoutMsg: "envoi jamais commencé",
    });
    await $('[data-testid="drop-batch-cancel"]').click();
    expect(await waitBatchEnd()).toBe("cancelled");
    expect(await textOf(rowAt(1).$(".label"))).toMatch(/^ANNULÉ$/i);

    sent = remoteFiles(`${APP}/monorepo`);
    expect(sent).toBeGreaterThan(0);
    expect(sent).toBeLessThan(MONOREPO_FILES);
    expect(remoteTemporaries(APP)).toEqual([]);
  });

  it("les lignes suivantes du lot ne partent pas", async () => {
    const rows = await $$(ROW);
    expect(await rows[1].getAttribute("data-state")).toBe("cancelled");
    await browser.pause(1_000);
    expect(sh(`test -e ${APP}/notes.md || echo absent`).trim()).toBe("absent");
    expect(remoteFiles(`${APP}/monorepo`)).toBe(sent);
    await dismissToasts();
    await clearBatches();
  });
});
