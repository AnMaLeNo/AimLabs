import { Link } from "react-router";

import { useBenchPlan, useCommand, useLive, useLiveStore, useRuns, useSection } from "../../api/hooks";
import { botParam, sections } from "../../api/sections";
import type { BenchConfig, BenchPlayer, RunSummary } from "../../api/types";
import { benchKey, headlineText, playerName } from "../../domain/bench";
import { duration, plain, plural, roughDuration, when } from "../../domain/format";
import { type Objection, objections } from "../../domain/obstacles";
import { type BenchGroup, rankRuns, whyStopped } from "../../domain/ranking";
import { Button, buttonClass } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { Notice } from "../../ui/Notice";
import { Segmented } from "../../ui/Segmented";
import type { Aimer } from "./useDraft";

interface LaunchProps {
  bench: BenchConfig;
  /** Qui passe une épreuve de visée. Les autres sont toujours pour un bot. */
  aimer: Aimer;
  onAimer(aimer: Aimer): void;
  onStarted(): void;
}

/** Lancer l'épreuve préparée, en sachant qui la passe, combien de temps elle prend et ce qu'il y a à battre. */
export function Launch({ bench, aimer, onAimer, onStarted }: LaunchProps) {
  const { data: runs } = useRuns();
  const same = runs?.filter((run) => benchKey(run.bench) === benchKey(bench)) ?? [];
  return (
    <div className="space-y-6">
      <LastStop />
      <Start bench={bench} same={same} aimer={aimer} onAimer={onAimer} onStarted={onStarted} />
      <Rivals group={rankRuns(same)[0]} known={runs !== undefined} />
    </div>
  );
}

/** La dernière épreuve n'est pas allée au bout, et ce n'est pas la personne qui l'a voulu. */
function LastStop() {
  const stopped = useLive(({ snapshot }) => snapshot?.stopped ?? null);
  if (!stopped || stopped.why.kind === "stopped") return null;
  return (
    <Notice
      action={
        stopped.run && (
          <Link className={buttonClass("plain", true)} to={`/resultats/${stopped.run}`}>
            Voir ce qu’elle a mesuré
          </Link>
        )
      }
    >
      {whyStopped(stopped.why)}
    </Notice>
  );
}

