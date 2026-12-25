import jpeg from "jpeg-js";

import type { DrawnShape, RangeSettings, VisionMeta } from "../src/api/types.ts";
import { positionOnPath } from "../src/domain/plan.ts";

type Color = readonly [number, number, number];

const SKY_TOP: Color = [26, 56, 133];
const HORIZON: Color = [128, 153, 194];
const GROUND_A: Color = [51, 54, 56];
const GROUND_B: Color = [41, 43, 46];
const GROUND_LINE: Color = [107, 115, 128];
const SHIRT: Color = [96, 122, 128];
const DARK: Color = [44, 48, 58];
const SKIN: Color = [203, 160, 130];

const EYE = 1.62;
export const VERTICAL_FOV = 75;

const mix = (a: Color, b: Color, share: number): Color => [a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share, a[2] + (b[2] - a[2]) * share];

/** Le milieu de l'écran du jeu, à peu près : un ciel, un sol quadrillé, une cible qui suit son trajet. */
export function drawVision(range: RangeSettings, seconds: number, side: number, viewHeight: number, armed: boolean): Buffer {
  const focal = viewHeight / 2 / Math.tan((VERTICAL_FOV * Math.PI) / 360);
  const pixels = Buffer.alloc(side * side * 4, 255);
  const put = (index: number, color: Color) => {
    pixels[index] = color[0];
    pixels[index + 1] = color[1];
    pixels[index + 2] = color[2];
  };

  const middle = side / 2;
  for (let y = 0; y < side; y++) {
    const down = y - middle + 0.5;
    for (let x = 0; x < side; x++) {
      const index = (y * side + x) * 4;
      if (down <= 0) {
        put(index, mix(HORIZON, SKY_TOP, Math.min(1, (-down / focal) * 1.5)));
        continue;
      }
      const depth = (EYE * focal) / down;
      const cellX = (((x - middle) * depth) / focal) / 2;
      const cellY = depth / 2;
      const checker = (Math.floor(cellX) + Math.floor(cellY)) & 1;
      const width = depth / focal / 2;
      const edge = Math.min(Math.abs(cellX - Math.round(cellX)) / width, Math.abs(cellY - Math.round(cellY)) / (width * Math.max(1, depth / EYE)));
      const ground = mix(checker ? GROUND_A : GROUND_B, GROUND_LINE, edge < 0.8 ? 0.5 : 0);
      put(index, mix(ground, HORIZON, 1 - Math.exp(-depth / 160)));
    }
  }

  const at = positionOnPath(range.path, range.size, range.speed * seconds);
  const soon = positionOnPath(range.path, range.size, range.speed * (seconds + 0.06));
  const place = (point: { x: number; ahead: number }) => ({ scale: focal / Math.max(1, range.distance + point.ahead), x: point.x });
  const body = place(at);
  const project = (across: number, height: number, from = body) => ({ x: middle + (from.x + across) * from.scale, y: middle + (EYE - height) * from.scale });
  const block = (left: number, right: number, low: number, high: number, color: Color, round = false) => {
    const a = project(left, high);
    const b = project(right, low);
    for (let y = Math.max(0, Math.floor(a.y)); y < Math.min(side, b.y); y++) {
      for (let x = Math.max(0, Math.floor(a.x)); x < Math.min(side, b.x); x++) {
        if (round && ((x - (a.x + b.x) / 2) / ((b.x - a.x) / 2)) ** 2 + ((y - (a.y + b.y) / 2) / ((b.y - a.y) / 2)) ** 2 > 1) continue;
        const light = 0.86 + 0.26 * ((x - a.x) / Math.max(1, b.x - a.x));
        put((y * side + x) * 4, [Math.min(255, color[0] * light), Math.min(255, color[1] * light), Math.min(255, color[2] * light)]);
      }
    }
  };
  block(-0.19, -0.04, 0, 0.95, DARK);
  block(0.04, 0.19, 0, 0.95, DARK);
  block(-0.36, -0.25, 0.85, 1.55, SHIRT);
  block(0.25, 0.36, 0.85, 1.55, SHIRT);
  block(-0.24, 0.24, 0.92, 1.68, SHIRT);
  block(-0.06, 0.06, 1.64, 1.8, SKIN);
  block(-0.12, 0.12, 1.74, 2.04, SKIN, true);
  block(-0.13, 0.13, 1.9, 2.08, DARK, true);

  const box = (point: { x: number; ahead: number }, tone: "chosen" | "predicted", label: string): DrawnShape => {
    const from = place(point);
    const top = project(-0.38, 2.1, from);
    const low = project(0.38, 0, from);
    return { kind: "box", x: top.x, y: top.y, width: low.x - top.x, height: low.y - top.y, tone, label };
  };
  const head = project(0, 1.9);
  const next = project(0, 1.9, place(soon));
  const shapes: DrawnShape[] = [
    box(soon, "predicted", ""),
    box(at, "chosen", `personne ${(0.93 + 0.04 * Math.sin(seconds * 3)).toFixed(2).replace(".", ",")}`),
    { kind: "line", from: [head.x, head.y], to: [next.x, next.y], tone: "predicted" },
    { kind: "point", x: head.x, y: head.y, tone: "head" },
  ];

  const meta: VisionMeta = { width: side, height: side, armed, shapes };
  const json = Buffer.from(JSON.stringify(meta));
  const length = Buffer.alloc(4);
  length.writeUInt32LE(json.length);
  return Buffer.concat([length, json, jpeg.encode({ data: pixels, width: side, height: side }, 84).data]);
}
