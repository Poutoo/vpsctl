<script setup lang="ts">
/**
 * Panneau « Accès pour Claude » (planche IX) : interrupteur, ce qui est
 * permis ou jamais permis, canal indisponible et clients reliés.
 */
import { computed } from "vue";
import { clientLabel, clockTime, mcpBadge } from "../../mcpText";
import { useMcpStore } from "../../stores/mcp";
import AppButton from "../ui/AppButton.vue";
import AppIcon from "../ui/AppIcon.vue";
import AppSwitch from "../ui/AppSwitch.vue";
import PanelCard from "../ui/PanelCard.vue";
import StatusIcon from "../ui/StatusIcon.vue";

const mcp = useMcpStore();

const badge = computed(() =>
  mcp.status ? mcpBadge(mcp.status.state, mcp.clients.length) : null,
);

const enabled = computed({
  get: () => mcp.enabled,
  set: (value: boolean) => void mcp.setEnabled(value),
});
</script>

<template>
  <PanelCard data-testid="mcp-access">
    <template #kicker>Accès pour Claude</template>
    <template #aside>
      <span
        v-if="badge"
        class="caps badge"
        :class="badge.tone"
        role="status"
        data-testid="mcp-badge"
      >
        <StatusIcon :name="badge.shape" />{{ badge.text }}
      </span>
    </template>

    <AppSwitch
      v-model="enabled"
      label="Autoriser Claude à consulter ce serveur via Atlas"
      :disabled="mcp.settings === null"
      :busy-label="
        mcp.toggling ? (enabled ? 'Désactivation' : 'Activation') : null
      "
    />
    <p class="intro">
      Claude Desktop ou Claude Code passent par Atlas ouvert : la liaison SSH,
      les garde-fous et les confirmations restent dans Atlas. Aucun port réseau
      n'est ouvert.
    </p>

    <div
      v-if="mcp.status?.state === 'unavailable'"
      class="alert"
      role="alert"
      data-testid="mcp-unavailable"
    >
      <StatusIcon class="alert-shape" name="triangle" />
      <p class="alert-text">{{ mcp.status.message }}</p>
      <AppButton size="compact" @click="mcp.retry()">Réessayer</AppButton>
    </div>

    <div class="scope">
      <section class="list">
        <h3 class="caps list-title allowed">Permis</h3>
        <ul>
          <li><AppIcon name="check" />État de la liaison et profil connecté</li>
          <li><AppIcon name="check" />Périmètre d'accès du profil</li>
          <li class="later">
            <StatusIcon name="reading" />
            <span>
              Lecture des dossiers et des services
              <span class="mono later-tag">· prochaine version</span>
            </span>
          </li>
        </ul>
      </section>
      <section class="list">
        <h3 class="caps list-title">Jamais</h3>
        <ul>
          <li>
            <AppIcon name="never" /><span><code>~/.ssh</code> et les clés</span>
          </li>
          <li><AppIcon name="never" />Profils non exposés</li>
          <li><AppIcon name="never" />Commande arbitraire</li>
          <li><AppIcon name="never" />Écriture sans GO / NO GO dans Atlas</li>
        </ul>
      </section>
    </div>

    <div v-if="mcp.connected" class="clients">
      <p class="caps clients-title">
        Clients reliés · {{ mcp.clients.length }}
      </p>
      <ul class="client-list" data-testid="mcp-clients">
        <li
          v-for="client in mcp.clients"
          :key="`${client.name}-${client.since}`"
        >
          <StatusIcon class="client-shape" name="disc" />
          <span>{{ clientLabel(client) }}</span>
          <span class="subtle">·</span>
          <span class="muted">depuis {{ clockTime(client.since) }}</span>
        </li>
      </ul>
    </div>
  </PanelCard>
</template>

<style scoped>
.badge {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  white-space: nowrap;
}

.badge.muted {
  color: var(--color-text-muted);
}

.badge.warning {
  color: var(--color-warning);
}

.badge.success {
  color: var(--color-success);
}

.badge.danger {
  color: var(--color-danger-text);
}

.badge.danger :deep(.icon) {
  color: var(--color-danger);
}

.intro {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
}

/* Canal indisponible : triangle et contour rouges, texte lisible. */
.alert {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: start;
  gap: var(--sp-3);
  padding: var(--sp-2) var(--sp-3);
  background: var(--color-danger-tint);
  border: var(--border-width) solid var(--color-danger);
  font-size: var(--fs-sm);
}

.alert-shape {
  margin-top: var(--sp-1);
  color: var(--color-danger);
}

.alert-text {
  margin: 0;
}

.scope {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--sp-3);
}

.list {
  padding: var(--sp-3);
  background: var(--color-field);
  border: var(--border-width) solid var(--color-border);
}

.list-title {
  margin: 0 0 var(--sp-2);
  color: var(--color-text-muted);
}

.list-title.allowed {
  color: var(--color-success);
}

.list ul {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  margin: 0;
  padding: 0;
  list-style: none;
  font-size: var(--fs-sm);
}

.list li {
  display: flex;
  align-items: baseline;
  gap: var(--sp-2);
}

.list li :deep(.icon) {
  flex-shrink: 0;
  color: var(--color-text-subtle);
}

.list:first-child li :deep(.icon) {
  color: var(--color-success);
}

/* Réservé à une prochaine version : grisé, cercle pointillé. */
.list li.later,
.list li.later :deep(.icon) {
  color: var(--color-text-subtle);
}

.later-tag {
  font-size: var(--fs-xs);
  white-space: nowrap;
}

code {
  font-family: var(--font-mono);
}

.clients-title {
  margin: 0 0 var(--sp-2);
  color: var(--color-text-muted);
}

.client-list {
  margin: 0;
  padding: 0;
  list-style: none;
  background: var(--color-field);
  border: var(--border-width) solid var(--color-border);
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
}

.client-list li {
  display: flex;
  align-items: center;
  gap: var(--sp-2);
  min-height: var(--button-height-compact);
  padding: 0 var(--sp-3);
}

.client-list li + li {
  border-top: var(--border-width) solid var(--color-border);
}

.client-shape {
  color: var(--color-success);
}

.muted {
  color: var(--color-text-muted);
}

.subtle {
  color: var(--color-text-subtle);
}
</style>
