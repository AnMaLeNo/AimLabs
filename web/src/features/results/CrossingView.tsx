import { type ReactNode, useState } from "react";

import type { Config } from "../../domain/bench";
import type { CrossingResult, CrossingSeries, CrossingSpeeds } from "../../api/types";
import { Figure } from "../../charts/Figure";
import { LimitChart, type LimitSeries } from "../../charts/LimitChart";
import { niceStep, ticks } from "../../charts/scale";
import { Sheet, SheetLegend } from "../../charts/Sheet";
import { HEIGHT_NAMES, limitsAt, limitText } from "../../domain/bench";
import { fixed, list, metres, percent, plain, plural, withUnit } from "../../domain/format";
import { passDomain, passRows, type PassView, rankOfSpeed } from "../../domain/passes";
import type { SheetRow } from "../../domain/sheet";
import { Meter } from "../../ui/Meter";
import { Segmented } from "../../ui/Segmented";
import { RUN_COLORS } from "./colors";

export function CrossingView({ result, bench }: { result: CrossingResult; bench: Config<"crossing"> }) {
  return (
    <>
      {bench.speeds.kind === "limit" ? <Limits result={result} speeds={bench.speeds} /> : <Shares result={result} speed={bench.speeds.speed} />}
      <PassSheets series={result.series} speeds={bench.speeds} />
    </>
  );
}

/** Une ligne par hauteur du réticule : leurs points se relient d'une distance à l'autre. */
function limitSeries(result: CrossingResult): LimitSeries[] {
  const heights = [...new Set(result.series.map(({ height }) => height))];
  return heights.map((height, index) => ({
    key: height,
    name: HEIGHT_NAMES[height],
    color: heights.length === 1 ? "var(--color-horizon)" : (RUN_COLORS[index] ?? "var(--color-ink-3)"),
    points: limitsAt(result, height),
  }));
}

function Limits({ result, speeds }: { result: CrossingResult; speeds: CrossingSpeeds }) {
  const [text, setText] = useState<string | null>(null);
  const series = limitSeries(result).filter(({ points }) => points.length > 0);
  if (series.length === 0) return <p className="text-sm text-ink-2">Aucun passage n’a réussi, même au plus lent : il n’y a pas de vitesse limite à montrer.</p>;
  const beaten = result.series.filter(({ limit }) => limit === null).map(({ distance, height }) => `${metres(distance)}${series.length > 1 ? ` (${HEIGHT_NAMES[height]})` : ""}`);
  return (
    <Figure
      level={2}
      title="Vitesse limite selon la distance"
      note="La vitesse à laquelle un passage sur deux réussit, en m/s. La barre contient la vraie valeur neuf fois sur dix."
      readout={text ?? (beaten.length > 0 ? `Aucun passage réussi à ${list(beaten)} : pas de limite là.` : "Pointe une distance pour lire son intervalle.")}
      table={{
        columns: ["Réticule sur", "Distance", "Limite", "Au moins", "Au plus"],
        rows: series.flatMap(({ name, points }) => points.map(({ distance, limit }) => [name, metres(distance), limitText(limit, speeds), fixed(limit.low, 1), fixed(limit.high, 1)])),
      }}
    >
      <LimitChart series={series} onRead={setText} />
    </Figure>
  );
}

function Shares({ result, speed }: { result: CrossingResult; speed: number }) {
  return (
    <Figure level={2} title={`Passages réussis à ${withUnit(plain(speed), "m/s")}`}>
      <ul className="space-y-1.5">
        {result.series.map(({ height, distance, passes }) => {
          const done = passes.filter(({ success }) => success).length;
          return (
            <li key={`${height}-${distance}`} className="tabular grid grid-cols-[9rem_minmax(0,1fr)_7rem] items-center gap-3">
              <span>
                {metres(distance)}, {HEIGHT_NAMES[height]}
              </span>
              <Meter share={done / Math.max(1, passes.length)} />
              <span className="text-right">
                <strong className="font-[620]">{percent(done / Math.max(1, passes.length))}</strong> <span className="text-ink-2">({done} sur {passes.length})</span>
              </span>
            </li>
          );
        })}
      </ul>
    </Figure>
  );
}

