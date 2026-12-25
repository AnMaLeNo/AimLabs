import type { LogLine } from "../api/types";

export interface Fault {
  /** Ce que dit le compilateur, sans son code. */
  message: string;
  /** `bots/essai/src/main.rs:41:32`, s'il le dit. */
  place: string | null;
  /** La ligne du journal où elle commence. */
  index: number;
}

/** La première erreur d'un journal, telle que `rustc` les écrit : la suivante en est souvent la conséquence. */
export function firstFault(lines: readonly LogLine[]): Fault | null {
  const index = lines.findIndex(({ text }) => /^error(\[\w+\])?:/.test(text));
  const line = lines[index];
  if (!line) return null;
  const place = lines
    .slice(index + 1, index + 4)
    .map(({ text }) => /^\s*-->\s*(\S+)/.exec(text)?.[1])
    .find(Boolean);
  return { message: line.text.replace(/^error(\[\w+\])?:\s*/, ""), place: place ?? null, index };
}

export type LogTone = "lab" | "error" | "warning" | "plain";

/** Cargo écrit tout sur la sortie d'erreur, même quand tout va bien : c'est le début de la ligne qui dit ce qu'elle est. */
export function toneOf({ from, text }: LogLine): LogTone {
  if (from === "lab") return "lab";
  if (/^(error|thread '.*' panicked)/.test(text)) return "error";
  if (/^warning/.test(text)) return "warning";
  return "plain";
}
