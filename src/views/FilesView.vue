<script setup lang="ts">
/**
 * Explorateur de fichiers du VPS (SFTP). Le chemin affiché est porté par la
 * route (`/files/home/deploy` ; `/files` = racine) ; la première visite part
 * du dossier personnel. Création et renommage se saisissent dans la liste.
 * Avec `?edition`, le chemin est celui d'un fichier ouvert dans l'éditeur,
 * qui remplace la liste. Les fichiers et dossiers glissés depuis le poste
 * se déposent dans le dossier affiché ou sur la ligne d'un sous-dossier.
 */
import { ContextMenuRoot, ContextMenuTrigger } from "reka-ui";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { onDragDrop, type DragEvent } from "../api/drop";
import { errorMessage, toAppError } from "../api/errors";
import type { FileEntry } from "../bindings/FileEntry";
import DropDialog from "../components/features/DropDialog.vue";
import FileEditor from "../components/features/FileEditor.vue";
import FileItinerary from "../components/features/FileItinerary.vue";
import type { FileAction } from "../components/features/FileMenu.vue";
import FileTable, { type Draft } from "../components/features/FileTable.vue";
import FolderMenu, {
  type FolderAction,
} from "../components/features/FolderMenu.vue";
import TransferPanel from "../components/features/TransferPanel.vue";
import PageHeader from "../components/layout/PageHeader.vue";
import AppButton from "../components/ui/AppButton.vue";
import AppIcon from "../components/ui/AppIcon.vue";
import FilterField from "../components/ui/FilterField.vue";
import FilterNoMatch from "../components/ui/FilterNoMatch.vue";
import IconButton from "../components/ui/IconButton.vue";
import StateMessage from "../components/ui/StateMessage.vue";
import { formatElapsed, useElapsed } from "../composables/useElapsed";
import {
  useFileActions,
  type DraftOutcome,
} from "../composables/useFileActions";
import { useNotify } from "../composables/useNotify";
import { baseName, deniedText, shortPath } from "../dropText";
import { useTransferActions } from "../composables/useTransferActions";
import { matchesFilter } from "../listFilter";
import { isDirLike, parentPath, pathFromSegments } from "../remoteFiles";
import { useConnectionStore } from "../stores/connection";
import { useDropStore } from "../stores/drop";
import { editorRoute, filesRoute, useFilesStore } from "../stores/files";
import { useProfilesStore } from "../stores/profiles";
import { useTransfersStore } from "../stores/transfers";

const route = useRoute();
const router = useRouter();
const files = useFilesStore();
const connection = useConnectionStore();
const profiles = useProfilesStore();
const { notify } = useNotify();
const actions = useFileActions();
const transferActions = useTransferActions();
const transfers = useTransfersStore();
const drop = useDropStore();

const server = computed(
  () => profiles.byId(connection.profileId)?.name ?? "VPS",
);

const routePath = computed(() => {
  const raw = route.params.path;
  const segments = Array.isArray(raw) ? raw : raw ? [raw] : [];
  return pathFromSegments(segments);
});

/** Fichier ouvert dans l'éditeur, à la place de la liste. */
const editing = computed(() => route.query.edition !== undefined);

// Dossier personnel connu même après un rechargement sur une route directe :
// il sert au refus immédiat de supprimer ou renommer le dossier personnel.
void files.ensureHome().catch(() => undefined);

/** Entrée à sélectionner à l'arrivée dans le dossier (retour au parent). */
let selectOnArrival: string | null = null;

watch(
  [routePath, () => route.query.depart],
  async ([path, depart]) => {
    // LOS : la liste reste figée sur le dernier dossier lu.
    if (connection.lost || editing.value) return;
    if (depart === "personnel") {
      try {
        await router.replace(filesRoute(await files.ensureHome()));
      } catch (raw) {
        notify({
          tone: "error",
          title: "Dossier personnel introuvable",
          message: errorMessage(toAppError(raw)),
        });
        await router.replace(filesRoute("/"));
      }
      return;
    }
    const select = selectOnArrival;
    selectOnArrival = null;
    await files.open(path, select ?? undefined);
  },
  { immediate: true },
);

