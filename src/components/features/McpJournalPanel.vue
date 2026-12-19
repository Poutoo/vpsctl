<script setup lang="ts">
/**
 * Panneau « Journal » (planche IX) : un appel de Claude par ligne, la plus
 * récente en haut, filtres par profil et par résultat, effacement par
 * GO / NO GO. Une entrée arrivée pendant l'affichage apparaît en fondu.
 */
import { computed, ref } from "vue";
import type { JournalEntry } from "../../bindings/JournalEntry";
import { useConfirm } from "../../composables/useConfirm";
import {
  ALL,
  OUTCOME_LABEL,
  callDuration,
  filterJournal,
  journalCount,
  journalTime,
  trivialArguments,
  type OutcomeFilter,
} from "../../mcpText";
import { useMcpStore } from "../../stores/mcp";
import { useProfilesStore } from "../../stores/profiles";
import AppButton from "../ui/AppButton.vue";
import AppIcon from "../ui/AppIcon.vue";
import AppTooltip from "../ui/AppTooltip.vue";
import DataTable from "../ui/DataTable.vue";
import StateMessage from "../ui/StateMessage.vue";
import StatusIcon from "../ui/StatusIcon.vue";

const mcp = useMcpStore();
const profiles = useProfilesStore();
const { confirm } = useConfirm();

const profileFilter = ref<string>(ALL);
const outcomeFilter = ref<OutcomeFilter>(ALL);

const total = computed(() => mcp.journal.length);
const visible = computed(() =>
  filterJournal(mcp.journal, profileFilter.value, outcomeFilter.value),
);

/** Clé stable d'une entrée (sans identifiant) : ses données, puis un rang en cas d'égalité. */
const rows = computed(() => {
  const seen = new Map<string, number>();
  return visible.value.map((entry) => {
    const base = `${entry.at}:${entry.client}:${entry.tool}:${entry.durationMs}`;
    const rank = seen.get(base) ?? 0;
    seen.set(base, rank + 1);
    return { key: `${base}:${rank}`, entry };
  });
});

const now = new Date();

function profileLabel(entry: JournalEntry): string {
  return entry.profileName ?? "—";
}

async function clear() {
  const confirmed = await confirm({
    title: "Effacer le journal de Claude ?",
    items: [
      {
        tone: "danger",
        label:
          total.value === 1
            ? "L'entrée est supprimée de ce poste. Cette action est définitive."
            : `Les ${journalCount(total.value, total.value)} sont supprimées de ce poste. Cette action est définitive.`,
      },
    ],
    consequences: [],
    confirmLabel: "Effacer le journal",
    danger: true,
  });
  if (confirmed) await mcp.clearJournal();
}
</script>

<template>
  <section
    class="panel"
    aria-labelledby="mcp-journal-title"
    data-testid="mcp-journal"
  >
    <header class="banner">
      <span id="mcp-journal-title" class="caps kicker">Journal</span>
      <div class="tools">
        <span class="select">
          <select
            v-model="profileFilter"
            aria-label="Filtrer par profil"
            data-testid="mcp-filter-profile"
          >
            <option :value="ALL">Tous les profils</option>
            <option v-for="p in profiles.profiles" :key="p.id" :value="p.id">
              {{ p.name }}
            </option>
          </select>
          <AppIcon name="chevron-down" />
        </span>
        <span class="select">
          <select
            v-model="outcomeFilter"
            aria-label="Filtrer par résultat"
            data-testid="mcp-filter-outcome"
          >
            <option :value="ALL">Tous les résultats</option>
            <option value="ok">Réussies</option>
            <option value="refused">Refusées</option>
            <option value="error">En erreur</option>
          </select>
          <AppIcon name="chevron-down" />
        </span>
        <AppButton
          variant="danger"
          size="compact"
          :disabled="total === 0"
          data-testid="mcp-journal-clear"
          @click="clear"
        >
          Effacer le journal
        </AppButton>
      </div>
    </header>

    <StateMessage
      v-if="total === 0"
      class="empty"
      kicker="0 entrée"
      title="Aucune action de Claude pour l'instant."
    />

    <DataTable v-else aria-label="Journal des actions de Claude">
      <thead>
        <tr>
          <th class="col-time">Heure</th>
          <th class="col-client">Client</th>
          <th class="col-profile">Profil</th>
          <th class="col-tool">Outil</th>
          <th>Arguments</th>
          <th class="col-outcome">Résultat</th>
          <th class="col-duration right">Durée</th>
        </tr>
      </thead>
      <TransitionGroup name="row-in" tag="tbody">
        <tr
          v-for="{ key, entry } in rows"
          :key="key"
          data-testid="mcp-journal-row"
        >
          <td class="muted">{{ journalTime(entry.at, now) }}</td>
          <td class="truncate ui">{{ entry.client }}</td>
          <td class="truncate" :class="{ subtle: entry.profileName === null }">
            {{ profileLabel(entry) }}
          </td>
          <td class="truncate">{{ entry.tool }}</td>
          <td class="truncate muted">
            <span v-if="trivialArguments(entry.arguments)">{{
              entry.arguments
            }}</span>
            <AppTooltip v-else :text="entry.arguments" side="top">
              <span
                class="args"
                tabindex="0"
                :aria-label="`Arguments : ${entry.arguments}`"
                >{{ entry.arguments }}</span
              >
            </AppTooltip>
          </td>
          <td data-testid="mcp-outcome">
            <AppTooltip
              :text="entry.detail ?? ''"
              side="top"
              :disabled="entry.detail === null"
            >
              <span
                class="outcome"
                :class="entry.outcome"
                :tabindex="entry.detail === null ? undefined : 0"
              >
                <StatusIcon v-if="entry.outcome === 'ok'" name="disc" />
                <AppIcon v-else-if="entry.outcome === 'refused'" name="never" />
                <StatusIcon v-else name="triangle" />
                <span class="caps outcome-label">{{
                  OUTCOME_LABEL[entry.outcome]
                }}</span>
                <span v-if="entry.detail" class="cause"
                  >· {{ entry.detail }}</span
                >
              </span>
            </AppTooltip>
          </td>
          <td class="muted right">{{ callDuration(entry.durationMs) }}</td>
        </tr>
      </TransitionGroup>
    </DataTable>

    <footer class="footer">
      <span>
        Conservé 30 jours sur ce poste, 5 000 entrées au plus. Le contenu
        renvoyé à Claude n'est jamais enregistré.
      </span>
      <span
        v-if="total > 0"
        class="mono count"
        data-testid="mcp-journal-count"
        >{{ journalCount(visible.length, total) }}</span
      >
    </footer>
  </section>
