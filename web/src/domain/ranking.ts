import type { BenchConfig, Interruption, PlayerSummary, RunSummary, VisionLimit } from "../api/types";
import { benchKey, counts } from "./bench";
import { fixed, quoted, typeset, withUnit } from "./format";
import { median } from "./stats";

/** Un bot dans une version et avec des réglages donnés, une personne, ou le jeu lui-même, dans les mêmes conditions : ce qui se classe. */
export interface Standing {
  key: string;
  player: PlayerSummary;
  /** Du plus récent au plus ancien. */
  runs: RunSummary[];
  latest: RunSummary;
  best: RunSummary;
  median: number;
  /** Ce qui distingue cette ligne des autres, en quelques mots. */
  traits: string[];
}

/** Une épreuve aux réglages identiques, et tous ceux qui l'ont passée. */
export interface BenchGroup {
  key: string;
  bench: BenchConfig;
  /** Du meilleur au moins bon. */
  standings: Standing[];
  /** Ce que le jeu lui-même obtient, en connaissant la vérité. */
  ceiling: Standing | null;
  /** Les résultats qui ne se comparent pas : partiels, ou obtenus en sachant où étaient les cibles. */
  aside: RunSummary[];
  count: number;
}

/** Tout ce qui doit être égal pour que deux résultats se rangent ensemble, la cadence du jeu mise à part. Le plafond, lui, ne dépend de rien. */
function lineKey({ player, rules, view, gpu }: RunSummary): string {
  if (player.kind === "oracle") return "oracle";
  return JSON.stringify([player.kind === "bot" ? [player.name, player.version, player.remote, player.changed, rules.vision] : "human", view, gpu]);
}

/**
 * Deux cadences se valent quand elles séparent leurs images d'à peu près le même temps : un bot ne voit la cible plus tôt
 * que de cet écart-là. À 400 ou 450 images par seconde, c'est un tiers de milliseconde.
 */
export function sameRate(a: number, b: number): boolean {
  const [short, long] = [1000 / Math.max(a, b), 1000 / Math.min(a, b)];
  return long - short <= Math.max(0.5, short / 10);
}

/** Sépare des résultats qui n'ont pas été obtenus à la même cadence. */
function byRate(runs: readonly RunSummary[]): RunSummary[][] {
  const alike: RunSummary[][] = [];
  for (const run of [...runs].sort((a, b) => b.fps - a.fps)) {
    const last = alike.at(-1);
    if (last?.[0] && (run.player.kind === "oracle" || sameRate(last[0].fps, run.fps))) last.push(run);
    else alike.push([run]);
  }
  return alike.map((together) => together.sort((a, b) => b.startedAt - a.startedAt));
}

function collect<T>(items: readonly T[], keyOf: (item: T) => string): [string, T[]][] {
  const groups = new Map<string, T[]>();
  for (const item of items) {
    const key = keyOf(item);
    const group = groups.get(key);
    if (group) group.push(item);
    else groups.set(key, [item]);
  }
  return [...groups];
}

/** Classe les résultats, épreuve par épreuve. Celle qu'on a passée en dernier vient en premier. */
export function rankRuns(runs: readonly RunSummary[]): BenchGroup[] {
  const recent = [...runs].sort((a, b) => b.startedAt - a.startedAt);
  return collect(recent, ({ bench }) => benchKey(bench)).flatMap(([key, group]) => {
    const [first] = group;
    if (!first) return [];
    const lines = collect(group.filter(counts), lineKey)
      .flatMap(([line, own]) => byRate(own).map((together, index) => ({ key: `${line} ${index}`, runs: together })))
      .flatMap(({ key: line, runs: own }) => {
        const [latest] = own;
        const best = own.reduce<RunSummary | undefined>((top, run) => (top && top.headline.value >= run.headline.value ? top : run), undefined);
        return latest && best ? [{ key: line, player: latest.player, runs: own, latest, best, median: median(own.map(({ headline }) => headline.value)) ?? 0 }] : [];
      });
    const ranked = lines.filter(({ player }) => player.kind !== "oracle");
    const ceiling = lines.find(({ player }) => player.kind === "oracle");
    return [
      {
        key,
        bench: first.bench,
        standings: ranked.map((line) => ({ ...line, traits: traitsOf(line.latest, ranked.map(({ latest }) => latest)) })).sort((a, b) => b.median - a.median),
        ceiling: ceiling ? { ...ceiling, traits: [] } : null,
        aside: group.filter((run) => !counts(run)),
        count: group.length,
      },
    ];
  });
}

// ------------------------------------------------------------------------------------------------ ce qui distingue

const VISIONS: Record<VisionLimit, string | null> = { native: null, low: "image à 360 lignes", tiny: "image à 180 lignes" };

/** Ce qui rend un résultat particulier, quels que soient les autres. */
function conditions({ rules, player }: Pick<RunSummary, "rules" | "player">): string[] {
  if (player.kind !== "bot") return [];
  return [player.remote && "autre machine", VISIONS[rules.vision]].filter((what) => typeof what === "string");
}

