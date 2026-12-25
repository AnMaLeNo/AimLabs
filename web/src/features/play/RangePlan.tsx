import { useLayoutEffect, useRef, useState } from "react";

import { useLive } from "../../api/hooks";
import type { Path, RangeSettings } from "../../api/types";
import { fixed, metres, withUnit } from "../../domain/format";
import { snap } from "../../domain/stats";
import { type Frame, halfAngle, leavesSight, pathLength, positionOnPath, RANGE_LIMITS, rangeExtent, reachOf, toPixel } from "../../domain/plan";
import { useAwake, useReducedMotion } from "../../ui/useAwake";
import { useFrame } from "../../ui/useFrame";
import { Ground } from "./Ground";
import { Handle, useStretch } from "./Handle";
import { useRange, useViewpoint } from "./useGround";

export const SIZE_NAMES: Record<Path, string> = { still: "Longueur", line: "Longueur", square: "Côté", circle: "Rayon" };

/** Le stand de tir vu de dessus : le trajet, la cible qui le parcourt, et ce qu'en voit le bot. */
export function RangePlan({ emphasis }: { emphasis: "distance" | "size" | null }) {
  const { value: range, set, unknown, rough } = useRange();
  const [dragging, setDragging] = useState<"distance" | "size" | null>(null);
  const reach = range ? reachOf(range) : { x: 0, ahead: 0 };
  const farthest = range ? range.distance + reach.ahead : 0;
  const extent = useStretch(range ? rangeExtent(range) : { half: 5, ahead: 10 }, farthest + 0.4, dragging === "distance", 78);
  const seen = useBotAngle();
  const bot = useLive(({ snapshot }) => snapshot?.bot?.name ?? null);
  if (!range) return null;

  const shown = dragging ?? emphasis;
  const size = `${rough ? "≈ " : ""}${metres(range.size)}`;
  if (unknown)
    return (
      <Ground label="Le stand de tir, vu de dessus" extent={extent}>
        {(frame) => seen !== null && <Sight frame={frame} angle={seen} name={bot} until={range.distance} />}
      </Ground>
    );
  return (
    <Ground label="Le stand de tir, vu de dessus" extent={extent} immediate={dragging !== null}>
      {(frame) => {
        const centre = toPixel(frame, { x: 0, ahead: range.distance });
        const edge = toPixel(frame, { x: reach.x, ahead: range.distance });
        return (
          <>
            {seen !== null && <Sight frame={frame} angle={seen} name={bot} until={range.distance - reach.ahead} />}
            <Measure frame={frame} range={range} size={size} shown={shown} />
            <Trajectory frame={frame} range={range} />
            {range.path !== "still" && (
              <Handle
                label={`${SIZE_NAMES[range.path]} du trajet`}
                axis="across"
                frame={frame}
                at={edge}
                value={range.size}
                limits={RANGE_LIMITS.size}
                text={size}
                read={({ x }) => (range.path === "circle" ? x : 2 * x)}
                onChange={(size) => set({ ...range, size })}
                onDragging={(on) => setDragging(on ? "size" : null)}
              >
                <rect x="-16" y="-16" width="32" height="32" fill="transparent" />
                <rect
                  x="-4.5"
                  y="-4.5"
                  width="9"
                  height="9"
                  className="fill-page stroke-ink stroke-[1.5] group-hover/handle:fill-ink group-focus-visible/handle:stroke-focus group-focus-visible/handle:stroke-[3] group-data-dragging/handle:fill-ink"
                />
              </Handle>
            )}
            <Handle
              label="Distance de la cible"
              axis="ahead"
              frame={frame}
              at={centre}
              value={range.distance}
              limits={RANGE_LIMITS.distance}
              text={metres(range.distance)}
              read={({ ahead }) => ahead}
              onChange={(distance) => set({ ...range, distance })}
              onDragging={(on) => setDragging(on ? "distance" : null)}
            >
              <Grip reach={{ x: reach.x * frame.scale, ahead: reach.ahead * frame.scale }} hollow={range.path === "square" || range.path === "circle"} />
            </Handle>
            <Target frame={frame} range={range} />
          </>
        );
      }}
    </Ground>
  );
}

/** On attrape le trajet lui-même ; la pointe de la cote, au centre, dit dans quel sens il se tire. */
function Grip({ reach, hollow }: { reach: { x: number; ahead: number }; hollow: boolean }) {
  const half = Math.max(24, reach.x);
  const deep = Math.max(16, reach.ahead);
  return (
    <>
      <rect x={-half} y={-deep - 6} width={2 * half} height={2 * deep + 28} fill="transparent" />
      {hollow && <path d="M-6 0h12M0 -6v12" stroke="var(--color-ink-3)" />}
      <path
        d="M0 11l7 11h-14z"
        strokeLinejoin="round"
        className="fill-ink-2 stroke-transparent stroke-[4] group-hover/handle:fill-ink group-focus-visible/handle:fill-ink group-focus-visible/handle:stroke-focus group-data-dragging/handle:fill-focus"
        paintOrder="stroke"
      />
    </>
  );
}

