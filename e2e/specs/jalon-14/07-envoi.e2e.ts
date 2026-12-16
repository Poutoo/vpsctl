/**
 * docs/tests-jalon-14.md, section 7 : lot dans le panneau des transferts,
 * un élément actif à la fois, arborescence identique sur le serveur.
 */
import { $, $$, browser, expect } from "@wdio/globals";
import {
  APP,
  ASSETS,
  ASSETS_FILES,
  ASSETS_TOTAL,
  BATCH,
  NOTES,
  EXPAND,
  ROW,
  batchTag,
  batchText,
  cleanLocal,
  dropAndSummarize,
  fileRow,
  remoteFiles,
  remoteTemporaries,
  rowAt,
  seedLocal,
  seedRemote,
  sendButton,
  waitBatchEnd,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { sh } from "../../support/target.ts";
import { connect, textOf, waitToast } from "../../support/ui.ts";

const plain = (text: string) => text.replace(/\s/g, " ");

/**
 * Note, à chaque rendu, les lignes de dépôt actives : le plus grand nombre
 * simultané et l'ordre où elles le deviennent.
 */
async function watchActiveRows(): Promise<void> {
  await browser.execute(() => {
    const w = window as unknown as {
      __e2eActive?: { max: number; order: string[] };
      __e2eActiveObserver?: MutationObserver;
    };
    const seen = { max: 0, order: [] as string[] };
    w.__e2eActive = seen;
    w.__e2eActiveObserver?.disconnect();
    w.__e2eActiveObserver = new MutationObserver(() => {
      const active = Array.from(
        document.querySelectorAll(
          '[data-testid="drop-row"][data-state="active"] .name',
        ),
        (name) => name.textContent?.trim() ?? "",
      );
      seen.max = Math.max(seen.max, active.length);
      for (const name of active) {
        if (!seen.order.includes(name)) seen.order.push(name);
      }
    });
    w.__e2eActiveObserver.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["data-state"],
    });
  });
}

async function activeRows(): Promise<{ max: number; order: string[] }> {
  return browser.execute(
    () =>
      (
        window as unknown as {
          __e2eActive: { max: number; order: string[] };
        }
      ).__e2eActive,
  );
}

describe("Jalon 14 · 7. Envoi", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
  });

  after(() => cleanLocal());

  it("une ligne par élément sous l'en-tête du lot, un seul actif à la fois", async () => {
    await openFolder(APP);
    await dropAndSummarize([ASSETS, NOTES], "list");
    await watchActiveRows();
    await (await sendButton()).click();
    await $(BATCH).waitForDisplayed();
    expect(await $$(ROW).length).toBe(2);
    expect(await textOf(rowAt(1).$(".name"))).toBe("urbanflow-assets/");
    expect(await waitBatchEnd()).toBe("done");
    expect(await activeRows()).toEqual({
      max: 1,
      order: ["urbanflow-assets/", "notes.md"],
    });
    expect(await batchTag()).toMatch(/^DÉPÔT · TERMINÉ$/i);
    expect(plain(await batchText())).toBe(
      `${ASSETS_TOTAL + 1} fichiers · vers ${APP}`,
    );
    // Une notification pour tout le lot (elle se ferme seule ensuite).
    await waitToast("Dépôt terminé");
  });

  it("la ligne d'un dossier se déplie par sous-dossier", async () => {
    const row = rowAt(1);
    await row.$(EXPAND).click();
    const groups = row.$('[data-testid="drop-groups"]');
    await groups.waitForDisplayed();
    const text = plain(await groups.getText());
    expect(text).toContain("css/");
    expect(text).toContain(`${ASSETS_FILES.css} / ${ASSETS_FILES.css}`);
    expect(text).toContain("img/");
  });

  it("serveur : arborescence identique, dossier vide créé, aucun temporaire", () => {
    const dir = `${APP}/urbanflow-assets`;
    expect(remoteFiles(dir)).toBe(ASSETS_TOTAL);
    expect(sh(`test -d ${dir}/vide && echo oui`).trim()).toBe("oui");
    expect(sh(`test -L ${dir}/current || echo absent`).trim()).toBe("absent");
    expect(sh(`test -e ${dir}/private/cert.p12 || echo absent`).trim()).toBe(
      "absent",
    );
    expect(sh(`cat ${APP}/notes.md`)).toBe("# notes\n");
    expect(remoteTemporaries(APP)).toEqual([]);
  });

  it.skip(
    "pendant l'envoi, aucun fichier incomplet sous son nom définitif — couvert par les tests Rust (sftp::transfer, sftp::drop::send) : chaque fichier est écrit dans un .part puis renommé",
  );

  it("dossier affiché à jour", async () => {
    await fileRow("urbanflow-assets").waitForDisplayed({ timeout: 10_000 });
    expect(await fileRow("notes.md").isDisplayed()).toBe(true);
  });
});
