import { act, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { BOT, fakeLive, GAME, show } from "../../test/world";
import { KeysSection } from "./KeysSection";

function open() {
  const world = fakeLive();
  show(<KeysSection />, world.live);
  act(() => world.say({ ...GAME, bot: BOT }));
  return { ...world, user: userEvent.setup() };
}

it("prend la touche sur laquelle on appuie, et signale qu'elle sert déjà au bot", async () => {
  const { sent, user } = open();
  await user.click(screen.getByRole("button", { name: "Recharger : changer la touche R" }));
  await user.keyboard("[KeyV]");
  expect(sent).toHaveBeenCalledWith({ do: "setControls", with: { ...GAME.settings.controls, bindings: { ...GAME.settings.controls.bindings, reload: ["KeyV"] } } });
  expect(screen.getByRole("button", { name: "Recharger : changer la touche V" })).toBeVisible();
  expect(screen.getByText(/fait deux choses à la fois/)).toHaveTextContent("Recharger et Anticiper (Tireur)");
});

it("prend aussi un bouton de la souris", async () => {
  const { sent, user } = open();
  await user.click(screen.getByRole("button", { name: "Tirer : ajouter une touche" }));
  fireEvent.pointerDown(document.body, { button: 3, pointerType: "mouse" });
  expect(sent).toHaveBeenLastCalledWith(expect.objectContaining({ with: expect.objectContaining({ bindings: expect.objectContaining({ fire: ["MouseLeft", "MouseBack"] }) }) }));
});

it("le clic qui suit l'appui saisi n'actionne rien, le suivant oui", async () => {
  const { user } = open();
  await user.click(screen.getByRole("button", { name: "Tirer : ajouter une touche" }));
  const reload = screen.getByRole("button", { name: "Recharger : changer la touche R" });
  fireEvent.pointerDown(reload, { button: 1, pointerType: "mouse" });
  fireEvent.click(reload);
  expect(fireEvent.contextMenu(reload)).toBe(false);
  expect(reload).toHaveTextContent("R");
  await user.click(reload);
  expect(reload).toHaveTextContent("appuie sur une touche");
});

it("renonce sur Échap, sans rien demander au jeu", async () => {
  const { sent, user } = open();
  await user.click(screen.getByRole("button", { name: "Recharger : changer la touche R" }));
  await user.keyboard("{Escape}");
  expect(sent).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Recharger : changer la touche R" })).toBeVisible();
});
