import { useState } from "react";

import type { SituationsResult } from "../../api/types";
import { Figure, type Table } from "../../charts/Figure";
import { linear, ticks } from "../../charts/scale";
import { Sheet, SheetLegend } from "../../charts/Sheet";
import { CASE_TEXTS } from "../../domain/bench";
import { DOUBTFUL_MS, IMPOSSIBLE_MS } from "../../domain/behavior";
import { fixed, ms, plain, plural, signed, withUnit } from "../../domain/format";
import { caseRows, type CaseSummary, isPassing, lostText, missedText, seenDomain, sheetDomain, summarizeCases } from "../../domain/situations";
import { cx } from "../../ui/classes";
import { Drawing, useSize } from "../../ui/Drawing";

export function SituationsView({ result }: { result: SituationsResult }) {
  const cases = summarizeCases(result.trials);
  const showing = cases.filter(({ name }) => !isPassing(name));
  const passing = cases.filter(({ name }) => isPassing(name));
  return (
    <div className="space-y-8">
      {showing.length > 0 && (
        <section aria-labelledby="showing">
          <h2 id="showing" className="text-lg">
            Quand la cible se montre
          </h2>
          <p className="mb-3 max-w-[62rem] text-sm text-ink-2">
            Un essai est réussi quand la première balle touche. Chaque point est la première balle qui atteint la cible, comptée depuis l’instant où celle-ci devient visible : une personne ne réagit jamais en moins de {IMPOSSIBLE_MS} ms, et rarement en moins de {DOUBTFUL_MS}.
          </p>
          <DelayTable cases={showing} />
          <h3 className="text-base">Autour de l’arrivée du réticule</h3>
          <p className="mb-3 max-w-[62rem] text-sm text-ink-2">
            Zéro est l’instant où le réticule arrive sur la cible ; le filet part du moment où elle devient visible. À gauche de zéro, une balle est partie trop tôt.
          </p>
          <SheetLegend items={["reach", "hit", "head", "missed"]} />
          <Sheets cases={showing} passing={false} />
        </section>
      )}
      {passing.length > 0 && (
        <section aria-labelledby="passing">
          <h2 id="passing" className="text-lg">
            Quand le réticule passe sur une cible déjà là
          </h2>
          <p className="mb-3 max-w-[62rem] text-sm text-ink-2">
            Zéro est l’instant où le réticule croise l’axe du corps. En gris, le temps qu’il met à traverser le torse : une balle qui en sort est à côté.
          </p>
          <SheetLegend items={["body", "hit", "missed"]} names={{ body: "le réticule est sur le torse" }} />
          <Sheets cases={passing} passing />
        </section>
      )}
    </div>
  );
}

function Sheets({ cases, passing }: { cases: readonly CaseSummary[]; passing: boolean }) {
  const domain = sheetDomain(cases, passing);
  return (
    <div className="mt-4 grid gap-x-8 gap-y-4 md:grid-cols-2 lg:grid-cols-3">
      {cases.map((summary) => (
        <CaseSheet key={summary.name} summary={summary} domain={domain} passing={passing} />
      ))}
    </div>
  );
}

function CaseSheet({ summary, domain, passing }: { summary: CaseSummary; domain: [number, number]; passing: boolean }) {
  const [story, setStory] = useState<string | null>(null);
  const { name, successes, trials, medianError, lost } = summary;
  const marks = ticks(domain[0], domain[1], 4).map((at) => ({ at, text: at === 0 ? (passing ? "axe" : "arrivée") : `${plain(at)} ms` }));
  const shots = passing ? (medianError === null ? [] : [`balles à ${withUnit(signed(medianError, 1), "ms")} de l’axe`]) : lostText(lost);
  const note = [`${plural(successes, "réussi")} sur ${trials.length}`, ...shots];
  return (
    <Figure title={CASE_TEXTS[name].name} note={note.join(", ")} readout={story ?? CASE_TEXTS[name].help} table={caseTable(summary, passing)}>
      <Sheet label={CASE_TEXTS[name].name} rows={caseRows(summary)} domain={domain} marks={marks} heads={passing ? ["vue", "écart"] : ["essai", "1re balle"]} labelWidth={passing ? 92 : 76} noteWidth={58} onRead={setStory} />
    </Figure>
  );
}

const SINCE = { onTarget: "", seen: " (son apparition)", signal: " (le signal)" };

/** Les mêmes essais en chiffres, dans l'ordre où ils ont été joués. Une balle perdue compte depuis l'arrivée du réticule, sauf mention. */
function caseTable({ trials }: CaseSummary, passing: boolean): Table {
  const delay = (value: number | null | undefined) => (value == null ? "–" : withUnit(signed(value, 1), "ms"));
  return {
    columns: ["Essai", passing ? "Écart à l’axe" : "Vue, puis touchée", "Dessus, puis touchée", "Perdues"],
    rows: trials.map(({ success, seenToHitMs, onToHitMs, missedMs: { since, at }, crossing }, index) => [
      `${index + 1}, ${success ? "réussi" : "raté"}`,
      delay(passing ? crossing?.shotErrorMs : seenToHitMs),
      delay(onToHitMs),
      at.length === 0 ? "–" : at.map(delay).join(", ") + SINCE[since],
    ]),
  };
}

