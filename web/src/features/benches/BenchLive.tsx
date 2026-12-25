import { type ReactNode } from "react";
import { Link } from "react-router";

import { playerIn } from "../../api/awaited";
import { useCommand, useLive } from "../../api/hooks";
import type { TrailEntry } from "../../api/live";
import type { BenchConfig, BenchStep, GameSnapshot } from "../../api/types";
import { linear } from "../../charts/scale";
import { BENCH_TEXTS, canonical, CASE_TEXTS, type Config, describeBench, describeStep, HEIGHT_NAMES, playerName } from "../../domain/bench";
import { fixed, metres, percent, plain, plural, roughDuration, withUnit } from "../../domain/format";
import { Button, buttonClass } from "../../ui/Button";
import { cx } from "../../ui/classes";
import { Notice } from "../../ui/Notice";
import { Drawing, useSize } from "../../ui/Drawing";
import { useBenchNames } from "../results/facts";

/** L'épreuve pendant qu'elle se passe : où elle en est, ce qui a réussi, essai par essai. */
export function BenchLive() {
  const bench = useLive(({ snapshot }) => snapshot?.bench?.bench ?? null);
  const step = useLive(({ snapshot }) => snapshot?.bench?.step ?? null);
  const progress = useLive(({ snapshot }) => snapshot?.bench?.progress ?? 0);
  const remaining = useLive(({ snapshot }) => {
    const seconds = snapshot?.bench?.remainingSeconds;
    return seconds == null ? null : roughDuration(seconds);
  });
  const done = useLive(({ snapshot }) => snapshot?.bench?.done ?? 0);
  const succeeded = useLive(({ snapshot }) => snapshot?.bench?.succeeded ?? 0);
  const who = useLive(({ snapshot }) => snapshot && whoPlays(snapshot));
  const playing = useLive(({ snapshot }) => snapshot?.playing ?? false);
  const command = useCommand();
  const names = useBenchNames();
  if (!bench || !step) return null;
  // Le jeu ne se met en pause que pour une personne, qui la passe à la souris : il l'attend.
  const paused = step.kind === "settling" && !playing;
  return (
    <div className="px-5 pt-5 pb-10 max-sm:px-4">
      <header className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0">
          <h1 className="text-xl font-[660] [font-stretch:84%]">
            {BENCH_TEXTS[bench.kind].name}
            {who && <span className="ml-2 font-[440] text-ink-2">{who}</span>}
          </h1>
          <p className="text-sm text-ink-2">{describeBench(bench, names)}</p>
        </div>
        <Button icon="stop" disabled={command.isPending} onClick={() => command.mutate({ do: "stopBench" })}>
          Arrêter l’épreuve
        </Button>
      </header>
      {command.error && <Notice error className="mt-3">{command.error.message}</Notice>}

      <div className="mt-6 flex flex-wrap items-end gap-x-12 gap-y-4">
        <BigNumber name="Avancement" value={fixed(progress * 100, 0)} unit="%" />
        <BigNumber name="Réussis" value={fixed(succeeded, 0)} unit={`sur ${done}`} />
        <p className={cx("min-w-0 pb-1 text-lg", step.kind !== "waitingForBot" && "flex-1 basis-[18rem]")} aria-live="polite">
          {paused ? "En attente de toi" : describeStep(step)}
          <span className="tabular block text-sm text-ink-2">
            {paused
              ? `Le jeu est en pause : reprends la partie, l’épreuve ${done === 0 ? "commencera" : "continuera"}.`
              : step.kind === "waitingForBot"
                ? "L’épreuve commencera dès qu’il sera connecté."
                : step.kind === "loading"
                  ? "L’épreuve commencera avec les vrais personnages, pas avec des mannequins."
                  : remaining && `Encore ${remaining}`}
          </span>
        </p>
        {step.kind === "waitingForBot" && (
          <Link to="/" className={buttonClass()}>
            Choisir un bot
          </Link>
        )}
      </div>
      <div role="progressbar" aria-label="Avancement de l’épreuve" aria-valuenow={Math.round(progress * 100)} aria-valuemin={0} aria-valuemax={100} aria-valuetext={percent(progress)} className="mt-4 h-1.5 bg-press">
        <div className="h-full origin-left bg-tracer transition-transform duration-200" style={{ transform: `scaleX(${progress})` }} />
      </div>

      <Trail bench={bench} step={step} done={done} />
    </div>
  );
}

