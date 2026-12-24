#!/usr/bin/env node
// Prend des captures de chaque page, à trois tailles et dans plusieurs situations, avec le Chrome de la machine et le
// faux labo. Rien n'est téléchargé ; le profil du navigateur est jetable.
//
//   npm run captures                       tout
//   npm run captures -- partie             celles dont le nom contient « partie »
//   CAPTURES=/un/dossier npm run captures  ailleurs que dans le dossier habituel

import { mkdirSync } from "node:fs";
import { join } from "node:path";

import { chromium } from "playwright-core";
import { createServer } from "vite";

const folder = process.env.CAPTURES ?? "/home/agent/.claude/jobs/bfdfb338/tmp/captures-web";
const filter = process.argv[2] ?? "";

const SIZES = {
  "1280x720": { width: 1280, height: 720 },
  "2560x1440": { width: 2560, height: 1440 },
  "390x844": { width: 390, height: 844, phone: true },
};

const CAPTURES = [
  { name: "partie", path: "/", scenario: "vivant" },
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
      if (!file.includes(filter) || (capture.only && !capture.only.includes(label))) continue;
      const { scenario } = capture;
      await fetch(`${base}/api/faux/${scenario}`, { method: "POST" });
      const context = await browser.newContext({ viewport: { width: size.width, height: size.height }, deviceScaleFactor: size.phone ? 2 : 1, hasTouch: size.phone, isMobile: size.phone, locale: "fr-FR", reducedMotion: capture.still ? "reduce" : "no-preference" });
      const page = await context.newPage();
      const problems = [];
      page.on("pageerror", (error) => problems.push(error.message));
      page.on("console", (message) => message.type() === "error" && !/Failed to load resource|WebSocket connection/.test(message.text()) && problems.push(message.text()));
      const embedded = capture.embedded && !size.phone;
      await page.goto(`${base}${capture.path}${embedded ? `${capture.path.includes("?") ? "&" : "?"}dans-le-jeu` : ""}`);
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
