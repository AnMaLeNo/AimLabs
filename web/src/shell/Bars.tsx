import { useState } from "react";
import { Link, NavLink, useLocation } from "react-router";

import { useBenchRunning, useCommand, useLab, useLive, useLocked } from "../api/hooks";
import type { RunSummary, StoppedBench } from "../api/types";
import { BENCH_TEXTS, headlineText, playerName } from "../domain/bench";
import { clock, fixed, ms, percent } from "../domain/format";
import { stopRemark } from "../domain/ranking";
import { Button, ConfirmButton } from "../ui/Button";
import { cx } from "../ui/classes";
import { Icon } from "../ui/icons";
import { Kbd } from "../ui/Kbd";
import { PAGES } from "./pages";

/**
 * Le ciel : la navigation, ce qui se passe, l'état du jeu, et rendre la main. L'onglet choisi est du sol qui monte. Sa
 * hauteur ne change jamais : ce qui survient se loge dans la place libre, sans pousser la page sous la souris.
 */
export function TopBar() {
  const happening = useHappening();
  return (
    <header className="relative flex h-[3.1rem] items-stretch gap-1 border-b-2 border-horizon bg-sky pl-4 max-md:pl-1 max-sm:h-12 max-sm:pl-3">
      <NavLink to="/" className="mr-4 flex shrink-0 items-center gap-2 text-lg font-[720] tracking-[-0.01em] max-lg:mr-2 sm:max-md:hidden">
        <Icon name="target" />
        <span className={cx("narrow", happening && "max-sm:sr-only")}>AimLabs</span>
      </NavLink>
      <nav aria-label="Pages" className="flex shrink-0 items-stretch max-sm:hidden">
        {PAGES.map(({ path, name, icon }) => (
          <NavLink
            key={path}
            to={path}
            end={path === "/"}
            title={name}
            className={({ isActive }) =>
              cx(
                "relative flex items-center px-3 font-[560] transition-colors duration-100 max-lg:px-2 max-md:px-3",
                isActive ? "top-[2px] bg-page text-ink" : "text-sky-ink hover:bg-sky-lift hover:text-ink",
              )
            }
          >
            {({ isActive }) => (
              <>
                <Icon name={icon} className="shrink-0 text-lg md:hidden" />
                <span className={isActive ? "max-md:ml-2" : "max-md:sr-only"}>{name}</span>
              </>
            )}
          </NavLink>
        ))}
      </nav>
      <div className="flex min-w-0 flex-1 items-stretch justify-end">
        <div role={happening?.kind === "bench" ? undefined : "status"} className="flex min-w-0 items-center">
          {happening?.kind === "lost" && <p className="px-3 text-right text-sm leading-tight text-balance text-ink">Le labo ne répond plus : ce qui s’affiche date de la coupure.</p>}
          {happening?.kind === "bench" && <RunningBench />}
          {happening?.kind === "result" && <Saved {...happening} />}
          {happening?.kind === "stopped" && <Stopped {...happening} />}
        </div>
        <GameState crowded={happening !== null} />
        <Hand crowded={happening !== null} />
      </div>
    </header>
  );
}

type Happening =
  | { kind: "lost" }
  | { kind: "bench" }
  | { kind: "result"; run: RunSummary; onDismiss(): void }
  | { kind: "stopped"; bench: StoppedBench; onDismiss(): void };

/** Ce qui se passe en ce moment et qui vaut pour toutes les pages : une coupure, une épreuve, un nouveau résultat. */
function useHappening(): Happening | null {
  const lost = useLive(({ connection, ready }) => connection === "lost" && ready);
  const locked = useLocked() !== null;
  const running = useBenchRunning();
  const run = useLive((state) => state.lastRun);
  // Une épreuve arrêtée avant d'avoir rien mesuré n'a pas de résultat pour le dire. Arrêtée exprès, il n'y a rien à dire.
  const stopped = useLive(({ snapshot }) => (snapshot?.stopped?.run === null && snapshot.stopped.why.kind !== "stopped" ? snapshot.stopped : null));
  const { pathname } = useLocation();
  const [seenRun, setSeenRun] = useState<string | null>(null);
  const [seenStop, setSeenStop] = useState<number | null>(null);
  // L'avoir ouvert, c'est l'avoir vu ; la page des épreuves dit elle-même pourquoi la dernière s'est arrêtée.
  if (run && run.id !== seenRun && pathname === `/resultats/${run.id}`) setSeenRun(run.id);
  if (stopped && stopped.at !== seenStop && pathname === "/epreuves") setSeenStop(stopped.at);
  if (locked) return null;
  if (lost) return { kind: "lost" };
  if (running) return pathname === "/epreuves" ? null : { kind: "bench" };
  if (stopped && stopped.at !== seenStop) return { kind: "stopped", bench: stopped, onDismiss: () => setSeenStop(stopped.at) };
  return run && run.id !== seenRun ? { kind: "result", run, onDismiss: () => setSeenRun(run.id) } : null;
}

