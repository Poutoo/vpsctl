<script setup lang="ts">
/**
 * Fenêtre du dépôt (Planche VIII) : analyse en cours (parcours du poste,
 * puis vérification sur le serveur), puis synthèse avant envoi. Échap ou
 * « Annuler » arrêtent tout ; rien n'est envoyé avant le bouton d'envoi.
 */
import {
  DialogContent,
  DialogDescription,
  DialogOverlay,
  DialogPortal,
  DialogRoot,
  DialogTitle,
} from "reka-ui";
import { computed } from "vue";
import { useRouter } from "vue-router";
import type { DropPlan } from "../../bindings/DropPlan";
import type { Refused } from "../../bindings/Refused";
import {
  count,
  files as filesText,
  ignoredTitle,
  ignoredWhy,
  itemDetail,
  largeWarning,
  mergeText,
  planTitle,
  policyText,
  refusedWhy,
  sendLabel,
  sshWarning,
} from "../../dropText";
import { formatBytes, formatModified } from "../../format";
import { useDropStore } from "../../stores/drop";
import { editorRoute, useFilesStore } from "../../stores/files";
import { useTransfersStore } from "../../stores/transfers";
import AppButton from "../ui/AppButton.vue";
import AppIcon from "../ui/AppIcon.vue";
import StatusIcon from "../ui/StatusIcon.vue";

const drop = useDropStore();
const files = useFilesStore();
const transfers = useTransfersStore();
const router = useRouter();

/** Conflits listés avant « et N autres ». */
const SHOWN_CONFLICTS = 3;

const dialog = computed(() => drop.dialog);
const plan = computed<DropPlan | null>(() => dialog.value?.plan ?? null);
const open = computed(() => dialog.value !== null && !drop.confirming);

function onOpenChange(next: boolean) {
  if (!next) drop.close();
}

const scanTitle = computed(() => {
  const n = dialog.value?.localPaths.length ?? 0;
  return `Analyse de ${n} ${n === 1 ? "élément" : "éléments"}…`;
});

const scanPercent = computed(() => {
  const current = dialog.value;
  if (!current || current.step === "local" || current.total === 0) return 0;
  return Math.floor((current.checked / current.total) * 100);
});

const warnings = computed(() => {
  const current = plan.value;
  if (!current) return [];
  const list = [];
  if (current.large) {
    list.push({
      key: "large" as const,
      ...largeWarning(current, transfers.lastRate),
    });
  }
  if (current.ssh) list.push({ key: "ssh" as const, ...sshWarning() });
  return list;
});

const ignoredCount = computed(
  () => plan.value?.ignored.reduce((sum, group) => sum + group.count, 0) ?? 0,
);

const conflicts = computed(
  () => plan.value?.existing.slice(0, SHOWN_CONFLICTS) ?? [],
);

function stamp(size: number, modified: number | null): string {
  const date = modified === null ? "" : ` · ${formatModified(modified)}`;
  return `${formatBytes(size)}${date}`;
}

function acknowledged(key: "large" | "ssh"): boolean {
  return key === "large"
    ? (dialog.value?.largeAck ?? false)
    : (dialog.value?.sshAck ?? false);
}

function toggle(key: "large" | "ssh") {
  const current = dialog.value;
  if (!current) return;
  if (key === "large") current.largeAck = !current.largeAck;
  else current.sshAck = !current.sshAck;
}

/** authorized_keys : se modifie dans l'éditeur, avec ses vérifications. */
function editAuthorizedKeys(refused: Refused) {
  const target = plan.value?.target;
  if (!target) return;
  drop.close();
  void router.push(editorRoute(`${target}/${refused.path}`));
}

const sendText = computed(() =>
  plan.value && dialog.value ? sendLabel(plan.value, dialog.value.policy) : "",
);

const overwriting = computed(
  () =>
    dialog.value?.policy === "replace" &&
    (plan.value?.existing.length ?? 0) > 0,
);
</script>

