import type { JournalEntry } from "./bindings/JournalEntry";
import type { JournalOutcome } from "./bindings/JournalOutcome";
import type { McpClient } from "./bindings/McpClient";
import type { McpInstall } from "./bindings/McpInstall";
import type { McpState } from "./bindings/McpState";
import type { ProfileAccess } from "./bindings/ProfileAccess";
import type { ServiceFamilies } from "./bindings/ServiceFamilies";

// Textes et règles d'affichage de l'onglet Réglages › Claude (planche IX).

export interface McpBadge {
  shape: "circle" | "disc" | "triangle";
  tone: "muted" | "warning" | "success" | "danger";
  text: string;
}

/** Badge du panneau « Accès pour Claude » : forme et libellé, jamais la couleur seule. */
export function mcpBadge(state: McpState, clients: number): McpBadge {
  switch (state) {
    case "disabled":
      return { shape: "circle", tone: "muted", text: "Désactivé" };
    case "waiting":
      return { shape: "circle", tone: "warning", text: "En attente" };
    case "connected":
      return { shape: "disc", tone: "success", text: `Connecté · ${clients}` };
    case "unavailable":
      return { shape: "triangle", tone: "danger", text: "Canal indisponible" };
  }
}

/** Texte du repère de la barre d'état. */
export function markerText(clients: number): string {
  return `Claude connecté · ${clients}`;
}

export function clientLabel(client: McpClient): string {
  return client.version ? `${client.name} ${client.version}` : client.name;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** Heure locale « 14:02:13 ». */
export function clockTime(millis: number): string {
  const date = new Date(millis);
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/**
 * Heure d'une entrée du journal : « 14:02:13 » le jour même, « 18/12 14:02 »
 * pour un jour précédent (le journal garde 30 jours).
 */
export function journalTime(millis: number, now = new Date()): string {
  const date = new Date(millis);
  if (date.toDateString() === now.toDateString()) return clockTime(millis);
  return `${pad(date.getDate())}/${pad(date.getMonth() + 1)} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/** Durée d'un appel : « 12 ms », « 3,0 s ». */
export function callDuration(ms: number): string {
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(1).replace(".", ",")} s`;
}

export const OUTCOME_LABEL: Record<JournalOutcome, string> = {
  ok: "Réussie",
  refused: "Refusée",
  error: "En erreur",
};

export type OutcomeFilter = JournalOutcome | "all";
/** Identifiant de profil, ou tous. */
export type ProfileFilter = string;
export const ALL = "all";

export function filterJournal(
  entries: JournalEntry[],
  profile: ProfileFilter,
  outcome: OutcomeFilter,
): JournalEntry[] {
  return entries.filter(
    (entry) =>
      (profile === ALL || entry.profileId === profile) &&
      (outcome === ALL || entry.outcome === outcome),
  );
}

const count = (n: number) =>
  `${n.toLocaleString("fr-FR")} ${n > 1 ? "entrées" : "entrée"}`;

/** « 128 entrées », ou « 12 sur 128 entrées » sous un filtre. */
export function journalCount(visible: number, total: number): string {
  if (visible === total) return count(total);
  return `${visible.toLocaleString("fr-FR")} sur ${count(total)}`;
}

/** Arguments sans intérêt à détailler en infobulle. */
export function trivialArguments(args: string): boolean {
  return args === "{}" || args === "";
}

/**
 * Message de refus d'un dossier ajouté : le backend le préfixe du dossier
 * (« ~/.ssh/deploy : ~/.ssh est toujours exclu. ») ; le champ le montre déjà.
 */
export function folderError(message: string, input: string): string {
  const prefix = `${input.trim()} : `;
  return message.startsWith(prefix) ? message.slice(prefix.length) : message;
}

export const ALL_SERVICES: ServiceFamilies = {
  docker: true,
  systemd: true,
  compose: true,
};

/** Accès d'un profil jamais exposé : ce qu'il recevra à sa première exposition. */
export const DEFAULT_ACCESS: ProfileAccess = {
  exposed: false,
  folders: ["~"],
  services: ALL_SERVICES,
};

export const SERVICE_LABEL: Record<keyof ServiceFamilies, string> = {
  docker: "Conteneurs Docker",
  systemd: "Services systemd",
  compose: "Projets compose",
};

/** Système affiché à droite du bandeau « Installation ». */
export function installSystem(install: McpInstall, windows: boolean): string {
  if (windows) return "Windows";
  return install.appImage ? "Linux · AppImage" : "Linux";
}
