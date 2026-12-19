import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../api/mcp";
import type { JournalEntry } from "../bindings/JournalEntry";
import type { McpSettings } from "../bindings/McpSettings";
import type { McpStatus } from "../bindings/McpStatus";
import { useNotify } from "../composables/useNotify";
import { useMcpStore } from "./mcp";

vi.mock("../api/mcp");

const services = { docker: true, systemd: true, compose: true };
const waiting: McpStatus = { state: "waiting", clients: [], message: null };
let settings: McpSettings;
let emitStatus: (status: McpStatus) => void = () => undefined;
let emitEntry: (entry: JournalEntry) => void = () => undefined;

function entry(at: number): JournalEntry {
  return {
    at,
    client: "Claude Code",
    profileId: "p1",
    profileName: "vps",
    tool: "atlas_status",
    arguments: "{}",
    outcome: "ok",
    detail: null,
    durationMs: 9,
  };
}

beforeEach(() => {
  setActivePinia(createPinia());
  useNotify().items.splice(0);
  settings = {
    enabled: true,
    profiles: { p1: { exposed: true, folders: ["~"], services } },
  };
  vi.mocked(api.mcpStatus).mockResolvedValue(waiting);
  vi.mocked(api.mcpSettings).mockImplementation(async () => settings);
  vi.mocked(api.mcpJournal).mockResolvedValue([entry(1)]);
  vi.mocked(api.onMcpStatus).mockImplementation(async (handler) => {
    emitStatus = handler;
    return () => undefined;
  });
  vi.mocked(api.onMcpJournal).mockImplementation(async (handler) => {
    emitEntry = handler;
    return () => undefined;
  });
});

describe("accès pour Claude", () => {
  it("suit le statut et ajoute les entrées du journal en tête", async () => {
    const mcp = useMcpStore();
    await mcp.initialize();
    expect(mcp.status?.state).toBe("waiting");
    emitStatus({
      state: "connected",
      clients: [{ name: "claude-code", version: "2.4", since: 5 }],
      message: null,
    });
    expect(mcp.connected).toBe(true);
    emitEntry(entry(2));
    expect(mcp.journal.map((e) => e.at)).toEqual([2, 1]);
  });

  it("n'écoute qu'une fois", async () => {
    const mcp = useMcpStore();
    await Promise.all([mcp.initialize(), mcp.initialize()]);
    expect(api.onMcpStatus).toHaveBeenCalledTimes(1);
  });

  it("donne le périmètre par défaut à un profil jamais exposé", async () => {
    const mcp = useMcpStore();
    await mcp.initialize();
    expect(mcp.access("p2")).toMatchObject({ exposed: false, folders: ["~"] });
  });

  it("renvoie la raison d'un dossier refusé sans notifier", async () => {
    vi.mocked(api.setMcpFolders).mockRejectedValue({
      kind: "InvalidInput",
      message: "~/.ssh/deploy : ~/.ssh est toujours exclu.",
    });
    const mcp = useMcpStore();
    await mcp.initialize();
    expect(await mcp.addFolder("p1", "~/.ssh/deploy")).toBe(
      "~/.ssh est toujours exclu.",
    );
    expect(api.setMcpFolders).toHaveBeenCalledWith("p1", [
      "~",
      "~/.ssh/deploy",
    ]);
    expect(useNotify().items).toHaveLength(0);
  });

  it("envoie la liste complète des dossiers et des familles", async () => {
    vi.mocked(api.setMcpFolders).mockImplementation(async (_, folders) => ({
      ...settings,
      profiles: { p1: { exposed: true, folders, services } },
    }));
    vi.mocked(api.setMcpServices).mockResolvedValue(settings);
    const mcp = useMcpStore();
    await mcp.initialize();
    expect(await mcp.addFolder("p1", "~/app")).toBeNull();
    expect(mcp.access("p1").folders).toEqual(["~", "~/app"]);
    await mcp.removeFolder("p1", "~");
    expect(api.setMcpFolders).toHaveBeenLastCalledWith("p1", ["~/app"]);
    await mcp.setService("p1", "compose", false);
    expect(api.setMcpServices).toHaveBeenCalledWith("p1", {
      ...services,
      compose: false,
    });
  });

  it("notifie un interrupteur non enregistré", async () => {
    vi.mocked(api.setMcpEnabled).mockRejectedValue({
      kind: "Io",
      message: "disque plein",
    });
    const mcp = useMcpStore();
    await mcp.initialize();
    await mcp.setEnabled(false);
    expect(mcp.enabled).toBe(true);
    expect(useNotify().items[0]?.message).toBe("disque plein");
  });

  it("vide le journal une fois effacé", async () => {
    vi.mocked(api.clearMcpJournal).mockResolvedValue();
    const mcp = useMcpStore();
    await mcp.initialize();
    await mcp.clearJournal();
    expect(mcp.journal).toEqual([]);
  });
});
