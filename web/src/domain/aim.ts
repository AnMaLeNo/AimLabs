import type { Acquisition, AimResult, Tracking } from "../api/types";
import type { SheetRow } from "./sheet";
import { fixed, metres, ms, plain, plural } from "./format.ts";
import { ZONE_NAMES } from "./passes.ts";
import { isOutOfSight } from "./plan.ts";
import { known, median, quantile } from "./stats.ts";

/**
 * Les apparitions, de la plus proche du réticule à la plus éloignée. `sight` : jusqu'à combien de degrés le bot
 * regardait ; `null` pour une personne, ou pour le jeu.
 */
export function acquisitionRows(acquisitions: readonly Acquisition[], sight: number | null): SheetRow[] {
  return acquisitions
    .map((acquisition, index) => ({ acquisition, index }))
    .sort((a, b) => a.acquisition.angle - b.acquisition.angle)
    .map(({ acquisition, index }) => {
      const { angle, distance, reachMs, hitMs, hit, shots } = acquisition;
      const unseen = reachMs === null && isOutOfSight(acquisition, sight);
      const end = hitMs ?? reachMs;
      const reached = reachMs === null ? `le réticule ne l’a jamais rejointe${unseen ? ", elle est apparue hors de ce que le bot regardait" : ""}` : `réticule dessus en ${ms(reachMs)}`;
      const touched = hitMs === null ? (shots === 0 ? "aucune balle" : `${plural(shots, "balle")} sans la toucher`) : `touchée ${hit ? ZONE_NAMES[hit] : ""} en ${ms(hitMs)}${shots > 1 ? `, ${plural(shots, "balle")}` : ""}`;
      return {
        key: String(index),
        label: `${plain(angle, 0)}°, ${metres(distance)}`,
        success: hitMs !== null,
        path: end === null ? null : { from: 0, to: end },
        body: [],
        seen: [],
        beside: [],
        marks: [
          ...(reachMs === null ? [] : [{ kind: "reach" as const, at: reachMs }]),
          ...(hitMs === null ? [] : [{ kind: "shot" as const, at: hitMs, hit }]),
        ],
        note: hitMs === null ? "" : ms(hitMs),
        remark: reachMs !== null ? null : unseen ? "hors de sa vue" : "jamais rejointe",
        story: `Apparition ${index + 1}, à ${plain(angle, 0)}° du réticule et ${metres(distance)} : ${reached}, ${touched}.`,
      };
    });
}

/** Entre quelles lignes passe le bord de ce que le bot regardait. `undefined` : toutes d'un même côté, ou ce n'est pas un bot. */
export function edgeOfSight(acquisitions: readonly Acquisition[], sight: number | null): number | undefined {
  const inside = acquisitions.filter(({ angle }) => sight !== null && angle <= sight).length;
  return inside === 0 || inside === acquisitions.length ? undefined : inside;
}

/** Celles qu'on n'a jamais rejointes, et si le bot pouvait les voir. */
export function lostSentence({ lost, unseen, count }: AimSummary, sight: number | null): string {
  if (lost === 0) return "";
  const where = sight === null || unseen === 0 ? "" : `${unseen === lost ? (lost === 1 ? ", apparue" : ", toutes apparues") : `, dont ${unseen} ${unseen === 1 ? "apparue" : "apparues"}`} hors de ce que le bot regardait, à plus de ${fixed(sight, 1)}° du réticule`;
  return `${lost} sur ${count} ${lost === 1 ? "n’a jamais été rejointe" : "n’ont jamais été rejointes"}${where}.`;
}

/** De quoi voir tous les temps, qu'une main mette une demi-seconde ou qu'un bot mette cinq millisecondes. */
export function acquisitionDomain(results: readonly AimResult[]): [number, number] {
  const times = results.flatMap(({ acquisitions }) => acquisitions.map(({ hitMs, reachMs }) => hitMs ?? reachMs).filter(known));
  const late = Math.max(1, quantile(times, 0.97) ?? 400);
  const step = 10 ** Math.floor(Math.log10(late)) / 2;
  return [0, Math.max(10, Math.ceil((late * 1.05) / step) * step)];
}

/** Une cible qu'on ne touche pas reste deux secondes (`EXPOSURE` dans `core`). */
const EXPOSURE_MS = 2000;

export interface AimSummary {
  reach: number | null;
  hit: number | null;
  /** Apparitions que le réticule n'a jamais rejointes, et parmi elles celles que le bot ne pouvait pas voir. */
  lost: number;
  unseen: number;
  count: number;
  /**
   * Les deux moitiés de la note : la part de ses deux secondes qu'on retire à une cible qui apparaît (tout si elle est
   * touchée aussitôt, rien si elle ne l'est pas), et la part du temps passée sur la cible qu'on suit.
   */
  denied: number | null;
  onTarget: number | null;
}

const mean = (values: readonly number[]) => (values.length === 0 ? null : values.reduce((sum, value) => sum + value, 0) / values.length);

export function summarizeAim({ acquisitions, tracking }: AimResult, sight: number | null): AimSummary {
  const lost = acquisitions.filter(({ reachMs }) => reachMs === null);
  return {
    reach: median(acquisitions.map(({ reachMs }) => reachMs).filter(known)),
    hit: median(acquisitions.map(({ hitMs }) => hitMs).filter(known)),
    lost: lost.length,
    unseen: lost.filter((acquisition) => isOutOfSight(acquisition, sight)).length,
    count: acquisitions.length,
    denied: mean(acquisitions.map(({ hitMs }) => (hitMs === null ? 0 : 1 - hitMs / EXPOSURE_MS))),
    onTarget: mean(tracking.map(({ onTarget }) => onTarget)),
  };
}

export function sortedTracking(tracking: readonly Tracking[]): Tracking[] {
  return [...tracking].sort((a, b) => a.speed - b.speed || a.distance - b.distance);
}
