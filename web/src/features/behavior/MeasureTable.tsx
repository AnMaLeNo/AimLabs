import type { Measure } from "../../api/types";
import { linear } from "../../charts/scale";
import { MEASURES, measureText, oddness } from "../../domain/behavior";
import { signed } from "../../domain/format";
import { cx } from "../../ui/classes";
import { Drawing, useSize } from "../../ui/Drawing";

/** Au-delà, ce n'est plus une question de degré : la pointe dit seulement que c'est plus loin. */
const REACH = 6;

/** Les mesures comme un bilan : chacune à sa place par rapport à ce que donnent des personnes. */
export function MeasureTable({ measures }: { measures: readonly Measure[] }) {
  const [ref, { width }] = useSize<HTMLTableCellElement>();
  const x = linear([-REACH, REACH], [8, Math.max(9, width - 8)]);
  return (
    <div className="overflow-x-auto">
      <table className="tabular w-full min-w-[34rem] text-sm">
        <thead>
          <tr className="border-b border-line-strong align-bottom text-ink-2">
            <th scope="col" className="w-[15.5rem] py-1 text-left font-[520]">
              Mesure
            </th>
            <th scope="col" className="w-[5rem] py-1 text-right font-[520]">
              Ici
            </th>
            <th ref={ref} scope="col" className="px-3 pb-0 font-[520]">
              <span className="sr-only">Écart à la référence, en dispersions</span>
              {width > 0 && (
                <Drawing width={width - 24} height={17} aria-hidden="true" className="text-xs">
                  <text x="0" y="12" className="fill-ink-3">
                    en dessous
                  </text>
                  <text x={x(0) - 12} y="12" textAnchor="middle" className="fill-ink-2">
                    des personnes
                  </text>
                  <text x={width - 24} y="12" textAnchor="end" className="fill-ink-3">
                    au-dessus
                  </text>
                </Drawing>
              )}
            </th>
            <th scope="col" className="w-[8rem] py-1 text-right font-[520]">
              Des personnes
            </th>
          </tr>
        </thead>
        <tbody>
          {measures.map((measure) => {
            const { id, value, reference, deviation } = measure;
            const { name, help } = MEASURES[id];
            const odd = oddness(measure);
            return (
              <tr key={id} className="border-b border-line">
                <th scope="row" className="py-1.5 pr-3 text-left font-[540]">
                  {name}
                  <span className="block text-xs font-[420] text-ink-3">{help}</span>
                </th>
                <td className={cx("text-right text-base", value === null ? "text-ink-3" : "font-[620]")}>{value === null ? "–" : measureText(id, value)}</td>
                <td className="px-3">
                  {width > 0 && (
                    <Drawing width={width - 24} height={26} role="img" aria-label={deviation === null ? "Pas de comparaison" : `${signed(deviation, 1)} dispersions`}>
                      <g transform="translate(-12 0)">
                        <path d={`M${x(-REACH)} 13.5H${x(REACH)}`} stroke="var(--color-line)" />
                        {reference && <rect x={x(-1)} y="6" width={x(1) - x(-1)} height="15" fill="#4a515b" />}
                        {reference && <path d={`M${x(0)} 4v19`} stroke="var(--color-ink-2)" />}
                        {deviation !== null && <Position x={x} deviation={deviation} foreign={odd === "foreign"} />}
                      </g>
                    </Drawing>
                  )}
                </td>
                <td className="text-right text-ink-2">
                  {reference ? (
                    <>
                      {measureText(id, reference.median)} <span className="text-ink-3">± {bare(measureText(id, reference.spread))}</span>
                    </>
                  ) : (
                    "–"
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <p className="mt-1.5 text-xs text-ink-3">
        Bande grise : ce que donnent, à peu près, deux groupes d’appuis sur trois de la référence. En rouge : trois fois plus loin, ou davantage.
      </p>
    </div>
  );
}

/** L'unité est déjà dite par la médiane. */
function bare(text: string): string {
  return text.replace(/^[±×]\s*/, "").replace(/\s*(ms|%)$/, "");
}

function Position({ x, deviation, foreign }: { x: (value: number) => number; deviation: number; foreign: boolean }) {
  const color = foreign ? "var(--color-kill-ink)" : "var(--color-ink)";
  if (Math.abs(deviation) <= REACH) return <circle cx={x(deviation)} cy="13.5" r="5" fill={color} stroke="var(--color-page)" strokeWidth="2" />;
  const side = Math.sign(deviation);
  return <path d={`M${x(side * REACH) + side * 4} 13.5l${-side * 9} -5.5v11z`} fill={color} />;
}