/** Demi-largeur, en radians, de ce que le bot connecté regarde. `null` : pas de bot, ou il n'a encore reçu aucune image. */
function useBotAngle(): number | null {
  return useLive(({ snapshot }) => (snapshot?.bot?.region[0] ? halfAngle(snapshot.bot.region[0], snapshot.view[1], snapshot.verticalFov) : null));
}

/** Tout ce qui est dans ce coin est dans l'image du bot. `until` : à combien commence le trajet, que le nom ne doit pas couvrir. */
function Sight({ frame, angle, name, until }: { frame: Frame; angle: number; name: string | null; until: number }) {
  const from = useViewpoint();
  const looking = (from.turn * Math.PI) / 180;
  /** Le point du plan à cette distance du joueur, à tant de radians à droite de ce qu'il regarde. */
  const at = (aside: number, distance: number) => toPixel(frame, { x: from.x + Math.sin(looking + aside) * distance, ahead: from.ahead + Math.cos(looking + aside) * distance });
  const beyond = (3 * (frame.width + frame.height)) / frame.scale;
  const { left, top } = toPixel(frame, from);
  const [one, other] = [at(-angle, beyond), at(angle, beyond)];
  const label = at(angle, (until * 0.55) / Math.cos(angle));
  /** Tourné de plus de vingt degrés, le nom n'aurait plus sa place le long du trait. */
  const upright = Math.cos(looking) > 0.94 && top - label.top > 34 && label.top > 12 && label.left < frame.width * 0.8;
  return (
    <g aria-hidden="true">
      {upright && (
        <text x={label.left + 9} y={label.top} dominantBaseline="central" className="fill-ink-3 text-xs">
          vu par {name}
        </text>
      )}
      <path d={`M${left} ${top}L${one.left} ${one.top}L${other.left} ${other.top}z`} fill="var(--color-horizon)" fillOpacity="0.1" />
      <path d={`M${one.left} ${one.top}L${left} ${top}L${other.left} ${other.top}`} stroke="var(--color-horizon)" strokeOpacity="0.75" fill="none" />
    </g>
  );
}

/** Les cotes, comme sur un dessin technique : la distance au départ, la taille du trajet. */
function Measure({ frame, range, size, shown }: { frame: Frame; range: RangeSettings; size: string; shown: "distance" | "size" | null }) {
  const reach = reachOf(range);
  const { origin } = frame;
  const centre = toPixel(frame, { x: 0, ahead: range.distance });
  const from = toPixel(frame, { x: range.path === "circle" ? 0 : -reach.x, ahead: range.distance + reach.ahead });
  const to = toPixel(frame, { x: reach.x, ahead: range.distance + reach.ahead });
  const above = from.top - 20;
  const tone = (on: boolean) => (on ? "var(--color-focus)" : "var(--color-ink-3)");
  return (
    <g aria-hidden="true" className="tabular text-sm font-[560]">
      <path d={`M${centre.left} ${centre.top + 22}V${origin.top - 24}m-4 0h8`} stroke={tone(shown === "distance")} strokeWidth={shown === "distance" ? 2 : 1} fill="none" />
      <Label left={centre.left} top={(centre.top + origin.top) / 2} bright={shown === "distance"}>
        {metres(range.distance)}
      </Label>
      {range.path !== "still" && (
        <>
          <path d={`M${from.left} ${above - 4}v8M${from.left} ${above}H${to.left}M${to.left} ${above - 4}v8`} stroke={tone(shown === "size")} strokeWidth={shown === "size" ? 2 : 1} fill="none" />
          <Label left={(from.left + to.left) / 2} top={above} bright={shown === "size"}>
            {size}
          </Label>
        </>
      )}
    </g>
  );
}

/** Une cote interrompt son trait : le texte porte autour de lui un peu de la couleur du sol. */
export function Label({ left, top, bright, children }: { left: number; top: number; bright: boolean; children: string }) {
  return (
    <text
      x={left}
      y={top}
      textAnchor="middle"
      dominantBaseline="central"
      stroke="#24282c"
      strokeWidth="9"
      strokeLinejoin="round"
      paintOrder="stroke"
      className={bright ? "fill-focus" : "fill-ink"}
    >
      {children}
    </text>
  );
}