function Start({ bench, same, aimer, onAimer, onStarted }: LaunchProps & { same: readonly RunSummary[] }) {
  const { plan, refusal } = useBenchPlan(bench);
  const game = useLive(({ snapshot }) => snapshot !== null);
  const bot = useLive(({ snapshot }) => (snapshot?.bot ? `${snapshot.bot.name} ${snapshot.bot.version}` : null));
  const disarmed = useLive(({ snapshot }) => snapshot?.bot?.armed === false);
  const coming = useLive(({ programs }) => programs?.find(({ state }) => state.kind === "building" || state.kind === "running")?.name ?? null);
  const { value: rules, set: setRules } = useSection(sections.rules);
  const params = useLive(({ snapshot }) => snapshot?.bot?.params ?? null);
  const values = useLive(({ snapshot }) => snapshot?.bot?.values ?? null);
  const live = useLiveStore();
  const command = useCommand();
  /** Dans la fenêtre du jeu, lancer une épreuve cache la page aussitôt : c'est le jeu qui en montre le déroulement. */
  const start = (player: BenchPlayer) => {
    onStarted();
    command.mutate({ do: "startBench", with: { bench, player } });
  };

  const player = bench.kind === "aim" ? aimer : "bot";
  const issues = rules ? objections(bench, rules, player, params && values && { params, values }) : [];
  const lift = ({ fix }: Objection) => ("param" in fix ? live.change(botParam(fix.param), true) : rules && setRules({ ...rules, ...fix.rules }));
  const measured = same.find((run) => !run.interrupted && run.player.kind === player)?.seconds;

  return (
    <section aria-label="Lancer l’épreuve">
      {bench.kind === "aim" && (
        <Segmented
          label="Qui passe l’épreuve"
          fill
          className="mb-3"
          value={aimer}
          options={[
            { value: "bot", label: "Un bot" },
            { value: "human", label: "Toi, à la souris" },
          ]}
          onChange={onAimer}
        />
      )}
      <dl className="space-y-1.5">
        <div className="flex items-baseline justify-between gap-3">
          <dt className="shrink-0 text-sm text-ink-2">Qui la passe</dt>
          <dd className="min-w-0 text-right font-[620] wrap-anywhere">{player === "human" ? "Toi, à la souris" : !game ? "–" : (bot ?? (coming ? `${coming}, dès qu’il se connecte` : "Le premier bot qui se connecte"))}</dd>
        </div>
        <div className="flex items-baseline justify-between gap-3">
          <dt className="text-sm text-ink-2">Essais</dt>
          <dd className="tabular text-right font-[620]">{plan ? plain(plan.trials) : "–"}</dd>
        </div>
        <div className="flex items-baseline justify-between gap-3">
          <dt className="text-sm text-ink-2">Durée</dt>
          <dd className="tabular text-right font-[620]">{!plan ? "–" : measured ? `${duration(measured)} la dernière fois` : roughDuration(plan.seconds)}</dd>
        </div>
      </dl>
      {player === "bot" && bot && disarmed && <p className="mt-2 text-sm text-ink-2">Il est désarmé : le jeu l’arme le temps de l’épreuve.</p>}
      {game && !bot && player === "bot" && !coming && (
        <Notice className="mt-3" action={<Link className={buttonClass("plain", true)} to="/">Choisir un bot</Link>}>
          Aucun bot n’est connecté. L’épreuve l’attendra.
        </Notice>
      )}
      <div className="mt-3 space-y-3 empty:hidden">
        {issues.map((issue) => (
          <Notice
            key={issue.text}
            action={
              <Button small onClick={() => lift(issue)}>
                {issue.fix.label}
              </Button>
            }
          >
            {issue.text}
          </Notice>
        ))}
      </div>
      {!game && <p className="mt-3 text-sm text-ink-2">Aucun jeu ouvert. Prépare l’épreuve si tu veux : elle se lancera d’ici dès qu’AimLabs tournera.</p>}
      {refusal && <Notice className="mt-3">{refusal}</Notice>}
      <Button
        look="action"
        icon="play"
        className="mt-4 min-h-[2.75rem] w-full text-lg"
        disabled={!game || refusal !== null || command.isPending || issues.some(({ blocking }) => blocking)}
        onClick={() => start(player)}
      >
        Lancer l’épreuve
      </Button>
      <Button className="mt-2 w-full" disabled={!game || refusal !== null || command.isPending} onClick={() => start("oracle")}>
        Mesurer le plafond
      </Button>
      <p className="mt-1.5 text-xs text-ink-3">Le plafond : le jeu passe l’épreuve lui-même, en sachant tout. On ne peut pas faire mieux avec ces réglages.</p>
      {command.error && <Notice error className="mt-3">{command.error.message}</Notice>}
    </section>
  );
}

const SHOWN = 6;

/** Ce qui a déjà été obtenu avec ces réglages, exactement. */
function Rivals({ group, known }: { group: BenchGroup | undefined; known: boolean }) {
  if (!known) return null;
  const standings = group?.standings ?? [];
  return (
    <section aria-labelledby="rivals">
      <h2 id="rivals" className="text-base">
        Avec ces réglages, exactement
      </h2>
      {standings.length === 0 && !group?.ceiling ? (
        <p className="mt-1 text-sm text-ink-2">Aucun résultat : celui-ci sera le premier. Change un seul réglage et c’est une autre épreuve.</p>
      ) : (
        <ol className="mt-1.5 border-t border-line-strong">
          {[...standings.slice(0, SHOWN), ...(group?.ceiling ? [group.ceiling] : [])].map(({ key, player, runs, latest, median, traits }) => (
            <li key={key} className="border-b border-line">
              <Link to={`/resultats/${latest.id}`} className="flex items-baseline justify-between gap-3 py-1.5 hover:bg-press">
                <span className="min-w-0">
                  <span className={cx("block truncate", player.kind === "oracle" ? "text-ink-2" : "font-[540]")}>
                    {playerName(player)}
                    {player.kind === "bot" && <span className="font-[420] text-ink-2"> {player.version}</span>}
                  </span>
                  <span className="line-clamp-3 text-xs text-ink-3">{[runs.length === 1 ? when(latest.startedAt) : `médiane de ${plural(runs.length, "résultat")}`, ...traits].join(", ")}</span>
                </span>
                <span className="tabular font-[620] whitespace-nowrap">{headlineText({ ...latest.headline, value: median })}</span>
              </Link>
            </li>
          ))}
        </ol>
      )}
      {standings.length > SHOWN && (
        <Link to="/resultats" className={`${buttonClass("quiet", true)} mt-1 -ml-2`}>
          Voir tout le classement
        </Link>
      )}
    </section>
  );
}
