import { act, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";

import { DEFAULTS } from "../../domain/bench";
import { fitFrame, rangeExtent } from "../../domain/plan";
import { fakeLive, GAME, serve, show } from "../../test/world";
import { RangePlan } from "./RangePlan";

const SIZE = { width: 480, height: 444 };

beforeEach(() => {
  serve({});
  document.documentElement.style.fontSize = "14px";
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, SIZE.width, SIZE.height));
  Element.prototype.setPointerCapture = () => {};
});

function open() {
  const world = fakeLive();
  show(<RangePlan emphasis={null} />, world.live);
  act(() => world.say(GAME));
  return { ...world, target: screen.getByRole("slider", { name: "Distance de la cible" }), user: userEvent.setup() };
}

const { range } = GAME.settings;

it("tirer la cible change sa distance, à l'échelle du plan", () => {
  const { sent, target } = open();
  const { scale } = fitFrame(SIZE.width, SIZE.height, rangeExtent(range));
  fireEvent.pointerDown(target, { button: 0, clientX: 240, clientY: 200 });
  fireEvent.pointerMove(target, { clientX: 260, clientY: 200 + 3 * scale });
  expect(sent).toHaveBeenLastCalledWith({ do: "setRange", with: { ...range, distance: 7 } });
  fireEvent.pointerUp(target);
  fireEvent.pointerMove(target, { clientX: 260, clientY: 0 });
  expect(target).toHaveAttribute("aria-valuenow", "7");
});

it("ne mène jamais la cible hors de ce que le stand propose", () => {
  const { target } = open();
  fireEvent.pointerDown(target, { button: 0, clientX: 240, clientY: 200 });
  fireEvent.pointerMove(target, { clientX: 240, clientY: 5000 });
  expect(target).toHaveAttribute("aria-valuenow", "2");
  fireEvent.pointerMove(target, { clientX: 240, clientY: -50_000 });
  expect(target).toHaveAttribute("aria-valuenow", "60");
});

it("pendant une épreuve, montre le passage qu'elle joue et ne se laisse plus tirer", () => {
  const { say, sent, target } = open();
  const step = { kind: "crossing", height: "chest", distance: 20, speed: 12 } as const;
  act(() => say({ ...GAME, bench: { bench: DEFAULTS.crossing, player: "bot", progress: 0, remainingSeconds: 60, step, done: 0, succeeded: 0 } }));
  expect(target).toHaveAttribute("aria-valuenow", "20");
  expect(target).toHaveAttribute("aria-disabled", "true");
  expect(sent).not.toHaveBeenCalled();
});

it("se règle aussi au clavier", async () => {
  const { target, user } = open();
  target.focus();
  await user.keyboard("{ArrowUp}{ArrowUp}{PageDown}");
  expect(target).toHaveAttribute("aria-valuenow", "6");
  screen.getByRole("slider", { name: "Longueur du trajet" }).focus();
  await user.keyboard("{ArrowRight}");
  expect(screen.getByRole("slider", { name: "Longueur du trajet" })).toHaveAttribute("aria-valuetext", "4,5\u00a0m");
});
