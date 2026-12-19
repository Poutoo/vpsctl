/**
 * Accès pour Claude (jalon 15) : relais `atlas-mcp` lancé comme le ferait
 * Claude, dialogue JSON-RPC sur stdio, et accès à l'onglet Réglages › Claude.
 * Le relais et l'application partagent le canal de test (`MCP_INSTANCE`).
 */
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { $, $$, browser } from "@wdio/globals";
import { APP_CONFIG_DIR, MCP_INSTANCE, RELAY_BINARY } from "./env.ts";
import { disconnect, textOf } from "./ui.ts";

export const ACCESS = '[data-testid="mcp-access"]';
export const BADGE = '[data-testid="mcp-badge"]';
export const UNAVAILABLE = '[data-testid="mcp-unavailable"]';
export const CLIENTS = '[data-testid="mcp-clients"] li';
export const PROFILES = '[data-testid="mcp-profiles"]';
export const SCOPE = '[data-testid="mcp-scope"]';
export const FOLDERS = '[data-testid="mcp-folders"] li';
export const ADD_FOLDER = '[data-testid="mcp-add-folder"]';
export const FOLDER_ERROR = '[data-testid="mcp-folder-error"]';
export const INSTALL = '[data-testid="mcp-install"]';
export const JOURNAL = '[data-testid="mcp-journal"]';
export const JOURNAL_ROWS = '[data-testid="mcp-journal-row"]';
export const JOURNAL_COUNT = '[data-testid="mcp-journal-count"]';
export const INDICATOR = '[data-testid="claude-indicator"]';

/** Message renvoyé à Claude quand Atlas ne répond pas (relais, `messages.rs`). */
export const ATLAS_UNREACHABLE =
  "Atlas n'est pas ouvert, ou l'accès pour Claude est désactivé (Réglages › Claude).";

// --- Relais ------------------------------------------------------------------

interface RpcMessage {
  id?: number;
  result?: unknown;
  error?: { message: string };
}

export interface ToolResult {
  isError: boolean;
  text: string;
  structured: Record<string, unknown> | null;
}

/** Un relais lancé par le test, comme un client Claude. */
export class Relay {
  private buffer = "";
  private nextId = 1;
  private readonly pending = new Map<number, (message: RpcMessage) => void>();
  private constructor(private readonly child: ChildProcess) {
    child.stdout?.setEncoding("utf8");
    child.stdout?.on("data", (chunk: string) => this.receive(chunk));
  }

  /** Lance le relais, sans l'initialiser (`initialize` déclare le client). */
  static spawn(): Relay {
    if (!fs.existsSync(RELAY_BINARY)) {
      throw new Error(
        `${RELAY_BINARY} absent : relancer « npm run e2e:build ».`,
      );
    }
    const child = spawn(RELAY_BINARY, [], {
      stdio: ["pipe", "pipe", "ignore"],
      env: { ...process.env, [MCP_INSTANCE.variable]: MCP_INSTANCE.value },
    });
    return new Relay(child);
  }

  /** Relais lancé et initialisé au nom d'un client. */
  static async start(name = "claude-code", version = "2.4"): Promise<Relay> {
    const relay = Relay.spawn();
    await relay.initialize(name, version);
    return relay;
  }

  private receive(chunk: string) {
    this.buffer += chunk;
    let end: number;
    while ((end = this.buffer.indexOf("\n")) >= 0) {
      const line = this.buffer.slice(0, end).trim();
      this.buffer = this.buffer.slice(end + 1);
      if (!line) continue;
      const message = JSON.parse(line) as RpcMessage;
      if (message.id !== undefined) this.pending.get(message.id)?.(message);
    }
  }

  private send(message: object) {
    this.child.stdin?.write(
      `${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`,
    );
  }

