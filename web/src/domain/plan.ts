import type { Acquisition, Case, Path, Place, RangeSettings, RunConditions } from "../api/types";
import { snap } from "./stats.ts";

/** Un point du sol, en mètres depuis le départ du joueur : `x` vers sa droite, `ahead` devant lui. */
export interface Point {
  x: number;
  ahead: number;
}

/** D'où l'on regarde, et de combien de degrés on s'est tourné vers la droite. */
export interface Viewpoint extends Point {
  turn: number;
}

/** Tout ce que le jeu pose sur un terrain l'est par rapport à ce point, et en face. */
export const START: Viewpoint = { x: 0, ahead: 0, turn: 0 };

export function viewpointOf({ x, z, yaw }: Place): Viewpoint {
  return { x, ahead: 0 - z, turn: 0 - yaw };
}

export interface Pixel {
  left: number;
  top: number;
}

/** Ce que le plan doit montrer, en mètres : le départ est au milieu en bas. */
export interface Extent {
  /** Du départ au bord gauche, et au bord droit. */
  half: number;
  ahead: number;
}

/** Le plan posé dans un dessin : même échelle dans les deux sens. */
export interface Frame {
  width: number;
  height: number;
  /** Pixels par mètre. */
  scale: number;
  /** Le départ. */
  origin: Pixel;
}

/** De la place sous le joueur, pour lui et son nom. */
export const BELOW_PLAYER = 44;

export function fitFrame(width: number, height: number, extent: Extent): Frame {
  const drawable = Math.max(1, height - BELOW_PLAYER);
  const scale = Math.min(width / 2 / extent.half, drawable / extent.ahead);
  // Quand c'est la largeur qui commande, il reste du sol devant et derrière : le plan se met au milieu.
  const spare = drawable - extent.ahead * scale;
  return { width, height, scale, origin: { left: width / 2, top: drawable - spare / 2 } };
}

export function toPixel({ origin, scale }: Frame, { x, ahead }: Point): Pixel {
  return { left: origin.left + x * scale, top: origin.top - ahead * scale };
}

export function toPoint({ origin, scale }: Frame, { left, top }: Pixel): Point {
  return { x: (left - origin.left) / scale, ahead: (origin.top - top) / scale };
}

// ------------------------------------------------------------------------------------------------ le stand de tir

/** Ce que l'interface propose au stand : ce qui reste lisible sur le plan. Le jeu irait bien plus loin. */
export const RANGE_LIMITS = {
  distance: { min: 2, max: 60, step: 0.5, precision: 0.1 },
  size: { min: 0.5, max: 30, step: 0.5, precision: 0.1 },
  speed: { min: 0, max: 60, step: 0.5, precision: 0.05 },
} as const;

/** Ce que le trajet occupe de part et d'autre de son centre. */
export function reachOf({ path, size }: Pick<RangeSettings, "path" | "size">): Point {
  switch (path) {
    case "still":
      return { x: 0, ahead: 0 };
    case "line":
      return { x: size / 2, ahead: 0 };
    case "square":
      return { x: size / 2, ahead: size / 2 };
    case "circle":
      return { x: size, ahead: size };
  }
}

/**
 * L'échelle avance par crans. Si elle suivait la distance en continu, la cible resterait au même endroit de l'écran et
 * c'est le sol qui bougerait.
 */
const AHEAD_STEPS = [5, 6.5, 8, 10, 12, 14.5, 17.5, 21, 25, 30, 36, 43, 52, 63, 76, 95];
const HALF_STEPS = [3, 4, 5.5, 7.5, 10, 13, 17, 23, 32];

function stepFor(steps: readonly number[], needed: number): number {
  return steps.find((step) => step >= needed) ?? needed;
}

export function rangeExtent(range: RangeSettings): Extent {
  const reach = reachOf(range);
  return { half: stepFor(HALF_STEPS, reach.x + 0.9), ahead: stepFor(AHEAD_STEPS, (range.distance + reach.ahead) * 1.08 + 0.7) };
}

