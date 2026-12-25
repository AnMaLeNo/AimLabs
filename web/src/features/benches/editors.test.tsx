import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";

import { DEFAULTS } from "../../domain/bench";
import { fakeLive, LAB, serve, show } from "../../test/world";
import { CrossingEditor } from "./editors";

function open() {
  serve({ "GET /api/lab": LAB });
  const onChange = vi.fn();
  show(<CrossingEditor bench={{ ...DEFAULTS.crossing, speeds: { kind: "fixed", passes: 20, speed: 12 } }} onChange={onChange} />, fakeLive().live);
  return { onChange, user: userEvent.setup() };
}

it("n'offre que des armes à feu : une lame n'atteint aucune cible d'une épreuve", async () => {
  const { user } = open();
  await user.click(screen.getByRole("button", { name: /^Arme/ }));
  // jsdom ne sait pas montrer un `popover` : la liste y est, mais cachée.
  expect(await screen.findByRole("option", { name: /Operator/, hidden: true })).toBeInTheDocument();
  expect(screen.queryByRole("option", { name: /Melee/, hidden: true })).not.toBeInTheDocument();
});

it("revenir à la recherche de la limite reprend les vitesses d'origine, et garde le nombre de passages", async () => {
  const { onChange, user } = open();
  await user.click(screen.getByRole("radio", { name: "Chercher la limite" }));
  expect(onChange).toHaveBeenCalledWith({ ...DEFAULTS.crossing, speeds: { ...DEFAULTS.crossing.speeds, passes: 20 } });
});
