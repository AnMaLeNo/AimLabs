import { act, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { App } from "./App";
import { fakeLive, GAME, LAB, serve } from "./test/world";

vi.mock("./features/settings/SettingsPage", () => ({
  SettingsPage() {
    throw new Error("sensibilité introuvable");
  },
}));

it("une page qui plante dit son erreur, et laisse de quoi reprendre la partie", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  serve({ "GET /api/lab": { ...LAB, embedded: true }, "GET /api/runs": [] });
  history.replaceState(null, "", "/reglages");
  const { live, say } = fakeLive();
  render(<App live={live} />);
  act(() => say(GAME));
  expect(await screen.findByText("sensibilité introuvable")).toBeVisible();
  expect(await screen.findByRole("button", { name: /Reprendre/ })).toBeVisible();
});
