<script setup lang="ts">
/**
 * Onglet Claude des Réglages (planche IX) : accès, installation, profils
 * exposés et journal. `#journal` dans l'adresse (repère de la barre d'état)
 * amène la vue sur le journal.
 */
import { nextTick, onMounted, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { SECTIONS } from "../../navigation";
import { useConnectionStore } from "../../stores/connection";
import { useMcpStore } from "../../stores/mcp";
import PageHeader from "../layout/PageHeader.vue";
import AppButton from "../ui/AppButton.vue";
import McpAccessPanel from "./McpAccessPanel.vue";
import McpInstallPanel from "./McpInstallPanel.vue";
import McpJournalPanel from "./McpJournalPanel.vue";
import McpProfilesPanel from "./McpProfilesPanel.vue";
import SettingsTabs from "./SettingsTabs.vue";

const connection = useConnectionStore();
const mcp = useMcpStore();
const route = useRoute();
const kicker = `${SECTIONS.find((s) => s.route === "settings")?.numeral} · Claude`;

const journal = ref<InstanceType<typeof McpJournalPanel> | null>(null);

async function showJournal() {
  if (route.hash !== "#journal") return;
  await nextTick();
  (journal.value?.$el as HTMLElement | undefined)?.scrollIntoView({
    block: "start",
  });
}

onMounted(async () => {
  await mcp.refresh();
  await showJournal();
});
watch(() => route.fullPath, showJournal);
</script>

<template>
  <div class="claude">
    <PageHeader :kicker="kicker" title="Réglages">
      <AppButton v-if="!connection.hasSession" :to="{ name: 'connect' }">
        Retour à la connexion
      </AppButton>
      <SettingsTabs current="claude" />
    </PageHeader>

    <div class="grid">
      <McpAccessPanel class="access" />
      <McpProfilesPanel class="profiles" />
      <McpInstallPanel class="install" />
      <McpJournalPanel ref="journal" class="journal" />
    </div>
  </div>
</template>

<style scoped>
.claude {
  display: flex;
  flex-direction: column;
  gap: var(--sp-5);
}

.grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  grid-template-areas:
    "access profiles"
    "install profiles"
    "journal journal";
  gap: var(--sp-5);
  align-items: start;
}

.access {
  grid-area: access;
}

.profiles {
  grid-area: profiles;
}

.install {
  grid-area: install;
}

.journal {
  grid-area: journal;
  scroll-margin-top: var(--sp-4);
}

/* Une colonne : à deux colonnes étroites, les listes et le journal deviennent illisibles. */
@media (max-width: 1100px) {
  .grid {
    grid-template-columns: minmax(0, 1fr);
    grid-template-areas: "access" "profiles" "install" "journal";
  }
}
</style>