/** Les délais de toutes les situations sur le même axe, et les comptes à côté : le dessin et son tableau ne font qu'un. */
function DelayTable({ cases }: { cases: readonly CaseSummary[] }) {
  const domain = seenDomain(cases);
  const [ref, { width }] = useSize<HTMLTableCellElement>();
  const x = linear(domain, [6, Math.max(7, width - 18)]);
  return (
    <div className="mb-5 overflow-x-auto">
      <table className="tabular w-full min-w-[46rem] text-sm">
        <thead>
          <tr className="border-b border-line-strong align-bottom text-ink-2">
            <th scope="col" className="w-[14rem] py-1 text-left font-[520]">
              Situation
            </th>
            <th ref={ref} scope="col" className="pb-0 text-left font-[520]">
              <span className="sr-only">Délai de chaque balle</span>
              {width > 0 && (
                <Drawing width={width} height={18} aria-hidden="true" className="text-xs">
                  {ticks(domain[0], domain[1], Math.min(5, width / 48)).map((at) => (
                    <text key={at} x={x(at)} y="11" textAnchor={at === 0 ? "start" : "middle"} className="fill-ink-3">
                      {at === 0 ? "0 ms" : plain(at)}
                    </text>
                  ))}
                </Drawing>
              )}
            </th>
            <Head>Du premier coup</Head>
            <Head>Vue, puis touchée</Head>
            <Head>Réticule dessus, puis touchée</Head>
            <Head wide>Balles à côté</Head>
            <Head>Mauvaise cible</Head>
          </tr>
        </thead>
        <tbody>
          {cases.map(({ name, trials, successes, seenToHit, medianSeen, medianOn, missed, lost, wrongTarget }) => (
            <tr key={name} className="border-b border-line">
              <th scope="row" className="py-1 pr-3 text-left font-[540]">
                {CASE_TEXTS[name].name}
              </th>
              <td>
                {width > 0 && (
                  <Drawing width={width} height={22} role="img" aria-label={`Délais : ${seenToHit.map((delay) => ms(delay)).join(", ")}`}>
                    <rect x={x(0)} y="0" width={x(IMPOSSIBLE_MS) - x(0)} height="22" fill="var(--color-kill-ink)" fillOpacity="0.13" />
                    <rect x={x(IMPOSSIBLE_MS)} y="0" width={x(DOUBTFUL_MS) - x(IMPOSSIBLE_MS)} height="22" fill="var(--color-kill-ink)" fillOpacity="0.06" />
                    <path d={`M${x(0)} 11.5H${x(domain[1])}`} stroke="var(--color-line)" />
                    {seenToHit.map((delay, index) => (
                      <circle key={index} cx={x(Math.min(domain[1], delay))} cy="11.5" r="4" fill="var(--color-tracer)" fillOpacity="0.8" stroke="var(--color-page)" strokeWidth="1" />
                    ))}
                    {medianSeen !== null && <path d={`M${x(medianSeen)} 2v19`} stroke="var(--color-ink)" strokeWidth="2" />}
                  </Drawing>
                )}
              </td>
              <Cell strong={successes < trials.length}>
                {successes}/{trials.length}
              </Cell>
              <Cell>{medianSeen === null ? "–" : ms(medianSeen)}</Cell>
              <Cell>{medianOn === null ? "–" : ms(medianOn)}</Cell>
              <Cell strong={missed > 0}>{missedText({ missed, lost })}</Cell>
              <Cell strong={wrongTarget > 0}>{wrongTarget}</Cell>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="mt-1.5 text-xs text-ink-3">
        Trait blanc : la médiane, reprise dans les colonnes. Zone teintée : sous {fixed(DOUBTFUL_MS, 0)} ms, plus vite qu’une personne. Balles à côté : combien, et quand part la première, depuis l’arrivée du réticule.
      </p>
    </div>
  );
}

function Head({ children, wide = false }: { children: string; wide?: boolean }) {
  return (
    <th scope="col" className={cx("py-1 pl-3 text-right leading-tight font-[520]", wide ? "w-[9rem]" : "w-[6.2rem]")}>
      {children}
    </th>
  );
}

/** Ce qui a échoué se lit en premier : le reste est en retrait. */
function Cell({ children, strong = true }: { children: React.ReactNode; strong?: boolean }) {
  return <td className={cx("pl-3 text-right", strong ? "text-ink" : "text-ink-3")}>{children}</td>;
}
