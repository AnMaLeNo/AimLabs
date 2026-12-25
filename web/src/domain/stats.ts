/** Le quantile `q` (de 0 à 1) d'une suite de nombres, interpolé. `null` : il n'y en a aucun. */
export function quantile(values: readonly number[], q: number): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const at = (sorted.length - 1) * q;
  const low = sorted[Math.floor(at)] ?? 0;
  const high = sorted[Math.ceil(at)] ?? low;
  return low + (high - low) * (at - Math.floor(at));
}

export function median(values: readonly number[]): number | null {
  return quantile(values, 0.5);
}

export function known<T>(value: T | null | undefined): value is T {
  return value !== null && value !== undefined;
}

export function clamp(value: number, low: number, high: number): number {
  return Math.min(high, Math.max(low, value));
}

/** Ramène une valeur au cran le plus proche, sans traîner d'erreur de virgule flottante (0,1 + 0,2). */
export function snap(value: number, step: number): number {
  const decimals = Math.min(6, (String(step).split(".")[1] ?? "").length);
  return Number((Math.round(value / step) * step).toFixed(decimals));
}

export function toggled<T>(items: readonly T[], item: T): T[] {
  return items.includes(item) ? items.filter((other) => other !== item) : [...items, item];
}
