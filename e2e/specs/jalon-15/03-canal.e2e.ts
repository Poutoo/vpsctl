/** docs/tests-jalon-15.md, section 3 : canal local. */
import { expect } from "@wdio/globals";
import {
  Relay,
  UNAVAILABLE,
  accessSwitch,
  clientNames,
  closeAll,
  goClaude,
  occupyChannel,
  setAccess,
  waitBadge,
  waitClients,
} from "../../support/mcp.ts";
import { button, textOf } from "../../support/ui.ts";

const LINUX = "hors périmètre : tests E2E sous Windows uniquement";

describe("Jalon 15 · 3. Canal local", () => {
  const relays: Relay[] = [];
  afterEach(() => closeAll(relays));

  it("canal déjà pris (autre fenêtre) : indisponible, puis « Réessayer »", async () => {
    await goClaude();
    const release = await occupyChannel();
    try {
      await accessSwitch().click();
      await waitBadge(/^CANAL INDISPONIBLE$/i);
      expect(await textOf(UNAVAILABLE)).toContain(
        "Le canal local est déjà utilisé, probablement par une autre fenêtre d'Atlas.",
      );
      expect(await accessSwitch().getAttribute("aria-checked")).toBe("true");
    } finally {
      await release();
    }
    await button("Réessayer").click();
    await waitBadge(/^EN ATTENTE$/i);
  });

  it.skip(
    `Manuel (Linux) : dossier 0700, socket 0600, socket restante remplacée — ${LINUX}`,
  );
  it.skip(
    `Manuel (Linux) : sans XDG_RUNTIME_DIR, canal indisponible — ${LINUX}`,
  );
  it.skip(
    "Manuel : appel depuis un autre compte du système refusé — demande un second compte",
  );

  it("neuf relais : le neuvième est refusé, les huit autres listés", async () => {
    await goClaude();
    await setAccess(true);
    for (let i = 1; i <= 8; i++) {
      relays.push(await Relay.start(`client-${i}`, "1.0"));
    }
    await waitClients(8);
    const ninth = await Relay.start("client-9", "1.0");
    relays.push(ninth);
    const result = await ninth.call("atlas_status");
    expect(result.isError).toBe(true);
    expect(result.text).toBe("Trop de clients Claude sont reliés à Atlas.");
    const names = await clientNames();
    expect(names).toHaveLength(8);
    expect(names.join(" ")).not.toContain("client-9");
  });
});
