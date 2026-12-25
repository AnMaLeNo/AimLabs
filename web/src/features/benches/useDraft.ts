import { useState } from "react";
import { useLocation } from "react-router";

import type { BenchConfig } from "../../api/types";
import { BENCH_KINDS, type BenchKind, canonical, type Config, DEFAULTS } from "../../domain/bench";

const STORED = "aimlabs.epreuves";

interface Drafts {
  kind: BenchKind;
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
    benches: {
      crossing: { ...DEFAULTS.crossing, ...known.benches?.crossing },
      situations: { ...DEFAULTS.situations, ...known.benches?.situations },
      aim: { ...DEFAULTS.aim, ...known.benches?.aim },
    },
  };
}

function withBench(drafts: Drafts, bench: BenchConfig): Drafts {
  return { kind: bench.kind, benches: { ...drafts.benches, [bench.kind]: canonical(bench) } };
}

/** L'épreuve qu'on prépare. Une autre page peut en proposer une (« Repasser cette épreuve ») : elle prend sa place. */
export function useDraft() {
  const { state } = useLocation() as { state: { bench?: BenchConfig } | null };
  const [drafts, setDrafts] = useState(() => (state?.bench ? withBench(stored(), state.bench) : stored()));

  function keep(next: Drafts) {
    setDrafts(next);
    localStorage.setItem(STORED, JSON.stringify(next));
  }

  return {
    bench: drafts.benches[drafts.kind] as BenchConfig,
    setBench: (bench: BenchConfig) => keep(withBench(drafts, bench)),
    setKind: (kind: BenchKind) => keep({ ...drafts, kind }),
  };
}
