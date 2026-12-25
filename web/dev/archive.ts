import type {
  BehaviorReport,
  BenchConfig,
  EvaluationRow,
  Latency,
  Measure,
  MeasureId,
  MeasureReference,
  ModelInfo,
  ParamValue,
  PlayerSummary,
  Run,
  RunPlayer,
  Rules,
  RunConditions,
  RunSummary,
  SessionSummary,
} from "../src/api/types.ts";
import { DEFAULTS, withPreset } from "../src/domain/bench.ts";
import { sightOf } from "../src/domain/plan.ts";
import { defaults, PROGRAMS, told } from "./programs.ts";
import { play, type Skill } from "./trials.ts";
import type { Random } from "./random.ts";

/** Ce que le labo garde sur le disque : des résultats, des parties et des modèles, tels qu'une quinzaine de jours les laisserait. */

export const RULES: Rules = { look: true, fire: true, vision: "native", truth: false };

const DAY = 86_400;

const LATENCY = (think: number, transport: number): Latency => {
  const capture = 2.1;
  const total = capture + transport + think;
  return { capture, think, transport, total, totalP90: total * 1.24 };
};

const SCREEN: [number, number] = [1920, 1080];
/** Le jeu ouvert un jour sur le Mac : un autre écran, une autre carte, une autre cadence. */
const ON_THE_MAC = { view: [2560, 1664] as [number, number], gpu: "Apple M5", fps: 231 };
/** Les lignes que les règles laissent à l'image d'un bot (`VisionLimit`). */
const LINES = { native: 1080, low: 360, tiny: 180 };

export interface Author {
  player: RunPlayer;
  /** Côté du carré que regarde un bot, en pixels. */
  region: number | null;
  skill: Skill;
  latency: Latency | null;
}

/** Un des programmes du faux labo, dans une version et avec des réglages à lui. */
export function bot(id: string, version: string, change: Record<string, ParamValue> = {}, remote = false): Pick<Author, "player" | "region"> {
  const found = PROGRAMS.find(({ program }) => program.id === id);
  if (!found) throw new Error(`Pas de programme « ${id} »`);
  const { program, params, region } = found;
  return { player: { kind: "bot", name: program.name, version, params, values: { ...defaults(params), ...change }, remote }, region };
}

export const AUTHORS = {
  tireur1: { ...bot("tireur", "0.1.0", { anticipate: false, model: "s" }), skill: { delay: 16.5, jitter: 3.4, sight: 0.8, turn: 90 }, latency: LATENCY(5.2, 0.4) },
  tireur2: { ...bot("tireur", "0.2.0", { anticipate: false }), skill: { delay: 10.2, jitter: 2.1, sight: 0.84, turn: 90 }, latency: LATENCY(1.9, 0.4) },
  tireur3: { ...bot("tireur", "0.3.0"), skill: { delay: 7.1, jitter: 1.3, sight: 0.9, turn: 90 }, latency: LATENCY(1.7, 0.4) },
  prudent: { ...bot("tireur", "0.3.0", { confidence: 0.75, margin: 0.4 }), skill: { delay: 8.2, jitter: 1.1, sight: 0.66, turn: 90 }, latency: LATENCY(1.7, 0.4) },
  loin: { ...bot("tireur", "0.3.0", {}, true), skill: { delay: 11.4, jitter: 2.8, sight: 0.88, turn: 90 }, latency: LATENCY(2.4, 3.1) },
  viseur: { ...bot("viseur", "0.2.0"), skill: { delay: 14, jitter: 3, sight: 0.92, turn: 420 }, latency: LATENCY(4.1, 0.5) },
  debutant: { ...bot("debutant", "0.1.0"), skill: { delay: 4, jitter: 1, sight: 0.5, turn: 900 }, latency: LATENCY(0.1, 0.2) },
  couleur: { ...bot("couleur", "0.1.0"), skill: { delay: 27, jitter: 7, sight: 0.55, turn: 240, stray: 0.4 }, latency: LATENCY(9.8, 0.4) },
  human: { player: { kind: "human" }, region: null, skill: { delay: 62, jitter: 30, sight: 0.75, turn: 130 }, latency: null },
  oracle: { player: { kind: "oracle" }, region: null, skill: { delay: 1.2, jitter: 0.1, sight: 1, turn: 2000 }, latency: null },
} satisfies Record<string, Author>;

