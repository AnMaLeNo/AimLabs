import type { Acquisition, AimResult, Tracking } from "../api/types";
import type { SheetRow } from "../charts/Sheet";
import { metres, ms, plain, plural } from "./format";
import { ZONE_NAMES } from "./passes";
import { known, median, quantile } from "./stats";

/** Les apparitions, de la plus proche du réticule à la plus éloignée. */
export function acquisitionRows(acquisitions: readonly Acquisition[]): SheetRow[] {
  return acquisitions
    .map((acquisition, index) => ({ acquisition, index }))
    .sort((a, b) => a.acquisition.angle - b.acquisition.angle)
    .map(({ acquisition: { angle, distance, reachMs, hitMs, hit, shots }, index }) => {
      const end = hitMs ?? reachMs;
      const reached = reachMs === null ? "le réticule ne l’a jamais rejointe" : `réticule dessus en ${ms(reachMs)}`;
      const touched = hitMs === null ? (shots === 0 ? "aucune balle" : `${plural(shots, "balle")} sans la toucher`) : `touchée ${hit ? ZONE_NAMES[hit] : ""} en ${ms(hitMs)}${shots > 1 ? `, ${plural(shots, "balle")}` : ""}`;
      return {
        key: String(index),
        label: `${plain(angle, 0)}°, ${metres(distance)}`,
        success: hitMs !== null,
        path: end === null ? null : { from: 0, to: end },
        body: [],
        seen: [],
        marks: [
          ...(reachMs === null ? [] : [{ kind: "reach" as const, at: reachMs }]),
          ...(hitMs === null ? [] : [{ kind: "shot" as const, at: hitMs, hit }]),
        ],
        note: hitMs === null ? "" : ms(hitMs),
        story: `Apparition ${index + 1}, à ${plain(angle, 0)}° du réticule et ${metres(distance)} : ${reached}, ${touched}.`,
      };
    });
}

export function acquisitionDomain(results: readonly AimResult[]): [number, number] {
  const times = results.flatMap(({ acquisitions }) => acquisitions.map(({ hitMs, reachMs }) => hitMs ?? reachMs).filter(known));
  const late = quantile(times, 0.97) ?? 400;
  return [0, Math.max(200, Math.ceil((late * 1.05) / 100) * 100)];
}

export interface AimSummary {
  reach: number | null;
  hit: number | null;
  /** Apparitions que le réticule n'a jamais rejointes. */
  lost: number;
  count: number;
  onTarget: number | null;
}

export function summarizeAim({ acquisitions, tracking }: AimResult): AimSummary {
  return {
    reach: median(acquisitions.map(({ reachMs }) => reachMs).filter(known)),
    hit: median(acquisitions.map(({ hitMs }) => hitMs).filter(known)),
    lost: acquisitions.filter(({ reachMs }) => reachMs === null).length,
    count: acquisitions.length,
    onTarget: tracking.length === 0 ? null : tracking.reduce((sum, { onTarget }) => sum + onTarget, 0) / tracking.length,
  };
}

export function sortedTracking(tracking: readonly Tracking[]): Tracking[] {
  return [...tracking].sort((a, b) => a.speed - b.speed || a.distance - b.distance);
}
