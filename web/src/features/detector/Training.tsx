import { type FormEvent, useId, useState } from "react";

import { useLive, useStartTraining, useStopTraining } from "../../api/hooks";
import type { ModelInfo, TrainingRequest, TrainingStatus } from "../../api/types";
import { Figure } from "../../charts/Figure";
import { linear, niceTop, ticks } from "../../charts/scale";
import { useActive } from "../../charts/useActive";
import { duration, fixed, percent, plain, withUnit } from "../../domain/format";
import { Button } from "../../ui/Button";
import { Notice } from "../../ui/Notice";
import { NumberField } from "../../ui/NumberField";
import { Picker } from "../../ui/Picker";
import { Drawing, pointIn, rem, useSize } from "../../ui/Drawing";
import { LogView } from "../../ui/LogView";

const SCRATCH = "";
/** Ce que le labo accepte : le nom devient celui d'un fichier. */
const NAME = /^[A-Za-z0-9][\w-]{0,63}$/;

const ASKED = "aimlabs.entrainement";

/** Le dernier entraînement demandé d'ici, s'il n'a pas donné son modèle : redemandé à l'identique, il reprend où il en était. */
function lastAsked(models: readonly ModelInfo[]): TrainingRequest | null {
  try {
    const asked = JSON.parse(localStorage.getItem(ASKED) ?? "null") as TrainingRequest | null;
    const known = (name: string) => models.some(({ id }) => id === name);
    if (!asked || (!known(asked.name) && (asked.from === null || known(asked.from)))) return asked;
    localStorage.removeItem(ASKED);
  } catch {
    // Rien de lisible n'a été gardé.
  }
  return null;
}

/** Apprendre un nouveau modèle, d'ici. `fallen` : celui qui vient de tomber. */
export function TrainingForm({ models, fallen }: { models: readonly ModelInfo[]; fallen: TrainingRequest | null }) {
  const id = useId();
  const start = useStartTraining();
  const [unfinished] = useState(() => fallen ?? lastAsked(models));
  const [name, setName] = useState(unfinished?.name ?? "");
  const [steps, setSteps] = useState(unfinished?.steps ?? 20_000);
  const [from, setFrom] = useState(unfinished ? (unfinished.from ?? SCRATCH) : (models[0]?.id ?? SCRATCH));
  const wanted = name.trim();
  const resumes = unfinished !== null && wanted === unfinished.name && steps === unfinished.steps && from === (unfinished.from ?? SCRATCH);
  const problem = !NAME.test(wanted)
    ? "Des lettres sans accent, des chiffres, des tirets et des soulignés seulement."
    : // Deux fichiers qui ne diffèrent que par la casse n'en font qu'un sur un Mac ou sous Windows.
      models.some(({ id }) => id.toLowerCase() === wanted.toLowerCase())
      ? "Il y a déjà un modèle de ce nom."
      : null;

  function submit(event: FormEvent) {
    event.preventDefault();
    const request = { name: wanted, steps, from: from === SCRATCH ? null : from };
    localStorage.setItem(ASKED, JSON.stringify(request));
    start.mutate(request);
  }

  return (
    <form onSubmit={submit} className="space-y-3">
      <div>
        <label htmlFor={id} className="mb-0.5 block text-xs text-ink-2">
          Nom du nouveau modèle
        </label>
        <input
          id={id}
          value={name}
          onChange={(event) => setName(event.target.value)}
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="loin-v3"
          aria-invalid={wanted !== "" && problem !== null}
          className="h-[1.95rem] w-full rounded-sm border border-line-strong bg-page px-2.5 font-[540] placeholder:text-ink-3 focus:border-focus focus:outline-none max-sm:h-11"
        />
        {wanted !== "" && problem && <p className="mt-1 text-sm text-kill-ink">{problem}</p>}
      </div>
      <Picker
        label="Partir de"
        value={from}
        groups={[{ items: [{ value: SCRATCH, label: "Zéro" }, ...models.map((model) => ({ value: model.id, label: model.id }))] }]}
        columns={3}
        onChange={setFrom}
      />
      <NumberField label="Pas d’entraînement" value={steps} min={1000} max={1_000_000} step={1000} onChange={setSteps} />
      <p className="text-sm text-ink-3">
        {resumes ? "Le dernier que tu as demandé n’est pas allé au bout. Relancé tel quel, il reprend où il en était ; change un réglage et il repart du début." : "Partir d’un modèle existant demande bien moins de pas que partir de zéro."}
      </p>
      <Button type="submit" look="action" icon="play" className="w-full" disabled={problem !== null || start.isPending}>
        {resumes ? "Reprendre l’entraînement" : "Lancer l’entraînement"}
      </Button>
      {start.error && <Notice error>{start.error.message}</Notice>}
    </form>
  );
}

