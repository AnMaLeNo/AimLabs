import type {
  Acquisition,
  AimHeight,
  BenchConfig,
  BenchResult,
  BenchStep,
  Case,
  CrossingConfig,
  CrossingPass,
  CrossingSeries,
  Estimate,
  Headline,
  SituationTrial,
  Span,
  Tracking,
  Variant,
  Zone,
} from "../src/api/types.ts";
import { summarizeAim } from "../src/domain/aim.ts";
import { isOutOfSight } from "../src/domain/plan.ts";
import type { Random } from "./random.ts";

/** Ce que vaut un joueur simulé. */
export interface Skill {
  /** De l'image à la balle, en millisecondes. */
  delay: number;
  jitter: number;
  /** Chance de voir la cible sur une image, tout près ; elle baisse avec la distance. */
  sight: number;
  /** Amène-t-il la vue sur la cible ? En °/s, à la louche. */
  turn: number;
  /** Chance, à chaque passage, de voir la cible là où il n'y a rien. */
  stray?: number;
}

/** Une épreuve jouée d'avance : ce qui se passe à chaque essai, et le résultat au bout. */
export interface Played {
  steps: { step: BenchStep; success: boolean }[];
  result: BenchResult;
  headline: Headline;
}

/** `sight` : jusqu'à combien de degrés du réticule il voit ; `null`, tout l'écran. */
export function play(bench: BenchConfig, skill: Skill, sight: number | null, random: Random): Played {
  switch (bench.kind) {
    case "crossing":
      return playCrossing(bench, skill, random);
    case "situations": {
      const trials = bench.cases.flatMap((name) => Array.from({ length: bench.trials }, (_, index) => situation(name, index, skill, random)));
      return {
        steps: trials.map((trial, index) => ({ step: { kind: "situation", case: trial.case, trial: (index % bench.trials) + 1 }, success: trial.success })),
        result: { kind: "situations", trials },
        headline: { value: trials.filter(({ success }) => success).length / Math.max(1, trials.length), unit: "share" },
      };
    }
    case "aim": {
      const acquisitions = Array.from({ length: bench.acquisitions }, () => acquire(random.pick(bench.distances), skill, sight, random));
      // Comme dans le jeu, toutes les vitesses se suivent à la même distance : celle du milieu.
      const middle = [...bench.distances].sort((a, b) => a - b)[Math.floor(bench.distances.length / 2)] ?? 10;
      const tracking = bench.trackingSpeeds.map((speed) => track(speed, middle, skill, random));
      const { denied, onTarget } = summarizeAim({ acquisitions, tracking }, sight);
      const parts = [denied, onTarget].filter((part) => part !== null);
      return {
        steps: [
          ...acquisitions.map(({ hitMs }, index) => ({ step: { kind: "acquisition", trial: index + 1 } as const, success: hitMs !== null })),
          ...tracking.map(({ speed, distance, onTarget }) => ({ step: { kind: "tracking", speed, distance } as const, success: onTarget > 0.5 })),
        ],
        result: { kind: "aim", acquisitions, tracking },
        headline: { value: parts.reduce((sum, part) => sum + part, 0) / Math.max(1, parts.length), unit: "share" },
      };
    }
  }
}

// ------------------------------------------------------------------------------------------------ traversée

/** Mesuré sur le vrai jeu, avec Jett : deux largeurs de cible de chaque côté du réticule. */
const REACH = 1.744;
const FRAME_MS = 1000 / 412;

/** Où son corps est sous le réticule, à cette hauteur : un morceau par bras, un pour le torse, un par jambe. */
const BODY: Record<AimHeight, Span[]> = {
  head: [{ from: -0.09, to: 0.09 }],
  chest: [
    { from: -0.28, to: -0.18 },
    { from: -0.16, to: 0.16 },
    { from: 0.18, to: 0.28 },
  ],
  pelvis: [
    { from: -0.39, to: -0.32 },
    { from: -0.21, to: 0.19 },
    { from: 0.32, to: 0.39 },
  ],
  knees: [
    { from: -0.26, to: -0.11 },
    { from: 0.11, to: 0.26 },
  ],
  feet: [
    { from: -0.26, to: -0.16 },
    { from: 0.16, to: 0.26 },
  ],
};

