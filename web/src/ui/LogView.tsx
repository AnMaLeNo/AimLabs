import { type ReactNode, useEffect, useRef } from "react";

import type { LogLine } from "../api/types";
import { isExcerpt, toneOf } from "../domain/log";
import { cx } from "./classes";

const TONES = { lab: "text-focus", error: "text-kill-ink font-bold", warning: "text-ink font-bold", plain: "text-ink-2" };

interface LogViewProps {
  label: string;
  lines: readonly LogLine[];
  /** La ligne sur laquelle s'ouvrir, au lieu de suivre la fin. */
  fault?: number | null;
  className?: string;
  /** Ce qui se lit tant que rien n'est écrit. */
  children: ReactNode;
}

/** Ce qu'écrit un programme, tel quel. */
export function LogView({ label, lines, fault = null, className, children }: LogViewProps) {
  const box = useRef<HTMLDivElement>(null);
  /** On lit la fin : elle suit ce qui s'écrit. Remonté, on n'est plus dérangé. */
  const following = useRef(true);

  useEffect(() => {
    const element = box.current;
    if (!element) return;
    const line = fault !== null && element.querySelector(`[data-line="${fault}"]`);
    if (line) element.scrollTop += line.getBoundingClientRect().top - element.getBoundingClientRect().top;
    else if (following.current) element.scrollTop = element.scrollHeight;
  }, [lines, fault]);

  return (
    <div
      ref={box}
      role="log"
      aria-label={label}
      tabIndex={0}
      onScroll={({ currentTarget: { scrollTop, scrollHeight, clientHeight } }) => (following.current = scrollHeight - scrollTop - clientHeight < 24)}
      className={cx("overflow-auto bg-page px-3 py-2 font-mono text-xs leading-[1.5] [font-stretch:100%] focus-visible:outline-offset-[-2px]", className)}
    >
      {lines.length === 0 && <p className="font-sans text-ink-2">{children}</p>}
      {lines.map((line, index) => (
        <div
          key={index}
          data-line={index}
          className={cx(isExcerpt(line.text) ? "w-max min-w-full whitespace-pre" : "pl-[2ch] -indent-[2ch] wrap-anywhere whitespace-pre-wrap", TONES[toneOf(line)])}
        >
          {line.text === "" ? " " : line.text}
        </div>
      ))}
    </div>
  );
}
