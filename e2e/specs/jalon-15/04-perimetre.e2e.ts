/** docs/tests-jalon-15.md, section 4 : profils exposés et périmètre. */
import { $, browser, expect } from "@wdio/globals";
import { OTHER_PROFILE, PROFILE } from "../../support/appConfig.ts";
import {
  FOLDERS,
  FOLDER_ERROR,
  SCOPE,
  addFolder,
  exposeSwitch,
  folders,
  goClaude,
  goRoute,
  selectProfile,
  setExposed,
  settingsFile,
} from "../../support/mcp.ts";
import {
  button,
  go,
  restartApp,
  textOf,
  waitDialog,
} from "../../support/ui.ts";

function service(family: string) {
  return $(`[data-testid="mcp-service-${family}"]`);
}

async function waitFolders(expected: string[]) {
  await browser.waitUntil(
    async () => JSON.stringify(await folders()) === JSON.stringify(expected),
    { timeoutMsg: `dossiers attendus : ${expected.join(", ")}` },
  );
}

describe("Jalon 15 · 4. Profils exposés et périmètre", () => {
  it("aucun profil exposé ; exposer donne ~ et les trois familles", async () => {
    await goClaude();
    expect(await textOf('[data-testid="mcp-exposed-count"]')).toMatch(
      /^0 SUR 2$/i,
    );
    await setExposed(PROFILE.name, true);
    await selectProfile(PROFILE.name);
    await waitFolders(["~"]);
    for (const family of ["docker", "systemd", "compose"]) {
      expect(await service(family).isSelected()).toBe(true);
    }
    expect(settingsFile().profiles[PROFILE.id]).toMatchObject({
      exposed: true,
      folders: ["~"],
    });
  });

  it("dossiers : normalisés, doublon ignoré, refus avec leur message", async () => {
    await goClaude();
    await selectProfile(PROFILE.name);
    await addFolder("~/app");
    await addFolder("/srv/www/");
    await addFolder("~/app");
    await waitFolders(["~", "~/app", "/srv/www"]);

    const refusals: [string, string][] = [
      ["/", "/ est trop large : choisissez un dossier."],
      ["~/.ssh", "~/.ssh est toujours exclu."],
      ["~/.ssh/deploy", "~/.ssh est toujours exclu."],
      ["relatif", "Chemin absolu (/…) ou depuis le dossier personnel (~/…)."],
      ["~/app/../etc", "Les composants . et .. ne sont pas acceptés."],
    ];
    for (const [folder, message] of refusals) {
      await addFolder(folder);
      await $(FOLDER_ERROR).waitForDisplayed();
      expect(await textOf(FOLDER_ERROR)).toBe(message);
    }
    expect(await folders()).toEqual(["~", "~/app", "/srv/www"]);

    // La ligne ~/.ssh est verrouillée, sans bouton « Retirer ».
    const excluded = $(`${FOLDERS}.excluded`);
    expect(await textOf(excluded)).toBe("~/.ssh · toujours exclu");
    expect(await excluded.$("button").isExisting()).toBe(false);
    expect(await excluded.$('[aria-label="Non retirable"]').isExisting()).toBe(
      true,
    );

    await $(`${SCOPE} button[aria-label="Retirer /srv/www"]`).click();
    await waitFolders(["~", "~/app"]);
  });

  it("famille décochée : conservée au redémarrage", async () => {
    await goClaude();
    await selectProfile(PROFILE.name);
    await service("compose").click();
    await browser.waitUntil(
      async () => !(await service("compose").isSelected()),
    );
    await browser.pause(300);

    await restartApp();
    await goClaude();
    await selectProfile(PROFILE.name);
    expect(await service("compose").isSelected()).toBe(false);
    expect(await service("docker").isSelected()).toBe(true);
  });

  it("retirer puis remettre l'exposition : périmètre inchangé", async () => {
    await goClaude();
    await setExposed(PROFILE.name, false);
    await selectProfile(PROFILE.name);
    expect(await textOf(SCOPE)).toContain(
      "Exposez le profil pour régler son périmètre.",
    );
    await setExposed(PROFILE.name, true);
    await waitFolders(["~", "~/app"]);
    expect(await service("compose").isSelected()).toBe(false);
  });

  it("profil non exposé sélectionné : périmètre grisé et mention", async () => {
    await goClaude();
    await selectProfile(OTHER_PROFILE.name);
    expect(await textOf(SCOPE)).toMatch(/NON EXPOSÉ/i);
    expect(await textOf(SCOPE)).toContain(
      "Exposez le profil pour régler son périmètre.",
    );
    expect(await $('[data-testid="mcp-add-folder"]').isEnabled()).toBe(false);
    expect(await service("docker").isEnabled()).toBe(false);
    const remove = $(`${SCOPE} button[aria-label^="Retirer ~"]`);
    expect(await remove.getAttribute("aria-disabled")).toBe("true");
  });

  it("profil supprimé après exposition : son entrée disparaît de mcp.json", async () => {
    await goClaude();
    await setExposed(OTHER_PROFILE.name, true);
    expect(settingsFile().profiles[OTHER_PROFILE.id]?.exposed).toBe(true);

    await goRoute("/connect");
    await $('//a[normalize-space()="Nouveau profil"]').click();
    await $(
      `//button[.//span[normalize-space()="${OTHER_PROFILE.name}"]]`,
    ).click();
    await button("Supprimer…").click();
    await waitDialog();
    await go();
    await browser.waitUntil(
      () => settingsFile().profiles[OTHER_PROFILE.id] === undefined,
      {
        timeout: 10_000,
        timeoutMsg: "entrée du profil supprimé encore dans mcp.json",
      },
    );
    expect(settingsFile().profiles[OTHER_PROFILE.id]).toBeUndefined();

    await goClaude();
    expect(await exposeSwitch(OTHER_PROFILE.name).isExisting()).toBe(false);
  });
});
