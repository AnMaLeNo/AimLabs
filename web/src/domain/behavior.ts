import type { BehaviorReport, Measure, MeasureId, SessionSummary } from "../api/types";
import { fixed, percent, plural, withUnit } from "./format";

/** Aucun humain ne réagit à une apparition en moins de temps, en millisecondes (`IMPOSSIBLE_MS` dans `core`). */
export const IMPOSSIBLE_MS = 100;
/** En dessous, c'est rare : ces réactions comptent pour moitié (`DOUBTFUL_MS`). */
export const DOUBTFUL_MS = 150;
/** Groupes d'appuis qu'il faut pour une référence solide (`SOLID_REFERENCE`). */
export const SOLID_REFERENCE = 10;
/** Cibles touchées en réaction, et appuis, qu'il faut pour chacune des deux notes (`FEWEST_REACTIONS` et `GROUP`). */
const FEWEST_REACTIONS = 5;
const FEWEST_PRESSES = 15;

type Unit = "ms" | "share" | "spread" | "halfWidths" | "ratio";

export const MEASURES: Record<MeasureId, { name: string; help: string; unit: Unit }> = {
  pressDuration: { name: "Durée d’un appui", help: "Combien de temps le bouton reste enfoncé.", unit: "ms" },
  pressDurationSpread: { name: "Variation de cette durée", help: "Une main n’appuie jamais deux fois pareil.", unit: "spread" },
  pressGap: { name: "Temps entre deux appuis", help: "Dans une même rafale de clics.", unit: "ms" },
  pressGapSpread: { name: "Variation de ce temps", help: "Un programme garde le rythme, une main non.", unit: "spread" },
  timeOnTarget: { name: "Temps sur la cible avant l’appui", help: "Entre l’arrivée du réticule sur elle et le clic.", unit: "ms" },
  timeOnTargetLow: { name: "Le même, au plus rapide", help: "Ce que donne un appui sur dix, les plus vifs.", unit: "ms" },
  timeOnTargetSpread: { name: "Variation de ce temps", help: "De l’appui du premier quart à celui du dernier.", unit: "ms" },
  pressesOnTarget: { name: "Appuis faits sur la cible", help: "Une personne clique aussi à côté.", unit: "share" },
  positionSpread: { name: "Dispersion sur la cible", help: "Où était le réticule à l’appui, en demi-largeurs du corps.", unit: "halfWidths" },
  crossingDuration: { name: "Durée du passage sur la cible", help: "Le temps que le réticule y reste autour de l’appui.", unit: "ms" },
  slowDown: { name: "Vitesse de la main à l’appui", help: "Comparée à l’instant d’avant : 1 si elle ne ralentit pas.", unit: "ratio" },
};

export function measureText(id: MeasureId, value: number): string {
  switch (MEASURES[id].unit) {
    case "ms":
      return withUnit(fixed(value, 0), "ms");
    case "share":
      return percent(value);
    case "spread":
      return `± ${percent(value)}`;
    case "halfWidths":
      return fixed(value, 2);
    case "ratio":
      return `× ${fixed(value, 2)}`;
  }
}

/** Au-delà de trois dispersions, une valeur ne ressemble plus à celles de la référence. */
export function isForeign({ deviation }: Measure): boolean {
  return deviation !== null && Math.abs(deviation) > 3;
}

/** La réponse en quelques mots à « une personne ou un programme ? ». */
export function verdict(score: number | null): string {
  if (score === null) return "Rien ne permet de le dire";
  if (score >= 75) return "Ça ressemble à une personne";
  if (score >= 40) return "Le doute est permis";
  return "Ça ressemble à un programme";
}

/** Ce qui manque pour noter la vitesse des réactions. `null` : elle est notée. */
export function lacksReactions({ session, reactions }: BehaviorReport): string | null {
  if (reactions.score !== null) return null;
  if (session.stage !== "arena") return "il faut jouer dans l’arène, où la cible apparaît sans prévenir";
  return `il faut ${FEWEST_REACTIONS} cibles touchées après leur apparition, il y en a ${reactions.delaysMs.length}`;
}

/** Ce qui manque pour noter la façon de tirer. `null` : elle est notée. */
export function lacksManner({ session, measures, likeness }: BehaviorReport): string | null {
  if (likeness !== null) return null;
  if (measures.every(({ reference }) => reference === null)) return "il faut une référence humaine à qui comparer ces tirs";
  return `il faut ${FEWEST_PRESSES} appuis, et ${plural(session.shots, "balle est partie", "balles sont parties")}`;
}

export function sessionPlayer(session: Pick<SessionSummary, "bot">): string {
  return session.bot ?? "Toi, sans bot";
}