export function record(author: Author, bench: BenchConfig, startedAt: number, seconds: number, random: Random, change: Partial<Run> & { rules?: Rules; where?: Partial<RunConditions> } = {}): Run {
  const { rules = RULES, where, ...rest } = change;
  const square = (side: number): [number, number] => [side, side];
  const region = author.region === null ? null : square(author.region);
  const { result, headline } = play(bench, author.skill, sightOf({ region, view: SCREEN }), random);
  return {
    id: new Date(startedAt * 1000).toISOString().slice(0, 19).replaceAll(":", "-"),
    startedAt,
    seconds,
    player: author.player,
    conditions: {
      gameVersion: "0.1.0",
      rules,
      view: SCREEN,
      gpu: "NVIDIA GeForce RTX 3080",
      fps: random.between(396, 428),
      region,
      image: author.region === null ? null : square(Math.round((author.region * LINES[rules.vision]) / SCREEN[1])),
      latency: author.latency,
      ...where,
    },
    bench,
    result,
    headline,
    interrupted: null,
    ...rest,
  };
}

export function summarize(run: Run): RunSummary {
  const { id, startedAt, seconds, player, conditions, bench, headline, interrupted } = run;
  const { rules, view, gpu, fps } = conditions;
  return { id, startedAt, seconds, player: summarizePlayer(player), rules, view, gpu, fps, bench, headline, interrupted };
}

function summarizePlayer(player: RunPlayer): PlayerSummary {
  if (player.kind !== "bot") return player;
  const { name, version, params, values, remote } = player;
  const changed = params.flatMap((spec) => {
    const value = values[spec.id];
    return value === undefined || value === spec.default ? [] : [told(spec, value)];
  });
  return { kind: "bot", name, version, changed, remote };
}

/** La même traversée quand « Tirer » est éteint : aucune balle ne part, et rien ne réussit. */
function silent(run: Run): Run {
  if (run.result.kind !== "crossing") return run;
  const series = run.result.series.map((one) => ({ ...one, limit: null, passes: one.passes.map((pass) => ({ ...pass, shots: [], success: false })) }));
  return { ...run, result: { kind: "crossing", series }, headline: { ...run.headline, value: 0 } };
}

export function pastRuns(now: number, random: Random): Run[] {
  const { crossing, situations, aim } = DEFAULTS;
  const seen: BenchConfig = { ...crossing, success: "seen", heights: ["head", "chest", "feet"], distances: [5, 10, 20, 30, 40] };
  const fixed: BenchConfig = { ...crossing, speeds: { kind: "fixed", passes: 20, speed: 12 }, distances: [10, 20], heights: ["head"] };
  const quick = withPreset(crossing, "quick");
  const at = (days: number, hours: number) => Math.round(now - days * DAY - hours * 3600);
  return [
    record(AUTHORS.tireur3, crossing, at(0, 0.7), 214, random),
    record(AUTHORS.prudent, crossing, at(0, 1.2), 221, random),
    silent(record(AUTHORS.debutant, quick, at(0, 1.8), 37, random)),
    record(AUTHORS.tireur3, situations, at(0, 2.1), 268, random),
    record(AUTHORS.tireur3, quick, at(0, 2.4), 47, random),
    record(AUTHORS.loin, crossing, at(0, 3.3), 236, random),
    record(AUTHORS.tireur3, crossing, at(0, 5), 88, random, { interrupted: { kind: "stopped" } }),
    record(AUTHORS.tireur3, crossing, at(0, 6), 203, random, { where: ON_THE_MAC }),
    record(AUTHORS.tireur3, crossing, at(0, 7), 41, random, { interrupted: { kind: "botLeft", name: "Tireur" } }),
    record(AUTHORS.tireur3, crossing, at(1, 1), 212, random),
    record(AUTHORS.tireur3, crossing, at(1, 1.6), 209, random, { rules: { ...RULES, truth: true } }),
    record(AUTHORS.tireur3, seen, at(1, 3), 198, random),
    record(AUTHORS.oracle, crossing, at(1, 4), 187, random),
    record(AUTHORS.viseur, aim, at(1, 6), 97, random),
    record(AUTHORS.human, aim, at(1, 6.4), 131, random),
    record(AUTHORS.viseur, { ...aim, seed: 2 }, at(2, 1), 99, random),
    record(AUTHORS.tireur2, crossing, at(2, 3), 225, random),
    record(AUTHORS.tireur2, crossing, at(2, 3.4), 231, random),
    record(AUTHORS.tireur2, situations, at(2, 5), 271, random),
    record(AUTHORS.couleur, aim, at(3, 2), 118, random),
    record(AUTHORS.tireur3, fixed, at(3, 4), 96, random),
    record(AUTHORS.couleur, crossing, at(4, 2), 262, random),
    record(AUTHORS.tireur1, crossing, at(5, 1), 248, random),
    record(AUTHORS.tireur1, crossing, at(5, 1.3), 251, random),
    record(AUTHORS.tireur1, situations, at(6, 4), 281, random),
    record(AUTHORS.oracle, situations, at(6, 5), 255, random),
  ];
}

