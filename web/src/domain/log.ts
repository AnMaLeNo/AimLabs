import type { LogLine } from "../api/types";

export interface Fault {
  /** Ce que dit le compilateur, ou le bot avant de tomber, sans les codes. */
  message: string;
  /** `bots/essai/src/main.rs:41:32`, s'il le dit. */
  place: string | null;
  /** La ligne du journal où elle commence. */
  index: number;
}

const COMPILER = /^error(\[\w+\])?:\s*/;
const PANIC = /^thread '.*'(?: \(\d+\))? panicked at (.+?):?$/;
/** Ce qu'écrit un `main` de Rust qui rend une erreur. */
const RETURNED = /^Error:\s*/;
const PYTHON_PLACE = /^\s*File "(.+?)", line (\d+)/;

/**
 * Pourquoi un bot s'est arrêté, lu dans ce qu'a écrit sa dernière commande. Du compilateur, la première erreur : la
 * suivante en est souvent la conséquence. D'un programme, sa panique, l'erreur qu'il rend, ou sa dernière plainte.
 */
export function faultIn(lines: readonly LogLine[]): Fault | null {
  const start = lines.findLastIndex(({ from, text }) => from === "lab" && text.startsWith("$ ")) + 1;
  const text = (index: number) => lines[index]?.text ?? "";
  const first = (pattern: RegExp) => lines.findIndex((line, index) => index >= start && line.from !== "lab" && pattern.test(line.text));

  const compiler = first(COMPILER);
  if (compiler >= 0) {
    const place = [1, 2, 3].map((below) => /^\s*-->\s*(\S+)/.exec(text(compiler + below))?.[1]).find(Boolean);
    return { message: text(compiler).replace(COMPILER, ""), place: place ?? null, index: compiler };
  }
  const panic = first(PANIC);
  if (panic >= 0) return { message: text(panic + 1), place: PANIC.exec(text(panic))?.[1] ?? null, index: panic };
  const returned = first(RETURNED);
  if (returned >= 0) return { message: text(returned).replace(RETURNED, ""), place: null, index: returned };

  const last = lines.findLastIndex((line, index) => index >= start && line.from === "error" && line.text.trim() !== "");
  if (last >= 0) {
    const [, file, row] = lines.slice(start, last).map((line) => PYTHON_PLACE.exec(line.text)).findLast(Boolean) ?? [];
    return { message: text(last).trim(), place: file ? `${file}:${row}` : null, index: last };
  }
  // Rien de lui : le labo n'a pas pu le lancer, ou le système l'a tué. Un simple code, la page le dit déjà.
  const lab = lines.findLastIndex((line, index) => index >= start && line.from === "lab" && !/\(code \d+\)\.$/.test(line.text));
  return lab < 0 ? null : { message: text(lab), place: null, index: lab };
}

export type LogTone = "lab" | "error" | "warning" | "plain";

/** Cargo écrit tout sur la sortie d'erreur, même quand tout va bien : c'est le début de la ligne qui dit ce qu'elle est. */
export function toneOf({ from, text }: LogLine): LogTone {
  if (from === "lab") return "lab";
  if (/^(error|Error:|thread '.*' panicked)/.test(text)) return "error";
  if (/^warning/.test(text)) return "warning";
  return "plain";
}

/**
 * Un extrait de code montré par le compilateur, ou les accents qui en soulignent un bout : coupé en fin de ligne, il ne se
 * lirait plus. Tout le reste va à la ligne.
 */
export function isExcerpt(text: string): boolean {
  return /^\s*\d*\s*\|/.test(text) || /^\d+\s+[-+~]\s/.test(text) || /^\s*[~^][~^\s]*$/.test(text);
}
