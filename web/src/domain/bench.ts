import type { AimHeight, BenchConfig, BenchStep, Case, CrossingResult, CrossingSeries, CrossingSpeeds, CrossingSuccess, Estimate, Headline, LabInfo, PlayerSummary, Run, RunSummary } from "../api/types";
import { fixed, list, metres, percent, plain, plural, withUnit } from "./format.ts";

export type BenchKind = BenchConfig["kind"];
export type Config<K extends BenchKind> = Extract<BenchConfig, { kind: K }>;

// ------------------------------------------------------------------------------------------------ les mots

export const BENCH_KINDS: readonly BenchKind[] = ["crossing", "situations", "aim"];

/** `short` : son nom là où la place manque. */
export const BENCH_TEXTS: Record<BenchKind, { name: string; short: string; question: string; how: string; who: string }> = {
  crossing: {
    name: "Traversée",
    short: "Traversée",
    question: "Jusqu’à quelle vitesse la cible peut-elle passer sous le réticule sans lui échapper ?",
    how: "La vue est fixe et la cible traverse l’image, de plus en plus vite ou toujours à la même allure.",
    who: "Pour un bot qui tire sans viser.",
  },
  situations: {
    name: "Situations de partie",
    short: "Situations",
    question: "Tire-t-il au bon moment quand c’est une main qui bouge la vue ?",
    how: "Un joueur simulé vise comme avec une souris et ne tire jamais : chaque balle vient du bot.",
    who: "Pour un bot qui tire sans viser.",
  },
  aim: {
    name: "Visée",
    short: "Visée",
    question: "En combien de temps rejoint-il la cible, et reste-t-il dessus ?",
    how: "La cible apparaît loin du réticule : il faut y amener la vue, puis la suivre pendant qu’elle bouge.",
    who: "Pour un bot qui vise, ou pour toi à la souris.",
  },
};

export const SUCCESS_TEXTS: Record<CrossingSuccess, { name: string; help: string }> = {
  seen: { name: "Vue", help: "Le bot l’a signalée au moins une fois pendant qu’elle était sous le réticule. Il ne tire pas : c’est sa vue seule qui est jugée." },
  hit: { name: "Touchée", help: "Au moins une balle l’a touchée, peu importe combien sont parties." },
  oneBullet: { name: "Une seule balle", help: "Une seule balle est partie, et elle l’a touchée." },
};

export const HEIGHTS: readonly AimHeight[] = ["head", "chest", "pelvis", "knees", "feet"];

export const HEIGHT_NAMES: Record<AimHeight, string> = {
  head: "tête",
  chest: "poitrine",
  pelvis: "bassin",
  knees: "genoux",
  feet: "pieds",
};

export const CASES: readonly Case[] = [
  "flickSide",
  "peekHeld",
  "crossHeld",
  "peekOtherFar",
  "peekOtherNear",
  "sweep",
  "sweepRamp",
  "flickThrough",
  "peekFar",
  "flickFar",
];

/** Les cas où le réticule traverse une cible déjà là : on y juge l'instant de la balle, pas un temps de réaction. */
export const PASSING_CASES: readonly Case[] = ["sweep", "sweepRamp", "flickThrough"];

export const CASE_TEXTS: Record<Case, { name: string; help: string }> = {
  flickSide: { name: "Apparition de côté", help: "Une cible apparaît sur le côté ; le joueur réagit et donne un coup de souris dessus." },
  peekHeld: { name: "Sortie de mur attendue", help: "Le réticule attend au bord d’un mur ; la cible en sort dessous." },
  crossHeld: { name: "Passage gardé", help: "Le réticule attend entre deux murs ; la cible traverse le passage." },
  peekOtherFar: { name: "Sortie de mur, quelqu’un au loin", help: "La cible sort du mur pendant qu’une autre personne est visible loin à l’opposé." },
  peekOtherNear: { name: "Sortie de mur, quelqu’un à côté", help: "La cible sort du mur pendant qu’une autre personne est visible à un mètre." },
  sweep: { name: "Balayage régulier", help: "La cible est là depuis un moment ; le réticule la balaie à vitesse constante." },
  sweepRamp: { name: "Balayage qui change d’allure", help: "Le même balayage, mais la main accélère ou freine juste avant la cible." },
  flickThrough: { name: "Coup de souris qui traverse", help: "Un coup de souris qui passe sur la cible au lieu de s’y arrêter." },
  peekFar: { name: "Sortie de mur à 30 m", help: "La sortie de mur attendue, avec les murs à 30 m." },
  flickFar: { name: "Apparition de côté à 30 m", help: "L’apparition de côté, à 30 m." },
};

