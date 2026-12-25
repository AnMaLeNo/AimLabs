import { useEffect } from "react";
import { Link, useSearchParams } from "react-router";

import { useRuns } from "../../api/hooks";
import { BENCH_KINDS, BENCH_TEXTS, type BenchKind } from "../../domain/bench";
import { plural } from "../../domain/format";
import { comparePath } from "../../domain/ranking";
import { Button, buttonClass } from "../../ui/Button";
import { Empty, Notice } from "../../ui/Notice";
import { Segmented } from "../../ui/Segmented";
import { Ranking } from "./Ranking";
import { RunList } from "./RunList";

type View = "bench" | "date";

const LEFT = "aimlabs.resultats";
const asLeft = () => new URLSearchParams(sessionStorage.getItem(LEFT) ?? "");

/**
 * Tout ce qui a été mesuré. Ce qu'on regarde est dans l'adresse. Une adresse nue, celle de l'onglet ou du retour d'un
 * résultat, retrouve la liste telle qu'on l'avait laissée : sa présentation, son filtre, ses cases.
 */
export function ResultsPage() {
  const { data: runs, error } = useRuns();
  const [address, setAddress] = useSearchParams();
  const search = address.size > 0 ? address : asLeft();
  const view: View = search.get("vue") === "date" ? "date" : "bench";
  const kind = BENCH_KINDS.find((candidate) => candidate === search.get("epreuve")) ?? null;

  useEffect(() => {
    if (address.size > 0) sessionStorage.setItem(LEFT, address.toString());
  }, [address]);

  function change(entries: Record<string, string | null>) {
    const next = asLeft();
    for (const [key, value] of Object.entries(entries)) if (value) next.set(key, value);
    else next.delete(key);
    sessionStorage.setItem(LEFT, next.toString());
    setAddress(next, { replace: true });
  }

  const choose = (ids: readonly string[]) => change({ choix: ids.join(",") });
  const shown = runs?.filter(({ bench }) => kind === null || bench.kind === kind) ?? [];
  // Un résultat coché a pu être supprimé depuis.
  const picked = (search.get("choix") ?? "").split(",").filter((id) => runs?.some((run) => run.id === id));
  return (
    <div className="px-5 pb-16 max-sm:px-4">
      <div className="flex flex-wrap items-end justify-between gap-x-8 gap-y-3 pt-4 pb-4">
        <div>
          <h1 className="text-xl font-[660] [font-stretch:84%]">Résultats</h1>
          <p className="text-sm text-ink-2">
            {view === "bench" ? "Un classement par épreuve. Une ligne, c’est le même bot, réglé pareil, dans les mêmes conditions." : "Tout ce qui a été passé, du plus récent au plus ancien."}
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Segmented
            label="Épreuve"
            value={kind ?? "all"}
            options={[{ value: "all" as const, label: "Toutes" }, ...BENCH_KINDS.map((value) => ({ value, label: BENCH_TEXTS[value].short }))]}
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
      {shown.length > 0 && view === "date" && <RunList runs={shown} choice={{ chosen: picked, onChoose: choose }} />}
      {view === "date" && picked.length > 0 && (
        <div className="fixed inset-x-0 bottom-0 z-10 flex flex-wrap items-center justify-center gap-3 border-t border-line-strong bg-raised px-4 py-2.5 max-sm:bottom-[3.55rem]">
          <p className="text-sm">
            {plural(picked.length, "résultat choisi", "résultats choisis")}
            {picked.length === 1 && ". Choisis-en un autre pour les comparer."}
          </p>
          <Button look="quiet" small onClick={() => choose([])}>
            Tout décocher
          </Button>
          {picked.length > 1 && (
            <Link className={buttonClass("action", true)} to={comparePath(picked)}>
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
