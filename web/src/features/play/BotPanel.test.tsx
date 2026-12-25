import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { RequestError } from "../../api/http";
import type { BotProgramState } from "../../api/types";
import { DEFAULTS } from "../../domain/bench";
import { BOT, fakeLive, GAME, LAB, serve, show } from "../../test/world";
import { BotPanel } from "./BotPanel";

function open(answers: Record<string, unknown> = {}) {
  const asked = serve(answers);
  const world = fakeLive();
  show(<BotPanel />, world.live);
  const state = (kind: BotProgramState) => act(() => world.live.receive({ kind: "bots", programs: [{ id: "tireur", name: "Tireur", description: "Tire.", state: kind }] }));
  act(() => world.say(GAME));
  return { ...world, asked, state, user: userEvent.setup() };
}

it("sans bot, propose ceux qu'on peut lancer", async () => {
  const { asked, state, user } = open({ "POST /api/bots/tireur/start": null });
  state({ kind: "stopped" });
  await user.click(screen.getByRole("button", { name: "Lancer Tireur" }));
  expect(asked).toContainEqual(expect.objectContaining({ method: "POST", path: "/api/bots/tireur/start" }));
});

it("quand il ne se compile pas, ouvre son journal et met la première erreur en clair", () => {
  const { live, state } = open();
  state({ kind: "building" });
  act(() =>
    live.receive({
      kind: "botLog",
      reset: true,
      lines: ["   Compiling tireur v0.3.0", "error[E0425]: cannot find value `conf` in this scope", "  --> bots/tireur/src/main.rs:41:32", "error: could not compile `tireur`"].map((text) => ({ from: "error", text })),
    }),
  );
  state({ kind: "failed", code: 101 });
  expect(screen.getByText("Arrêté sur une erreur (code 101).")).toBeVisible();
  expect(screen.getByRole("alert")).toHaveTextContent("cannot find value `conf` in this scopebots/tireur/src/main.rs:41:32");
});

it("tombé en marche, dit pourquoi même quand on regarde la liste des bots", async () => {
  const { live, state, user } = open();
  const lines = ["thread 'main' panicked at bots/tireur/src/main.rs:12:9:", "index out of bounds: the len is 3 but the index is 7"].map((text) => ({ from: "error" as const, text }));
  act(() => live.receive({ kind: "botLog", reset: true, lines }));
  state({ kind: "failed", code: 101 });
  await user.click(screen.getByRole("radio", { name: "Bots" }));
  expect(screen.getByRole("alert")).toHaveTextContent("index out of bounds: the len is 3 but the index is 7bots/tireur/src/main.rs:12:9");
});

it("n'attribue aux règles que les refus venus depuis qu'elles sont là", () => {
  const { say } = open();
  const rules = { ...GAME.settings.rules, look: false };
  const refused = (count: number, own = rules) => act(() => say({ ...GAME, settings: { ...GAME.settings, rules: own }, bot: { ...BOT, refused: count } }));
  refused(0);
  refused(1042);
  expect(screen.getByText(/tourner la vue/)).toHaveTextContent(/1\s042 commandes sans effet/);
  // On lui rend la vue, on lui retire le tir : les 1 042 d'avant n'y sont pour rien.
  refused(1042, { ...rules, look: true, fire: false });
  expect(screen.queryByText(/sans effet/)).not.toBeInTheDocument();
  refused(1045, { ...rules, look: true, fire: false });
  expect(screen.getByText(/de tirer/)).toHaveTextContent("3 commandes sans effet");
});

it("dit qu'il joue même en pause, et compte les images d'un bot lent", () => {
  const { say } = open();
  act(() => say({ ...GAME, bot: { ...BOT, framesPerSecond: 0.12 } }));
  expect(screen.getByRole("switch", { name: "Armé : il joue, même en pause" })).toBeChecked();
  expect(screen.getByText(/0,1 image\/s/)).toBeVisible();
  act(() => say({ ...GAME, playing: true, bot: { ...BOT, framesPerSecond: 403 } }));
  expect(screen.getByRole("switch", { name: "Armé : il joue" })).toBeChecked();
  expect(screen.getByText(/405 images\/s/)).toBeVisible();
});

it("crée un bot sous le nom demandé, puis dit où est son code et comment le lancer", async () => {
  const { asked, live, user } = open({ "GET /api/lab": LAB, "POST /api/bots": null, "POST /api/bots/mon-bot/start": null });
  await user.type(screen.getByRole("textbox", { name: "Nom du nouveau bot" }), "Mon bot");
  await user.click(screen.getByRole("button", { name: "Créer le bot" }));
  expect(asked).toContainEqual({ method: "POST", path: "/api/bots", body: { name: "mon-bot" } });
  expect(await screen.findByRole("button", { name: /\/aimlabs\/bots\/mon-bot\/src\/main\.rs$/ })).toBeVisible();
  act(() => live.receive({ kind: "bots", programs: [{ id: "mon-bot", name: "mon-bot", description: "", state: { kind: "stopped" } }] }));
  const [, launch] = screen.getAllByRole("button", { name: "Lancer mon-bot" });
  if (launch) await user.click(launch);
  expect(asked.at(-1)).toMatchObject({ method: "POST", path: "/api/bots/mon-bot/start" });
});

it("un nom refusé garde ce qu'on a tapé et montre la phrase du labo", async () => {
  const { user } = open({ "GET /api/lab": LAB, "POST /api/bots": new RequestError("Il y a déjà un bot « tireur ».", 409) });
  await user.type(screen.getByRole("textbox", { name: "Nom du nouveau bot" }), "tireur{Enter}");
  expect(await screen.findByRole("alert")).toHaveTextContent("Il y a déjà un bot « tireur ».");
  expect(screen.getByRole("textbox", { name: "Nom du nouveau bot" })).toHaveValue("tireur");
});

it("connecté, montre ses paramètres et les lui transmet", async () => {
  const { say, sent, state, user } = open();
  state({ kind: "running" });
  act(() => say({ ...GAME, bot: BOT }));
  await user.click(screen.getByRole("switch", { name: "Anticiper" }));
  expect(sent).toHaveBeenLastCalledWith({ do: "setBotParam", with: { id: "anticipate", value: false } });
  expect(screen.getByRole("switch", { name: "Anticiper" })).not.toBeChecked();
});

it("pendant une épreuve, ses paramètres ne bougent plus", () => {
  const { say, state } = open();
  state({ kind: "running" });
  const bench = { bench: DEFAULTS.crossing, player: "bot", progress: 0, remainingSeconds: 60, step: { kind: "settling" }, done: 0, succeeded: 0 } as const;
  act(() => say({ ...GAME, playing: true, bot: BOT, bench }));
  expect(screen.getByRole("switch", { name: "Anticiper" })).toBeDisabled();
  expect(screen.getByRole("switch", { name: "Armé le temps de l’épreuve" })).toBeDisabled();
});

it("un réglage refusé revient en arrière et dit pourquoi, à côté de lui", async () => {
  serve({});
  const world = fakeLive(() => Promise.reject(new RequestError("Le bot vient de partir.", 409)));
  show(<BotPanel />, world.live);
  act(() => world.say({ ...GAME, bot: BOT }));
  await userEvent.setup().click(screen.getByRole("switch", { name: "Anticiper" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Le bot vient de partir.");
  expect(screen.getByRole("switch", { name: "Anticiper" })).toBeChecked();
});