function playCrossing(bench: { kind: "crossing" } & CrossingConfig, skill: Skill, random: Random): Played {
  const { speeds } = bench;
  const series: CrossingSeries[] = bench.heights.flatMap((height) =>
    bench.distances.map((distance) => {
      const passes: CrossingPass[] = [];
      const search = new LimitSearch();
      for (let index = 0; index < speeds.passes; index++) {
        const speed = speeds.kind === "fixed" ? speeds.speed : Math.min(speeds.fastest, Math.max(speeds.slowest, search.next(index, random)));
        const pass = cross(bench, height, distance, speed, index % 2 === 0, skill, random);
        search.learn(speed, pass.success);
        passes.push(pass);
      }
      return { height, distance, limit: speeds.kind === "limit" && passes.some(({ success }) => success) ? search.estimate() : null, reach: REACH, passes };
    }),
  );
  const passes = series.flatMap((one) => one.passes);
  // Une distance où rien n'a réussi compte pour la vitesse la plus lente ; si rien n'a réussi nulle part, c'est zéro.
  const limits = series.map(({ limit }) => Math.log(limit?.value ?? (speeds.kind === "limit" ? speeds.slowest : 1)));
  const mean = series.some(({ limit }) => limit) ? Math.exp(limits.reduce((sum, value) => sum + value, 0) / limits.length) : 0;
  return {
    steps: series.flatMap(({ height, distance, passes }) => passes.map(({ speed, success }) => ({ step: { kind: "crossing", height, distance, speed } as const, success }))),
    result: { kind: "crossing", series },
    headline:
      speeds.kind === "limit"
        ? { value: mean, unit: "metresPerSecond" }
        : { value: passes.filter(({ success }) => success).length / Math.max(1, passes.length), unit: "share" },
  };
}

function cross(bench: CrossingConfig, height: AimHeight, distance: number, speed: number, rightwards: boolean, skill: Skill, random: Random): CrossingPass {
  const body = BODY[height];
  const start = body[0]?.from ?? 0;
  const sight = skill.sight * Math.exp(-distance / 48) * (height === "head" ? 0.8 : 1);
  const step = (speed * FRAME_MS) / 1000;
  const under = (at: number) => body.some(({ from, to }) => at >= from && at <= to);

  const seen: Span[] = [];
  const beside: Span[] = [];
  let rightMarks = 0;
  let wrongMarks = 0;
  let first: number | null = null;
  // La boîte que dessine un détecteur déborde le corps de quelques centimètres : c'est là que naissent les erreurs.
  for (let at = start - 0.3 + random.next() * step; at < -start + 0.1; at += step) {
    if (under(at)) {
      if (!random.chance(sight)) continue;
      rightMarks++;
      const last = seen.at(-1);
      const edge = body.find(({ from, to }) => at >= from && at <= to);
      const span = { from: Math.max(edge?.from ?? at, at - step / 2), to: Math.min(edge?.to ?? at, at + step / 2) };
      if (last && span.from - last.to < 1e-6) last.to = span.to;
      else seen.push(span);
      first ??= at;
    } else if (Math.abs(at) < -start + 0.08 && random.chance(0.1)) {
      beside.push({ from: at - step / 2, to: at + step / 2 });
    }
  }
  if (random.chance(skill.stray ?? 0.02)) {
    const at = random.between(REACH / 2, REACH - 0.2) * (random.chance(0.5) ? 1 : -1);
    wrongMarks = Math.max(1, Math.round(0.12 / step));
    beside.push({ from: at - (wrongMarks * step) / 2, to: at + (wrongMarks * step) / 2 });
  }

  // Il a vu passer un bras, mais c'est le torse qu'il vise : la balle attend qu'il soit là.
  const widest = body.reduce((best, span) => (span.to - span.from > best.to - best.from ? span : best));
  const shots = [];
  if (bench.success !== "seen" && first !== null) {
    for (let bullet = 0; bullet < (random.chance(0.04) ? 2 : 1); bullet++) {
      const at = Math.max(first, widest.from) + (speed * Math.max(1, random.normal(skill.delay, skill.jitter))) / 1000 + bullet * 0.12;
      const beside = body.length === 3 && (at < widest.from || at > widest.to);
      const hit: Zone | null = under(at) ? (height === "head" ? "head" : beside ? "arm" : "body") : null;
      shots.push({ at, delayMs: ((at - start) / speed) * 1000, hit });
    }
  }
  const success = bench.success === "seen" ? rightMarks > wrongMarks : shots.some(({ hit }) => hit !== null) && (bench.success === "hit" || shots.length === 1);
  const mirror = (value: number) => (rightwards ? value : -value);
  const mirrored = ({ from, to }: Span): Span => (rightwards ? { from, to } : { from: -to, to: -from });
  return {
    speed,
    rightwards,
    success,
    onTarget: body,
    seen: seen.map(mirrored).sort((a, b) => a.from - b.from),
    beside: beside.map(mirrored).sort((a, b) => a.from - b.from),
    rightMarks,
    wrongMarks,
    shots: shots.map((shot) => ({ ...shot, at: mirror(shot.at) })),
    firstMarkMs: first === null ? null : ((first - start) / speed) * 1000,
  };
}

