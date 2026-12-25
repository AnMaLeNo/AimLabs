import type { VisionMeta } from "./types";

export interface VisionFrame {
  meta: VisionMeta;
  jpeg: Uint8Array<ArrayBuffer>;
}

/** Un message de `/api/vision` : la longueur du JSON (`u32` petit-boutiste), le JSON, puis le JPEG. */
export function decodeVision(message: ArrayBuffer): VisionFrame {
  const length = new DataView(message).getUint32(0, true);
  return {
    meta: JSON.parse(new TextDecoder().decode(new Uint8Array(message, 4, length))) as VisionMeta,
    jpeg: new Uint8Array(message, 4 + length),
  };
}
