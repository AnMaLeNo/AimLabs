import { useEffect, useEffectEvent, useState } from "react";

import { useLiveStore } from "../api/hooks";
import type { LiveState } from "../api/live";

/**
 * Une partie du direct, lue au plus toutes les `every` millisecondes. Le direct arrive dix fois par seconde : un
 * chiffre qui change à ce rythme ne se lit pas.
 */
export function usePaced<T>(select: (state: LiveState) => T, every: number): T {
  const live = useLiveStore();
  const [value, setValue] = useState(() => select(live.getState()));
  const read = useEffectEvent(() => select(live.getState()));
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const unsubscribe = live.subscribe(() => {
      timer ??= setTimeout(() => {
        timer = undefined;
        setValue(read());
      }, every);
    });
    setValue(read());
    return () => {
      unsubscribe();
      clearTimeout(timer);
    };
  }, [live, every]);
  return value;
}