export interface Names {
  agent(slug: string): string;
  weapon(slug: string): string;
}

export function namesFrom(lab: Pick<LabInfo, "agents" | "weapons"> | undefined): Names {
  const find = (items: readonly { slug: string; name: string }[] | undefined, slug: string) =>
    items?.find((item) => item.slug === slug)?.name ?? slug.charAt(0).toUpperCase() + slug.slice(1);
  return { agent: (slug) => find(lab?.agents, slug), weapon: (slug) => find(lab?.weapons, slug) };
}

// ------------------------------------------------------------------------------------------------ comparer des réglages

const ascending = (a: number, b: number) => a - b;

/** Le même réglage écrit toujours pareil : choisir 10 m puis 5 m, ou l'inverse, c'est la même épreuve. */
export function canonical(bench: BenchConfig): BenchConfig {
  switch (bench.kind) {
    case "crossing":
      return { ...bench, distances: [...bench.distances].sort(ascending), heights: HEIGHTS.filter((height) => bench.heights.includes(height)) };
    case "situations":
      return { ...bench, cases: CASES.filter((name) => bench.cases.includes(name)) };
    case "aim":
      return { ...bench, distances: [...bench.distances].sort(ascending), trackingSpeeds: [...bench.trackingSpeeds].sort(ascending) };
  }
}

/** Deux épreuves ont la même clé quand leurs résultats se comparent. */
export function benchKey(bench: BenchConfig): string {
  return JSON.stringify(canonical(bench), (_, value: unknown) =>
    value !== null && typeof value === "object" && !Array.isArray(value)
      ? Object.fromEntries(Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1)))
      : value,
  );
}

export function sameBench(a: BenchConfig, b: BenchConfig): boolean {
  return benchKey(a) === benchKey(b);
}

export interface Field {
  label: string;
  value: string;
  /** Le nombre derrière le texte, s'il vient d'une mesure : deux mesures proches ne font pas une différence. */
  amount?: number;
}

/** Les réglages d'une épreuve, dans l'ordre où ils se lisent. */
export function benchFields(bench: BenchConfig, names: Names): Field[] {
  const target = { label: "Cible", value: names.agent(bench.target) };
  const weapon = { label: "Arme", value: names.weapon(bench.weapon) };
  switch (bench.kind) {
    case "crossing": {
      const { speeds } = bench;
      return [
        { label: "Réussie si", value: SUCCESS_TEXTS[bench.success].name.toLowerCase() },
        speeds.kind === "limit"
          ? { label: "Vitesse", value: `cherchée de ${plain(speeds.slowest)} à ${withUnit(plain(speeds.fastest), "m/s")}` }
          : { label: "Vitesse", value: `fixe, ${withUnit(plain(speeds.speed), "m/s")}` },
        { label: "Passages par distance", value: plain(speeds.passes) },
        { label: "Distances", value: distances(bench.distances) },
        { label: "Réticule sur", value: list(bench.heights.map((height) => HEIGHT_NAMES[height])) },
        target,
        ...(bench.success === "seen" ? [] : [weapon]),
      ];
    }
    case "situations":
      return [
        { label: "Situations", value: bench.cases.length === CASES.length ? "les dix" : list(bench.cases.map((name) => CASE_TEXTS[name].name.toLowerCase())) },
        { label: "Essais par situation", value: plain(bench.trials) },
        target,
        weapon,
        { label: "Tirage", value: `n° ${bench.seed}` },
      ];
    case "aim":
      return [
        { label: "Apparitions", value: plain(bench.acquisitions) },
        {
          label: "Suivi",
          value: bench.trackingSpeeds.length === 0 ? "aucun" : `${withUnit(plain(bench.trackingSeconds), "s")} à ${withUnit(list(bench.trackingSpeeds.map((speed) => plain(speed))), "m/s")}`,
        },
        { label: "Distances", value: distances(bench.distances) },
        target,
        weapon,
        { label: "Tirage", value: `n° ${bench.seed}` },
      ];
  }
}

