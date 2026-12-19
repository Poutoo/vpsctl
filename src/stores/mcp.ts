import { computed, ref } from "vue";
import { defineStore } from "pinia";
import { errorMessage, toAppError } from "../api/errors";
import * as api from "../api/mcp";
import type { JournalEntry } from "../bindings/JournalEntry";
import type { McpInstall } from "../bindings/McpInstall";
import type { McpSettings } from "../bindings/McpSettings";
import type { McpStatus } from "../bindings/McpStatus";
import type { ProfileAccess } from "../bindings/ProfileAccess";
import type { ServiceFamilies } from "../bindings/ServiceFamilies";
import { useNotify } from "../composables/useNotify";
import { DEFAULT_ACCESS, folderError } from "../mcpText";

/** Entrées gardées par le backend (`mcp::journal::MAX_ENTRIES`). */
export const JOURNAL_MAX = 5_000;

/**
 * Accès pour Claude : statut du canal et clients reliés (événement
 * `mcp-status`), réglages par profil, journal des appels (événement
 * `mcp-journal`, entrée ajoutée en tête). Initialisé au lancement pour le
 * repère de la barre d'état.
 */
export const useMcpStore = defineStore("mcp", () => {
  const { notify } = useNotify();

  const status = ref<McpStatus | null>(null);
  const settings = ref<McpSettings | null>(null);
  const install = ref<McpInstall | null>(null);
  const journal = ref<JournalEntry[]>([]);
  const toggling = ref(false);
  let listening: Promise<void> | null = null;

  const enabled = computed(() => settings.value?.enabled ?? false);
  const clients = computed(() => status.value?.clients ?? []);
  const connected = computed(() => status.value?.state === "connected");

  function access(profileId: string): ProfileAccess {
    return settings.value?.profiles[profileId] ?? DEFAULT_ACCESS;
  }

  function failed(title: string, error: unknown) {
    notify({ tone: "error", title, message: errorMessage(toAppError(error)) });
  }

  /** Lit l'état et écoute ses changements, une seule fois. */
  function initialize(): Promise<void> {
    listening ??= (async () => {
      await api.onMcpStatus((next) => (status.value = next));
      await api.onMcpJournal((entry) => {
        journal.value = [entry, ...journal.value].slice(0, JOURNAL_MAX);
      });
      const [nextStatus, nextSettings, entries] = await Promise.all([
        api.mcpStatus(),
        api.mcpSettings(),
        api.mcpJournal(),
      ]);
      status.value = nextStatus;
      settings.value = nextSettings;
      journal.value = entries;
    })().catch(() => {
      listening = null;
    });
    return listening;
  }

  /** Relit les réglages (un profil supprimé perd son entrée) et l'installation. */
  async function refresh() {
    await initialize();
    try {
      const [nextSettings, nextInstall] = await Promise.all([
        api.mcpSettings(),
        api.mcpInstall(),
      ]);
      settings.value = nextSettings;
      install.value = nextInstall;
    } catch (error) {
      failed("Réglages de Claude illisibles", error);
    }
  }

  async function setEnabled(value: boolean) {
    if (toggling.value || !settings.value) return;
    toggling.value = true;
    try {
      status.value = await api.setMcpEnabled(value);
      settings.value = { ...settings.value, enabled: value };
    } catch (error) {
      failed("Réglage non enregistré", error);
    } finally {
      toggling.value = false;
    }
  }

  async function retry() {
    try {
      status.value = await api.retryMcp();
    } catch (error) {
      failed("Canal local indisponible", error);
    }
  }

  async function save(request: () => Promise<McpSettings>) {
    try {
      settings.value = await request();
    } catch (error) {
      failed("Réglage non enregistré", error);
    }
  }

  function setExposed(profileId: string, exposed: boolean) {
    return save(() => api.setMcpExposed(profileId, exposed));
  }

  function setService(
    profileId: string,
    family: keyof ServiceFamilies,
    value: boolean,
  ) {
    const services = { ...access(profileId).services, [family]: value };
    return save(() => api.setMcpServices(profileId, services));
  }

  function removeFolder(profileId: string, folder: string) {
    const folders = access(profileId).folders.filter((f) => f !== folder);
    return save(() => api.setMcpFolders(profileId, folders));
  }

  /** Ajoute un dossier ; renvoie la raison d'un refus, à afficher sous le champ. */
  async function addFolder(
    profileId: string,
    folder: string,
  ): Promise<string | null> {
    const folders = [...access(profileId).folders, folder];
    try {
      settings.value = await api.setMcpFolders(profileId, folders);
      return null;
    } catch (error) {
      const appError = toAppError(error);
      if (appError.kind === "InvalidInput") {
        return folderError(appError.message, folder);
      }
      failed("Réglage non enregistré", error);
      return null;
    }
  }

  async function clearJournal() {
    try {
      await api.clearMcpJournal();
      journal.value = [];
    } catch (error) {
      failed("Journal non effacé", error);
    }
  }

  return {
    status,
    settings,
    install,
    journal,
    toggling,
    enabled,
    clients,
    connected,
    access,
    initialize,
    refresh,
    setEnabled,
    retry,
    setExposed,
    setService,
    addFolder,
    removeFolder,
    clearJournal,
  };
});
