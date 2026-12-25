import { useEffect, useRef, useState } from "react";

import { useLive } from "../../api/hooks";
import { firstFault, toneOf } from "../../domain/log";
import { cx } from "../../ui/classes";
import { Notice } from "../../ui/Notice";

const TONES = { lab: "text-focus", error: "text-kill-ink font-bold", warning: "text-ink font-bold", plain: "text-ink-2" };

/** Ce que le bot et son compilateur écrivent. Une erreur se lit en clair en haut, et le journal s'ouvre sur elle. */
export function Journal({ failed }: { failed: boolean }) {
  const lines = useLive((state) => state.log);
  const box = useRef<HTMLDivElement>(null);
  const [following, setFollowing] = useState(true);
  const fault = failed ? firstFault(lines) : null;

  useEffect(() => {
    const element = box.current;
    if (!element) return;
    const line = fault && element.querySelector(`[data-line="${fault.index}"]`);
    if (line) element.scrollTop += line.getBoundingClientRect().top - element.getBoundingClientRect().top;
    else if (following) element.scrollTop = element.scrollHeight;
  }, [lines, following, fault]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {fault && (
        <Notice error className="px-3 pb-2.5">
          <p className="font-[560]">{fault.message}</p>
          {fault.place && <p className="font-mono text-xs break-all text-ink-2">{fault.place}</p>}
        </Notice>
      )}
      <div
        ref={box}
        role="log"
        aria-label="Journal du bot"
        tabIndex={0}
        onScroll={({ currentTarget: { scrollTop, scrollHeight, clientHeight } }) => setFollowing(scrollHeight - scrollTop - clientHeight < 24)}
        className="min-h-[12rem] flex-1 overflow-auto bg-page px-3 py-2 font-mono text-xs leading-[1.5] [font-stretch:100%] focus-visible:outline-offset-[-2px]"
      >
        {lines.length === 0 && <p className="font-sans text-ink-2">Rien n’est écrit pour l’instant. Ce que ton bot affiche arrivera ici.</p>}
        {lines.map((line, index) => (
          <div key={index} data-line={index} className={cx("w-max min-w-full whitespace-pre", TONES[toneOf(line)])}>
            {line.text === "" ? " " : line.text}
          </div>
        ))}
      </div>
    </div>
  );
}
