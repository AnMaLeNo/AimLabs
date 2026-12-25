import { expect, it } from "vitest";

import type { VisionMeta } from "./types";
import { decodeVision } from "./vision";

it("sépare la description et l'image d'un message", () => {
  const meta: VisionMeta = { width: 2, height: 1, armed: true, shapes: [{ kind: "point", x: 1, y: 0, tone: "head" }] };
  const json = new TextEncoder().encode(JSON.stringify(meta));
  const message = new Uint8Array(4 + json.length + 3);
  new DataView(message.buffer).setUint32(0, json.length, true);
  message.set(json, 4);
  message.set([0xff, 0xd8, 0xff], 4 + json.length);
  const frame = decodeVision(message.buffer);
  expect(frame.meta).toEqual(meta);
  expect([...frame.jpeg]).toEqual([0xff, 0xd8, 0xff]);
});