  private request(method: string, params: object): Promise<RpcMessage> {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => reject(new Error(`relais : pas de réponse à ${method}`)),
        45_000,
      );
      this.pending.set(id, (message) => {
        clearTimeout(timer);
        this.pending.delete(id);
        resolve(message);
      });
      this.send({ id, method, params });
    });
  }

  async initialize(name: string, version: string): Promise<void> {
    const reply = await this.request("initialize", {
      protocolVersion: "2025-03-26",
      capabilities: {},
      clientInfo: { name, version },
    });
    if (reply.error) throw new Error(`initialize : ${reply.error.message}`);
    this.send({ method: "notifications/initialized" });
  }

  async tools(): Promise<string[]> {
    const reply = await this.request("tools/list", {});
    const { tools } = reply.result as { tools: { name: string }[] };
    return tools.map((tool) => tool.name);
  }

  async call(tool: string, args: object = {}): Promise<ToolResult> {
    const reply = await this.request("tools/call", {
      name: tool,
      arguments: args,
    });
    if (reply.error) {
      return { isError: true, text: reply.error.message, structured: null };
    }
    const result = reply.result as {
      isError?: boolean;
      content: { type: string; text?: string }[];
      structuredContent?: Record<string, unknown>;
    };
    return {
      isError: result.isError ?? false,
      text: result.content.map((part) => part.text ?? "").join("\n"),
      structured: result.structuredContent ?? null,
    };
  }

  /** Réponse structurée d'`atlas_status` ; échoue sur une erreur. */
  async status(): Promise<Record<string, unknown>> {
    const result = await this.call("atlas_status");
    if (result.isError) throw new Error(`atlas_status : ${result.text}`);
    return (
      result.structured ?? (JSON.parse(result.text) as Record<string, unknown>)
    );
  }

  close(): void {
    this.child.stdin?.end();
    this.child.kill();
  }
}

/** Ferme tous les relais d'une liste (afterEach). */
export function closeAll(relays: Relay[]): void {
  for (const relay of relays.splice(0)) relay.close();
}

// --- Canal et fichiers -------------------------------------------------------

/** Tube du canal de test présent (Windows : `\\.\pipe\`). */
export function channelExists(): boolean {
  return fs
    .readdirSync("\\\\.\\pipe\\")
    .some(
      (name) =>
        name.startsWith("atlas-vps-mcp-") &&
        name.endsWith(`-${MCP_INSTANCE.value}`),
    );
}

/**
 * Occupe le tube du canal de test, comme une autre fenêtre d'Atlas : Atlas
 * le trouve pris (`unavailable`). Renvoie de quoi le libérer.
 */
export async function occupyChannel(): Promise<() => Promise<void>> {
  const [, sid] = execFileSync("whoami", ["/user", "/fo", "csv", "/nh"], {
    encoding: "utf8",
  })
    .trim()
    .split(",")
    .map((field) => field.replace(/"/g, ""));
  const server = net.createServer((socket) => socket.destroy());
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(
      `\\\\.\\pipe\\atlas-vps-mcp-${sid}-${MCP_INSTANCE.value}`,
      resolve,
    );
  });
  return () => new Promise<void>((resolve) => server.close(() => resolve()));
}

export const SETTINGS_FILE = path.join(APP_CONFIG_DIR, "mcp.json");
export const JOURNAL_FILE = path.join(APP_CONFIG_DIR, "mcp-journal.jsonl");

export function settingsFile(): {
  enabled: boolean;
  profiles: Record<string, { exposed: boolean; folders: string[] }>;
} {
  return JSON.parse(fs.readFileSync(SETTINGS_FILE, "utf8"));
}

// --- Interface -----------------------------------------------------------------

/** Écran de l'application, par l'historique (sans recharger la page). */
export async function goRoute(target: string): Promise<void> {
  await browser.execute((to: string) => {
    window.history.pushState({}, "", to);
    window.dispatchEvent(new PopStateEvent("popstate"));
  }, target);
}

/**
 * Coupe la liaison depuis le tableau de bord : Réglages reste affiché sans
 * liaison, alors que `disconnect` attend l'écran de liaison.
 */
export async function disconnectFromDashboard(): Promise<void> {
  await goRoute("/dashboard");
  await disconnect();
}

/** Onglet Réglages › Claude. */
export async function goClaude(hash = ""): Promise<void> {
  await goRoute(`/settings/claude${hash}`);
  await $(ACCESS).waitForDisplayed();
  await browser.waitUntil(async () => await $(BADGE).isExisting(), {
    timeoutMsg: "statut de l'accès jamais lu",
  });
}

