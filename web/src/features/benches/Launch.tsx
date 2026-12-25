import { useMutation } from "@tanstack/react-query";
import { Link } from "react-router";

import { request } from "../../api/http";
import { useLab, useLive, useRuns, useSection } from "../../api/hooks";
import { secondsOf } from "../../api/proposals";
import { sections } from "../../api/sections";
import type { BenchConfig, GameCommand, RunSummary } from "../../api/types";
import { benchKey, estimateSeconds, headlineText, incomplete, objections, playerName } from "../../domain/bench";
import { duration, plural, roughDuration, when } from "../../domain/format";
import { type BenchGroup, rankRuns } from "../../domain/ranking";
import { Button, buttonClass } from "../../ui/Button";
import { Notice } from "../../ui/Notice";

/** Lancer l'épreuve préparée, en sachant qui la passe, combien de temps elle prend et ce qu'il y a à battre. */
export function Launch({ bench }: { bench: BenchConfig }) {
  const { data: runs } = useRuns();
  const same = runs?.filter((run) => benchKey(run.bench) === benchKey(bench)) ?? [];
  return (
    <div className="space-y-6">
      <Start bench={bench} same={same} />
      <Rivals group={rankRuns(same)[0]} known={runs !== undefined} />
    </div>
  );
}

function useStart(bench: BenchConfig) {
  const embedded = useLab().data?.embedded ?? false;
  const disarmed = useLive(({ snapshot }) => snapshot?.bot?.armed === false);
  return useMutation({
    mutationFn: async (oracle: boolean) => {
      const ask = (command: GameCommand) => request<void>("POST", "/api/game", command);
      // Désarmé, le bot verrait passer toute l'épreuve sans que le jeu l'écoute.
      if (disarmed && !oracle) await ask({ do: "arm", with: true });
      await ask({ do: "startBench", with: { bench, oracle } });
      if (embedded) await ask({ do: "resume" });
    },
  });
}

function Start({ bench, same }: { bench: BenchConfig; same: readonly RunSummary[] }) {
  const weapons = useLab().data?.weapons;
  const game = useLive(({ snapshot }) => snapshot !== null);
  const bot = useLive(({ snapshot }) => (snapshot?.bot ? `${snapshot.bot.name} ${snapshot.bot.version}` : null));
  const disarmed = useLive(({ snapshot }) => snapshot?.bot?.armed === false);
  const coming = useLive(({ programs }) => programs?.find(({ state }) => state.kind === "building" || state.kind === "running")?.name ?? null);
  const { value: rules, set: setRules } = useSection(sections.rules);
  const start = useStart(bench);

  const missing = incomplete(bench);
  const issues = rules ? objections(bench, rules, bot !== null || coming !== null) : [];
  const measured = same.map(secondsOf).find((seconds) => seconds !== null);
  const rate = weapons?.find(({ slug }) => slug === bench.weapon)?.shotsPerSecond ?? 1;

  return (
    <section aria-label="Lancer l’épreuve">
      <dl className="space-y-1.5">
        <div className="flex items-baseline justify-between gap-3">
          <dt className="text-sm text-ink-2">Qui la passe</dt>
          <dd className="text-right font-[620]">{!game ? "–" : (bot ?? (coming ? `${coming}, dès qu’il se connecte` : "Toi, à la souris"))}</dd>
        </div>
        <div className="flex items-baseline justify-between gap-3">
          <dt className="text-sm text-ink-2">Durée</dt>
          <dd className="tabular text-right font-[620]">{missing ? "–" : measured ? `${duration(measured)} la dernière fois` : roughDuration(estimateSeconds(bench, rate))}</dd>
        </div>
      </dl>
      {bot && disarmed && <p className="mt-2 text-sm text-ink-2">Il est désarmé : il sera armé au départ.</p>}
      <div className="mt-3 space-y-3 empty:hidden">
        {issues.map(({ text, fix }) => (
          <Notice
            key={text}
            action={
              fix && (
                <Button small onClick={() => rules && setRules({ ...rules, ...fix.rules })}>
                  {fix.label}
                </Button>
              )
            }
          >
            {text}
          </Notice>
        ))}
      </div>
      {!game && <p className="mt-3 text-sm text-ink-2">Aucun jeu ouvert. Prépare l’épreuve si tu veux : elle se lancera d’ici dès qu’AimLabs tournera.</p>}
      {missing && <Notice className="mt-3">{missing}</Notice>}
      <Button
        look="action"
        icon="play"
        className="mt-4 min-h-[2.75rem] w-full text-lg"
        disabled={!game || missing !== null || start.isPending || issues.some(({ blocking }) => blocking)}
        onClick={() => start.mutate(false)}
      >
        Lancer l’épreuve
      </Button>
      <Button className="mt-2 w-full" disabled={!game || missing !== null || start.isPending} onClick={() => start.mutate(true)}>
        Mesurer le plafond
      </Button>
      <p className="mt-1.5 text-xs text-ink-3">Le plafond : le jeu passe l’épreuve lui-même, en sachant tout. On ne peut pas faire mieux avec ces réglages.</p>
      {start.error && <Notice error className="mt-3">{start.error.message}</Notice>}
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
          {[...standings.slice(0, SHOWN), ...(group?.ceiling ? [group.ceiling] : [])].map(({ key, player, runs, median, best }) => (
            <li key={key} className="border-b border-line">
              <Link to={`/resultats/${best.id}`} className="flex items-baseline justify-between gap-3 py-1.5 hover:bg-press">
                <span className="min-w-0 truncate">
                  <span className={player.kind === "oracle" ? "text-ink-2" : "font-[540]"}>{playerName(player)}</span>
                  {player.kind === "bot" && <span className="text-ink-2"> {player.version}</span>}
                  <span className="block text-xs text-ink-3">{runs.length === 1 ? when(best.startedAt) : `médiane de ${plural(runs.length, "résultat")}`}</span>
                </span>
                <span className="tabular font-[620] whitespace-nowrap">{headlineText({ ...best.headline, value: median })}</span>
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
