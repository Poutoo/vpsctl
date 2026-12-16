/**
 * docs/tests-jalon-14.md, section 5 : fusion avec un dossier du serveur,
 * refusés (conflit de type, lien), fichiers existants ignorés ou écrasés
 * après un GO.
 */
import { $, browser, expect } from "@wdio/globals";
import {
  ASSETS,
  ASSETS_FILES,
  ASSETS_TOTAL,
  DEPOT,
  DROP_DIALOG,
  clearBatches,
  cleanLocal,
  dropAndSummarize,
  seedLocal,
  seedRemote,
  sendButton,
  waitBatchEnd,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { sh } from "../../support/target.ts";
import {
  DIALOG,
  connect,
  dialogText,
  dismissToasts,
  go,
  noGo,
  textOf,
  waitDialog,
} from "../../support/ui.ts";

const MAIN_CSS = `${DEPOT}/urbanflow-assets/css/main.css`;
/** Fichiers envoyables : ni fonts/ (conflit de type) ni vendor/ (lien). */
const SENDABLE = ASSETS_TOTAL - ASSETS_FILES.fonts - ASSETS_FILES.vendor;
const plain = (text: string) => text.replace(/\s/g, " ");

async function sendText(): Promise<string> {
  return plain(await (await sendButton()).getText());
}

describe("Jalon 14 · 5. Fusion et conflits", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    sh(`chmod 755 ${DEPOT}/urbanflow-assets/js/locked`);
    await connect();
  });

  after(() => cleanLocal());

  afterEach(async () => {
    await dismissToasts();
  });

  it("dossier présent : les contenus seront fusionnés", async () => {
    await openFolder(DEPOT);
    await dropAndSummarize([ASSETS], "list");
    expect(await textOf('[data-testid="drop-merge"]')).toMatch(
      /urbanflow-assets existe déjà sur le serveur : les contenus seront fusionnés\.$/,
    );
  });

  it("refusés avec leur raison, contenu non compté", async () => {
    const fonts = await textOf(
      '[data-testid="drop-refused"] [data-reason="typeConflict"]',
    );
    expect(fonts).toContain("urbanflow-assets/fonts");
    expect(fonts).toContain(
      "dossier local, mais un fichier du même nom existe sur le serveur",
    );
    const vendor = await textOf(
      '[data-testid="drop-refused"] [data-reason="symlinkOnServer"]',
    );
    expect(vendor).toContain("urbanflow-assets/vendor");
    expect(vendor).toContain("jamais suivi");
    expect(await textOf('[data-testid="drop-files"]')).toBe(String(SENDABLE));
  });

  it("existants listés, « Ignorer » par défaut, nombre envoyé en conséquence", async () => {
    const conflicts = await textOf('[data-testid="drop-conflicts"]');
    expect(conflicts).toMatch(/CONFLITS · 1 FICHIER DÉJÀ SUR LE SERVEUR/i);
    expect(conflicts).toContain("css/main.css");
    expect(await $('[data-testid="drop-policy-skip"]').isSelected()).toBe(true);
    expect(await sendText()).toBe(`Envoyer ${SENDABLE - 1} fichiers`);
  });

  it("« Écraser » : GO / NO GO détaillé ; NO GO garde le choix", async () => {
    await $('[data-testid="drop-policy-replace"]').click();
    expect(await sendText()).toBe("Écraser 1 fichier…");
    await (await sendButton()).click();
    await waitDialog();
    const text = await dialogText();
    expect(text).toContain("Remplacer 1 fichier sur le serveur ?");
    expect(text).toContain(
      "1 fichier du serveur sera remplacé par les versions locales.",
    );
    expect(text).toContain("Le remplacement est définitif");
    expect(plain(text)).toContain(
      `${SENDABLE - 1} autres fichiers sont ajoutés sans conflit.`,
    );
    expect(text).toContain("ne sont pas envoyés");
    await noGo();
    await $(`${DROP_DIALOG}[data-phase="summary"]`).waitForDisplayed();
    expect(await $('[data-testid="drop-policy-replace"]').isSelected()).toBe(
      true,
    );
  });

  it("envoi avec « Ignorer » : le fichier du serveur reste intact", async () => {
    await $('[data-testid="drop-policy-skip"]').click();
    await (await sendButton()).click();
    await $(DROP_DIALOG).waitForDisplayed({ reverse: true });
    expect(await waitBatchEnd()).toBe("done");
    expect(sh(`cat ${MAIN_CSS}`)).toBe("ancien");
    await clearBatches();
  });

  it("envoi avec « Écraser » après GO : version locale, droits conservés", async () => {
    seedRemote();
    sh(`chmod 755 ${DEPOT}/urbanflow-assets/js/locked`);
    await openFolder(DEPOT);
    await dropAndSummarize([ASSETS], "list");
    await $('[data-testid="drop-policy-replace"]').click();
    await (await sendButton()).click();
    await waitDialog();
    await go();
    await $(DIALOG).waitForDisplayed({ reverse: true });
    expect(await waitBatchEnd()).toBe("done");
    expect(sh(`cat ${MAIN_CSS}`)).toBe("css/main.css local\n");
    expect(sh(`stat -c %a ${MAIN_CSS}`).trim()).toBe("640");
    await browser.pause(200);
    await clearBatches();
  });
});