const EVENT = "tabular flex min-h-[1.86rem] min-w-0 items-center gap-[0.45em] rounded-sm border border-horizon px-2 text-sm text-ink hover:bg-sky-lift max-sm:min-h-10";

function RunningBench() {
  const kind = useLive(({ snapshot }) => snapshot?.bench?.bench.kind ?? null);
  const progress = useLive(({ snapshot }) => snapshot?.bench?.progress ?? 0);
  const done = useLive(({ snapshot }) => snapshot?.bench?.done ?? 0);
  const succeeded = useLive(({ snapshot }) => snapshot?.bench?.succeeded ?? 0);
  if (!kind) return null;
  return (
    <>
      <span aria-hidden="true" className="absolute inset-x-0 -bottom-[2px] h-[2px] origin-left bg-tracer transition-transform duration-200" style={{ transform: `scaleX(${progress})` }} />
      <Link to="/epreuves" title="Suivre l’épreuve" className={EVENT}>
        <span className="truncate">
          <strong className="font-[620]">{BENCH_TEXTS[kind].short}</strong> {percent(progress)}
          <span className="max-sm:hidden">
            , {succeeded} sur {done}
          </span>
        </span>
        <Icon name="right" className="shrink-0" />
      </Link>
    </>
  );
}

function Saved({ run, onDismiss }: { run: RunSummary; onDismiss(): void }) {
  return (
    <>
      <Link to={`/resultats/${run.id}`} title={`Voir le résultat : ${playerName(run.player)}`} className={EVENT}>
        <span className="truncate">
          <strong className="font-[620]">{BENCH_TEXTS[run.bench.kind].short}</strong> : {run.interrupted ? `partiel, ${stopRemark(run.interrupted)}` : headlineText(run.headline)}
        </span>
        <Icon name="right" className="shrink-0" />
      </Link>
      <Button look="quiet" small icon="cross" aria-label="Ne plus afficher ce résultat" onClick={onDismiss} className="px-1 text-sky-ink" />
    </>
  );
}

function Stopped({ bench: { bench, why }, onDismiss }: { bench: StoppedBench; onDismiss(): void }) {
  return (
    <>
      <Link to="/epreuves" title="Voir pourquoi" className={EVENT}>
        <span className="truncate">
          <span className="max-sm:sr-only">
            <strong className="font-[620]">{BENCH_TEXTS[bench.kind].short}</strong> :
          </span>{" "}
          {stopRemark(why)}
        </span>
        <Icon name="right" className="shrink-0" />
      </Link>
      <Button look="quiet" small icon="cross" aria-label="Ne plus afficher cet arrêt" onClick={onDismiss} className="px-1 text-sky-ink" />
    </>
  );
}

function GameState({ crowded }: { crowded: boolean }) {
  const connection = useLive((state) => state.connection);
  const game = useLive(({ ready, snapshot }) => (ready ? snapshot !== null : null));
  const locked = useLocked() !== null;
  // Il répond, mais pas à ce navigateur : la page demande son code.
  if (locked) return null;
  if (connection === "lost") return game === null ? <State>Labo injoignable</State> : null;
  if (game === null) return null;
  return game ? <Pulse crowded={crowded} /> : <State>Aucun jeu ouvert</State>;
}

function State({ children }: { children: string }) {
  return <p className="flex shrink-0 items-center px-3 text-sm text-ink">{children}</p>;
}

