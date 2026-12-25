import { act, cleanup, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it } from "vitest";

import type { DetectorOverview, ModelInfo, TrainingStatus } from "../../api/types";
import { fakeLive, serve, show } from "../../test/world";
import { DetectorPage } from "./DetectorPage";

const model = (id: string): ModelInfo => ({ id, createdAt: 1, builtin: id === "base", parameters: 2.9, steps: 1000, evaluation: [] });
const training: TrainingStatus = { request: { name: "loin", steps: 20_000, from: "base" }, state: { kind: "building" }, step: 0, stepsPerSecond: 0, loss: [], evaluation: [] };

beforeEach(() => localStorage.clear());

function open(change: Partial<DetectorOverview> = {}) {
  const asked = serve({ "POST /api/detector/training": null, "DELETE /api/detector/training": null });
  const { live } = fakeLive();
  show(<DetectorPage />, live);
  const tell = (next: Partial<DetectorOverview>) => act(() => live.receive({ kind: "detector", overview: { models: [model("base")], training: null, obstacle: null, ...next } }));
  tell(change);
  return { asked, live, tell, user: userEvent.setup() };
}

it("dit ce qui empêche d'entraîner avant qu'on essaie", () => {
  const { tell } = open({ obstacle: "Il faut une carte NVIDIA." });
  expect(screen.getByText("Il faut une carte NVIDIA.")).toBeVisible();
  expect(screen.queryByRole("button", { name: /entraînement/ })).not.toBeInTheDocument();
  tell({ obstacle: null });
  expect(screen.getByRole("button", { name: "Lancer l’entraînement" })).toBeVisible();
});

it("un entraînement arrêté se redemande à l'identique d'un clic, et la page dit qu'il reprend", async () => {
  const { asked, tell, user } = open();
  await user.type(screen.getByRole("textbox", { name: "Nom du nouveau modèle" }), "loin");
  await user.click(screen.getByRole("button", { name: "Lancer l’entraînement" }));
  await waitFor(() => expect(asked).toHaveLength(1));
  tell({ training });
  await user.click(screen.getByRole("button", { name: "Arrêter" }));
  tell({ training: null });
  await user.click(screen.getByRole("button", { name: "Reprendre l’entraînement" }));
  await waitFor(() => expect(asked.at(-1)).toEqual(asked[0]));
  // Un seul réglage changé, et c'est un autre entraînement.
  await user.type(screen.getByRole("textbox", { name: "Nom du nouveau modèle" }), "2");
  expect(screen.getByRole("button", { name: "Lancer l’entraînement" })).toBeVisible();
});

it("un entraînement allé au bout n'a rien à reprendre, même son modèle supprimé", async () => {
  const { tell, user } = open();
  await user.type(screen.getByRole("textbox", { name: "Nom du nouveau modèle" }), "loin{Enter}");
  tell({ training });
  tell({ models: [model("loin"), model("base")] });
  expect(screen.getByRole("textbox", { name: "Nom du nouveau modèle" })).toHaveValue("");
  cleanup();
  open();
  expect(screen.getByRole("textbox", { name: "Nom du nouveau modèle" })).toHaveValue("");
});

it("montre où il en est : il se compile, il se prépare, il apprend, et son journal quand rien d'autre ne bouge", () => {
  const { live, tell } = open({ training });
  act(() => live.receive({ kind: "trainingLog", reset: true, lines: [{ from: "error", text: "   Compiling burn" }] }));
  expect(screen.getByRole("heading", { name: "Il se compile : loin" })).toBeVisible();
  expect(screen.getByRole("log", { name: "Journal de l’entraînement" })).toHaveTextContent("Compiling burn");
  tell({ training: { ...training, state: { kind: "running" } } });
  expect(screen.getByRole("heading", { name: "Il se prépare : loin" })).toBeVisible();
  tell({ training: { ...training, state: { kind: "running" }, step: 2000, stepsPerSecond: 20 } });
  expect(screen.getByRole("heading", { name: "Il apprend : loin" })).toBeVisible();
  expect(screen.getByText(/2 000 pas sur 20 000, 20 pas\/s, encore 15 min/)).toBeVisible();
  expect(screen.queryByRole("log")).not.toBeInTheDocument();
});

it("tombé, dit pourquoi, et propose de le reprendre", () => {
  open({ training: { ...training, state: { kind: "failed", why: "L'entraînement s'est arrêté (code 101).\nCUDA out of memory" }, step: 900 } });
  expect(screen.getByRole("alert")).toHaveTextContent("L'entraînement s'est arrêté (code 101).CUDA out of memory");
  // D'où qu'il ait été lancé, le redemander tel quel le fait reprendre.
  expect(screen.getByRole("textbox", { name: "Nom du nouveau modèle" })).toHaveValue("loin");
  expect(screen.getByRole("button", { name: "Reprendre l’entraînement" })).toBeEnabled();
});
