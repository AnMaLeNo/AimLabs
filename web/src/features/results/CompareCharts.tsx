import { type ReactNode, useState } from "react";

import type { AimHeight, AimResult, CrossingResult, CrossingSpeeds, SituationsResult } from "../../api/types";
import { Figure } from "../../charts/Figure";
import { LimitChart } from "../../charts/LimitChart";
import { linear, type Scale, ticks } from "../../charts/scale";
import { Sheet, SheetLegend } from "../../charts/Sheet";
import { acquisitionDomain, acquisitionRows, edgeOfSight, lostSentence, sortedTracking, summarizeAim } from "../../domain/aim";
import { CASE_TEXTS, DEFAULTS, HEIGHT_NAMES, HEIGHTS, limitsAt, playerName } from "../../domain/bench";
import { DOUBTFUL_MS } from "../../domain/behavior";
import { fixed, list, metres, ms, percent, plain, signed, withUnit } from "../../domain/format";
import { passDomain, type PassView } from "../../domain/passes";
import { sightOf } from "../../domain/plan";
import { axisShots, type CaseSummary, isPassing, missedText, seenDomain, sheetDomain, summarizeCases } from "../../domain/situations";
import { known } from "../../domain/stats";
import { cx } from "../../ui/classes";
import { Segmented } from "../../ui/Segmented";
import { Drawing, useSize } from "../../ui/Drawing";
import { type Contender, Letter } from "./ComparePage";
import { PassLegend, PassSheet } from "./CrossingView";

/** Un concurrent dont on connaît la sorte de résultat. */
type With<R> = Contender & { result: R };

/** Les mêmes dessins que sur la page d'un résultat, à la même échelle, l'un contre l'autre. */
export function CompareCharts({ contenders }: { contenders: readonly Contender[] }) {
  const pick = <R,>(kind: string) => contenders.flatMap((one) => (one.run.result.kind === kind ? [{ ...one, result: one.run.result as R }] : []));
  const crossing = pick<CrossingResult>("crossing");
  const situations = pick<SituationsResult>("situations");
  const aim = pick<AimResult>("aim");
  if (crossing.length === contenders.length) return <CompareCrossing contenders={crossing} />;
  if (situations.length === contenders.length) return <CompareSituations contenders={situations} />;
  if (aim.length === contenders.length) return <CompareAim contenders={aim} />;
  return null;
}

function Name({ contender: { letter, color, run } }: { contender: Contender }) {
  return (
    <span className="flex items-center gap-2">
      <Letter letter={letter} color={color} />
      <span className="truncate">{playerName(run.player)}</span>
    </span>
  );
}

/** Une colonne par concurrent ; sur un téléphone, l'un sous l'autre. */
const COLUMNS: Record<number, string> = { 2: "md:grid-cols-2", 3: "md:grid-cols-3", 4: "md:grid-cols-2 lg:grid-cols-4" };

// ------------------------------------------------------------------------------------------------ traversée

