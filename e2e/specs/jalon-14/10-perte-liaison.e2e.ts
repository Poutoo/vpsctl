/**
 * docs/tests-jalon-14.md, section 10 : perte de liaison pendant un dépôt
 * (cible gelée par `docker pause`) ; file suspendue, reprise à la main après
 * une nouvelle analyse, sans renvoyer les fichiers confirmés.
 */
import { $, browser, expect } from "@wdio/globals";
import {
  APP,
  MONOREPO,
  MONOREPO_FILES,
  NOTES,
  batchState,
  batchTag,
  batchText,
  cleanLocal,
  dropAndSummarize,
  remoteFiles,
  rowAt,
  seedLocal,
  seedRemote,
  sendButton,
  waitBatchEnd,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { freezeTarget, thawTarget } from "../../support/target.ts";
import {
  button,
  connect,
  dismissToasts,
  invokeCalls,
  recordInvokes,
  textOf,
} from "../../support/ui.ts";

const RESUME = '[data-testid="drop-batch-resume"]';

describe("Jalon 14 · 10. Liaison perdue", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
  });

  after(() => {
    try {
      thawTarget();
    } catch {
      // cible déjà active
    }
    cleanLocal();
    seedRemote();
  });

  it("coupure pendant un dépôt : lignes SUSPENDU, file suspendue, reprise inactive", async () => {
    await openFolder(APP);
    await dropAndSummarize([MONOREPO, NOTES], "list");
    await $('[data-testid="drop-ack-large"]').click();
    await (await sendButton()).click();
    await browser.waitUntil(() => remoteFiles(`${APP}/monorepo`) > 200, {
      timeout: 60_000,
      interval: 200,
      timeoutMsg: "envoi jamais commencé",
    });
    freezeTarget();
    try {
      await $("p*=Liaison perdue avec").waitForDisplayed({ timeout: 45_000 });
      await browser.waitUntil(
        async () => (await batchState()) === "suspended",
        { timeoutMsg: "lot jamais suspendu" },
      );
      expect(await batchTag()).toMatch(/^DÉPÔT · FILE SUSPENDUE$/i);
      expect(await batchText()).toMatch(
        /^Liaison perdue à \d\d:\d\d:\d\d\. Rien ne repart seul, même au retour de la liaison\.$/,
      );
      expect(await rowAt(1).getAttribute("data-state")).toBe("suspended");
      expect(await textOf(rowAt(1).$(".label"))).toMatch(/^SUSPENDU$/i);
      expect(await $(RESUME).isEnabled()).toBe(false);
      expect(await $(RESUME).getAttribute("title")).toBe(
        "Disponible au retour de la liaison",
      );
    } finally {
      thawTarget();
    }
  });

  it("au retour : rien ne repart seul ; « Reprendre la file » analyse à nouveau et termine", async () => {
    await button("Rétablir la liaison").click();
    await $("p*=Liaison perdue avec").waitForDisplayed({
      reverse: true,
      timeout: 60_000,
    });
    await dismissToasts();
    await browser.pause(1_000);
    expect(await batchState()).toBe("suspended");
    expect(remoteFiles(`${APP}/monorepo`)).toBeGreaterThan(200);

    await recordInvokes();
    await $(RESUME).click();
    expect(await waitBatchEnd(300_000)).toBe("done");
    expect(remoteFiles(`${APP}/monorepo`)).toBe(MONOREPO_FILES);
    expect(remoteFiles(`${APP}/notes.md`)).toBe(1);
    const calls = await invokeCalls();
    expect(calls.some((call) => call.includes("drop_scan"))).toBe(true);
    expect(calls.some((call) => call.includes("drop_send"))).toBe(true);
  });

  it.skip(
    "temporaire .part laissé par la coupure signalé comme résidu — Manuel : il n'en reste un que si la coupure tombe pendant l'écriture d'un fichier",
  );
});
