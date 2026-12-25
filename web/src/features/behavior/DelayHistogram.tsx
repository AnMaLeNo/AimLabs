import type { Reactions } from "../../api/types";
import { Figure } from "../../charts/Figure";
import { linear, ticks } from "../../charts/scale";
import { useActive } from "../../charts/useActive";
import { DOUBTFUL_MS, IMPOSSIBLE_MS } from "../../domain/behavior";
import { ms, percent, plain, plural } from "../../domain/format";
import { median } from "../../domain/stats";
import { Drawing, pointIn, rem, useSize } from "../../ui/Drawing";

const BIN = 10;
const HEIGHT = 170;
const BASE = HEIGHT - 22;
const TOP = 26;

/** Combien de réactions dans chaque tranche de dix millisecondes, avec les deux seuils qu'une main ne passe pas, ou rarement. */
export function DelayHistogram({ reactions }: { reactions: Reactions }) {
  const [ref, { width }] = useSize<HTMLDivElement>();
  const { delaysMs, impossible, doubtful } = reactions;
  const end = Math.max(400, Math.ceil(Math.max(...delaysMs, 0) / 100) * 100);
  const bins = Array.from({ length: end / BIN }, (_, index) => ({ from: index * BIN, count: delaysMs.filter((delay) => delay >= index * BIN && delay < (index + 1) * BIN).length }));
  const { active, read, area } = useActive(bins.length);
  const x = linear([0, end], [0, width]);
  const most = Math.max(1, ...bins.map(({ count }) => count));
  const y = linear([0, most], [BASE, TOP]);
  const middle = median(delaysMs);
  const pointed = active === null ? null : bins[active];

  return (
    <Figure
      title={middle === null ? "Aucun délai mesuré" : `Une fois sur deux, en moins de ${ms(middle)}`}
      note="De l’instant où la cible devient visible à l’appui qui l’a touchée."
      readout={
        pointed
          ? `De ${pointed.from} à ${pointed.from + BIN} ms : ${plural(pointed.count, "réaction")}.`
          : `${percent(impossible)} sous ${IMPOSSIBLE_MS} ms, ce qu’aucune main ne fait. ${percent(doubtful)} entre ${IMPOSSIBLE_MS} et ${DOUBTFUL_MS} ms, ce qui est rare.`
      }
      table={{ columns: ["Délai", "Réactions"], rows: bins.filter(({ count }) => count > 0).map(({ from, count }) => [`${from} à ${from + BIN} ms`, String(count)]) }}
    >
      <div
        ref={ref}
        role="group"
        aria-label={`${plural(delaysMs.length, "réaction")} par tranche de ${BIN} ms`}
        {...area}
        onPointerMove={(event) => read(Math.min(bins.length - 1, Math.max(0, Math.floor(pointIn(event).left / (width / bins.length)))))}
        style={{ height: rem(HEIGHT) }}
      >
        {width > 0 && (
          <Drawing width={width} height={HEIGHT} aria-hidden="true" className="tabular text-xs">
            <rect x="0" y={TOP - 6} width={x(IMPOSSIBLE_MS)} height={BASE - TOP + 6} fill="var(--color-kill-ink)" fillOpacity="0.13" />
            <rect x={x(IMPOSSIBLE_MS)} y={TOP - 6} width={x(DOUBTFUL_MS) - x(IMPOSSIBLE_MS)} height={BASE - TOP + 6} fill="var(--color-kill-ink)" fillOpacity="0.06" />
            <text x="6" y="13" className="fill-ink-2">
              impossible
            </text>
            <text x={x(IMPOSSIBLE_MS) + 6} y="13" className="fill-ink-2">
              rare
            </text>
            <text x={x(DOUBTFUL_MS) + 6} y="13" className="fill-ink-2">
              une main
            </text>
            {[IMPOSSIBLE_MS, DOUBTFUL_MS].map((mark) => (
              <path key={mark} d={`M${x(mark)} 3V${BASE}`} stroke="var(--color-ink-2)" strokeWidth="1.5" strokeDasharray="6 4" />
            ))}
            {bins.map(({ from, count }, index) => (
              <g key={from}>
                {index === active && <rect x={x(from)} y={TOP - 6} width={x(BIN)} height={BASE - TOP + 6} fill="var(--color-press)" fillOpacity="0.6" />}
                {count > 0 && <rect x={x(from) + 1} y={y(count)} width={Math.max(1, x(BIN) - 2)} height={BASE - y(count)} fill={from < DOUBTFUL_MS ? "var(--color-kill-ink)" : "var(--color-horizon)"} />}
              </g>
            ))}
            <path d={`M0 ${BASE + 0.5}H${width}`} stroke="var(--color-line-strong)" />
            {ticks(0, end, Math.min(8, width / 64)).map((mark) => (
              <text key={mark} x={x(mark)} y={HEIGHT - 6} textAnchor={mark === 0 ? "start" : mark === end ? "end" : "middle"} className="fill-ink-3">
                {plain(mark)} ms
              </text>
            ))}
          </Drawing>
        )}
      </div>
    </Figure>
  );
}