function whoPlays(snapshot: GameSnapshot): string | null {
  const player = playerIn(snapshot);
  if (player === "bot") return snapshot.bot?.name ?? null;
  return player && playerName({ kind: player });
}

function BigNumber({ name, value, unit }: { name: string; value: string; unit: string }) {
  return (
    <div>
      <p className="text-xs text-ink-2">{name}</p>
      <p className="figure tabular text-3xl">
        {value}
        <span className="ml-[0.2em] text-[0.42em] font-[440] text-ink-2">{unit}</span>
      </p>
    </div>
  );
}

function Trail({ bench, step, done }: { bench: BenchConfig; step: BenchStep; done: number }) {
  const trail = useLive((state) => state.trail);
  const ordered = canonical(bench);
  const unseen = done - trail.length;
  return (
    <section aria-label="Les essais déjà passés" className="mt-7">
      <p className="mb-3 flex flex-wrap gap-x-5 text-sm text-ink-2">
        <Key>
          <circle cx="8" cy="8" r="4.5" fill="var(--color-ink)" />
        </Key>
        réussi
        <Key>
          <circle cx="8" cy="8" r="4" fill="none" stroke="var(--color-ink-3)" strokeWidth="1.5" />
        </Key>
        raté
        <Key>
          <circle cx="8" cy="8" r="4" fill="none" stroke="var(--color-tracer)" strokeWidth="2" />
        </Key>
        en cours
        {unseen > 0 && <span className="text-ink-3">{plural(unseen, "essai est passé", "essais sont passés")} sans que cette page les voie.</span>}
      </p>
      {ordered.kind === "crossing" && <CrossingTrail bench={ordered} trail={trail} step={step} />}
      {ordered.kind === "situations" && (
        <TrialRows
          rows={ordered.cases.map((name) => ({
            key: name,
            name: CASE_TEXTS[name].name,
            count: ordered.trials,
            trail: trail.filter((entry) => entry.step.kind === "situation" && entry.step.case === name),
            current: step.kind === "situation" && step.case === name,
          }))}
        />
      )}
      {ordered.kind === "aim" && (
        <TrialRows
          rows={[
            { key: "acquisition", name: "Rejoindre la cible", count: ordered.acquisitions, trail: trail.filter(({ step: { kind } }) => kind === "acquisition"), current: step.kind === "acquisition" },
            ...ordered.trackingSpeeds.map((speed) => ({
              key: String(speed),
              name: `Suivre à ${withUnit(plain(speed), "m/s")}`,
              count: 0,
              trail: trail.filter((entry) => entry.step.kind === "tracking" && entry.step.speed === speed),
              current: step.kind === "tracking" && step.speed === speed,
            })),
          ]}
        />
      )}
    </section>
  );
}

function Key({ children }: { children: ReactNode }) {
  return (
    <Drawing width={16} height={16} aria-hidden="true" className="-mr-3.5 self-center">
      {children}
    </Drawing>
  );
}

const PLOT = { top: 8, bottom: 18, left: 30 };

/** Une case par distance : la vitesse de chaque passage dans l'ordre. On voit la recherche se resserrer sur la limite. */
function CrossingTrail({ bench, trail, step }: { bench: Config<"crossing">; trail: readonly TrailEntry[]; step: BenchStep }) {
  const plots = bench.heights.flatMap((height) => bench.distances.map((distance) => ({ height, distance })));
  const range: [number, number] = bench.speeds.kind === "limit" ? [bench.speeds.slowest, bench.speeds.fastest] : [bench.speeds.speed / 2, bench.speeds.speed * 2];
  return (
    <div className="grid grid-cols-[repeat(auto-fit,minmax(15rem,1fr))] gap-x-6 gap-y-5">
      {plots.map(({ height, distance }) => {
        const own = trail.flatMap((entry) => (entry.step.kind === "crossing" && entry.step.height === height && entry.step.distance === distance ? [{ speed: entry.step.speed, success: entry.success }] : []));
        const current = step.kind === "crossing" && step.height === height && step.distance === distance ? step.speed : null;
        return (
          <figure key={`${height}-${distance}`} className={cx(own.length === 0 && current === null && "opacity-50")}>
            <figcaption className="tabular mb-1 flex justify-between text-sm">
              <span className="font-[560]">
                {metres(distance)}
                {bench.heights.length > 1 && `, ${HEIGHT_NAMES[height]}`}
              </span>
              {own.length > 0 && (
                <span className="text-ink-2">
                  {own.filter(({ success }) => success).length} sur {own.length}
                </span>
              )}
            </figcaption>
            <SpeedPlot points={own} current={current} count={bench.speeds.passes} range={range} />
          </figure>
        );
      })}
    </div>
  );
}