/** Cherche la vitesse à laquelle un passage sur deux réussit, en tenant à jour ce qu'on croit de chacune. */
class LimitSearch {
  #speeds = Array.from({ length: 160 }, (_, index) => 0.5 * Math.exp((index / 159) * Math.log(200)));
  #belief = this.#speeds.map(() => 0);

  learn(speed: number, success: boolean): void {
    this.#belief = this.#belief.map((belief, index) => {
      const chance = 0.02 + 0.95 / (1 + Math.exp(5 * Math.log(speed / (this.#speeds[index] ?? 1))));
      return belief + Math.log(success ? chance : 1 - chance);
    });
  }

  next(index: number, random: Random): number {
    return index === 0 ? 100 : this.estimate().value * Math.exp(random.between(-0.42, 0.42));
  }

  estimate(): Estimate {
    const top = Math.max(...this.#belief);
    const weights = this.#belief.map((belief) => Math.exp(belief - top));
    const total = weights.reduce((sum, weight) => sum + weight, 0);
    const at = (share: number) => {
      let sum = 0;
      return this.#speeds[weights.findIndex((weight) => (sum += weight) >= share * total)] ?? 0;
    };
    return { value: at(0.5), low: at(0.05), high: at(0.95) };
  }
}

// ------------------------------------------------------------------------------------------------ situations

function situation(name: Case, index: number, skill: Skill, random: Random): SituationTrial {
  const late = Math.max(1, random.normal(skill.delay, skill.jitter));
  const base = { case: name, crossing: null };
  const far = name === "peekFar" || name === "flickFar";
  const seen = random.chance(skill.sight * (far ? 0.72 : 0.99));

  if (name === "sweep" || name === "sweepRamp" || name === "flickThrough") {
    const speed = [60, 150, 300, 600][index % 4] ?? 60;
    const ramp = [
      [100, 300],
      [300, 100],
      [200, 400],
      [400, 200],
    ][index % 4] as [number, number];
    const over = name === "sweep" ? speed : name === "sweepRamp" ? ramp[1] : random.between(180, 760);
    const halfWidthMs = (0.87 / over) * 1000;
    const surprise = name === "sweepRamp" ? (ramp[1] > ramp[0] ? 1.6 : -1.9) : name === "flickThrough" ? random.normal(0, 1.4) : 0;
    const shotErrorMs = seen ? random.normal(skill.delay * 0.18 + surprise, skill.jitter * 1.4 + 0.5) : null;
    const success = shotErrorMs !== null && Math.abs(shotErrorMs) <= halfWidthMs;
    // Le réticule arrive sur un bras avant le torse.
    const arrival = halfWidthMs * 1.7;
    const variant: Variant =
      name === "flickThrough"
        ? { kind: "through", degrees: index % 2 ? 60 : 30, at: [0.3, 0.5, 0.7][index % 3] ?? 0.5 }
        : { kind: "viewSpeed", before: name === "sweep" ? speed : ramp[0], on_target: over };
    return {
      ...base,
      variant,
      success,
      hit: success ? "body" : null,
      seenToHitMs: success ? random.between(1100, 1600) : null,
      onToHitMs: success ? arrival + (shotErrorMs ?? 0) : null,
      shots: seen ? 1 : 0,
      missed: seen && !success ? 1 : 0,
      missedMs: shotErrorMs === null || success ? [] : [arrival + shotErrorMs],
      crossing: { speed: over, halfWidthMs, shotErrorMs },
    };
  }

  const flick = name === "flickSide" || name === "flickFar";
  // Une première balle partie trop tôt, sur l'autre personne parfois, puis le plus souvent une qui touche : la cible est
  // atteinte, l'essai est raté quand même.
  const hasty = seen && random.chance(name === "peekOtherNear" ? 0.3 : 0.14);
  const hit = seen && (!hasty || random.chance(0.75));
  const degrees = random.between(14, 30) * (random.chance(0.5) ? 1 : -1);
  const speed = random.between(4, 9);
  const arrival = flick ? random.normal(455, 45) : (name === "crossHeld" ? 520 : 460) / speed;
  const early = -Math.abs(random.normal(skill.delay * 0.9, skill.jitter * 1.5));
  const onToHitMs = hasty ? early + 1000 / 9.75 : late + (flick ? random.between(2, 26) : random.between(0, 9));
  return {
    ...base,
    variant: flick ? { kind: "angle", degrees } : { kind: "targetSpeed", speed },
    success: hit && !hasty,
    hit: hit ? random.pick<Zone>(["body", "body", "body", "arm", "head"]) : null,
    seenToHitMs: hit ? arrival + onToHitMs : null,
    onToHitMs: hit ? onToHitMs : null,
    shots: (hasty ? 1 : 0) + (hit ? 1 : 0),
    missed: hasty ? 1 : 0,
    missedMs: hasty ? [early] : [],
  };
}

// ------------------------------------------------------------------------------------------------ visée

function acquire(distance: number, skill: Skill, sight: number | null, random: Random): Acquisition {
  const angle = random.between(5, 35);
  const found = !isOutOfSight({ angle, distance }, sight) && random.chance(skill.sight * (distance > 20 ? 0.9 : 1));
  const reachMs = found ? skill.delay + 40 + (angle / skill.turn) * 1000 * random.between(0.85, 1.3) + distance * 1.4 : null;
  const hitMs = reachMs !== null && random.chance(0.94) ? reachMs + random.between(4, 46) : null;
  return { angle, distance, reachMs, hitMs, hit: hitMs === null ? null : random.pick<Zone>(["head", "body", "body"]), shots: hitMs === null ? 0 : random.chance(0.2) ? 2 : 1 };
}

function track(speed: number, distance: number, skill: Skill, random: Random): Tracking {
  const lag = (speed * (skill.delay + 30)) / 1000;
  const meanError = ((lag / distance) * 180) / Math.PI + random.between(0.08, 0.2);
  const halfWidth = ((0.24 / distance) * 180) / Math.PI;
  return { speed, distance, meanError, onTarget: Math.min(0.99, Math.max(0.05, 1 / (1 + (meanError / halfWidth) ** 2.2) + random.normal(0, 0.02))) };
}
