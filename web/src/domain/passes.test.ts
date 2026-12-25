import { describe, expect, it } from "vitest";

import type { CrossingPass, CrossingSeries } from "../api/types";
import { passDomain, passRows, rankOfSpeed } from "./passes";

/** Un passage vers la droite et son reflet : la cible y est vue et touchée aux mêmes instants. */
const rightwards: CrossingPass = {
  speed: 20,
  rightwards: true,
  success: true,
  onTarget: [{ from: -0.2, to: 0.2 }],
  seen: [{ from: -0.1, to: 0.2 }],
  falseMarks: [-0.3],
  shots: [{ at: 0.1, delayMs: 15, hit: "body" }],
  firstMarkMs: 5,
};
const leftwards: CrossingPass = {
  ...rightwards,
  speed: 10,
  rightwards: false,
  seen: [{ from: -0.2, to: 0.1 }],
  falseMarks: [0.3],
  shots: [{ at: -0.1, delayMs: 30, hit: null }],
  success: false,
};
const series: CrossingSeries = { height: "chest", distance: 10, limit: null, reach: 2, passes: [rightwards, leftwards] };

describe("la fiche des passages", () => {
  it("range les passages du plus lent au plus rapide", () => {
    expect(passRows(series, { aligned: true, unit: "metres" }).map(({ label }) => label)).toEqual(["10,0", "20,0"]);
  });

  it("met tous les passages dans le même sens, ou les laisse comme ils se voyaient", () => {
    const [aligned] = passRows(series, { aligned: true, unit: "metres" });
    expect(aligned?.seen).toEqual([{ from: -0.1, to: 0.2 }]);
    expect(aligned?.marks).toEqual([
      { kind: "false", at: -0.3 },
      { kind: "shot", at: 0.1, hit: null },
    ]);
    const [asSeen] = passRows(series, { aligned: false, unit: "metres" });
    expect(asSeen?.seen).toEqual([{ from: -0.2, to: 0.1 }]);
  });

  it("compte le temps depuis l'arrivée de la cible sous le réticule, dans les deux sens", () => {
    const [slow, fast] = passRows(series, { aligned: true, unit: "milliseconds" });
    const shot = (row: typeof slow) => row?.marks.find(({ kind }) => kind === "shot")?.at;
    expect(slow?.body[0]?.from).toBeCloseTo(0);
    expect(slow?.body[0]?.to).toBeCloseTo(40);
    expect(shot(slow)).toBeCloseTo(30);
    expect(fast?.body[0]?.to).toBeCloseTo(20);
    expect(shot(fast)).toBeCloseTo(15);
  });

  it("choisit un cadre qui montre le corps et les balles, sans dépasser le trajet", () => {
    const [low, high] = passDomain([series], { aligned: true, unit: "metres" });
    expect(low).toBe(-high);
    expect(high).toBeGreaterThanOrEqual(0.3);
    expect(high).toBeLessThanOrEqual(2);
  });

  it("place la limite entre les passages qu'elle sépare", () => {
    expect(rankOfSpeed([5, 10, 20], 12)).toBe(2);
    expect(rankOfSpeed([5, 10, 20], 1)).toBe(0);
    expect(rankOfSpeed([5, 10, 20], 90)).toBe(3);
  });
});