/**
 * Ouvre un dossier. Ignoré pendant une lecture : un seul dossier à la fois,
 * la liste affichée étant celle du dossier précédent.
 */
function navigate(path: string) {
  if (files.loading || connection.lost) return;
  if (path === files.path) {
    void files.refresh();
    return;
  }
  void router.push(filesRoute(path));
}

function openEntry(entry: FileEntry) {
  navigate(entry.path);
}

function editEntry(entry: FileEntry) {
  if (connection.lost) return;
  void router.push(editorRoute(entry.path));
}

/** Fermeture de l'éditeur : retour au dossier, le fichier sélectionné. */
function closeEditor() {
  const parent = parentPath(routePath.value);
  if (parent === null) return;
  selectOnArrival = routePath.value;
  void router.push(filesRoute(parent));
}

function goUp() {
  if (files.loading || connection.lost) return;
  const current = files.path;
  const parent = current === null ? null : parentPath(current);
  if (parent === null) return;
  selectOnArrival = current;
  navigate(parent);
}

// --- Saisie d'un nom (création, renommage) -------------------------------------

const draft = ref<Draft | null>(null);
const draftError = ref<string | null>(null);
const draftBusy = ref(false);

function startDraft(next: Draft) {
  // Pendant l'ouverture d'un autre dossier, la liste affichée est périmée.
  if (draftBusy.value || files.navigating) return;
  // L'élément créé doit rester visible, quel que soit son nom.
  if (next.mode === "create") files.filter = "";
  draftError.value = null;
  draft.value = next;
}

function cancelDraft() {
  if (draftBusy.value) return;
  draft.value = null;
  draftError.value = null;
}

async function commitDraft(name: string) {
  const current = draft.value;
  if (!current || draftBusy.value) return;
  draftBusy.value = true;
  draftError.value = null;
  let outcome: DraftOutcome;
  try {
    if (current.mode === "create") {
      outcome = await actions.create(current.kind, name);
    } else {
      const entry = files.entries.find((e) => e.path === current.path);
      outcome = entry
        ? await actions.rename(entry, name)
        : { error: "Cet élément n'existe plus." };
    }
  } finally {
    draftBusy.value = false;
  }
  // Renommé hors du filtre : le filtre est vidé pour que l'élément reste visible.
  if (outcome === "done" && !matchesFilter([name], files.filter)) {
    files.filter = "";
  }
  if (outcome === "done" || outcome === "cancelled") draft.value = null;
  else draftError.value = outcome.error;
}

// Changement de dossier : une saisie en cours n'a plus d'objet.
watch(
  () => files.path,
  () => {
    draft.value = null;
    draftError.value = null;
  },
);

// Entrée renommée disparue de la liste (relue entre-temps) : la saisie n'a
// plus d'objet.
watch(
  () => files.entries,
  (entries) => {
    const current = draft.value;
    if (
      current?.mode === "rename" &&
      !draftBusy.value &&
      !entries.some((entry) => entry.path === current.path)
    ) {
      draft.value = null;
      draftError.value = null;
    }
  },
);

/** Le dossier affiché accepte une création. */
const canCreate = computed(
  () =>
    files.path !== null &&
    files.error === null &&
    !files.loading &&
    !connection.lost,
);

// --- Menu du dossier (clic droit dans une zone vide) -------------------------

function onFolderAction(action: FolderAction) {
  if (!canCreate.value) return;
  switch (action) {
    case "createDir":
      startDraft({ mode: "create", kind: "dir" });
      break;
    case "createFile":
      startDraft({ mode: "create", kind: "file" });
      break;
    case "upload":
      void transferActions.upload();
      break;
  }
}

/** Action choisie dans le menu de l'état « Dossier vide », lancée à sa fermeture. */
let pendingFolderAction: FolderAction | null = null;

function chooseEmptyAction(action: FolderAction) {
  pendingFolderAction = action;
}

/**
 * Menu de l'état « Dossier vide » refermé : l'action part après le rendu,
 * une fois le piège à focus du menu retiré (la saisie du nom prend le focus).
 */
