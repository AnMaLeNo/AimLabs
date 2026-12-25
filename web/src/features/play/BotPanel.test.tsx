import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { RequestError } from "../../api/http";
import type { BotProgramState } from "../../api/types";
import { DEFAULTS } from "../../domain/bench";
import { BOT, fakeLive, GAME, serve, show } from "../../test/world";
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
  const bench = { bench: DEFAULTS.crossing, progress: 0, remainingSeconds: 60, step: { kind: "settling" }, done: 0, succeeded: 0 } as const;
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