<template>
  <DialogRoot :open="open" @update:open="onOpenChange">
    <DialogPortal>
      <DialogOverlay class="overlay" />
      <DialogContent
        v-if="dialog"
        class="dialog"
        data-testid="drop-dialog"
        :data-phase="dialog.phase"
      >
        <header class="banner" :class="{ caution: warnings.length > 0 }">
          <span class="caps kicker">
            <template v-if="dialog.phase === 'scan'">
              <StatusIcon name="reading" /> Analyse en cours
            </template>
            <template v-else-if="warnings.length > 0">
              <StatusIcon name="triangle" /> Dépôt · Synthèse
            </template>
            <template v-else>
              <AppIcon name="download" /> Dépôt · Synthèse
            </template>
          </span>
          <span class="caps aside">{{
            dialog.phase === "scan" ? "Avant synthèse" : "Avant envoi"
          }}</span>
        </header>

        <!-- Analyse ----------------------------------------------------------->
        <div v-if="dialog.phase === 'scan'" class="body">
          <DialogTitle class="title">{{ scanTitle }}</DialogTitle>
          <p class="dest mono">{{ dialog.target }}</p>
          <ol class="phases">
            <li class="phase" data-testid="drop-phase-local">
              <span class="phase-text">
                <strong>Parcours local</strong>
                <span class="mono detail"
                  >{{ count(dialog.found) }}
                  {{
                    dialog.found === 1 ? "élément trouvé" : "éléments trouvés"
                  }}
                  · {{ count(dialog.ignored) }}
                  {{ dialog.ignored === 1 ? "ignoré" : "ignorés" }}</span
                >
              </span>
              <span
                class="caps tag"
                :class="dialog.step === 'local' ? 'running' : 'done'"
              >
                <StatusIcon
                  :name="dialog.step === 'local' ? 'half' : 'check'"
                />
                {{ dialog.step === "local" ? "En cours" : "Terminé" }}
              </span>
            </li>
            <li class="phase" data-testid="drop-phase-remote">
              <span class="phase-text">
                <strong>Vérification sur le serveur</strong>
                <span class="mono detail"
                  >conflits, types et droits dans {{ dialog.target }}</span
                >
              </span>
              <span
                class="caps tag"
                :class="dialog.step === 'remote' ? 'running' : 'waiting'"
              >
                <StatusIcon
                  :name="dialog.step === 'remote' ? 'half' : 'circle'"
                />
                {{ dialog.step === "remote" ? "En cours" : "En attente" }}
              </span>
            </li>
          </ol>
          <div
            class="meter"
            role="progressbar"
            :aria-valuenow="scanPercent"
            aria-valuemin="0"
            aria-valuemax="100"
          >
            <span class="meter-fill" :style="{ width: `${scanPercent}%` }" />
          </div>
          <p class="mono detail meter-text">
            <template v-if="dialog.step === 'remote'">
              {{ count(dialog.checked) }} sur
              {{ filesText(dialog.total) }} examinés · {{ scanPercent }} %
            </template>
            <template v-else>Parcours du poste…</template>
          </p>
          <DialogDescription class="note">
            Rien n'est envoyé pendant l'analyse. La synthèse s'ouvre ensuite.
          </DialogDescription>
        </div>

        <!-- Synthèse ---------------------------------------------------------->
        <div v-else-if="plan" class="body">
          <DialogTitle class="title">{{
            planTitle(plan, files.home)
          }}</DialogTitle>
          <DialogDescription class="dest mono">{{
            plan.target
          }}</DialogDescription>

          <dl class="stats">
            <div class="stat">
              <dt class="caps">Fichiers</dt>
              <dd class="mono" data-testid="drop-files">
                {{ count(plan.files) }}
              </dd>
            </div>
            <div class="stat">
              <dt class="caps">Dossiers</dt>
              <dd class="mono" data-testid="drop-dirs">
                {{ count(plan.dirs) }}
              </dd>
            </div>
            <div class="stat">
              <dt class="caps">Taille</dt>
              <dd class="mono" data-testid="drop-bytes">
                {{ formatBytes(plan.bytes) }}
              </dd>
            </div>
          </dl>

          <ul v-if="plan.items.length > 0" class="items">
            <li
              v-for="item in plan.items"
              :key="item.name"
              class="item"
              data-testid="drop-item"
            >
              <AppIcon
                :name="item.kind === 'dir' ? 'folder' : 'file'"
                class="kind"
                :class="item.kind"
              />
              <span class="mono name">{{ item.name }}</span>
              <span class="mono detail">{{ itemDetail(item) }}</span>
              <span class="mono size">{{ formatBytes(item.bytes) }}</span>
            </li>
          </ul>

          <p
            v-if="mergeText(plan.items)"
            class="merge"
            data-testid="drop-merge"
          >
            <span class="caps">Fusion de dossiers</span> ·
            {{ mergeText(plan.items) }}
          </p>

          <section
            v-if="plan.refused.length > 0"
            class="block"
            data-testid="drop-refused"
          >
            <h3 class="caps block-title">
              Refusés · {{ count(plan.refused.length) }} · ni ignorables ni
              écrasables
            </h3>
            <ul class="lines">
              <li
                v-for="refused in plan.refused"
                :key="refused.path"
                class="line"
                :data-reason="refused.reason"
              >
                <StatusIcon name="unavailable" class="line-shape" />
                <span class="line-text">
                  <span class="mono">{{ refused.path }}</span>
                  <span class="why">· {{ refusedWhy(refused) }}</span>
                </span>
                <button
                  v-if="refused.reason === 'authorizedKeys'"
                  type="button"
                  class="link"
                  @click="editAuthorizedKeys(refused)"
                >
                  Modifier dans l'éditeur
                </button>
              </li>
            </ul>
          </section>

          <section
            v-if="plan.ignored.length > 0"
            class="block"
            data-testid="drop-ignored"
          >
            <h3 class="caps block-title">
              Éléments ignorés · {{ count(ignoredCount) }}
            </h3>
            <ul class="lines">
              <li
                v-for="group in plan.ignored"
                :key="group.reason"
                class="line"
                :data-reason="group.reason"
              >
                <AppIcon
                  :name="group.reason === 'symlink' ? 'link' : 'lock'"
                  class="line-shape"
                />
                <span class="line-text">
                  <strong>{{ ignoredTitle(group) }}</strong>
                  <span class="why">· {{ ignoredWhy(group) }}</span>
                  <span class="mono example">ex. {{ group.example }}</span>
                </span>
              </li>
            </ul>
          </section>

          <section
            v-for="warning in warnings"
            :key="warning.key"
            class="warning"
            :data-testid="`drop-warning-${warning.key}`"
          >
            <span class="caps warning-tag">
              <StatusIcon name="triangle" /> {{ warning.tag }}
            </span>
            <strong>{{ warning.title }}</strong>
            <span class="warning-text">{{ warning.text }}</span>
            <label class="acknowledge">
              <input
                type="checkbox"
                :checked="acknowledged(warning.key)"
                :data-testid="`drop-ack-${warning.key}`"
                @change="toggle(warning.key)"
              />
              {{ warning.acknowledge }}
            </label>
          </section>

          <section
            v-if="plan.existing.length > 0"
            class="block"
            data-testid="drop-conflicts"
          >
            <h3 class="caps block-title">
              Conflits · {{ filesText(plan.existing.length) }} déjà sur le
              serveur
            </h3>
            <table class="conflicts">
              <thead>
                <tr>
                  <th class="caps">Fichier</th>
                  <th class="caps">Local</th>
                  <th class="caps">Serveur</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="conflict in conflicts" :key="conflict.path">
                  <td class="mono path">{{ conflict.path }}</td>
                  <td class="mono">
                    {{ stamp(conflict.local.size, conflict.local.modified) }}
                  </td>
                  <td class="mono">
                    {{ stamp(conflict.remote.size, conflict.remote.modified) }}
                  </td>
                </tr>
              </tbody>
            </table>
            <p
              v-if="plan.existing.length > SHOWN_CONFLICTS"
              class="mono detail"
            >
              et {{ count(plan.existing.length - SHOWN_CONFLICTS) }}
              {{
                plan.existing.length - SHOWN_CONFLICTS === 1
                  ? "autre"
                  : "autres"
              }}
            </p>
            <div
              class="options"
              role="radiogroup"
              aria-label="Fichiers existants"
            >
              <label
                v-for="policy in ['skip', 'replace'] as const"
                :key="policy"
                class="option"
                :class="{ on: dialog.policy === policy }"
              >
                <input
                  v-model="dialog.policy"
                  type="radio"
                  name="drop-policy"
                  :value="policy"
                  :data-testid="`drop-policy-${policy}`"
                />
                <span class="option-text">
                  <strong>{{
                    policy === "skip"
                      ? "Ignorer les existants"
                      : "Écraser les existants"
                  }}</strong>
                  <span class="why">{{ policyText(plan, policy) }}</span>
                </span>
              </label>
            </div>
          </section>
        </div>

        <footer class="footer">
          <span class="caps hint">Échap = annuler</span>
          <AppButton data-testid="drop-cancel" @click="drop.close()">
            {{ dialog.phase === "scan" ? "Annuler l'analyse" : "Annuler" }}
          </AppButton>
          <AppButton
            v-if="dialog.phase === 'summary'"
            :variant="overwriting ? 'danger' : 'primary'"
            :disabled="!drop.ready"
            data-testid="drop-send"
            @click="drop.send()"
          >
            {{ plan && plan.items.length > 0 ? sendText : "Rien à envoyer" }}
          </AppButton>
        </footer>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  z-index: var(--z-dialog);
  background: var(--color-scrim);
  animation: fade-in var(--dur-slow) var(--ease-out);
}

