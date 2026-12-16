/**
 * docs/tests-jalon-14.md, section 8 : fichiers d'un dossier non inscriptible
 * en échec, les autres envoyés ; relance des seuls échecs.
 */
import { $, $$, expect } from "@wdio/globals";
import {
  ASSETS,
  ASSETS_FILES,
  DEPOT,
  EXPAND,
  ROW,
  batchTag,
  batchText,
  cleanLocal,
  dropAndSummarize,
  remoteFiles,
  seedLocal,
  seedRemote,
  sendButton,
  waitBatchEnd,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { sh } from "../../support/target.ts";
import {
  button,
  connect,
  dismissToasts,
  textOf,
  waitToast,
} from "../../support/ui.ts";

const LOCKED = `${DEPOT}/urbanflow-assets/js/locked`;
const FAILED = ASSETS_FILES["js/locked"];
const plain = (text: string) => text.replace(/\s/g, " ");

describe("Jalon 14 · 8. Échecs partiels", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
  });

  after(() => {
    cleanLocal();
    seedRemote();
  });

  it("dossier non inscriptible : ligne PARTIEL, liste des échecs, sous-dossier en ambre", async () => {
    await openFolder(DEPOT);
    await dropAndSummarize([ASSETS], "list");
    await (await sendButton()).click();
    expect(await waitBatchEnd()).toBe("partial");

    const row = $(ROW);
    expect(await row.getAttribute("data-state")).toBe("partial");
    expect(await textOf(row.$(".label"))).toMatch(/^PARTIEL$/i);
    expect(plain(await textOf(row.$(".detail")))).toMatch(
      new RegExp(`· ${FAILED} échecs$`),
    );
    const failures = await $$(`${ROW} [data-testid="drop-failures"] li`);
    expect(failures.length).toBe(FAILED);
    for (const failure of failures) {
      const text = await failure.getText();
      expect(text).toContain("js/locked/");
      expect(text).toContain("Permission refusée sur le serveur");
    }
    await row.$(EXPAND).click();
    const js = row.$(
      '//li[contains(@class,"group")][.//*[normalize-space()="js/"]]',
    );
    expect(await js.getAttribute("class")).toContain("failed");
    await waitToast("Dépôt partiel");
    await dismissToasts();
  });

  it("en-tête du lot : envoyés conservés, « Relancer les N échecs » ne renvoie qu'eux", async () => {
    expect(await batchTag()).toMatch(/^DÉPÔT · PARTIEL$/i);
    expect(plain(await batchText())).toMatch(
      new RegExp(`envoyés et conservés sur le serveur · ${FAILED} échecs$`),
    );
    sh(`chmod 755 ${LOCKED}`);
    const before = sh(
      `find ${DEPOT}/urbanflow-assets -type f ! -path '*/js/locked/*' -printf '%p %T@\\n' | sort`,
    );
    await button(`Relancer les ${FAILED} échecs`).click();
    expect(await waitBatchEnd()).toBe("done");
    expect(remoteFiles(LOCKED)).toBe(FAILED);
    expect(
      sh(
        `find ${DEPOT}/urbanflow-assets -type f ! -path '*/js/locked/*' -printf '%p %T@\\n' | sort`,
      ),
    ).toBe(before);
  });

  it.skip(
    "fichier modifié pendant son envoi : échec « Modifié pendant l'envoi » — Manuel : modifier le fichier au bon moment n'est pas reproductible ; règle couverte par les tests Rust (sftp::transfer)",
  );
});
