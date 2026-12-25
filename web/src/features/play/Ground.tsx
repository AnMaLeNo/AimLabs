import { type ReactNode, useId, useState } from "react";

import { BELOW_PLAYER, type Extent, fitFrame, type Frame, toPixel } from "../../domain/plan";
import { useReducedMotion } from "../../ui/useAwake";
import { useFrame } from "../../ui/useFrame";
import { Drawing, useSize } from "../../ui/Drawing";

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

/** Le sol quadrillé du jeu vu de dessus, à l'échelle, avec le joueur en bas : ce que tous les plans ont en commun. */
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
          <path d={`M0 0V${2 * side}M${side} 0V${2 * side}M0 0H${2 * side}M0 ${side}H${2 * side}`} stroke="var(--color-line-strong)" strokeOpacity="0.28" fill="none" />
        </pattern>
      </defs>
      <rect width={width} height={height} fill={`url(#${id})`} />
    </>
  );
}

/** La distance au joueur, le long du bord gauche. */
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

/** Le joueur, ses épaules et le canon de son arme : il regarde vers le haut du plan. */
function Player({ frame }: { frame: Frame }) {
  const { left, top } = frame.origin;
  return (
    <g transform={`translate(${left} ${top})`} aria-hidden="true">
      <path d="M5 -4V-17" stroke="var(--color-ink)" strokeWidth="2.5" />
      <ellipse rx="10" ry="5" fill="var(--color-ink-2)" />
      <circle r="5" fill="var(--color-ink)" />
      <text y={BELOW_PLAYER / 2 + 3} textAnchor="middle" className="fill-ink-2 text-xs">
        Toi
      </text>
    </g>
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
