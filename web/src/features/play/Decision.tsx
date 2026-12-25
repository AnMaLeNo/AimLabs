import { useState } from "react";

import { useBenchRunning, useCommand, useLive, useLiveStore } from "../../api/hooks";
import type { Latency } from "../../api/types";
import { fixed, ms, percent, plural } from "../../domain/format";
import { Button } from "../../ui/Button";
import { usePaced } from "../../ui/usePaced";
import { Drawing, useSize } from "../../ui/Drawing";

/** Le trajet d'une décision, posé sur une règle graduée en millisecondes, puis ce que les tirs ont donné. */
export function Decision() {
  const latency = usePaced(({ snapshot }) => snapshot?.bot?.latency ?? null, 250);
  const fps = usePaced(({ snapshot }) => snapshot?.fps ?? 0, 1000);
  return (
    <section aria-label="Le trajet d’une décision" className="flex items-stretch gap-6 bg-panel px-4 py-2.5 max-md:order-2 max-md:flex-wrap max-md:gap-x-6 max-md:gap-y-3">
      {latency ? (
        <>
          <div className="w-[8.6rem] shrink-0">
            <p className="text-xs text-ink-2">Une décision</p>
            <p className="figure tabular text-3xl">
              {fixed(latency.total, latency.total < 100 ? 1 : 0)}
              <span className="ml-[0.15em] text-[0.42em] font-[440] text-ink-2">ms</span>
            </p>
            <p className="tabular mt-1 text-xs text-ink-2">
              <span className="max-md:hidden">{plural((latency.total * fps) / 1000, "image", "images", 1)} du jeu</span>
              <span className="whitespace-nowrap md:hidden">9 fois sur 10, sous {ms(latency.totalP90)}</span>
            </p>
          </div>
          <LatencyRuler latency={latency} />
          <LastMinute />
        </>
      ) : (
        <div className="flex min-h-[4.6rem] flex-1 items-center text-sm text-ink-2">
          <p className="max-w-[34rem]">Avec un bot connecté, le temps entre une image et la commande qu’elle a causée se lira ici : la capture, le transport, sa réflexion.</p>
        </div>
      )}
      <Counters />
    </section>
  );
}

const RULER_TOPS = [4, 6, 8, 12, 20, 30, 50, 80, 120, 200, 400];

/** Le bout de la règle : assez loin pour le neuvième décile, et il ne change pas pour un rien. */
function useTop(needed: number): number {
  const fit = RULER_TOPS.find((candidate) => candidate >= needed) ?? needed;
  const [top, setTop] = useState(fit);
  if (needed > top || needed < top * 0.55) {
    if (fit !== top) setTop(fit);
    return fit;
  }
  return top;
}

const STAGES = [
  { key: "capture", name: "Capture", color: "var(--color-capture)" },
  { key: "transport", name: "Transport", color: "var(--color-transport)" },
  { key: "think", name: "Réflexion", color: "var(--color-think)" },
] as const;

const BAR = { top: 24, height: 12 };
const AXIS = 46;

function LatencyRuler({ latency }: { latency: Latency }) {
  const [ref, { width }] = useSize<HTMLDivElement>();
  const top = useTop(latency.totalP90 * 1.16);
  const x = (value: number) => (value / top) * Math.max(1, width - 14);
  const step = [1, 2, 5, 10, 20, 50, 100].find((candidate) => x(candidate) > 34) ?? 100;
  const fine = step === 1 ? 5 : 2;
  const marks = Array.from({ length: Math.floor((top / step) * fine + 1e-6) + 1 }, (_, index) => ({ at: (index * step) / fine, named: index % fine === 0 }));

  // Chaque étape porte son nom au-dessus d'elle ; une étape trop courte pousse le nom de la suivante.
  let start = 0;
  let free = 0;
  const flag = (key: string, text: string, color: string, length: number) => {
    const from = x(start);
    start += length;
    const at = Math.max(from, free);
    const wide = text.length * 6.1 + 16;
    free = at + wide;
    return { key, color, text, from, to: x(start), at, wide };
  };
  const flags = [
    ...STAGES.map(({ key, name, color }) => flag(key, `${name} ${fixed(latency[key], 1)}`, color, latency[key])),
    flag("applied", width > 460 ? "Commande appliquée" : "", "var(--color-tracer)", 0),
  ];
  // Quand la capture prend presque tout, les suivantes se serrent au bout de la règle : leurs noms reculent pour y tenir.
  let end = width + 16;
  for (const one of flags.toReversed()) {
    if (one.text !== "") one.at = Math.min(one.at, Math.max(0, end - one.wide));
    end = one.at;
  }
  const slow = x(latency.totalP90);

  return (
    <div ref={ref} className="min-w-0 flex-1 max-md:order-last max-md:basis-full">
      {width > 0 && (
        <Drawing
          width={width}
          height={64}
          className="tabular overflow-visible text-xs"
          role="img"
          aria-label={`Capture ${ms(latency.capture)}, transport ${ms(latency.transport)}, réflexion ${ms(latency.think)}. Total ${ms(latency.total)}, neuf fois sur dix sous ${ms(latency.totalP90)}.`}
        >
          {flags.map(({ key, color, text, from, to, at }) => (
            <g key={key}>
              {to > from && <rect x={from} y={BAR.top} width={Math.max(1.5, to - from - 2)} height={BAR.height} fill={color} />}
              <path d={`M${from + 0.5} ${to > from ? BAR.top - 2 : AXIS}V${text === "" ? BAR.top - 6 : at === from ? 5 : `18H${at + 0.5}V5`}`} stroke={color} strokeWidth={to > from ? 1 : 2} fill="none" />
              <text x={at + 5} y="13" className="fill-ink">
                {text}
              </text>
            </g>
          ))}
          <path d={`M${slow} ${BAR.top - 2}V${AXIS}`} stroke="var(--color-ink-2)" strokeWidth="1.5" strokeDasharray="4 3" />
          {slow + 160 < width && (
            <text x={slow + 6} y={BAR.top + 10} className="fill-ink-2">
              9 fois sur 10, sous {ms(latency.totalP90)}
            </text>
          )}
          <path d={`M0 ${AXIS + 0.5}H${x(top)}`} stroke="var(--color-line-strong)" />
          {marks.map(({ at, named }) => (
            <g key={at}>
              <path d={`M${x(at) + 0.5} ${AXIS}v${named ? 6 : 3}`} stroke="var(--color-line-strong)" />
              {named && (
                <text x={x(at)} y={AXIS + 17} textAnchor={at === 0 ? "start" : "middle"} className="fill-ink-3">
                  {at === 0 ? "0 ms" : at}
                </text>
              )}
            </g>
          ))}
        </Drawing>
      )}
    </div>
  );
}

