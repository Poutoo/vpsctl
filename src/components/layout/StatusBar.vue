<script setup lang="ts">
/**
 * Barre d'état : système du serveur pendant une liaison, repère « Claude
 * connecté », version de l'application.
 */
import { computed, onMounted, ref } from "vue";
import { appVersion } from "../../api/app";
import { serverSummary } from "../../serverSummary";
import { useConnectionStore } from "../../stores/connection";
import ClaudeIndicator from "./ClaudeIndicator.vue";

const connection = useConnectionStore();
const version = ref<string | null>(null);

onMounted(async () => {
  try {
    version.value = await appVersion();
  } catch {
    version.value = null;
  }
});

const summary = computed(() => {
  const info = connection.serverInfo;
  if (!connection.isConnected || !info) return null;
  return serverSummary(info);
});
</script>

<template>
  <footer class="status-bar">
    <span class="summary" data-testid="status-summary">
      <template v-if="connection.isConnected">{{ summary ?? "" }}</template>
      <template v-else>
        Empreintes mémorisées dans les profils · connexion par clé uniquement
      </template>
    </span>
    <span class="end">
      <ClaudeIndicator />
      <span v-if="version">Atlas {{ version }}</span>
    </span>
  </footer>
</template>

<style scoped>
.status-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-4);
  padding: var(--sp-1) var(--sp-4);
  background: var(--color-bg);
  border-top: var(--border-width) solid var(--color-border);
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--fs-xs);
  white-space: nowrap;
}

.end {
  display: inline-flex;
  flex-shrink: 0;
  align-items: center;
  gap: var(--sp-2);
}

.summary {
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
