import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, it } from "vitest";

import { RequestError } from "../../api/http";
import type { BenchConfig, GameSnapshot } from "../../api/types";
import { DEFAULTS } from "../../domain/bench";
import { BOT, fakeLive, GAME, LAB, run, serve, show } from "../../test/world";
import { Launch } from "./Launch";
import type { Aimer } from "./useDraft";

function open(snapshot: GameSnapshot | null, bench: BenchConfig = DEFAULTS.crossing, plan: unknown = { trials: 96, seconds: 176 }) {
  const asked = serve({ "GET /api/lab": LAB, "POST /api/bench/plan": plan, "GET /api/runs": [run({ id: "x" }), run({ id: "y", bench: { ...DEFAULTS.crossing, weapon: "vandal" }, headline: { value: 99, unit: "metresPerSecond" } })], "POST /api/game": null });
  const world = fakeLive();
  show(<Prepared bench={bench} />, world.live);
  act(() => world.say(snapshot));
  return { ...world, asked, user: userEvent.setup() };
}

function Prepared({ bench }: { bench: BenchConfig }) {
  const [aimer, setAimer] = useState<Aimer>("bot");
  return <Launch bench={bench} aimer={aimer} onAimer={setAimer} onStarted={() => {}} />;
}

it("lance l'épreuve telle qu'elle est préparée, ou la fait passer au jeu", async () => {
  const { asked, user } = open({ ...GAME, bot: BOT });
  await user.click(screen.getByRole("button", { name: "Lancer l’épreuve" }));
  await waitFor(() => expect(asked.at(-1)?.body).toEqual({ do: "startBench", with: { bench: DEFAULTS.crossing, player: "bot" } }));
  await user.click(screen.getByRole("button", { name: "Mesurer le plafond" }));
  await waitFor(() => expect(asked.at(-1)?.body).toEqual({ do: "startBench", with: { bench: DEFAULTS.crossing, player: "oracle" } }));
});

it("dit combien d'essais elle demande et combien de temps, d'après le jeu", async () => {
  const { asked } = open({ ...GAME, bot: BOT }, DEFAULTS.situations);
  expect(await screen.findByText("96")).toBeVisible();
  expect(screen.getByText("environ 3 min")).toBeVisible();
  expect(asked.find(({ path }) => path === "/api/bench/plan")?.body).toEqual(DEFAULTS.situations);
});

it("ne lance pas ce que le jeu ne peut pas jouer, et montre sa phrase", async () => {
  open({ ...GAME, bot: BOT }, { ...DEFAULTS.crossing, distances: [] }, new RequestError("Choisis au moins une distance et une hauteur de visée.", 422));
  expect(await screen.findByText("Choisis au moins une distance et une hauteur de visée.")).toBeVisible();
  expect(screen.getByRole("button", { name: "Lancer l’épreuve" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Mesurer le plafond" })).toBeDisabled();
});

it("tirer sans viser est l'affaire d'un bot : on ne choisit pas, et s'il n'est pas là on l'attend", () => {
  open(GAME);
  expect(screen.queryByRole("radio", { name: "Toi, à la souris" })).not.toBeInTheDocument();
  expect(screen.getByText("Le premier bot qui se connecte")).toBeVisible();
  expect(screen.getByText(/Aucun bot n’est connecté/)).toBeVisible();
});

it("viser, on choisit qui : un bot qui part ne met pas la personne à sa place", async () => {
  const { asked, say, user } = open({ ...GAME, bot: BOT }, DEFAULTS.aim);
  const launched = async (player: string) => {
    await user.click(screen.getByRole("button", { name: "Lancer l’épreuve" }));
    await waitFor(() => expect(asked.at(-1)?.body).toEqual({ do: "startBench", with: { bench: DEFAULTS.aim, player } }));
  };
  act(() => say(GAME));
  await launched("bot");
  act(() => say({ ...GAME, bot: BOT }));
  await user.click(screen.getByRole("radio", { name: "Toi, à la souris" }));
  await launched("human");
});

it("dit pourquoi la dernière épreuve s'est arrêtée toute seule, et mène à ce qu'elle a mesuré", () => {
  const stopped = { at: 1, bench: DEFAULTS.crossing, player: "bot", why: { kind: "botLeft", name: "Tireur" }, run: "partiel" } as const;
  const { say } = open({ ...GAME, stopped });
  expect(screen.getByText(/« Tireur » s’est déconnecté/)).toBeVisible();
  expect(screen.getByRole("link", { name: "Voir ce qu’elle a mesuré" })).toHaveAttribute("href", "/resultats/partiel");
  act(() => say({ ...GAME, stopped: { ...stopped, why: { kind: "stopped" } } }));
  expect(screen.queryByRole("link", { name: "Voir ce qu’elle a mesuré" })).not.toBeInTheDocument();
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

it("prévient qu'un bot ne tirera pas, et allume son réglage d'ici", async () => {
  const fire = { id: "fire", label: "Tirer", help: "", kind: { type: "toggle" as const }, default: false, key: null };
  const { sent, user } = open({ ...GAME, bot: { ...BOT, params: [fire], values: { fire: false } } });
  expect(screen.getByText(/il ne tirera pas une seule balle/)).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Allumer « Tirer »" }));
  expect(sent).toHaveBeenCalledWith({ do: "setBotParam", with: { id: "fire", value: true } });
  expect(screen.queryByText(/il ne tirera pas/)).not.toBeInTheDocument();
});

it("un échec dû à une coupure s'efface quand le labo revient", async () => {
  const world = open({ ...GAME, bot: BOT });
  serve({ "POST /api/game": () => Promise.reject(new Error("réseau")) });
  await world.user.click(screen.getByRole("button", { name: "Lancer l’épreuve" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Le labo ne répond pas.");
  act(() => {
    world.live.start();
    world.sockets.at(-1)?.onclose?.();
    world.live.start();
  });
  act(() => world.say({ ...GAME, bot: BOT }));
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
});
