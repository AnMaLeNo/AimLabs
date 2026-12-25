import { useEffect, useRef } from "react";

import { useLive } from "../../api/hooks";
import { faultIn, isExcerpt, toneOf } from "../../domain/log";
import { cx } from "../../ui/classes";

const TONES = { lab: "text-focus", error: "text-kill-ink font-bold", warning: "text-ink font-bold", plain: "text-ink-2" };

/** Ce que le bot et son compilateur écrivent. S'il est tombé, le journal s'ouvre sur son erreur. */
export function Journal() {
  const lines = useLive((state) => state.log);
  const failed = useLive(({ programs }) => programs?.some(({ state }) => state.kind === "failed") ?? false);
  const box = useRef<HTMLDivElement>(null);
  /** On lit la fin : elle suit ce qui s'écrit. Remonté, on n'est plus dérangé. */
  const following = useRef(true);
  const fault = failed ? (faultIn(lines)?.index ?? null) : null;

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
      aria-label="Journal du bot"
      tabIndex={0}
      onScroll={({ currentTarget: { scrollTop, scrollHeight, clientHeight } }) => (following.current = scrollHeight - scrollTop - clientHeight < 24)}
      className="min-h-[12rem] flex-1 overflow-auto bg-page px-3 py-2 font-mono text-xs leading-[1.5] [font-stretch:100%] focus-visible:outline-offset-[-2px]"
    >
      {lines.length === 0 && <p className="font-sans text-ink-2">Rien n’est écrit pour l’instant. Ce que ton bot affiche arrivera ici.</p>}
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