.dialog {
  position: fixed;
  top: 50%;
  left: 50%;
  z-index: var(--z-dialog);
  display: flex;
  flex-direction: column;
  width: min(calc(100vw - 2 * var(--sp-4)), var(--drop-dialog-width));
  max-height: calc(100vh - 2 * var(--sp-6));
  transform: translate(-50%, -50%);
  background: var(--color-surface);
  border: var(--border-width) solid var(--color-border-strong);
  border-radius: var(--r-2);
  box-shadow: var(--shadow-overlay);
  animation: fade-in var(--dur-slow) var(--ease-out);
}

@keyframes fade-in {
  from {
    opacity: 0;
  }
}

.banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-3);
  padding: var(--sp-3) var(--sp-4);
  border-bottom: var(--border-width) solid var(--color-border);
}

.kicker {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  color: var(--color-text-muted);
}

.caution .kicker {
  color: var(--color-warning);
}

.aside {
  color: var(--color-text-subtle);
}

.body {
  display: flex;
  flex-direction: column;
  gap: var(--sp-3);
  min-height: 0;
  overflow-y: auto;
  padding: var(--sp-5) var(--sp-5) var(--sp-4);
}

.title {
  font-size: var(--fs-xl);
}

.mono {
  font-family: var(--font-mono);
}

