import { useState } from "react";
import { Link, useSearchParams } from "react-router";

import { useRuns } from "../../api/hooks";
import type { RunSummary } from "../../api/types";
import { BENCH_KINDS, BENCH_TEXTS, type BenchKind, describeBench, headlineText, playerName } from "../../domain/bench";
import { plural, when } from "../../domain/format";
import { comparePath, MOST_COMPARED, remarksOf } from "../../domain/ranking";
import { toggled } from "../../domain/stats";
import { Button, buttonClass } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { Empty, Notice } from "../../ui/Notice";
import { Segmented } from "../../ui/Segmented";
import { useBenchNames } from "./facts";
import { Ranking } from "./Ranking";

type View = "bench" | "date";

/** Tout ce qui a été mesuré. Ce qu'on regarde est dans l'adresse : revenir en arrière retrouve la même liste. */
export function ResultsPage() {
  const { data: runs, error } = useRuns();
  const [search, setSearch] = useSearchParams();
  const view: View = search.get("vue") === "date" ? "date" : "bench";
  const kind = BENCH_KINDS.find((candidate) => candidate === search.get("epreuve")) ?? null;
  // L'adresse suit avec un temps de retard : une case à cocher doit répondre tout de suite.
  const [chosen, setChosen] = useState(() => (search.get("choix") ?? "").split(",").filter(Boolean));

  function change(entries: Record<string, string | null>) {
    setSearch(
      (known) => {
        const next = new URLSearchParams(known);
        for (const [key, value] of Object.entries(entries)) if (value) next.set(key, value);
        else next.delete(key);
        return next;
      },
      { replace: true },
    );
  }

  function choose(ids: string[]) {
    setChosen(ids);
    change({ choix: ids.join(",") });
  }

  const shown = runs?.filter(({ bench }) => kind === null || bench.kind === kind) ?? [];
  return (
    <div className="px-5 pb-16 max-sm:px-4">
      <div className="flex flex-wrap items-end justify-between gap-x-8 gap-y-3 pt-4 pb-4">
        <div>
          <h1 className="text-xl font-[660] [font-stretch:84%]">Résultats</h1>
          <p className="text-sm text-ink-2">
            {view === "bench" ? "Un classement par épreuve : seuls des réglages identiques se comparent." : "Tout ce qui a été passé, du plus récent au plus ancien."}
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Segmented
            label="Épreuve"
            value={kind ?? "all"}
            options={[{ value: "all" as const, label: "Toutes" }, ...BENCH_KINDS.map((value) => ({ value, label: SHORT_NAMES[value] }))]}
            onChange={(value) => change({ epreuve: value === "all" ? null : value })}
          />
          <Segmented
            label="Présentation"
            value={view}
            options={[
              { value: "bench", label: "Classement" },
              { value: "date", label: "Par date" },
            ]}
            onChange={(value) => change({ vue: value === "date" ? "date" : null })}
          />
        </div>
      </div>
      {error && <Notice error>{error.message}</Notice>}
      {runs && shown.length === 0 && <NoRuns kind={kind} any={runs.length > 0} />}
      {shown.length > 0 && view === "bench" && <Ranking runs={shown} />}
      {shown.length > 0 && view === "date" && <History runs={shown} chosen={chosen} onChoose={choose} />}
      {view === "date" && chosen.length > 0 && (
        <div className="fixed inset-x-0 bottom-0 z-10 flex flex-wrap items-center justify-center gap-3 border-t border-line-strong bg-raised px-4 py-2.5 max-sm:bottom-[3.55rem]">
          <p className="text-sm">
            {plural(chosen.length, "résultat choisi", "résultats choisis")}
            {chosen.length === 1 && ". Choisis-en un autre pour les comparer."}
          </p>
          <Button look="quiet" small onClick={() => choose([])}>
            Tout décocher
          </Button>
          {chosen.length > 1 && (
            <Link className={buttonClass("action", true)} to={comparePath(chosen)}>
              Comparer
            </Link>
          )}
        </div>
      )}
    </div>
  );
}

const SHORT_NAMES: Record<BenchKind, string> = { crossing: "Traversée", situations: "Situations", aim: "Visée" };

function NoRuns({ kind, any }: { kind: BenchKind | null; any: boolean }) {
  return (
    <Empty
      title={kind && any ? `Aucun résultat de « ${BENCH_TEXTS[kind].name} »` : "Aucun résultat"}
      action={
        <Link className={buttonClass("action")} to="/epreuves">
          Choisir une épreuve
        </Link>
      }
    >
      <p>Fais passer une épreuve à ton bot, ou passe-la toi-même à la souris : le résultat s’enregistre tout seul et se range ici.</p>
    </Empty>
  );
}

function History({ runs, chosen, onChoose }: { runs: readonly RunSummary[]; chosen: readonly string[]; onChoose(ids: string[]): void }) {
  const names = useBenchNames();
  const full = chosen.length >= MOST_COMPARED;
  return (
    <ul className="border-t border-line-strong">
      {runs.map((run) => {
        const { id, startedAt, player, bench, headline } = run;
        const picked = chosen.includes(id);
        return (
          <li key={id} className={cx("grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 border-b border-line", picked && "bg-sky/35")}>
            <label className="flex cursor-pointer items-center self-stretch py-1.5 pl-1">
              <input
                type="checkbox"
                checked={picked}
                disabled={full && !picked}
                onChange={() => onChoose(toggled(chosen, id))}
                aria-label={`Comparer le résultat de ${playerName(player)} du ${when(startedAt)}`}
                className="size-[1.05rem] accent-focus"
              />
            </label>
            <Link
              to={`/resultats/${id}`}
              className="grid min-w-0 grid-cols-[8.5rem_11rem_minmax(0,1fr)_auto] items-baseline gap-x-4 rounded-sm py-1.5 hover:bg-press max-md:grid-cols-[minmax(0,1fr)_auto] max-md:gap-y-0.5"
            >
              <span className="tabular text-sm text-ink-2 max-md:order-3">{when(startedAt)}</span>
              <span className="truncate font-[560]">
                {playerName(player)}
                {player.kind === "bot" && <span className="font-[440] text-ink-2"> {player.version}</span>}
              </span>
              <span className="truncate text-sm text-ink-2 max-md:order-4 max-md:col-span-2">
                <span className="text-ink">{SHORT_NAMES[bench.kind]}</span>, {describeBench(bench, names)}
              </span>
              <Remarks run={run} />
            </Link>
            <span className="tabular pr-1 text-right text-lg font-[600] whitespace-nowrap">{headlineText(headline)}</span>
          </li>
        );
      })}
    </ul>
  );
}

function Remarks({ run }: { run: RunSummary }) {
  return <span className="text-sm text-ink-3 max-md:order-5">{remarksOf(run).join(", ")}</span>;
}
