/** docs/tests-jalon-15.md, section 10 : fermeture et reprise. */
import { $, browser, expect } from "@wdio/globals";
import { OTHER_PROFILE, PROFILE } from "../../support/appConfig.ts";
import { installJournal } from "../../support/failures.ts";
import {
  ATLAS_UNREACHABLE,
  INDICATOR,
  Relay,
  closeAll,
  disconnectFromDashboard,
  goClaude,
  setAccess,
  setExposed,
} from "../../support/mcp.ts";
import { connect } from "../../support/ui.ts";

describe("Jalon 15 · 10. Fermeture et reprise", () => {
  const relays: Relay[] = [];
  after(() => closeAll(relays));

  it("Atlas fermé : message « Atlas n'est pas ouvert… » ; rouvert : relais relié dans les 5 s", async () => {
    await goClaude();
    await setAccess(true);
    const relay = await Relay.start();
    relays.push(relay);
    await $(INDICATOR).waitForDisplayed();

    await browser.deleteSession();
    expect(await relay.call("atlas_status")).toMatchObject({
      isError: true,
      text: ATLAS_UNREACHABLE,
    });

    await browser.reloadSession();
    await $("h1=Liaison au serveur").waitForDisplayed({ timeout: 60_000 });
    await installJournal();
    const reopened = Date.now();
    await $(INDICATOR).waitForDisplayed({ timeout: 8_000 });
    expect(Date.now() - reopened).toBeLessThan(6_500);
    expect((await relay.status()).link).toBe("none");
  });

  it("reconnexion à un profil non exposé : exposed false", async () => {
    await connect(PROFILE.name);
    await goClaude();
    await setExposed(PROFILE.name, true);
    await setExposed(OTHER_PROFILE.name, false);
    const relay = await Relay.start();
    relays.push(relay);
    expect((await relay.status()).exposed).toBe(true);

    await disconnectFromDashboard();
    await connect(OTHER_PROFILE.name);
    expect(await relay.status()).toMatchObject({
      link: "connected",
      exposed: false,
      profile: null,
    });
  });
});