function CompareCrossing({ contenders }: { contenders: readonly With<CrossingResult>[] }) {
  const [text, setText] = useState<string | null>(null);
  const all = contenders.flatMap(({ result }) => result.series);
  const heights = HEIGHTS.filter((height) => all.some((one) => one.height === height));
  const [height, setHeight] = useState<AimHeight>(heights[0] ?? "chest");
  const distances = [...new Set(all.filter((one) => one.height === height).map(({ distance }) => distance))].sort((a, b) => a - b);
  const [wanted, setDistance] = useState<number | null>(null);
  const distance = distances.find((one) => one === wanted) ?? distances[Math.floor((distances.length - 1) / 2)] ?? 0;
  const [unit, setUnit] = useState<PassView["unit"]>("metres");
  const view: PassView = { aligned: true, unit };

  const limits = contenders.map(({ letter, color, result }) => ({
    key: letter,
    name: letter,
    color,
    points: limitsAt(result, height),
  }));
  /** Ceux qui n'ont rien réussi : ils n'ont pas de limite à montrer, et leur absence du graphique doit se dire. */
  const beaten = contenders.filter(({ run: { headline } }) => headline.unit === "metresPerSecond" && headline.value === 0).map(({ letter }) => letter);
  const sheets = contenders.map((one) => ({ ...one, series: one.result.series.find((candidate) => candidate.height === height && candidate.distance === distance) }));
  const domain = passDomain(sheets.map(({ series }) => series).filter(known), view);

  return (
    <>
      {heights.length > 1 && (
        <div className="mt-6">
          <Segmented label="Réticule sur" value={height} options={heights.map((value) => ({ value, label: `Réticule sur : ${HEIGHT_NAMES[value]}` }))} onChange={(value) => setHeight(value)} />
        </div>
      )}
      {limits.some(({ points }) => points.length > 0) && (
        <Figure
          className="mt-6"
          level={2}
          title="Vitesse limite selon la distance"
          note="En m/s. La barre contient la vraie valeur neuf fois sur dix."
          readout={text ?? (beaten.length > 0 ? `${list(beaten)} n’${beaten.length === 1 ? "a" : "ont"} réussi aucun passage : pas de limite à montrer.` : "Deux barres qui se chevauchent : l’écart entre ces points peut être dû au hasard.")}
          table={{
            columns: ["Distance", ...limits.map(({ name }) => name)],
            rows: distances.map((one) => [metres(one), ...limits.map(({ points }) => points.find((point) => point.distance === one)?.limit).map((limit) => (limit ? `${fixed(limit.value, 1)} (${fixed(limit.low, 1)} à ${fixed(limit.high, 1)})` : "–"))]),
          }}
        >
          <LimitChart series={limits} onRead={setText} />
        </Figure>
      )}
      <div className="mt-6 flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-lg">Fiche des passages</h2>
        <div className="flex flex-wrap gap-2">
          <Segmented label="Distance" value={String(distance)} options={distances.map((one) => ({ value: String(one), label: metres(one) }))} onChange={(value) => setDistance(Number(value))} />
          <Segmented
            label="Échelle des fiches"
            value={unit}
            options={[
              { value: "metres", label: "Où, en mètres" },
              { value: "milliseconds", label: "Quand, en ms" },
            ]}
            onChange={(value) => setUnit(value)}
          />
        </div>
      </div>
      <div className="mt-2">
        <PassLegend series={sheets.map(({ series }) => series).filter(known)} />
      </div>
      <div className={cx("mt-4 grid gap-x-7 gap-y-4", COLUMNS[contenders.length])}>
        {sheets.map((one) =>
          one.series ? (
            <PassSheet key={one.letter} title={<Name contender={one} />} series={one.series} speeds={speedsOf(one)} view={view} domain={domain} />
          ) : (
            <div key={one.letter}>
              <Name contender={one} />
              <p className="mt-1 text-sm text-ink-2">Pas de passage à {metres(distance)} dans ce résultat.</p>
            </div>
          ),
        )}
      </div>
    </>
  );
}

function speedsOf({ run: { bench } }: Contender): CrossingSpeeds {
  return bench.kind === "crossing" ? bench.speeds : DEFAULTS.crossing.speeds;
}

// ------------------------------------------------------------------------------------------------ situations

function CompareSituations({ contenders }: { contenders: readonly With<SituationsResult>[] }) {
  const summaries = contenders.map((one) => ({ ...one, cases: summarizeCases(one.result.trials) }));
  return (
    <>
      <CaseRows
        title="Quand la cible se montre"
        note={
          <>
            La première balle qui atteint la cible, comptée depuis l’instant où celle-ci devient visible. Sous {DOUBTFUL_MS} ms, zone teintée : plus vite qu’une personne.
            <span className="max-md:hidden"> Balles à côté : combien, et quand part la première, depuis l’arrivée du réticule ; négatif, trop tôt.</span>
          </>
        }
        contenders={summaries}
        passing={false}
      />
      <CaseRows
        title="Quand le réticule passe sur une cible déjà là"
        note="L’écart entre chaque balle et l’instant où le réticule croise l’axe du corps ; à droite, elle est en retard. En creux, une balle perdue."
        contenders={summaries}
        passing
      />
    </>
  );
}

