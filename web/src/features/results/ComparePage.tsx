import { useQueries } from "@tanstack/react-query";
import { useState } from "react";
import { Link, useSearchParams } from "react-router";

import { runQuery, useLive } from "../../api/hooks";
import type { Run } from "../../api/types";
import { BENCH_TEXTS, benchDifferences, benchFields, canonical, type Field, headlineBound, headlineName, headlineText, lineUp, playerName } from "../../domain/bench";
import { list, when } from "../../domain/format";
import { MOST_COMPARED } from "../../domain/ranking";
import { known } from "../../domain/stats";
import { Button, buttonClass } from "../../ui/Button";
import { Icon } from "../../ui/icons";
import { Empty, Notice } from "../../ui/Notice";
import { RUN_COLORS, RUN_LETTERS } from "./colors";
import { CompareCharts } from "./CompareCharts";
import { decisionFields, gameFields, paramFields, useBenchNames } from "./facts";

export interface Contender {
  run: Run;
  letter: string;
  color: string;
}

export function ComparePage() {
  const [search, setSearch] = useSearchParams();
  const ids = (search.get("ids") ?? "").split(",").filter(Boolean).slice(0, MOST_COMPARED);
  const queries = useQueries({ queries: ids.map(runQuery) });
  const failure = queries.find(({ error }) => error)?.error;
  const contenders = queries
    .map(({ data }) => data)
    .filter(known)
    .map((run, index) => ({ run, letter: RUN_LETTERS[index] ?? "?", color: RUN_COLORS[index] ?? "var(--color-ink-3)" }));

  if (failure || ids.length < 2)
    return (
      <div className="p-6 max-sm:p-4">
        <Empty title={failure ? "Un de ces résultats ne s’ouvre pas" : "Rien à comparer"} action={<Link className={buttonClass()} to="/resultats?vue=date">Choisir des résultats</Link>}>
          <p>{failure ? failure.message : "Coche deux à quatre résultats dans la liste par date, puis « Comparer »."}</p>
        </Empty>
      </div>
    );
  if (contenders.length < ids.length) return null;
  return (
    <article className="px-5 pb-10 max-sm:px-4">
      <header className="pt-4">
        <Link to={`/resultats?vue=date&choix=${ids.join(",")}`} className="inline-flex items-center gap-1 text-sm text-ink-2 hover:text-ink max-sm:min-h-11">
          <Icon name="left" /> Changer les résultats comparés
        </Link>
        <h1 className="sr-only">Comparer {contenders.length} résultats</h1>
        <Contenders contenders={contenders} onRemove={ids.length > 2 ? (id) => setSearch({ ids: ids.filter((other) => other !== id).join(",") }) : undefined} />
      </header>
      <Changes contenders={contenders} />
      <CompareCharts contenders={contenders} />
    </article>
  );
}

export function Letter({ letter, color }: { letter: string; color: string }) {
  return (
    <span
      className="inline-grid size-[1.45em] shrink-0 place-items-center rounded-sm border-2 text-[0.88em] leading-none font-[700] text-ink"
      style={{ borderColor: color, backgroundColor: `color-mix(in srgb, ${color} 35%, transparent)` }}
    >
      {letter}
    </span>
  );
}

function Contenders({ contenders, onRemove }: { contenders: readonly Contender[]; onRemove: ((id: string) => void) | undefined }) {
  return (
    <ul className="mt-3 grid gap-px border-y border-line bg-line max-md:grid-cols-2 md:auto-cols-fr md:grid-flow-col">
      {contenders.map(({ run, letter, color }) => (
        <li key={run.id} className="relative bg-page py-3 pr-4 pl-0 max-md:px-3 max-md:last:odd:col-span-2 md:not-first:pl-4">
          <Link to={`/resultats/${run.id}`} className="block">
            <span className="flex items-center gap-2 pr-6">
              <Letter letter={letter} color={color} />
              <span className="truncate font-[620]">
                {playerName(run.player)}
                {run.player.kind === "bot" && <span className="font-[440] text-ink-2"> {run.player.version}</span>}
              </span>
            </span>
            <span className="figure mt-2 block text-2xl">{headlineText(run.headline)}</span>
            <span className="block text-xs text-ink-2">
              {[headlineName(run).toLowerCase(), headlineBound(run), when(run.startedAt)].filter(Boolean).join(", ")}
            </span>
          </Link>
          {onRemove && <Button look="quiet" small icon="cross" aria-label={`Retirer ${letter}`} onClick={() => onRemove(run.id)} className="absolute top-2 right-1" />}
        </li>
      ))}
    </ul>
  );
}

