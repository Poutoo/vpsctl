import { describe, expect, it } from "vitest";
import type { JournalEntry } from "./bindings/JournalEntry";
import {
  ALL,
  callDuration,
  clientLabel,
  filterJournal,
  folderError,
  installSystem,
  journalCount,
  journalTime,
  markerText,
  mcpBadge,
  trivialArguments,
} from "./mcpText";

function entry(partial: Partial<JournalEntry>): JournalEntry {
  return {
    at: 0,
    client: "Claude Code",
    profileId: "p1",
    profileName: "vps",
    tool: "atlas_status",
    arguments: "{}",
    outcome: "ok",
    detail: null,
    durationMs: 12,
    ...partial,
  };
}

describe("textes de l'accès pour Claude", () => {
  it("donnent un badge par état, forme comprise", () => {
    expect(mcpBadge("disabled", 0)).toEqual({
      shape: "circle",
      tone: "muted",
      text: "Désactivé",
    });
    expect(mcpBadge("waiting", 0).text).toBe("En attente");
    expect(mcpBadge("connected", 2)).toMatchObject({
      shape: "disc",
      text: "Connecté · 2",
    });
    expect(mcpBadge("unavailable", 0)).toMatchObject({
      shape: "triangle",
      text: "Canal indisponible",
    });
    expect(markerText(2)).toBe("Claude connecté · 2");
  });

  it("nomment le client avec sa version", () => {
    expect(clientLabel({ name: "claude-code", version: "2.4", since: 0 })).toBe(
      "claude-code 2.4",
    );
    expect(clientLabel({ name: "Client inconnu", version: "", since: 0 })).toBe(
      "Client inconnu",
    );
  });

  it("datent une entrée selon le jour", () => {
    const now = new Date(2026, 11, 18, 15, 0, 0);
    expect(journalTime(new Date(2026, 11, 18, 14, 2, 13).getTime(), now)).toBe(
      "14:02:13",
    );
    expect(journalTime(new Date(2026, 11, 17, 9, 5, 0).getTime(), now)).toBe(
      "17/12 09:05",
    );
  });

  it("écrivent la durée d'un appel", () => {
    expect(callDuration(12)).toBe("12 ms");
    expect(callDuration(3012)).toBe("3,0 s");
  });

  it("filtrent le journal par profil et par résultat", () => {
    const entries = [
      entry({ profileId: "p1", outcome: "ok" }),
      entry({ profileId: "p2", outcome: "refused" }),
      entry({ profileId: null, outcome: "refused" }),
    ];
    expect(filterJournal(entries, ALL, ALL)).toHaveLength(3);
    expect(filterJournal(entries, "p2", ALL)).toHaveLength(1);
    expect(filterJournal(entries, ALL, "refused")).toHaveLength(2);
    expect(filterJournal(entries, "p1", "refused")).toHaveLength(0);
  });

  it("comptent les entrées", () => {
    expect(journalCount(1, 1)).toBe("1 entrée");
    expect(journalCount(128, 128)).toBe("128 entrées");
    expect(journalCount(12, 128)).toBe("12 sur 128 entrées");
  });

  it("ne détaillent pas des arguments vides", () => {
    expect(trivialArguments("{}")).toBe(true);
    expect(trivialArguments('{"x":1}')).toBe(false);
  });

  it("retirent le dossier en tête du refus", () => {
    expect(
      folderError(
        "~/.ssh/deploy : ~/.ssh est toujours exclu.",
        " ~/.ssh/deploy ",
      ),
    ).toBe("~/.ssh est toujours exclu.");
    expect(folderError("32 dossiers au plus.", "~/a")).toBe(
      "32 dossiers au plus.",
    );
  });

  it("nomment le système de l'installation", () => {
    const install = {
      program: null,
      appImage: false,
      claudeCode: null,
      claudeDesktop: null,
    };
    expect(installSystem(install, true)).toBe("Windows");
    expect(installSystem(install, false)).toBe("Linux");
    expect(installSystem({ ...install, appImage: true }, false)).toBe(
      "Linux · AppImage",
    );
  });
});
