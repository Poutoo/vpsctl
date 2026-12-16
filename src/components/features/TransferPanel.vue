<script setup lang="ts">
/**
 * File d'attente des transferts (« Transferts · Orbites ») : un transfert
 * actif à la fois, les autres en attente. États : en attente, en cours,
 * terminé, annulé, en erreur ; jamais par la couleur seule (forme et
 * libellé). Actions : Annuler, Retirer, Réessayer, et Afficher pour un
 * téléchargement terminé. Les éléments d'un dépôt sont regroupés sous l'en-tête
 * de leur lot (avancement global, échecs à relancer, file suspendue).
 */
import { computed, ref } from "vue";
import { errorMessage } from "../../api/errors";
import {
  batchView,
  groupName,
  groupText,
  rowDetail,
  rowLabel,
  rowRoute,
  rowState,
  type BatchView,
  type RowState,
} from "../../dropRows";
import { count, failureText } from "../../dropText";
import { formatBytes, formatClock } from "../../format";
import { useTransferActions } from "../../composables/useTransferActions";
import { useConnectionStore } from "../../stores/connection";
import {
  cutByLoss,
  useTransfersStore,
  type DropBatch,
  type Transfer,
} from "../../stores/transfers";
import AppButton from "../ui/AppButton.vue";
import AppIcon from "../ui/AppIcon.vue";
import IconButton from "../ui/IconButton.vue";
import StatusIcon from "../ui/StatusIcon.vue";
import TransferOrbit from "./TransferOrbit.vue";

const transfers = useTransfersStore();
const connection = useConnectionStore();
const { server, retry } = useTransferActions();

const summary = computed(() => {
  const { active, queued, error } = transfers.counts;
  const parts: string[] = [];
  if (active > 0) parts.push(`${active} en cours`);
  if (queued > 0) parts.push(`${queued} en attente`);
  if (error > 0) parts.push(`${error} en erreur`);
  return parts.length > 0 ? parts.join(" · ") : "aucun en cours";
});

function progressOf(item: Transfer): number {
  if (item.status === "done") return 1;
  return item.total ? item.transferred / item.total : 0;
}

function percent(item: Transfer): string {
  return `${Math.floor(progressOf(item) * 100)} %`;
}

function route(item: Transfer): string {
  return item.direction === "upload"
    ? `Local → ${server.value} · Envoi`
    : `${server.value} → Local · Réception`;
}

const SHAPES = {
  queued: "circle",
  active: "half",
  done: "check",
  cancelled: "circle",
  error: "cross",
} as const;

function statusText(item: Transfer): string {
  switch (item.status) {
    case "queued":
      return "En attente";
    case "active":
      return percent(item);
    case "done":
      return item.direction === "upload" ? "Envoyé" : "Reçu";
    case "cancelled":
      return "Annulé";
    case "error":
      return `${percent(item)} · Erreur`;
  }
}

function detail(item: Transfer): string {
  const total = item.total === null ? null : formatBytes(item.total, true);
  switch (item.status) {
    case "queued":
      if (item.held === "network") {
        return "File suspendue après une erreur réseau · Reprendre la file";
      }
      if (item.held === "loss") {
        return connection.lost
          ? "File suspendue pendant la coupure"
          : "Retenu par la coupure · Reprendre la file pour lancer";
      }
      return "—";
    case "active": {
      const parts = [
        total === null
          ? formatBytes(item.transferred, true)
          : `${formatBytes(item.transferred, true)} / ${total}`,
      ];
      if (item.rate !== null && item.rate > 0) {
        parts.push(`${formatBytes(item.rate, true)}/s`);
        if (item.total !== null) {
          const remaining = (item.total - item.transferred) / item.rate;
          parts.push(`reste ${formatClock(remaining)}`);
        }
      }
      return parts.join(" · ");
    }
    case "done": {
      const duration =
        item.startedAt !== null && item.finishedAt !== null
          ? ` · ${formatClock((item.finishedAt - item.startedAt) / 1000)}`
          : "";
      return `${formatBytes(item.total ?? item.transferred)}${duration}`;
    }
    case "cancelled":
      return item.transferred > 0
        ? `Arrêté à ${formatBytes(item.transferred)}`
        : "Arrêté avant le début";
    case "error": {
      const at =
        total === null
          ? "LOS"
          : `LOS à ${formatBytes(item.transferred)} sur ${total}`;
      if (!cutByLoss(item)) return at;
      return connection.lost
        ? `${at} · relance au rétablissement`
        : `${at} · Réessayer repart du début`;
    }
  }
}

