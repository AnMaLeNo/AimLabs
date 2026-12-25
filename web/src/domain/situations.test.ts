import { describe, expect, it } from "vitest";

import type { SituationTrial } from "../api/types";
import { axisShots, caseRows, lostText, missedText, sheetDomain, summarizeCases } from "./situations";

function trial(change: Partial<SituationTrial> = {}): SituationTrial {
  return {
    case: "flickSide",
    variant: { kind: "angle", degrees: 20 },
    success: true,
    hit: "body",
    seenToHitMs: 440,
    onToHitMs: 12,
    shots: 1,
    missed: 0,
    missedMs: { since: "onTarget", at: [] },
    wrongTarget: 0,
    crossing: null,
    ...change,
  };
}

const MISSED = { success: false, hit: null, seenToHitMs: null, onToHitMs: null, missed: 1 } as const;
const HASTY = trial({ success: false, onToHitMs: 95, shots: 2, missed: 1, missedMs: { since: "onTarget", at: [-8.1] } });

function only(...trials: SituationTrial[]) {
  const [summary] = summarizeCases(trials);
  if (!summary) throw new Error("aucune situation");
  return summary;
}

describe("quand la cible se montre", () => {
  it("place les balles autour de l'arrivée du réticule : à gauche, elles sont parties trop tôt", () => {
    const [row] = caseRows(only(HASTY));
    expect(row?.marks).toEqual([
      { kind: "reach", at: 0 },
      { kind: "shot", at: -8.1, hit: null },
      { kind: "shot", at: 95, hit: "body" },
    ]);
    expect(row?.path).toEqual({ from: 95 - 440, to: 95 });
    expect(row?.note).toBe("−8,1\u00a0ms");
    expect(row?.story).toContain("Balle perdue 8,1\u00a0ms avant l’arrivée du réticule.");
  });

  it("dit pourquoi une ligne est vide", () => {
    const remark = (change: Partial<SituationTrial>) => caseRows(only(trial({ ...MISSED, ...change })))[0]?.remark;
    expect(remark({ missedMs: { since: "seen", at: [452] } })).toBe("jamais sous le réticule, 1\u00a0balle à côté");
    expect(remark({ shots: 0, missed: 0 })).toBe("aucune balle");
    expect(remark({ missed: 0, wrongTarget: 1 })).toBe("balle sur l’autre personne");
    expect(caseRows(only(HASTY))[0]?.remark).toBeNull();
  });

  it("ne mélange pas les horloges : une balle datée de l'apparition n'entre pas dans les délais autour du réticule", () => {
    const summary = only(HASTY, trial({ ...MISSED, missedMs: { since: "seen", at: [452] } }));
    expect(summary).toMatchObject({ missed: 2, first: [-8.1], lost: [-8.1] });
    expect(missedText(summary)).toBe("2, 1re à −8,1\u00a0ms");
    const [low, high] = sheetDomain([summary], false);
    expect(low).toBeLessThan(-8.1);
    expect(high).toBeLessThan(200);
  });
});

it("une balle perdue après celle qui touche se compte, mais n'explique pas un échec", () => {
  const summary = only(trial({ shots: 2, missed: 1, missedMs: { since: "onTarget", at: [717] } }), trial({ ...MISSED, missedMs: { since: "onTarget", at: [8.9] } }));
  expect(missedText(summary)).toBe("2, 1re à +8,9\u00a0ms");
  expect(lostText(summary.lost)).toEqual(["1\u00a0balle perdue à +8,9\u00a0ms"]);
});

describe("quand le réticule passe sur une cible déjà là", () => {
  const sweep = (change: Partial<SituationTrial>, shotErrorMs: number | null) =>
    trial({ case: "sweep", variant: { kind: "viewSpeed", before: 300, on_target: 300 }, seenToHitMs: null, crossing: { speed: 300, halfWidthMs: 3, shotErrorMs }, ...change });

  it("ramène à l'axe du corps toutes les balles, datées depuis l'arrivée du réticule", () => {
    // Axe à 5 ms de l'arrivée : une balle perdue 1 ms trop tôt, une autre 11 ms après, et celle qui touche à 6 ms.
    const summary = only(sweep({ success: false, onToHitMs: 6, shots: 3, missed: 2, missedMs: { since: "onTarget", at: [-1, 11] } }, 1));
    expect(axisShots(summary)).toEqual([
      { at: -6, hit: null },
      { at: 6, hit: null },
      { at: 1, hit: "body" },
    ]);
  });

  it("une balle seule est à l'écart que dit le jeu, qu'elle touche ou non", () => {
    expect(axisShots(only(sweep({ onToHitMs: 4 }, -1)))).toEqual([{ at: -1, hit: "body" }]);
    expect(axisShots(only(sweep({ ...MISSED, missedMs: { since: "onTarget", at: [9.6] } }, 4.6)))).toEqual([{ at: expect.closeTo(4.6), hit: null }]);
    expect(axisShots(only(sweep({ ...MISSED, shots: 0, missed: 0 }, null)))).toEqual([]);
  });

  it("sans balle, le dit dans la colonne de l'écart : le corps peut occuper toute la largeur du dessin", () => {
    expect(caseRows(only(sweep({ ...MISSED, shots: 0, missed: 0 }, null)))[0]).toMatchObject({ note: "aucune balle", remark: null });
  });
});

it("résume les balles perdues, celles d'avant et celles d'après", () => {
  expect(lostText([])).toEqual([]);
  expect(lostText([-9, -7, 104])).toEqual(["2\u00a0balles 8,0\u00a0ms trop tôt", "1\u00a0balle perdue à +104,0\u00a0ms"]);
});
