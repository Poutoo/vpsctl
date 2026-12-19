<script setup lang="ts">
/**
 * Repère « Claude connecté » de la barre d'état (planche IX), présent tant
 * qu'un client Claude est relié. Infobulle : un client par ligne ; clic :
 * Réglages › Claude, vue sur le journal.
 */
import {
  TooltipContent,
  TooltipPortal,
  TooltipRoot,
  TooltipTrigger,
} from "reka-ui";
import { computed } from "vue";
import { useRouter } from "vue-router";
import { clientLabel, clockTime, markerText } from "../../mcpText";
import { useMcpStore } from "../../stores/mcp";
import StatusIcon from "../ui/StatusIcon.vue";

const mcp = useMcpStore();
const router = useRouter();

const count = computed(() => mcp.clients.length);

function openJournal() {
  void router.push({
    name: "settings",
    params: { tab: "claude" },
    hash: "#journal",
  });
}
</script>

<template>
  <TooltipRoot v-if="mcp.connected">
    <TooltipTrigger as-child>
      <button
        type="button"
        class="marker caps"
        :aria-label="`Claude connecté, ${count} ${count > 1 ? 'clients' : 'client'}. Ouvrir le journal`"
        data-testid="claude-indicator"
        @click="openJournal"
      >
        <StatusIcon class="shape" name="disc" />{{ markerText(count) }}
      </button>
    </TooltipTrigger>
    <TooltipPortal>
      <!-- Décalage en px imposé par Reka UI (nombre) : égal à --sp-2. -->
      <TooltipContent
        class="app-tooltip claude-tooltip"
        side="top"
        align="end"
        :side-offset="8"
      >
        <span
          v-for="client in mcp.clients"
          :key="`${client.name}-${client.since}`"
          class="claude-tooltip-client"
        >
          <StatusIcon class="claude-tooltip-shape" name="disc" />
          {{ clientLabel(client) }}
          <span class="claude-tooltip-since"
            >· depuis {{ clockTime(client.since) }}</span
          >
        </span>
        <span class="claude-tooltip-open">Ouvrir le journal</span>
      </TooltipContent>
    </TooltipPortal>
  </TooltipRoot>
  <span v-if="mcp.connected" class="separator" aria-hidden="true">·</span>
</template>

<style scoped>
.marker {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  padding: 0 var(--sp-1);
  background: none;
  border: none;
  border-radius: var(--r-1);
  color: var(--color-text-muted);
  cursor: pointer;
  transition:
    background-color var(--dur-fast) var(--ease-out),
    color var(--dur-fast) var(--ease-out);
}

.marker:hover,
.marker[data-state="delayed-open"],
.marker[data-state="instant-open"] {
  background: var(--color-surface-hover);
  color: var(--color-text);
}

.shape {
  color: var(--color-success);
}

.separator {
  color: var(--color-border-strong);
}
</style>

<!-- Non scoped : contenu rendu par Reka UI dans un portail (voir AppTooltip). -->
<style>
.claude-tooltip {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  max-width: none;
  padding: var(--sp-2) var(--sp-3);
  font-family: var(--font-mono);
  white-space: nowrap;
}

.claude-tooltip-client {
  display: flex;
  align-items: center;
  gap: var(--sp-2);
}

.claude-tooltip-shape {
  color: var(--color-success);
}

.claude-tooltip-since {
  color: var(--color-text-muted);
}

.claude-tooltip-open {
  margin-top: var(--sp-1);
  padding-top: var(--sp-1);
  border-top: var(--border-width) solid var(--color-border);
  color: var(--color-action);
  font-family: var(--font-ui);
}
</style>
