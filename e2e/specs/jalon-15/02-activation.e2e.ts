/** docs/tests-jalon-15.md, section 2 : activation de l'accès pour Claude. */
import { $, expect } from "@wdio/globals";
import {
  ATLAS_UNREACHABLE,
  INDICATOR,
  Relay,
  accessSwitch,
  badge,
  channelExists,
  closeAll,
  goClaude,
  setAccess,
  settingsFile,
  waitClients,
} from "../../support/mcp.ts";
import { restartApp } from "../../support/ui.ts";

describe("Jalon 15 · 2. Activation", () => {
  const relays: Relay[] = [];
  afterEach(() => closeAll(relays));

  it("premier lancement : désactivé, sans canal ni repère", async () => {
    await goClaude();
    expect(await badge()).toMatch(/^DÉSACTIVÉ$/i);
    expect(await accessSwitch().getAttribute("aria-checked")).toBe("false");
    expect(await $(INDICATOR).isExisting()).toBe(false);
    expect(channelExists()).toBe(false);
  });

  it("activer : en attente, canal ouvert, réglage conservé au redémarrage", async () => {
    await goClaude();
    await setAccess(true);
    expect(await badge()).toMatch(/^EN ATTENTE$/i);
    expect(channelExists()).toBe(true);
    expect(settingsFile().enabled).toBe(true);

    await restartApp();
    await goClaude();
    expect(await badge()).toMatch(/^EN ATTENTE$/i);
    expect(await accessSwitch().getAttribute("aria-checked")).toBe("true");
    expect(channelExists()).toBe(true);
  });

  it("désactiver avec un client relié : repère retiré, canal fermé, appel refusé", async () => {
    await goClaude();
    await setAccess(true);
    const relay = await Relay.start();
    relays.push(relay);
    await waitClients(1);
    await $(INDICATOR).waitForDisplayed();

    await setAccess(false);
    expect(await $(INDICATOR).isExisting()).toBe(false);
    expect(channelExists()).toBe(false);
    const result = await relay.call("atlas_status");
    expect(result.isError).toBe(true);
    expect(result.text).toBe(ATLAS_UNREACHABLE);
  });
});