export function accessSwitch() {
  return $(`${ACCESS} button[role="switch"]`);
}

export async function badge(): Promise<string> {
  return textOf(BADGE);
}

export async function waitBadge(pattern: RegExp, timeout = 15_000) {
  let last = "";
  await browser.waitUntil(
    async () => {
      last = await badge();
      return pattern.test(last);
    },
    { timeout, timeoutMsg: `badge « ${last} », attendu ${pattern}` },
  );
}

/** Allume ou éteint l'accès, puis attend le badge correspondant. */
export async function setAccess(on: boolean): Promise<void> {
  const control = accessSwitch();
  if ((await control.getAttribute("aria-checked")) !== String(on)) {
    await control.click();
  }
  await waitBadge(on ? /^(EN ATTENTE|CONNECTÉ)/i : /^DÉSACTIVÉ$/i);
}

export function exposeSwitch(profileName: string) {
  return $(
    `${PROFILES} button[role="switch"][aria-label="Exposé · ${profileName}"]`,
  );
}

export async function setExposed(profileName: string, on: boolean) {
  const control = exposeSwitch(profileName);
  if ((await control.getAttribute("aria-checked")) !== String(on)) {
    await control.click();
  }
  await browser.waitUntil(
    async () => (await control.getAttribute("aria-checked")) === String(on),
  );
}

/** Sélectionne un profil pour afficher son périmètre. */
export async function selectProfile(profileName: string): Promise<void> {
  await $(
    `//*[@data-testid="mcp-profiles"]//button[@aria-pressed][.//span[contains(@class,"name") and normalize-space()="${profileName}"]]`,
  ).click();
  await browser.waitUntil(async () =>
    (await textOf(SCOPE)).toUpperCase().includes(profileName.toUpperCase()),
  );
}

/** Dossiers accessibles retirables (sans la ligne `~/.ssh · toujours exclu`). */
export async function folders(): Promise<string[]> {
  const rows = Array.from(await $$(`${FOLDERS}:not(.excluded) .folder`));
  return Promise.all(
    rows.map(async (row) => (await row.getText()).replace(/\s+/g, " ").trim()),
  );
}

/** Saisit un dossier puis « Ajouter » (Entrée). */
export async function addFolder(folder: string): Promise<void> {
  const field = $(ADD_FOLDER);
  await field.click();
  await browser.keys(["Control", "a"]);
  await browser.keys("Backspace");
  await field.addValue(folder);
  await browser.keys("Enter");
  await browser.pause(300);
}

export async function clientNames(): Promise<string[]> {
  const rows = Array.from(await $$(CLIENTS));
  return Promise.all(
    rows.map(async (row) => (await row.getText()).replace(/\s+/g, " ").trim()),
  );
}

/** Attend que le panneau liste ce nombre de clients. */
export async function waitClients(count: number, timeout = 15_000) {
  await browser.waitUntil(
    async () =>
      count === 0
        ? !(await $(CLIENTS).isExisting())
        : (await $$(CLIENTS).length) === count,
    { timeout, timeoutMsg: `${count} client(s) attendu(s)` },
  );
}

export async function journalRows(): Promise<string[]> {
  const rows = Array.from(await $$(JOURNAL_ROWS));
  return Promise.all(
    rows.map(async (row) => (await row.getText()).replace(/\s+/g, " ").trim()),
  );
}

/** Attend ce nombre de lignes, la plus récente affichée (fin de son entrée en fondu). */
export async function waitJournalRows(count: number, timeout = 10_000) {
  await waitJournalCount(count, timeout);
  if (count > 0) await $$(JOURNAL_ROWS)[0].waitForDisplayed({ timeout });
}

async function waitJournalCount(count: number, timeout: number) {
  await browser.waitUntil(
    async () => (await $$(JOURNAL_ROWS).length) === count,
    {
      timeout,
      timeoutMsg: `${count} ligne(s) de journal attendue(s)`,
    },
  );
}
