<script setup lang="ts">
/**
 * Panneau « Profils exposés » (planche IX) : interrupteur par profil, puis
 * périmètre du profil sélectionné (dossiers accessibles, familles de
 * services). Un profil non exposé garde son périmètre, grisé.
 */
import { computed, ref, watch } from "vue";
import type { ServiceFamilies } from "../../bindings/ServiceFamilies";
import { SERVICE_LABEL } from "../../mcpText";
import { useConnectionStore } from "../../stores/connection";
import { useMcpStore } from "../../stores/mcp";
import { useProfilesStore } from "../../stores/profiles";
import AppButton from "../ui/AppButton.vue";
import AppIcon from "../ui/AppIcon.vue";
import AppSwitch from "../ui/AppSwitch.vue";
import IconButton from "../ui/IconButton.vue";
import PanelCard from "../ui/PanelCard.vue";
import StatusIcon from "../ui/StatusIcon.vue";

const mcp = useMcpStore();
const profiles = useProfilesStore();
const connection = useConnectionStore();

const FAMILIES = Object.keys(SERVICE_LABEL) as (keyof ServiceFamilies)[];
const NOT_EXPOSED = "Profil non exposé";

const linkedId = computed(() =>
  connection.hasSession ? connection.profileId : null,
);
const exposedCount = computed(
  () => profiles.profiles.filter((p) => mcp.access(p.id).exposed).length,
);

/** Profil dont le périmètre est affiché : celui de la liaison par défaut. */
const selectedId = ref<string | null>(null);
watch(
  () => profiles.profiles,
  (list) => {
    if (!list.some((p) => p.id === selectedId.value)) {
      selectedId.value =
        list.find((p) => p.id === linkedId.value)?.id ??
        profiles.preferred?.id ??
        null;
    }
  },
  { immediate: true },
);

const selected = computed(() => profiles.byId(selectedId.value));
const access = computed(() =>
  selected.value ? mcp.access(selected.value.id) : null,
);
const off = computed(() => !access.value?.exposed);

const draft = ref("");
const error = ref<string | null>(null);
const adding = ref(false);

function select(id: string) {
  selectedId.value = id;
  draft.value = "";
  error.value = null;
}

async function add() {
  const id = selected.value?.id;
  const folder = draft.value.trim();
  if (!id || off.value || folder === "" || adding.value) return;
  adding.value = true;
  error.value = await mcp.addFolder(id, folder);
  adding.value = false;
  if (error.value === null) draft.value = "";
}

function onInput() {
  error.value = null;
}
</script>

<template>
  <PanelCard data-testid="mcp-profiles">
    <template #kicker>Profils exposés</template>
    <template #aside>
      <span class="caps" data-testid="mcp-exposed-count"
        >{{ exposedCount }} sur {{ profiles.profiles.length }}</span
      >
    </template>

    <p class="intro">
      Claude n'agit que sur le profil auquel Atlas est connecté, et seulement
      s'il est exposé ici.
    </p>

    <p v-if="profiles.profiles.length === 0" class="intro">
      Aucun profil : créez-en un dans l'onglet Profils.
    </p>

    <div v-else class="table">
      <div class="row head caps" aria-hidden="true">
        <span>Profil</span><span>Liaison</span><span class="right">Exposé</span>
      </div>
      <div
        v-for="p in profiles.profiles"
        :key="p.id"
        class="row"
        :class="{ selected: p.id === selectedId }"
        data-testid="mcp-profile-row"
      >
        <button
          type="button"
          class="pick"
          :aria-pressed="p.id === selectedId"
          @click="select(p.id)"
        >
          <span class="name">{{ p.name }}</span>
          <span class="endpoint">{{ p.user }}@{{ p.host }}</span>
        </button>
        <span class="caps linked" :class="{ hidden: p.id !== linkedId }">
          <StatusIcon name="disc" />Connecté
        </span>
        <span class="right">
          <AppSwitch
            :model-value="mcp.access(p.id).exposed"
            :label="`Exposé · ${p.name}`"
            hide-label
            :disabled="mcp.settings === null"
            @update:model-value="mcp.setExposed(p.id, $event)"
          />
        </span>
      </div>
    </div>

    <div
      v-if="selected && access"
      class="scope"
      :class="{ off }"
      role="group"
      aria-labelledby="mcp-scope-title"
      data-testid="mcp-scope"
    >
      <div class="scope-head">
        <span id="mcp-scope-title" class="caps scope-title"
          >Périmètre · {{ selected.name }}</span
        >
        <span v-if="off" class="caps subtle">Non exposé</span>
      </div>

      <p v-if="off" class="off-notice" role="status">
        <AppIcon name="info" />Exposez le profil pour régler son périmètre.
      </p>

      <div class="scope-body">
        <p class="label">Dossiers accessibles</p>
        <ul class="folders" data-testid="mcp-folders">
          <li v-for="folder in access.folders" :key="folder">
            <span class="folder">{{ folder }}</span>
            <IconButton
              icon="remove"
              :label="`Retirer ${folder}`"
              :unavailable="off ? NOT_EXPOSED : null"
              @click="mcp.removeFolder(selected.id, folder)"
            />
          </li>
          <li class="excluded">
            <span class="folder"
              >~/.ssh <span class="subtle">· toujours exclu</span></span
            >
            <span class="lock" role="img" aria-label="Non retirable">
              <AppIcon name="lock" />
            </span>
          </li>
        </ul>

        <form class="add" @submit.prevent="add">
          <label class="label" for="mcp-add-folder">Ajouter un dossier</label>
          <div class="add-row">
            <input
              id="mcp-add-folder"
              v-model="draft"
              type="text"
              placeholder="/srv/www"
              spellcheck="false"
              autocomplete="off"
              :disabled="off"
              :aria-invalid="error !== null"
              aria-describedby="mcp-add-folder-error"
              data-testid="mcp-add-folder"
              @input="onInput"
            />
            <AppButton type="submit" :disabled="off || adding">
              Ajouter
            </AppButton>
          </div>
          <p
            v-if="error"
            id="mcp-add-folder-error"
            class="error"
            role="alert"
            data-testid="mcp-folder-error"
          >
            <StatusIcon name="triangle" />{{ error }}
          </p>
        </form>

        <p class="label">Services visibles</p>
        <div class="families">
          <label v-for="family in FAMILIES" :key="family" class="family">
            <input
              type="checkbox"
              :checked="access.services[family]"
              :disabled="off"
              :data-testid="`mcp-service-${family}`"
              @change="
                mcp.setService(
                  selected.id,
                  family,
                  ($event.target as HTMLInputElement).checked,
                )
              "
            />
            {{ SERVICE_LABEL[family] }}
          </label>
        </div>
      </div>
    </div>
  </PanelCard>