const sameBot = (a: PlayerSummary, b: PlayerSummary) => a.kind === "bot" && b.kind === "bot" && a.name === b.name && a.version === b.version;
const sameScreen = (a: RunSummary, b: RunSummary) => a.view.join() === b.view.join();
const cardOf = ({ gpu }: RunSummary) => `sur ${gpu.replace(/^NVIDIA (GeForce )?/, "")}`;
const rateOf = ({ fps }: RunSummary) => withUnit(fixed(fps, 0), "i/s");

/** Ce qu'une ligne du classement a de particulier : ce qui y est comme dans la plupart des autres ne se dit pas. */
function traitsOf(own: RunSummary, all: readonly RunSummary[]): string[] {
  const onSameCard = all.filter(({ gpu }) => gpu === own.gpu);
  const onSameScreen = onSameCard.filter((run) => sameScreen(run, own));
  return [
    ...settingsOf(own.player, all.map(({ player }) => player)),
    ...conditions(own),
    isUnusual(own, all, (a, b) => a.gpu === b.gpu) && cardOf(own),
    isUnusual(own, onSameCard, sameScreen) && own.view.join(" × "),
    isUnusual(own, onSameScreen, (a, b) => sameRate(a.fps, b.fps)) && rateOf(own),
  ].filter((trait) => typeof trait === "string");
}

/** La plupart de ces lignes ne sont-elles pas comme celle-ci ? À égalité, la première fait l'usage. */
function isUnusual(own: RunSummary, lines: readonly RunSummary[], alike: (a: RunSummary, b: RunSummary) => boolean): boolean {
  const like = (line: RunSummary) => lines.filter((other) => alike(line, other)).length;
  const usual = lines.reduce((most, line) => (like(line) > like(most) ? line : most), lines[0] ?? own);
  return !alike(own, usual);
}

/** Les réglages que ce bot n'a pas sur toutes ses lignes. Ce qui n'est pas dit est d'origine. */
function settingsOf(own: PlayerSummary, all: readonly PlayerSummary[]): string[] {
  if (own.kind !== "bot") return [];
  const lines = all.flatMap((player) => (player.kind === "bot" && sameBot(player, own) ? [player.changed] : []));
  const particular = own.changed.filter((setting) => !lines.every((changed) => changed.includes(setting)));
  if (particular.length > 3) return [`${particular.length} réglages changés`];
  if (particular.length > 0) return particular.map(typeset);
  return own.changed.length === 0 && lines.some((changed) => changed.length > 0) ? ["réglages d’origine"] : [];
}

/** Ce qui n'était pas pareil pour cet autre résultat de la même épreuve : un écart peut venir de là. */
export function unlike(other: RunSummary, own: RunSummary): string[] {
  const { player } = other;
  const samePlayer = sameBot(player, own.player);
  return [
    samePlayer && player.kind === "bot" && own.player.kind === "bot" && player.changed.join() !== own.player.changed.join() && "autres réglages",
    player.kind === "bot" && other.rules.vision !== own.rules.vision && (VISIONS[other.rules.vision] ?? "image intacte"),
    player.kind === "bot" && own.player.kind === "bot" && player.remote !== own.player.remote && (player.remote ? "autre machine" : "machine du jeu"),
    ...(other.gpu !== own.gpu ? [cardOf(other)] : [!sameScreen(other, own) && other.view.join(" × "), !sameRate(other.fps, own.fps) && rateOf(other)]),
  ].filter((difference) => typeof difference === "string");
}

/** Pourquoi une épreuve n'est pas allée au bout. */
export function whyStopped(why: Interruption): string {
  switch (why.kind) {
    case "stopped":
      return "Tu as arrêté cette épreuve avant la fin.";
    case "botLeft":
      return `L’épreuve s’est arrêtée avant la fin : ${quoted(why.name)} s’est déconnecté.`;
    case "modelMissing":
      return `L’épreuve s’est arrêtée : un modèle n’a pas pu être chargé, et sur un mannequin elle ne vaudrait rien. ${typeset(why.why)}`;
    case "gameFailed":
      return `L’épreuve s’est arrêtée : le jeu n’a pas pu continuer. ${typeset(why.why)}`;
  }
}

/** La même raison en deux mots, là où la place manque. */
export function stopRemark({ kind }: Interruption): string {
  return { stopped: "arrêtée exprès", botLeft: "bot parti", modelMissing: "modèle manquant", gameFailed: "panne du jeu" }[kind];
}

/** Ce qui rend un résultat particulier, dans une liste. */
export function remarksOf({ interrupted, rules, player }: Pick<RunSummary, "interrupted" | "rules" | "player">): string[] {
  const changed = player.kind === "bot" ? player.changed : [];
  return [
    interrupted && `partiel, ${stopRemark(interrupted)}`,
    player.kind === "bot" && rules.truth && "savait où sont les cibles",
    ...(changed.length > 1 ? [`${changed.length} réglages changés`] : changed.map(typeset)),
    ...conditions({ rules, player }),
  ].filter((remark) => typeof remark === "string");
}

/** Au plus quatre résultats se comparent : au-delà, on ne distingue plus rien. */
export const MOST_COMPARED = 4;

export function comparePath(ids: readonly string[]): string {
  return `/resultats/comparer?ids=${ids.slice(0, MOST_COMPARED).join(",")}`;
}
