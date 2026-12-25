import { useMemo } from "react";

import { keyName } from "../domain/keys";
import { useOwnLayout } from "../ui/layout";
import { keyboardOf } from "./awaited";
import { useLive } from "./hooks";

/**
 * Le nom d'une touche, tel qu'il est imprimé dessus. On joue sur la machine du jeu : c'est son clavier qui fait foi, où
 * que soit la page. S'il ne dit rien, c'est celui de la page, pour ce qu'elle en sait.
 */
export function useKeyName(): (code: string) => string {
  const own = useOwnLayout();
  const games = useLive(({ snapshot }) => snapshot && keyboardOf(snapshot));
  return useMemo(() => {
    const layout = new Map([...own, ...Object.entries(games ?? {})]);
    return (code) => keyName(code, layout);
  }, [own, games]);
}
