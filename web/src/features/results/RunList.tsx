import { Link } from "react-router";

import type { RunSummary } from "../../api/types";
import { type BenchKind, describeBench, headlineText, playerName } from "../../domain/bench";
import { when } from "../../domain/format";
import { MOST_COMPARED, remarksOf } from "../../domain/ranking";
import { toggled } from "../../domain/stats";
import { cx } from "../../ui/classes";
import { useBenchNames } from "./facts";

export const SHORT_NAMES: Record<BenchKind, string> = { crossing: "Traversée", situations: "Situations", aim: "Visée" };

interface RunListProps {
  runs: readonly RunSummary[];
  /** Des cases à cocher, pour choisir des résultats à comparer. */
  choice?: { chosen: readonly string[]; onChoose(ids: string[]): void };
}

/** Des résultats, un par ligne : quand, qui, quelle épreuve, combien. */
export function RunList({ runs, choice }: RunListProps) {
  const names = useBenchNames();
  return (
    <ul className="border-t border-line-strong">
      {runs.map((run) => {
        const { id, startedAt, player, bench, headline } = run;
        const picked = choice?.chosen.includes(id) ?? false;
        return (
          <li key={id} className={cx("flex items-center border-b border-line", picked && "bg-sky/35")}>
            {choice && (
              <label className="flex cursor-pointer items-center self-stretch px-1 pr-3 max-sm:pr-4">
                <input
                  type="checkbox"
                  checked={picked}
                  disabled={choice.chosen.length >= MOST_COMPARED && !picked}
                  onChange={() => choice.onChoose(toggled(choice.chosen, id))}
                  aria-label={`Comparer le résultat de ${playerName(player)}, ${when(startedAt)}`}
                  className="size-[1.05rem] accent-focus"
                />
              </label>
            )}
            <Link
              to={`/resultats/${id}`}
              className="grid min-w-0 flex-1 grid-cols-[8.5rem_11rem_minmax(0,1fr)_auto_6.5rem] items-baseline gap-x-4 py-1.5 pr-1 hover:bg-press max-md:grid-cols-[minmax(0,1fr)_auto] max-md:gap-y-0.5 max-md:py-2"
            >
              <span className="tabular text-sm text-ink-2 max-md:order-3">{when(startedAt)}</span>
              <span className="truncate font-[560]">
                {playerName(player)}
                {player.kind === "bot" && <span className="font-[440] text-ink-2"> {player.version}</span>}
              </span>
              <span className="truncate text-sm text-ink-2 max-md:order-5 max-md:col-span-2">
                <span className="text-ink">{SHORT_NAMES[bench.kind]}</span>, {describeBench(bench, names)}
              </span>
              <span className="text-right text-sm text-ink-3 max-md:order-4">{remarksOf(run).join(", ")}</span>
              <span className="tabular text-right text-lg font-[600] whitespace-nowrap max-md:order-2">{headlineText(headline)}</span>
            </Link>
          </li>
        );
      })}
    </ul>
  );
}
