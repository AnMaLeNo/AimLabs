#!/usr/bin/env node
// Prend des captures de chaque page, à plusieurs tailles et dans plusieurs situations, avec le Chrome de la machine et le
// faux labo. Rien n'est téléchargé ; le profil du navigateur est jetable.
//
//   npm run captures                       tout, dans web/captures/ (hors du dépôt)
//   npm run captures -- partie             celles dont le nom contient « partie »
//   CAPTURES=/un/dossier npm run captures  dans un autre dossier

import { mkdirSync } from "node:fs";
import { join } from "node:path";

import { chromium } from "playwright-core";
import { createServer } from "vite";

const folder = process.env.CAPTURES ?? join(import.meta.dirname, "../captures");
const filter = process.argv[2] ?? "";

const SIZES = {
  "1280x720": { width: 1280, height: 720 },
  "2560x1440": { width: 2560, height: 1440 },
  "390x844": { width: 390, height: 844, phone: true },
  // La plus petite fenêtre que le jeu accepte (`SMALLEST` dans `crates/game`).
  "960x540": { width: 960, height: 540, window: true },
  // Plus petit que le jeu ne le permet : tout doit rester à portée, même serré.
  "640x360": { width: 640, height: 360, window: true },
};

/** Sans jeu, pas de fenêtre du jeu. */
const GAMELESS = ["sans-jeu", "coupe", "code"];

const stage = async (page, name) => (await page.getByRole("radio", { name }).click(), page.waitForTimeout(700));

/** Ouvre le premier résultat de la liste qui répond à ces critères. */
const openRun = (match) => async (page) => {
  const runs = await page.evaluate(() => fetch("/api/runs").then((response) => response.json()));
  const run = runs.find(match);
  await page.goto(`${new URL(page.url()).origin}/resultats/${run.id}`);
  await page.waitForTimeout(700);
};

/** Compare les `count` premiers résultats qui répondent à ces critères. */
const compareRuns = (match, count) => async (page) => {
  const runs = await page.evaluate(() => fetch("/api/runs").then((response) => response.json()));
  const ids = runs.filter(match).slice(0, count).map((run) => run.id);
  await page.goto(`${new URL(page.url()).origin}/resultats/comparer?ids=${ids.join(",")}`);
  await page.waitForTimeout(700);
};

/** Fait passer au jeu lui-même la plus courte des épreuves, et attend son résultat. */
const quickBench = async (page) => {
  const bench = { kind: "aim", acquisitions: 1, trackingSeconds: 1, trackingSpeeds: [], distances: [8], target: "jett", weapon: "vandal", seed: 1 };
  await page.request.post(`${new URL(page.url()).origin}/api/game`, { data: { do: "startBench", with: { bench, player: "oracle" } } });
  await page.waitForTimeout(2500);
};

/** Demande un bot de ce nom, depuis la liste des bots. */
const newBot = (name) => async (page) => {
  const tab = page.getByRole("radio", { name: "Bots" });
  if (await tab.count()) await tab.click();
  await page.getByRole("textbox", { name: "Nom du nouveau bot" }).fill(name);
  await page.getByRole("button", { name: "Créer le bot" }).click();
  await page.waitForTimeout(400);
  await page.getByRole("button", { name: "Créer le bot" }).scrollIntoViewIfNeeded();
};

