import { act, cleanup, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import type { BenchConfig, GameSnapshot } from "../../api/types";
import { DEFAULTS } from "../../domain/bench";
import { BOT, fakeLive, GAME, LAB, run, serve, show } from "../../test/world";
import { Launch } from "./Launch";

function open(snapshot: GameSnapshot | null, bench: BenchConfig = DEFAULTS.crossing) {
  const asked = serve({ "GET /api/lab": LAB, "GET /api/runs": [run({ id: "x" }), run({ id: "y", bench: { ...DEFAULTS.crossing, weapon: "vandal" }, headline: { value: 99, unit: "metresPerSecond" } })], "POST /api/game": null });
  const world = fakeLive();
  show(<Launch bench={bench} onStarted={() => {}} />, world.live);
  act(() => world.say(snapshot));
  return { ...world, asked, user: userEvent.setup() };
}

it("lance l'épreuve telle qu'elle est préparée, ou la fait passer au jeu", async () => {
  const { asked, user } = open({ ...GAME, bot: BOT });
  await user.click(screen.getByRole("button", { name: "Lancer l’épreuve" }));
  await waitFor(() => expect(asked.at(-1)?.body).toEqual({ do: "startBench", with: { bench: DEFAULTS.crossing, oracle: false } }));
  await user.click(screen.getByRole("button", { name: "Mesurer le plafond" }));
  await waitFor(() => expect(asked.at(-1)?.body).toEqual({ do: "startBench", with: { bench: DEFAULTS.crossing, oracle: true } }));
});

it("dit qui passera l'épreuve : un bot tire sans viser, une personne vise", () => {
  open(GAME);
  expect(screen.getByText("Le premier bot qui se connecte")).toBeVisible();
  expect(screen.getByText(/Aucun bot n’est connecté/)).toBeVisible();
  cleanup();
  open(GAME, DEFAULTS.aim);
  expect(screen.getByText("Toi, à la souris")).toBeVisible();
});

it("ne lance rien quand rien ne pourrait réussir, et propose d'y remédier", async () => {
  const { sent, user } = open({ ...GAME, bot: BOT, settings: { ...GAME.settings, rules: { ...GAME.settings.rules, fire: false } } });
  expect(screen.getByRole("button", { name: "Lancer l’épreuve" })).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "L’autoriser à tirer" }));
  expect(sent).toHaveBeenCalledWith({ do: "setRules", with: { ...GAME.settings.rules, fire: true } });
  expect(screen.getByRole("button", { name: "Lancer l’épreuve" })).toBeEnabled();
});

it("ne montre que les résultats obtenus avec ces réglages exacts", async () => {
  open(GAME);
  expect(await screen.findByRole("link", { name: /Tireur/ })).toHaveTextContent("40,0");
  expect(screen.queryByText(/99,0/)).not.toBeInTheDocument();
});

it("sans jeu, se prépare mais ne se lance pas", () => {
  open(null);
  expect(screen.getByRole("button", { name: "Lancer l’épreuve" })).toBeDisabled();
  expect(screen.getByText(/Aucun jeu ouvert/)).toBeVisible();
});