function CaseRows({ title, note, contenders, passing }: { title: string; note: ReactNode; contenders: readonly (Contender & { cases: CaseSummary[] })[]; passing: boolean }) {
  const [ref, { width }] = useSize<HTMLDivElement>();
  const names = [...new Set(contenders.flatMap(({ cases }) => cases.map(({ name }) => name)))].filter((name) => isPassing(name) === passing);
  const all = contenders.flatMap(({ cases }) => cases).filter(({ name }) => isPassing(name) === passing);
  const domain = passing ? sheetDomain(all, true) : seenDomain(all);
  const x = linear(domain, [6, Math.max(7, width - 8)]);
  if (names.length === 0) return null;
  const GRID = "grid grid-cols-[13rem_1.6rem_minmax(0,1fr)_5rem_8.4rem_4rem] items-center gap-x-3 max-md:grid-cols-[1.6rem_minmax(0,1fr)_4.4rem_3rem]";
  return (
    <section className="mt-7">
      <h2 className="text-lg">{title}</h2>
      <p className="mb-2 max-w-[62rem] text-sm text-ink-2">{note}</p>
      <div className={cx(GRID, "border-b border-line-strong pb-0.5 text-xs text-ink-3")}>
        <span className="max-md:hidden" />
        <span />
        <div ref={ref}>
          {width > 0 && (
            <Drawing width={width} height={14} aria-hidden="true" className="tabular text-xs">
              {ticks(domain[0], domain[1], Math.min(6, width / 58)).map((at) => (
                <text key={at} x={x(at)} y="11" textAnchor={x(at) < 20 ? "start" : x(at) > width - 20 ? "end" : "middle"} className="fill-ink-3">
                  {plain(at)} ms
                </text>
              ))}
            </Drawing>
          )}
        </div>
        <span className="text-right">médiane</span>
        <span className="text-right max-md:hidden">balles à côté</span>
        <span className="text-right">réussis</span>
      </div>
      {names.map((name) => (
        <div key={name} className="border-b border-line py-1.5">
          <p className="font-[540] md:hidden">{CASE_TEXTS[name].name}</p>
          {contenders.map(({ letter, color, cases }, index) => {
            const own = cases.find((one) => one.name === name);
            const shots = own ? (passing ? axisShots(own) : own.seenToHit.map((at) => ({ at, hit: true }))) : [];
            const middle = own ? (passing ? own.medianError : own.medianSeen) : null;
            return (
              <div key={letter} className={cx(GRID, "tabular text-sm")}>
                <span className="truncate font-[540] max-md:hidden">{index === 0 && CASE_TEXTS[name].name}</span>
                <Letter letter={letter} color={color} />
                <Strip width={width} x={x} domain={domain} shots={shots} middle={middle} color={color} passing={passing} />
                <span className="text-right font-[580]">{middle === null ? "–" : passing ? withUnit(signed(middle, 1), "ms") : ms(middle)}</span>
                <span className={cx("text-right max-md:hidden", own && own.missed > 0 ? "text-ink" : "text-ink-3")}>{own ? (passing ? own.missed : missedText(own)) : "–"}</span>
                <span className={cx("text-right", own && own.successes < own.trials.length ? "text-ink" : "text-ink-3")}>{own ? `${own.successes}/${own.trials.length}` : "–"}</span>
              </div>
            );
          })}
        </div>
      ))}
    </section>
  );
}

interface StripProps {
  width: number;
  x: Scale;
  domain: readonly [number, number];
  /** `hit` faux ou nul : une balle perdue, en creux. */
  shots: readonly { at: number; hit: unknown }[];
  middle: number | null;
  color: string;
  passing: boolean;
}

function Strip({ width, x, domain, shots, middle, color, passing }: StripProps) {
  if (width === 0) return <span />;
  const inside = (value: number) => x(Math.min(domain[1], Math.max(domain[0], value)));
  return (
    <Drawing width={width} height={19} aria-hidden="true">
      {passing ? <path d={`M${x(0)} 0v19`} stroke="var(--color-horizon)" /> : <rect x={x(0)} width={x(DOUBTFUL_MS) - x(0)} height="19" fill="var(--color-kill-ink)" fillOpacity="0.09" />}
      <path d={`M${x(domain[0])} 9.5H${x(domain[1])}`} stroke="var(--color-line)" />
      {shots.map(({ at, hit }, index) =>
        hit ? (
          <circle key={index} cx={inside(at)} cy="9.5" r="3.8" fill={color} stroke="var(--color-page)" strokeWidth="1" />
        ) : (
          <circle key={index} cx={inside(at)} cy="9.5" r="3.2" fill="var(--color-page)" stroke={color} strokeWidth="1.5" />
        ),
      )}
      {middle !== null && <path d={`M${inside(middle)} 1.5v16`} stroke="var(--color-ink)" strokeWidth="2" />}
    </Drawing>
  );
}

