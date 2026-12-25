import { type ReactNode, useId, useState } from "react";

import { useBenchRunning, useCommand, useLive } from "../../api/hooks";
import { metres } from "../../domain/format";
import { type Extent, fitFrame, type Frame, toPixel } from "../../domain/plan";
import { clamp, snap } from "../../domain/stats";
import { Button } from "../../ui/Button";
import { useReducedMotion } from "../../ui/useAwake";
import { useFrame } from "../../ui/useFrame";
import { Drawing, useSize } from "../../ui/Drawing";
import { useViewpoint } from "./useGround";

/** Une case du sol du jeu, en mètres. */
const CELL = 2;

interface GroundProps {
  label: string;
  extent: Extent;
  /** L'échelle suit le geste au lieu de glisser vers la nouvelle. */
  immediate?: boolean;
  children(frame: Frame): ReactNode;
  overlay?: ReactNode;
}

/** Le sol quadrillé du jeu vu de dessus, à l'échelle, avec le joueur où il est : ce que tous les plans ont en commun. */
export function Ground({ label, extent, immediate = false, children, overlay }: GroundProps) {
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const shown = useGlide(extent, immediate);
  const frame = fitFrame(width, height, shown);
  return (
    <div ref={ref} role="group" aria-label={label} className="relative min-h-0 flex-1 overflow-hidden bg-page max-lg:min-h-[23rem]">
      {width > 0 && (
        <Drawing width={width} height={height} className="absolute inset-0 touch-none select-none">
          <Checker frame={frame} />
          {children(frame)}
          <Ruler frame={frame} />
          <Player frame={frame} />
        </Drawing>
      )}
      {overlay}
      <BackToStart />
    </div>
  );
}

function Checker({ frame }: { frame: Frame }) {
  const id = useId();
  const { origin, scale, width, height } = frame;
  const side = CELL * scale;
  return (
    <>
      <defs>
        <pattern id={id} width={2 * side} height={2 * side} patternUnits="userSpaceOnUse" x={origin.left} y={origin.top}>
          <rect width={2 * side} height={2 * side} fill="#212427" />
          <path d={`M0 0h${side}v${side}H0zM${side} ${side}h${side}v${side}h${-side}z`} fill="#262a2d" />
          <path d={`M.5 0V${2 * side}M${side + 0.5} 0V${2 * side}M0 .5H${2 * side}M0 ${side + 0.5}H${2 * side}`} stroke="rgb(107 115 128 / 0.28)" fill="none" />
        </pattern>
      </defs>
      <rect width={width} height={height} fill={`url(#${id})`} />
    </>
  );
}

/** La distance au départ, le long du bord gauche. */
function Ruler({ frame }: { frame: Frame }) {
  const visible = frame.origin.top / frame.scale;
  const step = [1, 2, 5, 10, 20].find((candidate) => visible / candidate <= 7) ?? 20;
  const marks = Array.from({ length: Math.floor((frame.origin.top - 12) / (step * frame.scale)) + 1 }, (_, index) => index * step);
  return (
    <g aria-hidden="true" className="tabular fill-ink-2 text-xs" stroke="none">
      {marks.map((mark) => {
        const { top } = toPixel(frame, { x: 0, ahead: mark });
        return (
          <g key={mark}>
            <path d={`M0 ${Math.round(top) + 0.5}h7`} stroke="var(--color-ink-3)" />
            <text x={11} y={top} dominantBaseline="central">
              {mark === 0 ? "0 m" : mark}
            </text>
          </g>
        );
      })}
    </g>
  );
}

/** Ce que le joueur garde de place autour de lui quand le plan ne va pas jusqu'où il est, et la hauteur de son nom. */
const EDGE = 14;
const NAME = 25;

/** Le joueur, ses épaules et le canon de son arme tournés vers ce qu'il regarde. Sorti du plan, il attend au bord. */
function Player({ frame }: { frame: Frame }) {
  const from = useViewpoint();
  const { width, height, origin } = frame;
  const real = toPixel(frame, from);
  const left = clamp(real.left, EDGE, width - EDGE);
  const top = clamp(real.top, EDGE, height - EDGE);
  const away = Math.hypot(from.x, from.ahead);
  const outside = left !== real.left || top !== real.top;
  const side = !outside ? "middle" : left < width * 0.3 ? "start" : left > width * 0.7 ? "end" : "middle";
  // Son nom est dans son dos, loin de son arme, tant qu'il y a la place.
  const behind = Math.cos((from.turn * Math.PI) / 180) >= 0 ? NAME : -NAME;
  const named = top + behind + 6 > height ? -NAME : top + behind < 12 ? NAME : behind;
  return (
    <g aria-hidden="true">
      {away > MOVED && <path d={`M${origin.left - 5} ${origin.top}h10M${origin.left} ${origin.top - 5}v10`} stroke="var(--color-ink-2)" strokeWidth="1.5" />}
      <g transform={`translate(${left} ${top})`}>
        <g transform={`rotate(${from.turn})`}>
          <path d="M5 -4V-17" stroke="var(--color-ink)" strokeWidth="2.5" />
          <ellipse rx="10" ry="5" fill="var(--color-ink-2)" />
          <circle r="5" fill="var(--color-ink)" />
        </g>
        <text x={side === "start" ? -8 : side === "end" ? 8 : 0} y={named} textAnchor={side} className="fill-ink-2 text-xs">
          {outside ? `Toi, à ${metres(snap(away, 0.1))} du départ` : "Toi"}
        </text>
      </g>
    </g>
  );
}

/** En deçà, en mètres, on n'a pas quitté le départ. */
const MOVED = 0.5;

/** Le jeu compte tout depuis le départ : pour retrouver ce que montre le plan, il faut pouvoir y revenir. */
function BackToStart() {
  const { x, ahead, turn } = useViewpoint();
  const taken = useBenchRunning();
  const playing = useLive(({ snapshot }) => snapshot?.playing ?? false);
  const command = useCommand();
  const lookingAway = Math.cos((turn * Math.PI) / 180) < Math.SQRT1_2;
  // Pendant qu'on joue, une touche le fait, et le bouton ne ferait que paraître et disparaître.
  if (taken || playing || (Math.hypot(x, ahead) <= MOVED && !lookingAway)) return null;
  return (
    <Button small icon="restart" title="Relève aussi les cibles, et remet les compteurs à zéro" onClick={() => command.mutate({ do: "reset" })} className="absolute top-2 right-2">
      Revenir au départ
    </Button>
  );
}

/** Fait glisser le plan d'une échelle à l'autre, pour qu'on ne perde pas la cible des yeux. */
function useGlide(target: Extent, immediate: boolean): Extent {
  const still = useReducedMotion() || immediate;
  const [shown, setShown] = useState(target);
  const arrived = Math.abs(shown.ahead - target.ahead) < 0.02 && Math.abs(shown.half - target.half) < 0.02;
  if (still && !arrived) setShown(target);
  useFrame(!still && !arrived, (elapsed) => {
    const share = 1 - Math.exp(-elapsed * 16);
    setShown(({ half, ahead }) => ({ half: half + (target.half - half) * share, ahead: ahead + (target.ahead - ahead) * share }));
  });
  return arrived ? target : shown;
}
