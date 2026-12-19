/** docs/tests-jalon-15.md, section 7 : réponses de `atlas_status`. */
import { $, browser, expect } from "@wdio/globals";
import { PROFILE } from "../../support/appConfig.ts";
import { TARGET } from "../../support/env.ts";
import {
  ATLAS_UNREACHABLE,
  Relay,
  closeAll,
  disconnectFromDashboard,
  goClaude,
  setAccess,
  setExposed,
} from "../../support/mcp.ts";
import { freezeTarget, thawTarget } from "../../support/target.ts";
import { connect } from "../../support/ui.ts";

const ISO_UTC = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/;

describe("Jalon 15 · 7. Réponses de atlas_status", () => {
  const relays: Relay[] = [];
  let relay: Relay;

  before(async () => {
    await connect();
    await goClaude();
    await setAccess(true);
    relay = await Relay.start();
    relays.push(relay);
  });

  after(() => {
    closeAll(relays);
  });

  it("profil connecté et exposé : liaison, profil, dossiers, familles", async () => {
    await setExposed(PROFILE.name, true);
    const status = await relay.status();
    expect(status).toMatchObject({
      link: "connected",
      lostSince: null,
      exposed: true,
      profile: { name: PROFILE.name, user: TARGET.user, host: TARGET.host },
      folders: ["~"],
      excluded: ["~/.ssh"],
      services: { docker: true, systemd: true, compose: true },
    });
    expect(status.atlas).toMatch(/^\d+\.\d+\.\d+/);
  });

  it("profil connecté non exposé : ni nom, ni hôte, ni périmètre", async () => {
    await setExposed(PROFILE.name, false);
    const result = await relay.call("atlas_status");
    expect(result.isError).toBe(false);
    expect(result.structured).toMatchObject({
      link: "connected",
      exposed: false,
      profile: null,
      folders: [],
      services: null,
    });
    expect(result.text).not.toContain(TARGET.host);
    expect(result.text).not.toContain(PROFILE.name);
    await setExposed(PROFILE.name, true);
  });

  it("argument inconnu et outil inconnu : refusés", async () => {
    expect(await relay.call("atlas_status", { x: 1 })).toMatchObject({
      isError: true,
      text: "Cet outil ne prend aucun argument.",
    });
    expect(await relay.call("atlas_lire")).toMatchObject({
      isError: true,
      text: "Outil inconnu : atlas_lire.",
    });
  });

  it("aucune liaison : link none", async () => {
    await disconnectFromDashboard();
    expect((await relay.status()).link).toBe("none");
    await connect();
  });

  it("accès désactivé : message « Atlas n'est pas ouvert… »", async () => {
    await goClaude();
    await setAccess(false);
    expect(await relay.call("atlas_status")).toMatchObject({
      isError: true,
      text: ATLAS_UNREACHABLE,
    });
    await setAccess(true);
  });

  it("liaison perdue : link lost et heure de la perte en UTC", async () => {
    const before = Date.now();
    freezeTarget();
    try {
      await $("p*=Liaison perdue avec").waitForDisplayed({ timeout: 45_000 });
      const status = await relay.status();
      expect(status.link).toBe("lost");
      expect(status.lostSince).toMatch(ISO_UTC);
      const lost = Date.parse(String(status.lostSince));
      expect(lost).toBeGreaterThanOrEqual(before - 1_000);
      expect(lost).toBeLessThanOrEqual(Date.now());
    } finally {
      thawTarget();
    }
    await browser.pause(500);
  });

  it.skip(
    "versions différentes d'Atlas et du relais : refus — test Rust du protocole (cargo test -p vpsctl mcp::)",
  );
});