// ------------------------------------------------------------------------------------------------ visée

function CompareAim({ contenders }: { contenders: readonly With<AimResult>[] }) {
  const domain = acquisitionDomain(contenders.map(({ result }) => result));
  const speeds = sortedTracking(contenders[0]?.result.tracking ?? []);
  return (
    <>
      <section className="mt-7">
        <h2 className="mb-2 text-lg">Rejoindre la cible</h2>
        <SheetLegend items={["reach", "hit", "head", ...(contenders.some(({ run }) => run.conditions.region) ? ["limit" as const] : [])]} names={{ limit: "bord de ce que le bot regardait" }} />
        <div className={cx("mt-4 grid gap-x-7 gap-y-4", COLUMNS[contenders.length])}>
          {contenders.map((one) => (
            <AcquisitionSheet key={one.letter} contender={one} domain={domain} />
          ))}
        </div>
      </section>
      {speeds.length > 0 && (
        <section className="mt-6">
          <h2 className="mb-2 text-lg">Rester dessus</h2>
          <table className="tabular w-full max-w-[52rem] text-sm">
            <thead>
              <tr className="border-b border-line-strong text-ink-2">
                <th scope="col" className="py-1 text-left font-[520]">
                  Cible
                </th>
                {contenders.map(({ letter, color }) => (
                  <th key={letter} scope="col" className="py-1 pl-4 text-right font-[520]">
                    <Letter letter={letter} color={color} />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {speeds.map(({ speed, distance }) => {
                const shares = contenders.map(({ result }) => result.tracking.find((one) => one.speed === speed && one.distance === distance));
                const best = Math.max(...shares.map((share) => share?.onTarget ?? 0));
                return (
                  <tr key={`${speed}-${distance}`} className="border-b border-line">
                    <th scope="row" className="py-1.5 text-left font-[440]">
                      {withUnit(plain(speed), "m/s")}, à {metres(distance)}
                    </th>
                    {shares.map((share, index) => (
                      <td key={index} className={cx("pl-4 text-right", share?.onTarget === best ? "font-[640] text-ink" : "text-ink-2")}>
                        {share ? percent(share.onTarget) : "–"}
                        {share && <span className="ml-2 font-[440] text-ink-3">{fixed(share.meanError, 2)}°</span>}
                      </td>
                    ))}
                  </tr>
                );
              })}
            </tbody>
          </table>
          <p className="mt-1.5 text-xs text-ink-3">Part du temps où le réticule est sur la cible, puis son écart moyen à l’axe du corps.</p>
        </section>
      )}
    </>
  );
}

function AcquisitionSheet({ contender, domain }: { contender: With<AimResult>; domain: [number, number] }) {
  const [story, setStory] = useState<string | null>(null);
  const { letter, result, run } = contender;
  const sight = sightOf(run.conditions);
  const summary = summarizeAim(result, sight);
  const { reach, hit, denied } = summary;
  const edge = edgeOfSight(result.acquisitions, sight);
  const facts = [
    ...(denied === null ? [] : [`${percent(denied)} du temps retiré`]),
    reach === null ? "jamais rejointe" : `réticule dessus en ${ms(reach)}`,
    hit === null ? "jamais touchée" : `touchée en ${ms(hit)}`,
  ];
  return (
    <Figure title={<Name contender={contender} />} note={`${facts.join(", ")}. ${lostSentence(summary, sight)}`} readout={story ?? ""}>
      <Sheet
        label={`Apparitions de ${letter}`}
        rows={acquisitionRows(result.acquisitions, sight)}
        limit={edge === undefined ? undefined : { at: edge, low: edge, high: edge }}
        domain={domain}
        marks={ticks(domain[0], domain[1], 4).map((at) => ({ at, text: at === 0 ? "apparaît" : `${plain(at)} ms` }))}
        heads={["où", "touchée à"]}
        labelWidth={72}
        onRead={setStory}
      />
    </Figure>
  );
}

