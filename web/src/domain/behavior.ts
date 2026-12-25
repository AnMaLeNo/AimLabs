import type { Measure, MeasureId, SessionSummary } from "../api/types";
import { fixed, percent, withUnit } from "./format";

/** Aucun humain ne réagit à une apparition en moins de temps, en millisecondes (`IMPOSSIBLE_MS` dans `core`). */
export const IMPOSSIBLE_MS = 100;
/** En dessous, c'est rare : ces réactions comptent pour moitié (`DOUBTFUL_MS`). */
export const DOUBTFUL_MS = 150;
/** Groupes d'appuis qu'il faut pour une référence solide (`SOLID_REFERENCE`). */
export const SOLID_REFERENCE = 10;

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

/** Au-delà d'une dispersion, une valeur sort de l'ordinaire ; au-delà de trois, elle n'y ressemble plus. */
export function oddness(measure: Measure): "usual" | "odd" | "foreign" | null {
  if (measure.deviation === null) return null;
  const away = Math.abs(measure.deviation);
  return away <= 1.5 ? "usual" : away <= 3 ? "odd" : "foreign";
}

/** La réponse en quelques mots à « une personne ou un programme ? ». */
export function verdict(score: number | null): string {
  if (score === null) return "Trop peu de tirs pour le dire";
  if (score >= 75) return "Ça ressemble à une personne";
  if (score >= 40) return "Le doute est permis";
  return "Ça ressemble à un programme";
}

export function sessionPlayer(session: Pick<SessionSummary, "bot">): string {
  return session.bot ?? "Toi, sans bot";
}
