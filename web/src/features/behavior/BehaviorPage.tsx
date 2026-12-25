import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router";

import { useChooseReference, useDeleteSession, useReference, useSection, useSession, useSessions } from "../../api/hooks";
import { sections } from "../../api/sections";
import type { BehaviorReport, SessionSummary, Stage } from "../../api/types";
import { lacksManner, lacksReactions, sessionPlayer, SOLID_REFERENCE, verdict } from "../../domain/behavior";
import { duration, fixed, plural, when } from "../../domain/format";
import { toggled } from "../../domain/stats";
import { buttonClass, ConfirmButton } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { Icon } from "../../ui/icons";
import { Empty, Notice } from "../../ui/Notice";
import { Switch } from "../../ui/Switch";
import { useBenchNames } from "../results/facts";
import { DelayHistogram } from "./DelayHistogram";
import { MeasureTable } from "./MeasureTable";

/** Les parties enregistrées, et ce que la façon de jouer dit de qui jouait. */
export function BehaviorPage() {
  const { id } = useParams();
  const { data: sessions, error } = useSessions();
  const [first, setFirst] = useState<string | null>(null);
  if (error)
    return (
      <div className="p-6 max-sm:p-4">
        <h1 className="sr-only">Comportement</h1>
        <Empty title="Les parties ne se lisent pas">
          <p>{error.message}</p>
        </Empty>
      </div>
    );
  if (!sessions) return null;
  if (sessions.length === 0) return <NoSessions />;
  // Sur un grand écran, la dernière partie finie s'ouvre d'elle-même, et une nouvelle ne prend pas sa place pendant qu'on
  // la lit ; sur un téléphone, on choisit d'abord.
  const opened = (sessions.find((session) => session.id === first) ?? sessions.find(({ ongoing }) => !ongoing) ?? sessions[0])?.id;
  if (opened !== undefined && opened !== first) setFirst(opened);
  const shown = id ?? opened;
  return (
    <div className="grid gap-px bg-line md:min-h-full md:grid-cols-[22rem_minmax(0,1fr)]">
      <h1 className="sr-only">Comportement</h1>
      <div className={cx("bg-panel", id && "max-md:hidden")}>
        <Sessions sessions={sessions} shown={shown} chosen={id !== undefined} />
      </div>
      <div className={cx("min-w-0 bg-page", !id && "max-md:hidden")}>{shown && <Report key={shown} id={shown} />}</div>
    </div>
  );
}

function Recording() {
  const { value: recording, set, refusal } = useSection(sections.recording);
  if (recording === null) return null;
  return (
    <>
      <Switch label="Enregistrer les parties" help="Souris, clics, ce qui est visible et sous le réticule. Rien de tout cela ne quitte cette machine." checked={recording} onChange={set} />
      {refusal && <Notice error>{refusal}</Notice>}
    </>
  );
}

function NoSessions() {
  return (
    <div className="max-w-[36rem] space-y-6 p-6 max-sm:p-4">
      <h1 className="sr-only">Comportement</h1>
      <Empty title="Aucune partie enregistrée">
        <p>Une partie enregistrée dit si l’on a joué comme une personne ou comme un programme : la vitesse des réactions, le rythme des clics, la façon d’arriver sur la cible.</p>
        <p>Joue quelques minutes dans l’arène, sans bot, pour faire une première référence ; puis avec ton bot, pour comparer.</p>
      </Empty>
      <Recording />
    </div>
  );
}

// ------------------------------------------------------------------------------------------------ la liste

const STAGES: Record<Stage, string> = { showcase: "vitrine", range: "stand", arena: "arène" };

