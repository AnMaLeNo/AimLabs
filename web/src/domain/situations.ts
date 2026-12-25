import type { AxisCrossing, Case, ShotTimes, SituationTrial, Variant, Zone } from "../api/types";
import type { SheetRow } from "./sheet";
import { CASES, PASSING_CASES } from "./bench";
import { fixed, list, ms, plain, plural, signed, withUnit } from "./format";
import { ZONE_NAMES } from "./passes";
import { known, median, quantile } from "./stats";

export interface CaseSummary {
  name: Case;
  trials: SituationTrial[];
  /** Essais réussis : la première balle tirée a touché la cible. */
  successes: number;
  /** De l'instant où la cible devient visible à la balle qui la touche. */
  seenToHit: number[];
  medianSeen: number | null;
  /** De l'instant où le réticule arrive sur elle à cette balle. */
  onToHit: number[];
  medianOn: number | null;
  missed: number;
  /** Quand est partie la première balle d'un essai, depuis ce même instant : c'est elle qui décide. Négatif : trop tôt. */
  first: number[];
  /** Les mêmes, quand elle s'est perdue. */
  lost: number[];
  wrongTarget: number;
  /** Écart des balles au passage sur l'axe du corps ; positif, elles sont en retard. */
  errors: number[];
  medianError: number | null;
}

const sum = (values: readonly number[]) => values.reduce((total, value) => total + value, 0);

/** Les balles perdues d'un essai, depuis l'arrivée du réticule sur la cible. Vide s'il n'y est jamais arrivé. */
const lostAround = ({ since, at }: ShotTimes) => (since === "onTarget" ? at : []);

const firstShot = ({ success, onToHitMs, missedMs }: SituationTrial): number | null => (success ? onToHitMs : (lostAround(missedMs)[0] ?? null));

/** Les essais rassemblés par situation, dans l'ordre où elles se lisent. */
export function summarizeCases(trials: readonly SituationTrial[]): CaseSummary[] {
  return CASES.map((name) => ({ name, trials: trials.filter((trial) => trial.case === name) }))
    .filter(({ trials: own }) => own.length > 0)
    .map(({ name, trials: own }) => {
      const seenToHit = own.map(({ seenToHitMs }) => seenToHitMs).filter(known);
      const onToHit = own.map(({ onToHitMs }) => onToHitMs).filter(known);
      const errors = own.map(({ crossing }) => crossing?.shotErrorMs).filter(known);
      return {
        name,
        trials: own,
        successes: own.filter(({ success }) => success).length,
        seenToHit,
        medianSeen: median(seenToHit),
        onToHit,
        medianOn: median(onToHit),
        missed: sum(own.map(({ missed }) => missed)),
        first: own.map(firstShot).filter(known),
        lost: own.filter(({ success }) => !success).map(firstShot).filter(known),
        wrongTarget: sum(own.map(({ wrongTarget }) => wrongTarget)),
        errors,
        medianError: median(errors),
      };
    });
}

export function isPassing(name: Case): boolean {
  return PASSING_CASES.includes(name);
}

/** Les premières balles perdues, en quelques mots : « 2 balles 8,1 ms trop tôt », « 1 balle perdue à +15,4 ms ». */
export function lostText(lost: readonly number[]): string[] {
  const early = lost.filter((at) => at < 0);
  const late = lost.filter((at) => at >= 0);
  return [
    ...(early.length === 0 ? [] : [`${plural(early.length, "balle")} ${ms(-(median(early) ?? 0))} trop tôt`]),
    ...(late.length === 0 ? [] : [`${plural(late.length, "balle perdue", "balles perdues")} à ${withUnit(signed(median(late) ?? 0, 1), "ms")}`]),
  ];
}