export interface Difference {
  label: string;
  /** La valeur de chacun, dans l'ordre donné. `null` : cette ligne n'existe pas chez lui. */
  values: (string | null)[];
}

/** Deux mesures qui s'écartent de moins que cela disent la même chose. */
const SAME_WITHIN = 0.05;

/**
 * Plusieurs listes de réglages ou de mesures, rangées ligne par ligne ; seulement ce qui les distingue, ou tout. Une
 * liste nulle n'est pas concernée (les paramètres d'un bot, pour une personne) : elle ne fait pas de différence.
 */
export function lineUp(lists: readonly (readonly Field[] | null)[], everything = false): Difference[] {
  const labels = [...new Set(lists.flatMap((fields) => fields?.map(({ label }) => label) ?? []))];
  return labels.flatMap((label) => {
    const found = lists.map((fields) => fields?.find((field) => field.label === label));
    const concerned = found.filter((_, index) => lists[index] !== null);
    return everything || !alike(concerned) ? [{ label, values: found.map((field) => field?.value ?? null) }] : [];
  });
}

function alike(fields: readonly (Field | undefined)[]): boolean {
  if (new Set(fields.map((field) => field?.value)).size === 1) return true;
  const amounts = fields.map((field) => field?.amount);
  return amounts.every((amount) => amount !== undefined) && Math.max(...amounts) - Math.min(...amounts) <= SAME_WITHIN * Math.max(...amounts.map(Math.abs));
}

/** Ce qui distingue ces épreuves. Vide : leurs résultats se comparent. */
export function benchDifferences(benches: readonly BenchConfig[], names: Names): Difference[] {
  return lineUp(benches.map((bench) => [{ label: "Épreuve", value: BENCH_TEXTS[bench.kind].name }, ...benchFields(canonical(bench), names)]));
}

/** Tous les réglages en une ligne : deux épreuves différentes n'ont jamais la même. */
export function describeBench(bench: BenchConfig, names: Names): string {
  const { speeds } = DEFAULTS.crossing;
  switch (bench.kind) {
    case "crossing": {
      const usual = bench.speeds.kind === "limit" && speeds.kind === "limit" && bench.speeds.slowest === speeds.slowest && bench.speeds.fastest === speeds.fastest;
      return [
        SUCCESS_TEXTS[bench.success].name.toLowerCase(),
        bench.speeds.kind === "limit"
          ? `vitesse limite en ${plural(bench.speeds.passes, "passage")}${usual ? "" : ` de ${plain(bench.speeds.slowest)} à ${withUnit(plain(bench.speeds.fastest), "m/s")}`}`
          : `${plural(bench.speeds.passes, "passage")} à ${withUnit(plain(bench.speeds.speed), "m/s")}`,
        distances(bench.distances),
        list(bench.heights.map((height) => HEIGHT_NAMES[height])),
        names.agent(bench.target),
        ...(bench.success === "seen" ? [] : [names.weapon(bench.weapon)]),
      ].join(", ");
    }
    case "situations":
      return [
        bench.cases.length === CASES.length ? "les dix" : list(bench.cases.map((name) => CASE_TEXTS[name].name.toLowerCase())),
        `${plural(bench.trials, "essai")} chacune`,
        ...common(bench, names),
      ].join(", ");
    case "aim":
      return [
        plural(bench.acquisitions, "apparition"),
        ...(bench.trackingSpeeds.length === 0 ? [] : [`suivi de ${withUnit(plain(bench.trackingSeconds), "s")} à ${withUnit(list(bench.trackingSpeeds.map((speed) => plain(speed))), "m/s")}`]),
        distances(bench.distances),
        ...common(bench, names),
      ].join(", ");
  }
}

