import { type RefObject, useEffect, useState } from "react";

import { socketUrl } from "../../api/http";
import type { DrawnShape, Tone } from "../../api/types";
import { decodeVision, type VisionFrame } from "../../api/vision";
import { unit } from "../../ui/Drawing";

const RETRY_MS = 1500;
/** Au-delà, l'image montrée est une vieille image. */
const STALE_MS = 1500;

/**
 * Dessine dans `canvas` ce que voit le bot, tant que `active`, aussi grand que la place le permet. Rend `true` tant que
 * des images arrivent.
 */
export function useVision(canvas: RefObject<HTMLCanvasElement | null>, active: boolean): boolean {
  const [seeing, setSeeing] = useState(false);

  useEffect(() => {
    if (!active) return;
    let socket: WebSocket;
    let retry: ReturnType<typeof setTimeout>;
    let stale: ReturnType<typeof setTimeout>;
    let closed = false;
    let drawing = false;

    async function show(message: ArrayBuffer) {
      // Une image arrivée pendant qu'on en décode une autre est déjà dépassée par la suivante.
      if (drawing) return;
      drawing = true;
      try {
        const frame = decodeVision(message);
        const picture = await createImageBitmap(new Blob([frame.jpeg], { type: "image/jpeg" }));
        if (!closed && canvas.current) paint(canvas.current, picture, frame.meta);
        picture.close();
      } catch {
        // Illisible, ou la page s'en va pendant qu'on la décode : la suivante arrive déjà.
        return;
      } finally {
        drawing = false;
      }
      if (closed) return;
      setSeeing(true);
      clearTimeout(stale);
      stale = setTimeout(() => setSeeing(false), STALE_MS);
    }

    function open() {
      socket = new WebSocket(socketUrl("/api/vision"));
      socket.binaryType = "arraybuffer";
      socket.onmessage = (event) => void show(event.data as ArrayBuffer);
      socket.onclose = () => {
        if (!closed) retry = setTimeout(open, RETRY_MS);
      };
    }
    open();
    return () => {
      closed = true;
      clearTimeout(retry);
      clearTimeout(stale);
      socket.close();
      setSeeing(false);
    };
  }, [canvas, active]);

  return seeing;
}

/**
 * L'image remplit la toile sans se déformer. Agrandie deux fois ou plus, elle montre ses pixels : ce sont eux que le bot
 * reçoit. Les cadres, eux, gardent la même épaisseur à toutes les tailles.
 */
function paint(canvas: HTMLCanvasElement, picture: ImageBitmap, { width, height, shapes }: VisionFrame["meta"]): void {
  const context = canvas.getContext("2d");
  if (!context) return;
  const wide = Math.round(canvas.clientWidth * window.devicePixelRatio);
  const tall = Math.round(canvas.clientHeight * window.devicePixelRatio);
  if (canvas.width !== wide || canvas.height !== tall) Object.assign(canvas, { width: wide, height: tall });
  const scale = Math.min(wide / width, tall / height);
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.clearRect(0, 0, wide, tall);
  context.imageSmoothingEnabled = scale < 2;
  context.translate(Math.round((wide - width * scale) / 2), Math.round((tall - height * scale) / 2));
  context.drawImage(picture, 0, 0, width * scale, height * scale);
  const density = window.devicePixelRatio * unit();
  context.scale(density, density);
  for (const shape of shapes) drawShape(context, shape, scale / density);
}

/** Le bot dit le sens d'une forme, l'interface choisit sa couleur. Aucune n'est verte : le bot croit, il ne sait pas. */
const TONES: Record<Tone, { color: string; width: number; dash: number[] }> = {
  seen: { color: "rgb(174 184 200)", width: 1, dash: [] },
  chosen: { color: "rgb(238 241 246)", width: 1.5, dash: [] },
  head: { color: "rgb(255 217 102)", width: 1.5, dash: [] },
  predicted: { color: "rgb(169 196 245)", width: 1, dash: [4, 3] },
};

function drawShape(context: CanvasRenderingContext2D, shape: DrawnShape, scale: number): void {
  const { color, width, dash } = TONES[shape.tone];
  context.strokeStyle = color;
  context.fillStyle = color;
  context.lineWidth = width;
  context.setLineDash(dash);
  context.beginPath();
  switch (shape.kind) {
    case "box": {
      const [x, y] = [shape.x * scale, shape.y * scale];
      context.strokeRect(x, y, shape.width * scale, shape.height * scale);
      if (shape.label === "") break;
      context.font = "560 12px 'Archivo Variable', sans-serif";
      const across = context.measureText(shape.label).width + 8;
      const top = y >= 17 ? y - 17 : y;
      context.fillRect(x - width / 2, top, across, 17);
      context.fillStyle = "rgb(22 24 27)";
      context.fillText(shape.label, x + 4 - width / 2, top + 12.5);
      break;
    }
    case "point":
      context.setLineDash([]);
      context.arc(shape.x * scale, shape.y * scale, 4, 0, 2 * Math.PI);
      context.stroke();
      break;
    case "line":
      context.moveTo(shape.from[0] * scale, shape.from[1] * scale);
      context.lineTo(shape.to[0] * scale, shape.to[1] * scale);
      context.stroke();
      break;
  }
}
