/**
 * Textes du dépôt de fichiers et de dossiers (Planche VIII) : fonctions
 * pures, sans état.
 */
import type { DropFailure } from "./bindings/DropFailure";
import type { DropItem } from "./bindings/DropItem";
import type { DropPlan } from "./bindings/DropPlan";
import type { DropTarget } from "./bindings/DropTarget";
import type { ExistingPolicy } from "./bindings/ExistingPolicy";
import type { FailureReason } from "./bindings/FailureReason";
import type { IgnoredGroup } from "./bindings/IgnoredGroup";
import type { Refused } from "./bindings/Refused";
import { formatBytes } from "./format";

/** Seuil de la très grosse arborescence (rappel du backend). */
export const LARGE_FILES = 5_000;

/** Nombre avec séparateur de milliers : « 1 844 ». */
export function count(value: number): string {
  return value.toLocaleString("fr-FR");
}

function counted(value: number, singular: string, plural: string): string {
  return `${count(value)} ${value === 1 ? singular : plural}`;
}

export function files(value: number): string {
  return counted(value, "fichier", "fichiers");
}

/** Dernier composant d'un chemin. */
export function baseName(path: string): string {
  return path.split("/").filter(Boolean).pop() ?? "/";
}

/** Chemin affiché, le dossier personnel abrégé en `~`. */
export function shortPath(path: string, home: string | null): string {
  if (home && (path === home || path.startsWith(`${home}/`))) {
    return `~${path.slice(home.length)}`;
  }
  return path;
}

/** Refus au survol d'un dossier non inscriptible. */
export function deniedText(target: DropTarget, user: string | null): string {
  const owner = target.owner.user ?? String(target.owner.uid ?? "?");
  const group = target.owner.group ?? String(target.owner.gid ?? "?");
  const who = user ? `L'utilisateur ${user}` : "Le compte de la liaison";
  return `Propriétaire ${owner}:${group}, droits ${target.permissions}. ${who} ne peut pas y écrire.`;
}

export function planTitle(plan: DropPlan, home: string | null): string {
  const where =
    home !== null && plan.target === `${home}/.ssh`
      ? "dans ~/.ssh"
      : "sur le serveur";
  return `Déposer ${counted(plan.dropped, "élément", "éléments")} ${where}`;
}

export function itemDetail(item: DropItem): string {
  if (item.kind === "file") return "fichier";
  return `${files(item.files)} · ${counted(item.dirs, "sous-dossier", "sous-dossiers")}`;
}

/** Phrase de fusion des dossiers déjà présents sur le serveur. */
export function mergeText(items: DropItem[]): string | null {
  const merged = items.filter((item) => item.merge).map((item) => item.name);
  if (merged.length === 0) return null;
  const names = merged.join(", ");
  return merged.length === 1
    ? `${names} existe déjà sur le serveur : les contenus seront fusionnés.`
    : `${names} existent déjà sur le serveur : les contenus seront fusionnés.`;
}

export function ignoredTitle(group: IgnoredGroup): string {
  switch (group.reason) {
    case "symlink":
      return counted(group.count, "lien symbolique", "liens symboliques");
    case "unreadable":
      return counted(group.count, "élément illisible", "éléments illisibles");
    case "special":
      return counted(group.count, "élément spécial", "éléments spéciaux");
  }
}

export function ignoredWhy(group: IgnoredGroup): string {
  switch (group.reason) {
    case "symlink":
      return group.count === 1
        ? "jamais suivi, comme dans l'explorateur"
        : "jamais suivis, comme dans l'explorateur";
    case "unreadable":
      return "droits de lecture insuffisants sur cette machine";
    case "special":
      return "ni fichier ni dossier (socket, périphérique…)";
  }
}