.dest {
  margin-top: calc(-1 * var(--sp-2));
  color: var(--color-action);
  font-family: var(--font-mono);
  font-size: var(--fs-md);
  overflow-wrap: anywhere;
}

.detail,
.why,
.example {
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
}

.phases {
  display: flex;
  flex-direction: column;
  margin: 0;
  padding: 0;
  list-style: none;
  border-top: var(--border-width) solid var(--color-border);
}

.phase {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-3);
  padding: var(--sp-2) 0;
  border-bottom: var(--border-width) solid var(--color-border);
}

.phase-text {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  min-width: 0;
}

.tag {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  flex-shrink: 0;
}

.tag.done {
  color: var(--color-success);
}

.tag.running {
  color: var(--color-action);
}

.tag.waiting {
  color: var(--color-text-subtle);
}

.meter {
  height: var(--sp-1);
  background: var(--color-field);
}

.meter-fill {
  display: block;
  height: 100%;
  background: var(--color-action);
  transition: width var(--dur-base) var(--ease-out);
}

.meter-text {
  margin-top: calc(-1 * var(--sp-2));
}

.note {
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
}

.stats {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  margin: 0;
  border: var(--border-width) solid var(--color-border);
}

.stat {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  padding: var(--sp-2) var(--sp-3);
}

