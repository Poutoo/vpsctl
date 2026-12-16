/**
 * docs/tests-jalon-13.md, section 11 : répartition de l'espace Docker, à
 * l'alerte du point de montage de la racine Docker. Variante à la demande
 * (`DOCKER_USAGE_AUTOMATIC` à `false` dans le build, d'après la mesure de la
 * section 0) : à réécrire si la constante repasse à `true`.
 */
import { $, browser, expect } from "@wdio/globals";
import {
  DOCKER_MOUNT,
  diskRow,
  goResources,
  sampleProcesses,
  seedResources,
  setThreshold,
  waitCpuValue,
} from "../../support/resources.ts";
import { connect, textOf } from "../../support/ui.ts";

const SPACE = '[data-testid="docker-space"]';
const ANALYZE = '[data-testid="usage-analyze"]';
const IMAGES = '[data-testid="docker-category-images"]';

describe("Jalon 13 · 11. Répartition Docker", () => {
  before(async () => {
    seedResources();
    await connect();
    await goResources();
    await waitCpuValue();
  });

  it("alerte sur le point de montage de Docker : « Analyser l'espace Docker »", async () => {
    expect(await $(SPACE).isExisting()).toBe(false);
    await setThreshold("disk", "attention", "1");
    await $(SPACE).waitForDisplayed();
    await $(ANALYZE).waitForDisplayed();
    expect(await textOf(ANALYZE)).toBe("Analyser l'espace Docker");
    expect(await $(IMAGES).isExisting()).toBe(false);
    // La cause est sous la ligne du point de montage de Docker.
    const below = await browser.execute(
      (row: string, space: string) => {
        const a = document.querySelector(row);
        const b = document.querySelector(space);
        return !!a && !!b && a.nextElementSibling === b;
      },
      diskRow(DOCKER_MOUNT),
      SPACE,
    );
    expect(below).toBe(true);
  });

  it("aucune répartition d'elle-même", async () => {
    // Trois relevés d'avant-plan en alerte : la variante automatique serait partie.
    const seen = await sampleProcesses("docker system df --format", 15_000);
    expect(seen.size).toBe(0);
    expect(await $(IMAGES).isExisting()).toBe(false);
  });

  it("Analyser l'espace Docker : répartition par catégorie", async () => {
    await $(ANALYZE).click();
    await $(IMAGES).waitForDisplayed({ timeout: 60_000 });
    const text = await textOf(SPACE);
    expect(text).toMatch(
      /^ESPACE DOCKER · PAR CATÉGORIE [\d, ]+ [KMGT]o utilisés sur [\d, ]+ [KMGT]o/i,
    );
    for (const label of ["Images", "Conteneurs", "Volumes", "Cache de build"])
      expect(text).toContain(label);
    expect(text).toMatch(/Répartition de \d{2}:\d{2}:\d{2}/i);
    expect(await textOf(ANALYZE)).toBe("Relancer l'analyse de l'espace");
    expect(await textOf('[data-testid="volumes-analyze"]')).toBe(
      "Analyser les volumes",
    );
  });

  it("alerte retombée : la répartition disparaît", async () => {
    await setThreshold("disk", "attention", "80");
    await browser.waitUntil(async () => !(await $(SPACE).isExisting()));
  });
});