/** Entrées de la liste : transferts seuls et lots de dépôt, dans l'ordre. */
type Entry =
  | { kind: "single"; key: string; item: Transfer }
  | {
      kind: "batch";
      key: string;
      batch: DropBatch;
      rows: Transfer[];
      view: BatchView;
    };

const entries = computed<Entry[]>(() => {
  const list: Entry[] = [];
  const seen = new Set<number>();
  for (const item of transfers.items) {
    if (!item.drop) {
      list.push({ kind: "single", key: `t${item.key}`, item });
      continue;
    }
    const id = item.drop.batch;
    if (seen.has(id)) continue;
    seen.add(id);
    const batch = transfers.batches.find((candidate) => candidate.id === id);
    if (!batch) continue;
    const rows = transfers.batchItems(id);
    list.push({
      kind: "batch",
      key: `b${id}`,
      batch,
      rows,
      view: batchView(batch, rows),
    });
  }
  return list;
});

const DROP_SHAPES: Record<
  RowState,
  "circle" | "half" | "check" | "cross" | "triangle"
> = {
  queued: "circle",
  suspended: "half",
  active: "half",
  partial: "triangle",
  done: "check",
  cancelled: "circle",
  error: "cross",
};

/** Fenêtre étroite : la liste se replie sous son en-tête. */
const collapsed = ref(false);

/** Lignes de dossier dépliées (sous-dossiers visibles). */
const expanded = ref<Record<number, boolean>>({});

function toggle(item: Transfer) {
  expanded.value = { ...expanded.value, [item.key]: !expanded.value[item.key] };
}

function retryLabel(failures: number): string {
  return failures === 1
    ? "Relancer l'échec"
    : `Relancer les ${count(failures)} échecs`;
}

function groupRatio(done: number, total: number): string {
  return `${total === 0 ? 0 : Math.floor((done / total) * 100)}%`;
}

/** Annulations en cours : début du chrono T+ du bouton. */
const cancelling = ref<Record<number, number>>({});

const cancellingBatch = ref<Record<number, number>>({});

async function cancelBatch(id: number) {
  cancellingBatch.value = { ...cancellingBatch.value, [id]: performance.now() };
  try {
    await transfers.cancelBatch(id);
  } finally {
    const rest = { ...cancellingBatch.value };
    delete rest[id];
    cancellingBatch.value = rest;
  }
}

async function cancel(item: Transfer) {
  cancelling.value = { ...cancelling.value, [item.key]: performance.now() };
  try {
    await transfers.cancel(item.key);
  } finally {
    const rest = { ...cancelling.value };
    delete rest[item.key];
    cancelling.value = rest;
  }
}
</script>

