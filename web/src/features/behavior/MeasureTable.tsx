import type { Measure } from "../../api/types";
import { MEASURES, measureText, oddness } from "../../domain/behavior";
import { signed } from "../../domain/format";
import { cx } from "../../ui/classes";

/** Au-delà, ce n'est plus une question de degré : la pointe dit seulement que c'est plus loin. */
const REACH = 6;

const place = (deviation: number) => `${((deviation + REACH) / (2 * REACH)) * 100}%`;

/** Les mesures comme un bilan : chacune à sa place par rapport à ce que donnent des personnes. */
export function MeasureTable({ measures }: { measures: readonly Measure[] }) {
  return (
    <>
      <table className="tabular w-full text-sm max-sm:block">
        <thead className="max-sm:sr-only">
          <tr className="border-b border-line-strong align-bottom text-ink-2">
            <th scope="col" className="w-[17rem] py-1 text-left font-[520]">
              Mesure
            </th>
            <th scope="col" className="w-[5rem] py-1 text-right font-[520]">
              Ici
            </th>
            <th scope="col" className="px-4 py-1 font-[520]">
              <span className="sr-only">Écart à la référence</span>
              <span aria-hidden="true" className="flex justify-between text-xs text-ink-3">
                <span>en dessous</span>
                <span className="text-ink-2">des personnes</span>
                <span>au-dessus</span>
              </span>
            </th>
            <th scope="col" className="w-[8rem] py-1 text-right font-[520]">
              Des personnes
            </th>
          </tr>
        </thead>
        <tbody className="max-sm:block">
          {measures.map((measure) => (
            <Row key={measure.id} measure={measure} />
          ))}
        </tbody>
      </table>
      <p className="mt-1.5 text-xs text-ink-3">Bande grise : ce que donnent, à peu près, deux groupes d’appuis sur trois de la référence. En rouge : trois fois plus loin, ou davantage.</p>
    </>
  );
}

/** Une ligne de tableau ; sur un téléphone, le nom et la valeur, puis la position dessous sur toute la largeur. */
function Row({ measure }: { measure: Measure }) {
  const { id, value, reference, deviation } = measure;
  const { name, help } = MEASURES[id];
  return (
    <tr className="border-b border-line max-sm:grid max-sm:grid-cols-[minmax(0,1fr)_auto] max-sm:py-2">
      <th scope="row" className="py-1.5 pr-3 text-left font-[540] max-sm:py-0">
        {name}
        <span className="block text-xs font-[420] text-ink-3">{help}</span>
      </th>
      <td className={cx("text-right text-base", value === null ? "text-ink-3" : "font-[620]")}>{value === null ? "–" : measureText(id, value)}</td>
      <td className="px-4 max-sm:order-last max-sm:col-span-2 max-sm:px-0 max-sm:pt-1">
        <div role="img" aria-label={deviation === null ? "Pas de comparaison" : `${signed(deviation, 1)} dispersions`} className="relative h-6">
          <span className="absolute inset-x-0 top-1/2 h-px bg-line" />
          {reference && <span className="absolute inset-y-1 bg-[#4a515b]" style={{ left: place(-1), right: place(-1) }} />}
          {reference && <span className="absolute inset-y-0.5 left-1/2 w-px bg-ink-2" />}
          {deviation !== null && <Position deviation={deviation} foreign={oddness(measure) === "foreign"} />}
        </div>
      </td>
      <td className="text-right text-ink-2 max-sm:col-span-2 max-sm:text-left max-sm:text-xs">
        {reference ? (
          <>
            <span className="sm:hidden">Des personnes : </span>
            {measureText(id, reference.median)} <span className="text-ink-3">± {bare(measureText(id, reference.spread))}</span>
          </>
        ) : (
          <span className="max-sm:hidden">–</span>
        )}
      </td>
    </tr>
  );
}

/** L'unité est déjà dite par la médiane. */
function bare(text: string): string {
  return text.replace(/^[±×]\s*/, "").replace(/\s*(ms|%)$/, "");
}

function Position({ deviation, foreign }: { deviation: number; foreign: boolean }) {
  const color = foreign ? "text-kill-ink" : "text-ink";
  if (Math.abs(deviation) <= REACH)
    return <span className={cx("absolute top-1/2 size-3 -translate-1/2 rounded-full border-2 border-page bg-current", color)} style={{ left: place(deviation) }} />;
  return (
    <svg viewBox="0 0 10 12" aria-hidden="true" className={cx("absolute top-1/2 h-3 -translate-y-1/2", color, deviation > 0 ? "right-0" : "left-0 rotate-180")}>
      <path d="M0 0l10 6-10 6z" fill="currentColor" />
    </svg>
  );
}
