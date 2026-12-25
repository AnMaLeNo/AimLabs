import { useState } from "react";

import { useBenchRunning, useLab, useSection } from "../../api/hooks";
import { sections } from "../../api/sections";
import type { Act, Path, Stage } from "../../api/types";
import { ARENA_LIMITS, RANGE_LIMITS } from "../../domain/plan";
import { toggled } from "../../domain/stats";
import { Frozen } from "../../ui/Frozen";
import { Notice } from "../../ui/Notice";
import { NumberField } from "../../ui/NumberField";
import { Picker } from "../../ui/Picker";
import { type Option, Segmented, Toggles } from "../../ui/Segmented";
import { Switch } from "../../ui/Switch";
import { ACTS, activeActs, ArenaPlan } from "./ArenaPlan";
import { agentGroups, Equipment } from "./Equipment";
import { RangeFacts, RangePlan, SIZE_NAMES } from "./RangePlan";
import { ShowcasePlan } from "./ShowcasePlan";
import { useArena, useRange } from "./useGround";

const STAGES: readonly Option<Stage>[] = [
  { value: "showcase", label: "Vitrine" },
  { value: "range", label: "Stand de tir" },
  { value: "arena", label: "Arène" },
];

const PATHS: readonly Option<Path>[] = (
  [
    ["still", "Immobile", "M8 6.4a1.6 1.6 0 1 0 0 3.2 1.6 1.6 0 0 0 0-3.2"],
    ["line", "Ligne", "M2 8h12"],
    ["square", "Carré", "M3 3h10v10H3z"],
    ["circle", "Cercle", "M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11"],
  ] as const
).map(([value, name, drawing]) => ({
  value,
  label: (
    <span className="inline-flex items-center gap-1.5">
      <svg viewBox="0 0 16 16" width="0.95em" height="0.95em" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true" className="max-sm:hidden">
        <path d={drawing} />
      </svg>
      {name}
    </span>
  ),
}));

/** Le terrain : le plan que l'on manipule, et les mêmes valeurs à saisir au clavier. */
export function TerrainPanel() {
  const { value: stage, set, refusal } = useSection(sections.stage);
  const taken = useBenchRunning();
  const [emphasis, setEmphasis] = useState<"distance" | "size" | null>(null);
  if (!stage) return null;
  return (
    <section aria-label="Terrain" className="flex min-h-0 min-w-0 flex-col bg-panel max-md:order-4">
      <div className="p-3 pb-2.5">
        <Segmented label="Terrain" value={stage} options={STAGES} onChange={set} disabled={taken} fill />
        {refusal && <Notice error className="mt-2">{refusal}</Notice>}
      </div>
      {stage === "showcase" && <ShowcasePlan />}
      {stage === "range" && <RangePlan emphasis={emphasis} />}
      {stage === "arena" && <ArenaPlan emphasis={emphasis === "distance"} />}
      <Frozen when={taken} className="space-y-2.5 p-3 pt-2">
        <div className="text-xs text-ink-2">
          {taken && <p className="mb-0.5 text-ink">L’épreuve en cours a installé son terrain. Le tien reviendra à la fin.</p>}
          {stage === "showcase" && <p>Tous les personnages en ligne, toutes les armes au sol. Rien ne bouge : pour regarder les modèles et viser à loisir.</p>}
          {stage === "range" && <RangeFacts />}
          {stage === "arena" && <p>En sombre, ce que les murs te cachent. Dans la partie, la cible en sort sans prévenir.</p>}
        </div>
        {stage === "range" && <RangeControls onEmphasis={setEmphasis} />}
        {stage === "arena" && <ArenaControls onEmphasis={setEmphasis} />}
        <Equipment />
      </Frozen>
    </section>
  );
}

type Emphasis = (what: "distance" | "size" | null) => void;

function RangeControls({ onEmphasis }: { onEmphasis: Emphasis }) {
  const lab = useLab();
  const { value: range, set, refusal, rough } = useRange();
  if (!range) return null;
  const show = (what: "distance" | "size") => (editing: boolean) => onEmphasis(editing ? what : null);
  return (
    <>
      <Segmented label="Trajet de la cible" value={range.path} options={PATHS} onChange={(path) => set({ ...range, path })} fill />
      <div className="grid grid-cols-4 gap-2 max-sm:grid-cols-2">
        <NumberField label="Distance" value={range.distance} {...RANGE_LIMITS.distance} unit="m" onChange={(distance) => set({ ...range, distance })} onEditing={show("distance")} />
        <NumberField label={`${SIZE_NAMES[range.path]}${rough ? " ≈" : ""}`} value={range.size} {...RANGE_LIMITS.size} unit="m" disabled={range.path === "still"} onChange={(size) => set({ ...range, size })} onEditing={show("size")} />
        <NumberField label="Vitesse" value={range.speed} {...RANGE_LIMITS.speed} unit="m/s" disabled={range.path === "still"} onChange={(speed) => set({ ...range, speed })} />
        <Picker label="Cible" value={range.target} groups={agentGroups(lab?.agents ?? [])} columns={5} onChange={(target) => set({ ...range, target })} />
      </div>
      {refusal && <Notice error>{refusal}</Notice>}
    </>
  );
}

function ArenaControls({ onEmphasis }: { onEmphasis: Emphasis }) {
  const lab = useLab();
  const { value: arena, set, refusal } = useArena();
  if (!arena) return null;
  const acts = activeActs(arena.acts);

  /** Aucune façon d'apparaître n'aurait pas de sens : la dernière ne se retire pas. */
  function toggle(act: Act) {
    const next = toggled(acts, act);
    if (arena && next.length > 0) set({ ...arena, acts: next.length === ACTS.length ? [] : next });
  }

  return (
    <>
      <Toggles label="Comment la cible apparaît" values={acts} options={ACTS.map(({ act, name }) => ({ value: act, label: name }))} onToggle={toggle} />
      <div className="grid grid-cols-[7.6rem_8rem_minmax(0,1fr)] items-end gap-2.5 max-sm:grid-cols-2">
        <NumberField label="Distance des murs" value={arena.distance} {...ARENA_LIMITS.distance} unit="m" onChange={(distance) => set({ ...arena, distance })} onEditing={(editing) => onEmphasis(editing ? "distance" : null)} />
        <Picker label="Cible" value={arena.target} groups={agentGroups(lab?.agents ?? [])} columns={5} onChange={(target) => set({ ...arena, target })} />
        <div className="flex h-[1.95rem] items-center max-sm:col-span-2 max-sm:h-11">
          <Switch label="Même suite à chaque partie" checked={arena.seed !== null} onChange={(same) => set({ ...arena, seed: same ? 1 : null })} />
        </div>
      </div>
      {refusal && <Notice error>{refusal}</Notice>}
    </>
  );
}