<template>
  <section
    class="transfers"
    :class="{ lost: connection.lost }"
    aria-labelledby="transfers-title"
  >
    <header class="banner">
      <h2 id="transfers-title" class="caps kicker">Transferts · Orbites</h2>
      <span class="aside">{{ summary }}</span>
      <span class="collapse">
        <IconButton
          :icon="collapsed ? 'chevron-right' : 'chevron-down'"
          :label="
            collapsed ? 'Déplier les transferts' : 'Replier les transferts'
          "
          @click="collapsed = !collapsed"
        />
      </span>
      <AppButton
        v-if="transfers.held"
        size="compact"
        :disabled="connection.lost"
        @click="transfers.resumeQueue()"
      >
        Reprendre la file
      </AppButton>
    </header>
    <ul class="list" :class="{ collapsed }">
      <template v-for="entry in entries" :key="entry.key">
        <li
          v-if="entry.kind === 'batch'"
          class="batch"
          :class="entry.view.state"
          data-testid="drop-batch"
          :data-state="entry.view.state"
        >
          <div class="batch-head">
            <span class="caps batch-tag">
              <AppIcon name="upload" />
              Dépôt · {{ entry.view.tag }}
            </span>
            <span class="batch-text">{{ entry.view.text }}</span>
          </div>
          <div class="actions">
            <template v-if="entry.view.pending">
              <AppButton
                :busy-since="cancellingBatch[entry.batch.id] ?? null"
                :disabled="cancellingBatch[entry.batch.id] !== undefined"
                data-testid="drop-batch-cancel"
                @click="cancelBatch(entry.batch.id)"
              >
                Annuler le dépôt
              </AppButton>
              <AppButton
                v-if="entry.view.state === 'suspended'"
                variant="primary"
                :disabled="connection.lost"
                :title="
                  connection.lost
                    ? 'Disponible au retour de la liaison'
                    : undefined
                "
                data-testid="drop-batch-resume"
                @click="transfers.resumeQueue()"
              >
                Reprendre la file
              </AppButton>
            </template>
            <template v-else>
              <AppButton
                v-if="entry.view.failures > 0"
                variant="primary"
                :disabled="connection.lost"
                data-testid="drop-batch-retry"
                @click="transfers.retryFailures(entry.batch.id)"
              >
                {{ retryLabel(entry.view.failures) }}
              </AppButton>
              <IconButton
                icon="close"
                label="Retirer le dépôt de la file"
                @click="transfers.removeBatch(entry.batch.id)"
              />
            </template>
          </div>
        </li>
        <template v-if="entry.kind === 'batch'">
          <li
            v-for="item in entry.rows"
            :key="item.key"
            class="transfer drop-row"
            :class="[item.status, rowState(item)]"
            data-testid="drop-row"
            :data-state="rowState(item)"
          >
            <div class="identity">
              <span class="name" :title="item.remotePath"
                >{{ item.name }}{{ item.drop?.kind === "dir" ? "/" : "" }}</span
              >
              <span class="caps route">{{
                rowRoute(item, entry.batch.target)
              }}</span>
            </div>
            <TransferOrbit
              direction="upload"
              :status="item.status"
              :progress="progressOf(item)"
              :server="server"
            />
            <div class="state">
              <span class="caps label">
                <StatusIcon class="shape" :name="DROP_SHAPES[rowState(item)]" />
                {{ rowLabel(item) }}
              </span>
              <span class="detail">{{ rowDetail(item) }}</span>
              <span
                v-if="item.error && item.error.kind !== 'LinkLost'"
                class="message"
                :title="errorMessage(item.error)"
                >{{ errorMessage(item.error) }}</span
              >
            </div>
            <div class="actions">
              <IconButton
                v-if="(item.drop?.groups.length ?? 0) > 1"
                :icon="expanded[item.key] ? 'chevron-down' : 'chevron-right'"
                :label="`Sous-dossiers de ${item.name}`"
                @click="toggle(item)"
              />
            </div>
            <ul
              v-if="expanded[item.key] && item.drop"
              class="groups"
              data-testid="drop-groups"
            >
              <li
                v-for="group in item.drop.groups"
                :key="group.name"
                class="group"
                :class="{ failed: group.failed > 0 }"
              >
                <span class="group-name">{{ groupName(group.name) }}</span>
                <span class="group-bar">
                  <span
                    class="group-fill"
                    :style="{ width: groupRatio(group.done, group.total) }"
                  />
                </span>
                <span class="group-text">{{
                  groupText(group, rowState(item) === "suspended")
                }}</span>
              </li>
            </ul>
            <div
              v-if="item.drop && item.drop.failures.length > 0"
              class="failures"
              data-testid="drop-failures"
            >
              <span class="caps failures-title"
                >{{ count(item.drop.failures.length) }}
                {{ item.drop.failures.length === 1 ? "échec" : "échecs" }} · non
                envoyés, à relancer</span
              >
              <ul class="failure-list">
                <li
                  v-for="failure in item.drop.failures"
                  :key="failure.path"
                  class="failure"
                  :data-reason="failure.reason"
                >
                  <span class="failure-path">{{ failure.path }}</span>
                  <span class="failure-why">{{ failureText(failure) }}</span>
                </li>
              </ul>
            </div>
          </li>
        </template>
        <li
          v-if="entry.kind === 'single'"
          class="transfer"
          :class="entry.item.status"
        >
          <div class="identity">
            <span class="name" :title="entry.item.remotePath">{{
              entry.item.name
            }}</span>
            <span class="caps route">{{ route(entry.item) }}</span>
          </div>
          <TransferOrbit
            :direction="entry.item.direction"
            :status="entry.item.status"
            :progress="progressOf(entry.item)"
            :server="server"
          />
          <div class="state">
            <span class="caps label">
              <StatusIcon class="shape" :name="SHAPES[entry.item.status]" />
              {{ statusText(entry.item) }}
            </span>
            <span class="detail" :title="detail(entry.item)">{{
              detail(entry.item)
            }}</span>
            <span
              v-if="
                entry.item.status === 'error' &&
                entry.item.error &&
                !cutByLoss(entry.item)
              "
              class="message"
              :title="errorMessage(entry.item.error)"
              >{{ errorMessage(entry.item.error) }}</span
            >
          </div>
          <div class="actions">
            <AppButton
              v-if="entry.item.status === 'active'"
              :busy-since="cancelling[entry.item.key] ?? null"
              :disabled="cancelling[entry.item.key] !== undefined"
              @click="cancel(entry.item)"
            >
              Annuler
            </AppButton>
            <AppButton
              v-else-if="entry.item.status === 'queued'"
              @click="transfers.remove(entry.item.key)"
            >
              Retirer
            </AppButton>
            <template v-else>
              <AppButton
                v-if="
                  entry.item.status === 'done' &&
                  entry.item.direction === 'download'
                "
                @click="transfers.reveal(entry.item.key)"
              >
                Afficher
              </AppButton>
              <AppButton
                v-else-if="
                  entry.item.status === 'error' ||
                  entry.item.status === 'cancelled'
                "
                :variant="
                  cutByLoss(entry.item) && !connection.lost
                    ? 'primary'
                    : 'secondary'
                "
                :disabled="connection.lost"
                @click="retry(entry.item)"
              >
                Réessayer
              </AppButton>
              <IconButton
                icon="close"
                :label="`Retirer ${entry.item.name} de la file`"
                @click="transfers.remove(entry.item.key)"
              />
            </template>
          </div>
        </li>
      </template>
    </ul>
  </section>