/** L'entraînement pendant qu'il tourne : où il en est, et son erreur qui descend. */
export function TrainingLive({ training }: { training: TrainingStatus }) {
  const stop = useStopTraining();
  const { request, state, step, stepsPerSecond, loss } = training;
  const failure = state.kind === "failed" ? state.why : null;
  const left = stepsPerSecond > 0 ? (request.steps - step) / stepsPerSecond : null;
  return (
    <section aria-labelledby="training" className="border-b border-line pb-5">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div>
          <h2 id="training" className="text-lg">
            {failure ? "L’entraînement de" : state.kind === "building" ? "Il se compile :" : step === 0 ? "Il se prépare :" : "Il apprend :"} {request.name}
            {failure && " s’est arrêté"}
          </h2>
          <p className="tabular text-sm text-ink-2">
            {request.from ? `Parti de ${request.from}. ` : "Parti de zéro. "}
            {state.kind === "building" || (step === 0 && !failure)
              ? "La première fois, cela prend quelques minutes."
              : `${plain(step, 0)} pas sur ${plain(request.steps, 0)}${failure ? "" : `, ${withUnit(fixed(stepsPerSecond, 0), "pas/s")}${left === null ? "" : `, encore ${duration(left)}`}`}.`}
          </p>
        </div>
        {failure ? (
          <Button onClick={() => stop.mutate()}>Fermer</Button>
        ) : (
          <Button icon="stop" title="Redemandé à l’identique, il reprendra où il en est" onClick={() => stop.mutate()}>
            Arrêter
          </Button>
        )}
      </div>
      {failure && <Failure text={failure} />}
      {stop.error && <Notice error className="mt-2">{stop.error.message}</Notice>}
      <div role="progressbar" aria-label="Avancement de l’entraînement" aria-valuenow={Math.round((step / request.steps) * 100)} aria-valuemin={0} aria-valuemax={100} aria-valuetext={percent(step / request.steps)} className="my-3 h-1.5 bg-press">
        <div className="h-full origin-left bg-horizon transition-transform duration-300" style={{ transform: `scaleX(${step / request.steps})` }} />
      </div>
      {loss.length > 1 && <LossCurve loss={loss} steps={request.steps} />}
      <TrainingLog open={failure !== null || step === 0} />
    </section>
  );
}

/** Ce que l'entraînement écrit. Avant le premier pas, c'est la seule chose qui bouge : on le montre d'office. */
function TrainingLog({ open }: { open: boolean }) {
  const lines = useLive((state) => state.trainingLog);
  const [chosen, setChosen] = useState<boolean | null>(null);
  const shown = chosen ?? open;
  return (
    <div className="mt-3">
      <Button look="quiet" small aria-expanded={shown} onClick={() => setChosen(!shown)} className="-ml-2">
        {shown ? "Cacher le journal" : "Voir le journal"}
      </Button>
      {shown && (
        <LogView label="Journal de l’entraînement" lines={lines} className="mt-1 max-h-[16rem] border border-line">
          Rien n’est écrit pour l’instant.
        </LogView>
      )}
    </div>
  );
}

/** Une phrase, puis les dernières lignes que l'entraînement a écrites. */
function Failure({ text }: { text: string }) {
  const [sentence, ...lines] = text.split("\n");
  return (
    <Notice error className="mt-2">
      {sentence}
      {lines.length > 0 && <pre className="mt-1 max-h-40 overflow-auto font-mono text-xs whitespace-pre-wrap text-ink-2">{lines.join("\n")}</pre>}
    </Notice>
  );
}

