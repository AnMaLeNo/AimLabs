import { type Setting, useLive, useSection } from "../../api/hooks";
import { sections } from "../../api/sections";
import type { ArenaSettings, RangeSettings } from "../../api/types";
import { crossingRange, situationDistance, START, trackingRange, type Viewpoint, viewpointOf } from "../../domain/plan";

export type GroundSetting<T> = Setting<T> & {
  /** L'épreuve en cours place la cible où elle veut : le plan ne sait pas où, il ne la montre pas. */
  unknown: boolean;
  /** La longueur du trajet n'est qu'approchée : l'épreuve en cours la tire de la carrure du personnage, ou au hasard. */
  rough?: boolean;
};

/** Où est le joueur en ce moment, et où il regarde. */
export function useViewpoint(): Viewpoint {
  const place = useLive(({ snapshot }) => snapshot?.place ?? null);
  return place ? viewpointOf(place) : START;
}

/** Le stand tel qu'il est en ce moment : celui qu'on a réglé, ou ce que joue l'épreuve en cours. */
export function useRange(): GroundSetting<RangeSettings> {
  const setting = useSection(sections.range);
  const step = useLive(({ snapshot }) => snapshot?.bench?.step ?? null);
  const { value: own } = setting;
  if (!own || !step) return { ...setting, unknown: false };
  if (step.kind === "crossing") return { ...setting, value: crossingRange(own, step.distance, step.speed), unknown: false, rough: true };
  if (step.kind === "tracking") return { ...setting, value: trackingRange(own, step.distance, step.speed), unknown: false, rough: true };
  return { ...setting, unknown: true };
}

export function useArena(): GroundSetting<ArenaSettings> {
  const setting = useSection(sections.arena);
  const step = useLive(({ snapshot }) => snapshot?.bench?.step ?? null);
  const { value: own } = setting;
  if (!own || !step) return { ...setting, unknown: false };
  return { ...setting, value: step.kind === "situation" ? { ...own, distance: situationDistance(step.case) } : own, unknown: true };
}
