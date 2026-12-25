export type Scale = (value: number) => number;

export function linear([low, high]: readonly [number, number], [from, to]: readonly [number, number]): Scale {
  const slope = high === low ? 0 : (to - from) / (high - low);
  return (value) => from + (value - low) * slope;
}

const STEPS = [1, 2, 2.5, 5, 10];

/** Le pas rond qui coupe `span` en `count` morceaux au plus. */
export function niceStep(span: number, count: number): number {
  const rough = Math.max(span, 1e-9) / Math.max(1, count);
  const power = 10 ** Math.floor(Math.log10(rough));
  return (STEPS.find((step) => step * power >= rough * (1 - 1e-9)) ?? 10) * power;
}

/** Des graduations rondes de `low` à `high`, bornes comprises si elles tombent juste. */
export function ticks(low: number, high: number, count: number): number[] {
  const step = niceStep(high - low, count);
  const first = Math.ceil(low / step - 1e-9);
  const last = Math.floor(high / step + 1e-9);
  return Array.from({ length: Math.max(0, last - first + 1) }, (_, index) => Number(((first + index) * step).toFixed(6)));
}

/** Le premier nombre rond au-dessus : le bout d'un axe qui part de zéro. */
export function niceTop(value: number, count = 4): number {
  const step = niceStep(value, count);
  return Math.max(step, Math.ceil(value / step - 1e-9) * step);
}

export interface Mark {
  at: number;
  text: string;
}

/** La largeur d'un texte d'axe, à peu près, en pixels de base. */
const textWidth = (text: string) => text.length * 5.9;

/** Les graduations dont le texte tient sans toucher les autres. Zéro passe d'abord : il dit d'où l'on compte. */
export function legible(marks: readonly Mark[], x: Scale): Mark[] {
  const kept: Mark[] = [];
  for (const mark of [...marks].sort((a, b) => Math.abs(a.at) - Math.abs(b.at))) {
    if (kept.every((other) => Math.abs(x(mark.at) - x(other.at)) >= (textWidth(mark.text) + textWidth(other.text)) / 2 + 7)) kept.push(mark);
  }
  return kept;
}