function onEmptyMenuOpen(open: boolean) {
  if (open) return;
  setTimeout(() => {
    const chosen = pendingFolderAction;
    pendingFolderAction = null;
    if (chosen) onFolderAction(chosen);
  }, 0);
}

// --- Actions d'une entrée ------------------------------------------------------

function onAction(entry: FileEntry, action: FileAction) {
  // Pendant l'ouverture d'un autre dossier, la liste affichée est périmée :
  // seule la copie du chemin reste possible.
  const blocked = files.navigating || files.busy[entry.path] || connection.lost;
  if (blocked && action !== "copyPath") return;
  switch (action) {
    case "open":
      if (isDirLike(entry)) openEntry(entry);
      break;
    case "edit":
      editEntry(entry);
      break;
    case "rename":
      startDraft({ mode: "rename", path: entry.path });
      break;
    case "copyPath":
      void actions.copyPath(entry);
      break;
    case "delete":
      void actions.remove(entry);
      break;
    case "download":
      void transferActions.download(entry);
      break;
  }
}

const loadingElapsed = useElapsed(computed(() => files.loadingSince));

const countLabel = computed(() => {
  const count = files.entries.length;
  const label = count === 1 ? "1 entrée" : `${count} entrées`;
  const shown = files.shown.length;
  return shown === count ? label : `${shown} sur ${label}`;
});

const table = ref<InstanceType<typeof FileTable> | null>(null);

// --- Dépôt depuis le poste ----------------------------------------------------

const listing = ref<HTMLElement | null>(null);

/** Sous-dossier sous le pointeur, ou `null` (dossier affiché). */
function rowAt(x: number, y: number): string | null {
  const element = document.elementFromPoint(x, y);
  return (
    element?.closest("[data-drop-dir]")?.getAttribute("data-drop-dir") ?? null
  );
}

function onDrag(event: DragEvent) {
  if (editing.value) return;
  switch (event.type) {
    case "enter":
    case "over":
      drop.over(rowAt(event.x, event.y), event.x, event.y);
      break;
    case "drop":
      void drop.drop(event.paths, rowAt(event.x, event.y));
      break;
    case "leave":
      drop.leave();
      break;
  }
}

let stopDrag: (() => void) | null = null;
let unmounted = false;

onMounted(async () => {
  const stop = await onDragDrop(onDrag);
  if (unmounted) stop();
  else stopDrag = stop;
});

onBeforeUnmount(() => {
  unmounted = true;
  stopDrag?.();
  drop.leave();
});

const hover = computed(() => (editing.value ? null : drop.hover));
const hoverDenied = computed(() => drop.denied(hover.value?.target ?? null));

/** Étiquette de la cible : position et textes. */
const callout = computed(() => {
  const current = hover.value;
  if (!current) return null;
  const name = baseName(current.path);
  const rect = listing.value?.getBoundingClientRect();
  const style =
    current.zone === "row" && rect
      ? {
          left: "var(--sp-6)",
          top: `calc(${current.y - rect.top}px + var(--sp-5))`,
        }
      : { left: "50%", bottom: "var(--sp-7)", transform: "translateX(-50%)" };
  if (hoverDenied.value && current.target) {
    const user = profiles.byId(connection.profileId)?.user ?? null;
    return {
      denied: true,
      style,
      tag: "Dépôt refusé · non inscriptible",
      title: `${name} n'est pas inscriptible.`,
      text: deniedText(current.target, user),
    };
  }
  return {
    denied: false,
    style,
    tag:
      current.zone === "row" ? "Zone de dépôt · sous-dossier" : "Zone de dépôt",
    title: `Déposer dans ${name}`,
    text: shortPath(current.path, files.home),
  };
});

/** Titre de l'erreur de lecture, selon sa cause. */
const errorTitle = computed(() => {
  switch (files.error?.kind) {
    case "PermissionDenied":
      return "Accès refusé";
    case "NotFound":
      return "Dossier introuvable";
    default:
      return "Lecture impossible";
  }
});
</script>