/** Ce qui n'est pas pareil d'un résultat à l'autre : la première question qu'on se pose devant un écart. */
function Changes({ contenders }: { contenders: readonly Contender[] }) {
  const [all, setAll] = useState(false);
  const names = useBenchNames();
  const connected = useLive(({ snapshot }) => snapshot?.bot ?? null);
  const runs = contenders.map(({ run }) => run);
  const otherBench = benchDifferences(runs.map(({ bench }) => bench), names);

  const identity = (run: Run): Field[] => [
    { label: "Bot", value: playerName(run.player) },
    { label: "Version", value: run.player.kind === "bot" ? run.player.version : "–" },
  ];
  const params = ({ player }: Run) => (player.kind === "bot" ? paramFields(player.params, connected?.name === player.name ? connected.params : null) : null);
  const groups = [
    { title: "L’épreuve", rows: lineUp(runs.map(({ bench }) => benchFields(canonical(bench), names)), all) },
    { title: "Qui", rows: lineUp(runs.map(identity), all) },
    { title: "Le bot", rows: lineUp(runs.map(params), all) },
    { title: "La décision", rows: lineUp(runs.map((run) => (run.player.kind === "bot" ? decisionFields(run) : null)), all) },
    { title: "Le jeu", rows: lineUp(runs.map(gameFields), all) },
  ];

  return (
    <section aria-labelledby="changes" className="mt-5">
      <div className="mb-1.5 flex items-center justify-between gap-4">
        <h2 id="changes" className="text-lg">
          {all ? "Tous les réglages" : "Ce qui change"}
        </h2>
        <Button look="quiet" small aria-pressed={all} onClick={() => setAll(!all)}>
          {all ? "Seulement ce qui change" : "Tout montrer"}
        </Button>
      </div>
      {otherBench.length > 0 && (
        <Notice className="mb-3">
          {new Set(runs.map(({ bench }) => bench.kind)).size > 1
            ? `Ce ne sont pas les mêmes épreuves (${list([...new Set(runs.map(({ bench }) => BENCH_TEXTS[bench.kind].name))])}) : leurs chiffres ne se comparent pas.`
            : `L’épreuve n’avait pas les mêmes réglages (${list(otherBench.map(({ label }) => label.toLowerCase()))}) : un écart peut venir de là plutôt que du bot.`}
        </Notice>
      )}
      <div className="overflow-x-auto">
        <table className="tabular w-full min-w-[34rem] text-sm">
          <thead className="sr-only">
            <tr>
              <th scope="col">Réglage</th>
              {contenders.map(({ letter }) => (
                <th key={letter} scope="col">
                  {letter}
                </th>
              ))}
            </tr>
          </thead>
          {groups.map(
            ({ title, rows }) =>
              rows.length > 0 && (
                <tbody key={title}>
                  {rows.map(({ label, values }) => (
                    <tr key={label} className="border-b border-line">
                      <th scope="row" className="w-[12rem] py-1 pr-4 text-left font-[440] text-ink-2 max-sm:w-[8rem]">
                        {label}
                      </th>
                      {values.map((value, index) => (
                        <td key={index} className="py-1 pr-4">
                          <span className="inline-flex items-baseline gap-2">
                            <span aria-hidden="true" className="text-xs font-[640] text-ink-3">
                              {RUN_LETTERS[index]}
                            </span>
                            <span className={value === null ? "text-ink-3" : "font-[540]"}>{value ?? "–"}</span>
                          </span>
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              ),
          )}
        </table>
      </div>
      {groups.every(({ rows }) => rows.length === 0) && <p className="text-sm text-ink-2">Rien : même épreuve, même bot, mêmes conditions. L’écart entre ces résultats est celui du hasard.</p>}
    </section>
  );
}
