/**
 * docs/tests-jalon-14.md, section 11 : rendu sous WebView2 à 1280 et
 * 1024 px. Captures dans e2e/.cache/screenshots/ pour comparer à l'œil avec
 * les maquettes ; le rendu sous Linux (WebKitGTK) reste manuel.
 */
import fs from "node:fs";
import path from "node:path";
import { $, browser, expect } from "@wdio/globals";
import {
  APP,
  ASSETS,
  COLLAPSE,
  DEPOT,
  DROP_DIALOG,
  NOTES,
  clearBatches,
  cleanLocal,
  closeDialog,
  dropAndSummarize,
  hover,
  leave,
  seedLocal,
  seedRemote,
  sendButton,
  waitBatchEnd,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { CACHE_DIR } from "../../support/env.ts";
import { connect, dismissToasts } from "../../support/ui.ts";

const SHOTS = path.join(CACHE_DIR, "screenshots");

async function screenshot(name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await browser.saveScreenshot(path.join(SHOTS, `depot-${name}.png`));
}

async function box(selector: string) {
  return browser.execute((s: string) => {
    const element = document.querySelector(s);
    if (!element) return null;
    const rect = element.getBoundingClientRect();
    return {
      width: rect.width,
      fits: rect.left >= 0 && rect.right <= window.innerWidth,
    };
  }, selector);
}

describe("Jalon 14 · 11. Rendu", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
    // Un lot terminé, pour afficher le panneau des transferts.
    await openFolder(APP);
    await dropAndSummarize([NOTES], "list");
    await (await sendButton()).click();
    await waitBatchEnd();
    await dismissToasts();
  });

  after(async () => {
    await browser.setWindowSize(1280, 800);
    await clearBatches();
    cleanLocal();
    seedRemote();
  });

  for (const [width, height, dialogWidth] of [
    [1280, 800, 620],
    [1024, 680, 580],
  ] as const) {
    it(`${width} px : survol, synthèse et panneau des transferts`, async () => {
      await browser.setWindowSize(width, height);
      await openFolder(APP);
      await hover([NOTES], { row: "data" });
      await screenshot(`${width}-survol`);
      await leave();

      await openFolder(DEPOT);
      await dropAndSummarize([ASSETS], "list");
      await browser.pause(400);
      await screenshot(`${width}-synthese`);
      const dialog = await box(DROP_DIALOG);
      expect(dialog?.fits).toBe(true);
      expect(dialog?.width).toBeLessThanOrEqual(dialogWidth);
      await closeDialog();

      const collapse = $(COLLAPSE);
      if (width === 1024) {
        expect(await collapse.isDisplayed()).toBe(true);
        await collapse.click();
        expect(await $('[data-testid="drop-batch"]').isDisplayed()).toBe(false);
        await screenshot(`${width}-panneau-replie`);
        await collapse.click();
      } else {
        expect(await collapse.isDisplayed()).toBe(false);
      }
      expect(await $('[data-testid="drop-batch"]').isDisplayed()).toBe(true);
    });
  }

  it.skip(
    "rendu sous Linux (WebKitGTK) — Manuel : tests E2E sous Windows uniquement",
  );
});
