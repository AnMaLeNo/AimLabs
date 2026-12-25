import { useState } from "react";
import { Link, useSearchParams } from "react-router";

import { useRuns } from "../../api/hooks";
import { BENCH_KINDS, BENCH_TEXTS, type BenchKind } from "../../domain/bench";
import { plural } from "../../domain/format";
import { comparePath } from "../../domain/ranking";
import { Button, buttonClass } from "../../ui/Button";
import { Empty, Notice } from "../../ui/Notice";
import { Segmented } from "../../ui/Segmented";
import { Ranking } from "./Ranking";
import { RunList, SHORT_NAMES } from "./RunList";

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
      {shown.length > 0 && view === "date" && <RunList runs={shown} choice={{ chosen, onChoose: choose }} />}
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
