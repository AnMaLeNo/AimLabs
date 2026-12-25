import { fireEvent, render } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { useEscape, useEscapeListener } from "./escape";

function Page({ dialog, onClose, onResume }: { dialog: boolean; onClose: () => void; onResume: () => void }) {
  useEscapeListener(onResume);
  useEscape(dialog, onClose);
  return null;
}

it("ferme d'abord ce qui est ouvert, puis rend la main au jeu", () => {
  const [close, resume] = [vi.fn(), vi.fn()];
  const { rerender } = render(<Page dialog onClose={close} onResume={resume} />);
  fireEvent.keyDown(window, { key: "Escape" });
  expect([close.mock.calls.length, resume.mock.calls.length]).toEqual([1, 0]);

  rerender(<Page dialog={false} onClose={close} onResume={resume} />);
  fireEvent.keyDown(window, { key: "Escape" });
  expect([close.mock.calls.length, resume.mock.calls.length]).toEqual([1, 1]);
});

it("une touche tenue ne compte qu'une fois", () => {
  const [close, resume] = [vi.fn(), vi.fn()];
  render(<Page dialog onClose={close} onResume={resume} />);
  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.keyDown(window, { key: "Escape", repeat: true });
  fireEvent.keyDown(window, { key: "Escape", repeat: true });
  expect([close.mock.calls.length, resume.mock.calls.length]).toEqual([1, 0]);
});
