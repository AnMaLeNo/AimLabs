import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { expect, it, vi } from "vitest";

import { NumberField } from "./NumberField";

function Field({ onChange }: { onChange(value: number): void }) {
  const [value, setValue] = useState(10);
  return (
    <NumberField
      label="Distance"
      value={value}
      min={2}
      max={60}
      step={0.5}
      unit="m"
      onChange={(next) => {
        setValue(next);
        onChange(next);
      }}
    />
  );
}

function open() {
  const onChange = vi.fn();
  render(<Field onChange={onChange} />);
  return { onChange, field: screen.getByRole("spinbutton", { name: "Distance" }), user: userEvent.setup() };
}

it("se tape avec une virgule ou un point, et se ramène au cran et aux bornes", async () => {
  const { onChange, field, user } = open();
  for (const [typed, kept] of [
    ["7,5{Enter}", 7.5],
    ["12.26{Enter}", 12.5],
    ["900{Enter}", 60],
  ] as const) {
    await user.tripleClick(field);
    await user.keyboard(typed);
    expect(onChange).toHaveBeenLastCalledWith(kept);
  }
});

it("oublie une saisie qui n'est pas un nombre, ou qu'Échap annule", async () => {
  const { onChange, field, user } = open();
  await user.tripleClick(field);
  await user.keyboard("loin{Enter}");
  expect(field).toHaveValue("10");
  await user.keyboard("33{Escape}");
  expect(field).toHaveValue("10");
  expect(onChange).not.toHaveBeenCalled();
});

it("se pousse aux flèches, dix fois plus vite avec Maj", async () => {
  const { onChange, field, user } = open();
  await user.click(field);
  await user.keyboard("{ArrowUp}");
  expect(onChange).toHaveBeenLastCalledWith(10.5);
  await user.keyboard("{Shift>}{ArrowDown}{/Shift}");
  expect(onChange).toHaveBeenLastCalledWith(5.5);
});
