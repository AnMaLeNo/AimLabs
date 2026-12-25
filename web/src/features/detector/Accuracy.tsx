import type { EvaluationRow } from "../../api/types";
import { Figure } from "../../charts/Figure";
import { linear, niceTop, ticks } from "../../charts/scale";
import { useActive } from "../../charts/useActive";
import { fixed, percent, plain, withUnit } from "../../domain/format";
import { useSize } from "../../ui/useSize";

export interface ShownModel {
  id: string;
  color: string;
  evaluation: readonly EvaluationRow[];
}

interface Aspect {
  key: keyof EvaluationRow;
  title: string;
  note: string;
  /** Une part de 0 à 1, ou des pixels. */
  unit: "share" | "pixels";
}

const ASPECTS: readonly Aspect[] = [
  { key: "found", title: "Personnes trouvées", note: "Plus haut, mieux c’est.", unit: "share" },
  { key: "headError", title: "Erreur sur la tête", note: "En pixels, une fois sur deux. Plus bas, mieux c’est.", unit: "pixels" },
  { key: "headRecall", title: "Réticule sur la tête, et il le dit", note: "Ce qui manque : des tirs qui ne partent pas.", unit: "share" },
  { key: "headFalse", title: "Réticule à côté de la tête, et il dit qu’il est dessus", note: "Des balles perdues. Plus bas, mieux c’est.", unit: "share" },
  { key: "bodyRecall", title: "Réticule sur le corps, et il le dit", note: "Ce qui manque : des tirs qui ne partent pas.", unit: "share" },
  { key: "bodyFalse", title: "Réticule à côté du corps, et il dit qu’il est dessus", note: "Des balles perdues. Plus bas, mieux c’est.", unit: "share" },
];

/** La justesse des modèles montrés, distance par distance, sur des images qu'ils n'ont jamais vues. */
export function Accuracy({ models }: { models: readonly ShownModel[] }) {
  return (
    <div className="grid gap-x-8 gap-y-5 md:grid-cols-2 lg:grid-cols-3">
      {ASPECTS.map((aspect) => (
        <AspectChart key={aspect.key} aspect={aspect} models={models} />
      ))}
    </div>
  );
}

const HEIGHT = 150;
const PLOT = { left: 36, top: 8, bottom: 22 };

function band({ fromMetres, toMetres }: EvaluationRow): string {
  return `${plain(fromMetres)} à ${withUnit(plain(toMetres), "m")}`;
}

function AspectChart({ aspect: { key, title, note, unit }, models }: { aspect: Aspect; models: readonly ShownModel[] }) {
  const [ref, { width }] = useSize<HTMLDivElement>();
  const bands = models[0]?.evaluation ?? [];
  const { active, read, area } = useActive(bands.length);
  const values = models.flatMap(({ evaluation }) => evaluation.map((row) => row[key]));
  const highest = Math.max(...values, 0);
  // Une part qui frôle 1 se lit sur toute l'échelle ; une part d'erreurs, sur la sienne.
  const top = unit === "share" && highest > 0.4 ? 1 : niceTop(Math.max(highest, unit === "share" ? 0.02 : 1), 3);
  const x = linear([bands[0]?.fromMetres ?? 0, bands.at(-1)?.toMetres ?? 60], [PLOT.left, Math.max(PLOT.left + 1, width - 10)]);
  const y = linear([0, top], [HEIGHT - PLOT.bottom, PLOT.top]);
  const text = (value: number) => (unit === "share" ? (value < 0.1 ? withUnit(fixed(value * 100, 1), "%") : percent(value)) : withUnit(fixed(value, 1), "px"));
  const centre = (row: EvaluationRow) => x((row.fromMetres + row.toMetres) / 2);
  const pointed = active === null ? undefined : bands[active];

  return (
    <Figure
      title={title}
      note={note}
      readout={pointed ? `De ${band(pointed)} : ${models.map(({ id, evaluation }) => `${id} ${evaluation[active ?? 0] ? text(evaluation[active ?? 0]?.[key] ?? 0) : "–"}`).join(", ")}.` : ""}
      table={{ columns: ["Distance", ...models.map(({ id }) => id)], rows: bands.map((row, index) => [band(row), ...models.map(({ evaluation }) => (evaluation[index] ? text(evaluation[index][key]) : "–"))]) }}
    >
      <div
        ref={ref}
        role="group"
        aria-label={`${title}, par distance ; les flèches passent d’une distance à l’autre.`}
        {...area}
        onPointerMove={(event) => {
          const left = event.clientX - event.currentTarget.getBoundingClientRect().left;
          const index = bands.findIndex(({ toMetres }) => left <= x(toMetres));
          read(index < 0 ? bands.length - 1 : index);
        }}
        style={{ height: HEIGHT }}
      >
        {width > 0 && (
          <svg width={width} height={HEIGHT} aria-hidden="true" className="tabular block text-xs">
            {pointed && <rect x={x(pointed.fromMetres)} y={PLOT.top} width={x(pointed.toMetres) - x(pointed.fromMetres)} height={HEIGHT - PLOT.top - PLOT.bottom} fill="var(--color-press)" />}
            {ticks(0, top, unit === "share" && top === 1 ? 4 : 3).map((mark) => (
              <g key={mark}>
                <path d={`M${PLOT.left} ${Math.round(y(mark)) + 0.5}H${width - 10}`} stroke={mark === 0 ? "var(--color-line-strong)" : "var(--color-line)"} />
                <text x={PLOT.left - 6} y={y(mark)} textAnchor="end" dominantBaseline="central" className="fill-ink-3">
                  {unit === "share" ? percent(mark) : plain(mark)}
                </text>
              </g>
            ))}
            {[...bands.map(({ fromMetres }) => fromMetres), bands.at(-1)?.toMetres ?? 60].map((edge, index, edges) => (
              <text key={edge} x={x(edge)} y={HEIGHT - 5} textAnchor={index === edges.length - 1 ? "end" : "middle"} className="fill-ink-3">
                {index === edges.length - 1 ? withUnit(plain(edge), "m") : plain(edge)}
              </text>
            ))}
            {models.map(({ id, color, evaluation }) => (
              <g key={id}>
                <path d={evaluation.map((row, index) => `${index === 0 ? "M" : "L"}${centre(row)} ${y(row[key])}`).join("")} stroke={color} strokeWidth="2" strokeLinejoin="round" fill="none" />
                {evaluation.map((row, index) => (
                  <circle key={row.fromMetres} cx={centre(row)} cy={y(row[key])} r={index === active ? 5.5 : 4} fill={color} stroke="var(--color-page)" strokeWidth="2" />
                ))}
              </g>
            ))}
          </svg>
        )}
      </div>
    </Figure>
  );
}
