/** docs/tests-jalon-15.md, section 5 : installation. */
import { execFileSync } from "node:child_process";
import { $, browser, expect } from "@wdio/globals";
import { RELAY_BINARY } from "../../support/env.ts";
import { INSTALL, goClaude } from "../../support/mcp.ts";
import { dismissToasts, textOf } from "../../support/ui.ts";

/** Presse-papiers du système, lu par PowerShell (lecture seule). */
function clipboard(): string {
  return execFileSync(
    "powershell",
    ["-NoProfile", "-Command", "Get-Clipboard -Raw"],
    { encoding: "utf8" },
  )
    .replace(/\r\n/g, "\n")
    .trimEnd();
}

async function copied(button: string, expected: string) {
  await dismissToasts();
  await $(`[data-testid="${button}"]`).click();
  await $("p*=Commande copiée").waitForDisplayed();
  await browser.waitUntil(() => clipboard() === expected, {
    timeoutMsg: `presse-papiers : ${clipboard()}`,
  });
}

describe("Jalon 15 · 5. Installation", () => {
  it("chemin du relais, commande Claude Code et extrait Claude Desktop copiés", async () => {
    await goClaude();
    expect(await textOf(`${INSTALL} [data-testid="mcp-program"]`)).toBe(
      RELAY_BINARY,
    );
    const command = `claude mcp add --scope user atlas -- "${RELAY_BINARY}"`;
    expect(await $('[data-testid="mcp-claude-code"]').getValue()).toBe(command);
    const snippet = JSON.stringify(
      { mcpServers: { atlas: { command: RELAY_BINARY } } },
      null,
      2,
    );
    expect(await $('[data-testid="mcp-claude-desktop"]').getText()).toBe(
      snippet,
    );

    await copied("mcp-copy-code", command);
    await copied("mcp-copy-desktop", snippet);
  });

  it.skip(
    "Manuel (Linux) : avertissement AppImage, /usr/bin/atlas-mcp depuis le .deb — hors périmètre : tests E2E sous Windows uniquement",
  );
});
