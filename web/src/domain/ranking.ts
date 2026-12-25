import type { BenchConfig, Interruption, PlayerSummary, RunSummary, VisionLimit } from "../api/types";
import { benchKey, counts } from "./bench";
import { fixed, withUnit } from "./format";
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

/** Ce qui distingue ce résultat de tous ceux-là, en quelques mots : il en fait partie. */
export function traitsOf(own: RunSummary, all: readonly RunSummary[]): string[] {
  const varies = (of: (run: RunSummary) => string) => new Set(all.map(of)).size > 1;
  const rates = all.map(({ fps }) => fps);
  return [
    ...settingsOf(own.player, all.map(({ player }) => player)),
    ...conditions(own),
    varies(({ view }) => view.join()) && own.view.join(" × "),
    varies(({ gpu }) => gpu) && own.gpu,
    !sameRate(Math.min(...rates), Math.max(...rates)) && withUnit(fixed(own.fps, 0), "i/s"),
  ].filter((trait) => typeof trait === "string");
}

/** Le nom d'un réglage écrit par le jeu : « Tirer : oui ». */
const labelOf = (setting: string) => setting.slice(0, setting.lastIndexOf(" : "));

/** Les réglages d'un bot qui ne sont pas ceux de ses autres lignes. Celui qu'une autre a changé et pas lui est « d'origine ». */
function settingsOf(own: PlayerSummary, all: readonly PlayerSummary[]): string[] {
  if (own.kind !== "bot") return [];
  const lines = all.flatMap((player) => (player.kind === "bot" && player.name === own.name && player.version === own.version ? [player.changed] : []));
  const labels = [...new Set(lines.flat().map(labelOf))];
  return labels.flatMap((label) => {
    const said = lines.map((changed) => changed.find((setting) => labelOf(setting) === label));
    return new Set(said).size > 1 ? [own.changed.find((setting) => labelOf(setting) === label) ?? `${label} : d’origine`] : [];
  });
}

/** Pourquoi une épreuve n'est pas allée au bout. */
export function whyStopped(why: Interruption): string {
  switch (why.kind) {
    case "stopped":
      return "Tu as arrêté cette épreuve avant la fin.";
    case "botLeft":
      return `L’épreuve s’est arrêtée avant la fin : « ${why.name} » s’est déconnecté.`;
    case "modelMissing":
      return `L’épreuve s’est arrêtée : un modèle n’a pas pu être chargé, et sur un mannequin elle ne vaudrait rien. ${why.why}`;
    case "gameFailed":
      return `L’épreuve s’est arrêtée : le jeu n’a pas pu continuer. ${why.why}`;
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
    ...(changed.length > 1 ? [`${changed.length} réglages changés`] : changed),
    ...conditions({ rules, player }),
  ].filter((remark) => typeof remark === "string");
}

/** Au plus quatre résultats se comparent : au-delà, on ne distingue plus rien. */
export const MOST_COMPARED = 4;

export function comparePath(ids: readonly string[]): string {
  return `/resultats/comparer?ids=${ids.slice(0, MOST_COMPARED).join(",")}`;
}