function SpeedPlot({ points, current, count, range }: { points: readonly { speed: number; success: boolean }[]; current: number | null; count: number; range: [number, number] }) {
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const x = linear([0, Math.max(1, count - 1)], [PLOT.left + 8, Math.max(PLOT.left + 9, width - 8)]);
  const up = linear([Math.log(range[0]), Math.log(range[1])], [height - PLOT.bottom, PLOT.top]);
  const y = (speed: number) => up(Math.log(Math.min(range[1], Math.max(range[0], speed))));
  const marks = [0.5, 1, 2, 5, 10, 20, 50, 100, 200].filter((mark) => mark >= range[0] && mark <= range[1]);
  return (
    <div ref={ref} className="h-[clamp(11rem,42vh,30rem)] max-sm:h-[11rem]">
      {width > 0 && (
        <Drawing width={width} height={height} aria-hidden="true" className="tabular text-xs">
          {marks.map((mark) => (
            <g key={mark}>
              <path d={`M${PLOT.left} ${Math.round(y(mark)) + 0.5}H${width}`} stroke="var(--color-line)" />
              <text x={PLOT.left - 6} y={y(mark)} textAnchor="end" dominantBaseline="central" className="fill-ink-3">
                {plain(mark)}
              </text>
            </g>
          ))}
          <text x={width} y={height - 3} textAnchor="end" className="fill-ink-3">
            {count} passages, vitesse en m/s
          </text>
          {points.map(({ speed, success }, index) => (
            <Dot key={index} x={x(index)} y={y(speed)} success={success} />
          ))}
          {current !== null && <circle cx={x(points.length)} cy={y(current)} r="4.5" fill="none" stroke="var(--color-tracer)" strokeWidth="2" />}
        </Drawing>
      )}
    </div>
  );
}

function Dot({ x, y, success }: { x: number; y: number; success: boolean }) {
  return success ? <circle cx={x} cy={y} r="4.5" fill="var(--color-ink)" stroke="var(--color-page)" strokeWidth="1.5" /> : <circle cx={x} cy={y} r="3.6" fill="var(--color-page)" stroke="var(--color-ink-3)" strokeWidth="1.5" />;
}

interface TrialRow {
  key: string;
  name: string;
  /** Combien d'essais sont prévus. Zéro : on ne le sait pas. */
  count: number;
  trail: readonly TrailEntry[];
  current: boolean;
}

function TrialRows({ rows }: { rows: readonly TrialRow[] }) {
  return (
    <ul className="max-w-[58rem] border-t border-line">
      {rows.map(({ key, name, count, trail, current }) => {
        const places = Math.max(count, trail.length + (current ? 1 : 0));
        return (
          <li key={key} className="grid grid-cols-[14rem_minmax(0,1fr)_auto] items-center gap-4 border-b border-line py-1.5 max-md:grid-cols-[minmax(0,1fr)_auto]">
            <span className={cx("truncate", current ? "font-[620]" : trail.length === 0 && "text-ink-3")}>{name}</span>
            <span className="flex flex-wrap gap-y-1 max-md:order-3 max-md:col-span-2">
              {Array.from({ length: places }, (_, index) => {
                const entry = trail[index];
                return (
                  <Drawing key={index} width={17} height={16} aria-hidden="true">
                    {entry ? (
                      <Dot x={8} y={8} success={entry.success} />
                    ) : current && index === trail.length ? (
                      <circle cx="8" cy="8" r="4.5" fill="none" stroke="var(--color-tracer)" strokeWidth="2" />
                    ) : (
                      <circle cx="8" cy="8" r="1.5" fill="var(--color-line-strong)" />
                    )}
                  </Drawing>
                );
              })}
            </span>
            <span className="tabular text-sm text-ink-2">
              {trail.filter(({ success }) => success).length} sur {trail.length}
            </span>
          </li>
        );
      })}
    </ul>
  );
}
