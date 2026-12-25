import { useState } from "react";
import { Link, useLocation } from "react-router";

import { useCommand, useLive } from "../api/hooks";
import { BENCH_TEXTS, describeStep, headlineName, headlineText, playerName } from "../domain/bench";
import { percent, plural } from "../domain/format";
import { Button, buttonClass } from "../ui/Button";

/** Sous le ciel, ce qui se passe en ce moment et qui vaut pour toutes les pages : une coupure, une épreuve, un résultat. */
export function Strip() {
  const lost = useLive(({ connection, ready }) => connection === "lost" && ready);
  const running = useLive(({ snapshot }) => snapshot?.bench != null);
  const { pathname } = useLocation();
  if (lost) return <Lost />;
  if (running) return pathname === "/epreuves" ? <Nothing /> : <RunningBench />;
  return <Saved />;
}

/** La grille de la page compte sur cette ligne, même vide. */
function Nothing() {
  return <div />;
}

function Lost() {
  return (
    <p role="status" className="border-b border-line bg-raised px-4 py-2 text-sm">
      Le labo ne répond plus. Ce qui est affiché date de la coupure ; la page se reconnecte toute seule dès qu’il revient.
    </p>
  );
}

function RunningBench() {
  const kind = useLive(({ snapshot }) => snapshot?.bench?.bench.kind ?? null);
  const step = useLive(({ snapshot }) => (snapshot?.bench ? describeStep(snapshot.bench.step) : ""));
  const progress = useLive(({ snapshot }) => snapshot?.bench?.progress ?? 0);
  const done = useLive(({ snapshot }) => snapshot?.bench?.done ?? 0);
  const succeeded = useLive(({ snapshot }) => snapshot?.bench?.succeeded ?? 0);
  const command = useCommand();
  if (!kind) return <Nothing />;
  return (
    <div className="relative flex items-center gap-2 border-b border-line bg-raised px-4 py-1.5 text-sm">
      <div aria-hidden="true" className="absolute inset-x-0 top-0 h-[2px] origin-left bg-tracer transition-transform duration-200" style={{ transform: `scaleX(${progress})` }} />
      <p className="tabular min-w-0 flex-1 truncate">
        <strong className="font-[620]">{BENCH_TEXTS[kind].name}</strong>, {percent(progress)}. {step}. {plural(succeeded, "réussi")} sur {done}.
      </p>
      <Link to="/epreuves" className={buttonClass("plain", true)}>
        Suivre
      </Link>
      <Button small icon="stop" onClick={() => command.mutate({ do: "stopBench" })}>
        Arrêter
      </Button>
    </div>
  );
}

function Saved() {
  const run = useLive((state) => state.lastRun);
  const { pathname } = useLocation();
  const [dismissed, setDismissed] = useState<string | null>(null);
  if (!run || dismissed === run.id || pathname === `/resultats/${run.id}`) return <Nothing />;
  return (
    <div role="status" className="flex items-center gap-3 border-b border-line bg-raised px-4 py-1.5 text-sm">
      <p className="min-w-0 flex-1 truncate">
        <strong className="font-[620]">{BENCH_TEXTS[run.bench.kind].name}</strong>{" "}
        {run.interrupted ? "arrêtée avant la fin, résultat partiel gardé." : `terminée. ${playerName(run.player)}, ${headlineName(run).toLowerCase()} : ${headlineText(run.headline)}.`}
      </p>
      <Link to={`/resultats/${run.id}`} className={buttonClass("plain", true)}>
        Voir le résultat
      </Link>
      <Button look="quiet" small icon="cross" aria-label="Ne plus afficher" onClick={() => setDismissed(run.id)} />
    </div>
  );
}
