import type { BenchConfig, PlayerSummary, RunSummary } from "../api/types";
import { benchKey, counts } from "./bench";
import { median } from "./stats";

/** Un bot dans une version donnée, une personne, ou le jeu lui-même : ce qui se classe. */
export interface Standing {
  key: string;
  player: PlayerSummary;
  /** Du plus récent au plus ancien. */
  runs: RunSummary[];
  latest: RunSummary;
  best: RunSummary;
  median: number;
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

function playerKey(player: PlayerSummary): string {
  return player.kind === "bot" ? `bot ${player.name} ${player.version}` : player.kind;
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
    const standings = collect(group.filter(counts), ({ player }) => playerKey(player)).flatMap(([standing, own]) => {
      const [latest] = own;
      const best = own.reduce<RunSummary | undefined>((top, run) => (top && top.headline.value >= run.headline.value ? top : run), undefined);
      if (!latest || !best) return [];
      return [{ key: standing, player: latest.player, runs: own, latest, best, median: median(own.map(({ headline }) => headline.value)) ?? 0 }];
    });
    return [
      {
        key,
        bench: first.bench,
        standings: standings.filter(({ player }) => player.kind !== "oracle").sort((a, b) => b.median - a.median),
        ceiling: standings.find(({ player }) => player.kind === "oracle") ?? null,
        aside: group.filter((run) => !counts(run)),
        count: group.length,
      },
    ];
  });
}

/** Ce qui rend un résultat particulier. */
export function remarksOf({ interrupted, rules, player }: Pick<RunSummary, "interrupted" | "rules" | "player">): string[] {
  const bot = player.kind === "bot";
  return [
    interrupted && "partiel",
    bot && rules.truth && "savait où sont les cibles",
    bot && player.remote && "autre machine",
    bot && rules.vision !== "native" && "image réduite",
  ].filter((remark) => remark !== false);
}

/** Au plus quatre résultats se comparent : au-delà, on ne distingue plus rien. */
export const MOST_COMPARED = 4;

export function comparePath(ids: readonly string[]): string {
  return `/resultats/comparer?ids=${ids.slice(0, MOST_COMPARED).join(",")}`;
}