function common({ target, weapon, seed }: { target: string; weapon: string; seed: number }, names: Names): string[] {
  return [names.agent(target), names.weapon(weapon), ...(seed === DEFAULTS.aim.seed ? [] : [`tirage n° ${seed}`])];
}

function distances(values: readonly number[]): string {
  return withUnit(list(values.map((value) => plain(value))), "m");
}

// ------------------------------------------------------------------------------------------------ des réglages prêts

export type Preset = "quick" | "full";

export const PRESET_NAMES: Record<Preset, string> = { quick: "Rapide", full: "Complète" };

/** Les réglages de départ d'une épreuve : ceux du jeu. */
export const DEFAULTS: { [K in BenchKind]: Config<K> } = {
  crossing: {
    kind: "crossing",
    success: "oneBullet",
    speeds: { kind: "limit", passes: 24, slowest: 0.5, fastest: 400 },
    distances: [5, 10, 20, 30],
    heights: ["chest"],
    target: "jett",
    weapon: "operator",
  },
  situations: { kind: "situations", cases: [...CASES], trials: 8, target: "jett", weapon: "vandal", seed: 1 },
  aim: {
    kind: "aim",
    acquisitions: 24,
    trackingSeconds: 8,
    trackingSpeeds: [2, 5],
    distances: [8, 15, 25],
    target: "jett",
    weapon: "vandal",
    seed: 1,
  },
};

/** Un réglage prêt dit combien mesurer. Ce qu'on mesure (réussite, hauteur, cible, arme) reste comme choisi. */
export function withPreset(bench: BenchConfig, preset: Preset): BenchConfig {
  const quick = preset === "quick";
  switch (bench.kind) {
    case "crossing": {
      const passes = quick ? 10 : 24;
      return { ...bench, speeds: { ...bench.speeds, passes }, distances: quick ? [5, 15] : [...DEFAULTS.crossing.distances] };
    }
    case "situations":
      return { ...bench, cases: quick ? ["flickSide", "peekHeld", "crossHeld", "sweep"] : [...CASES], trials: quick ? 4 : 8 };
    case "aim":
      return { ...bench, ...(quick ? { acquisitions: 10, trackingSeconds: 4, trackingSpeeds: [5], distances: [8, 15] } : amountOfAim()) };
  }
}

function amountOfAim() {
  const { acquisitions, trackingSeconds, trackingSpeeds, distances } = DEFAULTS.aim;
  return { acquisitions, trackingSeconds, trackingSpeeds: [...trackingSpeeds], distances: [...distances] };
}

export function presetOf(bench: BenchConfig): Preset | null {
  return (["quick", "full"] as const).find((preset) => sameBench(bench, withPreset(bench, preset))) ?? null;
}

/** Qui passera l'épreuve, d'après le jeu : tirer sans viser est l'affaire d'un bot, on l'attend ; viser, une personne aussi. */
export function playerOf(bench: BenchConfig, botConnected: boolean): "bot" | "human" {
  return bench.kind === "aim" && !botConnected ? "human" : "bot";
}

// ------------------------------------------------------------------------------------------------ les résultats

export function headlineText({ value, unit }: Headline): string {
  return unit === "share" ? percent(value) : withUnit(fixed(value, 1), "m/s");
}