const CAPTURES = [
  { name: "partie", path: "/", scenario: "vivant", whole: true },
  { name: "partie-dans-le-jeu", path: "/", scenario: "vivant", embedded: true, only: ["1280x720", "2560x1440"] },
  { name: "partie-arene", path: "/", scenario: "vivant", wait: 1500, before: (page) => stage(page, "Arène") },
  { name: "partie-vitrine", path: "/", scenario: "vivant", before: (page) => stage(page, "Vitrine") },
  { name: "partie-carre-vite", path: "/", scenario: "vivant", before: async (page) => (await page.getByRole("radio", { name: "Carré" }).click(), await page.getByRole("spinbutton", { name: "Vitesse" }).fill("9"), await page.keyboard.press("Enter"), page.waitForTimeout(600)) },
  { name: "partie-loin", path: "/", scenario: "vivant", before: async (page) => (await page.getByRole("spinbutton", { name: "Distance" }).fill("32,5"), await page.keyboard.press("Enter"), page.waitForTimeout(600)) },
  { name: "partie-choix", path: "/", scenario: "vivant", before: async (page) => (await page.getByRole("button", { name: /Arme en main/ }).click(), page.keyboard.type("v")) },
  { name: "partie-verite", path: "/", scenario: "verite" },
  { name: "partie-arretee", path: "/", scenario: "a-l-arret" },
  { name: "partie-vide", path: "/", scenario: "vide" },
  { name: "partie-compile", path: "/", scenario: "compile" },
  { name: "partie-en-panne", path: "/", scenario: "en-panne" },
  { name: "partie-plante", path: "/", scenario: "plante", before: (page) => page.getByRole("radio", { name: "Bots" }).click() },
  { name: "partie-nouveau-resultat", path: "/", scenario: "vivant", before: quickBench },
  { name: "partie-ailleurs", path: "/", scenario: "ailleurs" },
  { name: "partie-en-cours", path: "/", scenario: "partie-en-cours", wait: 2600 },
  { name: "partie-nouveau-bot", path: "/", scenario: "a-l-arret", before: newBot("mon-bot") },
  { name: "partie-nom-de-bot-pris", path: "/", scenario: "vivant", before: newBot("tireur") },
  { name: "partie-arret", path: "/", scenario: "modele-manquant" },
  { name: "avis", path: "/", scenario: "avis" },
  { name: "partie-refus", path: "/", scenario: "refus", before: async (page) => (await page.getByRole("radio", { name: "Cercle" }).click(), page.waitForTimeout(300)) },
  { name: "partie-sans-jeu", path: "/", scenario: "sans-jeu" },
  { name: "partie-epreuve", path: "/", scenario: "epreuve" },
  { name: "coupure", path: "/", scenario: "vivant", before: async (page) => (await page.request.post(`${new URL(page.url()).origin}/api/faux/coupe`), page.waitForTimeout(900)) },
  { name: "injoignable", path: "/", scenario: "coupe" },
  { name: "code", path: "/", scenario: "code" },
  { name: "epreuve-traversee", path: "/epreuves", scenario: "vivant", whole: true },
  { name: "epreuve-situations", path: "/epreuves", scenario: "vivant", whole: true, before: (page) => page.getByRole("button", { name: /Situations de partie/ }).click() },
  { name: "epreuve-visee", path: "/epreuves", scenario: "verite", whole: true, before: (page) => page.getByRole("button", { name: /^Visée/ }).click() },
  { name: "epreuve-visee-toi", path: "/epreuves", scenario: "vivant", before: async (page) => (await page.getByRole("button", { name: /^Visée/ }).click(), page.getByRole("radio", { name: "Toi, à la souris" }).click()) },
  { name: "epreuve-en-cours", path: "/epreuves", scenario: "epreuve", wait: 9000 },
  { name: "epreuve-bot-parti", path: "/epreuves", scenario: "bot-parti" },
  { name: "epreuve-modele-manquant", path: "/epreuves", scenario: "modele-manquant" },
  { name: "epreuve-attend-un-bot", path: "/epreuves", scenario: "a-l-arret", before: async (page) => (await page.getByRole("button", { name: "Lancer l’épreuve" }).click(), page.waitForTimeout(500)) },
  { name: "epreuve-refusee", path: "/epreuves", scenario: "vivant", before: async (page) => { for (const metres of [5, 10, 20, 30]) await page.getByRole("button", { name: `${metres} m`, exact: true }).click(); await page.waitForTimeout(400); } },
  { name: "epreuve-sans-jeu", path: "/epreuves", scenario: "sans-jeu" },
  { name: "epreuve-tirer-eteint", path: "/epreuves", scenario: "debutant" },
  { name: "resultat-sans-balle", path: "/resultats", scenario: "vivant", before: openRun((run) => run.player.name === "Débutant") },
  { name: "resultat-bot-parti", path: "/resultats", scenario: "vivant", before: openRun((run) => run.interrupted?.kind === "botLeft") },
  { name: "resultat-signalements-a-tort", path: "/resultats", scenario: "vivant", whole: true, before: openRun((run) => run.player.name === "Couleur" && run.bench.kind === "crossing") },
  { name: "resultat-traversee", path: "/resultats", scenario: "vivant", whole: true, before: openRun((run) => run.bench.kind === "crossing") },
  { name: "resultat-hauteurs", path: "/resultats", scenario: "vivant", whole: true, before: openRun((run) => run.bench.heights?.length > 1) },
  { name: "resultat-situations", path: "/resultats", scenario: "vivant", whole: true, before: openRun((run) => run.bench.kind === "situations") },
  { name: "comportement", path: "/comportement", scenario: "vivant", whole: true },
  { name: "comportement-humain", path: "/comportement", scenario: "vivant", whole: true, before: async (page) => (await page.getByRole("link", { name: /Toi, sans bot/ }).first().click(), page.waitForTimeout(500)) },
  { name: "comportement-en-cours", path: "/comportement", scenario: "partie-en-cours", wait: 2600, before: async (page) => (await page.locator("li a").first().click(), page.waitForTimeout(500)) },
  { name: "comportement-vide", path: "/comportement", scenario: "vide" },
  { name: "comportement-sans-note", path: "/comportement", scenario: "sans-reference" },
  { name: "reglages", path: "/reglages", scenario: "vivant", whole: true },
  { name: "reglages-au-repos", path: "/reglages", scenario: "a-l-arret" },
  { name: "reglages-touche", path: "/reglages", scenario: "vivant", before: (page) => page.getByRole("button", { name: /Recharger : changer/ }).click() },
  { name: "reglages-conflit", path: "/reglages", scenario: "vivant", before: async (page) => (await page.getByRole("button", { name: /Recharger : changer/ }).click(), page.keyboard.press("KeyV")) },
  { name: "detecteur", path: "/detecteur", scenario: "vivant", whole: true },
  { name: "detecteur-entrainement", path: "/detecteur", scenario: "entrainement", whole: true },
  { name: "detecteur-compile", path: "/detecteur", scenario: "entrainement-compile" },
  { name: "detecteur-rate", path: "/detecteur", scenario: "entrainement-rate", whole: true },
  { name: "detecteur-sans-nvidia", path: "/detecteur", scenario: "sans-nvidia", whole: true },
  { name: "resultats", path: "/resultats", scenario: "vivant", whole: true },
  { name: "resultats-date", path: "/resultats?vue=date", scenario: "vivant", before: (page) => page.locator("input[type=checkbox]").nth(1).check() },
  { name: "resultats-vide", path: "/resultats", scenario: "vide" },
  { name: "comparer-traversee", path: "/resultats", scenario: "vivant", whole: true, before: compareRuns((run) => run.bench.kind === "crossing" && run.bench.distances.length === 4 && run.bench.success === "oneBullet" && !run.interrupted, 3) },
  { name: "comparer-rien-de-reussi", path: "/resultats", scenario: "vivant", before: compareRuns((run) => run.bench.speeds?.passes === 10, 2) },
  { name: "comparer-situations", path: "/resultats", scenario: "vivant", whole: true, before: compareRuns((run) => run.bench.kind === "situations", 4) },
  { name: "comparer-visee", path: "/resultats", scenario: "vivant", whole: true, before: compareRuns((run) => run.bench.kind === "aim", 2) },
  { name: "resultat-visee", path: "/resultats", scenario: "vivant", whole: true, before: openRun((run) => run.bench.kind === "aim") },
];

