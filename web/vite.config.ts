import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

import { fakeLab } from "./dev/plugin.ts";

// `npm run dev` fait tourner un faux labo (dossier `dev/`), pour travailler sans le jeu. Avec
// `AIMLABS_LAB=http://127.0.0.1:4646 npm run dev`, l'interface parle au vrai.
const lab = process.env.AIMLABS_LAB;

export default defineConfig({
  plugins: [react(), tailwindcss(), lab ? [] : fakeLab()],
  // Un seul morceau, exprès : la page vient de la même machine, et un onglet resté ouvert pendant une mise à jour
  // d'AimLabs ne va pas chercher des morceaux qui n'existent plus.
  build: { chunkSizeWarningLimit: 1000 },
  server: lab ? { proxy: { "/api": { target: lab, ws: true } } } : {},
  test: {
    environment: "jsdom",
    setupFiles: ["./src/test/setup.ts"],
    include: ["{src,dev}/**/*.test.{ts,tsx}"],
    // Une machine chargée, où tournent d'autres compilations, met parfois dix fois plus longtemps.
    testTimeout: 30_000,
    restoreMocks: true,
  },
});
