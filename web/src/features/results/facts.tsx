import { useLab, useLive } from "../../api/hooks";
import type { ParamSpec, ParamValue, Run, RunPlayer, VisionLimit } from "../../api/types";
import { benchFields, canonical, type Field, namesFrom } from "../../domain/bench";
import { fixed, ms, plain, withUnit } from "../../domain/format";
import { valueText } from "../play/Params";

export const VISION_NAMES: Record<VisionLimit, string> = { native: "intacte", low: "360 lignes", tiny: "180 lignes" };

export function useBenchNames() {
  return namesFrom(useLab().data);
}

/** Les paramètres d'un bot, tels qu'ils étaient. Leur nom vient du bot s'il est connecté ; sinon, c'est leur identifiant. */
export function useParamFields(player: RunPlayer): Field[] {
  const specs = useLive(({ snapshot }) => (player.kind === "bot" && snapshot?.bot?.name === player.name ? snapshot.bot.params : null));
  return player.kind === "bot" ? paramFields(player.params, specs) : [];
}

export function paramFields(params: Record<string, ParamValue>, specs: readonly ParamSpec[] | null): Field[] {
  const order = (id: string) => {
    const index = specs?.findIndex((spec) => spec.id === id) ?? -1;
    return index < 0 ? Infinity : index;
  };
  return Object.entries(params)
    .sort(([a], [b]) => order(a) - order(b))
    .map(([id, value]) => {
      const spec = specs?.find((candidate) => candidate.id === id);
      return { label: spec?.label ?? id, value: spec ? valueText(spec, value) : typeof value === "boolean" ? (value ? "oui" : "non") : typeof value === "number" ? plain(value) : value };
    });
}

/** Comment le bot recevait et rendait ses décisions. */
export function decisionFields({ conditions: { latency, rules }, player }: Run): Field[] {
  if (player.kind !== "bot") return [];
  return [
    ...(latency
      ? [
          { label: "Une décision", value: ms(latency.total), amount: latency.total },
          { label: "9 fois sur 10 sous", value: ms(latency.totalP90), amount: latency.totalP90 },
          { label: "Capture", value: ms(latency.capture), amount: latency.capture },
          { label: "Transport", value: ms(latency.transport), amount: latency.transport },
          { label: "Réflexion", value: ms(latency.think), amount: latency.think },
        ]
      : []),
    { label: "Où il tournait", value: player.remote ? "sur une autre machine" : "sur celle du jeu" },
    { label: "Son image", value: VISION_NAMES[rules.vision] },
    { label: "Savait où sont les cibles", value: rules.truth ? "oui" : "non" },
  ];
}

export function gameFields({ conditions: { fps, view, gpu, gameVersion } }: Run): Field[] {
  return [
    { label: "Images du jeu", value: withUnit(fixed(fps, 0), "i/s"), amount: fps },
    { label: "Écran", value: view.join(" × ") },
    { label: "Carte graphique", value: gpu },
    { label: "Version du jeu", value: gameVersion },
  ];
}

export function useRunFields(run: Run) {
  const names = useBenchNames();
  return { bench: benchFields(canonical(run.bench), names), decision: decisionFields(run), game: gameFields(run), params: useParamFields(run.player) };
}

export function FieldList({ title, fields }: { title: string; fields: readonly Field[] }) {
  if (fields.length === 0) return null;
  return (
    <section>
      <h2 className="mb-1 text-base">{title}</h2>
      <dl className="tabular text-sm">
        {fields.map(({ label, value }) => (
          <div key={label} className="flex items-baseline justify-between gap-3 border-b border-line py-[0.22rem]">
            <dt className="text-ink-2">{label}</dt>
            <dd className="min-w-0 text-right font-[520] text-balance">{value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
