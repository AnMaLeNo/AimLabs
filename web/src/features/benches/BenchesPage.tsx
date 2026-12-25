import { useEffect, useEffectEvent, useRef } from "react";
import { useNavigate } from "react-router";

import { useBenchPlan, useLive } from "../../api/hooks";
import type { BenchConfig } from "../../api/types";
import { BENCH_KINDS, BENCH_TEXTS, type BenchKind, type Preset, PRESET_NAMES, presetOf, withPreset } from "../../domain/bench";
import { roughDuration } from "../../domain/format";
import { cx } from "../../ui/classes";
import { Segmented } from "../../ui/Segmented";
import { BenchLive } from "./BenchLive";
import { BenchDrawing } from "./drawings";
import { AimEditor, CrossingEditor, SituationsEditor } from "./editors";
import { Launch } from "./Launch";
import { useDraft } from "./useDraft";

export function BenchesPage() {
  const running = useLive(({ snapshot }) => snapshot?.bench != null);
  const awaited = useResultWhenDone(running);
  return running ? <BenchLive /> : <Preparation onStarted={awaited} />;
}

/**
 * Qui attend la fin d'une épreuve veut son résultat : la page y mène. Dans la fenêtre du jeu, elle a été cachée tout du
 * long et n'a rien vu passer : elle se souvient seulement de l'avoir lancée. Rend de quoi le lui dire.
 */
function useResultWhenDone(running: boolean): () => void {
  const navigate = useNavigate();
  const lastRun = useLive((state) => state.lastRun);
  const awaiting = useRef(false);
  const seen = useRef(lastRun);
  const open = useEffectEvent((id: string) => navigate(`/resultats/${id}`));
  useEffect(() => {
    if (running) awaiting.current = true;
  }, [running]);
  useEffect(() => {
    if (lastRun === seen.current) return;
    seen.current = lastRun;
    if (awaiting.current && lastRun && !lastRun.interrupted) void open(lastRun.id);
  }, [lastRun]);
  return () => {
    awaiting.current = true;
  };
}

function Preparation({ onStarted }: { onStarted(): void }) {
  const { bench, setBench, setKind, aimer, setAimer } = useDraft();
  const { question, how, who } = BENCH_TEXTS[bench.kind];
  return (
    <div className="grid gap-px bg-line lg:min-h-full lg:grid-cols-[17.5rem_minmax(0,1fr)_20rem]">
      <h1 className="sr-only">Épreuves</h1>
      <Kinds kind={bench.kind} onChange={setKind} />
      <section aria-label="Réglages de l’épreuve" className="min-w-0 bg-page p-5 max-lg:order-3 max-sm:px-4">
        <div className="mb-5 flex flex-wrap items-start justify-between gap-x-8 gap-y-3 border-b border-line pb-4">
          <div className="max-w-[40rem] flex-1 basis-[22rem]">
            <h2 className="text-lg">{question}</h2>
            <p className="mt-0.5 text-sm text-ink-2">
              {how} {who}
            </p>
          </div>
          <Presets bench={bench} onChange={setBench} />
        </div>
        {bench.kind === "crossing" && <CrossingEditor bench={bench} onChange={setBench} />}
        {bench.kind === "situations" && <SituationsEditor bench={bench} onChange={setBench} />}
        {bench.kind === "aim" && <AimEditor bench={bench} onChange={setBench} />}
      </section>
      <aside className="bg-panel p-4 max-lg:order-2">
        <Launch bench={bench} aimer={aimer} onAimer={setAimer} onStarted={onStarted} />
      </aside>
    </div>
  );
}

function Kinds({ kind, onChange }: { kind: BenchKind; onChange(kind: BenchKind): void }) {
  return (
    <nav aria-label="Épreuves" className="bg-panel max-lg:grid max-lg:grid-cols-3 max-lg:gap-px max-lg:bg-line">
      {BENCH_KINDS.map((one) => (
        <button
          key={one}
          type="button"
          aria-current={one === kind ? "true" : undefined}
          onClick={() => onChange(one)}
          className={cx(
            "flex w-full items-center gap-3 px-4 py-3.5 text-left transition-colors duration-100 max-lg:flex-col max-lg:gap-2 max-lg:px-2 max-lg:text-center lg:border-b lg:border-line",
            one === kind ? "bg-sky" : "bg-panel hover:bg-press",
          )}
        >
          <BenchDrawing kind={one} />
          <span className="min-w-0">
            <span className="block text-lg leading-tight font-[640] max-sm:text-sm">{BENCH_TEXTS[one].name}</span>
            <span className={cx("mt-0.5 block text-sm max-lg:hidden", one === kind ? "text-sky-ink" : "text-ink-2")}>{SHORT_WHO[one]}</span>
          </span>
        </button>
      ))}
    </nav>
  );
}

const SHORT_WHO: Record<BenchKind, string> = { crossing: "Le bot tire sans viser", situations: "Le bot tire, une main vise", aim: "Le bot vise, ou toi" };

/** Des réglages prêts. Ils disent combien mesurer, pas quoi : la cible, l'arme et la hauteur restent. */
function Presets({ bench, onChange }: { bench: BenchConfig; onChange(bench: BenchConfig): void }) {
  const preset = presetOf(bench);
  return (
    <div className="shrink-0">
      <Segmented
        label="Réglages prêts"
        value={preset}
        options={(["quick", "full"] as const).map((value) => ({
          value,
          label: <PresetLabel bench={bench} preset={value} chosen={preset === value} />,
        }))}
        onChange={(value) => onChange(withPreset(bench, value))}
      />
      {preset === null && <p className="mt-1 text-xs text-ink-3">Réglages à toi</p>}
    </div>
  );
}

function PresetLabel({ bench, preset, chosen }: { bench: BenchConfig; preset: Preset; chosen: boolean }) {
  const { plan } = useBenchPlan(withPreset(bench, preset));
  return (
    <>
      {PRESET_NAMES[preset]} {plan && <span className={chosen ? "text-sky-ink" : "text-ink-3"}>{roughDuration(plan.seconds).replace("environ ", "")}</span>}
    </>
  );
}
