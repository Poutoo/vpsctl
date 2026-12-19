/** docs/tests-jalon-15.md, section 8 : repère de la barre d'état et clients. */
import { $, browser, expect } from "@wdio/globals";
import {
  INDICATOR,
  JOURNAL,
  Relay,
  closeAll,
  goClaude,
  setAccess,
} from "../../support/mcp.ts";
import { connect, textOf } from "../../support/ui.ts";

describe("Jalon 15 · 8. Repère et clients", () => {
  const relays: Relay[] = [];
  afterEach(() => closeAll(relays));
  after(async () => {
    await browser.setWindowSize(1280, 800);
  });

  it("présent tant qu'un relais est relié, retiré au dernier", async () => {
    await connect();
    await goClaude();
    await setAccess(true);
    const relay = await Relay.start();
    relays.push(relay);
    await $(INDICATOR).waitForDisplayed();
    expect(await textOf(INDICATOR)).toMatch(/^CLAUDE CONNECTÉ · 1$/i);
    relay.close();
    await $(INDICATOR).waitForDisplayed({ reverse: true });
  });

  it("infobulle : un client par ligne ; clic : Réglages › Claude, sur le journal", async () => {
    relays.push(await Relay.start("claude-code", "2.4"));
    relays.push(await Relay.start("claude-desktop", "1.9"));
    await browser.waitUntil(async () =>
      /· 2$/.test(await textOf(INDICATOR).catch(() => "")),
    );
    await browser.execute(() => {
      window.history.pushState({}, "", "/scripts");
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    await $("h1=Scripts").waitForDisplayed();

    await $(INDICATOR).moveTo();
    const tooltip = $(".claude-tooltip");
    await tooltip.waitForDisplayed();
    const text = await textOf(tooltip);
    expect(text).toMatch(/claude-code 2\.4 · depuis \d\d:\d\d:\d\d/);
    expect(text).toMatch(/claude-desktop 1\.9 · depuis \d\d:\d\d:\d\d/);
    expect(text).toContain("Ouvrir le journal");

    await $(INDICATOR).click();
    await $(JOURNAL).waitForDisplayed();
    expect(
      await browser.execute(
        () => window.location.pathname + window.location.hash,
      ),
    ).toBe("/settings/claude#journal");
    await browser.waitUntil(
      () => $(JOURNAL).isDisplayed({ withinViewport: true }),
      {
        timeoutMsg: "journal hors de vue",
      },
    );
  });

  it("1024 px : libellé complet, dans la fenêtre", async () => {
    relays.push(await Relay.start("claude-code", "2.4"));
    relays.push(await Relay.start("claude-desktop", "1.9"));
    await browser.setWindowSize(1024, 680);
    await browser.waitUntil(async () =>
      /^CLAUDE CONNECTÉ · 2$/i.test(await textOf(INDICATOR).catch(() => "")),
    );
    const fits = await browser.execute((s: string) => {
      const rect = document.querySelector(s)?.getBoundingClientRect();
      return rect !== undefined && rect.right <= window.innerWidth;
    }, INDICATOR);
    expect(fits).toBe(true);
  });
});