export function refusedWhy(refused: Refused): string {
  switch (refused.reason) {
    case "typeConflict":
      return refused.dir
        ? "dossier local, mais un fichier du même nom existe sur le serveur"
        : "fichier local, mais un dossier du même nom existe sur le serveur";
    case "symlinkOnServer":
      return "un lien symbolique porte ce nom sur le serveur : jamais suivi ni remplacé";
    case "authorizedKeys":
      return "écraser ce fichier par dépôt contournerait les vérifications de l'éditeur.";
  }
}

/** Fichiers réellement envoyés selon le choix pour les existants. */
export function sentCount(plan: DropPlan, policy: ExistingPolicy): number {
  return policy === "skip" ? plan.files - plan.existing.length : plan.files;
}

export function policyText(plan: DropPlan, policy: ExistingPolicy): string {
  const one = plan.existing.length === 1;
  const existing = one
    ? "Le fichier du serveur"
    : `Les ${files(plan.existing.length)} du serveur`;
  if (policy === "replace") {
    return `${existing} ${one ? "est remplacé" : "sont remplacés"}. Confirmation GO / NO GO.`;
  }
  const sent = sentCount(plan, "skip");
  return `${existing} ${one ? "reste intact" : "restent intacts"}. ${files(sent)} ${sent === 1 ? "est envoyé" : "sont envoyés"}.`;
}

/** Libellé du bouton d'envoi. */
export function sendLabel(plan: DropPlan, policy: ExistingPolicy): string {
  if (policy === "replace" && plan.existing.length > 0) {
    return `Écraser ${files(plan.existing.length)}…`;
  }
  return `Envoyer ${files(sentCount(plan, policy))}`;
}

/** Durée estimée d'un envoi : « près de 9 min ». */
export function estimate(bytes: number, rate: number): string {
  const seconds = bytes / rate;
  if (seconds < 60) return "moins d'une minute";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `près de ${minutes} min`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return `près de ${hours} h${rest > 0 ? ` ${String(rest).padStart(2, "0")}` : ""}`;
}

export interface Warning {
  tag: string;
  title: string;
  text: string;
  acknowledge: string;
}

/** Avertissement de la très grosse arborescence ; `rate` : débit récent. */
export function largeWarning(plan: DropPlan, rate: number | null): Warning {
  const n = files(plan.files);
  const beyond =
    plan.files > 2 * LARGE_FILES
      ? `soit plus du double du seuil de ${count(LARGE_FILES)}`
      : `au-delà du seuil de ${count(LARGE_FILES)}`;
  const duration =
    rate !== null && rate > 0
      ? `L'envoi peut durer ${estimate(plan.bytes, rate)} à ${formatBytes(rate)}/s. `
      : "";
  return {
    tag: "Très grosse arborescence",
    title: `${n}, ${beyond}.`,
    text: `${duration}Une coupure de liaison suspend la file : il faudra la reprendre à la main.`,
    acknowledge: `Je confirme l'envoi de ${n}.`,
  };
}

export function sshWarning(): Warning {
  return {
    tag: "Destination sensible · ~/.ssh",
    title: "~/.ssh gouverne l'accès SSH à ce serveur.",
    text: "Une clé ou un fichier config déposé ici peut changer qui se connecte, ou casser la reconnexion d'Atlas. authorized_keys est exclu de ce chemin.",
    acknowledge: "Je comprends le risque pour l'accès SSH.",
  };
}

export function failureText(failure: DropFailure): string {
  const texts: Record<FailureReason, string> = {
    permissionDenied: "Permission refusée sur le serveur",
    changed: "Modifié pendant l'envoi",
    localUnreadable: "Illisible sur cette machine",
    typeConflict: "Type différent sur le serveur",
    symlinkOnServer: "Lien symbolique sur le serveur",
    network: "Connexion interrompue",
    other: failure.message ?? "Échec de l'envoi",
  };
  return texts[failure.reason];
}

/** Sous-dossier d'un groupe d'avancement (`""` : fichiers à la racine). */
export function groupName(name: string): string {
  return name === "" ? "fichiers à la racine" : `${name}/`;
}
