import type { ReactNode } from "react";

import type { Span } from "../api/types";
import type { SheetMark, SheetRow } from "../domain/sheet";
import { Drawing, pointIn, rem, useSize } from "../ui/Drawing";
import { legible, linear, type Mark, type Scale } from "./scale";
import { useActive } from "./useActive";

interface SheetProps {
  /** Pour les lecteurs d'écran. */
  label: string;
  rows: readonly SheetRow[];
  domain: readonly [number, number];
  marks: readonly Mark[];
  /** Ce que disent la colonne de gauche et celle de droite. */
  heads: readonly [string, string];
  /** Le réticule est à zéro. Sinon, zéro est un instant : l'apparition de la cible, son arrivée. */
  reticle?: boolean;
  /** Entre quelles lignes passe la limite trouvée, et jusqu'où va le doute. */
  limit?: { at: number; low: number; high: number };
  labelWidth?: number;
  noteWidth?: number;
  onRead(story: string | null): void;
}

const ROW = 15;
const HEAD = 20;
const FOOT = 20;

/**
 * La fiche : une ligne par essai, toutes à la même échelle. Le gris est le corps de la cible, le vert ce que le bot en a
 * signalé, le jaune une balle. On y lit d'un coup d'œil ce qu'un bot rate, et de combien.
 */
export function Sheet({ label, rows, domain, marks, heads, reticle = false, limit, labelWidth = 40, noteWidth = 52, onRead }: SheetProps) {
  const [ref, { width }] = useSize<HTMLDivElement>();
  const { active, read, area } = useActive(rows.length, (index) => onRead(index === null ? null : (rows[index]?.story ?? null)));
  const x = linear(domain, [labelWidth + 8, Math.max(labelWidth + 9, width - noteWidth - 4)]);
  const height = HEAD + rows.length * ROW + FOOT;
  const top = (index: number) => HEAD + index * ROW;

  return (
    <div
      ref={ref}
      role="group"
      aria-label={`${label}. ${rows.length} essais ; les flèches passent de l’un à l’autre.`}
      {...area}
      onPointerMove={(event) => {
        const index = Math.floor((pointIn(event).top - HEAD) / ROW);
        read(index >= 0 && index < rows.length ? index : null);
      }}
      className="min-w-0"
      style={{ height: rem(height) }}
    >
      {width > 0 && (
        <Drawing width={width} height={height} aria-hidden="true" className="tabular text-xs">
          {active !== null && <rect x="0" y={top(active)} width={width} height={ROW} fill="var(--color-press)" />}
          {marks.map(({ at }) => (
            <path key={at} d={`M${Math.round(x(at)) + 0.5} ${HEAD}V${height - FOOT + 4}`} stroke={at === 0 ? "var(--color-horizon)" : "var(--color-line)"} />
          ))}
          {limit && <Limit limit={limit} top={top} labelWidth={labelWidth} right={x(domain[1])} />}
          {rows.map((row, index) => (
            <Row key={row.key} row={row} y={top(index) + ROW / 2} x={x} domain={domain} labelWidth={labelWidth} width={width} />
          ))}
          <g className="fill-ink-3">
            <text x={labelWidth} y="12" textAnchor="end">
              {heads[0]}
            </text>
            <text x={width} y="12" textAnchor="end">
              {heads[1]}
            </text>
          </g>
          {reticle && <path d={`M${x(0) - 7.5} 9.5h5M${x(0) + 3.5} 9.5h5M${x(0) + 0.5} 1.5v5M${x(0) + 0.5} 12.5v5`} stroke="var(--color-reticle)" strokeWidth="1.25" />}
          {legible(marks, x).map(({ at, text }) => (
            <text key={at} x={x(at)} y={height - 4} textAnchor="middle" className="fill-ink-3">
              {text}
            </text>
          ))}
        </Drawing>
      )}
    </div>
  );
}

function Row({ row, y, x, domain, labelWidth, width }: { row: SheetRow; y: number; x: Scale; domain: readonly [number, number]; labelWidth: number; width: number }) {
  const [low, high] = domain;
  const inside = (value: number) => Math.min(high, Math.max(low, value));
  const box = ({ from, to }: Span) => ({ x: x(inside(from)), width: Math.max(0, x(inside(to)) - x(inside(from))) });
  return (
    <g>
      <text x={labelWidth} y={y} textAnchor="end" dominantBaseline="central" className={row.success ? "fill-ink" : "fill-ink-3"}>
        {row.label}
      </text>
      {row.path && <path d={`M${x(inside(row.path.from))} ${y}H${x(inside(row.path.to))}`} stroke="var(--color-line)" />}
      {row.body.map((span) => (
        <rect key={span.from} {...box(span)} y={y - 5} height="10" fill="var(--color-body)" />
      ))}
      {row.beside.map((span) => {
        const color = span.wrong ? "var(--color-kill-ink)" : "var(--color-ink-3)";
        const side = span.from >= high ? 1 : span.to <= low ? -1 : null;
        return side ? <Beyond key={span.from} x={x(inside(span.from))} y={y} side={side} color={color} /> : <Signalled key={span.from} {...box(span)} y={y} color={color} />;
      })}
      {row.seen.map((span) => (
        <Signalled key={span.from} {...box(span)} y={y} color="var(--color-reticle)" />
      ))}
      {row.marks.map((mark, index) =>
        mark.at >= low && mark.at <= high ? (
          <MarkShape key={index} mark={mark} x={x(mark.at)} y={y} />
        ) : (
          <Beyond key={index} x={x(inside(mark.at))} y={y} side={mark.at > high ? 1 : -1} color={MARK_COLORS[mark.kind]} />
        ),
      )}
      {row.remark && (
        <text x={x(inside(Math.max(0, ...row.body.map(({ to }) => to)))) + 9} y={y} dominantBaseline="central" className="fill-ink-3 stroke-page [paint-order:stroke]" strokeWidth="4">
          {row.remark}
        </text>
      )}
      <text x={width} y={y} textAnchor="end" dominantBaseline="central" className={row.success ? "fill-ink" : "fill-ink-3"}>
        {row.note}
      </text>
    </g>
  );
}

