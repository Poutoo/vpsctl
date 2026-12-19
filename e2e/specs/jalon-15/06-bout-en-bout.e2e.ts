/** docs/tests-jalon-15.md, section 6 : Claude, de bout en bout. */
import { browser, expect } from "@wdio/globals";
import {
  ATLAS_UNREACHABLE,
  Relay,
  clientNames,
  closeAll,
  goClaude,
  setAccess,
  waitClients,
} from "../../support/mcp.ts";

const REAL_CLAUDE =
  "demande un vrai Claude (le relais est piloté ici en JSON-RPC)";

describe("Jalon 15 · 6. Claude, de bout en bout", () => {
  const relays: Relay[] = [];
  afterEach(() => closeAll(relays));

  it.skip(
    `Manuel : Claude Code, /mcp puis « Quel est l'état d'Atlas ? » — ${REAL_CLAUDE}`,
  );
  it.skip(
    `Manuel : Claude Desktop, puis les deux clients ensemble — ${REAL_CLAUDE}`,
  );

  it("la liste des outils est servie même quand Atlas ne répond pas", async () => {
    await goClaude();
    await setAccess(false);
    const relay = await Relay.start();
    relays.push(relay);
    expect(await relay.tools()).toEqual(["atlas_status"]);
    const result = await relay.call("atlas_status");
    expect(result).toMatchObject({ isError: true, text: ATLAS_UNREACHABLE });
  });

  it("relais lancé avant l'accès : relié dans les 5 s qui suivent", async () => {
    await goClaude();
    await setAccess(false);
    relays.push(await Relay.start("claude-code", "2.4"));
    await browser.pause(1_000);
    await setAccess(true);
    await waitClients(1, 8_000);
    expect((await clientNames())[0]).toMatch(
      /^claude-code 2\.4 · depuis \d\d:\d\d:\d\d$/,
    );
  });
});
