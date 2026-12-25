import type { CrossingPass, CrossingSeries, CrossingShot, Span, Zone } from "../api/types";
import type { SheetMark, SheetRow } from "./sheet";
import { fixed, ms, plain, plural, withUnit } from "./format.ts";
import { known, quantile } from "./stats.ts";

export const ZONE_NAMES: Record<Zone, string> = { body: "au corps", head: "à la tête", arm: "au bras" };

export interface PassView {
  /** Toutes les cibles vont de gauche à droite : les retards se comparent d'une ligne à l'autre. */
  aligned: boolean;
  /** En mètres le long du trajet, ou en millisecondes depuis l'arrivée de la cible sous le réticule. */
  unit: "metres" | "milliseconds";
}

/** Ce qui transforme une place sur le trajet en abscisse de la fiche. */
function place(pass: CrossingPass, { aligned, unit }: PassView): (at: number) => number {
  const forward = pass.rightwards ? 1 : -1;
  if (unit === "metres") return aligned ? (at) => at * forward : (at) => at;
  const arrival = arrivalOf(pass);
  return (at) => ((at * forward - arrival) / pass.speed) * 1000;
}

/** Où est la cible, dans le sens de sa marche, quand elle arrive sous le réticule. Sans passage : au milieu. */
function arrivalOf({ onTarget, rightwards }: CrossingPass): number {
  return onTarget.length === 0 ? 0 : Math.min(...onTarget.flatMap(({ from, to }) => (rightwards ? [from, to] : [-from, -to])));
}

function moveSpan({ from, to }: Span, move: (at: number) => number): Span {
  const ends = [move(from), move(to)];
  return { from: Math.min(...ends), to: Math.max(...ends) };
}

/**
 * Les signalements faits à côté, coupés là où ils commencent à compter à tort : à plus d'une largeur de corps du réticule,
 * qui fait la moitié de `reach`. Un détecteur qui déborde un peu n'y perd rien.
 */
function besideOf({ beside }: CrossingPass, reach: number): (Span & { wrong: boolean })[] {
  const width = reach / 2;
  const pieces = [
    { from: -reach, to: -width, wrong: true },
    { from: -width, to: width, wrong: false },
    { from: width, to: reach, wrong: true },
  ];
  return beside.flatMap((span) =>
    pieces.map(({ from, to, wrong }) => ({ from: Math.max(from, span.from), to: Math.min(to, span.to), wrong })).filter(({ from, to, wrong }) => from < to || (from === to && wrong === (Math.abs(from) > width))),
  );
}

/** Les passages d'une série, du plus lent au plus rapide : la limite s'y voit comme une frontière. */
export function passRows(series: CrossingSeries, view: PassView): SheetRow[] {
  return series.passes
    .map((pass, index) => ({ pass, index }))
    .sort((a, b) => a.pass.speed - b.pass.speed)
    .map(({ pass, index }) => {
      const move = place(pass, view);
      const marks: SheetMark[] = pass.shots.map(({ at, hit }) => ({ kind: "shot", at: move(at), hit }));
      return {
        key: String(index),
        label: fixed(pass.speed, 1),
        success: pass.success,
        path: moveSpan({ from: -series.reach, to: series.reach }, move),
        body: pass.onTarget.map((span) => moveSpan(span, move)),
        seen: pass.seen.map((span) => moveSpan(span, move)),
        beside: besideOf(pass, series.reach).map(({ wrong, ...span }) => ({ ...moveSpan(span, move), wrong })),
        marks,
        note: noteOf(pass),
        remark: null,
        story: storyOf(pass, index),
      };
    });
}

function noteOf({ shots, firstMarkMs }: CrossingPass): string {
  const delay = shots[0]?.delayMs ?? (shots.length === 0 ? firstMarkMs : null);
  return delay === null ? "" : ms(delay);
}

function storyOf(pass: CrossingPass, index: number): string {
  const seen = pass.firstMarkMs === null ? "Jamais signalée." : `Signalée ${ms(pass.firstMarkMs)} après son arrivée sous le réticule, sur ${plural(pass.rightMarks, "image")}.`;
  const wrong = pass.wrongMarks === 0 ? "" : ` ${plural(pass.wrongMarks, "image signalée", "images signalées")} à tort.`;
  return `Passage ${index + 1}, ${withUnit(plain(pass.speed, 1), "m/s")} vers la ${pass.rightwards ? "droite" : "gauche"}, ${pass.success ? "réussi" : "raté"}. ${seen}${shotsText(pass.shots)}${wrong}`;
}

function shotsText(shots: readonly CrossingShot[]): string {
  const [first, ...others] = shots;
  if (!first) return "";
  const delay = first.delayMs === null ? "" : first.delayMs < 0 ? ` partie ${ms(-first.delayMs)} avant elle` : ` partie à ${ms(first.delayMs)}`;
  const hit = first.hit === null ? "à côté" : ZONE_NAMES[first.hit];
  return ` Une balle${delay}, ${hit}.${others.length === 0 ? "" : ` Puis ${plural(others.length, "balle")} de trop.`}`;
}

/** Le cadre commun aux fiches d'un résultat : assez large pour presque tout, assez serré pour voir le corps. */
export function passDomain(series: readonly CrossingSeries[], view: PassView): [number, number] {
  const places = series.flatMap(({ passes }) =>
    passes.flatMap((pass) => {
      const move = place(pass, view);
      return [...pass.beside.flatMap(({ from, to }) => [from, to]), ...pass.shots.map(({ at }) => at)].map(move);
    }),
  );
  if (view.unit === "milliseconds") {
    const late = quantile([...places, ...series.flatMap(({ passes }) => passes.map(({ firstMarkMs }) => firstMarkMs).filter(known))], 0.92) ?? 20;
    const high = Math.max(10, Math.ceil((late * 1.25) / 5) * 5);
    return [-high / 4, high];
  }
  const reach = Math.min(...series.map((one) => one.reach));
  const body = Math.max(0.3, ...series.flatMap(({ passes }) => passes.flatMap(({ onTarget }) => onTarget.flatMap(({ from, to }) => [Math.abs(from), Math.abs(to)]))));
  const far = quantile(places.map(Math.abs), 0.95) ?? 0;
  const half = Math.min(reach, Math.max(body * 1.5, Math.ceil(far * 1.1 * 4) / 4));
  return [-half, half];
}

/** Où tombe une vitesse entre des lignes triées par vitesse : `2,5` est au milieu de la troisième. */
export function rankOfSpeed(speeds: readonly number[], speed: number): number {
  const above = speeds.findIndex((other) => other > speed);
  return above < 0 ? speeds.length : above;
}
