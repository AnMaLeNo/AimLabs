import { renderHook } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { useFrame } from "./useFrame";

it("ne remonte jamais le temps, même quand la première image a commencé avant l'appel", () => {
  const waiting: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => waiting.push(callback));
  vi.spyOn(performance, "now").mockReturnValue(1000);
  const elapsed: number[] = [];
  renderHook(() => useFrame(true, (seconds) => elapsed.push(seconds)));
  for (const now of [950, 966, 5000]) waiting.shift()?.(now);
  expect(elapsed).toEqual([0, 0.016, 0.1]);
});