/** Derrière une page qui se croit dans la fenêtre du jeu : un ciel et un sol, pour juger de la lisibilité. */
const SCENE = `html[data-embedded] { background: linear-gradient(rgb(26 56 133), rgb(128 153 194) 50%, rgb(153 163 173) 50%, rgb(51 54 56) 72%) fixed; }`;

mkdirSync(folder, { recursive: true });
const server = await createServer({ server: { port: 0 }, logLevel: "error" });
await server.listen();
const base = server.resolvedUrls.local[0].replace(/\/$/, "");
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? "/usr/bin/google-chrome-stable", args: ["--password-store=basic"] });

let failures = 0;
try {
  for (const capture of CAPTURES) {
    for (const [label, size] of Object.entries(SIZES)) {
      const file = `${capture.name}-${label}.png`;
      const { scenario } = capture;
      if (!file.includes(filter) || (capture.only && !capture.only.includes(label)) || (size.window && GAMELESS.includes(scenario))) continue;
      await fetch(`${base}/api/faux/${scenario}`, { method: "POST" });
      const context = await browser.newContext({ viewport: { width: size.width, height: size.height }, deviceScaleFactor: size.phone || size.window ? 2 : 1, hasTouch: size.phone, isMobile: size.phone, locale: "fr-FR", reducedMotion: capture.still ? "reduce" : "no-preference" });
      const page = await context.newPage();
      const problems = [];
      page.on("pageerror", (error) => problems.push(error.message));
      page.on("console", (message) => message.type() === "error" && !/Failed to load resource|WebSocket connection/.test(message.text()) && problems.push(message.text()));
      const embedded = size.window || (capture.embedded && !size.phone);
      if (embedded) await page.goto(`${base}/?embedded`);
      await page.goto(`${base}${capture.path}`);
      if (embedded) await page.addStyleTag({ content: SCENE });
      await page.waitForTimeout(capture.wait ?? 900);
      try {
        await capture.before?.(page, size);
      } catch (error) {
        problems.push(`geste impossible : ${error.message.split("\n")[0]}`);
      }
      await page.waitForTimeout(250);
      // Une page qui dépasse en largeur se voit mal sur une image : on le mesure.
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
      if (overflow > 0) problems.push(`la page déborde de ${overflow} px en largeur`);
      await page.screenshot({ path: join(folder, file), fullPage: false });
      if (capture.whole) await wholePage(page, join(folder, file.replace(".png", "-entiere.png")));
      await context.close();
      console.log(`${file}${problems.length ? `\n  ! ${problems.join("\n  ! ")}` : ""}`);
      failures += problems.length;
    }
  }
} finally {
  await browser.close();
  await server.close();
}
console.log(`\n${folder}${failures ? ` (${failures} problèmes signalés plus haut)` : ""}`);
process.exit(failures ? 1 : 0);

/** La page défile dans son cadre : on agrandit la fenêtre jusqu'à tout voir. */
async function wholePage(page, path) {
  const height = await page.evaluate(() => {
    const main = document.querySelector("main");
    return window.innerHeight + main.scrollHeight - main.clientHeight;
  });
  await page.setViewportSize({ width: page.viewportSize().width, height: Math.min(6000, height) });
  await page.waitForTimeout(300);
  await page.screenshot({ path });
}
