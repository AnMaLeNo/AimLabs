import { useRef, useState } from "react";

import type { Act } from "../../api/types";
import { metres } from "../../domain/format";
import { ARENA, ARENA_LIMITS, arenaExtent, type Frame, gaps, shadowOf, type Stretch, toPixel, walls } from "../../domain/plan";
import { useAwake, useReducedMotion } from "../../ui/useAwake";
import { useFrame } from "../../ui/useFrame";
import { Ground } from "./Ground";
import { Handle, useStretch } from "./Handle";
import { Label, TargetBody } from "./RangePlan";
import { useArena, useViewpoint } from "./useGround";

export const ACTS: readonly { act: Act; name: string; help: string }[] = [
  { act: "peek", name: "Sort d’un mur", help: "elle se montre un instant et y retourne" },
  { act: "cross", name: "Traverse un passage", help: "d’un mur au suivant, sans s’arrêter" },
  { act: "popUp", name: "Surgit à découvert", help: "d’un coup, puis disparaît" },
];

export function activeActs(acts: readonly Act[]): Act[] {
  return acts.length === 0 ? ACTS.map(({ act }) => act) : [...acts];
}

/** L'arène vue de dessus : les murs, ce qu'ils cachent au joueur, et les façons d'en sortir. */
export function ArenaPlan({ emphasis }: { emphasis: boolean }) {
  const { value: arena, set, unknown } = useArena();
  const [dragging, setDragging] = useState(false);
  const distance = arena?.distance ?? 12;
  const extent = useStretch(arenaExtent(distance), distance + ARENA.behind + 1, dragging, 60);
  if (!arena) return null;
  const lane = distance + ARENA.behind;
  const acts = activeActs(arena.acts);
  const bright = dragging || emphasis;
  return (
    <Ground label="L’arène, vue de dessus" extent={extent} immediate={dragging}>
      {(frame) => {
        const middle = toPixel(frame, { x: 0, ahead: distance });
        return (
          <>
            <g aria-hidden="true">
              <Shadows frame={frame} distance={distance} />
              <path d={`M${middle.left} ${middle.top + 24}V${frame.origin.top - 24}m-4 0h8`} fill="none" stroke={bright ? "var(--color-focus)" : "var(--color-ink-3)"} strokeWidth={bright ? 2 : 1} />
              <g className="tabular text-sm font-[560]">
                <Label left={middle.left} top={(middle.top + frame.origin.top) / 2} bright={bright}>
                  {metres(distance)}
                </Label>
              </g>
              {!unknown && <Appearances frame={frame} distance={distance} lane={lane} acts={acts} />}
            </g>
            <Handle
              label="Distance des murs"
              axis="ahead"
              frame={frame}
              at={middle}
              value={distance}
              limits={ARENA_LIMITS.distance}
              text={metres(distance)}
              read={({ ahead }) => ahead}
              onChange={(next) => set({ ...arena, distance: next })}
              onDragging={setDragging}
            >
              {walls().map((wall) => (
                <g key={wall.from}>
                  <rect x={wall.from * frame.scale} y="-14" width={ARENA.width * frame.scale} height="28" fill="transparent" />
                  <rect
                    x={wall.from * frame.scale}
                    y={-Math.max(5, ARENA.thickness * frame.scale) / 2}
                    width={ARENA.width * frame.scale}
                    height={Math.max(5, ARENA.thickness * frame.scale)}
                    fill="rgb(150 158 170)"
                    className="group-hover/handle:fill-ink group-focus-visible/handle:fill-focus group-data-dragging/handle:fill-ink"
                  />
                </g>
              ))}
              <path d="M0 11l7 11h-14z" className="fill-ink-2 group-hover/handle:fill-ink group-data-dragging/handle:fill-focus" />
            </Handle>
            {!unknown && <Rehearsal key={acts.join()} frame={frame} distance={distance} lane={lane} acts={acts} />}
          </>
        );
      }}
    </Ground>
  );
}

