import type { Case, SituationTrial, Variant } from "../api/types";
import type { SheetRow } from "../charts/Sheet";
import { CASES, PASSING_CASES } from "./bench";
import { fixed, ms, plain, plural, signed, withUnit } from "./format";
import { ZONE_NAMES } from "./passes";
import { known, median, quantile } from "./stats";

export interface CaseSummary {
  name: Case;
  trials: SituationTrial[];
  hits: number;
  /** De l'instant où la cible devient visible à la balle qui la touche. */
  seenToHit: number[];
  medianSeen: number | null;
  /** De l'instant où le réticule arrive sur elle à cette balle. */
  medianOn: number | null;
  missed: number;
  wrongTarget: number;
  /** Écart des balles au passage sur l'axe du corps ; positif, elles sont en retard. */
  errors: number[];
  medianError: number | null;
  medianHalfWidth: number | null;
}

const sum = (values: readonly number[]) => values.reduce((total, value) => total + value, 0);

/** Les essais rassemblés par situation, dans l'ordre où elles se lisent. */
export function summarizeCases(trials: readonly SituationTrial[]): CaseSummary[] {
  return CASES.map((name) => ({ name, trials: trials.filter((trial) => trial.case === name) }))
    .filter(({ trials: own }) => own.length > 0)
    .map(({ name, trials: own }) => {
      const seenToHit = own.map(({ seenToHitMs }) => seenToHitMs).filter(known);
      const errors = own.map(({ crossing }) => crossing?.shotErrorMs).filter(known);
      return {
        name,
        trials: own,
        hits: own.filter(({ hit }) => hit !== null).length,
        seenToHit,
        medianSeen: median(seenToHit),
        medianOn: median(own.map(({ onToHitMs }) => onToHitMs).filter(known)),
        missed: sum(own.map(({ missed }) => missed)),
        wrongTarget: sum(own.map(({ wrongTarget }) => wrongTarget)),
        errors,
        medianError: median(errors),
        medianHalfWidth: median(own.map(({ crossing }) => crossing?.halfWidthMs).filter(known)),
      };
    });
}

export function isPassing(name: Case): boolean {
  return PASSING_CASES.includes(name);
}

export function variantText(variant: Variant): string {
  switch (variant.kind) {
    case "angle":
      return `${plain(Math.abs(variant.degrees), 0)}° à ${variant.degrees < 0 ? "gauche" : "droite"}`;
    case "targetSpeed":
      return withUnit(fixed(variant.speed, 1), "m/s");
    case "viewSpeed":
      return variant.before === variant.on_target ? `${plain(variant.on_target, 0)}°/s` : `${plain(variant.before, 0)} à ${plain(variant.on_target, 0)}°/s`;
    case "through":
      return `${plain(variant.degrees, 0)}°, à ${plain(variant.at * 100, 0)} %`;
  }
}

/** Ce qui range les essais d'une même situation : du plus facile au plus dur. */
function effort({ variant, crossing }: SituationTrial): number {
  if (crossing) return crossing.speed;
  switch (variant.kind) {
    case "angle":
      return Math.abs(variant.degrees);
    case "targetSpeed":
      return variant.speed;
    case "viewSpeed":
      return variant.on_target;
    case "through":
      return variant.degrees;
  }
}

function outcome({ hit, shots, missed, wrongTarget }: SituationTrial): string {
  if (hit) return `touchée ${ZONE_NAMES[hit]}`;
  if (wrongTarget > 0) return "quelqu’un d’autre a été touché";
  if (missed > 0) return `${plural(missed, "balle")} à côté`;
  return shots === 0 ? "le bot n’a pas tiré" : "pas touchée";
}

/** Une situation en fiche. Quand la cible se montre, zéro est l'instant où elle devient visible. */
export function caseRows({ name, trials }: CaseSummary): SheetRow[] {
  const sorted = trials.map((trial, index) => ({ trial, index })).sort((a, b) => effort(a.trial) - effort(b.trial));
  return sorted.map(({ trial, index }) => {
    const { hit, seenToHitMs, onToHitMs, crossing, variant } = trial;
    const base = { key: String(index), label: variantText(variant), success: hit !== null, seen: [] };
    const intro = `Essai ${index + 1}, ${variantText(variant)} : ${outcome(trial)}.`;
    if (isPassing(name) && crossing) {
      const { halfWidthMs, shotErrorMs, speed } = crossing;
      return {
        ...base,
        path: null,
        body: [{ from: -halfWidthMs, to: halfWidthMs }],
        marks: shotErrorMs === null ? [] : [{ kind: "shot", at: shotErrorMs, hit }],
        note: shotErrorMs === null ? "" : withUnit(signed(shotErrorMs, 1), "ms"),
        story: `${intro} Le réticule passe sur elle à ${plain(speed, 0)}°/s, en ${ms(2 * halfWidthMs)}.${shotErrorMs === null ? "" : ` Balle ${shotErrorMs < 0 ? "en avance" : "en retard"} de ${ms(Math.abs(shotErrorMs))} sur l’axe du corps.`}`,
      };
    }
    const reached = seenToHitMs !== null && onToHitMs !== null ? seenToHitMs - onToHitMs : null;
    return {
      ...base,
      path: seenToHitMs === null ? null : { from: 0, to: seenToHitMs },
      body: [],
      marks: [
        ...(reached === null ? [] : [{ kind: "reach" as const, at: reached }]),
        ...(seenToHitMs === null ? [] : [{ kind: "shot" as const, at: seenToHitMs, hit }]),
      ],
      note: seenToHitMs === null ? "" : ms(seenToHitMs),
      story: `${intro}${seenToHitMs === null ? "" : ` Balle ${ms(seenToHitMs)} après qu’elle s’est montrée${onToHitMs === null ? "" : `, ${ms(onToHitMs)} après l’arrivée du réticule`}.`}`,
    };
  });
}

/** Un cadre commun à toutes les fiches du même genre, pour qu'elles se comparent. */
export function caseDomain(summaries: readonly CaseSummary[], passing: boolean): [number, number] {
  const own = summaries.filter(({ name }) => isPassing(name) === passing);
  if (passing) {
    const wide = quantile(own.flatMap(({ trials, errors }) => [...trials.map(({ crossing }) => crossing?.halfWidthMs).filter(known), ...errors.map(Math.abs)]), 0.8) ?? 10;
    const half = Math.max(5, Math.ceil((wide * 1.2) / 5) * 5);
    return [-half, half];
  }
  const late = quantile(own.flatMap(({ seenToHit }) => seenToHit), 0.98) ?? 200;
  return [0, Math.max(200, Math.ceil((late * 1.05) / 100) * 100)];
}