export function pathLength(path: Path, size: number): number {
  switch (path) {
    case "still":
      return 0;
    case "line":
      return 2 * size;
    case "square":
      return 4 * size;
    case "circle":
      return 2 * Math.PI * size;
  }
}

/** Où est la cible, depuis le centre de son trajet, quand elle a parcouru `travelled` mètres : dans le sens du jeu. */
export function positionOnPath(path: Path, size: number, travelled: number): Point {
  const length = pathLength(path, size);
  if (length === 0) return { x: 0, ahead: 0 };
  const along = ((travelled % length) + length) % length;
  const half = size / 2;
  switch (path) {
    case "still":
      return { x: 0, ahead: 0 };
    case "line":
      return { x: (along <= size ? along : length - along) - half, ahead: 0 };
    case "square": {
      const side = Math.floor(along / size);
      const rest = along - side * size;
      if (side === 0) return { x: rest - half, ahead: half };
      if (side === 1) return { x: half, ahead: half - rest };
      if (side === 2) return { x: half - rest, ahead: -half };
      return { x: -half, ahead: rest - half };
    }
    case "circle":
      return { x: Math.sin(along / size) * size, ahead: -Math.cos(along / size) * size };
  }
}

// ------------------------------------------------------------------------------------------------ pendant une épreuve

/**
 * Du milieu du corps au bout de son bras le plus écarté, en mètres : du personnage le plus étroit au plus large. Le labo
 * ne dit pas la carrure de chacun.
 */
const HALF_BODY = { least: 0.43, most: 0.49 } as const;

/**
 * Un passage de l'épreuve « Traversée », vu comme un trajet du stand : de deux largeurs de cible d'un côté du réticule à
 * deux largeurs de l'autre. L'épreuve cherche sa vitesse, avec plus de chiffres qu'on n'en lit.
 */
export function crossingRange(own: RangeSettings, distance: number, speed: number): RangeSettings {
  return { ...own, path: "line", size: snap(4 * (HALF_BODY.least + HALF_BODY.most), 0.1), distance, speed: Number(speed.toPrecision(3)) };
}

/** Un suivi : des allers et retours à moins de 20° du réticule, et de quatre mètres. */
export function trackingRange(own: RangeSettings, distance: number, speed: number): RangeSettings {
  return { ...own, path: "line", size: snap(2 * Math.min(4, distance * Math.tan((20 * Math.PI) / 180)), 0.1), distance, speed };
}

/** Où sont les murs dans une situation de partie. */
export function situationDistance(name: Case): number {
  return name === "peekFar" || name === "flickFar" ? 30 : 12;
}

// ------------------------------------------------------------------------------------------------ l'arène

export const ARENA_LIMITS = { distance: { min: 4, max: 40, step: 0.5, precision: 0.1 } } as const;

/** Trois murs de 3 m, séparés par des passages de 2 m ; la cible se déplace un mètre derrière eux. */
export const ARENA = { walls: 3, width: 3, gap: 2, thickness: 0.3, behind: 1 } as const;

export interface Stretch {
  from: number;
  to: number;
}

export function walls(): Stretch[] {
  const pitch = ARENA.width + ARENA.gap;
  return Array.from({ length: ARENA.walls }, (_, index) => {
    const middle = (index - (ARENA.walls - 1) / 2) * pitch;
    return { from: middle - ARENA.width / 2, to: middle + ARENA.width / 2 };
  });
}

export function gaps(): Stretch[] {
  const all = walls();
  return all.slice(1).map((wall, index) => ({ from: all[index]?.to ?? 0, to: wall.from }));
}

/** Assez loin, en mètres, pour être hors de n'importe quel plan. */
const BEYOND = 1000;

/** Ce qu'un mur cache à qui regarde depuis `from` : les quatre coins de son ombre, qui sort du plan. */
export function shadowOf(wall: Stretch, distance: number, from: Point): Point[] {
  const end = (x: number) => ({ x, ahead: distance });
  const beyond = (x: number) => {
    const across = x - from.x;
    const ahead = distance - from.ahead;
    const reach = BEYOND / Math.hypot(across, ahead);
    return { x: x + across * reach, ahead: distance + ahead * reach };
  };
  return [end(wall.from), beyond(wall.from), beyond(wall.to), end(wall.to)];
}

