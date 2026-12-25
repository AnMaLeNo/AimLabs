import { NavLink } from "react-router";

import { useBenchRunning, useCommand, useLab, useLive } from "../api/hooks";
import { clock, fixed, ms } from "../domain/format";
import { Button, ConfirmButton } from "../ui/Button";
import { cx } from "../ui/classes";
import { Icon } from "../ui/icons";
import { Kbd } from "../ui/Kbd";
import { PAGES } from "./pages";

/** Le ciel : la navigation, l'état du jeu, et rendre la main. L'onglet choisi est du sol qui monte. */
export function TopBar() {
  return (
    <header className="flex h-[3.1rem] items-stretch gap-1 border-b-2 border-horizon bg-sky pl-4 max-sm:h-12 max-sm:pl-3">
      <NavLink to="/" className="mr-4 flex items-center gap-2 text-lg font-[720] tracking-[-0.01em] max-lg:mr-2">
        <Icon name="target" />
        <span className="narrow">AimLabs</span>
      </NavLink>
      <nav aria-label="Pages" className="flex items-stretch max-sm:hidden">
        {PAGES.map(({ path, name }) => (
          <NavLink
            key={path}
            to={path}
            end={path === "/"}
            className={({ isActive }) =>
              cx(
                "relative flex items-center px-3 font-[560] transition-colors duration-100 max-lg:px-2",
                isActive ? "top-[2px] bg-page text-ink" : "text-[rgb(200_213_238)] hover:bg-sky-lift hover:text-ink",
              )
            }
          >
            {name}
          </NavLink>
        ))}
      </nav>
      <div className="ml-auto flex min-w-0 items-stretch">
        <GameState />
        <Hand />
      </div>
    </header>
  );
}

function GameState() {
  const connection = useLive((state) => state.connection);
  const game = useLive(({ ready, snapshot }) => (ready ? snapshot !== null : null));
  if (connection === "lost") return <State>Labo injoignable</State>;
  if (game === null) return null;
  return game ? <Pulse /> : <State>Aucun jeu ouvert</State>;
}

function State({ children }: { children: string }) {
  return <p className="flex items-center px-3 text-sm text-ink">{children}</p>;
}

/** Ce qu'on veut savoir d'un coup d'œil, de n'importe quelle page. */
function Pulse() {
  const fps = useLive(({ snapshot }) => Math.round(snapshot?.fps ?? 0));
  const bot = useLive(({ snapshot }) => snapshot?.bot?.name ?? null);
  const armed = useLive(({ snapshot }) => snapshot?.bot?.armed ?? false);
  const total = useLive(({ snapshot }) => (snapshot?.bot?.latency ? ms(snapshot.bot.latency.total) : null));
  const recording = useLive(({ snapshot }) => ((snapshot?.recording ?? 0) < 1 ? null : clock(snapshot?.recording ?? 0)));
  return (
    <dl className="flex items-center gap-4 px-3 text-sm max-md:gap-3 max-md:px-2">
      {recording && (
        <div className="tabular flex items-center gap-1.5 max-md:hidden" title="Cette partie est enregistrée">
          <dt>
            <span aria-hidden="true" className="block size-2 rounded-full bg-kill" />
            <span className="sr-only">Partie enregistrée depuis</span>
          </dt>
          <dd>{recording}</dd>
        </div>
      )}
      <div className="tabular max-lg:hidden">
        <dt className="sr-only">Images par seconde du jeu</dt>
        <dd>{fixed(fps, 0)} i/s</dd>
      </div>
      {bot && (
        <div className="flex items-baseline gap-2">
          <dt className="max-w-[9rem] truncate font-[560]">{bot}</dt>
          <dd className={cx("max-sm:hidden", armed ? "text-tracer" : "text-[rgb(200_213_238)]")}>{armed ? "armé" : "désarmé"}</dd>
          {total && <dd className="tabular">{total}</dd>}
        </div>
      )}
    </dl>
  );
}

/** Qui tient la souris : le jeu, ou l'interface. */
function Hand() {
  const playing = useLive(({ snapshot, connection }) => (connection === "lost" ? null : (snapshot?.playing ?? null)));
  const embedded = useLab().data?.embedded ?? false;
  const command = useCommand();
  // Une épreuve ne se met pas en pause : elle s'arrête, et le bouton est juste en dessous.
  const taken = useBenchRunning();
  if (playing === null) return null;
  return (
    <div className="flex items-center gap-1 px-2">
      {embedded && (
        <ConfirmButton look="quiet" small className="text-[rgb(200_213_238)] max-md:hidden" confirm="Quitter le jeu ?" onConfirm={() => command.mutate({ do: "quit" })}>
          Quitter
        </ConfirmButton>
      )}
      {taken ? null : playing ? (
        <Button className="border-horizon" onClick={() => command.mutate({ do: "pause" })}>
          Mettre en pause
        </Button>
      ) : (
        <Button look="action" onClick={() => command.mutate({ do: "resume" })}>
          Reprendre
          {embedded && <Kbd>Échap</Kbd>}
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
            cx("flex h-14 flex-col items-center justify-center gap-1", isActive ? "bg-page text-ink" : "text-[rgb(200_213_238)]")
          }
        >
          <Icon name={icon} />
          <span className="text-[0.66rem] leading-none font-[560] [font-stretch:70%]">{name}</span>
        </NavLink>
      ))}
    </nav>
  );
}
