/** Espace insécable : un nombre ne se sépare jamais de son unité. */
const NBSP = "\u00a0";

/** Un nom entre guillemets, qui ne s'en sépare pas en fin de ligne. */
export function quoted(name: string): string {
  return `«${NBSP}${name}${NBSP}»`;
}

/** Une phrase venue d'ailleurs, dont aucune ligne ne commencera par un signe de ponctuation. */
export function typeset(text: string): string {
  return text.replaceAll(/ (?=[:;?!»])/g, NBSP).replaceAll("« ", `«${NBSP}`);
}

const formats = new Map<string, Intl.NumberFormat>();

function format(least: number, most: number): Intl.NumberFormat {
  const key = `${least}/${most}`;
  let found = formats.get(key);
  // `negative` : ce qui s'arrondit à zéro s'écrit `0`, jamais `−0`.
  if (!found) formats.set(key, (found = new Intl.NumberFormat("fr-FR", { minimumFractionDigits: least, maximumFractionDigits: most, signDisplay: "negative" })));
  return found;
}

/** Un vrai signe moins : le trait d'union que rend `Intl` est trop court à côté d'un `+`. */
function write(value: number, least: number, most: number): string {
  return format(least, most).format(value).replace("-", "−");
}

/** Un nombre à décimales fixes, pour les colonnes que l'on compare : `5,0`. */
export function fixed(value: number, decimals: number): string {
  return write(value, decimals, decimals);
}

/** Un nombre sans zéros inutiles, pour les réglages : `5`, `2,5`. */
export function plain(value: number, most = 2): string {
  return write(value, 0, most);
}

/** Signe toujours écrit, pour un écart : `+3,1`, `−0,4`. */
export function signed(value: number, decimals: number): string {
  const text = fixed(Math.abs(value), decimals);
  return Number(value.toFixed(decimals)) === 0 ? text : `${value > 0 ? "+" : "−"}${text}`;
}

export function withUnit(text: string, unit: string): string {
  return unit === "" ? text : `${text}${NBSP}${unit}`;
}

/** Des millisecondes, au dixième tant que le dixième veut dire quelque chose. */
export function ms(value: number): string {
  return withUnit(value < 100 ? fixed(value, 1) : fixed(value, 0), "ms");
}

export function metres(value: number): string {
  return withUnit(plain(value), "m");
}

export function percent(share: number): string {
  return withUnit(fixed(share * 100, 0), "%");
}

/** Une durée qui se lit d'un coup : `35 s`, `3 min 30`, `1 h 05`. */
export function duration(seconds: number): string {
  const whole = Math.round(seconds);
  if (whole < 60) return withUnit(String(whole), "s");
  const minutes = Math.floor(whole / 60);
  if (minutes < 60) return whole % 60 === 0 ? withUnit(String(minutes), "min") : `${withUnit(String(minutes), "min")}${NBSP}${pad(whole % 60)}`;
  const quarters = Math.round(whole / 60);
  return `${withUnit(String(Math.floor(quarters / 60)), "h")}${NBSP}${pad(quarters % 60)}`;
}

/** Une durée estimée : arrondie à ce que l'estimation vaut. */
export function roughDuration(seconds: number): string {
  return `environ ${duration(seconds < 60 ? Math.max(5, Math.round(seconds / 5) * 5) : Math.round(seconds / 30) * 30)}`;
}

/** Un chronomètre : `2:07`. */
export function clock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${pad(whole % 60)}`;
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

const DAY = new Intl.DateTimeFormat("fr-FR", { day: "numeric", month: "short" });
const DAY_AND_YEAR = new Intl.DateTimeFormat("fr-FR", { day: "numeric", month: "short", year: "numeric" });
const HOUR = new Intl.DateTimeFormat("fr-FR", { hour: "2-digit", minute: "2-digit" });

/** `aujourd'hui, 14:32`, `hier, 22:10`, `3 déc., 18:05`. */
export function when(secondsSince1970: number, now = new Date()): string {
  const date = new Date(secondsSince1970 * 1000);
  const days = Math.round((startOfDay(now) - startOfDay(date)) / 86_400_000);
  const day =
    days === 0 ? "aujourd’hui" : days === 1 ? "hier" : (date.getFullYear() === now.getFullYear() ? DAY : DAY_AND_YEAR).format(date);
  return `${day}, ${HOUR.format(date)}`;
}

function startOfDay(date: Date): number {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** `5, 10 et 20`. */
export function list(items: readonly string[]): string {
  return items.length < 2 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} et ${items.at(-1)}`;
}

export function plural(count: number, one: string, many = `${one}s`, decimals = 0): string {
  return `${fixed(count, decimals)}${NBSP}${Number(count.toFixed(decimals)) < 2 ? one : many}`;
}
