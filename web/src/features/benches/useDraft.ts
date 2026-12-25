import { useState } from "react";
import { useLocation } from "react-router";

import type { BenchConfig, BenchPlayer } from "../../api/types";
import { BENCH_KINDS, type BenchKind, canonical, type Config, DEFAULTS } from "../../domain/bench";

const STORED = "aimlabs.epreuves";

/** Qui peut viser : un bot, ou la personne. Tirer sans viser est l'affaire d'un bot. */
export type Aimer = Exclude<BenchPlayer, "oracle">;

interface Drafts {
  kind: BenchKind;
  aimer: Aimer;
  benches: { [K in BenchKind]: Config<K> };
}

/** Les épreuves telles qu'on les a laissées : on revient souvent pour repasser la même. */
function stored(): Drafts {
  let known: Partial<Drafts> = {};
  try {
    known = JSON.parse(localStorage.getItem(STORED) ?? "{}") as Partial<Drafts>;
  } catch {
    // Un texte abîmé vaut une première visite.
  }
  return {
    kind: BENCH_KINDS.find((kind) => kind === known.kind) ?? "crossing",
    aimer: known.aimer === "human" ? "human" : "bot",
    benches: {
      crossing: { ...DEFAULTS.crossing, ...known.benches?.crossing },
      situations: { ...DEFAULTS.situations, ...known.benches?.situations },
      aim: { ...DEFAULTS.aim, ...known.benches?.aim },
    },
  };
}

function withBench(drafts: Drafts, bench: BenchConfig): Drafts {
  return { ...drafts, kind: bench.kind, benches: { ...drafts.benches, [bench.kind]: canonical(bench) } };
}

/** L'épreuve qu'on prépare. Une autre page peut en proposer une (« Repasser cette épreuve ») : elle prend sa place, et qui l'avait passée aussi. */
export function useDraft() {
  const { state } = useLocation() as { state: { bench?: BenchConfig; player?: BenchPlayer } | null };
  const [drafts, setDrafts] = useState(() => {
    const known = stored();
    const aimer = state?.player === "human" || state?.player === "bot" ? state.player : known.aimer;
    return state?.bench ? withBench({ ...known, aimer }, state.bench) : known;
  });

  function keep(next: Drafts) {
    setDrafts(next);
    localStorage.setItem(STORED, JSON.stringify(next));
  }

  return {
    bench: drafts.benches[drafts.kind] as BenchConfig,
    setBench: (bench: BenchConfig) => keep(withBench(drafts, bench)),
    setKind: (kind: BenchKind) => keep({ ...drafts, kind }),
    aimer: drafts.aimer,
    setAimer: (aimer: Aimer) => keep({ ...drafts, aimer }),
  };
}
