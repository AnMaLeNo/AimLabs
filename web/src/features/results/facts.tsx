import { useLab } from "../../api/hooks";
import type { Run } from "../../api/types";
import { benchFields, canonical, type Field, namesFrom } from "../../domain/bench";
import { fixed, ms, withUnit } from "../../domain/format";
import { sightOf } from "../../domain/plan";
import { valueText } from "../play/Params";

export function useBenchNames() {
  return namesFrom(useLab());
}

/** Les paramètres du bot, tels qu'il les déclarait alors. `null` : ce n'est pas un bot qui jouait. */
export function paramFields({ player }: Run): Field[] | null {
  return player.kind === "bot" ? player.params.map((spec) => ({ label: spec.label, value: valueText(spec, player.values[spec.id] ?? spec.default) })) : null;
}

/** Ce que le bot regardait, et comment il recevait et rendait ses décisions. `null` : ce n'est pas un bot qui jouait. */
export function decisionFields({ conditions, player }: Run): Field[] | null {
  if (player.kind !== "bot") return null;
  const { latency, rules, region, image } = conditions;
  const sight = sightOf(conditions);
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
    ...(sight && region ? [{ label: "Il regardait", value: `${withUnit(region.join(" × "), "px")}, ± ${fixed(sight, 1)}°` }] : []),
    ...(region && image ? [{ label: "Son image", value: region.join() === image.join() ? "intacte" : `réduite à ${withUnit(image.join(" × "), "px")}${rules.vision === "native" ? "" : " par la règle"}` }] : []),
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
  return { bench: benchFields(canonical(run.bench), names), decision: decisionFields(run), game: gameFields(run), params: paramFields(run) };
}

export function FieldList({ title, fields }: { title: string; fields: readonly Field[] | null }) {
  if (!fields || fields.length === 0) return null;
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