.stat + .stat {
  border-left: var(--border-width) solid var(--color-border);
}

.stat dt {
  color: var(--color-text-subtle);
}

.stat dd {
  margin: 0;
  font-size: var(--fs-lg);
}

.items,
.lines {
  margin: 0;
  padding: 0;
  list-style: none;
}

.item {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto auto;
  align-items: center;
  gap: var(--sp-3);
  padding: var(--sp-2) 0;
  border-bottom: var(--border-width) solid var(--color-border);
  font-size: var(--fs-data);
}

.kind.dir {
  color: var(--color-action);
}

.kind.file {
  color: var(--color-text-subtle);
}

.name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.size {
  color: var(--color-text-muted);
}

.merge {
  padding: var(--sp-2) var(--sp-3);
  background: var(--color-selection);
  box-shadow: inset var(--border-width-accent) 0 0 var(--color-action);
  font-size: var(--fs-sm);
}

.merge .caps {
  color: var(--color-action);
}

.block {
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
}

.block-title {
  margin: 0;
  color: var(--color-text-muted);
}

.line {
  display: flex;
  align-items: flex-start;
  gap: var(--sp-2);
  padding: var(--sp-1) 0;
  font-size: var(--fs-sm);
}

.line-shape {
  flex-shrink: 0;
  margin-top: var(--sp-1);
  color: var(--color-text-muted);
}

.line-text {
  display: flex;
  flex-wrap: wrap;
  gap: 0 var(--sp-2);
  min-width: 0;
  overflow-wrap: anywhere;
}

.example {
  flex-basis: 100%;
}

.link {
  flex-shrink: 0;
  margin-left: auto;
  padding: 0;
  background: none;
  border: none;
  color: var(--color-action);
  font: inherit;
  font-weight: 600;
  cursor: pointer;
}

.link:hover {
  color: var(--color-action-hover);
}

.warning {
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
  padding: var(--sp-3);
  background: var(--color-selection);
  border: var(--border-width) solid var(--color-warning);
  font-size: var(--fs-md);
}

.warning-tag {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  color: var(--color-warning);
}

.warning-text {
  color: var(--color-text-muted);
  font-size: var(--fs-sm);
}

.acknowledge {
  display: flex;
  align-items: center;
  gap: var(--sp-2);
  cursor: pointer;
}

.conflicts {
  width: 100%;
  border-collapse: collapse;
  font-size: var(--fs-sm);
}

.conflicts th {
  padding: var(--sp-1) var(--sp-2) var(--sp-1) 0;
  color: var(--color-text-subtle);
  font-weight: 400;
  text-align: left;
}

.conflicts td {
  padding: var(--sp-1) var(--sp-2) var(--sp-1) 0;
  border-top: var(--border-width) solid var(--color-border);
  white-space: nowrap;
}

.conflicts .path {
  max-width: 0;
  width: 50%;
  overflow: hidden;
  text-overflow: ellipsis;
}

.options {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: var(--sp-2);
}

.option {
  display: flex;
  align-items: flex-start;
  gap: var(--sp-2);
  padding: var(--sp-2) var(--sp-3);
  border: var(--border-width) solid var(--color-border-strong);
  cursor: pointer;
}

.option.on {
  background: var(--color-selection);
  border-color: var(--color-action);
}

.option input {
  margin-top: var(--sp-1);
  accent-color: var(--color-action);
}

.option-text {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  font-size: var(--fs-md);
}

.footer {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  align-items: center;
  gap: var(--sp-3);
  padding: var(--sp-3) var(--sp-4);
  background: var(--color-surface-raised);
  border-top: var(--border-width) solid var(--color-border);
}

.hint {
  margin-right: auto;
  color: var(--color-text-muted);
}

@media (max-width: 1100px) {
  .dialog {
    width: min(calc(100vw - 2 * var(--sp-4)), var(--drop-dialog-width-compact));
  }
}
</style>
