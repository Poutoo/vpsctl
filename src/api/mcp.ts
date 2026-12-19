import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { JournalEntry } from "../bindings/JournalEntry";
import type { McpInstall } from "../bindings/McpInstall";
import type { McpSettings } from "../bindings/McpSettings";
import type { McpStatus } from "../bindings/McpStatus";
import type { ServiceFamilies } from "../bindings/ServiceFamilies";
import { call } from "./invoke";

// Accès pour Claude (docs/04-contrat-commandes.md, « Accès pour Claude (MCP) »).

export function mcpStatus(): Promise<McpStatus> {
  return call("mcp_status");
}

/** Enregistre l'interrupteur, puis ouvre ou ferme le canal local. */
export function setMcpEnabled(enabled: boolean): Promise<McpStatus> {
  return call("mcp_set_enabled", { enabled });
}

/** Nouvelle ouverture du canal après `unavailable`. */
export function retryMcp(): Promise<McpStatus> {
  return call("mcp_retry");
}

export function mcpSettings(): Promise<McpSettings> {
  return call("mcp_settings");
}

export function setMcpExposed(
  profileId: string,
  exposed: boolean,
): Promise<McpSettings> {
  return call("mcp_set_exposed", { profileId, exposed });
}

/** Liste complète des dossiers ; `InvalidInput` si l'un d'eux est refusé. */
export function setMcpFolders(
  profileId: string,
  folders: string[],
): Promise<McpSettings> {
  return call("mcp_set_folders", { profileId, folders });
}

export function setMcpServices(
  profileId: string,
  services: ServiceFamilies,
): Promise<McpSettings> {
  return call("mcp_set_services", { profileId, services });
}

export function mcpInstall(): Promise<McpInstall> {
  return call("mcp_install");
}

/** Entrées du journal, la plus récente en premier. */
export function mcpJournal(): Promise<JournalEntry[]> {
  return call("mcp_journal");
}

export function clearMcpJournal(): Promise<void> {
  return call("mcp_journal_clear");
}

export function onMcpStatus(
  handler: (status: McpStatus) => void,
): Promise<UnlistenFn> {
  return listen<McpStatus>("mcp-status", (event) => handler(event.payload));
}

export function onMcpJournal(
  handler: (entry: JournalEntry) => void,
): Promise<UnlistenFn> {
  return listen<JournalEntry>("mcp-journal", (event) => handler(event.payload));
}