<template>
  <div v-if="editing" class="files editing">
    <FileEditor
      :path="routePath"
      :server="server"
      @navigate="(path) => router.push(filesRoute(path))"
      @close="closeEditor"
    />
    <TransferPanel v-if="transfers.items.length > 0" />
  </div>
  <div v-else class="files">
    <PageHeader section="files" title="Fichiers">
      <AppButton
        :disabled="!canCreate"
        @click="startDraft({ mode: 'create', kind: 'dir' })"
      >
        Nouveau dossier
      </AppButton>
      <AppButton
        :disabled="!canCreate"
        @click="startDraft({ mode: 'create', kind: 'file' })"
      >
        Nouveau fichier
      </AppButton>
      <AppButton
        variant="primary"
        :disabled="!canCreate"
        @click="transferActions.upload()"
      >
        <AppIcon name="upload" />
        Téléverser
      </AppButton>
    </PageHeader>

    <div class="route">
      <FileItinerary
        v-if="files.path !== null"
        class="itinerary"
        :path="files.path"
        :server="server"
        :busy="files.loading || connection.lost"
        :frozen-at="files.frozenAt"
        @navigate="navigate"
      />
      <FilterField
        v-model="files.filter"
        label="Filtrer le dossier"
        :shortcut-enabled="draft === null"
        @leave="table?.focus()"
      />
    </div>

    <section
      ref="listing"
      class="listing"
      :class="{
        frozen: connection.lost,
        'drop-zone': hover?.zone === 'list' && !hoverDenied,
        'drop-refused': hover?.zone === 'list' && hoverDenied,
      }"
      aria-label="Dossier"
      :aria-busy="files.loading"
      data-testid="files-listing"
    >
      <StateMessage
        v-if="files.error"
        tone="error"
        kicker="Lecture impossible"
        :kicker-detail="files.path ?? undefined"
        :title="errorTitle"
        class="message"
      >
        {{ errorMessage(files.error) }}
        <template #actions>
          <AppButton
            v-if="files.path !== null && files.path !== '/'"
            @click="goUp"
          >
            Remonter
          </AppButton>
          <AppButton @click="files.refresh()">Réessayer</AppButton>
        </template>
      </StateMessage>

      <ContextMenuRoot
        v-else-if="
          files.loadedPath !== null && files.entries.length === 0 && !draft
        "
        @update:open="onEmptyMenuOpen"
      >
        <ContextMenuTrigger as-child>
          <StateMessage
            kicker="0 entrée"
            :kicker-detail="files.loadedPath"
            title="Dossier vide"
            class="message"
          >
            Ce dossier ne contient aucun élément, caché ou non. Clic droit pour
            en créer un ou téléverser un fichier.
          </StateMessage>
        </ContextMenuTrigger>
        <FolderMenu
          :path="files.loadedPath"
          :can-create="canCreate"
          @action="chooseEmptyAction"
          @close-auto-focus="(event) => event.preventDefault()"
        />
      </ContextMenuRoot>

      <FileTable
        v-else
        ref="table"
        class="table"
        :class="{ stale: files.navigating }"
        :entries="files.shown"
        :siblings="files.entries"
        :query="files.filter"
        :selected="files.selected"
        :sort="files.sort"
        :busy="files.busy"
        :list-key="files.loadedPath ?? ''"
        :draft="draft"
        :draft-error="draftError"
        :draft-busy="draftBusy"
        :folder="files.path ?? '/'"
        :can-create="canCreate"
        :drop-path="hover?.zone === 'row' ? hover.path : null"
        :drop-denied="hoverDenied"
        @select="(path) => (files.selected = path)"
        @open="openEntry"
        @up="goUp"
        @sort="files.setSort"
        @action="onAction"
        @folder-action="onFolderAction"
        @commit-draft="commitDraft"
        @cancel-draft="cancelDraft"
        @edit-draft="draftError = null"
      >
        <template #empty>
          <FilterNoMatch
            :total="files.entries.length"
            :query="files.filter"
            @clear="files.filter = ''"
          />
        </template>
      </FileTable>

      <footer class="status">
        <span class="mono path" :title="files.path ?? ''">{{
          files.path ?? "—"
        }}</span>
        <span v-if="loadingElapsed !== null" class="mono probing" role="status">
          Lecture · {{ formatElapsed(loadingElapsed, "ms") }}
        </span>
        <span v-else-if="!files.error" class="mono count">{{
          countLabel
        }}</span>
        <IconButton
          icon="refresh"
          label="Actualiser le dossier"
          :unavailable="
            connection.lost
              ? 'liaison perdue'
              : files.loading
                ? 'lecture en cours'
                : null
          "
          @click="files.refresh()"
        />
      </footer>

      <div
        v-if="callout"
        class="callout"
        :class="{ denied: callout.denied }"
        :style="callout.style"
        role="status"
        data-testid="drop-callout"
      >
        <span class="caps callout-tag">
          <AppIcon :name="callout.denied ? 'lock' : 'download'" />
          {{ callout.tag }}
        </span>
        <strong class="callout-title">{{ callout.title }}</strong>
        <span class="callout-text" :class="{ mono: !callout.denied }">{{
          callout.text
        }}</span>
      </div>
    </section>

    <TransferPanel v-if="transfers.items.length > 0" />
    <DropDialog />
  </div>
