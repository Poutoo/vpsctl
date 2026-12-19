/**
 * docs/tests-jalon-15.md, section 11 : rendu sous WebView2 à 1280 et
 * 1024 px. Captures dans e2e/.cache/screenshots/ pour comparer à l'œil avec
 * la planche IX ; le rendu sous Linux (WebKitGTK) reste manuel.
 */
import fs from "node:fs";
import path from "node:path";
import { $, browser, expect } from "@wdio/globals";
import { OTHER_PROFILE, PROFILE } from "../../support/appConfig.ts";
import { CACHE_DIR } from "../../support/env.ts";
import {
  ACCESS,
  ADD_FOLDER,
  FOLDER_ERROR,
  INDICATOR,
  JOURNAL,
  Relay,
  UNAVAILABLE,
  addFolder,
  closeAll,
  goClaude,
  occupyChannel,
  selectProfile,
  setAccess,
  setExposed,
  waitBadge,
  waitClients,
} from "../../support/mcp.ts";
import { button, connect, dismissToasts } from "../../support/ui.ts";

const SHOTS = path.join(CACHE_DIR, "screenshots");

async function screenshot(name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await browser.saveScreenshot(path.join(SHOTS, `claude-${name}.png`));
}

/** Aucun élément ne déborde de la fenêtre horizontalement. */
async function fitsWidth(): Promise<boolean> {
  return browser.execute(
    () => document.documentElement.scrollWidth <= window.innerWidth,
  );
}

async function scrollTo(selector: string) {
  await browser.execute((s: string) => {
    document.querySelector(s)?.scrollIntoView({ block: "start" });
  }, selector);
  await browser.pause(200);
}

describe("Jalon 15 · 11. Rendu", () => {
  const relays: Relay[] = [];

  after(async () => {
    closeAll(relays);
    await browser.setWindowSize(1280, 800);
  });

  for (const [width, height] of [
    [1280, 800],
    [1024, 680],
  ] as const) {
    it(`${width} px : états de l'onglet Claude et repère`, async () => {
      await browser.setWindowSize(width, height);
      closeAll(relays);
      if (!(await $('nav[aria-label="Navigation principale"]').isExisting())) {
        await connect();
      }
      await goClaude();
      await setAccess(false);
      await scrollTo(ACCESS);
      await screenshot(`${width}-01-desactive`);
      expect(await fitsWidth()).toBe(true);

      await setAccess(true);
      await setExposed(PROFILE.name, true);
      await selectProfile(PROFILE.name);
      await screenshot(`${width}-02-en-attente`);

      relays.push(await Relay.start("claude-code", "2.4"));
      relays.push(await Relay.start("claude-desktop", "1.9"));
      await waitClients(2);
      await relays[0].status();
      await relays[0].call("atlas_status", { sections: ["liaison"] });
      await relays[1].call("atlas_lire");
      await dismissToasts();
      await screenshot(`${width}-03-connecte`);
      await scrollTo(JOURNAL);
      await screenshot(`${width}-03-connecte-journal`);
      expect(await fitsWidth()).toBe(true);

      await $(INDICATOR).moveTo();
      await browser.pause(800);
      await screenshot(`${width}-04-repere-survole`);

      await scrollTo(ACCESS);
      await addFolder("~/.ssh/deploy");
      await $(FOLDER_ERROR).waitForDisplayed();
      await $(ADD_FOLDER).scrollIntoView({ block: "center" });
      await screenshot(`${width}-05-perimetre-refuse`);

      await selectProfile(OTHER_PROFILE.name);
      await screenshot(`${width}-06-profil-non-expose`);
      await selectProfile(PROFILE.name);

      await setAccess(false);
      const release = await occupyChannel();
      try {
        await setAccess(true).catch(() => undefined);
        await waitBadge(/^CANAL INDISPONIBLE$/i);
        await $(UNAVAILABLE).waitForDisplayed();
        await scrollTo(ACCESS);
        await screenshot(`${width}-07-canal-indisponible`);
      } finally {
        await release();
      }
      await button("Réessayer").click();
      await waitBadge(/^EN ATTENTE$/i);

      relays.push(await Relay.start());
      await waitClients(1);
      await relays.at(-1)?.status();
      await scrollTo(JOURNAL);
      await button("Effacer le journal").click();
      await $('[role="alertdialog"]').waitForDisplayed();
      await browser.pause(500);
      await screenshot(`${width}-08-effacer-le-journal`);
      await browser.keys("Escape");
      closeAll(relays);
    });
  }
});
