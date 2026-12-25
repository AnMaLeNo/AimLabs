import { describe, expect, it } from "vitest";

import type { ParamSpec, RunPlayer } from "../api/types";
import { GAME } from "../test/world";
import { DEFAULTS } from "./bench";
import { objections, silence } from "./obstacles";

const { crossing, situations, aim } = DEFAULTS;
const { rules } = GAME.settings;

const toggle = (id: string, label: string): ParamSpec => ({ id, label, help: "", kind: { type: "toggle" }, default: false, key: null });
const params = [toggle("aim", "Viser"), toggle("fire", "Tirer")];
const set = (values: { aim: boolean; fire: boolean }) => ({ params, values });

describe("ce qui gâcherait une épreuve est dit avant", () => {
  it("rien à dire quand tout est permis et allumé", () => {
    expect(objections(crossing, rules, "bot", null)).toEqual([]);
    expect(objections(aim, rules, "bot", set({ aim: true, fire: true }))).toEqual([]);
  });

  it("un bot qui ne peut pas tirer ne peut rien réussir, sauf si l'on ne juge que sa vue", () => {
    const silent = { ...rules, fire: false };
    expect(objections(crossing, silent, "bot", null)).toMatchObject([{ blocking: true, fix: { rules: { fire: true } } }]);
    expect(objections({ ...crossing, success: "seen" }, silent, "bot", null)).toEqual([]);
  });

  it("un réglage du bot resté éteint se dit, et s'allume d'ici", () => {
    expect(objections(crossing, rules, "bot", set({ aim: false, fire: false }))).toMatchObject([{ blocking: false, fix: { param: "fire", label: "Allumer « Tirer »" } }]);
    expect(objections(aim, rules, "bot", set({ aim: false, fire: true }))).toMatchObject([{ fix: { param: "aim" } }]);
    expect(objections({ ...crossing, success: "seen" }, rules, "bot", set({ aim: false, fire: false }))).toEqual([]);
  });

  it("les règles ne lient pas une personne", () => {
    expect(objections(aim, { ...rules, fire: false, look: false, truth: true }, "human", null)).toEqual([]);
  });

  it("connaître la vérité n'empêche pas de lancer, mais se dit", () => {
    expect(objections(aim, { ...rules, truth: true }, "bot", null)).toMatchObject([{ blocking: false, fix: { rules: { truth: false } } }]);
  });
});

describe("une épreuve sans une seule balle", () => {
  const bot = (values: { aim: boolean; fire: boolean }): RunPlayer => ({ kind: "bot", name: "Débutant", version: "0.1.0", remote: false, ...set(values) });
  const passes = (shots: number) => [{ speed: 3, rightwards: true, success: false, onTarget: [], seen: [], beside: [], rightMarks: 0, wrongMarks: 0, shots: Array.from({ length: shots }, () => ({ at: 0, delayMs: 5, hit: null })), firstMarkMs: null }];
  const crossed = (shots: number) => ({ kind: "crossing" as const, series: [{ height: "chest" as const, distance: 5, limit: null, reach: 1.7, passes: passes(shots) }] });

  it("vient de son réglage éteint, s'il l'était", () => {
    expect(silence({ bench: crossing, result: crossed(0), player: bot({ aim: true, fire: false }) })).toContain("son réglage « Tirer » était éteint");
  });

  it("sinon, dit où passait le réticule", () => {
    expect(silence({ bench: crossing, result: crossed(0), player: bot({ aim: true, fire: true }) })).toContain("à hauteur de poitrine");
    expect(silence({ bench: { ...crossing, heights: ["head"] }, result: crossed(0), player: bot({ aim: true, fire: true }) })).toBe("Il n’a pas tiré une seule balle.");
  });

  it("n'est rien à signaler s'il a tiré, s'il n'avait pas à le faire, ou si rien n'a été joué", () => {
    expect(silence({ bench: crossing, result: crossed(1), player: bot({ aim: true, fire: false }) })).toBeNull();
    expect(silence({ bench: { ...crossing, success: "seen" }, result: crossed(0), player: bot({ aim: true, fire: false }) })).toBeNull();
    expect(silence({ bench: situations, result: { kind: "situations", trials: [] }, player: bot({ aim: true, fire: false }) })).toBeNull();
    expect(silence({ bench: crossing, result: crossed(0), player: { kind: "human" } })).toBeNull();
  });
});
