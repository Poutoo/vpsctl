<script setup lang="ts">
/**
 * Panneau « Installation » (planche IX) : commande Claude Code et extrait
 * Claude Desktop à copier, chemin du relais `atlas-mcp`.
 */
import { computed } from "vue";
import { copyText } from "../../api/local";
import { errorMessage, toAppError } from "../../api/errors";
import { useNotify } from "../../composables/useNotify";
import { installSystem } from "../../mcpText";
import { useMcpStore } from "../../stores/mcp";
import AppIcon from "../ui/AppIcon.vue";
import AppTooltip from "../ui/AppTooltip.vue";
import NoticeBox from "../ui/NoticeBox.vue";
import PanelCard from "../ui/PanelCard.vue";

const mcp = useMcpStore();
const { notify } = useNotify();

const windows = navigator.userAgent.includes("Windows");
const install = computed(() => mcp.install);
const system = computed(() =>
  install.value ? installSystem(install.value, windows) : null,
);

async function copy(text: string, detail: string) {
  try {
    await copyText(text);
    notify({ tone: "success", title: "Commande copiée", detail });
  } catch (error) {
    notify({
      tone: "error",
      title: "Copie impossible",
      message: errorMessage(toAppError(error)),
    });
  }
}
</script>

<template>
  <PanelCard data-testid="mcp-install">
    <template #kicker>Installation</template>
    <template #aside>
      <span v-if="system" class="caps">{{ system }}</span>
    </template>

    <p class="intro">
      Ajoutez Atlas comme serveur MCP dans Claude, une seule fois par poste.
    </p>

    <template v-if="install">
      <NoticeBox
        v-if="install.appImage"
        tone="warning"
        title="Lancé depuis une AppImage"
      >
        Le chemin change à chaque démarrage. Installez le paquet .deb pour un
        chemin stable.
      </NoticeBox>

      <NoticeBox
        v-if="install.program === null"
        tone="warning"
        title="atlas-mcp introuvable"
      >
        Le relais n'est pas à côté d'Atlas. Réinstallez Atlas depuis son
        installateur.
      </NoticeBox>

      <template v-else>
        <div class="field">
          <label class="label" for="mcp-claude-code">Claude Code</label>
          <div class="copy-row">
            <input
              id="mcp-claude-code"
              type="text"
              readonly
              spellcheck="false"
              :value="install.claudeCode ?? ''"
              data-testid="mcp-claude-code"
            />
            <AppTooltip text="Copier" side="top">
              <button
                type="button"
                class="copy"
                aria-label="Copier la commande Claude Code"
                data-testid="mcp-copy-code"
                @click="
                  copy(install.claudeCode ?? '', 'Claude Code · claude mcp add')
                "
              >
                <AppIcon name="copy" />
              </button>
            </AppTooltip>
          </div>
        </div>

        <div class="field">
          <p class="label">Claude Desktop</p>
          <div class="copy-row top">
            <pre
              class="snippet"
              aria-label="Extrait à ajouter dans claude_desktop_config.json"
              data-testid="mcp-claude-desktop"
              >{{ install.claudeDesktop }}</pre>
            <AppTooltip text="Copier" side="top">
              <button
                type="button"
                class="copy"
                aria-label="Copier l'extrait Claude Desktop"
                data-testid="mcp-copy-desktop"
                @click="
                  copy(
                    install.claudeDesktop ?? '',
                    'Claude Desktop · claude_desktop_config.json',
                  )
                "
              >
                <AppIcon name="copy" />
              </button>
            </AppTooltip>
          </div>
          <p class="hint">
            À ajouter dans <code>claude_desktop_config.json</code>, puis
            redémarrer Claude Desktop.
          </p>
        </div>

        <div class="program">
          <span class="caps program-label">Programme</span>
          <span class="mono program-path" data-testid="mcp-program">{{
            install.program
          }}</span>
        </div>
      </template>
    </template>
  </PanelCard>
</template>

<style scoped>
.intro {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
}

.field {
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
}

.label {
  margin: 0;
  font-size: var(--fs-sm);
  font-weight: 600;
}

.copy-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) var(--row-height);
  align-items: center;
  gap: var(--sp-2);
}

.copy-row.top {
  align-items: start;
}

.copy-row input {
  min-width: 0;
  font-size: var(--fs-sm);
  text-overflow: ellipsis;
}

.copy {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: var(--row-height);
  height: var(--row-height);
  padding: 0;
  background: none;
  border: var(--border-width) solid var(--color-border-strong);
  border-radius: var(--r-1);
  color: var(--color-text-muted);
  cursor: pointer;
  transition:
    background-color var(--dur-fast) var(--ease-out),
    color var(--dur-fast) var(--ease-out);
}

.copy:hover {
  background: var(--color-surface-hover);
  color: var(--color-text);
}

.snippet {
  min-width: 0;
  margin: 0;
  overflow-x: auto;
  padding: var(--sp-2) var(--sp-3);
  background: var(--color-field);
  border: var(--border-width) solid var(--color-border);
  border-radius: var(--r-1);
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
}

.hint {
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
}

code {
  font-family: var(--font-mono);
}

.program {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  align-items: baseline;
  gap: var(--sp-3);
  padding-top: var(--sp-3);
  border-top: var(--border-width) solid var(--color-border);
}

.program-label {
  color: var(--color-text-muted);
}

.program-path {
  font-size: var(--fs-sm);
  overflow-wrap: anywhere;
}
</style>