</template>

<style scoped>
.transfers {
  flex-shrink: 0;
  background: var(--color-surface);
  border: var(--border-width) solid var(--color-border);
}

.transfers.lost {
  border-color: var(--color-danger);
}

.banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-3);
  min-height: var(--row-height);
  padding: var(--sp-2) var(--sp-4);
  background: var(--color-surface-raised);
  border-bottom: var(--border-width) solid var(--color-border);
}

.kicker {
  margin: 0;
  color: var(--color-text-muted);
}

/* Repli : seulement en fenêtre étroite, où la liste prend trop de hauteur. */
.collapse {
  display: none;
}

@media (max-width: 1100px) {
  .collapse {
    display: inline-flex;
  }

  .list.collapsed {
    display: none;
  }
}

.aside {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
}

.list {
  max-height: var(--transfer-list-height);
  margin: 0;
  padding: 0;
  overflow-y: auto;
  list-style: none;
}

.transfer {
  display: grid;
  grid-template-columns:
    minmax(0, 1.2fr) var(--orbit-width) minmax(0, 1fr)
    auto;
  align-items: center;
  gap: var(--sp-5);
  padding: var(--sp-3) var(--sp-4);
  border-bottom: var(--border-width) solid var(--color-border);
}

.transfer:last-child {
  border-bottom: none;
}

