import { Link, useNavigate, useParams } from "react-router";

import { useDeleteRun, useRun, useRuns } from "../../api/hooks";
import type { BenchConfig, BenchResult, Run, RunSummary } from "../../api/types";
import { BENCH_TEXTS, benchKey, counts, headlineName, headlineText, playerName } from "../../domain/bench";
import { duration, when } from "../../domain/format";
import { buttonClass, ConfirmButton } from "../../ui/Button";
import { Icon } from "../../ui/icons";
import { Empty, Notice } from "../../ui/Notice";
import { AimView } from "./AimView";
import { CrossingView } from "./CrossingView";
import { FieldList, useRunFields } from "./facts";
import { SituationsView } from "./SituationsView";

export function RunPage() {
  const { id = "" } = useParams();
  const { data: run, error } = useRun(id);
  if (error)
    return (
      <div className="p-6 max-sm:p-4">
        <Empty title="Ce résultat ne s’ouvre pas" action={<Link className={buttonClass()} to="/resultats">Tous les résultats</Link>}>
          <p>{error.message}</p>
        </Empty>
      </div>
    );
  return run ? <RunSheet key={run.id} run={run} /> : null;
}

function RunSheet({ run }: { run: Run }) {
  const fields = useRunFields(run);
  return (
    <article className="px-5 pb-10 max-sm:px-4">
      <Header run={run} />
      <Reservations run={run} />
      <div className="mt-5 grid gap-x-9 gap-y-8 lg:grid-cols-[minmax(0,1fr)_17rem]">
        <div className="min-w-0">
          <ResultView bench={run.bench} result={run.result} />
        </div>
        <aside className="grid content-start gap-6 sm:max-lg:grid-cols-3">
          <Neighbours run={run} />
          <FieldList title="L’épreuve" fields={fields.bench} />
          <FieldList title="Le bot" fields={fields.params} />
          <FieldList title="Ses décisions" fields={fields.decision} />
          <FieldList title="Le jeu" fields={fields.game} />
        </aside>
      </div>
    </article>
  );
}

export function ResultView({ bench, result }: { bench: BenchConfig; result: BenchResult }) {
  if (bench.kind === "crossing" && result.kind === "crossing") return <CrossingView result={result} bench={bench} />;
  if (result.kind === "situations") return <SituationsView result={result} />;
  if (result.kind === "aim") return <AimView result={result} />;
  return null;
}

function Header({ run }: { run: Run }) {
  const navigate = useNavigate();
  const remove = useDeleteRun();
  const { player, bench, startedAt, seconds, headline } = run;
  return (
    <header className="flex flex-wrap items-end gap-x-8 gap-y-3 border-b border-line pt-4 pb-4">
      <div className="min-w-0 flex-1 basis-[20rem]">
        <Link to="/resultats" className="inline-flex items-center gap-1 text-sm text-ink-2 hover:text-ink">
          <Icon name="left" /> Résultats
        </Link>
        <h1 className="mt-1 text-xl font-[660] [font-stretch:84%]">
          {playerName(player)}
          {player.kind === "bot" && <span className="ml-2 font-[440] text-ink-2">{player.version}</span>}
        </h1>
        <p className="text-sm text-ink-2">
          {BENCH_TEXTS[bench.kind].name}, {when(startedAt)}, en {duration(seconds)}
        </p>
      </div>
      <div>
        <p className="text-xs text-ink-2">{headlineName(headline)}</p>
        <p className="figure text-3xl">{headlineText(headline)}</p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Link className={buttonClass()} to="/epreuves" state={{ bench }}>
          Repasser cette épreuve
        </Link>
        <ConfirmButton look="quiet" icon="trash" confirm="Supprimer pour de bon ?" onConfirm={() => remove.mutate(run.id, { onSuccess: () => navigate("/resultats") })}>
          Supprimer
        </ConfirmButton>
      </div>
      {remove.error && <Notice error>{remove.error.message}</Notice>}
    </header>
  );
}

/** Ce qui empêche ce résultat de se comparer aux autres. */
function Reservations({ run }: { run: Run }) {
  return (
    <div className="space-y-2 empty:hidden *:mt-3">
      {run.interrupted && <Notice>L’épreuve a été arrêtée avant la fin. Ce qui suit est partiel et n’entre pas au classement.</Notice>}
      {run.conditions.rules.truth && run.player.kind === "bot" && (
        <Notice>Le jeu disait au bot où étaient les cibles. Ce résultat sert à le mettre au point : il ne dit pas ce qu’il vaut et n’entre pas au classement.</Notice>
      )}
    </div>
  );
}

/** Les résultats auxquels celui-ci se compare : les mêmes réglages, exactement. */
function Neighbours({ run }: { run: Run }) {
  const { data: runs } = useRuns();
  if (!runs) return null;
  const same = runs.filter((other) => benchKey(other.bench) === benchKey(run.bench) && counts(other));
  const ranked = same.filter(({ player }) => player.kind !== "oracle").sort((a, b) => b.headline.value - a.headline.value);
  const rank = ranked.findIndex(({ id }) => id === run.id) + 1;
  const others = ranked.filter(({ id }) => id !== run.id);
  const previous = others.filter((other) => other.startedAt < run.startedAt && playerName(other.player) === playerName(run.player)).sort((a, b) => b.startedAt - a.startedAt)[0];
  const best = others.find(({ id }) => id !== previous?.id);
  const ceiling = same.find(({ player, id }) => player.kind === "oracle" && id !== run.id);
  return (
    <section>
      <h2 className="mb-1 text-base">Avec les mêmes réglages</h2>
      <p className="text-sm text-ink-2">
        {others.length === 0 ? "Aucun autre résultat pour l’instant : rien à quoi le comparer." : rank > 0 ? `${rank === 1 ? "Le meilleur" : `${rank}e`} sur ${ranked.length}.` : `${others.length} autres résultats.`}
      </p>
      <ul className="mt-1.5 space-y-1.5">
        {previous && <Against run={run} other={previous} name={`Le précédent de ${playerName(run.player)}`} />}
        {best && <Against run={run} other={best} name={rank === 1 ? "Le suivant" : "Le meilleur"} />}
        {ceiling && <Against run={run} other={ceiling} name="Le plafond" />}
      </ul>
    </section>
  );
}

function Against({ run, other, name }: { run: Run; other: RunSummary; name: string }) {
  return (
    <li>
      <Link to={`/resultats/comparer?ids=${run.id},${other.id}`} className="group flex items-baseline justify-between gap-2 rounded-sm border border-line-strong px-2.5 py-1.5 text-sm hover:bg-press">
        <span className="min-w-0">
          <span className="block font-[540]">{name}</span>
          <span className="block truncate text-xs text-ink-2">{when(other.startedAt)}</span>
        </span>
        <span className="tabular text-right font-[600] whitespace-nowrap">{headlineText(other.headline)}</span>
      </Link>
    </li>
  );
}