const MINUTE = { width: 176, height: 40, milliseconds: 60_000 };

/** Le total depuis une minute : on voit ce qu'un réglage vient de changer. */
function LastMinute() {
  const live = useLiveStore();
  const points = usePaced(() => live.latencies.length, 500) && live.latencies;
  if (!points || points.length < 2) return null;
  const now = points.at(-1)?.at ?? 0;
  const values = points.flatMap(({ latency }) => (latency ? [latency.total] : []));
  if (values.length < 2) return null;
  const low = Math.min(...values);
  const high = Math.max(...values);
  const middle = (low + high) / 2;
  const half = Math.max((high - low) / 2, middle * 0.12);
  const x = (at: number) => MINUTE.width * (1 - (now - at) / MINUTE.milliseconds);
  const y = (value: number) => MINUTE.height * (0.5 - (value - middle) / half / 2.4);
  let pen = false;
  const line = points
    .map(({ at, latency }) => {
      const command = latency === null ? "" : `${pen ? "L" : "M"}${x(at).toFixed(1)} ${y(latency.total).toFixed(1)}`;
      pen = latency !== null;
      return command;
    })
    .join("");
  const last = values.at(-1) ?? 0;
  return (
    <figure className="shrink-0 max-lg:hidden">
      <figcaption className="flex justify-between text-xs whitespace-nowrap text-ink-2">
        <span>Depuis une minute</span>
        <span className="tabular">
          {fixed(low, 1)} à {ms(high)}
        </span>
      </figcaption>
      <Drawing width={MINUTE.width + 6} height={MINUTE.height + 4} className="mt-1" role="img" aria-label={`Depuis une minute, entre ${ms(low)} et ${ms(high)}`}>
        <path d={`M0 ${MINUTE.height + 1.5}H${MINUTE.width}`} stroke="var(--color-line)" />
        <path d={line} stroke="var(--color-horizon)" strokeWidth="2" strokeLinejoin="round" fill="none" />
        <circle cx={MINUTE.width} cy={y(last)} r="4" fill="var(--color-ink)" stroke="var(--color-panel)" strokeWidth="2" />
      </Drawing>
    </figure>
  );
}

/** Le compte de ce qui a été tiré. */
function Counters() {
  const stats = useLive(({ snapshot }) => snapshot?.stats ?? null);
  const command = useCommand();
  const taken = useBenchRunning();
  if (!stats) return null;
  return (
    <div className="flex shrink-0 items-stretch gap-4 border-l border-line pl-6 max-md:border-0 max-md:pl-0">
      <dl className="flex items-start gap-5">
        <Count name="Tirs" value={stats.shots} />
        <Count name="Touches" value={stats.hits} note={stats.shots === 0 ? null : percent(stats.hits / stats.shots)} />
        <Count name="Têtes" value={stats.headshots} note={stats.hits === 0 ? null : percent(stats.headshots / stats.hits)} />
        <Count name="Tués" value={stats.kills} />
      </dl>
      <Button small icon="restart" disabled={taken} onClick={() => command.mutate({ do: "reset" })} className="self-center text-left leading-tight whitespace-normal">
        Remettre
        <br />à zéro
      </Button>
    </div>
  );
}

function Count({ name, value, note }: { name: string; value: number; note?: string | null }) {
  return (
    <div>
      <dt className="text-xs text-ink-2">{name}</dt>
      <dd className="figure tabular mt-1 text-2xl">{fixed(value, 0)}</dd>
      {note && <dd className="tabular mt-1 text-xs text-ink-2">{note}</dd>}
    </div>
  );
}