</template>

<style scoped>
.intro {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
}

.table {
  border: var(--border-width) solid var(--color-border);
}

.row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto calc(var(--sp-8) - var(--sp-3));
  align-items: center;
  gap: var(--sp-3);
  min-height: var(--row-height);
  padding: 0 var(--sp-3);
}

.row + .row {
  border-top: var(--border-width) solid var(--color-border);
}

.row.head {
  min-height: var(--button-height-compact);
  background: var(--color-surface-raised);
  color: var(--color-text-muted);
}

.row.selected {
  background: var(--color-selection);
  box-shadow: inset var(--border-width-accent) 0 0 var(--color-action);
}

.right {
  justify-self: end;
}

.pick {
  display: flex;
  align-items: baseline;
  gap: var(--sp-3);
  min-width: 0;
  height: 100%;
  padding: 0;
  background: none;
  border: none;
  color: var(--color-text);
  text-align: left;
  cursor: pointer;
}

.name {
  font-family: var(--font-title);
  font-size: var(--fs-lg);
}

.endpoint {
  overflow: hidden;
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.linked {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  color: var(--color-success);
  white-space: nowrap;
}

.linked.hidden {
  visibility: hidden;
}

.scope {
  padding: var(--sp-3) var(--sp-4) var(--sp-4);
  background: var(--color-field);
  border: var(--border-width) solid var(--color-border);
}

.scope.off {
  border-style: dashed;
}

.scope-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--sp-3);
  margin-bottom: var(--sp-3);
}

.scope-title {
  color: var(--color-text-muted);
}

.subtle {
  color: var(--color-text-subtle);
}

.off-notice {
  display: flex;
  align-items: baseline;
  gap: var(--sp-2);
  margin: 0 0 var(--sp-3);
  padding: var(--sp-2) var(--sp-3);
  background: var(--color-surface);
  border: var(--border-width) solid var(--color-border-strong);
  font-size: var(--fs-sm);
}

.off-notice :deep(.icon) {
  color: var(--color-text-muted);
}

.scope.off .scope-body {
  opacity: var(--opacity-frozen);
}

.scope-body {
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
}

.label {
  margin: 0;
  font-size: var(--fs-sm);
  font-weight: 600;
}

.folders {
  margin: 0 0 var(--sp-2);
  padding: 0;
  list-style: none;
  background: var(--color-surface);
  border: var(--border-width) solid var(--color-border);
  font-family: var(--font-mono);
  font-size: var(--fs-data);
}

.folders li {
  display: grid;
  grid-template-columns: minmax(0, 1fr) var(--icon-button-size);
  align-items: center;
  gap: var(--sp-2);
  min-height: var(--button-height-compact);
  padding: 0 var(--sp-2) 0 var(--sp-3);
}

.folders li + li {
  border-top: var(--border-width) solid var(--color-border);
}

.folder {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.excluded {
  color: var(--color-text-muted);
}

.lock {
  display: inline-flex;
  justify-content: center;
  color: var(--color-text-subtle);
}

.add {
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
  margin-bottom: var(--sp-2);
}

.add-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: var(--sp-2);
}

.error {
  display: flex;
  align-items: baseline;
  gap: var(--sp-2);
  margin: 0;
  color: var(--color-danger-text);
  font-size: var(--fs-sm);
}

.error :deep(.icon) {
  color: var(--color-danger);
}

.families {
  display: flex;
  flex-wrap: wrap;
  gap: var(--sp-2) var(--sp-5);
}

.family {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  font-size: var(--fs-sm);
  cursor: pointer;
}
</style>