/** Ce que les murs cachent au joueur, d'où il est. */
function Shadows({ frame, distance }: { frame: Frame; distance: number }) {
  const from = useViewpoint();
  return walls().map((wall) => (
    <polygon key={wall.from} points={shadowOf(wall, distance, from).map((corner) => Object.values(toPixel(frame, corner)).join(",")).join(" ")} fill="#0c0d0f" fillOpacity="0.62" />
  ));
}

/** Le bord de l'ombre des murs, vus du départ, sur la ligne où marche la cible : c'est là qu'elle devient visible. */
function openings(distance: number, lane: number): Stretch[] {
  const spread = lane / distance;
  return gaps().map(({ from, to }) => ({ from: from * spread, to: to * spread }));
}

/** Où chaque façon d'apparaître a lieu. */
function Appearances({ frame, distance, lane, acts }: { frame: Frame; distance: number; lane: number; acts: readonly Act[] }) {
  const y = toPixel(frame, { x: 0, ahead: lane }).top;
  const x = (at: number) => toPixel(frame, { x: at, ahead: lane }).left;
  const style = { stroke: "var(--color-ink-2)", strokeWidth: 1.25, fill: "none" };
  return (
    <>
      {openings(distance, lane).map((opening) => {
        const middle = (opening.from + opening.to) / 2;
        return (
          <g key={opening.from}>
            {acts.includes("cross") && <path d={`M${x(opening.from - 0.7)} ${y}H${x(opening.to + 0.7)}`} strokeDasharray="4 4" {...style} />}
            {acts.includes("peek") && (
              <path d={`M${x(opening.from)} ${y - 9}H${x(opening.from + 0.65)}m-4 -3.5l4 3.5l-4 3.5M${x(opening.to)} ${y - 9}H${x(opening.to - 0.65)}m4 -3.5l-4 3.5l4 3.5`} {...style} />
            )}
            {acts.includes("popUp") && <circle cx={x(middle)} cy={y} r="6" {...style} />}
          </g>
        );
      })}
    </>
  );
}

/** Une répétition sans fin des apparitions choisies, aux vitesses du jeu. Dans la partie, elles sont imprévisibles. */
function Rehearsal({ frame, distance, lane, acts }: { frame: Frame; distance: number; lane: number; acts: readonly Act[] }) {
  const ref = useRef<SVGGElement>(null);
  const clock = useRef(0);
  const still = useReducedMotion();
  const active = useAwake() && !still;
  const spaces = openings(distance, lane);

  useFrame(active, (elapsed) => {
    clock.current += elapsed;
    const target = ref.current;
    if (!target) return;
    const round = Math.floor(clock.current / 2.4);
    const act = acts[round % acts.length] ?? "peek";
    const space = spaces[Math.floor(round / acts.length) % spaces.length] ?? { from: 0, to: 0 };
    const at = actPosition(act, space, clock.current % 2.4);
    target.setAttribute("visibility", at === null ? "hidden" : "visible");
    if (at !== null) {
      const { left, top } = toPixel(frame, { x: at, ahead: lane });
      target.setAttribute("transform", `translate(${left} ${top})`);
    }
  });

  const width = Math.max(5, 0.25 * frame.scale);
  return (
    <g ref={ref} visibility="hidden" aria-hidden="true" className="pointer-events-none">
      <TargetBody width={width} />
    </g>
  );
}

/** Où est la cible, `seconds` après le début de l'acte. `null` : on ne la voit pas. */
function actPosition(act: Act, { from, to }: Stretch, seconds: number): number | null {
  const speed = 5;
  switch (act) {
    case "peek": {
      const hidden = from - 1;
      const out = from + 0.65;
      const travel = (out - hidden) / speed;
      if (seconds < travel) return hidden + speed * seconds;
      if (seconds < travel + 0.8) return out;
      return Math.max(hidden, out - speed * (seconds - travel - 0.8));
    }
    case "cross":
      return Math.min(to + 1, from - 1 + speed * seconds);
    case "popUp":
      return seconds > 0.4 && seconds < 1.3 ? (from + to) / 2 : null;
  }
}