function variantText(variant: Variant): string {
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

function outcome({ success, hit, shots, missed, wrongTarget }: SituationTrial): string {
  if (shots === 0) return "raté, le bot n’a pas tiré";
  if (success && hit) return `réussi, touchée ${ZONE_NAMES[hit]} du premier coup`;
  const lost = [missed > 0 && `${plural(missed, "balle")} à côté`, wrongTarget > 0 && `${plural(wrongTarget, "balle")} sur quelqu’un d’autre`].filter((part) => part !== false);
  return `raté, ${lost.join(" et ")}${hit ? `, puis touchée ${ZONE_NAMES[hit]}` : ""}`;
}

/** Quand est partie chaque balle perdue, en toutes lettres. */
function lostStory({ since, at }: ShotTimes): string {
  const never = { onTarget: "", seen: " Le réticule n’est jamais arrivé sur elle.", signal: " Elle n’a jamais été en vue." }[since];
  if (at.length === 0) return never;
  const from = { onTarget: "l’arrivée du réticule", seen: "son apparition", signal: "le signal" }[since];
  const when = at.map((time) => (time < 0 ? `${ms(-time)} avant ${from}` : `${ms(time)} après ${from}`));
  return `${never} ${at.length === 1 ? "Balle perdue" : "Balles perdues"} ${list(when)}.`;
}

/** Une situation en fiche, un essai par ligne, du plus facile au plus dur. */
export function caseRows({ name, trials }: CaseSummary): SheetRow[] {
  const sorted = trials.map((trial, index) => ({ trial, index })).sort((a, b) => effort(a.trial) - effort(b.trial));
  return sorted.map(({ trial, index }) => {
    const base = { key: String(index), label: variantText(trial.variant), success: trial.success, seen: [] };
    const intro = `Essai ${index + 1}, ${variantText(trial.variant)} : ${outcome(trial)}.`;
    return isPassing(name) && trial.crossing ? { ...base, ...passingRow(trial, trial.crossing, intro) } : { ...base, ...showingRow(trial, intro) };
  });
}

type RowContent = Pick<SheetRow, "path" | "body" | "marks" | "note" | "remark" | "story">;

/** Quand la cible se montre, zéro est l'arrivée du réticule sur elle : à gauche, une balle est partie trop tôt. */
function showingRow(trial: SituationTrial, intro: string): RowContent {
  const { hit, seenToHitMs, onToHitMs, shots, missed, missedMs } = trial;
  const lost = lostAround(missedMs);
  const first = firstShot(trial);
  const reached = missedMs.since === "onTarget";
  return {
    path: seenToHitMs === null || onToHitMs === null ? null : { from: onToHitMs - seenToHitMs, to: onToHitMs },
    body: [],
    marks: [
      ...(reached ? [{ kind: "reach" as const, at: 0 }] : []),
      ...lost.map((at) => ({ kind: "shot" as const, at, hit: null })),
      ...(onToHitMs === null ? [] : [{ kind: "shot" as const, at: onToHitMs, hit }]),
    ],
    note: first === null ? "" : withUnit(signed(first, 1), "ms"),
    remark:
      hit !== null || lost.length > 0
        ? null
        : !reached
          ? `jamais sous le réticule${missed === 0 ? "" : `, ${plural(missed, "balle")} à côté`}`
          : shots === 0
            ? "aucune balle"
            : "balle sur l’autre personne",
    story: `${intro}${seenToHitMs === null || onToHitMs === null ? "" : ` Balle ${ms(onToHitMs)} après l’arrivée du réticule, ${ms(seenToHitMs)} après son apparition.`}${lostStory(missedMs)}`,
  };
}

/** Quand le réticule passe sur elle, zéro est l'axe du corps, et le gris le temps qu'il met à traverser le torse. */
function passingRow(trial: SituationTrial, crossing: AxisCrossing, intro: string): RowContent {
  const { halfWidthMs, shotErrorMs, speed } = crossing;
  return {
    path: null,
    body: [{ from: -halfWidthMs, to: halfWidthMs }],
    marks: aroundAxis(trial, crossing).map((shot) => ({ kind: "shot", ...shot })),
    // Le gris peut aller jusqu'au bord du cadre : c'est dans la colonne de l'écart que se dit qu'il n'y en a pas.
    note: trial.shots === 0 ? "aucune balle" : shotErrorMs === null ? "" : withUnit(signed(shotErrorMs, 1), "ms"),
    remark: null,
    story: `${intro} Le réticule passe sur son torse à ${plain(speed, 0)}°/s, en ${ms(2 * halfWidthMs)}.${shotErrorMs === null ? "" : ` Balle ${shotErrorMs < 0 ? "en avance" : "en retard"} de ${ms(Math.abs(shotErrorMs))} sur l’axe du corps.`}`,
  };
}

/** Toutes les balles tirées quand le réticule passait sur la cible, à leur place autour de l'axe du corps. */
export function axisShots({ trials }: CaseSummary): { at: number; hit: Zone | null }[] {
  return trials.flatMap((trial) => (trial.crossing ? aroundAxis(trial, trial.crossing) : []));
}

/** Combien de balles à côté en tout, et quand part la première d'un essai perdu : « 3, 1re à −8,1 ms ». */
export function missedText({ missed, lost }: Pick<CaseSummary, "missed" | "lost">): string {
  const middle = median(lost);
  return middle === null ? String(missed) : `${missed}, 1re à ${withUnit(signed(middle, 1), "ms")}`;
}

/**
 * Les balles d'un passage, comptées depuis l'axe du corps. Le jeu les date depuis l'arrivée du réticule sur la cible, et
 * ne donne que l'écart à l'axe de la plus proche : c'est elle qui accorde les deux horloges.
 */
function aroundAxis({ hit, onToHitMs, missedMs }: SituationTrial, { shotErrorMs, halfWidthMs }: AxisCrossing): { at: number; hit: Zone | null }[] {
  if (shotErrorMs === null) return [];
  const shots = [...lostAround(missedMs).map((at) => ({ at, hit: null })), ...(onToHitMs === null ? [] : [{ at: onToHitMs, hit }])];
  /** De l'arrivée à l'axe, si cette balle-là est la plus proche : aucune autre ne doit alors l'être davantage. */
  const delays = shots.map(({ at }) => at - shotErrorMs).filter((delay) => shots.every(({ at }) => Math.abs(at - delay) > Math.abs(shotErrorMs) - 0.01));
  const [delay] = delays.sort((a, b) => Math.abs(a - halfWidthMs) - Math.abs(b - halfWidthMs));
  if (delay === undefined) return [{ at: shotErrorMs, hit }];
  return shots.map((shot) => ({ at: shot.at - delay, hit: shot.hit }));
}

/** De quoi voir tous les délais depuis que la cible est visible, et toujours les seuils d'une réaction humaine. */
export function seenDomain(summaries: readonly CaseSummary[]): [number, number] {
  const late = quantile(summaries.flatMap(({ seenToHit }) => seenToHit), 0.98) ?? 200;
  return [0, Math.max(200, Math.ceil((late * 1.05) / 100) * 100)];
}

/** Le même cadre pour toutes les fiches d'un genre : autour de l'axe du corps, ou de l'arrivée du réticule. */
export function sheetDomain(summaries: readonly CaseSummary[], passing: boolean): [number, number] {
  if (passing) {
    const wide = quantile(summaries.flatMap(({ trials, errors }) => [...trials.map(({ crossing }) => crossing?.halfWidthMs).filter(known), ...errors.map(Math.abs)]), 0.8) ?? 10;
    const half = Math.max(5, Math.ceil((wide * 1.2) / 5) * 5);
    return [-half, half];
  }
  // Celle qui part cent millisecondes plus tard, quand la première a raté, écraserait ce qui se joue autour de zéro.
  const times = summaries.flatMap(({ first }) => first);
  const late = Math.max(10, quantile(times, 0.97) ?? 0);
  const early = Math.max(0, -(quantile(times, 0.03) ?? 0));
  const step = 10 ** Math.floor(Math.log10(late + early)) / 2;
  const outward = (value: number) => Math.max(1, Math.ceil((value * 1.08) / step)) * step;
  return [-outward(early), outward(late)];
}
