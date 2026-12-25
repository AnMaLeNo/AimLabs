import { expect, it } from "vitest";

import { duration, list, ms, percent, plain, plural, roughDuration, signed, when } from "./format";
import { snap } from "./stats";

const NBSP = "\u00a0";

it("écrit les nombres à la française, sans séparer un nombre de son unité", () => {
  expect(ms(4.26)).toBe(`4,3${NBSP}ms`);
  expect(ms(213.4)).toBe(`213${NBSP}ms`);
  expect(plain(2.5)).toBe("2,5");
  expect(plain(-0.25)).toBe("−0,25");
  expect(plural(1, "tir")).toBe(`1${NBSP}tir`);
  expect(plural(12, "tir")).toBe(`12${NBSP}tirs`);
  expect(plural(1.94, "image", "images", 1)).toBe(`1,9${NBSP}image`);
  expect(plural(1.96, "image", "images", 1)).toBe(`2,0${NBSP}images`);
});

it("ce qui s'arrondit à zéro n'a pas de signe", () => {
  expect(percent(-0)).toBe(`0${NBSP}%`);
  expect(percent(-0.004)).toBe(`0${NBSP}%`);
  expect(plain(-0.001)).toBe("0");
});

it("signe un écart, sauf s'il est nul une fois arrondi", () => {
  expect(signed(3.14, 1)).toBe("+3,1");
  expect(signed(-0.4, 1)).toBe("−0,4");
  expect(signed(-0.04, 1)).toBe("0,0");
});

it("dit une durée d'un coup", () => {
  expect(duration(35)).toBe(`35${NBSP}s`);
  expect(duration(214)).toBe(`3${NBSP}min${NBSP}34`);
  expect(duration(120)).toBe(`2${NBSP}min`);
  expect(duration(3900)).toBe(`1${NBSP}h${NBSP}05`);
  expect(roughDuration(47)).toBe(`environ 45${NBSP}s`);
  expect(roughDuration(214)).toBe(`environ 3${NBSP}min${NBSP}30`);
});

it("situe un jour par rapport à aujourd'hui", () => {
  const now = new Date(2026, 11, 25, 0, 30);
  const at = (...parts: [number, number, number, number, number]) => new Date(...parts).getTime() / 1000;
  expect(when(at(2026, 11, 25, 0, 5), now)).toBe("aujourd’hui, 00:05");
  expect(when(at(2026, 11, 24, 23, 50), now)).toBe("hier, 23:50");
  expect(when(at(2026, 11, 3, 18, 5), now)).toBe("3 déc., 18:05");
  expect(when(at(2025, 11, 3, 18, 5), now)).toBe("3 déc. 2025, 18:05");
});

it("énumère", () => {
  expect(list([])).toBe("");
  expect(list(["5", "10", "20"])).toBe("5, 10 et 20");
});

it("ramène au cran sans traîner d'erreur d'arrondi", () => {
  expect(snap(0.1 + 0.2, 0.05)).toBe(0.3);
  expect(snap(7.26, 0.5)).toBe(7.5);
});
