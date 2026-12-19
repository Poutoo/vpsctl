/** docs/tests-jalon-15.md, section 9 : journal. */
import fs from "node:fs";
import { $, $$, browser, expect } from "@wdio/globals";
import { OTHER_PROFILE, PROFILE } from "../../support/appConfig.ts";
import { TARGET } from "../../support/env.ts";
import {
  JOURNAL,
  JOURNAL_COUNT,
  JOURNAL_FILE,
  JOURNAL_ROWS,
  Relay,
  addFolder,
  closeAll,
  disconnectFromDashboard,
  goClaude,
  journalRows,
  selectProfile,
  setAccess,
  setExposed,
  waitJournalRows,
} from "../../support/mcp.ts";
import { DIALOG, connect, textOf, tooltip } from "../../support/ui.ts";

const MARKER_FOLDER = "/srv/marqueur-journal";

async function filter(which: "profile" | "outcome", value: string) {
  await $(`[data-testid="mcp-filter-${which}"]`).selectByAttribute(
    "value",
    value,
  );
  await browser.pause(200);
}

async function cell(row: number, column: number): Promise<string> {
  const rows = await $$(JOURNAL_ROWS);
  return textOf(rows[row].$(`td:nth-child(${column})`));
}

async function visibleRows(): Promise<number> {
  return $$(JOURNAL_ROWS).length;
}

describe("Jalon 15 · 9. Journal", () => {
  const relays: Relay[] = [];
  let relay: Relay;

  before(async () => {
    await connect();
    await goClaude();
    await setAccess(true);
    await setExposed(PROFILE.name, true);
    await selectProfile(PROFILE.name);
    await addFolder(MARKER_FOLDER);
    relay = await Relay.start("claude-code", "2.4");
    relays.push(relay);
  });

  after(() => closeAll(relays));

  it("chaque appel : une ligne en haut, sans recharger l'écran", async () => {
    await goClaude("#journal");
    await $(JOURNAL).waitForDisplayed();
    await relay.status();
    await waitJournalRows(1);
    expect(await cell(0, 1)).toMatch(/^\d\d:\d\d:\d\d$/);
    expect(await cell(0, 2)).toBe("claude-code");
    expect(await cell(0, 3)).toBe(PROFILE.name);
    expect(await cell(0, 4)).toBe("atlas_status");
    expect(await cell(0, 5)).toBe("{}");
    expect(await cell(0, 6)).toMatch(/^RÉUSSIE$/i);
    expect(await cell(0, 7)).toMatch(/^\d+ ms$/);
    expect(await textOf(JOURNAL_COUNT)).toBe("1 entrée");
  });

  it("refus : REFUSÉE avec la cause ; arguments longs tronqués, complets en infobulle", async () => {
    await relay.call("atlas_lire");
    await waitJournalRows(2);
    expect(await cell(0, 4)).toBe("atlas_lire");
    expect(await cell(0, 6)).toMatch(
      /^REFUSÉE ?· Outil inconnu : atlas_lire\.$/i,
    );

    await relay.call("atlas_status", { x: "a".repeat(2_000) });
    await waitJournalRows(3);
    expect(await cell(0, 6)).toMatch(
      /^REFUSÉE ?· Cet outil ne prend aucun argument\.$/i,
    );
    const rows = await $$(JOURNAL_ROWS);
    // Texte stocké : 1 023 caractères puis « … » (l'infobulle le répète pour
    // les lecteurs d'écran).
    const stored = `${`{"x":"${"a".repeat(2_000)}`.slice(0, 1_023)}…`;
    const full = await tooltip(rows[0].$(".args"));
    expect(full.startsWith(stored)).toBe(true);
    expect(full).not.toContain("a".repeat(1_100));
  });

  it("le fichier ne contient aucune réponse renvoyée à Claude", () => {
    const content = fs.readFileSync(JOURNAL_FILE, "utf8");
    expect(content.trim().split("\n")).toHaveLength(3);
    expect(content).not.toContain(TARGET.host);
    expect(content).not.toContain(MARKER_FOLDER);
  });

  it("filtres par profil et par résultat", async () => {
    await disconnectFromDashboard();
    await relay.status();
    await connect();
    await goClaude("#journal");
    await waitJournalRows(4);
    expect(await cell(0, 3)).toBe("—");

    await filter("profile", PROFILE.id);
    expect(await visibleRows()).toBe(3);
    expect(await textOf(JOURNAL_COUNT)).toBe("3 sur 4 entrées");
    await filter("outcome", "refused");
    expect(await visibleRows()).toBe(2);
    await filter("outcome", "ok");
    expect(await visibleRows()).toBe(1);
    await filter("profile", OTHER_PROFILE.id);
    expect(await visibleRows()).toBe(0);
    await filter("profile", "all");
    await filter("outcome", "all");
    expect(await visibleRows()).toBe(4);
  });

  it("effacer : GO / NO GO avec le nombre, focus NO GO ; GO vide le journal et le fichier", async () => {
    await $('[data-testid="mcp-journal-clear"]').click();
    await $(DIALOG).waitForDisplayed();
    expect(await textOf(DIALOG)).toContain(
      "Les 4 entrées sont supprimées de ce poste. Cette action est définitive.",
    );
    const focused = await browser.execute(
      () => document.activeElement?.getAttribute("data-testid") ?? "",
    );
    expect(focused).toBe("confirm-nogo");
    await browser.keys("Escape");
    await $(DIALOG).waitForDisplayed({ reverse: true });
    expect(await journalRows()).toHaveLength(4);

    await $('[data-testid="mcp-journal-clear"]').click();
    await $('[data-testid="confirm-go"]').click();
    await waitJournalRows(0);
    expect(await textOf(JOURNAL)).toContain(
      "Aucune action de Claude pour l'instant.",
    );
    expect(await textOf(JOURNAL)).toMatch(/0 ENTRÉE/i);
    expect(fs.existsSync(JOURNAL_FILE)).toBe(false);
    expect(await $('[data-testid="mcp-journal-clear"]').isEnabled()).toBe(
      false,
    );
  });

  it.skip(
    "rétention : plus de 30 jours et au-delà de 5 000 entrées retirées — test Rust (cargo test -p vpsctl mcp::journal)",
  );
});
