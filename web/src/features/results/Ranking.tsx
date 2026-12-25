import { Link } from "react-router";

import type { RunSummary } from "../../api/types";
import { niceTop } from "../../charts/scale";
import { BENCH_TEXTS, describeBench, headlineText, playerName } from "../../domain/bench";
import { plural, when } from "../../domain/format";
import { type BenchGroup, comparePath, MOST_COMPARED, rankRuns, remarksOf, type Standing } from "../../domain/ranking";
import { buttonClass } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { useBenchNames } from "./facts";

export function Ranking({ runs }: { runs: readonly RunSummary[] }) {
  return (
    <div className="space-y-7">
      {rankRuns(runs).map((group) => (
        <Group key={group.key} group={group} />
      ))}
    </div>
  );
}

function Group({ group }: { group: BenchGroup }) {
  const names = useBenchNames();
  const { bench, standings, aside } = group;
  const leaders = standings.slice(0, MOST_COMPARED).map(({ best }) => best.id);
  return (
    <section>
      <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 border-b border-line-strong pb-1.5">
        <h2 className="min-w-0 text-base">
          {BENCH_TEXTS[bench.kind].name}
          <span className="ml-2 text-sm font-[420] text-ink-2">{describeBench(bench, names)}</span>
        </h2>
        <div className="flex gap-1.5">
          {leaders.length > 1 && (
            <Link className={buttonClass("quiet", true)} to={comparePath(leaders)}>
              Comparer les {leaders.length} premiers
            </Link>
          )}
          <Link className={buttonClass("quiet", true)} to="/epreuves" state={{ bench }}>
            Passer cette épreuve
          </Link>
        </div>
      </div>
      <Standings group={group} />
      {aside.length > 0 && (
        <p className="mt-1.5 text-sm text-ink-3">
          À part, hors classement :{" "}
          {aside.map((run, index) => (
            <span key={run.id}>
              {index > 0 && ", "}
              <Link to={`/resultats/${run.id}`} className="underline decoration-line-strong underline-offset-2 hover:text-ink">
                {playerName(run.player)}, {headlineText(run.headline)}
              </Link>{" "}
              ({remarksOf(run).join(", ")})
            </span>
          ))}
        </p>
      )}
    </section>
  );
}

/**
 * Le classement d'une épreuve : une ligne par bot, version, réglages et machine, un point par résultat, tous sur la même
 * échelle. Le rang vient de la médiane : passer l'épreuve dix fois ne fait pas monter.
 */
function Standings({ group }: { group: BenchGroup }) {
  const { standings, ceiling } = group;
  const all = [...standings, ...(ceiling ? [ceiling] : [])].flatMap(({ runs }) => runs.map(({ headline }) => headline));
  const unit = all[0]?.unit;
  const top = unit === "share" ? 1 : niceTop(Math.max(1, ...all.map(({ value }) => value)));
  const place = (value: number) => `${(value / top) * 100}%`;
  if (standings.length === 0 && !ceiling) return <p className="py-2 text-sm text-ink-2">Aucun résultat complet : rien à classer.</p>;
  return (
    <ol>
      {[...standings, ...(ceiling ? [ceiling] : [])].map((standing) => (
        <Row key={standing.key} standing={standing} place={place} />
      ))}
    </ol>
  );
}

/** Toute la ligne ouvre le dernier résultat, dont le point grossit ; un autre point ouvre le sien. */
function Row({ standing: { player, runs, latest, median, traits }, place }: { standing: Standing; place(value: number): string }) {
  const oracle = player.kind === "oracle";
  return (
    <li className="group/row relative grid grid-cols-[16rem_minmax(0,1fr)_5.5rem_5.5rem] items-center gap-x-4 border-b border-line py-0.5 hover:bg-press max-md:grid-cols-[minmax(0,1fr)_auto] max-md:gap-y-0 max-md:py-1.5">
      <p className={cx("min-w-0", oracle ? "text-ink-2" : "font-[560]")}>
        <Link to={`/resultats/${latest.id}`} title={`${runs.length > 1 ? "Son dernier résultat" : "Le résultat"}, ${when(latest.startedAt)}`} className="after:absolute after:inset-0">
          <span className="block truncate">
            {playerName(player)}
            {player.kind === "bot" && <span className="font-[440] text-ink-2"> {player.version}</span>}
          </span>
          {traits.length > 0 && <span className="line-clamp-3 pb-0.5 text-xs font-[440] text-ink-2">{traits.join(", ")}</span>}
        </Link>
      </p>
      <div className="relative mx-2 h-[1.75rem] max-md:order-3 max-md:col-span-2">
        <span aria-hidden="true" className="absolute inset-x-0 top-1/2 h-px bg-line" />
        <span aria-hidden="true" className="absolute top-1/2 h-[1.1rem] w-0.5 -translate-1/2 bg-ink" style={{ left: place(median) }} />
        {runs.map((run) => (
          <Link
            key={run.id}
            data-run
            to={`/resultats/${run.id}`}
            aria-label={`${headlineText(run.headline)}, ${when(run.startedAt)}`}
            title={`${headlineText(run.headline)}, ${when(run.startedAt)}`}
            style={{ left: place(run.headline.value) }}
            className={cx(
              "absolute top-1/2 grid size-6 -translate-1/2 place-items-center rounded-full after:size-[0.86rem] after:rounded-full after:border-2 after:border-page hover:z-1 hover:after:scale-140",
              oracle ? "after:bg-ink-3" : "after:bg-horizon",
              run === latest && "group-[:hover:not(:has([data-run]:hover))]/row:z-1 group-[:hover:not(:has([data-run]:hover))]/row:after:scale-140",
            )}
          />
        ))}
      </div>
      <p className="tabular text-right font-[600] whitespace-nowrap">{headlineText({ ...latest.headline, value: median })}</p>
      <p className="tabular text-right text-sm whitespace-nowrap text-ink-2 max-md:hidden">{plural(runs.length, "résultat")}</p>
    </li>
  );
}