/** Les fiches des passages : une par distance et par hauteur, toutes dans le même cadre. */
function PassSheets({ series, speeds }: { series: readonly CrossingSeries[]; speeds: CrossingSpeeds }) {
  const [view, setView] = useState<PassView>({ aligned: true, unit: "metres" });
  const domain = passDomain(series, view);
  return (
    <section aria-label="Fiche des passages" className="mt-6">
      <div className="mb-3 flex flex-wrap items-end justify-between gap-x-6 gap-y-2">
        <div>
          <h2 className="text-lg">Fiche des passages</h2>
          <p className="text-sm text-ink-2">Une ligne par passage, du plus lent au plus rapide. Le réticule ne bouge pas, c’est la cible qui le traverse.</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Segmented
            label="Échelle des fiches"
            value={view.unit}
            options={[
              { value: "metres", label: "Où, en mètres" },
              { value: "milliseconds", label: "Quand, en ms" },
            ]}
            onChange={(unit) => setView({ aligned: unit === "milliseconds" || view.aligned, unit })}
          />
          <Segmented
            label="Sens des passages"
            value={view.aligned ? "aligned" : "seen"}
            disabled={view.unit === "milliseconds"}
            options={[
              { value: "aligned", label: "Même sens" },
              { value: "seen", label: "Comme vu en jeu" },
            ]}
            onChange={(side) => setView({ ...view, aligned: side === "aligned" })}
          />
        </div>
      </div>
      <PassLegend series={series} />
      <div className="mt-4 grid gap-x-8 gap-y-3 md:grid-cols-2">
        {series.map((one) => (
          <PassSheet key={`${one.height}-${one.distance}`} series={one} speeds={speeds} view={view} domain={domain} />
        ))}
      </div>
    </section>
  );
}

/** La légende ne parle que de ce qui se voit : tous les bots ne signalent pas, et une épreuve de vue se passe d'arme. */
export function PassLegend({ series }: { series: readonly CrossingSeries[] }) {
  const rows = series.flatMap((one) => passRows(one, { aligned: true, unit: "metres" }));
  const some = (test: (row: SheetRow) => boolean) => rows.some(test);
  const near = some(({ beside }) => beside.some(({ wrong }) => !wrong));
  const wrong = some(({ beside }) => beside.some((span) => span.wrong));
  const shots = some(({ marks }) => marks.length > 0);
  return (
    <SheetLegend
      items={[
        "body",
        ...(near || wrong || some(({ seen }) => seen.length > 0) ? (["seen"] as const) : []),
        ...(near ? (["near"] as const) : []),
        ...(wrong ? (["wrong"] as const) : []),
        ...(shots ? (["hit", "head", "missed"] as const) : []),
        ...(series.some(({ limit }) => limit) ? (["limit"] as const) : []),
      ]}
    />
  );
}

export function PassSheet({ series, speeds, view, domain, title }: { series: CrossingSeries; speeds: CrossingSpeeds; view: PassView; domain: [number, number]; title?: ReactNode }) {
  const [story, setStory] = useState<string | null>(null);
  const rows = passRows(series, view);
  const played = series.passes.map(({ speed }) => speed).sort((a, b) => a - b);
  const done = series.passes.filter(({ success }) => success).length;
  const step = niceStep(domain[1] - domain[0], 6);
  const marks = ticks(domain[0], domain[1], (domain[1] - domain[0]) / step).map((at) => ({ at, text: markText(at, view) }));
  const { limit } = series;
  return (
    <Figure
      title={title ?? `${metres(series.distance)}, ${HEIGHT_NAMES[series.height]}`}
      note={limit ? `Limite ${limitText(limit, speeds)}, ${plural(done, "réussi")} sur ${series.passes.length}` : `${plural(done, "réussi")} sur ${series.passes.length}`}
      readout={story ?? ""}
      table={{
        columns: ["Vitesse (m/s)", "Sens", "Résultat", "Signalée après", "À raison", "À tort", "Balle à", "Touche"],
        rows: series.passes.map(({ speed, rightwards, success, firstMarkMs, rightMarks, wrongMarks, shots }) => [
          fixed(speed, 1),
          rightwards ? "droite" : "gauche",
          success ? "réussi" : "raté",
          firstMarkMs === null ? "" : `${fixed(firstMarkMs, 1)} ms`,
          plain(rightMarks, 0),
          plain(wrongMarks, 0),
          shots.map(({ delayMs }) => (delayMs === null ? "?" : `${fixed(delayMs, 1)} ms`)).join(", "),
          shots.map(({ hit }) => (hit === null ? "rien" : { body: "corps", head: "tête", arm: "bras" }[hit])).join(", "),
        ]),
      }}
    >
      <Sheet
        label={`Passages à ${metres(series.distance)}`}
        rows={rows}
        domain={domain}
        marks={marks}
        heads={["m/s", series.passes.some(({ shots }) => shots.length > 0) ? "balle à" : "signalée à"]}
        reticle={view.unit === "metres"}
        limit={limit ? { at: rankOfSpeed(played, limit.value), low: rankOfSpeed(played, limit.low), high: rankOfSpeed(played, limit.high) } : undefined}
        onRead={setStory}
      />
    </Figure>
  );
}

function markText(at: number, { unit }: PassView): string {
  if (unit === "milliseconds") return at === 0 ? "son arrivée" : `${plain(at)} ms`;
  return at === 0 ? "réticule" : `${plain(at)} m`;
}
