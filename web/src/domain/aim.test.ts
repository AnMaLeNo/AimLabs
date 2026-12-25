import { expect, it } from "vitest";

import type { Acquisition } from "../api/types";
import { acquisitionRows, edgeOfSight, lostSentence, summarizeAim } from "./aim";
import { sightOf } from "./plan";

const appear = (angle: number, reachMs: number | null, distance = 15): Acquisition => ({ angle, distance, reachMs, hitMs: reachMs, hit: reachMs === null ? null : "body", shots: 1 });

/** Un carré de 384 pixels au milieu d'un écran de 1080 lignes. */
const sight = sightOf({ region: [384, 384], view: [1920, 1080] });
const acquisitions = [appear(6, 3), appear(12, null), appear(14, null), appear(17, null), appear(18, null), appear(30, null)];

it("une cible jamais rejointe qui était hors de ce que le bot regardait le dit", () => {
  expect(sight).toBeCloseTo(15.3, 1);
  // À 14° elle est dedans ; à 17°, un bras peut encore dépasser dans l'image ; à 18°, plus rien.
  expect(acquisitionRows(acquisitions, sight).map(({ remark }) => remark)).toEqual([null, "jamais rejointe", "jamais rejointe", "jamais rejointe", "hors de sa vue", "hors de sa vue"]);
  expect(edgeOfSight(acquisitions, sight)).toBe(3);
  const summary = summarizeAim({ acquisitions, tracking: [] }, sight);
  expect(summary).toMatchObject({ lost: 5, unseen: 2 });
  expect(lostSentence(summary, sight)).toBe("5 sur 6 n’ont jamais été rejointes, dont 2 apparues hors de ce que le bot regardait, à plus de 15,3° du réticule.");
});

it("une personne voit tout l'écran : rien n'est hors de sa vue", () => {
  expect(sightOf({ region: null, view: [1920, 1080] })).toBeNull();
  expect(edgeOfSight(acquisitions, null)).toBeUndefined();
  expect(lostSentence(summarizeAim({ acquisitions, tracking: [] }, null), null)).toBe("5 sur 6 n’ont jamais été rejointes.");
});