/** Ce qu'on veut savoir d'un coup d'œil, de n'importe quelle page. `crowded` : autre chose prend de la place, le moins utile s'efface. */
function Pulse({ crowded }: { crowded: boolean }) {
  const fps = useLive(({ snapshot }) => Math.round(snapshot?.fps ?? 0));
  const resting = useLive(({ snapshot }) => snapshot?.resting ?? false);
  const bot = useLive(({ snapshot }) => snapshot?.bot?.name ?? null);
  const armed = useLive(({ snapshot }) => snapshot?.bot?.armed ?? false);
  const total = useLive(({ snapshot }) => (snapshot?.bot?.latency ? ms(snapshot.bot.latency.total) : null));
  const recording = useLive(({ snapshot }) => ((snapshot?.recording ?? 0) < 1 ? null : clock(snapshot?.recording ?? 0)));
  return (
    <dl className={cx("flex min-w-0 items-center gap-4 px-3 text-sm max-md:gap-3 max-md:px-2", crowded && "max-lg:hidden")}>
      {recording && (
        <div className="tabular flex shrink-0 items-center gap-1.5 max-md:hidden" title="Cette partie est enregistrée">
          <dt>
            <span aria-hidden="true" className="block size-2 rounded-full bg-kill" />
            <span className="sr-only">Partie enregistrée depuis</span>
          </dt>
          <dd>{recording}</dd>
        </div>
      )}
      {!crowded && (
        <div className="tabular shrink-0 max-lg:hidden" title={resting ? "Personne ne joue et aucun bot ne regarde : le jeu se repose" : undefined}>
          <dt className="sr-only">Images par seconde du jeu</dt>
          <dd className={resting ? "text-sky-ink" : undefined}>{resting ? "au repos" : `${fixed(fps, 0)} i/s`}</dd>
        </div>
      )}
      {bot && (
        <div className="flex min-w-0 items-baseline gap-2">
          <dt className="max-w-[9rem] truncate font-[560]">{bot}</dt>
          <dd className={cx("shrink-0 max-sm:hidden", armed ? "text-tracer" : "text-sky-ink")}>{armed ? "armé" : "désarmé"}</dd>
          {total && <dd className="tabular shrink-0 sm:max-md:hidden">{total}</dd>}
        </div>
      )}
    </dl>
  );
}

/** Qui tient la souris : le jeu, ou l'interface. */
function Hand({ crowded }: { crowded: boolean }) {
  const playing = useLive(({ snapshot, connection }) => (connection === "lost" ? null : (snapshot?.playing ?? null)));
  const embedded = useLab()?.embedded ?? false;
  const command = useCommand();
  const taken = useBenchRunning();
  const { pathname } = useLocation();
  if (playing === null) return null;
  return (
    <div className="flex shrink-0 items-center gap-1 px-2">
      {embedded && (
        <ConfirmButton look="quiet" small className="text-sky-ink" confirm="Quitter le jeu ?" onConfirm={() => command.mutate({ do: "quit" })}>
          Quitter
        </ConfirmButton>
      )}
      {/* Une épreuve ne se met pas en pause d'ici : elle s'arrête. Sa propre page a déjà le bouton. */}
      {taken && pathname !== "/epreuves" && (
        <Button icon="stop" className="border-horizon" onClick={() => command.mutate({ do: "stopBench" })}>
          <span>
            Arrêter<span className="max-lg:sr-only"> l’épreuve</span>
          </span>
        </Button>
      )}
      {playing ? (
        !taken && (
          <Button className="border-horizon" onClick={() => command.mutate({ do: "pause" })}>
            Mettre en pause
          </Button>
        )
      ) : (
        <Button look="action" onClick={() => command.mutate({ do: "resume" })}>
          Reprendre
          {embedded && <Kbd className={crowded ? "max-lg:hidden" : "max-md:hidden"}>Échap</Kbd>}
        </Button>
      )}
    </div>
  );
}

/** Sur un téléphone, les pages sont sous le pouce. */
export function BottomBar() {
  return (
    <nav aria-label="Pages" className="grid grid-cols-6 border-t border-horizon bg-sky pb-[env(safe-area-inset-bottom)] sm:hidden">
      {PAGES.map(({ path, name, icon }) => (
        <NavLink
          key={path}
          to={path}
          end={path === "/"}
          className={({ isActive }) =>
            cx("flex h-14 flex-col items-center justify-center gap-1", isActive ? "bg-page text-ink" : "text-sky-ink")
          }
        >
          <Icon name={icon} />
          <span className="text-[0.66rem] leading-none font-[560] [font-stretch:70%]">{name}</span>
        </NavLink>
      ))}
    </nav>
  );
}