function Sessions({ sessions, shown, chosen: open }: { sessions: readonly SessionSummary[]; shown: string | undefined; chosen: boolean }) {
  const { data: reference } = useReference();
  const choose = useChooseReference();
  const names = useBenchNames();
  const inReference = sessions.filter((session) => session.inReference).map(({ id }) => id);
  return (
    <>
      <div className="space-y-3 border-b border-line p-4">
        <Recording />
        <div className="text-sm">
          <h2 className="text-base">La référence humaine</h2>
          {inReference.length === 0 ? (
            <p className="text-ink-2">Aucune partie cochée : la façon de tirer ne se compare à rien. Coche des parties que tu as jouées toi-même.</p>
          ) : (
            <p className="text-ink-2">
              {plural(inReference.length, "partie cochée", "parties cochées")}
              {reference && `, ${plural(reference.windows, "groupe")} d’appuis. ${reference.windows >= SOLID_REFERENCE ? "Elle est solide." : `Elle est fragile : il en faut ${SOLID_REFERENCE}, joue encore.`}`}
            </p>
          )}
          {choose.error && <Notice error className="mt-1">{choose.error.message}</Notice>}
        </div>
      </div>
      <ul>
        {sessions.map(({ id, startedAt, seconds, stage, weapon, bot, score, inReference: chosen, ongoing }) => (
          <li key={id} className={cx("grid grid-cols-[minmax(0,1fr)_auto] items-center border-b border-line", id === shown ? (open ? "bg-sky" : "md:bg-sky") : "hover:bg-press")}>
            <Link to={`/comportement/${id}`} aria-current={id === shown ? "true" : undefined} className="grid min-w-0 grid-cols-[2.9rem_minmax(0,1fr)] items-center gap-3 py-2 pl-4 focus-visible:outline-offset-[-2px]">
              <span className="figure text-right text-xl">{score === null ? <span className={id === shown ? "text-sky-ink" : "text-ink-3"}>–</span> : fixed(score, 0)}</span>
              <span className="min-w-0">
                <span className="block truncate font-[560]">{sessionPlayer({ bot })}</span>
                <span className={cx("block truncate text-xs", id === shown ? "text-sky-ink" : "text-ink-2")}>
                  {when(startedAt)}, {duration(seconds)}, {STAGES[stage]}, {names.weapon(weapon)}
                </span>
              </span>
            </Link>
            {ongoing ? (
              <span className="flex items-center gap-1.5 px-4 text-xs whitespace-nowrap">
                <span aria-hidden="true" className="size-2 rounded-full bg-kill" />
                en cours
              </span>
            ) : bot === null ? (
              <label className="flex cursor-pointer flex-col items-center gap-0.5 self-stretch px-4 py-2 text-xs">
                <input
                  type="checkbox"
                  checked={chosen}
                  onChange={() => choose.mutate({ sessions: toggled(inReference, id) })}
                  aria-label={`La partie du ${when(startedAt)} fait partie de la référence humaine`}
                  className="size-[1.05rem] accent-focus"
                />
                <span aria-hidden="true" className={id === shown ? "text-sky-ink" : "text-ink-3"}>
                  référence
                </span>
              </label>
            ) : (
              <span />
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

// ------------------------------------------------------------------------------------------------ une partie

function Report({ id }: { id: string }) {
  const { data: report, error } = useSession(id);
  if (error)
    return (
      <div className="p-6 max-sm:p-4">
        <Empty title="Cette partie ne se lit pas" action={<Link className={buttonClass()} to="/comportement">Toutes les parties</Link>}>
          <p>{error.message}</p>
        </Empty>
      </div>
    );
  if (!report) return null;
  const { reactions, measures, likeness } = report;
  const noReactions = lacksReactions(report);
  const noManner = lacksManner(report);
  return (
    <article className="px-6 pb-10 max-sm:px-4">
      <Verdict report={report} />
      <section aria-labelledby="reactions" className="mt-6">
        <SectionHead id="reactions" title="La vitesse des réactions" score={reactions.score} />
        <p className="mb-3 max-w-[46rem] text-sm text-ink-2">
          {reactions.appearances > 0 &&
            `${plural(reactions.appearances, "apparition")}, ${plural(reactions.hit, "touchée")}${reactions.prefired > 0 ? `, dont ${reactions.prefired} par un tir commencé avant, qui ne comptent pas` : ""}. `}
          {noReactions && `Pas de note : ${noReactions}.`}
        </p>
        {reactions.delaysMs.length > 0 && <DelayHistogram reactions={reactions} />}
      </section>
      <section aria-labelledby="manner" className="mt-6">
        <SectionHead id="manner" title="La façon de tirer" score={likeness} />
        <p className="mb-3 max-w-[46rem] text-sm text-ink-2">
          {noManner ? `Pas de note : ${noManner}.` : "Onze mesures, chacune à sa place par rapport à ce que donnent les parties de la référence."}
        </p>
        {measures.some(({ value }) => value !== null) && <MeasureTable measures={measures} />}
      </section>
    </article>
  );
}

function SectionHead({ id, title, score }: { id: string; title: string; score: number | null }) {
  return (
    <div className="flex items-baseline justify-between gap-4">
      <h2 id={id} className="text-lg">
        {title}
      </h2>
      {score !== null && (
        <p className="tabular text-sm text-ink-2">
          <span className="text-lg font-[640] text-ink">{fixed(score, 0)}</span> sur 100
        </p>
      )}
    </div>
  );
}

/** Une personne ou un programme ? La réponse, et où elle tombe entre les deux. */
function Verdict({ report: { session } }: { report: BehaviorReport }) {
  const navigate = useNavigate();
  const remove = useDeleteSession();
  const names = useBenchNames();
  const { id, startedAt, seconds, stage, weapon, shots, hits, score, ongoing, inReference } = session;
  return (
    <header className="border-b border-line pt-5 pb-5">
      <Link to="/comportement" className="mb-1 inline-flex items-center gap-1 text-sm text-ink-2 hover:text-ink max-sm:min-h-11 md:hidden">
        <Icon name="left" /> Toutes les parties
      </Link>
      <div className="flex items-start gap-x-5 gap-y-2 max-sm:flex-wrap">
        {score !== null && (
          <p className="figure min-w-[2ch] text-3xl">
            {fixed(score, 0)}
            <span className="sr-only"> sur 100</span>
          </p>
        )}
        <div className="min-w-0 flex-1">
          <h2 className="text-xl font-[660] [font-stretch:84%]">{verdict(score)}</h2>
          {score === null && <p className="mb-1">Une des deux notes ci-dessous suffirait, et chacune dit ce qui lui manque.</p>}
          <p className="text-sm text-ink-2">
            {sessionPlayer(session)}, {when(startedAt)}, {duration(seconds)}, {STAGES[stage]}, {names.weapon(weapon)}. {plural(shots, "tir")}, {plural(hits, "touche")}.
          </p>
          {score !== null && (
            <div aria-hidden="true" className="mt-3 grid max-w-[40rem] grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 text-sm text-ink-2 max-sm:grid-cols-2">
              <span>un programme</span>
              <div className="relative h-1 bg-line-strong max-sm:order-first max-sm:col-span-2">
                <span className="absolute top-1/2 h-4 w-1.5 -translate-1/2 bg-ink" style={{ left: `${score}%` }} />
              </div>
              <span className="text-right">une personne</span>
            </div>
          )}
        </div>
        {inReference && <p className="max-w-[15rem] text-right text-sm text-ink-3 max-sm:max-w-none max-sm:text-left">Décoche-la de la référence humaine si tu veux la supprimer.</p>}
        {!ongoing && !inReference && (
          <ConfirmButton look="quiet" small icon="trash" confirm="Supprimer pour de bon ?" onConfirm={() => remove.mutate(id, { onSuccess: () => navigate("/comportement") })}>
            Supprimer
          </ConfirmButton>
        )}
      </div>
      {ongoing && <Notice className="mt-3">Cette partie s’enregistre encore : tout ce qui est écrit ici change à mesure qu’on joue.</Notice>}
      {remove.error && <Notice error>{remove.error.message}</Notice>}
    </header>
  );
}
