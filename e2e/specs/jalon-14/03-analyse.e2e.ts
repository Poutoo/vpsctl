/**
 * docs/tests-jalon-14.md, section 3 : analyse avant la synthèse, annulable,
 * sans rien envoyer ; refus d'une cible disparue.
 */
import { $, browser, expect } from "@wdio/globals";
import {
  APP,
  ASSETS,
  DEPOT,
  DROP_DIALOG,
  NOTES,
  REPORT,
  callout,
  cleanLocal,
  closeDialog,
  dialogSeen,
  dropAndSummarize,
  hover,
  release,
  seedLocal,
  seedRemote,
  summaryTitle,
  watchDialog,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { freezeTarget, sh, thawTarget } from "../../support/target.ts";
import { connect, dismissToasts, waitToast } from "../../support/ui.ts";

const depotListing = () => sh(`cd ${DEPOT} && find . | sort`);

describe("Jalon 14 · 3. Analyse", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
  });

  after(() => cleanLocal());

  afterEach(async () => {
    await dismissToasts();
  });

  it("trois éléments : analyse, puis synthèse", async () => {
    await openFolder(DEPOT);
    await dropAndSummarize([ASSETS, REPORT, NOTES], "list");
    const seen = await dialogSeen();
    expect(seen[0]).toBe("scan · Analyse de 3 éléments…");
    expect(seen[seen.length - 1]).toBe(
      "summary · Déposer 3 éléments sur le serveur",
    );
    expect(await summaryTitle()).toBe("Déposer 3 éléments sur le serveur");
    await closeDialog();
  });

  it("Échap pendant l'analyse : fenêtre fermée, rien envoyé ni modifié", async () => {
    const before = depotListing();
    await openFolder(DEPOT);
    await hover([NOTES], "list");
    await callout();
    // Cible examinée au survol, avant le gel : seule l'analyse attend.
    await browser.pause(500);
    await watchDialog();
    freezeTarget();
    try {
      await release([NOTES], "list");
      await $(`${DROP_DIALOG}[data-phase="scan"]`).waitForDisplayed();
      expect(await $(DROP_DIALOG).getText()).toContain(
        "Rien n'est envoyé pendant l'analyse. La synthèse s'ouvre ensuite.",
      );
      await browser.keys("Escape");
      await $(DROP_DIALOG).waitForDisplayed({ reverse: true });
    } finally {
      thawTarget();
    }
    await browser.pause(1_000);
    expect(await $(DROP_DIALOG).isExisting()).toBe(false);
    expect(depotListing()).toBe(before);
  });

  it.skip(
    "plus de 100 000 éléments refusés — couvert par le test Rust sftp::drop::local::too_many_entries_are_refused (100 000 fichiers trop longs à créer à chaque lancement)",
  );

  it("cible supprimée sur le serveur avant l'analyse : refus, rien envoyé", async () => {
    await openFolder(APP);
    await hover([NOTES], { row: "data" });
    await callout();
    await browser.pause(500);
    sh(`rm -rf ${APP}/data`);
    await release([NOTES], { row: "data" });
    await waitToast("Analyse du dépôt impossible");
    expect(await $(DROP_DIALOG).isExisting()).toBe(false);
    expect(sh(`ls ${APP}`).split("\n")).not.toContain("data");
    seedRemote();
  });
});