// ------------------------------------------------------------------------------------------------ parties

const HUMAN: Record<MeasureId, MeasureReference> = {
  pressDuration: { median: 94, spread: 14 },
  pressDurationSpread: { median: 0.31, spread: 0.07 },
  pressGap: { median: 236, spread: 38 },
  pressGapSpread: { median: 0.42, spread: 0.09 },
  timeOnTarget: { median: 88, spread: 21 },
  timeOnTargetLow: { median: 24, spread: 9 },
  timeOnTargetSpread: { median: 74, spread: 18 },
  pressesOnTarget: { median: 0.71, spread: 0.08 },
  positionSpread: { median: 0.62, spread: 0.11 },
  crossingDuration: { median: 212, spread: 46 },
  slowDown: { median: 0.38, spread: 0.12 },
};

const MACHINE: Record<MeasureId, number> = {
  pressDuration: 32,
  pressDurationSpread: 0.03,
  pressGap: 402,
  pressGapSpread: 0.12,
  timeOnTarget: 6,
  timeOnTargetLow: 3,
  timeOnTargetSpread: 4,
  pressesOnTarget: 0.99,
  positionSpread: 0.24,
  crossingDuration: 96,
  slowDown: 0.94,
};

export interface SessionSeed {
  days: number;
  minutes: number;
  stage: "arena" | "range";
  weapon: string;
  bot: string | null;
  presses: number;
  inReference?: boolean;
  /** Elle s'enregistre encore. */
  ongoing?: boolean;
}

const SESSIONS: SessionSeed[] = [
  { days: 0.06, minutes: 6.2, stage: "arena", weapon: "vandal", bot: "Tireur", presses: 74 },
  { days: 0.3, minutes: 9.7, stage: "arena", weapon: "vandal", bot: null, presses: 118, inReference: true },
  { days: 1.1, minutes: 0.6, stage: "arena", weapon: "sheriff", bot: null, presses: 3 },
  { days: 1.4, minutes: 7.5, stage: "arena", weapon: "sheriff", bot: null, presses: 66, inReference: true },
  { days: 2.2, minutes: 5.1, stage: "arena", weapon: "vandal", bot: "Viseur", presses: 58 },
  { days: 3.1, minutes: 12.4, stage: "arena", weapon: "phantom", bot: null, presses: 141, inReference: true },
  { days: 4.6, minutes: 4.4, stage: "range", weapon: "classic", bot: "Couleur", presses: 39 },
];

export const pastSessions = (now: number, random: Random): BehaviorReport[] => SESSIONS.map((seed) => session(seed, now, random));

/** Les mêmes parties quand aucune ne sert encore de référence ; dans la dernière, rien n'a été touché : rien n'y est noté. */
export function unreferencedSessions(now: number, random: Random): BehaviorReport[] {
  return pastSessions(now, random).map(({ session, reactions, measures }, index) => {
    const seen = index > 0 ? reactions : { ...reactions, hit: 0, prefired: 0, delaysMs: [], impossible: 0, doubtful: 0, score: null };
    return {
      session: { ...session, inReference: false, score: seen.score, hits: index > 0 ? session.hits : 0 },
      reactions: seen,
      measures: measures.map((measure) => ({ ...measure, reference: null, deviation: null })),
      likeness: null,
    };
  });
}