const HEIGHT = 190;
const PLOT = { left: 34, top: 8, bottom: 22 };

/** L'erreur saute d'un pas à l'autre : la moyenne de chaque point et de ses voisins, elle, se lit. */
function smooth(loss: readonly (readonly [number, number])[]): number[] {
  const widest = Math.max(1, Math.round(loss.length / 30));
  return loss.map((_, index) => {
    const reach = Math.min(widest, index, loss.length - 1 - index);
    const around = loss.slice(index - reach, index + reach + 1);
    return around.reduce((sum, [, value]) => sum + value, 0) / around.length;
  });
}

function LossCurve({ loss, steps }: { loss: readonly [number, number][]; steps: number }) {
  const [ref, { width }] = useSize<HTMLDivElement>();
  const { active, read, area } = useActive(loss.length);
  const averages = smooth(loss);
  const top = niceTop(Math.max(...averages) * 1.1, 4);
  const x = linear([0, steps], [PLOT.left, Math.max(PLOT.left + 1, width - 12)]);
  const y = linear([0, top], [HEIGHT - PLOT.bottom, PLOT.top]);
  const path = (values: readonly number[]) => values.map((value, index) => `${index === 0 ? "M" : "L"}${x(loss[index]?.[0] ?? 0).toFixed(1)} ${Math.max(PLOT.top, y(value)).toFixed(1)}`).join("");
  const index = active ?? loss.length - 1;
  const at = loss[index]?.[0] ?? 0;
  const average = averages[index] ?? 0;
  return (
    <Figure title="L’erreur au fil des pas" note="Tant qu’elle descend, il apprend encore." readout={`Au pas ${plain(at, 0)} : ${fixed(average, 3)}.`}>
      <div
        ref={ref}
        role="group"
        aria-label={`Erreur, de ${fixed(averages[0] ?? 0, 2)} à ${fixed(averages.at(-1) ?? 0, 2)}`}
        {...area}
        onPointerMove={(event) => {
          const step = linear([PLOT.left, Math.max(PLOT.left + 1, width - 12)], [0, steps])(pointIn(event).left);
          const next = loss.findIndex(([known]) => known >= step);
          read(next < 0 ? loss.length - 1 : next);
        }}
        style={{ height: rem(HEIGHT) }}
      >
        {width > 0 && (
          <Drawing width={width} height={HEIGHT} aria-hidden="true" className="tabular text-xs">
            {ticks(0, top, 4).map((mark) => (
              <g key={mark}>
                <path d={`M${PLOT.left} ${Math.round(y(mark)) + 0.5}H${width - 12}`} stroke={mark === 0 ? "var(--color-line-strong)" : "var(--color-line)"} />
                <text x={PLOT.left - 6} y={y(mark)} textAnchor="end" dominantBaseline="central" className="fill-ink-3">
                  {plain(mark)}
                </text>
              </g>
            ))}
            {ticks(0, steps, Math.min(6, width / 70)).map((mark) => (
              <text key={mark} x={x(mark)} y={HEIGHT - 5} textAnchor={mark === steps ? "end" : "middle"} className="fill-ink-3">
                {plain(mark, 0)}
              </text>
            ))}
            <path d={path(loss.map(([, value]) => value))} stroke="var(--color-horizon)" strokeOpacity="0.35" fill="none" />
            <path d={path(averages)} stroke="var(--color-horizon)" strokeWidth="2" strokeLinejoin="round" fill="none" />
            {active !== null && <path d={`M${x(at)} ${PLOT.top}V${HEIGHT - PLOT.bottom}`} stroke="var(--color-ink-3)" />}
            <circle cx={x(at)} cy={y(average)} r="4.5" fill="var(--color-ink)" stroke="var(--color-page)" strokeWidth="2" />
          </Drawing>
        )}
      </div>
    </Figure>
  );
}
