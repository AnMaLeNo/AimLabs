import { describe, expect, it } from "vitest";

import { BELOW_PLAYER, fitFrame, gaps, halfAngle, leavesSight, pathLength, positionOnPath, rangeExtent, shadowOf, START, toPixel, toPoint, viewpointOf, walls } from "./plan";

const frame = fitFrame(480, 444, { half: 5, ahead: 10 });

describe("le plan et ses pixels", () => {
  it("garde la même échelle dans les deux sens, celle qui montre tout", () => {
    expect(frame.scale).toBe(40);
    expect(fitFrame(200, 444, { half: 5, ahead: 10 }).scale).toBe(20);
  });

  it("met le joueur en bas au milieu, et ce qui est loin en haut", () => {
    expect(toPixel(frame, { x: 0, ahead: 0 })).toEqual({ left: 240, top: 444 - BELOW_PLAYER });
    expect(toPixel(frame, { x: 2, ahead: 10 })).toEqual({ left: 320, top: 0 });
  });

  it("rend un point tel qu'on l'a posé", () => {
    for (const point of [{ x: 0, ahead: 0 }, { x: -3.25, ahead: 7.5 }, { x: 4, ahead: 0.1 }]) {
      const back = toPoint(frame, toPixel(frame, point));
      expect(back.x).toBeCloseTo(point.x);
      expect(back.ahead).toBeCloseTo(point.ahead);
    }
  });

  it("montre tout le trajet, aussi large ou lointain soit-il", () => {
    for (const range of [
      { target: "", path: "circle", size: 30, speed: 1, distance: 60 },
      { target: "", path: "line", size: 30, speed: 1, distance: 2 },
      { target: "", path: "still", size: 1, speed: 0, distance: 2 },
    ] as const) {
      const { half, ahead } = rangeExtent(range);
      const reach = range.path === "circle" ? range.size : range.path === "line" ? range.size / 2 : 0;
      expect(half).toBeGreaterThan(reach);
      expect(ahead).toBeGreaterThan(range.distance + (range.path === "circle" ? range.size : 0));
    }
  });
});

describe("la cible sur son trajet", () => {
  it.each(["line", "square", "circle"] as const)("avance à la vitesse demandée et revient à son départ (%s)", (path) => {
    const length = pathLength(path, 4);
    const step = 0.01;
    let travelled = 0;
    let measured = 0;
    let last = positionOnPath(path, 4, 0);
    while (travelled < length) {
      travelled += step;
      const next = positionOnPath(path, 4, travelled);
      measured += Math.hypot(next.x - last.x, next.ahead - last.ahead);
      last = next;
    }
    expect(measured).toBeCloseTo(length, 0);
    const [start, end] = [positionOnPath(path, 4, 0), positionOnPath(path, 4, length)];
    expect(end.x).toBeCloseTo(start.x);
    expect(end.ahead).toBeCloseTo(start.ahead);
  });

  it("reste au centre quand elle est immobile", () => {
    expect(positionOnPath("still", 4, 12)).toEqual({ x: 0, ahead: 0 });
  });

  it("remonte son trajet sans saut quand on regarde en arrière", () => {
    expect(positionOnPath("line", 4, -1)).toEqual(positionOnPath("line", 4, 7));
  });
});

describe("l'arène", () => {
  it("a trois murs de 3 m séparés par des passages de 2 m, centrés sur le joueur", () => {
    expect(walls()).toEqual([
      { from: -6.5, to: -3.5 },
      { from: -1.5, to: 1.5 },
      { from: 3.5, to: 6.5 },
    ]);
    expect(gaps()).toEqual([
      { from: -3.5, to: -1.5 },
      { from: 1.5, to: 3.5 },
    ]);
  });

  it("cache d'autant plus large que l'on regarde loin derrière un mur", () => {
    const [near, far] = shadowOf({ from: -1.5, to: 1.5 }, 10, START);
    expect(near).toEqual({ x: -1.5, ahead: 10 });
    expect((far?.x ?? 0) / (far?.ahead ?? 0)).toBeCloseTo(-1.5 / 10);
    expect(far?.ahead).toBeGreaterThan(500);
  });

  it("cache autre chose à qui s'est déplacé, et ce qui est devant les murs à qui les a passés", () => {
    const wall = { from: -1.5, to: 1.5 };
    const [, aside] = shadowOf(wall, 10, { x: -1.5, ahead: 4 });
    expect(aside?.x).toBeCloseTo(-1.5);
    for (const corner of shadowOf(wall, 10, { x: 0, ahead: 14 }).slice(1, 3)) expect(corner.ahead).toBeLessThan(0);
  });
});

it("lit la place du joueur dans le repère du plan : devant lui vers le haut, sa droite à droite", () => {
  expect(viewpointOf({ x: 0, z: 0, yaw: 0 })).toEqual(START);
  // Trois pas en avant, un à droite, le regard d'un quart de tour vers la gauche.
  expect(viewpointOf({ x: 1, z: -3, yaw: 90 })).toEqual({ x: 1, ahead: 3, turn: -90 });
});

it("dit si le trajet sort de ce que voit le bot, du côté le plus proche aussi", () => {
  const angle = halfAngle(384, 1080, 75);
  const range = { target: "", path: "line", size: 4, speed: 1, distance: 10 } as const;
  expect(leavesSight(range, angle)).toBe(false);
  expect(leavesSight({ ...range, distance: 7 }, angle)).toBe(true);
  // Le même côté de quatre mètres, mais dont le bord proche est deux mètres plus près.
  expect(leavesSight({ ...range, path: "square" }, angle)).toBe(true);
  expect(leavesSight({ ...range, path: "still", distance: 2 }, angle)).toBe(false);
  // Avancer rapproche la cible ; se mettre dans l'axe du trajet la rétrécit.
  expect(leavesSight(range, angle, { x: 0, ahead: 3 })).toBe(true);
  expect(leavesSight({ ...range, size: 10 }, angle, { x: 20, ahead: 10 })).toBe(false);
});

it("ce que voit le bot : tout l'écran fait le champ de vision, sa moitié fait moins de la moitié de l'angle en pixels", () => {
  expect((halfAngle(1080, 1080, 75) * 360) / Math.PI).toBeCloseTo(75);
  expect(2 * 10 * Math.tan(halfAngle(384, 1080, 75))).toBeCloseTo(5.46, 1);
});