</template>

<style scoped>
.panel {
  min-width: 0;
  background: var(--color-surface);
  border: var(--border-width) solid var(--color-border);
}

.banner {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-2) var(--sp-3);
  min-height: var(--row-height);
  padding: var(--sp-1) var(--sp-3) var(--sp-1) var(--sp-4);
  background: var(--color-surface-raised);
  border-bottom: var(--border-width) solid var(--color-border);
}

.kicker {
  color: var(--color-text-muted);
}

.tools {
  display: flex;
  align-items: center;
  gap: var(--sp-2);
}

.select {
  position: relative;
  display: inline-flex;
  align-items: center;
}

.select select {
  height: var(--button-height-compact);
  padding: 0 calc(var(--sp-3) + var(--sp-4)) 0 var(--sp-3);
  appearance: none;
  background: var(--color-field);
  border: var(--border-width) solid var(--color-border-strong);
  border-radius: var(--r-1);
  color: var(--color-text);
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
  cursor: pointer;
}

.select select:hover {
  border-color: var(--color-text-subtle);
}

.select :deep(.icon) {
  position: absolute;
  right: var(--sp-2);
  color: var(--color-text-muted);
  pointer-events: none;
}

.empty {
  padding: var(--sp-6) var(--sp-5);
}

/* Largeurs fixes : « 17/12 09:05 », « atlas_status », « 3012 ms » sans coupure. */
.col-time {
  width: calc(2 * var(--sp-8));
}

.col-client {
  width: 15%;
}

.col-profile {
  width: 12%;
}

.col-tool {
  width: calc(2 * var(--sp-8) + var(--sp-5));
}

.col-outcome {
  width: 24%;
}

.col-duration {
  width: calc(var(--sp-8) + var(--sp-6));
}

.right {
  text-align: right;
}

.ui {
  font-family: var(--font-ui);
}

.subtle {
  color: var(--color-text-subtle);
}

.args {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
}

.outcome {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.outcome :deep(.icon) {
  margin-right: var(--sp-2);
}

.outcome.ok :deep(.icon),
.outcome.ok .outcome-label {
  color: var(--color-success);
}

.outcome.refused :deep(.icon),
.outcome.refused .outcome-label {
  color: var(--color-warning);
}

.outcome.error :deep(.icon) {
  color: var(--color-danger);
}

.outcome.error .outcome-label {
  color: var(--color-danger-text);
}

.outcome-label {
  font-weight: 600;
}

.cause {
  margin-left: var(--sp-2);
  color: var(--color-text-muted);
  font-family: var(--font-ui);
  font-size: var(--fs-sm);
}

.footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-1) var(--sp-4);
  min-height: var(--button-height-compact);
  padding: var(--sp-1) var(--sp-4);
  border-top: var(--border-width) solid var(--color-border);
  color: var(--color-text-subtle);
  font-size: var(--fs-sm);
}

.count {
  font-size: var(--fs-xs);
}
</style>