function Trajectory({ frame, range }: { frame: Frame; range: RangeSettings }) {
  const { path, size, distance } = range;
  const centre = toPixel(frame, { x: 0, ahead: distance });
  const half = (size / 2) * frame.scale;
  const style = { stroke: "var(--color-ink-2)", strokeWidth: 1.5, fill: "none" };
  if (path === "line") return <path d={`M${centre.left - half} ${centre.top}h${2 * half}`} {...style} />;
  if (path === "square") return <rect x={centre.left - half} y={centre.top - half} width={2 * half} height={2 * half} {...style} />;
  if (path === "circle") return <circle cx={centre.left} cy={centre.top} r={size * frame.scale} {...style} />;
  return null;
}

/** Ce que la cible a parcouru en un quart de seconde la suit : plus elle va vite, plus la traîne est longue. */
const TRAIL_SECONDS = 0.25;
const TRAIL_POINTS = 14;

/**
 * La cible, large comme un corps, qui avance à la vraie vitesse. Où elle en est dans le jeu, le plan ne le sait pas.
 * Sa place change à chaque image affichée : elle est écrite dans le dessin, sans repasser par React.
 */
function Target({ frame, range }: { frame: Frame; range: RangeSettings }) {
  const body = useRef<SVGGElement>(null);
  const trail = useRef<SVGPolylineElement>(null);
  const travelled = useRef(0);
  const still = useReducedMotion();
  const mobile = range.speed > 0 && range.path !== "still";
  const awake = useAwake();

  function place() {
    const at = (travelledBy: number) => {
      const offset = positionOnPath(range.path, range.size, travelledBy);
      return toPixel(frame, { x: offset.x, ahead: range.distance + offset.ahead });
    };
    const { left, top } = at(travelled.current);
    body.current?.setAttribute("transform", `translate(${left} ${top})`);
    const behind = mobile ? range.speed * TRAIL_SECONDS : 0;
    const points = Array.from({ length: TRAIL_POINTS + 1 }, (_, index) => at(travelled.current - (behind * index) / TRAIL_POINTS));
    trail.current?.setAttribute("points", points.map((point) => `${point.left},${point.top}`).join(" "));
  }
  useLayoutEffect(place);
  useFrame(awake && mobile && !still, (elapsed) => {
    travelled.current = (travelled.current + range.speed * elapsed) % pathLength(range.path, range.size);
    place();
  });

  const width = Math.max(5, 0.25 * frame.scale);
  return (
    <g aria-hidden="true" className="pointer-events-none">
      <polyline ref={trail} fill="none" stroke="var(--color-ink)" strokeOpacity="0.3" strokeWidth={width * 0.7} strokeLinejoin="round" strokeLinecap="round" />
      <g ref={body}>
        <TargetBody width={width} />
      </g>
    </g>
  );
}

/** Une personne vue de dessus : ses épaules, sa tête. */
export function TargetBody({ width }: { width: number }) {
  return (
    <>
      <ellipse rx={width} ry={Math.max(3.2, width * 0.5)} fill="var(--color-ink-2)" stroke="#212427" strokeWidth="1.5" />
      <circle r={Math.max(3, width * 0.46)} fill="var(--color-ink)" />
    </>
  );
}

/** Ce que ces réglages veulent dire pour le bot connecté. */
export function RangeFacts() {
  const { value: range, unknown } = useRange();
  const bot = useLive(({ snapshot }) => snapshot?.bot?.name ?? null);
  const angle = useBotAngle();
  const from = useViewpoint();
  const total = useLive(({ snapshot }) => (snapshot?.bot?.latency ? Math.round(snapshot.bot.latency.total * 5) / 5 : null));
  if (unknown) return null;
  if (!range || !bot) return <p>Aucun bot ne regarde. Le plan est à l’échelle : une case du sol fait 2 m.</p>;
  const away = snap(Math.hypot(from.x, range.distance - from.ahead), 0.1);
  const wide = angle === null ? null : 2 * Math.tan(angle) * away;
  const escapes = angle !== null && leavesSight(range, angle, from);
  const moves = range.path !== "still" && range.speed > 0;
  const moved = away !== range.distance;
  return (
    <p>
      {wide !== null && (
        <>
          {moved ? "D’où tu es, à" : "À"} {metres(away)}, {bot} voit {withUnit(fixed(wide, 1), "m")} de large{escapes && " : la cible en sort"}.{" "}
        </>
      )}
      {/* Loin du départ, une seconde phrase ferait passer à la ligne et bouger le plan à chaque pas. */}
      {moves && !moved && total !== null && `${escapes ? "Elle" : "La cible"} avance de ${travelText((range.speed * total) / 1000)} par décision.`}
    </p>
  );
}

function travelText(metresTravelled: number): string {
  return metresTravelled < 0.1 ? withUnit(fixed(metresTravelled * 100, 1), "cm") : withUnit(fixed(metresTravelled * 100, 0), "cm");
}
