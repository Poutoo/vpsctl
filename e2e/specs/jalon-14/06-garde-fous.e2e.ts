/**
 * docs/tests-jalon-14.md, section 6 : très grosse arborescence et
 * destination ~/.ssh, chacune avec sa case à cocher ; authorized_keys jamais
 * déposé.
 */
import { $, expect } from "@wdio/globals";
import {
  APP,
  AUTHORIZED_KEYS,
  MONOREPO,
  MONOREPO_FILES,
  PUBLIC_KEY,
  SSH_DIR,
  clearBatches,
  cleanLocal,
  closeDialog,
  dropAndSummarize,
  seedLocal,
  seedRemote,
  sendButton,
  summaryTitle,
  waitBatchEnd,
} from "../../support/drop.ts";
import { openFolder } from "../../support/editor.ts";
import { sh } from "../../support/target.ts";
import { connect, dismissToasts, textOf } from "../../support/ui.ts";

const plain = (text: string) => text.replace(/\s/g, " ");

describe("Jalon 14 · 6. Garde-fous", () => {
  before(async () => {
    seedLocal();
    seedRemote();
    await connect();
  });

  after(() => {
    cleanLocal();
    seedRemote();
  });

  afterEach(async () => {
    await dismissToasts();
  });

  it("très grosse arborescence : avertissement, envoi après la case seulement", async () => {
    await openFolder(APP);
    await dropAndSummarize([MONOREPO], "list");
    const warning = plain(await textOf('[data-testid="drop-warning-large"]'));
    expect(warning).toMatch(/^TRÈS GROSSE ARBORESCENCE/i);
    expect(warning).toContain(
      `${plain(MONOREPO_FILES.toLocaleString("fr-FR"))} fichiers, au-delà du seuil de 5 000.`,
    );
    expect(warning).toContain("Une coupure de liaison suspend la file");
    const send = await sendButton();
    expect(await send.isEnabled()).toBe(false);
    await $('[data-testid="drop-ack-large"]').click();
    expect(await send.isEnabled()).toBe(true);
    await closeDialog();
  });

  it("~/.ssh : avertissement, authorized_keys refusé, seule la clé publique part", async () => {
    const keysBefore = sh(`md5sum ${SSH_DIR}/authorized_keys`);
    await openFolder(SSH_DIR);
    await dropAndSummarize([PUBLIC_KEY, AUTHORIZED_KEYS], "list");
    expect(await summaryTitle()).toBe("Déposer 2 éléments dans ~/.ssh");
    expect(await textOf('[data-testid="drop-warning-ssh"]')).toMatch(
      /^DESTINATION SENSIBLE · ~\/\.SSH/i,
    );
    const refused = await textOf(
      '[data-testid="drop-refused"] [data-reason="authorizedKeys"]',
    );
    expect(refused).toContain("authorized_keys");
    expect(refused).toContain("contournerait les vérifications de l'éditeur");
    expect(refused).toContain("Modifier dans l'éditeur");

    const send = await sendButton();
    expect(plain(await send.getText())).toBe("Envoyer 1 fichier");
    expect(await send.isEnabled()).toBe(false);
    await $('[data-testid="drop-ack-ssh"]').click();
    await send.click();
    expect(await waitBatchEnd()).toBe("done");
    expect(sh(`cat ${SSH_DIR}/id_deploy.pub`)).toContain("deploy@e2e");
    expect(sh(`md5sum ${SSH_DIR}/authorized_keys`)).toBe(keysBefore);
    await clearBatches();
  });

  it.skip(
    "dépôt plus gros que l'espace libre : refus InsufficientSpace — Manuel : impossible de remplir le disque de la cible",
  );
});
