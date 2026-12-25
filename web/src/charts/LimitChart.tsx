import type { Estimate } from "../api/types";
import { fixed, metres, withUnit } from "../domain/format";
import { Drawing, pointIn, rem, useSize } from "../ui/Drawing";
import { linear, niceTop, ticks } from "./scale";
import { useActive } from "./useActive";

export interface LimitSeries {
  key: string;
  name: string;
  color: string;
  points: readonly { distance: number; limit: Estimate }[];
}

interface LimitChartProps {
  series: readonly LimitSeries[];
  onRead(text: string | null): void;
  height?: number;
}

/** En haut, de quoi écrire la valeur d'un point posé sur la dernière ligne. */
const MARGIN = { top: 24, bottom: 26, left: 34 };

/** La vitesse limite selon la distance : un point par distance, et la barre qui contient la vraie valeur neuf fois sur dix. */
export function LimitChart({ series, onRead, height = 210 }: LimitChartProps) {
  const [ref, { width }] = useSize<HTMLDivElement>();
  const points = series.flatMap((one, rank) => one.points.map((point) => ({ ...point, series: one, rank })));
  const { active, read, area } = useActive(points.length, (index) => onRead(index === null ? null : textOf(index)));

  const several = series.length > 1;
  /** Deux barres au même endroit se cacheraient : chaque série se décale un peu. */
  const shift = (rank: number) => (rank - (series.length - 1) / 2) * 9;
  const spread = shift(series.length - 1);
  const longest = several ? Math.max(...series.map(({ name }) => name.length)) * 6.6 + 10 : 0;
  const right = width - Math.max(18, longest + spread + 8);
  const distances = [...new Set(points.map(({ distance }) => distance))].sort((a, b) => a - b);
  const [closest = 0, farthest = 1] = [distances[0], distances.at(-1)];
  const before = Math.max(0, closest - Math.max(1, (farthest - closest) * 0.12));
  /** Une distance seule se met au milieu. */
  const after = farthest === closest ? 2 * farthest - before : farthest;
  const top = niceTop(Math.max(1, ...points.map(({ limit }) => limit.high)), 4);
  const x = linear([before, after], [MARGIN.left, Math.max(MARGIN.left + 1, right)]);
  const y = linear([0, top], [height - MARGIN.bottom, MARGIN.top]);

  function textOf(index: number): string {
    const point = points[index];
    if (!point) return "";
    const { distance, limit } = point;
    return `${several ? `${point.series.name}, à` : "À"} ${metres(distance)} : ${withUnit(fixed(limit.value, 1), "m/s")}, entre ${fixed(limit.low, 1)} et ${fixed(limit.high, 1)} neuf fois sur dix.`;
  }

  function nearest(left: number, down: number): number | null {
    let best = { index: -1, distance: 40 };
    points.forEach(({ distance, limit, rank }, index) => {
      const away = Math.hypot(x(distance) + shift(rank) - left, (y(limit.value) - down) * 0.35);
      if (away < best.distance) best = { index, distance: away };
    });
    return best.index < 0 ? null : best.index;
  }

  return (
    <div
      ref={ref}
      role="group"
      aria-label={`Vitesse limite selon la distance, ${points.length} points ; les flèches passent de l’un à l’autre.`}
      {...area}
      onPointerMove={(event) => {
        const { left, top: down } = pointIn(event);
        read(nearest(left, down));
      }}
      style={{ height: rem(height) }}
    >
      {width > 0 && (
        <Drawing width={width} height={height} aria-hidden="true" className="tabular text-xs">
          {ticks(0, top, 4).map((value) => (
            <g key={value}>
              <path d={`M${MARGIN.left} ${Math.round(y(value)) + 0.5}H${right}`} stroke={value === 0 ? "var(--color-line-strong)" : "var(--color-line)"} />
              <text x={MARGIN.left - 7} y={y(value)} textAnchor="end" dominantBaseline="central" className="fill-ink-3">
                {value}
              </text>
            </g>
          ))}
          {distances.map((distance) => (
            <text key={distance} x={x(distance)} y={height - 8} textAnchor="middle" className="fill-ink-2">
              {metres(distance)}
            </text>
          ))}
          {series.map((one, rank) => {
            const sorted = [...one.points].sort((a, b) => a.distance - b.distance);
            const last = sorted.at(-1);
            return (
              <g key={one.key} transform={`translate(${shift(rank)} 0)`}>
                <path d={sorted.map(({ distance, limit }, index) => `${index === 0 ? "M" : "L"}${x(distance)} ${y(limit.value)}`).join("")} fill="none" stroke={one.color} strokeOpacity="0.55" strokeWidth="2" strokeLinejoin="round" />
                {several && last && (
                  <text x={right + spread + 10 - shift(rank)} y={endOf(series, rank, y)} dominantBaseline="central" className="fill-ink">
                    {one.name}
                  </text>
                )}
              </g>
            );
          })}
          {points.map(({ distance, limit, series: one, rank }, index) => (
            <g key={`${one.key}-${distance}`} transform={`translate(${x(distance) + shift(rank)} 0)`}>
              <path d={`M0 ${y(limit.low)}V${y(limit.high)}M-4 ${y(limit.low)}h8M-4 ${y(limit.high)}h8`} stroke={one.color} strokeWidth={index === active ? 2.5 : 1.5} />
              <circle cy={y(limit.value)} r={index === active ? 6 : 4.5} fill={one.color} stroke="var(--color-panel)" strokeWidth="2" />
              {!several && (
                <text x={x(distance) + 46 > width ? -9 : 9} y={y(limit.value) - 9} textAnchor={x(distance) + 46 > width ? "end" : "start"} className="fill-ink text-sm font-[600]">
                  {fixed(limit.value, 1)}
                </text>
              )}
            </g>
          ))}
        </Drawing>
      )}
    </div>
  );
}

/** Où écrire le nom d'une série : au bout de sa ligne, en s'écartant des autres noms. */
function endOf(series: readonly LimitSeries[], rank: number, y: (value: number) => number): number {
  const ends = series
    .map(({ points }, index) => ({ index, at: y([...points].sort((a, b) => a.distance - b.distance).at(-1)?.limit.value ?? 0) }))
    .sort((a, b) => a.at - b.at);
  for (let index = 1; index < ends.length; index++) {
    const [above, below] = [ends[index - 1], ends[index]];
    if (above && below) below.at = Math.max(below.at, above.at + 15);
  }
  return ends.find((end) => end.index === rank)?.at ?? 0;
}