/** Ce que compte ce chiffre. La note d'une visée n'est pas une part de réussites : voir `summarizeAim`. */
export function headlineName({ headline, bench }: Pick<RunSummary, "headline" | "bench">): string {
  if (headline.unit === "metresPerSecond") return "Vitesse limite";
  return { crossing: "Passages réussis", situations: "Essais réussis", aim: "Note" }[bench.kind];
}

/**
 * Une vitesse limite. La recherche ne sort pas des vitesses essayées : arrivée au bout, la vraie peut être au-delà.
 */
export function limitText(limit: Estimate, speeds: CrossingSpeeds): string {
  const text = withUnit(fixed(limit.value, 1), "m/s");
  if (speeds.kind !== "limit") return text;
  if (limit.value >= speeds.fastest) return `${text} ou plus`;
  return limit.value <= speeds.slowest ? `${text} ou moins` : text;
}

/** La limite d'une série. Sans un seul passage réussi il n'y en a pas : la recherche rend la vitesse d'où elle est partie. */
export function limitOf({ limit, passes }: Pick<CrossingSeries, "limit" | "passes">): Estimate | null {
  return passes.some(({ success }) => success) ? limit : null;
}

/** Les limites trouvées avec le réticule à cette hauteur, une par distance. */
export function limitsAt({ series }: CrossingResult, height: AimHeight): { distance: number; limit: Estimate }[] {
  return series.flatMap((one) => {
    const limit = one.height === height ? limitOf(one) : null;
    return limit ? [{ distance: one.distance, limit }] : [];
  });
}

/** Une limite trouvée au bout des vitesses essayées n'est qu'une borne ; la note, qui en est la moyenne, aussi. */
export function headlineBound({ bench, result }: Pick<Run, "bench" | "result">): "au moins" | "au plus" | null {
  if (bench.kind !== "crossing" || bench.speeds.kind !== "limit" || result.kind !== "crossing") return null;
  const { slowest, fastest } = bench.speeds;
  const over = result.series.some(({ limit }) => limit !== null && limit.value >= fastest);
  const under = result.series.some(({ limit }) => limit !== null && limit.value <= slowest);
  if (over === under) return null;
  return over ? "au moins" : "au plus";
}

/** Le grand chiffre d'un résultat, et ce qu'il compte. */
export function headlineOf(run: Pick<Run, "bench" | "result" | "headline">): { name: string; value: string } {
  const { result, headline } = run;
  if (headline.unit === "metresPerSecond" && result.kind === "crossing") {
    const passes = result.series.flatMap((series) => series.passes);
    if (passes.length > 0 && !passes.some(({ success }) => success)) return { name: "Passages réussis", value: `0 sur ${passes.length}` };
  }
  const bound = headlineBound(run);
  return { name: `${headlineName(run)}${bound ? `, ${bound}` : ""}`, value: headlineText(headline) };
}

export function playerName(player: PlayerSummary): string {
  switch (player.kind) {
    case "human":
      return "Toi, à la souris";
    case "oracle":
      return "Le jeu (plafond)";
    case "bot":
      return player.name;
  }
}

/** Entre-t-il au classement ? Un résultat partiel, ou obtenu en sachant où sont les cibles, ne dit pas ce que vaut un bot. */
export function counts(run: Pick<RunSummary, "interrupted" | "rules" | "player">): boolean {
  return !run.interrupted && !(run.rules.truth && run.player.kind === "bot");
}

export function describeStep(step: BenchStep): string {
  switch (step.kind) {
    case "waitingForBot":
      return "En attente du bot";
    case "settling":
      return "Mise en place";
    case "crossing":
      return `${metres(step.distance)}, réticule sur ${HEIGHT_NAMES[step.height]}, ${withUnit(fixed(step.speed, 1), "m/s")}`;
    case "situation":
      return CASE_TEXTS[step.case].name;
    case "acquisition":
      return "La cible apparaît, il faut la rejoindre";
    case "tracking":
      return `Suivi à ${metres(step.distance)}, ${withUnit(plain(step.speed), "m/s")}`;
  }
}