/** Là où le bot a dit « elle est dessous ». Une seule image signalée se voit encore. */
function Signalled({ x, width, y, color }: { x: number; width: number; y: number; color: string }) {
  return <rect x={x} width={Math.max(1.5, width)} y={y - 2.5} height="5" fill={color} />;
}

function MarkShape({ mark, x, y }: { mark: SheetMark; x: number; y: number }) {
  switch (mark.kind) {
    case "reach":
      return <path d={`M${x} ${y - 6}v12`} stroke="var(--color-reticle)" strokeWidth="2.5" />;
    case "shot":
      return (
        <g stroke="var(--color-tracer)">
          <path d={`M${x} ${y - 7}v14`} strokeWidth="1.5" />
          <circle cx={x} cy={y} r="3.4" strokeWidth="1.5" fill={mark.hit === null ? "var(--color-panel)" : mark.hit === "head" ? "var(--color-kill)" : "var(--color-tracer)"} />
        </g>
      );
  }
}

const MARK_COLORS = { shot: "var(--color-tracer)", reach: "var(--color-reticle)" };

/** Ce qui tombe hors du cadre ne disparaît pas : une pointe dit de quel côté le chercher. */
function Beyond({ x, y, side, color }: { x: number; y: number; side: 1 | -1; color: string }) {
  return <path d={`M${x + side * 3} ${y}l${-side * 5} -4v8z`} fill={color} />;
}

/** La vitesse limite, à sa place entre deux lignes, et l'intervalle qui la contient neuf fois sur dix. */
function Limit({ limit, top, labelWidth, right }: { limit: NonNullable<SheetProps["limit"]>; top: Scale; labelWidth: number; right: number }) {
  const left = labelWidth + 5;
  return (
    <g stroke="var(--color-ink-2)" fill="none">
      <rect x={left} y={top(limit.low)} width={right - left} height={Math.max(1, top(limit.high) - top(limit.low))} fill="var(--color-horizon)" fillOpacity="0.09" stroke="none" />
      <path d={`M${left} ${top(limit.at)}H${right}`} strokeWidth="1.5" strokeDasharray="6 4" />
    </g>
  );
}

// ------------------------------------------------------------------------------------------------ la légende

const SWATCHES = {
  body: { text: "la cible est sous le réticule", drawing: <rect x="0" y="3" width="24" height="10" fill="var(--color-body)" /> },
  seen: {
    text: "signalée à raison",
    drawing: (
      <>
        <rect x="0" y="3" width="24" height="10" fill="var(--color-body)" />
        <Signalled x={6} width={14} y={8} color="var(--color-reticle)" />
      </>
    ),
  },
  near: { text: "signalée un peu à côté, sans conséquence", drawing: <Signalled x={4} width={16} y={8} color="var(--color-ink-3)" /> },
  wrong: { text: "signalée à tort", drawing: <Signalled x={4} width={16} y={8} color="var(--color-kill-ink)" /> },
  hit: { text: "balle qui touche", drawing: <MarkShape mark={{ kind: "shot", at: 0, hit: "body" }} x={12} y={8} /> },
  head: { text: "à la tête", drawing: <MarkShape mark={{ kind: "shot", at: 0, hit: "head" }} x={12} y={8} /> },
  missed: { text: "balle perdue", drawing: <MarkShape mark={{ kind: "shot", at: 0, hit: null }} x={12} y={8} /> },
  reach: { text: "le réticule arrive sur elle", drawing: <MarkShape mark={{ kind: "reach", at: 0 }} x={12} y={8} /> },
  limit: { text: "vitesse limite, et son doute", drawing: <Limit limit={{ at: 8, low: 2, high: 14 }} top={(value) => value} labelWidth={-5} right={24} /> },
} satisfies Record<string, { text: string; drawing: ReactNode }>;

export function SheetLegend({ items, names = {} }: { items: readonly (keyof typeof SWATCHES)[]; names?: Partial<Record<keyof typeof SWATCHES, string>> }) {
  return (
    <ul className="flex flex-wrap gap-x-4 gap-y-1 text-sm text-ink-2">
      {items.map((item) => (
        <li key={item} className="flex items-center gap-1.5">
          <Drawing width={24} height={16} aria-hidden="true" className="shrink-0">
            {SWATCHES[item].drawing}
          </Drawing>
          {names[item] ?? SWATCHES[item].text}
        </li>
      ))}
    </ul>
  );
}
