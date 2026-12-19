/**
 * Construit le relais `atlas-mcp` (release) et le copie dans
 * src-tauri/binaries/ sous le nom attendu par `bundle.externalBin` :
 * `atlas-mcp-<triplet>[.exe]`. Lancé avant l'empaquetage par
 * src-tauri/tauri.bundle.conf.json (`npm run build:mcp`).
 *
 * Le triplet est celui que Tauri cible (`TAURI_ENV_TARGET_TRIPLE`), sinon
 * celui de la machine.
 */

import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const SRC_TAURI = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "src-tauri",
);

function hostTriple() {
  const info = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const host = info.match(/^host: (\S+)$/m);
  if (!host) throw new Error("triplet de la machine introuvable (rustc -vV)");
  return host[1];
}

const requested = process.env.TAURI_ENV_TARGET_TRIPLE;
const triple = requested ?? hostTriple();
const extension = triple.includes("windows") ? ".exe" : "";

const args = ["build", "--release", "--locked", "-p", "atlas-mcp"];
if (requested) args.push("--target", requested);
const build = spawnSync("cargo", args, { cwd: SRC_TAURI, stdio: "inherit" });
if (build.status !== 0) process.exit(build.status ?? 1);

const targetDir = process.env.CARGO_TARGET_DIR
  ? path.resolve(process.env.CARGO_TARGET_DIR)
  : path.join(SRC_TAURI, "target");
const built = path.join(
  targetDir,
  ...(requested ? [requested] : []),
  "release",
  `atlas-mcp${extension}`,
);
const destination = path.join(
  SRC_TAURI,
  "binaries",
  `atlas-mcp-${triple}${extension}`,
);
fs.mkdirSync(path.dirname(destination), { recursive: true });
fs.copyFileSync(built, destination);
console.log(`atlas-mcp → ${path.relative(process.cwd(), destination)}`);