/* Erreur : fond teinté (l'état reste porté par sa forme et son libellé). */
.transfer.error {
  background: var(--color-danger-tint);
}

.identity,
.state {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  min-width: 0;
}

.name {
  overflow: hidden;
  font-family: var(--font-mono);
  font-size: var(--fs-data);
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.route {
  color: var(--color-text-muted);
}

.label {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  color: var(--color-text);
}

.queued .label,
.cancelled .label {
  color: var(--color-text-muted);
}

.active .shape {
  color: var(--color-warning);
}

.done .shape {
  color: var(--color-success);
}

.error .shape {
  color: var(--color-danger);
}

.error .label {
  color: var(--color-danger-text);
}

/* Détail (taille, débit, temps restant) : passe à la ligne plutôt que d'être coupé. */
.detail {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
}

.message {
  overflow: hidden;
  color: var(--color-danger-text);
  font-size: var(--fs-sm);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: var(--sp-2);
}

/* En-tête d'un lot de dépôt : état global et actions sur tout le lot. */
.batch {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-4);
  padding: var(--sp-2) var(--sp-4);
  background: var(--color-surface-raised);
  border-bottom: var(--border-width) solid var(--color-border);
  box-shadow: inset var(--border-width-accent) 0 0 var(--color-action);
}

.batch.partial,
.batch.suspended,
.batch.failed {
  box-shadow: inset var(--border-width-accent) 0 0 var(--color-warning);
}

.batch.done {
  box-shadow: inset var(--border-width-accent) 0 0 var(--color-success);
}

.batch.cancelled {
  box-shadow: none;
}

.batch-head {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  min-width: 0;
}

.batch-tag {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  color: var(--color-action);
}

.batch.done .batch-tag {
  color: var(--color-success);
}

.batch.cancelled .batch-tag {
  color: var(--color-text-muted);
}

.batch-text {
  color: var(--color-text-muted);
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
}

/* Ligne d'un élément déposé : sous-dossiers et échecs sur toute la largeur. */
.drop-row .groups,
.drop-row .failures {
  grid-column: 1 / -1;
}

.drop-row.partial .shape,
.drop-row.suspended .shape {
  color: var(--color-warning);
}

.drop-row.partial .label,
.drop-row.suspended .label {
  color: var(--color-warning);
}

.groups,
.failure-list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.group {
  display: grid;
  grid-template-columns: minmax(0, 1.2fr) var(--orbit-width) minmax(0, 1fr);
  align-items: center;
  gap: var(--sp-5);
  padding: var(--sp-1) 0 var(--sp-1) var(--sp-4);
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
}

.group-name {
  overflow: hidden;
  color: var(--color-text-muted);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.group-bar {
  height: var(--sp-1);
  background: var(--color-field);
}

.group-fill {
  display: block;
  height: 100%;
  background: var(--color-action);
  transition: width var(--dur-base) var(--ease-out);
}

.group.failed .group-fill {
  background: var(--color-warning);
}

.group-text {
  color: var(--color-text-muted);
}

.group.failed .group-text {
  color: var(--color-warning);
}

.failures {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  padding: var(--sp-2) var(--sp-3);
  background: var(--color-field);
  border: var(--border-width) solid var(--color-border);
}

.failures-title {
  color: var(--color-warning);
}

.failure-list {
  max-height: calc(4 * var(--row-height));
  overflow-y: auto;
}

.failure {
  display: flex;
  justify-content: space-between;
  gap: var(--sp-3);
  font-size: var(--fs-sm);
}

.failure-path {
  min-width: 0;
  overflow: hidden;
  font-family: var(--font-mono);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.failure-why {
  flex-shrink: 0;
  color: var(--color-text-muted);
}
</style>