</template>

<style scoped>
/* Itinéraire, puis le filtre du dossier à sa droite. */
.route {
  display: flex;
  align-items: center;
  gap: var(--sp-3);
}

.route .itinerary {
  flex: 1;
  min-width: 0;
}

.route > :last-child {
  flex-shrink: 0;
  margin-left: auto;
}

/* Écran plein cadre : la liste occupe la hauteur disponible et défile seule. */
.files {
  display: flex;
  flex-direction: column;
  gap: var(--sp-4);
  height: 100%;
  padding: var(--sp-6);
}

/* L'éditeur gère ses propres marges. */
.files.editing {
  gap: 0;
  padding: 0;
}

.files.editing > :first-child {
  flex: 1;
  min-height: 0;
}

.listing {
  position: relative;
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
  background: var(--color-surface);
  border: var(--border-width) solid var(--color-border);
}

.table {
  flex: 1;
}

/* Dépôt dans le dossier affiché : cadre ambre autour de la liste. */
.listing.drop-zone {
  border-color: var(--color-action);
  box-shadow: inset 0 0 0 var(--border-width) var(--color-action);
}

.listing.drop-refused {
  border-color: var(--color-border-strong);
}

/* Étiquette de la cible : ce qui sera fait au relâcher. */
.callout {
  position: absolute;
  z-index: var(--z-menu);
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  width: var(--drop-callout-width);
  max-width: calc(100% - 2 * var(--sp-4));
  padding: var(--sp-3);
  background: var(--color-surface-raised);
  border: var(--border-width) solid var(--color-action);
  box-shadow: var(--shadow-overlay);
  pointer-events: none;
}

.callout.denied {
  border-color: var(--color-border-strong);
}

.callout-tag {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  color: var(--color-action);
}

.denied .callout-tag {
  color: var(--color-text-muted);
}

.callout-title {
  font-size: var(--fs-md);
}

.callout-text {
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
  overflow-wrap: anywhere;
}

.callout-text.mono {
  font-family: var(--font-mono);
}

/* LOS : rien n'est effacé, contour pointillé et contenu atténué. */
.listing.frozen {
  border-style: dashed;
  border-color: var(--color-border-strong);
}

.listing.frozen > :not(.status) {
  opacity: var(--opacity-frozen);
}

/* État vide ou d'erreur : défile dans le cadre si la hauteur manque. */
.message {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
}

/* Lecture d'un autre dossier : l'ancien contenu reste, atténué. */
.stale {
  opacity: 0.6;
  transition: opacity var(--dur-fast) var(--ease-out);
}

/*
 * Pendant la lecture, l'ancienne liste ne réagit plus à la souris. Sur la
 * zone défilante et non sur son conteneur : Reka UI pose un
 * `pointer-events: auto` en ligne sur ce dernier, qui l'emporterait.
 */
.stale :deep(.scroller) {
  pointer-events: none;
}

.listing[aria-busy="true"] {
  cursor: progress;
}

.status {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  gap: var(--sp-4);
  min-height: var(--row-height);
  padding: 0 var(--sp-2) 0 var(--sp-4);
  background: var(--color-surface-raised);
  border-top: var(--border-width) solid var(--color-border);
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
}

.path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.probing {
  color: var(--color-warning);
}
</style>