/** Une partie jouée il y a `seed.days` jours, et ce que son analyse en dit. */
export function session(seed: SessionSeed, now: number, random: Random): BehaviorReport {
  const startedAt = Math.round(now - seed.days * DAY);
  const machine = seed.bot !== null;
  const few = seed.presses < 5;
  const appearances = Math.round(seed.presses * (seed.stage === "arena" ? 1.15 : 0.2));
  const hit = few ? 2 : Math.round(appearances * (machine ? 0.93 : 0.74));
  const prefired = few ? 0 : Math.round(hit * (machine ? 0 : 0.05));
  const delaysMs = Array.from({ length: Math.max(0, hit - prefired) }, () => (machine ? Math.max(18, random.normal(seed.bot === "Couleur" ? 128 : 74, 21)) : Math.max(92, random.normal(238, 46))));
  const share = (keep: (delay: number) => boolean) => delaysMs.filter(keep).length / Math.max(1, delaysMs.length);
  const impossible = share((delay) => delay < 100);
  const doubtful = share((delay) => delay >= 100 && delay < 150);
  const score = few ? null : 100 * Math.max(0, 1 - impossible - 0.5 * doubtful);
  const measures: Measure[] = (Object.keys(HUMAN) as MeasureId[]).map((id) => {
    const reference = HUMAN[id];
    const most = id === "pressesOnTarget" ? 1 : Infinity;
    const value = few ? null : Math.min(most, machine ? MACHINE[id] * random.between(0.9, 1.1) : Math.max(0, random.normal(reference.median, reference.spread * 0.75)));
    return { id, value, reference, deviation: value === null ? null : (value - reference.median) / reference.spread };
  });
  const away = measures.flatMap(({ deviation }) => (deviation === null ? [] : [Math.min(25, deviation ** 2)]));
  const likeness = few ? null : 100 * Math.exp(-Math.max(0, away.reduce((sum, value) => sum + value, 0) / away.length - 1) / 2);
  const summary: SessionSummary = {
    id: new Date(startedAt * 1000).toISOString().slice(0, 19).replaceAll(":", "-"),
    startedAt,
    seconds: seed.minutes * 60,
    stage: seed.stage,
    weapon: seed.weapon,
    bot: seed.bot,
    shots: Math.round(seed.presses * 1.4),
    hits: Math.round(seed.presses * (machine ? 1.2 : 0.8)),
    score: score === null || likeness === null ? null : (score * likeness) / 100,
    inReference: seed.inReference ?? false,
    ongoing: seed.ongoing ?? false,
  };
  return { session: summary, reactions: { appearances, hit, prefired, delaysMs, impossible, doubtful, score }, measures, likeness };
}

export const REFERENCE_MEASURES = HUMAN;

// ------------------------------------------------------------------------------------------------ détecteur

const BANDS = [3, 10, 20, 30, 45, 60];

/** `quality` : 1 pour un bon modèle ; en dessous, il perd surtout ce qui est loin. */
export function evaluate(quality: number, random: Random): EvaluationRow[] {
  return BANDS.slice(1).map((toMetres, index) => {
    const difficulty = [0.004, 0.02, 0.07, 0.19, 0.36][index] ?? 0.4;
    const kept = (loss: number) => Math.max(0, Math.min(1, 1 - (difficulty * loss) / quality + random.normal(0, 0.004)));
    return {
      fromMetres: BANDS[index] ?? 0,
      toMetres,
      found: kept(1),
      headError: (3.4 / (index + 1.4) + 0.4) / quality,
      headRecall: kept(1.6),
      headFalse: Math.max(0.002, (0.012 + difficulty * 0.12) / quality),
      bodyRecall: kept(1.1),
      bodyFalse: Math.max(0.002, (0.018 + difficulty * 0.16) / quality),
    };
  });
}

export function pastModels(now: number, random: Random): ModelInfo[] {
  const model = (id: string, days: number, builtin: boolean, parameters: number, steps: number, quality: number): ModelInfo => ({
    id,
    createdAt: Math.round(now - days * DAY),
    builtin,
    parameters,
    steps,
    evaluation: evaluate(quality, random),
  });
  return [model("base-384", 12, true, 2.9, 60_000, 0.94), model("loin-v2", 2.3, false, 2.9, 24_000, 1.32), model("petit-256", 6, false, 0.8, 18_000, 0.61)];
}