export function arenaExtent(distance: number): Extent {
  return { half: 7.4, ahead: stepFor(AHEAD_STEPS, (distance + ARENA.behind) * 1.08 + 1) };
}

// ------------------------------------------------------------------------------------------------ la vitrine

/** Là où `core` aligne les personnages, et la scène les armes. */
export const SHOWCASE = { agents: { ahead: 12, spacing: 2 }, weapons: { ahead: 6, spacing: 1.1 } } as const;

/** Posés au sol avec les armes, mais ils ne se tiennent pas : le labo n'en parle pas, et ils prennent leur place. */
export const LAID_ONLY: Readonly<Record<string, string>> = { spike: "Spike", "veto-fp-ult": "Ultime de Veto" };

/** Où est chaque chose de la rangée d'armes, en mètres vers la droite. La scène la range par nom court. */
export function weaponPlaces(weapons: readonly string[]): Map<string, number> {
  const row = [...weapons, ...Object.keys(LAID_ONLY)].sort();
  return new Map(row.map((slug, index) => [slug, placeInRow(index, row.length, SHOWCASE.weapons.spacing)]));
}

/** La place d'un objet dans une rangée centrée devant le joueur. */
export function placeInRow(index: number, count: number, spacing: number): number {
  return (index - (count - 1) / 2) * spacing;
}

export function showcaseExtent(agents: number): Extent {
  return { half: (agents / 2) * SHOWCASE.agents.spacing + 4, ahead: 18 };
}

// ------------------------------------------------------------------------------------------------ ce que voit le bot

/**
 * Demi-angle, en radians, de ce que montrent `pixels` pixels au milieu d'une image de `viewHeight` lignes dont le champ
 * vertical est `verticalFov` degrés.
 */
export function halfAngle(pixels: number, viewHeight: number, verticalFov: number): number {
  const focal = viewHeight / 2 / Math.tan((verticalFov * Math.PI) / 360);
  return Math.atan(pixels / 2 / focal);
}

/** Le champ vertical du jeu, en degrés. Le même pour tous : un résultat ne le redit pas. */
export const VERTICAL_FOV = 75;

/** Jusqu'à combien de degrés du réticule un bot regardait, pendant une épreuve. `null` : ce n'est pas un bot qui jouait. */
export function sightOf({ region, view }: Pick<RunConditions, "region" | "view">): number | null {
  return region && (halfAngle(region[0], view[1], VERTICAL_FOV) * 180) / Math.PI;
}

/** Une cible à `angle` degrés du réticule était-elle hors de ce que le bot regardait, quelle que soit sa carrure ? */
export function isOutOfSight({ angle, distance }: Pick<Acquisition, "angle" | "distance">, sight: number | null): boolean {
  return sight !== null && angle - (Math.atan(HALF_BODY.most / distance) * 180) / Math.PI > sight;
}

/** Le trajet sort-il de ce que voit le bot, quand on regarde son centre depuis `from` ? */
export function leavesSight({ path, size, distance }: RangeSettings, angle: number, from: Point = START): boolean {
  const length = pathLength(path, size);
  const wide = Math.tan(angle);
  const centre = { x: 0 - from.x, ahead: distance - from.ahead };
  const away = Math.hypot(centre.x, centre.ahead);
  return Array.from({ length: 65 }, (_, index) => positionOnPath(path, size, (length * index) / 64)).some((offset) => {
    const at = { x: centre.x + offset.x, ahead: centre.ahead + offset.ahead };
    const deep = (at.x * centre.x + at.ahead * centre.ahead) / away;
    const aside = (at.x * centre.ahead - at.ahead * centre.x) / away;
    return Math.abs(aside) + HALF_BODY.least > wide * deep;
  });
}
