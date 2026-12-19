/**
 * docs/tests-jalon-15.md, section 1 : ce ne sont pas des scénarios
 * d'interface. Ils restent listés ici pour apparaître dans le rapport, mais
 * se lancent par leurs propres commandes (et par la CI).
 */
export {};

const REASON =
  "hors E2E : commande à lancer telle quelle (CI : .github/workflows/ci.yml)";

describe("Jalon 15 · 1. Tests automatisés", () => {
  it.skip(
    `cargo test --workspace, npm test, npm run typecheck, npm run lint — ${REASON}`,
  );
});
