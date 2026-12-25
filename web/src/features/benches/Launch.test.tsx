import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import type { GameSnapshot, LabInfo } from "../../api/types";
import { DEFAULTS } from "../../domain/bench";
import { BOT, fakeLive, GAME, LAB, run, serve, show } from "../../test/world";
import { Launch } from "./Launch";

function open(snapshot: GameSnapshot | null, lab: LabInfo = LAB) {
  const asked = serve({ "GET /api/lab": lab, "GET /api/runs": [run({ id: "x" }), run({ id: "y", bench: { ...DEFAULTS.crossing, weapon: "vandal" }, headline: { value: 99, unit: "metresPerSecond" } })], "POST /api/game": null });
  const world = fakeLive();
  show(<Launch bench={DEFAULTS.crossing} />, world.live);
  act(() => world.say(snapshot));
  const commands = () => asked.filter(({ path }) => path === "/api/game").map(({ body }) => (body as { do: string }).do);
  return { ...world, asked, commands, user: userEvent.setup() };
}

it("arme le bot, lance l'épreuve, puis rend la main dans la fenêtre du jeu", async () => {
  const { commands, user } = open({ ...GAME, bot: { ...BOT, armed: false } }, { ...LAB, embedded: true });
  await screen.findByText("Il est désarmé : il sera armé au départ.");
  await user.click(screen.getByRole("button", { name: "Lancer l’épreuve" }));
  await waitFor(() => expect(commands()).toEqual(["arm", "startBench", "resume"]));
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
